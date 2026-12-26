//! The page's own views. A row that opens something: a click anywhere in it presses its
//! button, and it is lit while the pointer is over it, so that the whole row reads as one
//! thing to click; the button stays what the keyboard and VoiceOver reach. And a plate: a
//! quiet ground under something that belongs to the line above it.

use objc2::rc::Retained;
use objc2::{AnyThread, DefinedClass, MainThreadOnly, Message, define_class, msg_send};
use objc2_app_kit::{NSAccessibility, NSBezierPath, NSBox, NSBoxType, NSButton, NSColor, NSEvent, NSTrackingArea, NSTrackingAreaOptions, NSView};
use objc2_foundation::{MainThreadMarker, NSObjectProtocol, NSPoint, NSRect, NSSize};

use super::parts::activate;

/// How far the light under a row reaches past its ends, so that the row's first letter
/// stays in line with the page's text and still has room inside the light.
const REACH: f64 = 8.0;

pub(super) struct Parts {
    open: Retained<NSButton>,
    light: Retained<NSBox>,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements; the ivars are retained views.
    #[unsafe(super = NSView)]
    #[thread_kind = MainThreadOnly]
    #[name = "SOVOpenRow"]
    #[ivars = Parts]
    pub(super) struct OpenRow;

    // SAFETY: NSObjectProtocol has no safety requirements.
    unsafe impl NSObjectProtocol for OpenRow {}

    impl OpenRow {
        // SAFETY: the signatures match NSResponder's.
        #[unsafe(method(mouseEntered:))]
        fn mouse_entered(&self, _event: &NSEvent) {
            self.ivars().light.setHidden(false);
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            self.ivars().light.setHidden(true);
        }

        /// The row is one thing to click: what lies in it is its picture, all but the
        /// button, which the keyboard presses too.
        #[unsafe(method_id(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> Option<Retained<NSView>> {
            // SAFETY: NSView's own `hitTest:`, with the point it was given.
            let inner: Option<Retained<NSView>> = unsafe { msg_send![super(self), hitTest: point] };
            let open: &NSView = &self.ivars().open;
            match inner {
                Some(inner) if std::ptr::eq(&*inner, open) => Some(inner),
                Some(_) => Some(self.retain().into_super()),
                None => None,
            }
        }

        /// As its button does: a click on the row opens it in a window that was behind.
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        /// Taken here, so that the click is the row's and goes no further up.
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, _event: &NSEvent) {
            self.ivars().light.setHidden(false);
        }

        /// A click that ends in the row opens it, as one that ends on a button presses it.
        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            let at = self.convertPoint_fromView(event.locationInWindow(), None);
            if !self.mouse_inRect(at, self.bounds()) {
                // Let go of outside the row: nothing is opened, and the pointer is not over it.
                self.ivars().light.setHidden(true);
            } else {
                // The page is laid out again by the action: the button outlives its own
                // row for as long as it is sending it.
                let open = self.ivars().open.clone();
                // SAFETY: the sender is nil, as for a click that comes from no control.
                unsafe { open.performClick(None) };
            }
        }
    }
);

impl OpenRow {
    /// A row that holds `line` and presses `open`, a button in it.
    pub(super) fn new(mtm: MainThreadMarker, line: &NSView, open: &NSButton) -> Retained<Self> {
        let light = NSBox::new(mtm);
        light.setBoxType(NSBoxType::Custom);
        light.setBorderWidth(0.0);
        light.setCornerRadius(6.0);
        light.setFillColor(&NSColor::quaternarySystemFillColor());
        light.setHidden(true);
        let this = Self::alloc(mtm).set_ivars(Parts { open: open.retain(), light: light.clone() });
        // SAFETY: NSView's designated initializer on a freshly allocated instance.
        let this: Retained<Self> =
            unsafe { msg_send![super(this), initWithFrame: NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(200.0, 22.0))] };
        this.setAccessibilityElement(false);
        for view in [&**light as &NSView, line] {
            view.setTranslatesAutoresizingMaskIntoConstraints(false);
            this.addSubview(view);
        }
        activate(&[
            line.leadingAnchor().constraintEqualToAnchor(&this.leadingAnchor()),
            line.trailingAnchor().constraintEqualToAnchor(&this.trailingAnchor()),
            line.topAnchor().constraintEqualToAnchor(&this.topAnchor()),
            line.bottomAnchor().constraintEqualToAnchor(&this.bottomAnchor()),
            light.leadingAnchor().constraintEqualToAnchor_constant(&this.leadingAnchor(), -REACH),
            light.trailingAnchor().constraintEqualToAnchor_constant(&this.trailingAnchor(), REACH),
            light.topAnchor().constraintEqualToAnchor(&this.topAnchor()),
            light.bottomAnchor().constraintEqualToAnchor(&this.bottomAnchor()),
        ]);
        // SAFETY: the area is the row's own and names the row as its owner; AppKit sends
        // the row `mouseEntered:` and `mouseExited:`, which it implements.
        let area = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(
                NSTrackingArea::alloc(),
                NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(0.0, 0.0)),
                NSTrackingAreaOptions::MouseEnteredAndExited | NSTrackingAreaOptions::ActiveInKeyWindow | NSTrackingAreaOptions::InVisibleRect,
                Some(&this),
                None,
            )
        };
        this.addTrackingArea(&area);
        this
    }
}

define_class!(
    // SAFETY: NSView has no subclassing requirements, and Plate has no ivars.
    #[unsafe(super = NSView)]
    #[thread_kind = MainThreadOnly]
    #[name = "SOVPlate"]
    pub(super) struct Plate;

    // SAFETY: NSObjectProtocol has no safety requirements.
    unsafe impl NSObjectProtocol for Plate {}

    impl Plate {
        // SAFETY: signature matches NSView's `drawRect:`.
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            NSColor::quaternarySystemFillColor().setFill();
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(self.bounds(), 8.0, 8.0).fill();
        }
    }
);

impl Plate {
    /// A plate that holds `inside`, with room around it.
    pub(super) fn new(mtm: MainThreadMarker, inside: &NSView) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        // SAFETY: NSView's init on a freshly allocated instance.
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        this.setAccessibilityElement(false);
        inside.setTranslatesAutoresizingMaskIntoConstraints(false);
        this.addSubview(inside);
        // As wide as the plate, so that what ends a line of it is at its edge.
        let wide = inside.trailingAnchor().constraintEqualToAnchor_constant(&this.trailingAnchor(), -12.0);
        wide.setPriority(700.0);
        activate(&[
            wide,
            inside.leadingAnchor().constraintEqualToAnchor_constant(&this.leadingAnchor(), 12.0),
            inside.trailingAnchor().constraintLessThanOrEqualToAnchor_constant(&this.trailingAnchor(), -12.0),
            inside.topAnchor().constraintEqualToAnchor_constant(&this.topAnchor(), 10.0),
            inside.bottomAnchor().constraintEqualToAnchor_constant(&this.bottomAnchor(), -10.0),
        ]);
        this
    }
}
