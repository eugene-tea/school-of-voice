//! The pieces a page and a row of the list are built of: labels in the page's two faces,
//! buttons with their names for VoiceOver, rows and columns of views. Standard controls,
//! system fonts and system colours only.

use std::cell::Cell;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{AnyThread, MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSBaselineOffsetAttributeName, NSBezelStyle, NSBox, NSBoxType, NSButton, NSCellImagePosition, NSColor, NSControl, NSControlBorderShape, NSControlSize, NSFont,
    NSFontAttributeName, NSForegroundColorAttributeName, NSFontDescriptorSymbolicTraits, NSFontDescriptorSystemDesignSerif, NSFontWeight, NSFontWeightBold,
    NSFontWeightRegular, NSFontWeightSemibold, NSImage, NSImageSymbolConfiguration, NSKernAttributeName, NSLayoutAttribute,
    NSLayoutConstraint, NSLayoutManager, NSLineBreakMode, NSMutableParagraphStyle, NSParagraphStyleAttributeName, NSSegmentSwitchTracking, NSSegmentedControl, NSStackView, NSTextAlignment, NSTextContainer, NSTextField, NSTextStorage,
    NSTintProminence,
    NSToolbarItem, NSUnderlineColorAttributeName, NSUnderlineStyle, NSUnderlineStyleAttributeName, NSUserInterfaceLayoutOrientation, NSView, NSWindow,
};
use objc2_foundation::{
    MainThreadMarker, NSArray, NSAttributedString, NSInteger, NSMutableAttributedString, NSNumber, NSObjectProtocol, NSPoint, NSRange, NSSize, NSString,
};

use sov_core::engine::Weakness;

use super::Controller;
use crate::report_model::WeakPlace;

thread_local! {
    /// How much larger than it comes the page's text is set, while a page is being laid out.
    pub(super) static SCALE: Cell<f64> = const { Cell::new(1.0) };
}

pub(super) fn ns(text: &str) -> Retained<NSString> {
    NSString::from_str(text)
}

pub(super) fn activate(constraints: &[Retained<NSLayoutConstraint>]) {
    NSLayoutConstraint::activateConstraints(&NSArray::from_retained_slice(constraints));
}

pub(super) fn target(controller: &Controller) -> Option<&AnyObject> {
    Some(controller)
}

pub(super) fn button(
    mtm: MainThreadMarker,
    controller: &Controller,
    title: &str,
    symbol: Option<&str>,
    action: Sel,
    spoken: &str,
) -> Retained<NSButton> {
    // SAFETY: the controller implements `action` and outlives the button (both live in OPEN).
    // A thin space holds the words off the symbol: the two touch without it.
    let words = if symbol.is_some() && !title.is_empty() { format!("\u{2009}{title}") } else { title.to_owned() };
    let button = unsafe { NSButton::buttonWithTitle_target_action(&ns(&words), target(controller), Some(action), mtm) };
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

/// Gives the one button a page is there for the accent colour. Every other button of a
/// page is a push button as it comes: glass is for what floats over a page, the toolbar and
/// the sidebar, and not for what is set in it.
pub(super) fn accented(button: &NSButton) {
    button.setBezelColor(Some(&NSColor::controlAccentColor()));
    // From macOS 26 a button shows as much of its tint as its prominence says, and only a
    // window's default button shows all of it unasked.
    if button.respondsToSelector(sel!(setTintProminence:)) {
        button.setTintProminence(NSTintProminence::Primary);
    }
}

/// What the small buttons beside a word or a line do, each with one symbol wherever it
/// stands: the Mac's voice says it, the person's own recording of it is played, a try of it
/// is taken.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Round {
    Model,
    Mine,
    Say,
    Stop,
}

impl Round {
    /// A loudspeaker is the Mac speaking and a figure speaking is the person: two plays
    /// side by side would not say whose voice each is.
    pub(super) fn symbol(self) -> &'static str {
        match self {
            Round::Model => "speaker.wave.2.fill",
            Round::Mine => "person.wave.2.fill",
            Round::Say => "mic.fill",
            Round::Stop => STOP,
        }
    }
}

/// What a round button shows while what it started goes on, when it is the way to stop it.
pub(super) const STOP: &str = "stop.fill";

/// The round push button of the Practice page: its microphone in the accent, and while it is
/// open its stop in red. One size, so that the one changed for the other moves nothing.
pub(super) fn round_button(mtm: MainThreadMarker, controller: &Controller, what: Round, action: Sel, spoken: &str) -> Retained<NSButton> {
    let round = button(mtm, controller, "", Some(what.symbol()), action, spoken);
    // The shape of a control's edge came with macOS 26; before it the round button is a
    // style of its own.
    if round.respondsToSelector(sel!(setBorderShape:)) {
        round.setBorderShape(NSControlBorderShape::Circle);
    } else {
        round.setBezelStyle(NSBezelStyle::Circular);
    }
    if what == Round::Stop { recording_ink(&round) } else { accented(&round) }
    round.setControlSize(NSControlSize::ExtraLarge);
    // SAFETY: a constant of AppKit.
    round.setSymbolConfiguration(Some(&NSImageSymbolConfiguration::configurationWithPointSize_weight(20.0, unsafe { NSFontWeightRegular })));
    round.setTranslatesAutoresizingMaskIntoConstraints(false);
    activate(&[round.widthAnchor().constraintEqualToConstant(ROUND), round.heightAnchor().constraintEqualToConstant(ROUND)]);
    round
}

/// How wide and tall the round button is: the one thing its page is for.
const ROUND: f64 = 44.0;

/// How wide and tall what a click finds of a small button beside a line is.
pub(super) const QUIET: f64 = 28.0;

/// A small button at a line's end or before it, a symbol without a frame: lines have two or
/// three each, and framed they would weigh more than the lines. They are all of one grey: the
/// accent says where to begin, once on a page, and a column of microphones in it was seen before
/// the word was. While it is open a microphone is the stop of every other one, a white square
/// on red: a bare red square is near kin of the block of a word that came out wrong.
pub(super) fn quiet_button(mtm: MainThreadMarker, controller: &Controller, what: Round, action: Sel, spoken: &str) -> Retained<NSButton> {
    let quiet = button(mtm, controller, "", Some(what.symbol()), action, spoken);
    quiet.setBordered(false);
    // SAFETY: a constant of AppKit.
    let sized = |size: f64| NSImageSymbolConfiguration::configurationWithPointSize_weight(size, unsafe { NSFontWeightRegular });
    if what == Round::Stop {
        let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(&ns("stop.circle.fill"), None);
        let inks = NSImageSymbolConfiguration::configurationWithPaletteColors(&NSArray::from_retained_slice(&[NSColor::whiteColor(), NSColor::systemRedColor()]));
        quiet.setImage(image.as_deref());
        quiet.setSymbolConfiguration(Some(&sized(20.0).configurationByApplyingConfiguration(&inks)));
    } else {
        quiet.setSymbolConfiguration(Some(&sized(15.0)));
        quiet.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
    }
    quiet.setTranslatesAutoresizingMaskIntoConstraints(false);
    activate(&[quiet.widthAnchor().constraintEqualToConstant(QUIET), quiet.heightAnchor().constraintEqualToConstant(QUIET)]);
    quiet
}

/// Sets a button as the stop of an open microphone, in the red of every recorder.
pub(super) fn recording_ink(button: &NSButton) {
    button.setBezelColor(Some(&NSColor::systemRedColor()));
    if button.respondsToSelector(sel!(setTintProminence:)) {
        button.setTintProminence(NSTintProminence::Primary);
    }
}

/// Two symbols side by side that each do something when pressed: back and forward, smaller
/// and larger. `spoken` is what VoiceOver calls each.
pub(super) fn pair(mtm: MainThreadMarker, controller: &Controller, symbols: [&str; 2], spoken: [&str; 2], action: Sel) -> Retained<NSSegmentedControl> {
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

/// A row of words side by side, each a choice of one: the spans of the chart, the orders
/// of the bookmarks. `spoken` is what VoiceOver calls the whole.
pub(super) fn choice(mtm: MainThreadMarker, controller: &Controller, names: &[&str], chosen: usize, action: Sel, spoken: &str) -> Retained<NSSegmentedControl> {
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

/// A toolbar item that shows `view`.
pub(super) fn tool(mtm: MainThreadMarker, id: &str, label: &str, view: &NSView) -> Retained<NSToolbarItem> {
    let item = NSToolbarItem::initWithItemIdentifier(NSToolbarItem::alloc(mtm), &ns(id));
    item.setLabel(&ns(label));
    item.setPaletteLabel(&ns(label));
    item.setView(Some(view));
    item
}

/// The system's serif face, the one a dictionary's entries are set in.
pub(super) fn serif(size: f64, weight: NSFontWeight, italic: bool) -> Retained<NSFont> {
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
pub(super) fn heading(mtm: MainThreadMarker, text: &str) -> Retained<NSTextField> {
    let string = NSMutableAttributedString::initWithString(NSMutableAttributedString::alloc(), &ns(&text.to_uppercase()));
    let whole = NSRange::new(0, string.length());
    // SAFETY: the attribute names are AppKit's and each value is of the class its name takes.
    unsafe {
        string.addAttribute_value_range(NSFontAttributeName, &NSFont::systemFontOfSize_weight(11.0 * SCALE.get(), NSFontWeightSemibold), whole);
        string.addAttribute_value_range(NSKernAttributeName, &NSNumber::new_f64(0.6), whole);
    }
    let label = NSTextField::labelWithAttributedString(&string, mtm);
    label.setTextColor(Some(&NSColor::secondaryLabelColor()));
    label
}

/// A hairline, under a heading.
pub(super) fn rule(mtm: MainThreadMarker) -> Retained<NSBox> {
    let line = NSBox::new(mtm);
    line.setBoxType(NSBoxType::Separator);
    line
}

/// A label of the plain face: what the page says about the entry, not the entry.
pub(super) fn text(mtm: MainThreadMarker, text: &str, size: f64, secondary: bool) -> Retained<NSTextField> {
    let label = NSTextField::wrappingLabelWithString(&ns(text), mtm);
    label.setFont(Some(&NSFont::systemFontOfSize(size * SCALE.get())));
    label.setSelectable(true);
    if secondary {
        label.setTextColor(Some(&NSColor::secondaryLabelColor()));
    }
    label
}

/// Text to be read, in the serif face.
pub(super) fn prose(mtm: MainThreadMarker, text: &str, size: f64, italic: bool) -> Retained<NSTextField> {
    let label = NSTextField::wrappingLabelWithString(&ns(text), mtm);
    // SAFETY: a constant of AppKit.
    label.setFont(Some(&serif(size * SCALE.get(), unsafe { NSFontWeightRegular }, italic)));
    label.setSelectable(true);
    label
}

/// The headword, heavy and in the serif face, as a dictionary sets it.
pub(super) fn headword(mtm: MainThreadMarker, title: &str) -> Retained<NSTextField> {
    let label = NSTextField::wrappingLabelWithString(&ns(title), mtm);
    // SAFETY: a constant of AppKit.
    label.setFont(Some(&serif(30.0 * SCALE.get(), unsafe { NSFontWeightBold }, false)));
    label.setSelectable(true);
    label
}

/// The word's sounds, grey and in the serif face like the pronunciation beside a headword,
/// with the one to work on heavier and underlined (not by colour alone).
pub(super) fn sounds_line(mtm: MainThreadMarker, text: &str, marks: &[(usize, usize)], size: f64) -> Retained<NSTextField> {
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
    label.setAllowsEditingTextAttributes(true);
    label
}

/// Has a line of set text end in an ellipsis where it is cut. A text with attributes breaks
/// as its own paragraph says and not as its label does, and by itself it goes on to a line
/// that is not shown: what is missing would not be seen to be.
pub(super) fn cut_at_the_end(label: &NSTextField) {
    let string = NSMutableAttributedString::initWithAttributedString(NSMutableAttributedString::alloc(), &label.attributedStringValue());
    let paragraph = NSMutableParagraphStyle::new();
    paragraph.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    let whole = NSRange::new(0, string.length());
    // SAFETY: the attribute's name is AppKit's, the value is of the class it takes, and the
    // range is the string's.
    unsafe { string.addAttribute_value_range(NSParagraphStyleAttributeName, &paragraph, whole) };
    label.setAttributedStringValue(&string);
}

/// Sets a line whose words are not all set alike. A label that can be selected is given an
/// editor by the first click on it, which shows the text in one plain style (and leaves it
/// so) unless the label allows a text to have styles of its own.
fn set_styled(label: &NSTextField, string: &NSAttributedString) {
    label.setAllowsEditingTextAttributes(true);
    label.setAttributedStringValue(string);
}

/// A person's own sentence, set as a dictionary sets its examples, with the page's word
/// heavier where it was said, as a dictionary sets the headword in an example: marked by
/// its weight, not by colour.
///
/// `line` is the part of it to say again in a practice try: where that is not the whole,
/// the rest stands back in grey, as what was said around it.
///
/// `weak` are the words of it that came out weak, underlined as in a try of a line.
pub(super) fn sentence_line(
    mtm: MainThreadMarker,
    text: &str,
    mark: Option<(usize, usize)>,
    weak: &[WeakPlace],
    line: Option<(usize, usize)>,
    size: f64,
) -> Retained<NSTextField> {
    let label = prose(mtm, text, size, true);
    if mark.is_none() && line.is_none() && weak.is_empty() {
        return label;
    }
    let size = size * SCALE.get();
    let string = NSMutableAttributedString::initWithString(NSMutableAttributedString::alloc(), &ns(text));
    let whole = NSRange::new(0, string.length());
    let mark = mark.filter(|(start, length)| start + length <= whole.length);
    // SAFETY: the attribute names are AppKit's, each value is of the class its name takes,
    // and the ranges are inside the string.
    unsafe {
        string.addAttribute_value_range(NSFontAttributeName, &serif(size, NSFontWeightRegular, true), whole);
        if let Some((start, length)) = mark {
            string.addAttribute_value_range(NSFontAttributeName, &serif(size, NSFontWeightBold, true), NSRange::new(start, length));
        }
        if let Some((from, long)) = line.filter(|(from, long)| from + long <= whole.length && *long < whole.length) {
            let grey = NSColor::secondaryLabelColor();
            string.addAttribute_value_range(NSForegroundColorAttributeName, &grey, NSRange::new(0, from));
            string.addAttribute_value_range(NSForegroundColorAttributeName, &grey, NSRange::new(from + long, whole.length - from - long));
        }
    }
    underline(&string, weak);
    set_styled(&label, &string);
    label
}

/// Underlines the words of a text that came out weak: the line says that a word was weak,
/// and its shape and colour how far off it was. Solid and red, a listener would not have
/// taken it for the word; dotted and orange, it came across, and not as a native speaker
/// says it. Two shapes, so that nothing is said by the colour alone.
fn underline(string: &NSMutableAttributedString, weak: &[WeakPlace]) {
    for place in weak.iter().filter(|place| place.at + place.long <= string.length()) {
        let (style, color) = match place.how {
            Weakness::Word => (NSUnderlineStyle::Thick, NSColor::systemRedColor()),
            Weakness::Accent => (NSUnderlineStyle::Thick | NSUnderlineStyle::PatternDot, NSColor::systemOrangeColor()),
        };
        let range = NSRange::new(place.at, place.long);
        // SAFETY: the attribute names are AppKit's, each value is of the class its name
        // takes, and the range is inside the string.
        unsafe {
            string.addAttribute_value_range(NSUnderlineStyleAttributeName, &NSNumber::new_isize(style.0), range);
            string.addAttribute_value_range(NSUnderlineColorAttributeName, &color, range);
        }
    }
}

/// A line of the plain face, small and grey, with some of its words underlined as weak words
/// of a text are: what tells the two lines apart is what is written over them.
pub(super) fn underlined(mtm: MainThreadMarker, line: &str, marks: &[WeakPlace], size: f64) -> Retained<NSTextField> {
    let string = NSMutableAttributedString::initWithString(NSMutableAttributedString::alloc(), &ns(line));
    let whole = NSRange::new(0, string.length());
    // SAFETY: the attribute names are AppKit's and each value is of the class its name takes.
    unsafe {
        string.addAttribute_value_range(NSFontAttributeName, &NSFont::systemFontOfSize(size * SCALE.get()), whole);
        string.addAttribute_value_range(NSForegroundColorAttributeName, &NSColor::secondaryLabelColor(), whole);
    }
    underline(&string, marks);
    NSTextField::labelWithAttributedString(&string, mtm)
}

/// What a try came to, in the face of what is read, with the words named in it that came out
/// weak underlined.
pub(super) fn verdict_line(mtm: MainThreadMarker, words: &str, weak: &[WeakPlace], size: f64) -> Retained<NSTextField> {
    let label = prose(mtm, words, size, false);
    let string = NSMutableAttributedString::initWithString(NSMutableAttributedString::alloc(), &ns(words));
    let whole = NSRange::new(0, string.length());
    // SAFETY: the attribute names are AppKit's and each value is of the class its name takes.
    unsafe {
        string.addAttribute_value_range(NSFontAttributeName, &serif(size * SCALE.get(), NSFontWeightSemibold, false), whole);
        string.addAttribute_value_range(NSForegroundColorAttributeName, &NSColor::labelColor(), whole);
    }
    underline(&string, weak);
    set_styled(&label, &string);
    label
}

/// A sentence of a text that is read aloud, set by where it stands ([`set_read`]).
pub(super) fn read_line(mtm: MainThreadMarker, line: &crate::report_model::ReadLine, size: f64) -> Retained<NSTextField> {
    let label = prose(mtm, &line.text, size, false);
    set_read(&label, &line.text, &line.strong, &line.state, size);
    label
}

/// Sets `label` to how a sentence that was read came out: its rating, a dot of its colour and
/// the number, which says what the colour repeats; that one was passed over; or nothing yet.
pub(super) fn set_rated(label: &NSTextField, state: &crate::report_model::ReadState, size: f64) {
    use crate::report_model::ReadState;
    let size = size * SCALE.get();
    let (words, grade) = match state {
        ReadState::Read { rated: Some((rating, grade)), .. } => (format!("●\u{a0}{rating}"), Some(*grade)),
        ReadState::Passed => ("skipped".to_owned(), None),
        _ => (String::new(), None),
    };
    let string = NSMutableAttributedString::initWithString(NSMutableAttributedString::alloc(), &ns(&words));
    let whole = NSRange::new(0, string.length());
    let small = if grade.is_some() { size * 0.65 } else { size * 0.55 };
    let paragraph = NSMutableParagraphStyle::new();
    paragraph.setAlignment(NSTextAlignment::Right);
    // SAFETY: the attribute names are AppKit's, each value is of the class its name takes,
    // and the ranges are inside the string.
    unsafe {
        string.addAttribute_value_range(NSFontAttributeName, &NSFont::monospacedDigitSystemFontOfSize_weight(small, NSFontWeightRegular), whole);
        string.addAttribute_value_range(NSForegroundColorAttributeName, &NSColor::secondaryLabelColor(), whole);
        string.addAttribute_value_range(NSParagraphStyleAttributeName, &paragraph, whole);
        if let Some(grade) = grade {
            let dot = NSRange::new(0, 1);
            string.addAttribute_value_range(NSFontAttributeName, &NSFont::systemFontOfSize(size * 0.45), dot);
            string.addAttribute_value_range(NSForegroundColorAttributeName, &crate::chart::graded(grade), dot);
            // The dot is smaller, and in the middle of the number and not at its foot.
            string.addAttribute_value_range(NSBaselineOffsetAttributeName, &NSNumber::new_f64(size * 0.06), dot);
        }
    }
    label.setAttributedStringValue(&string);
}

/// Sets a sentence of a text that is read aloud (`text`, in `label`) by where it stands.
/// With the microphone closed it is in full ink, to be looked over. With it open what is
/// still to be said is in grey, and each word turns to full ink once it is said well. One
/// that was read has its weak words underlined; its rating is beside it ([`set_rated`]).
/// `strong` are the places of the word it is read for, heavier in every state. Every sentence is of one size and
/// stays where it is: the ink is all that
/// changes while a text is read, and it is a difference of how dark it is, not of colour.
/// Places are in UTF-16 units.
pub(super) fn set_read(label: &NSTextField, text: &str, strong: &[(usize, usize)], state: &crate::report_model::ReadState, size: f64) {
    use crate::report_model::ReadState;
    let size = size * SCALE.get();
    let string = NSMutableAttributedString::initWithString(NSMutableAttributedString::alloc(), &ns(text));
    let whole = NSRange::new(0, string.length());
    let inside = |(start, length): &&(usize, usize)| start + length <= whole.length;
    // The ink of the whole, the places in full ink, and the weak words.
    let none: &[(usize, usize)] = &[];
    let (ink, full, weak) = match state {
        ReadState::Waiting => (NSColor::labelColor(), none, &[][..]),
        ReadState::Read { weak, .. } => (NSColor::labelColor(), none, weak.as_slice()),
        ReadState::Now { said } => (NSColor::secondaryLabelColor(), said.as_slice(), &[][..]),
        ReadState::Ahead | ReadState::Passed => (NSColor::secondaryLabelColor(), none, &[][..]),
    };
    // SAFETY: the attribute names are AppKit's, each value is of the class its name takes,
    // and the ranges are inside the string.
    unsafe {
        string.addAttribute_value_range(NSFontAttributeName, &serif(size, NSFontWeightRegular, false), whole);
        for (start, length) in strong.iter().filter(inside) {
            string.addAttribute_value_range(NSFontAttributeName, &serif(size, NSFontWeightBold, false), NSRange::new(*start, *length));
        }
        string.addAttribute_value_range(NSForegroundColorAttributeName, &ink, whole);
        for (start, length) in full.iter().filter(inside) {
            string.addAttribute_value_range(NSForegroundColorAttributeName, &NSColor::labelColor(), NSRange::new(*start, *length));
        }
    }
    underline(&string, weak);
    set_styled(label, &string);
}

/// The place in a label's text that the point `at` of the label is on, in UTF-16 units; none
/// where the point is on no letter. The text is laid out again as the label draws it: a
/// label says nothing of where its letters are.
pub(in crate::report_window) fn text_index_at(label: &NSTextField, at: NSPoint) -> Option<usize> {
    // Held whole until the answer is read: the layout does not keep its text alive.
    let laid = laid_out(label)?;
    let (manager, container) = (&laid.manager, &laid.container);
    let point = NSPoint::new(at.x - laid.origin.x, at.y - laid.origin.y);
    let glyph = manager.glyphIndexForPoint_inTextContainer(point, container);
    // The nearest glyph is given for a point on none: only a point inside its box is on it.
    let on = manager.boundingRectForGlyphRange_inTextContainer(NSRange::new(glyph, 1), container);
    let inside = point.x >= on.origin.x && point.x < on.origin.x + on.size.width && point.y >= on.origin.y && point.y < on.origin.y + on.size.height;
    inside.then(|| manager.characterIndexForGlyphAtIndex(glyph))
}

/// How many of the underlined words under `root` a click would not find: in each line that
/// opens its words, the middle of the first letter of each is looked up as a click is. For
/// the check a build is given (`school-of-voice voiceover report`): a layout that finds no
/// letter draws the same page, and nothing else would notice it.
pub(in crate::report_window) fn words_a_click_misses(root: &NSView) -> usize {
    let mut missed = 0;
    if let Some(label) = root.downcast_ref::<NSTextField>().filter(|label| !label.gestureRecognizers().is_empty()) {
        let text = label.attributedStringValue();
        let mut at = 0;
        while at < text.length() {
            let mut run = NSRange::new(at, 1);
            // SAFETY: the place is inside the text, and the range is ours to be written to.
            let underlined = unsafe { text.attribute_atIndex_effectiveRange(NSUnderlineStyleAttributeName, at, &mut run) }.is_some();
            let found = underlined.then(|| {
                let laid = laid_out(label)?;
                // SAFETY: the place is inside the text; no actual range is asked for.
                let glyphs = unsafe { laid.manager.glyphRangeForCharacterRange_actualCharacterRange(NSRange::new(at, 1), std::ptr::null_mut()) };
                let on = laid.manager.boundingRectForGlyphRange_inTextContainer(glyphs, &laid.container);
                let middle = NSPoint::new(laid.origin.x + on.origin.x + on.size.width / 2.0, laid.origin.y + on.origin.y + on.size.height / 2.0);
                text_index_at(label, middle)
            });
            if let Some(found) = found {
                missed += usize::from(found != Some(at));
            }
            at = (run.location + run.length).max(at + 1);
        }
    }
    missed + root.subviews().iter().map(|below| words_a_click_misses(&below)).sum::<usize>()
}

/// A label's text laid out as its cell draws it.
struct LaidOut {
    /// The text. The layout reads it for as long as it is asked anything and does not own
    /// it: taken apart, this would let the text go and leave a layout of nothing.
    _storage: Retained<NSTextStorage>,
    manager: Retained<NSLayoutManager>,
    container: Retained<NSTextContainer>,
    /// Where in the label the layout begins.
    origin: NSPoint,
}

fn laid_out(label: &NSTextField) -> Option<LaidOut> {
    let cell = label.cell()?;
    let within = cell.titleRectForBounds(label.bounds());
    let storage = NSTextStorage::new();
    storage.setAttributedString(&label.attributedStringValue());
    let manager = NSLayoutManager::new();
    let container = NSTextContainer::initWithSize(NSTextContainer::alloc(), NSSize::new(within.size.width, f64::MAX));
    // What a cell leaves at each end of a line.
    container.setLineFragmentPadding(2.0);
    manager.addTextContainer(&container);
    storage.addLayoutManager(&manager);
    manager.ensureLayoutForTextContainer(&container);
    Some(LaidOut { _storage: storage, manager, container, origin: within.origin })
}

pub(super) fn row_of(mtm: MainThreadMarker, views: &[&NSView], spacing: f64, alignment: NSLayoutAttribute) -> Retained<NSStackView> {
    let row = NSStackView::new(mtm);
    row.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    row.setAlignment(alignment);
    row.setSpacing(spacing);
    for view in views {
        row.addArrangedSubview(view);
    }
    row
}

/// Views one under another from their leading edge, each with the space after it.
pub(super) fn column_of(mtm: MainThreadMarker, views: &[(&NSView, f64)]) -> Retained<NSStackView> {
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

/// Takes `view` and everything in it out of what VoiceOver stops on: for the parts of
/// something that is read as one.
pub(super) fn hide_from_voiceover(view: &NSView) {
    view.setAccessibilityElement(false);
    if let Some(cell) = view.downcast_ref::<NSControl>().and_then(NSControl::cell) {
        cell.setAccessibilityElement(false);
    }
    for inner in view.subviews().iter() {
        hide_from_voiceover(&inner);
    }
}

/// Has VoiceOver say `text` now: for what appears on the page by itself, some seconds
/// after a button was pressed. Nothing is said to anyone who has no VoiceOver on.
pub(super) fn announce(window: &NSWindow, text: &str) {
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
