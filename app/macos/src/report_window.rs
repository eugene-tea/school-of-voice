//! The report window, in the manner of the Dictionary app: a list of words on the left, the
//! page of the chosen one on the right.
//!
//! The list is the day, then the words to work on under their levels, then the sounds that
//! are habits. A word's page says what to work on in it and how the sound is made, plays
//! the word as the Mac says it and as the person said it, and takes a practice try. What
//! the pages say is decided in `report_model.rs`; this file lays it out and plays it.
//!
//! Standard controls, system fonts and system colours only. Main thread only.

use std::cell::RefCell;
use std::sync::{Arc, Mutex};

use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject, Sel};
use objc2::{AnyThread, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSApplication, NSBackingStoreType, NSBitmapImageFileType, NSBox, NSBoxType, NSButton,
    NSCellImagePosition, NSColor,
    NSControl, NSControlTextEditingDelegate, NSFont, NSFontAttributeName, NSFontDescriptorSystemDesignSerif, NSFontWeightRegular,
    NSFontWeightSemibold, NSImage, NSLayoutAttribute, NSLayoutConstraint, NSPopUpButton, NSScrollView, NSStackView,
    NSTableCellView, NSTableColumn, NSTableView, NSTableViewDataSource, NSTableViewDelegate, NSTableViewStyle,
    NSTextField, NSUnderlineStyleAttributeName, NSUserInterfaceLayoutOrientation, NSView, NSWindow, NSWindowDelegate,
    NSWindowStyleMask,
};
use objc2_foundation::{
    MainThreadMarker, NSArray, NSDictionary, NSEdgeInsets, NSIndexSet, NSInteger, NSMutableAttributedString, NSNotification, NSNumber,
    NSObject, NSObjectProtocol, NSPoint, NSRange, NSRect, NSSize, NSString,
};
use sov_core::nightly::Progress;
use sov_core::paths::local_date;
use sov_core::report::{self, Report};
use sov_core::engine::ScorerKind;
use sov_core::{DataPaths, Db, Settings, audio, now_ms};
use sov_platform_macos::data_dir;

use crate::engines;
use crate::names::app_name;
use crate::practice::{self, Outcome, Recording, SharedEngine};
use crate::report_model::{self, Page, Row, Work};
use crate::sound::{self, Player};

const SIDEBAR: f64 = 250.0;
const MARGIN: f64 = 24.0;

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

    // SAFETY: the method implemented has the signature the protocol declares.
    unsafe impl NSWindowDelegate for Controller {
        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, _notification: &NSNotification) {
            // Sound stops with the window; the window itself is let go once AppKit is done
            // closing it.
            with_state(|state| {
                state.recording = None;
                state.player.stop();
            });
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
        Some((kind, report_model::row_title(state.report.as_ref()?, kind)))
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

/// A line of the list. A heading is small and grey; a word is in the list's own font.
fn row_view(mtm: MainThreadMarker, kind: Row, title: &str) -> Retained<NSView> {
    let cell = NSTableCellView::new(mtm);
    let label = if kind.is_heading() {
        let label = NSTextField::labelWithString(&ns(&title.to_uppercase()), mtm);
        label.setFont(Some(&NSFont::systemFontOfSize_weight(11.0, unsafe { NSFontWeightSemibold })));
        label.setTextColor(Some(&NSColor::secondaryLabelColor()));
        label
    } else {
        let label = NSTextField::labelWithString(&ns(title), mtm);
        label.setFont(Some(&NSFont::systemFontOfSize(13.0)));
        label
    };
    label.setLineBreakMode(objc2_app_kit::NSLineBreakMode::ByTruncatingTail);
    label.setTranslatesAutoresizingMaskIntoConstraints(false);
    cell.addSubview(&label);
    // SAFETY: the label is a subview of the cell, which keeps it.
    unsafe { cell.setTextField(Some(&label)) };
    activate(&[
        label.leadingAnchor().constraintEqualToAnchor_constant(&cell.leadingAnchor(), 4.0),
        label.trailingAnchor().constraintLessThanOrEqualToAnchor_constant(&cell.trailingAnchor(), -4.0),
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

fn heading(mtm: MainThreadMarker, text: &str) -> Retained<NSTextField> {
    let label = NSTextField::labelWithString(&ns(&text.to_uppercase()), mtm);
    label.setFont(Some(&NSFont::systemFontOfSize_weight(11.0, unsafe { NSFontWeightSemibold })));
    label.setTextColor(Some(&NSColor::secondaryLabelColor()));
    label
}

fn text(mtm: MainThreadMarker, text: &str, size: f64, secondary: bool) -> Retained<NSTextField> {
    let label = NSTextField::wrappingLabelWithString(&ns(text), mtm);
    label.setFont(Some(&NSFont::systemFontOfSize(size)));
    label.setSelectable(true);
    if secondary {
        label.setTextColor(Some(&NSColor::secondaryLabelColor()));
    }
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

/// The headword, in the system's serif face, as a dictionary sets it.
fn headword(mtm: MainThreadMarker, title: &str) -> Retained<NSTextField> {
    let label = NSTextField::wrappingLabelWithString(&ns(title), mtm);
    let plain = NSFont::systemFontOfSize_weight(30.0, unsafe { NSFontWeightSemibold });
    // SAFETY: a constant of AppKit.
    let serif = plain
        .fontDescriptor()
        .fontDescriptorWithDesign(unsafe { NSFontDescriptorSystemDesignSerif })
        .and_then(|descriptor| NSFont::fontWithDescriptor_size(&descriptor, 30.0));
    label.setFont(Some(&serif.unwrap_or(plain)));
    label.setSelectable(true);
    label
}

/// The word's sounds, with the one to work on heavier and underlined (not by colour alone).
fn sounds_line(mtm: MainThreadMarker, text: &str, marks: &[(usize, usize)], size: f64) -> Retained<NSTextField> {
    let string = NSMutableAttributedString::initWithString(NSMutableAttributedString::alloc(), &ns(text));
    let whole = NSRange::new(0, string.length());
    let regular = NSFont::systemFontOfSize_weight(size, unsafe { NSFontWeightRegular });
    // SAFETY: the attribute names are AppKit's, each value is of the class its name takes,
    // and the ranges are inside the string.
    unsafe {
        string.addAttribute_value_range(NSFontAttributeName, &regular, whole);
        for (start, length) in marks.iter().copied().filter(|(start, length)| start + length <= whole.length) {
            let range = NSRange::new(start, length);
            string.addAttribute_value_range(NSFontAttributeName, &NSFont::boldSystemFontOfSize(size), range);
            string.addAttribute_value_range(NSUnderlineStyleAttributeName, &NSNumber::new_isize(1), range);
        }
    }
    let label = NSTextField::labelWithAttributedString(&string, mtm);
    label.setTextColor(Some(&NSColor::secondaryLabelColor()));
    label.setSelectable(true);
    label
}

/// Fills the page on the right from the state.
fn show_page(mtm: MainThreadMarker) {
    let Some((views, controller)) = views() else { return };
    let shown = with_state(|state| {
        state.page = match (&state.report, state.rows.get(state.selected)) {
            (Some(report), Some(Row::Word(index))) => match report.focus.get(*index) {
                Some(word) => {
                    let db = state.db.as_ref();
                    report_model::word_page(
                        word,
                        |clip| db.and_then(|db| db.transcript(clip).ok().flatten()),
                        app_name,
                        crate::app::clock,
                    )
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
        // No wider than the page, so that text wraps instead of running off its edge.
        activate(&[view
            .widthAnchor()
            .constraintLessThanOrEqualToAnchor_constant(&views.page.widthAnchor(), -2.0 * (MARGIN + 4.0))]);
    };

    add(&headword(mtm, &page.title), 2.0);
    if let Some((sounds, marks)) = &page.sounds {
        add(&sounds_line(mtm, sounds, marks, 17.0), 10.0);
    }
    add(&text(mtm, &page.summary, 13.0, true), 16.0);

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
        let buttons: Vec<&NSView> = buttons.iter().map(|button| &***button as &NSView).collect();
        add(&row_of(mtm, &buttons, 8.0, NSLayoutAttribute::CenterY), 12.0);
    }
    let said = match (recording, &attempt) {
        (true, _) => Some("Listening… say the word.".to_owned()),
        (false, Some(Outcome::Scored(attempt))) => Some(report_model::attempt_text(attempt)),
        (false, Some(Outcome::NothingHeard)) => Some("Nothing was heard. Try again, a little closer to the microphone.".into()),
        (false, Some(Outcome::Failed(why))) => Some(format!("That try could not be scored: {why}")),
        (false, None) => None,
    };
    if let Some(said) = said {
        add(&text(mtm, &said, 13.0, false), 4.0);
    }
    // The same sounds as under the headword, marked as this try came out; the line above
    // names them in words, for a reader who cannot see the marks.
    if let (false, Some(Outcome::Scored(attempt))) = (recording, &attempt) {
        let (sounds, marks) = report_model::attempt_sounds(attempt);
        add(&sounds_line(mtm, &sounds, &marks, 14.0), 12.0);
    }

    for section in &page.sections {
        let first = views.page.arrangedSubviews().lastObject();
        if let Some(above) = first {
            views.page.setCustomSpacing_afterView(20.0, &above);
        }
        add(&heading(mtm, &section.heading), 5.0);
        if let Some(lead) = &section.lead {
            let lead = text(mtm, lead, 15.0, false);
            lead.setFont(Some(&NSFont::systemFontOfSize_weight(15.0, unsafe { NSFontWeightSemibold })));
            add(&lead, 3.0);
        }
        add(&text(mtm, &section.text, 14.0, false), 10.0);
    }

    if !page.sentences.is_empty() {
        if let Some(above) = views.page.arrangedSubviews().lastObject() {
            views.page.setCustomSpacing_afterView(20.0, &above);
        }
        add(&heading(mtm, "Where you said it"), 6.0);
        for (index, sentence) in page.sentences.iter().enumerate() {
            let play = button(mtm, &controller, "", Some("play.fill"), sel!(hearMine:), "Play the sentence as you said it");
            play.setTag(index as NSInteger);
            let words = NSStackView::new(mtm);
            words.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
            words.setAlignment(NSLayoutAttribute::Leading);
            words.setSpacing(2.0);
            words.addArrangedSubview(&text(mtm, &format!("“{}”", sentence.text), 14.0, false));
            words.addArrangedSubview(&text(mtm, &sentence.source, 11.0, true));
            add(&row_of(mtm, &[&**play as &NSView, &**words as &NSView], 10.0, NSLayoutAttribute::Top), 10.0);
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
        state.rows = state
            .report
            .as_ref()
            .map(|report| report_model::rows(report, state.settings.report_words as usize))
            .unwrap_or_default();
        state.selected = report_model::first_choice(&state.rows);
        state.attempt = None;
        state.recording = None;
        let today = local_date(now_ms());
        let titles: Vec<String> = state.dates.iter().map(|date| report_model::day_title(date, &today)).collect();
        let chosen = date.and_then(|date| state.dates.iter().position(|d| *d == date)).unwrap_or(0);
        (titles, chosen, state.selected, state.settings.report_words, state.rows.is_empty())
    });
    let Some((titles, chosen, selected, words, empty)) = shown else { return };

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
/// when `None`): for looking at it from a terminal (`school-of-voice window`).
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
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(860.0, 560.0)),
            NSWindowStyleMask::Titled
                | NSWindowStyleMask::Closable
                | NSWindowStyleMask::Miniaturizable
                | NSWindowStyleMask::Resizable,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    // SAFETY: the window is owned by OPEN until closed; AppKit must not release it on close.
    unsafe { window.setReleasedWhenClosed(false) };
    window.setTitle(&ns("School of Voice"));
    window.setContentMinSize(NSSize::new(640.0, 400.0));
    window.setTabbingMode(objc2_app_kit::NSWindowTabbingMode::Disallowed);
    // The words on it are a person's own: it never reopens by itself.
    window.setRestorable(false);
    window.setDelegate(Some(ProtocolObject::from_ref(&*controller)));
    window.center();
    window.setFrameAutosaveName(&ns("Report"));

    // The list.
    let table = NSTableView::new(mtm);
    let column = NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), &ns("word"));
    table.addTableColumn(&column);
    table.setHeaderView(None);
    table.setStyle(NSTableViewStyle::Inset);
    table.setRowHeight(24.0);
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

    let popup = |action: Sel, spoken: &str| {
        let popup = NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), NSRect::ZERO, false);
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

    let foot = text(mtm, "", 11.0, true);
    foot.setSelectable(false);
    let action = button(mtm, &controller, "Score Now", None, sel!(footAction:), "Score the clips that are waiting");

    let sidebar = NSStackView::new(mtm);
    sidebar.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    sidebar.setAlignment(NSLayoutAttribute::Leading);
    sidebar.setSpacing(8.0);
    sidebar.setEdgeInsets(NSEdgeInsets { top: 12.0, left: 10.0, bottom: 12.0, right: 10.0 });
    let pickers = row_of(mtm, &[&**days as &NSView, &**limit as &NSView], 6.0, NSLayoutAttribute::CenterY);
    for view in [&**pickers as &NSView, &**list as &NSView, &**foot as &NSView, &**action as &NSView] {
        sidebar.addArrangedSubview(view);
    }

    // The page.
    let page = NSStackView::new(mtm);
    page.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    page.setAlignment(NSLayoutAttribute::Leading);
    page.setEdgeInsets(NSEdgeInsets { top: MARGIN, left: MARGIN + 4.0, bottom: MARGIN, right: MARGIN + 4.0 });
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

    let line = NSBox::new(mtm);
    line.setBoxType(NSBoxType::Separator);

    let content = NSView::new(mtm);
    for view in [&**sidebar as &NSView, &**line as &NSView, &**scroll as &NSView] {
        view.setTranslatesAutoresizingMaskIntoConstraints(false);
        content.addSubview(view);
    }
    for view in [&**page as &NSView, &**document as &NSView] {
        view.setTranslatesAutoresizingMaskIntoConstraints(false);
    }
    let clip = scroll.contentView();
    activate(&[
        sidebar.leadingAnchor().constraintEqualToAnchor(&content.leadingAnchor()),
        sidebar.topAnchor().constraintEqualToAnchor(&content.topAnchor()),
        sidebar.bottomAnchor().constraintEqualToAnchor(&content.bottomAnchor()),
        sidebar.widthAnchor().constraintEqualToConstant(SIDEBAR),
        list.widthAnchor().constraintEqualToConstant(SIDEBAR - 20.0),
        foot.widthAnchor().constraintLessThanOrEqualToConstant(SIDEBAR - 20.0),
        line.leadingAnchor().constraintEqualToAnchor(&sidebar.trailingAnchor()),
        line.topAnchor().constraintEqualToAnchor(&content.topAnchor()),
        line.bottomAnchor().constraintEqualToAnchor(&content.bottomAnchor()),
        line.widthAnchor().constraintEqualToConstant(1.0),
        scroll.leadingAnchor().constraintEqualToAnchor(&line.trailingAnchor()),
        scroll.trailingAnchor().constraintEqualToAnchor(&content.trailingAnchor()),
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
    window.setContentView(Some(&content));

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
