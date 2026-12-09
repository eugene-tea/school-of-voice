//! The menu bar glyph: a voice as five level bars.
//!
//! Original artwork drawn in code (no SF Symbol, no Apple image), as a template image, so the
//! menu bar gives it the colour of the items beside it: light or dark by what is behind the
//! bar, and highlighted when its menu is open. It has no colour of its own in any state. A
//! tint on a menu bar item is not drawn in that colour: over a wallpaper that makes the
//! other items white, a red one comes out black. It has three forms in one box, so the items
//! beside it never move when it changes, and the state reads by shape:
//!
//! - waiting: the bars at the heights of a spoken syllable;
//! - recording: the middle three bars become one solid dot, the record mark;
//! - off (paused, or a call in progress): every bar down to a dot. Nothing is heard.
//!
//! Proportions follow the SF Symbols beside it at the menu bar's default size: ink 12 pt
//! tall, 2 pt bars. Every edge sits on a whole pixel at 2x.

use block2::RcBlock;
use objc2::AnyThread;
use objc2::rc::Retained;
use objc2::runtime::Bool;
use objc2_app_kit::{
    NSBezierPath, NSBitmapImageFileType, NSBitmapImageRep, NSColor, NSDeviceRGBColorSpace, NSGraphicsContext, NSImage,
};
use objc2_foundation::{MainThreadMarker, NSDictionary, NSPoint, NSRect, NSSize, NSString};

/// The image's size in points (width, height).
pub const SIZE: (f64, f64) = (18.0, 15.0);
/// The ink's height in points: the median of the SF Symbols beside it in the menu bar.
pub const INK_HEIGHT: f64 = 12.0;

const BAR_WIDTH: f64 = 2.0;
/// The bars' left edges.
const BAR_X: [f64; 5] = [1.0, 4.5, 8.0, 11.5, 15.0];
/// The bars' heights while waiting: a syllable, louder early than late.
const SYLLABLE: [f64; 5] = [5.0, 10.0, INK_HEIGHT, 7.0, 4.0];
const MIDDLE_Y: f64 = SIZE.1 / 2.0;
/// The record dot's diameter: from the second bar's left edge to the fourth's right.
const DOT: f64 = 9.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Glyph {
    Waiting,
    Recording,
    Off,
}

impl Glyph {
    pub const ALL: [Glyph; 3] = [Glyph::Waiting, Glyph::Recording, Glyph::Off];

    /// What VoiceOver says for the item.
    pub fn description(self) -> &'static str {
        match self {
            Glyph::Waiting => "School of Voice, waiting for dictation",
            Glyph::Recording => "School of Voice, recording",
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

fn bar(index: usize, height: f64) -> Bar {
    Bar { x: BAR_X[index], y: MIDDLE_Y - height / 2.0, width: BAR_WIDTH, height }
}

/// The glyph's geometry. A bar as wide as it is tall is a dot.
pub fn shapes(glyph: Glyph) -> Vec<Bar> {
    match glyph {
        Glyph::Waiting => (0..5).map(|i| bar(i, SYLLABLE[i])).collect(),
        Glyph::Off => (0..5).map(|i| bar(i, BAR_WIDTH)).collect(),
        Glyph::Recording => vec![
            bar(0, SYLLABLE[0]),
            Bar { x: BAR_X[1], y: MIDDLE_Y - DOT / 2.0, width: DOT, height: DOT },
            bar(4, SYLLABLE[0]),
        ],
    }
}

/// The glyph as a resolution-independent template image. Main thread, as all AppKit drawing.
pub fn image(glyph: Glyph) -> Retained<NSImage> {
    let draw = RcBlock::new(move |_rect: NSRect| -> Bool {
        NSColor::blackColor().set();
        for Bar { x, y, width, height } in shapes(glyph) {
            let rect = NSRect::new(NSPoint::new(x, y), NSSize::new(width, height));
            let radius = width.min(height) / 2.0;
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect, radius, radius).fill();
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

    #[test]
    fn every_edge_is_on_a_whole_pixel_at_2x() {
        for glyph in Glyph::ALL {
            for Bar { x, y, width, height } in shapes(glyph) {
                for edge in [x, y, x + width, y + height] {
                    assert_eq!((edge * 2.0).fract(), 0.0, "{glyph:?}: {edge}");
                }
            }
        }
    }

    #[test]
    fn the_ink_stays_inside_the_box_with_the_same_margins_in_every_form() {
        for glyph in Glyph::ALL {
            let shapes = shapes(glyph);
            let left = shapes.iter().map(|b| b.x).fold(f64::MAX, f64::min);
            let right = shapes.iter().map(|b| b.x + b.width).fold(f64::MIN, f64::max);
            assert_eq!((left, right), (1.0, SIZE.0 - 1.0), "{glyph:?}");
            for bar in &shapes {
                assert!(bar.y >= (SIZE.1 - INK_HEIGHT) / 2.0 && bar.y + bar.height <= (SIZE.1 + INK_HEIGHT) / 2.0, "{glyph:?}");
                // Centred on the middle line.
                assert_eq!(bar.y + bar.height / 2.0, MIDDLE_Y, "{glyph:?}");
            }
        }
    }

    #[test]
    fn the_three_forms_differ_in_shape_not_only_in_colour() {
        assert_ne!(shapes(Glyph::Waiting), shapes(Glyph::Recording));
        assert_ne!(shapes(Glyph::Waiting), shapes(Glyph::Off));
        assert_ne!(shapes(Glyph::Recording), shapes(Glyph::Off));
    }

    #[test]
    fn the_record_dot_spans_the_middle_three_bars() {
        let dot = shapes(Glyph::Recording)[1];
        assert_eq!((dot.x, dot.x + dot.width), (BAR_X[1], BAR_X[3] + BAR_WIDTH));
        assert_eq!(dot.width, dot.height);
    }
}
