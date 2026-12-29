//! A page, laid out in the window's column as a dictionary sets an entry: the headword
//! with its sounds, the summary, the buttons with a practice try's result under them, then
//! each part under its label. What it says is a `Page` of `report_model.rs`; nothing is decided
//! here.

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{Bool, ProtocolObject};
use objc2::{AnyThread, MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityCustomAction, NSBorderType, NSBox, NSBoxType, NSButton, NSClickGestureRecognizer, NSColor, NSFont, NSFontAttributeName, NSFontWeightBold, NSFontWeightMedium,
    NSFontWeightRegular, NSFontWeightSemibold, NSGridCellPlacement, NSGridView, NSImage, NSImageSymbolConfiguration, NSImageSymbolScale, NSImageView, NSLayoutAttribute,
    NSCellImagePosition, NSLineBreakMode, NSMenuItem, NSPopUpButton, NSSegmentedControl, NSStackView, NSTextAlignment, NSTextField, NSTextInputClient, NSTextView, NSUserInterfaceLayoutOrientation,
    NSView,
};
use objc2_foundation::{MainThreadMarker, NSArray, NSInteger, NSMutableAttributedString, NSRange};
use sov_core::paths::local_time;
use sov_core::trend::Span;
use sov_core::{UnixMillis, history};

use crate::chart::{self, ChartView};
use crate::dates::{self, Form};
use crate::practice::Outcome;
use crate::report_model::{
    self, Empty, Glossary, Page, ReadState, Section, Setup, Sources, Speak, Speech, Spot, StepEnd, Unrecorded, WordRow, WordsPart,
};

use super::Controller;
use super::row::{OpenRow, Plate};
use super::parts::{
    cut_at_the_end, QUIET, Round, SCALE, accented, activate, button, choice, column_of, headword, heading, hide_from_voiceover, ns, pair, prose, quiet_button, read_line,
    recording_ink, round_button, row_of, rule, sentence_line, serif, set_rated, set_read, sounds_line, target, text, verdict_line,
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
    /// When the best try kept of the page's word was made.
    pub(super) best: Option<UnixMillis>,
    /// Whether all of the word's sentences were asked for.
    pub(super) whole: bool,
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
        self.part_with(title, None);
    }

    /// The same, with `way` at the end of the label's line: where what the part holds can be
    /// practised.
    fn part_with(&self, title: &str, way: Option<&NSView>) {
        self.space(40.0);
        let title = heading(self.mtm, title);
        match way {
            None => self.add(&title, 5.0),
            Some(way) => {
                let filler = NSView::new(self.mtm);
                filler.setContentHuggingPriority_forOrientation(1.0, objc2_app_kit::NSLayoutConstraintOrientation::Horizontal);
                self.add_wide(&row_of(self.mtm, &[&**title as &NSView, &filler, way], 8.0, NSLayoutAttribute::LastBaseline), 3.0);
            }
        }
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
    if !page.title.is_empty() {
        title_line(&column, page, shown.marked);
    }
    if let Some(speech) = &page.speech {
        column.add(&text(mtm, &speech.period, 13.0, false), 14.0);
    }
    if !page.summary.is_empty() {
        column.add(&text(mtm, &page.summary, 13.0, true), 14.0);
    }
    // A word is said here, right under it, and how its sound is made is what is read before
    // each try; then the sentences it was said in. How it went over the days is looked at
    // once, and is last.
    if page.practice.is_some() || page.say.is_some() {
        word_actions(&column, shown);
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
    // A word a part lists is opened by its place among all that the parts list.
    let mut listed = 0;
    for (at, section) in page.sections.iter().enumerate() {
        section_part(&column, section, at, listed);
        listed += section.words.len();
    }
    if page.practice.is_some() && !page.sentences.is_empty() {
        say_part(&column, shown);
    }
    if let Some(history) = &page.history {
        section_part(&column, history, page.sections.len(), 0);
    }
    if page.sources.is_some() || !page.unrecorded.is_empty() {
        sources_part(&column, page.sources.as_ref(), &page.unrecorded);
    }
    if let Some(speak) = &page.speak {
        speak_part(&column, page, speak);
    } else if page.practice.is_none() && !page.sentences.is_empty() {
        found_part(&column, page);
    }
    SCALE.set(1.0);
}

/// From an app's icon to its name in a list of apps: what is seen between them is half the
/// icon's width, as System Settings has it, with the clear edge an icon has of its own.
const APP_GAP: f64 = 6.0;

/// The icon of an app, to stand before its name, which says the same.
fn app_picture(mtm: MainThreadMarker, bundle_id: Option<&str>, side: f64) -> Retained<NSImageView> {
    let icon = match bundle_id.and_then(crate::apps::icon_of).or_else(crate::apps::no_icon) {
        Some(image) => NSImageView::imageViewWithImage(&image, mtm),
        None => NSImageView::new(mtm),
    };
    let side = side * SCALE.get();
    activate(&[icon.widthAnchor().constraintEqualToConstant(side), icon.heightAnchor().constraintEqualToConstant(side)]);
    hide_from_voiceover(&icon);
    icon
}

/// The apps the speech came from, as a table: each with its icon, its name and how long the
/// person spoke in it, the columns in line. A row is read as one. Under them the apps that
/// had the microphone and were not recorded, each with the button that asks what the person
/// uses it for, which is how it is recorded from then on, or never.
fn sources_part(column: &Column, sources: Option<&Sources>, unrecorded: &[Unrecorded]) {
    let (mtm, controller) = (column.mtm, column.controller);
    column.part("Where You Spoke");
    let picture = |bundle_id: Option<&str>| app_picture(mtm, bundle_id, 20.0);
    // One line each: a cell of a table is not a paragraph to wrap.
    let cell = |words: &str, size: f64, secondary: bool| {
        let label = NSTextField::labelWithString(&ns(words), mtm);
        label.setFont(Some(&NSFont::monospacedDigitSystemFontOfSize_weight(size * SCALE.get(), 0.0)));
        if secondary {
            label.setTextColor(Some(&NSColor::secondaryLabelColor()));
        }
        label
    };
    if let Some(sources) = sources {
        const COLUMNS: f64 = 18.0;
        let grid = NSGridView::new(mtm);
        grid.setRowSpacing(8.0);
        grid.setColumnSpacing(COLUMNS);
        for source in &sources.rows {
            let icon = picture(source.bundle_id.as_deref());
            let name = cell(&source.name, 13.0, false);
            name.setAccessibilityLabel(Some(&ns(&source.spoken)));
            let kind = cell(if source.meeting { "Meetings" } else { "" }, 12.0, true);
            let time = cell(&source.time, 13.0, false);
            for said_with_the_name in [&kind, &time] {
                hide_from_voiceover(said_with_the_name);
            }
            let named = row_of(mtm, &[&**name as &NSView, &**kind as &NSView], 8.0, NSLayoutAttribute::FirstBaseline);
            let cells: [&NSView; 3] = [&icon, &named, &time];
            let row = grid.addRowWithViews(&NSArray::from_slice(&cells));
            row.setYPlacement(NSGridCellPlacement::Center);
        }
        // How long is a column of numbers: they end on one line.
        grid.columnAtIndex(2).setXPlacement(NSGridCellPlacement::Trailing);
        grid.columnAtIndex(0).setTrailingPadding(APP_GAP - COLUMNS);
        // As wide as what it holds, from the page's leading edge: a short table, and not
        // three columns spread over the page.
        grid.setContentHuggingPriority_forOrientation(900.0, objc2_app_kit::NSLayoutConstraintOrientation::Horizontal);
        column.add(&grid, 10.0);
        if let Some(note) = &sources.note {
            column.add(&text(mtm, note, 11.0, true), 10.0);
        }
    }
    for (at, app) in unrecorded.iter().enumerate() {
        let icon = picture(Some(&app.bundle_id));
        let name = cell(&app.name, 13.0, false);
        let times = cell(&app.detail(), 12.0, true);
        let filler = NSView::new(mtm);
        filler.setContentHuggingPriority_forOrientation(1.0, objc2_app_kit::NSLayoutConstraintOrientation::Horizontal);
        let choose = button(mtm, controller, "Set Up…", None, sel!(appChoice:), &format!("Set up recording in {}", app.name));
        choose.setTag(at as isize);
        let parts: [&NSView; 5] = [&icon, &name, &times, &filler, &choose];
        let row = row_of(mtm, &parts, 10.0, NSLayoutAttribute::CenterY);
        row.setCustomSpacing_afterView(APP_GAP, &icon);
        column.add_wide(&row, 8.0);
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
    match &empty.action {
        Some(report_model::EmptyAction::Press(name, does)) => {
            block.setCustomSpacing_afterView(16.0, &words);
            let press = button(mtm, controller, name, None, sel!(emptyAction:), name);
            press.setTag(report_model::EmptyDoes::ALL.iter().position(|each| each == does).map_or(-1, |at| at as isize));
            accented(&press);
            block.addArrangedSubview(&press);
        }
        Some(report_model::EmptyAction::Busy(step)) => {
            block.setCustomSpacing_afterView(16.0, &words);
            let going = text(mtm, step, 13.0, true);
            block.addArrangedSubview(&row_of(mtm, &[&**crate::form::spinner(mtm) as &NSView, &**going as &NSView], 8.0, NSLayoutAttribute::CenterY));
        }
        None => {}
    }
    if let Some(setup) = setup {
        block.setCustomSpacing_afterView(24.0, &words);
        let steps = setup_steps(mtm, controller, setup);
        block.addArrangedSubview(&steps);
        block.setCustomSpacing_afterView(22.0, &steps);
        let closing = text(mtm, &setup.closing, 13.0, true);
        closing.setAlignment(NSTextAlignment::Center);
        closing.setHidden(setup.closing.is_empty());
        block.addArrangedSubview(&closing);
        if setup.practice {
            block.setCustomSpacing_afterView(12.0, &closing);
            let practise = button(mtm, controller, "Try Practice Now", None, sel!(emptyAction:), "Try Practice Now");
            practise.setTag(report_model::EmptyDoes::ALL.iter().position(|each| *each == report_model::EmptyDoes::Practise).map_or(-1, |at| at as isize));
            accented(&practise);
            block.addArrangedSubview(&practise);
        }
        // As wide as it reads well, and no wider than the page: text set large would ask
        // for more than a narrow window has.
        let wide = steps.widthAnchor().constraintEqualToConstant(SETUP_WIDTH * SCALE.get());
        wide.setPriority(600.0);
        activate(&[
            wide,
            steps.widthAnchor().constraintLessThanOrEqualToAnchor(&block.widthAnchor()),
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

/// What has to be in place for a first report, a line for each: what it is, and at its end
/// the one control that puts it right, or a tick where it is in place.
fn setup_steps(mtm: MainThreadMarker, controller: &Controller, setup: &Setup) -> Retained<NSStackView> {
    let lines = NSStackView::new(mtm);
    lines.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    lines.setAlignment(NSLayoutAttribute::Leading);
    lines.setSpacing(16.0);
    // One button has the accent: the first thing still to do.
    let main = setup.steps.iter().position(|step| matches!(step.end, StepEnd::Press(_)));
    let keep = |view: &NSView| view.setContentHuggingPriority_forOrientation(900.0, objc2_app_kit::NSLayoutConstraintOrientation::Horizontal);
    for (at, step) in setup.steps.iter().enumerate() {
        let title = text(mtm, &step.title, 13.0, false);
        // SAFETY: a constant of AppKit.
        title.setFont(Some(&NSFont::systemFontOfSize_weight(13.0 * SCALE.get(), unsafe { NSFontWeightSemibold })));
        if step.end == StepEnd::Done {
            title.setAccessibilityLabel(Some(&ns(&format!("{}, done", step.title))));
        }
        let detail = text(mtm, &step.detail, 12.0, true);
        let words = if step.detail.is_empty() { column_of(mtm, &[(&title, 0.0)]) } else { column_of(mtm, &[(&title, 2.0), (&detail, 0.0)]) };
        // What is pressed stands at the line's end, under the one above it, however short the words.
        let filler = NSView::new(mtm);
        filler.setContentHuggingPriority_forOrientation(1.0, objc2_app_kit::NSLayoutConstraintOrientation::Horizontal);
        filler.setContentCompressionResistancePriority_forOrientation(1.0, objc2_app_kit::NSLayoutConstraintOrientation::Horizontal);
        let mut parts: Vec<Retained<NSView>> = vec![Retained::into_super(words), filler];
        match &step.end {
            StepEnd::Languages => {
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
                popup.setAccessibilityLabel(Some(&ns("Language you practice")));
                popup.setToolTip(Some(&ns("Speech in any other language is left out")));
                keep(&popup);
                parts.push(Retained::into_super(Retained::into_super(Retained::into_super(popup))));
            }
            StepEnd::Press(name) => {
                let press = button(mtm, controller, name, None, sel!(setupAction:), &format!("{}: {name}", step.title));
                press.setTag(at as isize);
                if main == Some(at) {
                    accented(&press);
                }
                keep(&press);
                parts.push(Retained::into_super(Retained::into_super(press)));
            }
            StepEnd::Switch(on) => {
                let switch = objc2_app_kit::NSSwitch::new(mtm);
                switch.setControlSize(objc2_app_kit::NSControlSize::Mini);
                crate::form::set_switch(&switch, *on);
                switch.setTag(at as isize);
                // SAFETY: the controller implements the selector and outlives the control.
                unsafe {
                    switch.setTarget(target(controller));
                    switch.setAction(Some(sel!(setupAction:)));
                }
                switch.setAccessibilityLabel(Some(&ns(&step.title)));
                switch.setAccessibilityHelp(Some(&ns(&step.detail)));
                keep(&switch);
                parts.push(Retained::into_super(Retained::into_super(switch)));
            }
            StepEnd::Busy => parts.push(Retained::into_super(crate::form::spinner(mtm))),
            StepEnd::Done => {
                if let Some(image) = NSImage::imageWithSystemSymbolName_accessibilityDescription(&ns("checkmark.circle.fill"), None) {
                    let mark = NSImageView::imageViewWithImage(&image, mtm);
                    // SAFETY: a constant of AppKit.
                    mark.setSymbolConfiguration(Some(&NSImageSymbolConfiguration::configurationWithPointSize_weight(17.0, unsafe { NSFontWeightRegular })));
                    mark.setContentTintColor(Some(&NSColor::systemGreenColor()));
                    // The step's name says that it is done.
                    hide_from_voiceover(&mark);
                    keep(&mark);
                    parts.push(Retained::into_super(Retained::into_super(mark)));
                }
            }
            StepEnd::Nothing => {}
        }
        let views: Vec<&NSView> = parts.iter().map(|view| &**view).collect();
        let line = row_of(mtm, &views, 12.0, NSLayoutAttribute::CenterY);
        lines.addArrangedSubview(&line);
        activate(&[line.widthAnchor().constraintEqualToAnchor(&lines.widthAnchor())]);
    }
    lines
}

/// The headword with its sounds beside it, on one line of writing, and the bookmark at the
/// line's end.
fn title_line(column: &Column, page: &Page, marked: Option<bool>) {
    let (mtm, controller) = (column.mtm, column.controller);
    let title = headword(mtm, &page.title);
    let mut line: Vec<Retained<NSView>> = vec![Retained::into_super(Retained::into_super(title.clone()))];
    if let Some((sounds, marks)) = &page.sounds {
        let sounds = sounds_line(mtm, sounds, marks, 19.0);
        // In a narrow window it is the sounds that give way.
        sounds.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
        sounds.setContentCompressionResistancePriority_forOrientation(250.0, objc2_app_kit::NSLayoutConstraintOrientation::Horizontal);
        line.push(Retained::into_super(Retained::into_super(sounds)));
    }
    if line.len() == 1 && marked.is_none() {
        column.add(&title, 4.0);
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
    column.add_wide(&row_of(mtm, &parts, 12.0, NSLayoutAttribute::FirstBaseline), 4.0);
}

/// What can be done with the page's word, each by its name: a try of it, and what there is
/// to hear, the Mac's voice and the person's own. A try's result opens under them. The page
/// of a sound has the Mac's voice alone, saying its example.
fn word_actions(column: &Column, shown: &Shown) {
    let (mtm, controller, page) = (column.mtm, column.controller, &shown.page);
    let mut line: Vec<Retained<NSView>> = Vec::new();
    let recording = shown.recording == Some(Spot::Word);
    if page.practice.is_some() {
        let record = if recording {
            let stop = button(mtm, controller, "Stop", Some(super::parts::STOP), sel!(practice:), "Stop recording");
            recording_ink(&stop);
            stop
        } else {
            let record = button(mtm, controller, "Record", Some(Round::Say.symbol()), sel!(practice:), "Record yourself saying the word: practice, which is not counted in your speech");
            // One microphone at a time. In the accent a button that cannot be pressed is a
            // paler one, and its name is not to be read on it.
            if shown.recording.is_none() { accented(&record) } else { record.setEnabled(false) }
            record
        };
        record.setTag(-1);
        line.push(Retained::into_super(Retained::into_super(record)));
    }
    if recording {
        line.push(Retained::into_super(hearing(mtm)));
    } else if shown.awaited == Some(Spot::Word) {
        line.push(Retained::into_super(Retained::into_super(text(mtm, "Scoring…", 13.0, true))));
    } else {
        let mut hear = |title: &str, what: Round, action, tag: isize, spoken: &str| {
            let hear = button(mtm, controller, title, Some(what.symbol()), action, spoken);
            hear.setToolTip(Some(&ns(spoken)));
            hear.setTag(tag);
            hear.setEnabled(shown.recording.is_none());
            line.push(Retained::into_super(Retained::into_super(hear)));
        };
        if let Some(say) = &page.say {
            let title = if page.practice.is_some() { "Mac’s Voice".to_owned() } else { format!("Hear “{say}”") };
            hear(&title, Round::Model, sel!(hearIt:), -1, &format!("“{say}”, said by the Mac"));
        }
        if page.hear_word && !page.sentences.is_empty() {
            hear("In Your Speech", Round::Mine, sel!(hearMine:), -1, "The word as you said it in your speech");
        }
        if let Some(made_at) = shown.best {
            let which = format!("Your best try of the word alone, on {}", dates::day(local_time(made_at).date_naive(), Form::Short));
            hear("Best Try", Round::Mine, sel!(hearBest:), -1, &which);
        }
    }
    let parts: Vec<&NSView> = line.iter().map(|view| &**view).collect();
    column.add(&row_of(mtm, &parts, 8.0, NSLayoutAttribute::CenterY), 12.0);
    if let Some((_, outcome)) = shown.attempt.as_ref().filter(|(at, _)| *at == Spot::Word) {
        let result = try_plate(mtm, controller, outcome, page, shown.recording.is_none());
        // The last try stands back until the next one, said or being said, has its result.
        result.setAlphaValue(if shown.awaited == Some(Spot::Word) { 0.5 } else { 1.0 });
        column.add_wide(&result, 8.0);
    }
}

/// The way through time: to the stretch before the chart's, to the one that ends with the
/// newest day that has a rating, and to the one after. Not "Today": today's speech is rated
/// tonight, so today is the one day that is sure to be empty.
fn speech_steps(mtm: MainThreadMarker, controller: &Controller, speech: &Speech) -> Retained<NSSegmentedControl> {
    let whole = report_model::span_name(speech.span).to_lowercase();
    let latest = match speech.span {
        Span::Day => "The latest day that has a rating".to_owned(),
        _ => format!("The {whole} up to the latest day that has a rating"),
    };
    let steps = pair(
        mtm,
        controller,
        ["chevron.left", "chevron.right"],
        [&format!("The {whole} before"), &format!("The {whole} after")],
        sel!(periodStep:),
    );
    // Its middle has a word between the two arrows.
    steps.setSegmentCount(3);
    let after = steps.imageForSegment(1);
    steps.setImage_forSegment(None, 1);
    steps.setLabel_forSegment(&ns("Latest"), 1);
    steps.setToolTip_forSegment(Some(&ns(&latest)), 1);
    steps.setWidth_forSegment(0.0, 1);
    steps.setImage_forSegment(after.as_deref(), 2);
    steps.setToolTip_forSegment(Some(&ns(&format!("The {whole} after"))), 2);
    steps.setWidth_forSegment(34.0, 2);
    steps.setEnabled_forSegment(speech.earlier, 0);
    steps.setEnabled_forSegment(speech.latest.is_some(), 1);
    steps.setEnabled_forSegment(speech.later, 2);
    steps.setAccessibilityLabel(Some(&ns("The time shown")));
    steps
}

/// The chart of speech: how much time it holds, with the way through it; its rating set
/// large, beside how it stands against the time before; and the chart.
fn speech_part(column: &Column, speech: &Speech) {
    let mtm = column.mtm;
    let names: Vec<&str> = Span::ALL.iter().map(|span| report_model::span_name(*span)).collect();
    let chosen = Span::ALL.iter().position(|span| *span == speech.span).unwrap_or(0);
    let spans = choice(mtm, column.controller, &names, chosen, sel!(spanChanged:), "How much time the chart holds");
    let steps = speech_steps(mtm, column.controller, speech);
    let filler = NSView::new(mtm);
    filler.setContentHuggingPriority_forOrientation(1.0, objc2_app_kit::NSLayoutConstraintOrientation::Horizontal);
    column.add_wide(&row_of(mtm, &[&**spans as &NSView, &filler, &**steps as &NSView], 12.0, NSLayoutAttribute::CenterY), 14.0);
    let rating = rating_value(mtm, &speech.value, speech.grade, &speech.compared);
    if speech.thin {
        rating.dot.setTextColor(Some(&chart::ungraded()));
    }
    rating.row.setToolTip(Some(&ns(&speech.help)));
    rating.row.setAccessibilityHelp(Some(&ns(&speech.help)));
    column.add(&rating.row, 6.0);
    // A bar is the way into the stretch it stands for: a month of the year, the week of a
    // day of the month, a day of the week.
    if speech.charted {
        let opens: Vec<bool> = speech.opens.iter().map(Option::is_some).collect();
        column.add_wide(&chart_view(mtm, &speech.chart, opens), 8.0);
    }
    if !speech.note.is_empty() {
        column.add(&text(mtm, &speech.note, 12.0, true), 10.0);
    }
}

/// A chart at the size of the page's text, whose bars that open something can be clicked.
fn chart_view(mtm: MainThreadMarker, chart: &chart::Chart, opens: Vec<bool>) -> Retained<ChartView> {
    let chart = chart::Chart { scale: SCALE.get(), ..chart.clone() };
    let tall = chart.height();
    let view = if opens.contains(&true) { ChartView::clickable(mtm, chart, opens, super::open_bar) } else { ChartView::new(mtm, chart) };
    view.setTranslatesAutoresizingMaskIntoConstraints(false);
    activate(&[view.heightAnchor().constraintEqualToConstant(tall)]);
    view
}

/// What the large number is of. It is not a share of anything, and the percents beside it on
/// the page are: a number without a name was taken for one of them.
const RATED: &str = "Pronunciation";

/// A rating set large, with a dot of its colour, and beside it what it is and how it stands;
/// its parts are kept, for the one that is set again where it stands as a text is read.
struct RatingValue {
    row: Retained<NSStackView>,
    value: Retained<NSTextField>,
    dot: Retained<NSTextField>,
    beside: Retained<NSTextField>,
}

impl RatingValue {
    /// The session's rating, where there is one; while one can come (`keeps`) the row keeps
    /// its room without.
    fn set(&self, rated: Option<&report_model::Rated>, keeps: bool) {
        self.row.setHidden(rated.is_none() && !keeps);
        self.row.setAlphaValue(if rated.is_some() { 1.0 } else { 0.0 });
        self.row.setAccessibilityElement(rated.is_some());
        let Some(rated) = rated else { return };
        self.value.setStringValue(&ns(&rated.value));
        self.beside.setStringValue(&ns(&rated.of));
        self.dot.setTextColor(Some(&chart::graded(rated.grade)));
        self.row.setAccessibilityLabel(Some(&ns(&format!("{RATED} {}, {}", rated.value, rated.of))));
        self.row.setToolTip(Some(&ns(&format!("Your rating, {}, out of 100", rated.of))));
    }
}

/// The rating of the session, beside the microphone: the same number and dot, at the row's
/// end, in a place of its own whatever stands before it.
fn rating_now(mtm: MainThreadMarker, now: Option<&report_model::Rated>, keeps: bool) -> RatingValue {
    let rating = rating_value(mtm, "00", Some(1.0), "this session");
    rating.row.setContentHuggingPriority_forOrientation(900.0, objc2_app_kit::NSLayoutConstraintOrientation::Horizontal);
    rating.set(now, keeps);
    rating
}

fn rating_value(mtm: MainThreadMarker, value: &str, grade: Option<f64>, beside: &str) -> RatingValue {
    let scale = SCALE.get();
    let number = NSTextField::labelWithString(&ns(value), mtm);
    // SAFETY: a constant of AppKit.
    number.setFont(Some(&NSFont::monospacedDigitSystemFontOfSize_weight(34.0 * scale, unsafe { NSFontWeightSemibold })));
    let dot = NSTextField::labelWithString(&ns("●"), mtm);
    dot.setFont(Some(&NSFont::systemFontOfSize(13.0 * scale)));
    dot.setHidden(grade.is_none());
    if let Some(grade) = grade {
        dot.setTextColor(Some(&chart::graded(grade)));
    }
    let name = NSTextField::labelWithString(&ns(RATED), mtm);
    // SAFETY: a constant of AppKit.
    name.setFont(Some(&NSFont::systemFontOfSize_weight(13.0 * scale, unsafe { NSFontWeightSemibold })));
    let what = NSTextField::labelWithString(&ns(beside), mtm);
    what.setFont(Some(&NSFont::systemFontOfSize(13.0 * scale)));
    what.setTextColor(Some(&NSColor::secondaryLabelColor()));
    what.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    what.setHidden(beside.is_empty());
    let lines = column_of(mtm, &[(&**name as &NSView, 1.0), (&**what as &NSView, 0.0)]);
    let row = row_of(mtm, &[&**number as &NSView, &**dot as &NSView, &**lines as &NSView], 8.0, NSLayoutAttribute::CenterY);
    // The number says what the dot's colour repeats, and the row says all of it.
    for part in [&**number as &NSView, &**dot as &NSView, &**name as &NSView, &**what as &NSView] {
        hide_from_voiceover(part);
    }
    row.setAccessibilityElement(true);
    // SAFETY: a constant of AppKit.
    row.setAccessibilityRole(Some(unsafe { objc2_app_kit::NSAccessibilityStaticTextRole }));
    // One thing to VoiceOver: "Pronunciation 84, up from 81 the week before". A dash is not a word.
    let value = if grade.is_some() { format!("{RATED} {value}") } else { "No rating".to_owned() };
    row.setAccessibilityLabel(Some(&ns(&if beside.is_empty() { value } else { format!("{value}, {beside}") })));
    RatingValue { row, value: number, dot, beside: what }
}

/// The bookmarked words: their order, then the words, under their letters when they are many.
fn glossary_part(column: &Column, glossary: &Glossary) {
    let mtm = column.mtm;
    column.space(14.0);
    let order = order_control(mtm, column.controller, glossary);
    if glossary.practice {
        let filler = NSView::new(mtm);
        filler.setContentHuggingPriority_forOrientation(1.0, objc2_app_kit::NSLayoutConstraintOrientation::Horizontal);
        let practice = button(mtm, column.controller, "Practice These Words", None, sel!(practiceBookmarks:), "Practice These Words");
        practice.setToolTip(Some(&ns("Read aloud sentences of your own that have them")));
        practice.setAccessibilityHelp(Some(&ns("Read aloud sentences of your own that have them")));
        let views = [&**order as &NSView, &filler, &**practice as &NSView];
        column.add_within(&row_of(mtm, &views, 12.0, NSLayoutAttribute::CenterY), 14.0, COLUMN);
    } else {
        column.add(&order, 14.0);
    }
    let mut at = 0;
    for group in &glossary.groups {
        if let Some(letter) = &group.letter {
            column.space(22.0);
            let letter = prose(mtm, letter, 22.0, false);
            // SAFETY: a constant of AppKit.
            letter.setFont(Some(&serif(22.0 * SCALE.get(), unsafe { NSFontWeightBold }, false)));
            column.add(&letter, 3.0);
            column.add_wide(&rule(mtm), 8.0);
        }
        word_list(column, &group.words, at);
        at += group.words.len();
    }
}

/// The order of the bookmarked words, over them.
fn order_control(mtm: MainThreadMarker, controller: &Controller, glossary: &Glossary) -> Retained<NSSegmentedControl> {
    let names: Vec<&str> = history::WordOrder::ALL.iter().map(|order| report_model::order_name(*order)).collect();
    let chosen = history::WordOrder::ALL.iter().position(|order| *order == glossary.order).unwrap_or(0);
    choice(mtm, controller, &names, chosen, sel!(orderChanged:), "The order of the words")
}

/// The words of the stretch the chart shows, a row for each, and the way to more of them.
fn words_part(column: &Column, words: &WordsPart) {
    let mtm = column.mtm;
    column.part(words.heading);
    if words.rows.is_empty() && words.more == 0 {
        column.add(&text(mtm, words.none, 13.0, true), 10.0);
        return;
    }
    word_list(column, &words.rows, 0);
    column.space(10.0);
    if words.more > 0 {
        let step = words.more.min(report_model::WORDS_STEP);
        let title = format!("Show {step} More");
        let more = button(mtm, column.controller, &title, None, sel!(moreWords:), &title);
        more.setAccessibilityHelp(Some(&ns(&format!("{} more words were said in this time", words.more))));
        column.add(&more, 10.0);
    }
}

/// A button without a frame, set so that its words begin where the page's other lines do:
/// it keeps a little `room` before them.
fn flush(mtm: MainThreadMarker, button: &NSButton, room: f64) -> Retained<NSView> {
    let place = NSView::new(mtm);
    button.setTranslatesAutoresizingMaskIntoConstraints(false);
    place.addSubview(button);
    activate(&[
        button.leadingAnchor().constraintEqualToAnchor_constant(&place.leadingAnchor(), -room),
        button.trailingAnchor().constraintEqualToAnchor(&place.trailingAnchor()),
        button.topAnchor().constraintEqualToAnchor(&place.topAnchor()),
        button.bottomAnchor().constraintEqualToAnchor(&place.bottomAnchor()),
    ]);
    place
}

/// A list of words, wherever a page has one: a row for each, all of it the way to the word's
/// page. `first` is the place of its first word among all the words the page lists.
fn word_list(column: &Column, words: &[WordRow], first: usize) {
    for (at, row) in words.iter().enumerate() {
        // A word and its number are far apart: the line between two rows leads from one to
        // the other.
        if at > 0 {
            column.add_within(&rule(column.mtm), 0.0, COLUMN);
        }
        column.add_within(&word_row(column.mtm, column.controller, row, first + at), 0.0, COLUMN);
    }
}

/// Where a list's numbers end, so that they stand in one column near their words.
const NUMBERS: f64 = 330.0;
/// The room of a number: "100%", or of a day "12 of 14".
const NUMBER: f64 = 56.0;

/// One word of a list: its name and its sounds; how often it comes out right; and the times
/// it was said, with how that is against the stretch before. The whole row opens the word's
/// page; the name is the button that does it, and says the row to VoiceOver.
fn word_row(mtm: MainThreadMarker, controller: &Controller, row: &WordRow, at: usize) -> Retained<OpenRow> {
    let scale = SCALE.get();
    let open = button(mtm, controller, &row.word, None, sel!(openWord:), &row.word);
    open.setBordered(false);
    // In the colour of text: a button without a frame would set its words in grey.
    let title = NSMutableAttributedString::initWithString(NSMutableAttributedString::alloc(), &ns(&row.word));
    let whole = NSRange::new(0, title.length());
    // SAFETY: the attribute names are AppKit's and each value is of the class its name takes.
    unsafe {
        title.addAttribute_value_range(NSFontAttributeName, &serif(18.0 * scale, NSFontWeightRegular, false), whole);
        title.addAttribute_value_range(objc2_app_kit::NSForegroundColorAttributeName, &NSColor::labelColor(), whole);
    }
    open.setAttributedTitle(&title);
    open.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    open.setTag(at as NSInteger);
    open.setAccessibilityLabel(Some(&ns(&row.spoken)));
    open.setAccessibilityHelp(Some(&ns("Opens the word's page")));
    open.setContentCompressionResistancePriority_forOrientation(250.0, objc2_app_kit::NSLayoutConstraintOrientation::Horizontal);

    let symbol = |name: &str, size: f64, tint: Retained<NSColor>| -> Retained<NSView> {
        let Some(image) = NSImage::imageWithSystemSymbolName_accessibilityDescription(&ns(name), None) else { return NSView::new(mtm) };
        let mark = NSImageView::imageViewWithImage(&image, mtm);
        // SAFETY: a constant of AppKit.
        mark.setSymbolConfiguration(Some(&NSImageSymbolConfiguration::configurationWithPointSize_weight(size * scale, unsafe { NSFontWeightSemibold })));
        mark.setContentTintColor(Some(&tint));
        Retained::into_super(Retained::into_super(mark))
    };
    let filler = NSView::new(mtm);
    filler.setContentHuggingPriority_forOrientation(1.0, objc2_app_kit::NSLayoutConstraintOrientation::Horizontal);
    let mut name: Vec<Retained<NSView>> = vec![flush(mtm, &open, 2.0)];
    if let Some((sounds, marks)) = &row.sounds {
        let sounds = sounds_line(mtm, sounds, marks, 15.0);
        // The row takes the click, wherever on it; and in a narrow window this gives way.
        sounds.setSelectable(false);
        sounds.setMaximumNumberOfLines(1);
        sounds.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
        cut_at_the_end(&sounds);
        sounds.setContentCompressionResistancePriority_forOrientation(200.0, objc2_app_kit::NSLayoutConstraintOrientation::Horizontal);
        hide_from_voiceover(&sounds);
        name.push(Retained::into_super(Retained::into_super(sounds)));
    }
    name.push(filler);
    let views: Vec<&NSView> = name.iter().map(|view| &**view).collect();
    let name = row_of(mtm, &views, 6.0, NSLayoutAttribute::CenterY);
    let now = NSTextField::labelWithString(&ns(row.now.as_deref().unwrap_or_default()), mtm);
    // SAFETY: a constant of AppKit.
    now.setFont(Some(&NSFont::monospacedDigitSystemFontOfSize_weight(14.0 * scale, unsafe { NSFontWeightMedium })));
    now.setAlignment(NSTextAlignment::Right);
    // What the share is made of, a block for each time: the number is by its word, and how
    // much there is behind it in the room after them.
    let turns = chart::TurnsView::new(mtm, &row.turns, row.change.as_deref(), &row.unsaid, scale);
    let beside = 6.0;
    let named = name.widthAnchor().constraintEqualToConstant((NUMBERS - NUMBER) * scale - beside);
    named.setPriority(500.0);
    // In a narrow window the name's column gives way, and never all of what comes after it.
    let least = turns.widthAnchor().constraintGreaterThanOrEqualToConstant(150.0);
    least.setPriority(600.0);
    let mut widths = vec![named, least, now.widthAnchor().constraintEqualToConstant(NUMBER * scale), turns.heightAnchor().constraintEqualToConstant(24.0 * scale)];
    // The mark of a row that leads somewhere, as a row of System Settings has it.
    let leads = symbol("chevron.right", 10.0, NSColor::tertiaryLabelColor());
    widths.push(leads.widthAnchor().constraintEqualToConstant(10.0 * scale));
    // The word's button says the row.
    for part in [&**now as &NSView, &**turns as &NSView, &*leads] {
        hide_from_voiceover(part);
    }
    let line = row_of(mtm, &[&**name as &NSView, &**now as &NSView, &**turns as &NSView, &*leads], beside, NSLayoutAttribute::CenterY);
    line.setCustomSpacing_afterView(20.0 * scale, &now);
    widths.push(line.heightAnchor().constraintEqualToConstant(38.0 * scale));
    activate(&widths);
    let whole = OpenRow::new(mtm, &line, &open);
    whole.setToolTip(Some(&ns(&row.spoken)));
    whole
}

/// The sentences the page's word was said in, a line for each: a microphone before it, which
/// takes a try of it, and what there is to hear of it after it, the Mac's voice saying it,
/// then the person's own. A try's result opens under its own line. The word alone is said
/// at the top of the page, and is the one with the accent.
fn say_part(column: &Column, shown: &Shown) {
    let (mtm, controller, page) = (column.mtm, column.controller, &shown.page);
    let all = page.sentences.len();
    let way = page.reads.then(|| {
        let title = if all == 1 { "Practice This Sentence" } else { "Practice These Sentences" };
        way_to(mtm, controller, title, sel!(readWord:), "Opens Practice with them, to read for a score", 0)
    });
    column.part_with("Sentences", way.as_deref());
    // A try of one of the last ones keeps its place, whatever was asked for.
    let tried = [shown.recording, shown.awaited, shown.attempt.as_ref().map(|(at, _)| *at)];
    let after_the_first = |spot: &Option<Spot>| matches!(spot, Some(Spot::Sentence(index)) if *index >= report_model::SENTENCES_FIRST);
    let first = report_model::sentences_shown(all, shown.whole || tried.iter().any(after_the_first));
    for (index, sentence) in page.sentences.iter().enumerate().take(first) {
        let words = NSStackView::new(mtm);
        words.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        words.setAlignment(NSLayoutAttribute::Leading);
        words.setSpacing(3.0);
        // A person's own sentence, set as a dictionary sets its examples.
        words.addArrangedSubview(&sentence_line(mtm, &sentence.text, sentence.mark, &sentence.weak_places, sentence.line, 16.0));
        if !sentence.source.is_empty() {
            let source = text(mtm, &sentence.source, 11.0, true);
            // How the word came out is an underline to the eye, which is not read aloud.
            source.setAccessibilityLabel(Some(&ns(&format!("{}, {}", if sentence.weak { "Weak" } else { "Right" }, sentence.source))));
            match &sentence.app {
                Some(app) => {
                    let icon = app_picture(mtm, Some(app), 14.0);
                    words.addArrangedSubview(&row_of(mtm, &[&**icon as &NSView, &**source as &NSView], 3.0, NSLayoutAttribute::CenterY));
                }
                None => words.addArrangedSubview(&source),
            }
        }
        let spoken = match sentence.line {
            Some(line) => format!("Record yourself saying: {}", report_model::part_of(&sentence.text, line)),
            None => String::new(),
        };
        let heard = sentence_heard(mtm, controller, page, index, shown.recording.is_none());
        column.add_wide(&say_line(column, shown, index, &spoken, &words, &heard), 12.0);
    }
    if first < all {
        let title = format!("Show {} More", all - first);
        let more = button(mtm, controller, &title, None, sel!(moreSentences:), &title);
        more.setAccessibilityHelp(Some(&ns("The other sentences you said the word in")));
        column.add(&more, 4.0);
    }
    column.space(4.0);
}

/// The way to where what a part of the page holds is practised, at the end of its label's line:
/// words and the mark of what leads to another page, with no frame. In one, before the
/// sentences, it was taken for one more thing to play. `what` is said under the pointer.
fn way_to(mtm: MainThreadMarker, controller: &Controller, title: &str, action: objc2::runtime::Sel, what: &str, tag: isize) -> Retained<NSView> {
    let way = button(mtm, controller, title, Some("chevron.right"), action, what);
    way.setBordered(false);
    way.setImagePosition(NSCellImagePosition::ImageTrailing);
    // SAFETY: a constant of AppKit.
    way.setSymbolConfiguration(Some(&NSImageSymbolConfiguration::configurationWithPointSize_weight(10.0, unsafe { NSFontWeightSemibold })));
    way.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
    let words = NSMutableAttributedString::initWithString(NSMutableAttributedString::alloc(), &ns(&format!("{title} ")));
    let whole = NSRange::new(0, words.length());
    // SAFETY: the attribute names are AppKit's and each value is of the class its name takes.
    unsafe {
        words.addAttribute_value_range(NSFontAttributeName, &NSFont::systemFontOfSize(13.0 * SCALE.get()), whole);
        words.addAttribute_value_range(objc2_app_kit::NSForegroundColorAttributeName, &NSColor::labelColor(), whole);
    }
    way.setAttributedTitle(&words);
    way.setAccessibilityLabel(Some(&ns(title)));
    way.setToolTip(Some(&ns(what)));
    way.setTag(tag);
    Retained::into_super(Retained::into_super(way))
}

/// What there is to hear of a sentence, for its line's end: the Mac's voice saying what
/// the line asks for, and the sentence as the person said it. Neither while a microphone of the
/// page is open (`on`): it would hear them.
fn sentence_heard(mtm: MainThreadMarker, controller: &Controller, page: &Page, index: usize, on: bool) -> Vec<Retained<NSView>> {
    let sentence = &page.sentences[index];
    // Among several of each, VoiceOver says which sentence a button is of.
    let said = report_model::model_says(page, Some(index)).unwrap_or_default();
    let model = quiet_button(mtm, controller, Round::Model, sel!(hearIt:), "Hear it in the Mac’s voice");
    model.setTag(index as NSInteger);
    model.setAccessibilityLabel(Some(&ns(&format!("Hear the Mac say: {said}"))));
    let mine = quiet_button(mtm, controller, Round::Mine, sel!(hearMine:), "Hear it as you said it");
    mine.setTag(index as NSInteger);
    mine.setAccessibilityLabel(Some(&ns(&format!("Hear yourself say: {}", sentence.text))));
    model.setEnabled(on);
    mine.setEnabled(on);
    vec![Retained::into_super(Retained::into_super(model)), Retained::into_super(Retained::into_super(mine))]
}

/// How tall a line of a sentence of this size is, as `sentence_line` sets one.
fn line_tall(size: f64, italic: bool) -> f64 {
    // SAFETY: a constant of AppKit.
    let face = serif(size * SCALE.get(), unsafe { NSFontWeightRegular }, italic);
    face.ascender() - face.descender() + face.leading()
}

/// The room over a line's words that brings their first line, `tall` high, level with the
/// middle of the buttons beside it: the words may run on under it, and the buttons stay at
/// the top.
fn level_with_buttons(tall: f64) -> objc2_foundation::NSEdgeInsets {
    objc2_foundation::NSEdgeInsets { top: ((QUIET - tall) / 2.0).max(0.0), left: 0.0, bottom: 0.0, right: 0.0 }
}

/// One sentence there is to say: its microphone, the sentence (`body`), what is on its way
/// or came of a try of it under that, and `after` at the line's end. A line with nothing to
/// say again (`spoken` empty) has no microphone, and keeps its place.
fn say_line(column: &Column, shown: &Shown, index: usize, spoken: &str, body: &NSView, after: &[Retained<NSView>]) -> Retained<NSStackView> {
    let (mtm, controller) = (column.mtm, column.controller);
    let spot = Spot::Sentence(index);
    let recording = shown.recording == Some(spot);
    let (what, says) = if recording { (Round::Stop, "Stop recording") } else { (Round::Say, spoken) };
    let mic = quiet_button(mtm, controller, what, sel!(practice:), says);
    mic.setTag(index as NSInteger);
    // One microphone at a time: the others wait for the try being said.
    mic.setEnabled(shown.recording.is_none_or(|open| open == spot));
    if spoken.is_empty() {
        mic.setHidden(true);
    }

    let under = NSStackView::new(mtm);
    under.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    under.setAlignment(NSLayoutAttribute::Leading);
    under.setSpacing(8.0);
    under.setEdgeInsets(level_with_buttons(line_tall(16.0, true)));
    under.addArrangedSubview(body);
    if recording {
        under.addArrangedSubview(&hearing(mtm));
    } else if shown.awaited == Some(spot) {
        under.addArrangedSubview(&text(mtm, "Scoring…", 12.0, true));
    }
    if let Some((_, outcome)) = shown.attempt.as_ref().filter(|(at, _)| *at == spot) {
        let result = try_plate(mtm, controller, outcome, &shown.page, shown.recording.is_none());
        // The last try stands back until the next one, said or being said, has its result.
        result.setAlphaValue(if shown.awaited == Some(spot) { 0.5 } else { 1.0 });
        under.addArrangedSubview(&result);
        activate(&[result.widthAnchor().constraintEqualToAnchor(&under.widthAnchor())]);
    }
    under.setContentHuggingPriority_forOrientation(1.0, objc2_app_kit::NSLayoutConstraintOrientation::Horizontal);

    let mut parts: Vec<&NSView> = vec![&**mic as &NSView, &**under as &NSView];
    parts.extend(after.iter().map(|view| &**view));
    let line = row_of(mtm, &parts, 8.0, NSLayoutAttribute::Top);
    // What the line is takes the room, so that what there is to hear stands at its end.
    line.setDistribution(objc2_app_kit::NSStackViewDistribution::Fill);
    line
}

/// What stands beside the button of a try while its microphone is open: that it listens, and
/// how well it hears, as on the Practice page.
fn hearing(mtm: MainThreadMarker) -> Retained<NSStackView> {
    let note = text(mtm, super::heard::LISTENING, 13.0, true);
    row_of(mtm, &[&**note as &NSView, &super::heard::marks(mtm, &note)], 10.0, NSLayoutAttribute::CenterY)
}

/// The dot of how a try came out, before the words that say it: as a sentence that was read
/// has before its rating.
fn verdict_mark(mtm: MainThreadMarker, verdict: report_model::Verdicts, size: f64) -> Option<Retained<NSImageView>> {
    let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(&ns("circle.fill"), None)?;
    let mark = NSImageView::imageViewWithImage(&image, mtm);
    // SAFETY: a constant of AppKit.
    mark.setSymbolConfiguration(Some(&NSImageSymbolConfiguration::configurationWithPointSize_weight(size * SCALE.get(), unsafe { NSFontWeightMedium })));
    let tint = match verdict {
        report_model::Verdicts::Right => NSColor::systemGreenColor(),
        report_model::Verdicts::Almost => NSColor::systemOrangeColor(),
        report_model::Verdicts::Wrong => NSColor::systemRedColor(),
    };
    mark.setContentTintColor(Some(&tint));
    hide_from_voiceover(&mark);
    Some(mark)
}

/// A try's result on a plate of its own, under what it was a try of, in one line: how it
/// came out, in the face of what is read and larger than what is under it, because it is what
/// the page was opened for; and beside it the button that plays the try back, unless a microphone is open (`on`).
/// Under it only what the page does not have already.
fn try_plate(mtm: MainThreadMarker, controller: &Controller, outcome: &Outcome, page: &Page, on: bool) -> Retained<Plate> {
    let scale = SCALE.get();
    let came_to = report_model::verdicted(outcome);
    let across = objc2_app_kit::NSLayoutConstraintOrientation::Horizontal;
    let mut head: Vec<Retained<NSView>> = Vec::new();
    if let Some(mark) = came_to.mark.and_then(|mark| verdict_mark(mtm, mark, 11.0)) {
        head.push(Retained::into_super(Retained::into_super(mark)));
    }
    let size = match (came_to.mark, outcome) {
        // The words are a sentence, and wrap: what went wrong with a try that has no verdict.
        (None, _) => 15.0,
        (_, Outcome::Said(_)) => 17.0,
        _ => 20.0,
    };
    let words = verdict_line(mtm, &came_to.words, &came_to.weak, size);
    // VoiceOver has the whole of it here: how it came out, and what to work on.
    words.setAccessibilityLabel(Some(&ns(&report_model::outcome_text(outcome))));
    words.setContentHuggingPriority_forOrientation(200.0, across);
    words.setContentCompressionResistancePriority_forOrientation(250.0, across);
    head.push(Retained::into_super(Retained::into_super(words)));
    if matches!(outcome, Outcome::Scored(_) | Outcome::Said(_)) {
        // Beside what it is the sound of, and named as the page's other voices are.
        let hear = button(mtm, controller, "This Try", Some(Round::Mine.symbol()), sel!(hearTry:), "Hear the try you just made");
        hear.setToolTip(Some(&ns("Hear the try you just made")));
        hear.setEnabled(on);
        head.push(Retained::into_super(Retained::into_super(hear)));
    }
    let filler = NSView::new(mtm);
    filler.setContentHuggingPriority_forOrientation(1.0, across);
    head.push(filler);
    if !came_to.aside.is_empty() {
        let aside = NSTextField::labelWithString(&ns(came_to.aside), mtm);
        aside.setFont(Some(&NSFont::systemFontOfSize(12.0 * scale)));
        aside.setTextColor(Some(&NSColor::secondaryLabelColor()));
        hide_from_voiceover(&aside);
        head.push(Retained::into_super(Retained::into_super(aside)));
    }
    let views: Vec<&NSView> = head.iter().map(|view| &**view).collect();
    let head = row_of(mtm, &views, 8.0, NSLayoutAttribute::CenterY);
    if let Some(words) = views.get(usize::from(came_to.mark.is_some())) {
        head.setCustomSpacing_afterView(14.0, words);
    }

    let mut under: Vec<(Retained<NSTextField>, f64)> = Vec::new();
    if let Outcome::Scored(attempt) = outcome {
        for (name, how) in report_model::attempt_advice(attempt, page) {
            let lead = prose(mtm, &name, 15.0, false);
            // SAFETY: a constant of AppKit.
            lead.setFont(Some(&serif(15.0 * scale, unsafe { NSFontWeightSemibold }, false)));
            under.push((lead, 2.0));
            under.push((prose(mtm, &how, 15.0, false), 8.0));
        }
    }
    let inside = NSStackView::new(mtm);
    inside.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    inside.setAlignment(NSLayoutAttribute::Leading);
    inside.setSpacing(6.0);
    inside.addArrangedSubview(&head);
    if !under.is_empty() {
        let views: Vec<(&NSView, f64)> = under.iter().map(|(view, space)| (&***view as &NSView, *space)).collect();
        inside.addArrangedSubview(&column_of(mtm, &views));
    }
    activate(&[head.widthAnchor().constraintEqualToAnchor(&inside.widthAnchor())]);
    Plate::new(mtm, &inside)
}

/// A headed part of the page: the name of what it is about, a chart, its text, a reading to
/// practise it with, and the words it lists. `at` is its place among the page's parts, and
/// `first` the place of its first word among all the words they list.
fn section_part(column: &Column, section: &Section, at: usize, first: usize) {
    let (mtm, controller) = (column.mtm, column.controller);
    let way = section.reading.map(|reading| way_to(mtm, controller, "Practice This Sound", sel!(openReading:), "Opens a text on the Practice page that leans on it", reading as isize));
    column.part_with(&section.heading, way.as_deref());
    if let Some(lead) = &section.lead {
        // SAFETY: a constant of AppKit.
        let face = serif(17.0 * SCALE.get(), unsafe { NSFontWeightSemibold }, false);
        if lead.opens.is_some() {
            // The sound has a page of its own: its name is the way there.
            let open = button(mtm, controller, &lead.written(), Some("chevron.right"), sel!(openSound:), "Opens the sound's page");
            open.setBordered(false);
            open.setImagePosition(NSCellImagePosition::ImageTrailing);
            // SAFETY: a constant of AppKit.
            open.setSymbolConfiguration(Some(&NSImageSymbolConfiguration::configurationWithPointSize_weight(11.0, unsafe { NSFontWeightSemibold })));
            open.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
            let title = NSMutableAttributedString::initWithString(NSMutableAttributedString::alloc(), &ns(&format!("{} ", lead.written())));
            let whole = NSRange::new(0, title.length());
            // SAFETY: the attribute names are AppKit's and each value is of the class its name takes.
            unsafe {
                title.addAttribute_value_range(NSFontAttributeName, &face, whole);
                title.addAttribute_value_range(objc2_app_kit::NSForegroundColorAttributeName, &NSColor::labelColor(), whole);
            }
            open.setAttributedTitle(&title);
            open.setTag(at as NSInteger);
            column.add(&flush(mtm, &open, 4.0), 4.0);
        } else {
            let name = prose(mtm, &lead.written(), 17.0, false);
            name.setFont(Some(&face));
            column.add(&name, 4.0);
        }
    }
    if let Some(chart) = &section.chart {
        column.add_wide(&chart_view(mtm, chart, Vec::new()), 8.0);
    }
    if !section.text.is_empty() {
        column.add(&prose(mtm, &section.text, 16.0, false), 10.0);
    }
    word_list(column, &section.words, first);
}

/// The Practice page: the bar of the ways to practise; the microphone, with what to say or
/// what is going on beside it and how the session is coming out at the row's end; the text
/// to read; how the day's practice came out; and under it what was said, the newest first.
/// While the microphone is open the choices that wait for it to close are not in sight, and
/// their room is kept: what is read does not move.
fn speak_part(column: &Column, page: &Page, speak: &Speak) {
    let (mtm, controller) = (column.mtm, column.controller);
    column.space(12.0);
    let away = |view: &NSView, there: bool| {
        view.setAlphaValue(if there { 1.0 } else { 0.0 });
        if !there {
            hide_from_voiceover(view);
        }
    };
    if let Some(bar) = &speak.texts {
        // As the Summary has its spans: a bar to choose one of.
        let names = report_model::Mode::ALL.map(report_model::mode_name);
        let chosen = report_model::Mode::ALL.iter().position(|mode| *mode == bar.mode).unwrap_or(0);
        let modes = choice(mtm, controller, &names, chosen, sel!(textMode:), "How to practice");
        modes.setEnabled(bar.enabled);
        away(&modes, bar.enabled);
        column.add(&modes, 16.0);
    }

    let says = "Record yourself reading aloud or talking: practice, which is not counted in your speech";
    let (what, says) = if speak.open { (Round::Stop, "Stop recording") } else { (Round::Say, says) };
    let mic = round_button(mtm, controller, what, sel!(speak:), says);
    mic.setEnabled(speak.open || speak.ready);
    let note = text(mtm, &speak.note, 15.0, false);
    // SAFETY: a constant of AppKit.
    note.setFont(Some(&NSFont::systemFontOfSize_weight(15.0 * SCALE.get(), unsafe { NSFontWeightSemibold })));
    let across = objc2_app_kit::NSLayoutConstraintOrientation::Horizontal;
    let line: Retained<NSView> = if speak.open {
        // Open, it shows that it hears, and the line beside it stands back from the text.
        if speak.note == super::heard::LISTENING {
            note.setTextColor(Some(&NSColor::secondaryLabelColor()));
        }
        Retained::into_super(row_of(mtm, &[&**note as &NSView, &super::heard::marks(mtm, &note)], 10.0, NSLayoutAttribute::CenterY))
    } else {
        Retained::into_super(Retained::into_super(note.clone()))
    };
    let beside = column_of(mtm, &[(&line, 2.0)]);
    if let Some(came) = speak.came.filter(|_| !speak.open) {
        beside.addArrangedSubview(&came_line(mtm, came));
    }
    // The lines have the room between the two, and wrap in it.
    note.setContentHuggingPriority_forOrientation(1.0, across);
    note.setContentCompressionResistancePriority_forOrientation(250.0, across);
    beside.setContentHuggingPriority_forOrientation(200.0, across);
    let filler = NSView::new(mtm);
    filler.setContentHuggingPriority_forOrientation(1.0, across);
    let now = rating_now(mtm, speak.now.as_ref(), speak.open);
    column.add_wide(&row_of(mtm, &[&**mic as &NSView, &**beside as &NSView, &filler, &**now.row as &NSView], 14.0, NSLayoutAttribute::CenterY), 18.0);

    let mut place = None;
    if let Some(bar) = &speak.texts {
        let mut line: Vec<Retained<NSView>> = Vec::new();
        if let Some(list) = &bar.list {
            if bar.enabled {
                line.push(Retained::into_super(Retained::into_super(Retained::into_super(text_list(mtm, controller, list)))));
            } else {
                // While it is read, a text has its name and nothing to choose.
                let name = text(mtm, list.items.get(list.selected).map_or("", |item| &item.title), 13.0, false);
                // SAFETY: a constant of AppKit.
                name.setFont(Some(&NSFont::systemFontOfSize_weight(13.0 * SCALE.get(), unsafe { NSFontWeightSemibold })));
                line.push(Retained::into_super(Retained::into_super(name)));
            }
        }
        if bar.edit {
            let edit = button(mtm, controller, "Edit Text", None, sel!(editText:), "Edit Text");
            edit.setEnabled(bar.enabled);
            away(&edit, bar.enabled);
            line.push(Retained::into_super(Retained::into_super(edit)));
        }
        if !line.is_empty() {
            let filler = NSView::new(mtm);
            filler.setContentHuggingPriority_forOrientation(1.0, across);
            line.push(filler);
            let at = NSTextField::labelWithString(&ns(&bar.place), mtm);
            at.setFont(Some(&NSFont::monospacedDigitSystemFontOfSize_weight(12.0 * SCALE.get(), 0.0)));
            at.setTextColor(Some(&NSColor::secondaryLabelColor()));
            at.setAccessibilityLabel(Some(&ns(&place_spoken(&bar.place))));
            line.push(Retained::into_super(Retained::into_super(at.clone())));
            place = Some(at);
            let views: Vec<&NSView> = line.iter().map(|view| &**view).collect();
            let row = row_of(mtm, &views, 8.0, NSLayoutAttribute::CenterY);
            // As tall with a pop-up in it as with a name.
            activate(&[row.heightAnchor().constraintGreaterThanOrEqualToConstant(26.0)]);
            column.add_wide(&row, 14.0);
        }
        if let Some(own) = &bar.own {
            own_part(column, own);
        }
    }
    READING.with(|reading| {
        let mut reading = reading.borrow_mut();
        reading.mic = Some(mic);
        reading.note = Some(note);
        reading.rating = Some(now);
        reading.place = place;
        reading.scale = SCALE.get();
    });
    if !speak.reading.is_empty() {
        let lines = read_lines(column, page, &speak.reading, speak.open);
        column.space(8.0);
        READING.with(|reading| reading.borrow_mut().lines = lines);
    }
    if let Some(day) = &speak.day {
        column.part("Today");
        let rating = rating_value(mtm, &day.rated.value, Some(day.rated.grade), "");
        let of = format!("Your {}", day.rated.of);
        rating.row.setToolTip(Some(&ns(&of)));
        rating.row.setAccessibilityHelp(Some(&ns(&of)));
        column.add(&rating.row, 6.0);
        column.add_wide(&chart_view(mtm, &day.chart, Vec::new()), 8.0);
    }
    if speak.live > 0 {
        column.space(20.0);
        (0..speak.live).for_each(|index| sentence_line_of(column, page, index));
    }
    if !speak.log.is_empty() {
        column.part("Recent");
    }
    let mut first = speak.live;
    for (at, sitting) in speak.log.iter().enumerate() {
        if at > 0 {
            column.add_wide(&rule(mtm), 0.0);
        }
        column.add_wide(&sitting_row(mtm, controller, sitting, at), 0.0);
        if let Some(lines) = sitting.lines {
            column.space(6.0);
            (first..first + lines).for_each(|index| sentence_line_of(column, page, index));
            column.space(16.0);
            first += lines;
        }
    }
    if speak.more > 0 {
        let step = speak.more.min(report_model::LOG_STEP);
        let title = format!("Show {step} More");
        let more = button(mtm, controller, &title, None, sel!(moreSaid:), &title);
        more.setAccessibilityHelp(Some(&ns(&format!("{} more are kept", speak.more))));
        column.space(14.0);
        column.add(&more, 10.0);
    }
}

/// How many words of the session came out weak, each number with the line under it that a
/// word of its kind has in the text.
fn came_line(mtm: MainThreadMarker, came: report_model::Came) -> Retained<NSTextField> {
    let words: Vec<(String, sov_core::engine::Weakness)> =
        came.words().into_iter().zip([sov_core::engine::Weakness::Word, sov_core::engine::Weakness::Accent]).filter(|(words, _)| !words.is_empty()).collect();
    if words.is_empty() {
        return text(mtm, "No weak words", 12.0, true);
    }
    let mut line = String::new();
    let mut marks = Vec::new();
    for (words, how) in words {
        if !line.is_empty() {
            line.push_str("   ");
        }
        // The number stands before the line, as a word of the text does before its next.
        let from = line.len() + words.find(' ').map_or(0, |space| space + 1);
        line.push_str(&words);
        marks.push(report_model::WeakPlace { at: from, long: line.len() - from, how });
    }
    super::parts::underlined(mtm, &line, &marks, 12.0)
}

/// A row of the log: what was read, or how what was said begins, over when that was; how it
/// was rated; and the mark that turns down when the row is open. All of the row is the way
/// to its lines, which come under it, as a word's row is the way to its page.
fn sitting_row(mtm: MainThreadMarker, controller: &Controller, sitting: &report_model::Sitting, at: usize) -> Retained<OpenRow> {
    let scale = SCALE.get();
    let across = objc2_app_kit::NSLayoutConstraintOrientation::Horizontal;
    let open = button(mtm, controller, &sitting.name, None, sel!(turnSitting:), &sitting.spoken);
    open.setBordered(false);
    let title = NSMutableAttributedString::initWithString(NSMutableAttributedString::alloc(), &ns(&sitting.name));
    let whole = NSRange::new(0, title.length());
    // SAFETY: the attribute names are AppKit's and each value is of the class its name takes.
    unsafe {
        // A person's own words are in italics, as their sentences are.
        title.addAttribute_value_range(NSFontAttributeName, &serif(16.0 * scale, NSFontWeightRegular, sitting.words), whole);
        title.addAttribute_value_range(objc2_app_kit::NSForegroundColorAttributeName, &NSColor::labelColor(), whole);
    }
    open.setAttributedTitle(&title);
    open.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    open.setTag(at as NSInteger);
    open.setAccessibilityLabel(Some(&ns(&sitting.spoken)));
    open.setAccessibilityHelp(Some(&ns(if sitting.lines.is_some() { "Closes it" } else { "Shows what was said" })));
    // Cut only where the row has no more room: over what the column keeps to its content with.
    open.setContentCompressionResistancePriority_forOrientation(400.0, across);
    let when = text(mtm, &sitting.when, 11.0, true);
    let words = column_of(mtm, &[(&*flush(mtm, &open, 2.0) as &NSView, 1.0), (&**when as &NSView, 0.0)]);
    let filler = NSView::new(mtm);
    filler.setContentHuggingPriority_forOrientation(1.0, across);
    let mut parts: Vec<Retained<NSView>> = vec![Retained::into_super(words), filler];
    if let Some(rated) = &sitting.rated {
        let dot = NSTextField::labelWithString(&ns("●"), mtm);
        dot.setFont(Some(&NSFont::systemFontOfSize(8.0 * scale)));
        dot.setTextColor(Some(&chart::graded(rated.grade)));
        let number = NSTextField::labelWithString(&ns(&rated.value), mtm);
        // SAFETY: a constant of AppKit.
        number.setFont(Some(&NSFont::monospacedDigitSystemFontOfSize_weight(14.0 * scale, unsafe { NSFontWeightMedium })));
        parts.extend([dot, number].map(|label| Retained::into_super(Retained::into_super(label))));
    }
    let mark = turned_mark(mtm, sitting.lines.is_some());
    parts.push(Retained::into_super(Retained::into_super(mark)));
    for part in &parts[1..] {
        hide_from_voiceover(part);
    }
    hide_from_voiceover(&when);
    let views: Vec<&NSView> = parts.iter().map(|view| &**view).collect();
    let line = row_of(mtm, &views, 6.0, NSLayoutAttribute::CenterY);
    activate(&[line.heightAnchor().constraintEqualToConstant(52.0 * scale)]);
    OpenRow::new(mtm, &line, &open)
}

/// The place a text of one's own is written into, typed or pasted as into any text, with
/// what it is for in it until something is. A row under it opens on what an assistant can be
/// asked for one with.
/// The text takes its place as sentences when the microphone opens.
fn own_part(column: &Column, own: &report_model::OwnText) {
    let (mtm, controller) = (column.mtm, column.controller);
    let scroll = NSTextView::scrollableTextView(mtm);
    let Some(area) = scroll.documentView().and_then(|view| view.downcast::<NSTextView>().ok()) else { return };
    area.setString(&ns(&own.text));
    area.setRichText(false);
    // SAFETY: a constant of AppKit.
    let face = serif(16.0 * SCALE.get(), unsafe { NSFontWeightRegular }, false);
    area.setFont(Some(&face));
    area.setAllowsUndo(true);
    area.setTextColor(Some(&NSColor::labelColor()));
    area.setTextContainerInset(objc2_foundation::NSSize::new(6.0, 9.0));
    area.setDelegate(Some(ProtocolObject::from_ref(controller)));
    area.setAccessibilityLabel(Some(&ns("Your text")));
    area.setAccessibilityHelp(Some(&ns(OWN_EMPTY)));
    scroll.setBorderType(NSBorderType::BezelBorder);
    scroll.setTranslatesAutoresizingMaskIntoConstraints(false);
    activate(&[scroll.heightAnchor().constraintEqualToConstant(OWN_HEIGHT)]);
    // A text view has no words of its own for when it is empty: they lie over it, and a
    // click on them is a click on it.
    let empty = NSTextField::labelWithString(&ns(OWN_EMPTY), mtm);
    empty.setFont(Some(&face));
    empty.setTextColor(Some(&NSColor::placeholderTextColor()));
    empty.setHidden(!own.text.is_empty());
    empty.setTranslatesAutoresizingMaskIntoConstraints(false);
    hide_from_voiceover(&empty);
    area.addSubview(&empty);
    activate(&[
        empty.leadingAnchor().constraintEqualToAnchor_constant(&area.leadingAnchor(), 9.0),
        empty.topAnchor().constraintEqualToAnchor_constant(&area.topAnchor(), 9.0),
    ]);
    column.add_wide(&scroll, 10.0);
    column.add(&request_button(mtm, controller, own.request.is_some()), 10.0);
    if let Some(request) = &own.request {
        column.add_wide(&request_plate(mtm, controller, request), 10.0);
    }
    READING.with(|reading| {
        let mut reading = reading.borrow_mut();
        reading.area = Some(area);
        reading.empty = Some(empty);
    });
}

/// The button that opens on the request for an assistant and closes it, with the mark of
/// which it is right after its words.
fn request_button(mtm: MainThreadMarker, controller: &Controller, shown: bool) -> Retained<NSButton> {
    let name = "Get a Text from an AI Assistant";
    // With a space after it: the mark stands apart from the last letter.
    let open = button(mtm, controller, &format!("{name} "), Some(if shown { "chevron.down" } else { "chevron.right" }), sel!(turnRequest:), name);
    // The room `button` puts before the words is for a symbol that comes first.
    open.setTitle(&ns(&format!("{name} ")));
    open.setAccessibilityLabel(Some(&ns(name)));
    open.setImagePosition(NSCellImagePosition::ImageTrailing);
    // Small beside the words, and of their own type size: a button centres its words and its
    // symbol together, and one of a smaller size takes the words down with it.
    // SAFETY: a constant of AppKit.
    let small = NSImageSymbolConfiguration::configurationWithPointSize_weight_scale(NSFont::systemFontSize(), unsafe { NSFontWeightSemibold }, NSImageSymbolScale::Small);
    open.setSymbolConfiguration(Some(&small));
    open.setAccessibilityHelp(Some(&ns(if shown { "Closes the request" } else { "Shows a request to copy, with your words to work on" })));
    open
}

/// The request, whole, with the button that copies it beside it. The answer goes into the
/// box over it, which stays in sight.
fn request_plate(mtm: MainThreadMarker, controller: &Controller, request: &str) -> Retained<Plate> {
    let words = text(mtm, request, 13.0, false);
    words.setSelectable(true);
    words.setAccessibilityLabel(Some(&ns("The request")));
    let copy = button(mtm, controller, COPIED, Some("doc.on.doc"), sel!(copyRequest:), COPY_REQUEST);
    // As wide as what it says once it has: the text beside it does not move.
    let wide = copy.fittingSize().width.ceil();
    copy.setTitle(&ns(COPY));
    copy.setAccessibilityLabel(Some(&ns(COPY_REQUEST)));
    activate(&[copy.widthAnchor().constraintEqualToConstant(wide)]);
    let help = "Paste it into any assistant, and its answer into the box above";
    copy.setToolTip(Some(&ns(help)));
    copy.setAccessibilityHelp(Some(&ns(help)));
    READING.with(|reading| reading.borrow_mut().copy = Some(copy.clone()));
    let line = row_of(mtm, &[&**words as &NSView, &**copy as &NSView], 14.0, NSLayoutAttribute::Top);
    line.setDistribution(objc2_app_kit::NSStackViewDistribution::Fill);
    words.setContentHuggingPriority_forOrientation(1.0, objc2_app_kit::NSLayoutConstraintOrientation::Horizontal);
    Plate::new(mtm, &line)
}

const COPY: &str = "Copy";
const COPIED: &str = "Copied";
const COPY_REQUEST: &str = "Copy the request";

/// The button that copied says so for a moment, where it stands, and is itself again.
pub(super) fn say_copied() {
    let says = |title: &str, spoken: &str| {
        READING.with(|reading| {
            if let Some(copy) = &reading.borrow().copy {
                copy.setTitle(&ns(title));
                copy.setAccessibilityLabel(Some(&ns(spoken)));
            }
        });
    };
    says(COPIED, COPIED);
    let window = READING.with(|reading| reading.borrow().copy.as_ref().and_then(|copy| copy.window()));
    if let Some(window) = window {
        super::parts::announce(&window, COPIED);
    }
    let when = dispatch2::DispatchTime::try_from(std::time::Duration::from_secs(2)).unwrap_or(dispatch2::DispatchTime::NOW);
    let _ = dispatch2::DispatchQueue::main().after(when, move || says(COPY, COPY_REQUEST));
}

/// The mark at the end of a row that opens in place: it points down while the row is open.
fn turned_mark(mtm: MainThreadMarker, open: bool) -> Retained<NSImageView> {
    let mark = NSImageView::new(mtm);
    mark.setImage(NSImage::imageWithSystemSymbolName_accessibilityDescription(&ns(if open { "chevron.down" } else { "chevron.right" }), None).as_deref());
    // SAFETY: a constant of AppKit.
    mark.setSymbolConfiguration(Some(&NSImageSymbolConfiguration::configurationWithPointSize_weight(10.0 * SCALE.get(), unsafe { NSFontWeightSemibold })));
    mark.setContentTintColor(Some(&NSColor::tertiaryLabelColor()));
    activate(&[mark.widthAnchor().constraintEqualToConstant(12.0 * SCALE.get())]);
    hide_from_voiceover(&mark);
    mark
}

/// What an empty place for a text of one's own says.
const OWN_EMPTY: &str = "Type or paste a text to read aloud";

/// How tall the place of a text of one's own is: some lines of it, and it scrolls.
const OWN_HEIGHT: f64 = 168.0;

/// The size a text to read is set in, upright: it is read aloud at a glance, from further
/// off than a line of the log is.
const READ_SIZE: f64 = 20.0;

/// The room of a sentence's rating beside it: "● 100".
const RATED_ROOM: f64 = 46.0;

/// Sets the sentences of a text, each with the mark that is shown beside the one to read,
/// which stands in the column's margin. One that was read has what there is to hear of it
/// at its end, and its weak words open their pages, once the microphone is closed.
fn read_lines(column: &Column, page: &Page, lines: &[report_model::ReadLine], open: bool) -> Vec<LineOfText> {
    let (mtm, controller) = (column.mtm, column.controller);
    let across = objc2_app_kit::NSLayoutConstraintOrientation::Horizontal;
    lines
        .iter()
        .map(|line| {
            let set = read_line(mtm, line, READ_SIZE);
            says_where(&set, &line.text, &line.state);
            set.setContentCompressionResistancePriority_forOrientation(250.0, across);
            let words = column_of(mtm, &[(&**set as &NSView, 0.0)]);
            words.setContentHuggingPriority_forOrientation(1.0, across);
            words.setEdgeInsets(level_with_buttons(line_tall(READ_SIZE, false)));
            // The ratings stand in one column, where the worst is found at a glance.
            let rated = NSTextField::labelWithString(&ns(""), mtm);
            set_rated(&rated, &line.state, READ_SIZE);
            // The line says it with the sentence.
            hide_from_voiceover(&rated);
            let place = NSView::new(mtm);
            rated.setTranslatesAutoresizingMaskIntoConstraints(false);
            place.addSubview(&rated);
            let mut parts: Vec<Retained<NSView>> = Vec::new();
            if let Some((index, sentence)) = line.sentence.and_then(|index| Some((index, page.sentences.get(index)?))) {
                if !sentence.open.is_empty() {
                    opens_words(mtm, controller, &set, index, sentence);
                }
                parts = sentence_heard(mtm, controller, page, index, !open);
            }
            let gap = 8.0;
            if parts.is_empty() {
                // The room of what there is to hear is kept while there is nothing: a line
                // breaks where it did, and its rating stands where it will.
                let room = NSView::new(mtm);
                activate(&[room.widthAnchor().constraintEqualToConstant(2.0 * QUIET + gap)]);
                parts.push(room);
            }
            let mut views: Vec<&NSView> = vec![&**words as &NSView, &place];
            views.extend(parts.iter().map(|view| &**view));
            let row = row_of(mtm, &views, gap, NSLayoutAttribute::Top);
            row.setDistribution(objc2_app_kit::NSStackViewDistribution::Fill);
            // As tall without the buttons as with them: the lines stay where they are when
            // the microphone opens and closes.
            activate(&[
                row.heightAnchor().constraintGreaterThanOrEqualToConstant(QUIET),
                place.widthAnchor().constraintEqualToConstant(RATED_ROOM * SCALE.get()),
                place.heightAnchor().constraintEqualToConstant(QUIET),
                rated.leadingAnchor().constraintEqualToAnchor(&place.leadingAnchor()),
                rated.trailingAnchor().constraintEqualToAnchor(&place.trailingAnchor()),
                rated.firstBaselineAnchor().constraintEqualToAnchor(&set.firstBaselineAnchor()),
            ]);
            column.add_wide(&row, 10.0);
            let mark = now_mark(mtm, column.stack, &set);
            mark.setHidden(!(open && matches!(line.state, ReadState::Now { .. })));
            LineOfText { words: set, text: line.text.clone(), strong: line.strong.clone(), rated, mark }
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

/// Whether there is a text to record now, as one of one's own is written: the microphone,
/// what stands beside it, and the words of the empty place follow. The rest of the page
/// stays as it is, and the place the text is typed into keeps the keyboard.
pub(super) fn set_ready(ready: bool, note: &str) {
    READING.with(|reading| {
        let reading = reading.borrow();
        if let Some(mic) = &reading.mic {
            mic.setEnabled(ready);
        }
        if let Some(label) = &reading.note {
            label.setStringValue(&ns(note));
        }
        if let (Some(empty), Some(area)) = (&reading.empty, &reading.area) {
            empty.setHidden(area.string().length() > 0);
        }
    });
}

/// What of the Practice page changes while a text is read or written, kept so that it can
/// change where it stands: the page is not laid out again for a word said or a sentence
/// ended, and the text does not move under the reader's eye.
#[derive(Default)]
struct Reading {
    mic: Option<Retained<NSButton>>,
    /// The line beside the microphone.
    note: Option<Retained<NSTextField>>,
    /// The place a text of one's own is typed into, and its words while it is empty.
    area: Option<Retained<NSTextView>>,
    empty: Option<Retained<NSTextField>>,
    /// The button that copies the request for an assistant, while that is shown.
    copy: Option<Retained<NSButton>>,
    /// The rating of the session, set large beside the microphone.
    rating: Option<RatingValue>,
    /// "3 of 8".
    place: Option<Retained<NSTextField>>,
    /// Every sentence of the text.
    lines: Vec<LineOfText>,
    /// How much larger than it comes the page's text was set.
    scale: f64,
}

/// A sentence of the text being read, and what is set again of it where it stands.
struct LineOfText {
    words: Retained<NSTextField>,
    text: String,
    /// The places in it of the word it is read for.
    strong: Vec<(usize, usize)>,
    /// Its rating, beside it.
    rated: Retained<NSTextField>,
    /// The mark that is shown beside the one to read.
    mark: Retained<NSBox>,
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

/// What VoiceOver is told of a sentence beyond its words: which one is to be read, and how
/// one that was read came out, since neither an underline nor a mark is read aloud.
fn says_where(label: &NSTextField, text: &str, state: &ReadState) {
    let says = match state {
        ReadState::Read { weak, rated } => {
            let mut says = text.to_owned();
            if let Some((rating, _)) = rated {
                says.push_str(&format!(" Rated {rating}."));
            }
            says + &report_model::weak_spoken(text, weak)
        }
        ReadState::Passed => format!("{text} Skipped."),
        _ => text.to_owned(),
    };
    label.setAccessibilityLabel(Some(&ns(&says)));
    label.setAccessibilityHelp(matches!(state, ReadState::Now { .. }).then(|| ns("The sentence to read now")).as_deref());
}

/// Sets the sentence `index` of the text being read by where it now stands, where it is
/// on the page; and brings it into view when it is the one to read, in a text longer than
/// the window.
pub(super) fn restyle(index: usize, state: &ReadState) {
    READING.with(|reading| {
        let reading = reading.borrow();
        let Some(LineOfText { words: label, text, strong, rated, mark }) = reading.lines.get(index) else { return };
        // At the size the page was set in: it is not being laid out now.
        let was = SCALE.replace(reading.scale);
        set_read(label, text, strong, state, READ_SIZE);
        set_rated(rated, state, READ_SIZE);
        SCALE.set(was);
        says_where(label, text, state);
        let now = matches!(state, ReadState::Now { .. });
        mark.setHidden(!now);
        if now {
            // With a little of what comes after it.
            let bounds = label.bounds();
            let around = objc2_foundation::NSRect::new(
                objc2_foundation::NSPoint::new(bounds.origin.x, bounds.origin.y - 80.0),
                objc2_foundation::NSSize::new(bounds.size.width, bounds.size.height + 160.0),
            );
            label.scrollRectToVisible(around);
        }
    });
}

/// The place in the text as VoiceOver says it: "Sentence 3 of 8". How long a text is, which
/// stands there before it is read, says what it counts.
fn place_spoken(place: &str) -> String {
    if place.contains(" of ") { format!("Sentence {place}") } else { place.to_owned() }
}

/// Says where the reader is in the text, and how what was read of it came out so far when
/// that has changed, where each stands on the page.
pub(super) fn set_place(place: &str, rated: Option<&report_model::Rated>) {
    READING.with(|reading| {
        let reading = reading.borrow();
        if let Some(label) = &reading.place {
            label.setStringValue(&ns(place));
            label.setAccessibilityLabel(Some(&ns(&place_spoken(place))));
        }
        if let (Some(value), Some(rated)) = (&reading.rating, rated) {
            value.set(Some(rated), true);
        }
    });
}

/// The readings to choose from, as a pop-up, under the names of their kinds. An item's
/// tag is the reading it is, by its place among the language's; the name of a kind has
/// none (-1) and is not to be chosen.
fn text_list(mtm: MainThreadMarker, controller: &Controller, readings: &report_model::ReadingList) -> Retained<NSPopUpButton> {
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
    // SAFETY: the controller implements the selector and outlives the control.
    unsafe {
        popup.setTarget(target(controller));
        popup.setAction(Some(sel!(chooseText:)));
    }
    popup.setAccessibilityLabel(Some(&ns("Reading")));
    popup
}

/// A sentence that was found: set large, with what was said around it standing back, each
/// with what there is to hear of it at its line's end.
fn found_part(column: &Column, page: &Page) {
    column.space(16.0);
    for index in 0..page.sentences.len() {
        sentence_line_of(column, page, index);
    }
}

/// Makes the weak words of a line the way to their pages: a click on one opens it, and
/// VoiceOver has each as an action of the line ("Open rough"). The line's tag is its place
/// among the page's sentences, by which the click finds its words.
fn opens_words(mtm: MainThreadMarker, controller: &Controller, line: &NSTextField, index: usize, sentence: &report_model::Sentence) {
    line.setTag(index as NSInteger);
    // What the lines under its words say, and that they lead somewhere.
    let words = &sentence.open;
    line.setToolTip(Some(&ns(&format!("{} Click a word to open its page.", report_model::weak_spoken(&sentence.text, &sentence.weak_places).trim()))));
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

/// The page's sentence `index` as a line, with what there is to hear of it at its end.
fn sentence_line_of(column: &Column, page: &Page, index: usize) {
    let mtm = column.mtm;
    let sentence = &page.sentences[index];
    // One that was looked for is what its page is for, and is set as a text to read is.
    let size = if sentence.mark.is_some() { READ_SIZE } else { 16.0 };
    // A person's own sentence, set as a dictionary sets its examples.
    let said = sentence_line(mtm, &sentence.text, sentence.mark, &sentence.weak_places, sentence.line, size);
    // An underline is not read aloud: the weak words are named after the sentence.
    if let Some(spoken) = report_model::sentence_spoken(sentence) {
        said.setAccessibilityLabel(Some(&ns(&spoken)));
    }
    if !sentence.open.is_empty() {
        opens_words(mtm, column.controller, &said, index, sentence);
    }
    let words = column_of(mtm, &[(&**said as &NSView, 0.0)]);
    words.setContentHuggingPriority_forOrientation(1.0, objc2_app_kit::NSLayoutConstraintOrientation::Horizontal);
    words.setEdgeInsets(level_with_buttons(line_tall(size, true)));
    let heard = sentence_heard(mtm, column.controller, page, index, page.speak.as_ref().is_none_or(|speak| !speak.open));
    let mut parts: Vec<&NSView> = vec![&**words as &NSView];
    parts.extend(heard.iter().map(|view| &**view));
    let line = row_of(mtm, &parts, 4.0, NSLayoutAttribute::Top);
    line.setDistribution(objc2_app_kit::NSStackViewDistribution::Fill);
    column.add_wide(&line, 6.0);
}
