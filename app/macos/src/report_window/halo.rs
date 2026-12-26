//! What an open microphone shows of what it hears: a soft ring round its button, which
//! swells as someone speaks and settles as they stop. It says that the microphone hears,
//! and no more. It is beside a text being read aloud, and a meter that ran to and fro there
//! took the eye off the words: so it has no edge that travels, it follows the voice and not
//! the syllable, and it is part of the button that is open.

use std::cell::{Cell, RefCell};
use std::time::Duration;

use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadOnly, Message, define_class, msg_send};
use objc2_app_kit::{NSAccessibility, NSBezierPath, NSButton, NSColor, NSTextField, NSView, NSWorkspace};
use objc2_foundation::{MainThreadMarker, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString};

use super::parts::activate;

/// How far the ring reaches past the button at its widest.
const REACH: f64 = 9.0;
/// How often it is looked at while it is on a page.
const LOOK: Duration = Duration::from_millis(33);
/// How much of the way to the level heard it goes with each look: at once when someone
/// begins, and slowly back, so that the gaps between words do not show.
const RISE: f64 = 0.16;
const FALL: f64 = 0.035;
/// A level under this is the room, and one over the second a voice at its usual.
const ROOM: f64 = 0.3;
const VOICE: f64 = 0.75;
/// This many looks without a voice, four seconds of them, and the page says so.
const UNHEARD: u32 = 120;

/// What stands beside an open microphone, and in its place while nothing was heard.
pub(super) const LISTENING: &str = "Listening";
const NOTHING: &str = "Nothing heard yet";

/// How wide the ring is for a level that is heard, 0 to 1.
fn width_of(level: f64) -> f64 {
    ((level - ROOM) / (VOICE - ROOM)).clamp(0.0, 1.0)
}

/// The next width, one look on from `shown` toward `heard`.
fn next(shown: f64, heard: f64) -> f64 {
    shown + (heard - shown) * if heard > shown { RISE } else { FALL }
}

define_class!(
    // SAFETY: NSView has no subclassing requirements; the ivar is a plain number.
    #[unsafe(super = NSView)]
    #[thread_kind = MainThreadOnly]
    #[name = "SOVHalo"]
    #[ivars = Cell<f64>]
    struct Halo;

    // SAFETY: NSObjectProtocol has no safety requirements.
    unsafe impl NSObjectProtocol for Halo {}

    impl Halo {
        // SAFETY: signature matches NSView's `drawRect:`.
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let width = self.ivars().get();
            if width < 0.01 {
                return;
            }
            let bounds = self.bounds();
            let less = REACH * (1.0 - width);
            let ring = NSRect::new(
                NSPoint::new(bounds.origin.x + less, bounds.origin.y + less),
                NSSize::new(bounds.size.width - 2.0 * less, bounds.size.height - 2.0 * less),
            );
            NSColor::systemRedColor().colorWithAlphaComponent(0.22).setFill();
            NSBezierPath::bezierPathWithOvalInRect(ring).fill();
        }

        // SAFETY: signature matches NSView's `hitTest:`: a click is the button's.
        #[unsafe(method(hitTest:))]
        fn hit_test(&self, _point: NSPoint) -> *mut NSView {
            std::ptr::null_mut()
        }
    }
);

/// The ring on the page, and what it follows.
struct Followed {
    halo: Retained<Halo>,
    /// The words beside the microphone.
    note: Retained<NSTextField>,
    /// Whether a voice was heard since the microphone opened, and the looks without one.
    heard: bool,
    looks: u32,
}

thread_local! {
    static FOLLOWED: RefCell<Option<Followed>> = const { RefCell::new(None) };
}

/// The open microphone `button` with its ring round it, in the button's own room: the ring
/// reaches over what is beside it, and opening the microphone moves nothing. `note` is the
/// line beside it, which says so when nothing is heard.
pub(super) fn around(mtm: MainThreadMarker, button: &NSButton, note: &NSTextField) -> Retained<NSView> {
    let place = NSView::new(mtm);
    place.setTranslatesAutoresizingMaskIntoConstraints(false);
    let halo = Halo::alloc(mtm).set_ivars(Cell::new(0.0));
    // SAFETY: NSView's init on a freshly allocated instance.
    let halo: Retained<Halo> = unsafe { msg_send![super(halo), init] };
    halo.setAccessibilityElement(false);
    halo.setTranslatesAutoresizingMaskIntoConstraints(false);
    place.addSubview(&halo);
    place.addSubview(button);
    activate(&[
        button.leadingAnchor().constraintEqualToAnchor(&place.leadingAnchor()),
        button.trailingAnchor().constraintEqualToAnchor(&place.trailingAnchor()),
        button.topAnchor().constraintEqualToAnchor(&place.topAnchor()),
        button.bottomAnchor().constraintEqualToAnchor(&place.bottomAnchor()),
        halo.centerXAnchor().constraintEqualToAnchor(&button.centerXAnchor()),
        halo.centerYAnchor().constraintEqualToAnchor(&button.centerYAnchor()),
        halo.widthAnchor().constraintEqualToAnchor_constant(&button.widthAnchor(), 2.0 * REACH),
        halo.heightAnchor().constraintEqualToAnchor_constant(&button.heightAnchor(), 2.0 * REACH),
    ]);
    let first = FOLLOWED.with(|followed| {
        let mut followed = followed.borrow_mut();
        // Laid out again while the microphone is open, the page goes on from where it was.
        let before = followed.take();
        if let Some(before) = &before {
            halo.ivars().set(before.halo.ivars().get());
        }
        let (heard, looks) = before.as_ref().map_or((false, 0), |before| (before.heard, before.looks));
        *followed = Some(Followed { halo, note: note.retain(), heard, looks });
        before.is_none()
    });
    if first {
        dispatch2::DispatchQueue::main().exec_async(look);
    }
    place
}

/// Follows what the microphone hears for as long as the ring is on a page: the page is laid
/// out without it when the microphone closes, and then nothing looks any more.
fn look() {
    let on = FOLLOWED.with(|followed| {
        let mut followed = followed.borrow_mut();
        let Some(on) = followed.as_mut().filter(|on| on.halo.window().is_some()) else {
            *followed = None;
            return false;
        };
        let heard = width_of(crate::practice::heard_now());
        let shown = on.halo.ivars().get();
        // With Reduce Motion it is there while someone speaks, and does not move.
        let still = NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion();
        let to = match (still, heard > 0.0) {
            (true, true) => 0.7,
            (true, false) if on.looks < 15 => shown,
            (true, false) => 0.0,
            (false, _) => next(shown, heard),
        };
        on.looks = if heard > 0.0 { 0 } else { on.looks.saturating_add(1) };
        on.heard |= heard > 0.0;
        if (to - shown).abs() > 0.002 {
            on.halo.ivars().set(to);
            on.halo.setNeedsDisplay(true);
        }
        // Another line there is something to tell the reader, and stays.
        let said = on.note.stringValue().to_string();
        let says = if !on.heard && on.looks >= UNHEARD { NOTHING } else { LISTENING };
        if said != says && (said == LISTENING || said == NOTHING) {
            on.note.setStringValue(&NSString::from_str(says));
        }
        true
    });
    if on {
        let when = dispatch2::DispatchTime::try_from(LOOK).unwrap_or(dispatch2::DispatchTime::NOW);
        if dispatch2::DispatchQueue::main().after(when, look).is_err() {
            FOLLOWED.with(|followed| *followed.borrow_mut() = None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ring_is_for_a_voice_and_not_for_the_room() {
        assert_eq!((width_of(0.0), width_of(ROOM), width_of(VOICE), width_of(1.0)), (0.0, 0.0, 1.0, 1.0));
        assert!(width_of(0.5) > 0.3 && width_of(0.5) < 0.6);
    }

    #[test]
    fn it_comes_with_the_voice_and_does_not_jump_between_its_syllables() {
        let run = |from: f64, heard: &[f64]| heard.iter().fold(from, |shown, heard| next(shown, *heard));
        // A third of a second of speech and it is most of the way out.
        assert!(run(0.0, &[1.0; 10]) > 0.8);
        // A gap between two words, a fifth of a second, is hardly seen; two seconds are.
        assert!(run(1.0, &[0.0; 6]) > 0.8);
        assert!(run(1.0, &[0.0; 60]) < 0.15);
        // Syllables, four a second: it moves less than a sixth of its way.
        let mut shown = run(0.0, &[1.0, 1.0, 1.0, 1.0, 0.2, 0.2, 0.2, 0.2].repeat(6));
        let (mut low, mut high) = (shown, shown);
        for heard in [1.0, 1.0, 1.0, 1.0, 0.2, 0.2, 0.2, 0.2].repeat(4) {
            shown = next(shown, heard);
            (low, high) = (low.min(shown), high.max(shown));
        }
        assert!(high - low < 1.0 / 6.0, "{low} to {high}");
    }
}
