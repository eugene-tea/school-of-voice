//! A chart of days: a row of bars, with a mark under each day that is marked.
//!
//! What it shows is plain data ([`Chart`]), decided in `report_model.rs`; where each mark
//! goes is plain math ([`plot`]); the view only draws. A chart is of ratings, or of how
//! often a word was said and how often it came out right ([`Bars`]).
//!
//! It reads without colour and without a sentence that explains it: of few bars each one's
//! value is written in its top, the level to reach has its name on it, and what is said
//! of a slot is said under the pointer. Each time a word was said is a strip of its own, full
//! where it came out right and hollow where it did not, so that a day's times are counted by
//! looking at them, with no scale to read. The colour of a rating repeats what its bar's height and the number
//! say. The whole chart is said in words to VoiceOver. System colours only, so light and
//! dark come from AppKit. Nothing moves.

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AnyThread, DefinedClass, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityImageRole, NSAttributedStringNSStringDrawing, NSBezierPath, NSColor, NSColorSpace, NSCompositingOperation, NSCursor,
    NSEvent, NSFont, NSFontAttributeName, NSForegroundColorAttributeName, NSImage, NSImageSymbolConfiguration, NSTrackingArea,
    NSTrackingAreaOptions, NSView,
};
use objc2_foundation::{
    MainThreadMarker, NSAttributedString, NSDictionary, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString,
};
use sov_core::scale;

/// The chart's height in points, and that of a chart set large.
pub const HEIGHT: f64 = 110.0;
pub const TALL: f64 = 190.0;
/// Up to this many bars each have their value written in them.
pub const WRITTEN: usize = 12;
/// Room for the scale's numbers at the left, and for the name of the level at the right.
const LEFT: f64 = 24.0;
const RIGHT: f64 = 42.0;
/// What the marked days are called, at the end of their row as the level's name is at the
/// end of its line, and the room for that.
const MARKED: &str = "Practiced";
const MARKED_ROOM: f64 = 58.0;
const TOP: f64 = 8.0;
/// Room for a line of names under the plot.
const LINE: f64 = 18.0;
/// Room for the row of marks under the plot, where a chart has marked days.
const MARKS: f64 = 14.0;
const BAR: f64 = 14.0;
/// The room round a value written in its bar.
const WITHIN: f64 = 4.0;
/// The size of what is written on a chart.
const TEXT: f64 = 10.0;

/// A value as it is written: a rating, kept as 0 to 1, out of 100.
fn written(value: f64) -> String {
    format!("{:.0}", value * 100.0)
}

/// How often a word came out right on a day, of how often it was said.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Times {
    pub right: u32,
    pub said: u32,
}

/// What a chart's bars are of, one for each slot, the oldest first; `None` where there is
/// nothing to show.
#[derive(Debug, Clone, PartialEq)]
pub enum Bars {
    /// Scores, from `low` to `high`, each in the colour it has wherever it is shown
    /// ([`scale::grade`]). The slots in `thin`, with the words behind each, have too few to be rated by: they have no bar,
    /// and say how many words there were where one would stand.
    Ratings { values: Vec<Option<f64>>, thin: Vec<(usize, u32)>, low: f64, high: f64 },
    /// The times a word was said, a strip for each: the ones that came out right full and
    /// the others hollow over them. A share of one time is all or nothing, and
    /// drawn as a share a day it came out wrong is a day with no bar. A strip is the same
    /// on every word's page; where a day has more times than strips fit, a stack is its
    /// part of the busiest day's ([`strips`]).
    Said(Vec<Option<Times>>),
}

impl Default for Bars {
    fn default() -> Self {
        Bars::Said(Vec::new())
    }
}

impl Bars {
    pub fn len(&self) -> usize {
        match self {
            Bars::Ratings { values, .. } => values.len(),
            Bars::Said(days) => days.len(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Chart {
    pub bars: Bars,
    /// For each slot, whether it has a mark under it: a day something was done on, whatever
    /// its bar says. Empty for a chart without such days.
    pub marks: Vec<bool>,
    /// A level drawn across the plot, and what it is called there.
    pub level: Option<(f64, &'static str)>,
    /// Names under some of the slots, by their place among them ("Mon" under the first of
    /// a week).
    pub ticks: Vec<(usize, String)>,
    /// What is said of each slot under the pointer.
    pub tips: Vec<Option<String>>,
    /// Set large: the page's main chart.
    pub tall: bool,
    /// How much larger than it comes the page's text is set: the chart's follows.
    pub scale: f64,
    /// The chart in words, for VoiceOver.
    pub spoken: String,
}

/// How much of the height a strip has, with the space over it: low enough for a busy day to
/// have all of its own, and as high as an outline needs to be seen beside a full one.
const STRIP: f64 = 8.0;
/// The most strips a stack has.
const MOST_STRIPS: u32 = 21;
/// A stack of more than this many is not counted at a glance: it has its number over it.
const COUNTED: u32 = 6;

/// The strips of a day's stack, the right ones and the others, in the chart of a word said
/// `most` times on its busiest day. One for each time, while the busiest day's fit. Where
/// they do not, a stack is as tall beside the busiest day's as its times are beside that
/// day's, and its two parts are to each other as the times are, but a part with anything in
/// it has a strip: one time wrong of forty is not a day with nothing wrong.
fn strips(day: Times, most: u32) -> (u32, u32) {
    let right = day.right.min(day.said);
    let wrong = day.said - right;
    if most <= MOST_STRIPS {
        return (right, wrong);
    }
    let part = |times: u32, of: u32, all: u32| (f64::from(times) * f64::from(all) / f64::from(of.max(1))).round() as u32;
    let (some_right, some_wrong) = (u32::from(right > 0), u32::from(wrong > 0));
    let all = part(day.said, most, MOST_STRIPS).max(some_right + some_wrong);
    let hollow = part(wrong, day.said, all).clamp(some_wrong, all - some_right);
    (all - hollow, hollow)
}

impl Chart {
    fn text_scale(&self) -> f64 {
        if self.scale > 0.0 { self.scale } else { 1.0 }
    }

    /// Whether each bar has its value written in it.
    fn writes(&self) -> bool {
        matches!(self.bars, Bars::Ratings { .. }) && self.bars.len() <= WRITTEN
    }

    /// The room under the plot: the marks' and the names'.
    fn under(&self) -> f64 {
        LINE * self.text_scale() + if self.marks.is_empty() { 0.0 } else { MARKS }
    }

    /// The scale's two ends.
    fn ends(&self) -> (f64, f64) {
        match &self.bars {
            Bars::Ratings { low, high, .. } => (*low, *high),
            Bars::Said(_) => (0.0, f64::from(self.most().min(MOST_STRIPS))),
        }
    }

    /// The most times a word was said on one of the days.
    fn most(&self) -> u32 {
        match &self.bars {
            Bars::Said(days) => days.iter().flatten().map(|day| day.said).max().unwrap_or(0).max(1),
            Bars::Ratings { .. } => 0,
        }
    }

    /// The room over the plot: a stack that has its number over it needs some.
    fn over(&self) -> f64 {
        TOP + if self.most() > COUNTED { LINE * self.text_scale() } else { 0.0 }
    }

    /// The value of each slot on that scale: a rating, or the strips of its stack.
    fn values(&self) -> Vec<Option<f64>> {
        match &self.bars {
            Bars::Ratings { values, .. } => values.clone(),
            Bars::Said(days) => days
                .iter()
                .map(|day| {
                    day.map(|day| {
                        let (right, wrong) = strips(day, self.most());
                        f64::from(right + wrong)
                    })
                })
                .collect(),
        }
    }

    /// The view's height: a plot of ratings is as tall whatever stands under it, and one of
    /// strips as tall as its highest stack.
    pub fn height(&self) -> f64 {
        let plot = match &self.bars {
            Bars::Ratings { .. } => (if self.tall { TALL } else { HEIGHT }) - 2.0 * LINE,
            Bars::Said(_) => STRIP * self.ends().1,
        };
        self.over() + plot + self.under()
    }
}

/// Where the chart's marks go in a view of `width` by `height` points, y down.
#[derive(Debug, Clone, PartialEq)]
pub struct Plot {
    /// The plot's box: x, y, width, height.
    pub area: (f64, f64, f64, f64),
    /// The middle of each day's slot, and the height of its value where it has one.
    pub points: Vec<(f64, Option<f64>)>,
    pub level_y: Option<f64>,
    /// A bar's width.
    pub bar: f64,
}

pub fn plot(chart: &Chart, width: f64, height: f64) -> Plot {
    let scale = chart.text_scale();
    // Strips have no scale before them.
    let left = if matches!(chart.bars, Bars::Said(_)) { 0.0 } else { LEFT * scale };
    // Room for the name of the level, or of the marked days.
    let right = match (&chart.level, chart.marks.contains(&true)) {
        (Some(_), _) => RIGHT * scale,
        (None, true) => MARKED_ROOM * scale,
        (None, false) => 0.0,
    };
    let area = (left, chart.over(), (width - left - right).max(1.0), (height - chart.over() - chart.under()).max(1.0));
    let (low, high) = chart.ends();
    let span = (high - low).max(f64::EPSILON);
    let y_of = |value: f64| area.1 + area.3 * (1.0 - ((value - low) / span).clamp(0.0, 1.0));
    let slot = area.2 / chart.bars.len().max(1) as f64;
    let points = chart
        .values()
        .into_iter()
        .enumerate()
        .map(|(index, value)| (area.0 + slot * (index as f64 + 0.5), value.map(y_of)))
        .collect();
    // The page's main chart has room for broader bars, and a bar that holds its value has to
    // be as broad as one.
    let widest = if chart.tall || chart.writes() { 2.0 * BAR * scale.max(1.0) } else { BAR };
    Plot { area, points, level_y: chart.level.map(|(level, _)| y_of(level)), bar: (slot * 0.6).clamp(2.0, widest) }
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
    /// The slot under the pointer, when a click on it does something.
    over: Option<usize>,
    /// What is said of each slot, kept as long as the view: AppKit does not keep it.
    tips: Vec<Option<Retained<NSString>>>,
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
            let held = self.ivars().borrow();
            draw(&held.chart, held.over, size.width, size.height);
        }

        // SAFETY: the signatures match NSResponder's.
        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, event: &NSEvent) {
            self.set_over(self.slot_under(event));
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            self.set_over(None);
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

        /// The pointer says which bars can be clicked, and what each slot is. Asked for
        /// whenever the view is moved or sized, which moves the slots.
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
            self.removeAllToolTips();
            let slot = width / held.tips.len().max(1) as f64;
            for (index, tip) in held.tips.iter().enumerate() {
                if let Some(tip) = tip {
                    let column = NSRect::new(NSPoint::new(left + slot * index as f64, 0.0), NSSize::new(slot, size.height));
                    // SAFETY: a string is what it says of itself; it is kept by the view,
                    // which outlives its own tooltips.
                    unsafe { self.addToolTipRect_owner_userData(column, tip, std::ptr::null_mut()) };
                }
            }
        }
    }
);

impl ChartView {
    pub fn new(mtm: MainThreadMarker, chart: Chart) -> Retained<Self> {
        Self::held(mtm, chart, Vec::new(), None)
    }

    /// A chart whose bars can be clicked: `opens` says which, and `on_click` gets the place
    /// of the one clicked among the values.
    pub fn clickable(mtm: MainThreadMarker, chart: Chart, opens: Vec<bool>, on_click: impl Fn(usize) + 'static) -> Retained<Self> {
        Self::held(mtm, chart, opens, Some(Box::new(on_click)))
    }

    /// Lights the column a click would open, as a row of a list is lit.
    fn set_over(&self, over: Option<usize>) {
        if std::mem::replace(&mut self.ivars().borrow_mut().over, over) != over {
            self.setNeedsDisplay(true);
        }
    }

    /// The slot under the pointer of `event`, when a click on it does something.
    fn slot_under(&self, event: &NSEvent) -> Option<usize> {
        let at = self.convertPoint_fromView(event.locationInWindow(), None);
        let size = self.bounds().size;
        let held = self.ivars().borrow();
        let slot = slot_at(&plot(&held.chart, size.width, size.height), held.opens.len(), at.x, at.y)?;
        held.opens.get(slot).copied().unwrap_or(false).then_some(slot)
    }

    fn held(mtm: MainThreadMarker, chart: Chart, opens: Vec<bool>, on_click: Option<Box<dyn Fn(usize)>>) -> Retained<Self> {
        let spoken = NSString::from_str(&chart.spoken);
        let tips = chart.tips.iter().map(|tip| tip.as_deref().map(NSString::from_str)).collect();
        let watches = on_click.is_some();
        let this = Self::alloc(mtm).set_ivars(RefCell::new(Held { chart, opens, on_click, over: None, tips }));
        // SAFETY: NSView's designated initializer on a freshly allocated instance.
        let this: Retained<Self> =
            unsafe { msg_send![super(this), initWithFrame: NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(320.0, TALL))] };
        // To VoiceOver it is one picture with a description: the marks are not controls.
        this.setAccessibilityElement(true);
        // SAFETY: a constant of AppKit.
        this.setAccessibilityRole(Some(unsafe { NSAccessibilityImageRole }));
        this.setAccessibilityLabel(Some(&spoken));
        if watches {
            // SAFETY: the area is the view's own and names the view as its owner; AppKit sends
            // it `mouseMoved:` and `mouseExited:`, which it implements.
            let area = unsafe {
                NSTrackingArea::initWithRect_options_owner_userInfo(
                    NSTrackingArea::alloc(),
                    NSRect::ZERO,
                    NSTrackingAreaOptions::MouseMoved
                        | NSTrackingAreaOptions::MouseEnteredAndExited
                        | NSTrackingAreaOptions::ActiveInKeyWindow
                        | NSTrackingAreaOptions::InVisibleRect,
                    Some(&this),
                    None,
                )
            };
            this.addTrackingArea(&area);
        }
        this
    }
}

/// What a row of a list has after its word's number: a block for each time the word was
/// said, as the chart on its page has them, in the order they were said; and, at the row's
/// end, how the number stands against the stretch before. A share of three times and one of
/// thirty are the same number, and are not the same news.
pub struct Turns {
    /// Whether each came out right, the oldest first.
    turns: Vec<bool>,
    /// "up from 25%"
    change: Option<String>,
    /// In place of the blocks, where there are none.
    unsaid: String,
    scale: f64,
}

/// A block in a row, and the space after it, at the page's usual size.
const SMALL: f64 = 8.0;
/// How much of a block that is an outline its line takes; a strip of a word's chart has the
/// same line. Thin, and in a red that lets the ground through: the system's red is a darker and
/// stronger colour than its green, and an outline of it at full strength outweighs a full
/// green block beside it.
const OUTLINE: f64 = 0.125;

/// The colour of that outline.
fn wrong_ink() -> Retained<NSColor> {
    NSColor::systemRedColor().colorWithAlphaComponent(0.75)
}

/// How round its corners are: in proportion to the chart's strips and less, since at this
/// size an outline with the chart's corners is a ring.
const CORNER: f64 = 1.0;
const APART: f64 = 2.5;
/// The size of what is written beside the blocks.
const BESIDE: f64 = 12.0;
/// The room kept for it at the row's end, the same in every row.
const CHANGE: f64 = 104.0;
/// The change is written only beside room for this many blocks: the times are what the
/// number is made of, and come before what it was.
const FEWEST_BLOCKS: f64 = 14.0;
/// More times than fill this many lines are written as a count: a hundred blocks are
/// counted by nobody.
const LINES: usize = 2;

/// How the blocks of a row go into `width` points: how many stand on a line, none where
/// there are too many of them to show, and whether there is room for the change after them.
fn blocks_in(turns: usize, width: f64, scale: f64) -> (Option<usize>, bool) {
    let pitch = (SMALL + APART) * scale;
    let beside = width - CHANGE * scale >= FEWEST_BLOCKS * pitch;
    let room = if beside { width - CHANGE * scale } else { width };
    let line = ((room + APART * scale) / pitch).max(0.0) as usize;
    ((turns <= line * LINES).then_some(line), beside)
}

define_class!(
    // SAFETY: NSView has no subclassing requirements; the ivars are plain data.
    #[unsafe(super = NSView)]
    #[thread_kind = MainThreadOnly]
    #[name = "SOVTurnsView"]
    #[ivars = Turns]
    pub struct TurnsView;

    // SAFETY: NSObjectProtocol has no safety requirements.
    unsafe impl NSObjectProtocol for TurnsView {}

    impl TurnsView {
        // SAFETY: signature matches NSView's `drawRect:`.
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let Turns { turns, change, unsaid, scale } = self.ivars();
            let size = self.bounds().size;
            let write = |words: &str, at_end: bool| {
                let words = label(words, BESIDE * scale, &NSColor::secondaryLabelColor());
                let wide = words.size();
                words.drawAtPoint(NSPoint::new(if at_end { size.width - wide.width } else { 0.0 }, ((size.height - wide.height) / 2.0).round()));
            };
            if turns.is_empty() {
                return write(unsaid, false);
            }
            let (line, beside) = blocks_in(turns.len(), size.width, *scale);
            if let Some(change) = change.as_ref().filter(|_| beside) {
                write(change, true);
            }
            let Some(line) = line else {
                let right = turns.iter().filter(|right| **right).count();
                return write(&format!("Right {right} of {}", turns.len()), false);
            };
            let (block, pitch) = (SMALL * scale, (SMALL + APART) * scale);
            let lines = turns.len().div_ceil(line);
            // The first line is the upper one, and all of them are in the row's middle.
            let top = ((size.height + (lines as f64 - 1.0) * pitch - block) / 2.0).round();
            for (nth, right) in turns.iter().enumerate() {
                let at = NSPoint::new((nth % line) as f64 * pitch, top - (nth / line) as f64 * pitch);
                let round = |inset: f64| {
                    let inner = NSRect::new(NSPoint::new(at.x + inset, at.y + inset), NSSize::new(block - 2.0 * inset, block - 2.0 * inset));
                    let radius = (CORNER * scale - inset).max(0.0);
                    NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(inner, radius, radius)
                };
                if *right {
                    NSColor::systemGreenColor().set();
                    round(0.0).fill();
                } else {
                    let line = block * OUTLINE;
                    wrong_ink().set();
                    let outline = round(line / 2.0);
                    outline.setLineWidth(line);
                    outline.stroke();
                }
            }
        }
    }
);

impl TurnsView {
    pub fn new(mtm: MainThreadMarker, turns: &[bool], change: Option<&str>, unsaid: &str, scale: f64) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Turns { turns: turns.to_vec(), change: change.map(str::to_owned), unsaid: unsaid.to_owned(), scale });
        // SAFETY: NSView's init on a freshly allocated instance.
        unsafe { msg_send![super(this), init] }
    }
}

/// The colour of a rating that stands at `grade` between poor (0) and fluent (1): the
/// system's red, orange or green, as the appearance has it. Never one between two of them:
/// a point more would be another colour, and a colour nobody has a name for.
pub fn graded(grade: f64) -> Retained<NSColor> {
    if grade < 0.25 {
        NSColor::systemRedColor()
    } else if grade < 0.75 {
        NSColor::systemOrangeColor()
    } else {
        NSColor::systemGreenColor()
    }
}

/// The colour of what is too little to be graded.
pub fn ungraded() -> Retained<NSColor> {
    NSColor::tertiaryLabelColor()
}

fn label(text: &str, size: f64, color: &NSColor) -> Retained<NSAttributedString> {
    let font = NSFont::monospacedDigitSystemFontOfSize_weight(size, 0.0);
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

/// Black or white, whichever reads better on a bar of this colour as it is drawn now: the
/// system's colours are others in the dark and with Increase Contrast.
fn ink_on(bar: &NSColor) -> Retained<NSColor> {
    let Some(rgb) = bar.colorUsingColorSpace(&objc2_app_kit::NSColorSpace::sRGBColorSpace()) else { return NSColor::labelColor() };
    if black_reads_better(rgb.redComponent(), rgb.greenComponent(), rgb.blueComponent()) { NSColor::blackColor() } else { NSColor::whiteColor() }
}

/// Whether black has more contrast than white on a colour, by the measure of the WCAG.
fn black_reads_better(red: f64, green: f64, blue: f64) -> bool {
    let linear = |part: f64| if part <= 0.03928 { part / 12.92 } else { ((part + 0.055) / 1.055).powf(2.4) };
    let light = 0.2126 * linear(red) + 0.7152 * linear(green) + 0.0722 * linear(blue);
    (light + 0.05) / 0.05 >= 1.05 / (light + 0.05)
}

/// Draws `chart` into the current context, in a flipped box of `width` by `height`, with
/// the column of the slot `lit` lit.
fn draw(chart: &Chart, lit: Option<usize>, width: f64, height: f64) {
    let plot = plot(chart, width, height);
    let (x, y, w, h) = plot.area;
    let scale = chart.text_scale();
    let grey = NSColor::secondaryLabelColor();
    let small = |text: &str| label(text, TEXT * scale, &grey);

    if let Some(lit) = lit {
        let slot = w / chart.bars.len().max(1) as f64;
        let column = NSRect::new(NSPoint::new(x + slot * lit as f64, 0.0), NSSize::new(slot, y + h));
        NSColor::quaternarySystemFillColor().set();
        NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(column, 6.0, 6.0).fill();
    }

    // The scale: the ground the bars stand on and its number, and the top of a count.
    let line_at = |at: f64| {
        let line = NSBezierPath::bezierPath();
        line.moveToPoint(NSPoint::new(x, at.round() + 0.5));
        line.lineToPoint(NSPoint::new(x + w, at.round() + 0.5));
        line.setLineWidth(1.0);
        line
    };
    let before_scale = |text: &str, at: f64| {
        let text = small(text);
        let size = text.size();
        text.drawAtPoint(NSPoint::new(x - 6.0 - size.width, at - size.height / 2.0));
    };
    NSColor::separatorColor().set();
    line_at(y + h).stroke();
    if let Bars::Ratings { low, .. } = &chart.bars {
        before_scale(&written(*low), y + h);
    }

    // The level: a dashed line, its number where the scale's are and its name at its end. It
    // is behind the bars, so that it runs through no number.
    if let (Some(level_y), Some((level, name))) = (plot.level_y, chart.level) {
        grey.set();
        let line = line_at(level_y);
        let dash = [3.0, 3.0];
        // SAFETY: the pattern lives through the call and its length is given.
        unsafe { line.setLineDash_count_phase(dash.as_ptr(), dash.len() as isize, 0.0) };
        line.stroke();
        before_scale(&written(level), level_y);
        let name = small(name);
        name.drawAtPoint(NSPoint::new(x + w + 6.0, level_y - name.size().height / 2.0));
    }

    // The bars.
    let foot = y + h;
    let bar_at = |middle: f64, top: f64, bottom: f64| NSRect::new(NSPoint::new(middle - plot.bar / 2.0, top), NSSize::new(plot.bar, (bottom - top).max(1.0)));
    // `within`: how far inside a strip's edge the path runs, for the middle of an outline: its
    // outer corner is then the one a full strip has.
    let cornered = |rect: NSRect, within: f64| {
        let radius = ((rect.size.width / 2.0).min(rect.size.height / 2.0)).min(3.0 - within).max(0.0);
        NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect, radius, radius)
    };
    let rounded = |rect: NSRect| cornered(rect, 0.0);
    match &chart.bars {
        Bars::Ratings { values, thin, .. } => {
            for (slot, ((middle, top), value)) in plot.points.iter().zip(values).enumerate() {
                let (Some(top), Some(value)) = (*top, *value) else { continue };
                if thin.iter().any(|(at, _)| *at == slot) {
                    // Something was said: a stub, where its words have no room to be written.
                    if !chart.writes() {
                        ungraded().set();
                        rounded(bar_at(*middle, foot - 3.0, foot)).fill();
                    }
                    continue;
                }
                graded(scale::grade(value)).set();
                // A day with something in it always shows, however low it is.
                rounded(bar_at(*middle, top.min(foot - 2.0), foot)).fill();
            }
        }
        Bars::Said(days) => {
            let hollow = |rect: NSRect| {
                // The line of a row's blocks, and inside the strip's own room.
                let line = SMALL * OUTLINE;
                let inner = NSRect::new(
                    NSPoint::new(rect.origin.x + line / 2.0, rect.origin.y + line / 2.0),
                    NSSize::new((rect.size.width - line).max(0.5), (rect.size.height - line).max(0.5)),
                );
                wrong_ink().set();
                let outline = cornered(inner, line / 2.0);
                outline.setLineWidth(line);
                outline.stroke();
            };
            let most = chart.most();
            for ((middle, top), day) in plot.points.iter().zip(days) {
                let (Some(top), Some(day)) = (*top, *day) else { continue };
                let (right, wrong) = strips(day, most);
                for nth in 0..right + wrong {
                    let at = |strips: u32| foot - STRIP * f64::from(strips);
                    let strip = bar_at(*middle, at(nth + 1) + 1.0, at(nth) - 1.0);
                    if nth < right {
                        NSColor::systemGreenColor().set();
                        rounded(strip).fill();
                    } else {
                        hollow(strip);
                    }
                }
                // Where a strip is not one time, every stack has its number: nothing else
                // says how many times a low one stands for.
                if day.said > COUNTED || most > MOST_STRIPS {
                    let count = label(&day.said.to_string(), (TEXT + 1.0) * scale, &NSColor::labelColor());
                    let size = count.size();
                    count.drawAtPoint(NSPoint::new(middle - size.width / 2.0, top - size.height));
                }
            }
        }
    }

    // The marked days: under each the sign Practice has in the sidebar, in the colour of the
    // days' names, and at the end of the row what they are. It is the outline: a full
    // microphone is a button that records, and a dot is how something came out.
    let names_at = if chart.marks.is_empty() { foot + 4.0 } else { foot + 4.0 + MARKS };
    // A symbol inked in a colour that is seen through comes out paler than a text in it: it
    // is inked in the full colour, and let through as a whole.
    let through = grey.colorUsingColorSpace(&NSColorSpace::sRGBColorSpace()).map_or(1.0, |grey| grey.alphaComponent());
    let mark = NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str("mic"), None).and_then(|image| {
        let inks = objc2_foundation::NSArray::from_retained_slice(&[grey.colorWithAlphaComponent(1.0)]);
        // As large as its row has room for, in a large text.
        // SAFETY: a constant of AppKit.
        let small = NSImageSymbolConfiguration::configurationWithPointSize_weight(9.0 * scale.min(1.3), unsafe { objc2_app_kit::NSFontWeightRegular });
        image.imageWithSymbolConfiguration(&small.configurationByApplyingConfiguration(&NSImageSymbolConfiguration::configurationWithPaletteColors(&inks)))
    });
    for ((middle, _), _) in plot.points.iter().zip(&chart.marks).filter(|(_, marked)| **marked) {
        if let Some(mark) = &mark {
            let size = mark.size();
            let place = NSRect::new(NSPoint::new(middle - size.width / 2.0, foot + 8.5 - size.height / 2.0), size);
            // SAFETY: no hints are given, and an empty source is the whole of the image.
            unsafe { mark.drawInRect_fromRect_operation_fraction_respectFlipped_hints(place, NSRect::ZERO, NSCompositingOperation::SourceOver, through, true, None) };
        }
    }
    if chart.marks.contains(&true) {
        let name = small(MARKED);
        name.drawAtPoint(NSPoint::new(x + w + 6.0, foot + 8.5 - name.size().height / 2.0));
    }

    // The names of the slots, each under the middle of its slot. From the newest back, and
    // a name that would run into the one after it is left out: in a narrow window fewer
    // days are named, and the newest always is. One at an end stays inside the view.
    let mut free_to = f64::INFINITY;
    for (slot, name) in chart.ticks.iter().rev() {
        let Some((middle, _)) = plot.points.get(*slot) else { continue };
        let name = small(name);
        let wide = name.size().width;
        if middle + wide / 2.0 + 8.0 > free_to {
            continue;
        }
        let at = (middle - wide / 2.0).min(width - wide).max(0.0);
        name.drawAtPoint(NSPoint::new(at, names_at));
        free_to = at;
    }
    // And the value of each of few bars in its top, where it is the bar's own whatever stands
    // over it: the line of the level is there, and a number on that line cuts it. A bar too
    // short or too thin to hold its number has it over it.
    if let (true, Bars::Ratings { values, thin, .. }) = (chart.writes(), &chart.bars) {
        for (slot, ((middle, top), value)) in plot.points.iter().zip(values).enumerate() {
            let (Some(top), Some(value)) = (*top, *value) else { continue };
            if let Some((_, words)) = thin.iter().find(|(at, _)| *at == slot) {
                // On two lines: a slot of twelve is narrower than "21 words".
                let mut at = foot - 3.0;
                for line in [if *words == 1 { "word" } else { "words" }.to_owned(), words.to_string()] {
                    let text = small(&line);
                    at -= text.size().height - 1.0;
                    text.drawAtPoint(NSPoint::new(middle - text.size().width / 2.0, at));
                }
                continue;
            }
            let top = top.min(foot - 2.0);
            let bar = graded(scale::grade(value));
            let set = |ink: &NSColor| label(&written(value), (TEXT + 1.0) * scale, ink);
            let within = set(&ink_on(&bar));
            let size = within.size();
            let (text, at) = if size.width + WITHIN <= plot.bar && size.height + WITHIN <= foot - top {
                (within, top + WITHIN / 2.0)
            } else {
                (set(&NSColor::labelColor()), top - size.height - 1.0)
            };
            text.drawAtPoint(NSPoint::new(middle - size.width / 2.0, at));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ratings(values: Vec<Option<f64>>) -> Chart {
        Chart { bars: Bars::Ratings { values, thin: Vec::new(), low: 0.6, high: 1.0 }, level: Some((0.85, "Native")), ..Chart::default() }
    }

    #[test]
    fn a_click_anywhere_in_a_bars_column_is_a_click_on_the_bar() {
        let plot = plot(&ratings(vec![Some(0.7); 7]), 700.0, 200.0);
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

    #[test]
    fn every_day_has_a_slot_and_a_higher_value_is_higher_up() {
        let chart = ratings(vec![Some(0.70), None, Some(0.80), Some(0.90)]);
        let plot = plot(&chart, LEFT + 300.0 + RIGHT, TOP + 120.0 + chart.under());
        assert_eq!(plot.area, (LEFT, TOP, 300.0, 120.0));
        let middles: Vec<f64> = plot.points.iter().map(|(middle, _)| *middle).collect();
        assert_eq!(middles, [LEFT + 37.5, LEFT + 112.5, LEFT + 187.5, LEFT + 262.5]);
        let tops: Vec<Option<f64>> = plot.points.iter().map(|(_, top)| top.map(|top| (top - TOP).round())).collect();
        assert_eq!(tops, [Some(90.0), None, Some(60.0), Some(30.0)], "a day with nothing has no point");
        assert_eq!(plot.level_y.map(|y| (y - TOP).round()), Some(45.0));
        // A value off the scale stays in the plot.
        let off = super::plot(&ratings(vec![Some(0.2), Some(1.4)]), 366.0, TOP + 120.0 + chart.under());
        assert_eq!((off.points[0].1, off.points[1].1), (Some(TOP + 120.0), Some(TOP)));
    }

    #[test]
    fn what_stands_under_a_plot_takes_nothing_from_it() {
        let few = ratings(vec![Some(0.8); 7]);
        let many = ratings(vec![Some(0.8); 30]);
        let marked = Chart { marks: vec![false; 30], ..many.clone() };
        let larger = Chart { scale: 1.6, ..few.clone() };
        let tall_of = |chart: &Chart| plot(chart, 600.0, chart.height()).area.3;
        assert_eq!(few.height(), many.height(), "a value stands in its bar");
        for chart in [&many, &marked, &larger] {
            assert!((tall_of(chart) - tall_of(&few)).abs() < 1e-9);
        }
    }

    #[test]
    fn a_word_has_a_strip_for_each_time_it_was_said() {
        let said = |days: &[(u32, u32)]| Chart { bars: Bars::Said(days.iter().map(|(right, said)| Some(Times { right: *right, said: *said })).collect()), ..Chart::default() };
        let tall_of = |chart: &Chart| plot(chart, 600.0, chart.height()).area.3;
        // As tall as its highest stack: a word said once a day has a low chart, not an empty one.
        assert_eq!((tall_of(&said(&[(0, 1), (1, 1)])), tall_of(&said(&[(3, 6), (1, 1)]))), (STRIP, 6.0 * STRIP));
        // A day it came out wrong is as tall as a day it came out right.
        let once = plot(&said(&[(0, 1), (1, 1)]), 600.0, 60.0);
        assert_eq!(once.points[0].1, once.points[1].1);
        assert!(once.level_y.is_none() && once.area.0 == 0.0, "no scale stands before it");
        // A strip is as high on every word's page, and a tall stack has its number, with room for it.
        let (few, many) = (said(&[(3, 6)]), said(&[(3, 7), (9, 400)]));
        assert_eq!((tall_of(&said(&[(3, 21)])), tall_of(&many)), (21.0 * STRIP, 21.0 * STRIP));
        assert_eq!((few.over(), many.over()), (TOP, TOP + LINE));
    }

    #[test]
    fn more_times_than_strips_fit_are_drawn_in_proportion() {
        let of = |right: u32, said: u32, most: u32| strips(Times { right, said }, most);
        assert_eq!((of(7, 21, 21), of(0, 1, 21), of(0, 0, 21)), ((7, 14), (0, 1), (0, 0)), "while they fit, one for each");
        assert_eq!((of(21, 42, 42), of(10, 20, 42)), ((10, 11), (5, 5)));
        // One time of many is still there, on either side, and the stack is no taller for it.
        assert_eq!((of(41, 42, 42), of(1, 42, 42)), ((20, 1), (1, 20)));
        assert_eq!((of(1, 1, 400), of(0, 1, 400), of(1, 2, 400)), ((1, 0), (0, 1), (1, 1)));
        for most in [22, 45, 114, 1000] {
            for said in 1..=most {
                for right in 0..=said {
                    let (full, hollow) = of(right, said, most);
                    assert!(full + hollow <= MOST_STRIPS && (full > 0) == (right > 0) && (hollow > 0) == (right < said), "{right} of {said}, {most} at the most");
                }
            }
        }
    }

    #[test]
    fn a_rows_blocks_keep_their_size_and_give_way_to_a_count() {
        // The widest row: the change at its end, and two lines of blocks before it.
        assert_eq!(blocks_in(5, 340.0, 1.0), (Some(22), true));
        assert_eq!(blocks_in(44, 340.0, 1.0), (Some(22), true));
        assert_eq!(blocks_in(45, 340.0, 1.0), (None, true), "a third line would not be counted");
        // A narrow one: the change goes first, and the blocks have its room.
        assert_eq!(blocks_in(20, 200.0, 1.0), (Some(19), false));
        assert_eq!(blocks_in(39, 200.0, 1.0), (None, false));
        // Larger text has larger blocks, and fewer on a line.
        assert_eq!(blocks_in(20, 200.0, 1.3), (Some(14), false));
        assert_eq!(blocks_in(1, 0.0, 1.0), (None, false), "with no room there are none");
    }

    #[test]
    fn bars_are_narrow_enough_to_stand_apart() {
        let month = ratings(vec![Some(0.9); 30]);
        assert_eq!(plot(&month, LEFT + 600.0 + RIGHT, HEIGHT).bar, 12.0, "six tenths of a day's slot");
        assert_eq!(plot(&ratings(vec![Some(0.9); 13]), 664.0, HEIGHT).bar, BAR, "and never fat");
        // Few bars hold their values, and are as broad as that takes, larger with the text.
        let few = ratings(vec![Some(0.9); 3]);
        assert_eq!(plot(&few, 664.0, HEIGHT).bar, 2.0 * BAR);
        assert_eq!(plot(&Chart { scale: 1.5, ..few }, 664.0, HEIGHT).bar, 3.0 * BAR);
    }

    #[test]
    fn a_rating_is_poor_middling_or_fluent() {
        let colors: Vec<Retained<NSColor>> = [0.0, 0.5, 0.8, 1.0].into_iter().map(graded).collect();
        assert!(colors[0] != colors[1] && colors[1] != colors[2]);
        assert_eq!(colors[2], colors[3], "a point more is not another colour");
    }

    #[test]
    fn a_value_is_in_the_ink_that_reads_on_its_bar() {
        // The system's red, orange and green in the light, and with Increase Contrast.
        for (red, green, blue) in [(1.0, 0.23, 0.19), (1.0, 0.58, 0.0), (0.2, 0.78, 0.35), (0.14, 0.54, 0.24)] {
            assert!(black_reads_better(red, green, blue), "{red} {green} {blue}");
        }
        assert!(!black_reads_better(0.84, 0.0, 0.08), "the red of Increase Contrast is dark");
    }

    #[test]
    fn a_rating_is_written_out_of_a_hundred() {
        assert_eq!((written(0.846), written(1.0)), ("85".to_owned(), "100".to_owned()));
    }
}
