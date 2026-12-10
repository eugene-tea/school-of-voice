//! The report window, in the manner of the Dictionary app: a sidebar of words, the page of
//! the chosen one beside it, and a toolbar with back and forward, the size of the text and
//! a search.
//!
//! The list starts with two anchors, each with a symbol: the summary of the weeks, and the
//! day, whose row also chooses the day. Under the day are its words to work on by level
//! (and the button that lengthens the list) and the sounds that are habits; then the
//! person's own lists, the bookmarks and the words to practise again. Words and sounds are
//! set in the page's serif face, the app's own rows in the system's. A search puts what it
//! found in the list's place. A word's page says what to work on in it and how the sound is made, plays
//! the word as the Mac says it and as the person said it, and takes a practice try. What
//! the pages say is decided in `report_model.rs`; this file lays it out and plays it.
//!
//! The window is AppKit's own split view with a sidebar item, so the sidebar's material,
//! its full height and the line beside it are the system's. The page is set as a dictionary
//! sets an entry: the system's serif face for what is read, the plain face for labels.
//!
//! Standard controls, system fonts and system colours only. Main thread only.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;


use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject, Sel};
use objc2::{AnyThread, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSApplication, NSBackingStoreType, NSBezelStyle, NSBox, NSBoxType, NSButton,
    NSCellImagePosition, NSColor, NSControl, NSControlSize, NSControlTextEditingDelegate, NSFont, NSFontAttributeName,
    NSFontDescriptorSymbolicTraits, NSFontDescriptorSystemDesignSerif, NSFontWeight, NSFontWeightBold,
    NSFontWeightRegular, NSFontWeightSemibold, NSImage, NSImageSymbolConfiguration, NSImageView, NSKernAttributeName,
    NSLayoutAttribute, NSLayoutConstraint, NSLineBreakMode, NSPopUpButton, NSProgressIndicator,
    NSProgressIndicatorStyle, NSScrollView, NSSearchField, NSSearchToolbarItem, NSSegmentSwitchTracking,
    NSSegmentedControl, NSSplitViewController,
    NSSplitViewItem, NSStackView, NSTableCellView, NSTableColumn, NSTableRowView, NSTableView, NSTableViewDataSource,
    NSTableViewDelegate, NSTableViewStyle, NSTextField, NSTintProminence, NSToolbar, NSToolbarDelegate,
    NSToolbarFlexibleSpaceItemIdentifier, NSToolbarItem, NSToolbarSidebarTrackingSeparatorItemIdentifier,
    NSUnderlineStyleAttributeName, NSUserInterfaceLayoutOrientation, NSView, NSViewController, NSWindow,
    NSWindowCollectionBehavior, NSWindowDelegate, NSWindowStyleMask, NSWindowToolbarStyle,
};
use objc2_foundation::{
    MainThreadMarker, NSArray, NSEdgeInsets, NSIndexSet, NSInteger, NSMutableAttributedString, NSNotification, NSNumber,
    NSObject, NSObjectProtocol, NSPoint, NSRange, NSRect, NSSize, NSString,
};
use sov_core::history::{self, Standing};
use sov_core::nightly::Progress;
use sov_core::paths::{local_date, local_time};
use sov_core::report::{self, Report};
use sov_core::tries::{self, BestTry};
use sov_core::engine::ScorerKind;
use sov_core::trend::{self, Span};
use sov_core::{DataPaths, Db, Settings, UnixMillis, audio, now_ms, search};
use sov_platform_macos::data_dir;

use crate::chart::{self, ChartView};
use crate::engines;
use crate::names::app_name;
use crate::practice::{self, Outcome, Recording, SharedEngine};
use crate::report_model::{
    self, Engines, FootAction, Glossary, Lists, Page, Place, Practice, Row, Section, Sentence, Speech, Target, Tile, Trail, Work,
};
use crate::sound::{self, Player};

/// The sidebar's width when the window first opens; a person can drag it between the two
/// others.
const SIDEBAR: f64 = 230.0;
const SIDEBAR_NARROWEST: f64 = 190.0;
const SIDEBAR_WIDEST: f64 = 340.0;
const MARGIN: f64 = 30.0;
/// The page's text is no wider than this: a longer line is hard to read back from. The
/// window is no wider than the widest sidebar and this column, so that it cannot be pulled
/// out into white.
const COLUMN: f64 = 680.0;

/// The toolbar's own items.
const NAV_ITEM: &str = "nav";
const TEXT_ITEM: &str = "text";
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
    /// Smaller and larger text.
    text: Retained<NSSegmentedControl>,
    search: Retained<NSSearchField>,
    page: Retained<NSStackView>,
    foot: Retained<NSTextField>,
    action: Retained<NSButton>,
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
    /// The days of the chooser as they are named, and which is shown.
    day_titles: Vec<String>,
    day_chosen: usize,
    /// What is being searched for; empty when nothing is.
    query: String,
    /// The places visited, for back and forward.
    trail: Trail,
    /// A word opened from the page of bookmarks: the list stays on Bookmarks while the
    /// page is the word's.
    opened: Option<String>,
    /// A day in the stretch the chart of speech shows, and whether the chart has been put
    /// on a day worth opening on since its span was chosen.
    speech_anchor: chrono::NaiveDate,
    speech_settled: bool,
    /// The best try kept of the page's word.
    best: Option<BestTry>,
    rows: Vec<Row>,
    selected: usize,
    page: Page,
    work: Work,
    problem: Option<String>,
    player: Player,
    /// The practice of the page's word: the try on its way and the last one that came.
    practice: Practice<Recording>,
    /// The process of the engine chosen, once a try has started it.
    engine: SharedEngine,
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
    /// Set while the window itself reloads its list and puts the selection back: the table
    /// tells of that as it tells of a click, and it is no choice of the person's.
    static RELOADING: Cell<bool> = const { Cell::new(false) };
    /// How much larger than it comes the page's text is set, while a page is being laid out.
    static SCALE: Cell<f64> = const { Cell::new(1.0) };
    /// How many practice tries were started, in every window there was: a try's number
    /// is its own, so that its result is not taken for another's.
    static TRIES: Cell<u64> = const { Cell::new(0) };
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

/// The tag of the table that holds the anchors; the one that scrolls has none.
const HEAD: NSInteger = 1;

/// Which of the list's rows is `table`'s first: the list is one, shown in two tables.
fn first_row(table: &NSTableView) -> NSInteger {
    if table.tag() == HEAD { 0 } else { with_state(|state| report_model::anchors(&state.rows) as NSInteger).unwrap_or(0) }
}

/// The table that shows `row` of the list, and where in it. `None` for a row the list
/// does not have.
fn shown_in(views: &Views, row: usize) -> Option<(&NSTableView, NSInteger)> {
    let anchors = with_state(|state| report_model::anchors(&state.rows)).unwrap_or(0);
    let (table, at) = if row < anchors { (&views.head, row) } else { (&views.table, row - anchors) };
    let at = NSInteger::try_from(at).ok()?;
    (at < table.numberOfRows()).then_some((&**table, at))
}

/// Puts the selection on `row` of the list, in the table that has it; the other has none.
/// As if the person had chosen it: the tables tell of it.
fn choose(views: &Views, row: usize) {
    if let Some((table, at)) = shown_in(views, row) {
        table.selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(at as usize), false);
    }
}

define_class!(
    // SAFETY: NSTableView allows subclassing; the one override has the signature AppKit
    // declares and hands on to it what it does not take.
    #[unsafe(super = NSTableView)]
    #[thread_kind = MainThreadOnly]
    #[name = "SOVListTable"]
    struct ListTable;

    impl ListTable {
        /// The arrow keys go from one of the list's two tables into the other, as they
        /// would down one list: up from the first row under the anchors, down from the
        /// last anchor.
        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &objc2_app_kit::NSEvent) {
            const DOWN: u16 = 125;
            const UP: u16 = 126;
            let key = event.keyCode();
            let crossing = views().and_then(|(views, _)| {
                let (anchors, rows) = with_state(|state| (report_model::anchors(&state.rows), state.rows.clone()))?;
                let chosen = usize::try_from(self.selectedRow()).ok()?;
                let below = (anchors..rows.len()).find(|row| rows[*row].is_place())?;
                let to = match (self.tag() == HEAD, key) {
                    (true, DOWN) if chosen + 1 == anchors => below,
                    (false, UP) if anchors > 0 && chosen + anchors == below => anchors - 1,
                    _ => return None,
                };
                Some((views, to, anchors))
            });
            match crossing {
                Some((views, to, anchors)) => {
                    // The keyboard goes with the selection (`select`).
                    choose(&views, to);
                    let other = if to < anchors { &views.head } else { &views.table };
                    other.scrollRowToVisible(other.selectedRow());
                }
                // SAFETY: the superclass's own method, with the event it was sent.
                None => unsafe { msg_send![super(self), keyDown: event] },
            }
        }
    }
);

define_class!(
    // SAFETY: NSTableRowView allows subclassing; the one override has the signature AppKit
    // declares.
    #[unsafe(super = NSTableRowView)]
    #[thread_kind = MainThreadOnly]
    #[name = "SOVQuietRow"]
    struct QuietRow;

    impl QuietRow {
        /// The chosen row stays in the grey of a sidebar's selection while the list has the
        /// keyboard too, as the chosen mailbox is in Mail: filled with the accent colour it
        /// is as loud as the page's main button beside it.
        #[unsafe(method(isEmphasized))]
        fn is_emphasized(&self) -> bool {
            false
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

    // SAFETY: the methods implemented have the signatures the protocol declares.
    unsafe impl NSTableViewDelegate for Controller {
        #[unsafe(method_id(tableView:viewForTableColumn:row:))]
        fn view_for_row(&self, table: &NSTableView, _column: Option<&NSTableColumn>, row: NSInteger) -> Option<Retained<NSView>> {
            line(first_row(table) + row).map(|line| row_view(self.mtm(), self, &line))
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
                    state.player.stop();
                }
                changed
            });
            if changed == Some(true) {
                show_page(self.mtm());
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
                state.player.stop();
                (state.settings.clone(), std::mem::take(&mut state.engine))
            });
            let Some((settings, engine)) = closed else { return };
            retire(engine);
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
        /// The day's chooser, in the day's row: its first item is the button's own face.
        #[unsafe(method(dayChanged:))]
        fn day_changed(&self, sender: Option<&AnyObject>) {
            let Some(popup) = sender.and_then(|sender| sender.downcast_ref::<NSPopUpButton>()) else { return };
            let Ok(index) = usize::try_from(popup.indexOfSelectedItem() - 1) else { return };
            let date = with_state(|state| state.dates.get(index).cloned()).flatten();
            if date.is_some() {
                after_the_click(move |mtm| {
                    load(mtm, date);
                    visit();
                });
            }
        }

        /// The button under the day's words: the longer list, or the shorter.
        #[unsafe(method(limitChanged:))]
        fn limit_changed(&self, _sender: Option<&AnyObject>) {
            after_the_click(other_length);
        }

        /// Back (the first segment) and forward.
        #[unsafe(method(navigate:))]
        fn navigate(&self, sender: Option<&AnyObject>) {
            let forward = sender.and_then(|sender| sender.downcast_ref::<NSSegmentedControl>()).is_some_and(|nav| nav.selectedSegment() == 1);
            step(self.mtm(), forward);
        }

        /// Smaller text (the first segment) and larger.
        #[unsafe(method(textSize:))]
        fn text_size(&self, sender: Option<&AnyObject>) {
            let larger = sender.and_then(|sender| sender.downcast_ref::<NSSegmentedControl>()).is_some_and(|text| text.selectedSegment() == 1);
            resize_text(self.mtm(), if larger { 1 } else { -1 });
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
                let on_bookmarks = clicked.is_some() && clicked == Some(state.selected) && state.rows.get(state.selected) == Some(&Row::Bookmarks);
                (on_bookmarks && state.opened.take().is_some()).then(|| state.player.stop())
            })
            .flatten();
            if closed.is_some() {
                show_page(self.mtm());
                visit();
            }
        }

        /// A word of the page of bookmarks: the button's tag is its place among them.
        #[unsafe(method(openWord:))]
        fn open_word(&self, sender: Option<&AnyObject>) {
            let tag = sender.and_then(|sender| sender.downcast_ref::<NSControl>()).map_or(-1, NSControl::tag);
            let opened = with_state(|state| {
                let word = state.page.glossary.as_ref()?.words().nth(usize::try_from(tag).ok()?)?.word.clone();
                state.opened = Some(word);
                state.player.stop();
                Some(())
            })
            .flatten();
            if opened.is_some() {
                show_page(self.mtm());
                visit();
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

        /// How much time the chart of speech holds: the segment chosen.
        #[unsafe(method(spanChanged:))]
        fn span_changed(&self, sender: Option<&AnyObject>) {
            let Some(chosen) = sender.and_then(|sender| sender.downcast_ref::<NSSegmentedControl>()).map(|control| control.selectedSegment()) else { return };
            let Some(span) = usize::try_from(chosen).ok().and_then(|at| Span::ALL.get(at).copied()) else { return };
            with_state(|state| {
                state.settings.speech_span = span;
                state.speech_settled = false;
                (state.save)(Box::new(move |settings| settings.speech_span = span));
            });
            show_page(self.mtm());
        }

        /// The stretch before the one the chart of speech shows (the first segment), or after.
        #[unsafe(method(periodStep:))]
        fn period_step(&self, sender: Option<&AnyObject>) {
            let later = sender.and_then(|sender| sender.downcast_ref::<NSSegmentedControl>()).is_some_and(|step| step.selectedSegment() == 1);
            with_state(|state| {
                let today = local_time(now_ms()).date_naive();
                state.speech_anchor = trend::step(state.settings.speech_span, state.speech_anchor, if later { 1 } else { -1 }, today);
            });
            show_page(self.mtm());
        }

        #[unsafe(method(hearBest:))]
        fn hear_best(&self, _sender: Option<&AnyObject>) {
            with_state(|state| {
                let pcm = tries::read(&state.paths, state.best.as_ref()?).ok()?;
                state.player.play(&pcm);
                Some(())
            });
        }

        #[unsafe(method(hearIt:))]
        fn hear_it(&self, _sender: Option<&AnyObject>) {
            hear_it();
        }

        /// The tag is the sentence to play; -1 is the word alone, from the first sentence.
        #[unsafe(method(hearMine:))]
        fn hear_mine(&self, sender: Option<&AnyObject>) {
            let tag = sender.and_then(|sender| sender.downcast_ref::<NSControl>()).map_or(-1, NSControl::tag);
            with_state(|state| {
                let sentence = state.page.sentences.get(usize::try_from(tag).unwrap_or(0))?;
                let clip = state.db.as_ref()?.clip(sentence.clip_id).ok()??;
                let pcm = audio::opus_ogg::read(&state.paths.resolve(&clip.path)).ok()?;
                let heard = if tag < 0 {
                    sound::word(&pcm, sentence.word_start_ms, sentence.word_end_ms)
                } else {
                    sound::cut(&pcm, sentence.start_ms, sentence.end_ms, 100)
                };
                state.player.play(heard);
                Some(())
            });
        }

        #[unsafe(method(hearTry:))]
        fn hear_try(&self, _sender: Option<&AnyObject>) {
            with_state(|state| {
                if let Some(Outcome::Scored(attempt)) = state.practice.last() {
                    let pcm = attempt.pcm.clone();
                    state.player.play(&pcm);
                }
            });
        }

        #[unsafe(method(practice:))]
        fn practice(&self, _sender: Option<&AnyObject>) {
            practise(self.mtm());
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

impl Controller {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        // SAFETY: NSObject's init on a freshly allocated instance.
        unsafe { msg_send![super(this), init] }
    }
}

/// What the list shows on a row.
struct Line {
    kind: Row,
    title: String,
    /// The row is a word that is bookmarked.
    marked: bool,
    /// For the day's row: the days to choose from as they are named, and the one shown.
    days: Option<(Vec<String>, usize)>,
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

fn line(row: NSInteger) -> Option<Line> {
    with_state(|state| {
        let kind = *state.rows.get(usize::try_from(row).ok()?)?;
        let report = state.report.as_ref();
        let title = report_model::row_title(report, &state.lists, &local_date(now_ms()), state.settings.report_words as usize, kind);
        let marked = report_model::row_word(report, &state.lists, kind).is_some_and(|word| state.marked.contains(&word));
        let days = (kind == Row::Day && state.day_titles.len() > 1).then(|| (state.day_titles.clone(), state.day_chosen));
        Some(Line { kind, title, marked, days })
    })?
}

fn row_is(row: NSInteger, what: fn(Row) -> bool) -> bool {
    with_state(|state| usize::try_from(row).ok().and_then(|row| state.rows.get(row)).is_some_and(|row| what(*row))).unwrap_or(false)
}

fn is_heading(row: NSInteger) -> bool {
    row_is(row, Row::is_heading)
}

fn is_place(row: NSInteger) -> bool {
    row_is(row, Row::is_place)
}

fn ns(text: &str) -> Retained<NSString> {
    NSString::from_str(text)
}

fn activate(constraints: &[Retained<NSLayoutConstraint>]) {
    NSLayoutConstraint::activateConstraints(&NSArray::from_retained_slice(constraints));
}

/// The toolbar from its leading edge: the line that follows the sidebar's edge (what comes
/// after it starts over the page), back and forward before the title, then, at the
/// trailing edge, the size of the text and the search.
fn toolbar_ids() -> Retained<NSArray<NSString>> {
    // SAFETY: constants of AppKit.
    let (separator, space) = unsafe { (NSToolbarSidebarTrackingSeparatorItemIdentifier, NSToolbarFlexibleSpaceItemIdentifier) };
    NSArray::from_retained_slice(&[ns(&separator.to_string()), ns(NAV_ITEM), ns(&space.to_string()), ns(TEXT_ITEM), ns(SEARCH_ITEM)])
}

/// One of the toolbar's own items; the system's (the separator, the space) it makes itself.
fn toolbar_item(id: &str) -> Option<Retained<NSToolbarItem>> {
    TOOLS.with(|tools| tools.borrow().iter().find(|(name, _)| *name == id).map(|(_, item)| item.clone()))
}

/// Two symbols side by side that each do something when pressed: back and forward, smaller
/// and larger. `spoken` is what VoiceOver calls each.
fn pair(mtm: MainThreadMarker, controller: &Controller, symbols: [&str; 2], spoken: [&str; 2], action: Sel) -> Retained<NSSegmentedControl> {
    let pair = NSSegmentedControl::new(mtm);
    pair.setSegmentCount(2);
    pair.setTrackingMode(NSSegmentSwitchTracking::Momentary);
    for (segment, (symbol, spoken)) in symbols.into_iter().zip(spoken).enumerate() {
        let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(&ns(symbol), Some(&ns(spoken)));
        pair.setImage_forSegment(image.as_deref(), segment as NSInteger);
        pair.setToolTip_forSegment(Some(&ns(spoken)), segment as NSInteger);
        pair.setWidth_forSegment(34.0, segment as NSInteger);
    }
    // SAFETY: the controller implements the action and outlives the control.
    unsafe {
        pair.setTarget(target(controller));
        pair.setAction(Some(action));
    }
    pair
}

/// A toolbar item that shows `view`.
fn tool(mtm: MainThreadMarker, id: &str, label: &str, view: &NSView) -> Retained<NSToolbarItem> {
    let item = NSToolbarItem::initWithItemIdentifier(NSToolbarItem::alloc(mtm), &ns(id));
    item.setLabel(&ns(label));
    item.setPaletteLabel(&ns(label));
    item.setView(Some(view));
    item
}

/// One of the list's two tables, in the sidebar's own style; `spoken` is what VoiceOver
/// calls it.
fn list_table(mtm: MainThreadMarker, controller: &Controller, spoken: &str) -> Retained<NSTableView> {
    let this = ListTable::alloc(mtm).set_ivars(());
    // SAFETY: NSTableView's designated initializer, with a frame it resizes itself.
    let table: Retained<ListTable> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
    let table = table.into_super();
    let column = NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), &ns("word"));
    table.addTableColumn(&column);
    table.setHeaderView(None);
    table.setStyle(NSTableViewStyle::SourceList);
    // The height a sidebar's rows have at the system's medium size, as in Mail and the Finder.
    table.setRowHeight(28.0);
    table.setFloatsGroupRows(false);
    // Each of the two is without a selection while the place chosen is in the other.
    table.setAllowsEmptySelection(true);
    table.setAccessibilityLabel(Some(&ns(spoken)));
    // SAFETY: the controller implements the action and outlives the table.
    unsafe {
        table.setTarget(target(controller));
        table.setAction(Some(sel!(rowClicked:)));
    }
    // SAFETY: the controller outlives the table (both live in OPEN).
    unsafe {
        table.setDataSource(Some(ProtocolObject::from_ref(controller)));
        table.setDelegate(Some(ProtocolObject::from_ref(controller)));
    }
    table
}

/// A line of the list, as a sidebar of the Mac's own apps sets one (Mail, the Finder): a
/// small grey heading over each group; an anchor with its symbol before it; and the words,
/// which are the person's own and set in the page's serif face. A bookmarked word has the
/// bookmark at its trailing edge. The day's row has the chooser of the day there, and the
/// row under a day's words is the button that lengthens the list.
fn row_view(mtm: MainThreadMarker, controller: &Controller, shown: &Line) -> Retained<NSView> {
    let cell = NSTableCellView::new(mtm);
    let symbol = |name: &str, spoken: Option<&str>| {
        let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(&ns(name), spoken.map(ns).as_deref())?;
        let view = NSImageView::imageViewWithImage(&image, mtm);
        view.setTranslatesAutoresizingMaskIntoConstraints(false);
        cell.addSubview(&view);
        Some(view)
    };
    if shown.kind == Row::More {
        let more = button(mtm, controller, &shown.title, None, sel!(limitChanged:), &shown.title);
        more.setBordered(false);
        more.setFont(Some(&NSFont::systemFontOfSize(12.0)));
        more.setContentTintColor(Some(&NSColor::controlAccentColor()));
        more.setTranslatesAutoresizingMaskIntoConstraints(false);
        cell.addSubview(&more);
        activate(&[
            more.leadingAnchor().constraintEqualToAnchor_constant(&cell.leadingAnchor(), 2.0),
            more.centerYAnchor().constraintEqualToAnchor(&cell.centerYAnchor()),
        ]);
        return Retained::into_super(cell);
    }

    let label = NSTextField::labelWithString(&ns(&shown.title), mtm);
    if shown.kind.is_heading() {
        // SAFETY: a constant of AppKit.
        // The grey is AppKit's: it colours the words of a group row itself, as in the
        // Finder's sidebar, and darkens them with Increase Contrast.
        label.setFont(Some(&NSFont::systemFontOfSize_weight(11.0, unsafe { NSFontWeightSemibold })));
    } else if shown.kind.is_content() {
        // SAFETY: a constant of AppKit.
        label.setFont(Some(&serif(14.0, unsafe { NSFontWeightRegular }, false)));
    } else {
        label.setFont(Some(&NSFont::systemFontOfSize(13.0)));
    }
    label.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    label.setTranslatesAutoresizingMaskIntoConstraints(false);
    cell.addSubview(&label);
    // SAFETY: the label is a subview of the cell, which keeps it.
    unsafe { cell.setTextField(Some(&label)) };

    // The leading edge: the anchor's symbol, then the words; a word alone starts where an
    // anchor's words do not, as in a sidebar whose folders have symbols and whose tags have none.
    // The symbols stand in a column, each in its middle, and the column is placed so that
    // the widest of them begins on the line the words under them begin on.
    let leading = match shown.kind.symbol().and_then(|name| symbol(name, None)) {
        Some(image) => {
            // Decoration beside the name: VoiceOver reads the name.
            hide_from_voiceover(&image);
            image.setContentTintColor(Some(&NSColor::controlAccentColor()));
            // SAFETY: the image view is a subview of the cell, which keeps it.
            unsafe { cell.setImageView(Some(&image)) };
            activate(&[
                image.leadingAnchor().constraintEqualToAnchor_constant(&cell.leadingAnchor(), -0.5),
                image.centerYAnchor().constraintEqualToAnchor(&cell.centerYAnchor()),
                image.widthAnchor().constraintEqualToConstant(20.0),
            ]);
            label.leadingAnchor().constraintEqualToAnchor_constant(&image.trailingAnchor(), 8.5)
        }
        None => label.leadingAnchor().constraintEqualToAnchor_constant(&cell.leadingAnchor(), 2.0),
    };

    // The trailing edge: the day's chooser, or a word's bookmark, or nothing.
    let trailing: Option<Retained<NSView>> = if let Some((days, chosen)) = &shown.days {
        // A pull-down whose face is the two chevrons: the row says which day, this chooses another.
        let chooser = NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), NSRect::ZERO, true);
        chooser.setBordered(false);
        chooser.setControlSize(NSControlSize::Small);
        chooser.addItemWithTitle(&ns(""));
        if let (Some(face), Some(image)) =
            (chooser.itemAtIndex(0), NSImage::imageWithSystemSymbolName_accessibilityDescription(&ns("chevron.up.chevron.down"), None))
        {
            face.setImage(Some(&image));
        }
        if let Some(cell) = chooser.cell().and_then(|cell| cell.downcast::<objc2_app_kit::NSPopUpButtonCell>().ok()) {
            cell.setArrowPosition(objc2_app_kit::NSPopUpArrowPosition::NoArrow);
        }
        if let Some(menu) = chooser.menu() {
            for (index, day) in days.iter().enumerate() {
                let item = objc2_app_kit::NSMenuItem::new(mtm);
                item.setTitle(&ns(day));
                item.setState(if index == *chosen { objc2_app_kit::NSControlStateValueOn } else { objc2_app_kit::NSControlStateValueOff });
                menu.addItem(&item);
            }
        }
        // SAFETY: the controller implements the action and outlives the control.
        unsafe {
            chooser.setTarget(target(controller));
            chooser.setAction(Some(sel!(dayChanged:)));
        }
        chooser.setAccessibilityLabel(Some(&ns("Choose the day")));
        chooser.setToolTip(Some(&ns("Choose the day")));
        chooser.setTranslatesAutoresizingMaskIntoConstraints(false);
        cell.addSubview(&chooser);
        activate(&[chooser.widthAnchor().constraintEqualToConstant(24.0)]);
        Some(Retained::into_super(Retained::into_super(Retained::into_super(chooser))))
    } else if shown.marked {
        symbol("bookmark.fill", Some("bookmarked")).map(|mark| {
            mark.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
            mark.setSymbolConfiguration(Some(&NSImageSymbolConfiguration::configurationWithScale(objc2_app_kit::NSImageSymbolScale::Small)));
            Retained::into_super(Retained::into_super(mark))
        })
    } else {
        None
    };
    let mut constraints = vec![leading, label.centerYAnchor().constraintEqualToAnchor(&cell.centerYAnchor())];
    match &trailing {
        Some(view) => constraints.extend([
            label.trailingAnchor().constraintLessThanOrEqualToAnchor_constant(&view.leadingAnchor(), -4.0),
            view.trailingAnchor().constraintEqualToAnchor_constant(&cell.trailingAnchor(), -2.0),
            view.centerYAnchor().constraintEqualToAnchor(&cell.centerYAnchor()),
        ]),
        None => constraints.push(label.trailingAnchor().constraintLessThanOrEqualToAnchor_constant(&cell.trailingAnchor(), -2.0)),
    }
    activate(&constraints);
    Retained::into_super(cell)
}

/// Gives one of a page's buttons an edge and a shadow, and the page's main one the accent
/// colour: among lines of text a plain button's flat grey capsule reads, from a little
/// away, as one more label.
fn raised(button: &NSButton, main: bool) {
    // Glass and a tint's prominence came with macOS 26. Before it a push button has an edge
    // of its own, and the main one takes the accent as its bezel's colour.
    if button.respondsToSelector(sel!(setTintProminence:)) {
        button.setBezelStyle(NSBezelStyle::Glass);
        if main {
            button.setTintProminence(NSTintProminence::Primary);
        }
    } else if main {
        button.setBezelColor(Some(&NSColor::controlAccentColor()));
    }
}

fn target(controller: &Controller) -> Option<&AnyObject> {
    Some(controller)
}

fn button(
    mtm: MainThreadMarker,
    controller: &Controller,
    title: &str,
    symbol: Option<&str>,
    action: Sel,
    spoken: &str,
) -> Retained<NSButton> {
    // SAFETY: the controller implements `action` and outlives the button (both live in OPEN).
    let button = unsafe { NSButton::buttonWithTitle_target_action(&ns(title), target(controller), Some(action), mtm) };
    if let Some(image) = symbol.and_then(|name| NSImage::imageWithSystemSymbolName_accessibilityDescription(&ns(name), None)) {
        button.setImage(Some(&image));
        button.setImagePosition(if title.is_empty() {
            NSCellImagePosition::ImageOnly
        } else {
            NSCellImagePosition::ImageLeading
        });
    }
    // A button with words on it is called by them, by VoiceOver and by Voice Control alike
    // ("Click Practice"); what it does is the sentence that follows. One with a symbol alone
    // is called by what it does, and says so under the pointer.
    // Left alone, a button with a symbol is called by the symbol's own description
    // ("volume high").
    if title.is_empty() {
        button.setAccessibilityLabel(Some(&ns(spoken)));
        button.setToolTip(Some(&ns(spoken)));
    } else {
        button.setAccessibilityLabel(Some(&ns(title)));
        if spoken != title {
            button.setAccessibilityHelp(Some(&ns(spoken)));
        }
    }
    button
}

/// The system's serif face, the one a dictionary's entries are set in.
fn serif(size: f64, weight: NSFontWeight, italic: bool) -> Retained<NSFont> {
    let plain = NSFont::systemFontOfSize_weight(size, weight);
    // SAFETY: a constant of AppKit.
    let mut descriptor = plain.fontDescriptor().fontDescriptorWithDesign(unsafe { NSFontDescriptorSystemDesignSerif });
    if italic {
        // The traits asked for replace the ones it has, its weight among them.
        // SAFETY: a constant of AppKit.
        let heavy = weight >= unsafe { NSFontWeightSemibold };
        let traits = if heavy {
            NSFontDescriptorSymbolicTraits::TraitItalic | NSFontDescriptorSymbolicTraits::TraitBold
        } else {
            NSFontDescriptorSymbolicTraits::TraitItalic
        };
        descriptor = descriptor.map(|upright| upright.fontDescriptorWithSymbolicTraits(traits));
    }
    descriptor.and_then(|descriptor| NSFont::fontWithDescriptor_size(&descriptor, size)).unwrap_or(plain)
}

/// The label over a part of the page: small, grey and spaced out, as over a dictionary's
/// "phrases" and "origin".
fn heading(mtm: MainThreadMarker, text: &str) -> Retained<NSTextField> {
    let string = NSMutableAttributedString::initWithString(NSMutableAttributedString::alloc(), &ns(&text.to_uppercase()));
    let whole = NSRange::new(0, string.length());
    // SAFETY: the attribute names are AppKit's and each value is of the class its name takes.
    unsafe {
        string.addAttribute_value_range(NSFontAttributeName, &NSFont::systemFontOfSize_weight(11.0, NSFontWeightSemibold), whole);
        string.addAttribute_value_range(NSKernAttributeName, &NSNumber::new_f64(0.6), whole);
    }
    let label = NSTextField::labelWithAttributedString(&string, mtm);
    label.setTextColor(Some(&NSColor::secondaryLabelColor()));
    label
}

/// A hairline, under a heading.
fn rule(mtm: MainThreadMarker) -> Retained<NSBox> {
    let line = NSBox::new(mtm);
    line.setBoxType(NSBoxType::Separator);
    line
}

/// A label of the plain face: what the page says about the entry, not the entry.
fn text(mtm: MainThreadMarker, text: &str, size: f64, secondary: bool) -> Retained<NSTextField> {
    let label = NSTextField::wrappingLabelWithString(&ns(text), mtm);
    label.setFont(Some(&NSFont::systemFontOfSize(size * SCALE.get())));
    label.setSelectable(true);
    if secondary {
        label.setTextColor(Some(&NSColor::secondaryLabelColor()));
    }
    label
}

/// Text to be read, in the serif face.
fn prose(mtm: MainThreadMarker, text: &str, size: f64, italic: bool) -> Retained<NSTextField> {
    let label = NSTextField::wrappingLabelWithString(&ns(text), mtm);
    // SAFETY: a constant of AppKit.
    label.setFont(Some(&serif(size * SCALE.get(), unsafe { NSFontWeightRegular }, italic)));
    label.setSelectable(true);
    label
}

/// A person's own sentence, set as a dictionary sets its examples, with the page's word
/// heavier where it was said, as a dictionary sets the headword in an example: marked by
/// its weight, not by colour. The underline is kept for the sound that came out weak.
fn sentence_line(mtm: MainThreadMarker, text: &str, mark: Option<(usize, usize)>, size: f64) -> Retained<NSTextField> {
    let label = prose(mtm, text, size, true);
    let Some((start, length)) = mark else { return label };
    let size = size * SCALE.get();
    let string = NSMutableAttributedString::initWithString(NSMutableAttributedString::alloc(), &ns(text));
    let whole = NSRange::new(0, string.length());
    if start + length > whole.length {
        return label;
    }
    // SAFETY: the attribute names are AppKit's, each value is of the class its name takes,
    // and the ranges are inside the string.
    unsafe {
        string.addAttribute_value_range(NSFontAttributeName, &serif(size, NSFontWeightRegular, true), whole);
        string.addAttribute_value_range(NSFontAttributeName, &serif(size, NSFontWeightBold, true), NSRange::new(start, length));
    }
    label.setAttributedStringValue(&string);
    label
}

fn row_of(mtm: MainThreadMarker, views: &[&NSView], spacing: f64, alignment: NSLayoutAttribute) -> Retained<NSStackView> {
    let row = NSStackView::new(mtm);
    row.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    row.setAlignment(alignment);
    row.setSpacing(spacing);
    for view in views {
        row.addArrangedSubview(view);
    }
    row
}

/// The headword, heavy and in the serif face, as a dictionary sets it.
fn headword(mtm: MainThreadMarker, title: &str) -> Retained<NSTextField> {
    let label = NSTextField::wrappingLabelWithString(&ns(title), mtm);
    // SAFETY: a constant of AppKit.
    label.setFont(Some(&serif(30.0 * SCALE.get(), unsafe { NSFontWeightBold }, false)));
    label.setSelectable(true);
    label
}

/// The word's sounds, grey and in the serif face like the pronunciation beside a headword,
/// with the one to work on heavier and underlined (not by colour alone).
fn sounds_line(mtm: MainThreadMarker, text: &str, marks: &[(usize, usize)], size: f64) -> Retained<NSTextField> {
    let size = size * SCALE.get();
    let string = NSMutableAttributedString::initWithString(NSMutableAttributedString::alloc(), &ns(text));
    let whole = NSRange::new(0, string.length());
    // SAFETY: the attribute names are AppKit's, each value is of the class its name takes,
    // and the ranges are inside the string.
    unsafe {
        string.addAttribute_value_range(NSFontAttributeName, &serif(size, NSFontWeightRegular, false), whole);
        for (start, length) in marks.iter().copied().filter(|(start, length)| start + length <= whole.length) {
            let range = NSRange::new(start, length);
            string.addAttribute_value_range(NSFontAttributeName, &serif(size, NSFontWeightBold, false), range);
            string.addAttribute_value_range(NSUnderlineStyleAttributeName, &NSNumber::new_isize(1), range);
        }
    }
    let label = NSTextField::labelWithAttributedString(&string, mtm);
    label.setTextColor(Some(&NSColor::secondaryLabelColor()));
    label.setSelectable(true);
    label
}

/// A round play button without a frame, in the accent colour: the one beside a sentence.
fn play_button(mtm: MainThreadMarker, controller: &Controller, action: Sel, spoken: &str) -> Retained<NSButton> {
    let play = button(mtm, controller, "", Some("play.circle.fill"), action, spoken);
    play.setBordered(false);
    // SAFETY: a constant of AppKit.
    let larger = NSImageSymbolConfiguration::configurationWithPointSize_weight(22.0, unsafe { NSFontWeightRegular });
    play.setSymbolConfiguration(Some(&larger));
    play.setContentTintColor(Some(&NSColor::controlAccentColor()));
    play
}

/// The numbers of the progress page, side by side: each large, with what it counts under
/// it. A number that is a part of a goal has the system's round gauge beside it.
fn tiles(mtm: MainThreadMarker, tiles: &[Tile]) -> Retained<NSStackView> {
    let row = NSStackView::new(mtm);
    row.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    row.setAlignment(NSLayoutAttribute::Top);
    row.setDistribution(objc2_app_kit::NSStackViewDistribution::FillEqually);
    row.setSpacing(12.0);
    for tile in tiles {
        let column = NSStackView::new(mtm);
        column.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        column.setAlignment(NSLayoutAttribute::Leading);
        column.setSpacing(2.0);
        let value = NSTextField::labelWithString(&ns(&tile.value), mtm);
        // SAFETY: a constant of AppKit.
        value.setFont(Some(&NSFont::monospacedDigitSystemFontOfSize_weight(24.0, unsafe { NSFontWeightSemibold })));
        value.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
        match tile.part {
            Some(part) => {
                let gauge = NSProgressIndicator::new(mtm);
                gauge.setStyle(NSProgressIndicatorStyle::Spinning);
                gauge.setControlSize(NSControlSize::Small);
                gauge.setIndeterminate(false);
                gauge.setMinValue(0.0);
                gauge.setMaxValue(1.0);
                gauge.setDoubleValue(part);
                // The number beside it says the same; twice is once too often for VoiceOver.
                gauge.setAccessibilityElement(false);
                column.addArrangedSubview(&row_of(mtm, &[&**value as &NSView, &**gauge as &NSView], 8.0, NSLayoutAttribute::CenterY));
            }
            None => column.addArrangedSubview(&value),
        }
        let label = heading(mtm, &tile.label);
        label.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
        column.addArrangedSubview(&label);
        let detail = NSTextField::wrappingLabelWithString(&ns(&tile.detail), mtm);
        detail.setFont(Some(&NSFont::systemFontOfSize(11.0)));
        detail.setTextColor(Some(&NSColor::secondaryLabelColor()));
        column.addArrangedSubview(&detail);
        // One thing to VoiceOver, read as a line of text: "3 days in a row. Longest: 5 days."
        for part in column.arrangedSubviews().iter() {
            hide_from_voiceover(&part);
        }
        column.setAccessibilityElement(true);
        // SAFETY: a constant of AppKit.
        column.setAccessibilityRole(Some(unsafe { objc2_app_kit::NSAccessibilityStaticTextRole }));
        column.setAccessibilityLabel(Some(&ns(&format!("{} {}. {}.", tile.value, tile.label, tile.detail))));
        row.addArrangedSubview(&column);
    }
    row
}

/// The day weeks begin on, as the person's Mac has it.
fn week_start() -> chrono::Weekday {
    use chrono::Weekday::*;
    // 1 is Sunday.
    match objc2_foundation::NSCalendar::currentCalendar().firstWeekday() {
        2 => Mon,
        3 => Tue,
        4 => Wed,
        5 => Thu,
        6 => Fri,
        7 => Sat,
        _ => Sun,
    }
}

/// An hour of the clock as the person's Mac writes the time of day, without its minutes:
/// "9 AM", or "09".
fn hour_name(hour: u32) -> String {
    use chrono::TimeZone;
    let at = local_time(now_ms()).date_naive().and_hms_opt(hour, 0, 0).and_then(|at| chrono::Local.from_local_datetime(&at).earliest());
    at.map_or_else(|| hour.to_string(), |at| crate::app::clock(at.timestamp_millis()).replace(":00", ""))
}

/// A day by the hour opens on the newest day that has a rating: today's speech is rated
/// tonight, so today would open empty every time. Once, until the span is chosen again:
/// after that the stretch is the person's to move.
fn settle_speech(state: &mut State) {
    if std::mem::replace(&mut state.speech_settled, true) || state.settings.speech_span != Span::Day {
        return;
    }
    if let Some(day) = state.standing.as_ref().and_then(|standing| report_model::rated_day(standing, state.speech_anchor)) {
        state.speech_anchor = day;
    }
}

/// Reads where the person stands: by the engine to show, and by the others that have a
/// history too.
fn read_standing(state: &mut State) {
    let today = local_date(now_ms());
    state.standing = state.db.as_ref().and_then(|db| history::load(db, &state.settings, &today).ok());
    let shown = state.standing.as_ref().map(|standing| report_model::engine_of(standing, state.settings.scorer));
    state.elsewhere = match &state.db {
        Some(db) => ScorerKind::ALL
            .into_iter()
            .filter(|kind| Some(*kind) != shown)
            .filter_map(|kind| history::load_by(db, &state.settings, &today, kind).ok())
            .filter(|standing| !standing.days.is_empty())
            .collect(),
        None => Vec::new(),
    };
}

/// The settings to read kept scores by: the chosen ones, with the engine whose scores the
/// day shown is made of.
fn reading(state: &State) -> Settings {
    let scorer = state.report.as_ref().map_or(state.settings.scorer, |report| report.engine);
    Settings { scorer, ..state.settings.clone() }
}

/// The chart of speech for the stretch the window is on.
fn speech_of(state: &State, standing: &Standing) -> Option<Speech> {
    let today = chrono::NaiveDate::parse_from_str(&standing.today, "%Y-%m-%d").ok()?;
    let span = state.settings.speech_span;
    let anchor = state.speech_anchor.min(today);
    let hours = match (span, &state.db) {
        (Span::Day, Some(db)) => history::hours(db, &standing.engine, &anchor.format("%Y-%m-%d").to_string()).unwrap_or_default(),
        _ => Vec::new(),
    };
    let trend = trend::trend(span, anchor, today, &standing.days, &hours, week_start());
    let rated_ever = standing.days.iter().any(|day| day.score_words > 0);
    Some(report_model::speech(&trend, report_model::engine_of(standing, state.settings.scorer), &hour_name, state.settings.retention_days, rated_ever))
}

/// A row of words side by side, each a choice of one: the spans of the chart, the orders
/// of the bookmarks. `spoken` is what VoiceOver calls the whole.
fn choice(mtm: MainThreadMarker, controller: &Controller, names: &[&str], chosen: usize, action: Sel, spoken: &str) -> Retained<NSSegmentedControl> {
    let choice = NSSegmentedControl::new(mtm);
    choice.setSegmentCount(names.len() as NSInteger);
    choice.setTrackingMode(NSSegmentSwitchTracking::SelectOne);
    for (segment, name) in names.iter().enumerate() {
        choice.setLabel_forSegment(&ns(name), segment as NSInteger);
    }
    choice.setSelectedSegment(chosen as NSInteger);
    // SAFETY: the controller implements the action and outlives the control.
    unsafe {
        choice.setTarget(target(controller));
        choice.setAction(Some(action));
    }
    choice.setAccessibilityLabel(Some(&ns(spoken)));
    choice
}

/// Over the chart of speech: how much time it holds, and the stretch shown with the way to
/// the one before and the one after.
fn speech_controls(mtm: MainThreadMarker, controller: &Controller, speech: &Speech) -> Retained<NSStackView> {
    let names: Vec<&str> = Span::ALL.iter().map(|span| report_model::span_name(*span)).collect();
    let chosen = Span::ALL.iter().position(|span| *span == speech.span).unwrap_or(0);
    let spans = choice(mtm, controller, &names, chosen, sel!(spanChanged:), "How much time the chart holds");
    let whole = report_model::span_name(speech.span).to_lowercase();
    let steps = pair(
        mtm,
        controller,
        ["chevron.left", "chevron.right"],
        [&format!("The {whole} before"), &format!("The {whole} after")],
        sel!(periodStep:),
    );
    steps.setEnabled_forSegment(speech.earlier, 0);
    steps.setEnabled_forSegment(speech.later, 1);
    let period = NSTextField::labelWithString(&ns(&speech.period), mtm);
    // SAFETY: a constant of AppKit.
    period.setFont(Some(&NSFont::systemFontOfSize_weight(13.0, unsafe { NSFontWeightSemibold })));
    period.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    row_of(mtm, &[&**spans as &NSView, &**steps as &NSView, &**period as &NSView], 12.0, NSLayoutAttribute::CenterY)
}

/// The rating of the stretch shown, set large, with a dot of its colour and what it is of.
fn speech_value(mtm: MainThreadMarker, speech: &Speech) -> Retained<NSStackView> {
    let value = NSTextField::labelWithString(&ns(&speech.value), mtm);
    // SAFETY: a constant of AppKit.
    value.setFont(Some(&NSFont::monospacedDigitSystemFontOfSize_weight(34.0, unsafe { NSFontWeightSemibold })));
    let detail = NSTextField::labelWithString(&ns(&speech.detail), mtm);
    detail.setFont(Some(&NSFont::systemFontOfSize(12.0)));
    detail.setTextColor(Some(&NSColor::secondaryLabelColor()));
    detail.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    let mut views: Vec<Retained<NSView>> = vec![Retained::into_super(Retained::into_super(value))];
    if let Some(grade) = speech.grade {
        let dot = NSTextField::labelWithString(&ns("●"), mtm);
        dot.setFont(Some(&NSFont::systemFontOfSize(13.0)));
        dot.setTextColor(Some(&chart::graded(grade)));
        // The number beside it says what the colour repeats.
        hide_from_voiceover(&dot);
        views.push(Retained::into_super(Retained::into_super(dot)));
    }
    views.push(Retained::into_super(Retained::into_super(detail)));
    let parts: Vec<&NSView> = views.iter().map(|view| &**view).collect();
    let row = row_of(mtm, &parts, 8.0, NSLayoutAttribute::FirstBaseline);
    // One thing to VoiceOver: "84, average of the week".
    for part in row.arrangedSubviews().iter() {
        hide_from_voiceover(&part);
    }
    row.setAccessibilityElement(true);
    // SAFETY: a constant of AppKit.
    row.setAccessibilityRole(Some(unsafe { objc2_app_kit::NSAccessibilityStaticTextRole }));
    row.setAccessibilityLabel(Some(&ns(&format!("{}, {}", speech.value, speech.detail.replace(" · ", ", ")))));
    row
}

/// How many words the page of bookmarks sets side by side: fewer as the text grows.
fn glossary_columns() -> usize {
    if SCALE.get() > 1.25 { 2 } else { 3 }
}

/// The order of the bookmarked words, over them.
fn order_control(mtm: MainThreadMarker, controller: &Controller, glossary: &Glossary) -> Retained<NSSegmentedControl> {
    let names: Vec<&str> = history::WordOrder::ALL.iter().map(|order| report_model::order_name(*order)).collect();
    let chosen = history::WordOrder::ALL.iter().position(|order| *order == glossary.order).unwrap_or(0);
    choice(mtm, controller, &names, chosen, sel!(orderChanged:), "The order of the words")
}

/// One line of the page of bookmarks: words side by side in columns of one width, each a
/// button that opens the word's page, with the rating of its practice after it. `first` is
/// the place of the line's first word among all of them.
fn glossary_line(mtm: MainThreadMarker, controller: &Controller, words: &[report_model::GlossaryWord], first: usize) -> Retained<NSStackView> {
    let line = NSStackView::new(mtm);
    line.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    line.setAlignment(NSLayoutAttribute::FirstBaseline);
    line.setDistribution(objc2_app_kit::NSStackViewDistribution::FillEqually);
    line.setSpacing(16.0);
    for column in 0..glossary_columns() {
        let Some(word) = words.get(column) else {
            // An empty place keeps the columns of a short line where the others have them.
            line.addArrangedSubview(&NSView::new(mtm));
            continue;
        };
        let open = button(mtm, controller, &word.word, None, sel!(openWord:), &word.word);
        open.setBordered(false);
        // In the colour of text: a button without a frame would set its words in grey.
        let title = NSMutableAttributedString::initWithString(NSMutableAttributedString::alloc(), &ns(&word.word));
        let whole = NSRange::new(0, title.length());
        // SAFETY: the attribute names are AppKit's and each value is of the class its name takes.
        unsafe {
            title.addAttribute_value_range(NSFontAttributeName, &serif(16.0 * SCALE.get(), NSFontWeightRegular, false), whole);
            title.addAttribute_value_range(objc2_app_kit::NSForegroundColorAttributeName, &NSColor::labelColor(), whole);
        }
        open.setAttributedTitle(&title);
        open.setTag((first + column) as NSInteger);
        open.setAccessibilityLabel(Some(&ns(&word.spoken)));
        open.setAccessibilityHelp(Some(&ns("Opens the word's page")));
        let mut parts: Vec<Retained<NSView>> = vec![Retained::into_super(Retained::into_super(open))];
        if let (Some(score), Some(grade)) = (&word.score, word.grade) {
            let dot = NSTextField::labelWithString(&ns("●"), mtm);
            dot.setFont(Some(&NSFont::systemFontOfSize(8.0)));
            dot.setTextColor(Some(&chart::graded(grade)));
            let number = NSTextField::labelWithString(&ns(score), mtm);
            number.setFont(Some(&NSFont::monospacedDigitSystemFontOfSize_weight(11.0 * SCALE.get(), 0.0)));
            number.setTextColor(Some(&NSColor::secondaryLabelColor()));
            // The button says the rating with the word.
            hide_from_voiceover(&dot);
            hide_from_voiceover(&number);
            parts.push(Retained::into_super(Retained::into_super(dot)));
            parts.push(Retained::into_super(Retained::into_super(number)));
        }
        let views: Vec<&NSView> = parts.iter().map(|view| &**view).collect();
        let cell = row_of(mtm, &views, 4.0, NSLayoutAttribute::FirstBaseline);
        // The word and its number stay together at the cell's leading edge.
        cell.setDistribution(objc2_app_kit::NSStackViewDistribution::GravityAreas);
        let filler = NSView::new(mtm);
        filler.setContentHuggingPriority_forOrientation(1.0, objc2_app_kit::NSLayoutConstraintOrientation::Horizontal);
        cell.addArrangedSubview(&filler);
        line.addArrangedSubview(&cell);
    }
    line
}

/// Takes `view` and everything in it out of what VoiceOver stops on: for the parts of
/// something that is read as one.
fn hide_from_voiceover(view: &NSView) {
    view.setAccessibilityElement(false);
    if let Some(cell) = view.downcast_ref::<NSControl>().and_then(NSControl::cell) {
        cell.setAccessibilityElement(false);
    }
    for inner in view.subviews().iter() {
        hide_from_voiceover(&inner);
    }
}

/// Views one under another from their leading edge, each with the space after it.
fn column_of(mtm: MainThreadMarker, views: &[(&NSView, f64)]) -> Retained<NSStackView> {
    let column = NSStackView::new(mtm);
    column.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    column.setAlignment(NSLayoutAttribute::Leading);
    column.setSpacing(0.0);
    for (view, space_after) in views {
        column.addArrangedSubview(view);
        column.setCustomSpacing_afterView(*space_after, view);
    }
    column
}

/// What a practice try came to, as it stands under the buttons: the verdict; for a try
/// that was scored, the word's sounds as under the headword, marked as this try came out
/// (the verdict names them in words, for a reader who cannot see the marks); and, on a
/// `page`, what to do about them on the next try, set as the page's own advice is, a size
/// down.
fn try_views(mtm: MainThreadMarker, outcome: &Outcome, page: Option<&Page>) -> Retained<NSStackView> {
    let mut views: Vec<(Retained<NSTextField>, f64)> = vec![(prose(mtm, &report_model::outcome_text(outcome), 15.0, false), 6.0)];
    if let Outcome::Scored(attempt) = outcome {
        let (sounds, marks) = report_model::attempt_sounds(attempt);
        views.push((sounds_line(mtm, &sounds, &marks, 16.0), 12.0));
        for (name, how) in page.map(|page| report_model::attempt_advice(attempt, page)).unwrap_or_default() {
            let lead = prose(mtm, &name, 15.0, false);
            // SAFETY: a constant of AppKit.
            lead.setFont(Some(&serif(15.0 * SCALE.get(), unsafe { NSFontWeightSemibold }, false)));
            views.push((lead, 2.0));
            views.push((prose(mtm, &how, 15.0, false), 10.0));
        }
    }
    let views: Vec<(&NSView, f64)> = views.iter().map(|(view, space)| (&***view as &NSView, *space)).collect();
    column_of(mtm, &views)
}

/// Has VoiceOver say `text` now: for what appears on the page by itself, some seconds
/// after a button was pressed. Nothing is said to anyone who has no VoiceOver on.
fn announce(window: &NSWindow, text: &str) {
    // SAFETY: constants of AppKit; the keys are the announcement's own, with a string and
    // a priority number as their values, and the element is a window.
    unsafe {
        let keys: [&NSString; 2] = [objc2_app_kit::NSAccessibilityAnnouncementKey, objc2_app_kit::NSAccessibilityPriorityKey];
        let priority = NSNumber::new_isize(objc2_app_kit::NSAccessibilityPriorityLevel::High.0);
        let values: [&AnyObject; 2] = [&ns(text), &priority];
        let info = objc2_foundation::NSDictionary::from_slices(&keys, &values);
        objc2_app_kit::NSAccessibilityPostNotificationWithUserInfo(
            window,
            objc2_app_kit::NSAccessibilityAnnouncementRequestedNotification,
            Some(&info),
        );
    }
}

/// A day and a time of day, for a sentence among those of many days.
fn day_clock(at: UnixMillis) -> String {
    format!("{}, {}", local_time(at).format("%-d %b"), crate::app::clock(at))
}

/// The page of `word`, wherever it was chosen: as the day's list has it; else every time it
/// is still kept; else what the history has of it; else its name and the buttons.
fn page_of_word(state: &State, word: &str) -> Page {
    let chosen = state.settings.scorer;
    let db = state.db.as_ref();
    let transcript = |clip| db.and_then(|db| db.transcript(clip).ok().flatten());
    // The word's history by the engine shown, else by another that has one of it.
    let history = state
        .standing
        .iter()
        .chain(&state.elsewhere)
        .find_map(|standing| Some((standing.word(word)?, report_model::engine_of(standing, chosen))));
    let of_the_day = state.report.as_ref().and_then(|report| report.focus.iter().find(|focus| focus.word == word));
    let said = match of_the_day {
        Some(focus) => Some(report_model::word_page(focus, transcript, app_name, crate::app::clock)),
        None => db
            .and_then(|db| report::find_word(db, word, &reading(state)).ok().flatten())
            .map(|found| report_model::found_word_page(&found, transcript, app_name, day_clock)),
    };
    report_model::word_with_history(word, said, history, Engines { chosen, day: reading(state).scorer })
}

/// Fills the page on the right from the state.
fn show_page(mtm: MainThreadMarker) {
    let Some((views, controller)) = views() else { return };
    let Some(shown) = with_state(page_shown) else { return };
    lay_out(mtm, &views.page, &controller, &shown);
}

/// The page of the place chosen, read from what is kept.
fn page_now(state: &State) -> Page {
    let scorer = state.settings.scorer;
    let row = state.rows.get(state.selected).copied();
    let word = row
        .and_then(|row| report_model::row_word(state.report.as_ref(), &state.lists, row))
        .or_else(|| state.opened.clone().filter(|_| row == Some(Row::Bookmarks)));
    match (&state.report, row, word) {
        (_, Some(Row::Summary), _) => match &state.standing {
            Some(standing) => {
                let kept = report_model::engine_of(standing, scorer);
                let mut page = report_model::summary_page(standing, kept, scorer, state.settings.keep_history);
                page.speech = speech_of(state, standing);
                page
            }
            None => Page::default(),
        },
        (_, Some(_), Some(word)) => page_of_word(state, &word),
        (_, Some(Row::Bookmarks), None) => {
            let order = state.settings.bookmarks_order;
            let marked = state.standing.as_ref().map(|standing| history::marked(standing, order)).unwrap_or_default();
            let kept = state.standing.as_ref().map_or(scorer, |standing| report_model::engine_of(standing, scorer));
            report_model::bookmarks_page(&marked, order, kept)
        }
        (_, Some(Row::FoundSentence(index)), _) => {
            let found = state.lists.found.as_ref().and_then(|found| found.sentences.get(index));
            let transcript = found.and_then(|found| state.db.as_ref()?.transcript(found.clip_id).ok().flatten());
            found.map(|found| report_model::found_sentence_page(found, transcript.as_ref(), app_name, day_clock)).unwrap_or_default()
        }
        (Some(report), Some(Row::Sound(index)), _) => report.sounds.get(index).map(report_model::sound_page).unwrap_or_default(),
        (_, None, _) if state.lists.found.is_some() => report_model::nothing_found_page(&state.query, state.settings.retention_days),
        (Some(report), _, _) => report_model::overview(report, &local_date(now_ms()), scorer),
        (None, _, _) => report_model::empty_page(),
    }
}

/// What a page is laid out from: what it says, and what the window knows beside that.
struct Shown {
    page: Page,
    /// Whether the page's word is bookmarked; `None` on a page that is no word's.
    marked: Option<bool>,
    /// Whether the microphone is open for a try, and whether a try's result is on its way.
    recording: bool,
    awaited: bool,
    /// The last try of the page's word that has its result.
    attempt: Option<Outcome>,
    /// The best try kept of the page's word: its rating, and when it was made.
    best: Option<(f64, UnixMillis)>,
    /// How much larger than it comes the page's text is set.
    scale: f64,
    /// The engine chosen: the one a try is scored by.
    scorer: ScorerKind,
}

/// Makes the place chosen the page shown, and gives what it is laid out from.
fn page_shown(state: &mut State) -> Shown {
    settle_speech(state);
    state.page = page_now(state);
    let scorer = state.settings.scorer;
    state.best = state.page.practice.as_deref().and_then(|word| tries::best(state.db.as_ref()?, &state.paths, word, scorer.id()).ok().flatten());
    // A try belongs to the page of its word: on another page it is over, and unheard.
    state.practice.keep_to(state.page.practice.as_deref());
    Shown {
        page: state.page.clone(),
        marked: state.page.practice.as_ref().map(|word| state.marked.contains(word)),
        recording: state.practice.is_recording(),
        awaited: state.practice.is_awaited(),
        attempt: state.practice.last().cloned(),
        best: state.best.as_ref().map(|best| (best.rating, best.made_at)),
        scale: report_model::text_scale(state.settings.text_size),
        scorer,
    }
}

/// The page's column while it is filled, from the top down.
struct Column<'a> {
    mtm: MainThreadMarker,
    stack: &'a NSStackView,
    controller: &'a Controller,
}

impl Column<'_> {
    /// Puts `view` under what is there, with `space_after` it.
    fn add(&self, view: &NSView, space_after: f64) {
        self.stack.addArrangedSubview(view);
        self.stack.setCustomSpacing_afterView(space_after, view);
        // No wider than the page, so that text wraps instead of running off its edge, and
        // no wider than a column that reads well.
        activate(&[
            view.widthAnchor().constraintLessThanOrEqualToAnchor_constant(&self.stack.widthAnchor(), -2.0 * MARGIN),
            view.widthAnchor().constraintLessThanOrEqualToConstant(COLUMN),
        ]);
    }

    /// The same, as wide as the column: for a line under a heading.
    fn add_wide(&self, view: &NSView, space_after: f64) {
        self.add(view, space_after);
        let wide = view.widthAnchor().constraintEqualToConstant(COLUMN);
        wide.setPriority(700.0);
        activate(&[wide]);
    }

    /// Sets what was added last `space` from what comes next.
    fn space(&self, space: f64) {
        if let Some(above) = self.stack.arrangedSubviews().lastObject() {
            self.stack.setCustomSpacing_afterView(space, &above);
        }
    }

    /// A part of the page: its label, a line under it, then what it holds.
    fn part(&self, title: &str) {
        self.space(26.0);
        self.add(&heading(self.mtm, title), 5.0);
        self.add_wide(&rule(self.mtm), 12.0);
    }
}

/// Lays `shown` out in the page's column, in place of what was there.
fn lay_out(mtm: MainThreadMarker, stack: &NSStackView, controller: &Controller, shown: &Shown) {
    let old = stack.arrangedSubviews().to_vec();
    for view in &old {
        stack.removeArrangedSubview(view);
        view.removeFromSuperview();
    }
    // The button that asked for this page is among them, and is still sending its action.
    crate::form::release_later(old);

    SCALE.set(shown.scale);
    let column = Column { mtm, stack, controller };
    let page = &shown.page;
    title_line(&column, page, shown.marked);
    column.add(&text(mtm, &page.summary, 13.0, true), 18.0);
    if let Some(speech) = &page.speech {
        speech_part(&column, speech);
    }
    if let Some(glossary) = &page.glossary {
        glossary_part(&column, glossary);
    }
    if !page.tiles.is_empty() {
        column.add_wide(&tiles(mtm, &page.tiles), 4.0);
    }
    buttons(&column, shown);
    if page.practice.is_some() {
        column.add_wide(&try_room(mtm, shown), 12.0);
    }
    for section in &page.sections {
        section_part(&column, section);
    }
    if !page.sentences.is_empty() {
        sentences_part(&column, &page.sentences);
    }
    SCALE.set(1.0);
}

/// The headword with its sounds beside it, on one line of writing, and the bookmark after
/// them.
fn title_line(column: &Column, page: &Page, marked: Option<bool>) {
    let mtm = column.mtm;
    let title = headword(mtm, &page.title);
    let mut line: Vec<Retained<NSView>> = vec![Retained::into_super(Retained::into_super(title.clone()))];
    if let Some((sounds, marks)) = &page.sounds {
        let sounds = sounds_line(mtm, sounds, marks, 19.0);
        // In a narrow window it is the sounds that give way.
        sounds.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
        sounds.setContentCompressionResistancePriority_forOrientation(250.0, objc2_app_kit::NSLayoutConstraintOrientation::Horizontal);
        line.push(Retained::into_super(Retained::into_super(sounds)));
    }
    if let Some(marked) = marked {
        let (symbol, spoken) = if marked { ("bookmark.fill", "Remove the bookmark") } else { ("bookmark", "Bookmark this word") };
        let mark = button(mtm, column.controller, "", Some(symbol), sel!(toggleBookmark:), spoken);
        mark.setBordered(false);
        // SAFETY: a constant of AppKit.
        mark.setSymbolConfiguration(Some(&NSImageSymbolConfiguration::configurationWithPointSize_weight(17.0, unsafe { NSFontWeightRegular })));
        let tint = if marked { NSColor::controlAccentColor() } else { NSColor::secondaryLabelColor() };
        mark.setContentTintColor(Some(&tint));
        line.push(Retained::into_super(Retained::into_super(mark)));
    }
    if line.len() == 1 {
        column.add(&title, 6.0);
    } else {
        let parts: Vec<&NSView> = line.iter().map(|view| &**view).collect();
        column.add(&row_of(mtm, &parts, 14.0, NSLayoutAttribute::FirstBaseline), 6.0);
    }
}

/// The chart of speech: what it holds and of when, its rating set large, the chart, and
/// what the number is.
fn speech_part(column: &Column, speech: &Speech) {
    let mtm = column.mtm;
    column.part("Your speech");
    column.add_wide(&speech_controls(mtm, column.controller, speech), 10.0);
    column.add(&speech_value(mtm, speech), 4.0);
    let chart = ChartView::new(mtm, speech.chart.clone());
    chart.setTranslatesAutoresizingMaskIntoConstraints(false);
    activate(&[chart.heightAnchor().constraintEqualToConstant(speech.chart.height())]);
    column.add_wide(&chart, 8.0);
    column.add(&text(mtm, &speech.note, 11.0, true), 22.0);
}

/// The bookmarked words: their order, then the words under their letters, or in one run.
fn glossary_part(column: &Column, glossary: &Glossary) {
    let mtm = column.mtm;
    column.add(&order_control(mtm, column.controller, glossary), 6.0);
    let mut at = 0;
    for group in &glossary.groups {
        if let Some(letter) = &group.letter {
            column.space(22.0);
            let letter = prose(mtm, letter, 22.0, false);
            // SAFETY: a constant of AppKit.
            letter.setFont(Some(&serif(22.0 * SCALE.get(), unsafe { NSFontWeightBold }, false)));
            column.add(&letter, 3.0);
            column.add_wide(&rule(mtm), 8.0);
        } else {
            column.space(16.0);
        }
        for line in group.words.chunks(glossary_columns()) {
            column.add_wide(&glossary_line(mtm, column.controller, line, at), 6.0);
            at += line.len();
        }
    }
}

/// Two rows of buttons. To listen: the Mac's voice and the person's own, out of what they
/// really said. To practise: a try, that try again, and the best try kept.
fn buttons(column: &Column, shown: &Shown) {
    let (mtm, controller, page, recording) = (column.mtm, column.controller, &shown.page, shown.recording);
    let mut listen: Vec<Retained<NSButton>> = Vec::new();
    if let Some(say) = &page.say {
        let spoken = format!("Hear {say} said by the Mac");
        listen.push(button(mtm, controller, "Hear It", Some("speaker.wave.2.fill"), sel!(hearIt:), &spoken));
    }
    if page.hear_word && !page.sentences.is_empty() {
        let mine = button(mtm, controller, "Hear Yourself", Some("person.wave.2.fill"), sel!(hearMine:), "Hear how you said it");
        mine.setTag(-1);
        listen.push(mine);
    }
    let mut practise: Vec<Retained<NSButton>> = Vec::new();
    if page.practice.is_some() {
        let (title, symbol, spoken) = if recording {
            ("Stop", "stop.fill", "Stop recording")
        } else {
            ("Practice", "mic.fill", "Record yourself saying the word")
        };
        practise.push(button(mtm, controller, title, Some(symbol), sel!(practice:), spoken));
        if matches!(shown.attempt, Some(Outcome::Scored(_))) {
            let again = button(mtm, controller, "Hear That Try", Some("play.fill"), sel!(hearTry:), "Hear the try you just made");
            // It keeps its place while the next try is recorded, so the row does not move.
            again.setEnabled(!recording);
            practise.push(again);
        }
        if let Some((rating, made_at)) = shown.best {
            let which = format!("{:.0} of 100, on {}", rating * 100.0, local_time(made_at).format("%-d %b"));
            let button = button(mtm, controller, "Hear Best Try", Some("star.fill"), sel!(hearBest:), &format!("Hear your best try: {which}"));
            button.setToolTip(Some(&ns(&format!("Your best try: {which}"))));
            practise.push(button);
        }
    }
    let rows: Vec<&Vec<Retained<NSButton>>> = [&listen, &practise].into_iter().filter(|row| !row.is_empty()).collect();
    for (index, row) in rows.iter().enumerate() {
        for button in row.iter() {
            button.setControlSize(NSControlSize::Large);
            raised(button, button.action() == Some(sel!(practice:)));
        }
        let mut line: Vec<Retained<NSView>> = row.iter().map(|button| Retained::into_super(Retained::into_super(button.clone()))).collect();
        if recording && row.iter().any(|button| button.action() == Some(sel!(practice:))) {
            // Stop is as wide as Practice was, so the buttons after it stay where they are.
            let before = button(mtm, controller, "Practice", Some("mic.fill"), sel!(practice:), "");
            before.setControlSize(NSControlSize::Large);
            raised(&before, true);
            activate(&[row[0].widthAnchor().constraintEqualToConstant(before.fittingSize().width)]);
            // Said beside the button: under it is the last try, which stays to be read.
            let listening = NSTextField::labelWithString(&ns("Listening… say the word."), mtm);
            listening.setTextColor(Some(&NSColor::secondaryLabelColor()));
            line.push(Retained::into_super(Retained::into_super(listening)));
        }
        let line: Vec<&NSView> = line.iter().map(|view| &**view).collect();
        column.add(&row_of(mtm, &line, 10.0, NSLayoutAttribute::CenterY), if index + 1 == rows.len() { 14.0 } else { 8.0 });
    }
}

/// Under the buttons, a practice try's result, in room that is kept for it: as high as the
/// longest verdict this word can have and its line of sounds, whatever is in it, so that
/// the page under it stays where it is while tries come and go. Only a try with advice
/// under it, which a good one has none of, takes more and moves the page down.
fn try_room(mtm: MainThreadMarker, shown: &Shown) -> Retained<NSView> {
    let room = NSView::new(mtm);
    let fullest = try_views(mtm, &Outcome::Scored(report_model::fullest_try(&shown.page, shown.scorer)), None);
    // Only its height is wanted: it is not drawn, clicked or read out.
    fullest.setHidden(true);
    let result = match (&shown.attempt, shown.awaited) {
        (Some(outcome), _) => try_views(mtm, outcome, Some(&shown.page)),
        (None, true) => column_of(mtm, &[]),
        (None, false) => {
            let hint = NSTextField::wrappingLabelWithString(&ns("Press Practice and say the word. Its rating and the sounds to work on appear here."), mtm);
            hint.setTextColor(Some(&NSColor::secondaryLabelColor()));
            column_of(mtm, &[(&hint, 0.0)])
        }
    };
    // The last try stands back until the next one, said or being said, has its result.
    result.setAlphaValue(if shown.awaited { 0.5 } else { 1.0 });
    let tight = room.heightAnchor().constraintEqualToConstant(0.0);
    tight.setPriority(1.0);
    let mut constraints = vec![tight];
    for column in [&fullest, &result] {
        column.setTranslatesAutoresizingMaskIntoConstraints(false);
        room.addSubview(column);
        constraints.extend([
            column.leadingAnchor().constraintEqualToAnchor(&room.leadingAnchor()),
            column.trailingAnchor().constraintEqualToAnchor(&room.trailingAnchor()),
            column.topAnchor().constraintEqualToAnchor(&room.topAnchor()),
            column.bottomAnchor().constraintLessThanOrEqualToAnchor(&room.bottomAnchor()),
        ]);
    }
    activate(&constraints);
    room
}

/// A headed part of the page: the name of what it is about, a chart, and its text.
fn section_part(column: &Column, section: &Section) {
    let mtm = column.mtm;
    column.part(&section.heading);
    if let Some(lead) = &section.lead {
        let lead = prose(mtm, lead, 17.0, false);
        // SAFETY: a constant of AppKit.
        lead.setFont(Some(&serif(17.0 * SCALE.get(), unsafe { NSFontWeightSemibold }, false)));
        column.add(&lead, 4.0);
    }
    if let Some(chart) = &section.chart {
        let view = ChartView::new(mtm, chart.clone());
        view.setTranslatesAutoresizingMaskIntoConstraints(false);
        activate(&[view.heightAnchor().constraintEqualToConstant(chart.height())]);
        column.add_wide(&view, 8.0);
    }
    if !section.text.is_empty() {
        column.add(&prose(mtm, &section.text, 16.0, false), 10.0);
    }
}

/// Where the word was said: each sentence with the button that plays it.
fn sentences_part(column: &Column, sentences: &[Sentence]) {
    let mtm = column.mtm;
    column.part("Where you said it");
    for (index, sentence) in sentences.iter().enumerate() {
        let play = play_button(mtm, column.controller, sel!(hearMine:), "Play the sentence as you said it");
        play.setTag(index as NSInteger);
        // Among several play buttons, VoiceOver says which sentence each one plays.
        play.setAccessibilityLabel(Some(&ns(&format!("Play: {}", sentence.text))));
        let words = NSStackView::new(mtm);
        words.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        words.setAlignment(NSLayoutAttribute::Leading);
        words.setSpacing(3.0);
        // A person's own sentence, set as a dictionary sets its examples.
        words.addArrangedSubview(&sentence_line(mtm, &sentence.text, sentence.mark, 16.0));
        words.addArrangedSubview(&text(mtm, &sentence.source, 11.0, true));
        column.add(&row_of(mtm, &[&**play as &NSView, &**words as &NSView], 10.0, NSLayoutAttribute::Top), 14.0);
    }
}

/// The line at the foot of the list and its button, from what waits and what goes on.
fn foot(state: &State) -> (String, Option<(String, FootAction)>) {
    let waiting = state.db.as_ref().map_or(0, |db| engines::waiting(db, &state.settings));
    let today = state.db.as_ref().is_some_and(|db| engines::waiting_is_of(db, &state.settings, &local_date(now_ms())));
    report_model::footer(&state.work, engines::missing(&state.settings), (waiting, today), state.problem.as_deref())
}

/// Brings the foot of the list up to date: what is waiting, or going on.
fn show_foot() {
    let Some((views, _)) = views() else { return };
    let Some((line, action)) = with_state(|state| foot(state)) else { return };
    views.foot.setStringValue(&ns(&line));
    views.foot.setHidden(line.is_empty());
    views.action.setHidden(action.is_none());
    if let Some((title, _)) = action {
        views.action.setTitle(&ns(&title));
        // Called by the words on it; the line over it, when there is one, is what
        // VoiceOver adds.
        views.action.setAccessibilityLabel(Some(&ns(&title)));
        views.action.setAccessibilityHelp((!line.is_empty()).then(|| ns(&line)).as_deref());
    }
}

/// Builds the list again from what the state holds.
fn rebuild_rows(state: &mut State) {
    let summary = state.standing.as_ref().is_some_and(|standing| !standing.days.is_empty());
    state.rows = report_model::rows(state.report.as_ref(), summary, &state.lists, state.settings.report_words as usize);
}

/// Where the window is: the day, what is searched for, and the place chosen.
fn place_now(state: &State) -> Option<Place> {
    let row = *state.rows.get(state.selected)?;
    let target = match (&state.opened, row) {
        (Some(word), Row::Bookmarks) => Target::Marked(word.clone()),
        _ => report_model::target_of(state.report.as_ref(), &state.lists, row)?,
    };
    Some(Place { date: state.report.as_ref().map(|report| report.date.clone()), query: state.query.clone(), target })
}

/// Notes where the window is as a place visited, and brings back and forward up to date.
fn visit() {
    let Some((views, _)) = views() else { return };
    let can = with_state(|state| {
        if let Some(place) = place_now(state) {
            state.trail.visit(place);
        }
        (state.trail.can_go_back(), state.trail.can_go_forward())
    });
    if let Some((back, forward)) = can {
        views.nav.setEnabled_forSegment(back, 0);
        views.nav.setEnabled_forSegment(forward, 1);
    }
}

/// Has the two tables read their rows again and puts the selection where the state has
/// it. A table whose rows changed under its selection tells of that, and of the selection
/// put back; neither is a place the person went to.
fn reload_list(views: &Views, selected: Option<usize>) {
    RELOADING.set(true);
    views.head.reloadData();
    views.table.reloadData();
    RELOADING.set(false);
    // The anchors stand as tall as their rows. A search has none: then their table keeps
    // no room, and is out of the way of the keyboard and of VoiceOver.
    let anchors = views.head.numberOfRows();
    let height = if anchors > 0 { views.head.rectOfRow(anchors - 1).max().y } else { 0.0 };
    views.head_height.setConstant(height);
    views.head.setHidden(anchors == 0);
    select(views, selected);
}

/// Shows the selection on `row` of the list, in the table that has it, and on none in the
/// other. Not a place the person went to: the tables' telling of it is not heard.
fn select(views: &Views, row: Option<usize>) {
    let chosen = row.and_then(|row| shown_in(views, row));
    let was = RELOADING.replace(true);
    for table in [&views.head, &views.table] {
        match chosen.filter(|(holder, _)| std::ptr::eq(*holder, &**table)) {
            Some((_, at)) => table.selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(at as usize), false),
            // SAFETY: an action of the table's own, which takes any sender or none.
            None => unsafe { table.deselectAll(None) },
        }
    }
    RELOADING.set(was);
    // The keyboard goes with the selection: left in the table that has just lost it, the
    // arrow keys would start from nowhere.
    let Some((holder, _)) = chosen else { return };
    let other = if std::ptr::eq(holder, &*views.head) { &views.table } else { &views.head };
    let has_keyboard = views.window.firstResponder().is_some_and(|responder| {
        std::ptr::eq(Retained::as_ptr(&responder).cast::<AnyObject>(), Retained::as_ptr(other).cast::<AnyObject>())
    });
    if has_keyboard {
        views.window.makeFirstResponder(Some(holder));
    }
}

/// Shows the list and the page as the state has them.
fn refill(mtm: MainThreadMarker) {
    let Some((views, _)) = views() else { return };
    let Some((selected, empty)) = with_state(|state| (state.selected, state.rows.is_empty())) else { return };
    reload_list(&views, (!empty).then_some(selected));
    let selected = views.table.selectedRow();
    if selected >= 0 {
        views.table.scrollRowToVisible(selected);
    }
    show_page(mtm);
    show_foot();
}

/// Reads the report of `date` (the newest day when `None` or gone) and shows it, on the
/// place the window was on when that is still there.
fn load(mtm: MainThreadMarker, date: Option<String>) {
    let Some((views, _)) = views() else { return };
    let shown = with_state(|state| {
        let was = place_now(state).map(|place| place.target);
        state.dates = state.db.as_ref().and_then(|db| report::dates(db).ok()).unwrap_or_default();
        let date = date.filter(|date| state.dates.contains(date)).or_else(|| state.dates.first().cloned());
        state.report = match (&state.db, &date) {
            (Some(db), Some(date)) => report::load(db, date, &state.settings).ok(),
            _ => None,
        };
        let today = local_date(now_ms());
        read_standing(state);
        let scorer = reading(state).scorer.id();
        let limit = state.settings.report_words as usize;
        let standing = state.standing.as_ref();
        state.marked = standing.map(|standing| standing.bookmarks.iter().cloned().collect()).unwrap_or_default();
        state.lists.bookmarks = standing.map(|standing| standing.bookmarks.clone()).unwrap_or_default();
        state.lists.again = standing.map(|standing| report_model::again(state.report.as_ref(), standing, limit)).unwrap_or_default();
        state.lists.found = match (&state.db, state.query.is_empty()) {
            (Some(db), false) => search::search(db, scorer, &state.query, FOUND).ok(),
            _ => None,
        };
        rebuild_rows(state);
        state.selected = was
            .and_then(|was| report_model::row_of(state.report.as_ref(), &state.lists, &state.rows, &was))
            .unwrap_or_else(|| report_model::first_choice(&state.rows));
        state.day_titles = state.dates.iter().map(|date| report_model::day_title(date, &today)).collect();
        state.day_chosen = date.and_then(|date| state.dates.iter().position(|d| *d == date)).unwrap_or(0);
        report_model::subtitle(state.report.as_ref(), reading(state).scorer)
    });
    let Some(subtitle) = shown else { return };
    views.window.setSubtitle(&ns(&subtitle));
    refill(mtm);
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
        state.lists.found = match (&state.db, state.query.is_empty()) {
            (Some(db), false) => search::search(db, reading(state).scorer.id(), &state.query, FOUND).ok(),
            _ => None,
        };
        rebuild_rows(state);
        state.selected = report_model::first_choice(&state.rows);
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
    let (query, date) = with_state(|state| (state.query.clone(), state.report.as_ref().map(|report| report.date.clone()))).unwrap_or_default();
    if place.query != query {
        views.search.setStringValue(&ns(&place.query));
        look_for(mtm, &place.query);
    }
    if place.date != date && place.date.is_some() {
        load(mtm, place.date.clone());
    }
    let found = with_state(|state| {
        let row = report_model::row_of(state.report.as_ref(), &state.lists, &state.rows, &place.target)?;
        let opened = match &place.target {
            Target::Marked(word) => Some(word.clone()),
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
    }
}

/// Back, or forward, along the places visited.
fn step(mtm: MainThreadMarker, forward: bool) {
    let place = with_state(|state| if forward { state.trail.forward() } else { state.trail.back() }).flatten();
    if let Some(place) = place {
        go(mtm, place);
    }
    // Not a new place: only what back and forward can do has changed.
    let Some((views, _)) = views() else { return };
    if let Some((back, forward)) = with_state(|state| (state.trail.can_go_back(), state.trail.can_go_forward())) {
        views.nav.setEnabled_forSegment(back, 0);
        views.nav.setEnabled_forSegment(forward, 1);
    }
}

/// Sets the page's text a step larger or smaller, and keeps that.
fn resize_text(mtm: MainThreadMarker, by: i32) {
    let Some((views, _)) = views() else { return };
    let step = with_state(|state| {
        let (smallest, largest) = sov_core::settings::TEXT_SIZES;
        let step = (state.settings.text_size + by).clamp(smallest, largest);
        if step != state.settings.text_size {
            state.settings.text_size = step;
            (state.save)(Box::new(move |settings| settings.text_size = step));
        }
        step
    });
    let Some(step) = step else { return };
    let (smallest, largest) = sov_core::settings::TEXT_SIZES;
    views.text.setEnabled_forSegment(step > smallest, 0);
    views.text.setEnabled_forSegment(step < largest, 1);
    show_page(mtm);
}

/// Puts a bookmark on the page's word, or takes it off. The page of bookmarks has it, or
/// no longer has it, the next time it is shown; the word's own page stays where it is.
fn toggle_bookmark(mtm: MainThreadMarker) {
    let done = with_state(|state| {
        let word = state.page.practice.clone()?;
        let marked = !state.marked.contains(&word);
        // A connection of its own: the window's is for reading.
        let kept = Db::open(&state.paths.db()).and_then(|db| history::set_bookmark(&db, &word, marked, now_ms()));
        if let Err(err) = kept {
            tracing::warn!("a bookmark could not be kept: {err}");
            return None;
        }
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

/// What the app's menus can ask of an open report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Back,
    Forward,
    LargerText,
    SmallerText,
    Find,
    /// The day before the one shown, and the day after: what the chooser in the day's row does.
    EarlierDay,
    LaterDay,
    /// The longer list of the day's words, or the shorter: the button under them.
    ListLength,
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
        Command::EarlierDay,
        Command::LaterDay,
        Command::ListLength,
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
        // The days are listed newest first.
        Command::EarlierDay => other_day(mtm, 1),
        Command::LaterDay => other_day(mtm, -1),
        Command::ListLength => other_length(mtm),
        Command::HearIt => hear_it(),
        Command::Practise => practise(mtm),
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
            Command::EarlierDay => (state.day_chosen + 1 < state.dates.len(), None),
            Command::LaterDay => (state.day_chosen > 0 && !state.dates.is_empty(), None),
            Command::ListLength => {
                (state.rows.contains(&Row::More), Some(report_model::more_title(state.settings.report_words as usize)))
            }
            Command::HearIt => (state.page.say.is_some(), None),
            Command::Practise => (word.is_some(), Some(if state.practice.is_recording() { "Stop" } else { "Practice" }.to_owned())),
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
        if let Some(text) = state.page.say.clone() {
            state.player.say(&text);
        }
    });
}

/// Shows the day `by` places from the one shown in the list of days, when there is one.
fn other_day(mtm: MainThreadMarker, by: isize) {
    let date = with_state(|state| state.dates.get(state.day_chosen.checked_add_signed(by)?).cloned()).flatten();
    if date.is_some() {
        load(mtm, date);
        visit();
    }
}

/// The longer list of the day's words, or the shorter.
fn other_length(mtm: MainThreadMarker) {
    with_state(|state| {
        let words = report_model::other_length(state.settings.report_words as usize) as u32;
        state.settings.report_words = words;
        (state.save)(Box::new(move |settings| settings.report_words = words));
    });
    reload(mtm);
}

/// Starts or stops a practice try of the page's word.
fn practise(mtm: MainThreadMarker) {
    // `Some(false)`: the try could not start. `None`: the page is no word's.
    let started = with_state(|state| {
        // Stop: the microphone closes, and what was said is scored.
        if state.practice.stop() {
            return Some(true);
        }
        let word = state.page.practice.clone()?;
        state.player.stop();
        if !engines::scorer_installed(state.settings.scorer, &state.settings) {
            let why = format!("{} is not installed", state.settings.scorer.name());
            state.practice.refuse(word, Outcome::Failed(why));
            return Some(false);
        }
        let number = TRIES.replace(TRIES.get() + 1);
        // The last try stays on the page until this one has its result.
        let recording = practice::start(
            word.clone(),
            state.settings.input_device.clone(),
            state.paths.clone(),
            engines::judge(&state.settings),
            state.engine.clone(),
            move |outcome| DispatchQueue::main().exec_async(move || tried(number, outcome)),
        );
        state.practice.begin(number, word, recording);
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

/// The result of try `number` is here, seconds after the try and on the main thread.
fn tried(number: u64, outcome: Outcome) {
    let Some(mtm) = MainThreadMarker::new() else { return };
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
    show_foot();
    let spawned = std::thread::Builder::new().name("report-work".into()).spawn(move || {
        let result = job();
        DispatchQueue::main().exec_async(move || {
            with_state(|state| state.work = Work::Idle);
            if let Some(mtm) = MainThreadMarker::new() {
                after(mtm, result);
            }
            show_foot();
        });
    });
    if spawned.is_err() {
        with_state(|state| state.work = Work::Idle);
        show_foot();
    }
}

fn progress(update: impl FnOnce(&mut Work) + Send + 'static) {
    DispatchQueue::main().exec_async(move || {
        with_state(|state| update(&mut state.work));
        show_foot();
    });
}

/// Has the clips that wait transcribed and scored now, as the night would.
fn score_now() {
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

/// Another scoring engine was chosen in Settings: the open window shows what that engine
/// has scored (and the other's numbers, under its name, where it has none yet), and its
/// practice goes to that engine.
pub fn set_scorer(mtm: MainThreadMarker, scorer: ScorerKind) {
    let changed = with_state(|state| {
        if state.settings.scorer == scorer {
            return false;
        }
        state.settings.scorer = scorer;
        // The process that is running is the other engine's, and so are the last try and
        // the one on its way. A new place for the new engine's process: a try of the other
        // engine that is still being scored keeps the old one, and may start its process
        // there yet.
        retire(std::mem::take(&mut state.engine));
        state.practice = Practice::default();
        state.problem = None;
        true
    });
    if changed == Some(true) {
        reload(mtm);
    }
}

/// A setting the report shows by was changed elsewhere (the goal, whether a history is
/// kept), or the history itself was (it was cleared): an open report is read again.
pub fn settings_changed(mtm: MainThreadMarker, settings: &Settings) {
    with_state(|state| {
        state.settings.daily_goal = settings.daily_goal;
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
    if let Some(date) = with_state(|state| state.report.as_ref().map(|report| report.date.clone())) {
        load(mtm, date);
    }
}

/// Something was installed, or is being installed, from elsewhere: the foot of an open
/// window says what is still needed.
pub fn engines_changed() {
    show_foot();
}

/// Opens the window, or brings it forward.
pub fn show(mtm: MainThreadMarker, save: SaveSettings) {
    match views() {
        Some(_) => reload(mtm),
        None => open(mtm, save),
    }
    visit();
    let Some((views, _)) = views() else { return };
    #[allow(deprecated)] // An accessory app is not brought forward by the cooperative call.
    NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
    views.window.makeKeyAndOrderFront(None);
}

/// The window built and filled but not shown, on `row` of its list and with `query`
/// searched for: for a picture of it, or for what it hands to VoiceOver (`look.rs`).
pub fn prepared(mtm: MainThreadMarker, row: Option<usize>, query: Option<&str>) -> Option<Retained<NSWindow>> {
    open(mtm, Box::new(|_| {}));
    let (views, _) = views()?;
    if let Some(query) = query {
        views.search.setStringValue(&ns(query));
        look_for(mtm, query);
    }
    if let Some(row) = row {
        choose(&views, row);
    }
    Some(views.window.clone())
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
    window.setTitle(&ns("School of Voice"));
    window.setTabbingMode(objc2_app_kit::NSWindowTabbingMode::Disallowed);
    // The words on it are a person's own: it never reopens by itself.
    window.setRestorable(false);
    window.setDelegate(Some(ProtocolObject::from_ref(&*controller)));

    // The list, in the sidebar's own style, as two tables of one list: the anchors, which
    // stay where they are, and under them what the day brought, which scrolls.
    let head = list_table(mtm, &controller, "Summary, the day and bookmarks");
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

    // The toolbar's own: back and forward before the title; the size of the text and the
    // search at the trailing edge, as in the Dictionary.
    let nav = pair(mtm, &controller, ["chevron.left", "chevron.right"], ["Back", "Forward"], sel!(navigate:));
    nav.setEnabled_forSegment(false, 0);
    nav.setEnabled_forSegment(false, 1);
    let text_size = pair(
        mtm,
        &controller,
        ["textformat.size.smaller", "textformat.size.larger"],
        ["Smaller Text", "Larger Text"],
        sel!(textSize:),
    );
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
            (TEXT_ITEM, tool(mtm, TEXT_ITEM, "Text Size", &text_size)),
            (SEARCH_ITEM, Retained::into_super(search_item)),
        ];
    });

    // What is waiting or going on, at the foot of the sidebar; it takes no room while
    // there is nothing to say.
    let foot = text(mtm, "", 11.0, true);
    foot.setSelectable(false);
    let action = button(mtm, &controller, "Score", None, sel!(footAction:), "Score");
    raised(&action, false);
    let below = NSStackView::new(mtm);
    below.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    below.setAlignment(NSLayoutAttribute::Leading);
    below.setSpacing(8.0);
    below.addArrangedSubview(&foot);
    below.addArrangedSubview(&action);

    let sidebar = NSView::new(mtm);
    for view in [&**head as &NSView, &**list as &NSView, &**below as &NSView] {
        view.setTranslatesAutoresizingMaskIntoConstraints(false);
        sidebar.addSubview(view);
    }
    let under_bar = sidebar.safeAreaLayoutGuide();
    let head_height = head.heightAnchor().constraintEqualToConstant(0.0);
    activate(&[
        head.topAnchor().constraintEqualToAnchor(&under_bar.topAnchor()),
        head.leadingAnchor().constraintEqualToAnchor(&sidebar.leadingAnchor()),
        head.trailingAnchor().constraintEqualToAnchor(&sidebar.trailingAnchor()),
        head_height.clone(),
        list.topAnchor().constraintEqualToAnchor_constant(&head.bottomAnchor(), 8.0),
        list.leadingAnchor().constraintEqualToAnchor(&sidebar.leadingAnchor()),
        list.trailingAnchor().constraintEqualToAnchor(&sidebar.trailingAnchor()),
        list.bottomAnchor().constraintEqualToAnchor_constant(&below.topAnchor(), -8.0),
        below.leadingAnchor().constraintEqualToAnchor_constant(&sidebar.leadingAnchor(), 16.0),
        below.trailingAnchor().constraintLessThanOrEqualToAnchor_constant(&sidebar.trailingAnchor(), -16.0),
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
    scroll.setDrawsBackground(false);
    let paper = NSBox::new(mtm);
    paper.setBoxType(NSBoxType::Custom);
    paper.setBorderWidth(0.0);
    paper.setFillColor(&NSColor::textBackgroundColor());

    let content = NSView::new(mtm);
    for view in [&**paper as &NSView, &**scroll as &NSView] {
        view.setTranslatesAutoresizingMaskIntoConstraints(false);
        content.addSubview(view);
    }
    for view in [&**page as &NSView, &**document as &NSView] {
        view.setTranslatesAutoresizingMaskIntoConstraints(false);
    }
    let clip = scroll.contentView();
    activate(&[
        paper.leadingAnchor().constraintEqualToAnchor(&content.leadingAnchor()),
        paper.trailingAnchor().constraintEqualToAnchor(&content.trailingAnchor()),
        paper.topAnchor().constraintEqualToAnchor(&content.topAnchor()),
        paper.bottomAnchor().constraintEqualToAnchor(&content.bottomAnchor()),
        scroll.leadingAnchor().constraintEqualToAnchor(&content.leadingAnchor()),
        scroll.trailingAnchor().constraintEqualToAnchor(&content.trailingAnchor()),
        scroll.topAnchor().constraintEqualToAnchor(&content.safeAreaLayoutGuide().topAnchor()),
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
    window.setContentSize(NSSize::new(960.0, 640.0));
    window.setContentMinSize(NSSize::new(680.0, 420.0));
    window.setContentMaxSize(NSSize::new(widest, 10_000.0));
    window.setCollectionBehavior(NSWindowCollectionBehavior::FullScreenNone);
    split.splitView().setPosition_ofDividerAtIndex(SIDEBAR, 0);
    window.center();
    window.setFrameAutosaveName(&ns("Report"));
    split.splitView().setAutosaveName(Some(&ns("ReportSidebar")));

    let paths = DataPaths::new(data_dir());
    let db = Db::open(&paths.db()).ok();
    let settings = db.as_ref().and_then(|db| db.load_settings().ok()).unwrap_or_default();
    let (smallest, largest) = sov_core::settings::TEXT_SIZES;
    text_size.setEnabled_forSegment(settings.text_size > smallest, 0);
    text_size.setEnabled_forSegment(settings.text_size < largest, 1);
    let views = Views { window: window.clone(), head, head_height, table, nav, text: text_size, search, page, foot, action };
    let state = State {
        paths,
        db,
        settings,
        save,
        dates: Vec::new(),
        standing: None,
        elsewhere: Vec::new(),
        lists: Lists::default(),
        marked: HashSet::new(),
        day_titles: Vec::new(),
        day_chosen: 0,
        query: String::new(),
        trail: Trail::default(),
        opened: None,
        speech_anchor: local_time(now_ms()).date_naive(),
        speech_settled: false,
        best: None,
        report: None,
        rows: Vec::new(),
        selected: 0,
        page: Page::default(),
        work: Work::Idle,
        problem: None,
        player: Player::new(),
        practice: Practice::default(),
        engine: SharedEngine::default(),
    };
    OPEN.with(|open| *open.borrow_mut() = Some(Open { views, state, controller }));

    load(mtm, None);
    // A frame kept from before the window had a widest: brought inside it.
    let size = window.contentLayoutRect().size;
    if size.width > widest {
        window.setContentSize(NSSize::new(widest, size.height));
    }
}
