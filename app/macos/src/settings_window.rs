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
    NSDatePickerStyle, NSImage, NSModalResponse, NSModalResponseOK, NSOpenPanel, NSPopUpButton, NSScrollView, NSSwitch, NSTextField, NSToolbar,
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
    /// Whether the menu bar item's menu offers to pause.
    pub pauses: bool,
    /// Whether opening the window asks if a newer version is out.
    pub updates: bool,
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
    output: Option<&'a str>,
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
                .map(|output| Output { name: output.name.clone(), headphones: settings.is_headphones(output) }),
            login,
            dock: settings.show_in_dock,
            pauses: settings.pause_in_menu,
            updates: settings.check_for_updates,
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
            output: self.output.as_ref().map(|output| output.name.as_str()),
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
    /// The menu offers to pause, or does not.
    Pauses(bool),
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
            Change::Pauses(_) => "pauses in the menu",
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
            Change::Pauses(on) => settings.pause_in_menu = *on,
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
    pub const PAUSES: isize = 13;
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

const HISTORY_DETAIL: &str = "For each word that gave trouble or was practised: the day, how often it was said and how \
                              often weak, and its practice ratings. No recording and no sentence. Everything else goes \
                              with the recordings; this stays until you clear it.";

/// The line under the iCloud switch, and whether it says that something is wrong.
pub fn copy_detail(drive: &Drive) -> (String, bool) {
    match drive {
        Drive::Ready => (
            "The history as one file, School of Voice/history.json in your iCloud Drive, so that it outlives this \
             Mac and reaches another. macOS carries it; the app makes no connection. Recordings never go there."
                .into(),
            false,
        ),
        Drive::Off => ("iCloud Drive is not turned on on this Mac.".into(), false),
        Drive::Problem(why) => (why.clone(), true),
    }
}

/// The line under the login switch, and whether it says that something is in the way.
pub fn login_detail(login: &Login) -> (String, bool) {
    match login {
        Login::Off | Login::On => (
            "Starts with no window when you log in, so that dictation is recorded without opening it first."
                .into(),
            false,
        ),
        Login::Waiting => (
            "macOS is waiting for you to allow it: System Settings, General, Login Items & Extensions.".into(),
            true,
        ),
        Login::Problem(why) => (why.clone(), true),
    }
}

/// What the row of the language says under its title.
pub const LANGUAGE_DETAIL: &str =
    "Speech in any other language is left out: it is not written down or scored. Each language keeps its own history.";

/// The engines that score `language`, as the row of the scoring engine offers them.
fn engines_for(language: Language) -> Vec<ScorerKind> {
    Scoring::all(language).map(|by| by.scorer).collect()
}

/// What the row of the scoring engine says under its title.
pub fn scorer_detail(scorer: ScorerKind, language: Language) -> String {
    let engine = scorer_words(scorer);
    match ScorerKind::ALL.into_iter().find(|kind| !kind.scores(language)) {
        Some(other) => format!("{engine} {} scores English only.", other.name()),
        None => engine.to_owned(),
    }
}

fn scorer_words(scorer: ScorerKind) -> &'static str {
    match scorer {
        ScorerKind::OpenPronounce => {
            "Names the sound it heard in place of one it would not accept, and is strict about the ends of words. \
             Each engine keeps its own scores."
        }
        ScorerKind::Pronunciada => {
            "Judges whether a listener would take each word and sound. Each engine keeps its own scores."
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

const MEETINGS_DETAIL: &str = "Your microphone only, in a browser, Zoom, Teams, Webex or Slack, and only while the \
                               sound is on headphones: on speakers the microphone would hear the others. FaceTime, \
                               phone calls and calls in messengers are never recorded.";
/// What an app's row says under its name: how it is recorded, or that it was not.
pub fn app_detail(row: &AppRow, meetings: bool) -> String {
    match (row.role, row.unrecorded) {
        (Some(Role::Dictation), _) => "Dictation".to_owned(),
        (Some(Role::Tool), _) => "Dictation tool, in any app".to_owned(),
        (Some(Role::Meeting), _) if meetings => "Meetings, headphones only".to_owned(),
        (Some(Role::Meeting), _) => "Meetings, while they are turned on under Recording".to_owned(),
        (Some(Role::Never), _) => "Never recorded".to_owned(),
        (None, _) if row.recorded => "Dictation, while it is in front".to_owned(),
        (None, 1) => "Not recorded. Had the microphone once this week".to_owned(),
        (None, times) => format!("Not recorded. Had the microphone {times} times this week"),
    }
}

/// The pane of the apps: the ones on this Mac that the capture knows or met, each with its
/// switch, as System Settings lists apps under Privacy.
///
/// The list is one form and what adds to it another: a long list scrolls, and the button
/// that adds an app stays in sight under it.
fn apps_pane(mtm: MainThreadMarker, values: &SettingsValues, target: &ActionTarget) -> (Form, Form, Vec<Retained<NSSwitch>>) {
    let mut form = Form::new(mtm, WIDTH);
    let mut switches = Vec::new();
    let mut rows = Vec::new();
    if !values.running {
        rows.push(stopped_row());
    }
    for (index, app) in values.apps.iter().enumerate() {
        let switch = form::switch(mtm, app.is_on(), target, tag::APP + index as isize);
        switch.setEnabled(values.running);
        // An app that is no longer on this Mac keeps its place in the column of pictures.
        let icon = app.path.as_deref().map(crate::apps::icon).or_else(crate::apps::no_icon);
        let mut row = Row::new(&app.name, Some(view(&switch))).detail(app_detail(app, values.meetings));
        if let Some(icon) = icon {
            row = row.icon(icon);
        }
        rows.push(row);
        switches.push(switch);
    }
    if values.apps.is_empty() {
        rows.push(Row::new("No app that School of Voice knows is on this Mac", None));
    }
    form.group(rows);
    let mut foot = Form::under(mtm, WIDTH);
    let add = form::button(mtm, "Add App…", target, tag::ADD_APP);
    add.setEnabled(values.running);
    foot.group(vec![
        Row::new("Another app", Some(view(&add)))
            .detail("An app that is not listed is recorded only while it is in front."),
    ]);
    foot.footnote(
        "Dictation tools and the dictation of macOS are recorded in any app but one that is never recorded.",
        None,
    );
    (form, foot, switches)
}

const HEADPHONES_DETAIL: &str = "The sound goes there now. Turn this on for something worn on the ears that is not \
                                 known as headphones, such as a USB headset or headphones on a cable, and off for a \
                                 Bluetooth loudspeaker.";

/// Every line [`now_line`] can say; the longest decides the room the line gets.
const NOW_LINES: [&str; 4] = [
    "Meetings are not recorded.",
    "A meeting now would be recorded: the sound is on headphones.",
    "A meeting now would not be recorded: the sound is on speakers.",
    "A meeting now would not be recorded: the Mac has no sound output.",
];

/// What would happen to a meeting held now.
pub fn now_line(meetings: bool, output: Option<&Output>) -> &'static str {
    match (meetings, output) {
        (false, _) => NOW_LINES[0],
        (true, Some(output)) if output.headphones => NOW_LINES[1],
        (true, Some(_)) => NOW_LINES[2],
        (true, None) => NOW_LINES[3],
    }
}

/// The row that says what "headphones" is asked of.
pub fn headphones_title(name: &str) -> String {
    format!("Treat “{name}” as headphones")
}

/// The controls whose state is read and brought up to date, on every pane.
struct Controls {
    microphone: Retained<NSPopUpButton>,
    retention: Retained<NSPopUpButton>,
    nightly: Retained<NSDatePicker>,
    /// The switches of the apps, in the order of the list.
    apps: Vec<Retained<NSSwitch>>,
    language: Retained<NSPopUpButton>,
    scorer: Retained<NSPopUpButton>,
    meetings: Retained<NSSwitch>,
    /// Absent while the Mac has no sound output.
    headphones: Option<Retained<NSSwitch>>,
    now: Retained<NSTextField>,
    login: Retained<NSSwitch>,
    dock: Retained<NSSwitch>,
    pauses: Retained<NSSwitch>,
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
        tag::SCORER => Change::Scorer(*engines_for(open.shown.language).get(index(&controls.scorer))?),
        tag::INSTALL => Change::Install,
        tag::MEETINGS => Change::Meetings(form::is_on(&controls.meetings)),
        tag::HEADPHONES => Change::Headphones(form::is_on(controls.headphones.as_ref()?)),
        tag::LOGIN => Change::Login(form::is_on(&controls.login)),
        tag::DOCK => Change::Dock(form::is_on(&controls.dock)),
        tag::PAUSES => Change::Pauses(form::is_on(&controls.pauses)),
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
        DispatchQueue::main().exec_async(move || {
            if let (Some(row), Some(mtm)) = (row, MainThreadMarker::new()) {
                toggle_app(mtm, &row, index);
            }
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
/// where they have it recorded; for an app they do not know, or know as one for calls, the
/// person says what they do in it, since that decides whether other people would be heard.
fn toggle_app(mtm: MainThreadMarker, row: &AppRow, index: usize) {
    let (id, was_on) = (row.bundle_id.clone(), row.is_on());
    let settle = move |role: Option<Role>| match role {
        Some(role) => deliver(Change::App(id.clone(), role)),
        // Nothing was chosen: the switch goes back to where it was.
        None => OPEN.with(|open| {
            if let Some(switch) = open.borrow().as_ref().and_then(|open| open.controls.apps.get(index).cloned()) {
                form::set_switch(&switch, was_on);
            }
        }),
    };
    if was_on {
        return settle(Some(Role::Never));
    }
    match sov_core::policy::AppRules::own_role(&row.bundle_id) {
        Some(Role::Never) => ask_role(mtm, window().as_deref(), ROLE_KEY, &row.name, true, settle),
        Some(own) => settle(Some(own)),
        None => ask_role(mtm, window().as_deref(), ROLE_KEY, &row.name, false, settle),
    }
}

/// The Settings window, while it is open: what its questions are sheets on.
fn window() -> Option<Retained<NSWindow>> {
    OPEN.with(|open| open.borrow().as_ref().map(|open| open.window.clone()))
}

/// The key of this window's question about an app (`alert.rs`: one alert under a key).
const ROLE_KEY: &str = "role";

/// Asks what a person does in an app, which decides how it is recorded, in a sheet on
/// `window`; `then` gets the answer, none for Cancel. `calls`: the app is one for calls,
/// and can only be recorded as a meeting place.
pub fn ask_role(mtm: MainThreadMarker, window: Option<&NSWindow>, key: &'static str, name: &str, calls: bool, then: impl Fn(Option<Role>) + 'static) {
    let (spec, roles) = role_spec(key, name, calls);
    crate::alert::present(mtm, spec, window, move |button| then(roles.get(button).copied()));
}

/// That question as an alert, and the role each of its buttons before Cancel stands for.
pub fn role_spec(key: &'static str, name: &str, calls: bool) -> (AlertSpec, Vec<Role>) {
    let (title, text, answers) = role_question(name, calls);
    let mut buttons: Vec<String> = answers.iter().map(|(title, _)| (*title).to_owned()).collect();
    buttons.push("Cancel".into());
    let spec = AlertSpec { key, title, text, cancel: Some(buttons.len() - 1), buttons, warning: false, destructive: None, activate: true };
    (spec, answers.into_iter().map(|(_, role)| role).collect())
}

/// The words of that question, and the role each answer stands for.
fn role_question(name: &str, calls: bool) -> (String, String, Vec<(&'static str, Role)>) {
    if calls {
        (
            format!("Record your side of calls in {name}?"),
            "Other people speak there. Only your own voice is recorded, and only on headphones.".to_owned(),
            vec![("Record on Headphones", Role::Meeting)],
        )
    } else {
        (
            format!("What do you do in {name}?"),
            "If you talk with other people in it, only your own voice is recorded, and only on headphones."
                .to_owned(),
            vec![("I Dictate in It", Role::Dictation), ("I Talk with Others", Role::Meeting)],
        )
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
            let calls = sov_core::policy::AppRules::own_role(&app.bundle_id) == Some(Role::Never);
            let id = app.bundle_id.clone();
            ask_role(mtm, self::window().as_deref(), ROLE_KEY, &app.name, calls, move |role| {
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
    let text = if copy {
        "Every word's days, the days' counts and the averages by sound are removed from this Mac, and the copy \
         from iCloud Drive. A history kept on another Mac stays there, and does not come back to this one. This \
         cannot be undone."
    } else {
        "Every word's days, the days' counts and the averages by sound are removed from this Mac. This cannot be \
         undone."
    };
    AlertSpec {
        key: "clear-history",
        title: "Clear the history?".into(),
        text: text.into(),
        buttons: vec!["Clear".into(), "Cancel".into()],
        cancel: Some(1),
        warning: true,
        destructive: Some(0),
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

const UPDATES_DETAIL: &str = "Asks GitHub when you open the window, at most once a day, and sends nothing about you. \
                              Nothing is installed until you choose to.";

fn scorer_index(scorer: ScorerKind, language: Language) -> usize {
    engines_for(language).iter().position(|kind| *kind == scorer).unwrap_or(0)
}

fn language_index(language: Language) -> usize {
    Language::ALL.iter().position(|each| *each == language).unwrap_or(0)
}

/// The General pane and its controls: how the app itself behaves. The switches of opening
/// at login, of the Dock, of the menu's pauses and of the check for updates.
fn general(mtm: MainThreadMarker, values: &SettingsValues, target: &ActionTarget) -> (Form, [Retained<NSSwitch>; 4]) {
    let mut form = Form::new(mtm, WIDTH);
    let dock = form::switch(mtm, values.dock, target, tag::DOCK);
    dock.setEnabled(values.running);
    let pauses = form::switch(mtm, values.pauses, target, tag::PAUSES);
    pauses.setEnabled(values.running);
    let updates = form::switch(mtm, values.updates, target, tag::UPDATES);
    updates.setEnabled(values.running);
    // macOS keeps this one, so it needs nothing of the capture service.
    let login = form::switch(mtm, values.login.is_on(), target, tag::LOGIN);
    let (detail, wrong) = login_detail(&values.login);
    let mut login_row = Row::new("Open at login", Some(view(&login))).detail(detail);
    if wrong {
        login_row.detail_color = Some(NSColor::systemRedColor());
    }
    let mut rows = Vec::new();
    if !values.running {
        rows.push(stopped_row());
    }
    rows.extend([
        login_row,
        Row::new("Show in the Dock", Some(view(&dock)))
            .detail("A click on the Dock icon opens the window. The menu bar item stays either way."),
        Row::new("Show Pause in the menu", Some(view(&pauses))).detail(
            "The menu bar item offers to pause recording for an hour, until tomorrow, or until you resume.",
        ),
        Row::new("Check for updates", Some(view(&updates))).detail(UPDATES_DETAIL),
        // Asking by hand needs nothing of the capture service, and is the one way to ask
        // with the switch off or with no Dock icon, where the app has no menu of its own.
        Row::new(&format!("Version {}", crate::about::versions().0), Some(view(&form::button(mtm, "Check Now", target, tag::CHECK_NOW))))
            .detail("The School of Voice window opens and says what came of it."),
    ]);
    // One group: with no heading to name a second, a wider gap would read as a slip.
    form.group(rows);
    (form, [login, dock, pauses, updates])
}

/// The Scoring pane and its controls: the language, the engine with what is still to be
/// installed for it, and the time of the nightly run.
type ScoringPane = (Form, Retained<NSPopUpButton>, Retained<NSPopUpButton>, Retained<NSDatePicker>);

fn scoring(mtm: MainThreadMarker, values: &SettingsValues, target: &ActionTarget) -> ScoringPane {
    let mut form = Form::new(mtm, WIDTH);
    let nightly = time_field(mtm, values.nightly_at, target);
    let languages: Vec<String> = Language::ALL.iter().map(|language| language.name().to_owned()).collect();
    let language = form::popup(mtm, &languages, language_index(values.language), target, tag::LANGUAGE);
    let engines: Vec<String> = engines_for(values.language).iter().map(|kind| kind.name().to_owned()).collect();
    let scorer = form::popup(mtm, &engines, scorer_index(values.scorer, values.language), target, tag::SCORER);
    for control in [&**nightly as &objc2_app_kit::NSControl, &**language, &**scorer] {
        control.setEnabled(values.running);
    }
    let mut rows = Vec::new();
    if !values.running {
        rows.push(stopped_row());
    }
    rows.push(Row::new("Language", Some(view(&language))).detail(LANGUAGE_DETAIL));
    rows.push(Row::new("Scoring engine", Some(view(&scorer))).detail(scorer_detail(values.scorer, values.language)));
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
    rows.push(Row::new("Score each day's speech at", Some(view(&nightly))).detail(
        "The transcriber and the scoring engine run then, at low priority. A Mac asleep at that time runs \
         them when it wakes.",
    ));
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
    form.group(vec![
        Row::new("Keep recordings for", Some(view(&retention))).detail(
            "Clips, what was said in them and how each word scored are removed after this. A shorter time \
             takes effect within six hours.",
        ),
        // Showing a folder needs nothing of the capture service.
        Row::new("Recordings on this Mac", Some(view(&form::button(mtm, "Show in Finder", target, tag::RECORDINGS))))
            .detail("The folder of the clips still kept, a folder for each day."),
    ]);

    let (detail, wrong) = copy_detail(&values.drive);
    let mut copy_row = Row::new("Keep a copy in iCloud Drive", Some(view(&copy))).detail(detail);
    if wrong {
        copy_row.detail_color = Some(NSColor::systemRedColor());
    }
    // Clearing needs nothing of the capture service.
    let clear = form::button(mtm, "Clear…", target, tag::CLEAR);
    form.heading("History");
    form.group(vec![
        Row::new("Keep a history of words", Some(view(&history))).detail(HISTORY_DETAIL),
        copy_row,
        Row::new("Clear the history", Some(view(&clear))).detail(if values.copy {
            "Removes it from this Mac and the copy from iCloud Drive."
        } else {
            "Removes it from this Mac."
        }),
    ]);
    form.footnote("Recordings stay on this Mac. Recordings, transcripts and sentences are never part of the history.", None);
    (form, retention, history, copy)
}

/// The Recording pane and its controls: the microphone, the switch of the meetings, the switch
/// that says the output is headphones (absent without an output), and the line under them.
type Audio = (Form, Retained<NSPopUpButton>, Retained<NSSwitch>, Option<Retained<NSSwitch>>, Retained<NSTextField>);

fn audio(mtm: MainThreadMarker, values: &SettingsValues, target: &ActionTarget) -> Audio {
    let mut form = Form::new(mtm, WIDTH);
    let (items, selected) = microphone_items(&values.microphones, values.microphone.as_deref());
    let microphone = form::popup(mtm, &items, selected, target, tag::MICROPHONE);
    microphone.setEnabled(values.running);
    let mut microphone_row = Row::new("Microphone", Some(view(&microphone)));
    if microphone_missing(values) {
        microphone_row = microphone_row
            .detail("The microphone chosen is not connected. Nothing is recorded until it is, or another is chosen.");
        microphone_row.detail_color = Some(NSColor::systemRedColor());
    } else {
        microphone_row = microphone_row
            .detail("Follow the system's default unless your dictation tool is set to another microphone.");
    }
    let mut rows = Vec::new();
    if !values.running {
        rows.push(stopped_row());
    }
    rows.push(microphone_row);

    let meetings = form::switch(mtm, values.meetings, target, tag::MEETINGS);
    meetings.setEnabled(values.running);
    rows.push(Row::new("Record my side of meetings", Some(view(&meetings))).detail(MEETINGS_DETAIL));
    let headphones = values.output.as_ref().map(|output| {
        let headphones = form::switch(mtm, output.headphones, target, tag::HEADPHONES);
        // Which output counts as headphones only matters once meetings are recorded.
        headphones.setEnabled(values.running && values.meetings);
        rows.push(Row::new(&headphones_title(&output.name), Some(view(&headphones))).detail(HEADPHONES_DETAIL));
        headphones
    });
    if values.output.is_none() {
        rows.push(Row::new("No sound output", None).detail("The Mac has nowhere to play sound now."));
    }
    form.group(rows);
    let longest = NOW_LINES.iter().max_by_key(|line| line.len()).copied();
    let now = form.footnote(now_line(values.meetings, values.output.as_ref()), longest);
    form.footnote("The apps you are recorded in are under Apps.", None);
    (form, microphone, meetings, headphones, now)
}

/// Builds every pane for `values`; returns them and their controls.
fn build(mtm: MainThreadMarker, values: &SettingsValues, target: &ActionTarget) -> (Vec<PaneView>, Controls) {
    let pane = |pane: Pane, form: Form| {
        let (view, height) = form.finish();
        PaneView { pane, view: view.into_super(), height }
    };
    let (general_form, [login, dock, pauses, updates]) = general(mtm, values, target);
    let (audio_form, microphone, meetings, headphones, now) = audio(mtm, values, target);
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
        microphone, retention, nightly, language, scorer, meetings, headphones, now, login, dock, pauses, updates, history, copy, apps,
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
            NSWindowStyleMask::Titled | NSWindowStyleMask::Closable | NSWindowStyleMask::Miniaturizable,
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
        if let (Some(headphones), Some(output)) = (&controls.headphones, &values.output) {
            form::set_switch(headphones, output.headphones);
            headphones.setEnabled(values.running && values.meetings);
        }
        controls.now.setStringValue(&NSString::from_str(now_line(values.meetings, values.output.as_ref())));
        form::set_switch(&controls.login, values.login.is_on());
        form::set_switch(&controls.dock, values.dock);
        form::set_switch(&controls.pauses, values.pauses);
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
            Some(&SoundOutput { id: "out".into(), name: "Display".into(), headphones: false }),
            Outside::default(),
        )
    }

    #[test]
    fn another_language_is_scored_by_an_engine_that_scores_it() {
        let mut settings = Settings { scorer: ScorerKind::OpenPronounce, ..Settings::default() };
        Change::Language(Language::German).apply_to(&mut settings, None);
        assert_eq!((settings.language, settings.scorer), (Language::German, ScorerKind::Pronunciada));
        assert_eq!(Change::Language(Language::German).kind(), "language", "the log names no language");

        // The row of the engine offers what scores the language, and says who does not.
        assert_eq!(engines_for(Language::English), ScorerKind::ALL);
        assert_eq!(engines_for(Language::German), [ScorerKind::Pronunciada]);
        assert_eq!(scorer_index(ScorerKind::OpenPronounce, Language::English), 1);
        assert_eq!(scorer_index(ScorerKind::OpenPronounce, Language::German), 0);
        let english = scorer_detail(ScorerKind::Pronunciada, Language::English);
        let german = scorer_detail(ScorerKind::Pronunciada, Language::German);
        assert!(!english.contains("English only"), "{english}");
        assert_eq!(german, format!("{english} OpenPronounce scores English only."));

        // The language is in what decides the rows: another one builds the pane again.
        let german = SettingsValues { language: Language::German, ..values() };
        assert_ne!(german.shape(), values().shape());
        assert_eq!(language_index(Language::German), 3);
    }

    #[test]
    fn an_apps_row_says_how_it_is_recorded_and_its_question_decides_headphones() {
        let row = |role, unrecorded| AppRow { bundle_id: "com.example.App".into(), name: "App".into(), path: None, role, unrecorded, recorded: false };
        assert_eq!(app_detail(&row(Some(Role::Dictation), 0), true), "Dictation");
        assert_eq!(app_detail(&row(Some(Role::Meeting), 0), true), "Meetings, headphones only");
        assert!(app_detail(&row(Some(Role::Meeting), 0), false).ends_with("while they are turned on under Recording"));
        assert_eq!(app_detail(&row(Some(Role::Never), 4), true), "Never recorded");
        assert_eq!(app_detail(&row(None, 1), true), "Not recorded. Had the microphone once this week");
        assert_eq!(app_detail(&row(None, 3), true), "Not recorded. Had the microphone 3 times this week");
        assert!(row(Some(Role::Tool), 0).is_on() && !row(None, 3).is_on() && !row(Some(Role::Never), 0).is_on());
        // A new app that was recorded in front says so and is on, whatever it missed behind the others.
        let new = AppRow { recorded: true, ..row(None, 2) };
        assert_eq!((app_detail(&new, true).as_str(), new.is_on()), ("Dictation, while it is in front", true));

        // The call case: an app for calls can only become a meeting place, and an app nobody
        // knows becomes one when the person talks with others in it. Neither answer records
        // other people on speakers.
        let (message, text, answers) = role_question("FaceTime", true);
        assert_eq!((message.as_str(), answers), ("Record your side of calls in FaceTime?", vec![("Record on Headphones", Role::Meeting)]));
        assert!(text.ends_with("only on headphones."), "{text}");
        let (message, _, answers) = role_question("ChatGPT", false);
        assert_eq!(message, "What do you do in ChatGPT?");
        assert_eq!(answers, [("I Dictate in It", Role::Dictation), ("I Talk with Others", Role::Meeting)]);

        let mut settings = Settings::default();
        Change::App("com.openai.chat".into(), Role::Dictation).apply_to(&mut settings, None);
        Change::App("com.microsoft.VSCode".into(), Role::Never).apply_to(&mut settings, None);
        assert!(settings.rules.allows("com.openai.chat") && settings.rules.blocks("com.microsoft.VSCode"));
        // Turned on again, an app of the lists is the lists' again, and nothing is kept of the choice.
        Change::App("com.microsoft.VSCode".into(), Role::Dictation).apply_to(&mut settings, None);
        assert_eq!(settings.rules.choices.len(), 1);
        assert_eq!(Change::App("com.openai.chat".into(), Role::Never).kind(), "an app's role", "the log names no app");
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
            tag::PAUSES,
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
    fn the_line_under_meetings_says_what_would_happen_now() {
        let output = |headphones| Output { name: "Out".into(), headphones };
        assert_eq!(now_line(false, Some(&output(true))), "Meetings are not recorded.");
        assert!(now_line(true, Some(&output(true))).starts_with("A meeting now would be recorded"));
        assert!(now_line(true, Some(&output(false))).ends_with("the sound is on speakers."));
        assert!(now_line(true, None).ends_with("the Mac has no sound output."));
        for line in [now_line(false, None), now_line(true, None)] {
            assert!(NOW_LINES.contains(&line), "room is kept for every line");
        }
    }

    #[test]
    fn a_change_is_made_in_the_settings_it_names_and_no_other() {
        let display = SoundOutput { id: "display".into(), name: "Display".into(), headphones: false };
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
        Change::Pauses(false).apply_to(&mut settings, None);
        assert!(settings.show_in_dock && settings.history_copy && !settings.pause_in_menu);
        // A history that is not kept has no copy, and a copy cannot be asked for without one.
        Change::History(false).apply_to(&mut settings, None);
        assert!(!settings.keep_history && !settings.history_copy);
        Change::Copy(true).apply_to(&mut settings, None);
        assert!(!settings.history_copy);
    }

    #[test]
    fn the_window_shows_the_settings_and_what_was_said_of_the_output() {
        let display = SoundOutput { id: "display".into(), name: "Display".into(), headphones: false };
        let mut settings = Settings { nightly_at: "03:30".into(), retention_days: 5, ..Settings::default() };
        settings.say_headphones(&display, true);
        let outside = Outside { login: Login::On, ..Outside::default() };
        let values = SettingsValues::new(&settings, true, Vec::new(), Some(&display), outside);
        assert!(values.login.is_on());
        assert_eq!((values.nightly_at, values.retention_days, values.meetings), ((3, 30), 5, true));
        assert_eq!((values.scorer, values.missing), (ScorerKind::Pronunciada, None));
        assert_eq!(values.output, Some(Output { name: "Display".into(), headphones: true }));
        assert_eq!(SettingsValues::new(&settings, true, Vec::new(), None, Outside::default()).output, None);
        assert_eq!((values.dock, values.pauses, values.history, values.copy), (false, true, true, false));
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
        assert_eq!(spec.buttons, ["I Dictate in It", "I Talk with Others", "Cancel"]);
        assert_eq!((spec.cancel, roles), (Some(2), vec![Role::Dictation, Role::Meeting]));
        let (spec, roles) = role_spec("role", "FaceTime", true);
        assert_eq!((spec.buttons.len(), spec.cancel, roles), (2, Some(1), vec![Role::Meeting]));
        // Clearing is marked as what cannot be undone, and Escape leaves the history alone.
        let clear = clear_spec(false);
        assert_eq!((clear.destructive, clear.cancel, clear.warning), (Some(0), Some(1), true));
        assert!(clear_spec(true).text.contains("iCloud Drive") && !clear.text.contains("iCloud Drive"));
    }

    #[test]
    fn the_login_switch_is_on_while_macos_waits_and_its_line_says_what_is_in_the_way() {
        assert!(Login::On.is_on() && Login::Waiting.is_on());
        assert!(!Login::Off.is_on() && !Login::Problem("No.".into()).is_on());
        assert_eq!(login_detail(&Login::Off), login_detail(&Login::On), "the row does not move when the switch does");
        assert!(!login_detail(&Login::On).1);
        let (waiting, wrong) = login_detail(&Login::Waiting);
        assert!(waiting.contains("Login Items") && wrong, "{waiting}");
        assert_eq!(login_detail(&Login::Problem("No.".into())), ("No.".into(), true));
    }

    #[test]
    fn the_line_under_the_copy_says_where_it_goes_or_what_is_in_the_way() {
        let (ready, wrong) = copy_detail(&Drive::Ready);
        assert!(ready.contains("history.json") && ready.contains("Recordings never go there") && !wrong, "{ready}");
        assert_eq!(copy_detail(&Drive::Off), ("iCloud Drive is not turned on on this Mac.".into(), false));
        assert_eq!(copy_detail(&Drive::Problem("No room.".into())), ("No room.".into(), true));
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
        let flipped = SettingsValues { dock: true, pauses: false, history: false, ..shown.clone() };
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
            output: Some(Output { name: "AirPods".into(), headphones: true }),
            ..shown.clone()
        };
        assert_ne!(shown.shape(), moved.shape(), "the row names the output");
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
