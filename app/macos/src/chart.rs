//! A chart of days: a row of bars, with a mark under each day that is marked. And a row of
//! a list of words: where a word stands on a line and where it came from.
//!
//! What they show is plain data ([`Chart`], [`Move`]), decided in `report_model.rs`; where
//! each mark goes is plain math ([`plot`], [`move_x`]); the views only draw. A chart reads
//! without colour: on a chart of few bars each bar's value is written over it; the scale's
//! two ends and the level to reach are written beside them, and the whole chart is said in
//! words to VoiceOver. Bars may be coloured by their value, from
//! red to green: the colour repeats what the bar's height and the number over it say.
//! System colours only, so light and dark come from AppKit. Nothing moves.

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AnyThread, DefinedClass, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityImageRole, NSAttributedStringNSStringDrawing, NSBezierPath, NSColor, NSCursor,
    NSEvent, NSFont, NSFontAttributeName, NSForegroundColorAttributeName, NSImage, NSImageSymbolConfiguration, NSView,
};
use objc2_foundation::{
    MainThreadMarker, NSAttributedString, NSDictionary, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString,
};

/// The chart's height in points, and that of a chart set large.
pub const HEIGHT: f64 = 150.0;
pub const TALL: f64 = 210.0;
/// Up to this many bars each have their value written over them.
pub const WRITTEN: usize = 12;
/// Room for the scale's numbers at the left, and for the newest value at the right.
const LEFT: f64 = 30.0;
const RIGHT: f64 = 34.0;
const TOP: f64 = 10.0;
/// Room over the plot for the number written over a bar that reaches its top.
const OVER: f64 = 12.0;
/// Room for the days' names under the plot.
const BOTTOM: f64 = 20.0;
/// Room for the row of dots under the plot, where a chart has marked days.
const MARKS: f64 = 14.0;
const DOT: f64 = 3.0;
const BAR: f64 = 14.0;

/// A value as it is written beside the plot: a rating or a share, kept as 0 to 1, out of 100.
fn written(value: f64) -> String {
    format!("{:.0}", value * 100.0)
}

impl Chart {
    /// A value of this chart as it is written beside the plot or over a bar.
    fn says(&self, value: f64) -> String {
        if self.share { format!("{}%", written(value)) } else { written(value) }
    }

    /// The room for the scale's numbers before the plot: a percent sign needs a little more.
    fn left(&self) -> f64 {
        if self.share { LEFT + 10.0 } else { LEFT }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Chart {
    /// A value for each day, the oldest first, drawn as a bar; `None` for a day with nothing
    /// to show.
    pub values: Vec<Option<f64>>,
    /// For each day, whether it has a dot under it: a day something was done on, whatever
    /// its bar says. Empty for a chart without such days.
    pub marks: Vec<bool>,
    /// The scale's two ends.
    pub low: f64,
    pub high: f64,
    /// A level drawn across the plot: the goal, or the rating of a word said well.
    pub mark: Option<f64>,
    /// Names under some of the slots, by their place among the values ("Mon" under the
    /// first of a week). A chart of few bars has each value written over its bar.
    pub ticks: Vec<(usize, String)>,
    /// What is written over each bar in place of its value, where the value alone would
    /// mislead ("0 of 7" over a bar of nothing), and over the bars of a long chart as far
    /// as there is room. Empty: the values are written, over few bars only.
    pub written: Vec<Option<String>>,
    /// Colours each bar by its value: red at the first of these and below, green at the
    /// second and above, through orange and yellow between. Without it, the accent colour.
    pub graded: Option<(f64, f64)>,
    /// The values are shares, how often of all the times, and are written with a percent
    /// sign: a rating is a number on a scale nobody reaches the top of, and a share of 100%
    /// is seven times of seven. The two are not to be taken for one another.
    pub share: bool,
    /// Set large: the page's main chart.
    pub tall: bool,
    /// The chart in words, for VoiceOver.
    pub spoken: String,
}

impl Chart {
    pub fn height(&self) -> f64 {
        if self.tall { TALL } else { HEIGHT }
    }

    /// Where `value` stands between the red end and the green end of a graded chart, 0 to 1.
    pub fn grade(&self, value: f64) -> Option<f64> {
        let (red, green) = self.graded?;
        Some(((value - red) / (green - red).max(f64::EPSILON)).clamp(0.0, 1.0))
    }
}

/// Where the chart's marks go in a view of `width` by `height` points, y down.
#[derive(Debug, Clone, PartialEq)]
pub struct Plot {
    /// The plot's box: x, y, width, height.
    pub area: (f64, f64, f64, f64),
    /// The middle of each day's slot, and the height of its value where it has one.
    pub points: Vec<(f64, Option<f64>)>,
    pub mark_y: Option<f64>,
    /// A bar's width.
    pub bar: f64,
}

pub fn plot(chart: &Chart, width: f64, height: f64) -> Plot {
    let top = TOP + OVER;
    // The dots of marked days have a row of their own between the plot and the days' names.
    let bottom = if chart.marks.is_empty() { BOTTOM } else { BOTTOM + MARKS };
    let left = chart.left();
    let area = (left, top, (width - left - RIGHT).max(1.0), (height - top - bottom).max(1.0));
    let span = (chart.high - chart.low).max(f64::EPSILON);
    let y_of = |value: f64| area.1 + area.3 * (1.0 - ((value - chart.low) / span).clamp(0.0, 1.0));
    let slot = area.2 / chart.values.len().max(1) as f64;
    let points = chart
        .values
        .iter()
        .enumerate()
        .map(|(index, value)| (area.0 + slot * (index as f64 + 0.5), value.map(y_of)))
        .collect();
    // The page's main chart has room for broader bars.
    let widest = if chart.tall { 2.0 * BAR } else { BAR };
    Plot { area, points, mark_y: chart.mark.map(y_of), bar: (slot * 0.6).clamp(2.0, widest) }
}

/// The slot of the plot that the point `x`, `y` of the view is in or over, of `slots`: the
/// whole of a bar's column counts, from the top of the view to the foot of the plot, so a
/// short bar is as easy to reach as a tall one.
pub fn slot_at(plot: &Plot, slots: usize, x: f64, y: f64) -> Option<usize> {
    let (left, top, width, height) = plot.area;
    if slots == 0 || x < left || x >= left + width || y < 0.0 || y > top + height {
        return None;
    }
    Some((((x - left) / width * slots as f64) as usize).min(slots - 1))
}

/// What a chart view holds: the chart, and what a click on a bar does.
pub struct Held {
    chart: Chart,
    /// For each slot, whether a click on it does anything.
    opens: Vec<bool>,
    on_click: Option<Box<dyn Fn(usize)>>,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements; the ivars are plain Rust data.
    #[unsafe(super = NSView)]
    #[thread_kind = MainThreadOnly]
    #[name = "SOVChartView"]
    #[ivars = RefCell<Held>]
    pub struct ChartView;

    // SAFETY: NSObjectProtocol has no safety requirements.
    unsafe impl NSObjectProtocol for ChartView {}

    impl ChartView {
        // SAFETY: signature matches NSView's `isFlipped`.
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        // SAFETY: signature matches NSView's `drawRect:`.
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let size = self.bounds().size;
            draw(&self.ivars().borrow().chart, size.width, size.height);
        }

        /// Taken, so that the click's end comes here too.
        // SAFETY: signature matches NSResponder's `mouseDown:`.
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            if self.slot_under(event).is_none() {
                // SAFETY: the superclass's own handling of an event it was sent.
                unsafe { msg_send![super(self), mouseDown: event] }
            }
        }

        /// A click on a bar that opens something, let go over the same chart.
        // SAFETY: signature matches NSResponder's `mouseUp:`.
        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            let Some(slot) = self.slot_under(event) else { return };
            if let Some(on_click) = &self.ivars().borrow().on_click {
                on_click(slot);
            }
        }

        /// The pointer says which bars can be clicked.
        // SAFETY: signature matches NSView's `resetCursorRects`.
        #[unsafe(method(resetCursorRects))]
        fn reset_cursor_rects(&self) {
            let size = self.bounds().size;
            let held = self.ivars().borrow();
            let plot = plot(&held.chart, size.width, size.height);
            let (left, top, width, height) = plot.area;
            let slot = width / held.opens.len().max(1) as f64;
            for (index, opens) in held.opens.iter().enumerate() {
                if *opens {
                    let column = NSRect::new(NSPoint::new(left + slot * index as f64, 0.0), NSSize::new(slot, top + height));
                    self.addCursorRect_cursor(column, &NSCursor::pointingHandCursor());
                }
            }
        }
    }
);

impl ChartView {
    pub fn new(mtm: MainThreadMarker, chart: Chart) -> Retained<Self> {
        Self::held(mtm, Held { chart, opens: Vec::new(), on_click: None })
    }

    /// A chart whose bars can be clicked: `opens` says which, and `on_click` gets the place
    /// of the one clicked among the values.
    pub fn clickable(mtm: MainThreadMarker, chart: Chart, opens: Vec<bool>, on_click: impl Fn(usize) + 'static) -> Retained<Self> {
        Self::held(mtm, Held { chart, opens, on_click: Some(Box::new(on_click)) })
    }

    /// The slot under the pointer of `event`, when a click on it does something.
    fn slot_under(&self, event: &NSEvent) -> Option<usize> {
        let at = self.convertPoint_fromView(event.locationInWindow(), None);
        let size = self.bounds().size;
        let held = self.ivars().borrow();
        let slot = slot_at(&plot(&held.chart, size.width, size.height), held.opens.len(), at.x, at.y)?;
        held.opens.get(slot).copied().unwrap_or(false).then_some(slot)
    }

    fn held(mtm: MainThreadMarker, held: Held) -> Retained<Self> {
        let spoken = NSString::from_str(&held.chart.spoken);
        let this = Self::alloc(mtm).set_ivars(RefCell::new(held));
        // SAFETY: NSView's designated initializer on a freshly allocated instance.
        let this: Retained<Self> =
            unsafe { msg_send![super(this), initWithFrame: NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(320.0, TALL))] };
        // To VoiceOver it is one picture with a description: the marks are not controls.
        this.setAccessibilityElement(true);
        // SAFETY: a constant of AppKit.
        this.setAccessibilityRole(Some(unsafe { NSAccessibilityImageRole }));
        this.setAccessibilityLabel(Some(&spoken));
        this
    }
}

/// A word's place on a line from 0 to 1, and where it came from: one row of a list of words.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Move {
    pub now: f64,
    /// Where it stood before, when that is known.
    pub before: Option<f64>,
    /// In place of a word: the line's numbers, to head a list with.
    pub scale: bool,
}

/// A row's height in points.
pub const MOVE_HEIGHT: f64 = 22.0;
/// Room at the line's two ends: half of what "100%" takes, written under its end.
const MOVE_PAD: f64 = 14.0;

/// Where `value` is along a row `width` points wide.
pub fn move_x(value: f64, width: f64) -> f64 {
    MOVE_PAD + (width - 2.0 * MOVE_PAD).max(1.0) * value.clamp(0.0, 1.0)
}

define_class!(
    // SAFETY: NSView has no subclassing requirements; the ivar is plain Rust data.
    #[unsafe(super = NSView)]
    #[thread_kind = MainThreadOnly]
    #[name = "SOVMoveView"]
    #[ivars = Move]
    pub struct MoveView;

    // SAFETY: NSObjectProtocol has no safety requirements.
    unsafe impl NSObjectProtocol for MoveView {}

    impl MoveView {
        // SAFETY: signature matches NSView's `isFlipped`.
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        // SAFETY: signature matches NSView's `drawRect:`.
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let size = self.bounds().size;
            draw_move(self.ivars(), size.width, size.height);
        }
    }
);

impl MoveView {
    /// The row is told to VoiceOver by the word beside it: this is its picture.
    pub fn new(mtm: MainThreadMarker, of: Move) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(of);
        // SAFETY: NSView's designated initializer on a freshly allocated instance.
        let this: Retained<Self> =
            unsafe { msg_send![super(this), initWithFrame: NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(200.0, MOVE_HEIGHT))] };
        this.setAccessibilityElement(false);
        this
    }
}

/// Draws a row: the line with its ends and its middle marked, and on it the word. Where
/// it came from is a dot, where it is an arrowhead, so that the way it went reads without
/// colour; green and red repeat it. A word with nothing before it is a ring where it is.
fn draw_move(of: &Move, width: f64, height: f64) {
    let middle = (height / 2.0).round() + 0.5;
    let grey = NSColor::secondaryLabelColor();
    if of.scale {
        for (value, text) in [(0.0, "0%"), (0.5, "50%"), (1.0, "100%")] {
            let text = label(text, &grey);
            let size = text.size();
            text.drawAtPoint(NSPoint::new(move_x(value, width) - size.width / 2.0, height - size.height));
        }
        return;
    }
    NSColor::separatorColor().set();
    let line = NSBezierPath::bezierPath();
    line.moveToPoint(NSPoint::new(move_x(0.0, width), middle));
    line.lineToPoint(NSPoint::new(move_x(1.0, width), middle));
    for value in [0.0, 0.5, 1.0] {
        let at = move_x(value, width).round() + 0.5;
        line.moveToPoint(NSPoint::new(at, middle - 4.0));
        line.lineToPoint(NSPoint::new(at, middle + 4.0));
    }
    line.setLineWidth(1.0);
    line.stroke();

    let now = move_x(of.now, width);
    let Some(before) = of.before.map(|before| move_x(before, width)) else {
        grey.set();
        let ring = NSBezierPath::bezierPathWithOvalInRect(NSRect::new(NSPoint::new(now - 3.5, middle - 3.5), NSSize::new(7.0, 7.0)));
        ring.setLineWidth(1.5);
        ring.stroke();
        return;
    };
    let far = now - before;
    if far.abs() < 1.0 {
        grey.set();
    } else if far > 0.0 {
        NSColor::systemGreenColor().set();
    } else {
        NSColor::systemRedColor().set();
    }
    let dot = NSRect::new(NSPoint::new(before - DOT, middle - DOT), NSSize::new(2.0 * DOT, 2.0 * DOT));
    NSBezierPath::bezierPathWithOvalInRect(dot).fill();
    if far.abs() < 1.0 {
        return;
    }
    // The head is as long as the move where the move is shorter than a head.
    let head = far.abs().min(7.0) * far.signum();
    let shaft = NSBezierPath::bezierPath();
    shaft.moveToPoint(NSPoint::new(before, middle));
    shaft.lineToPoint(NSPoint::new(now - head, middle));
    shaft.setLineWidth(2.0);
    shaft.stroke();
    let tip = NSBezierPath::bezierPath();
    tip.moveToPoint(NSPoint::new(now, middle));
    tip.lineToPoint(NSPoint::new(now - head, middle - 4.5));
    tip.lineToPoint(NSPoint::new(now - head, middle + 4.5));
    tip.closePath();
    tip.fill();
}

/// The colour of a bar that stands at `grade` between poor (0) and fluent (1): the system's
/// red, orange, yellow and green, blended between neighbours, as the appearance has them.
pub fn graded(grade: f64) -> Retained<NSColor> {
    let stops = [NSColor::systemRedColor(), NSColor::systemOrangeColor(), NSColor::systemYellowColor(), NSColor::systemGreenColor()];
    let along = grade.clamp(0.0, 1.0) * (stops.len() - 1) as f64;
    let below = (along.floor() as usize).min(stops.len() - 2);
    let srgb = objc2_app_kit::NSColorSpace::sRGBColorSpace();
    // A system colour is blended as what it is in this appearance.
    let (from, to) = (stops[below].colorUsingColorSpace(&srgb), stops[below + 1].colorUsingColorSpace(&srgb));
    match (from, to) {
        (Some(from), Some(to)) => from.blendedColorWithFraction_ofColor(along - below as f64, &to).unwrap_or(from),
        _ => stops[below].clone(),
    }
}

fn label(text: &str, color: &NSColor) -> Retained<NSAttributedString> {
    let font = NSFont::monospacedDigitSystemFontOfSize_weight(10.0, 0.0);
    // SAFETY: the attribute names are AppKit's and each value is of the class its name takes.
    let attributes: Retained<NSDictionary<NSString, AnyObject>> = unsafe {
        NSDictionary::from_slices(
            &[NSFontAttributeName, NSForegroundColorAttributeName],
            &[&*font as &AnyObject, color as &AnyObject],
        )
    };
    // SAFETY: the dictionary holds attributed-string attributes.
    unsafe { NSAttributedString::initWithString_attributes(NSAttributedString::alloc(), &NSString::from_str(text), Some(&attributes)) }
}

/// Draws `chart` into the current context, in a flipped box of `width` by `height`.
fn draw(chart: &Chart, width: f64, height: f64) {
    let plot = plot(chart, width, height);
    let (x, y, w, h) = plot.area;
    let grey = NSColor::secondaryLabelColor();

    // The scale: a hairline at each end, and its number.
    NSColor::separatorColor().set();
    for at in [y, y + h] {
        let line = NSBezierPath::bezierPath();
        line.moveToPoint(NSPoint::new(x, at.round() + 0.5));
        line.lineToPoint(NSPoint::new(x + w, at.round() + 0.5));
        line.setLineWidth(1.0);
        line.stroke();
    }
    let right_of_scale = |text: &str, at: f64| {
        let text = label(text, &grey);
        let size = text.size();
        text.drawAtPoint(NSPoint::new(x - 6.0 - size.width, at - size.height / 2.0));
    };
    right_of_scale(&chart.says(chart.high), y);
    right_of_scale(&chart.says(chart.low), y + h);

    // With few bars each bar's value is written over it. What a chart has to write in a
    // value's place is written over many bars too, where there is room: from the newest
    // back, and one that would run into the one after it is left out, as with the days'
    // names. Where they stand is worked out before the level's line is drawn, which leaves
    // room for a value it would run through.
    let mut over: Vec<(NSRect, Retained<NSAttributedString>)> = Vec::new();
    let many = chart.values.len() > WRITTEN;
    if !many || !chart.written.is_empty() {
        let mut free_to = f64::INFINITY;
        for (slot, ((middle, top), value)) in plot.points.iter().zip(&chart.values).enumerate().rev() {
            let (Some(top), Some(value)) = (*top, *value) else { continue };
            let said = chart.written.get(slot).cloned().flatten().unwrap_or_else(|| chart.says(value));
            let text = label(&said, &NSColor::labelColor());
            let size = text.size();
            let at = NSPoint::new(middle - size.width / 2.0, (top - size.height - 2.0).max(0.0));
            if many && at.x + size.width + 4.0 > free_to {
                continue;
            }
            free_to = at.x;
            over.push((NSRect::new(at, size), text));
        }
    }

    // The level to reach: a dashed line, and its number where the scale's are.
    if let (Some(mark_y), Some(mark)) = (plot.mark_y, chart.mark) {
        let crossed: Vec<(f64, f64)> = over
            .iter()
            .filter(|(rect, _)| mark_y >= rect.origin.y - 1.0 && mark_y <= rect.origin.y + rect.size.height + 1.0)
            .map(|(rect, _)| (rect.origin.x - 3.0, rect.origin.x + rect.size.width + 3.0))
            .collect();
        NSColor::secondaryLabelColor().set();
        for (from, to) in stretches(x, x + w, &crossed) {
            let line = NSBezierPath::bezierPath();
            line.moveToPoint(NSPoint::new(from, mark_y.round() + 0.5));
            line.lineToPoint(NSPoint::new(to, mark_y.round() + 0.5));
            line.setLineWidth(1.0);
            let dash = [3.0, 3.0];
            // SAFETY: the pattern lives through the call and its length is given.
            unsafe { line.setLineDash_count_phase(dash.as_ptr(), dash.len() as isize, 0.0) };
            line.stroke();
        }
        // Not on top of an end of the scale.
        if (mark_y - y).abs() > 11.0 && (mark_y - (y + h)).abs() > 11.0 {
            right_of_scale(&chart.says(mark), mark_y);
        }
    }

    // The bars, each in the colour of its value on a graded chart. The accent a person
    // chose may be a pale one (yellow on white): with Increase Contrast the values are drawn
    // in the colour of text.
    if objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldIncreaseContrast() {
        NSColor::labelColor().set();
    } else {
        NSColor::controlAccentColor().set();
    }
    for ((middle, top), value) in plot.points.iter().zip(&chart.values) {
        let (Some(top), Some(value)) = (*top, *value) else { continue };
        if let Some(grade) = chart.grade(value) {
            graded(grade).set();
        }
        // A day with something in it always shows, however small beside the others.
        let tall = (y + h - top).max(2.0);
        let rect = NSRect::new(NSPoint::new(middle - plot.bar / 2.0, y + h - tall), NSSize::new(plot.bar, tall));
        let radius = (plot.bar / 2.0).min(3.0).min(tall / 2.0);
        NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect, radius, radius).fill();
    }

    // The marked days: a mark under each, in the colour of the days' names.
    let names_at = if chart.marks.is_empty() { y + h + 5.0 } else { y + h + 5.0 + MARKS };
    // The mark is the microphone a try is made with, as after a practised word in a list.
    let mark = NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str(crate::report_window::PRACTISED), None)
        .and_then(|image| {
            let grey = NSImageSymbolConfiguration::configurationWithPaletteColors(&objc2_foundation::NSArray::from_retained_slice(std::slice::from_ref(&grey)));
            // SAFETY: a constant of AppKit.
            let small = NSImageSymbolConfiguration::configurationWithPointSize_weight(9.0, unsafe { objc2_app_kit::NSFontWeightRegular });
            image.imageWithSymbolConfiguration(&small.configurationByApplyingConfiguration(&grey))
        });
    grey.set();
    for ((middle, _), marked) in plot.points.iter().zip(&chart.marks) {
        if !*marked {
            continue;
        }
        match &mark {
            Some(mark) => {
                let size = mark.size();
                mark.drawInRect(NSRect::new(NSPoint::new(middle - size.width / 2.0, y + h + 3.0), size));
            }
            None => {
                let dot = NSRect::new(NSPoint::new(middle - 2.5, y + h + 4.0), NSSize::new(5.0, 5.0));
                NSBezierPath::bezierPathWithOvalInRect(dot).fill();
            }
        }
    }

    // The names of the slots, each under the middle of its slot, and the values over the
    // bars.
    // From the newest back, and a name that would run into the one after it is left out:
    // in a narrow window fewer days are named, and the newest always is.
    let mut free_to = f64::INFINITY;
    for (slot, name) in chart.ticks.iter().rev() {
        let Some((middle, _)) = plot.points.get(*slot) else { continue };
        let name = label(name, &grey);
        let wide = name.size().width;
        if middle + wide / 2.0 + 8.0 > free_to {
            continue;
        }
        name.drawAtPoint(NSPoint::new(middle - wide / 2.0, names_at));
        free_to = middle - wide / 2.0;
    }
    for (rect, text) in &over {
        text.drawAtPoint(rect.origin);
    }
}

/// What is left of a line from `from` to `to` once the stretches in `out` are taken out
/// of it, from left to right.
fn stretches(from: f64, to: f64, out: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> = out.to_vec();
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut left = Vec::new();
    let mut at = from;
    for (start, end) in out {
        if start > at {
            left.push((at, start.min(to)));
        }
        at = at.max(end);
        if at >= to {
            return left;
        }
    }
    left.push((at, to));
    left
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_leaves_room_for_what_it_would_run_through() {
        assert_eq!(stretches(0.0, 100.0, &[]), vec![(0.0, 100.0)]);
        assert_eq!(stretches(0.0, 100.0, &[(60.0, 70.0), (20.0, 30.0)]), vec![(0.0, 20.0), (30.0, 60.0), (70.0, 100.0)]);
        // Two that meet are one gap, and one at an end leaves nothing past it.
        assert_eq!(stretches(0.0, 100.0, &[(20.0, 30.0), (25.0, 40.0), (95.0, 120.0)]), vec![(0.0, 20.0), (40.0, 95.0)]);
    }

    #[test]
    fn a_click_anywhere_in_a_bars_column_is_a_click_on_the_bar() {
        let chart = Chart { values: vec![Some(0.5); 7], low: 0.0, high: 1.0, ..Chart::default() };
        let plot = plot(&chart, 700.0, 200.0);
        let (left, top, width, height) = plot.area;
        let slot = width / 7.0;
        assert_eq!(slot_at(&plot, 7, left + 1.0, top + height - 1.0), Some(0));
        assert_eq!(slot_at(&plot, 7, left + slot * 2.5, 1.0), Some(2), "over a short bar too");
        assert_eq!(slot_at(&plot, 7, left + width - 1.0, top + 5.0), Some(6));
        // Beside the plot, and under it among the names of the days, is no bar.
        assert_eq!(slot_at(&plot, 7, left - 1.0, top + 5.0), None);
        assert_eq!(slot_at(&plot, 7, left + width, top + 5.0), None);
        assert_eq!(slot_at(&plot, 7, left + 10.0, top + height + 1.0), None);
        assert_eq!(slot_at(&plot, 0, left + 10.0, top + 5.0), None);
    }

    fn ratings() -> Chart {
        Chart {
            values: vec![Some(0.70), None, Some(0.80), Some(0.90)],
            low: 0.6,
            high: 1.0,
            mark: Some(0.85),
            ..Chart::default()
        }
    }

    #[test]
    fn every_day_has_a_slot_and_a_higher_value_is_higher_up() {
        let plot = plot(&ratings(), 364.0, HEIGHT + OVER);
        assert_eq!(plot.area, (LEFT, TOP + OVER, 300.0, 120.0));
        let middles: Vec<f64> = plot.points.iter().map(|(middle, _)| *middle).collect();
        assert_eq!(middles, [LEFT + 37.5, LEFT + 112.5, LEFT + 187.5, LEFT + 262.5]);
        let tops: Vec<Option<f64>> = plot.points.iter().map(|(_, top)| top.map(f64::round)).collect();
        assert_eq!(tops, [Some(112.0), None, Some(82.0), Some(52.0)], "a day with nothing has no point");
        assert_eq!(plot.mark_y.map(f64::round), Some(67.0));
    }

    #[test]
    fn marked_days_have_a_row_of_their_own_under_the_plot() {
        let chart = Chart { marks: vec![false, true, false, true], ..ratings() };
        let marked = plot(&chart, 364.0, HEIGHT + OVER + MARKS);
        assert_eq!(marked.area, plot(&ratings(), 364.0, HEIGHT + OVER).area, "the bars keep their room");
    }

    #[test]
    fn a_value_off_the_scale_stays_in_the_plot() {
        let chart = Chart { values: vec![Some(0.2), Some(1.4)], ..ratings() };
        let plot = plot(&chart, 364.0, HEIGHT + OVER);
        assert_eq!((plot.points[0].1, plot.points[1].1), (Some(TOP + OVER + 120.0), Some(TOP + OVER)));
    }

    #[test]
    fn bars_are_narrow_enough_to_stand_apart() {
        let month = Chart { values: vec![Some(1.0); 30], high: 10.0, ..Chart::default() };
        let plot = plot(&month, 664.0, HEIGHT);
        assert_eq!(plot.bar, 12.0, "six tenths of a day's slot");
        let few = Chart { values: vec![Some(1.0); 3], ..month };
        assert_eq!(super::plot(&few, 664.0, HEIGHT).bar, BAR, "and never fat");
    }

    #[test]
    fn a_graded_bar_stands_between_the_red_end_and_the_green_end() {
        let chart = Chart { graded: Some((0.6, 0.9)), ..Chart::default() };
        let grade = |value: f64| (chart.grade(value).unwrap() * 100.0).round() / 100.0;
        assert_eq!((grade(0.4), grade(0.6), grade(0.75), grade(0.9), grade(0.97)), (0.0, 0.0, 0.5, 1.0, 1.0));
        assert_eq!(Chart::default().grade(0.8), None, "a plain chart has one colour");
        assert_eq!((Chart::default().height(), Chart { tall: true, ..Chart::default() }.height()), (HEIGHT, TALL));
    }

    #[test]
    fn a_word_is_placed_along_its_row_and_never_off_it() {
        assert_eq!((move_x(0.0, 224.0), move_x(0.5, 224.0), move_x(1.0, 224.0)), (14.0, 112.0, 210.0));
        assert_eq!((move_x(-0.2, 224.0), move_x(1.4, 224.0)), (14.0, 210.0));
    }

    #[test]
    fn a_rating_is_written_out_of_a_hundred() {
        assert_eq!((written(0.846), written(1.0)), ("85".to_owned(), "100".to_owned()));
    }
}
