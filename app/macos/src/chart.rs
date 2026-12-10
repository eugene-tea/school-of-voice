//! A chart of days: a line through points, or a row of bars.
//!
//! What it shows is plain data ([`Chart`]), decided in `report_model.rs`; where each mark
//! goes is plain math ([`plot`]); the view only draws. It reads without colour: a line
//! with a dot at every day that has a value, the newest value written at the line's end,
//! the scale's two ends and the level to reach written beside them, and the whole chart
//! said in words to VoiceOver. Bars may be coloured by their value, from red to green: the
//! colour repeats what the bar's height and the number over it say. System colours only,
//! so light and dark come from AppKit. Nothing moves.

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AnyThread, DefinedClass, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityImageRole, NSAttributedStringNSStringDrawing, NSBezierPath, NSColor, NSFont,
    NSFontAttributeName, NSForegroundColorAttributeName, NSLineCapStyle, NSLineJoinStyle, NSView,
};
use objc2_foundation::{
    MainThreadMarker, NSAttributedString, NSDictionary, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString,
};

/// The chart's height in points, and that of a chart set large.
pub const HEIGHT: f64 = 150.0;
pub const TALL: f64 = 210.0;
/// Up to this many bars each have their value written over them.
const WRITTEN: usize = 12;
/// Room for the scale's numbers at the left, and for the newest value at the right.
const LEFT: f64 = 30.0;
const RIGHT: f64 = 34.0;
const TOP: f64 = 10.0;
/// Room for the days' names under the plot.
const BOTTOM: f64 = 20.0;
const DOT: f64 = 3.0;
const BAR: f64 = 14.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    Line,
    Bars,
}

/// How a value is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Unit {
    /// A rating or a share, kept as 0 to 1 and written out of 100.
    #[default]
    Hundred,
    Count,
}

impl Unit {
    pub fn write(self, value: f64) -> String {
        match self {
            Unit::Hundred => format!("{:.0}", value * 100.0),
            Unit::Count => format!("{value:.0}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Chart {
    pub kind: Kind,
    pub unit: Unit,
    /// A value for each day, the oldest first; `None` for a day with nothing to show.
    pub values: Vec<Option<f64>>,
    /// The scale's two ends.
    pub low: f64,
    pub high: f64,
    /// A level drawn across the plot: the goal, or the rating of a word said well.
    pub mark: Option<f64>,
    /// The first and the last day, as written under the plot.
    pub first: String,
    pub last: String,
    /// In place of the first and the last: names under some of the slots, by their place
    /// among the values ("Mon" under the first of a week). With these, a chart of few bars
    /// has each value written over its bar.
    pub ticks: Vec<(usize, String)>,
    /// Colours each bar by its value: red at the first of these and below, green at the
    /// second and above, through orange and yellow between. Without it, the accent colour.
    pub graded: Option<(f64, f64)>,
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

    /// A scale that holds every value and `also`, its ends on whole `step`s, and never flat.
    pub fn scale(values: &[Option<f64>], also: &[f64], step: f64) -> (f64, f64) {
        let all = || values.iter().flatten().chain(also).copied();
        let low = all().fold(f64::INFINITY, f64::min);
        let high = all().fold(f64::NEG_INFINITY, f64::max);
        if !low.is_finite() {
            return (0.0, step);
        }
        // A hair inside, so that a value on a whole step is not pushed a step further by
        // what a float keeps of it.
        let low = ((low / step) + 1e-9).floor() * step;
        let high = ((high / step) - 1e-9).ceil() * step;
        (low, if high > low { high } else { low + step })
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
    // A bar with its number over it needs room for the number.
    let top = if chart.ticks.is_empty() { TOP } else { TOP + 12.0 };
    let area = (LEFT, top, (width - LEFT - RIGHT).max(1.0), (height - top - BOTTOM).max(1.0));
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

define_class!(
    // SAFETY: NSView has no subclassing requirements; the ivar is plain Rust data.
    #[unsafe(super = NSView)]
    #[thread_kind = MainThreadOnly]
    #[name = "SOVChartView"]
    #[ivars = RefCell<Chart>]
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
            draw(&self.ivars().borrow(), size.width, size.height);
        }
    }
);

impl ChartView {
    pub fn new(mtm: MainThreadMarker, chart: Chart) -> Retained<Self> {
        let spoken = NSString::from_str(&chart.spoken);
        let this = Self::alloc(mtm).set_ivars(RefCell::new(chart));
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
    right_of_scale(&chart.unit.write(chart.high), y);
    right_of_scale(&chart.unit.write(chart.low), y + h);

    // The level to reach: a dashed line, and its number where the scale's are.
    if let (Some(mark_y), Some(mark)) = (plot.mark_y, chart.mark) {
        let line = NSBezierPath::bezierPath();
        line.moveToPoint(NSPoint::new(x, mark_y.round() + 0.5));
        line.lineToPoint(NSPoint::new(x + w, mark_y.round() + 0.5));
        line.setLineWidth(1.0);
        let dash = [3.0, 3.0];
        // SAFETY: the pattern lives through the call and its length is given.
        unsafe { line.setLineDash_count_phase(dash.as_ptr(), dash.len() as isize, 0.0) };
        NSColor::secondaryLabelColor().set();
        line.stroke();
        // Not on top of an end of the scale.
        if (mark_y - y).abs() > 11.0 && (mark_y - (y + h)).abs() > 11.0 {
            right_of_scale(&chart.unit.write(mark), mark_y);
        }
    }

    // The accent a person chose may be a pale one (yellow on white): with Increase Contrast
    // the values are drawn in the colour of text.
    if objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldIncreaseContrast() {
        NSColor::labelColor().set();
    } else {
        NSColor::controlAccentColor().set();
    }
    match chart.kind {
        Kind::Bars => {
            for ((middle, top), value) in plot.points.iter().zip(&chart.values) {
                let (Some(top), Some(value)) = (*top, *value) else { continue };
                let middle = *middle;
                if let Some(grade) = chart.grade(value) {
                    graded(grade).set();
                }
                // A day with something in it always shows, however small beside the others.
                let tall = (y + h - top).max(2.0);
                let rect = NSRect::new(NSPoint::new(middle - plot.bar / 2.0, y + h - tall), NSSize::new(plot.bar, tall));
                let radius = (plot.bar / 2.0).min(3.0).min(tall / 2.0);
                NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect, radius, radius).fill();
            }
        }
        Kind::Line => {
            // A day without a value breaks the line: nothing is drawn across what was not measured.
            let line = NSBezierPath::bezierPath();
            line.setLineWidth(2.0);
            line.setLineJoinStyle(NSLineJoinStyle::Round);
            line.setLineCapStyle(NSLineCapStyle::Round);
            let mut pen_down = false;
            for (middle, top) in &plot.points {
                match top {
                    Some(top) if pen_down => line.lineToPoint(NSPoint::new(*middle, *top)),
                    Some(top) => line.moveToPoint(NSPoint::new(*middle, *top)),
                    None => {}
                }
                pen_down = top.is_some();
            }
            line.stroke();
            for (middle, top) in plot.points.iter().filter_map(|(middle, top)| Some((*middle, (*top)?))) {
                let dot = NSRect::new(NSPoint::new(middle - DOT, top - DOT), NSSize::new(2.0 * DOT, 2.0 * DOT));
                NSBezierPath::bezierPathWithOvalInRect(dot).fill();
            }
        }
    }

    if !chart.ticks.is_empty() {
        // Named slots: each name under the middle of its slot, and with few bars each
        // bar's value over it.
        for (slot, name) in &chart.ticks {
            let Some((middle, _)) = plot.points.get(*slot) else { continue };
            let name = label(name, &grey);
            name.drawAtPoint(NSPoint::new(middle - name.size().width / 2.0, y + h + 5.0));
        }
        if chart.values.len() <= WRITTEN {
            for ((middle, top), value) in plot.points.iter().zip(&chart.values) {
                let (Some(top), Some(value)) = (*top, *value) else { continue };
                let text = label(&chart.unit.write(value), &NSColor::labelColor());
                let size = text.size();
                text.drawAtPoint(NSPoint::new(middle - size.width / 2.0, (top - size.height - 2.0).max(0.0)));
            }
        }
        return;
    }

    // The newest value, written where the eye ends.
    let newest = chart.values.iter().zip(&plot.points).rev().find_map(|(value, (_, top))| Some(((*value)?, (*top)?)));
    if let Some((value, top)) = newest {
        let text = label(&chart.unit.write(value), &NSColor::labelColor());
        let size = text.size();
        let at = (top - size.height / 2.0).clamp(y - size.height / 2.0, y + h - size.height / 2.0);
        text.drawAtPoint(NSPoint::new(x + w + 6.0, at));
    }

    // The days: the first and the last, under the ends of the plot.
    let first = label(&chart.first, &grey);
    first.drawAtPoint(NSPoint::new(x, y + h + 5.0));
    if chart.values.len() > 1 {
        let last = label(&chart.last, &grey);
        last.drawAtPoint(NSPoint::new(x + w - last.size().width, y + h + 5.0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let plot = plot(&ratings(), 364.0, HEIGHT);
        assert_eq!(plot.area, (LEFT, TOP, 300.0, 120.0));
        let middles: Vec<f64> = plot.points.iter().map(|(middle, _)| *middle).collect();
        assert_eq!(middles, [LEFT + 37.5, LEFT + 112.5, LEFT + 187.5, LEFT + 262.5]);
        let tops: Vec<Option<f64>> = plot.points.iter().map(|(_, top)| top.map(f64::round)).collect();
        assert_eq!(tops, [Some(100.0), None, Some(70.0), Some(40.0)], "a day with nothing has no point");
        assert_eq!(plot.mark_y.map(f64::round), Some(55.0));
    }

    #[test]
    fn a_value_off_the_scale_stays_in_the_plot() {
        let chart = Chart { values: vec![Some(0.2), Some(1.4)], ..ratings() };
        let plot = plot(&chart, 364.0, HEIGHT);
        assert_eq!((plot.points[0].1, plot.points[1].1), (Some(TOP + 120.0), Some(TOP)));
    }

    #[test]
    fn the_scale_ends_on_whole_steps_and_is_never_flat() {
        let values = [Some(0.72), None, Some(0.84)];
        let (low, high) = Chart::scale(&values, &[0.85], 0.1);
        assert!((low - 0.7).abs() < 1e-9 && (high - 0.9).abs() < 1e-9, "{low} {high}");
        let (low, high) = Chart::scale(&[Some(0.8)], &[], 0.1);
        assert!((low - 0.8).abs() < 1e-9 && (high - 0.9).abs() < 1e-9, "{low} {high}");
        assert_eq!(Chart::scale(&[Some(3.0), Some(12.0)], &[0.0, 10.0], 5.0), (0.0, 15.0));
        assert_eq!(Chart::scale(&[None], &[], 5.0), (0.0, 5.0));
    }

    #[test]
    fn bars_are_narrow_enough_to_stand_apart() {
        let month = Chart { kind: Kind::Bars, values: vec![Some(1.0); 30], high: 10.0, ..Chart::default() };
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
    fn a_rating_is_written_out_of_a_hundred_and_a_count_as_it_is() {
        assert_eq!((Unit::Hundred.write(0.846), Unit::Count.write(12.0)), ("85".to_owned(), "12".to_owned()));
    }
}
