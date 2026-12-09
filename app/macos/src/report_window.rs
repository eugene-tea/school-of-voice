//! The report window, in the manner of the Dictionary app: a sidebar of words, the page of
//! the chosen one beside it, and a toolbar with the day and how many words to list.
//!
//! The list is the day, then the words to work on under their levels, then the sounds that
//! are habits. A word's page says what to work on in it and how the sound is made, plays
//! the word as the Mac says it and as the person said it, and takes a practice try. What
//! the pages say is decided in `report_model.rs`; this file lays it out and plays it.
//!
//! The window is AppKit's own split view with a sidebar item, so the sidebar's material,
//! its full height and the line beside it are the system's. The page is set as a dictionary
//! sets an entry: the system's serif face for what is read, the plain face for labels.
//!
//! Standard controls, system fonts and system colours only. Main thread only.

use std::cell::RefCell;
use std::sync::{Arc, Mutex};

use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject, Sel};
use objc2::{AnyThread, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSApplication, NSBackingStoreType, NSBezelStyle, NSBitmapImageFileType, NSBox, NSBoxType, NSButton,
    NSCellImagePosition, NSColor, NSControl, NSControlSize, NSControlTextEditingDelegate, NSFont, NSFontAttributeName,
    NSFontDescriptorSymbolicTraits, NSFontDescriptorSystemDesignSerif, NSFontWeight, NSFontWeightBold,
    NSFontWeightRegular, NSFontWeightSemibold, NSImage, NSImageSymbolConfiguration, NSKernAttributeName,
    NSLayoutAttribute, NSLayoutConstraint, NSLineBreakMode, NSPopUpButton, NSProgressIndicator,
    NSProgressIndicatorStyle, NSScrollView, NSSplitViewController,
    NSSplitViewItem, NSStackView, NSTableCellView, NSTableColumn, NSTableView, NSTableViewDataSource,
    NSTableViewDelegate, NSTableViewStyle, NSTextField, NSToolbar, NSToolbarDelegate,
    NSToolbarFlexibleSpaceItemIdentifier, NSToolbarItem, NSToolbarSidebarTrackingSeparatorItemIdentifier,
    NSUnderlineStyleAttributeName, NSUserInterfaceLayoutOrientation, NSView, NSViewController, NSWindow,
    NSWindowDelegate, NSWindowStyleMask, NSWindowToolbarStyle,
};
use objc2_foundation::{
    MainThreadMarker, NSArray, NSDictionary, NSEdgeInsets, NSIndexSet, NSInteger, NSMutableAttributedString, NSNotification, NSNumber,
    NSObject, NSObjectProtocol, NSPoint, NSRange, NSRect, NSSize, NSString,
};
use sov_core::history::{self, Standing};
use sov_core::nightly::Progress;
use sov_core::paths::local_date;
use sov_core::report::{self, Report};
use sov_core::engine::ScorerKind;
use sov_core::{DataPaths, Db, Settings, audio, now_ms};
use sov_platform_macos::data_dir;

use crate::chart::{self, ChartView};
use crate::engines;
use crate::names::app_name;
use crate::practice::{self, Outcome, Recording, SharedEngine};
use crate::report_model::{self, Page, Row, Tile, Work};
use crate::sound::{self, Player};

/// The sidebar's width when the window first opens; a person can drag it.
const SIDEBAR: f64 = 230.0;
const MARGIN: f64 = 30.0;
/// The page's text is no wider than this, however wide the window: a longer line is hard to
/// read back from.
const COLUMN: f64 = 640.0;

/// The toolbar's own items.
const DAY_ITEM: &str = "day";
const LIMIT_ITEM: &str = "limit";

/// How a change to the settings reaches their one writer.
pub type SaveSettings = Box<dyn Fn(Box<dyn FnOnce(&mut Settings) + Send>)>;

#[derive(Clone)]
struct Views {
    window: Retained<NSWindow>,
    table: Retained<NSTableView>,
    days: Retained<NSPopUpButton>,
    limit: Retained<NSPopUpButton>,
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
    /// Where the person stands over the weeks, by the engine chosen; renewed after each try.
    standing: Option<Standing>,
    /// The words of the history listed to practise again. As they were when the day was
    /// opened: a word does not leave the list under the person who is practising it.
    again: Vec<String>,
    rows: Vec<Row>,
    selected: usize,
    page: Page,
    work: Work,
    problem: Option<String>,
    player: Player,
    recording: Option<Recording>,
    /// The last practice try, and the word it was of.
    attempt: Option<(String, Outcome)>,
    engine: SharedEngine,
}

struct Open {
    views: Views,
    state: State,
    controller: Retained<Controller>,
}

thread_local! {
    static OPEN: RefCell<Option<Open>> = const { RefCell::new(None) };
    /// The two pop-ups of the toolbar, for the moment the toolbar asks for its items: that
    /// is while the window is being built, before it is in `OPEN`.
    static PICKERS: RefCell<Option<(Retained<NSPopUpButton>, Retained<NSPopUpButton>)>> = const { RefCell::new(None) };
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
        fn number_of_rows(&self, _table: &NSTableView) -> NSInteger {
            with_state(|state| state.rows.len() as NSInteger).unwrap_or(0)
        }
    }

    // SAFETY: a protocol of optional methods, none implemented; the table's delegate
    // protocol builds on it.
    unsafe impl NSControlTextEditingDelegate for Controller {}

    // SAFETY: the methods implemented have the signatures the protocol declares.
    unsafe impl NSTableViewDelegate for Controller {
        #[unsafe(method_id(tableView:viewForTableColumn:row:))]
        fn view_for_row(&self, _table: &NSTableView, _column: Option<&NSTableColumn>, row: NSInteger) -> Option<Retained<NSView>> {
            row_shown(row).map(|(kind, title)| row_view(self.mtm(), kind, &title))
        }

        #[unsafe(method(tableView:isGroupRow:))]
        fn is_group_row(&self, _table: &NSTableView, row: NSInteger) -> bool {
            is_heading(row)
        }

        #[unsafe(method(tableView:shouldSelectRow:))]
        fn should_select_row(&self, _table: &NSTableView, row: NSInteger) -> bool {
            !is_heading(row)
        }

        #[unsafe(method(tableViewSelectionDidChange:))]
        fn selection_changed(&self, _notification: &NSNotification) {
            let Some((views, _)) = views() else { return };
            let Ok(row) = usize::try_from(views.table.selectedRow()) else { return };
            let changed = with_state(|state| {
                let changed = state.selected != row;
                state.selected = row;
                if changed {
                    state.recording = None;
                    state.attempt = None;
                    state.player.stop();
                }
                changed
            });
            if changed == Some(true) {
                show_page(self.mtm());
            }
        }
    }

    // SAFETY: the methods implemented have the signatures the protocol declares.
    unsafe impl NSToolbarDelegate for Controller {
        #[unsafe(method_id(toolbar:itemForItemIdentifier:willBeInsertedIntoToolbar:))]
        fn item_for(&self, _toolbar: &NSToolbar, id: &NSString, _inserted: bool) -> Option<Retained<NSToolbarItem>> {
            toolbar_item(self.mtm(), &id.to_string())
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
            // Sound stops with the window; the window itself is let go once AppKit is done
            // closing it.
            let settings = with_state(|state| {
                state.recording = None;
                state.player.stop();
                state.settings.clone()
            });
            // What was practised is in the history: its copy follows, when one is kept.
            if let Some(settings) = settings {
                crate::history_copy::sync_later(&settings, |_| {});
            }
            DispatchQueue::main().exec_async(|| {
                OPEN.with(|open| open.borrow_mut().take());
            });
        }
    }

    impl Controller {
        // SAFETY (all methods): action signature `- (void)name:(id)sender`.
        #[unsafe(method(dayChanged:))]
        fn day_changed(&self, _sender: Option<&AnyObject>) {
            let Some((views, _)) = views() else { return };
            let index = usize::try_from(views.days.indexOfSelectedItem()).unwrap_or(0);
            let date = with_state(|state| state.dates.get(index).cloned()).flatten();
            load(self.mtm(), date);
        }

        #[unsafe(method(limitChanged:))]
        fn limit_changed(&self, _sender: Option<&AnyObject>) {
            let Some((views, _)) = views() else { return };
            let words = if views.limit.indexOfSelectedItem() == 1 { 20 } else { 10 };
            let date = with_state(|state| {
                state.settings.report_words = words;
                (state.save)(Box::new(move |settings| settings.report_words = words));
                state.report.as_ref().map(|report| report.date.clone())
            })
            .flatten();
            load(self.mtm(), date);
        }

        #[unsafe(method(hearIt:))]
        fn hear_it(&self, _sender: Option<&AnyObject>) {
            with_state(|state| {
                if let Some(text) = state.page.say.clone() {
                    state.player.say(&text);
                }
            });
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
                if let Some((_, Outcome::Scored(attempt))) = &state.attempt {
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
            let missing = with_state(|state| engines::missing(&state.settings).is_some());
            match missing {
                Some(false) => score_now(self.mtm()),
                Some(true) => install(self.mtm()),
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

/// What the list shows on `row`.
fn row_shown(row: NSInteger) -> Option<(Row, String)> {
    with_state(|state| {
        let kind = *state.rows.get(usize::try_from(row).ok()?)?;
        Some((kind, report_model::row_title(state.report.as_ref(), &state.again, kind)))
    })?
}

fn is_heading(row: NSInteger) -> bool {
    with_state(|state| usize::try_from(row).ok().and_then(|row| state.rows.get(row)).is_some_and(|row| row.is_heading()))
        .unwrap_or(false)
}

fn ns(text: &str) -> Retained<NSString> {
    NSString::from_str(text)
}

fn activate(constraints: &[Retained<NSLayoutConstraint>]) {
    NSLayoutConstraint::activateConstraints(&NSArray::from_retained_slice(constraints));
}

/// The toolbar from its leading edge: the line that follows the sidebar's edge (the title
/// and what comes after it then start over the page), then, at the trailing edge, the day
/// and how many words.
fn toolbar_ids() -> Retained<NSArray<NSString>> {
    // SAFETY: constants of AppKit.
    let (separator, space) = unsafe { (NSToolbarSidebarTrackingSeparatorItemIdentifier, NSToolbarFlexibleSpaceItemIdentifier) };
    NSArray::from_retained_slice(&[ns(&separator.to_string()), ns(&space.to_string()), ns(DAY_ITEM), ns(LIMIT_ITEM)])
}

/// One of the toolbar's own items; the system's (the separator, the space) it makes itself.
fn toolbar_item(mtm: MainThreadMarker, id: &str) -> Option<Retained<NSToolbarItem>> {
    let (popup, label) = PICKERS.with(|pickers| {
        let pickers = pickers.borrow();
        let (days, limit) = pickers.as_ref()?;
        match id {
            DAY_ITEM => Some((days.clone(), "Day")),
            LIMIT_ITEM => Some((limit.clone(), "Words")),
            _ => None,
        }
    })?;
    let item = NSToolbarItem::initWithItemIdentifier(NSToolbarItem::alloc(mtm), &ns(id));
    item.setLabel(&ns(label));
    item.setPaletteLabel(&ns(label));
    item.setView(Some(&popup));
    Some(item)
}

/// A line of the list. A heading is small and grey; a word is in the list's own font.
fn row_view(mtm: MainThreadMarker, kind: Row, title: &str) -> Retained<NSView> {
    let cell = NSTableCellView::new(mtm);
    let label = if kind.is_heading() {
        let label = NSTextField::labelWithString(&ns(title), mtm);
        label.setFont(Some(&NSFont::systemFontOfSize_weight(11.0, unsafe { NSFontWeightSemibold })));
        label.setTextColor(Some(&NSColor::tertiaryLabelColor()));
        label
    } else {
        let label = NSTextField::labelWithString(&ns(title), mtm);
        label.setFont(Some(&NSFont::systemFontOfSize(13.0)));
        label
    };
    label.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    label.setTranslatesAutoresizingMaskIntoConstraints(false);
    cell.addSubview(&label);
    // SAFETY: the label is a subview of the cell, which keeps it.
    unsafe { cell.setTextField(Some(&label)) };
    activate(&[
        label.leadingAnchor().constraintEqualToAnchor_constant(&cell.leadingAnchor(), 2.0),
        label.trailingAnchor().constraintLessThanOrEqualToAnchor_constant(&cell.trailingAnchor(), -2.0),
        label.centerYAnchor().constraintEqualToAnchor(&cell.centerYAnchor()),
    ]);
    Retained::into_super(cell)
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
    button.setAccessibilityLabel(Some(&ns(spoken)));
    button
}

/// The system's serif face, the one a dictionary's entries are set in.
fn serif(size: f64, weight: NSFontWeight, italic: bool) -> Retained<NSFont> {
    let plain = NSFont::systemFontOfSize_weight(size, weight);
    // SAFETY: a constant of AppKit.
    let mut descriptor = plain.fontDescriptor().fontDescriptorWithDesign(unsafe { NSFontDescriptorSystemDesignSerif });
    if italic {
        descriptor = descriptor.map(|upright| upright.fontDescriptorWithSymbolicTraits(NSFontDescriptorSymbolicTraits::TraitItalic));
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
    label.setFont(Some(&NSFont::systemFontOfSize(size)));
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
    label.setFont(Some(&serif(size, unsafe { NSFontWeightRegular }, italic)));
    label.setSelectable(true);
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
    label.setFont(Some(&serif(30.0, unsafe { NSFontWeightBold }, false)));
    label.setSelectable(true);
    label
}

/// The word's sounds, grey and in the serif face like the pronunciation beside a headword,
/// with the one to work on heavier and underlined (not by colour alone).
fn sounds_line(mtm: MainThreadMarker, text: &str, marks: &[(usize, usize)], size: f64) -> Retained<NSTextField> {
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
        // One thing to VoiceOver: "3 days in a row. Longest: 5 days."
        column.setAccessibilityElement(true);
        column.setAccessibilityLabel(Some(&ns(&format!("{} {}. {}.", tile.value, tile.label, tile.detail))));
        row.addArrangedSubview(&column);
    }
    row
}

/// Fills the page on the right from the state.
fn show_page(mtm: MainThreadMarker) {
    let Some((views, controller)) = views() else { return };
    let shown = with_state(|state| {
        let scorer = state.settings.scorer;
        let followed = |word: &str| state.standing.as_ref().and_then(|standing| standing.word(word));
        state.page = match (&state.report, state.rows.get(state.selected)) {
            (_, Some(Row::Progress)) => match &state.standing {
                Some(standing) => report_model::progress_page(standing, scorer, state.settings.keep_history),
                None => Page::default(),
            },
            (_, Some(Row::Again(index))) => state
                .again
                .get(*index)
                .and_then(|word| followed(word))
                .map(|word| report_model::again_page(word, scorer))
                .unwrap_or_default(),
            (Some(report), Some(Row::Word(index))) => match report.focus.get(*index) {
                Some(word) => {
                    let db = state.db.as_ref();
                    let mut page = report_model::word_page(
                        word,
                        |clip| db.and_then(|db| db.transcript(clip).ok().flatten()),
                        app_name,
                        crate::app::clock,
                    );
                    if let Some(history) = followed(&word.word) {
                        page.sections.push(report_model::history_section(history, scorer));
                    }
                    page
                }
                None => Page::default(),
            },
            (Some(report), Some(Row::Sound(index))) => {
                report.sounds.get(*index).map(report_model::sound_page).unwrap_or_default()
            }
            (Some(report), _) => report_model::overview(report, &local_date(now_ms())),
            (None, _) => report_model::empty_page(),
        };
        let attempt = state
            .attempt
            .as_ref()
            .filter(|(word, _)| Some(word) == state.page.practice.as_ref())
            .map(|(_, outcome)| outcome.clone());
        (state.page.clone(), state.recording.is_some(), attempt)
    });
    let Some((page, recording, attempt)) = shown else { return };

    for old in views.page.arrangedSubviews().iter() {
        views.page.removeArrangedSubview(&old);
        old.removeFromSuperview();
    }
    let add = |view: &NSView, space_after: f64| {
        views.page.addArrangedSubview(view);
        views.page.setCustomSpacing_afterView(space_after, view);
        // No wider than the page, so that text wraps instead of running off its edge, and
        // no wider than a column that reads well.
        activate(&[
            view.widthAnchor().constraintLessThanOrEqualToAnchor_constant(&views.page.widthAnchor(), -2.0 * MARGIN),
            view.widthAnchor().constraintLessThanOrEqualToConstant(COLUMN),
        ]);
    };
    // As wide as the column: for a line under a heading.
    let add_wide = |view: &NSView, space_after: f64| {
        add(view, space_after);
        let wide = view.widthAnchor().constraintEqualToConstant(COLUMN);
        wide.setPriority(700.0);
        activate(&[wide]);
    };

    // The headword with its sounds beside it, on one line of writing.
    let title = headword(mtm, &page.title);
    match &page.sounds {
        Some((sounds, marks)) => {
            let sounds = sounds_line(mtm, sounds, marks, 19.0);
            // In a narrow window it is the sounds that give way.
            sounds.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
            sounds.setContentCompressionResistancePriority_forOrientation(
                250.0,
                objc2_app_kit::NSLayoutConstraintOrientation::Horizontal,
            );
            add(&row_of(mtm, &[&**title as &NSView, &**sounds as &NSView], 14.0, NSLayoutAttribute::FirstBaseline), 6.0);
        }
        None => add(&title, 6.0),
    }
    add(&text(mtm, &page.summary, 13.0, true), 18.0);
    if !page.tiles.is_empty() {
        add_wide(&tiles(mtm, &page.tiles), 4.0);
    }

    let mut buttons: Vec<Retained<NSButton>> = Vec::new();
    if let Some(say) = &page.say {
        let spoken = format!("Hear {say} said by the Mac");
        buttons.push(button(mtm, &controller, "Hear It", Some("speaker.wave.2.fill"), sel!(hearIt:), &spoken));
    }
    if !page.sentences.is_empty() {
        let mine = button(mtm, &controller, "Hear Yourself", Some("person.wave.2.fill"), sel!(hearMine:), "Hear how you said it");
        mine.setTag(-1);
        buttons.push(mine);
    }
    if page.practice.is_some() {
        let (title, symbol, spoken) = if recording {
            ("Stop", "stop.fill", "Stop recording")
        } else {
            ("Practice", "mic.fill", "Record yourself saying the word")
        };
        buttons.push(button(mtm, &controller, title, Some(symbol), sel!(practice:), spoken));
    }
    if matches!(attempt, Some(Outcome::Scored(_))) {
        buttons.push(button(mtm, &controller, "Hear That Try", Some("play.fill"), sel!(hearTry:), "Hear the try you just made"));
    }
    if !buttons.is_empty() {
        for button in &buttons {
            button.setControlSize(NSControlSize::Large);
        }
        let buttons: Vec<&NSView> = buttons.iter().map(|button| &***button as &NSView).collect();
        add(&row_of(mtm, &buttons, 10.0, NSLayoutAttribute::CenterY), 14.0);
    }
    let said = match (recording, &attempt) {
        (true, _) => Some("Listening… say the word.".to_owned()),
        (false, Some(Outcome::Scored(attempt))) => Some(report_model::attempt_text(attempt)),
        (false, Some(Outcome::NothingHeard)) => Some("Nothing was heard. Try again, a little closer to the microphone.".into()),
        (false, Some(Outcome::Failed(why))) => Some(format!("That try could not be scored: {why}")),
        (false, None) => None,
    };
    if let Some(said) = said {
        add(&prose(mtm, &said, 15.0, false), 6.0);
    }
    // The same sounds as under the headword, marked as this try came out; the line above
    // names them in words, for a reader who cannot see the marks.
    if let (false, Some(Outcome::Scored(attempt))) = (recording, &attempt) {
        let (sounds, marks) = report_model::attempt_sounds(attempt);
        add(&sounds_line(mtm, &sounds, &marks, 16.0), 12.0);
    }

    // A part of the page: its label, a line under it, then what it holds.
    let part = |title: &str| {
        if let Some(above) = views.page.arrangedSubviews().lastObject() {
            views.page.setCustomSpacing_afterView(26.0, &above);
        }
        add(&heading(mtm, title), 5.0);
        add_wide(&rule(mtm), 12.0);
    };
    for section in &page.sections {
        part(&section.heading);
        if let Some(lead) = &section.lead {
            let lead = prose(mtm, lead, 17.0, false);
            // SAFETY: a constant of AppKit.
            lead.setFont(Some(&serif(17.0, unsafe { NSFontWeightSemibold }, false)));
            add(&lead, 4.0);
        }
        if let Some(chart) = &section.chart {
            let chart = ChartView::new(mtm, chart.clone());
            chart.setTranslatesAutoresizingMaskIntoConstraints(false);
            activate(&[chart.heightAnchor().constraintEqualToConstant(chart::HEIGHT)]);
            add_wide(&chart, 8.0);
        }
        if !section.text.is_empty() {
            add(&prose(mtm, &section.text, 16.0, false), 10.0);
        }
    }

    if !page.sentences.is_empty() {
        part("Where you said it");
        for (index, sentence) in page.sentences.iter().enumerate() {
            let play = play_button(mtm, &controller, sel!(hearMine:), "Play the sentence as you said it");
            play.setTag(index as NSInteger);
            let words = NSStackView::new(mtm);
            words.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
            words.setAlignment(NSLayoutAttribute::Leading);
            words.setSpacing(3.0);
            // A person's own sentence, set as a dictionary sets its examples.
            words.addArrangedSubview(&prose(mtm, &sentence.text, 16.0, true));
            words.addArrangedSubview(&text(mtm, &sentence.source, 11.0, true));
            add(&row_of(mtm, &[&**play as &NSView, &**words as &NSView], 10.0, NSLayoutAttribute::Top), 14.0);
        }
    }
}

/// Brings the foot of the list up to date: what is waiting, or going on.
fn show_foot() {
    let Some((views, _)) = views() else { return };
    let shown = with_state(|state| {
        let waiting = state.db.as_ref().map_or(0, |db| engines::waiting(db, &state.settings));
        report_model::footer(&state.work, engines::missing(&state.settings), waiting, state.problem.as_deref())
    });
    let Some((line, action)) = shown else { return };
    views.foot.setStringValue(&ns(&line));
    views.foot.setHidden(line.is_empty());
    views.action.setHidden(action.is_none());
    if let Some(title) = action {
        views.action.setTitle(&ns(title));
    }
}

/// Reads the report of `date` (the newest day when `None` or gone) and shows it.
fn load(mtm: MainThreadMarker, date: Option<String>) {
    let Some((views, _)) = views() else { return };
    let shown = with_state(|state| {
        let scorer = state.settings.scorer.id();
        state.dates = state.db.as_ref().and_then(|db| db.scored_dates(scorer).ok()).unwrap_or_default();
        let date = date.filter(|date| state.dates.contains(date)).or_else(|| state.dates.first().cloned());
        state.report = match (&state.db, &date) {
            (Some(db), Some(date)) => report::load(db, date, &state.settings).ok(),
            _ => None,
        };
        let today = local_date(now_ms());
        state.standing = state.db.as_ref().and_then(|db| history::load(db, &state.settings, &today).ok());
        let limit = state.settings.report_words as usize;
        state.again =
            state.standing.as_ref().map(|standing| report_model::again(state.report.as_ref(), standing, limit)).unwrap_or_default();
        let progress = state.standing.as_ref().is_some_and(|standing| !standing.days.is_empty());
        state.rows = report_model::rows(state.report.as_ref(), progress, state.again.len(), limit);
        state.selected = report_model::first_choice(&state.rows);
        state.attempt = None;
        state.recording = None;
        let titles: Vec<String> = state.dates.iter().map(|date| report_model::day_title(date, &today)).collect();
        let chosen = date.and_then(|date| state.dates.iter().position(|d| *d == date)).unwrap_or(0);
        let subtitle = report_model::subtitle(state.report.as_ref(), state.settings.scorer);
        (titles, chosen, state.selected, state.settings.report_words, state.rows.is_empty(), subtitle)
    });
    let Some((titles, chosen, selected, words, empty, subtitle)) = shown else { return };
    views.window.setSubtitle(&ns(&subtitle));

    views.days.removeAllItems();
    for title in &titles {
        views.days.addItemWithTitle(&ns(title));
    }
    views.days.setEnabled(titles.len() > 1);
    views.days.setHidden(titles.is_empty());
    views.limit.setHidden(titles.is_empty());
    if !titles.is_empty() {
        views.days.selectItemAtIndex(chosen as NSInteger);
    }
    views.limit.selectItemAtIndex(if words >= 20 { 1 } else { 0 });

    views.table.reloadData();
    if !empty {
        views.table.selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(selected), false);
    }
    show_page(mtm);
    show_foot();
}

/// Starts or stops a practice try of the page's word.
fn practise(mtm: MainThreadMarker) {
    let started = with_state(|state| {
        if state.recording.take().is_some() {
            return None;
        }
        let word = state.page.practice.clone()?;
        state.player.stop();
        if !engines::scorer_installed(state.settings.scorer, &state.settings) {
            let why = format!("{} is not installed", state.settings.scorer.name());
            state.attempt = Some((word, Outcome::Failed(why)));
            return None;
        }
        let said = word.clone();
        state.attempt = None;
        state.recording = Some(practice::start(
            word,
            state.settings.input_device.clone(),
            state.paths.clone(),
            engines::judge(&state.settings),
            state.engine.clone(),
            move |outcome| {
                DispatchQueue::main().exec_async(move || {
                    with_state(|state| {
                        state.recording = None;
                        state.attempt = Some((said, outcome));
                        // The try is in the history now: the word's page and the progress
                        // page count it.
                        let today = local_date(now_ms());
                        if let Some(standing) = state.db.as_ref().and_then(|db| history::load(db, &state.settings, &today).ok()) {
                            state.standing = Some(standing);
                        }
                    });
                    if let Some(mtm) = MainThreadMarker::new() {
                        show_page(mtm);
                    }
                });
            },
        ));
        Some(())
    });
    if started.is_some() {
        show_page(mtm);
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

fn score_now(_mtm: MainThreadMarker) {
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
            let date = with_state(|state| {
                state.problem = result.err();
                state.report.as_ref().map(|report| report.date.clone())
            })
            .flatten();
            load(mtm, date);
        },
    );
}

fn install(_mtm: MainThreadMarker) {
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

/// Another scoring engine was chosen in Settings: the open window shows that engine's days
/// and words, and its practice goes to that engine.
pub fn set_scorer(mtm: MainThreadMarker, scorer: ScorerKind) {
    let changed = with_state(|state| {
        if state.settings.scorer == scorer {
            return false;
        }
        state.settings.scorer = scorer;
        // The process that is running is the other engine's, and so is the last try.
        *state.engine.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
        state.recording = None;
        state.attempt = None;
        state.problem = None;
        true
    });
    if changed == Some(true) {
        load(mtm, None);
    }
}

/// A setting the report shows by was changed elsewhere (the goal, whether a history is
/// kept), or the history itself was (it was cleared): an open report is read again.
pub fn settings_changed(mtm: MainThreadMarker, settings: &Settings) {
    let date = with_state(|state| {
        state.settings.daily_goal = settings.daily_goal;
        state.settings.keep_history = settings.keep_history;
        state.settings.history_copy = settings.history_copy;
        state.report.as_ref().map(|report| report.date.clone())
    });
    // `None`: no report window is open.
    if let Some(date) = date {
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
        Some(_) => {
            let date = with_state(|state| state.report.as_ref().map(|report| report.date.clone())).flatten();
            load(mtm, date);
        }
        None => open(mtm, save),
    }
    let Some((views, _)) = views() else { return };
    #[allow(deprecated)] // An accessory app is not brought forward by the cooperative call.
    NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
    views.window.makeKeyAndOrderFront(None);
}

/// The window as a PNG, without showing it, on `row` of its list (the row a day opens on
/// when `None`): for looking at it from a terminal (`school-of-voice window`). Off screen
/// there is nothing behind the sidebar for its material to work on, so the chosen row is
/// drawn as a black bar; on screen it is the system's grey.
pub fn picture(mtm: MainThreadMarker, row: Option<usize>) -> Option<Vec<u8>> {
    open(mtm, Box::new(|_| {}));
    let (views, _) = views()?;
    if let Some(row) = row {
        views.table.selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(row), false);
    }
    // The window's frame view: the title bar and the background, with the content in it.
    let content = views.window.contentView()?;
    // SAFETY: the content view is in a window, whose frame view is its superview.
    let frame = unsafe { content.superview() }.unwrap_or(content);
    frame.layoutSubtreeIfNeeded();
    let bounds = frame.bounds();
    let rep = frame.bitmapImageRepForCachingDisplayInRect(bounds)?;
    frame.cacheDisplayInRect_toBitmapImageRep(bounds, &rep);
    // SAFETY: PNG takes no properties; an empty dictionary is valid.
    let data = unsafe { rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) }?;
    Some(data.to_vec())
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

    // The list, in the sidebar's own style.
    let table = NSTableView::new(mtm);
    let column = NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), &ns("word"));
    table.addTableColumn(&column);
    table.setHeaderView(None);
    table.setStyle(NSTableViewStyle::SourceList);
    table.setRowHeight(28.0);
    table.setFloatsGroupRows(false);
    table.setAllowsEmptySelection(false);
    table.setAccessibilityLabel(Some(&ns("Words and sounds to work on")));
    // SAFETY: the controller outlives the table (both live in OPEN).
    unsafe {
        table.setDataSource(Some(ProtocolObject::from_ref(&*controller)));
        table.setDelegate(Some(ProtocolObject::from_ref(&*controller)));
    }
    let list = NSScrollView::new(mtm);
    list.setDocumentView(Some(&table));
    list.setHasVerticalScroller(true);
    list.setAutohidesScrollers(true);
    list.setDrawsBackground(false);

    // The day and how many words: in the toolbar, where a window's choices of what to show go.
    let popup = |action: Sel, spoken: &str| {
        let popup = NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), NSRect::ZERO, false);
        popup.setBezelStyle(NSBezelStyle::Toolbar);
        // SAFETY: the controller implements the action and outlives the control.
        unsafe {
            popup.setTarget(target(&controller));
            popup.setAction(Some(action));
        }
        popup.setAccessibilityLabel(Some(&ns(spoken)));
        popup
    };
    let days = popup(sel!(dayChanged:), "Day");
    let limit = popup(sel!(limitChanged:), "How many words to list");
    limit.addItemWithTitle(&ns("Top 10"));
    limit.addItemWithTitle(&ns("Top 20"));

    // What is waiting or going on, at the foot of the sidebar; it takes no room while
    // there is nothing to say.
    let foot = text(mtm, "", 11.0, true);
    foot.setSelectable(false);
    let action = button(mtm, &controller, "Score Now", None, sel!(footAction:), "Score the clips that are waiting");
    let below = NSStackView::new(mtm);
    below.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    below.setAlignment(NSLayoutAttribute::Leading);
    below.setSpacing(8.0);
    below.addArrangedSubview(&foot);
    below.addArrangedSubview(&action);

    let sidebar = NSView::new(mtm);
    for view in [&**list as &NSView, &**below as &NSView] {
        view.setTranslatesAutoresizingMaskIntoConstraints(false);
        sidebar.addSubview(view);
    }
    let under_bar = sidebar.safeAreaLayoutGuide();
    activate(&[
        list.topAnchor().constraintEqualToAnchor(&under_bar.topAnchor()),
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
    side.setMinimumThickness(190.0);
    side.setMaximumThickness(340.0);
    side.setCanCollapse(false);
    split.addSplitViewItem(&side);
    split.addSplitViewItem(&NSSplitViewItem::splitViewItemWithViewController(&holder(&content)));
    window.setContentViewController(Some(&split));

    PICKERS.with(|pickers| *pickers.borrow_mut() = Some((days.clone(), limit.clone())));
    let toolbar = NSToolbar::initWithIdentifier(NSToolbar::alloc(mtm), &ns("SchoolOfVoiceReport"));
    toolbar.setDelegate(Some(ProtocolObject::from_ref(&*controller)));
    toolbar.setAllowsUserCustomization(false);
    toolbar.setAutosavesConfiguration(false);
    toolbar.setDisplayMode(objc2_app_kit::NSToolbarDisplayMode::IconOnly);
    window.setToolbar(Some(&toolbar));
    window.setToolbarStyle(NSWindowToolbarStyle::Unified);
    PICKERS.with(|pickers| pickers.borrow_mut().take());

    // A content view controller sizes the window to what it holds: the size is set after it.
    window.setContentSize(NSSize::new(940.0, 620.0));
    window.setContentMinSize(NSSize::new(680.0, 420.0));
    split.splitView().setPosition_ofDividerAtIndex(SIDEBAR, 0);
    window.center();
    window.setFrameAutosaveName(&ns("Report"));
    split.splitView().setAutosaveName(Some(&ns("ReportSidebar")));

    let paths = DataPaths::new(data_dir());
    let db = Db::open(&paths.db()).ok();
    let settings = db.as_ref().and_then(|db| db.load_settings().ok()).unwrap_or_default();
    let views = Views { window: window.clone(), table, days, limit, page, foot, action };
    let state = State {
        paths,
        db,
        settings,
        save,
        dates: Vec::new(),
        standing: None,
        again: Vec::new(),
        report: None,
        rows: Vec::new(),
        selected: 0,
        page: Page::default(),
        work: Work::Idle,
        problem: None,
        player: Player::new(),
        recording: None,
        attempt: None,
        engine: Arc::new(Mutex::new(None)),
    };
    OPEN.with(|open| *open.borrow_mut() = Some(Open { views, state, controller }));

    load(mtm, None);
}
