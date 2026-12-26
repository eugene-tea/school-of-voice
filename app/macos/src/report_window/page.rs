//! A page, laid out in the window's column as a dictionary sets an entry: the headword
//! with its sounds, the summary, the buttons, room for a practice try's result, then each
//! part under its label. What it says is a `Page` of `report_model.rs`; nothing is decided
//! here.

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{Bool, ProtocolObject};
use objc2::{AnyThread, MainThreadOnly, Message, sel};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityCustomAction, NSBorderType, NSBox, NSBoxType, NSButton, NSClickGestureRecognizer, NSColor, NSFont, NSFontAttributeName, NSFontWeightBold, NSFontWeightMedium,
    NSFontWeightRegular, NSFontWeightSemibold, NSGridCellPlacement, NSGridView, NSImage, NSImageSymbolConfiguration, NSImageView, NSLayoutAttribute,
    NSLineBreakMode, NSMenuItem, NSPopUpButton, NSSegmentedControl, NSStackView, NSTextAlignment, NSTextField, NSTextInputClient, NSTextView, NSUserInterfaceLayoutOrientation,
    NSView,
};
use objc2_foundation::{MainThreadMarker, NSArray, NSInteger, NSMutableAttributedString, NSRange};
use sov_core::paths::local_time;
use sov_core::trend::{Span, WordRank};
use sov_core::{UnixMillis, history};

use crate::chart::{self, ChartView};
use crate::dates::{self, Form};
use crate::practice::Outcome;
use crate::report_model::{
    self, Empty, Glossary, Page, ReadState, Section, Setup, Sources, Speak, Speech, Spot, StepKind, Unrecorded, WordRow, WordsPart,
};

use super::Controller;
use super::row::{OpenRow, Plate};
use super::parts::{
    ROUND, Round, SCALE, accented, activate, button, choice, column_of, headword, heading, hide_from_voiceover, ns, pair, practised_mark, prose, read_line,
    round_button, row_of, rule, said_line, sentence_line, serif, set_read, sounds_line, target, text,
};

/// The room kept between the page's column and the edges of the page.
pub(super) const MARGIN: f64 = 30.0;
/// How wide the sentence of an empty place runs: three lines at most, as a caption.
const EMPTY_WIDTH: f64 = 400.0;
/// How wide the lines of the first report's setup are, each with a control at its end.
const SETUP_WIDTH: f64 = 460.0;

/// How wide the page's column is beside the widest sidebar, in the widest window: the
/// column is as wide as the page has room for, and the window stops where a line of text
/// would get too long to read back from.
pub(super) const COLUMN: f64 = 680.0;

/// What a page is laid out from: what it says, and what the window knows beside that.
pub(super) struct Shown {
    pub(super) page: Page,
    /// Whether the page's word is bookmarked; `None` on a page that is no word's.
    pub(super) marked: Option<bool>,
    /// Where on the page the microphone is open for a try, and where a try's result is on
    /// its way to.
    pub(super) recording: Option<Spot>,
    pub(super) awaited: Option<Spot>,
    /// The last try of the page's word that has its result, and where it was made.
    pub(super) attempt: Option<(Spot, Outcome)>,
    /// The best try kept of the page's word: its rating, and when it was made.
    pub(super) best: Option<(f64, UnixMillis)>,
    /// How much larger than it comes the page's text is set.
    pub(super) scale: f64,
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
        // No wider than the page, so that text wraps instead of running off its edge.
        activate(&[view.widthAnchor().constraintLessThanOrEqualToAnchor_constant(&self.stack.widthAnchor(), -2.0 * MARGIN)]);
    }

    /// The same, as wide as the column: for a line under a heading.
    fn add_wide(&self, view: &NSView, space_after: f64) {
        self.add(view, space_after);
        let wide = view.widthAnchor().constraintEqualToAnchor_constant(&self.stack.widthAnchor(), -2.0 * MARGIN);
        wide.setPriority(700.0);
        activate(&[wide]);
    }

    /// The same, as wide as the column up to `most`: for the lines of a list, whose word
    /// and whose number are read together and drift apart in a wide window.
    fn add_within(&self, view: &NSView, space_after: f64, most: f64) {
        self.add(view, space_after);
        // `most` wide where the page has the room, and no wider. The wish is a weak one:
        // just over what a row keeps to its own content with, and under what the sidebar
        // keeps its width with. A strong wish to be as wide as the page, beside a width it
        // may not pass, holds the page itself to that width, and a window made wider then
        // has only the sidebar to give its room to.
        let wide = view.widthAnchor().constraintEqualToConstant(most);
        wide.setPriority(255.0);
        activate(&[view.widthAnchor().constraintLessThanOrEqualToConstant(most), wide]);
    }

    /// Sets what was added last `space` from what comes next.
    fn space(&self, space: f64) {
        if let Some(above) = self.stack.arrangedSubviews().lastObject() {
            self.stack.setCustomSpacing_afterView(space, &above);
        }
    }

    /// A part of the page: its label, a line under it, then what it holds.
    fn part(&self, title: &str) {
        self.space(40.0);
        self.add(&heading(self.mtm, title), 5.0);
        self.add_wide(&rule(self.mtm), 12.0);
    }
}

/// Lays `shown` out in the page's column, in place of what was there.
pub(super) fn lay_out(mtm: MainThreadMarker, stack: &NSStackView, controller: &Controller, shown: &Shown) {
    // A text being typed on the page keeps the keyboard, and its place in the text, when
    // the page is laid out again under the person.
    let typing = READING.with(|reading| {
        let reading = reading.borrow();
        let area = reading.area.as_ref()?;
        let first = area.window()?.firstResponder()?;
        std::ptr::eq(Retained::as_ptr(&first).cast::<NSTextView>(), Retained::as_ptr(area)).then(|| area.selectedRange())
    });
    READING.with(|reading| *reading.borrow_mut() = Reading::default());
    lay_out_page(mtm, stack, controller, shown);
    if let Some(range) = typing {
        READING.with(|reading| {
            let reading = reading.borrow();
            let Some((area, window)) = reading.area.as_ref().and_then(|area| Some((area, area.window()?))) else { return };
            if area.isEditable() && window.makeFirstResponder(Some(area)) {
                let long = area.string().length();
                area.setSelectedRange(NSRange::new(range.location.min(long), 0));
            }
        });
    }
}

fn lay_out_page(mtm: MainThreadMarker, stack: &NSStackView, controller: &Controller, shown: &Shown) {
    let old = stack.arrangedSubviews().to_vec();
    for view in &old {
        stack.removeArrangedSubview(view);
        view.removeFromSuperview();
    }
    // The button that asked for this page is among them, and is still sending its action.
    crate::form::release_later(old);
    // What stood in the column's margin beside one of them (the mark of a sentence to
    // read) goes with them.
    for view in stack.subviews().to_vec() {
        view.removeFromSuperview();
    }

    SCALE.set(shown.scale);
    let column = Column { mtm, stack, controller };
    let page = &shown.page;
    if let Some(empty) = &page.empty {
        empty_part(mtm, stack, controller, empty, page.setup.as_ref());
        SCALE.set(1.0);
        return;
    }
    title_line(&column, page, shown.marked);
    if !page.summary.is_empty() {
        column.add(&text(mtm, &page.summary, 13.0, true), 18.0);
    }
    if let Some(speech) = &page.speech {
        speech_part(&column, speech);
    }
    if let Some(glossary) = &page.glossary {
        glossary_part(&column, glossary);
    }
    if let Some(words) = &page.words {
        words_part(&column, words);
    }
    // A word's speech over the weeks comes first; what there is to say of it, the word
    // and the sentences it was said in, comes under that; how its sound is made is read
    // once, and is last.
    if let Some(history) = &page.history {
        section_part(&column, history, 0);
    }
    if page.practice.is_some() {
        say_part(&column, shown);
    }
    // A word a part lists is opened by its place among all that the parts list.
    let mut listed = 0;
    for section in &page.sections {
        section_part(&column, section, listed);
        listed += section.words.len();
    }
    if let Some(sources) = &page.sources {
        sources_part(&column, sources);
    }
    if !page.unrecorded.is_empty() {
        unrecorded_part(&column, &page.unrecorded);
    }
    if let Some(speak) = &page.speak {
        speak_part(&column, page, speak);
    } else if page.practice.is_none() && !page.sentences.is_empty() {
        sentences_part(&column, page);
    }
    SCALE.set(1.0);
}

/// The apps the speech came from, as a table: each with its icon, its name, how long the
/// person spoke in it and in how many clips, the columns in line. A row is read as one.
fn sources_part(column: &Column, sources: &Sources) {
    let mtm = column.mtm;
    column.part("Where it came from");
    let grid = NSGridView::new(mtm);
    grid.setRowSpacing(8.0);
    grid.setColumnSpacing(18.0);
    for source in &sources.rows {
        let icon = source.bundle_id.as_deref().and_then(crate::apps::icon_of).or_else(crate::apps::no_icon);
        let icon = match icon {
            Some(image) => NSImageView::imageViewWithImage(&image, mtm),
            None => NSImageView::new(mtm),
        };
        let side = 20.0 * SCALE.get();
        activate(&[icon.widthAnchor().constraintEqualToConstant(side), icon.heightAnchor().constraintEqualToConstant(side)]);
        hide_from_voiceover(&icon);
        // One line each: a cell of a table is not a paragraph to wrap.
        let cell = |words: &str, size: f64, secondary: bool| {
            let label = NSTextField::labelWithString(&ns(words), mtm);
            label.setFont(Some(&NSFont::systemFontOfSize(size * SCALE.get())));
            if secondary {
                label.setTextColor(Some(&NSColor::secondaryLabelColor()));
            }
            label
        };
        let name = cell(&source.name, 13.0, false);
        name.setAccessibilityLabel(Some(&ns(&source.spoken)));
        let kind = cell(if source.meeting { "Meetings" } else { "" }, 12.0, true);
        let time = cell(&source.time, 13.0, false);
        // SAFETY: a constant of AppKit.
        time.setFont(Some(&NSFont::monospacedDigitSystemFontOfSize_weight(13.0 * SCALE.get(), unsafe { NSFontWeightRegular })));
        let clips = cell(&source.clips, 12.0, true);
        for said_with_the_name in [&kind, &time, &clips] {
            hide_from_voiceover(said_with_the_name);
        }
        let named = row_of(mtm, &[&**name as &NSView, &**kind as &NSView], 8.0, NSLayoutAttribute::FirstBaseline);
        let cells: [&NSView; 4] = [&icon, &named, &time, &clips];
        let row = grid.addRowWithViews(&NSArray::from_slice(&cells));
        row.setYPlacement(NSGridCellPlacement::Center);
    }
    // How long is a column of numbers: they end on one line.
    grid.columnAtIndex(2).setXPlacement(NSGridCellPlacement::Trailing);
    grid.columnAtIndex(0).setTrailingPadding(-8.0);
    // As wide as what it holds, from the page's leading edge: a short table, and not four
    // columns spread over the page.
    grid.setContentHuggingPriority_forOrientation(900.0, objc2_app_kit::NSLayoutConstraintOrientation::Horizontal);
    column.add(&grid, 10.0);
    if let Some(note) = &sources.note {
        column.add(&text(mtm, note, 11.0, true), 10.0);
    }
    column.space(18.0);
}

/// The apps that had the microphone and were not recorded, a line each with the choice:
/// record it from now on (which asks what the person does in it) or never.
fn unrecorded_part(column: &Column, apps: &[Unrecorded]) {
    let (mtm, controller) = (column.mtm, column.controller);
    column.part("Had the microphone, not recorded");
    let why = "On no list, so not recorded: it may have been a call.";
    column.add(&text(mtm, why, 12.0, true), 10.0);
    for (at, app) in apps.iter().enumerate() {
        let name = text(mtm, &app.name, 13.0, false);
        let times = text(mtm, &app.detail(), 12.0, true);
        let filler = NSView::new(mtm);
        filler.setContentHuggingPriority_forOrientation(1.0, objc2_app_kit::NSLayoutConstraintOrientation::Horizontal);
        let record = button(mtm, controller, "Record…", None, sel!(appChoice:), &format!("Record in {}", app.name));
        record.setTag(2 * at as isize);
        let never = button(mtm, controller, "Never", None, sel!(appChoice:), &format!("Never record in {}", app.name));
        never.setTag(2 * at as isize + 1);
        let parts: [&NSView; 5] = [&name, &times, &filler, &record, &never];
        column.add_wide(&row_of(mtm, &parts, 10.0, NSLayoutAttribute::FirstBaseline), 8.0);
    }
    column.space(18.0);
}

/// A place with nothing in it yet: a symbol, what is missing and a sentence about it, in
/// the middle of the page and alone on it, as the Mac's own apps show an empty place.
fn empty_part(mtm: MainThreadMarker, stack: &NSStackView, controller: &Controller, empty: &Empty, setup: Option<&Setup>) {
    let block = NSStackView::new(mtm);
    block.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    block.setAlignment(NSLayoutAttribute::CenterX);
    block.setSpacing(6.0);
    if let Some(image) = NSImage::imageWithSystemSymbolName_accessibilityDescription(&ns(empty.symbol), None) {
        let symbol = NSImageView::imageViewWithImage(&image, mtm);
        // SAFETY: a constant of AppKit.
        symbol.setSymbolConfiguration(Some(&NSImageSymbolConfiguration::configurationWithPointSize_weight(44.0, unsafe { NSFontWeightRegular })));
        symbol.setContentTintColor(Some(&NSColor::tertiaryLabelColor()));
        // The words under it say everything: the picture is not a stop for VoiceOver.
        hide_from_voiceover(&symbol);
        block.addArrangedSubview(&symbol);
        block.setCustomSpacing_afterView(14.0, &symbol);
    }
    let title = text(mtm, &empty.title, 20.0, false);
    // SAFETY: a constant of AppKit.
    title.setFont(Some(&NSFont::systemFontOfSize_weight(20.0 * SCALE.get(), unsafe { NSFontWeightBold })));
    let words = text(mtm, &empty.text, 13.0, true);
    for label in [&title, &words] {
        label.setAlignment(NSTextAlignment::Center);
        block.addArrangedSubview(label);
    }
    if let Some(setup) = setup {
        block.setCustomSpacing_afterView(22.0, &words);
        let steps = setup_steps(mtm, controller, setup);
        block.addArrangedSubview(&steps);
        block.setCustomSpacing_afterView(18.0, &steps);
        let closing = text(mtm, &setup.closing, 13.0, true);
        closing.setAlignment(NSTextAlignment::Center);
        block.addArrangedSubview(&closing);
        activate(&[
            steps.widthAnchor().constraintEqualToConstant(SETUP_WIDTH * SCALE.get()),
            closing.widthAnchor().constraintLessThanOrEqualToConstant(EMPTY_WIDTH * SCALE.get()),
        ]);
    }

    let holder = NSView::new(mtm);
    block.setTranslatesAutoresizingMaskIntoConstraints(false);
    holder.addSubview(&block);
    stack.addArrangedSubview(&holder);
    let insets = stack.edgeInsets();
    // As tall as what shows of the page, so that its middle is the page's.
    // SAFETY: getters on views of this window, on the main thread.
    let clip = unsafe { stack.superview().and_then(|document| document.superview()) };
    let tall = match clip {
        Some(clip) => holder.heightAnchor().constraintEqualToAnchor_constant(&clip.heightAnchor(), -(insets.top + insets.bottom)),
        None => holder.heightAnchor().constraintEqualToConstant(360.0),
    };
    tall.setPriority(750.0);
    activate(&[
        tall,
        holder.widthAnchor().constraintEqualToAnchor_constant(&stack.widthAnchor(), -(insets.left + insets.right)),
        holder.heightAnchor().constraintGreaterThanOrEqualToAnchor(&block.heightAnchor()),
        block.centerXAnchor().constraintEqualToAnchor(&holder.centerXAnchor()),
        block.centerYAnchor().constraintEqualToAnchor(&holder.centerYAnchor()),
        block.widthAnchor().constraintLessThanOrEqualToAnchor(&holder.widthAnchor()),
        words.widthAnchor().constraintLessThanOrEqualToConstant(EMPTY_WIDTH * SCALE.get()),
    ]);
}

/// What has to be in place for a first report, a line for each: whether it is, what it is,
/// and at its end the one control that puts it right. A line that is done has a tick in a
/// filled circle and one to do an empty circle, so the two are told apart without colour.
fn setup_steps(mtm: MainThreadMarker, controller: &Controller, setup: &Setup) -> Retained<NSStackView> {
    let lines = NSStackView::new(mtm);
    lines.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    lines.setAlignment(NSLayoutAttribute::Leading);
    lines.setSpacing(14.0);
    // One button has the accent: the first thing still to do.
    let main = setup.steps.iter().position(|step| step.done == Some(false) && step.button.is_some());
    for (at, step) in setup.steps.iter().enumerate() {
        let (symbol, tint, state) = match step.done {
            Some(true) => ("checkmark.circle.fill", NSColor::systemGreenColor(), "done"),
            Some(false) => ("circle", NSColor::tertiaryLabelColor(), "to do"),
            None => ("globe", NSColor::secondaryLabelColor(), "your choice"),
        };
        let title = text(mtm, &step.title, 13.0, false);
        // SAFETY: a constant of AppKit.
        title.setFont(Some(&NSFont::systemFontOfSize_weight(13.0 * SCALE.get(), unsafe { NSFontWeightSemibold })));
        // VoiceOver reads the state with the name: the mark beside it is a picture.
        title.setAccessibilityLabel(Some(&ns(&format!("{}, {state}", step.title))));
        let detail = text(mtm, &step.detail, 12.0, true);
        let words = column_of(mtm, &[(&title, 2.0), (&detail, 0.0)]);
        let mut parts: Vec<Retained<NSView>> = Vec::new();
        if let Some(image) = NSImage::imageWithSystemSymbolName_accessibilityDescription(&ns(symbol), None) {
            let mark = NSImageView::imageViewWithImage(&image, mtm);
            // SAFETY: a constant of AppKit.
            mark.setSymbolConfiguration(Some(&NSImageSymbolConfiguration::configurationWithPointSize_weight(17.0, unsafe { NSFontWeightRegular })));
            mark.setContentTintColor(Some(&tint));
            hide_from_voiceover(&mark);
            mark.setContentHuggingPriority_forOrientation(900.0, objc2_app_kit::NSLayoutConstraintOrientation::Horizontal);
            parts.push(Retained::into_super(Retained::into_super(mark)));
        }
        parts.push(Retained::into_super(words));
        // What is pressed stands at the line's end, under the one above it, however short the words.
        let filler = NSView::new(mtm);
        filler.setContentHuggingPriority_forOrientation(1.0, objc2_app_kit::NSLayoutConstraintOrientation::Horizontal);
        filler.setContentCompressionResistancePriority_forOrientation(1.0, objc2_app_kit::NSLayoutConstraintOrientation::Horizontal);
        parts.push(filler);
        if step.kind == StepKind::Language {
            let popup = NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), objc2_foundation::NSRect::ZERO, false);
            for language in sov_core::Language::ALL {
                popup.addItemWithTitle(&ns(language.name()));
            }
            popup.selectItemAtIndex(sov_core::Language::ALL.iter().position(|each| *each == setup.language).unwrap_or(0) as isize);
            // SAFETY: the controller implements the selector and outlives the control.
            unsafe {
                popup.setTarget(target(controller));
                popup.setAction(Some(sel!(chooseLanguage:)));
            }
            popup.setAccessibilityLabel(Some(&ns("Language you practise")));
            popup.setContentHuggingPriority_forOrientation(900.0, objc2_app_kit::NSLayoutConstraintOrientation::Horizontal);
            parts.push(Retained::into_super(Retained::into_super(Retained::into_super(popup))));
        } else if let Some(name) = &step.button {
            let press = button(mtm, controller, name, None, sel!(setupAction:), &format!("{}: {name}", step.title));
            press.setTag(at as isize);
            if main == Some(at) {
                accented(&press);
            }
            press.setContentHuggingPriority_forOrientation(900.0, objc2_app_kit::NSLayoutConstraintOrientation::Horizontal);
            parts.push(Retained::into_super(Retained::into_super(press)));
        } else if step.busy {
            let spinner = crate::form::spinner(mtm);
            parts.push(Retained::into_super(spinner));
        }
        let views: Vec<&NSView> = parts.iter().map(|view| &**view).collect();
        let line = row_of(mtm, &views, 12.0, NSLayoutAttribute::Top);
        lines.addArrangedSubview(&line);
        activate(&[line.widthAnchor().constraintEqualToAnchor(&lines.widthAnchor())]);
    }
    lines
}

/// The headword with its sounds beside it, on one line of writing; after them what there
/// is to hear of it, the Mac's voice and the person's own, as the same two buttons a
/// line under Say it ends with; and the bookmark at the line's end.
fn title_line(column: &Column, page: &Page, marked: Option<bool>) {
    let (mtm, controller) = (column.mtm, column.controller);
    let title = headword(mtm, &page.title);
    // The word and its sounds are one line of writing; the buttons after them stand level
    // with its middle, as round ones do beside a title.
    let mut written: Vec<Retained<NSView>> = vec![Retained::into_super(Retained::into_super(title.clone()))];
    if let Some((sounds, marks)) = &page.sounds {
        let sounds = sounds_line(mtm, sounds, marks, 19.0);
        // In a narrow window it is the sounds that give way.
        sounds.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
        sounds.setContentCompressionResistancePriority_forOrientation(250.0, objc2_app_kit::NSLayoutConstraintOrientation::Horizontal);
        written.push(Retained::into_super(Retained::into_super(sounds)));
    }
    let written_parts: Vec<&NSView> = written.iter().map(|view| &**view).collect();
    let mut line: Vec<Retained<NSView>> = vec![Retained::into_super(row_of(mtm, &written_parts, 12.0, NSLayoutAttribute::FirstBaseline))];
    if let Some(say) = &page.say {
        let model = round_button(mtm, controller, Round::Model, sel!(hearIt:), &format!("Hear {say} said by the Mac"));
        model.setTag(-1);
        line.push(Retained::into_super(Retained::into_super(model)));
    }
    if page.hear_word && !page.sentences.is_empty() {
        let mine = round_button(mtm, controller, Round::Mine, sel!(hearMine:), "Hear how you said it in your speech");
        mine.setTag(-1);
        line.push(Retained::into_super(Retained::into_super(mine)));
    }
    if line.len() == 1 && marked.is_none() {
        column.add(&title, 6.0);
        return;
    }
    let filler = NSView::new(mtm);
    filler.setContentHuggingPriority_forOrientation(1.0, objc2_app_kit::NSLayoutConstraintOrientation::Horizontal);
    line.push(filler);
    if let Some(marked) = marked {
        let (symbol, spoken) = if marked { ("bookmark.fill", "Remove the bookmark") } else { ("bookmark", "Bookmark this word") };
        let mark = button(mtm, controller, "", Some(symbol), sel!(toggleBookmark:), spoken);
        mark.setBordered(false);
        // SAFETY: a constant of AppKit.
        mark.setSymbolConfiguration(Some(&NSImageSymbolConfiguration::configurationWithPointSize_weight(17.0, unsafe { NSFontWeightRegular })));
        let tint = if marked { NSColor::controlAccentColor() } else { NSColor::secondaryLabelColor() };
        mark.setContentTintColor(Some(&tint));
        line.push(Retained::into_super(Retained::into_super(mark)));
    }
    let parts: Vec<&NSView> = line.iter().map(|view| &**view).collect();
    column.add_wide(&row_of(mtm, &parts, 12.0, NSLayoutAttribute::CenterY), 6.0);
}

/// The two arrows that go to the stretch before the chart's and to the one after.
fn speech_steps(mtm: MainThreadMarker, controller: &Controller, speech: &Speech) -> Retained<objc2_app_kit::NSSegmentedControl> {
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
    steps
}

/// The way to the newest numbers, from wherever the arrows have led. Not "Today": today's
/// speech is rated tonight, so today is the one day that is sure to be empty.
fn latest_button(mtm: MainThreadMarker, controller: &Controller, speech: &Speech) -> Retained<NSButton> {
    let where_to = match speech.span {
        Span::Day => "The latest day that has a rating".to_owned(),
        span => format!("The {} up to the latest day that has a rating", report_model::span_name(span).to_lowercase()),
    };
    let latest = button(mtm, controller, "Latest", None, sel!(latestStretch:), &where_to);
    latest.setToolTip(Some(&ns(&where_to)));
    latest.setEnabled(speech.latest.is_some());
    latest
}

/// The chart of speech: what it holds and of when, its rating set large, the chart, and
/// what the number is.
fn speech_part(column: &Column, speech: &Speech) {
    let mtm = column.mtm;
    column.part("Your speech");
    column.add_wide(&speech_controls(mtm, column.controller, speech), 10.0);
    column.add(&rating_value(mtm, &speech.value, speech.grade, &speech.detail).row, 4.0);
    // A bar is the way into the stretch it stands for: a month of the year, the week of a
    // day of the month, a day of the week.
    let opens: Vec<bool> = speech.opens.iter().map(Option::is_some).collect();
    let chart = if opens.contains(&true) {
        ChartView::clickable(mtm, speech.chart.clone(), opens, super::open_bar)
    } else {
        ChartView::new(mtm, speech.chart.clone())
    };
    chart.setTranslatesAutoresizingMaskIntoConstraints(false);
    activate(&[chart.heightAnchor().constraintEqualToConstant(speech.chart.height())]);
    column.add_wide(&chart, 8.0);
    column.add(&text(mtm, &speech.note, 11.0, true), 22.0);
}

/// Over the chart of speech: how much time it holds, and the stretch shown with the way to
/// the one before, to the one after and to the latest.
fn speech_controls(mtm: MainThreadMarker, controller: &Controller, speech: &Speech) -> Retained<NSStackView> {
    let steps = speech_steps(mtm, controller, speech);
    let latest = latest_button(mtm, controller, speech);
    let period = NSTextField::labelWithString(&ns(&speech.period), mtm);
    // SAFETY: a constant of AppKit.
    period.setFont(Some(&NSFont::systemFontOfSize_weight(13.0, unsafe { NSFontWeightSemibold })));
    period.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    let names: Vec<&str> = Span::ALL.iter().map(|span| report_model::span_name(*span)).collect();
    let chosen = Span::ALL.iter().position(|span| *span == speech.span).unwrap_or(0);
    let spans = choice(mtm, controller, &names, chosen, sel!(spanChanged:), "How much time the chart holds");
    row_of(mtm, &[&**spans as &NSView, &**steps as &NSView, &**latest as &NSView, &**period as &NSView], 12.0, NSLayoutAttribute::CenterY)
}

/// A rating set large, with a dot of its colour and what it is of; its parts are kept, for
/// the one that is set again where it stands as a text is read.
struct RatingValue {
    row: Retained<NSStackView>,
    value: Retained<NSTextField>,
    dot: Retained<NSTextField>,
    detail: Retained<NSTextField>,
}

impl RatingValue {
    fn set(&self, value: &str, grade: Option<f64>, detail: &str) {
        self.value.setStringValue(&ns(value));
        self.detail.setStringValue(&ns(detail));
        // A rating with no grade has no dot; the row closes over its place.
        self.dot.setHidden(grade.is_none());
        if let Some(grade) = grade {
            self.dot.setTextColor(Some(&chart::graded(grade)));
        }
        // One thing to VoiceOver: "84, average of the week". A dash is not a word.
        let value = if grade.is_some() { value } else { "No rating" };
        self.row.setAccessibilityLabel(Some(&ns(&format!("{value}, {}", detail.replace(" · ", ", ")))));
    }
}

/// The rating beside the microphone: the same number and dot, at the row's end, with what
/// it is of under them, so that it keeps its place whatever the lines before it say.
fn rating_now(mtm: MainThreadMarker, now: &report_model::Rated) -> RatingValue {
    let rating = rating_value(mtm, &now.value, now.grade, &now.detail);
    rating.detail.setFont(Some(&NSFont::systemFontOfSize(11.0)));
    rating.row.removeArrangedSubview(&rating.detail);
    rating.detail.removeFromSuperview();
    let number = row_of(mtm, &[&**rating.value as &NSView, &**rating.dot as &NSView], 6.0, NSLayoutAttribute::FirstBaseline);
    rating.row.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    rating.row.setAlignment(NSLayoutAttribute::Trailing);
    rating.row.setSpacing(0.0);
    rating.row.addArrangedSubview(&number);
    rating.row.addArrangedSubview(&rating.detail);
    hide_from_voiceover(&number);
    rating
}

fn rating_value(mtm: MainThreadMarker, value: &str, grade: Option<f64>, detail: &str) -> RatingValue {
    let number = NSTextField::labelWithString(&ns(""), mtm);
    // SAFETY: a constant of AppKit.
    number.setFont(Some(&NSFont::monospacedDigitSystemFontOfSize_weight(34.0, unsafe { NSFontWeightSemibold })));
    let dot = NSTextField::labelWithString(&ns("●"), mtm);
    dot.setFont(Some(&NSFont::systemFontOfSize(13.0)));
    let what = NSTextField::labelWithString(&ns(""), mtm);
    what.setFont(Some(&NSFont::systemFontOfSize(12.0)));
    what.setTextColor(Some(&NSColor::secondaryLabelColor()));
    what.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    let row = row_of(mtm, &[&**number as &NSView, &**dot as &NSView, &**what as &NSView], 8.0, NSLayoutAttribute::FirstBaseline);
    // The number says what the dot's colour repeats, and the row says all of it.
    for part in row.arrangedSubviews().iter() {
        hide_from_voiceover(&part);
    }
    row.setAccessibilityElement(true);
    // SAFETY: a constant of AppKit.
    row.setAccessibilityRole(Some(unsafe { objc2_app_kit::NSAccessibilityStaticTextRole }));
    let rating = RatingValue { row, value: number, dot, detail: what };
    rating.set(value, grade, detail);
    rating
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

/// The words of the stretch the chart shows: the stretch in a line, the order, then a row
/// for each word, and the way to more of them.
fn words_part(column: &Column, words: &WordsPart) {
    let mtm = column.mtm;
    column.part("Your words");
    column.add(&text(mtm, &words.detail, 13.0, true), 10.0);
    if words.rows.is_empty() {
        return;
    }
    let names: Vec<&str> = WordRank::ALL.iter().map(|rank| report_model::rank_name(*rank)).collect();
    let chosen = WordRank::ALL.iter().position(|rank| *rank == words.rank).unwrap_or(0);
    column.add(&choice(mtm, column.controller, &names, chosen, sel!(rankChanged:), "The order of the words"), 8.0);
    column.add_within(&word_line(mtm, None, &chart::MoveView::new(mtm, chart::Move { scale: true, ..chart::Move::default() }), ""), 0.0, COLUMN);
    for (at, row) in words.rows.iter().enumerate() {
        column.add_within(&word_row(mtm, column.controller, row, at), 0.0, COLUMN);
    }
    column.space(8.0);
    if words.more > 0 {
        let step = words.more.min(report_model::WORDS_STEP);
        let title = format!("Show {step} More");
        let more = button(mtm, column.controller, &title, None, sel!(moreWords:), &title);
        more.setAccessibilityHelp(Some(&ns(&format!("{} more words were said in this stretch", words.more))));
        column.add(&more, 10.0);
    }
    column.add(&text(mtm, &words.note, 11.0, true), 6.0);
}

/// One word of the list: its name, the dot of a word that was practised, its arrow and
/// how often it came out right. The whole row opens the word's page; the name is the
/// button that does it, and says the row to VoiceOver.
fn word_row(mtm: MainThreadMarker, controller: &Controller, row: &WordRow, at: usize) -> Retained<OpenRow> {
    let open = button(mtm, controller, &row.word, None, sel!(openWord:), &row.word);
    open.setBordered(false);
    // In the colour of text: a button without a frame would set its words in grey.
    let title = NSMutableAttributedString::initWithString(NSMutableAttributedString::alloc(), &ns(&row.word));
    let whole = NSRange::new(0, title.length());
    // SAFETY: the attribute names are AppKit's and each value is of the class its name takes.
    unsafe {
        title.addAttribute_value_range(NSFontAttributeName, &serif(16.0 * SCALE.get(), NSFontWeightRegular, false), whole);
        title.addAttribute_value_range(objc2_app_kit::NSForegroundColorAttributeName, &NSColor::labelColor(), whole);
    }
    open.setAttributedTitle(&title);
    open.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    open.setTag(at as NSInteger);
    open.setAccessibilityLabel(Some(&ns(&row.spoken)));
    open.setAccessibilityHelp(Some(&ns("Opens the word's page")));
    let arrow = chart::MoveView::new(mtm, chart::Move { now: row.now, before: row.before, scale: false });
    let line = word_line(mtm, Some((&open, row.practised)), &arrow, &row.value);
    let whole = OpenRow::new(mtm, &line, &open);
    whole.setToolTip(Some(&ns(&row.spoken)));
    whole
}

/// A line of the list of words, in columns of one width down the list: the word with its
/// dot after it, the arrow, the number, and the mark of a row that opens. Without a word
/// it heads the list.
fn word_line(mtm: MainThreadMarker, word: Option<(&NSButton, bool)>, arrow: &chart::MoveView, value: &str) -> Retained<NSStackView> {
    let scale = SCALE.get();
    let dot: Retained<NSView> = if word.is_some_and(|(_, practised)| practised) {
        Retained::into_super(Retained::into_super(practised_mark(mtm)))
    } else {
        NSView::new(mtm)
    };
    // The word and its dot stay together at the leading edge of their column.
    let filler = NSView::new(mtm);
    filler.setContentHuggingPriority_forOrientation(1.0, objc2_app_kit::NSLayoutConstraintOrientation::Horizontal);
    let name = match word {
        Some((open, _)) => {
            open.setContentCompressionResistancePriority_forOrientation(250.0, objc2_app_kit::NSLayoutConstraintOrientation::Horizontal);
            row_of(mtm, &[open, &dot, &filler], 5.0, NSLayoutAttribute::LastBaseline)
        }
        None => row_of(mtm, &[&filler], 0.0, NSLayoutAttribute::CenterY),
    };
    let number = NSTextField::labelWithString(&ns(value), mtm);
    // SAFETY: a constant of AppKit.
    number.setFont(Some(&NSFont::monospacedDigitSystemFontOfSize_weight(13.0 * scale, unsafe { NSFontWeightMedium })));
    number.setAlignment(objc2_app_kit::NSTextAlignment::Right);
    // The mark of a row that leads somewhere, as a row of System Settings has it.
    let leads: Retained<NSView> = match word.and_then(|_| NSImage::imageWithSystemSymbolName_accessibilityDescription(&ns("chevron.right"), None)) {
        Some(image) => {
            let mark = NSImageView::imageViewWithImage(&image, mtm);
            // SAFETY: a constant of AppKit.
            mark.setSymbolConfiguration(Some(&NSImageSymbolConfiguration::configurationWithPointSize_weight(10.0, unsafe { NSFontWeightSemibold })));
            mark.setContentTintColor(Some(&NSColor::tertiaryLabelColor()));
            Retained::into_super(Retained::into_super(mark))
        }
        None => NSView::new(mtm),
    };
    for part in [&*dot, &**number as &NSView, &*leads] {
        // The word's button says the row.
        hide_from_voiceover(part);
    }
    let line = row_of(mtm, &[&name, arrow, &number, &leads], 8.0, NSLayoutAttribute::CenterY);
    arrow.setContentHuggingPriority_forOrientation(1.0, objc2_app_kit::NSLayoutConstraintOrientation::Horizontal);
    activate(&[
        name.widthAnchor().constraintEqualToConstant(140.0 * scale),
        arrow.heightAnchor().constraintEqualToConstant(chart::MOVE_HEIGHT),
        arrow.widthAnchor().constraintGreaterThanOrEqualToConstant(120.0),
        // Room for "100%".
        number.widthAnchor().constraintEqualToConstant(44.0 * scale),
        leads.widthAnchor().constraintEqualToConstant(10.0),
    ]);
    line
}

/// What there is to say of the page's word, one line under another: the word alone, then
/// each sentence it was said in. A line has a microphone before it, which takes a try of
/// it, and what there is to hear of it after it: the Mac's voice saying it, then the
/// person's own (the best try of the word, the sentence as it was said). A try's result
/// opens under its own line.
fn say_part(column: &Column, shown: &Shown) {
    let (mtm, controller, page) = (column.mtm, column.controller, &shown.page);
    let Some(word) = &page.practice else { return };
    column.part("Say it");
    // What each button does, it says under the pointer. Here only what no button says.
    column.add(&text(mtm, "A try is practice and is not counted in your speech.", 11.0, true), 10.0);

    // The word alone, and after it the best try kept of it.
    let alone = prose(mtm, word, 17.0, false);
    let model = round_button(mtm, controller, Round::Model, sel!(hearIt:), &format!("Hear {word} said by the Mac"));
    model.setTag(-1);
    // The person's own recording of the word alone is the best try kept of it.
    let (what, mine) = match shown.best {
        Some((rating, made_at)) => {
            let which = format!("rated {:.0}, on {}", rating * 100.0, dates::day(local_time(made_at).date_naive(), Form::Short));
            let hear = round_button(mtm, controller, Round::Mine, sel!(hearBest:), &format!("Hear your best try: {which}"));
            // A bare number could be anything, a year or a count of tries, and "95 of 100"
            // reads as the chart's "7 of 8" does, times right of times said: a rating is
            // called one, as a try's own result calls it.
            (format!("best try rated {:.0}", rating * 100.0), Some(hear))
        }
        // That the line is the word alone, the line shows.
        None => (String::new(), None),
    };
    let what = text(mtm, &what, 11.0, true);
    let name = row_of(mtm, &[&**alone as &NSView, &**what as &NSView], 8.0, NSLayoutAttribute::FirstBaseline);
    let tall = name.fittingSize().height;
    column.add_wide(&say_line(column, shown, Spot::Word, "Record yourself saying the word", &name, tall, &heard_after(mtm, model, mine)), 12.0);

    for (index, sentence) in page.sentences.iter().enumerate() {
        let words = NSStackView::new(mtm);
        words.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        words.setAlignment(NSLayoutAttribute::Leading);
        words.setSpacing(3.0);
        // A person's own sentence, set as a dictionary sets its examples.
        words.addArrangedSubview(&sentence_line(mtm, &sentence.text, sentence.mark, &sentence.others, sentence.line, 16.0));
        // A page that says where and when once, under its title, has no line of it here.
        if !sentence.source.is_empty() {
            words.addArrangedSubview(&text(mtm, &sentence.source, 11.0, true));
        }
        let spoken = match sentence.line {
            Some(line) => format!("Record yourself saying: {}", report_model::part_of(&sentence.text, line)),
            None => String::new(),
        };
        let heard = sentence_heard(mtm, controller, page, index);
        column.add_wide(&say_line(column, shown, Spot::Sentence(index), &spoken, &words, sentence_tall(), &heard), 12.0);
    }
    column.space(4.0);
}

/// What there is to hear of a sentence, for its line's end: the Mac's voice saying what
/// the line asks for, and the sentence as the person said it.
fn sentence_heard(mtm: MainThreadMarker, controller: &Controller, page: &Page, index: usize) -> Vec<Retained<NSView>> {
    let sentence = &page.sentences[index];
    // Among several of each, VoiceOver says which sentence a button is of.
    let said = report_model::model_says(page, Some(index)).unwrap_or_default();
    let model = round_button(mtm, controller, Round::Model, sel!(hearIt:), "Hear it said by the Mac");
    model.setTag(index as NSInteger);
    model.setAccessibilityLabel(Some(&ns(&format!("Hear the Mac say: {said}"))));
    let mine = round_button(mtm, controller, Round::Mine, sel!(hearMine:), "Hear the sentence as you said it");
    mine.setTag(index as NSInteger);
    mine.setAccessibilityLabel(Some(&ns(&format!("Hear yourself say: {}", sentence.text))));
    heard_after(mtm, model, Some(mine))
}

/// The end of a line: the Mac's voice, then the person's own recording. A line with no
/// recording keeps the room of one, so that each voice stands in a column of its own down
/// the lines.
fn heard_after(mtm: MainThreadMarker, model: Retained<NSButton>, mine: Option<Retained<NSButton>>) -> Vec<Retained<NSView>> {
    let second: Retained<NSView> = match mine {
        Some(mine) => Retained::into_super(Retained::into_super(mine)),
        None => {
            let room = NSView::new(mtm);
            room.setTranslatesAutoresizingMaskIntoConstraints(false);
            activate(&[room.widthAnchor().constraintEqualToConstant(ROUND)]);
            room
        }
    };
    vec![Retained::into_super(Retained::into_super(model)), second]
}

/// How tall a line of a sentence is, as `sentence_line` sets one.
fn sentence_tall() -> f64 {
    // SAFETY: a constant of AppKit.
    let face = serif(16.0 * SCALE.get(), unsafe { NSFontWeightRegular }, true);
    face.ascender() - face.descender() + face.leading()
}

/// The room over a line's words that brings their first line, `tall` high, level with the
/// middle of the round buttons beside it: the words may run on under it, and the buttons
/// stay at the top.
fn level_with_round(tall: f64) -> objc2_foundation::NSEdgeInsets {
    objc2_foundation::NSEdgeInsets { top: ((ROUND - tall) / 2.0).max(0.0), left: 0.0, bottom: 0.0, right: 0.0 }
}

/// One line of what there is to say: its microphone, what it is (`body`, whose first line
/// is `tall` high), what is on its
/// way or came of a try of it under that, and `after` at the line's end. A line with
/// nothing to say again (`spoken` empty) has no microphone, and keeps its place.
fn say_line(column: &Column, shown: &Shown, spot: Spot, spoken: &str, body: &NSView, tall: f64, after: &[Retained<NSView>]) -> Retained<NSStackView> {
    let (mtm, controller) = (column.mtm, column.controller);
    let recording = shown.recording == Some(spot);
    let (what, says) = if recording { (Round::Stop, "Stop recording") } else { (Round::Say, spoken) };
    let mic = round_button(mtm, controller, what, sel!(practice:), says);
    mic.setTag(match spot {
        Spot::Word => -1,
        Spot::Sentence(index) => index as NSInteger,
    });
    // One microphone at a time: the others wait for the try being said.
    mic.setEnabled(shown.recording.is_none_or(|open| open == spot));
    if spoken.is_empty() {
        mic.setHidden(true);
    }

    let under = NSStackView::new(mtm);
    under.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    under.setAlignment(NSLayoutAttribute::Leading);
    under.setSpacing(8.0);
    under.setEdgeInsets(level_with_round(tall));
    under.addArrangedSubview(body);
    if shown.awaited == Some(spot) {
        let going = match (recording, spot) {
            (true, Spot::Word) => "Listening… say the word.",
            (true, Spot::Sentence(_)) => "Listening… say the line, then stop or wait.",
            (false, _) => "Scoring…",
        };
        under.addArrangedSubview(&text(mtm, going, 12.0, true));
    }
    if let Some((_, outcome)) = shown.attempt.as_ref().filter(|(at, _)| *at == spot) {
        let result = try_plate(mtm, controller, outcome, &shown.page);
        // The last try stands back until the next one, said or being said, has its result.
        result.setAlphaValue(if shown.awaited == Some(spot) { 0.5 } else { 1.0 });
        under.addArrangedSubview(&result);
        activate(&[result.widthAnchor().constraintEqualToAnchor(&under.widthAnchor())]);
    }
    under.setContentHuggingPriority_forOrientation(1.0, objc2_app_kit::NSLayoutConstraintOrientation::Horizontal);

    let mut parts: Vec<&NSView> = vec![&**mic as &NSView, &**under as &NSView];
    parts.extend(after.iter().map(|view| &**view));
    let line = row_of(mtm, &parts, 10.0, NSLayoutAttribute::Top);
    // What the line is takes the room, so that what there is to hear stands at its end.
    line.setDistribution(objc2_app_kit::NSStackViewDistribution::Fill);
    line
}

/// A try's result on a plate of its own, under the line it was a try of: the button that
/// plays it back, and what it came to.
fn try_plate(mtm: MainThreadMarker, controller: &Controller, outcome: &Outcome, page: &Page) -> Retained<Plate> {
    let inside = NSStackView::new(mtm);
    inside.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    inside.setAlignment(NSLayoutAttribute::Top);
    inside.setDistribution(objc2_app_kit::NSStackViewDistribution::Fill);
    inside.setSpacing(10.0);
    if matches!(outcome, Outcome::Scored(_) | Outcome::Said(_)) {
        // The person's own recording, as everywhere on the page: the same round button,
        // and at the plate's head, near the microphone that was just pressed.
        inside.addArrangedSubview(&round_button(mtm, controller, Round::Mine, sel!(hearTry:), "Hear the try you just made"));
    }
    let came_to = try_views(mtm, outcome, Some(page));
    came_to.setContentHuggingPriority_forOrientation(1.0, objc2_app_kit::NSLayoutConstraintOrientation::Horizontal);
    inside.addArrangedSubview(&came_to);
    Plate::new(mtm, &inside)
}

/// What a practice try came to, as it stands under its line: the verdict; for a try
/// that was scored, the word's sounds as under the headword, marked as this try came out
/// (the verdict names them in words, for a reader who cannot see the marks); and, on a
/// `page`, what to do about them on the next try, set as the page's own advice is, a size
/// down.
fn try_views(mtm: MainThreadMarker, outcome: &Outcome, page: Option<&Page>) -> Retained<NSStackView> {
    let mut views: Vec<(Retained<NSTextField>, f64)> = vec![(prose(mtm, &report_model::outcome_text(outcome), 15.0, false), 6.0)];
    if let Outcome::Said(said) = outcome {
        // The line as it was said this time: the page's word heavier, as in the sentence
        // above, and the other words that came out weak underlined.
        let weak: Vec<(usize, usize)> = said.weak.iter().map(|(place, _)| *place).collect();
        views.push((said_line(mtm, &said.text, said.mark, &weak, 15.0), 2.0));
    }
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

/// A headed part of the page: the name of what it is about, a chart, its text, and the
/// words it lists, each a button that opens the word's page. `first` is the place of its
/// first word among all the words the page's parts list.
fn section_part(column: &Column, section: &Section, first: usize) {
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
    if let Some(note) = &section.note {
        column.add(&text(mtm, note, 11.0, true), 6.0);
    }
    if !section.text.is_empty() {
        column.add(&prose(mtm, &section.text, 16.0, false), 10.0);
    }
    let words = &section.words;
    for (line, words) in words.chunks(glossary_columns()).enumerate() {
        column.add_wide(&glossary_line(mtm, column.controller, words, first + line * glossary_columns()), 6.0);
    }
    if !words.is_empty() {
        column.space(4.0);
    }
}

/// The Practice page: the microphone, with what to do or what is going on beside it and
/// how the session is coming out at the row's end; how the day's practice came out, as the
/// Summary sets the rating of speech; and under it what was said, the newest stretch first, as a word's page lists where the word was said.
fn speak_part(column: &Column, page: &Page, speak: &Speak) {
    let (mtm, controller) = (column.mtm, column.controller);
    // What every way to practise has comes first and stays where it is: the microphone,
    // beside it what to do or what is going on, over what no button says, and the rating
    // of the session, which is read at a glance from a book or from the text. What
    // differs between the ways is under the bar that chooses one, next to what it chooses.
    let (what, says) = if speak.open { (Round::Stop, "Stop recording") } else { (Round::Say, "Record yourself reading aloud or talking") };
    let mic = round_button(mtm, controller, what, sel!(speak:), says);
    let note = text(mtm, &speak.note, 13.0, false);
    // SAFETY: a constant of AppKit.
    note.setFont(Some(&NSFont::systemFontOfSize_weight(13.0 * SCALE.get(), unsafe { NSFontWeightSemibold })));
    let under = text(mtm, "What you say here is practice and is not counted in your speech.", 11.0, true);
    let lines = column_of(mtm, &[(&**note as &NSView, 3.0), (&**under as &NSView, 0.0)]);
    let now = rating_now(mtm, &speak.now);
    // The lines have the room between the two, and wrap in it.
    let across = objc2_app_kit::NSLayoutConstraintOrientation::Horizontal;
    lines.setContentHuggingPriority_forOrientation(1.0, across);
    for line in [&note, &under] {
        line.setContentHuggingPriority_forOrientation(1.0, across);
        line.setContentCompressionResistancePriority_forOrientation(250.0, across);
    }
    column.add_wide(&row_of(mtm, &[&**mic as &NSView, &**lines as &NSView, &**now.row as &NSView], 12.0, NSLayoutAttribute::CenterY), 18.0);
    READING.with(|reading| {
        let mut reading = reading.borrow_mut();
        reading.note = Some(note);
        reading.rating = Some(now);
    });
    if let Some(bar) = &speak.texts {
        // The ways to practise, as the Summary has its spans: a bar to choose one of.
        let names = report_model::Mode::ALL.map(report_model::Mode::name);
        let chosen = report_model::Mode::ALL.iter().position(|mode| *mode == bar.mode).unwrap_or(0);
        let modes = choice(mtm, controller, &names, chosen, sel!(textMode:), "How to practise");
        modes.setEnabled(bar.enabled);
        column.add(&modes, 12.0);
        if let Some(list) = &bar.list {
            // A list says what it is a list of: the title of a reading alone does not.
            let label = text(mtm, "Reading:", 13.0, false);
            let list = text_list(mtm, controller, list, bar.enabled);
            column.add(&row_of(mtm, &[&**label as &NSView, &**list as &NSView], 8.0, NSLayoutAttribute::FirstBaseline), 10.0);
        }
        if let Some(own) = &bar.own {
            own_part(column, own, bar.enabled);
        }
    }
    if let Some(reading) = &speak.reading {
        column.part("Read Aloud");
        let place = text(mtm, &reading.place, 11.0, true);
        column.add(&place, 10.0);
        // The sentences have a holder of their own: a text of one's own is set again in it
        // as it is typed, and nothing else on the page is touched.
        let holder = NSStackView::new(mtm);
        holder.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        holder.setAlignment(NSLayoutAttribute::Leading);
        holder.setSpacing(12.0);
        column.add_wide(&holder, 12.0);
        let lines = read_lines(mtm, column.stack, &holder, &reading.lines);
        READING.with(|reading| {
            let mut reading = reading.borrow_mut();
            reading.place = Some(place);
            reading.holder = Some(holder);
            reading.column = Some(column.stack.retain());
            reading.lines = lines;
        });
    }
    if let Some(day) = &speak.day {
        day_part(column, day);
    }
    if !page.sentences.is_empty() {
        column.part("What you said");
        sentence_lines(column, page);
        if speak.more > 0 {
            let step = speak.more.min(report_model::LINES_STEP);
            let title = format!("Show {step} More");
            let more = button(mtm, controller, &title, None, sel!(moreSaid:), &title);
            more.setAccessibilityHelp(Some(&ns(&format!("{} more lines of practice are kept", speak.more))));
            column.add(&more, 10.0);
        }
    }
}

/// How the day's practice came out, as the Summary sets a day of speech: its rating, and
/// under it how it went, a minute at a time. The same in every way to practise.
fn day_part(column: &Column, day: &report_model::PracticeDay) {
    let mtm = column.mtm;
    column.part("How it went");
    column.add(&rating_value(mtm, &day.rated.value, day.rated.grade, &day.rated.detail).row, 4.0);
    let view = ChartView::new(mtm, day.chart.clone());
    view.setTranslatesAutoresizingMaskIntoConstraints(false);
    activate(&[view.heightAnchor().constraintEqualToConstant(day.chart.height())]);
    column.add_wide(&view, 8.0);
    column.add(&text(mtm, &day.note, 11.0, true), 22.0);
}

/// The place a text of one's own is written into: typed, pasted with the keyboard or with
/// the button under it, as a person expects of a text. What is in it is set below to read
/// as it changes (`set_text`).
fn own_part(column: &Column, own: &report_model::OwnText, enabled: bool) {
    let (mtm, controller) = (column.mtm, column.controller);
    column.add(&text(mtm, "Your text:", 13.0, false), 6.0);
    let scroll = NSTextView::scrollableTextView(mtm);
    let Some(area) = scroll.documentView().and_then(|view| view.downcast::<NSTextView>().ok()) else { return };
    area.setString(&ns(&own.text));
    area.setRichText(false);
    area.setFont(Some(&NSFont::systemFontOfSize(13.0 * SCALE.get())));
    area.setAllowsUndo(true);
    // Not while the microphone is open: what is read is not changed under the reader.
    area.setEditable(enabled);
    let ink = if enabled { NSColor::labelColor() } else { NSColor::secondaryLabelColor() };
    area.setTextColor(Some(&ink));
    area.setTextContainerInset(objc2_foundation::NSSize::new(3.0, 6.0));
    area.setDelegate(Some(ProtocolObject::from_ref(controller)));
    area.setAccessibilityLabel(Some(&ns("Your text")));
    area.setAccessibilityHelp(Some(&ns("Type or paste the text to read aloud. It is set below as you type.")));
    scroll.setBorderType(NSBorderType::BezelBorder);
    scroll.setTranslatesAutoresizingMaskIntoConstraints(false);
    activate(&[scroll.heightAnchor().constraintEqualToConstant(OWN_HEIGHT)]);
    column.add_wide(&scroll, 8.0);
    // Beside each other, as two things done with one text: bring it, or ask for it.
    let paste = button(mtm, controller, "Paste Text", None, sel!(pasteText:), "Paste Text");
    paste.setAccessibilityHelp(Some(&ns("Puts the text on the clipboard in place of what is written here")));
    let prompt = button(mtm, controller, "Copy Prompt", None, sel!(copyPrompt:), "Copy Prompt");
    prompt.setAccessibilityHelp(Some(&ns("Puts a request for any assistant on the clipboard: a text made of your words to work on")));
    paste.setEnabled(enabled);
    prompt.setEnabled(enabled);
    column.add(&row_of(mtm, &[&**paste as &NSView, &**prompt as &NSView], 8.0, NSLayoutAttribute::CenterY), 6.0);
    column.add(&text(mtm, &own.note, 11.0, true), 10.0);
    READING.with(|reading| reading.borrow_mut().area = Some(area));
}

/// How tall the place of a text of one's own is: five lines of it, and it scrolls.
const OWN_HEIGHT: f64 = 100.0;

/// Sets the sentences of a text into their holder, each with the mark that is shown beside
/// the one to read, which stands in the column's margin.
fn read_lines(mtm: MainThreadMarker, column: &NSStackView, holder: &NSStackView, lines: &[report_model::ReadLine]) -> Vec<(Retained<NSTextField>, String, Retained<NSBox>)> {
    lines
        .iter()
        .map(|line| {
            let set = read_line(mtm, &line.text, &line.state, READ_SIZE);
            says_where(&set, &line.text, &line.state);
            holder.addArrangedSubview(&set);
            // As wide as the holder, so that every sentence breaks at the page's edge.
            let wide = set.widthAnchor().constraintEqualToAnchor(&holder.widthAnchor());
            wide.setPriority(700.0);
            activate(&[wide, set.widthAnchor().constraintLessThanOrEqualToAnchor(&holder.widthAnchor())]);
            let mark = now_mark(mtm, column, &set);
            mark.setHidden(!marked(&line.state));
            (set, line.text.clone(), mark)
        })
        .collect()
}

/// Writes `text` into the place of a text of one's own as the keyboard does, so that the
/// page hears of it as it hears of typing: for a picture of the page.
pub(super) fn type_own(text: &str) {
    // The place is let go before it is written into: what it tells of sets the page again.
    let area = READING.with(|reading| reading.borrow().area.clone());
    if let Some(area) = area {
        // SAFETY: a string, which is what is typed, put where the text begins.
        unsafe { area.insertText_replacementRange(&ns(text), NSRange::new(0, 0)) };
    }
}

/// Sets a text of one's own again as it is typed: its sentences, where the reader is in
/// it, and the line beside the microphone. The rest of the page stays as it is, and the
/// place the text is typed into keeps the keyboard.
pub(super) fn set_text(mtm: MainThreadMarker, part: &report_model::ReadingPart, note: Option<&str>) {
    READING.with(|reading| {
        let mut reading = reading.borrow_mut();
        if let (Some(label), Some(note)) = (&reading.note, note) {
            label.setStringValue(&ns(note));
        }
        if let Some(label) = &reading.place {
            label.setStringValue(&ns(&part.place));
        }
        let Some((holder, column)) = reading.holder.clone().zip(reading.column.clone()) else { return };
        for (label, _, mark) in reading.lines.drain(..) {
            holder.removeArrangedSubview(&label);
            label.removeFromSuperview();
            mark.removeFromSuperview();
        }
        reading.lines = read_lines(mtm, &column, &holder, &part.lines);
    });
}

/// The size a text to read is set in: a sentence's, as under What you said.
const READ_SIZE: f64 = 16.0;

/// What of the Practice page changes while a text is read, kept so that it can change
/// where it stands: the page is not laid out again for a word said or a sentence ended,
/// and the text does not move under the reader's eye.
#[derive(Default)]
struct Reading {
    /// The line beside the microphone.
    note: Option<Retained<NSTextField>>,
    /// The place a text of one's own is typed into.
    area: Option<Retained<NSTextView>>,
    /// What holds the sentences of the text, and the page's column, which holds it and
    /// the marks beside the sentences.
    holder: Option<Retained<NSStackView>>,
    column: Option<Retained<NSStackView>>,
    /// The rating of the session, set large beside the microphone.
    rating: Option<RatingValue>,
    /// "Sentence 3 of 8".
    place: Option<Retained<NSTextField>>,
    /// Every sentence of the text, with its words and the mark that is shown beside the
    /// one to read.
    lines: Vec<(Retained<NSTextField>, String, Retained<NSBox>)>,
}

/// Whether a sentence is marked as the one to read: it is the one, and the microphone is
/// open.
fn marked(state: &ReadState) -> bool {
    matches!(state, ReadState::Now { listening: true, .. })
}

/// The mark of the sentence to read: a bar of the accent colour in the margin beside it,
/// as tall as the sentence. It is there from the moment the microphone opens, before a
/// word is said, and it is a shape, so that it reads without colour; it stands in the
/// column beside the line and is none of what the column arranges, so that showing it
/// moves nothing.
fn now_mark(mtm: MainThreadMarker, column: &NSStackView, line: &NSTextField) -> Retained<NSBox> {
    let mark = NSBox::new(mtm);
    mark.setBoxType(NSBoxType::Custom);
    mark.setBorderWidth(0.0);
    mark.setCornerRadius(2.0);
    mark.setFillColor(&NSColor::controlAccentColor());
    mark.setTranslatesAutoresizingMaskIntoConstraints(false);
    // The line says that it is the one to read.
    hide_from_voiceover(&mark);
    column.addSubview(&mark);
    activate(&[
        mark.widthAnchor().constraintEqualToConstant(4.0),
        mark.trailingAnchor().constraintEqualToAnchor_constant(&line.leadingAnchor(), -10.0),
        mark.topAnchor().constraintEqualToAnchor_constant(&line.topAnchor(), 2.0),
        mark.bottomAnchor().constraintEqualToAnchor_constant(&line.bottomAnchor(), -2.0),
    ]);
    mark
}

thread_local! {
    static READING: std::cell::RefCell<Reading> = std::cell::RefCell::new(Reading::default());
}

/// What VoiceOver is told of a sentence beyond its words: which one is to be read, and the
/// weak words of one that was read, since an underline is not read aloud.
fn says_where(label: &NSTextField, text: &str, state: &ReadState) {
    let weak = match state {
        ReadState::Read { weak, rated } => {
            let units: Vec<u16> = text.encode_utf16().collect();
            let words: Vec<String> = weak.iter().filter(|(at, long)| at + long <= units.len()).map(|(at, long)| String::from_utf16_lossy(&units[*at..at + long])).collect();
            let mut says = text.to_owned();
            if let Some((rating, _)) = rated {
                says.push_str(&format!(" Rated {rating}."));
            }
            if !words.is_empty() {
                says.push_str(&format!(" Weak: {}.", words.join(", ")));
            }
            says
        }
        _ => text.to_owned(),
    };
    label.setAccessibilityLabel(Some(&ns(&weak)));
    // The line holds the mark of its rating, seen or not: what it says is the sentence. A
    // label's value is asked of its cell.
    if let Some(cell) = label.cell() {
        // SAFETY: a string, which is what a text's value is.
        unsafe { cell.setAccessibilityValue(Some(&ns(text))) };
    }
    label.setAccessibilityHelp(matches!(state, ReadState::Now { .. }).then(|| ns("The sentence to read now")).as_deref());
}

/// Sets the sentence `index` of the text being read by where it now stands, where it is
/// on the page; and brings it into view when it is the one to read, in a text longer than
/// the window.
pub(super) fn restyle(index: usize, state: &ReadState) {
    READING.with(|reading| {
        if let Some((label, text, mark)) = reading.borrow().lines.get(index) {
            set_read(label, text, state, READ_SIZE);
            says_where(label, text, state);
            mark.setHidden(!marked(state));
            if matches!(state, ReadState::Now { .. }) {
                // With a little of what comes after it.
                let bounds = label.bounds();
                let around = objc2_foundation::NSRect::new(
                    objc2_foundation::NSPoint::new(bounds.origin.x, bounds.origin.y - 60.0),
                    objc2_foundation::NSSize::new(bounds.size.width, bounds.size.height + 120.0),
                );
                label.scrollRectToVisible(around);
            }
        }
    });
}

/// Says where the reader is in the text, and how what was read of it came out so far when
/// that has changed, where each stands on the page.
pub(super) fn set_place(place: &str, rated: Option<&report_model::Rated>) {
    READING.with(|reading| {
        let reading = reading.borrow();
        if let Some(label) = &reading.place {
            label.setStringValue(&ns(place));
        }
        if let (Some(value), Some(rated)) = (&reading.rating, rated) {
            value.set(&rated.value, rated.grade, &rated.detail);
        }
    });
}

/// The readings to choose from, as a pop-up, under the names of their kinds. An item's
/// tag is the reading it is, by its place among the language's; the name of a kind has
/// none (-1) and is not to be chosen.
fn text_list(mtm: MainThreadMarker, controller: &Controller, readings: &report_model::ReadingList, enabled: bool) -> Retained<NSPopUpButton> {
    let popup = NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), objc2_foundation::NSRect::ZERO, false);
    popup.setAutoenablesItems(false);
    if let Some(list) = popup.menu() {
        for item in &readings.items {
            let added = match item.reading {
                None => NSMenuItem::sectionHeaderWithTitle(&ns(&item.title), mtm),
                Some(_) => {
                    // SAFETY: an item with no action of its own: the pop-up sends its own.
                    let added = unsafe { NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(mtm), &ns(&item.title), None, &ns("")) };
                    added.setEnabled(true);
                    added
                }
            };
            added.setTag(item.reading.map_or(-1, |reading| reading as isize));
            list.addItem(&added);
        }
    }
    if let Some(reading) = readings.items.get(readings.selected).and_then(|item| item.reading) {
        popup.selectItemWithTag(reading as isize);
    }
    popup.setEnabled(enabled);
    // SAFETY: the controller implements the selector and outlives the control.
    unsafe {
        popup.setTarget(target(controller));
        popup.setAction(Some(sel!(chooseText:)));
    }
    popup.setAccessibilityLabel(Some(&ns("Reading")));
    popup
}

/// Where the word was said: each sentence, and at its line's end what there is to hear of
/// it, as a line under Say it has.
fn sentences_part(column: &Column, page: &Page) {
    column.part("Where you said it");
    sentence_lines(column, page);
}

/// Makes the weak words of a line the way to their pages: a click on one opens it, and
/// VoiceOver has each as an action of the line ("Open rough"). The line's tag is its place
/// among the page's sentences, by which the click finds its words.
fn opens_words(mtm: MainThreadMarker, controller: &Controller, line: &NSTextField, index: usize, words: &[String]) {
    line.setTag(index as NSInteger);
    // SAFETY: the controller outlives the page's views, and the action takes its sender.
    let click = unsafe { NSClickGestureRecognizer::initWithTarget_action(NSClickGestureRecognizer::alloc(mtm), target(controller), Some(sel!(openSpoken:))) };
    // The line's text can be selected, and a label that is given the press follows the
    // mouse itself until it is let go, so the click would never be seen here: the press is
    // held back from the label until it is known to be no click. A drag still selects.
    click.setDelaysPrimaryMouseButtonEvents(true);
    line.addGestureRecognizer(&click);
    let mut seen: Vec<&String> = Vec::new();
    let actions: Vec<Retained<NSAccessibilityCustomAction>> = words
        .iter()
        .filter(|word| !seen.contains(word) && { seen.push(word); true })
        .map(|word| {
            let opened = word.clone();
            let open = RcBlock::new(move || -> Bool {
                if let Some(mtm) = MainThreadMarker::new() {
                    super::open_from_page(mtm, opened.clone());
                }
                Bool::YES
            });
            NSAccessibilityCustomAction::initWithName_handler(NSAccessibilityCustomAction::alloc(), &ns(&format!("Open {word}")), Some(&open))
        })
        .collect();
    line.setAccessibilityCustomActions(Some(&NSArray::from_retained_slice(&actions)));
}

/// The page's sentences, one line under another, each with what there is to hear of it.
fn sentence_lines(column: &Column, page: &Page) {
    let mtm = column.mtm;
    for (index, sentence) in page.sentences.iter().enumerate() {
        let words = NSStackView::new(mtm);
        words.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        words.setAlignment(NSLayoutAttribute::Leading);
        words.setSpacing(3.0);
        // A person's own sentence, set as a dictionary sets its examples.
        let said = sentence_line(mtm, &sentence.text, sentence.mark, &sentence.others, sentence.line, 16.0);
        // An underline is not read aloud: the weak words are named after the sentence.
        if let Some(spoken) = report_model::sentence_spoken(sentence) {
            said.setAccessibilityLabel(Some(&ns(&spoken)));
        }
        if !sentence.open.is_empty() {
            opens_words(mtm, column.controller, &said, index, &sentence.open);
        }
        words.addArrangedSubview(&said);
        // A page that says where and when once, under its title, has no line of it here.
        if !sentence.source.is_empty() {
            words.addArrangedSubview(&text(mtm, &sentence.source, 11.0, true));
        }
        words.setContentHuggingPriority_forOrientation(1.0, objc2_app_kit::NSLayoutConstraintOrientation::Horizontal);
        words.setEdgeInsets(level_with_round(sentence_tall()));
        let heard = sentence_heard(mtm, column.controller, page, index);
        let mut parts: Vec<&NSView> = vec![&**words as &NSView];
        parts.extend(heard.iter().map(|view| &**view));
        let line = row_of(mtm, &parts, 10.0, NSLayoutAttribute::Top);
        line.setDistribution(objc2_app_kit::NSStackViewDistribution::Fill);
        column.add_wide(&line, 14.0);
    }
}
