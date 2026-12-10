//! The app icon: a dictionary's cover with the sound of "th" on it, written as a
//! dictionary writes a sound, between slashes.
//!
//! The θ is a mouth with the tongue between the teeth, which is how the sound is made and
//! the first thing many learners of English work on. Its bar is five level bars: the mouth
//! has a voice in it. The menu bar glyph is the same ring, with three. A yellow ribbon
//! lies over the cover's top corner: the bookmark a person puts on a word.
//!
//! Original artwork drawn in code, like the glyph: no font, no Apple image. It is made
//! twice from the same measures. `icon-document DIR` writes it as an Icon Composer
//! document, flat layers that the newest macOS lights as pieces of glass, each with its
//! edge and its shadow, and makes its dark and tinted icons of. `icon DIR` draws it as the
//! bitmaps of an icon set, which is what older systems are given. `make icon` turns the
//! two into `packaging/Assets.car` and `packaging/AppIcon.icns`, which the bundle carries.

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
/// and where the notch between them is. A little over a fifth of the cover wide and a
/// fifth of it long: broader, in a colour this far from the cover's, it draws the eye
/// from the mark. It stands where the cover's top edge is straight: the shape the system
/// cuts an icon to leaves the straight sooner than a round corner does (by 0.76 of the way
/// across it has dropped half a hundredth of the side), and a ribbon further out looks bent.
pub const RIBBON: (f64, f64, f64, f64) = (540.0, 180.0, 260.0, 218.0);
/// How far from a tip, along each of its two sides, the ribbon's edge starts to turn: cut
/// cloth has no points. The notch turns in half of it.
pub const RIBBON_TURN: f64 = 14.0;

/// The cover's colour, in the light and the dark appearance. The newest macOS is handed
/// the colour alone and shades it itself, a little lighter towards the top, as it shades
/// every icon that leaves the shading to it: a deeper gradient of the cover's own would
/// stand out among them.
const COVER_COLOUR: (u8, u8, u8) = (0x96, 0x24, 0x38);
const COVER_DARK: (u8, u8, u8) = (0x42, 0x12, 0x1C);
/// How much lighter than its colour the cover's top is in the bitmap, which is about what
/// the system makes of the colour.
const COVER_LIFT: u8 = 0x13;
/// The ribbon's colours from its top to its tips.
const RIBBON_COLOURS: [(u8, u8, u8); 2] = [(0xFC, 0xD0, 0x62), (0xEC, 0xB4, 0x38)];
/// How much of the slashes shows: they stand back behind the sound between them.
const SLASH_ALPHA: f64 = 0.5;
/// How much of the mark's white is left at its foot: it thins from its top down and lets
/// the cover through, as a piece of glass lying on the cover does.
const MARK_FOOT: f64 = 0.72;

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

fn colour((red, green, blue): (u8, u8, u8)) -> Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(f64::from(red) / 255.0, f64::from(green) / 255.0, f64::from(blue) / 255.0, 1.0)
}

/// What is drawn next, until the graphics state is restored, lies a little over the cover:
/// a soft shadow under it, `drop` below.
fn lifted(drop: f64, alpha: f64) {
    let shadow = NSShadow::new();
    shadow.setShadowOffset(NSSize::new(0.0, -drop));
    shadow.setShadowBlurRadius(drop * 1.6);
    shadow.setShadowColor(Some(&NSColor::colorWithSRGBRed_green_blue_alpha(0.0, 0.0, 0.0, alpha)));
    shadow.set();
}

/// A place in the drawing: across and down.
type Place = (f64, f64);

/// The ribbon's outline in the drawing's units, from its top left corner round by the
/// right: the place it starts at, then each stretch as where it ends and, for a turn, the
/// corner it bends towards.
fn ribbon_outline(top: f64) -> (Place, Vec<(Option<Place>, Place)>) {
    let (left, width, tips, notch) = RIBBON;
    let (right, middle) = (left + width, left + width / 2.0);
    // Along the slant from a tip to the notch, a step of one unit.
    let slant = ((width / 2.0).powi(2) + (tips - notch).powi(2)).sqrt();
    let (along, up) = (width / 2.0 / slant, (tips - notch) / slant);
    let (turn, half) = (RIBBON_TURN, RIBBON_TURN / 2.0);
    let steps = vec![
        (None, (right, top)),
        (None, (right, tips - turn)),
        (Some((right, tips)), (right - along * turn, tips - up * turn)),
        (None, (middle + along * half, notch + up * half)),
        (Some((middle, notch)), (middle - along * half, notch + up * half)),
        (None, (left + along * turn, tips - up * turn)),
        (Some((left, tips)), (left, tips - turn)),
    ];
    ((left, top), steps)
}

/// The icon as an Icon Composer document: `icon.json` and the layers it names, front to
/// back. Each layer is a flat shape on the system's canvas, which is the cover alone (the
/// system cuts its round corners and adds its shadow), so the measures above are stretched
/// from the cover to the whole canvas.
pub fn document() -> Vec<(&'static str, String)> {
    let (cover_x, cover_y, cover_w, cover_h) = COVER;
    let x = |at: f64| (at - cover_x) * CANVAS / cover_w;
    let y = |at: f64| (at - cover_y) * CANVAS / cover_h;
    let wide = |length: f64| length * CANVAS / cover_w;
    let tall = |length: f64| length * CANVAS / cover_h;
    let hex = |(red, green, blue): (u8, u8, u8)| format!("#{red:02x}{green:02x}{blue:02x}");
    let svg = |body: String| {
        format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{CANVAS}\" height=\"{CANVAS}\" viewBox=\"0 0 {CANVAS} {CANVAS}\">\n{body}</svg>\n")
    };

    let (start, steps) = ribbon_outline(cover_y);
    let mut outline = format!("M{:.2} {:.2}", x(start.0), y(start.1));
    for (corner, end) in steps {
        outline.push_str(&match corner {
            Some(corner) => format!(" Q{:.2} {:.2} {:.2} {:.2}", x(corner.0), y(corner.1), x(end.0), y(end.1)),
            None => format!(" L{:.2} {:.2}", x(end.0), y(end.1)),
        });
    }
    let ribbon = format!(
        "<defs><linearGradient id=\"down\" x1=\"0\" y1=\"0\" x2=\"0\" y2=\"1\"><stop offset=\"0\" stop-color=\"{}\"/>\
         <stop offset=\"1\" stop-color=\"{}\"/></linearGradient></defs>\n\
         <path d=\"{outline} Z\" fill=\"url(#down)\"/>\n",
        hex(RIBBON_COLOURS[0]),
        hex(RIBBON_COLOURS[1]),
    );

    let (cx, cy) = MARK;
    let oval = |(half_w, half_h): (f64, f64)| {
        let (rx, ry) = (wide(half_w), tall(half_h));
        format!("M{:.2} {:.2} a{rx:.2} {ry:.2} 0 1 0 {:.2} 0 a{rx:.2} {ry:.2} 0 1 0 {:.2} 0 Z", x(cx) - rx, y(cy), 2.0 * rx, -2.0 * rx)
    };
    let mut mark = format!(
        "<defs><linearGradient id=\"thin\" gradientUnits=\"userSpaceOnUse\" x1=\"0\" y1=\"{:.2}\" x2=\"0\" y2=\"{:.2}\">\
         <stop offset=\"0\" stop-color=\"#ffffff\"/><stop offset=\"1\" stop-color=\"#ffffff\" stop-opacity=\"{MARK_FOOT}\"/></linearGradient></defs>\n\
         <path fill-rule=\"evenodd\" fill=\"url(#thin)\" d=\"{} {}\"/>\n",
        y(cy - OUTER.1),
        y(cy + OUTER.1),
        oval(OUTER),
        oval(INNER)
    );
    for (index, height) in BAR_HEIGHTS.iter().enumerate() {
        let bar_x = cx + (index as f64 - 2.0) * BAR_PITCH - BAR_WIDTH / 2.0;
        mark.push_str(&format!(
            "<rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" rx=\"{:.2}\" fill=\"url(#thin)\"/>\n",
            x(bar_x),
            y(cy - height / 2.0),
            wide(BAR_WIDTH),
            tall(*height),
            wide(BAR_WIDTH) / 2.0,
        ));
    }

    let mut slashes = String::new();
    for top in [cx - SLASH.0 + SLASH.1, cx + SLASH.0] {
        slashes.push_str(&format!(
            "<line x1=\"{:.2}\" y1=\"{:.2}\" x2=\"{:.2}\" y2=\"{:.2}\" stroke=\"#ffffff\" stroke-width=\"{:.2}\" stroke-linecap=\"round\"/>\n",
            x(top),
            y(SLASH_SPAN.0),
            x(top - SLASH.1),
            y(SLASH_SPAN.1),
            wide(SLASH_WIDTH),
        ));
    }

    let srgb = |(red, green, blue): (u8, u8, u8)| {
        format!("extended-srgb:{:.5},{:.5},{:.5},1.00000", f64::from(red) / 255.0, f64::from(green) / 255.0, f64::from(blue) / 255.0)
    };
    let shaded = |colour: (u8, u8, u8)| format!("{{ \"automatic-gradient\": \"{}\" }}", srgb(colour));
    // A group is one piece of glass: its layers are lit together and throw one shadow.
    let group = |name: &str, opacity: f64, shadow: f64| {
        format!(
            "    {{\n      \"layers\": [{{ \"glass\": true, \"image-name\": \"{name}.svg\", \"name\": \"{name}\", \"opacity\": {opacity} }}],\n      \
             \"shadow\": {{ \"kind\": \"neutral\", \"opacity\": {shadow} }},\n      \
             \"translucency\": {{ \"enabled\": false, \"value\": 0.5 }}\n    }}"
        )
    };
    let json = format!(
        "{{\n  \"fill-specializations\": [\n    {{ \"value\": {} }},\n    {{ \"appearance\": \"dark\", \"value\": {} }}\n  ],\n  \
         \"groups\": [\n{},\n{},\n{}\n  ],\n  \"supported-platforms\": {{ \"squares\": [\"macOS\"] }}\n}}\n",
        shaded(COVER_COLOUR),
        shaded(COVER_DARK),
        group("ribbon", 1.0, 0.5),
        group("mark", 1.0, 0.5),
        group("slashes", SLASH_ALPHA, 0.0),
    );
    vec![
        ("icon.json", json),
        ("Assets/ribbon.svg", svg(ribbon)),
        ("Assets/mark.svg", svg(mark)),
        ("Assets/slashes.svg", svg(slashes)),
    ]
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
    colour(COVER_COLOUR).set();
    cover().fill();
    NSGraphicsContext::restoreGraphicsState_class();
    let (red, green, blue) = COVER_COLOUR;
    let top = (red.saturating_add(COVER_LIFT), green.saturating_add(COVER_LIFT), blue.saturating_add(COVER_LIFT));
    fill_down(&cover(), &colour(top), &colour(COVER_COLOUR));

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
    let (start, steps) = ribbon_outline(cover_y);
    let ribbon = NSBezierPath::bezierPath();
    ribbon.moveToPoint(point(start.0, start.1));
    let mut from = start;
    for (corner, end) in steps {
        match corner {
            // A curve of two control points that is the one bent towards the corner.
            Some(corner) => {
                let towards = |side: (f64, f64)| point(side.0 + (corner.0 - side.0) * 2.0 / 3.0, side.1 + (corner.1 - side.1) * 2.0 / 3.0);
                ribbon.curveToPoint_controlPoint1_controlPoint2(point(end.0, end.1), towards(from), towards(end));
            }
            None => ribbon.lineToPoint(point(end.0, end.1)),
        }
        from = end;
    }
    ribbon.closePath();
    // Inside the cover: its round corner cuts the ribbon's own.
    NSGraphicsContext::saveGraphicsState_class();
    cover().addClip();
    lifted(12.0 * scale, 0.35);
    // The shadow needs a fill of one colour under the one that runs down.
    colour(RIBBON_COLOURS[1]).set();
    ribbon.fill();
    fill_down(&ribbon, &colour(RIBBON_COLOURS[0]), &colour(RIBBON_COLOURS[1]));
    NSGraphicsContext::restoreGraphicsState_class();

    // The θ: one oval cut out of another.
    let (cx, cy) = MARK;
    let theta = NSBezierPath::bezierPath();
    theta.appendBezierPathWithOvalInRect(rect(cx - OUTER.0, cy - OUTER.1, 2.0 * OUTER.0, 2.0 * OUTER.1));
    theta.appendBezierPathWithOvalInRect(rect(cx - INNER.0, cy - INNER.1, 2.0 * INNER.0, 2.0 * INNER.1));
    // Its bar: the five level bars.
    for (index, height) in BAR_HEIGHTS.iter().enumerate() {
        let x = cx + (index as f64 - 2.0) * BAR_PITCH - BAR_WIDTH / 2.0;
        let radius = BAR_WIDTH / 2.0 * scale;
        theta.appendBezierPathWithRoundedRect_xRadius_yRadius(rect(x, cy - height / 2.0, BAR_WIDTH, *height), radius, radius);
    }
    theta.setWindingRule(NSWindingRule::EvenOdd);
    NSGraphicsContext::saveGraphicsState_class();
    lifted(10.0 * scale, 0.3);
    // The shadow needs a fill of one colour, so the foot is the white with the cover's
    // colour in it, which on the cover is what thinner white looks like.
    let foot = |white: u8, cover: u8| (f64::from(white) * MARK_FOOT + f64::from(cover) * (1.0 - MARK_FOOT)).round() as u8;
    let foot = colour((foot(0xFF, COVER_COLOUR.0), foot(0xFF, COVER_COLOUR.1), foot(0xFF, COVER_COLOUR.2)));
    foot.set();
    theta.fill();
    NSGraphicsContext::restoreGraphicsState_class();
    fill_down(&theta, &white(1.0), &foot);

    // The slashes a dictionary puts around a sound.
    white(SLASH_ALPHA).set();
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
        assert!(left + ribbon_width <= x + width - COVER_RADIUS, "the round corner does not cut it");
        assert!((left + ribbon_width - x) / width <= 0.765, "nor does the system's shape, which curves sooner");
        assert!(tips < MARK.1 - OUTER.1 - 40.0, "above the θ, not over it");
        assert!((0.2..0.25).contains(&(ribbon_width / width)) && ((tips - y) / height - 0.2).abs() < 0.02);
        // Its turns leave some of each straight side, and the outline closes on itself.
        assert!(RIBBON_TURN * 3.0 < ribbon_width / 2.0 && RIBBON_TURN * 3.0 < tips - y);
        let (start, steps) = ribbon_outline(y);
        assert_eq!(steps.last().map(|(_, end)| end.0), Some(start.0));
        assert_eq!(steps.iter().filter(|(corner, _)| corner.is_some()).count(), 3, "two tips and the notch");
    }

    #[test]
    fn the_document_names_its_layers_and_is_the_one_that_is_kept() {
        let document = document();
        let json = &document[0].1;
        for (name, contents) in &document[1..] {
            let layer = name.strip_prefix("Assets/").expect("a layer is among the assets");
            assert!(json.contains(&format!("\"image-name\": \"{layer}\"")), "{layer} is named");
            assert!(contents.starts_with("<svg ") && contents.ends_with("</svg>\n"));
        }
        // On the system's canvas the cover is the whole square: the ribbon hangs from its
        // top edge and the mark is in its middle.
        assert!(document[1].1.contains(" 0.00 L") && document[2].1.contains(&format!(" {:.2} a", CANVAS / 2.0)));

        // What `make icon` compiled is this drawing, not an older one.
        let kept = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packaging/AppIcon.icon");
        for (name, contents) in &document {
            assert_eq!(std::fs::read_to_string(kept.join(name)).ok().as_ref(), Some(contents), "{name}: run make icon");
        }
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
