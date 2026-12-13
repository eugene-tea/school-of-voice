//! The pieces a page and a row of the list are built of: labels in the page's two faces,
//! buttons with their names for VoiceOver, rows and columns of views. Standard controls,
//! system fonts and system colours only.

use std::cell::Cell;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{AnyThread, MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSBezelStyle, NSBox, NSBoxType, NSButton, NSCellImagePosition, NSColor, NSControl, NSFont,
    NSFontAttributeName, NSForegroundColorAttributeName, NSFontDescriptorSymbolicTraits, NSFontDescriptorSystemDesignSerif, NSFontWeight, NSFontWeightBold,
    NSFontWeightRegular, NSFontWeightSemibold, NSImage, NSImageSymbolConfiguration, NSKernAttributeName, NSLayoutAttribute,
    NSLayoutConstraint, NSSegmentSwitchTracking, NSSegmentedControl, NSStackView, NSTextField, NSTintProminence,
    NSToolbarItem, NSUnderlineStyleAttributeName, NSUserInterfaceLayoutOrientation, NSView, NSWindow,
};
use objc2_foundation::{MainThreadMarker, NSArray, NSInteger, NSMutableAttributedString, NSNumber, NSObjectProtocol, NSRange, NSString};

use super::Controller;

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

/// Gives one of a page's buttons an edge and a shadow, and the page's main one the accent
/// colour: among lines of text a plain button's flat grey capsule reads, from a little
/// away, as one more label.
pub(super) fn raised(button: &NSButton, main: bool) {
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

/// A round play button without a frame, in the accent colour: the one beside a sentence.
pub(super) fn play_button(mtm: MainThreadMarker, controller: &Controller, action: Sel, spoken: &str) -> Retained<NSButton> {
    let play = button(mtm, controller, "", Some("play.circle.fill"), action, spoken);
    play.setBordered(false);
    // SAFETY: a constant of AppKit.
    let larger = NSImageSymbolConfiguration::configurationWithPointSize_weight(22.0, unsafe { NSFontWeightRegular });
    play.setSymbolConfiguration(Some(&larger));
    play.setContentTintColor(Some(&NSColor::controlAccentColor()));
    play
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
        string.addAttribute_value_range(NSFontAttributeName, &NSFont::systemFontOfSize_weight(11.0, NSFontWeightSemibold), whole);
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
    label
}

/// A person's own sentence, set as a dictionary sets its examples, with the page's word
/// heavier where it was said, as a dictionary sets the headword in an example: marked by
/// its weight, not by colour. The underline is kept for the sound that came out weak.
///
/// `line` is the part of it to say again in a practice try: where that is not the whole,
/// the rest stands back in grey, as what was said around it.
pub(super) fn sentence_line(mtm: MainThreadMarker, text: &str, mark: Option<(usize, usize)>, line: Option<(usize, usize)>, size: f64) -> Retained<NSTextField> {
    let label = prose(mtm, text, size, true);
    if mark.is_none() && line.is_none() {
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
    label.setAttributedStringValue(&string);
    label
}

/// A line as it was said in a practice try: the page's word heavier, and the other words
/// that came out weak underlined, as a weak sound is under a headword (not by colour).
pub(super) fn said_line(mtm: MainThreadMarker, text: &str, mark: Option<(usize, usize)>, weak: &[(usize, usize)], size: f64) -> Retained<NSTextField> {
    let label = prose(mtm, text, size, true);
    let size = size * SCALE.get();
    let string = NSMutableAttributedString::initWithString(NSMutableAttributedString::alloc(), &ns(text));
    let whole = NSRange::new(0, string.length());
    let inside = |(start, length): &(usize, usize)| start + length <= whole.length;
    // SAFETY: the attribute names are AppKit's, each value is of the class its name takes,
    // and the ranges are inside the string.
    unsafe {
        string.addAttribute_value_range(NSFontAttributeName, &serif(size, NSFontWeightRegular, true), whole);
        if let Some((start, length)) = mark.filter(inside) {
            string.addAttribute_value_range(NSFontAttributeName, &serif(size, NSFontWeightBold, true), NSRange::new(start, length));
        }
        for (start, length) in weak.iter().filter(|place| inside(place)) {
            string.addAttribute_value_range(NSUnderlineStyleAttributeName, &NSNumber::new_isize(1), NSRange::new(*start, *length));
        }
    }
    label.setAttributedStringValue(&string);
    label
}

/// A round button without a frame, in grey: what there is to hear at the end of a line,
/// which is second to the microphone the line begins with.
pub(super) fn quiet_button(mtm: MainThreadMarker, controller: &Controller, symbol: &str, action: Sel, spoken: &str) -> Retained<NSButton> {
    let quiet = button(mtm, controller, "", Some(symbol), action, spoken);
    quiet.setBordered(false);
    // SAFETY: a constant of AppKit.
    let larger = NSImageSymbolConfiguration::configurationWithPointSize_weight(20.0, unsafe { NSFontWeightRegular });
    quiet.setSymbolConfiguration(Some(&larger));
    quiet.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
    quiet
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
