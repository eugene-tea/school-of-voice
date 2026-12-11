//! A page, laid out in the window's column as a dictionary sets an entry: the headword
//! with its sounds, the summary, the buttons, room for a practice try's result, then each
//! part under its label. What it says is a `Page` of `report_model.rs`; nothing is decided
//! here.

use objc2::rc::Retained;
use objc2::{AnyThread, sel};
use objc2_app_kit::{
    NSAccessibility, NSButton, NSColor, NSControlSize, NSFont, NSFontAttributeName, NSFontWeightBold, NSFontWeightMedium,
    NSFontWeightRegular, NSFontWeightSemibold, NSImage, NSImageSymbolConfiguration, NSImageView, NSLayoutAttribute,
    NSLineBreakMode, NSSegmentedControl, NSStackView, NSTextField, NSUserInterfaceLayoutOrientation, NSView,
};
use objc2_foundation::{MainThreadMarker, NSInteger, NSMutableAttributedString, NSRange};
use sov_core::engine::ScorerKind;
use sov_core::paths::local_time;
use sov_core::trend::{Span, WordRank};
use sov_core::{UnixMillis, history};

use crate::chart::{self, ChartView};
use crate::practice::Outcome;
use crate::report_model::{self, Glossary, Page, Section, Sentence, Speech, WordRow, WordsPart};

use super::Controller;
use super::row::OpenRow;
use super::parts::{
    SCALE, activate, button, choice, column_of, headword, heading, hide_from_voiceover, ns, pair, play_button, prose, raised,
    row_of, rule, sentence_line, serif, sounds_line, text,
};

/// The room kept between the page's column and the edges of the page.
pub(super) const MARGIN: f64 = 30.0;

/// The page's text is no wider than this: a longer line is hard to read back from. The
/// window is no wider than the widest sidebar and this column, so that it cannot be pulled
/// out into white.
pub(super) const COLUMN: f64 = 680.0;

/// What a page is laid out from: what it says, and what the window knows beside that.
pub(super) struct Shown {
    pub(super) page: Page,
    /// Whether the page's word is bookmarked; `None` on a page that is no word's.
    pub(super) marked: Option<bool>,
    /// Whether the microphone is open for a try, and whether a try's result is on its way.
    pub(super) recording: bool,
    pub(super) awaited: bool,
    /// The last try of the page's word that has its result.
    pub(super) attempt: Option<Outcome>,
    /// The best try kept of the page's word: its rating, and when it was made.
    pub(super) best: Option<(f64, UnixMillis)>,
    /// How much larger than it comes the page's text is set.
    pub(super) scale: f64,
    /// The engine chosen: the one a try is scored by.
    pub(super) scorer: ScorerKind,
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
pub(super) fn lay_out(mtm: MainThreadMarker, stack: &NSStackView, controller: &Controller, shown: &Shown) {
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
    if let Some(words) = &page.words {
        words_part(&column, words);
    }
    // A word's speech over the weeks comes before the tools to practise it with.
    if let Some(history) = &page.history {
        section_part(&column, history);
        column.space(10.0);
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
    column.add_wide(&word_line(mtm, None, &chart::MoveView::new(mtm, chart::Move { scale: true, ..chart::Move::default() }), ""), 0.0);
    for (at, row) in words.rows.iter().enumerate() {
        column.add_wide(&word_row(mtm, column.controller, row, at), 0.0);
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
    let dot = NSTextField::labelWithString(&ns(if word.is_some_and(|(_, practised)| practised) { "●" } else { "" }), mtm);
    dot.setFont(Some(&NSFont::systemFontOfSize(6.0)));
    dot.setTextColor(Some(&NSColor::secondaryLabelColor()));
    // The word and its dot stay together at the leading edge of their column.
    let filler = NSView::new(mtm);
    filler.setContentHuggingPriority_forOrientation(1.0, objc2_app_kit::NSLayoutConstraintOrientation::Horizontal);
    let name = match word {
        Some((open, _)) => {
            open.setContentCompressionResistancePriority_forOrientation(250.0, objc2_app_kit::NSLayoutConstraintOrientation::Horizontal);
            row_of(mtm, &[open, &dot, &filler], 5.0, NSLayoutAttribute::CenterY)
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
    for part in [&**dot as &NSView, &**number as &NSView, &*leads] {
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
    if let Some(note) = &section.note {
        column.add(&text(mtm, note, 11.0, true), 6.0);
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
