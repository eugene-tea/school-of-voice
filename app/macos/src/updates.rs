//! A newer version: asking whether one is out, saying so in the window, and putting it in.
//!
//! The asking, the download, the proof that the new app is the same developer's and the swap
//! are the crate's (`mac-app-updater`, shared with Stage Manager). What is the app's own is
//! when and where:
//!
//! - **Asked when the window is opened**, at most once a day, and when the menu's Check for
//!   Updates is chosen. Never on a timer and never while the app only records: a person who
//!   does not open the window is told nothing and nothing is asked for them.
//! - **Said in a sheet on the window it was asked from**, as Stage Manager says it: the
//!   standard alert, with Install and Relaunch, Later and Skip This Version. An answer that
//!   comes when that window is closed waits for the next time it is opened, and is never
//!   shown over anything else. What goes on meanwhile (the download, the wait for a
//!   recording to end) is a line at the foot of the sidebar.
//! - **Put in on a click, and never under a recording.** A version that is ready while the
//!   person is being recorded waits for the recording to end.

use std::cell::RefCell;
use std::io::Write as _;
use std::time::Duration;

use mac_app_updater::install::{Refusal, Rejection};
use mac_app_updater::release::{self, Outcome, Release};
use mac_app_updater::updater::{self, Cause, Failure, Left, Note, PrepareError, Prepared, Refused};
use mac_app_updater::{App, Running, check};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSWorkspace};
use objc2_foundation::{NSString, NSURL};
use sov_platform_macos::data_dir;

use crate::alert::{self, AlertSpec};
use crate::settings_window::Checked;

/// What the app is called.
pub const NAME: &str = "School of Voice";

/// Who this app is to the crate.
static APP: App = App {
    name: NAME,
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
/// Whether an alert about updates brings the app forward: never. What it says is an answer
/// from the network or the end of a download, which comes when it comes, and by then the
/// person may be dictating into another app: an alert that took the keyboard there would
/// have its first button, Install and Relaunch, pressed by the next Return. It waits as a
/// sheet on the window it was asked from.
const WAITS: bool = false;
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

/// The alert that offers `release`: Install and Relaunch when this copy can replace itself
/// (`install` is `Ok`), else Download with the reason. Later answers Escape.
pub fn offer_spec(release: &Release, install: Result<(), &Refusal>) -> AlertSpec {
    let mut text = format!("You have {}.", release::current());
    if let Err(refusal) = install {
        text.push(' ');
        text.push_str(&refusal_words(refusal));
    }
    let notes = release::notes_summary(&release.notes);
    if !notes.is_empty() {
        text.push_str("\n\n");
        text.push_str(&notes);
    }
    let first = if install.is_ok() { "Install and Relaunch" } else { "Download" };
    AlertSpec {
        key: KEY,
        title: format!("School of Voice {} is available", release.version),
        text,
        buttons: vec![first.into(), "Later".into(), "Skip This Version".into()],
        cancel: Some(1),
        warning: false,
        destructive: None,
        to_choose: false,
        activate: WAITS,
    }
}

/// Why this copy cannot put a newer version in by itself, and what to do then. The update
/// crate says which case it is; every sentence about an update is this file's.
fn refusal_words(refusal: &Refusal) -> String {
    match refusal {
        Refusal::NotABundle | Refusal::NotDeveloperId | Refusal::NoOwnSignature(_) => {
            "This copy can’t install updates itself; download the new version instead.".into()
        }
        Refusal::Translocated | Refusal::OnDiskImage => {
            "Move School of Voice to your Applications folder so it can update itself; for now, download the new version.".into()
        }
        Refusal::NotWritable(folder) => format!(
            "School of Voice can’t replace itself in {} (no permission there), so the new version’s disk image opens instead: \
             drag School of Voice to Applications.",
            folder.display()
        ),
    }
}

/// What failed while a newer version was made ready, and whether the download from GitHub
/// by hand is worth offering: not when what came was refused, since the page has the same
/// file.
fn failure_words(cause: &Cause) -> (&'static str, bool) {
    match cause {
        Cause::Download => ("The new version could not be downloaded", true),
        Cause::DiskImage => ("The disk image that was downloaded could not be opened", true),
        Cause::Rejected { why: Rejection::NotNotarized(_), .. } => ("What was downloaded is not notarized by Apple, so it was not installed", false),
        Cause::Rejected { why: Rejection::NoVersion | Rejection::PreRelease(_) | Rejection::NotNewer(_), .. } => {
            ("What was downloaded is not a newer version than the one you have", false)
        }
        Cause::Rejected { why: Rejection::Signature(_) | Rejection::BundleId(_) | Rejection::NotDeveloperId | Rejection::Team(_), .. } => {
            ("What was downloaded is not signed by the developer of School of Voice, so it was not installed", false)
        }
        Cause::Local => ("The new version could not be put beside the one installed", true),
    }
}

/// What the helper left when a version did not go in, or not cleanly.
fn note_words(note: &Note) -> String {
    let version = &note.version;
    let at = |place: &std::path::Path| place.display().to_string();
    match &note.left {
        Left::DidNotQuit { current } => {
            format!("School of Voice {version} could not be installed, because the app did not quit in time. You still have {current}.")
        }
        Left::PutBack { current } => {
            format!("School of Voice {version} could not be installed, and the version you had was put back: you still have {current}.")
        }
        Left::NotAnswering { old } => format!(
            "School of Voice {version} did not answer after it was installed and would not quit, so it was left in place. The \
             previous version is kept at {}. If something is wrong, quit it and download it again from GitHub.",
            at(old)
        ),
        Left::Unsure { old } => format!(
            "School of Voice {version} may not have installed cleanly. The previous version is kept at {}. If something is \
             wrong, download it again from GitHub.",
            at(old)
        ),
        Left::Stranded { old, target } => format!(
            "School of Voice {version} could not be installed, and the previous version could not be put back: it is at {}. \
             Move it to {}, or download School of Voice again from GitHub.",
            at(old),
            at(target)
        ),
        // Written by the helper of a version that still worded its own notes.
        Left::Earlier(words) => words.clone(),
    }
}

fn told(title: String, text: String, warning: bool) -> AlertSpec {
    AlertSpec { key: KEY, title, text, buttons: vec!["OK".into()], cancel: Some(0), warning, destructive: None, to_choose: false, activate: WAITS }
}

/// The answer to a person who asked, when nothing is newer.
pub fn newest_spec() -> AlertSpec {
    told("You’re up to date".into(), format!("School of Voice {} is the newest version available.", release::current()), false)
}

/// The answer to a person who asked, when GitHub gave none.
pub fn no_answer_spec() -> AlertSpec {
    told(
        "School of Voice can’t check for updates right now".into(),
        "Check your internet connection and try again later.".into(),
        false,
    )
}

/// The alert when a download or its proof failed: Download where that can help, and never
/// Skip This Version, since what failed may be the network and must not silence the
/// release. Whether the first button is Download is said beside the alert.
pub fn failed_spec(version: &str, cause: &Cause) -> (AlertSpec, bool) {
    let (why, by_hand) = failure_words(cause);
    let mut text = format!("{why}. Nothing was changed: you still have School of Voice {}.", release::current());
    if by_hand {
        text.push_str(" You can download the new version from GitHub instead.");
    }
    let spec = AlertSpec {
        key: KEY,
        title: format!("School of Voice {version} couldn’t be installed"),
        text,
        buttons: if by_hand { vec!["Download".into(), "Cancel".into()] } else { vec!["OK".into()] },
        cancel: Some(if by_hand { 1 } else { 0 }),
        warning: true,
        destructive: None,
        to_choose: false,
        activate: WAITS,
    };
    (spec, by_hand)
}

/// The alert when the version was proven and this copy may not put it in: its disk image
/// is open in the Finder.
pub fn by_hand_spec(version: &str, refusal: &Refusal) -> AlertSpec {
    told(format!("Install School of Voice {version} from the disk image"), refusal_words(refusal), false)
}

/// What the helper left when a version did not go in.
pub fn note_spec(note: &Note) -> AlertSpec {
    told("The update wasn’t installed".into(), note_words(note), true)
}

/// Whether the window's opening asks GitHub: the person has it on, nothing is under way,
/// and a day has passed since the last answer.
pub fn asks(enabled: bool, update: &Update, asking: bool, last: Option<u64>, now: u64) -> bool {
    enabled && *update == Update::Quiet && !asking && release::due(last, now)
}

/// Whether what came of asking GitHub is the day's, after which the window's opening does
/// not ask again before tomorrow. An answer is, from the moment it comes: a version offered
/// on the window is not asked about again while the offer waits for a click. No answer is
/// the day's too when the window asked; a person who asked and got none may ask again.
fn is_the_days(outcome: &Outcome, asked: bool) -> bool {
    !(asked && matches!(outcome, Outcome::Failed(_)))
}

/// What the lock file says of the copy that holds it: its process and its version.
pub fn parse_running(text: &str) -> Option<Running> {
    let mut words = text.split_whitespace();
    let pid = words.next()?.parse().ok()?;
    let version = words.next()?.to_owned();
    Some(Running { pid, version })
}

/// The window a person asked from, which is where the answer is said.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asker {
    Report,
    Settings,
}

/// What an alert does with the button clicked.
type OnButton = Box<dyn Fn(usize)>;

#[derive(Default)]
struct Run {
    update: Update,
    /// The verified copy, while it waits for a recording to end.
    prepared: Option<Prepared>,
    /// GitHub is being asked.
    asking: bool,
    /// The person asked, and from where: the answer is said whatever it is.
    asked: Option<Asker>,
    /// An alert there was no window for, until one is opened.
    held: Option<(AlertSpec, OnButton)>,
    /// A newer version is offered and the person has not answered: it is not asked about
    /// or offered a second time meanwhile.
    offered: bool,
    recording: bool,
    /// What the helper left, until a window is there to say it in.
    note: Option<Note>,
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

/// Shows an alert as a sheet on the window of `asker`, or on the app's window when that one
/// is gone. With neither there it is kept until the window is opened again: an answer from
/// the network, or the end of a download, never comes up over what a person is doing.
fn present(asker: Asker, spec: AlertSpec, on_button: impl Fn(usize) + 'static) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let room = |window: Option<objc2::rc::Retained<objc2_app_kit::NSWindow>>| window.filter(|window| alert::has_room(window, spec.key));
    let own = (asker == Asker::Settings).then(crate::settings_window::window).flatten();
    match room(own).or_else(|| room(crate::report_window::window())) {
        Some(window) => alert::present(mtm, spec, Some(&window), on_button),
        None => {
            tracing::info!("what there is to say about updates waits for the window");
            with(|run| run.held = Some((spec, Box::new(on_button))));
        }
    }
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
        tracing::warn!(version = %note.version, left = ?note.left, detail = %note.detail, "an update did not go in");
        with(|run| run.note = Some(note));
    }
    std::fs::remove_file(data_dir().join(REOPEN_FILE)).is_ok()
}

/// The window was opened or brought forward, by the person (`asked`) or by the app. A note
/// the helper left is said now. A person's opening asks GitHub when that is due ([`asks`]).
pub fn window_opened(asked: bool, enabled: bool) {
    if let Some((spec, on_button)) = with(|run| run.held.take()) {
        present(Asker::Report, spec, on_button);
        return;
    }
    if let Some(note) = with(|run| run.note.take()) {
        present(Asker::Report, note_spec(&note), |_| {});
        return;
    }
    let ask = asked
        && with(|run| {
            let ask = asks(enabled, &run.update, run.asking || run.offered, last_checked(), now_secs());
            run.asking |= ask;
            ask
        });
    if ask {
        tracing::info!("asking GitHub for the newest version");
        check::check(answered);
    }
}

/// Asks now, and says what came of it, whatever that is, where it was asked: the menu's
/// Check for Updates on the app's window, Check Now in Settings beside the button. A
/// question already on its way is the one that gets answered. False when a newer version is
/// offered already, or on its way in: the app's window says that.
pub fn check_now(asker: Asker) -> bool {
    let ask = with(|run| {
        if run.offered || (run.update != Update::Quiet && run.update != Update::Checking) {
            return None;
        }
        run.asked = Some(asker);
        Some(!std::mem::replace(&mut run.asking, true))
    });
    let Some(ask) = ask else { return false };
    if asker == Asker::Settings {
        crate::settings_window::set_checked(Checked::Asking);
    }
    set(Update::Checking);
    if ask {
        tracing::info!("asking GitHub for the newest version, as asked");
        check::check(answered);
    }
    true
}

/// GitHub's answer. Nothing newer is said only to a person who asked, and so is a version
/// they chose to skip.
fn answered(outcome: Outcome) {
    let asked = with(|run| {
        run.asking = false;
        std::mem::take(&mut run.asked)
    });
    if state() == Update::Checking {
        set(Update::Quiet);
    }
    if is_the_days(&outcome, asked.is_some()) {
        checked_now();
    }
    // Beside the button in Settings, whatever the answer: a sheet says only what there is
    // something to do about.
    crate::settings_window::set_checked(match (&outcome, asked) {
        (Outcome::UpToDate, Some(Asker::Settings)) => Checked::Newest,
        (Outcome::Failed(_), Some(Asker::Settings)) => Checked::NoAnswer,
        _ => Checked::Not,
    });
    match outcome {
        Outcome::Available(release) if asked.is_some() || release::worth_telling(&release, skipped().as_deref()) => {
            offer(release, asked.unwrap_or(Asker::Report));
        }
        Outcome::Available(_) | Outcome::UpToDate => {
            if asked == Some(Asker::Report) {
                present(Asker::Report, newest_spec(), |_| {});
            }
        }
        Outcome::Failed(why) => {
            tracing::info!("the update check got no answer: {why}");
            if asked == Some(Asker::Report) {
                present(Asker::Report, no_answer_spec(), |_| {});
            }
        }
    }
}

/// A newer release is out: offered once it is known whether this copy can put it in
/// itself, which takes a look at its own signature.
fn offer(release: Release, asker: Asker) {
    tracing::info!(version = %release.version, "a newer version is out");
    with(|run| run.offered = true);
    let spawned = std::thread::Builder::new().name("update-offer".into()).spawn(move || {
        let install = updater::can_install().map(|_| ());
        dispatch2::DispatchQueue::main().exec_async(move || {
            // A copy that cannot write its folder can still prove the version and open its
            // disk image; any other refusal leaves the download in the browser.
            let verifiable = install.as_ref().map_or_else(Refusal::opens_disk_image, |()| true);
            present(asker, offer_spec(&release, install.as_ref().copied()), move |button| {
                with(|run| run.offered = false);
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
        with(|run| run.offered = false);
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
            present(Asker::Report, by_hand_spec(&version, &refusal), |_| {});
        }
        Err(PrepareError::Failed(Failure { cause, detail })) => {
            set(Update::Quiet);
            tracing::warn!(?cause, %detail, "the newer version was not made ready");
            let (spec, by_hand) = failed_spec(&version, &cause);
            present(Asker::Report, spec, move |button| {
                if by_hand && button == 0 {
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
        "failed" => failed_spec("9.9.0", &Cause::Download).0,
        "refused" => failed_spec("9.9.0", &Cause::Rejected { what: Refused::DiskImage, why: Rejection::NotNotarized(None) }).0,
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
        assert_eq!(spec.title, "School of Voice 9.9.0 is available");
        assert_eq!(spec.text, format!("You have {}.\n\n• Fewer words", env!("CARGO_PKG_VERSION")), "the release's notes follow");
        assert_eq!(spec.buttons, ["Install and Relaunch", "Later", "Skip This Version"]);
        assert_eq!(spec.cancel, Some(1), "Escape, and a window closed under it, are Later");
        // A copy that cannot replace itself says why and offers the download.
        let other = offer_spec(&release(), Err(&Refusal::NotDeveloperId));
        assert_eq!(other.buttons[0], "Download");
        assert!(other.text.contains("can’t install updates itself"), "{}", other.text);
    }

    #[test]
    fn a_failure_is_a_sentence_and_never_offers_to_skip() {
        init();
        let (spec, by_hand) = failed_spec("9.9.0", &Cause::Download);
        assert_eq!(spec.title, "School of Voice 9.9.0 couldn’t be installed");
        assert!(spec.text.starts_with("The new version could not be downloaded. Nothing was changed"), "{}", spec.text);
        assert!(spec.text.ends_with("from GitHub instead."), "{}", spec.text);
        assert_eq!((spec.buttons.as_slice(), spec.cancel, by_hand), (["Download".to_owned(), "Cancel".to_owned()].as_slice(), Some(1), true));
        assert!(spec.warning);
        // What was refused is not offered again by hand: the page has the same file.
        for refused in [Rejection::Team(None), Rejection::NotNotarized(None), Rejection::NotNewer("0.0.1".into())] {
            let (spec, by_hand) = failed_spec("9.9.0", &Cause::Rejected { what: Refused::App, why: refused });
            assert_eq!((spec.buttons.as_slice(), spec.cancel, by_hand), (["OK".to_owned()].as_slice(), Some(0), false));
            assert!(spec.text.starts_with("What was downloaded is not ") && !spec.text.contains("GitHub"), "{}", spec.text);
        }
        assert_eq!(newest_spec().buttons, ["OK"]);
        assert_eq!(no_answer_spec().buttons, ["OK"]);
    }

    #[test]
    fn what_the_helper_left_is_said_in_this_apps_words() {
        let old = std::path::PathBuf::from("/Applications/.School of Voice update/School of Voice.app");
        let note = |left| Note { version: "9.9.0".into(), left, detail: "the new version did not start".into() };
        let back = note_spec(&note(Left::PutBack { current: "0.0.1".into() }));
        assert_eq!(back.title, "The update wasn’t installed");
        assert!(back.text.ends_with("you still have 0.0.1.") && !back.text.contains("did not start"), "the detail is the log's: {}", back.text);
        let kept = note_spec(&note(Left::Unsure { old: old.clone() })).text;
        assert!(kept.contains("kept at /Applications/.School of Voice update/School of Voice.app"), "{kept}");
        let stranded = note_spec(&note(Left::Stranded { old, target: "/Applications/School of Voice.app".into() })).text;
        assert!(stranded.contains("Move it to /Applications/School of Voice.app"), "{stranded}");
        // An earlier version's helper said it itself.
        assert_eq!(note_spec(&note(Left::Earlier("It did not go in.".into()))).text, "It did not go in.");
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
    fn an_answer_is_the_days_when_it_comes() {
        assert!(is_the_days(&Outcome::Available(release()), false), "an offer nobody has answered yet");
        assert!(is_the_days(&Outcome::Available(release()), true));
        assert!(is_the_days(&Outcome::UpToDate, false));
        assert!(is_the_days(&Outcome::Failed("offline".into()), false), "the window does not try again today");
        assert!(!is_the_days(&Outcome::Failed("offline".into()), true), "a person who asked may ask again");
    }

    #[test]
    fn the_lock_says_who_holds_it() {
        assert_eq!(parse_running("4242 0.2.0\n"), Some(Running { pid: 4242, version: "0.2.0".into() }));
        assert_eq!(parse_running(""), None, "a lock of a copy from before it said so");
        assert_eq!(parse_running("soon 0.2.0"), None);
        assert_eq!(parse_running("4242"), None);
    }
}
