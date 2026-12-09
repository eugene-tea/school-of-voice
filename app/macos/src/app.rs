//! The app: NSApplication as an accessory (no Dock icon), the menu bar item, the capture
//! service behind it, and the report window when it is asked for.
//!
//! Two threads matter. The main thread runs AppKit and owns [`App`]. The capture service
//! runs on its own (`sov_core::capture`) and tells the main thread what happened through
//! GCD; the main thread tells it what to do through its handle. Nothing else is shared.

use std::cell::RefCell;
use std::fs::File;
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::process::ExitCode;
use std::sync::Arc;

use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::{MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSApplicationDelegate, NSMenu, NSMenuItem, NSWorkspace,
};
use objc2_foundation::{
    MainThreadMarker, NSDate, NSDateFormatter, NSDateFormatterStyle, NSNotification, NSObject, NSObjectProtocol,
    NSString, NSURL,
};
use sov_core::capture::{self, CaptureHandle, Deps, Event};
use sov_core::paths::local_date;
use sov_core::settings::Pause;
use sov_core::{DataPaths, Db, UnixMillis, now_ms, retention};
use sov_platform::SoundOutput;
use sov_platform::cpal_capture::CpalCapture;
use sov_platform_macos::{MacFrontmost, MacMicActivity, data_dir, exclude_from_backup, log_dir, sound_output};

use crate::mic_access::{self, MicAccess};
use crate::names::app_name;
use crate::status_item::{self, MenuAction, MenuState, StatusItem};

/// Set (to anything) to keep a launch from asking for microphone access: test runs.
const NO_PROMPT: &str = "SCHOOL_OF_VOICE_NO_PROMPT";

struct App {
    mtm: MainThreadMarker,
    status_item: StatusItem,
    state: MenuState,
    capture: Option<CaptureHandle>,
    paths: DataPaths,
    /// For reading only: the capture service is the one writer.
    db: Option<Db>,
    /// Where the sound went when the menu last opened: what "headphones" in it is about.
    sound: Option<SoundOutput>,
    /// Held for as long as the app runs: one copy at a time per data folder.
    _lock: File,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static DELEGATE: RefCell<Option<Retained<AppDelegate>>> = const { RefCell::new(None) };
}

/// Runs `f` with the app. Skipped when the app is busy higher up the stack: nothing here
/// may wait on itself.
fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|slot| slot.try_borrow_mut().ok()?.as_mut().map(f))
}

/// The same, from any thread, a moment later.
fn on_main(f: impl FnOnce(&mut App) + Send + 'static) {
    DispatchQueue::main().exec_async(move || {
        with_app(f);
    });
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements; AppDelegate does not implement Drop.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[name = "SOVAppDelegate"]
    struct AppDelegate;

    // SAFETY: NSObjectProtocol has no safety requirements.
    unsafe impl NSObjectProtocol for AppDelegate {}

    // SAFETY: the one method implemented has the signature the protocol declares.
    unsafe impl NSApplicationDelegate for AppDelegate {
        /// Opening the app again while it runs (Finder, Spotlight, Launchpad) opens the report.
        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn should_handle_reopen(&self, _app: &NSApplication, _has_visible_windows: bool) -> bool {
            DispatchQueue::main().exec_async(|| {
                with_app(|app| app.on_action(MenuAction::OpenReport));
            });
            false
        }

        /// However the app ends (the menu, a logout, a restart): what is being said is kept.
        #[unsafe(method(applicationWillTerminate:))]
        fn will_terminate(&self, _notification: &NSNotification) {
            if let Some(Some(capture)) = with_app(|app| app.capture.take()) {
                capture.shutdown();
            }
            tracing::info!("quit");
        }
    }
);

impl AppDelegate {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        // SAFETY: NSObject's init on a freshly allocated instance.
        unsafe { msg_send![super(this), init] }
    }
}

/// A time of day as this Mac writes it (12 or 24 hours, by the person's settings).
pub fn clock(at: UnixMillis) -> String {
    let date = NSDate::dateWithTimeIntervalSince1970(at as f64 / 1000.0);
    NSDateFormatter::localizedStringFromDate_dateStyle_timeStyle(
        &date,
        NSDateFormatterStyle::NoStyle,
        NSDateFormatterStyle::ShortStyle,
    )
    .to_string()
}

impl App {
    fn refresh(&mut self) {
        self.status_item.update(self.mtm, &self.state, now_ms(), app_name, clock);
    }

    fn count_today(&mut self) {
        let Some(db) = &self.db else { return };
        let today = local_date(now_ms());
        let count = db.conn().query_row("SELECT COUNT(*) FROM clips WHERE local_date = ?1", [today], |row| row.get(0));
        if let Ok(count) = count {
            self.state.clips_today = count;
        }
    }

    /// Brings what the menu says about meetings in line with the settings and with where
    /// the sound goes now.
    fn read_meetings(&mut self) {
        let Some(settings) = self.db.as_ref().and_then(|db| db.load_settings().ok()) else { return };
        self.sound = sound_output();
        self.state.meetings = settings.record_meetings;
        self.state.output = self.sound.as_ref().map(|output| status_item::Output {
            name: output.name.clone(),
            headphones: settings.is_headphones(output),
        });
    }

    /// Changes the settings through the capture service, their one writer, which acts on
    /// the change at once: a meeting going on is recorded from here, or no longer.
    fn change_settings(&self, change: impl FnOnce(&mut sov_core::Settings) + Send + 'static) {
        if let Some(capture) = &self.capture {
            capture.send(capture::Command::UpdateSettings(Box::new(change)));
        }
    }

    fn on_event(&mut self, event: Event) {
        match event {
            Event::Status { status } => {
                tracing::info!(?status, "status");
                self.state.status = Some(status);
            }
            Event::ClipSaved { clip } => {
                tracing::info!(id = clip.id, ms = clip.duration_ms, app = ?clip.bundle_id, "clip kept");
                self.state.problem = None;
                self.count_today();
            }
            Event::ClipDiscarded { reason, recorded_ms } => {
                tracing::info!(?reason, ms = recorded_ms, "recording not kept");
            }
            Event::Purged { report } => {
                tracing::info!(clips = report.clips, files = report.files, bytes = report.bytes, "purged");
                for problem in &report.problems {
                    tracing::warn!("purge: {problem}");
                }
                let cutoff = retention::cutoff(now_ms(), sov_core::MAX_RETENTION_DAYS);
                retention::purge_files_older_than(&log_dir(), cutoff);
                self.count_today();
            }
            Event::Problem { message } => self.state.problem = Some(message),
        }
        self.refresh();
    }

    /// What a menu click does. `true` when the app is to quit, which the caller does once it
    /// has let go of the app.
    fn on_action(&mut self, action: MenuAction) -> bool {
        let pause = |app: &App, pause: Pause| {
            if let Some(capture) = &app.capture {
                capture.pause(pause);
            }
        };
        match action {
            MenuAction::Opening => {
                // Access may have been given or taken in System Settings meanwhile, and the
                // day may have turned.
                self.state.mic_access = mic_access::status();
                self.count_today();
                self.read_meetings();
                self.refresh();
            }
            MenuAction::PauseForAnHour => pause(self, Pause::Until { at: now_ms() + 3_600_000 }),
            MenuAction::PauseUntilTomorrow => {
                pause(self, Pause::Until { at: status_item::tomorrow(chrono::Local::now()) });
            }
            MenuAction::Pause => pause(self, Pause::Indefinite),
            MenuAction::Resume => {
                if let Some(capture) = &self.capture {
                    capture.resume();
                }
            }
            MenuAction::ToggleMeetings => {
                let on = !self.state.meetings;
                tracing::info!(on, "recording one's own side of meetings");
                self.state.meetings = on;
                self.change_settings(move |settings| settings.record_meetings = on);
            }
            MenuAction::ToggleHeadphones => {
                if let (Some(output), Some(shown)) = (self.sound.clone(), self.state.output.as_mut()) {
                    // The log says that it was said, not of which device.
                    shown.headphones = !shown.headphones;
                    let headphones = shown.headphones;
                    tracing::info!(headphones, "the output in use was said to be headphones, or not");
                    self.change_settings(move |settings| settings.say_headphones(&output, headphones));
                }
            }
            MenuAction::AllowMicrophone => ask_for_microphone(),
            MenuAction::OpenMicrophoneSettings => mic_access::open_settings(),
            MenuAction::OpenReport => {
                // A change made in the window goes to the capture service, the one writer of
                // the settings.
                let save = |change: Box<dyn FnOnce(&mut sov_core::Settings) + Send>| {
                    with_app(|app| {
                        if let Some(capture) = &app.capture {
                            capture.send(capture::Command::UpdateSettings(change));
                        }
                    });
                };
                crate::report_window::show(self.mtm, Box::new(save));
            }
            MenuAction::ShowClips => {
                if let Some(path) = self.paths.clips_dir().to_str() {
                    NSWorkspace::sharedWorkspace().openURL(&NSURL::fileURLWithPath(&NSString::from_str(path)));
                }
            }
            MenuAction::Quit => return true,
        }
        false
    }
}

/// An accessory app shows no menu bar, but its main menu's key equivalents work while one
/// of its windows is key: close, minimize, quit, and copying text out of the report.
fn install_main_menu(mtm: MainThreadMarker, app: &NSApplication) {
    let entry = |title: &str, action: objc2::runtime::Sel, key: &str| {
        // SAFETY: a valid title, a standard action found through the responder chain, a
        // plain key equivalent.
        unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &NSString::from_str(title),
                Some(action),
                &NSString::from_str(key),
            )
        }
    };
    let bar = NSMenu::new(mtm);
    let add = |title: &str, entries: &[Retained<NSMenuItem>]| {
        let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(title));
        for entry in entries {
            menu.addItem(entry);
        }
        let holder = NSMenuItem::new(mtm);
        holder.setSubmenu(Some(&menu));
        bar.addItem(&holder);
    };
    add("School of Voice", &[entry("Quit School of Voice", sel!(terminate:), "q")]);
    add("File", &[entry("Close", sel!(performClose:), "w")]);
    add("Edit", &[entry("Copy", sel!(copy:), "c"), entry("Select All", sel!(selectAll:), "a")]);
    add("Window", &[entry("Minimize", sel!(performMiniaturize:), "m")]);
    app.setMainMenu(Some(&bar));
}

/// Starts the nightly run at the next time the clock shows the hour set for it, and again
/// every day after. The timer follows the clock on the wall: a Mac that slept through the
/// hour starts the run when it wakes.
fn schedule_nightly() {
    let at = Db::open(&DataPaths::new(data_dir()).db())
        .and_then(|db| db.load_settings())
        .ok()
        .and_then(|settings| sov_core::settings::parse_clock(&settings.nightly_at))
        .unwrap_or((2, 0));
    let when = crate::engines::next_run(chrono::Local::now(), at);
    let time = libc::timespec { tv_sec: when.timestamp() as libc::time_t, tv_nsec: 0 };
    // SAFETY: a valid timespec that lives through the call.
    let deadline = unsafe { dispatch2::DispatchTime::walltime(&time, 0) };
    tracing::info!(at = %when.format("%Y-%m-%d %H:%M"), "nightly run scheduled");
    let scheduled = DispatchQueue::main().after(deadline, || {
        run_nightly();
        schedule_nightly();
    });
    if scheduled.is_err() {
        tracing::warn!("the nightly run could not be scheduled");
    }
}

/// The nightly run, on a thread of its own and at background priority. The log gets the
/// counts and nothing of what was said.
fn run_nightly() {
    let spawned = std::thread::Builder::new().name("nightly".into()).spawn(|| {
        match crate::engines::run_nightly(true, false, &|| false, &mut |_| {}) {
            Ok(summary) => tracing::info!(
                transcribed = summary.transcribed,
                scored = summary.scored,
                words = summary.words,
                dropped = summary.dropped,
                failed = summary.failed,
                "nightly run"
            ),
            Err(why) => tracing::info!("nightly run not done: {why}"),
        }
    });
    if let Err(err) = spawned {
        tracing::warn!("the nightly thread did not start: {err}");
    }
}

fn ask_for_microphone() {
    mic_access::request(|granted| {
        tracing::info!(granted, "microphone access answered");
        on_main(|app| {
            app.state.mic_access = mic_access::status();
            app.refresh();
        });
    });
}

/// Has SIGTERM and SIGINT quit the app the way the menu does, so that what is being said is
/// kept. Called before any other thread exists: the signals are blocked here, every later
/// thread inherits that, and one thread waits for them.
fn quit_on_signals() {
    // SAFETY: plain libc calls on a set that lives on this stack frame, then moves into the
    // thread that waits on it.
    unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        libc::sigaddset(&mut set, libc::SIGTERM);
        libc::sigaddset(&mut set, libc::SIGINT);
        if libc::pthread_sigmask(libc::SIG_BLOCK, &set, std::ptr::null_mut()) != 0 {
            return;
        }
        let spawned = std::thread::Builder::new().name("signals".into()).spawn(move || {
            let mut signal = 0;
            if libc::sigwait(&set, &mut signal) == 0 {
                tracing::info!(signal, "asked to quit");
                DispatchQueue::main().exec_async(|| {
                    if let Some(mtm) = MainThreadMarker::new() {
                        NSApplication::sharedApplication(mtm).terminate(None);
                    }
                });
            }
        });
        if spawned.is_err() {
            libc::pthread_sigmask(libc::SIG_UNBLOCK, &set, std::ptr::null_mut());
        }
    }
}

/// The lock that keeps a second copy from recording the same dictation twice.
fn lock(paths: &DataPaths) -> Option<File> {
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .open(paths.root().join(".lock"))
        .ok()?;
    // SAFETY: a valid descriptor; the lock goes when the file closes.
    (unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0).then_some(file)
}

pub fn run() -> ExitCode {
    let Some(mtm) = MainThreadMarker::new() else {
        eprintln!("school-of-voice: the app must start on the main thread");
        return ExitCode::FAILURE;
    };
    quit_on_signals();
    crate::log::to_file(log_dir());

    let paths = DataPaths::new(data_dir());
    if let Err(err) = paths.ensure() {
        tracing::error!("the data folder cannot be used: {err}");
        return ExitCode::FAILURE;
    }
    let Some(lock) = lock(&paths) else {
        tracing::info!("already running; this copy leaves");
        return ExitCode::SUCCESS;
    };
    // Before anything is written into it: a clip must not outlive its week in a backup.
    if let Err(err) = exclude_from_backup(paths.root()) {
        tracing::warn!("the data folder could not be kept out of backups: {err}");
    }
    tracing::info!(version = env!("CARGO_PKG_VERSION"), "launched");

    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    let delegate = AppDelegate::new(mtm);
    app.setDelegate(Some(objc2::runtime::ProtocolObject::from_ref(&*delegate)));
    install_main_menu(mtm, &app);
    DELEGATE.with(|slot| *slot.borrow_mut() = Some(delegate));

    let mut state = MenuState { mic_access: mic_access::status(), ..MenuState::default() };
    let capture = MacMicActivity::new().map_err(sov_core::Error::from).and_then(|mic| {
        capture::spawn(Deps {
            paths: paths.clone(),
            mic: Arc::new(mic),
            frontmost: Arc::new(MacFrontmost),
            audio: Box::new(|| Box::new(CpalCapture::new())),
            events: Box::new(|event| on_main(move |app| app.on_event(event))),
        })
    });
    let capture = match capture {
        Ok(capture) => Some(capture),
        Err(err) => {
            tracing::error!("the capture service did not start: {err}");
            state.problem = Some(format!("School of Voice cannot watch the microphone: {err}"));
            None
        }
    };

    let mut this = App {
        mtm,
        status_item: StatusItem::new(mtm),
        state,
        capture,
        db: Db::open(&paths.db()).ok(),
        sound: None,
        paths,
        _lock: lock,
    };
    this.count_today();
    this.read_meetings();
    this.refresh();
    let ask = this.state.mic_access == MicAccess::NotAsked && std::env::var_os(NO_PROMPT).is_none();
    APP.with(|slot| *slot.borrow_mut() = Some(this));

    status_item::set_action_handler(move |action| {
        if with_app(|app| app.on_action(action)) == Some(true) {
            NSApplication::sharedApplication(mtm).terminate(None);
        }
    });
    if ask {
        ask_for_microphone();
    }
    schedule_nightly();

    app.run();
    ExitCode::SUCCESS
}
