//! What lies over a line with underlined words: each says under the pointer what was off in
//! it. One that is the way to its page takes the pointer too, which is a hand there, and a
//! click opens the page. On the rest of the line the pointer is the label's, and a drag
//! selects its text wherever it begins.
//!
//! A label has one help for all of its text and says nothing of where its words are, so they
//! are found by laying the text out again ([`parts::places_of`]).

use objc2::rc::{Retained, Weak};
use objc2::{DefinedClass, MainThreadOnly, Message, define_class, msg_send};
use objc2_app_kit::{NSCursor, NSEvent, NSEventMask, NSEventType, NSTextField, NSView};
use objc2_foundation::{MainThreadMarker, NSObjectProtocol, NSPoint, NSRange, NSRect, NSString};

use super::parts::{self, activate, ns};
use crate::report_model::{Note, WeakPlace};

pub(super) struct Over {
    /// The line it lies over, which holds it.
    line: Weak<NSTextField>,
    words: Vec<Word>,
}

struct Word {
    /// Where it is in the line's text, in UTF-16 units.
    at: NSRange,
    /// What is said of it, kept as long as the view: AppKit does not keep it.
    note: Retained<NSString>,
    /// The word whose page it opens, if it does.
    opens: Option<String>,
}

/// How far the pointer moves with the button down before it is a drag, in points.
const DRAG: f64 = 3.0;

define_class!(
    // SAFETY: NSView has no subclassing requirements; the ivars are plain Rust data.
    #[unsafe(super = NSView)]
    #[thread_kind = MainThreadOnly]
    #[name = "SOVWeakWords"]
    #[ivars = Over]
    pub(super) struct WeakWords;

    // SAFETY: NSObjectProtocol has no safety requirements.
    unsafe impl NSObjectProtocol for WeakWords {}

    impl WeakWords {
        /// As the label is, whose places it gives.
        // SAFETY: signature matches NSView's `isFlipped`.
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        /// The words that lead somewhere are its own, and the rest of the line is the label's.
        // SAFETY: signature matches NSView's `hitTest:`, whose point is the superview's.
        #[unsafe(method_id(hitTest:))]
        fn hit_test(&self, at: NSPoint) -> Option<Retained<NSView>> {
            // SAFETY: the view is in its line, or in none.
            let at = self.convertPoint_fromView(at, unsafe { self.superview() }.as_deref());
            self.nth_at(at).filter(|nth| self.ivars().words[*nth].opens.is_some()).map(|_| Retained::into_super(self.retain()))
        }

        /// Let go where it was pressed, it is a click, and opens the word's page. Moved, it
        /// is a drag, which selects the line's text from where it began.
        // SAFETY: signature matches NSResponder's `mouseDown:`.
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            let from = event.locationInWindow();
            let word = self.nth_at(self.convertPoint_fromView(from, None)).and_then(|nth| self.ivars().words[nth].opens.clone());
            let (Some(word), Some(line), Some(window)) = (word, self.ivars().line.load(), self.window()) else { return };
            while let Some(next) = window.nextEventMatchingMask(NSEventMask::LeftMouseUp | NSEventMask::LeftMouseDragged) {
                if next.r#type() == NSEventType::LeftMouseUp {
                    // The page this is on goes as the word's comes: once this is over.
                    return super::after_the_click(move |mtm| super::open_from_page(mtm, word));
                }
                let at = next.locationInWindow();
                if (at.x - from.x).hypot(at.y - from.y) > DRAG {
                    // A label does not begin a selection for another view's press: its editor does.
                    // SAFETY: an action, which takes no sender as well as any.
                    unsafe { line.selectText(None) };
                    if let Some(editor) = line.currentEditor() {
                        editor.mouseDown(event);
                    }
                    return;
                }
            }
        }

        /// Asked for whenever the line is moved or sized, which moves its words.
        // SAFETY: signature matches NSView's `resetCursorRects`.
        #[unsafe(method(resetCursorRects))]
        fn reset_cursor_rects(&self) {
            self.removeAllToolTips();
            for (on, word) in self.boxes().into_iter().zip(&self.ivars().words) {
                if word.opens.is_some() {
                    self.addCursorRect_cursor(on, &NSCursor::pointingHandCursor());
                }
                // SAFETY: a string is what it says of itself; it is kept by the view, which
                // outlives its own tooltips.
                unsafe { self.addToolTipRect_owner_userData(on, &word.note, std::ptr::null_mut()) };
            }
        }
    }
);

impl WeakWords {
    /// Lays itself over `line`, whose underlined words are at `places`.
    pub(super) fn over(mtm: MainThreadMarker, line: &NSTextField, places: &[WeakPlace], notes: &[Note]) {
        let words = places.iter().zip(notes);
        let words = words.map(|(place, note)| Word { at: NSRange::new(place.at, place.long), note: ns(&note.off), opens: note.opens.clone() }).collect();
        let this = Self::alloc(mtm).set_ivars(Over { line: Weak::new(line), words });
        // SAFETY: NSView's designated initializer on a freshly allocated instance.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: line.bounds()] };
        this.setTranslatesAutoresizingMaskIntoConstraints(false);
        line.addSubview(&this);
        activate(&[
            this.leadingAnchor().constraintEqualToAnchor(&line.leadingAnchor()),
            this.trailingAnchor().constraintEqualToAnchor(&line.trailingAnchor()),
            this.topAnchor().constraintEqualToAnchor(&line.topAnchor()),
            this.bottomAnchor().constraintEqualToAnchor(&line.bottomAnchor()),
        ]);
    }

    /// The box of each word in the line as it is laid out now, in their order.
    fn boxes(&self) -> Vec<NSRect> {
        let line = self.ivars().line.load();
        line.map(|line| parts::places_of(&line, self.ivars().words.iter().map(|word| word.at))).unwrap_or_default()
    }

    fn nth_at(&self, at: NSPoint) -> Option<usize> {
        let inside = |on: &NSRect| at.x >= on.origin.x && at.x < on.origin.x + on.size.width && at.y >= on.origin.y && at.y < on.origin.y + on.size.height;
        self.boxes().iter().position(inside)
    }

    /// The word that the pointer at `at` is on, as its place in the line's text.
    pub(super) fn word_at(&self, at: NSPoint) -> Option<NSRange> {
        self.nth_at(at).map(|nth| self.ivars().words[nth].at)
    }
}
