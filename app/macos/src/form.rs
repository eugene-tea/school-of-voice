//! A small AppKit toolkit for the Settings window: a form of groups, each a column of rows
//! with a title, an optional grey explanation and a control at the trailing edge, straight
//! on the window background as in the toolbar-tab settings windows of Safari, Finder, Mail
//! and Xcode. Standard controls, system fonts and dynamic system colours only, so light and
//! dark both come from AppKit.
//!
//! Layout is by frames in a flipped view (top-down), computed once per build; where a row's
//! parts go is pure math ([`row_layout`]). Controls send their action to an
//! [`ActionTarget`], which hands the control's tag to a Rust closure. Main thread only.

use std::cell::RefCell;
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{ClassType, DefinedClass, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSButton, NSColor, NSControl, NSControlSize, NSControlStateValueOff, NSControlStateValueOn, NSFont,
    NSImage, NSImageView, NSLineBreakMode, NSMenuItem, NSPopUpButton, NSProgressIndicator, NSProgressIndicatorStyle, NSSwitch,
    NSTextField, NSView,
};
use objc2_foundation::{MainThreadMarker, NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString};

define_class!(
    // SAFETY: NSView has no subclassing requirements; FlippedView does not implement Drop.
    #[unsafe(super = NSView)]
    #[thread_kind = MainThreadOnly]
    #[name = "SOVFormFlippedView"]
    pub struct FlippedView;

    // SAFETY: NSObjectProtocol has no safety requirements.
    unsafe impl NSObjectProtocol for FlippedView {}

    impl FlippedView {
        // SAFETY: signature matches NSView's `isFlipped`.
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
    }
);

impl FlippedView {
    /// A top-down view of `size`.
    pub fn new(mtm: MainThreadMarker, size: NSSize) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        // SAFETY: NSView's designated initializer on a freshly allocated instance.
        unsafe { msg_send![super(this), initWithFrame: NSRect::new(NSPoint::new(0.0, 0.0), size)] }
    }
}

/// The closure an [`ActionTarget`] calls with the sender's tag.
pub type ActionFn = Rc<dyn Fn(isize)>;

define_class!(
    // SAFETY: NSObject has no subclassing requirements; the ivar is plain Rust data.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[name = "SOVFormActionTarget"]
    #[ivars = RefCell<Option<ActionFn>>]
    pub struct ActionTarget;

    // SAFETY: NSObjectProtocol has no safety requirements.
    unsafe impl NSObjectProtocol for ActionTarget {}

    impl ActionTarget {
        // SAFETY: action signature `- (void)act:(id)sender`.
        #[unsafe(method(act:))]
        fn act(&self, sender: Option<&AnyObject>) {
            let Some(sender) = sender else { return };
            // SAFETY: every sender is an NSControl or an NSToolbarItem; both answer `tag`.
            let tag: isize = unsafe { msg_send![sender, tag] };
            let f = self.ivars().borrow().clone();
            if let Some(f) = f {
                f(tag);
            }
        }
    }
);

impl ActionTarget {
    /// A target that calls `f` with each sender's tag.
    pub fn new(mtm: MainThreadMarker, f: impl Fn(isize) + 'static) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(RefCell::new(Some(Rc::new(f))));
        // SAFETY: NSObject's init on a freshly allocated instance.
        unsafe { msg_send![super(this), init] }
    }

    /// The action every control sends.
    pub fn action() -> Sel {
        sel!(act:)
    }
}

/// Wires `control` to `target` with `tag`.
pub fn wire(control: &NSControl, target: &ActionTarget, tag: isize) {
    // SAFETY: the target outlives the window's controls (the window's owner keeps both).
    unsafe {
        control.setTarget(Some(target));
        control.setAction(Some(ActionTarget::action()));
    }
    control.setTag(tag);
}

/// A label that wraps at `width`; returns it and its height.
pub fn wrapping(mtm: MainThreadMarker, text: &str, width: f64, size: f64, color: &NSColor) -> (Retained<NSTextField>, f64) {
    let label = NSTextField::wrappingLabelWithString(&NSString::from_str(text), mtm);
    label.setFont(Some(&NSFont::systemFontOfSize(size)));
    label.setTextColor(Some(color));
    label.setSelectable(false);
    label.setPreferredMaxLayoutWidth(width);
    let height = height_of(&label, width);
    label.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, height)));
    (label, height)
}

/// A text field's height at `width`.
pub fn height_of(field: &NSTextField, width: f64) -> f64 {
    field.sizeThatFits(NSSize::new(width, 10_000.0)).height.ceil()
}

/// A switch, on or off.
pub fn switch(mtm: MainThreadMarker, on: bool, target: &ActionTarget, tag: isize) -> Retained<NSSwitch> {
    let switch = NSSwitch::new(mtm);
    switch.setControlSize(NSControlSize::Mini);
    set_switch(&switch, on);
    switch.sizeToFit();
    wire(&switch, target, tag);
    switch
}

/// A push button.
pub fn button(mtm: MainThreadMarker, title: &str, target: &ActionTarget, tag: isize) -> Retained<NSButton> {
    // SAFETY: the target outlives the window's controls (the window's owner keeps both) and
    // answers the action.
    let button = unsafe {
        NSButton::buttonWithTitle_target_action(&NSString::from_str(title), Some(target), Some(ActionTarget::action()), mtm)
    };
    button.setTag(tag);
    button.sizeToFit();
    button
}

/// The system's small spinner, turning: something is going on and its end is not known.
pub fn spinner(mtm: MainThreadMarker) -> Retained<NSProgressIndicator> {
    let spinner = NSProgressIndicator::new(mtm);
    spinner.setStyle(NSProgressIndicatorStyle::Spinning);
    spinner.setControlSize(NSControlSize::Small);
    spinner.setIndeterminate(true);
    spinner.sizeToFit();
    // SAFETY: the sender is optional and not used by the indicator.
    unsafe { spinner.startAnimation(None) };
    spinner
}

pub fn is_on(switch: &NSSwitch) -> bool {
    switch.state() == NSControlStateValueOn
}

pub fn set_switch(switch: &NSSwitch, on: bool) {
    switch.setState(if on { NSControlStateValueOn } else { NSControlStateValueOff });
}

/// A pop-up button with `items`, `selected` chosen. Two items may have the same title (two
/// microphones of one make), so they go in as menu items: a pop-up asked to add a title it
/// already has moves the old item instead.
pub fn popup(mtm: MainThreadMarker, items: &[String], selected: usize, target: &ActionTarget, tag: isize) -> Retained<NSPopUpButton> {
    let popup = NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), NSRect::ZERO, false);
    if let Some(menu) = popup.menu() {
        for title in items {
            let item = NSMenuItem::new(mtm);
            item.setTitle(&NSString::from_str(title));
            menu.addItem(&item);
        }
    }
    popup.selectItemAtIndex(selected as isize);
    popup.sizeToFit();
    wire(&popup, target, tag);
    popup
}

/// One row of a group.
pub struct Row {
    /// The leading title.
    pub title: String,
    /// Grey text under the title: how things stand, or what the choice does that its name
    /// does not say.
    pub detail: Option<String>,
    /// More about the control than the row says: under the pointer, and to VoiceOver.
    pub help: Option<String>,
    /// The detail in this colour instead of grey (something is wrong).
    pub detail_color: Option<Retained<NSColor>>,
    /// Controls at the trailing edge, left to right.
    pub trailing: Vec<Retained<NSView>>,
    /// A picture before the title: an app's icon in a list of apps.
    pub icon: Option<Retained<NSImage>>,
}

impl Row {
    /// A row with a title and one trailing control.
    pub fn new(title: &str, control: Option<Retained<NSView>>) -> Self {
        Self { title: title.into(), detail: None, help: None, detail_color: None, trailing: control.into_iter().collect(), icon: None }
    }

    /// With a picture before the title.
    pub fn icon(mut self, icon: Retained<NSImage>) -> Self {
        self.icon = Some(icon);
        self
    }

    /// With grey text under the title.
    pub fn detail(mut self, text: impl Into<String>) -> Self {
        self.detail = Some(text.into());
        self
    }

    /// With more about its control, which the row does not show.
    pub fn help(mut self, text: impl Into<String>) -> Self {
        self.help = Some(text.into());
        self
    }
}

/// Window edge to the rows' text and controls.
pub const MARGIN: f64 = 32.0;
/// An app's icon in a list of apps, as System Settings sizes it, and the room after it.
const ICON: f64 = 26.0;
const ICON_GAP: f64 = 10.0;
/// Space above and below a row's title block.
const PAD_Y: f64 = 9.0;
/// A row's least height: a one-line title with a switch.
const ROW_MIN: f64 = 40.0;
/// The same in a list of apps, whose rows are many and of one kind.
const LISTED_MIN: f64 = 36.0;
/// Space after a group.
pub const GROUP_GAP: f64 = 14.0;
/// Space under the last thing; a group's own gap gives way to it.
pub const BOTTOM: f64 = 20.0;
/// Space between trailing controls, and between the text and the first of them.
const GAP: f64 = 8.0;
/// The narrowest text column.
const TEXT_MIN: f64 = 80.0;

/// A frame in a flipped (top-down) view.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Frame {
    fn rect(self) -> NSRect {
        NSRect::new(NSPoint::new(self.x, self.y), NSSize::new(self.w, self.h))
    }
}

/// The sizes of one row's parts, measured before layout.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RowSizes {
    /// The trailing controls' sizes, left to right.
    pub trailing: Vec<(f64, f64)>,
    /// The title's height at the text width.
    pub title_h: f64,
    /// The detail's height at the text width, if any.
    pub detail_h: Option<f64>,
    /// The row is one of a list.
    pub listed: bool,
}

/// Where one row's parts go, relative to its group's top-left.
#[derive(Debug, Clone, PartialEq)]
pub struct RowLayout {
    pub title: Frame,
    pub detail: Option<Frame>,
    /// The trailing controls, left to right.
    pub trailing: Vec<Frame>,
    /// The row's height (the next row starts there).
    pub height: f64,
}

/// The width of the text column of a row `width` wide with these trailing controls.
pub fn text_width(width: f64, trailing: &[(f64, f64)]) -> f64 {
    let controls: f64 = trailing.iter().map(|(w, _)| w + GAP).sum();
    (width - controls).max(TEXT_MIN)
}

/// Lays out one row `width` wide at `top`: the title block and the controls centred on the
/// row's middle.
pub fn row_layout(width: f64, top: f64, sizes: &RowSizes) -> RowLayout {
    let text_w = text_width(width, &sizes.trailing);
    let text_h = sizes.title_h + sizes.detail_h.map_or(0.0, |h| 2.0 + h);
    let trailing_h = sizes.trailing.iter().fold(0.0_f64, |a, (_, h)| a.max(*h));
    let height = if sizes.listed {
        (text_h + 2.0 * PAD_Y).max(LISTED_MIN)
    } else {
        (text_h.max(trailing_h) + 2.0 * PAD_Y).max(ROW_MIN)
    };
    let mid = top + height / 2.0;
    let title = Frame { x: 0.0, y: mid - text_h / 2.0, w: text_w, h: sizes.title_h };
    let detail = sizes.detail_h.map(|h| Frame { x: 0.0, y: title.y + sizes.title_h + 2.0, w: text_w, h });
    let widths: f64 = sizes.trailing.iter().map(|(w, _)| w).sum();
    let mut x = width - widths - GAP * sizes.trailing.len().saturating_sub(1) as f64;
    let mut trailing = Vec::new();
    for (w, h) in &sizes.trailing {
        trailing.push(Frame { x, y: (mid - h / 2.0).round(), w: *w, h: *h });
        x += w + GAP;
    }
    RowLayout { title, detail, trailing, height }
}

/// A form's height with its content ending at `y`, of which `trailing_gap` is a last
/// group's gap with nothing after it: the bottom margin takes that gap's place.
pub fn finished_height(y: f64, trailing_gap: f64) -> f64 {
    y - trailing_gap + BOTTOM
}

/// Builds a form top-down.
pub struct Form {
    mtm: MainThreadMarker,
    width: f64,
    view: Retained<FlippedView>,
    y: f64,
    /// The gap the last group left, while nothing came after it.
    trailing_gap: f64,
}

impl Form {
    /// An empty form `width` wide.
    pub fn new(mtm: MainThreadMarker, width: f64) -> Self {
        Self { mtm, width, view: FlippedView::new(mtm, NSSize::new(width, 10.0)), y: 20.0, trailing_gap: 0.0 }
    }

    /// An empty form that goes right under another view, with no room of its own on top.
    pub fn under(mtm: MainThreadMarker, width: f64) -> Self {
        Self { y: 0.0, ..Self::new(mtm, width) }
    }

    /// The content width inside the margins.
    pub fn inner(&self) -> f64 {
        self.width - 2.0 * MARGIN
    }

    fn place(&mut self, view: &NSView, height: f64) {
        let size = view.frame().size;
        view.setFrame(NSRect::new(NSPoint::new(MARGIN, self.y), NSSize::new(size.width, height)));
        self.view.addSubview(view);
        self.y += height;
        self.trailing_gap = 0.0;
    }

    /// Grey text under a group. `room_for` is the longest text the note will ever show, when
    /// its words change while the window is open: the note is made tall enough for it.
    pub fn footnote(&mut self, text: &str, room_for: Option<&str>) -> Retained<NSTextField> {
        self.y += 6.0;
        let grey = NSColor::secondaryLabelColor();
        let (label, mut height) = wrapping(self.mtm, text, self.inner(), 11.0, &grey);
        if let Some(longest) = room_for {
            height = height.max(wrapping(self.mtm, longest, self.inner(), 11.0, &grey).1);
        }
        self.place(&label, height);
        label
    }

    /// A small grey heading over the group that follows, as System Settings heads a box:
    /// for a pane that holds two things.
    pub fn heading(&mut self, text: &str) {
        let label = NSTextField::labelWithString(&NSString::from_str(text), self.mtm);
        // SAFETY: a constant of AppKit.
        label.setFont(Some(&NSFont::systemFontOfSize_weight(11.0, unsafe { objc2_app_kit::NSFontWeightSemibold })));
        label.setTextColor(Some(&NSColor::secondaryLabelColor()));
        label.sizeToFit();
        let height = label.frame().size.height;
        self.place(&label, height);
        self.y += 2.0;
    }

    /// A group of rows, one under the other.
    pub fn group(&mut self, rows: Vec<Row>) {
        let width = self.inner();
        let content = FlippedView::new(self.mtm, NSSize::new(width, 10.0));
        let mut y = 0.0;
        for row in rows {
            y += self.row(&content, row, y, width);
        }
        content.setFrameSize(NSSize::new(width, y));
        self.place(&content, y);
        self.y += GROUP_GAP;
        self.trailing_gap = GROUP_GAP;
    }

    /// Lays one row out in `content` at `top`; returns its height.
    fn row(&self, content: &FlippedView, row: Row, top: f64, full: f64) -> f64 {
        // The text and the controls keep their layout, moved over by the picture's room.
        let indent = if row.icon.is_some() { ICON + ICON_GAP } else { 0.0 };
        let width = full - indent;
        let trailing: Vec<(f64, f64)> = row
            .trailing
            .iter()
            .map(|control| {
                let size = control.frame().size;
                (size.width - 2.0 * empty_side(control), size.height)
            })
            .collect();
        let text_w = text_width(width, &trailing);
        let title = NSTextField::labelWithString(&NSString::from_str(&row.title), self.mtm);
        title.setFont(Some(&NSFont::systemFontOfSize(13.0)));
        title.setLineBreakMode(NSLineBreakMode::ByWordWrapping);
        title.setPreferredMaxLayoutWidth(text_w);
        let detail = row.detail.as_deref().map(|text| {
            let color = row.detail_color.clone().unwrap_or_else(NSColor::secondaryLabelColor);
            wrapping(self.mtm, text, text_w, 11.0, &color)
        });
        let sizes =
            RowSizes { trailing, title_h: height_of(&title, text_w), detail_h: detail.as_ref().map(|(_, h)| *h), listed: row.icon.is_some() };
        let at = row_layout(width, top, &sizes);
        let moved = |mut rect: NSRect| {
            rect.origin.x += indent;
            rect
        };
        if let Some(icon) = &row.icon {
            let picture = NSImageView::imageViewWithImage(icon, self.mtm);
            picture.setFrame(NSRect::new(NSPoint::new(0.0, top + (at.height - ICON) / 2.0), NSSize::new(ICON, ICON)));
            // The name beside it says which app: the picture is not a stop for VoiceOver.
            picture.setAccessibilityElement(false);
            if let Some(cell) = picture.cell() {
                cell.setAccessibilityElement(false);
            }
            content.addSubview(&picture);
        }
        title.setFrame(moved(at.title.rect()));
        content.addSubview(&title);
        if let (Some((detail, _)), Some(frame)) = (detail, at.detail) {
            detail.setFrame(moved(frame.rect()));
            content.addSubview(&detail);
        }
        for (control, frame) in row.trailing.iter().zip(&at.trailing) {
            // Placed by what is seen of it, so that a switch ends where the buttons over and
            // under it do.
            let side = empty_side(control);
            control.setFrame(moved(Frame { x: frame.x - side, w: frame.w + 2.0 * side, ..*frame }.rect()));
            content.addSubview(control);
            describe_control(control, &row);
        }
        at.height
    }

    /// The finished view and its height, bottom margin included.
    pub fn finish(self) -> (Retained<FlippedView>, f64) {
        let height = finished_height(self.y, self.trailing_gap);
        self.view.setFrameSize(NSSize::new(self.width, height));
        (self.view, height)
    }
}

/// How wide a small switch is drawn since macOS 26, whose frame has room beside it for the
/// knob to grow into while it is dragged, and which no property of it tells.
const SWITCH_SEEN: f64 = 36.0;

/// The empty room at each side of a control's frame.
fn empty_side(control: &NSView) -> f64 {
    if control.isKindOfClass(NSSwitch::class()) { ((control.frame().size.width - SWITCH_SEEN) / 2.0).max(0.0) } else { 0.0 }
}

/// What VoiceOver reads for a row's control: a switch, a pop-up or a time field has no words
/// of its own, so it takes the row's title (System Settings' rows read so); the row's help,
/// or else its grey line, is every control's help. A push button keeps its own title, and
/// one that was given help of its own keeps that.
fn describe_control(control: &NSView, row: &Row) {
    let push_button = control.isKindOfClass(NSButton::class()) && !control.isKindOfClass(NSPopUpButton::class());
    if !push_button {
        control.setAccessibilityLabel(Some(&NSString::from_str(&row.title)));
    }
    if push_button && control.toolTip().is_some() {
        return;
    }
    if let Some(help) = row.help.as_deref() {
        control.setToolTip(Some(&NSString::from_str(help)));
    }
    if let Some(help) = row.help.as_deref().or(row.detail.as_deref()) {
        control.setAccessibilityHelp(Some(&NSString::from_str(help)));
    }
}

/// Gives a push button that shares its row with another control words of its own: what it
/// is called to VoiceOver, and what it does, under the pointer too.
pub fn describe_button(button: &NSButton, name: &str, help: &str) {
    button.setAccessibilityLabel(Some(&NSString::from_str(name)));
    button.setAccessibilityHelp(Some(&NSString::from_str(help)));
    button.setToolTip(Some(&NSString::from_str(help)));
}

thread_local! {
    static LATER: RefCell<Vec<Box<dyn std::any::Any>>> = const { RefCell::new(Vec::new()) };
}

/// Keeps `thing` (a view, a target) alive until the current event is handled, then drops it
/// on the main thread: a control must outlive the action it is sending.
pub fn release_later(thing: impl std::any::Any) {
    LATER.with(|later| later.borrow_mut().push(Box::new(thing)));
    dispatch2::DispatchQueue::main().exec_async(|| {
        let gone = LATER.with(|later| std::mem::take(&mut *later.borrow_mut()));
        drop(gone);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_column_ends_a_gap_before_the_trailing_controls() {
        assert_eq!(text_width(536.0, &[]), 536.0, "no control: the whole width");
        assert_eq!(text_width(536.0, &[(40.0, 20.0)]), 536.0 - 40.0 - GAP);
        assert_eq!(text_width(200.0, &[(300.0, 20.0)]), TEXT_MIN, "never narrower than the least");
    }

    #[test]
    fn a_row_centres_its_text_and_controls_on_its_middle() {
        let one_line = RowSizes { trailing: vec![(40.0, 20.0)], title_h: 16.0, ..RowSizes::default() };
        let at = row_layout(536.0, 100.0, &one_line);
        assert_eq!(at.height, ROW_MIN, "a one-line row is the least height");
        assert_eq!(at.title, Frame { x: 0.0, y: 112.0, w: 488.0, h: 16.0 });
        assert_eq!(at.trailing, [Frame { x: 496.0, y: 110.0, w: 40.0, h: 20.0 }], "flush with the trailing edge");

        let two = RowSizes { trailing: vec![(100.0, 24.0), (120.0, 24.0)], title_h: 16.0, detail_h: Some(28.0), listed: false };
        let at = row_layout(536.0, 0.0, &two);
        assert_eq!(at.height, 16.0 + 2.0 + 28.0 + 2.0 * PAD_Y, "taller than the least: text plus padding");
        assert_eq!(at.detail, Some(Frame { x: 0.0, y: PAD_Y + 18.0, w: 536.0 - 236.0, h: 28.0 }));
        assert_eq!(at.trailing[0].x + 100.0 + GAP, at.trailing[1].x, "left to right, a gap apart");
        assert_eq!(at.trailing[1].x + 120.0, 536.0);
    }

    #[test]
    fn the_bottom_margin_takes_a_last_groups_gap() {
        assert_eq!(finished_height(300.0, GROUP_GAP), 300.0 - GROUP_GAP + BOTTOM);
        assert_eq!(finished_height(300.0, 0.0), 320.0, "after a footnote");
    }
}
