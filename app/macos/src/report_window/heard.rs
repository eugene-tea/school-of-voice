//! What an open microphone shows of what it hears: five marks beside it, as the Mac's own
//! Sound settings show a microphone's level. They are beside a text being read aloud, and a
//! meter that ran to and fro there took the eye off the words. So nothing travels and nothing
//! grows: a mark fades in or out where it stands, about once a second in even speech, and they
//! follow the voice and not its syllables.

use std::cell::{Cell, RefCell};
use std::time::Duration;

use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadOnly, Message, define_class, msg_send};
use objc2_app_kit::{NSAccessibility, NSAccessibilityLevelIndicatorRole, NSBezierPath, NSColor, NSTextField, NSView, NSWorkspace};
use objc2_foundation::{MainThreadMarker, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString};

use super::parts::{SCALE, activate};

const MARKS: usize = 5;
/// A mark is as wide and as tall as one of the Mac's own.
const WIDE: f64 = 7.0;
const TALL: f64 = 15.0;
const APART: f64 = 4.0;

/// How often the level is looked at while the marks are on a page.
const LOOK: Duration = Duration::from_millis(33);
/// How much of the way to the level heard is gone with each look: soon there when someone
/// begins, and slowly back, so that the gaps between words do not show.
const RISE: f64 = 0.12;
const FALL: f64 = 0.03;
/// A level under this is the room, and one over the second a voice raised. Set on a person's
/// readings: an everyday voice has three marks or four, the same a quarter as loud one or two.
const ROOM: f64 = 0.3;
const RAISED: f64 = 0.6;
/// How far past the middle between two marks the level goes before the next one changes: a
/// level that lies between two would have one of them blink.
const PAST: f64 = 0.85;
/// How much of a mark's fading is done with each look: a third of a second for the whole.
const FADE: f64 = 0.1;
/// This many looks without a voice, four seconds of them, and the page says so.
const UNHEARD: u32 = 120;

/// What stands beside an open microphone, and in its place while nothing was heard.
pub(super) const LISTENING: &str = "Listening";
const NOTHING: &str = "Nothing heard yet";

/// How loud what is heard is between the room and a raised voice, 0 to 1.
fn loudness(level: f64) -> f64 {
    ((level - ROOM) / (RAISED - ROOM)).clamp(0.0, 1.0)
}

/// What the marks show: how many are lit, and how far each has come in fading in or out.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Level {
    /// The loudness, followed slowly.
    followed: f64,
    lit: usize,
    ink: [f64; MARKS],
}

impl Level {
    /// One look on, with `loud` heard. With `still` a mark is lit or it is not, and none fades.
    fn next(mut self, loud: f64, still: bool) -> Self {
        self.followed += (loud - self.followed) * if loud > self.followed { RISE } else { FALL };
        let (at, lit) = (self.followed * MARKS as f64, self.lit as f64);
        if at > lit + PAST && self.lit < MARKS {
            self.lit += 1;
        } else if at < lit - PAST && self.lit > 0 {
            self.lit -= 1;
        }
        for (mark, ink) in self.ink.iter_mut().enumerate() {
            let to = if mark < self.lit { 1.0 } else { 0.0 };
            *ink = if still { to } else { *ink + (to - *ink).clamp(-FADE, FADE) };
        }
        self
    }
}

define_class!(
    // SAFETY: NSView has no subclassing requirements; the ivar is plain numbers.
    #[unsafe(super = NSView)]
    #[thread_kind = MainThreadOnly]
    #[name = "SOVHeard"]
    #[ivars = Cell<Level>]
    struct Marks;

    // SAFETY: NSObjectProtocol has no safety requirements.
    unsafe impl NSObjectProtocol for Marks {}

    impl Marks {
        // SAFETY: signature matches NSView's `drawRect:`.
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            // The greys the Mac's own marks have, as the system's colours: these know the dark
            // and an increased contrast.
            let (lit, unlit) = (NSColor::secondaryLabelColor(), NSColor::quaternaryLabelColor());
            let scale = SCALE.get();
            let size = NSSize::new(WIDE * scale, TALL * scale);
            for (mark, ink) in self.ivars().get().ink.into_iter().enumerate() {
                let color = match ink {
                    0.0 => unlit.clone(),
                    1.0 => lit.clone(),
                    ink => unlit.blendedColorWithFraction_ofColor(ink, &lit).unwrap_or_else(|| lit.clone()),
                };
                color.setFill();
                let place = NSRect::new(NSPoint::new(mark as f64 * (WIDE + APART) * scale, 0.0), size);
                NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(place, size.width / 2.0, size.width / 2.0).fill();
            }
        }
    }
);

impl Marks {
    fn show(&self, level: Level) {
        let before = self.ivars().replace(level);
        if before.ink != level.ink {
            self.setNeedsDisplay(true);
        }
        if before.lit != level.lit {
            self.say(level.lit);
        }
    }

    /// The level for VoiceOver, which reads it to whoever goes to it and does not call it out.
    fn say(&self, lit: usize) {
        let value = NSString::from_str(&format!("{lit} of {MARKS}"));
        // SAFETY: a level's value may be a string.
        unsafe { self.setAccessibilityValue(Some(&value)) };
    }
}

/// The marks on the page, and what they follow.
struct Followed {
    marks: Retained<Marks>,
    /// The words beside the microphone.
    note: Retained<NSTextField>,
    /// Whether a voice was heard since the microphone opened, and the looks without one.
    heard: bool,
    looks: u32,
}

thread_local! {
    static FOLLOWED: RefCell<Option<Followed>> = const { RefCell::new(None) };
}

/// The marks of the open microphone, which follow it from here on. `note` is the line before
/// them, which says so when nothing is heard.
pub(super) fn marks(mtm: MainThreadMarker, note: &NSTextField) -> Retained<NSView> {
    let marks = Marks::alloc(mtm).set_ivars(Cell::new(Level::default()));
    // SAFETY: NSView's init on a freshly allocated instance.
    let marks: Retained<Marks> = unsafe { msg_send![super(marks), init] };
    marks.setTranslatesAutoresizingMaskIntoConstraints(false);
    let (scale, count) = (SCALE.get(), MARKS as f64);
    activate(&[
        marks.widthAnchor().constraintEqualToConstant((count * WIDE + (count - 1.0) * APART) * scale),
        marks.heightAnchor().constraintEqualToConstant(TALL * scale),
    ]);
    marks.setAccessibilityElement(true);
    // SAFETY: a constant of AppKit.
    marks.setAccessibilityRole(Some(unsafe { NSAccessibilityLevelIndicatorRole }));
    marks.setAccessibilityLabel(Some(&NSString::from_str("Microphone level")));
    marks.say(0);
    let first = FOLLOWED.with(|followed| {
        let mut followed = followed.borrow_mut();
        // Laid out again while the microphone is open, the page goes on from where it was.
        let before = followed.take();
        if let Some(before) = &before {
            marks.show(before.marks.ivars().get());
        }
        let (heard, looks) = before.as_ref().map_or((false, 0), |before| (before.heard, before.looks));
        *followed = Some(Followed { marks: marks.clone(), note: note.retain(), heard, looks });
        before.is_none()
    });
    if first {
        dispatch2::DispatchQueue::main().exec_async(look);
    }
    Retained::into_super(marks)
}

/// Follows what the microphone hears for as long as the marks are on a page: the page is laid
/// out without them when the microphone closes, and then nothing looks any more.
fn look() {
    let on = FOLLOWED.with(|followed| {
        let mut followed = followed.borrow_mut();
        let Some(on) = followed.as_mut().filter(|on| on.marks.window().is_some()) else {
            *followed = None;
            return false;
        };
        let loud = loudness(crate::practice::heard_now());
        let still = NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion();
        on.marks.show(on.marks.ivars().get().next(loud, still));
        on.looks = if loud > 0.0 { 0 } else { on.looks.saturating_add(1) };
        on.heard |= loud > 0.0;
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

    /// The marks after each look at `heard`, a level each.
    fn looks(from: Level, heard: &[f64], still: bool) -> Vec<Level> {
        let mut level = from;
        heard.iter().map(|heard| { level = level.next(loudness(*heard), still); level }).collect()
    }

    /// Even speech: four syllables a second, each with a gap after it.
    fn speech(loud: f64, seconds: usize) -> Vec<f64> {
        [loud, loud, loud, loud, loud - 0.2, loud - 0.2, loud - 0.2, loud - 0.2].repeat(4 * seconds)
    }

    #[test]
    fn a_room_lights_nothing_a_quiet_voice_a_mark_or_two_and_a_raised_one_all() {
        let lit = |heard: &[f64]| looks(Level::default(), heard, false).last().unwrap().lit;
        assert_eq!((lit(&[0.0; 90]), lit(&[ROOM; 90])), (0, 0));
        assert!((1..=2).contains(&lit(&speech(0.4, 3))), "{}", lit(&speech(0.4, 3)));
        assert!((3..=4).contains(&lit(&speech(0.55, 3))), "{}", lit(&speech(0.55, 3)));
        assert_eq!(lit(&speech(0.9, 3)), 5);
    }

    #[test]
    fn the_marks_follow_the_voice_and_not_its_syllables() {
        let said = looks(Level::default(), &speech(0.55, 6), false);
        // Half a second of speech is seen.
        assert!(said[15].lit >= 1);
        // Once they are there, even speech changes none of them.
        let settled = said[60].lit;
        assert!(said[60..].iter().all(|level| level.lit == settled));
        // The gap before the next word is not seen, and three or four seconds without one are.
        let gone = looks(*said.last().unwrap(), &[0.0; 120], false);
        assert!(gone[5].lit + 1 >= settled && gone[119].lit == 0);
        // Nothing jumps: one mark at a time, and a third of a second for each.
        for pair in said.windows(2).chain(gone.windows(2)) {
            assert!(pair[0].lit.abs_diff(pair[1].lit) <= 1);
            assert!(pair[0].ink.iter().zip(pair[1].ink).all(|(a, b)| (a - b).abs() <= FADE + 1e-9));
        }
    }

    #[test]
    fn a_word_said_alone_is_seen_before_its_microphone_closes() {
        // Half a second of a word, and the silence after it that ends a try.
        let word = looks(Level::default(), &[vec![0.55; 15], vec![0.0; 24]].concat(), false);
        assert!(word[14].lit >= 3, "{}", word[14].lit);
        assert!(word[15..].iter().any(|level| level.ink[2] == 1.0) && word[38].lit > 0);
    }

    #[test]
    fn with_less_motion_a_mark_is_lit_or_it_is_not() {
        for level in looks(Level::default(), &speech(0.55, 3), true) {
            assert!(level.ink.iter().enumerate().all(|(mark, ink)| *ink == if mark < level.lit { 1.0 } else { 0.0 }));
        }
    }
}
