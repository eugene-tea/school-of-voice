//! The menu bar glyph: the app icon's θ, a mouth, with what it is doing inside it.
//!
//! Original artwork drawn in code (no SF Symbol, no Apple image), as a template image, so the
//! menu bar gives it the colour of the items beside it: light or dark by what is behind the
//! bar, and highlighted when its menu is open. It has no colour of its own in any state. A
//! tint on a menu bar item is not drawn in that colour: over a wallpaper that makes the
//! other items white, a red one comes out black. The ring is the same in every form and so
//! is the box, so the items beside it never move when it changes, and the state reads by
//! the shape inside:
//!
//! - waiting: three level bars at the heights of a spoken syllable, a voice;
//! - recording: one solid dot, the record mark;
//! - paused: the two bars of a pause button. The person's own doing;
//! - off (a call in progress, or a meeting on speakers): a slash, as on a sign that forbids.
//!   Nothing is heard, and it is not the person's doing.
//!
//! Its ink is 16 pt tall, the height of the round icons other apps put in the menu bar. The
//! system's own symbols are 12 pt tall and much wider; a ring that is taller than wide reads
//! small at their height. The ring is heavier at its sides than at its top and bottom, as a
//! serif face draws the letter. Every upright or level edge sits on a whole pixel at 2x.

use block2::RcBlock;
use objc2::AnyThread;
use objc2::rc::Retained;
use objc2::runtime::Bool;
use objc2_app_kit::{
    NSBezierPath, NSBitmapImageFileType, NSBitmapImageRep, NSColor, NSDeviceRGBColorSpace, NSGraphicsContext, NSImage,
    NSLineCapStyle, NSWindingRule,
};
use objc2_foundation::{MainThreadMarker, NSDictionary, NSPoint, NSRect, NSSize, NSString};

/// The image's size in points (width, height).
pub const SIZE: (f64, f64) = (15.0, 18.0);
/// The ink's height in points: that of the round icons beside it in the menu bar.
pub const INK_HEIGHT: f64 = 16.0;

const MIDDLE: (f64, f64) = (SIZE.0 / 2.0, SIZE.1 / 2.0);
/// The ring: its outer oval and the oval cut out of it (half widths and half heights).
pub const OUTER: (f64, f64) = (6.5, INK_HEIGHT / 2.0);
pub const INNER: (f64, f64) = (4.5, 6.5);

/// The level bars while waiting: their width, the distance from one to the next, and their
/// heights, a syllable that is louder early than late.
const BAR_WIDTH: f64 = 1.0;
const BAR_PITCH: f64 = 2.5;
const SYLLABLE: [f64; 3] = [4.0, 8.0, 5.0];
/// The record dot's diameter.
const DOT: f64 = 5.0;
/// A pause button's bars: their width, their height, and the gap between them.
const PAUSE: (f64, f64, f64) = (2.0, 7.0, 1.0);
/// The slash: how far its ends are from the middle (to the right and up, to the left and
/// down), and its width. It leans as the slashes on the icon do.
const SLASH: (f64, f64) = (2.25, 4.0);
const SLASH_WIDTH: f64 = 1.5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Glyph {
    Waiting,
    Recording,
    Paused,
    Off,
}

impl Glyph {
    pub const ALL: [Glyph; 4] = [Glyph::Waiting, Glyph::Recording, Glyph::Paused, Glyph::Off];

    /// What VoiceOver says for the item.
    pub fn description(self) -> &'static str {
        match self {
            Glyph::Waiting => "School of Voice, waiting for dictation",
            Glyph::Recording => "School of Voice, recording",
            Glyph::Paused => "School of Voice, paused",
            Glyph::Off => "School of Voice, not recording",
        }
    }
}

/// A filled rounded bar, by its top left corner (points, y down).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bar {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// A bar about the glyph's middle, `offset` to the right of it.
fn bar(offset: f64, width: f64, height: f64) -> Bar {
    Bar { x: MIDDLE.0 + offset - width / 2.0, y: MIDDLE.1 - height / 2.0, width, height }
}

/// The bars inside the ring. A bar as wide as it is tall is a dot.
pub fn shapes(glyph: Glyph) -> Vec<Bar> {
    match glyph {
        Glyph::Waiting => (0..3).map(|i| bar((i as f64 - 1.0) * BAR_PITCH, BAR_WIDTH, SYLLABLE[i])).collect(),
        Glyph::Recording => vec![bar(0.0, DOT, DOT)],
        Glyph::Paused => {
            let (width, height, gap) = PAUSE;
            vec![bar(-(gap + width) / 2.0, width, height), bar((gap + width) / 2.0, width, height)]
        }
        Glyph::Off => Vec::new(),
    }
}

/// The slash inside the ring, from its top to its foot: only when nothing is heard.
pub fn slash(glyph: Glyph) -> Option<((f64, f64), (f64, f64))> {
    (glyph == Glyph::Off).then_some(((MIDDLE.0 + SLASH.0, MIDDLE.1 - SLASH.1), (MIDDLE.0 - SLASH.0, MIDDLE.1 + SLASH.1)))
}

/// The glyph as a resolution-independent template image. Main thread, as all AppKit drawing.
pub fn image(glyph: Glyph) -> Retained<NSImage> {
    let draw = RcBlock::new(move |_rect: NSRect| -> Bool {
        NSColor::blackColor().set();
        let oval = |(half_width, half_height): (f64, f64)| {
            NSRect::new(NSPoint::new(MIDDLE.0 - half_width, MIDDLE.1 - half_height), NSSize::new(2.0 * half_width, 2.0 * half_height))
        };
        let ring = NSBezierPath::bezierPath();
        ring.appendBezierPathWithOvalInRect(oval(OUTER));
        ring.appendBezierPathWithOvalInRect(oval(INNER));
        ring.setWindingRule(NSWindingRule::EvenOdd);
        ring.fill();
        for Bar { x, y, width, height } in shapes(glyph) {
            let rect = NSRect::new(NSPoint::new(x, y), NSSize::new(width, height));
            let radius = width.min(height) / 2.0;
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect, radius, radius).fill();
        }
        if let Some((top, foot)) = slash(glyph) {
            let line = NSBezierPath::bezierPath();
            line.moveToPoint(NSPoint::new(top.0, top.1));
            line.lineToPoint(NSPoint::new(foot.0, foot.1));
            line.setLineWidth(SLASH_WIDTH);
            line.setLineCapStyle(NSLineCapStyle::Round);
            line.stroke();
        }
        Bool::YES
    });
    // Flipped, so the handler draws in the y-down coordinates of `shapes`.
    let image = NSImage::imageWithSize_flipped_drawingHandler(NSSize::new(SIZE.0, SIZE.1), true, &draw);
    image.setTemplate(true);
    image.setAccessibilityDescription(Some(&NSString::from_str(glyph.description())));
    image
}

/// The glyph as PNG bytes, `scale` pixels to the point, black on clear: for looking at it
/// larger than the menu bar shows it (`school-of-voice glyph`).
pub fn png(_mtm: MainThreadMarker, glyph: Glyph, scale: usize) -> Option<Vec<u8>> {
    let (width, height) = (SIZE.0 as usize * scale, SIZE.1 as usize * scale);
    // SAFETY: no planes are passed (AppKit allocates them), and the layout asked for is
    // 8-bit RGBA, which the device RGB colour space has.
    let rep = unsafe {
        NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(),
            std::ptr::null_mut(),
            width as isize,
            height as isize,
            8,
            4,
            true,
            false,
            NSDeviceRGBColorSpace,
            0,
            0,
        )
    }?;
    let context = NSGraphicsContext::graphicsContextWithBitmapImageRep(&rep)?;
    NSGraphicsContext::saveGraphicsState_class();
    NSGraphicsContext::setCurrentContext(Some(&context));
    image(glyph).drawInRect(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width as f64, height as f64)));
    context.flushGraphics();
    NSGraphicsContext::restoreGraphicsState_class();
    // SAFETY: PNG takes no properties; an empty dictionary is valid.
    let data = unsafe { rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) }?;
    Some(data.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How far inside the ring's opening a point is: under 1 is inside.
    fn within(x: f64, y: f64) -> f64 {
        ((x - MIDDLE.0) / INNER.0).powi(2) + ((y - MIDDLE.1) / INNER.1).powi(2)
    }

    #[test]
    fn every_upright_and_level_edge_is_on_a_whole_pixel_at_2x() {
        let mut edges = vec![MIDDLE.0 - OUTER.0, MIDDLE.0 + OUTER.0, MIDDLE.1 - OUTER.1, MIDDLE.1 + OUTER.1];
        edges.extend([MIDDLE.0 - INNER.0, MIDDLE.0 + INNER.0, MIDDLE.1 - INNER.1, MIDDLE.1 + INNER.1]);
        for glyph in Glyph::ALL {
            edges.extend(shapes(glyph).into_iter().flat_map(|Bar { x, y, width, height }| [x, y, x + width, y + height]));
        }
        for edge in edges {
            assert_eq!((edge * 2.0).fract(), 0.0, "{edge}");
        }
    }

    #[test]
    fn the_ring_fills_the_box_to_the_same_margins_and_is_heavier_at_its_sides() {
        assert_eq!((MIDDLE.0 - OUTER.0, MIDDLE.0 + OUTER.0), (1.0, SIZE.0 - 1.0));
        assert_eq!(2.0 * OUTER.1, INK_HEIGHT);
        assert_eq!(MIDDLE.1 - OUTER.1, (SIZE.1 - INK_HEIGHT) / 2.0);
        assert!(OUTER.0 - INNER.0 > OUTER.1 - INNER.1);
    }

    #[test]
    fn what_is_inside_the_ring_is_about_its_middle_and_clear_of_it() {
        for glyph in Glyph::ALL {
            let shapes = shapes(glyph);
            let left = shapes.iter().map(|b| b.x).fold(f64::MAX, f64::min);
            let right = shapes.iter().map(|b| b.x + b.width).fold(f64::MIN, f64::max);
            if !shapes.is_empty() {
                assert_eq!(left + right, SIZE.0, "{glyph:?}: as far from one side as from the other");
            }
            for Bar { x, y, width, height } in shapes {
                assert_eq!(y + height / 2.0, MIDDLE.1, "{glyph:?}");
                // Each corner is inside the opening, with room to the ring.
                for (corner_x, corner_y) in [(x, y), (x + width, y), (x, y + height), (x + width, y + height)] {
                    assert!(within(corner_x, corner_y) < 0.8, "{glyph:?}: {}", within(corner_x, corner_y));
                }
            }
            if let Some((top, foot)) = slash(glyph) {
                assert_eq!(((top.0 + foot.0) / 2.0, (top.1 + foot.1) / 2.0), MIDDLE, "the slash goes through the middle");
                assert!(top.0 > foot.0 && top.1 < foot.1, "it leans as the icon's slashes do");
                assert!(within(top.0, top.1) < 0.8 && within(foot.0, foot.1) < 0.8);
            }
        }
    }

    #[test]
    fn the_forms_differ_in_shape_not_only_in_colour() {
        let inside = |glyph| (shapes(glyph), slash(glyph));
        for (index, glyph) in Glyph::ALL.into_iter().enumerate() {
            for other in &Glyph::ALL[index + 1..] {
                assert_ne!(inside(glyph), inside(*other), "{glyph:?} and {other:?}");
            }
        }
        // A pause's bars are the same height, a voice's are not: told apart at a glance.
        assert!(shapes(Glyph::Paused).windows(2).all(|pair| pair[0].height == pair[1].height));
        assert_eq!(shapes(Glyph::Waiting).len(), 3);
    }
}
