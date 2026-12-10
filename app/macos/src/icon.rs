//! The app icon: a dictionary's cover with the sound of "th" on it, written as a
//! dictionary writes a sound, between slashes.
//!
//! The θ is a mouth with the tongue between the teeth, which is how the sound is made and
//! the first thing many learners of English work on. Its bar is the menu bar glyph's five
//! level bars: the mouth has a voice in it. A yellow ribbon lies over the cover's top
//! corner: the bookmark a person puts on a word.
//!
//! Original artwork drawn in code, like the glyph: no font, no Apple image. `icon DIR`
//! writes the sizes an icon set needs, and `make icon` turns them into
//! `packaging/AppIcon.icns`, which the bundle carries.

use objc2::AnyThread;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSBezierPath, NSBitmapImageFileType, NSBitmapImageRep, NSColor, NSDeviceRGBColorSpace, NSGradient, NSGraphicsContext,
    NSLineCapStyle, NSShadow, NSWindingRule,
};
use objc2_foundation::{MainThreadMarker, NSDictionary, NSPoint, NSRect, NSSize};

/// The drawing's own units: a square of this side, y down.
pub const CANVAS: f64 = 1024.0;
/// The cover: the square macOS gives an icon's body, with its margin for the shadow.
pub const COVER: (f64, f64, f64, f64) = (100.0, 100.0, 824.0, 824.0);
const COVER_RADIUS: f64 = 186.0;
/// The middle of the mark: the cover's own. Under it the mark reads as having slipped.
pub const MARK: (f64, f64) = (512.0, 512.0);
/// How far the slashes stand from the mark's middle at their tops (the right one) and their
/// feet (the left one), and how far each leans. Their tops and feet are at these heights.
pub const SLASH: (f64, f64) = (297.0, 90.0);
pub const SLASH_SPAN: (f64, f64) = (325.0, 699.0);
const SLASH_WIDTH: f64 = 27.0;
/// The θ: its outer oval and the oval cut out of it (half widths and half heights). Thick
/// at the sides and thin at top and bottom, as a serif face draws it.
pub const OUTER: (f64, f64) = (155.0, 202.0);
pub const INNER: (f64, f64) = (95.0, 175.0);
/// The five bars in the θ: their width, the distance from one to the next, their heights.
pub const BAR_WIDTH: f64 = 21.0;
pub const BAR_PITCH: f64 = 34.0;
pub const BAR_HEIGHTS: [f64; 5] = [50.0, 108.0, 140.0, 81.0, 45.0];
/// The ribbon, from the cover's top edge: its left edge, its width, where its two tips end
/// and where the notch between them is. Broad and short, as a ribbon on a book's cover
/// reads at the size of a Dock icon: over a quarter of the cover wide, a fifth of it long.
/// It stands where the cover's top edge is straight, as the Dictionary's does: further out
/// the round corner cuts its own and it looks bent.
pub const RIBBON: (f64, f64, f64, f64) = (553.0, 214.0, 256.0, 206.0);

/// The names and pixel sizes of an icon set's files.
pub const SET: [(&str, usize); 10] = [
    ("icon_16x16.png", 16),
    ("icon_16x16@2x.png", 32),
    ("icon_32x32.png", 32),
    ("icon_32x32@2x.png", 64),
    ("icon_128x128.png", 128),
    ("icon_128x128@2x.png", 256),
    ("icon_256x256.png", 256),
    ("icon_256x256@2x.png", 512),
    ("icon_512x512.png", 512),
    ("icon_512x512@2x.png", 1024),
];

fn rgb(red: u8, green: u8, blue: u8, alpha: f64) -> Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(f64::from(red) / 255.0, f64::from(green) / 255.0, f64::from(blue) / 255.0, alpha)
}

/// From top to bottom of `path`.
fn fill_down(path: &NSBezierPath, top: &NSColor, bottom: &NSColor) {
    let gradient = NSGradient::initWithStartingColor_endingColor(NSGradient::alloc(), top, bottom);
    if let Some(gradient) = gradient {
        // The context's y is up: a quarter turn clockwise runs from the top down.
        gradient.drawInBezierPath_angle(path, -90.0);
    }
}

/// Draws the icon into the current context, `side` pixels square, y up.
fn draw(side: f64) {
    let scale = side / CANVAS;
    // From the drawing's units (y down) to the context's.
    let rect = |x: f64, y: f64, width: f64, height: f64| {
        NSRect::new(NSPoint::new(x * scale, (CANVAS - y - height) * scale), NSSize::new(width * scale, height * scale))
    };
    let point = |x: f64, y: f64| NSPoint::new(x * scale, (CANVAS - y) * scale);
    let white = |alpha: f64| NSColor::colorWithSRGBRed_green_blue_alpha(1.0, 1.0, 1.0, alpha);
    let (cover_x, cover_y, cover_w, cover_h) = COVER;
    let cover = || {
        let radius = COVER_RADIUS * scale;
        NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect(cover_x, cover_y, cover_w, cover_h), radius, radius)
    };

    // The cover, with the shadow an icon carries in its own margin.
    NSGraphicsContext::saveGraphicsState_class();
    let shadow = NSShadow::new();
    shadow.setShadowOffset(NSSize::new(0.0, -12.0 * scale));
    shadow.setShadowBlurRadius(18.0 * scale);
    shadow.setShadowColor(Some(&NSColor::colorWithSRGBRed_green_blue_alpha(0.0, 0.0, 0.0, 0.28)));
    shadow.set();
    rgb(0x6E, 0x12, 0x26, 1.0).set();
    cover().fill();
    NSGraphicsContext::restoreGraphicsState_class();
    fill_down(&cover(), &rgb(0xB5, 0x36, 0x4A, 1.0), &rgb(0x6E, 0x12, 0x26, 1.0));

    // The light on the cover's edge.
    let rim = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
        rect(cover_x + 3.0, cover_y + 3.0, cover_w - 6.0, cover_h - 6.0),
        (COVER_RADIUS - 3.0) * scale,
        (COVER_RADIUS - 3.0) * scale,
    );
    rim.setLineWidth(6.0 * scale);
    white(0.18).set();
    rim.stroke();

    // The ribbon, over the cover from its top edge.
    let (left, width, tips, notch) = RIBBON;
    let ribbon = NSBezierPath::bezierPath();
    ribbon.moveToPoint(point(left, cover_y));
    ribbon.lineToPoint(point(left + width, cover_y));
    ribbon.lineToPoint(point(left + width, tips));
    ribbon.lineToPoint(point(left + width / 2.0, notch));
    ribbon.lineToPoint(point(left, tips));
    ribbon.closePath();
    // Inside the cover: its round corner cuts the ribbon's own.
    NSGraphicsContext::saveGraphicsState_class();
    cover().addClip();
    fill_down(&ribbon, &rgb(0xFF, 0xD7, 0x72, 1.0), &rgb(0xE0, 0xA5, 0x26, 1.0));
    NSGraphicsContext::restoreGraphicsState_class();

    // The θ: one oval cut out of another.
    let (cx, cy) = MARK;
    let theta = NSBezierPath::bezierPath();
    theta.appendBezierPathWithOvalInRect(rect(cx - OUTER.0, cy - OUTER.1, 2.0 * OUTER.0, 2.0 * OUTER.1));
    theta.appendBezierPathWithOvalInRect(rect(cx - INNER.0, cy - INNER.1, 2.0 * INNER.0, 2.0 * INNER.1));
    theta.setWindingRule(NSWindingRule::EvenOdd);
    white(1.0).set();
    theta.fill();

    // Its bar: the five level bars.
    for (index, height) in BAR_HEIGHTS.iter().enumerate() {
        let x = cx + (index as f64 - 2.0) * BAR_PITCH - BAR_WIDTH / 2.0;
        let radius = BAR_WIDTH / 2.0 * scale;
        NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect(x, cy - height / 2.0, BAR_WIDTH, *height), radius, radius).fill();
    }

    // The slashes a dictionary puts around a sound.
    white(0.5).set();
    for x in [cx - SLASH.0 + SLASH.1, cx + SLASH.0] {
        let slash = NSBezierPath::bezierPath();
        slash.moveToPoint(point(x, SLASH_SPAN.0));
        slash.lineToPoint(point(x - SLASH.1, SLASH_SPAN.1));
        slash.setLineWidth(SLASH_WIDTH * scale);
        slash.setLineCapStyle(NSLineCapStyle::Round);
        slash.stroke();
    }
}

/// The icon as PNG bytes, `side` pixels square, clear around the cover.
pub fn png(_mtm: MainThreadMarker, side: usize) -> Option<Vec<u8>> {
    // SAFETY: no planes are passed (AppKit allocates them), and the layout asked for is
    // 8-bit RGBA, which the device RGB colour space has.
    let rep = unsafe {
        NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(),
            std::ptr::null_mut(),
            side as isize,
            side as isize,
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
    draw(side as f64);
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
    fn the_bars_are_inside_the_mouth_and_the_tallest_leaves_room() {
        let half = 2.0 * BAR_PITCH + BAR_WIDTH / 2.0;
        assert!(half < INNER.0, "the outer bars do not touch the θ");
        // Each bar's top corner is inside the inner oval.
        for (index, height) in BAR_HEIGHTS.iter().enumerate() {
            let x = (index as f64 - 2.0).abs() * BAR_PITCH + BAR_WIDTH / 2.0;
            let inside = (x / INNER.0).powi(2) + (height / 2.0 / INNER.1).powi(2);
            assert!(inside < 0.9, "bar {index}: {inside}");
        }
    }

    #[test]
    fn the_mark_is_in_the_middle_of_the_cover_and_the_ribbon_is_clear_of_it() {
        let (x, y, width, height) = COVER;
        assert_eq!(MARK.0, x + width / 2.0);
        assert_eq!(MARK.1, y + height / 2.0);
        assert_eq!(MARK.1 - SLASH_SPAN.0, SLASH_SPAN.1 - MARK.1, "the slashes are as far over the middle as under it");
        let reach = SLASH.0 + SLASH_WIDTH / 2.0;
        assert!(MARK.0 - reach > x && MARK.0 + reach < x + width);

        // The ribbon ends above the top of the slash beside it, and is off the round corner.
        let (left, ribbon_width, tips, notch) = RIBBON;
        assert!(tips < SLASH_SPAN.0 - SLASH_WIDTH / 2.0 - 12.0, "room between the ribbon and the slash");
        assert!(notch > y && notch < tips);
        // What the round corner takes off the ribbon's own, at its outer edge.
        let into = (left + ribbon_width - (x + width - COVER_RADIUS)).max(0.0);
        let cut = COVER_RADIUS - (COVER_RADIUS.powi(2) - into.powi(2)).sqrt();
        assert!(cut < 3.0, "the corner cuts {cut} off the ribbon");
        assert!(tips < MARK.1 - OUTER.1 - 40.0, "above the θ, not over it");
        assert!((0.25..0.31).contains(&(ribbon_width / width)) && ((tips - y) / height - 0.2).abs() < 0.02);
    }

    #[test]
    fn the_set_has_every_size_an_icon_needs_once_at_each_scale() {
        let names: std::collections::HashSet<&str> = SET.iter().map(|(name, _)| *name).collect();
        assert_eq!(names.len(), 10);
        for (name, pixels) in SET {
            let points: usize = name["icon_".len()..].split('x').next().unwrap().parse().unwrap();
            assert_eq!(pixels, if name.contains("@2x") { 2 * points } else { points }, "{name}");
        }
    }
}
