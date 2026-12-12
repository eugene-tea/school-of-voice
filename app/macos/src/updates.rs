//! A newer version: asking whether one is out, saying so in the window, and putting it in.
//!
//! The asking, the download, the proof that the new app is the same developer's and the swap
//! are the crate's (`mac-app-updater`, shared with Stage Manager). What is the app's own is
//! when and where:
//!
//! - **Asked when the window is opened**, at most once a day, and when the menu's Check for
//!   Updates is chosen. Never on a timer and never while the app only records: a person who
//!   does not open the window is told nothing and nothing is asked for them.
//! - **Said at the foot of the window's sidebar**, with one button. No alert comes up.
//! - **Put in on a click, and never under a recording.** A version that is ready while the
//!   person is being recorded waits for the recording to end.

use std::cell::RefCell;
use std::io::Write as _;
use std::time::Duration;

use mac_app_updater::release::{self, Outcome, Release};
use mac_app_updater::updater::{self, PrepareError, Prepared};
use mac_app_updater::{App, Running, check};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSWorkspace};
use objc2_foundation::{NSString, NSURL};
use sov_platform_macos::data_dir;

/// Who this app is to the crate.
static APP: App = App {
    name: "School of Voice",
    repo: "eugene-tea/school-of-voice",
    disk_image: "School-of-Voice.dmg",
    executable: "school-of-voice",
    version: env!("CARGO_PKG_VERSION"),
    env_prefix: "SCHOOL_OF_VOICE_",
    state_dir: data_dir,
    running,
};

/// The lock of the one running copy, which also says who holds it ([`say_running`]).
pub const LOCK_FILE: &str = ".lock";
/// When GitHub was last asked, in seconds since 1970.
const CHECKED_FILE: &str = ".update-checked";
/// Left by a copy that quits to be replaced: the new version opens the window the person
/// was in when they clicked.
const REOPEN_FILE: &str = ".reopen-window";

/// Before anything else of the crate's: the app and its helper both start here.
pub fn init() {
    mac_app_updater::set_app(&APP);
}

/// What there is to say about a newer version.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Update {
    /// Nothing.
    #[default]
    Quiet,
    /// The person asked, and GitHub has not answered yet.
    Checking,
    /// The person asked, and nothing is newer.
    Newest,
    /// The person asked, and no answer came.
    NoAnswer,
    /// `installs`: this copy can replace itself. One that cannot (it runs from a folder it
    /// may not write, or is a build of someone's own) offers the download.
    Available { version: String, installs: bool },
    Downloading { version: String },
    /// Downloaded and proven; the person is being recorded.
    Waiting { version: String },
    NotInstalled { version: String, why: String, installs: bool },
    /// What the helper left when a version did not go in.
    Note(String),
}

/// What the button under the line does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateAction {
    /// Downloads the version, proves it and puts it in.
    Install,
    /// Opens the version's download in the browser.
    Download,
}

/// The line at the foot of the sidebar, and its button when it has one.
pub fn line(update: &Update) -> (String, Option<(&'static str, UpdateAction)>) {
    let button = |installs: bool| {
        Some(if installs { ("Update", UpdateAction::Install) } else { ("Download", UpdateAction::Download) })
    };
    match update {
        Update::Quiet => (String::new(), None),
        Update::Checking => ("Checking for a newer version…".into(), None),
        Update::Newest => (format!("Version {} is the newest.", APP.version), None),
        Update::NoAnswer => ("Could not check for a newer version.".into(), None),
        Update::Available { version, installs } => (format!("Version {version} is available."), button(*installs)),
        Update::Downloading { version } => (format!("Downloading version {version}…"), None),
        Update::Waiting { version } => (format!("Version {version} goes in when the recording ends."), None),
        Update::NotInstalled { version, why, installs } => {
            (format!("Version {version} was not installed: {}", sentence(why)), button(*installs))
        }
        Update::Note(text) => (text.clone(), None),
    }
}

/// A reason as a sentence: the crate's reasons start small and have no full stop.
fn sentence(why: &str) -> String {
    let why = why.trim();
    if why.ends_with(['.', '!', '?']) { why.to_owned() } else { format!("{why}.") }
}

/// Whether the window's opening asks GitHub: the person has it on, nothing is known or
/// under way, and a day has passed since the last answer.
pub fn asks(enabled: bool, update: &Update, asking: bool, last: Option<u64>, now: u64) -> bool {
    enabled && *update == Update::Quiet && !asking && release::due(last, now)
}

/// What the lock file says of the copy that holds it: its process and its version.
pub fn parse_running(text: &str) -> Option<Running> {
    let mut words = text.split_whitespace();
    let pid = words.next()?.parse().ok()?;
    let version = words.next()?.to_owned();
    Some(Running { pid, version })
}

#[derive(Default)]
struct Run {
    update: Update,
    /// The release the line is about.
    release: Option<Release>,
    /// The verified copy, while it waits for a recording to end.
    prepared: Option<Prepared>,
    /// GitHub is being asked.
    asking: bool,
    /// The person asked: the answer is said whatever it is.
    asked: bool,
    recording: bool,
    /// The helper's note was on screen once.
    note_shown: bool,
}

thread_local! {
    static RUN: RefCell<Run> = RefCell::new(Run::default());
}

fn with<R>(f: impl FnOnce(&mut Run) -> R) -> R {
    RUN.with(|run| f(&mut run.borrow_mut()))
}

/// Sets what there is to say, and has an open window say it.
fn set(update: Update) {
    with(|run| run.update = update);
    crate::report_window::update_changed();
}

/// What there is to say now.
pub fn state() -> Update {
    with(|run| run.update.clone())
}

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_secs())
}

fn last_checked() -> Option<u64> {
    std::fs::read_to_string(data_dir().join(CHECKED_FILE)).ok()?.trim().parse().ok()
}

fn checked_now() {
    if let Err(err) = std::fs::write(data_dir().join(CHECKED_FILE), now_secs().to_string()) {
        tracing::warn!("the time of the update check was not kept: {err}");
    }
}

/// The app's answer to the helper that asks who runs: the copy that holds the lock, while
/// its process is alive.
fn running(_wait: Duration) -> Option<Running> {
    let running = parse_running(&std::fs::read_to_string(data_dir().join(LOCK_FILE)).ok()?)?;
    let pid = i32::try_from(running.pid).ok()?;
    // SAFETY: signal 0 only asks whether the process exists.
    (unsafe { libc::kill(pid, 0) } == 0).then_some(running)
}

/// Writes who holds the lock into it, once the app is up: the helper that put this version
/// in reads it to know that the version runs.
pub fn say_running(mut lock: &std::fs::File) {
    let written = lock.set_len(0).and_then(|()| writeln!(lock, "{} {}", std::process::id(), APP.version));
    if let Err(err) = written {
        tracing::warn!("the lock does not say who holds it: {err}");
    }
}

/// At the app's start: what an earlier update left is cleared away, and the helper's note,
/// if it left one, is kept for the window. Says whether the window is to open: the copy
/// before this one quit to be replaced, from a click in its window.
pub fn launched() -> bool {
    updater::clean_stale_work(false, |found| tracing::debug!(?found, "looked for what an earlier update left"));
    if let Some(note) = updater::take_note() {
        tracing::warn!("an update did not go in: {note}");
        with(|run| run.update = Update::Note(note));
    }
    std::fs::remove_file(data_dir().join(REOPEN_FILE)).is_ok()
}

/// The window was opened or brought forward by the person. What was only an answer to
/// them goes; GitHub is asked when that is due ([`asks`]).
pub fn window_opened(enabled: bool) {
    let ask = with(|run| {
        match run.update {
            Update::Newest | Update::NoAnswer => run.update = Update::Quiet,
            Update::Note(_) if run.note_shown => run.update = Update::Quiet,
            Update::Note(_) => run.note_shown = true,
            _ => {}
        }
        let ask = asks(enabled, &run.update, run.asking, last_checked(), now_secs());
        run.asking |= ask;
        ask
    });
    if ask {
        tracing::info!("asking GitHub for the newest version");
        check::check(answered);
    }
}

/// The menu's Check for Updates: asks now, and the window says what came of it, whatever
/// that is. A question already on its way is the one that gets answered.
pub fn check_now() {
    let ask = with(|run| {
        if matches!(run.update, Update::Downloading { .. } | Update::Waiting { .. }) {
            return None;
        }
        run.asked = true;
        Some(!std::mem::replace(&mut run.asking, true))
    });
    let Some(ask) = ask else { return };
    set(Update::Checking);
    if ask {
        tracing::info!("asking GitHub for the newest version, as asked");
        check::check(answered);
    }
}

/// GitHub's answer. Nothing newer is said only to a person who asked; no answer is taken
/// as the day's unless they asked, and may ask again.
fn answered(outcome: Outcome) {
    let asked = with(|run| {
        run.asking = false;
        std::mem::take(&mut run.asked)
    });
    match outcome {
        Outcome::Available(release) => offer(release),
        Outcome::UpToDate => {
            checked_now();
            if asked {
                set(Update::Newest);
            }
        }
        Outcome::Failed(why) => {
            tracing::info!("the update check got no answer: {why}");
            if asked {
                set(Update::NoAnswer);
            } else {
                checked_now();
            }
        }
    }
}

/// A newer release is out: the line says so once it is known whether this copy can put it
/// in itself, which takes a look at its own signature.
fn offer(release: Release) {
    tracing::info!(version = %release.version, "a newer version is out");
    let spawned = std::thread::Builder::new().name("update-offer".into()).spawn(move || {
        let installs = updater::can_install().is_ok();
        dispatch2::DispatchQueue::main().exec_async(move || {
            let version = release.version.to_string();
            with(|run| run.release = Some(release));
            set(Update::Available { version, installs });
        });
    });
    if let Err(err) = spawned {
        tracing::warn!("the offer of the update did not start: {err}");
    }
}

/// The button under the line was clicked.
pub fn act() {
    match line(&state()).1 {
        Some((_, UpdateAction::Install)) => install(),
        Some((_, UpdateAction::Download)) => download(),
        None => {}
    }
}

/// Opens the release's disk image, or its page, in the browser.
fn download() {
    let Some(url) = with(|run| run.release.as_ref().map(|release| release.download_url().to_owned())) else { return };
    if let Some(url) = NSURL::URLWithString(&NSString::from_str(&url)) {
        NSWorkspace::sharedWorkspace().openURL(&url);
    }
}

fn install() {
    let Some(release) = with(|run| run.release.clone()) else { return };
    let version = release.version.to_string();
    set(Update::Downloading { version: version.clone() });
    updater::prepare(release, move |result| match result {
        Ok(prepared) => {
            let recording = with(|run| {
                run.prepared = Some(prepared);
                run.recording
            });
            if recording {
                set(Update::Waiting { version });
            } else {
                put_in();
            }
        }
        Err(PrepareError::Manual(refusal, disk_image)) => {
            updater::open_disk_image(&disk_image);
            set(Update::NotInstalled { version, why: refusal.sentence(), installs: false });
        }
        Err(PrepareError::Failed(why)) => set(Update::NotInstalled { version, why, installs: true }),
    });
}

/// Whether the person is being recorded. A version that waited for the end goes in then.
pub fn recording(now: bool) {
    let ready = with(|run| {
        run.recording = now;
        !now && run.prepared.is_some()
    });
    if ready {
        put_in();
    }
}

/// Quits for the helper to put the verified copy in and open it.
fn put_in() {
    let Some(prepared) = with(|run| run.prepared.take()) else { return };
    tracing::info!(version = %prepared.version, "quitting for the update to go in");
    if let Err(err) = std::fs::write(data_dir().join(REOPEN_FILE), "") {
        tracing::warn!("the new version will not open the window: {err}");
    }
    updater::hand_off(&prepared, true);
    // A moment later: this may be running inside the app's own handling of an event, and
    // the quit takes the capture service down through the same state.
    dispatch2::DispatchQueue::main().exec_async(|| {
        if let Some(mtm) = MainThreadMarker::new() {
            NSApplication::sharedApplication(mtm).terminate(None);
        }
    });
}

/// The last thing before the process ends: the helper starts, when a quit was made for one.
pub fn leaving() {
    updater::launch_pending_helper();
}

/// The helper: this executable started by the copy that quit, with the crate's words.
pub fn helper(words: &[String]) -> std::process::ExitCode {
    crate::log::to_file(sov_platform_macos::log_dir());
    updater::run_helper(words)
}

/// For a picture of the window: the line as it is with `version` out.
pub fn pretend(version: &str) {
    with(|run| run.update = Update::Available { version: version.to_owned(), installs: true });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_says_what_is_out_and_offers_one_thing() {
        assert_eq!(line(&Update::Quiet), (String::new(), None));
        let out = |installs| Update::Available { version: "0.2.0".into(), installs };
        assert_eq!(line(&out(true)), ("Version 0.2.0 is available.".into(), Some(("Update", UpdateAction::Install))));
        // A copy that cannot replace itself offers the download.
        assert_eq!(line(&out(false)).1, Some(("Download", UpdateAction::Download)));
        // Nothing to click while it is under way.
        assert_eq!(line(&Update::Downloading { version: "0.2.0".into() }), ("Downloading version 0.2.0…".into(), None));
        assert_eq!(
            line(&Update::Waiting { version: "0.2.0".into() }),
            ("Version 0.2.0 goes in when the recording ends.".into(), None)
        );
        // What went wrong is a sentence, and the click can be made again.
        let failed = Update::NotInstalled { version: "0.2.0".into(), why: "GitHub answered HTTP 503".into(), installs: true };
        assert_eq!(
            line(&failed),
            ("Version 0.2.0 was not installed: GitHub answered HTTP 503.".into(), Some(("Update", UpdateAction::Install)))
        );
        assert!(line(&Update::Newest).0.contains(env!("CARGO_PKG_VERSION")));
        assert_eq!(line(&Update::Note("It stayed.".into())), ("It stayed.".into(), None));
    }

    #[test]
    fn the_window_asks_once_a_day_and_only_when_it_is_on() {
        let day = release::AUTO_INTERVAL_SECS;
        assert!(asks(true, &Update::Quiet, false, None, 1_000), "never asked");
        assert!(asks(true, &Update::Quiet, false, Some(1_000), 1_000 + day));
        assert!(!asks(true, &Update::Quiet, false, Some(1_000), 1_000 + day - 1), "asked today");
        assert!(!asks(false, &Update::Quiet, false, None, 1_000), "turned off in Settings");
        assert!(!asks(true, &Update::Quiet, true, None, 1_000), "an answer is on its way");
        let known = Update::Available { version: "0.2.0".into(), installs: true };
        assert!(!asks(true, &known, false, None, 1_000), "what is out is known");
    }

    #[test]
    fn the_lock_says_who_holds_it() {
        assert_eq!(parse_running("4242 0.2.0\n"), Some(Running { pid: 4242, version: "0.2.0".into() }));
        assert_eq!(parse_running(""), None, "a lock of a copy from before it said so");
        assert_eq!(parse_running("soon 0.2.0"), None);
        assert_eq!(parse_running("4242"), None);
    }
}
