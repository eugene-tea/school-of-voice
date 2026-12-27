//! The Settings window, in the shape of a Mac app's Settings (Safari, Mail, Xcode): a toolbar
//! of panes, one shown at a time, the window titled after it. Each pane is a plain form
//! (`form.rs`).
//!
//! - **General:** how long recordings are kept and the folder they are in, when the day's
//!   speech is scored and by which engine, and whether the app opens at login, is in the
//!   Dock, and offers to pause in its menu.
//! - **Audio:** the microphone, whether a person's own side of meetings is recorded, and
//!   whether where the sound goes now counts as headphones.
//! - **Progress:** whether a history of words is kept, whether a copy of it goes to iCloud
//!   Drive, and clearing it.
//!
//! The toolbar is built by hand (an `NSToolbar` with a delegate, the panes swapped as the
//! window's content view): every pane is built once and kept, so [`apply`] brings the hidden
//! one up to date too, and the height animates to each pane with the top-left edge kept.
//!
//! The window shows [`SettingsValues`] and reports each change a person makes as a
//! [`Change`] to the closure it was opened with. The caller has it saved and calls [`apply`]
//! with fresh values; what changes elsewhere (the sound moving to headphones) arrives the
//! same way. Main thread only.

use std::cell::RefCell;
use std::rc::Rc;

use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2::{DefinedClass, MainThreadOnly, Message, define_class, msg_send};
use objc2_app_kit::{
    NSApplication, NSBox, NSBoxType, NSBackingStoreType, NSColor, NSDatePicker, NSDatePickerElementFlags,
    NSDatePickerStyle, NSImage, NSModalResponse, NSModalResponseOK, NSOpenPanel, NSPopUpButton, NSScrollView, NSSwitch, NSToolbar,
    NSToolbarDelegate,
    NSToolbarDisplayMode, NSToolbarItem, NSView, NSWindow, NSWindowDelegate, NSWindowStyleMask, NSWindowToolbarStyle,
};
use objc2_foundation::{
    MainThreadMarker, NSArray, NSDate, NSNotification, NSObject, NSPoint, NSRect, NSSize, NSString,
    NSTimeZone, NSURL,
};
use sov_core::engine::ScorerKind;
use sov_core::policy::Role;

use crate::alert::AlertSpec;
use crate::apps::AppRow;
use sov_core::{Language, Scoring};
use sov_core::settings::parse_clock;
use sov_core::Settings;
use sov_platform::SoundOutput;

use crate::engines::{Missing, install_note};
use crate::form::{self, ActionTarget, Form, Row};
use crate::login_item::Login;

/// The window's width (every pane's).
const WIDTH: f64 = 560.0;

/// One pane of the window, in toolbar order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Pane {
    #[default]
    /// How the app itself behaves: opening, the Dock, the menu, updates.
    General,
    /// What is recorded: the microphone, and a person's own side of meetings.
    Recording,
    /// In which apps.
    Apps,
    /// How speech is judged: the language, the engine, and when.
    Scoring,
    /// What is kept and for how long: the recordings, and the history.
    Storage,
}

impl Pane {
    pub const ALL: [Pane; 5] = [Pane::General, Pane::Recording, Pane::Apps, Pane::Scoring, Pane::Storage];

    /// Its toolbar item identifier.
    pub fn id(self) -> &'static str {
        match self {
            Pane::General => "general",
            Pane::Recording => "recording",
            Pane::Apps => "apps",
            Pane::Scoring => "scoring",
            Pane::Storage => "storage",
        }
    }

    pub fn from_id(id: &str) -> Option<Pane> {
        Pane::ALL.into_iter().find(|pane| pane.id() == id)
    }

    /// Its toolbar label, also the window's title while it shows.
    pub fn title(self) -> &'static str {
        match self {
            Pane::General => "General",
            Pane::Recording => "Recording",
            Pane::Apps => "Apps",
            Pane::Scoring => "Scoring",
            Pane::Storage => "Storage",
        }
    }

    /// Its toolbar symbol (SF Symbols, all on macOS 14).
    fn symbol(self) -> &'static str {
        match self {
            Pane::General => "gearshape",
            Pane::Recording => "mic",
            Pane::Apps => "square.grid.2x2",
            Pane::Scoring => "waveform",
            Pane::Storage => "internaldrive",
        }
    }

    fn item_tag(self) -> isize {
        tag::PANE + Pane::ALL.iter().position(|pane| *pane == self).unwrap_or(0) as isize
    }

    fn of_item_tag(tag: isize) -> Option<Pane> {
        usize::try_from(tag - tag::PANE).ok().and_then(|index| Pane::ALL.get(index).copied())
    }
}

/// A microphone the Mac has now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Microphone {
    pub id: String,
    pub name: String,
    /// The one the system records from by default.
    pub is_default: bool,
}

/// Where the sound goes now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    pub name: String,
    /// Worn on the ears: what the person said about it, else what the system knows.
    pub headphones: bool,
    /// The Mac's own loudspeakers, which nobody has to say anything about.
    pub own_speakers: bool,
}

/// How asking for a newer version from this window went.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Checked {
    /// It was not asked, or a newer version is out, which a sheet says.
    #[default]
    Not,
    Asking,
    /// Nothing newer is out.
    Newest,
    /// GitHub gave no answer.
    NoAnswer,
}

/// What the window shows.
#[derive(Debug, Clone, PartialEq)]
pub struct SettingsValues {
    /// Whether the capture service runs. It is the one writer of the settings: without it
    /// nothing can be changed.
    pub running: bool,
    pub microphones: Vec<Microphone>,
    /// The microphone chosen, by ID; `None` follows the system's default.
    pub microphone: Option<String>,
    pub retention_days: u32,
    /// When the nightly run starts: hour and minute.
    pub nightly_at: (u32, u32),
    /// The language practised, and the scoring engine chosen for it.
    pub language: Language,
    pub scorer: ScorerKind,
    /// What has to be installed before anything is scored, and how its install is going.
    pub missing: Option<Missing>,
    pub install: Install,
    pub meetings: bool,
    pub output: Option<Output>,
    /// Whether macOS starts the app at login, as macOS says it.
    pub login: Login,
    /// Whether the app is in the Dock too.
    pub dock: bool,
    /// Whether opening the window asks if a newer version is out.
    pub updates: bool,
    /// How asking now went: the window's own, kept from one set of values to the next.
    pub checked: Checked,
    /// The apps on this Mac that the capture has a role for, or that were not recorded.
    pub apps: Vec<AppRow>,
    pub whisper_found: bool,
    /// What the update changes, when what is missing is one.
    pub update: Option<sov_core::engine::Update>,
    /// Whether a history of words is kept, and whether a copy of it goes to iCloud Drive.
    pub history: bool,
    pub copy: bool,
    pub drive: Drive,
}

/// The rows of the panes and their words, as far as the values decide them.
#[derive(Debug, PartialEq)]
struct Shape<'a> {
    running: bool,
    microphones: Vec<String>,
    output: Option<&'a Output>,
    checked: Checked,
    language: Language,
    scorer: ScorerKind,
    install: Option<InstallRow>,
    drive: &'a Drive,
    copy: bool,
    login: (&'static str, bool),
    apps: &'a [AppRow],
    meetings: bool,
}

/// What stands between the history and its copy in iCloud Drive.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Drive {
    /// Nothing: the folder is there.
    #[default]
    Ready,
    /// iCloud Drive is not turned on on this Mac.
    Off,
    /// The last copy could not be made, and why.
    Problem(String),
}

/// What the window shows that the settings do not hold: how things stand around them.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Outside {
    /// What has to be installed before anything is scored, and how its install is going.
    pub missing: Option<Missing>,
    pub install: Install,
    pub drive: Drive,
    pub login: Login,
    /// The apps on this Mac as the Apps pane lists them.
    pub apps: Vec<AppRow>,
    /// Whether a copy of the transcriber's model is on this Mac already, for an install to
    /// start from.
    pub whisper_found: bool,
    /// What the update changes, when what is missing is one.
    pub update: Option<sov_core::engine::Update>,
}



impl SettingsValues {
    pub fn new(
        settings: &Settings,
        running: bool,
        microphones: Vec<Microphone>,
        output: Option<&SoundOutput>,
        outside: Outside,
    ) -> Self {
        let Outside { missing, install, drive, login, apps, whisper_found, update } = outside;
        Self {
            running,
            microphones,
            microphone: settings.input_device.clone(),
            retention_days: settings.retention_days,
            nightly_at: parse_clock(&settings.nightly_at).unwrap_or((2, 0)),
            language: settings.language,
            scorer: settings.scorer,
            missing,
            install,
            meetings: settings.record_meetings,
            apps,
            whisper_found,
            update,
            output: output
                .map(|output| Output { name: output.name.clone(), headphones: settings.is_headphones(output), own_speakers: output.own_speakers }),
            login,
            dock: settings.show_in_dock,
            updates: settings.check_for_updates,
            checked: Checked::Not,
            history: settings.keep_history,
            copy: settings.history_copy,
            drive,
        }
    }

    /// What decides the panes' rows and their words: a change here rebuilds them, anything
    /// else changes the controls in place.
    fn shape(&self) -> Shape<'_> {
        Shape {
            running: self.running,
            microphones: microphone_items(&self.microphones, self.microphone.as_deref()).0,
            output: self.output.as_ref(),
            checked: self.checked,
            language: self.language,
            scorer: self.scorer,
            install: install_row(self),
            drive: &self.drive,
            copy: self.copy,
            login: match &self.login {
                Login::Off | Login::On => ("", false),
                Login::Waiting => ("waiting", true),
                Login::Problem(_) => ("problem", true),
            },
            apps: &self.apps,
            meetings: self.meetings,
        }
    }
}

/// How an install started from the window is going.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Install {
    #[default]
    Idle,
    /// The step it is at.
    Running(String),
    /// Why it did not finish.
    Failed(String),
}

/// The row under the scoring engine while something is not installed: its words, and
/// whether it has a button (and the button's title) or a spinner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallRow {
    pub title: String,
    pub detail: String,
    /// Something went wrong: the detail is the reason.
    pub failed: bool,
    /// `None` while the install runs.
    pub button: Option<&'static str>,
}

/// The install row for `values`; `None` when everything the engine chosen needs is there.
pub fn install_row(values: &SettingsValues) -> Option<InstallRow> {
    let missing = values.missing?;
    let what = match missing {
        Missing::Engines => "the engines".to_owned(),
        Missing::Scorer(kind) => kind.name().to_owned(),
        Missing::Update(_) => crate::engines::update_name(values.update.as_ref()),
    };
    let capital = crate::engines::capital;
    let note = || install_note(missing, values.scorer, values.whisper_found, values.update.as_ref());
    if let Missing::Update(_) = missing {
        // It starts by itself when this version of the app first runs, so this row is seen
        // while it goes on, or after it did not go in.
        return Some(match &values.install {
            Install::Idle => InstallRow {
                title: format!("An update of {what}"),
                detail: format!("Nothing is scored until it is in. {}", note()),
                failed: false,
                button: Some("Update"),
            },
            Install::Running(step) => InstallRow {
                title: format!("Updating {what}"),
                detail: format!("{}… The window can be closed meanwhile.", capital(step)),
                failed: false,
                button: None,
            },
            Install::Failed(why) => InstallRow {
                title: format!("{} could not be updated", capital(&what)),
                detail: why.clone(),
                failed: true,
                button: Some("Try Again"),
            },
        });
    }
    Some(match &values.install {
        Install::Idle => InstallRow {
            title: format!("{} {} not installed", capital(&what), if missing == Missing::Engines { "are" } else { "is" }),
            detail: format!("Nothing is scored until then. {}", note()),
            failed: false,
            button: Some("Install"),
        },
        Install::Running(step) => InstallRow {
            title: format!("Installing {what}"),
            detail: format!("{}… This takes a few minutes. The window can be closed meanwhile.", capital(step)),
            failed: false,
            button: None,
        },
        Install::Failed(why) => InstallRow {
            title: format!("{} could not be installed", capital(&what)),
            detail: why.clone(),
            failed: true,
            button: Some("Try Again"),
        },
    })
}

/// A change a person made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// The window came to the front: time to bring it up to date.
    Looked,
    Microphone(Option<String>),
    RetentionDays(u32),
    NightlyAt(u32, u32),
    Language(Language),
    Scorer(ScorerKind),
    /// Install what the engine chosen needs. Changes no setting.
    Install,
    Meetings(bool),
    /// What the app with this bundle ID is to the capture from now on.
    App(String, Role),
    /// Where the sound goes now is headphones, or is not.
    Headphones(bool),
    /// Have macOS start the app at login, or no longer. Changes no setting: macOS keeps it.
    Login(bool),
    Dock(bool),
    /// Opening the window asks whether a newer version is out, or does not.
    Updates(bool),
    /// Ask now whether a newer version is out. Changes no setting.
    CheckNow,
    /// Show the folder of the recordings in the Finder. Changes no setting.
    ShowRecordings,
    History(bool),
    /// Keep a copy of the history in iCloud Drive, or stop keeping one.
    Copy(bool),
    /// Forget the history, here and in the copy. Changes no setting.
    ClearHistory,
}

impl Change {
    /// The change without what it was changed to: for the log, which names no device.
    pub fn kind(&self) -> &'static str {
        match self {
            Change::Looked => "looked",
            Change::Microphone(_) => "microphone",
            Change::RetentionDays(_) => "retention",
            Change::NightlyAt(..) => "nightly time",
            Change::Language(_) => "language",
            Change::Scorer(_) => "scoring engine",
            Change::Install => "install",
            Change::Meetings(_) => "meetings",
            Change::App(..) => "an app's role",
            Change::Headphones(_) => "headphones",
            Change::Login(_) => "open at login",
            Change::Dock(_) => "dock",
            Change::Updates(_) => "update checks",
            Change::ShowRecordings => "show recordings",
            Change::CheckNow => "check for updates now",
            Change::History(_) => "history",
            Change::Copy(_) => "history copy",
            Change::ClearHistory => "clear history",
        }
    }

    /// Makes the change in `settings`. `output` is where the sound went when it was made:
    /// what "headphones" was said of.
    pub fn apply_to(&self, settings: &mut Settings, output: Option<&SoundOutput>) {
        match self {
            Change::Looked
            | Change::Install
            | Change::ClearHistory
            | Change::ShowRecordings
            | Change::CheckNow
            | Change::Login(_) => {}
            Change::Dock(on) => settings.show_in_dock = *on,
            Change::Updates(on) => settings.check_for_updates = *on,
            Change::History(on) => {
                settings.keep_history = *on;
                // No copy of a history that is not kept.
                settings.history_copy &= *on;
            }
            Change::Copy(on) => settings.history_copy = *on && settings.keep_history,
            Change::Microphone(id) => settings.input_device = id.clone(),
            Change::RetentionDays(days) => settings.retention_days = *days,
            Change::NightlyAt(hour, minute) => settings.nightly_at = format!("{hour:02}:{minute:02}"),
            Change::Language(language) => {
                settings.language = *language;
                // An engine that does not score the language gives way to the one that does.
                if !settings.scorer.scores(*language) {
                    settings.scorer = ScorerKind::default();
                }
            }
            Change::Scorer(scorer) => settings.scorer = *scorer,
            Change::Meetings(on) => settings.record_meetings = *on,
            Change::App(id, role) => settings.rules.choose(id, *role),
            Change::Headphones(headphones) => {
                if let Some(output) = output {
                    settings.say_headphones(output, *headphones);
                }
            }
        }
    }
}

mod tag {
    pub const MICROPHONE: isize = 1;
    pub const RETENTION: isize = 2;
    pub const NIGHTLY: isize = 3;
    pub const MEETINGS: isize = 4;
    pub const HEADPHONES: isize = 5;
    pub const SCORER: isize = 6;
    pub const INSTALL: isize = 7;
    pub const DOCK: isize = 8;
    pub const HISTORY: isize = 10;
    pub const COPY: isize = 11;
    pub const CLEAR: isize = 12;
    pub const RECORDINGS: isize = 14;
    pub const LOGIN: isize = 15;
    pub const LANGUAGE: isize = 16;
    pub const ADD_APP: isize = 17;
    pub const UPDATES: isize = 18;
    pub const CHECK_NOW: isize = 19;
    /// The switch of the app in this row of the list is `APP` and its row.
    pub const APP: isize = 1000;
    /// The toolbar items: `PANE + n` for the nth pane.
    pub const PANE: isize = 100;
}

/// The microphone pop-up's entries and which is chosen: the system's default first, then
/// every microphone the Mac has, then the chosen one when it is not among them.
pub fn microphone_items(microphones: &[Microphone], chosen: Option<&str>) -> (Vec<String>, usize) {
    let follow = match microphones.iter().find(|microphone| microphone.is_default) {
        Some(default) => format!("System Default ({})", default.name),
        None => "System Default".to_owned(),
    };
    let mut items = vec![follow];
    items.extend(microphones.iter().map(|microphone| microphone.name.clone()));
    let selected = match chosen {
        None => 0,
        Some(id) => match microphones.iter().position(|microphone| microphone.id == id) {
            Some(index) => index + 1,
            None => {
                items.push("Not Connected".to_owned());
                items.len() - 1
            }
        },
    };
    (items, selected)
}

/// The microphone that entry `index` of [`microphone_items`] stands for. The entry of a
/// microphone that is not connected stands for that one still.
pub fn microphone_at(microphones: &[Microphone], chosen: Option<&str>, index: usize) -> Option<String> {
    match index {
        0 => None,
        n => microphones.get(n - 1).map(|microphone| microphone.id.clone()).or_else(|| chosen.map(str::to_owned)),
    }
}

fn microphone_missing(values: &SettingsValues) -> bool {
    values.microphone.as_deref().is_some_and(|id| values.microphones.iter().all(|microphone| microphone.id != id))
}

const HISTORY_DETAIL: &str = "Words and numbers only, until you clear them.";
const HISTORY_HELP: &str = "For each word that gave trouble, was practised or is bookmarked: its language, the day, how \
                            often it was said and how often weak, and its practice ratings. Never a recording or a \
                            sentence, an app or a time of day. Turned off, no more is added; what is there stays until \
                            you clear it.";
/// What clearing takes, and what it leaves.
const CLEAR_DETAIL: &str = "The words, and your scores by the day and the hour, which are kept until then.";
const CLEAR_HELP: &str = "Removes the history of words, the totals of each day and hour, and the averages by sound. Recordings and bookmarks stay.";

/// The line under the iCloud switch, when there is something to say, and whether that is
/// that something is wrong.
pub fn copy_detail(drive: &Drive) -> (Option<String>, bool) {
    match drive {
        Drive::Ready => (None, false),
        Drive::Off => (Some("iCloud Drive is not turned on on this Mac.".into()), false),
        Drive::Problem(why) => (Some(why.clone()), true),
    }
}

const COPY_HELP: &str = "The history and your scores, in the folder School of Voice of your iCloud Drive, so that they outlive this \
                         Mac. With more than one Mac, each has a file there and what you see is all of them together. macOS \
                         carries the files; the app makes no connection. Recordings never go there.";

/// The line under the login switch, when something is in the way.
pub fn login_detail(login: &Login) -> Option<String> {
    match login {
        Login::Off | Login::On => None,
        Login::Waiting => Some("macOS is waiting for you to allow it: System Settings, General, Login Items & Extensions.".into()),
        Login::Problem(why) => Some(why.clone()),
    }
}

/// What the row of the language says under its title.
pub const LANGUAGE_DETAIL: &str = "Speech in other languages is ignored.";
const LANGUAGE_HELP: &str =
    "Speech in any other language is left out: it is not written down or scored. Each language keeps its own history.";

/// The engines a person can choose between for `language`: those offered, and the one that
/// scores now (`chosen`), when a command chose another. The pane has a row for the choice
/// only where there is one, which so is the way back.
fn engines_for(language: Language, chosen: ScorerKind) -> Vec<ScorerKind> {
    Scoring::all(language).map(|by| by.scorer).filter(|scorer| *scorer == chosen || ScorerKind::OFFERED.contains(scorer)).collect()
}

/// How the pop-up names an engine: the second with what sets it apart, where it is chosen.
fn scorer_title(scorer: ScorerKind) -> String {
    match scorer {
        ScorerKind::Pronunciada => scorer.name().to_owned(),
        ScorerKind::OpenPronounce => format!("{} (stricter)", scorer.name()),
    }
}

/// What choosing another engine changes: the numbers are not the ones a person had.
const SCORER_DETAIL: &str = "Each engine keeps its own scores.";

/// What the scoring engine's pop-up says under the pointer and to VoiceOver.
pub fn scorer_help(scorer: ScorerKind, language: Language) -> String {
    let engine = scorer_words(scorer);
    match ScorerKind::OFFERED.into_iter().find(|kind| !kind.scores(language)) {
        Some(other) => format!("{engine} {} scores English only.", other.name()),
        None => engine.to_owned(),
    }
}

fn scorer_words(scorer: ScorerKind) -> &'static str {
    match scorer {
        ScorerKind::OpenPronounce => {
            "Names the sound it heard in place of one it would not accept, and is strict about the ends of words."
        }
        ScorerKind::Pronunciada => {
            "Judges whether a listener would understand each word and sound."
        }
    }
}

/// The lengths of time the retention pop-up offers, in days: each day of a week, then two
/// weeks and three.
pub const RETENTIONS: [u32; 9] = [1, 2, 3, 4, 5, 6, 7, 14, 21];

/// Where `days` is in the pop-up: itself, or the nearest longer time offered.
pub fn retention_index(days: u32) -> usize {
    RETENTIONS.iter().position(|offered| *offered >= days).unwrap_or(RETENTIONS.len() - 1)
}

pub fn retention_title(days: u32) -> String {
    match days {
        1 => "1 day".to_owned(),
        14 => "2 weeks".to_owned(),
        21 => "3 weeks".to_owned(),
        days => format!("{days} days"),
    }
}

/// A time of day as seconds into a day, which is how the time field holds it.
pub fn seconds_of(at: (u32, u32)) -> f64 {
    f64::from(at.0 * 3600 + at.1 * 60)
}

/// The time of day at `seconds` into a day, or into any day after.
pub fn clock_of(seconds: f64) -> (u32, u32) {
    let seconds = (seconds.round() as i64).rem_euclid(86_400);
    ((seconds / 3600) as u32, (seconds % 3600 / 60) as u32)
}

const MEETINGS_DETAIL: &str = "Your voice only, and only while you wear headphones.";
const MEETINGS_HELP: &str = "Your microphone only, in the apps under Apps, and only while the sound is on headphones: on speakers \
                             the microphone would hear the others. Private calls, such as FaceTime and calls in \
                             messengers, are never recorded.";

/// The parts of the list of apps, by how a person is recorded in them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Nobody has said what it is, and it had the microphone. In front and on headphones it
    /// is recorded (`policy::AppRules::evaluate`), so it has no switch to stand at off: a
    /// switch that is off is a promise. On speakers it is not, since it may be for calls.
    New,
    Dictation,
    Meetings,
    /// Private calls: there is nothing to turn on.
    Calls,
}

impl Kind {
    const ALL: [Kind; 4] = [Kind::New, Kind::Dictation, Kind::Meetings, Kind::Calls];

    /// Where an app belongs. One that is turned off stays where it was.
    pub fn of(row: &AppRow) -> Kind {
        let own = sov_core::policy::AppRules::own_role(&row.bundle_id);
        match row.role {
            _ if sov_core::policy::is_private_call(&row.bundle_id) => Kind::Calls,
            Some(Role::Meeting) => Kind::Meetings,
            Some(Role::Never) if own == Some(Role::Meeting) => Kind::Meetings,
            None => Kind::New,
            _ => Kind::Dictation,
        }
    }

    /// Its heading. `meetings`: whether they are recorded at all.
    fn heading(self, meetings: bool) -> &'static str {
        match self {
            Kind::New => "New Apps",
            Kind::Dictation => "Dictation",
            Kind::Meetings if meetings => "Meetings, on Headphones Only",
            Kind::Meetings => "Meetings, Turned Off Under Recording",
            Kind::Calls => "Private Calls, Never Recorded",
        }
    }
}

/// What an app's row says under its name, where its part of the list does not say it all.
pub fn app_detail(row: &AppRow) -> Option<String> {
    match (Kind::of(row), row.role) {
        (Kind::New, _) => Some(match row.unrecorded {
            0 => "You were recorded in it on headphones".to_owned(),
            1 => "Used the microphone once this week, not recorded".to_owned(),
            times => format!("Used the microphone {times} times this week, not recorded"),
        }),
        (Kind::Dictation, Some(Role::Tool)) => Some("In any app".to_owned()),
        _ => None,
    }
}

/// What there is to choose for an app nobody has decided about, and the role each gives it.
/// The first is how it is recorded as things stand, and gives none.
pub const NEW_CHOICES: [(&str, Option<Role>); 4] =
    [("Only on Headphones", None), ("Dictation", Some(Role::Dictation)), ("Meetings", Some(Role::Meeting)), ("Never", Some(Role::Never))];

/// What an app's row has to set it by.
#[derive(Clone)]
pub enum AppControl {
    Switch(Retained<NSSwitch>),
    Choice(Retained<NSPopUpButton>),
}

/// The pane of the apps: the ones on this Mac that the capture knows or met, in parts by how
/// a person is recorded in them, each with its switch, as System Settings lists apps under
/// Privacy. An app nobody has decided about has a choice, and one for private calls nothing.
///
/// The list is one form and what adds to it another: a long list scrolls, and the button
/// that adds an app stays in sight under it. The controls come back in the order of
/// `values.apps`.
fn apps_pane(mtm: MainThreadMarker, values: &SettingsValues, target: &ActionTarget) -> (Form, Form, Vec<Option<AppControl>>) {
    let mut form = Form::new(mtm, WIDTH);
    let mut switches: Vec<Option<AppControl>> = vec![None; values.apps.len()];
    if !values.running {
        form.group(vec![stopped_row()]);
    }
    for kind in Kind::ALL {
        let mut rows = Vec::new();
        for (index, app) in values.apps.iter().enumerate().filter(|(_, app)| Kind::of(app) == kind) {
            let tag = tag::APP + index as isize;
            let switch = match kind {
                Kind::Calls => None,
                Kind::New => {
                    let choice = form::popup(mtm, &NEW_CHOICES.map(|(name, _)| name.to_owned()), 0, target, tag);
                    choice.setEnabled(values.running);
                    Some(AppControl::Choice(choice))
                }
                Kind::Dictation | Kind::Meetings => {
                    let switch = form::switch(mtm, app.is_on(), target, tag);
                    switch.setEnabled(values.running && (kind != Kind::Meetings || values.meetings));
                    Some(AppControl::Switch(switch))
                }
            };
            let control = switch.as_ref().map(|control| match control {
                AppControl::Switch(switch) => view(switch),
                AppControl::Choice(choice) => view(choice),
            });
            // An app that is no longer on this Mac keeps its place in the column of pictures.
            let icon = app.path.as_deref().map(crate::apps::icon).or_else(crate::apps::no_icon);
            let mut row = Row::new(&app.name, control).help(kind.heading(values.meetings));
            row.detail = app_detail(app);
            if let Some(icon) = icon {
                row = row.icon(icon);
            }
            rows.push(row);
            switches[index] = switch;
        }
        if !rows.is_empty() {
            form.heading(kind.heading(values.meetings));
            form.group(rows);
        }
    }
    if values.apps.is_empty() {
        form.group(vec![Row::new("No app that School of Voice knows is on this Mac", None)]);
    }
    let mut foot = Form::under(mtm, WIDTH);
    let add = form::button(mtm, "Add App…", target, tag::ADD_APP);
    add.setEnabled(values.running);
    foot.group(vec![Row::new("Any other app", Some(view(&add))).detail("Recorded only in front and on headphones.")]);
    (form, foot, switches)
}

/// What the output's pop-up offers, headphones first.
const WORN: [&str; 2] = ["Headphones", "Speakers"];
const OUTPUT_HELP: &str = "The sound goes there now. The Mac cannot tell a USB headset, or headphones on a cable, from \
                           loudspeakers, nor a Bluetooth loudspeaker from a headset: say here which it is.";

/// What would happen to a meeting held now, under the output that decides it.
pub fn now_line(output: Option<&Output>) -> &'static str {
    match output {
        Some(output) if output.headphones => "A meeting now would be recorded.",
        Some(_) => "A meeting now would not be recorded: the sound is on speakers.",
        None => "A meeting now would not be recorded.",
    }
}

/// The controls whose state is read and brought up to date, on every pane.
struct Controls {
    microphone: Retained<NSPopUpButton>,
    retention: Retained<NSPopUpButton>,
    nightly: Retained<NSDatePicker>,
    /// The switches of the apps, in the order of the values: none for one for private calls.
    apps: Vec<Option<AppControl>>,
    language: Retained<NSPopUpButton>,
    scorer: Retained<NSPopUpButton>,
    meetings: Retained<NSSwitch>,
    /// Headphones or speakers: there while meetings are recorded and the output leaves
    /// something to say.
    worn: Option<Retained<NSPopUpButton>>,
    login: Retained<NSSwitch>,
    dock: Retained<NSSwitch>,
    updates: Retained<NSSwitch>,
    history: Retained<NSSwitch>,
    copy: Retained<NSSwitch>,
}

/// One built pane: the view set as the window's content, and its height.
struct PaneView {
    pane: Pane,
    view: Retained<NSView>,
    height: f64,
}

struct Open {
    window: Retained<NSWindow>,
    toolbar: Retained<NSToolbar>,
    _delegate: Retained<Delegate>,
    target: Retained<ActionTarget>,
    panes: Vec<PaneView>,
    pane: Pane,
    controls: Controls,
    shown: SettingsValues,
}

type ChangeFn = Rc<dyn Fn(Change)>;

thread_local! {
    static OPEN: RefCell<Option<Open>> = const { RefCell::new(None) };
    static HANDLER: RefCell<Option<ChangeFn>> = const { RefCell::new(None) };
}

fn deliver(change: Change) {
    let handler = HANDLER.with(|handler| handler.borrow().clone());
    if let Some(handler) = handler {
        handler(change);
    }
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements; the ivar is plain Rust data and the
    // class does not implement Drop.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[name = "SOVSettingsDelegate"]
    #[ivars = Retained<ActionTarget>]
    struct Delegate;

    // SAFETY: NSObjectProtocol has no safety requirements.
    unsafe impl NSObjectProtocol for Delegate {}

    // SAFETY: the methods below match NSToolbarDelegate's signatures.
    unsafe impl NSToolbarDelegate for Delegate {
        #[unsafe(method_id(toolbar:itemForItemIdentifier:willBeInsertedIntoToolbar:))]
        fn item_for(&self, _toolbar: &NSToolbar, id: &NSString, _inserted: bool) -> Option<Retained<NSToolbarItem>> {
            Pane::from_id(&id.to_string()).map(|pane| toolbar_item(self.mtm(), pane, self.ivars()))
        }

        #[unsafe(method_id(toolbarDefaultItemIdentifiers:))]
        fn default_ids(&self, _toolbar: &NSToolbar) -> Retained<NSArray<NSString>> {
            pane_ids()
        }

        #[unsafe(method_id(toolbarAllowedItemIdentifiers:))]
        fn allowed_ids(&self, _toolbar: &NSToolbar) -> Retained<NSArray<NSString>> {
            pane_ids()
        }

        #[unsafe(method_id(toolbarSelectableItemIdentifiers:))]
        fn selectable_ids(&self, _toolbar: &NSToolbar) -> Retained<NSArray<NSString>> {
            pane_ids()
        }
    }

    // SAFETY: the one method implemented has the signature the protocol declares.
    unsafe impl NSWindowDelegate for Delegate {
        /// Where the sound goes, and which microphones there are, may have changed while the
        /// window was behind another.
        #[unsafe(method(windowDidBecomeKey:))]
        fn did_become_key(&self, _notification: &NSNotification) {
            // A moment later: the window becomes key inside the call that opens it.
            DispatchQueue::main().exec_async(|| deliver(Change::Looked));
        }
    }
);

impl Delegate {
    fn new(mtm: MainThreadMarker, target: Retained<ActionTarget>) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(target);
        // SAFETY: NSObject's init on a freshly allocated instance.
        unsafe { msg_send![super(this), init] }
    }
}

fn pane_ids() -> Retained<NSArray<NSString>> {
    let ids: Vec<Retained<NSString>> = Pane::ALL.iter().map(|pane| NSString::from_str(pane.id())).collect();
    NSArray::from_retained_slice(&ids)
}

/// A pane's toolbar item: its symbol and label; a click goes to `target` with its tag.
fn toolbar_item(mtm: MainThreadMarker, pane: Pane, target: &ActionTarget) -> Retained<NSToolbarItem> {
    let item = NSToolbarItem::initWithItemIdentifier(NSToolbarItem::alloc(mtm), &NSString::from_str(pane.id()));
    let label = NSString::from_str(pane.title());
    item.setLabel(&label);
    item.setPaletteLabel(&label);
    let image =
        NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str(pane.symbol()), Some(&label));
    item.setImage(image.as_deref());
    item.setTag(pane.item_tag());
    // SAFETY: the target outlives the toolbar (the open window keeps both); `act:` is its action.
    unsafe {
        item.setTarget(Some(target));
        item.setAction(Some(ActionTarget::action()));
    }
    item
}

fn view<T: AsRef<NSView>>(of: &T) -> Retained<NSView> {
    of.as_ref().retain()
}

/// The change the control with `tag` reports, read from its state.
fn change_for(open: &Open, tag: isize) -> Option<Change> {
    let controls = &open.controls;
    let index = |popup: &NSPopUpButton| popup.indexOfSelectedItem().max(0) as usize;
    Some(match tag {
        tag::MICROPHONE => Change::Microphone(microphone_at(
            &open.shown.microphones,
            open.shown.microphone.as_deref(),
            index(&controls.microphone),
        )),
        tag::RETENTION => Change::RetentionDays(*RETENTIONS.get(index(&controls.retention))?),
        tag::NIGHTLY => {
            let (hour, minute) = clock_of(controls.nightly.dateValue().timeIntervalSince1970());
            Change::NightlyAt(hour, minute)
        }
        tag::LANGUAGE => Change::Language(*Language::ALL.get(index(&controls.language))?),
        tag::SCORER => Change::Scorer(*engines_for(open.shown.language, open.shown.scorer).get(index(&controls.scorer))?),
        tag::INSTALL => Change::Install,
        tag::MEETINGS => Change::Meetings(form::is_on(&controls.meetings)),
        tag::HEADPHONES => Change::Headphones(index(controls.worn.as_ref()?) == 0),
        tag::LOGIN => Change::Login(form::is_on(&controls.login)),
        tag::DOCK => Change::Dock(form::is_on(&controls.dock)),
        tag::UPDATES => Change::Updates(form::is_on(&controls.updates)),
        tag::RECORDINGS => Change::ShowRecordings,
        tag::CHECK_NOW => Change::CheckNow,
        tag::HISTORY => Change::History(form::is_on(&controls.history)),
        tag::COPY => Change::Copy(form::is_on(&controls.copy)),
        tag::CLEAR => Change::ClearHistory,
        _ => return None,
    })
}

fn clicked(tag: isize) {
    if let Some(pane) = Pane::of_item_tag(tag) {
        // After the click, outside every borrow: an animated resize runs the event loop.
        DispatchQueue::main().exec_async(move || select(pane, true));
        return;
    }
    // After the click, outside every borrow: an answer changes what is shown.
    if tag == tag::ADD_APP {
        DispatchQueue::main().exec_async(|| {
            if let Some(mtm) = MainThreadMarker::new() {
                add_app(mtm);
            }
        });
        return;
    }
    if let Some(index) = tag.checked_sub(tag::APP).and_then(|index| usize::try_from(index).ok()) {
        let row = OPEN.with(|open| open.borrow().as_ref().and_then(|open| open.shown.apps.get(index).cloned()));
        // The choice of an app nobody has decided about says the role itself.
        let chosen = OPEN.with(|open| match open.borrow().as_ref().and_then(|open| open.controls.apps.get(index).cloned().flatten()) {
            Some(AppControl::Choice(choice)) => Some(NEW_CHOICES.get(choice.indexOfSelectedItem().max(0) as usize).and_then(|(_, role)| *role)),
            _ => None,
        });
        DispatchQueue::main().exec_async(move || match (row, chosen, MainThreadMarker::new()) {
            (Some(row), None, Some(mtm)) => toggle_app(mtm, &row, index),
            (Some(row), Some(Some(role)), _) => deliver(Change::App(row.bundle_id, role)),
            _ => {}
        });
        return;
    }
    let change = OPEN.with(|open| open.borrow().as_ref().and_then(|open| change_for(open, tag)));
    match change {
        // After the click, outside every borrow: the answer changes what is shown.
        Some(Change::ClearHistory) => DispatchQueue::main().exec_async(|| {
            if let Some(mtm) = MainThreadMarker::new() {
                confirm_clear(mtm);
            }
        }),
        Some(change) => deliver(change),
        None => {}
    }
}

/// What the app's switch was turned to. Off is never. On is what the lists say of the app,
/// where they have it recorded; for an app they do not know the person says what they do in
/// it, since that decides whether other people would be heard.
fn toggle_app(mtm: MainThreadMarker, row: &AppRow, index: usize) {
    let (id, was_on) = (row.bundle_id.clone(), row.is_on());
    let settle = move |role: Option<Role>| match role {
        Some(role) => deliver(Change::App(id.clone(), role)),
        // Nothing was chosen: the switch goes back to where it was.
        None => OPEN.with(|open| {
            if let Some(AppControl::Switch(switch)) = open.borrow().as_ref().and_then(|open| open.controls.apps.get(index).cloned().flatten()) {
                form::set_switch(&switch, was_on);
            }
        }),
    };
    if was_on {
        return settle(Some(Role::Never));
    }
    match sov_core::policy::AppRules::own_role(&row.bundle_id) {
        Some(own) => settle(Some(own)),
        None => ask_role(mtm, window().as_deref(), ROLE_KEY, &row.name, false, settle),
    }
}

/// The Settings window, while it is open: what its questions are sheets on.
pub fn window() -> Option<Retained<NSWindow>> {
    OPEN.with(|open| open.borrow().as_ref().map(|open| open.window.clone()))
}

/// The key of this window's question about an app (`alert.rs`: one alert under a key).
const ROLE_KEY: &str = "role";

/// Asks what a person does in an app, which decides how it is recorded, in a sheet on
/// `window`; `then` gets the answer, none for Cancel. `never`: whether it is to be asked
/// about never recording it too, where nothing else on the window says so.
pub fn ask_role(mtm: MainThreadMarker, window: Option<&NSWindow>, key: &'static str, name: &str, never: bool, then: impl Fn(Option<Role>) + 'static) {
    let (spec, roles) = role_spec(key, name, never);
    crate::alert::present(mtm, spec, window, move |button| then(roles.get(button).copied()));
}

/// That question as an alert, and the role each of its buttons before Cancel stands for.
/// Return answers none of them: an app taken for dictation is recorded on speakers too, and
/// who talks with others in it is to say so.
pub fn role_spec(key: &'static str, name: &str, never: bool) -> (AlertSpec, Vec<Role>) {
    let mut roles = vec![Role::Dictation, Role::Meeting];
    let mut buttons: Vec<String> = vec!["Dictation".into(), "Meetings".into()];
    if never {
        roles.push(Role::Never);
        buttons.push("Never Record It".into());
    }
    buttons.push("Cancel".into());
    let spec = AlertSpec {
        key,
        title: format!("What do you use {name} for?"),
        text: "In meetings only your own voice is recorded, and only on headphones.".into(),
        cancel: Some(buttons.len() - 1),
        buttons,
        warning: false,
        destructive: None,
        to_choose: true,
        activate: true,
    };
    (spec, roles)
}

/// What a person is told who picks an app for private calls.
fn never_spec(name: &str) -> AlertSpec {
    AlertSpec {
        key: ROLE_KEY,
        title: format!("{name} is never recorded"),
        text: "It is an app for private calls, where the people you talk with were not asked.".into(),
        buttons: vec!["OK".into()],
        cancel: Some(0),
        warning: false,
        destructive: None,
        to_choose: false,
        activate: true,
    }
}

/// Has a person pick an app from the Mac to be recorded in, in a sheet on the window, and
/// then asks what they do in it.
fn add_app(mtm: MainThreadMarker) {
    let Some(window) = window() else { return };
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setCanChooseFiles(true);
    panel.setCanChooseDirectories(false);
    panel.setAllowsMultipleSelection(false);
    panel.setDirectoryURL(Some(&NSURL::fileURLWithPath(&NSString::from_str("/Applications"))));
    panel.setPrompt(Some(&NSString::from_str("Add")));
    panel.setMessage(Some(&NSString::from_str("Choose an app to be recorded in.")));
    // AppKit keeps the handler, and with it the panel, until the sheet is gone.
    let shown = panel.clone();
    let chosen = RcBlock::new(move |answer: NSModalResponse| {
        if answer != NSModalResponseOK {
            return;
        }
        let app = shown.URL().and_then(|url| url.path()).and_then(|path| crate::apps::at(std::path::Path::new(&path.to_string())));
        let Some(app) = app else { return };
        // The question is the window's next sheet: asked once the panel has left it.
        DispatchQueue::main().exec_async(move || {
            let Some(mtm) = MainThreadMarker::new() else { return };
            if sov_core::policy::is_private_call(&app.bundle_id) {
                return crate::alert::present(mtm, never_spec(&app.name), self::window().as_deref(), |_| {});
            }
            let id = app.bundle_id.clone();
            ask_role(mtm, self::window().as_deref(), ROLE_KEY, &app.name, false, move |role| {
                if let Some(role) = role {
                    deliver(Change::App(id.clone(), role));
                }
            });
        });
    });
    panel.beginSheetModalForWindow_completionHandler(&window, &chosen);
}

/// Asks before the history goes, in a sheet on the window: it cannot be brought back.
fn confirm_clear(mtm: MainThreadMarker) {
    let copy = OPEN.with(|open| open.borrow().as_ref().is_some_and(|open| open.shown.copy));
    crate::alert::present(mtm, clear_spec(copy), window().as_deref(), |button| {
        if button == 0 {
            deliver(Change::ClearHistory);
        }
    });
}

/// That question as an alert. `copy`: a copy of the history is kept in iCloud Drive.
pub fn clear_spec(copy: bool) -> AlertSpec {
    let mut text = "Your words and scores over time are deleted from this Mac. Recordings and bookmarks stay. You can’t undo this.".to_owned();
    if copy {
        text.push_str(" The copy in iCloud Drive goes too, and so does the history of any other Mac that keeps it.");
    }
    AlertSpec {
        key: "clear-history",
        title: "Clear your history?".into(),
        text,
        buttons: vec!["Clear History".into(), "Cancel".into()],
        cancel: Some(1),
        warning: true,
        destructive: Some(0),
        to_choose: false,
        activate: true,
    }
}

/// The first row of each pane while nothing can be changed.
fn stopped_row() -> Row {
    let mut row = Row::new("Nothing can be changed now", None)
        .detail("School of Voice is not watching the microphone. Quit it and open it again.");
    row.detail_color = Some(NSColor::systemRedColor());
    row
}

fn time_field(mtm: MainThreadMarker, at: (u32, u32), target: &ActionTarget) -> Retained<NSDatePicker> {
    let field = NSDatePicker::new(mtm);
    field.setDatePickerStyle(NSDatePickerStyle::TextFieldAndStepper);
    field.setDatePickerElements(NSDatePickerElementFlags::HourMinute);
    // In UTC a time of day is the same instant every day: no day on which the clock skips
    // the hour shown.
    field.setTimeZone(Some(&NSTimeZone::timeZoneForSecondsFromGMT(0)));
    field.setDateValue(&NSDate::dateWithTimeIntervalSince1970(seconds_of(at)));
    field.sizeToFit();
    form::wire(&field, target, tag::NIGHTLY);
    field
}

const UPDATES_DETAIL: &str = "Asks GitHub once a day, and sends nothing about you.";
const UPDATES_HELP: &str = "Asks GitHub when you open the School of Voice window, at most once a day, and sends nothing about \
                            you. Nothing is installed until you choose to.";

fn scorer_index(scorer: ScorerKind, language: Language) -> usize {
    engines_for(language, scorer).iter().position(|kind| *kind == scorer).unwrap_or(0)
}

fn language_index(language: Language) -> usize {
    Language::ALL.iter().position(|each| *each == language).unwrap_or(0)
}

/// The General pane and its controls: how the app itself behaves. The switches of opening
/// at login, of the Dock and of the check for updates.
fn general(mtm: MainThreadMarker, values: &SettingsValues, target: &ActionTarget) -> (Form, [Retained<NSSwitch>; 3]) {
    let mut form = Form::new(mtm, WIDTH);
    let dock = form::switch(mtm, values.dock, target, tag::DOCK);
    dock.setEnabled(values.running);
    let updates = form::switch(mtm, values.updates, target, tag::UPDATES);
    updates.setEnabled(values.running);
    // macOS keeps this one, so it needs nothing of the capture service.
    let login = form::switch(mtm, values.login.is_on(), target, tag::LOGIN);
    let mut login_row = Row::new("Open at login", Some(view(&login)))
        .help("Starts with no window when you log in, so that dictation is recorded without opening it first.");
    if let Some(wrong) = login_detail(&values.login) {
        login_row = login_row.detail(wrong);
        login_row.detail_color = Some(NSColor::systemRedColor());
    }
    let mut rows = Vec::new();
    if !values.running {
        rows.push(stopped_row());
    }
    // Asking by hand needs nothing of the capture service, and is the one way to ask with
    // the switch off or with no Dock icon, where the app has no menu of its own.
    let asking: Retained<NSView> = match values.checked {
        Checked::Asking => view(&form::spinner(mtm)),
        _ => view(&form::button(mtm, "Check Now", target, tag::CHECK_NOW)),
    };
    let mut version = Row::new(&format!("Version {}", crate::about::versions().0), Some(asking));
    version.detail = checked_line(values.checked).map(str::to_owned);
    rows.extend([
        login_row,
        Row::new("Show in the Dock", Some(view(&dock))).help("A click on the Dock icon opens the window. The menu bar item stays either way."),
        Row::new("Check for updates", Some(view(&updates))).detail(UPDATES_DETAIL).help(UPDATES_HELP),
        version,
    ]);
    // One group: with no heading to name a second, a wider gap would read as a slip.
    form.group(rows);
    (form, [login, dock, updates])
}

/// What the row of the version says came of asking.
fn checked_line(checked: Checked) -> Option<&'static str> {
    match checked {
        Checked::Not => None,
        Checked::Asking => Some("Asking GitHub…"),
        Checked::Newest => Some("This is the newest version."),
        Checked::NoAnswer => Some("GitHub gave no answer. Check your internet connection and try again."),
    }
}

/// The Scoring pane and its controls: the language, the engine with what is still to be
/// installed for it, and the time of the nightly run.
type ScoringPane = (Form, Retained<NSPopUpButton>, Retained<NSPopUpButton>, Retained<NSDatePicker>);

fn scoring(mtm: MainThreadMarker, values: &SettingsValues, target: &ActionTarget) -> ScoringPane {
    let mut form = Form::new(mtm, WIDTH);
    let nightly = time_field(mtm, values.nightly_at, target);
    let languages: Vec<String> = Language::ALL.iter().map(|language| language.name().to_owned()).collect();
    let language = form::popup(mtm, &languages, language_index(values.language), target, tag::LANGUAGE);
    let engines: Vec<String> = engines_for(values.language, values.scorer).into_iter().map(scorer_title).collect();
    let scorer = form::popup(mtm, &engines, scorer_index(values.scorer, values.language), target, tag::SCORER);
    for control in [&**nightly as &objc2_app_kit::NSControl, &**language, &**scorer] {
        control.setEnabled(values.running);
    }
    let mut rows = Vec::new();
    if !values.running {
        rows.push(stopped_row());
    }
    rows.push(Row::new("Language", Some(view(&language))).detail(LANGUAGE_DETAIL).help(LANGUAGE_HELP));
    if engines.len() > 1 {
        rows.push(Row::new("Scoring engine", Some(view(&scorer))).detail(SCORER_DETAIL).help(scorer_help(values.scorer, values.language)));
    }
    if let Some(install) = install_row(values) {
        // An install needs nothing of the capture service, so the button works without it.
        let trailing = match install.button {
            Some(title) => view(&form::button(mtm, title, target, tag::INSTALL)),
            None => view(&form::spinner(mtm)),
        };
        let mut row = Row::new(&install.title, Some(trailing)).detail(install.detail);
        if install.failed {
            row.detail_color = Some(NSColor::systemRedColor());
        }
        rows.push(row);
    }
    rows.push(
        Row::new("Score each day’s speech at", Some(view(&nightly)))
            .detail("If the Mac is asleep, when it wakes.")
            .help("The transcriber and the scoring engine run then, at low priority. A Mac asleep at that time runs them when it wakes."),
    );
    form.group(rows);
    (form, language, scorer, nightly)
}

/// The Storage pane and its controls: what is kept and for how long. The recordings, which
/// go after a time, and the history, which stays until it is cleared.
type StoragePane = (Form, Retained<NSPopUpButton>, Retained<NSSwitch>, Retained<NSSwitch>);

fn storage(mtm: MainThreadMarker, values: &SettingsValues, target: &ActionTarget) -> StoragePane {
    let mut form = Form::new(mtm, WIDTH);
    let days: Vec<String> = RETENTIONS.iter().copied().map(retention_title).collect();
    let retention = form::popup(mtm, &days, retention_index(values.retention_days), target, tag::RETENTION);
    retention.setEnabled(values.running);
    let history = form::switch(mtm, values.history, target, tag::HISTORY);
    history.setEnabled(values.running);
    let copy = form::switch(mtm, values.copy, target, tag::COPY);
    // A copy can always be turned off; on only where there is a history and a place for it.
    copy.setEnabled(values.running && (values.copy || (values.history && values.drive != Drive::Off)));
    if !values.running {
        form.group(vec![stopped_row()]);
    }

    form.heading("Recordings");
    // Showing a folder and clearing need nothing of the capture service.
    let show = form::button(mtm, "Show in Finder", target, tag::RECORDINGS);
    form::describe_button(&show, "Show the recordings in Finder", "The folder of the recordings still kept, with a folder for each day.");
    let mut keep = Row::new("Keep recordings for", Some(view(&retention)))
        .detail("Then deleted, with their transcripts.")
        .help("Recordings, what was said in them and how each word scored are removed after this. A shorter time takes effect within six hours.");
    keep.trailing.push(view(&show));
    form.group(vec![keep]);

    let (detail, wrong) = copy_detail(&values.drive);
    let mut copy_row = Row::new("Keep a copy in iCloud Drive", Some(view(&copy))).help(COPY_HELP);
    copy_row.detail = detail;
    if wrong {
        copy_row.detail_color = Some(NSColor::systemRedColor());
    }
    let keep = Row::new("Keep a history of words", Some(view(&history))).detail(HISTORY_DETAIL).help(HISTORY_HELP);
    // On a row of its own: it takes more than the switch over it is about.
    let clear = form::button(mtm, "Clear…", target, tag::CLEAR);
    form::describe_button(&clear, "Clear the history…", CLEAR_HELP);
    let clear_row = Row::new("Clear the history", Some(view(&clear))).detail(CLEAR_DETAIL).help(CLEAR_HELP);
    form.heading("History");
    form.group(vec![keep, copy_row, clear_row]);
    form.footnote("Recordings never leave this Mac.", None);
    (form, retention, history, copy)
}

/// The Recording pane and its controls: the microphone, the switch of the meetings, and,
/// while they are recorded, the output that decides whether one would be, with what a
/// person can say of it.
type Audio = (Form, Retained<NSPopUpButton>, Retained<NSSwitch>, Option<Retained<NSPopUpButton>>);

fn audio(mtm: MainThreadMarker, values: &SettingsValues, target: &ActionTarget) -> Audio {
    let mut form = Form::new(mtm, WIDTH);
    let (items, selected) = microphone_items(&values.microphones, values.microphone.as_deref());
    let microphone = form::popup(mtm, &items, selected, target, tag::MICROPHONE);
    microphone.setEnabled(values.running);
    let mut microphone_row = Row::new("Microphone", Some(view(&microphone)))
        .help("Follow the system's default unless your dictation tool is set to another microphone.");
    if microphone_missing(values) {
        microphone_row = microphone_row
            .detail("The microphone chosen is not connected. Nothing is recorded until it is, or another is chosen.");
        microphone_row.detail_color = Some(NSColor::systemRedColor());
    }
    let mut rows = Vec::new();
    if !values.running {
        rows.push(stopped_row());
    }
    rows.push(microphone_row);

    let meetings = form::switch(mtm, values.meetings, target, tag::MEETINGS);
    meetings.setEnabled(values.running);
    rows.push(Row::new("Record my side of meetings", Some(view(&meetings))).detail(MEETINGS_DETAIL).help(MEETINGS_HELP));
    // Which output counts as headphones only matters once meetings are recorded.
    let output = values.output.as_ref().filter(|_| values.meetings);
    let worn = output.filter(|output| !output.own_speakers).map(|output| {
        let worn = form::popup(mtm, &WORN.map(str::to_owned), usize::from(!output.headphones), target, tag::HEADPHONES);
        worn.setEnabled(values.running);
        worn
    });
    if values.meetings {
        let name = output.map_or("No sound output", |output| output.name.as_str());
        let mut row = Row::new(name, worn.as_ref().map(view)).detail(now_line(output));
        if worn.is_some() {
            row = row.help(OUTPUT_HELP);
        }
        rows.push(row);
    }
    form.group(rows);
    (form, microphone, meetings, worn)
}

/// Builds every pane for `values`; returns them and their controls.
fn build(mtm: MainThreadMarker, values: &SettingsValues, target: &ActionTarget) -> (Vec<PaneView>, Controls) {
    let pane = |pane: Pane, form: Form| {
        let (view, height) = form.finish();
        PaneView { pane, view: view.into_super(), height }
    };
    let (general_form, [login, dock, updates]) = general(mtm, values, target);
    let (audio_form, microphone, meetings, worn) = audio(mtm, values, target);
    let (scoring_form, language, scorer, nightly) = scoring(mtm, values, target);
    let (storage_form, retention, history, copy) = storage(mtm, values, target);
    let (apps_form, apps_foot, apps) = apps_pane(mtm, values, target);
    let panes = vec![
        pane(Pane::General, general_form),
        pane(Pane::Recording, audio_form),
        scrolling(mtm, Pane::Apps, apps_form, Some(apps_foot), TALLEST),
        pane(Pane::Scoring, scoring_form),
        pane(Pane::Storage, storage_form),
    ];
    let controls = Controls {
        microphone, retention, nightly, language, scorer, meetings, worn, login, dock, updates, history, copy, apps,
    };
    (panes, controls)
}

/// The tallest a list is: a longer one scrolls, as a list of apps does in System Settings.
const TALLEST: f64 = 560.0;

/// The room between a list that scrolls and what stays under it.
const UNDER_LIST: f64 = 12.0;

/// A pane of `form` with `foot` under it. Where the two are taller than `tallest` the
/// form scrolls, and the foot stays in sight under a hairline.
fn scrolling(mtm: MainThreadMarker, pane: Pane, form: Form, foot: Option<Form>, tallest: f64) -> PaneView {
    let (view, height) = form.finish();
    let foot = foot.map(Form::finish);
    let foot_height = foot.as_ref().map_or(0.0, |(_, height)| *height);
    let (list, under) = scroll_split(height, foot_height, tallest);
    let whole = form::FlippedView::new(mtm, NSSize::new(WIDTH, under + foot_height));
    if list < height {
        let scroll = NSScrollView::new(mtm);
        scroll.setHasVerticalScroller(true);
        scroll.setAutohidesScrollers(true);
        scroll.setDrawsBackground(false);
        scroll.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(WIDTH, list)));
        scroll.setDocumentView(Some(&view));
        whole.addSubview(&scroll);
        if foot.is_some() {
            let line = NSBox::new(mtm);
            line.setBoxType(NSBoxType::Separator);
            line.setFrame(NSRect::new(NSPoint::new(0.0, list), NSSize::new(WIDTH, 1.0)));
            whole.addSubview(&line);
        }
    } else {
        whole.addSubview(&view);
    }
    if let Some((foot, _)) = &foot {
        foot.setFrameOrigin(NSPoint::new(0.0, under));
        whole.addSubview(foot);
    }
    PaneView { pane, view: whole.into_super(), height: under + foot_height }
}

/// How a form `height` tall and a foot `foot` tall share a pane no taller than `tallest`:
/// how tall the form's part is (less than the form when it scrolls), and where the foot
/// starts. A form that fits has the foot as its next group.
fn scroll_split(height: f64, foot: f64, tallest: f64) -> (f64, f64) {
    if foot == 0.0 {
        let list = height.min(tallest);
        return (list, list);
    }
    let joined = height - form::BOTTOM + form::GROUP_GAP;
    if joined + foot <= tallest {
        (height, joined)
    } else {
        let list = tallest - foot - UNDER_LIST;
        (list, list + UNDER_LIST)
    }
}

/// Opens the window (or brings it to the front) with `values`; each change a person makes
/// goes to `on_change`.
pub fn show(mtm: MainThreadMarker, values: SettingsValues, on_change: impl Fn(Change) + 'static) {
    HANDLER.with(|handler| *handler.borrow_mut() = Some(Rc::new(on_change)));
    let existing = OPEN.with(|open| open.borrow().as_ref().map(|open| open.window.clone()));
    let window = match existing {
        Some(window) => {
            if !window.isVisible() {
                // An answer of another day is not this one's.
                set_checked(Checked::Not);
            }
            apply(values);
            window
        }
        None => {
            let window = create(mtm, values, Pane::default());
            window.center();
            window
        }
    };
    #[allow(deprecated)] // An accessory app is not brought forward by the cooperative call.
    NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
    window.makeKeyAndOrderFront(None);
    // Coming to the front the window gives the keyboard to the first field it finds, which
    // is the hour of the night's run: it is taken back, as on a change of pane.
    window.makeFirstResponder(None);
}

/// Whether the window is on screen.
pub fn is_open() -> bool {
    OPEN.with(|open| open.borrow().as_ref().is_some_and(|open| open.window.isVisible()))
}

/// Creates the window (not shown) on `pane` and makes it the open one.
fn create(mtm: MainThreadMarker, values: SettingsValues, pane: Pane) -> Retained<NSWindow> {
    let target = ActionTarget::new(mtm, clicked);
    let (panes, controls) = build(mtm, &values, &target);
    let height = panes.iter().find(|built| built.pane == pane).map_or(300.0, |built| built.height);
    // SAFETY: a fresh allocation, a valid frame and style; released only by us.
    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(WIDTH, height)),
            // Not to the Dock: a settings window is closed, as in the Mac's own apps.
            NSWindowStyleMask::Titled | NSWindowStyleMask::Closable,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    // SAFETY: the window is owned by OPEN until the app quits; AppKit must not release it on close.
    unsafe { window.setReleasedWhenClosed(false) };
    window.setTabbingMode(objc2_app_kit::NSWindowTabbingMode::Disallowed);
    // It never reopens by itself when macOS reopens the app at login.
    window.setRestorable(false);
    let delegate = Delegate::new(mtm, target.clone());
    let toolbar = NSToolbar::initWithIdentifier(NSToolbar::alloc(mtm), &NSString::from_str("SchoolOfVoiceSettings"));
    toolbar.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    toolbar.setDisplayMode(NSToolbarDisplayMode::IconAndLabel);
    toolbar.setAllowsUserCustomization(false);
    toolbar.setAutosavesConfiguration(false);
    window.setToolbar(Some(&toolbar));
    window.setToolbarStyle(NSWindowToolbarStyle::Preference);
    window.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    // Full Keyboard Access: Tab reaches every control of the pane shown, as panes swap.
    window.setAutorecalculatesKeyViewLoop(true);
    OPEN.with(|open| {
        *open.borrow_mut() = Some(Open {
            window: window.clone(),
            toolbar,
            _delegate: delegate,
            target,
            panes,
            pane,
            controls,
            shown: values,
        })
    });
    install_pane(pane, false);
    window
}

/// Shows `pane` (a toolbar click).
fn select(pane: Pane, animate: bool) {
    let same = OPEN.with(|open| open.borrow().as_ref().is_none_or(|open| open.pane == pane));
    if !same {
        install_pane(pane, animate);
    }
}

/// Makes `pane` the window's content: its title, the toolbar's selection, its view and its
/// height, the top-left edge kept. The resize runs outside the window's borrow (an animated
/// one runs the event loop).
fn install_pane(pane: Pane, animate: bool) {
    let Some((window, toolbar, content, height)) = OPEN.with(|open| {
        let mut open = open.borrow_mut();
        let open = open.as_mut()?;
        let built = open.panes.iter().find(|built| built.pane == pane)?;
        open.pane = pane;
        Some((open.window.clone(), open.toolbar.clone(), built.view.clone(), built.height))
    }) else {
        return;
    };
    window.setTitle(&NSString::from_str(pane.title()));
    toolbar.setSelectedItemIdentifier(Some(&NSString::from_str(pane.id())));
    let frame = window.frame();
    let grow = height - window.contentRectForFrameRect(frame).size.height;
    let target = NSRect::new(
        NSPoint::new(frame.origin.x, frame.origin.y - grow),
        NSSize::new(frame.size.width, frame.size.height + grow),
    );
    window.setContentView(Some(&content));
    // No control has the keyboard until a person gives it to one: a key pressed as the pane
    // opens is not to change the hour of the night's run.
    window.setInitialFirstResponder(Some(&content));
    window.makeFirstResponder(None);
    if grow.abs() >= 0.5 {
        // With Reduce Motion the window takes its new height at once.
        let still = objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion();
        window.setFrame_display_animate(target, true, animate && !still && window.isVisible());
    }
}

/// Shows fresh values on every pane: the controls change in place, or the panes are rebuilt
/// when their rows or words change. Values equal to the ones shown still set the controls:
/// a click whose change could not be kept moved a control away from them.
pub fn apply(values: SettingsValues) {
    let rebuild = OPEN.with(|open| {
        let mut open = open.borrow_mut();
        let Some(open) = open.as_mut() else { return false };
        // What came of asking for a newer version is this window's own to remember.
        let values = SettingsValues { checked: open.shown.checked, ..values };
        if open.shown.shape() != values.shape() {
            open.shown = values;
            return true;
        }
        let controls = &open.controls;
        let selected = microphone_items(&values.microphones, values.microphone.as_deref()).1;
        controls.microphone.selectItemAtIndex(selected as isize);
        controls.retention.selectItemAtIndex(retention_index(values.retention_days) as isize);
        // Left alone while it says the same: a time being typed is not put back to its start.
        if clock_of(controls.nightly.dateValue().timeIntervalSince1970()) != values.nightly_at {
            controls.nightly.setDateValue(&NSDate::dateWithTimeIntervalSince1970(seconds_of(values.nightly_at)));
        }
        controls.language.selectItemAtIndex(language_index(values.language) as isize);
        controls.scorer.selectItemAtIndex(scorer_index(values.scorer, values.language) as isize);
        form::set_switch(&controls.meetings, values.meetings);
        if let (Some(worn), Some(output)) = (&controls.worn, &values.output) {
            worn.selectItemAtIndex(isize::from(!output.headphones));
        }
        form::set_switch(&controls.login, values.login.is_on());
        form::set_switch(&controls.dock, values.dock);
        form::set_switch(&controls.updates, values.updates);
        form::set_switch(&controls.history, values.history);
        form::set_switch(&controls.copy, values.copy);
        controls.copy.setEnabled(values.running && (values.copy || (values.history && values.drive != Drive::Off)));
        open.shown = values;
        false
    });
    if rebuild {
        // After the current event: the control that sent it is still on the stack.
        DispatchQueue::main().exec_async(|| {
            if let Some(mtm) = MainThreadMarker::new() {
                rebuild_now(mtm);
            }
        });
    }
}

/// Says beside Check Now how asking goes, while the window is there to say it.
pub fn set_checked(checked: Checked) {
    let changed = OPEN.with(|open| {
        open.borrow_mut().as_mut().is_some_and(|open| std::mem::replace(&mut open.shown.checked, checked) != checked)
    });
    if changed {
        // After the current event: the button that asked is still on the stack.
        DispatchQueue::main().exec_async(|| {
            if let Some(mtm) = MainThreadMarker::new() {
                rebuild_now(mtm);
            }
        });
    }
}

fn rebuild_now(mtm: MainThreadMarker) {
    let pane = OPEN.with(|open| {
        let mut open = open.borrow_mut();
        let open = open.as_mut()?;
        let (panes, controls) = build(mtm, &open.shown, &open.target);
        // The old views go after the current event: a control of theirs may be sending.
        let old = std::mem::replace(&mut open.panes, panes);
        form::release_later(old.into_iter().map(|built| built.view).collect::<Vec<_>>());
        open.controls = controls;
        Some(open.pane)
    });
    if let Some(pane) = pane {
        install_pane(pane, false);
    }
}

/// The window built on `pane` but not shown: for a picture of it, or for what it hands to
/// VoiceOver (`look.rs`).
pub fn prepared(mtm: MainThreadMarker, values: SettingsValues, pane: Pane) -> Retained<NSWindow> {
    create(mtm, values, pane)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn microphone(id: &str, name: &str, is_default: bool) -> Microphone {
        Microphone { id: id.into(), name: name.into(), is_default }
    }

    fn values() -> SettingsValues {
        SettingsValues::new(
            &Settings::default(),
            true,
            vec![microphone("a", "Desk", true), microphone("b", "Built-in", false)],
            Some(&SoundOutput { id: "out".into(), name: "Display".into(), headphones: false, own_speakers: false }),
            Outside::default(),
        )
    }

    #[test]
    fn another_language_is_scored_by_an_engine_that_scores_it() {
        let mut settings = Settings { scorer: ScorerKind::OpenPronounce, ..Settings::default() };
        Change::Language(Language::German).apply_to(&mut settings, None);
        assert_eq!((settings.language, settings.scorer), (Language::German, ScorerKind::Pronunciada));
        assert_eq!(Change::Language(Language::German).kind(), "language", "the log names no language");

        // With one engine offered there is nothing to choose, and none is spoken of that is
        // not offered. One that a command chose is in the row, beside the way back.
        for language in Language::ALL {
            assert_eq!(engines_for(language, ScorerKind::Pronunciada), ScorerKind::OFFERED);
        }
        assert_eq!(engines_for(Language::English, ScorerKind::OpenPronounce), ScorerKind::ALL);
        assert_eq!(scorer_index(ScorerKind::OpenPronounce, Language::English), 1);
        assert_eq!(scorer_index(ScorerKind::OpenPronounce, Language::German), 0);
        assert!(!scorer_help(ScorerKind::Pronunciada, Language::German).contains("OpenPronounce"));

        // The language is in what decides the rows: another one builds the pane again.
        let german = SettingsValues { language: Language::German, ..values() };
        assert_ne!(german.shape(), values().shape());
        assert_eq!(language_index(Language::German), 3);
    }

    #[test]
    fn an_app_is_listed_by_how_it_is_recorded_and_a_private_call_has_nothing_to_turn_on() {
        let row = |id: &str, role, unrecorded| AppRow { bundle_id: id.into(), name: "App".into(), path: None, role, unrecorded, recorded: false };
        let kind = |id, role| Kind::of(&row(id, role, 1));
        assert_eq!(kind("com.microsoft.VSCode", Some(Role::Dictation)), Kind::Dictation);
        assert_eq!(kind("com.apple.Safari", Some(Role::Meeting)), Kind::Meetings);
        // Turned off, an app stays where it was.
        assert_eq!(kind("com.microsoft.VSCode", Some(Role::Never)), Kind::Dictation);
        assert_eq!(kind("com.apple.Safari", Some(Role::Never)), Kind::Meetings);
        assert_eq!(kind("com.example.chat", None), Kind::New);
        assert_eq!(kind("com.apple.FaceTime", Some(Role::Never)), Kind::Calls);
        assert_eq!(Kind::Calls.heading(true), "Private Calls, Never Recorded");
        assert_ne!(Kind::Meetings.heading(true), Kind::Meetings.heading(false), "a switch that is on says that nothing comes of it");

        // Under a name only what the heading does not say.
        assert_eq!(app_detail(&row("com.apple.Safari", Some(Role::Meeting), 0)), None);
        assert_eq!(app_detail(&row("com.superduper.superwhisper", Some(Role::Tool), 0)).as_deref(), Some("In any app"));
        assert_eq!(app_detail(&row("com.example.chat", None, 1)).as_deref(), Some("Used the microphone once this week, not recorded"));
        assert_eq!(app_detail(&row("com.example.chat", None, 3)).as_deref(), Some("Used the microphone 3 times this week, not recorded"));
        assert!(row("x", Some(Role::Tool), 0).is_on() && !row("x", None, 3).is_on() && !row("x", Some(Role::Never), 0).is_on());
        // One that was recorded on headphones is as undecided as the others, and says so.
        let new = AppRow { recorded: true, ..row("com.example.chat", None, 0) };
        assert_eq!((Kind::of(&new), app_detail(&new).as_deref()), (Kind::New, Some("You were recorded in it on headphones")));

        // One nobody has decided about has no switch, and the choice it stands on says what is so:
        // on headphones it is recorded and on speakers not, for dictation on both, and from
        // Never on it is not at all.
        let id = "com.example.chat";
        let recorded = |settings: &Settings, headphones: bool| {
            let holder = sov_platform::MicHolder { pid: 1, app_bundle_id: Some(id.into()), process_bundle_id: Some(id.into()), executable: None, outputs: Vec::new() };
            let output = sov_platform::SoundOutput { id: "out".into(), name: "Out".into(), headphones, own_speakers: false };
            let now = sov_platform::MicSnapshot { holders: vec![holder], output: Some(output) };
            matches!(settings.verdict(&now, Some(id)), sov_core::policy::Verdict::Record { .. })
        };
        for (choice, on_headphones, on_speakers) in [(0, true, false), (1, true, true), (3, false, false)] {
            let mut settings = Settings::default();
            if let Some(role) = NEW_CHOICES[choice].1 {
                Change::App(id.into(), role).apply_to(&mut settings, None);
            }
            assert_eq!((recorded(&settings, true), recorded(&settings, false)), (on_headphones, on_speakers), "{}", NEW_CHOICES[choice].0);
        }

        let mut settings = Settings::default();
        Change::App("com.example.chat".into(), Role::Dictation).apply_to(&mut settings, None);
        Change::App("com.microsoft.VSCode".into(), Role::Never).apply_to(&mut settings, None);
        assert!(settings.rules.allows("com.example.chat") && settings.rules.blocks("com.microsoft.VSCode"));
        // Turned on again, an app of the lists is the lists' again, and nothing is kept of the choice.
        Change::App("com.microsoft.VSCode".into(), Role::Dictation).apply_to(&mut settings, None);
        assert_eq!(settings.rules.choices.len(), 1);
        assert_eq!(Change::App("com.example.chat".into(), Role::Never).kind(), "an app's role", "the log names no app");
    }

    #[test]
    fn every_pane_is_found_by_its_identifier_and_its_toolbar_item() {
        for pane in Pane::ALL {
            assert_eq!(Pane::from_id(pane.id()), Some(pane));
            assert_eq!(Pane::of_item_tag(pane.item_tag()), Some(pane));
        }
        assert_eq!(Pane::from_id("nowhere"), None);
        // No control's tag is taken for a pane, and no two controls have one tag.
        let controls = [
            tag::MICROPHONE,
            tag::RETENTION,
            tag::NIGHTLY,
            tag::MEETINGS,
            tag::HEADPHONES,
            tag::SCORER,
            tag::LANGUAGE,
            tag::ADD_APP,
            tag::INSTALL,
            tag::DOCK,
            tag::HISTORY,
            tag::COPY,
            tag::CLEAR,
            tag::UPDATES,
            tag::CHECK_NOW,
            tag::RECORDINGS,
            tag::LOGIN,
        ];
        for (index, control) in controls.iter().enumerate() {
            assert_eq!(Pane::of_item_tag(*control), None);
            assert!(!controls[index + 1..].contains(control), "tag {control} twice");
        }
    }

    #[test]
    fn the_microphone_list_starts_with_the_systems_default_and_names_it() {
        let microphones = [microphone("a", "Desk", true), microphone("b", "Built-in", false)];
        let (items, selected) = microphone_items(&microphones, None);
        assert_eq!(items, ["System Default (Desk)", "Desk", "Built-in"]);
        assert_eq!(selected, 0);
        assert_eq!(microphone_items(&microphones, Some("b")).1, 2);
        assert_eq!(microphone_items(&[], None).0, ["System Default"]);

        assert_eq!(microphone_at(&microphones, Some("b"), 0), None);
        assert_eq!(microphone_at(&microphones, None, 1), Some("a".into()));
        assert_eq!(microphone_at(&microphones, None, 2), Some("b".into()));
    }

    #[test]
    fn a_chosen_microphone_that_is_not_connected_keeps_its_place() {
        let microphones = [microphone("a", "Desk", true)];
        let (items, selected) = microphone_items(&microphones, Some("gone"));
        assert_eq!(items, ["System Default (Desk)", "Desk", "Not Connected"]);
        assert_eq!(selected, 2);
        // Choosing its entry again changes nothing.
        assert_eq!(microphone_at(&microphones, Some("gone"), 2), Some("gone".into()));
    }

    #[test]
    fn two_microphones_of_one_name_are_two_entries() {
        let microphones = [microphone("a", "USB Mic", false), microphone("b", "USB Mic", true)];
        let (items, selected) = microphone_items(&microphones, Some("b"));
        assert_eq!(items, ["System Default (USB Mic)", "USB Mic", "USB Mic"]);
        assert_eq!(selected, 2);
        assert_eq!(microphone_at(&microphones, None, 1), Some("a".into()));
    }

    #[test]
    fn a_time_of_day_goes_into_the_time_field_and_comes_back() {
        for at in [(0, 0), (2, 0), (2, 30), (13, 5), (23, 59)] {
            assert_eq!(clock_of(seconds_of(at)), at);
        }
        // The field may hand back the time on another day.
        assert_eq!(clock_of(seconds_of((2, 30)) + 3.0 * 86_400.0), (2, 30));
        assert_eq!(clock_of(seconds_of((2, 30)) - 86_400.0), (2, 30));
    }

    #[test]
    fn retention_reads_as_days_and_past_a_week_as_weeks() {
        let titles: Vec<String> = RETENTIONS.iter().copied().map(retention_title).collect();
        assert_eq!(titles, ["1 day", "2 days", "3 days", "4 days", "5 days", "6 days", "7 days", "2 weeks", "3 weeks"]);
        assert_eq!((retention_index(7), retention_index(14), retention_index(21)), (6, 7, 8));
        assert_eq!(retention_index(10), 7, "a time between two offered shows as the longer");
        assert_eq!(RETENTIONS.last().copied(), Some(sov_core::MAX_RETENTION_DAYS));
    }

    #[test]
    fn the_line_under_the_output_says_what_would_happen_now() {
        let output = |headphones| Output { name: "Out".into(), headphones, own_speakers: false };
        assert_eq!(now_line(Some(&output(true))), "A meeting now would be recorded.");
        assert!(now_line(Some(&output(false))).ends_with("the sound is on speakers."));
        assert_eq!(now_line(None), "A meeting now would not be recorded.");
    }

    #[test]
    fn a_change_is_made_in_the_settings_it_names_and_no_other() {
        let display = SoundOutput { id: "display".into(), name: "Display".into(), headphones: false, own_speakers: false };
        let mut settings = Settings::default();
        let before = settings.clone();

        // What asks for something to be done changes no setting.
        // Opening at login is kept by macOS, not here.
        for change in [Change::Looked, Change::Install, Change::ClearHistory, Change::ShowRecordings, Change::CheckNow, Change::Login(true)] {
            change.apply_to(&mut settings, Some(&display));
            assert_eq!(settings, before, "{change:?}");
        }

        Change::Microphone(Some("b".into())).apply_to(&mut settings, None);
        Change::RetentionDays(3).apply_to(&mut settings, None);
        Change::NightlyAt(4, 5).apply_to(&mut settings, None);
        Change::Meetings(true).apply_to(&mut settings, None);
        Change::Headphones(true).apply_to(&mut settings, Some(&display));
        Change::Scorer(ScorerKind::OpenPronounce).apply_to(&mut settings, None);
        assert_eq!(settings.scorer, ScorerKind::OpenPronounce);
        assert_eq!(settings.input_device.as_deref(), Some("b"));
        assert_eq!(settings.retention_days, 3);
        assert_eq!(settings.nightly_at, "04:05");
        assert!(settings.record_meetings && settings.is_headphones(&display));
        assert_eq!(settings.rules, before.rules, "who is recorded is not the window's to change");

        // With no sound output there is nothing to say it of.
        let mut settings = Settings::default();
        Change::Headphones(true).apply_to(&mut settings, None);
        assert_eq!(settings, before);

        Change::Dock(true).apply_to(&mut settings, None);
        Change::Copy(true).apply_to(&mut settings, None);
        assert!(settings.show_in_dock && settings.history_copy);
        // A history that is not kept has no copy, and a copy cannot be asked for without one.
        Change::History(false).apply_to(&mut settings, None);
        assert!(!settings.keep_history && !settings.history_copy);
        Change::Copy(true).apply_to(&mut settings, None);
        assert!(!settings.history_copy);
    }

    #[test]
    fn the_window_shows_the_settings_and_what_was_said_of_the_output() {
        let display = SoundOutput { id: "display".into(), name: "Display".into(), headphones: false, own_speakers: false };
        let mut settings = Settings { nightly_at: "03:30".into(), retention_days: 5, ..Settings::default() };
        settings.say_headphones(&display, true);
        let outside = Outside { login: Login::On, ..Outside::default() };
        let values = SettingsValues::new(&settings, true, Vec::new(), Some(&display), outside);
        assert!(values.login.is_on());
        assert_eq!((values.nightly_at, values.retention_days, values.meetings), ((3, 30), 5, true));
        assert_eq!((values.scorer, values.missing), (ScorerKind::Pronunciada, None));
        assert_eq!(values.output, Some(Output { name: "Display".into(), headphones: true, own_speakers: false }));
        assert_eq!(SettingsValues::new(&settings, true, Vec::new(), None, Outside::default()).output, None);
        assert_eq!((values.dock, values.history, values.copy), (false, true, false));
    }

    #[test]
    fn a_long_list_scrolls_and_what_adds_to_it_stays_under_it() {
        // Alone, a form is as tall as it is, up to the tallest.
        assert_eq!(scroll_split(300.0, 0.0, 560.0), (300.0, 300.0));
        assert_eq!(scroll_split(900.0, 0.0, 560.0), (560.0, 560.0));
        // A foot that fits is the form's next group: the form's room at the bottom is the gap between groups.
        assert_eq!(scroll_split(300.0, 100.0, 560.0), (300.0, 300.0 - form::BOTTOM + form::GROUP_GAP));
        // One that does not fit keeps its place at the bottom, and the form scrolls in what is left.
        let (list, under) = scroll_split(900.0, 100.0, 560.0);
        assert_eq!((list, under, under + 100.0), (448.0, 460.0, 560.0));
    }

    #[test]
    fn the_questions_of_settings_are_alerts_with_a_way_out() {
        let (spec, roles) = role_spec("role", "ChatGPT", false);
        assert_eq!((spec.title.as_str(), &spec.buttons[..]), ("What do you use ChatGPT for?", &["Dictation", "Meetings", "Cancel"].map(str::to_owned)[..]));
        assert_eq!((spec.cancel, roles), (Some(2), vec![Role::Dictation, Role::Meeting]));
        let (asked, roles) = role_spec("role-report", "Notes", true);
        assert_eq!((asked.buttons[2].as_str(), asked.cancel, roles[2]), ("Never Record It", Some(3), Role::Never), "asked from the Summary, where nothing else says never");
        // The call case: an app taken for dictation is recorded with the sound on speakers.
        assert!(spec.to_choose, "a Return typed too soon does not say that nobody else speaks there");
        assert_eq!(never_spec("FaceTime").buttons, ["OK"], "for a private call there is nothing to choose");
        // Clearing is marked as what cannot be undone, and Escape leaves the history alone.
        let clear = clear_spec(false);
        assert_eq!((clear.destructive, clear.cancel, clear.warning), (Some(0), Some(1), true));
        assert!(clear.text.contains("Recordings and bookmarks stay"), "{}", clear.text);
        assert!(clear_spec(true).text.contains("iCloud Drive") && !clear.text.contains("iCloud Drive"));
    }

    #[test]
    fn the_login_switch_is_on_while_macos_waits_and_its_line_says_what_is_in_the_way() {
        assert!(Login::On.is_on() && Login::Waiting.is_on());
        assert!(!Login::Off.is_on() && !Login::Problem("No.".into()).is_on());
        assert_eq!((login_detail(&Login::Off), login_detail(&Login::On)), (None, None), "the row does not move when the switch does");
        assert!(login_detail(&Login::Waiting).is_some_and(|waiting| waiting.contains("Login Items")));
        assert_eq!(login_detail(&Login::Problem("No.".into())), Some("No.".into()));
    }

    #[test]
    fn the_line_under_the_copy_says_what_is_in_the_way() {
        assert_eq!(copy_detail(&Drive::Ready), (None, false));
        assert_eq!(copy_detail(&Drive::Off), (Some("iCloud Drive is not turned on on this Mac.".into()), false));
        assert_eq!(copy_detail(&Drive::Problem("No room.".into())), (Some("No room.".into()), true));
    }

    #[test]
    fn what_is_not_installed_can_be_installed_from_the_window() {
        let second = Some(Missing::Scorer(ScorerKind::OpenPronounce));
        let chosen = SettingsValues { scorer: ScorerKind::OpenPronounce, missing: second, ..values() };
        assert_eq!(install_row(&values()), None, "nothing to install, no row");

        let row = install_row(&chosen).unwrap();
        assert_eq!((row.title.as_str(), row.button, row.failed), ("OpenPronounce is not installed", Some("Install"), false));
        assert!(row.detail.contains("2.3 GB"), "{}", row.detail);

        let running = install_row(&SettingsValues { install: Install::Running("the model".into()), ..chosen.clone() }).unwrap();
        assert_eq!((running.title.as_str(), running.button), ("Installing OpenPronounce", None), "a spinner, no second start");
        assert!(running.detail.starts_with("The model… "), "{}", running.detail);
        // A step with no name, or one that begins with a letter of more than one byte, is still a row.
        for step in ["", "élan"] {
            let odd = install_row(&SettingsValues { install: Install::Running(step.into()), ..chosen.clone() }).unwrap();
            assert!(odd.detail.contains("… This takes a few minutes."), "{}", odd.detail);
        }

        // Engines an earlier version of the app installed: an update, with what comes.
        let update = sov_core::engine::Update {
            changes: vec![sov_core::engine::Change { package: "pronunciada".into(), from: Some("1.3.0".into()), to: "1.6.0".into() }],
            bytes: 124_000_000,
        };
        let outdated = SettingsValues { missing: Some(Missing::Update(ScorerKind::Pronunciada)), update: Some(update), ..values() };
        let row = install_row(&outdated).unwrap();
        assert_eq!((row.title.as_str(), row.button, row.failed), ("An update of Pronunciada", Some("Update"), false));
        assert!(row.detail.starts_with("Nothing is scored until it is in. This version of School of Voice comes with Pronunciada 1.6.0 (yours is 1.3.0)"), "{}", row.detail);
        assert!(row.detail.ends_with("Whisper’s model stays as it is.") && !row.detail.contains("1.5 GB"), "{}", row.detail);
        let going = install_row(&SettingsValues { install: Install::Running("the models".into()), ..outdated.clone() }).unwrap();
        assert_eq!((going.title.as_str(), going.button), ("Updating Pronunciada", None));
        let stopped = install_row(&SettingsValues { install: Install::Failed("No network.".into()), ..outdated }).unwrap();
        assert_eq!((stopped.title.as_str(), stopped.detail.as_str(), stopped.button), ("Pronunciada could not be updated", "No network.", Some("Try Again")));

        let failed = install_row(&SettingsValues { install: Install::Failed("uv was not found.".into()), ..chosen }).unwrap();
        assert_eq!((failed.title.as_str(), failed.detail.as_str()), ("OpenPronounce could not be installed", "uv was not found."));
        assert_eq!((failed.button, failed.failed), (Some("Try Again"), true));

        // Nothing at all installed: the one button installs what the engine chosen needs.
        let nothing = SettingsValues { missing: Some(Missing::Engines), ..values() };
        let row = install_row(&nothing).unwrap();
        assert_eq!(row.title, "The engines are not installed");
        assert!(row.detail.contains("Whisper (1.5 GB)") && row.detail.contains("Pronunciada (0.4 GB)"), "{}", row.detail);
    }

    #[test]
    fn the_rows_are_rebuilt_only_when_their_words_change() {
        let shown = values();
        let flipped = SettingsValues { meetings: true, retention_days: 2, nightly_at: (5, 0), ..shown.clone() };
        assert_eq!(shown.shape(), flipped.shape(), "a switch, a pop-up and the time change in place");
        let flipped = SettingsValues { dock: true, history: false, ..shown.clone() };
        assert_eq!(shown.shape(), flipped.shape(), "switches change in place");
        let opened = SettingsValues { login: Login::On, ..shown.clone() };
        assert_eq!(shown.shape(), opened.shape(), "opening at login is a switch too");
        let waiting = SettingsValues { login: Login::Waiting, ..shown.clone() };
        assert_ne!(shown.shape(), waiting.shape(), "the row says what macOS is waiting for");
        let off = SettingsValues { drive: Drive::Off, ..shown.clone() };
        assert_ne!(shown.shape(), off.shape(), "the copy's row says that iCloud Drive is off");
        let copied = SettingsValues { copy: true, ..shown.clone() };
        assert_ne!(shown.shape(), copied.shape(), "clearing says that the copy goes too");
        let chosen = SettingsValues { microphone: Some("b".into()), ..shown.clone() };
        assert_eq!(shown.shape(), chosen.shape(), "another microphone of the list is a selection");

        let moved = SettingsValues {
            output: Some(Output { name: "AirPods".into(), headphones: true, own_speakers: false }),
            ..shown.clone()
        };
        assert_ne!(shown.shape(), moved.shape(), "the row names the output");
        let asked = SettingsValues { checked: Checked::Newest, ..shown.clone() };
        assert_ne!(shown.shape(), asked.shape(), "the version's row says what came of asking");
        let unplugged = SettingsValues { microphones: shown.microphones[..1].to_vec(), ..shown.clone() };
        assert_ne!(shown.shape(), unplugged.shape());
        let stopped = SettingsValues { running: false, ..shown.clone() };
        assert_ne!(shown.shape(), stopped.shape());
        let other = SettingsValues { scorer: ScorerKind::OpenPronounce, ..shown.clone() };
        assert_ne!(shown.shape(), other.shape(), "the row says what the engine chosen does");
        let missing = SettingsValues { missing: Some(Missing::Scorer(ScorerKind::OpenPronounce)), ..other.clone() };
        assert_ne!(other.shape(), missing.shape(), "a row with a button appears when it is not installed");
        let running = SettingsValues { install: Install::Running("the model".into()), ..missing.clone() };
        assert_ne!(missing.shape(), running.shape(), "and says each step of the install");
        let gone = SettingsValues { microphone: Some("gone".into()), ..shown.clone() };
        assert!(microphone_missing(&gone) && !microphone_missing(&shown));
        assert_ne!(shown.shape(), gone.shape(), "the row says that it is not connected");
    }
}
