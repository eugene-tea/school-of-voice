//! A newer version: asking whether one is out, saying so in the window, and putting it in.
//!
//! The asking, the download, the proof that the new app is the same developer's and the swap
//! are the crate's (`mac-app-updater`, shared with Stage Manager). What is the app's own is
//! when and where:
//!
//! - **Asked when the window is opened**, at most once a day, and when the menu's Check for
//!   Updates is chosen. Never on a timer and never while the app only records: a person who
//!   does not open the window is told nothing and nothing is asked for them.
//! - **Said in a sheet on that window**, as Stage Manager says it: the standard alert, with
//!   Install and Relaunch, Later and Skip This Version. What goes on meanwhile (the
//!   download, the wait for a recording to end) is a line at the foot of the sidebar.
//! - **Put in on a click, and never under a recording.** A version that is ready while the
//!   person is being recorded waits for the recording to end.

use std::cell::RefCell;
use std::io::Write as _;
use std::time::Duration;

use mac_app_updater::install::Refusal;
use mac_app_updater::release::{self, Outcome, Release};
use mac_app_updater::updater::{self, PrepareError, Prepared};
use mac_app_updater::{App, Running, check};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSWorkspace};
use objc2_foundation::{NSString, NSURL};
use sov_platform_macos::data_dir;

use crate::alert::{self, AlertSpec};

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
/// The version a person chose to skip: the window's own asking says nothing of it or older.
const SKIPPED_FILE: &str = ".update-skipped";
/// One alert about updates at a time: a newer one takes the place of the one before.
const KEY: &str = "update";
/// Left by a copy that quits to be replaced: the new version opens the window the person
/// was in when they clicked.
const REOPEN_FILE: &str = ".reopen-window";

/// Before anything else of the crate's: the app and its helper both start here.
pub fn init() {
    mac_app_updater::set_app(&APP);
}

/// What goes on about a newer version, said at the foot of the sidebar while it does.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Update {
    /// Nothing.
    #[default]
    Quiet,
    /// The person asked, and GitHub has not answered yet.
    Checking,
    Downloading { version: String },
    /// Downloaded and proven; the person is being recorded.
    Waiting { version: String },
}

/// The line at the foot of the sidebar.
pub fn line(update: &Update) -> String {
    match update {
        Update::Quiet => String::new(),
        Update::Checking => "Checking for updates…".into(),
        Update::Downloading { version } => format!("Downloading version {version}…"),
        Update::Waiting { version } => format!("Version {version} goes in when the recording ends."),
    }
}

/// What installing does, after the versions: the app is gone for a moment.
const INSTALL_SENTENCE: &str = "School of Voice quits, and opens again as the new version.";

/// The alert that offers `release`: Install and Relaunch when this copy can replace itself
/// (`install` is `Ok`), else Download with the reason. Later answers Escape.
pub fn offer_spec(release: &Release, install: Result<(), &Refusal>) -> AlertSpec {
    let why = install.err().map(Refusal::sentence);
    let (title, text) = release::available_text(release, &release::current(), why.as_deref().map_or(Ok(INSTALL_SENTENCE), Err));
    let first = if install.is_ok() { "Install and Relaunch" } else { "Download" };
    AlertSpec {
        key: KEY,
        title,
        text,
        buttons: vec![first.into(), "Later".into(), "Skip This Version".into()],
        cancel: Some(1),
        warning: false,
        destructive: None,
        activate: true,
    }
}

fn told(title: String, text: String, warning: bool) -> AlertSpec {
    AlertSpec { key: KEY, title, text, buttons: vec!["OK".into()], cancel: Some(0), warning, destructive: None, activate: true }
}

/// The answer to a person who asked, when nothing is newer.
pub fn newest_spec() -> AlertSpec {
    let (title, text) = release::up_to_date_text(&release::current());
    told(title, text, false)
}

/// The answer to a person who asked, when GitHub gave none.
pub fn no_answer_spec() -> AlertSpec {
    told(
        "School of Voice can’t check for updates right now".into(),
        "Check your internet connection and try again later.".into(),
        false,
    )
}

/// The alert when a download or its proof failed: Download or OK, and never Skip This
/// Version, since what failed may be the network and must not silence the release.
pub fn failed_spec(version: &str, why: &str) -> AlertSpec {
    let mut why = why.trim().trim_end_matches('.').to_owned();
    if let Some(first) = why.get(..1) {
        why = first.to_uppercase() + &why[1..];
    }
    AlertSpec {
        key: KEY,
        title: format!("School of Voice {version} couldn’t be installed"),
        text: format!(
            "{why}. Nothing was changed: you still have School of Voice {}. You can download the new version from \
             GitHub instead.",
            release::current()
        ),
        buttons: vec!["Download".into(), "OK".into()],
        cancel: Some(1),
        warning: true,
        destructive: None,
        activate: true,
    }
}

/// The alert when the version was proven and this copy may not put it in: its disk image
/// is open in the Finder.
pub fn by_hand_spec(version: &str, refusal: &Refusal) -> AlertSpec {
    told(format!("Install School of Voice {version} from the disk image"), refusal.sentence(), false)
}

/// What the helper left when a version did not go in.
pub fn note_spec(note: String) -> AlertSpec {
    told("The update wasn’t installed".into(), note, true)
}

/// Whether the window's opening asks GitHub: the person has it on, nothing is under way,
/// and a day has passed since the last answer.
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
    /// The verified copy, while it waits for a recording to end.
    prepared: Option<Prepared>,
    /// GitHub is being asked.
    asking: bool,
    /// The person asked: the answer is said whatever it is.
    asked: bool,
    recording: bool,
    /// What the helper left, until a window is there to say it in.
    note: Option<String>,
}

thread_local! {
    static RUN: RefCell<Run> = RefCell::new(Run::default());
}

fn with<R>(f: impl FnOnce(&mut Run) -> R) -> R {
    RUN.with(|run| f(&mut run.borrow_mut()))
}

/// Sets what goes on, and has an open window say it.
fn set(update: Update) {
    with(|run| run.update = update);
    crate::report_window::update_changed();
}

/// What goes on now.
pub fn state() -> Update {
    with(|run| run.update.clone())
}

/// Shows an alert on the window, or by itself when the window is gone.
fn present(spec: AlertSpec, on_button: impl Fn(usize) + 'static) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    alert::present(mtm, spec, crate::report_window::window().as_deref(), on_button);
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

fn skipped() -> Option<String> {
    std::fs::read_to_string(data_dir().join(SKIPPED_FILE)).ok().map(|version| version.trim().to_owned())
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
        with(|run| run.note = Some(note));
    }
    std::fs::remove_file(data_dir().join(REOPEN_FILE)).is_ok()
}

/// The window was opened or brought forward, by the person (`asked`) or by the app. A note
/// the helper left is said now. A person's opening asks GitHub when that is due ([`asks`]).
pub fn window_opened(asked: bool, enabled: bool) {
    if let Some(note) = with(|run| run.note.take()) {
        present(note_spec(note), |_| {});
        return;
    }
    let ask = asked
        && with(|run| {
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
        if run.update != Update::Quiet && run.update != Update::Checking {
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

/// GitHub's answer. Nothing newer is said only to a person who asked, and so is a version
/// they chose to skip; no answer is taken as the day's unless they asked, and may ask again.
fn answered(outcome: Outcome) {
    let asked = with(|run| {
        run.asking = false;
        std::mem::take(&mut run.asked)
    });
    if state() == Update::Checking {
        set(Update::Quiet);
    }
    match outcome {
        Outcome::Available(release) if asked || release::worth_telling(&release, skipped().as_deref()) => offer(release),
        Outcome::Available(_) | Outcome::UpToDate => {
            checked_now();
            if asked {
                present(newest_spec(), |_| {});
            }
        }
        Outcome::Failed(why) => {
            tracing::info!("the update check got no answer: {why}");
            if asked {
                present(no_answer_spec(), |_| {});
            } else {
                checked_now();
            }
        }
    }
}

/// A newer release is out: offered once it is known whether this copy can put it in
/// itself, which takes a look at its own signature.
fn offer(release: Release) {
    tracing::info!(version = %release.version, "a newer version is out");
    let spawned = std::thread::Builder::new().name("update-offer".into()).spawn(move || {
        let install = updater::can_install().map(|_| ());
        dispatch2::DispatchQueue::main().exec_async(move || {
            // A copy that cannot write its folder can still prove the version and open its
            // disk image; any other refusal leaves the download in the browser.
            let verifiable = install.as_ref().map_or_else(Refusal::opens_disk_image, |()| true);
            present(offer_spec(&release, install.as_ref().copied()), move |button| {
                // Whatever the answer, it is the day's: asked again tomorrow at the earliest.
                checked_now();
                match button {
                    0 if verifiable => install_release(release.clone()),
                    0 => open(release.download_url()),
                    2 => skip(&release),
                    _ => {}
                }
            });
        });
    });
    if let Err(err) = spawned {
        tracing::warn!("the offer of the update did not start: {err}");
    }
}

/// Skip This Version: the window's own asking says nothing of this version or an older one.
fn skip(release: &Release) {
    tracing::info!(version = %release.version, "this version is skipped");
    if let Err(err) = std::fs::write(data_dir().join(SKIPPED_FILE), release.version.to_string()) {
        tracing::warn!("the skipped version was not kept: {err}");
    }
}

/// Opens a page or a download of the release in the browser.
fn open(url: &str) {
    if let Some(url) = NSURL::URLWithString(&NSString::from_str(url)) {
        NSWorkspace::sharedWorkspace().openURL(&url);
    }
}

fn install_release(release: Release) {
    let version = release.version.to_string();
    set(Update::Downloading { version: version.clone() });
    let page = release.download_url().to_owned();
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
            set(Update::Quiet);
            updater::open_disk_image(&disk_image);
            present(by_hand_spec(&version, &refusal), |_| {});
        }
        Err(PrepareError::Failed(why)) => {
            set(Update::Quiet);
            present(failed_spec(&version, &why), move |button| {
                if button == 0 {
                    open(&page);
                }
            });
        }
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

/// For a picture of an alert: `which` of them, as it would show.
pub fn example(which: &str) -> Option<AlertSpec> {
    let release = release::parse_release(
        r###"{"tag_name": "v9.9.0", "body": "- The day's page opens on the hour you spoke most\n- Check for Updates in the menu"}"###,
    )
    .ok()?;
    Some(match which {
        "update" => offer_spec(&release, Ok(())),
        "download" => offer_spec(&release, Err(&Refusal::NotDeveloperId)),
        "newest" => newest_spec(),
        "unreachable" => no_answer_spec(),
        "failed" => failed_spec("9.9.0", "GitHub answered HTTP 503"),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release() -> Release {
        init();
        release::parse_release(r#"{"tag_name": "v9.9.0", "body": "- Fewer words"}"#).expect("a release")
    }

    #[test]
    fn the_foot_says_only_what_goes_on() {
        assert_eq!(line(&Update::Quiet), "");
        assert_eq!(line(&Update::Checking), "Checking for updates…");
        assert_eq!(line(&Update::Downloading { version: "0.2.0".into() }), "Downloading version 0.2.0…");
        assert_eq!(line(&Update::Waiting { version: "0.2.0".into() }), "Version 0.2.0 goes in when the recording ends.");
    }

    #[test]
    fn a_newer_version_is_offered_with_three_answers() {
        let spec = offer_spec(&release(), Ok(()));
        assert_eq!(spec.title, "A new version of School of Voice is available");
        assert!(spec.text.starts_with(&format!("School of Voice 9.9.0 is available — you have {}.", env!("CARGO_PKG_VERSION"))));
        assert!(spec.text.contains("quits, and opens again"), "{}", spec.text);
        assert!(spec.text.ends_with("• Fewer words"), "the release's notes follow");
        assert_eq!(spec.buttons, ["Install and Relaunch", "Later", "Skip This Version"]);
        assert_eq!(spec.cancel, Some(1), "Escape, and a window closed under it, are Later");
        // A copy that cannot replace itself says why and offers the download.
        let other = offer_spec(&release(), Err(&Refusal::NotDeveloperId));
        assert_eq!(other.buttons[0], "Download");
        assert!(other.text.contains("can't install updates itself"), "{}", other.text);
    }

    #[test]
    fn a_failure_is_a_sentence_and_never_offers_to_skip() {
        init();
        let spec = failed_spec("9.9.0", "the disk image is too large.");
        assert_eq!(spec.title, "School of Voice 9.9.0 couldn’t be installed");
        assert!(spec.text.starts_with("The disk image is too large. Nothing was changed"), "{}", spec.text);
        assert_eq!(spec.buttons, ["Download", "OK"]);
        assert!(spec.warning);
        assert_eq!(newest_spec().buttons, ["OK"]);
        assert_eq!(no_answer_spec().buttons, ["OK"]);
    }

    #[test]
    fn the_window_asks_once_a_day_and_only_when_it_is_on() {
        let day = release::AUTO_INTERVAL_SECS;
        assert!(asks(true, &Update::Quiet, false, None, 1_000), "never asked");
        assert!(asks(true, &Update::Quiet, false, Some(1_000), 1_000 + day));
        assert!(!asks(true, &Update::Quiet, false, Some(1_000), 1_000 + day - 1), "asked today");
        assert!(!asks(false, &Update::Quiet, false, None, 1_000), "turned off in Settings");
        assert!(!asks(true, &Update::Quiet, true, None, 1_000), "an answer is on its way");
        let busy = Update::Downloading { version: "0.2.0".into() };
        assert!(!asks(true, &busy, false, None, 1_000), "a version is on its way in");
    }

    #[test]
    fn the_lock_says_who_holds_it() {
        assert_eq!(parse_running("4242 0.2.0\n"), Some(Running { pid: 4242, version: "0.2.0".into() }));
        assert_eq!(parse_running(""), None, "a lock of a copy from before it said so");
        assert_eq!(parse_running("soon 0.2.0"), None);
        assert_eq!(parse_running("4242"), None);
    }
}
