//! The report window, in the manner of the Dictionary app: a sidebar of words, the page of
//! the chosen one beside it, and a toolbar with back and forward, the size of the text and
//! a search.
//!
//! The list starts with three anchors, each with a symbol and a page of its own: the
//! summary of the weeks, the day (whose row also chooses the day) and the bookmarks. They
//! stay in sight; under them scroll the day's words to work on by level (and the button
//! that lengthens the list), the sounds that are habits, and the words of the history to
//! practise again. A search puts what it found in the list's place. A word's page says
//! what to work on in it and how the sound is made, plays the word as the Mac says it and
//! as the person said it, and takes a practice try.
//!
//! What the pages say is decided in `report_model.rs`. Here is the window itself: what it
//! holds (`State`), what its controls do (`Controller`), and how it gets from one place to
//! another. Its modules lay things out: `list` the sidebar's two tables, `page` a page in
//! its column, `parts` the pieces both are built of.
//!
//! The window is AppKit's own split view with a sidebar item, so the sidebar's material,
//! its full height and the line beside it are the system's. Standard controls, system
//! fonts and system colours only. Main thread only.

mod heard;
mod list;
mod page;
mod parts;
mod row;

use std::cell::{Cell, RefCell};
use std::collections::HashSet;

use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject, Sel};
use objc2::{MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSApplication, NSAutoresizingMaskOptions, NSBackingStoreType, NSBox, NSBoxType, NSButton, NSColor, NSControl,
    NSGestureRecognizer, NSImage,
    NSControlTextEditingDelegate, NSLayoutAttribute, NSLayoutConstraint, NSPasteboard, NSPasteboardTypeString, NSPopUpButton, NSScrollView, NSSearchField,
    NSSearchToolbarItem, NSSegmentedControl, NSSplitViewController, NSSplitViewItem, NSStackView, NSTableColumn,
    NSTableRowView, NSTableView, NSTableViewDataSource, NSTableViewDelegate, NSTextDelegate, NSTextField, NSTextView, NSTextViewDelegate, NSToolbar,
    NSToolbarDelegate,
    NSToolbarFlexibleSpaceItemIdentifier, NSToolbarItem, NSToolbarSidebarTrackingSeparatorItemIdentifier,
    NSUserInterfaceLayoutOrientation, NSView, NSViewController, NSWindow, NSWindowCollectionBehavior, NSWindowDelegate,
    NSWindowStyleMask, NSWindowToolbarStyle,
};
use objc2_foundation::{
    MainThreadMarker, NSArray, NSEdgeInsets, NSInteger, NSNotification, NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize,
    NSString,
};
use sov_core::engine::ScorerKind;
use sov_core::history::{self, Standing};
use sov_core::nightly::Progress;
use sov_core::paths::{local_date, local_time};
use sov_core::report::{self, Report};
use sov_core::tries::{self, BestTry};
use sov_core::trend::{self, Span};
use sov_core::{DataPaths, Db, Language, Scoring, Settings, audio, now_ms, search};
use sov_platform_macos::{data_dir, is_test_run};

use crate::engines;
use crate::names::app_name;
use crate::practice::{self, Outcome, Recording, SharedEngine};
use crate::mic_access::MicAccess;
use crate::report_model::{
    self, Engines, FootAction, Lists, Mode, Page, Place, Practice, Row, Speaking, Speech, Spot, EmptyDoes, StepKind, Target, Trail, Work,
};
use crate::session::{self, Session};
use crate::sound::{self, Player};

use list::{HEAD, QuietRow, RELOADING, choose, first_row, has_two_lines, is_heading, is_place, line, list_table, reload_list, row_view, select};
use page::{COLUMN, MARGIN, Shown, lay_out};
use parts::{activate, announce, button, ns, pair, target, text, tool};

/// The sidebar's width when the window first opens; a person can drag it between the two
/// others.
const SIDEBAR: f64 = 230.0;
const SIDEBAR_NARROWEST: f64 = 190.0;
const SIDEBAR_WIDEST: f64 = 340.0;

/// The toolbar's own items.
const NAV_ITEM: &str = "nav";
const SEARCH_ITEM: &str = "search";
/// How many words and how many sentences a search lists.
const FOUND: usize = 30;

/// How a change to the settings reaches their one writer.
pub type SaveSettings = Box<dyn Fn(Box<dyn FnOnce(&mut Settings) + Send>)>;

#[derive(Clone)]
struct Views {
    window: Retained<NSWindow>,
    /// The anchors, which stay in sight: the list's first rows.
    head: Retained<NSTableView>,
    /// How tall the anchors stand, which is by how many there are.
    head_height: Retained<NSLayoutConstraint>,
    /// The rest of the list, which scrolls.
    table: Retained<NSTableView>,
    /// Back and forward.
    nav: Retained<NSSegmentedControl>,
    search: Retained<NSSearchField>,
    page: Retained<NSStackView>,
    foot: Retained<NSTextField>,
    action: Retained<NSButton>,
    /// What goes on about a newer version: its download, its wait for a recording to end.
    update: Retained<NSTextField>,
    /// The hairline over the foot: the list ends at it, where it would look cut off.
    foot_line: Retained<NSBox>,
    /// The foot's line and its button: side by side while the line is short, one under
    /// the other when it is a sentence.
    foot_row: Retained<NSStackView>,
}

struct State {
    paths: DataPaths,
    /// For reading; what the window writes goes through `save` or a connection of the job's own.
    db: Option<Db>,
    settings: Settings,
    save: SaveSettings,
    dates: Vec<String>,
    report: Option<Report>,
    /// Where the person stands over the weeks, by the engine chosen or, while that one has
    /// no history, by one that has; renewed after each try.
    standing: Option<Standing>,
    /// Where they stand by the other engines that have a history: for a word the first has
    /// nothing of.
    elsewhere: Vec<Standing>,
    /// The bookmarks, the words to practise again and what a search found, as listed. The
    /// first two are as they were when the day was opened, with new bookmarks added: a word
    /// does not leave a list under the person who is on its page.
    lists: Lists,
    /// The words that are bookmarked now.
    marked: HashSet<String>,
    /// The reading made of them, once it is asked for ([`bookmarked`]).
    bookmarked: std::cell::OnceCell<Vec<String>>,
    /// What is being searched for; empty when nothing is.
    query: String,
    /// The places visited, for back and forward.
    trail: Trail,
    /// A word opened from the page of bookmarks or from the Summary's list of words: the
    /// sidebar stays on that row while the page is the word's.
    opened: Option<String>,
    /// How far down that page was when the word was opened from it: coming back from the
    /// word, the list is where it was left.
    list_at: Option<f64>,
    /// The day the stretch the chart of speech shows ends with, and whether the chart has
    /// been put on a day worth opening on since its span was chosen.
    speech_anchor: chrono::NaiveDate,
    speech_settled: bool,
    /// How many of the Summary's words are shown.
    words_shown: usize,
    /// The best try kept of the page's word.
    best: Option<BestTry>,
    /// The word all of whose sentences were asked for on its page.
    whole: Option<String>,
    /// The list, as its two tables show it, and the row of it that is chosen.
    rows: Vec<Row>,
    selected: usize,
    page: Page,
    /// What goes on behind the window, and what went wrong with the last of it.
    work: Work,
    problem: Option<String>,
    player: Player,
    /// The button whose sound is playing, and whether its end is being looked for.
    playing: Option<Playing>,
    watching: bool,
    /// The practice of the page's word: the try on its way and the last one that came.
    practice: Practice<Recording>,
    /// The process of the engine chosen, once a try has started it.
    engine: SharedEngine,
    /// What is said into the Practice page.
    spoken: Spoken,
    text: Text,
}

/// The text read on the Practice page, and where the reader is in it. It is the window's:
/// a text chosen or pasted is gone when the window closes, and what was read of it is
/// kept as any practice is.
#[derive(Default)]
struct Text {
    /// Which of the three ways to practise is chosen.
    mode: Mode,
    /// The reading last chosen, by its place among the language's; the bookmarks' comes after
    /// those, and `word`'s after that.
    reading: usize,
    /// The word whose sentences were asked for on its page, with the sentences, each with the
    /// recording it is from.
    word: Option<(String, Vec<(String, i64)>)>,
    /// The request for an assistant, while the page shows it: as it was when it was opened,
    /// so that what is read is what is copied.
    request: Option<String>,
    sentences: Vec<String>,
    /// The sentence to read; the number of sentences once all are read.
    at: usize,
    /// The words of that sentence said well so far, as byte ranges of it.
    said: Vec<std::ops::Range<usize>>,
    /// The sentences read since the text was chosen, each with the clip it was kept as.
    read: Vec<(usize, i64)>,
    /// The person's own text, as they typed or pasted it, while the window is open.
    pasted: Option<String>,
    /// Whether it is being written: until it is read, and again when they go back to it.
    writing: bool,
    /// Whether the text read is the beginning of a longer one.
    cut: bool,
    /// What there is to tell the reader of the last thing they said, when it was not kept.
    told: Option<String>,
    /// The sentence the reader has just finished, while it is still being scored.
    pending: Option<usize>,
}

impl Text {
    /// Makes `mode` the way to practise, with its text read from its first sentence: the
    /// reading last chosen, or what was pasted. `bookmarked` is the reading made of the
    /// bookmarks.
    fn choose(&mut self, mode: Mode, language: Language, bookmarked: &[String]) {
        let readings = sov_core::readings::of(language);
        let made: &[String] = match self.reading.checked_sub(readings.len()) {
            Some(0) => bookmarked,
            Some(1) => &self.word.as_ref().map_or_else(Vec::new, |(_, sentences)| sentences.iter().map(|(text, _)| text.clone()).collect()),
            _ => &[],
        };
        let made = made.to_vec();
        if self.reading >= readings.len() && made.is_empty() {
            self.reading = 0;
        }
        self.sentences = match mode {
            Mode::Free => Vec::new(),
            Mode::Readings => readings.get(self.reading).map_or(made, |reading| sov_core::reading::sentences(reading.text)),
            Mode::Own => self.pasted.as_deref().map(sov_core::reading::sentences).unwrap_or_default(),
        };
        // A text longer than one reading is read from its beginning.
        self.cut = mode == Mode::Own && self.sentences.len() >= sov_core::reading::MOST_SENTENCES;
        self.mode = mode;
        self.writing = mode == Mode::Own;
        self.request = None;
        self.at = 0;
        self.said.clear();
        self.read.clear();
        self.told = None;
        self.pending = None;
    }
}

impl Text {
    /// The word whose sentences are being read, while they are the text on the page.
    fn practises(&self, language: Language) -> Option<&str> {
        let its_own = self.mode == Mode::Readings && self.reading == sov_core::readings::of(language).len() + 1;
        self.word.as_ref().filter(|_| its_own).map(|(word, _)| word.as_str())
    }
}

/// Makes `mode` the way to practise on the page.
fn choose_text(state: &mut State, mode: Mode) {
    let bookmarked = bookmarked(state).to_vec();
    state.text.choose(mode, state.settings.language, &bookmarked);
}

/// The person's own sentences with their bookmarked words, to read aloud. Looked for once,
/// and again when the bookmarks or what is kept has changed.
fn bookmarked(state: &State) -> &[String] {
    state.bookmarked.get_or_init(|| {
        let Some(db) = &state.db else { return Vec::new() };
        sov_core::readings::of_bookmarks(db, &state.settings, &local_date(now_ms())).unwrap_or_default()
    })
}

/// When today began, by the Mac's clock.
fn midnight() -> sov_core::UnixMillis {
    let midnight = local_time(now_ms()).date_naive().and_time(chrono::NaiveTime::MIN);
    midnight.and_local_timezone(chrono::Local).earliest().map_or_else(now_ms, |day| day.timestamp_millis())
}

/// The practice session of the window: the one going on, or the last one.
struct Spoken {
    /// Which of the sessions it is: what an earlier one still says is not this one's.
    number: u64,
    /// When the microphone was last opened: the rating beside it is of what was said since.
    /// Before it is opened in the window that is when the window was, so there is none.
    since: sov_core::UnixMillis,
    /// When the day began: the page's chart and the rating over it are of the day's
    /// practice, so that a reading stands beside the ones before it.
    day: sov_core::UnixMillis,
    /// The microphone, while it is open.
    open: Option<Session>,
    /// Whether what was said is still being scored.
    scoring: bool,
    /// Why the session could not go on.
    problem: Option<String>,
    /// Why its microphone was closed, where the person did not close it.
    closed: Option<String>,
    /// The transcriber's process, once a session has started it.
    transcriber: SharedEngine,
    /// How many of the sittings kept the page lists.
    shown: usize,
    /// The ones opened or closed on it, by their first clips.
    turned: HashSet<i64>,
}

impl Spoken {
    /// What the page's numbers and its chart are counted from.
    fn counted(&self) -> sov_core::session::Since {
        sov_core::session::Since { session: self.since, day: self.day }
    }

    fn new() -> Self {
        Self { number: 0, since: now_ms(), day: midnight(), open: None, scoring: false, problem: None, closed: None, transcriber: SharedEngine::default(), shown: report_model::LOG_STEP, turned: HashSet::new() }
    }

    fn speaking(&self) -> Speaking {
        match (&self.open, self.scoring) {
            (Some(_), _) => Speaking::Open,
            (None, true) => Speaking::Scoring,
            (None, false) => Speaking::Over,
        }
    }
}

struct Open {
    views: Views,
    state: State,
    controller: Retained<Controller>,
}

thread_local! {
    static OPEN: RefCell<Option<Open>> = const { RefCell::new(None) };
    /// The toolbar's own items, for the moment the toolbar asks for them: that is while the
    /// window is being built, before it is in `OPEN`.
    static TOOLS: RefCell<Vec<(&'static str, Retained<NSToolbarItem>)>> = const { RefCell::new(Vec::new()) };
    /// How many practice tries were started, in every window there was: a try's number
    /// is its own, so that its result is not taken for another's.
    static TRIES: Cell<u64> = const { Cell::new(0) };
    /// Whether the app was last told that a microphone of the practice is open.
    static PRACTISING: Cell<bool> = const { Cell::new(false) };
    /// When the engines of the practice go ([`rest_engines`]).
    static WAITS: RefCell<practice::Waits> = RefCell::default();
}

/// Runs `f` with the window's state. `None` when no window is open, or when the state is in
/// use further up the stack: AppKit asks for rows while a view is being changed.
fn with_state<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    OPEN.with(|open| open.try_borrow_mut().ok()?.as_mut().map(|open| f(&mut open.state)))
}

fn views() -> Option<(Views, Retained<Controller>)> {
    OPEN.with(|open| open.try_borrow().ok()?.as_ref().map(|open| (open.views.clone(), open.controller.clone())))
}

define_class!(
    // SAFETY: NSView allows subclassing; the one override has the signature AppKit declares.
    #[unsafe(super = NSView)]
    #[thread_kind = MainThreadOnly]
    #[name = "SOVTopDownView"]
    struct TopDown;

    impl TopDown {
        /// So that a page longer than the window opens at its top.
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
    }
);

define_class!(
    // SAFETY: NSObject has no subclassing requirements; Controller does not implement Drop.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[name = "SOVReportController"]
    struct Controller;

    // SAFETY: NSObjectProtocol has no safety requirements.
    unsafe impl NSObjectProtocol for Controller {}

    // SAFETY: the method implemented has the signature the protocol declares.
    unsafe impl NSTableViewDataSource for Controller {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn number_of_rows(&self, table: &NSTableView) -> NSInteger {
            let head = table.tag() == HEAD;
            with_state(|state| {
                let anchors = report_model::anchors(&state.rows);
                (if head { anchors } else { state.rows.len() - anchors }) as NSInteger
            })
            .unwrap_or(0)
        }
    }

    // SAFETY: a protocol of optional methods, none implemented; the table's delegate
    // protocol builds on it.
    unsafe impl NSControlTextEditingDelegate for Controller {}

    // SAFETY: the method implemented has the signature the protocol declares.
    unsafe impl NSTextDelegate for Controller {
        /// The text of one's own on the Practice page was typed in or pasted into.
        #[unsafe(method(textDidChange:))]
        fn text_did_change(&self, notification: &NSNotification) {
            let written = notification.object().and_then(|object| object.downcast_ref::<NSTextView>().map(|area| area.string().to_string()));
            if let Some(written) = written {
                own_text_changed(written);
            }
        }
    }

    // SAFETY: the method implemented has the signature the protocol declares.
    unsafe impl NSTextViewDelegate for Controller {
        /// Tab leaves the text for the next control, as it leaves a field: the text is
        /// read aloud, and has no use for a tab in it.
        #[unsafe(method(textView:doCommandBySelector:))]
        fn text_command(&self, area: &NSTextView, command: Sel) -> bool {
            let back = command == sel!(insertBacktab:);
            match area.window() {
                Some(window) if back || command == sel!(insertTab:) => {
                    // The page was laid out after the window worked out which control
                    // follows which: it is worked out again, with the text's place in it.
                    window.recalculateKeyViewLoop();
                    if back {
                        window.selectKeyViewPrecedingView(area);
                    } else {
                        window.selectKeyViewFollowingView(area);
                    }
                    true
                }
                _ => false,
            }
        }
    }

    // SAFETY: the methods implemented have the signatures the protocol declares.
    unsafe impl NSTableViewDelegate for Controller {
        #[unsafe(method_id(tableView:viewForTableColumn:row:))]
        fn view_for_row(&self, table: &NSTableView, _column: Option<&NSTableColumn>, row: NSInteger) -> Option<Retained<NSView>> {
            line(first_row(table) + row).map(|line| row_view(self.mtm(), &line))
        }

        #[unsafe(method_id(tableView:rowViewForRow:))]
        fn row_holder(&self, _table: &NSTableView, _row: NSInteger) -> Option<Retained<NSTableRowView>> {
            let this = QuietRow::alloc(self.mtm()).set_ivars(());
            // SAFETY: NSTableRowView's designated initializer is `init`.
            let row: Retained<QuietRow> = unsafe { msg_send![super(this), init] };
            Some(row.into_super())
        }

        #[unsafe(method(tableView:isGroupRow:))]
        fn is_group_row(&self, table: &NSTableView, row: NSInteger) -> bool {
            is_heading(first_row(table) + row)
        }

        #[unsafe(method(tableView:heightOfRow:))]
        fn row_height(&self, table: &NSTableView, row: NSInteger) -> f64 {
            // The system's own, as tall as the size of sidebars in System Settings makes it;
            // it says nothing of a heading's, which is this whatever that size is.
            const HEADING: f64 = 19.0;
            let one = table.rowHeight();
            match first_row(table) + row {
                row if is_heading(row) => HEADING,
                row if has_two_lines(row) => one + 16.0,
                _ => one,
            }
        }

        #[unsafe(method(tableView:shouldSelectRow:))]
        fn should_select_row(&self, table: &NSTableView, row: NSInteger) -> bool {
            is_place(first_row(table) + row)
        }

        #[unsafe(method(tableViewSelectionDidChange:))]
        fn selection_changed(&self, notification: &NSNotification) {
            if RELOADING.get() {
                return;
            }
            let Some((views, _)) = views() else { return };
            let Some(table) = notification.object().and_then(|table| table.downcast::<NSTableView>().ok()) else { return };
            let Ok(row) = usize::try_from(table.selectedRow()).map(|row| row + first_row(&table) as usize) else {
                // A click under the rows took the selection off: the place is still the one
                // it was.
                if let Some(selected) = with_state(|state| state.selected) {
                    select(&views, Some(selected));
                }
                return;
            };
            // One place is chosen in the whole list: the other table lets go of its own.
            select(&views, Some(row));
            let changed = with_state(|state| {
                let changed = state.selected != row;
                state.selected = row;
                if changed {
                    state.opened = None;
                    state.list_at = None;
                    state.player.stop();
                }
                changed
            });
            if changed == Some(true) {
                show_page(self.mtm());
                scroll_page(&views, None);
                visit();
            }
        }
    }

    // SAFETY: the methods implemented have the signatures the protocol declares.
    unsafe impl NSToolbarDelegate for Controller {
        #[unsafe(method_id(toolbar:itemForItemIdentifier:willBeInsertedIntoToolbar:))]
        fn item_for(&self, _toolbar: &NSToolbar, id: &NSString, _inserted: bool) -> Option<Retained<NSToolbarItem>> {
            toolbar_item(&id.to_string())
        }

        #[unsafe(method_id(toolbarDefaultItemIdentifiers:))]
        fn default_ids(&self, _toolbar: &NSToolbar) -> Retained<NSArray<NSString>> {
            toolbar_ids()
        }

        #[unsafe(method_id(toolbarAllowedItemIdentifiers:))]
        fn allowed_ids(&self, _toolbar: &NSToolbar) -> Retained<NSArray<NSString>> {
            toolbar_ids()
        }
    }

    // SAFETY: the method implemented has the signature the protocol declares.
    unsafe impl NSWindowDelegate for Controller {
        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, _notification: &NSNotification) {
            // Sound and practice stop with the window; the window itself is let go once
            // AppKit is done closing it.
            let closed = with_state(|state| {
                state.practice = Practice::default();
                state.spoken.open = None;
                state.player.stop();
                (state.settings.clone(), std::mem::take(&mut state.engine), std::mem::take(&mut state.spoken.transcriber))
            });
            let Some((settings, engine, transcriber)) = closed else { return };
            tell_practising();
            retire(engine);
            retire(transcriber);
            // What was practised is in the history: its copy follows, when one is kept.
            crate::history_copy::sync_later(&settings, |_| {});
            DispatchQueue::main().exec_async(|| {
                // Unless it was opened again meanwhile: then it is on screen, and in use.
                let gone = OPEN.with(|open| {
                    let mut open = open.borrow_mut();
                    open.take_if(|open| !open.views.window.isVisible())
                });
                drop(gone);
            });
        }
    }

    impl Controller {
        // SAFETY (all methods): action signature `- (void)name:(id)sender`.
        /// Back (the first segment) and forward.
        #[unsafe(method(navigate:))]
        fn navigate(&self, sender: Option<&AnyObject>) {
            let forward = sender.and_then(|sender| sender.downcast_ref::<NSSegmentedControl>()).is_some_and(|nav| nav.selectedSegment() == 1);
            step(self.mtm(), forward);
        }

        #[unsafe(method(search:))]
        fn search(&self, sender: Option<&AnyObject>) {
            let Some(field) = sender.and_then(|sender| sender.downcast_ref::<NSSearchField>()) else { return };
            look_for(self.mtm(), &field.stringValue().to_string());
            visit();
        }

        #[unsafe(method(toggleBookmark:))]
        fn toggle_bookmark(&self, _sender: Option<&AnyObject>) {
            toggle_bookmark(self.mtm());
        }

        /// A click on a row of the list. Choosing a row is the table's own doing; this is
        /// for the row already chosen: on Bookmarks, with a word open, back to the words.
        #[unsafe(method(rowClicked:))]
        fn row_clicked(&self, sender: Option<&AnyObject>) {
            let Some(table) = sender.and_then(|sender| sender.downcast_ref::<NSTableView>()) else { return };
            let clicked = usize::try_from(table.clickedRow()).ok().map(|row| row + first_row(table) as usize);
            let closed = with_state(|state| {
                let on_its_page = clicked.is_some()
                    && clicked == Some(state.selected)
                    && matches!(state.rows.get(state.selected), Some(Row::Bookmarks | Row::Summary | Row::Practice));
                (on_its_page && state.opened.take().is_some()).then(|| state.player.stop())
            })
            .flatten();
            if closed.is_some() {
                show_page(self.mtm());
                back_to_the_list();
                visit();
            }
        }

        /// A click on a line of practice: the weak word under it, if one is, opens its page
        /// under Practice, as a word of the Summary's list opens under the Summary. The
        /// line's tag is its place among the page's sentences.
        #[unsafe(method(openSpoken:))]
        fn open_spoken(&self, sender: Option<&AnyObject>) {
            let Some(recognizer) = sender.and_then(|sender| sender.downcast_ref::<NSGestureRecognizer>()) else { return };
            let Some(label) = recognizer.view().and_then(|view| view.downcast::<NSTextField>().ok()) else { return };
            let Some(at) = parts::text_index_at(&label, recognizer.locationInView(Some(&label))) else { return };
            let word = with_state(|state| {
                let sentence = state.page.sentences.get(usize::try_from(label.tag()).ok()?)?;
                report_model::word_opened(sentence, at).map(str::to_owned)
            })
            .flatten();
            if let Some(word) = word {
                open_from_page(self.mtm(), word);
            }
        }

        /// A row of the practice log is to open on its lines, or to close.
        #[unsafe(method(turnSitting:))]
        fn turn_sitting(&self, sender: Option<&AnyObject>) {
            let tag = sender.and_then(|sender| sender.downcast_ref::<NSButton>()).map(|button| button.tag());
            let Some(at) = tag.and_then(|tag| usize::try_from(tag).ok()) else { return };
            with_state(|state| {
                let Some(first) = state.page.speak.as_ref().and_then(|speak| speak.log.get(at)).map(|sitting| sitting.first) else { return };
                if !state.spoken.turned.remove(&first) {
                    state.spoken.turned.insert(first);
                }
            });
            show_page(self.mtm());
        }

        /// More of the sittings of practice that are kept.
        #[unsafe(method(moreSaid:))]
        fn more_said(&self, _sender: Option<&AnyObject>) {
            with_state(|state| state.spoken.shown += report_model::LOG_STEP);
            // The button asked for a page it is not on: it is let go of once its action is over.
            after_the_click(show_page);
        }

        /// A word of the page of bookmarks or of the Summary's list: the button's tag is
        /// its place among them.
        #[unsafe(method(openWord:))]
        fn open_word(&self, sender: Option<&AnyObject>) {
            let tag = sender.and_then(|sender| sender.downcast_ref::<NSControl>()).map_or(-1, NSControl::tag);
            let word = with_state(|state| {
                let at = usize::try_from(tag).ok()?;
                Some(match (&state.page.glossary, &state.page.words) {
                    (Some(glossary), _) => glossary.words().nth(at)?.word.clone(),
                    (None, Some(words)) => words.rows.get(at)?.word.clone(),
                    (None, None) => state.page.sections.iter().flat_map(|section| section.words.iter()).nth(at)?.word.clone(),
                })
            })
            .flatten();
            if let Some(word) = word {
                open_from_page(self.mtm(), word);
            }
        }

        /// The order of the bookmarked words: the segment chosen.
        #[unsafe(method(orderChanged:))]
        fn order_changed(&self, sender: Option<&AnyObject>) {
            let Some(chosen) = sender.and_then(|sender| sender.downcast_ref::<NSSegmentedControl>()).map(|control| control.selectedSegment()) else { return };
            let Some(order) = usize::try_from(chosen).ok().and_then(|at| history::WordOrder::ALL.get(at).copied()) else { return };
            with_state(|state| {
                state.settings.bookmarks_order = order;
                (state.save)(Box::new(move |settings| settings.bookmarks_order = order));
            });
            show_page(self.mtm());
        }

        /// More of the Summary's words.
        #[unsafe(method(moreWords:))]
        fn more_words(&self, _sender: Option<&AnyObject>) {
            with_state(|state| state.words_shown += report_model::WORDS_STEP);
            // The button asked for a page it is not on: it is let go of once its action is over.
            after_the_click(show_page);
        }

        /// The rest of the word's sentences is to be on its page.
        #[unsafe(method(moreSentences:))]
        fn more_sentences(&self, _sender: Option<&AnyObject>) {
            with_state(|state| state.whole = state.page.practice.clone());
            after_the_click(show_page);
        }

        /// How much time the chart of speech holds: the segment chosen.
        #[unsafe(method(spanChanged:))]
        fn span_changed(&self, sender: Option<&AnyObject>) {
            let Some(chosen) = sender.and_then(|sender| sender.downcast_ref::<NSSegmentedControl>()).map(|control| control.selectedSegment()) else { return };
            let Some(span) = usize::try_from(chosen).ok().and_then(|at| Span::ALL.get(at).copied()) else { return };
            with_state(|state| {
                state.settings.speech_span = span;
                state.speech_settled = false;
                state.words_shown = report_model::WORDS_FIRST;
                (state.save)(Box::new(move |settings| settings.speech_span = span));
            });
            show_page(self.mtm());
        }

        /// The stretch before the one the chart of speech shows (the first segment), the one
        /// that ends with the newest day that has a rating (the second), or the one after.
        #[unsafe(method(periodStep:))]
        fn period_step(&self, sender: Option<&AnyObject>) {
            let segment = sender.and_then(|sender| sender.downcast_ref::<NSSegmentedControl>()).map(|steps| steps.selectedSegment());
            // The control goes with the page that is built again.
            after_the_click(move |mtm| match segment {
                Some(0) => step_stretch(mtm, false),
                Some(1) => show_latest(mtm),
                Some(2) => step_stretch(mtm, true),
                _ => {}
            });
        }

        #[unsafe(method(hearBest:))]
        fn hear_best(&self, sender: Option<&AnyObject>) {
            let button = sender.and_then(|sender| sender.downcast_ref::<NSButton>());
            with_state(|state| {
                if stopped_by(state, button) {
                    return Some(());
                }
                let pcm = tries::read(&state.paths, state.best.as_ref()?).ok()?;
                state.player.play(&pcm);
                playing_from(state, button);
                Some(())
            });
            watch_playing();
        }

        /// The tag is the sentence whose line the Mac says; -1 is the page's word.
        #[unsafe(method(hearIt:))]
        fn hear_it(&self, sender: Option<&AnyObject>) {
            let tag = sender.and_then(|sender| sender.downcast_ref::<NSControl>()).map_or(-1, NSControl::tag);
            let button = sender.and_then(|sender| sender.downcast_ref::<NSButton>());
            with_state(|state| {
                if stopped_by(state, button) {
                    return Some(());
                }
                let text = report_model::model_says(&state.page, usize::try_from(tag).ok())?;
                state.player.say(&text, state.settings.language);
                playing_from(state, button);
                Some(())
            });
            watch_playing();
        }

        /// The tag is the sentence to play; -1 is the word alone, from the first sentence.
        #[unsafe(method(hearMine:))]
        fn hear_mine(&self, sender: Option<&AnyObject>) {
            let tag = sender.and_then(|sender| sender.downcast_ref::<NSControl>()).map_or(-1, NSControl::tag);
            let button = sender.and_then(|sender| sender.downcast_ref::<NSButton>());
            with_state(|state| {
                if stopped_by(state, button) {
                    return Some(());
                }
                let sentence = state.page.sentences.get(usize::try_from(tag).unwrap_or(0))?;
                let clip = state.db.as_ref()?.clip(sentence.clip_id).ok()??;
                let pcm = audio::opus_ogg::read(&state.paths.resolve(&clip.path)).ok()?;
                let heard = if tag < 0 {
                    sound::word(&pcm, sentence.word_start_ms, sentence.word_end_ms)
                } else {
                    sound::cut(&pcm, sentence.start_ms, sentence.end_ms, 100)
                };
                state.player.play(heard);
                playing_from(state, button);
                Some(())
            });
            watch_playing();
        }

        #[unsafe(method(hearTry:))]
        fn hear_try(&self, sender: Option<&AnyObject>) {
            let button = sender.and_then(|sender| sender.downcast_ref::<NSButton>());
            with_state(|state| {
                if stopped_by(state, button) {
                    return;
                }
                let pcm = match state.practice.last() {
                    Some(Outcome::Scored(attempt)) => attempt.pcm.clone(),
                    Some(Outcome::Said(said)) => said.pcm.clone(),
                    _ => return,
                };
                state.player.play(&pcm);
                playing_from(state, button);
            });
            watch_playing();
        }

        /// The tag is the sentence to say again; -1 is the word alone.
        #[unsafe(method(practice:))]
        fn practice(&self, sender: Option<&AnyObject>) {
            let tag = sender.and_then(|sender| sender.downcast_ref::<NSControl>()).map_or(-1, NSControl::tag);
            practise(self.mtm(), usize::try_from(tag).map_or(Spot::Word, Spot::Sentence));
        }

        /// The Practice page's microphone.
        #[unsafe(method(speak:))]
        fn speak(&self, _sender: Option<&AnyObject>) {
            speak(self.mtm());
        }

        /// A button beside an app that was not recorded: the tag is twice its row, and one
        /// more for Never.
        #[unsafe(method(appChoice:))]
        fn app_choice(&self, sender: Option<&AnyObject>) {
            let tag = sender.and_then(|sender| sender.downcast_ref::<NSControl>()).map_or(-1, NSControl::tag);
            let Ok(at) = usize::try_from(tag) else { return };
            let Some(app) = with_state(|state| state.page.unrecorded.get(at).cloned()).flatten() else { return };
            let id = app.bundle_id;
            crate::settings_window::ask_role(self.mtm(), window().as_deref(), "role-report", &app.name, true, move |role| {
                if let Some(role) = role {
                    crate::app::choose_app(id.clone(), role);
                }
            });
        }

        /// A button of the first report's setup: the tag is its step.
        #[unsafe(method(setupAction:))]
        fn setup_action(&self, sender: Option<&AnyObject>) {
            let tag = sender.and_then(|sender| sender.downcast_ref::<NSControl>()).map_or(-1, NSControl::tag);
            let step = with_state(|state| state.page.setup.as_ref()?.steps.get(usize::try_from(tag).ok()?).map(|step| step.kind)).flatten();
            match step {
                Some(StepKind::Microphone) if crate::mic_access::status() == MicAccess::NotAsked => {
                    crate::mic_access::request(|granted| {
                        tracing::info!(granted, "microphone access answered");
                        crate::app::microphone_answered();
                    });
                }
                Some(StepKind::Microphone) => crate::mic_access::open_settings(),
                Some(StepKind::Engines) => install(),
                Some(StepKind::Login) => crate::app::open_at_login(turned_on(sender)),
                Some(StepKind::Meetings) => {
                    let on = turned_on(sender);
                    with_state(|state| state.settings.record_meetings = on);
                    crate::app::record_meetings(on);
                }
                Some(StepKind::Language) | None => {}
            }
        }

        /// The button of an empty place: the tag is what it does, by its place among those.
        #[unsafe(method(emptyAction:))]
        fn empty_action(&self, sender: Option<&AnyObject>) {
            let tag = sender.and_then(|sender| sender.downcast_ref::<NSControl>()).map_or(-1, NSControl::tag);
            match usize::try_from(tag).ok().and_then(|tag| EmptyDoes::ALL.get(tag).copied()) {
                Some(EmptyDoes::Install) => install(),
                Some(EmptyDoes::AllowMicrophone) => crate::mic_access::request(|granted| {
                    tracing::info!(granted, "microphone access answered");
                    crate::app::microphone_answered();
                }),
                Some(EmptyDoes::OpenMicrophoneSettings) => crate::mic_access::open_settings(),
                Some(EmptyDoes::Practise) => open_practice(self.mtm(), None),
                None => {}
            }
        }

        /// The page of the sound a word's page names: the tag is the part that names it.
        #[unsafe(method(openSound:))]
        fn open_sound(&self, sender: Option<&AnyObject>) {
            let tag = sender.and_then(|sender| sender.downcast_ref::<NSControl>()).map_or(-1, NSControl::tag);
            let row = with_state(|state| {
                let sound = state.page.sections.get(usize::try_from(tag).ok()?)?.lead.as_ref()?.opens.clone()?;
                state.rows.iter().position(|row| report_model::target_of(state.report.as_ref(), &state.lists, *row) == Some(Target::Sound(sound.clone())))
            })
            .flatten();
            if let Some(row) = row {
                after_the_click(move |_| {
                    if let Some((views, _)) = views() {
                        choose(&views, row);
                    }
                });
            }
        }

        /// The reading a sound's page offers: the tag is its place among the language's.
        #[unsafe(method(openReading:))]
        fn open_reading(&self, sender: Option<&AnyObject>) {
            let tag = sender.and_then(|sender| sender.downcast_ref::<NSControl>()).map_or(-1, NSControl::tag);
            if let Ok(reading) = usize::try_from(tag) {
                after_the_click(move |mtm| open_practice(mtm, Some(reading)));
            }
        }

        /// The text of one's own is to be written again.
        #[unsafe(method(editText:))]
        fn edit_text(&self, _sender: Option<&AnyObject>) {
            with_state(|state| {
                choose_text(state, Mode::Own);
                state.text.writing = true;
            });
            after_the_click(show_page);
        }

        /// One of the Practice page's three ways to practise was chosen on its bar.
        #[unsafe(method(textMode:))]
        fn text_mode(&self, sender: Option<&AnyObject>) {
            let chosen = sender.and_then(|sender| sender.downcast_ref::<NSSegmentedControl>()).map(|control| control.selectedSegment());
            let Some(mode) = chosen.and_then(|at| report_model::Mode::ALL.get(usize::try_from(at).ok()?).copied()) else { return };
            with_state(|state| {
                choose_text(state, mode);
                keep_way(state);
            });
            show_page(self.mtm());
        }

        /// A reading was chosen in the Practice page's list of them.
        #[unsafe(method(chooseText:))]
        fn choose_text(&self, sender: Option<&AnyObject>) {
            let tag = sender.and_then(|sender| sender.downcast_ref::<NSPopUpButton>()).map(|popup| popup.selectedTag());
            let Some(reading) = tag.and_then(|tag| usize::try_from(tag).ok()) else { return };
            with_state(|state| {
                state.text.reading = reading;
                choose_text(state, Mode::Readings);
                keep_way(state);
            });
            show_page(self.mtm());
        }

        /// The bookmarked words are to be practised, in the sentences they were said in.
        #[unsafe(method(practiceBookmarks:))]
        fn practice_bookmarks(&self, _sender: Option<&AnyObject>) {
            let reading = with_state(|state| sov_core::readings::of(state.settings.language).len());
            open_practice(self.mtm(), reading);
        }

        /// The page's word is to be practised in the sentences it was said in.
        #[unsafe(method(readWord:))]
        fn read_word(&self, _sender: Option<&AnyObject>) {
            after_the_click(|mtm| {
                let reading = with_state(|state| {
                    let word = state.page.practice.clone()?;
                    // The ones the page has: what is opened is what was asked for.
                    state.text.word = Some((word, report_model::to_read(&state.page)));
                    Some(sov_core::readings::of(state.settings.language).len() + 1)
                });
                if let Some(Some(reading)) = reading {
                    open_practice(mtm, Some(reading));
                }
            });
        }

        /// The request for an assistant is to be shown, or to be closed.
        #[unsafe(method(turnRequest:))]
        fn turn_request(&self, _sender: Option<&AnyObject>) {
            with_state(|state| state.text.request = if state.text.request.is_some() { None } else { Some(request_for(state)) });
            show_page(self.mtm());
        }

        /// The request shown is to go on the clipboard.
        #[unsafe(method(copyRequest:))]
        fn copy_request(&self, _sender: Option<&AnyObject>) {
            let Some(request) = with_state(|state| state.text.request.clone()).flatten() else { return };
            let board = NSPasteboard::generalPasteboard();
            board.clearContents();
            // SAFETY: a constant of AppKit.
            board.setString_forType(&ns(&request), unsafe { NSPasteboardTypeString });
            page::say_copied();
        }

        /// The language chosen in the first report's setup.
        #[unsafe(method(chooseLanguage:))]
        fn choose_language(&self, sender: Option<&AnyObject>) {
            let chosen = sender.and_then(|sender| sender.downcast_ref::<NSPopUpButton>()).map(|popup| popup.indexOfSelectedItem());
            let Some(language) = chosen.and_then(|at| Language::ALL.get(usize::try_from(at).ok()?).copied()) else { return };
            let scoring = with_state(|state| {
                (state.save)(Box::new(move |settings| settings.language = language));
                Scoring::new(language, state.settings.scorer)
            });
            if let Some(scoring) = scoring.filter(|by| by.scorer.scores(by.language)) {
                set_scoring(self.mtm(), scoring);
            } else if scoring.is_some() {
                set_scoring(self.mtm(), Scoring::new(language, ScorerKind::default()));
            }
        }

        #[unsafe(method(footAction:))]
        fn foot_action(&self, _sender: Option<&AnyObject>) {
            match with_state(|state| foot(state).1).flatten() {
                Some((_, FootAction::Score)) => score_now(),
                Some((_, FootAction::Install)) => install(),
                None => {}
            }
        }
    }
);

/// Whether the switch that sent an action was turned on. A button is: it does one thing.
fn turned_on(sender: Option<&AnyObject>) -> bool {
    sender.and_then(|sender| sender.downcast_ref::<objc2_app_kit::NSSwitch>()).is_none_or(crate::form::is_on)
}

/// Keeps the way to practise and the reading last chosen, for the next time the window is
/// opened: a choice, and nothing of what was said. The sentences of one word are gone with the
/// window, and the reading chosen before them is the one kept: a word of the person's has no
/// place in the settings, which nothing clears.
fn keep_way(state: &mut State) {
    let way = state.text.mode;
    let readings = sov_core::readings::of(state.settings.language);
    let reading = match readings.get(state.text.reading) {
        Some(reading) => Some(reading.title.to_owned()),
        None if state.text.reading == readings.len() => Some(sov_core::readings::BOOKMARKED.to_owned()),
        None => state.settings.practice_reading.clone(),
    };
    state.settings.practice_way = way;
    state.settings.practice_reading = reading.clone();
    (state.save)(Box::new(move |settings| {
        settings.practice_way = way;
        settings.practice_reading = reading;
    }));
}

/// Goes to the Practice page, with the reading named chosen on it.
fn open_practice(_mtm: MainThreadMarker, reading: Option<usize>) {
    let Some((views, _)) = views() else { return };
    let row = with_state(|state| {
        if let Some(reading) = reading {
            state.text.reading = reading;
            choose_text(state, Mode::Readings);
            keep_way(state);
        }
        state.rows.iter().position(|row| *row == Row::Practice)
    })
    .flatten();
    if let Some(row) = row {
        choose(&views, row);
    }
}

impl Controller {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        // SAFETY: NSObject's init on a freshly allocated instance.
        unsafe { msg_send![super(this), init] }
    }
}

/// The button whose sound is playing. While it plays, the button is the way to stop it: a
/// long sentence would otherwise have to be heard out.
struct Playing {
    button: Retained<NSButton>,
    /// What the button showed and was called before it became a stop.
    image: Option<Retained<NSImage>>,
    label: Option<Retained<NSString>>,
}

/// How often the end of a sound is looked for, while a button shows a stop for it.
const PLAYING_LOOK: std::time::Duration = std::time::Duration::from_millis(150);

/// Whether a microphone of the page is open. Nothing is played then: on loudspeakers it would
/// be heard, and the Mac's voice judged as the person's.
fn hears(state: &State) -> bool {
    state.spoken.open.is_some() || state.practice.is_recording()
}

/// Whether the click on `button` starts no sound: a microphone is open, or it was on the stop
/// of the sound that button started, which is stopped.
fn stopped_by(state: &mut State, button: Option<&NSButton>) -> bool {
    if hears(state) {
        return true;
    }
    let same = matches!((&state.playing, button), (Some(playing), Some(button)) if std::ptr::eq(&*playing.button, button));
    if same && state.player.is_busy() {
        state.player.stop();
        play_again(state);
        true
    } else {
        false
    }
}

/// `button` started a sound: until the sound ends its symbol is a stop, and one that is a
/// symbol alone is called so. One with words on it keeps them.
fn playing_from(state: &mut State, button: Option<&NSButton>) {
    play_again(state);
    let Some(button) = button else { return };
    let playing = Playing { button: objc2::Message::retain(button), image: button.image(), label: button.accessibilityLabel() };
    if button.image().is_some()
        && let Some(stop) = NSImage::imageWithSystemSymbolName_accessibilityDescription(&ns(parts::STOP), None)
    {
        button.setImage(Some(&stop));
    }
    if button.title().is_empty() {
        button.setAccessibilityLabel(Some(&ns("Stop")));
    }
    state.playing = Some(playing);
}

/// The button that showed a stop plays again.
fn play_again(state: &mut State) {
    if let Some(playing) = state.playing.take() {
        playing.button.setImage(playing.image.as_deref());
        playing.button.setAccessibilityLabel(playing.label.as_deref());
    }
}

/// Looks for the end of the sound a button shows a stop for, only while one does.
fn watch_playing() {
    if with_state(|state| state.playing.is_some() && !std::mem::replace(&mut state.watching, true)) == Some(true) {
        look_at_playing();
    }
}

fn look_at_playing() {
    let on = with_state(|state| {
        let on = state.playing.is_some() && state.player.is_busy();
        if !on {
            play_again(state);
            state.watching = false;
        }
        on
    });
    if on == Some(true) {
        let when = dispatch2::DispatchTime::try_from(PLAYING_LOOK).unwrap_or(dispatch2::DispatchTime::NOW);
        if DispatchQueue::main().after(when, look_at_playing).is_err() {
            with_state(|state| {
                play_again(state);
                state.watching = false;
            });
        }
    }
}

/// A bar of the chart of speech was clicked: the chart shows the stretch inside it, as if
/// the span were chosen and the period stepped to.
fn open_bar(slot: usize) {
    // The chart that was clicked goes with the page that is built again.
    after_the_click(move |mtm| {
        let opened = with_state(|state| {
            let (span, end) = state.page.speech.as_ref()?.opens.get(slot).copied().flatten()?;
            state.settings.speech_span = span;
            state.speech_anchor = end;
            // The stretch is the one clicked, and not the newest that has a rating.
            state.speech_settled = true;
            state.words_shown = report_model::WORDS_FIRST;
            (state.save)(Box::new(move |settings| settings.speech_span = span));
            Some(())
        });
        if opened.flatten().is_some() {
            show_page(mtm);
        }
    });
}

/// Does `then` once the click in hand is done with. For a control in a row of the list
/// whose action builds the list again: the row's views, the control among them, go with the
/// old list, and the control is still sending its action.
fn after_the_click(then: impl FnOnce(MainThreadMarker) + Send + 'static) {
    DispatchQueue::main().exec_async(move || {
        if let Some(mtm) = MainThreadMarker::new() {
            then(mtm);
        }
    });
}

/// The toolbar from its leading edge: the line that follows the sidebar's edge (what comes
/// after it starts over the page), back and forward before the title, then, at the
/// trailing edge, the size of the text and the search.
fn toolbar_ids() -> Retained<NSArray<NSString>> {
    // SAFETY: constants of AppKit.
    let (separator, space) = unsafe { (NSToolbarSidebarTrackingSeparatorItemIdentifier, NSToolbarFlexibleSpaceItemIdentifier) };
    NSArray::from_retained_slice(&[ns(&separator.to_string()), ns(NAV_ITEM), ns(&space.to_string()), ns(SEARCH_ITEM)])
}

/// One of the toolbar's own items; the system's (the separator, the space) it makes itself.
fn toolbar_item(id: &str) -> Option<Retained<NSToolbarItem>> {
    TOOLS.with(|tools| tools.borrow().iter().find(|(name, _)| *name == id).map(|(_, item)| item.clone()))
}

/// A stretch opens ending with the newest day that has a rating: today's speech is rated
/// tonight, so one that ended today would open with its last bar empty every time, and a
/// day by the hour with nothing at all. Once, until the span is chosen again: after that
/// the stretch is the person's to move.
fn settle_speech(state: &mut State) {
    if std::mem::replace(&mut state.speech_settled, true) {
        return;
    }
    if let Some(day) = state.standing.as_ref().and_then(|standing| trend::rated_day(&standing.days, state.speech_anchor)) {
        state.speech_anchor = day;
    }
}

/// Reads where the person stands: by the engine to show, and by the others that have a
/// history too.
fn read_standing(state: &mut State) {
    let today = local_date(now_ms());
    state.standing = state.db.as_ref().and_then(|db| history::load(db, &state.settings, &today).ok());
    let shown = state.standing.as_ref().map(|standing| standing.scoring.scorer);
    state.elsewhere = match &state.db {
        Some(db) => Scoring::all(state.settings.language)
            .filter(|by| Some(by.scorer) != shown)
            .filter_map(|by| history::load_by(db, &state.settings, &today, by).ok())
            .filter(|standing| !standing.days.is_empty())
            .collect(),
        None => Vec::new(),
    };
}

/// The engine whose scores the day shown is made of: the one chosen, or while that one has
/// none of the day, the one that has. The window's title names it.
fn day_engine(state: &State) -> ScorerKind {
    state.report.as_ref().map_or(state.settings.scorer, |report| report.engine)
}

/// Looks for what is being searched for, among that engine's scores.
fn find(state: &mut State) {
    state.lists.found = match (&state.db, state.query.is_empty()) {
        (Some(db), false) => search::search(db, state.settings.scoring().by(day_engine(state)), &state.query, FOUND).ok(),
        _ => None,
    };
}

/// The chart of speech for the stretch the window is on.
fn speech_of(state: &State, standing: &Standing) -> Option<Speech> {
    speech_for(state, standing, state.settings.speech_span, state.speech_anchor)
}

/// The chart of speech for the stretch of `span` that ends with `end`.
fn speech_for(state: &State, standing: &Standing, span: Span, end: chrono::NaiveDate) -> Option<Speech> {
    let today = chrono::NaiveDate::parse_from_str(&standing.today, "%Y-%m-%d").ok()?;
    let end = end.min(today);
    let hours = match (span, &state.db) {
        (Span::Day, Some(db)) => history::hours(db, standing.scoring, &end.format("%Y-%m-%d").to_string()).unwrap_or_default(),
        _ => Vec::new(),
    };
    let trend = trend::trend(span, end, today, &standing.days, &hours);
    let rated_ever = standing.days.iter().any(|day| day.score_words > 0);
    let words = trend::words(span, end, &[], &standing.days, trend::WordRank::Changed);
    Some(report_model::speech(&trend, standing.scoring, &crate::dates::hour, rated_ever, Some(&words)))
}

/// The words of the stretch the chart of speech is on. None while no history of words is
/// kept: then there is no word to follow.
fn words_of(state: &State, standing: &Standing) -> Option<report_model::WordsPart> {
    if standing.words.is_empty() || state.settings.speech_span == Span::Day {
        return None;
    }
    words_for(state, standing, state.settings.speech_span, state.speech_anchor)
}

/// The words of the stretch of `span` that ends with `end`, against the stretch before.
fn words_for(state: &State, standing: &Standing, span: Span, end: chrono::NaiveDate) -> Option<report_model::WordsPart> {
    let today = chrono::NaiveDate::parse_from_str(&standing.today, "%Y-%m-%d").ok()?;
    let words = trend::words(span, end.min(today), &standing.words, &standing.days, trend::WordRank::Changed);
    Some(report_model::words_part(&words, span, state.words_shown))
}

/// How the week of the report is called on this day ([`report_model::week_name`]).
fn week_name(state: &State) -> String {
    let today = local_date(now_ms());
    report_model::week_name(state.report.as_ref().map_or(today.as_str(), |report| report.date.as_str()), &today)
}

/// Writes each word of a list out in its sounds, with the one to work on marked: as the
/// week's list has the word, else as it is still kept. A word that came out right every
/// time has none to work on, but on the page of a sound (`of_sound`), which it is weak in.
fn with_sounds(state: &State, rows: &mut [report_model::WordRow], of_sound: bool) {
    let by_the_days = Settings { scorer: day_engine(state), ..state.settings.clone() };
    for row in rows {
        let listed = state.report.as_ref().and_then(|report| report.focus.iter().find(|focus| focus.word == row.word));
        row.sounds = match listed {
            Some(word) => Some(report_model::word_sounds(word)),
            None => state.db.as_ref().and_then(|db| report::find_word(db, &row.word, &by_the_days).ok().flatten()).as_ref().map(report_model::word_sounds),
        }
        .or_else(|| looked_up(state, &row.word));
        if let Some((_, marks)) = row.sounds.as_mut().filter(|_| !of_sound && row.now.as_deref() == Some("100%")) {
            marks.clear();
        }
    }
}

/// The sounds of a word as they were looked up, none of them marked: for one with no
/// recording to read them from.
fn looked_up(state: &State, word: &str) -> Option<(String, Vec<(usize, usize)>)> {
    let sounds = history::sounds_of(state.db.as_ref()?, state.settings.language, word).ok().flatten()?;
    Some(report_model::sounds_text(&sounds, &[]))
}

/// The times a word was said in the week the lists are of, and the times weak, where its
/// history by the engine shown has them.
fn in_the_week(state: &State, word: &str) -> Option<(u32, u32)> {
    let standing = state.standing.as_ref().filter(|standing| standing.scoring.scorer == day_engine(state))?;
    let last = state.report.as_ref()?.date.as_str();
    let first = report::window_start(last);
    let days = standing.word(word)?.days.iter().filter(|day| day.date >= first && day.date.as_str() <= last);
    Some(days.fold((0, 0), |(said, weak), day| (said + day.said, weak + day.weak))).filter(|(said, _)| *said > 0)
}

/// The page of `word`, wherever it was chosen: as the day's list has it; else every time it
/// is still kept; else what the history has of it; else its name and the buttons. A word
/// opened from a line of practice is shown by every time it is still kept, whatever the
/// day's list has of it: the list is of speech, and has no line of the one just read.
fn page_of_word(state: &State, word: &str) -> Page {
    let chosen = state.settings.scorer;
    let db = state.db.as_ref();
    let transcript = |clip| db.and_then(|db| db.transcript(clip).ok().flatten());
    // The word's history by the engine shown, else by another that has one of it.
    let standings = || state.standing.iter().chain(&state.elsewhere);
    let history = standings().find_map(|standing| Some((standing.word(word)?, standing.scoring.scorer)));
    let today = standings().next().map_or_else(|| local_date(now_ms()), |standing| standing.today.clone());
    let from_practice = matches!(state.rows.get(state.selected), Some(Row::Practice));
    let has_page = |ipa: &str| state.report.as_ref().is_some_and(|report| report.sounds.iter().any(|sound| sound.ipa == ipa));
    let kept = report_model::kept_for(state.settings.retention_days);
    let of_the_day = state.report.as_ref().filter(|_| !from_practice).and_then(|report| report.focus.iter().find(|focus| focus.word == word));
    let said = match of_the_day {
        Some(focus) => Some(report_model::word_page(focus, state.settings.language, &week_name(state), &has_page, transcript, app_name, crate::dates::day_and_time)),
        None => {
            let by_the_days = Settings { scorer: day_engine(state), ..state.settings.clone() };
            db.and_then(|db| report::find_word(db, word, &by_the_days).ok().flatten())
                .map(|found| {
                    let page = report_model::found_word_page(&found, state.settings.language, &kept, &has_page, transcript, app_name, crate::dates::day_and_time);
                    // The number that led here, where a list of the week has one.
                    match in_the_week(state, word).filter(|_| !from_practice) {
                        Some((said, weak)) => Page { summary: report_model::right_of(said, weak, &week_name(state)), ..page },
                        None => page,
                    }
                })
        }
    };
    let page = report_model::word_with_history(word, said, history, Engines { chosen, day: day_engine(state) }, &today, &kept);
    let reads = chosen.follows() && !report_model::to_read(&page).is_empty();
    Page { sounds: page.sounds.or_else(|| looked_up(state, word)), reads, ..page }
}

/// Fills the page on the right from the state.
fn show_page(mtm: MainThreadMarker) {
    let Some((views, controller)) = views() else { return };
    let Some(shown) = with_state(page_shown) else { return };
    let title = shown.page.empty.as_ref().map_or(&shown.page.title, |empty| &empty.title);
    views.window.setTitle(&ns(if title.is_empty() { "School of Voice" } else { title }));
    lay_out(mtm, &views.page, &controller, &shown);
    tell_practising();
    // The foot of the list says less beside a page that says it all.
    show_foot();
}

/// The page of the place chosen, read from what is kept.
fn page_now(state: &State) -> Page {
    let scorer = state.settings.scorer;
    let row = state.rows.get(state.selected).copied();
    let word = row.and_then(|row| report_model::page_word(state.report.as_ref(), &state.lists, row, state.opened.as_deref()));
    match (&state.report, row, word) {
        // A word's page comes before its row's own: one opened from the Summary's list or
        // from the bookmarks is shown under their row.
        (_, Some(_), Some(word)) => page_of_word(state, &word),
        (_, Some(Row::Summary), _) => match &state.standing {
            Some(standing) => {
                let kept = standing.scoring.scorer;
                let mut page = report_model::summary_page(standing, kept, scorer, state.settings.keep_history);
                if page.empty.is_none() {
                    page.speech = speech_of(state, standing);
                    // A day lists the words that came out weak on it, which it needs no
                    // history for while its recordings are kept.
                    page.words = day_words_of(state, standing).or_else(|| words_of(state, standing));
                    if let Some(words) = &mut page.words {
                        with_sounds(state, &mut words.rows, false);
                    }
                    page.sources = summary_sources(state, standing);
                    page.unrecorded = unrecorded_of(state, standing);
                    page
                } else if state.report.is_none() {
                    // Nothing is scored yet: what has to be in place for a first report.
                    setup_page(state)
                } else {
                    page
                }
            }
            None => Page::default(),
        },
        (_, Some(Row::Practice), _) => {
            if let Some(page) = practice_needs(state) {
                return page;
            }
            let by = state.settings.scoring();
            let said = state.db.as_ref().and_then(|db| sov_core::session::said(db, by, state.spoken.counted(), &state.settings).ok()).unwrap_or_default();
            // A reading is followed by the first engine alone: with the other chosen, the
            // page is for speaking freely.
            let follows = by.scorer.follows();
            let of = report_model::Practising {
                said: &said,
                // Words told with no session in the window are a reading put on the page for a
                // picture, which shows it going on.
                speaking: if state.spoken.number == 0 && !state.text.said.is_empty() { Speaking::Open } else { state.spoken.speaking() },
                since: state.spoken.since,
                begun: state.spoken.number > 0,
                by,
                week: week_rating(state),
                problem: state.spoken.problem.as_deref(),
                shown: state.spoken.shown,
                turned: &state.spoken.turned,
                texts: follows.then(|| report_model::Texts {
                    readings: sov_core::readings::of(by.language),
                    bookmarked: !bookmarked(state).is_empty(),
                    word: state.text.word.as_ref().filter(|(_, sentences)| !sentences.is_empty()).map(|(word, _)| word.as_str()),
                    mode: state.text.mode,
                    reading: state.text.reading,
                    own: state.text.pasted.as_deref().unwrap_or_default(),
                    writing: state.text.writing,
                    request: state.text.request.as_deref(),
                }),
                text: (follows && state.text.mode != Mode::Free).then(|| report_model::TextRead {
                    sentences: &state.text.sentences,
                    at: state.text.at,
                    said: &state.text.said,
                    // Words told are of a reading going on: so a picture of one has its mark.
                    listening: state.spoken.open.is_some() || !state.text.said.is_empty(),
                    cut: state.text.cut,
                    read: &state.text.read,
                    told: state.text.told.as_deref(),
                    pending: state.text.pending,
                }),
            };
            report_model::practice_page(&of, |at| crate::dates::day_and_time_lately(at, now_ms()), crate::dates::time)
        }
        (_, Some(Row::Bookmarks), _) => {
            let order = state.settings.bookmarks_order;
            // As the list beside the page counts them, over the week it is of.
            let last = state.report.as_ref().map_or_else(|| local_date(now_ms()), |report| report.date.clone());
            let first = report::window_start(&last);
            let marked = state.standing.as_ref().map(|standing| history::marked(standing, order, &first, &last)).unwrap_or_default();
            let mut page = report_model::bookmarks_page(&marked, order, (&first, &last), &week_name(state));
            if let Some(glossary) = &mut page.glossary {
                glossary.practice = state.settings.scorer.follows() && !bookmarked(state).is_empty();
                for group in &mut glossary.groups {
                    with_sounds(state, &mut group.words, false);
                }
            }
            page
        }
        (_, Some(Row::FoundSentence(index)), _) => {
            let found = state.lists.found.as_ref().and_then(|found| found.sentences.get(index));
            let transcript = found.and_then(|found| state.db.as_ref()?.transcript(found.clip_id).ok().flatten());
            let query = state.lists.found.as_ref().map_or("", |found| found.query.as_str());
            found.map(|found| report_model::found_sentence_page(found, query, transcript.as_ref(), app_name, crate::dates::day_and_time)).unwrap_or_default()
        }
        (Some(report), Some(Row::Sound(index)), _) => {
            let mut page = report.sounds.get(index).map(|habit| report_model::sound_page(habit, report.language, &week_name(state))).unwrap_or_default();
            for section in &mut page.sections {
                with_sounds(state, &mut section.words, true);
            }
            page
        }
        (_, None, _) if state.lists.found.is_some() => report_model::nothing_found_page(&state.query, &report_model::kept_for(state.settings.retention_days)),
        (Some(_), _, _) => Page::default(),
        (None, _, _) => setup_page(state),
    }
}

/// How the speech of the last seven days up to one with a rating was said, by the engine
/// chosen: what practice is held against, and the week the Summary opens on. `None`: no day
/// is rated by it.
fn week_rating(state: &State) -> Option<f64> {
    let standing = state.standing.as_ref().filter(|standing| standing.scoring == state.settings.scoring())?;
    let today = local_time(now_ms()).date_naive();
    trend::trend(Span::Week, trend::rated_day(&standing.days, today)?, today, &standing.days, &[]).average
}

/// The Practice page while nothing can be said into it.
fn practice_needs(state: &State) -> Option<Page> {
    // A page put together for a picture shows what it was asked for.
    if state.spoken.open.is_some() || !state.text.said.is_empty() {
        return None;
    }
    // A Mac whose microphone the app may not use yet is asked on the click that opens it:
    // a test run says nothing of the access.
    let microphone = if is_test_run() { MicAccess::Allowed } else { crate::mic_access::status() };
    report_model::practice_needs(microphone, engines::missing(&state.settings), engines::found_whisper(&state.settings).is_some(), &work_shown(state))
}

/// The work the window says is going on: its own, or an install begun elsewhere (the app
/// brings its engines up to date by itself, and the Settings window installs too).
fn work_shown(state: &State) -> Work {
    match (&state.work, engines::going()) {
        (Work::Idle, Some(step)) => Work::Installing(step),
        (work, _) => work.clone(),
    }
}

/// What has to be in place for a first report, for someone who has none yet.
fn setup_page(state: &State) -> Page {
    let kept = state.db.as_ref().and_then(|db| history::languages(db).ok()).unwrap_or_default();
    let missing = engines::missing(&state.settings);
    report_model::nothing_scored_page(&report_model::Ready {
        language: state.settings.language,
        kept: &kept,
        microphone: crate::mic_access::status(),
        missing,
        whisper_found: engines::found_whisper(&state.settings).is_some(),
        update: engines::update_of(missing).as_ref(),
        work: &work_shown(state),
        login: &crate::login_item::status(),
        meetings: state.settings.record_meetings,
        clips: state.db.as_ref().map_or(0, |db| engines::waiting(db, &state.settings)),
        nightly_at: &sov_core::settings::parse_clock(&state.settings.nightly_at).map_or_else(|| state.settings.nightly_at.clone(), |(hour, minute)| crate::dates::time_of_day(hour, minute)),
    })
}

/// The first and the last day of the stretch the Summary is on, as dates are written.
fn stretch(state: &State, standing: &Standing) -> Option<(String, String)> {
    let today = chrono::NaiveDate::parse_from_str(&standing.today, "%Y-%m-%d").ok()?;
    let (first, last) = trend::period(state.settings.speech_span, state.speech_anchor.min(today));
    let write = |day: chrono::NaiveDate| day.format("%Y-%m-%d").to_string();
    Some((write(first), write(last)))
}

/// The words of the day the Summary is on, when it is on a day: the ones that came out
/// weak on it. None where nothing says which they were: its recordings are gone, and no
/// history of words is kept.
fn day_words_of(state: &State, standing: &Standing) -> Option<report_model::WordsPart> {
    if state.settings.speech_span != Span::Day {
        return None;
    }
    let (_, day) = stretch(state, standing)?;
    let report = report::load(state.db.as_ref()?, &day, &state.settings).ok().filter(|report| report.overall().is_some());
    if report.is_none() && standing.words.is_empty() {
        return None;
    }
    let words = trend::day_words(&day, report.as_ref(), &standing.words, &standing.days);
    Some(report_model::day_words_part(&words, state.words_shown))
}

/// The apps that had the microphone in the stretch the Summary is on and were not
/// recorded, for a person to say what each is.
fn unrecorded_of(state: &State, standing: &Standing) -> Vec<report_model::Unrecorded> {
    let (Some(db), Some((from, to))) = (&state.db, stretch(state, standing)) else { return Vec::new() };
    let rules = &state.settings.rules;
    db.unrecorded(&from, &to)
        .unwrap_or_default()
        .into_iter()
        .filter(|(id, _)| rules.role(id).is_none())
        .map(|(id, times)| report_model::Unrecorded { name: app_name(&id), bundle_id: id, times })
        .collect()
}

/// The apps the scored speech of the days `from..=to` came from, with `note` under them.
fn sources_of(state: &State, db: &Db, language: Language, from: &str, to: &str, note: Option<String>) -> Option<report_model::Sources> {
    let rules = &state.settings.rules;
    let apps: Vec<(Option<String>, String, bool, u32, i64)> = db
        .sources(language, from, to)
        .unwrap_or_default()
        .into_iter()
        .map(|(id, clips, ms)| match id {
            Some(id) => (Some(id.clone()), app_name(&id), rules.is_meeting_place(&id), clips, ms),
            None => (None, "Another app".to_owned(), false, clips, ms),
        })
        .collect();
    report_model::sources(&apps, note)
}

/// The apps the speech of the stretch the Summary is on came from, as far back as the
/// clips go: which app a person spoke in is not kept longer than they are, and a stretch
/// that has speech from before says from when its apps are.
fn summary_sources(state: &State, standing: &Standing) -> Option<report_model::Sources> {
    let db = state.db.as_ref()?;
    let (from, to) = stretch(state, standing)?;
    let language = standing.scoring.language;
    let kept_from = db.sources_from(language, &from, &to).ok().flatten()?;
    let speech_before = standing.days.iter().any(|day| day.date >= from && day.date < kept_from && day.spoken.is_some());
    sources_of(state, db, language, &from, &to, report_model::sources_note(&kept_from, speech_before))
}

/// Makes the place chosen the page shown, and gives what it is laid out from.
fn page_shown(state: &mut State) -> Shown {
    settle_speech(state);
    state.page = page_now(state);
    let by = state.settings.scoring();
    state.best = state.page.practice.as_deref().and_then(|word| tries::best(state.db.as_ref()?, &state.paths, word, by).ok().flatten());
    // A try belongs to the page of its word: on another page it is over, and unheard.
    state.practice.keep_to(state.page.practice.as_deref());
    // The microphone is open only where a person sees that it is: it closes with the
    // Practice page, and what was said is still scored.
    if state.page.speak.is_none() {
        state.spoken.open = None;
    }
    Shown {
        page: state.page.clone(),
        marked: state.page.practice.as_ref().map(|word| state.marked.contains(word)),
        recording: state.practice.awaited().filter(|_| state.practice.is_recording()).and_then(|asked| report_model::spot_of(&state.page, asked)),
        awaited: state.practice.awaited().and_then(|asked| report_model::spot_of(&state.page, asked)),
        attempt: state
            .practice
            .last_asked()
            .and_then(|asked| report_model::spot_of(&state.page, asked))
            .zip(state.practice.last().cloned()),
        best: state.best.as_ref().map(|best| best.made_at),
        whole: state.whole.is_some() && state.whole == state.page.practice,
        scale: report_model::text_scale(state.settings.text_size),
    }
}

/// The line at the foot of the list and its button, from what waits and what goes on.
fn foot(state: &State) -> (String, Option<(String, FootAction)>) {
    // A page that says what is missing and has the button for it is enough: the same
    // words and the same button beside it would be said twice. What went wrong is said
    // here alone, so it stays.
    let asks = state.page.setup.is_some() || state.page.empty.as_ref().is_some_and(|empty| empty.action.is_some());
    if asks && state.problem.is_none() {
        return (String::new(), None);
    }
    let waiting = state.db.as_ref().map_or(0, |db| engines::waiting(db, &state.settings));
    let today = state.db.as_ref().is_some_and(|db| engines::waiting_is_of(db, &state.settings, &local_date(now_ms())));
    report_model::footer(&work_shown(state), engines::missing(&state.settings), (waiting, today), state.problem.as_deref())
}

/// The longest line the foot's button stands beside: "128 clips to score" does, and a
/// sentence about engines that are missing does not.
const FOOT_BESIDE: usize = 24;

/// Brings the foot of the list up to date: what is waiting, or going on.
fn show_foot() {
    let Some((views, _)) = views() else { return };
    let Some((line, action)) = with_state(|state| foot(state)) else { return };
    views.foot.setStringValue(&ns(&line));
    views.foot.setHidden(line.is_empty());
    views.action.setHidden(action.is_none());
    // A few words and their button are one line; a sentence has its button under it.
    let beside = line.chars().count() <= FOOT_BESIDE;
    views.foot_row.setOrientation(if beside { NSUserInterfaceLayoutOrientation::Horizontal } else { NSUserInterfaceLayoutOrientation::Vertical });
    views.foot_row.setAlignment(if beside { NSLayoutAttribute::CenterY } else { NSLayoutAttribute::Leading });
    if let Some((title, _)) = action {
        views.action.setTitle(&ns(&title));
        // Called by the words on it; the line over it, when there is one, is what
        // VoiceOver adds.
        views.action.setAccessibilityLabel(Some(&ns(&title)));
        views.action.setAccessibilityHelp((!line.is_empty()).then(|| ns(&line)).as_deref());
    }
    let line = crate::updates::line(&crate::updates::state());
    views.update.setStringValue(&ns(&line));
    views.update.setHidden(line.is_empty());
    views.foot_line.setHidden(views.foot.isHidden() && views.action.isHidden() && views.update.isHidden());
}

/// What goes on about a newer version changed: an open window says it.
pub fn update_changed() {
    show_foot();
}

/// The window, while there is one: what the app says in answer to something done in it
/// comes down over it as a sheet.
pub fn window() -> Option<Retained<NSWindow>> {
    views().map(|(views, _)| views.window)
}

/// Builds the list again from what the state holds.
fn rebuild_rows(state: &mut State) {
    state.rows = report_model::rows(state.report.as_ref(), &state.lists);
}

/// Where the window is: the day, what is searched for, and the place chosen.
fn place_now(state: &State) -> Option<Place> {
    let row = *state.rows.get(state.selected)?;
    let target = match (&state.opened, row) {
        (Some(word), Row::Bookmarks) => Target::Marked(word.clone()),
        (Some(word), Row::Summary) => Target::Listed(word.clone()),
        (Some(word), Row::Practice) => Target::Spoken(word.clone()),
        (Some(word), Row::Sound(index)) => {
            Target::OfSound(state.report.as_ref()?.sounds.get(index)?.ipa.clone(), word.clone())
        }
        _ => report_model::target_of(state.report.as_ref(), &state.lists, row)?,
    };
    Some(Place { date: state.report.as_ref().map(|report| report.date.clone()), query: state.query.clone(), target })
}

/// Notes where the window is as a place visited, and brings back and forward up to date.
fn visit() {
    with_state(|state| {
        if let Some(place) = place_now(state) {
            state.trail.visit(place);
        }
    });
    show_trail();
}

/// Offers back and forward as far as the places visited go.
fn show_trail() {
    let Some((views, _)) = views() else { return };
    if let Some((back, forward)) = with_state(|state| (state.trail.can_go_back(), state.trail.can_go_forward())) {
        views.nav.setEnabled_forSegment(back, 0);
        views.nav.setEnabled_forSegment(forward, 1);
    }
}

/// Shows the list and the page as the state has them.
fn refill(mtm: MainThreadMarker) {
    let Some((views, _)) = views() else { return };
    let Some(selected) = with_state(|state| state.selected) else { return };
    reload_list(&views, Some(selected));
    let selected = views.table.selectedRow();
    if selected >= 0 {
        views.table.scrollRowToVisible(selected);
    }
    show_page(mtm);
    show_foot();
}

/// Reads what the list holds, the words and the sounds of the week up to the newest day
/// that is scored, and shows it, on the place the window was on when that is still there.
/// The list is where a person stands: it moves as days are scored, and not with the
/// stretch the Summary is on.
fn load(mtm: MainThreadMarker) {
    let shown = with_state(|state| {
        let was = place_now(state).map(|place| place.target);
        state.dates = state.db.as_ref().and_then(|db| report::dates(db, state.settings.language).ok()).unwrap_or_default();
        state.report = match (&state.db, state.dates.first()) {
            (Some(db), Some(date)) => report::load_week(db, date, &state.settings).ok(),
            _ => None,
        };
        read_standing(state);
        let standing = state.standing.as_ref();
        state.marked = standing.map(|standing| standing.bookmarks.iter().cloned().collect()).unwrap_or_default();
        state.bookmarked = std::cell::OnceCell::new();
        state.lists.bookmarks = standing.map(|standing| standing.bookmarks.clone()).unwrap_or_default();
        // A sentence is gone from a reading when its recording goes.
        if let (Some(db), Some((_, sentences))) = (&state.db, &mut state.text.word) {
            sentences.retain(|(_, clip)| db.clip(*clip).is_ok_and(|clip| clip.is_some()));
        }
        find(state);
        rebuild_rows(state);
        state.selected = was
            .and_then(|was| report_model::row_of(state.report.as_ref(), &state.lists, &state.rows, &was))
            .unwrap_or_else(|| report_model::first_choice(&state.rows, state.lists.found.is_some()));
    });
    if shown.is_some() {
        refill(mtm);
    }
}

/// Looks for `query` and puts what is found in the list's place; with nothing to look for,
/// the list is back.
fn look_for(mtm: MainThreadMarker, query: &str) {
    let changed = with_state(|state| {
        let query = search::normalized(query);
        if query == state.query {
            return false;
        }
        state.query = query;
        find(state);
        rebuild_rows(state);
        state.selected = report_model::first_choice(&state.rows, state.lists.found.is_some());
        state.opened = None;
        state.player.stop();
        true
    });
    if changed == Some(true) {
        refill(mtm);
    }
}

/// Goes to a place visited before: its search, its day, its row.
fn go(mtm: MainThreadMarker, place: Place) {
    let Some((views, _)) = views() else { return };
    let query = with_state(|state| state.query.clone()).unwrap_or_default();
    if place.query != query {
        views.search.setStringValue(&ns(&place.query));
        look_for(mtm, &place.query);
    }
    let found = with_state(|state| {
        let row = report_model::row_of(state.report.as_ref(), &state.lists, &state.rows, &place.target)?;
        let opened = match &place.target {
            Target::Marked(word) | Target::Listed(word) | Target::Spoken(word) | Target::OfSound(_, word) => Some(word.clone()),
            _ => None,
        };
        if row != state.selected || opened != state.opened {
            state.selected = row;
            state.opened = opened;
            state.player.stop();
        }
        Some(())
    })
    .flatten();
    if found.is_some() {
        refill(mtm);
        match place.target {
            Target::Summary | Target::Bookmarks | Target::Practice => back_to_the_list(),
            _ => scroll_page(&views, None),
        }
    }
}

/// How far down the page is scrolled.
fn page_offset(views: &Views) -> Option<f64> {
    Some(views.page.enclosingScrollView()?.contentView().bounds().origin.y)
}

/// Scrolls the page of a window made for a picture `points` down from its top; and again a
/// moment later, for one that is shown: the system softens what is under the toolbar as a
/// page on screen scrolls, and not one that was scrolled before it was.
pub fn scrolled(points: f64) {
    let scroll = move || {
        let Some((views, _)) = views() else { return };
        scroll_page(&views, None);
        let top = page_offset(&views).unwrap_or(0.0);
        scroll_page(&views, Some(top + points));
    };
    scroll();
    let when = dispatch2::DispatchTime::try_from(std::time::Duration::from_millis(700)).unwrap_or(dispatch2::DispatchTime::NOW);
    let _ = DispatchQueue::main().after(when, scroll);
}

/// Shows the page from `offset` down, or from its top: a place newly come to is read
/// from its first line, whatever the page before it was scrolled to.
fn scroll_page(views: &Views, offset: Option<f64>) {
    let Some(scroll) = views.page.enclosingScrollView() else { return };
    // The new page has its height only once it is laid out.
    views.window.layoutIfNeeded();
    let clip = scroll.contentView();
    let mut bounds = clip.bounds();
    bounds.origin.y = offset.unwrap_or(-scroll.contentInsets().top);
    clip.scrollToPoint(clip.constrainBoundsRect(bounds).origin);
    scroll.reflectScrolledClipView(&clip);
}

/// How many of the weak words a page underlines a click would not find, in a window laid
/// out: none, in a build that works ([`parts::words_a_click_misses`]).
pub fn words_a_click_misses(window: &NSWindow) -> usize {
    let Some(content) = window.contentView() else { return 0 };
    content.layoutSubtreeIfNeeded();
    parts::words_a_click_misses(&content)
}

/// Opens the page of a word named on the page shown. A word of the list is chosen there, so
/// that the list says which page this is; one that is not in it is shown under the place it
/// was opened from. Practice's microphone closes with its page, and what was said is still
/// scored.
fn open_from_page(mtm: MainThreadMarker, word: String) {
    let Some((views, _)) = views() else { return };
    let left_at = page_offset(&views);
    let row = with_state(|state| {
        state.rows.iter().position(|row| matches!(row, Row::Word(_)) && report_model::row_word(state.report.as_ref(), &state.lists, *row).as_ref() == Some(&word))
    })
    .flatten();
    if let Some(row) = row {
        // The place left is noted with how far down it was, for the way back.
        choose(&views, row);
        with_state(|state| state.list_at = left_at);
        if let Ok(at) = usize::try_from(views.table.selectedRow()) {
            views.table.scrollRowToVisible(at as NSInteger);
        }
        return;
    }
    with_state(|state| {
        state.opened = Some(word);
        state.list_at = left_at;
        state.player.stop();
    });
    show_page(mtm);
    scroll_page(&views, None);
    visit();
}

/// Shows the Summary's page, the bookmarks' or Practice, where it was left for a word's.
fn back_to_the_list() {
    let Some((views, _)) = views() else { return };
    scroll_page(&views, with_state(|state| state.list_at).flatten());
}

/// Back, or forward, along the places visited.
fn step(mtm: MainThreadMarker, forward: bool) {
    let place = with_state(|state| if forward { state.trail.forward() } else { state.trail.back() }).flatten();
    if let Some(place) = place {
        go(mtm, place);
    }
    // Not a new place: only what back and forward can do has changed.
    show_trail();
}

/// Sets the page's text a step larger or smaller, and keeps that.
fn resize_text(mtm: MainThreadMarker, by: i32) {
    let step = with_state(|state| {
        let (smallest, largest) = sov_core::settings::TEXT_SIZES;
        let step = (state.settings.text_size + by).clamp(smallest, largest);
        if step != state.settings.text_size {
            state.settings.text_size = step;
            (state.save)(Box::new(move |settings| settings.text_size = step));
        }
        step
    });
    if step.is_none() {
        return;
    }
    show_page(mtm);
}

/// Puts a bookmark on the page's word, or takes it off. The page of bookmarks has it, or
/// no longer has it, the next time it is shown; the word's own page stays where it is.
fn toggle_bookmark(mtm: MainThreadMarker) {
    let done = with_state(|state| {
        let word = state.page.practice.clone()?;
        let marked = !state.marked.contains(&word);
        keep_bookmark(state, word.clone(), marked);
        if marked {
            state.marked.insert(word);
        } else {
            state.marked.remove(&word);
        }
        let mut bookmarks: Vec<String> = state.marked.iter().cloned().collect();
        bookmarks.sort();
        if let Some(standing) = &mut state.standing {
            standing.bookmarks = bookmarks.clone();
        }
        state.lists.bookmarks = bookmarks;
        state.bookmarked = std::cell::OnceCell::new();
        let here = state.rows.get(state.selected).copied();
        rebuild_rows(state);
        if let Some(row) = here.and_then(|here| state.rows.iter().position(|row| *row == here)) {
            state.selected = row;
        }
        Some(())
    })
    .flatten();
    if done.is_some() {
        let Some((views, _)) = views() else { return };
        let Some(selected) = with_state(|state| state.selected) else { return };
        reload_list(&views, Some(selected));
        show_page(mtm);
    }
}

/// Writes a bookmark on a thread of its own, with a connection of its own: the window's is
/// for reading, and a run that is writing makes everyone else wait. The page has it at
/// once; where it could not be written, the page is read again as it is kept.
fn keep_bookmark(state: &State, word: String, marked: bool) {
    let (path, language) = (state.paths.db(), state.settings.language);
    let spawned = std::thread::Builder::new().name("bookmark".into()).spawn(move || {
        if let Err(err) = Db::open(&path).and_then(|db| history::set_bookmark(&db, language, &word, marked, now_ms())) {
            tracing::warn!("a bookmark could not be kept: {err}");
            DispatchQueue::main().exec_async(|| {
                if let Some(mtm) = MainThreadMarker::new() {
                    reload(mtm);
                }
            });
        }
    });
    if let Err(err) = spawned {
        tracing::warn!("the bookmark thread did not start: {err}");
    }
}

/// What the app's menus can ask of an open report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Back,
    Forward,
    LargerText,
    SmallerText,
    Find,
    /// The stretch before the one the Summary shows, and the one after: what its arrows do.
    Earlier,
    Later,
    /// The stretch that ends with the newest day that has a rating.
    Latest,
    /// The page's word said by the Mac.
    HearIt,
    /// Starts a practice try of the page's word, or stops the one going on.
    Practise,
    /// Puts a bookmark on the page's word, or takes it off.
    Bookmark,
}

impl Command {
    /// Every command; a menu item names one by its place here.
    pub const ALL: [Command; 11] = [
        Command::Back,
        Command::Forward,
        Command::LargerText,
        Command::SmallerText,
        Command::Find,
        Command::Earlier,
        Command::Later,
        Command::Latest,
        Command::HearIt,
        Command::Practise,
        Command::Bookmark,
    ];
}

pub fn command(mtm: MainThreadMarker, command: Command) {
    let Some((views, _)) = views() else { return };
    match command {
        Command::Back => step(mtm, false),
        Command::Forward => step(mtm, true),
        Command::LargerText => resize_text(mtm, 1),
        Command::SmallerText => resize_text(mtm, -1),
        Command::Find => {
            views.window.makeFirstResponder(Some(&views.search));
        }
        Command::Earlier => step_stretch(mtm, false),
        Command::Later => step_stretch(mtm, true),
        Command::Latest => show_latest(mtm),
        Command::HearIt => hear_it(),
        Command::Practise => match with_state(|state| state.page.speak.is_some()) {
            Some(true) => speak(mtm),
            _ => practise(mtm, Spot::Word),
        },
        Command::Bookmark => toggle_bookmark(mtm),
    }
}

/// Whether a menu can offer `command` now, and what its entry says when that changes with
/// the page (the bookmark put on or taken off). Nothing is offered with no window open.
pub fn offer(command: Command) -> (bool, Option<String>) {
    with_state(|state| {
        let (smallest, largest) = sov_core::settings::TEXT_SIZES;
        let word = state.page.practice.as_ref();
        match command {
            Command::Back => (state.trail.can_go_back(), None),
            Command::Forward => (state.trail.can_go_forward(), None),
            Command::LargerText => (state.settings.text_size < largest, None),
            Command::SmallerText => (state.settings.text_size > smallest, None),
            Command::Find => (true, None),
            Command::Earlier => (state.page.speech.as_ref().is_some_and(|speech| speech.earlier), None),
            Command::Later => (state.page.speech.as_ref().is_some_and(|speech| speech.later), None),
            Command::Latest => (state.page.speech.as_ref().is_some_and(|speech| speech.latest.is_some()), None),
            Command::HearIt => (state.page.say.is_some(), None),
            // On the Practice page it is that page's microphone.
            Command::Practise => {
                let ready = state.page.speak.as_ref().is_some_and(|speak| speak.ready || speak.open);
                let open = hears(state);
                (word.is_some() || ready, Some(if open { "Stop" } else { "Record" }.to_owned()))
            }
            Command::Bookmark => {
                let marked = word.is_some_and(|word| state.marked.contains(word));
                (word.is_some(), Some(if marked { "Remove Bookmark" } else { "Add Bookmark" }.to_owned()))
            }
        }
    })
    .unwrap_or((false, None))
}

/// The page's word in the Mac's voice.
fn hear_it() {
    with_state(|state| {
        if hears(state) {
            return;
        }
        if let Some(text) = report_model::model_says(&state.page, None) {
            state.player.say(&text, state.settings.language);
        }
    });
}

/// Moves the Summary to the stretch after the one its chart shows, or to the one before.
fn step_stretch(mtm: MainThreadMarker, later: bool) {
    with_state(|state| {
        // No further than the newest day with a rating: what comes after it is empty.
        let today = local_time(now_ms()).date_naive();
        let newest = state.standing.as_ref().and_then(|standing| trend::rated_day(&standing.days, today)).unwrap_or(today);
        state.speech_anchor = trend::step(state.settings.speech_span, state.speech_anchor, if later { 1 } else { -1 }, newest);
        state.words_shown = report_model::WORDS_FIRST;
    });
    show_page(mtm);
}

/// Moves the Summary to the stretch that ends with the newest day that has a rating.
fn show_latest(mtm: MainThreadMarker) {
    let moved = with_state(|state| {
        state.speech_anchor = state.page.speech.as_ref()?.latest?;
        state.words_shown = report_model::WORDS_FIRST;
        Some(())
    });
    if moved.flatten().is_some() {
        show_page(mtm);
    }
}

/// Starts a practice try at `spot` of the page (its word alone, or one of its sentences),
/// or stops the one going on.
fn practise(mtm: MainThreadMarker, spot: Spot) {
    let call = crate::app::on_a_call();
    // `Some(false)`: the try could not start. `None`: the page is no word's.
    let started = with_state(|state| {
        // Stop: the microphone closes, and what was said is scored.
        if state.practice.stop() {
            return Some(true);
        }
        let asked = report_model::asked_at(&state.page, spot)?;
        state.player.stop();
        if let Some(name) = call {
            state.practice.refuse(asked, Outcome::Failed(format!("{name} has the microphone")));
            return Some(false);
        }
        if !engines::scorer_installed(state.settings.scorer, &state.settings) {
            let why = format!("{} is not installed", state.settings.scorer.name());
            state.practice.refuse(asked, Outcome::Failed(why));
            return Some(false);
        }
        let number = TRIES.replace(TRIES.get() + 1);
        // The last try stays on the page until this one has its result.
        let recording = practice::start(
            asked.clone(),
            state.settings.input_device.clone(),
            state.paths.clone(),
            engines::judge(&state.settings),
            state.engine.clone(),
            move |outcome| DispatchQueue::main().exec_async(move || tried(number, outcome)),
        );
        state.practice.begin(number, asked, recording);
        Some(true)
    })
    .flatten();
    if started.is_some() {
        show_page(mtm);
    }
    // A try that could not start says why on the page, and to VoiceOver.
    if started == Some(false) {
        say_try();
    }
}

/// Opens the Practice page's microphone, or closes it: what was said is then scored to
/// its end.
fn speak(mtm: MainThreadMarker) {
    let call = crate::app::on_a_call();
    with_state(|state| {
        if state.spoken.open.take().is_some() {
            return;
        }
        state.player.stop();
        state.spoken.problem = match engines::missing(&state.settings) {
            _ if call.is_some() => call.map(|name| format!("{name} has the microphone. Practice when the call is over.")),
            Some(engines::Missing::Engines) => Some("The engines are not installed yet.".to_owned()),
            Some(engines::Missing::Scorer(kind)) => Some(format!("{} is not installed.", kind.name())),
            Some(engines::Missing::Update(_)) if engines::going().is_some() => Some("The engines are being updated. Try again in a minute.".to_owned()),
            Some(engines::Missing::Update(_)) => Some("The engines’ update is not in yet.".to_owned()),
            None => None,
        };
        if state.spoken.problem.is_some() {
            return;
        }
        let number = state.spoken.number + 1;
        let reads = state.settings.scorer.follows() && state.text.mode != Mode::Free;
        // With no text to read there is nothing to record: what is said then would be
        // speaking freely, which is a way of its own to choose.
        if reads && state.text.sentences.is_empty() {
            return;
        }
        if reads {
            state.text.writing = false;
            // Read to its end before: it is read again from the start.
            if state.text.at >= state.text.sentences.len() {
                state.text.at = 0;
                state.text.read.clear();
            }
            state.text.said.clear();
            state.text.told = None;
            let session = session::start_reading(
                state.settings.input_device.clone(),
                DataPaths::new(data_dir()),
                engines::session(&state.settings),
                state.settings.clone(),
                session::Shared { transcriber: state.spoken.transcriber.clone(), scorer: state.engine.clone() },
                session::Text { sentences: state.text.sentences.clone(), from: state.text.at },
                move |event| DispatchQueue::main().exec_async(move || spoke(number, event)),
            );
            state.spoken = Spoken {
                number,
                since: now_ms(),
                day: midnight(),
                open: Some(session),
                scoring: false,
                problem: None,
                closed: None,
                transcriber: state.spoken.transcriber.clone(),
                shown: report_model::LOG_STEP,
                turned: HashSet::new(),
            };
            return;
        }
        let session = session::start(
            state.settings.input_device.clone(),
            state.paths.clone(),
            engines::session(&state.settings),
            state.settings.clone(),
            session::Shared { transcriber: state.spoken.transcriber.clone(), scorer: state.engine.clone() },
            move |event| DispatchQueue::main().exec_async(move || spoke(number, event)),
        );
        state.spoken = Spoken {
            number,
            since: now_ms(),
            day: midnight(),
            open: Some(session),
            scoring: true,
            problem: None,
            closed: None,
            transcriber: state.spoken.transcriber.clone(),
            shown: report_model::LOG_STEP,
            turned: HashSet::new(),
        };
    });
    show_page(mtm);
}

/// Closes the microphone of the practice, a session's or a try's, and says `why` on the page
/// of the one it was open on: what was said until then is scored as after Stop.
pub fn close_practice(why: String) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let closed = with_state(|state| {
        let session = state.spoken.open.take().is_some();
        if session {
            state.spoken.closed = Some(why);
        }
        session | state.practice.stop()
    });
    if closed == Some(true) {
        show_page(mtm);
    }
}

/// Tells the app whether a microphone of the practice is open, when that has changed: the
/// menu says so, and a newer version does not go in under it.
fn tell_practising() {
    let now = with_state(|state| hears(state)).unwrap_or_default();
    if PRACTISING.replace(now) != now {
        crate::app::practising(now);
    }
}

/// The text of one's own was typed in or pasted into: it is the text to read from here on,
/// from its first sentence. The page stays as it is, but for whether there is something to
/// record, and the place it is written in keeps the keyboard.
fn own_text_changed(written: String) {
    let ready = with_state(|state| {
        if state.text.mode != Mode::Own || state.spoken.open.is_some() || state.text.pasted.as_deref() == Some(written.as_str()) {
            return None;
        }
        state.text.pasted = Some(written);
        choose_text(state, Mode::Own);
        let ready = !state.text.sentences.is_empty();
        if let Some(speak) = &mut state.page.speak {
            speak.ready = ready;
        }
        Some(ready)
    })
    .flatten();
    if let Some(ready) = ready {
        page::set_ready(ready, report_model::idle_note(Some(ready)));
    }
}

/// What a person can ask any assistant for a text to read with: made of the words the week
/// came out weak on and the sounds to work on. The app sends it nowhere.
fn request_for(state: &State) -> String {
    let language = state.settings.language;
    let report = state.report.as_ref();
    let words: Vec<String> = report.map(|report| report.focus.iter().map(|word| word.word.clone()).collect()).unwrap_or_default();
    let named = |report: &Report| -> Vec<String> {
        let sounds = report.sounds.iter().filter(|sound| sound.ipa != sov_core::report::STRESS);
        sounds.take(3).map(|sound| sov_core::sounds::label(language, &sound.ipa)).collect()
    };
    sov_core::readings::prompt(language, &words, &report.map(named).unwrap_or_default())
}

/// Session `number` says something of itself, on the main thread.
fn spoke(number: u64, event: session::Event) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    if matches!(event, session::Event::Over(_)) {
        rest_engines();
    }
    // `Some(true)`: it is over, and it is the session the window is on.
    let over = with_state(|state| {
        if state.spoken.number != number {
            return None;
        }
        // The sentences whose ink is to be set again, and whether one of them was kept.
        let (mut changed, mut kept) = (Vec::new(), false);
        match event {
            session::Event::Over(problem) => {
                state.spoken.open = None;
                state.spoken.scoring = false;
                state.spoken.problem = problem.map(|why| format!("That could not be recorded and scored: {why}")).or(state.spoken.closed.take());
                state.text.said.clear();
                return Some(true);
            }
            // While a text is read the page is not laid out again: the text stays where
            // it is, and what changes is set where it stands (`changed`).
            session::Event::Said { sentence, said } => {
                if sentence == state.text.at {
                    state.text.said = said;
                    changed.push(sentence);
                }
            }
            session::Event::Ending { sentence } => {
                state.text.at = sentence + 1;
                state.text.pending = Some(sentence);
                state.text.said.clear();
                state.text.told = None;
                changed.extend([sentence, sentence + 1]);
            }
            session::Event::Read { sentence, clip } => {
                state.text.read.push((sentence, clip));
                note_practised(state);
                state.text.at = state.text.at.max(sentence + 1);
                if state.text.pending == Some(sentence) {
                    state.text.pending = None;
                }
                kept = true;
                changed.push(sentence);
            }
            // Rare, and with something to tell: the page is laid out again.
            session::Event::Missed { sentence, unclear, next } => {
                state.text.told = Some(report_model::missed_note(unclear.as_deref(), next != sentence));
                state.text.at = next;
                state.text.pending = None;
                state.text.said.clear();
                return Some(false);
            }
            session::Event::Heard => return Some(false),
            // The end follows.
            session::Event::Quiet => state.spoken.closed = Some("The microphone was closed: nothing was said for five minutes.".to_owned()),
        }
        // What was said so far is read back for the words that came out weak and for the
        // rating, once a sentence is kept.
        let by = state.settings.scoring();
        let said = kept.then(|| state.db.as_ref().and_then(|db| sov_core::session::said(db, by, state.spoken.counted(), &state.settings).ok())).flatten();
        let text = report_model::TextRead {
            sentences: &state.text.sentences,
            at: state.text.at,
            said: &state.text.said,
            listening: true,
            cut: state.text.cut,
            read: &state.text.read,
            told: None,
            pending: state.text.pending,
        };
        for index in changed.into_iter().filter(|index| *index < state.text.sentences.len()) {
            let kept = said.as_ref().and_then(|said| report_model::kept_of(&text, index, said));
            page::restyle(index, &report_model::read_state(&text, index, kept));
        }
        let rated = said.as_ref().map(report_model::rated_now);
        page::set_place(&report_model::reading_place(Some(state.text.at), state.text.sentences.len(), state.text.cut), rated.flatten().as_ref());
        None
    })
    .flatten();
    let on_the_page = with_state(|state| state.page.speak.is_some()) == Some(true);
    if over.is_none() || !on_the_page {
        return;
    }
    show_page(mtm);
    // VoiceOver says how it came out once the microphone is closed: while it is open, the
    // microphone would hear it.
    if over == Some(true) {
        let said = with_state(|state| {
            let said = state.page.speak.as_ref().map(|speak| speak.said.clone()).filter(|said| !said.is_empty());
            said.or_else(|| state.spoken.problem.clone())
        })
        .flatten();
        if let (Some(said), Some((views, _))) = (said, views()) {
            announce(&views.window, &said);
        }
    }
}

/// A sentence was read for the word it has: the day is one the word was practised on, as it is
/// by a try, when a history is kept.
fn note_practised(state: &mut State) {
    let by = state.settings.scoring();
    let Some((db, word)) = state.db.as_ref().zip(state.text.practises(by.language)).filter(|_| state.settings.keep_history) else { return };
    if let Err(err) = history::note_practice(db, &local_date(now_ms()), by, word) {
        tracing::warn!("a practice could not be noted: {err}");
    }
    read_standing(state);
}

/// The result of try `number` is here, seconds after the try and on the main thread.
fn tried(number: u64, outcome: Outcome) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    rest_engines();
    let waited_for = with_state(|state| {
        let waited_for = state.practice.arrived(number, outcome);
        // Waited for or not, the try is in the history now: the word's page and the
        // summary count it.
        read_standing(state);
        waited_for
    });
    if waited_for.is_none() {
        return;
    }
    show_page(mtm);
    // VoiceOver says the rating, where otherwise a person would have to go and look for
    // it. A try the person left behind is not theirs to hear of.
    if waited_for == Some(true) {
        say_try();
    }
}

/// Has VoiceOver say how the last try came out.
fn say_try() {
    let said = with_state(|state| state.practice.last().map(report_model::outcome_text)).flatten();
    if let (Some(said), Some((views, _))) = (said, views()) {
        announce(&views.window, &said);
    }
}

/// The engines were used and are not for now: unless they are again, they go in a while,
/// however long the window stays open.
fn rest_engines() {
    let wait = WAITS.with(|waits| waits.borrow_mut().begin());
    let when = dispatch2::DispatchTime::try_from(practice::ENGINES_KEPT).unwrap_or(dispatch2::DispatchTime::NOW);
    let waiting = DispatchQueue::main().after(when, move || {
        let gone = with_state(|state| {
            let in_use = state.spoken.open.is_some() || state.practice.awaited().is_some();
            // Whoever still has a hold of an engine keeps it until they are done with it.
            WAITS.with(|waits| waits.borrow().ends(wait, in_use)).then(|| [std::mem::take(&mut state.engine), std::mem::take(&mut state.spoken.transcriber)])
        });
        if let Some(engines) = gone.flatten() {
            tracing::info!("nothing was practised for a while: the engines are let go");
            engines.into_iter().for_each(retire);
        }
    });
    if waiting.is_err() {
        tracing::warn!("the engines stay until the window is closed");
    }
}

/// Lets go of the engine's process on a thread of its own: the process is given seconds
/// to end, and a try that is still being scored holds it until it has its answer.
fn retire(engine: SharedEngine) {
    let spawned = std::thread::Builder::new().name("engine-exit".into()).spawn(move || drop(engine));
    if let Err(err) = spawned {
        tracing::warn!("the thread that ends the engine did not start: {err}");
    }
}

/// Runs `job` on a thread of its own and `after` on the main thread with its result. One
/// job at a time: the foot of the list shows which.
fn work<T: Send + 'static>(
    begin: Work,
    job: impl FnOnce() -> Result<T, String> + Send + 'static,
    after: impl FnOnce(MainThreadMarker, Result<T, String>) + Send + 'static,
) {
    let free = with_state(|state| {
        let free = state.work == Work::Idle;
        if free {
            state.work = begin;
            state.problem = None;
        }
        free
    });
    if free != Some(true) {
        return;
    }
    show_work();
    let spawned = std::thread::Builder::new().name("report-work".into()).spawn(move || {
        let result = job();
        DispatchQueue::main().exec_async(move || {
            with_state(|state| state.work = Work::Idle);
            if let Some(mtm) = MainThreadMarker::new() {
                after(mtm, result);
            }
            show_work();
        });
    });
    if spawned.is_err() {
        with_state(|state| state.work = Work::Idle);
        show_work();
    }
}

fn progress(update: impl FnOnce(&mut Work) + Send + 'static) {
    DispatchQueue::main().exec_async(move || {
        with_state(|state| update(&mut state.work));
        show_work();
    });
}

/// Brings what the window says of the work going on up to date: the foot of the list, and
/// the page too when it is the first report's setup, whose lines say the same.
fn show_work() {
    let setup = with_state(|state| state.page.setup.is_some()) == Some(true);
    match MainThreadMarker::new().filter(|_| setup) {
        Some(mtm) => show_page(mtm),
        None => show_foot(),
    }
}

/// Has the clips that wait transcribed and scored now, as the night would.
fn score_now() {
    // The night's own run, when it is waiting for the person to stop speaking, is the one
    // that has the clips: asked for now, it goes on.
    engines::hurry();
    work(
        Work::Scoring(None),
        || {
            engines::run_nightly(false, false, &|| false, &mut |step: Progress| {
                progress(move |work| *work = Work::Scoring(Some(step)));
            })
        },
        |mtm, result| {
            if let Err(why) = &result {
                tracing::warn!("scoring from the report window: {why}");
            }
            with_state(|state| state.problem = result.err());
            reload(mtm);
        },
    );
}

/// Installs what the engine chosen still needs.
fn install() {
    let Some(settings) = with_state(|state| state.settings.clone()) else { return };
    work(
        Work::Installing("Python and the engines".into()),
        move || {
            engines::install_missing(&settings, false, &mut |step| {
                let step = step.to_owned();
                progress(move |work| *work = Work::Installing(step));
            })
        },
        |_, result| {
            if let Err(why) = &result {
                tracing::warn!("installing the engines: {why}");
            }
            with_state(|state| state.problem = result.err());
        },
    );
}

/// Another language or another engine was chosen in Settings: an open report is read
/// again as that one's.
pub fn set_scoring(mtm: MainThreadMarker, by: Scoring) {
    let changed = with_state(|state| {
        if state.settings.scoring() == by {
            return false;
        }
        if state.settings.language != by.language {
            // The word that is open and the places visited are of the language that was.
            state.opened = None;
            state.trail = Trail::default();
        }
        state.settings.language = by.language;
        state.settings.scorer = by.scorer;
        // The process that is running was started for what was chosen before, and so were
        // the last try and the one on its way. A new place for the next process: a try that
        // is still being scored keeps the old one, and may start its process there yet.
        retire(std::mem::take(&mut state.engine));
        state.practice = Practice::default();
        // A session is of one language and one engine: it ends with them, and a text to
        // read is of the language that was.
        state.text = Text::default();
        state.spoken.open = None;
        state.problem = None;
        true
    });
    if changed == Some(true) {
        reload(mtm);
    }
}

/// A setting the report shows by was changed elsewhere (whether a history is kept), or the
/// history itself was (it was cleared): an open report is read again.
pub fn settings_changed(mtm: MainThreadMarker, settings: &Settings) {
    with_state(|state| {
        state.settings.rules = settings.rules.clone();
        state.settings.record_meetings = settings.record_meetings;
        state.settings.keep_history = settings.keep_history;
        state.settings.history_copy = settings.history_copy;
        state.settings.retention_days = settings.retention_days;
    });
    reload(mtm);
}

/// Another microphone was chosen in Settings: the next practice try is recorded from it.
pub fn set_microphone(device: Option<String>) {
    with_state(|state| state.settings.input_device = device);
}

/// Reads an open report again, on the day it shows and the place it is on: what it is
/// made of changed behind it (a run scored the clips that waited, a setting it shows by).
pub fn reload(mtm: MainThreadMarker) {
    // `None`: no report window is open.
    if with_state(|_| ()).is_some() {
        load(mtm);
    }
}

/// Numbers of another Mac came in: an open window adds them, but for one that is being spoken into, which
/// has them when it is opened next.
pub fn copied_in(mtm: MainThreadMarker) {
    if with_state(|state| hears(state)) == Some(false) {
        load(mtm);
    }
}

/// Something was installed, or is being installed, from elsewhere: the foot of an open
/// window says what is still needed.
pub fn engines_changed() {
    show_work();
}

/// A clip was kept: a person on the first report's setup sees their first recording
/// ticked, and the foot of the list counts one more to score.
pub fn clip_kept() {
    show_work();
}

/// Opens the window, or brings it forward.
pub fn show(mtm: MainThreadMarker, save: SaveSettings) {
    match views() {
        Some(_) => reload(mtm),
        None => open(mtm, save),
    }
    visit();
    // What the person's other Macs have counted since this one looked last.
    if let Some(settings) = with_state(|state| state.settings.clone()) {
        crate::history_copy::sync_later(&settings, |result| {
            if matches!(result, Ok(taken) if taken > 0) {
                DispatchQueue::main().exec_async(|| MainThreadMarker::new().map_or((), copied_in));
            }
        });
    }
    let Some((views, _)) = views() else { return };
    #[allow(deprecated)] // An accessory app is not brought forward by the cooperative call.
    NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
    views.window.makeKeyAndOrderFront(None);
}

/// The window built and filled but not shown, on `row` of its list and with `query`
/// searched for: for a picture of it, or for what it hands to VoiceOver (`look.rs`).
///
/// The `query` `own` is no search either: it shows the Practice page as it is for a text
/// of one's own, and `own:TEXT` as it is once `TEXT` was typed into it.
/// A `query` of the form `read:R:S:W` is no search: it puts the window in the middle of a
/// reading on the Practice page, of the language's reading `R`, at its sentence `S`, with
/// the first `W` words of that sentence said well. The sentences before it are set as
/// they were last read in the data folder, if they were.
pub fn prepared(mtm: MainThreadMarker, row: Option<usize>, query: Option<&str>) -> Option<Retained<NSWindow>> {
    open(mtm, Box::new(|_| {}));
    let (views, _) = views()?;
    let reading = query.and_then(|query| query.strip_prefix("read:")).map(|rest| rest.split(':').filter_map(|part| part.parse().ok()).collect::<Vec<usize>>());
    // `own`: the Practice page as it is for a text of one's own, before one is written.
    let typed = query.and_then(|query| query.strip_prefix("own:"));
    let own = query == Some("own") || typed.is_some();
    if own {
        with_state(|state| choose_text(state, Mode::Own));
    }
    // `tried:FILE`: the page's word with FILE (16 kHz mono WAV) scored as a try of it, and
    // `said:FILE` as a try of its first sentence. Neither is kept.
    let tried = query.and_then(|query| query.strip_prefix("tried:").map(|file| (Spot::Word, file)).or_else(|| query.strip_prefix("said:").map(|file| (Spot::Sentence(0), file))));
    let query = query.filter(|_| reading.is_none() && !own && tried.is_none());
    if let Some([chosen, at, said]) = reading.as_deref() {
        with_state(|state| {
            state.text.reading = *chosen;
            choose_text(state, Mode::Readings);
            state.text.at = (*at).min(state.text.sentences.len());
            if let Some(line) = state.text.sentences.get(state.text.at) {
                let words = line.split_whitespace().scan(0, |from, word| {
                    let start = line[*from..].find(word).map_or(*from, |found| *from + found);
                    *from = start + word.len();
                    Some(start..*from)
                });
                state.text.said = words.take(*said).collect();
            }
            let kept = state.db.as_ref().and_then(|db| sov_core::session::said(db, state.settings.scoring(), sov_core::session::Since::one(0), &state.settings).ok()).unwrap_or_default();
            state.text.read = (0..state.text.at)
                .filter_map(|sentence| kept.lines.iter().rev().find(|line| line.text == state.text.sentences[sentence]).map(|line| (sentence, line.clip_id)))
                .collect();
            // The session is of the sentences before it.
            let read: Vec<i64> = state.text.read.iter().map(|(_, clip)| *clip).collect();
            if let Some(first) = kept.lines.iter().filter(|line| read.contains(&line.clip_id)).map(|line| line.said_at - line.start_ms).min() {
                state.spoken.since = first;
            }
        });
    }
    if let Some(query) = query {
        views.search.setStringValue(&ns(query));
        look_for(mtm, query);
    }
    if let Some(row) = row {
        // The page the window opens on is a place visited, as it is for a person: Back
        // leads to it from the row.
        visit();
        choose(&views, row);
    }
    // Typed once the page is there, as a person types it: the page sets it where it stands.
    if let Some(typed) = typed {
        page::type_own(typed);
    }
    if let Some((spot, file)) = tried {
        let outcome = |state: &State, asked: &practice::Asked| {
            let pcm = sov_core::audio::wav::read(std::path::Path::new(file)).ok()?;
            let by = engines::judge(&state.settings);
            Some(match &asked.line {
                None => practice::judge(&asked.word, pcm, &state.paths, &by, &state.engine, false),
                Some(line) => practice::judge_line(&asked.word, line, pcm, &state.paths, &by, &state.engine, false),
            })
        };
        with_state(|state| {
            if let Some(asked) = report_model::asked_at(&state.page, spot)
                && let Some(outcome) = outcome(state, &asked)
            {
                state.practice.refuse(asked, outcome);
            }
        });
        show_page(mtm);
    }
    Some(views.window.clone())
}

/// Presses the button or the segment called `name` in a window made for a picture, as a
/// click does. Only what goes about the window is pressed: nothing that opens a microphone,
/// makes a sound, scores, downloads, asks or writes to the clipboard.
pub fn press(window: &NSWindow, name: &str) -> Result<(), String> {
    fn within(view: &NSView, found: &mut dyn FnMut(&NSView) -> bool) -> bool {
        !view.isHidden() && (found(view) || view.subviews().iter().any(|inner| within(&inner, found)))
    }
    let goes: [Sel; 16] = [
        sel!(openWord:),
        sel!(readWord:),
        sel!(openSound:),
        sel!(openReading:),
        sel!(editText:),
        sel!(moreWords:),
        sel!(moreSentences:),
        sel!(moreSaid:),
        sel!(turnSitting:),
        sel!(turnRequest:),
        sel!(toggleBookmark:),
        sel!(orderChanged:),
        sel!(spanChanged:),
        sel!(periodStep:),
        sel!(textMode:),
        sel!(practiceBookmarks:),
    ];
    let practises = EmptyDoes::ALL.iter().position(|does| *does == EmptyDoes::Practise).map_or(-1, |at| at as isize);
    let mut pressed = Err(format!("nothing on the page is called {name}"));
    let content = window.contentView().ok_or("the window is empty")?;
    content.layoutSubtreeIfNeeded();
    let _ = within(&content, &mut |view| {
        if let Some(segments) = view.downcast_ref::<NSSegmentedControl>() {
            let called = |at: isize| [segments.labelForSegment(at), segments.toolTipForSegment(at)].iter().flatten().any(|label| label.to_string() == name);
            let Some(at) = (0..segments.segmentCount()).find(|at| called(*at)) else { return false };
            pressed = match segments.action() {
                Some(action) if goes.contains(&action) && segments.isEnabled() && segments.isEnabledForSegment(at) => {
                    // A control whose segments spring back holds the one pressed only while
                    // the mouse is down: it is had to hold this one for as long as it is asked.
                    let tracking = segments.trackingMode();
                    segments.setTrackingMode(objc2_app_kit::NSSegmentSwitchTracking::SelectOne);
                    segments.setSelectedSegment(at);
                    // SAFETY: the action is one of the controller's own, sent as a click sends it.
                    unsafe { segments.sendAction_to(Some(action), segments.target().as_deref()) };
                    segments.setTrackingMode(tracking);
                    Ok(())
                }
                _ => Err(format!("{name} cannot be pressed")),
            };
            return true;
        }
        let Some(button) = view.downcast_ref::<NSButton>() else { return false };
        let label = button.accessibilityLabel().map(|label| label.to_string()).unwrap_or_default();
        if button.title().to_string().trim() != name && label != name && !label.starts_with(&format!("{name}:")) {
            return false;
        }
        let goes_about = button.action().is_some_and(|action| goes.contains(&action) || (action == sel!(emptyAction:) && button.tag() == practises));
        pressed = if goes_about && button.isEnabled() {
            // SAFETY: no sender, as for a key.
            unsafe { button.performClick(None) };
            Ok(())
        } else {
            Err(format!("{name} cannot be pressed"))
        };
        true
    });
    pressed
}

/// Builds the window and fills it; does not show it.
fn open(mtm: MainThreadMarker, save: SaveSettings) {
    let controller = Controller::new(mtm);
    // SAFETY: a fresh allocation, a valid frame and style; released only by us.
    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(940.0, 620.0)),
            NSWindowStyleMask::Titled
                | NSWindowStyleMask::Closable
                | NSWindowStyleMask::Miniaturizable
                | NSWindowStyleMask::Resizable
                // The sidebar runs the full height of the window, under the title bar.
                | NSWindowStyleMask::FullSizeContentView,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    // SAFETY: the window is owned by OPEN until closed; AppKit must not release it on close.
    unsafe { window.setReleasedWhenClosed(false) };
    // Named after its page for the Window menu, Mission Control and VoiceOver; on the
    // window the page has its title set large already.
    window.setTitle(&ns("School of Voice"));
    window.setTitleVisibility(objc2_app_kit::NSWindowTitleVisibility::Hidden);
    window.setTabbingMode(objc2_app_kit::NSWindowTabbingMode::Disallowed);
    // The words on it are a person's own: it never reopens by itself.
    window.setRestorable(false);
    window.setDelegate(Some(ProtocolObject::from_ref(&*controller)));

    // The list, in the sidebar's own style, as two tables of one list: the anchors, which
    // stay where they are, and under them what the day brought, which scrolls.
    let head = list_table(mtm, &controller, "Summary, bookmarks and practice");
    head.setTag(HEAD);
    head.setBackgroundColor(&NSColor::clearColor());
    // A table outside a scroll view draws a ring round itself while it has the keyboard,
    // which the one that scrolls does not: the two are one list.
    head.setFocusRingType(objc2_app_kit::NSFocusRingType::None);
    let table = list_table(mtm, &controller, "Words and sounds to work on");
    // The window opens on a word, with the keyboard where it is.
    window.setInitialFirstResponder(Some(&table));
    let list = NSScrollView::new(mtm);
    list.setDocumentView(Some(&table));
    list.setHasVerticalScroller(true);
    list.setAutohidesScrollers(true);
    list.setDrawsBackground(false);

    // The toolbar's own: back and forward before the title and the search at the trailing
    // edge. The size of the text is the View menu's, as in Safari and Mail: macOS gives an
    // app no text size of the system's to follow, so the app keeps its own.
    let nav = pair(mtm, &controller, ["chevron.left", "chevron.right"], ["Back", "Forward"], sel!(navigate:));
    nav.setEnabled_forSegment(false, 0);
    nav.setEnabled_forSegment(false, 1);
    let search_item = NSSearchToolbarItem::initWithItemIdentifier(NSSearchToolbarItem::alloc(mtm), &ns(SEARCH_ITEM));
    let search = search_item.searchField();
    search_item.setPreferredWidthForSearchField(220.0);
    search.setAccessibilityLabel(Some(&ns("Search the words scored and what you said")));
    // SAFETY: the controller implements the action and outlives the field.
    unsafe {
        search.setTarget(target(&controller));
        search.setAction(Some(sel!(search:)));
    }
    let nav_item = tool(mtm, NAV_ITEM, "Back and Forward", &nav);
    nav_item.setNavigational(true);
    TOOLS.with(|tools| {
        *tools.borrow_mut() = vec![
            (NAV_ITEM, nav_item),
            (SEARCH_ITEM, Retained::into_super(search_item)),
        ];
    });

    // What is waiting or going on, at the foot of the sidebar; it takes no room while
    // there is nothing to say.
    let foot = text(mtm, "", 11.0, true);
    foot.setSelectable(false);
    let action = button(mtm, &controller, "Score", None, sel!(footAction:), "Score");
    let below = NSStackView::new(mtm);
    below.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    below.setAlignment(NSLayoutAttribute::Leading);
    below.setSpacing(8.0);
    let foot_row = NSStackView::new(mtm);
    foot_row.setSpacing(8.0);
    foot_row.addArrangedSubview(&foot);
    foot_row.addArrangedSubview(&action);
    // The line takes the room, so that beside it the button stands at the sidebar's edge.
    foot.setContentHuggingPriority_forOrientation(1.0, objc2_app_kit::NSLayoutConstraintOrientation::Horizontal);
    action.setContentHuggingPriority_forOrientation(900.0, objc2_app_kit::NSLayoutConstraintOrientation::Horizontal);
    below.addArrangedSubview(&foot_row);
    activate(&[foot_row.widthAnchor().constraintEqualToAnchor(&below.widthAnchor())]);
    // A newer version on its way in, under what the app itself has going on.
    let update = text(mtm, "", 11.0, true);
    update.setSelectable(false);
    below.addArrangedSubview(&update);
    let foot_line = NSBox::new(mtm);
    foot_line.setBoxType(NSBoxType::Separator);
    foot_line.setHidden(true);

    // A table gives itself the height of its rows and of the room it keeps round them,
    // whenever it lays them out. Held to a height by a constraint it takes its own back at
    // every step of a resize, and its rows jump. So the anchors' table is left to itself,
    // as a table in a scroll view is, in a view that is held in place for it (`reload_list`
    // says how tall).
    let anchors: Retained<TopDown> = {
        let this = TopDown::alloc(mtm).set_ivars(());
        // SAFETY: NSView's init on a freshly allocated instance.
        unsafe { msg_send![super(this), init] }
    };
    head.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
    anchors.addSubview(&head);

    let sidebar = NSView::new(mtm);
    for view in [&**anchors as &NSView, &**list as &NSView, &**foot_line as &NSView, &**below as &NSView] {
        view.setTranslatesAutoresizingMaskIntoConstraints(false);
        sidebar.addSubview(view);
    }
    let under_bar = sidebar.safeAreaLayoutGuide();
    let head_height = anchors.heightAnchor().constraintEqualToConstant(0.0);
    activate(&[
        anchors.topAnchor().constraintEqualToAnchor(&under_bar.topAnchor()),
        anchors.leadingAnchor().constraintEqualToAnchor(&sidebar.leadingAnchor()),
        anchors.trailingAnchor().constraintEqualToAnchor(&sidebar.trailingAnchor()),
        head_height.clone(),
        list.topAnchor().constraintEqualToAnchor_constant(&anchors.bottomAnchor(), 2.0),
        list.leadingAnchor().constraintEqualToAnchor(&sidebar.leadingAnchor()),
        list.trailingAnchor().constraintEqualToAnchor(&sidebar.trailingAnchor()),
        list.bottomAnchor().constraintEqualToAnchor(&foot_line.topAnchor()),
        // From edge to edge of the sidebar: a line that stops short of them reads as a
        // rule under something, and this one ends the list.
        foot_line.leadingAnchor().constraintEqualToAnchor(&sidebar.leadingAnchor()),
        foot_line.trailingAnchor().constraintEqualToAnchor(&sidebar.trailingAnchor()),
        foot_line.heightAnchor().constraintEqualToConstant(1.0),
        below.topAnchor().constraintEqualToAnchor_constant(&foot_line.bottomAnchor(), 10.0),
        below.leadingAnchor().constraintEqualToAnchor_constant(&sidebar.leadingAnchor(), 16.0),
        below.trailingAnchor().constraintEqualToAnchor_constant(&sidebar.trailingAnchor(), -16.0),
        below.bottomAnchor().constraintEqualToAnchor_constant(&sidebar.bottomAnchor(), -14.0),
    ]);

    // The page: white as paper (the text background), under the toolbar too.
    let page = NSStackView::new(mtm);
    page.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    page.setAlignment(NSLayoutAttribute::Leading);
    page.setEdgeInsets(NSEdgeInsets { top: 22.0, left: MARGIN, bottom: MARGIN, right: MARGIN });
    let document: Retained<TopDown> = {
        let this = TopDown::alloc(mtm).set_ivars(());
        // SAFETY: NSView's init on a freshly allocated instance.
        unsafe { msg_send![super(this), init] }
    };
    document.addSubview(&page);
    let scroll = NSScrollView::new(mtm);
    scroll.setDocumentView(Some(&document));
    scroll.setHasVerticalScroller(true);
    scroll.setAutohidesScrollers(true);
    // Its own ground, and none behind it: the system softens what passes under the toolbar by
    // what the scroll view itself draws.
    scroll.setDrawsBackground(true);
    scroll.setBackgroundColor(&NSColor::textBackgroundColor());

    let content = NSView::new(mtm);
    content.addSubview(&scroll);
    for view in [&**scroll as &NSView, &**page as &NSView, &**document as &NSView] {
        view.setTranslatesAutoresizingMaskIntoConstraints(false);
    }
    let clip = scroll.contentView();
    activate(&[
        scroll.leadingAnchor().constraintEqualToAnchor(&content.leadingAnchor()),
        scroll.trailingAnchor().constraintEqualToAnchor(&content.trailingAnchor()),
        // To the top of the window, under the toolbar: the page begins below it, by the inset
        // the scroll view takes from the safe area, and passes under its glass as it scrolls.
        scroll.topAnchor().constraintEqualToAnchor(&content.topAnchor()),
        scroll.bottomAnchor().constraintEqualToAnchor(&content.bottomAnchor()),
        // The page is as wide as what shows of it and as tall as what it holds.
        document.leadingAnchor().constraintEqualToAnchor(&clip.leadingAnchor()),
        document.trailingAnchor().constraintEqualToAnchor(&clip.trailingAnchor()),
        document.topAnchor().constraintEqualToAnchor(&clip.topAnchor()),
        page.leadingAnchor().constraintEqualToAnchor(&document.leadingAnchor()),
        page.trailingAnchor().constraintEqualToAnchor(&document.trailingAnchor()),
        page.topAnchor().constraintEqualToAnchor(&document.topAnchor()),
        page.bottomAnchor().constraintEqualToAnchor(&document.bottomAnchor()),
    ]);

    // AppKit's split view with a sidebar item: the sidebar's material, its full height and
    // the line beside it are the system's, in light and dark and whatever the version.
    let holder = |view: &NSView| {
        let holder = NSViewController::new(mtm);
        holder.setView(view);
        holder
    };
    let split = NSSplitViewController::new(mtm);
    let side = NSSplitViewItem::sidebarWithViewController(&holder(&sidebar));
    side.setMinimumThickness(SIDEBAR_NARROWEST);
    side.setMaximumThickness(SIDEBAR_WIDEST);
    side.setCanCollapse(false);
    split.addSplitViewItem(&side);
    split.addSplitViewItem(&NSSplitViewItem::splitViewItemWithViewController(&holder(&content)));
    window.setContentViewController(Some(&split));

    let toolbar = NSToolbar::initWithIdentifier(NSToolbar::alloc(mtm), &ns("SchoolOfVoiceReport"));
    toolbar.setDelegate(Some(ProtocolObject::from_ref(&*controller)));
    toolbar.setAllowsUserCustomization(false);
    toolbar.setAutosavesConfiguration(false);
    toolbar.setDisplayMode(objc2_app_kit::NSToolbarDisplayMode::IconOnly);
    window.setToolbar(Some(&toolbar));
    window.setToolbarStyle(NSWindowToolbarStyle::Unified);
    TOOLS.with(|tools| tools.borrow_mut().clear());

    // A content view controller sizes the window to what it holds: the size is set after it.
    // No wider than the widest sidebar and the page's column: beyond that there is nothing
    // to show but white. For the same reason it does not take the whole screen.
    let widest = SIDEBAR_WIDEST + COLUMN + 2.0 * MARGIN;
    window.setContentSize(NSSize::new(960.0, 720.0));
    window.setContentMinSize(NSSize::new(680.0, 420.0));
    window.setContentMaxSize(NSSize::new(widest, 10_000.0));
    window.setCollectionBehavior(NSWindowCollectionBehavior::FullScreenNone);
    split.splitView().setPosition_ofDividerAtIndex(SIDEBAR, 0);
    window.center();
    // A picture of made-up speech is of any size: it neither takes the size a person left
    // their window at nor leaves its own.
    if !is_test_run() {
        window.setFrameAutosaveName(&ns("Report"));
        split.splitView().setAutosaveName(Some(&ns("ReportSidebar")));
    }

    let paths = DataPaths::new(data_dir());
    let db = Db::open(&paths.db()).ok();
    let mut settings = db.as_ref().and_then(|db| db.load_settings().ok()).unwrap_or_default();
    // The Summary opens on what has come since the report was last looked at: the day for
    // someone who looks every morning, the week for someone back after some days.
    let today = local_time(now_ms()).date_naive();
    let last_look = settings.last_look.as_deref().and_then(|day| chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").ok());
    let span = trend::span_since(last_look, today);
    let looked = today.format("%Y-%m-%d").to_string();
    settings.speech_span = span;
    settings.last_look = Some(looked.clone());
    // Saved a moment later: the window is opened by the app while the app is in hand, and
    // what is saved goes through the app, which would be passed over while it is.
    DispatchQueue::main().exec_async(move || {
        with_state(|state| {
            (state.save)(Box::new(move |settings| {
                settings.speech_span = span;
                settings.last_look = Some(looked);
            }));
        });
    });
    // The way to practise and the reading last chosen. The text of one's own went with the
    // window it was written in.
    let mut text = Text::default();
    let readings = sov_core::readings::of(settings.language);
    text.reading = match settings.practice_reading.as_deref() {
        Some(sov_core::readings::BOOKMARKED) => readings.len(),
        title => title.and_then(|title| readings.iter().position(|reading| reading.title == title)).unwrap_or(0),
    };
    let way = settings.practice_way;
    let views = Views { window: window.clone(), head, head_height, table, nav, search, page, foot, action, update, foot_line, foot_row };
    let mut state = State {
        paths,
        db,
        settings,
        save,
        dates: Vec::new(),
        standing: None,
        elsewhere: Vec::new(),
        lists: Lists::default(),
        marked: HashSet::new(),
        bookmarked: std::cell::OnceCell::new(),
        query: String::new(),
        trail: Trail::default(),
        opened: None,
        list_at: None,
        speech_anchor: local_time(now_ms()).date_naive(),
        speech_settled: false,
        words_shown: report_model::WORDS_FIRST,
        best: None,
        whole: None,
        report: None,
        rows: Vec::new(),
        selected: 0,
        page: Page::default(),
        work: Work::Idle,
        problem: None,
        player: Player::new(),
        playing: None,
        watching: false,
        practice: Practice::default(),
        engine: SharedEngine::default(),
        spoken: Spoken::new(),
        text,
    };
    choose_text(&mut state, way);
    OPEN.with(|open| *open.borrow_mut() = Some(Open { views, state, controller }));

    load(mtm);
    // A frame kept from before the window had a widest: brought inside it.
    let size = window.contentLayoutRect().size;
    if size.width > widest {
        window.setContentSize(NSSize::new(widest, size.height));
    }
}
