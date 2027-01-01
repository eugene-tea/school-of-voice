//! The app: NSApplication as an accessory (no Dock icon) or, when the person asks for it,
//! in the Dock as well; the menu bar item, the capture service behind it, and the report
//! window when it is asked for.
//!
//! Two threads matter. The main thread runs AppKit and owns [`App`]. The capture service
//! runs on its own (`sov_core::capture`) and tells the main thread what happened through
//! GCD; the main thread tells it what to do through its handle. Nothing else is shared.

use std::cell::{Cell, RefCell};
use std::fs::File;
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::process::ExitCode;
use std::sync::Arc;

use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::{MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSApplicationDelegate, NSEventModifierFlags, NSMenu, NSMenuItem,
    NSMenuItemValidation, NSWorkspace,
};
use objc2_foundation::{
    MainThreadMarker, NSNotification, NSObject, NSObjectProtocol,
    NSString, NSURL,
};
use sov_core::capture::{self, CaptureHandle, Deps, Event};
use sov_core::settings::Pause;
use sov_core::retention::PurgeReport;
use sov_core::{DataPaths, Db, Settings, now_ms};
use sov_platform::SoundOutput;
use sov_platform::cpal_capture::{CpalCapture, input_devices};
use sov_platform_macos::{MacFrontmost, MacMicActivity, data_dir, exclude_from_backup, log_dir, sound_output};

use crate::login_item::{self, Login};
use crate::mic_access::{self, MicAccess};
use crate::names::app_name;
use crate::settings_window::{self, Change, Drive, Install, Microphone, Outside, SettingsValues};
use crate::status_item::{self, MenuAction, MenuState, StatusItem};

/// Set (to anything) to keep a launch from asking for microphone access: test runs.
const NO_PROMPT: &str = "SCHOOL_OF_VOICE_NO_PROMPT";

struct App {
    mtm: MainThreadMarker,
    status_item: StatusItem,
    state: MenuState,
    /// The apps that may have the microphone for a call now, by bundle ID.
    calls: Vec<String>,
    capture: Option<CaptureHandle>,
    paths: DataPaths,
    /// The settings as the Settings window shows them: read once at launch, and changed
    /// here in the moment a change goes to their one writer. Never read again: the writer
    /// keeps a change a moment after it is made, and a read in between would put a switch
    /// back to where it was.
    settings: Settings,
    /// Where the sound goes: what "headphones" in the Settings window is said of.
    sound: Option<SoundOutput>,
    microphones: Vec<Microphone>,
    /// How an install started from the Settings window is going.
    install: Install,
    /// What stands between the history and its copy in iCloud Drive.
    drive: Drive,
    /// Whether macOS starts the app at login, as it said when last asked.
    login: Login,
    /// Held for as long as the app runs: one copy at a time per data folder.
    _lock: File,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static DELEGATE: RefCell<Option<Retained<AppDelegate>>> = const { RefCell::new(None) };
    /// Which scheduling of the nightly run is the one in force: a timer cannot be taken
    /// back, so one from before the hour was changed finds itself out of date and does nothing.
    static NIGHTLY: Cell<u64> = const { Cell::new(0) };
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
            // An engine in the middle of a clip is not left to finish it alone, nor a download.
            crate::engines::end_all();
            tracing::info!("quit");
            // Last: a quit made for a newer version starts the helper that puts it in.
            crate::updates::leaving();
        }
    }
);

define_class!(
    // SAFETY: NSObject has no subclassing requirements; MainMenuTarget does not implement Drop.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[name = "SOVMainMenuTarget"]
    struct MainMenuTarget;

    // SAFETY: NSObjectProtocol has no safety requirements.
    unsafe impl NSObjectProtocol for MainMenuTarget {}

    // SAFETY: the one method has the signature the protocol declares.
    unsafe impl NSMenuItemValidation for MainMenuTarget {
        /// An entry for the report window is offered while the window can do it, and says
        /// what it would do now ("Add Bookmark", "Remove Bookmark").
        #[unsafe(method(validateMenuItem:))]
        fn validate_menu_item(&self, item: &NSMenuItem) -> bool {
            let ours = item.action() == Some(sel!(reportCommand:));
            let command = usize::try_from(item.tag()).ok().and_then(|at| crate::report_window::Command::ALL.get(at));
            match (ours, command) {
                (false, _) => true,
                (true, None) => false,
                (true, Some(command)) => {
                    let (offered, title) = crate::report_window::offer(*command);
                    if let Some(title) = title {
                        item.setTitle(&NSString::from_str(&title));
                    }
                    offered
                }
            }
        }
    }

    impl MainMenuTarget {
        // SAFETY: action signature `- (void)name:(id)sender`.
        #[unsafe(method(openSettings:))]
        fn open_settings(&self, _sender: Option<&objc2::runtime::AnyObject>) {
            with_app(|app| app.on_action(MenuAction::OpenSettings));
        }

        // SAFETY: action signature `- (void)name:(id)sender`.
        #[unsafe(method(openReport:))]
        fn open_report(&self, _sender: Option<&objc2::runtime::AnyObject>) {
            with_app(|app| app.on_action(MenuAction::OpenReport));
        }

        // SAFETY: action signature `- (void)name:(id)sender`.
        #[unsafe(method(about:))]
        fn about(&self, _sender: Option<&objc2::runtime::AnyObject>) {
            crate::about::show(self.mtm());
        }

        // SAFETY: action signature `- (void)name:(id)sender`.
        #[unsafe(method(checkForUpdates:))]
        fn check_for_updates(&self, _sender: Option<&objc2::runtime::AnyObject>) {
            with_app(|app| app.on_action(MenuAction::CheckForUpdates));
        }

        /// What the menus ask of the report window; the item's tag says which.
        // SAFETY: action signature `- (void)name:(id)sender`.
        #[unsafe(method(reportCommand:))]
        fn report_command(&self, sender: Option<&objc2::runtime::AnyObject>) {
            use crate::report_window::Command;
            let tag = sender.and_then(|sender| sender.downcast_ref::<NSMenuItem>()).map_or(-1, |item| item.tag());
            if let Some(command) = usize::try_from(tag).ok().and_then(|index| Command::ALL.get(index)) {
                crate::report_window::command(self.mtm(), *command);
            }
        }
    }
);

impl MainMenuTarget {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        // SAFETY: NSObject's init on a freshly allocated instance.
        unsafe { msg_send![super(this), init] }
    }
}

impl AppDelegate {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        // SAFETY: NSObject's init on a freshly allocated instance.
        unsafe { msg_send![super(this), init] }
    }
}

impl App {
    /// Tells what must wait while the person is being recorded whether they are: by the
    /// capture service, or by the microphone they opened to practise. Not while a blocked
    /// app has the microphone: a browser tab can hold it all day, and a run would never be
    /// done.
    fn tell_speaking(&self) {
        let recorded = matches!(self.state.status, Some(capture::Status::Recording { .. } | capture::Status::Meeting { .. }));
        let speaking = recorded || self.state.practising;
        crate::engines::set_speaking(speaking);
        // A newer version that waited for the recording to end goes in now.
        crate::updates::recording(speaking);
    }

    fn refresh(&mut self) {
        self.status_item.update(self.mtm, &self.state, now_ms(), app_name, crate::dates::time);
    }

    /// Opens the window of the reports, or brings it forward, for a person who asked. The
    /// one moment a newer version is asked after unasked: they are looking.
    fn open_report(&self) {
        self.show_report(true);
    }

    /// Opens the window of the reports, or brings it forward: `asked` for by the person, or
    /// by the app itself, which asks nothing of GitHub for it.
    fn show_report(&self, asked: bool) {
        // A change made in the window goes to the capture service, the one writer of the
        // settings.
        let save = |change: Box<dyn FnOnce(&mut Settings) + Send>| {
            with_app(|app| {
                if let Some(capture) = &app.capture {
                    capture.send(capture::Command::UpdateSettings(change));
                }
            });
        };
        crate::report_window::show(self.mtm, Box::new(save));
        crate::updates::window_opened(asked, self.settings.check_for_updates);
    }

    /// Whether the window is to open by itself at this start, with what is left to set up.
    fn setup_is_due(&self) -> bool {
        // A database that cannot be read counts as scored: the window never opens by
        // itself on a guess.
        let scored = Db::open(&self.paths.db()).map_or(true, |db| {
            let kept = sov_core::history::languages(&db).map_or(true, |kept| !kept.is_empty());
            kept || sov_core::report::latest_date(&db, self.settings.language).map_or(true, |date| date.is_some())
        });
        crate::report_model::opens_at_launch(self.state.mic_access, crate::engines::missing(&self.settings), scored)
    }

    /// Shows the folder of the recordings in the Finder.
    fn show_recordings(&self) {
        if let Some(path) = self.paths.clips_dir().to_str() {
            NSWorkspace::sharedWorkspace().openURL(&NSURL::fileURLWithPath(&NSString::from_str(path)));
        }
    }

    /// Reads what the Settings window shows of the Mac: which microphones it has, where
    /// its sound goes (which the capture service also says, while it runs), and whether it
    /// starts the app at login (which System Settings can change too).
    fn look(&mut self) {
        self.microphones = microphones();
        self.sound = sound_output();
        self.login = login_item::status();
    }

    fn settings_values(&self) -> SettingsValues {
        let missing = crate::engines::missing(&self.settings);
        SettingsValues::new(
            &self.settings,
            self.capture.is_some(),
            self.microphones.clone(),
            self.sound.as_ref(),
            Outside {
                missing,
                update: crate::engines::update_of(missing),
                install: self.install.clone(),
                drive: self.drive.clone(),
                login: self.login.clone(),
                apps: crate::apps::listed(&self.settings.rules, &self.settings.met_apps),
                whisper_found: crate::engines::found_whisper(&self.settings).is_some(),
            },
        )
    }

    /// Brings the history's copy up to date on a thread of its own, when one is kept, and
    /// shows in the Settings window how it went.
    fn copy_history(&self) {
        crate::history_copy::sync_later(&self.settings, |result| {
            on_main(move |app| {
                if matches!(result, Ok(taken) if taken > 0) {
                    crate::report_window::copied_in(app.mtm);
                }
                app.drive = match result {
                    Ok(_) => crate::history_copy::drive(),
                    Err(why) => Drive::Problem(why),
                };
                if settings_window::is_open() {
                    settings_window::apply(app.settings_values());
                }
            });
        });
    }

    /// Forgets the history, on a thread of its own, and shows the report without it.
    fn clear_history(&self) {
        let settings = self.settings.clone();
        let spawned = std::thread::Builder::new().name("clear history".into()).spawn(move || {
            let result = crate::history_copy::clear(&settings);
            on_main(move |app| {
                if let Err(why) = result {
                    tracing::warn!("clearing the history: {why}");
                    app.drive = Drive::Problem(why);
                }
                settings_window::apply(app.settings_values());
                crate::report_window::settings_changed(app.mtm, &app.settings);
            });
        });
        if let Err(err) = spawned {
            tracing::warn!("the thread that clears the history did not start: {err}");
        }
    }

    /// Installs what the engine chosen needs, on a thread of its own; each step and the end
    /// are shown in the Settings window.
    fn install_engines(&mut self) {
        if matches!(self.install, Install::Running(_)) {
            return;
        }
        self.install = Install::Running("starting".into());
        let settings = self.settings.clone();
        let show = |install: Install| {
            on_main(move |app| {
                app.install = install;
                settings_window::apply(app.settings_values());
                crate::report_window::engines_changed();
            });
        };
        let spawned = std::thread::Builder::new().name("install".into()).spawn(move || {
            let result = crate::engines::install_missing(&settings, false, &mut |step| show(Install::Running(step.to_owned())));
            if let Err(why) = &result {
                tracing::warn!("installing the engines: {why}");
            }
            show(result.map_or_else(Install::Failed, |()| Install::Idle));
        });
        if let Err(err) = spawned {
            self.install = Install::Failed(err.to_string());
        }
    }

    /// What a change made in the Settings window does: it is kept, acted on, and shown.
    fn on_settings_change(&mut self, change: Change) {
        if change == Change::Looked {
            self.look();
            crate::apps::refresh();
        } else if change == Change::Install {
            tracing::info!("an install was asked for in Settings");
            self.install_engines();
        } else if change == Change::ClearHistory {
            tracing::info!("the history was cleared in Settings");
            self.clear_history();
        } else if change == Change::ShowRecordings {
            self.show_recordings();
        } else if change == Change::CheckNow {
            // Answered where it was asked. An offer that waits for an answer waits on the
            // other window, which is shown again.
            if !crate::updates::check_now(crate::updates::Asker::Settings) {
                self.open_report();
            }
        } else if let Change::Login(on) = change {
            self.login = login_item::set(on);
            tracing::info!(on, now = ?self.login, "opening at login was changed in Settings");
        } else if self.capture.is_some() {
            // The log says that it was changed, not to which device.
            tracing::info!(what = change.kind(), "a setting was changed");
            change.apply_to(&mut self.settings, self.sound.as_ref());
            self.settings = self.settings.clone().sanitized();
            crate::history_copy::keep(self.settings.history_copy);
            match &change {
                Change::NightlyAt(hour, minute) => schedule_nightly((*hour, *minute)),
                // An open report is of the language and the engine that were chosen before,
                // and its practice records from the microphone that was.
                Change::Scorer(_) | Change::Language(_) => crate::report_window::set_scoring(self.mtm, self.settings.scoring()),
                Change::Microphone(device) => crate::report_window::set_microphone(device.clone()),
                Change::Dock(on) => {
                    show_in_dock(self.mtm, *on);
                    self.state.in_dock = *on;
                    self.refresh();
                }
                Change::History(_) | Change::RetentionDays(_) | Change::App(..) | Change::Meetings(_) => {
                    crate::report_window::settings_changed(self.mtm, &self.settings);
                }
                Change::Copy(on) => {
                    // An open report writes the copy as it closes, by the settings it
                    // holds: told at once, or a copy turned off would be written once more.
                    crate::report_window::settings_changed(self.mtm, &self.settings);
                    if *on {
                        self.drive = crate::history_copy::drive();
                        self.copy_history();
                    }
                }
                _ => {}
            }
            let sound = self.sound.clone();
            self.change_settings(move |settings| change.apply_to(settings, sound.as_ref()));
        }
        settings_window::apply(self.settings_values());
    }

    /// Changes the settings through the capture service, their one writer, which acts on
    /// the change at once: a meeting going on is recorded from here, or no longer.
    fn change_settings(&self, change: impl FnOnce(&mut Settings) + Send + 'static) {
        if let Some(capture) = &self.capture {
            capture.send(capture::Command::UpdateSettings(Box::new(change)));
        }
    }

    fn on_event(&mut self, event: Event) {
        match event {
            Event::Status { status } => {
                // The log says what is going on and names no app: which ones a person spoke or
                // called in, and when, is not kept longer than the recordings are.
                tracing::info!(status = status_kind(&status), "status");
                // The microphone a person opened to practise hears the room: a call that
                // begins, and a pause asked for, close it as they end what is recorded.
                if let Some(why) = practice_ends(&status, app_name) {
                    crate::report_window::close_practice(why);
                }
                self.state.status = Some(status);
                self.tell_speaking();
            }
            Event::Calls { now, begun } => {
                self.calls = now;
                if let Some(by) = begun {
                    crate::report_window::close_practice(taken_by(&app_name(&by)));
                }
            }
            Event::ClipSaved { clip } => {
                tracing::info!(id = clip.id, ms = clip.duration_ms, "clip kept");
                // A new app the person was just recorded in is remembered, so that Settings
                // lists it from now on.
                if let Some(id) = clip.bundle_id.clone()
                    && self.settings.meet(&id)
                {
                    self.change_settings(move |settings| {
                        settings.meet(&id);
                    });
                    settings_window::apply(self.settings_values());
                }
                self.state.problem = None;
                crate::report_window::clip_kept();
            }
            Event::ClipDiscarded { reason, recorded_ms } => {
                tracing::info!(?reason, ms = recorded_ms, "recording not kept");
            }
            Event::Purged { report } => {
                // The service may say so after every purge: the log has a line for the ones
                // that removed something.
                if (PurgeReport { problems: Vec::new(), ..report.clone() }) != PurgeReport::default() {
                    tracing::info!(clips = report.clips, files = report.files, bytes = report.bytes, "purged");
                }
                for problem in &report.problems {
                    tracing::warn!("purge: {problem}");
                }
                crate::log::purge(&log_dir(), now_ms(), self.settings.retention_days);
            }
            Event::Output { output } => {
                self.sound = output;
                if settings_window::is_open() {
                    settings_window::apply(self.settings_values());
                }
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
                // Access may have been given or taken in System Settings meanwhile, and a
                // pause "until tomorrow" reads differently once the day has turned.
                self.state.mic_access = mic_access::status();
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
            MenuAction::AllowMicrophone => ask_for_microphone(),
            MenuAction::OpenMicrophoneSettings => mic_access::open_settings(),
            MenuAction::OpenReport => self.open_report(),
            MenuAction::CheckForUpdates => {
                crate::updates::check_now(crate::updates::Asker::Report);
                self.open_report();
            }
            MenuAction::About => crate::about::show(self.mtm),
            MenuAction::OpenSettings => {
                self.look();
                // Which apps are on this Mac is looked at when the window is asked for.
                crate::apps::refresh();
                settings_window::show(self.mtm, self.settings_values(), |change| {
                    with_app(|app| app.on_settings_change(change));
                });
            }
            MenuAction::Quit => return true,
        }
        false
    }
}

/// Puts the app in the Dock, or takes it out. In the Dock it is an app like any other: its
/// icon opens the report (the delegate's reopen) and its menus show in the menu bar. Out of
/// it, it is the menu bar item alone.
fn show_in_dock(mtm: MainThreadMarker, on: bool) {
    let app = NSApplication::sharedApplication(mtm);
    let policy = if on { NSApplicationActivationPolicy::Regular } else { NSApplicationActivationPolicy::Accessory };
    if app.activationPolicy() == policy {
        return;
    }
    app.setActivationPolicy(policy);
    // Leaving the Dock puts the app's windows behind the others, the Settings window that
    // was just clicked among them: bring it back.
    #[allow(deprecated)] // An accessory app is not brought forward by the cooperative call.
    app.activateIgnoringOtherApps(true);
}

/// An accessory app shows no menu bar, but its main menu's key equivalents work while one
/// of its windows is key: close, minimize, quit, and copying text out of the report.
fn install_main_menu(mtm: MainThreadMarker, app: &NSApplication, target: &MainMenuTarget) {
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
    let ours = |title: &str, action: objc2::runtime::Sel, key: &str| {
        let item = entry(title, action, key);
        // SAFETY: the target implements the action and lives as long as the app.
        unsafe { item.setTarget(Some(target)) };
        item
    };
    let with = |item: Retained<NSMenuItem>, modifiers: NSEventModifierFlags| {
        item.setKeyEquivalentModifierMask(modifiers);
        item
    };
    add(
        "School of Voice",
        &[
            ours("About School of Voice", sel!(about:), ""),
            ours("Check for Updates…", sel!(checkForUpdates:), ""),
            NSMenuItem::separatorItem(mtm),
            ours("Settings…", sel!(openSettings:), ","),
            NSMenuItem::separatorItem(mtm),
            entry("Hide School of Voice", sel!(hide:), "h"),
            with(entry("Hide Others", sel!(hideOtherApplications:), "h"), NSEventModifierFlags::Command | NSEventModifierFlags::Option),
            entry("Show All", sel!(unhideAllApplications:), ""),
            NSMenuItem::separatorItem(mtm),
            entry("Quit School of Voice", sel!(terminate:), "q"),
        ],
    );
    // What the report window does from the keyboard, so that nothing in it needs a pointer;
    // each goes to it by its place in `Command::ALL`.
    let report_does = |title: &str, key: &str, command: crate::report_window::Command| {
        let item = ours(title, sel!(reportCommand:), key);
        item.setTag(crate::report_window::Command::ALL.iter().position(|each| *each == command).map_or(-1, |at| at as isize));
        item
    };
    use crate::report_window::Command;
    add("File", &[entry("Close", sel!(performClose:), "w")]);
    add(
        "Edit",
        &[
            entry("Cut", sel!(cut:), "x"),
            entry("Copy", sel!(copy:), "c"),
            entry("Paste", sel!(paste:), "v"),
            entry("Select All", sel!(selectAll:), "a"),
            NSMenuItem::separatorItem(mtm),
            report_does("Find…", "f", Command::Find),
        ],
    );
    add(
        "View",
        &[
            report_does("Back", "[", Command::Back),
            report_does("Forward", "]", Command::Forward),
            NSMenuItem::separatorItem(mtm),
            with(report_does("Earlier", "[", Command::Earlier), NSEventModifierFlags::Command | NSEventModifierFlags::Option),
            with(report_does("Later", "]", Command::Later), NSEventModifierFlags::Command | NSEventModifierFlags::Option),
            with(report_does("Latest", "l", Command::Latest), NSEventModifierFlags::Command | NSEventModifierFlags::Option),
            NSMenuItem::separatorItem(mtm),
            report_does("Make Text Bigger", "+", Command::LargerText),
            report_does("Make Text Smaller", "-", Command::SmallerText),
        ],
    );
    add(
        "Word",
        &[
            report_does("Hear It", "e", Command::HearIt),
            report_does("Record", "r", Command::Practise),
            NSMenuItem::separatorItem(mtm),
            report_does("Add Bookmark", "d", Command::Bookmark),
        ],
    );
    // In the Dock the menus show, and the window is what the app is for: a way back to it,
    // under the name in its title bar.
    let report = ours("School of Voice", sel!(openReport:), "0");
    add("Window", &[entry("Minimize", sel!(performMiniaturize:), "m"), NSMenuItem::separatorItem(mtm), report]);
    app.setMainMenu(Some(&bar));
}

/// When the nightly run starts, as the settings have it.
fn nightly_time() -> (u32, u32) {
    Db::open(&DataPaths::new(data_dir()).db())
        .and_then(|db| db.load_settings())
        .ok()
        .and_then(|settings| sov_core::settings::parse_clock(&settings.nightly_at))
        .unwrap_or((2, 0))
}

/// Starts the nightly run the next time the clock shows `at`, and again every day after at
/// the time the settings then have. The timer follows the clock on the wall: a Mac that
/// slept through the hour starts the run when it wakes. One that was off has no run for it: what
/// waits is for the next night or for **Score Now**, since a Mac that has just started has enough to
/// do for the person in front of it. Scheduling again (the hour was
/// changed) puts every earlier scheduling out of force. Main thread.
fn schedule_nightly(at: (u32, u32)) {
    let mine = NIGHTLY.get() + 1;
    NIGHTLY.set(mine);
    let when = crate::engines::next_run(chrono::Local::now(), at);
    let time = libc::timespec { tv_sec: when.timestamp() as libc::time_t, tv_nsec: 0 };
    // SAFETY: a valid timespec that lives through the call.
    let deadline = unsafe { dispatch2::DispatchTime::walltime(&time, 0) };
    tracing::info!(at = %when.format("%Y-%m-%d %H:%M"), "nightly run scheduled");
    let scheduled = DispatchQueue::main().after(deadline, move || {
        if NIGHTLY.get() == mine {
            run_nightly();
            schedule_nightly(nightly_time());
        }
    });
    if scheduled.is_err() {
        tracing::warn!("the nightly run could not be scheduled");
    }
}

/// The nightly run, on a thread of its own and at background priority. The log gets the
/// counts and nothing of what was said.
fn run_nightly() {
    let spawned = std::thread::Builder::new().name("nightly".into()).spawn(|| {
        // Asked before each clip, and before the first: it never stops the run, and holds
        // it while the person is speaking.
        let between_clips = || {
            crate::engines::wait_while_speaking();
            false
        };
        match crate::engines::run_nightly(true, false, &between_clips, &mut |_| {}) {
            Ok(summary) => {
                tracing::info!(
                    transcribed = summary.transcribed,
                    scored = summary.scored,
                    words = summary.words,
                    dropped = summary.dropped,
                    failed = summary.failed,
                    "nightly run"
                );
                // The night's words are in the history now: the copy follows, and a report
                // left open shows them.
                on_main(|app| {
                    app.copy_history();
                    crate::report_window::reload(app.mtm);
                });
            }
            Err(why) => tracing::info!("nightly run not done: {why}"),
        }
    });
    if let Err(err) = spawned {
        tracing::warn!("the nightly thread did not start: {err}");
    }
}

/// The microphones the Mac has now, for the Settings window.
fn microphones() -> Vec<Microphone> {
    input_devices()
        .unwrap_or_default()
        .into_iter()
        .map(|device| Microphone { id: device.id, name: device.name, is_default: device.is_default })
        .collect()
}

fn ask_for_microphone() {
    mic_access::request(|granted| {
        tracing::info!(granted, "microphone access answered");
        microphone_answered();
    });
}

/// What an app is to the capture from now on, chosen on a day's page beside an app that
/// was not recorded: kept as a choice made in Settings is.
pub fn choose_app(bundle_id: String, role: sov_core::policy::Role) {
    on_main(move |app| app.on_settings_change(Change::App(bundle_id, role)));
}

/// Has the person's side of meetings recorded or no longer, asked for from the first
/// report's setup.
pub fn record_meetings(on: bool) {
    on_main(move |app| app.on_settings_change(Change::Meetings(on)));
}

/// Has macOS open the app at login or no longer, asked for from the first report's setup:
/// the Settings window and the report say what came of it.
pub fn open_at_login(on: bool) {
    on_main(move |app| {
        app.login = login_item::set(on);
        tracing::info!(now = ?app.login, "opening at login was asked for in the setup");
        settings_window::apply(app.settings_values());
        crate::report_window::reload(app.mtm);
    });
}

/// macOS has the person's answer about the microphone: the menu and an open report say what
/// it is. From any thread.
pub fn microphone_answered() {
    on_main(|app| {
        app.state.mic_access = mic_access::status();
        // What is being said right now is recorded from here: the service looks again.
        app.change_settings(|_| {});
        app.refresh();
        crate::report_window::reload(app.mtm);
    });
}

/// Whether the microphone a person opened to practise is open, for the menu to say so and for
/// what must wait.
pub fn practising(now: bool) {
    on_main(move |app| {
        if app.state.practising != now {
            app.state.practising = now;
            app.tell_speaking();
            app.refresh();
        }
    });
}

/// The capture's state by its kind alone, for the log.
fn status_kind(status: &capture::Status) -> &'static str {
    match status {
        capture::Status::Idle => "idle",
        capture::Status::Recording { .. } => "recording",
        capture::Status::Paused { .. } => "paused",
        capture::Status::Meeting { .. } => "a meeting",
        capture::Status::Blocked { .. } => "blocked",
        capture::Status::Speakers { .. } => "a meeting on speakers",
    }
}

fn taken_by(name: &str) -> String {
    format!("The microphone was closed: {name} took it.")
}

/// The app that is on a call now, by its name, where one is that has the microphone for nothing
/// else: a microphone opened to practise would hear the call too.
pub fn on_a_call() -> Option<String> {
    with_app(|app| app.calls.iter().find(|id| sov_core::policy::is_call_app(id)).map(|id| app_name(id))).flatten()
}

/// Why the microphone of the practice is closed as `status` begins, in words for its page.
/// `None`: it stays open.
fn practice_ends(status: &capture::Status, name_of: impl Fn(&str) -> String) -> Option<String> {
    match status {
        capture::Status::Paused { .. } => Some("The microphone was closed: School of Voice is paused.".to_owned()),
        capture::Status::Blocked { by } | capture::Status::Speakers { by } | capture::Status::Meeting { app: by } => {
            Some(taken_by(&name_of(by)))
        }
        capture::Status::Idle | capture::Status::Recording { .. } => None,
    }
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

/// Removes what is older than the retention, once, where no capture service will.
fn purge_once(paths: &DataPaths) {
    let purged = Db::open(&paths.db()).and_then(|db| {
        let days = db.load_settings()?.retention_days;
        sov_core::retention::purge(&db, paths, now_ms(), days)
    });
    if let Err(err) = purged {
        tracing::warn!("old clips could not be removed: {err}");
    }
}

/// The lock that keeps a second copy from recording the same dictation twice.
pub fn lock(paths: &DataPaths) -> Option<File> {
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .open(paths.root().join(crate::updates::LOCK_FILE))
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
    // An accessory until the settings are read: the menu bar item alone, or in the Dock too.
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    let delegate = AppDelegate::new(mtm);
    app.setDelegate(Some(objc2::runtime::ProtocolObject::from_ref(&*delegate)));
    let main_menu_target = MainMenuTarget::new(mtm);
    install_main_menu(mtm, &app, &main_menu_target);
    DELEGATE.with(|slot| *slot.borrow_mut() = Some(delegate));

    let mut state = MenuState { mic_access: mic_access::status(), ..MenuState::default() };
    let capture = MacMicActivity::new().map_err(sov_core::Error::from).and_then(|mic| {
        capture::spawn(Deps {
            paths: paths.clone(),
            mic: Arc::new(mic),
            frontmost: Arc::new(MacFrontmost),
            audio: Box::new(|| Box::new(CpalCapture::new())),
            events: Box::new(|event| on_main(move |app| app.on_event(event))),
            may_open: Box::new(|| mic_access::status() != MicAccess::NotAsked),
        })
    });
    let capture = match capture {
        Ok(capture) => Some(capture),
        Err(err) => {
            tracing::error!("the capture service did not start: {err}");
            state.problem = Some(format!("School of Voice cannot watch the microphone: {err}"));
            // The service is what purges: what is due to go goes all the same.
            purge_once(&paths);
            None
        }
    };

    let settings = Db::open(&paths.db()).and_then(|db| db.load_settings()).unwrap_or_default();
    state.in_dock = settings.show_in_dock;
    crate::history_copy::keep(settings.history_copy);
    let mut this = App {
        mtm,
        status_item: StatusItem::new(mtm),
        state,
        calls: Vec::new(),
        capture,
        settings,
        sound: None,
        microphones: Vec::new(),
        install: Install::Idle,
        drive: crate::history_copy::drive(),
        login: Login::default(),
        paths,
        _lock: lock,
    };
    show_in_dock(mtm, this.settings.show_in_dock);
    this.refresh();
    let quiet = std::env::var_os(NO_PROMPT).is_some();
    // A copy that quit to be replaced from a click in its window: the person gets it back.
    let reopen = crate::updates::launched();
    let setup_is_due = !quiet && this.setup_is_due();
    // With the setup still to do, the window says what is recorded and has the button that
    // asks: macOS's question is not to come before anyone has said what it is for.
    let ask = this.state.mic_access == MicAccess::NotAsked && !quiet && !setup_is_due;
    let update_engines = !quiet && crate::report_model::updates_engines_at_launch(crate::engines::missing(&this.settings));
    // The app is up: the lock says so to a helper that put this version in.
    crate::updates::say_running(&this._lock);
    APP.with(|slot| *slot.borrow_mut() = Some(this));

    status_item::set_action_handler(move |action| {
        if with_app(|app| app.on_action(action)) == Some(true) {
            NSApplication::sharedApplication(mtm).terminate(None);
        }
    });
    if ask {
        ask_for_microphone();
    }
    if setup_is_due || reopen {
        // Once the run loop is going: a window ordered front before it is not brought forward.
        on_main(move |app| {
            if reopen {
                tracing::info!("opened again after an update: the window opens as it was left");
            } else {
                tracing::info!("the setup is not done: the window opens with it");
            }
            app.show_report(false);
        });
    }
    // A version of the app comes with the engines it pins. The person who put this version
    // in (a click on its update, or by hand) asked for all of it, so engines an earlier
    // version installed are brought up to date now, without a second question.
    if update_engines {
        on_main(|app| {
            tracing::info!("the engines are an earlier version's: bringing them up to date");
            app.install_engines();
        });
    }
    schedule_nightly(nightly_time());
    // Once, at the start: the days scored before there was a history join it, then the
    // copy (when one is kept) and the history are brought to the same state.
    let started = std::thread::Builder::new().name("history".into()).spawn(|| {
        crate::history_copy::catch_up();
        on_main(|app| app.copy_history());
    });
    if let Err(err) = started {
        tracing::warn!("the history thread did not start: {err}");
    }

    app.run();
    // Kept to here: the main menu's Settings entry calls it.
    drop(main_menu_target);
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_and_a_pause_close_the_microphone_of_the_practice_and_dictation_does_not() {
        let why = |status: capture::Status| practice_ends(&status, |id| format!("<{id}>"));
        // The call case: what a person opened to practise hears the room too.
        let call = "The microphone was closed: <x> took it.";
        assert_eq!(why(capture::Status::Blocked { by: "x".into() }).as_deref(), Some(call));
        assert_eq!(why(capture::Status::Speakers { by: "x".into() }).as_deref(), Some(call));
        assert_eq!(why(capture::Status::Meeting { app: "x".into() }).as_deref(), Some(call));
        assert!(why(capture::Status::Paused { until: None }).is_some_and(|why| why.ends_with("paused.")));
        assert_eq!((why(capture::Status::Idle), why(capture::Status::Recording { app: Some("x".into()) })), (None, None));
    }

    #[test]
    fn the_log_names_no_app_a_person_was_in() {
        let app = || "com.example.Calls".to_owned();
        for status in [capture::Status::Recording { app: Some(app()) }, capture::Status::Meeting { app: app() }, capture::Status::Blocked { by: app() }, capture::Status::Speakers { by: app() }] {
            assert!(!status_kind(&status).contains("example"));
        }
    }
}
