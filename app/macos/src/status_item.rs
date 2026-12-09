//! The menu bar item and its menu.
//!
//! Menu items call a small Objective-C target ([`MenuTarget`]) that forwards each click as a
//! [`MenuAction`] to the handler installed with [`set_action_handler`]. What the menu shows
//! is decided by pure functions of a [`MenuState`] ([`items`], [`status_line`],
//! [`glyph_for`]); [`StatusItem::update`] only applies them. Main thread only.

use std::cell::RefCell;

use chrono::{DateTime, Days, Local};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject, Sel};
use objc2::{MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSColor, NSControlStateValueOff, NSControlStateValueOn, NSImage, NSMenu, NSMenuDelegate, NSMenuItem, NSStatusBar,
    NSStatusItem, NSVariableStatusItemLength,
};
use objc2_foundation::{MainThreadMarker, NSObject, NSObjectProtocol, NSString};
use sov_core::UnixMillis;
use sov_core::capture::Status;
use sov_core::paths::local_date;

use crate::glyph::{self, Glyph};
use crate::mic_access::MicAccess;

/// What a menu click asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuAction {
    /// The menu is about to show: time to bring it up to date.
    Opening,
    PauseForAnHour,
    PauseUntilTomorrow,
    Pause,
    Resume,
    /// Start or stop recording one's own side of meetings.
    ToggleMeetings,
    /// Say that where the sound goes now is headphones, or that it is not.
    ToggleHeadphones,
    /// Have macOS ask for microphone access.
    AllowMicrophone,
    /// Open System Settings where microphone access is given.
    OpenMicrophoneSettings,
    /// Open the report: what to work on.
    OpenReport,
    ShowClips,
    Quit,
}

type ActionHandler = Box<dyn Fn(MenuAction)>;

thread_local! {
    static HANDLER: RefCell<Option<ActionHandler>> = const { RefCell::new(None) };
}

/// Installs the function that receives menu clicks (main thread).
pub fn set_action_handler(handler: impl Fn(MenuAction) + 'static) {
    HANDLER.with(|h| *h.borrow_mut() = Some(Box::new(handler)));
}

fn dispatch(action: MenuAction) {
    // Taken out while it runs, so a handler that brings the menu up again cannot meet its
    // own borrow inside an Objective-C callback.
    let handler = HANDLER.with(|h| h.borrow_mut().take());
    if let Some(handler) = handler {
        handler(action);
        HANDLER.with(|h| {
            let mut slot = h.borrow_mut();
            if slot.is_none() {
                *slot = Some(handler);
            }
        });
    }
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements; MenuTarget does not implement Drop.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[name = "SOVMenuTarget"]
    pub struct MenuTarget;

    // SAFETY: NSObjectProtocol has no safety requirements.
    unsafe impl NSObjectProtocol for MenuTarget {}

    // SAFETY: the one method implemented has the signature the protocol declares.
    unsafe impl NSMenuDelegate for MenuTarget {
        #[unsafe(method(menuNeedsUpdate:))]
        fn menu_needs_update(&self, _menu: &NSMenu) {
            dispatch(MenuAction::Opening);
        }
    }

    impl MenuTarget {
        // SAFETY (all methods): action signature `- (void)name:(id)sender`.
        #[unsafe(method(pauseForAnHour:))]
        fn pause_for_an_hour(&self, _sender: Option<&AnyObject>) {
            dispatch(MenuAction::PauseForAnHour);
        }

        #[unsafe(method(pauseUntilTomorrow:))]
        fn pause_until_tomorrow(&self, _sender: Option<&AnyObject>) {
            dispatch(MenuAction::PauseUntilTomorrow);
        }

        #[unsafe(method(pause:))]
        fn pause(&self, _sender: Option<&AnyObject>) {
            dispatch(MenuAction::Pause);
        }

        #[unsafe(method(resume:))]
        fn resume(&self, _sender: Option<&AnyObject>) {
            dispatch(MenuAction::Resume);
        }

        #[unsafe(method(toggleMeetings:))]
        fn toggle_meetings(&self, _sender: Option<&AnyObject>) {
            dispatch(MenuAction::ToggleMeetings);
        }

        #[unsafe(method(toggleHeadphones:))]
        fn toggle_headphones(&self, _sender: Option<&AnyObject>) {
            dispatch(MenuAction::ToggleHeadphones);
        }

        #[unsafe(method(allowMicrophone:))]
        fn allow_microphone(&self, _sender: Option<&AnyObject>) {
            dispatch(MenuAction::AllowMicrophone);
        }

        #[unsafe(method(openMicrophoneSettings:))]
        fn open_microphone_settings(&self, _sender: Option<&AnyObject>) {
            dispatch(MenuAction::OpenMicrophoneSettings);
        }

        #[unsafe(method(openReport:))]
        fn open_report(&self, _sender: Option<&AnyObject>) {
            dispatch(MenuAction::OpenReport);
        }

        #[unsafe(method(showClips:))]
        fn show_clips(&self, _sender: Option<&AnyObject>) {
            dispatch(MenuAction::ShowClips);
        }

        #[unsafe(method(quit:))]
        fn quit(&self, _sender: Option<&AnyObject>) {
            dispatch(MenuAction::Quit);
        }
    }
);

impl MenuTarget {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        // SAFETY: NSObject's init on a freshly allocated instance.
        unsafe { msg_send![super(this), init] }
    }
}

/// Where the sound goes, as the menu shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Output {
    pub name: String,
    /// Worn on the ears: what the person said about it, else what the system knows.
    pub headphones: bool,
}

/// What the menu shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MenuState {
    /// The capture service's state; `None` when it is not running.
    pub status: Option<Status>,
    pub clips_today: u32,
    /// The last thing that went wrong, in words for a person. Gone with the next clip kept.
    pub problem: Option<String>,
    pub mic_access: MicAccess,
    /// Whether one's own side of meetings is recorded.
    pub meetings: bool,
    pub output: Option<Output>,
}

/// One entry of the menu. Each exists once; [`items`] says which show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    StatusLine,
    Today,
    Separator(u8),
    PauseForAnHour,
    PauseUntilTomorrow,
    Pause,
    Resume,
    Meetings,
    Headphones,
    Problem,
    MicrophoneOff,
    AllowMicrophone,
    OpenMicrophoneSettings,
    OpenReport,
    ShowClips,
    Quit,
}

/// Every entry that may show, in menu order.
fn all_items() -> Vec<Item> {
    use Item::*;
    vec![
        StatusLine,
        Today,
        Separator(0),
        PauseForAnHour,
        PauseUntilTomorrow,
        Pause,
        Resume,
        Separator(1),
        Meetings,
        Headphones,
        Separator(4),
        Problem,
        MicrophoneOff,
        AllowMicrophone,
        OpenMicrophoneSettings,
        Separator(2),
        OpenReport,
        ShowClips,
        Separator(3),
        Quit,
    ]
}

/// The entries that show for `state`, in menu order.
pub fn items(state: &MenuState) -> Vec<Item> {
    use Item::*;
    let mut out = vec![StatusLine, Today, Separator(0)];
    if matches!(state.status, Some(Status::Paused { .. })) {
        out.push(Resume);
    } else {
        out.extend([PauseForAnHour, PauseUntilTomorrow, Pause]);
    }
    out.extend([Separator(1), Meetings]);
    // Which output counts as headphones only matters once meetings are recorded.
    if state.meetings && state.output.is_some() {
        out.push(Headphones);
    }
    out.push(Separator(4));

    let before = out.len();
    if state.problem.is_some() {
        out.push(Problem);
    }
    match state.mic_access {
        MicAccess::Allowed => {}
        MicAccess::NotAsked => out.push(AllowMicrophone),
        MicAccess::Denied => out.extend([MicrophoneOff, OpenMicrophoneSettings]),
    }
    if out.len() > before {
        out.push(Separator(2));
    }
    out.extend([OpenReport, ShowClips, Separator(3), Quit]);
    out
}

pub const MICROPHONE_OFF_LINE: &str = "Microphone access is off";

const MEETINGS_TIP: &str = "Your microphone only, in a browser, Zoom, Teams, Webex or Slack, and only while \
                            the sound is on headphones. On speakers the microphone would hear the others, \
                            and nothing is recorded.";
const HEADPHONES_TIP: &str = "Tick this for something you wear on your ears. A meeting is recorded only \
                              while the sound goes there.";

/// The entry that says whether the output in use counts as headphones.
pub fn headphones_line(name: &str) -> String {
    format!("Treat “{name}” as Headphones")
}

/// The menu's first line. `name_of` turns a bundle ID into an app's name, `clock` an instant
/// into a time of day as the person's Mac writes it.
pub fn status_line(
    status: Option<&Status>,
    now: UnixMillis,
    name_of: impl Fn(&str) -> String,
    clock: impl Fn(UnixMillis) -> String,
) -> String {
    match status {
        None => "Not running".into(),
        Some(Status::Idle) => "Waiting for dictation".into(),
        Some(Status::Recording { app: Some(app) }) => format!("Recording dictation in {}", name_of(app)),
        Some(Status::Recording { app: None }) => "Recording dictation".into(),
        Some(Status::Meeting { app }) => format!("Recording your side of a meeting in {}", name_of(app)),
        Some(Status::Paused { until: None }) => "Paused".into(),
        Some(Status::Paused { until: Some(at) }) if local_date(*at) == local_date(now) => {
            format!("Paused until {}", clock(*at))
        }
        Some(Status::Paused { until: Some(_) }) => "Paused until tomorrow".into(),
        Some(Status::Blocked { by }) => format!("Not recording while {} is in use", name_of(by)),
        Some(Status::Speakers { by }) => {
            format!("Not recording in {} while the sound is on speakers", name_of(by))
        }
    }
}

pub fn today_line(clips: u32) -> String {
    match clips {
        0 => "Today: no clips yet".into(),
        1 => "Today: 1 clip".into(),
        n => format!("Today: {n} clips"),
    }
}

/// The problem line: one line of the menu, however long the message.
pub fn problem_line(message: &str) -> String {
    const MAX: usize = 90;
    let first = message.lines().next().unwrap_or_default();
    if first.chars().count() > MAX {
        first.chars().take(MAX - 1).collect::<String>() + "…"
    } else {
        first.to_string()
    }
}

pub fn glyph_for(status: Option<&Status>) -> Glyph {
    match status {
        Some(Status::Idle) => Glyph::Waiting,
        Some(Status::Recording { .. } | Status::Meeting { .. }) => Glyph::Recording,
        Some(Status::Paused { .. } | Status::Blocked { .. } | Status::Speakers { .. }) | None => Glyph::Off,
    }
}

/// The next local midnight: when "Pause Until Tomorrow" ends.
pub fn tomorrow(now: DateTime<Local>) -> UnixMillis {
    now.date_naive()
        .checked_add_days(Days::new(1))
        .and_then(|day| day.and_hms_opt(0, 0, 0))
        .and_then(|midnight| midnight.and_local_timezone(Local).earliest())
        .map(|at| at.timestamp_millis())
        .unwrap_or_else(|| now.timestamp_millis() + 86_400_000)
}

/// The status item, its menu and its entries.
pub struct StatusItem {
    item: Retained<NSStatusItem>,
    _target: Retained<MenuTarget>,
    entries: Vec<(Item, Retained<NSMenuItem>)>,
    images: Vec<(Glyph, Retained<NSImage>)>,
    shown: Option<Glyph>,
}

fn item(mtm: MainThreadMarker, title: &str, action: Option<Sel>, key: &str, target: &MenuTarget) -> Retained<NSMenuItem> {
    // SAFETY: valid title, selector implemented by `target`, plain key equivalent.
    let item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(title),
            action,
            &NSString::from_str(key),
        )
    };
    if action.is_some() {
        // SAFETY: the target is retained by StatusItem for as long as the menu exists.
        unsafe { item.setTarget(Some(target)) };
    }
    item
}

fn entry(mtm: MainThreadMarker, which: Item, target: &MenuTarget) -> Retained<NSMenuItem> {
    let line = |title: &str| {
        let line = item(mtm, title, None, "", target);
        line.setEnabled(false);
        line
    };
    match which {
        Item::StatusLine | Item::Today | Item::Problem => line(""),
        Item::MicrophoneOff => line(MICROPHONE_OFF_LINE),
        Item::PauseForAnHour => item(mtm, "Pause for an Hour", Some(sel!(pauseForAnHour:)), "", target),
        Item::PauseUntilTomorrow => item(mtm, "Pause Until Tomorrow", Some(sel!(pauseUntilTomorrow:)), "", target),
        Item::Pause => item(mtm, "Pause", Some(sel!(pause:)), "", target),
        Item::Resume => item(mtm, "Resume", Some(sel!(resume:)), "", target),
        Item::Meetings => {
            let entry = item(mtm, "Record My Side of Meetings", Some(sel!(toggleMeetings:)), "", target);
            entry.setToolTip(Some(&NSString::from_str(MEETINGS_TIP)));
            entry
        }
        Item::Headphones => {
            let entry = item(mtm, "", Some(sel!(toggleHeadphones:)), "", target);
            entry.setToolTip(Some(&NSString::from_str(HEADPHONES_TIP)));
            entry
        }
        Item::AllowMicrophone => item(mtm, "Allow Microphone Access…", Some(sel!(allowMicrophone:)), "", target),
        Item::OpenMicrophoneSettings => {
            item(mtm, "Open Microphone Settings…", Some(sel!(openMicrophoneSettings:)), "", target)
        }
        Item::OpenReport => item(mtm, "Open Report…", Some(sel!(openReport:)), "", target),
        Item::ShowClips => item(mtm, "Show Clips in Finder", Some(sel!(showClips:)), "", target),
        Item::Quit => item(mtm, "Quit School of Voice", Some(sel!(quit:)), "q", target),
        Item::Separator(_) => NSMenuItem::separatorItem(mtm),
    }
}

impl StatusItem {
    pub fn new(mtm: MainThreadMarker) -> Self {
        let status_item = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
        if status_item.button(mtm).is_none() {
            tracing::warn!("the status item has no button");
        }

        let target = MenuTarget::new(mtm);
        let menu = NSMenu::new(mtm);
        menu.setAutoenablesItems(false);
        menu.setDelegate(Some(ProtocolObject::from_ref(&*target)));
        let entries: Vec<(Item, Retained<NSMenuItem>)> =
            all_items().into_iter().map(|which| (which, entry(mtm, which, &target))).collect();
        for (_, entry) in &entries {
            menu.addItem(entry);
        }
        status_item.setMenu(Some(&menu));

        let images = Glyph::ALL.into_iter().map(|glyph| (glyph, glyph::image(glyph))).collect();
        Self { item: status_item, _target: target, entries, images, shown: None }
    }

    /// Shows `state`: each entry of [`items`] shows, every other one hides; the glyph follows
    /// the status.
    pub fn update(
        &mut self,
        mtm: MainThreadMarker,
        state: &MenuState,
        now: UnixMillis,
        name_of: impl Fn(&str) -> String,
        clock: impl Fn(UnixMillis) -> String,
    ) {
        let status = status_line(state.status.as_ref(), now, name_of, clock);
        let shown = items(state);
        let tick = |on: bool| if on { NSControlStateValueOn } else { NSControlStateValueOff };
        for (which, entry) in &self.entries {
            entry.setHidden(!shown.contains(which));
            match which {
                // A tick is the whole display of these two, and VoiceOver reads it. Without
                // the capture service there is nobody to keep the answer.
                Item::Meetings => {
                    entry.setState(tick(state.meetings));
                    entry.setEnabled(state.status.is_some());
                }
                Item::Headphones => {
                    if let Some(output) = &state.output {
                        entry.setTitle(&NSString::from_str(&headphones_line(&output.name)));
                        entry.setState(tick(output.headphones));
                    }
                    entry.setEnabled(state.status.is_some());
                }
                Item::StatusLine => entry.setTitle(&NSString::from_str(&status)),
                Item::Today => entry.setTitle(&NSString::from_str(&today_line(state.clips_today))),
                Item::Problem => {
                    let line = state.problem.as_deref().map(problem_line).unwrap_or_default();
                    entry.setTitle(&NSString::from_str(&line));
                    // The whole message, for a line that was cut.
                    entry.setToolTip(state.problem.as_deref().map(NSString::from_str).as_deref());
                }
                _ => {}
            }
        }

        let glyph = glyph_for(state.status.as_ref());
        let Some(button) = self.item.button(mtm) else { return };
        button.setToolTip(Some(&NSString::from_str(&status)));
        if self.shown != Some(glyph) {
            self.shown = Some(glyph);
            let image = self.images.iter().find(|(which, _)| *which == glyph).map(|(_, image)| &**image);
            button.setImage(image);
            // Red while recording, and only then: the one place the menu bar item has a
            // colour of its own.
            let tint = (glyph == Glyph::Recording).then(NSColor::systemRedColor);
            button.setContentTintColor(tint.as_deref());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Item::*;
    use super::*;
    use chrono::TimeZone;

    fn state(status: Status) -> MenuState {
        MenuState { status: Some(status), mic_access: MicAccess::Allowed, ..MenuState::default() }
    }

    fn line(status: Status, now: UnixMillis) -> String {
        status_line(Some(&status), now, |id| format!("<{id}>"), |at| format!("@{at}"))
    }

    #[test]
    fn the_menu_while_waiting_offers_the_three_pauses() {
        assert_eq!(
            items(&state(Status::Idle)),
            [
                StatusLine,
                Today,
                Separator(0),
                PauseForAnHour,
                PauseUntilTomorrow,
                Pause,
                Separator(1),
                Meetings,
                Separator(4),
                OpenReport,
                ShowClips,
                Separator(3),
                Quit
            ]
        );
    }

    #[test]
    fn which_output_is_headphones_is_asked_only_once_meetings_are_recorded() {
        let output = Some(Output { name: "Desk Headset".into(), headphones: false });
        let off = MenuState { output: output.clone(), ..state(Status::Idle) };
        assert!(items(&off).contains(&Meetings) && !items(&off).contains(&Headphones));

        let on = MenuState { meetings: true, output, ..state(Status::Idle) };
        assert!(items(&on).windows(3).any(|three| three == [Meetings, Headphones, Separator(4)]));
        assert_eq!(headphones_line("Desk Headset"), "Treat “Desk Headset” as Headphones");

        // With no output there is nothing to ask about.
        let silent = MenuState { meetings: true, ..state(Status::Idle) };
        assert!(!items(&silent).contains(&Headphones));
    }

    #[test]
    fn the_menu_while_paused_offers_only_resume() {
        let shown = items(&state(Status::Paused { until: None }));
        assert!(shown.contains(&Resume));
        assert!(!shown.contains(&Pause) && !shown.contains(&PauseForAnHour) && !shown.contains(&PauseUntilTomorrow));
    }

    #[test]
    fn notices_show_only_when_there_is_something_to_say() {
        let mut waiting = state(Status::Idle);
        assert!(!items(&waiting).contains(&Separator(2)));

        waiting.problem = Some("The microphone stopped".into());
        assert!(items(&waiting).windows(2).any(|pair| pair == [Problem, Separator(2)]));

        let asked = MenuState { mic_access: MicAccess::NotAsked, ..state(Status::Idle) };
        assert!(items(&asked).contains(&AllowMicrophone) && !items(&asked).contains(&MicrophoneOff));

        let denied = MenuState { mic_access: MicAccess::Denied, ..state(Status::Idle) };
        assert!(items(&denied).windows(2).any(|pair| pair == [MicrophoneOff, OpenMicrophoneSettings]));
    }

    #[test]
    fn every_entry_that_can_show_exists_once_in_the_menu() {
        let all = all_items();
        for status in [Status::Idle, Status::Paused { until: None }, Status::Recording { app: None }] {
            for mic_access in [MicAccess::Allowed, MicAccess::NotAsked, MicAccess::Denied] {
                let state = MenuState {
                    status: Some(status.clone()),
                    mic_access,
                    problem: Some("x".into()),
                    clips_today: 0,
                    meetings: true,
                    output: Some(Output { name: "x".into(), headphones: true }),
                };
                let shown = items(&state);
                // In the menu's own order, so hiding the rest gives exactly this list.
                let in_menu: Vec<Item> = all.iter().copied().filter(|which| shown.contains(which)).collect();
                assert_eq!(in_menu, shown);
            }
        }
        for (index, which) in all.iter().enumerate() {
            assert!(!all[index + 1..].contains(which), "{which:?} twice");
        }
    }

    #[test]
    fn the_first_line_says_what_is_happening_in_plain_words() {
        let now = Local.with_ymd_and_hms(2026, 12, 7, 15, 0, 0).unwrap().timestamp_millis();
        assert_eq!(line(Status::Idle, now), "Waiting for dictation");
        assert_eq!(
            line(Status::Recording { app: Some("com.microsoft.VSCode".into()) }, now),
            "Recording dictation in <com.microsoft.VSCode>"
        );
        assert_eq!(line(Status::Recording { app: None }, now), "Recording dictation");
        assert_eq!(line(Status::Paused { until: None }, now), "Paused");
        assert_eq!(line(Status::Paused { until: Some(now + 3_600_000) }, now), format!("Paused until @{}", now + 3_600_000));
        assert_eq!(line(Status::Paused { until: Some(now + 10 * 3_600_000) }, now), "Paused until tomorrow");
        assert_eq!(line(Status::Blocked { by: "us.zoom.xos".into() }, now), "Not recording while <us.zoom.xos> is in use");
        assert_eq!(
            line(Status::Meeting { app: "com.apple.Safari".into() }, now),
            "Recording your side of a meeting in <com.apple.Safari>"
        );
        assert_eq!(
            line(Status::Speakers { by: "com.apple.Safari".into() }, now),
            "Not recording in <com.apple.Safari> while the sound is on speakers"
        );
        assert_eq!(status_line(None, now, |id| id.into(), |_| String::new()), "Not running");
    }

    #[test]
    fn clips_are_counted_in_words() {
        assert_eq!(today_line(0), "Today: no clips yet");
        assert_eq!(today_line(1), "Today: 1 clip");
        assert_eq!(today_line(12), "Today: 12 clips");
    }

    #[test]
    fn a_long_problem_is_one_short_line() {
        assert_eq!(problem_line("Short."), "Short.");
        let long = "x".repeat(200);
        assert_eq!(problem_line(&long).chars().count(), 90);
        assert!(problem_line(&long).ends_with('…'));
        assert_eq!(problem_line("First line.\nSecond line."), "First line.");
    }

    #[test]
    fn the_glyph_follows_the_status() {
        assert_eq!(glyph_for(Some(&Status::Idle)), Glyph::Waiting);
        assert_eq!(glyph_for(Some(&Status::Recording { app: None })), Glyph::Recording);
        assert_eq!(glyph_for(Some(&Status::Paused { until: None })), Glyph::Off);
        assert_eq!(glyph_for(Some(&Status::Blocked { by: "us.zoom.xos".into() })), Glyph::Off);
        assert_eq!(glyph_for(Some(&Status::Meeting { app: "com.apple.Safari".into() })), Glyph::Recording);
        assert_eq!(glyph_for(Some(&Status::Speakers { by: "com.apple.Safari".into() })), Glyph::Off);
        assert_eq!(glyph_for(None), Glyph::Off);
    }

    #[test]
    fn tomorrow_is_the_next_local_midnight() {
        let afternoon = Local.with_ymd_and_hms(2026, 12, 7, 17, 30, 0).unwrap();
        let midnight = Local.with_ymd_and_hms(2026, 12, 8, 0, 0, 0).unwrap();
        assert_eq!(tomorrow(afternoon), midnight.timestamp_millis());
        // Just after midnight it is still the next one, a day away.
        let just_after = Local.with_ymd_and_hms(2026, 12, 8, 0, 0, 1).unwrap();
        assert_eq!(tomorrow(just_after), Local.with_ymd_and_hms(2026, 12, 9, 0, 0, 0).unwrap().timestamp_millis());
    }
}
