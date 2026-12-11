//! The sidebar's list: one list (`State::rows`), shown in two tables. The anchors' table
//! stays in sight and the other, under it, scrolls. One place is chosen in the whole list,
//! so one table has the selection and the other none, and the arrow keys cross from one
//! into the other as they would go down a single list.

use std::cell::Cell;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSColor, NSControlSize, NSFont, NSFontWeightRegular, NSFontWeightSemibold, NSImage,
    NSImageSymbolConfiguration, NSImageView, NSLineBreakMode, NSPopUpButton, NSTableCellView, NSTableColumn, NSTableRowView,
    NSTableView, NSTableViewStyle, NSTextField, NSView,
};
use objc2_foundation::{MainThreadMarker, NSIndexSet, NSInteger, NSPoint, NSRect};
use sov_core::now_ms;
use sov_core::paths::local_date;

use crate::report_model::{self, Row};

use super::parts::{activate, button, hide_from_voiceover, ns, serif, target};
use super::{Controller, Views, views, with_state};

thread_local! {
    /// Set while the window itself reloads its list and puts the selection back: a table
    /// tells of that as it tells of a click, and it is no choice of the person's.
    pub(super) static RELOADING: Cell<bool> = const { Cell::new(false) };
}

/// The tag of the table that holds the anchors; the one that scrolls has none.
pub(super) const HEAD: NSInteger = 1;

/// One of the list's two tables, in the sidebar's own style; `spoken` is what VoiceOver
/// calls it.
pub(super) fn list_table(mtm: MainThreadMarker, controller: &Controller, spoken: &str) -> Retained<NSTableView> {
    let this = ListTable::alloc(mtm).set_ivars(());
    // SAFETY: NSTableView's designated initializer, with a frame it resizes itself.
    let table: Retained<ListTable> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
    let table = table.into_super();
    let column = NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), &ns("word"));
    table.addTableColumn(&column);
    table.setHeaderView(None);
    table.setStyle(NSTableViewStyle::SourceList);
    // The height a sidebar's rows have at the system's medium size, as in Mail and the Finder.
    table.setRowHeight(28.0);
    table.setFloatsGroupRows(false);
    // Each of the two is without a selection while the place chosen is in the other.
    table.setAllowsEmptySelection(true);
    table.setAccessibilityLabel(Some(&ns(spoken)));
    // SAFETY: the controller implements the action and outlives the table.
    unsafe {
        table.setTarget(target(controller));
        table.setAction(Some(sel!(rowClicked:)));
    }
    // SAFETY: the controller outlives the table (both live in OPEN).
    unsafe {
        table.setDataSource(Some(ProtocolObject::from_ref(controller)));
        table.setDelegate(Some(ProtocolObject::from_ref(controller)));
    }
    table
}

define_class!(
    // SAFETY: NSTableView allows subclassing; the one override has the signature AppKit
    // declares and hands on to it what it does not take.
    #[unsafe(super = NSTableView)]
    #[thread_kind = MainThreadOnly]
    #[name = "SOVListTable"]
    struct ListTable;

    impl ListTable {
        /// The arrow keys go from one of the list's two tables into the other, as they
        /// would down one list: up from the first row under the anchors, down from the
        /// last anchor.
        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &objc2_app_kit::NSEvent) {
            const DOWN: u16 = 125;
            const UP: u16 = 126;
            let down = match event.keyCode() {
                DOWN => Some(true),
                UP => Some(false),
                _ => None,
            };
            let crossing = down.and_then(|down| {
                let (views, _) = views()?;
                let chosen = usize::try_from(self.selectedRow()).ok()? + usize::try_from(first_row(self)).ok()?;
                let to = with_state(|state| report_model::crossing(&state.rows, chosen, down)).flatten()?;
                Some((views, to))
            });
            match crossing {
                Some((views, to)) => {
                    // The keyboard goes with the selection (`select`).
                    choose(&views, to);
                    let other = if self.tag() == HEAD { &views.table } else { &views.head };
                    other.scrollRowToVisible(other.selectedRow());
                }
                // SAFETY: the superclass's own method, with the event it was sent.
                None => unsafe { msg_send![super(self), keyDown: event] },
            }
        }
    }
);

define_class!(
    // SAFETY: NSTableRowView allows subclassing; the one override has the signature AppKit
    // declares.
    #[unsafe(super = NSTableRowView)]
    #[thread_kind = MainThreadOnly]
    #[name = "SOVQuietRow"]
    pub(super) struct QuietRow;

    impl QuietRow {
        /// The chosen row stays in the grey of a sidebar's selection while the list has the
        /// keyboard too, as the chosen mailbox is in Mail: filled with the accent colour it
        /// is as loud as the page's main button beside it.
        #[unsafe(method(isEmphasized))]
        fn is_emphasized(&self) -> bool {
            false
        }
    }
);

/// Which of the list's rows is `table`'s first: the list is one, shown in two tables.
pub(super) fn first_row(table: &NSTableView) -> NSInteger {
    if table.tag() == HEAD { 0 } else { with_state(|state| report_model::anchors(&state.rows) as NSInteger).unwrap_or(0) }
}

/// The table that shows `row` of the list, and where in it. `None` for a row the list
/// does not have.
fn shown_in(views: &Views, row: usize) -> Option<(&NSTableView, NSInteger)> {
    let anchors = with_state(|state| report_model::anchors(&state.rows)).unwrap_or(0);
    let (table, at) = if row < anchors { (&views.head, row) } else { (&views.table, row - anchors) };
    let at = NSInteger::try_from(at).ok()?;
    (at < table.numberOfRows()).then_some((&**table, at))
}

/// Puts the selection on `row` of the list, in the table that has it; the other has none.
/// As if the person had chosen it: the tables tell of it.
pub(super) fn choose(views: &Views, row: usize) {
    if let Some((table, at)) = shown_in(views, row) {
        table.selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(at as usize), false);
    }
}

/// Shows the selection on `row` of the list, in the table that has it, and on none in the
/// other. Not a place the person went to: the tables' telling of it is not heard.
pub(super) fn select(views: &Views, row: Option<usize>) {
    let chosen = row.and_then(|row| shown_in(views, row));
    let was = RELOADING.replace(true);
    for table in [&views.head, &views.table] {
        match chosen.filter(|(holder, _)| std::ptr::eq(*holder, &**table)) {
            Some((_, at)) => table.selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(at as usize), false),
            // SAFETY: an action of the table's own, which takes any sender or none.
            None => unsafe { table.deselectAll(None) },
        }
    }
    RELOADING.set(was);
    // The keyboard goes with the selection: left in the table that has just lost it, the
    // arrow keys would start from nowhere.
    let Some((holder, _)) = chosen else { return };
    let other = if std::ptr::eq(holder, &*views.head) { &views.table } else { &views.head };
    let has_keyboard = views.window.firstResponder().is_some_and(|responder| {
        std::ptr::eq(Retained::as_ptr(&responder).cast::<AnyObject>(), Retained::as_ptr(other).cast::<AnyObject>())
    });
    if has_keyboard {
        views.window.makeFirstResponder(Some(holder));
    }
}

/// Has the two tables read their rows again and puts the selection where the state has
/// it. A table whose rows changed under its selection tells of that, and of the selection
/// put back; neither is a place the person went to.
pub(super) fn reload_list(views: &Views, selected: Option<usize>) {
    RELOADING.set(true);
    views.head.reloadData();
    views.table.reloadData();
    RELOADING.set(false);
    // The anchors' table is as tall as it makes itself; the view that holds it is given
    // the height of its rows and of the room the table keeps under them. The room it keeps
    // over them goes above that view, under the toolbar, so that the first row starts where
    // the toolbar ends. A search has no anchors: then the table keeps no room, and is out of
    // the way of the keyboard and of VoiceOver.
    let anchors = views.head.numberOfRows();
    let (over, height) = if anchors > 0 { (views.head.rectOfRow(0).min().y, views.head.rectOfRow(anchors - 1).max().y) } else { (0.0, 0.0) };
    views.head.setFrameOrigin(NSPoint::new(0.0, -over));
    views.head_height.setConstant(height);
    views.head.setHidden(anchors == 0);
    select(views, selected);
}

/// What the list shows on a row.
pub(super) struct Line {
    kind: Row,
    title: String,
    /// The row is a word that is bookmarked.
    marked: bool,
    /// For the day's row: the days to choose from as they are named, and the one shown.
    days: Option<(Vec<String>, usize)>,
    /// For a word of the day: how it came out in speech, and whether it was practised.
    speech: Option<report_model::WordSpeech>,
}

pub(super) fn line(row: NSInteger) -> Option<Line> {
    with_state(|state| {
        let kind = *state.rows.get(usize::try_from(row).ok()?)?;
        let report = state.report.as_ref();
        let title = report_model::row_title(report, &state.lists, &local_date(now_ms()), state.settings.report_words as usize, kind);
        let marked = report_model::row_word(report, &state.lists, kind).is_some_and(|word| state.marked.contains(&word));
        let days = (kind == Row::Day && state.day_titles.len() > 1).then(|| (state.day_titles.clone(), state.day_chosen));
        let speech = match kind {
            Row::Word(index) => report.and_then(|report| {
                let focus = report.focus.get(index)?;
                let since = sov_core::report::window_start(&report.date);
                let practised = state.standing.as_ref().and_then(|standing| standing.word(&focus.word)).is_some_and(|word| {
                    word.days.iter().any(|day| day.tries > 0 && day.date >= since && day.date <= report.date)
                });
                Some(report_model::word_speech(focus, practised))
            }),
            _ => None,
        };
        Some(Line { kind, title, marked, days, speech })
    })?
}

fn row_is(row: NSInteger, what: fn(Row) -> bool) -> bool {
    with_state(|state| usize::try_from(row).ok().and_then(|row| state.rows.get(row)).is_some_and(|row| what(*row))).unwrap_or(false)
}

pub(super) fn is_heading(row: NSInteger) -> bool {
    row_is(row, Row::is_heading)
}

pub(super) fn is_place(row: NSInteger) -> bool {
    row_is(row, Row::is_place)
}

/// A line of the list, as a sidebar of the Mac's own apps sets one (Mail, the Finder): a
/// small grey heading over each group; an anchor with its symbol before it; and the words,
/// which are the person's own and set in the page's serif face. A word of the day has how
/// often it came out right at its trailing edge, small, and a dot after it if it was
/// practised; a bookmarked word has the bookmark before that number. The day's row has
/// the chooser of the day there, and the row under a day's words is the button that
/// lengthens the list.
pub(super) fn row_view(mtm: MainThreadMarker, controller: &Controller, shown: &Line) -> Retained<NSView> {
    let cell = NSTableCellView::new(mtm);
    let symbol = |name: &str, spoken: Option<&str>| {
        let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(&ns(name), spoken.map(ns).as_deref())?;
        let view = NSImageView::imageViewWithImage(&image, mtm);
        view.setTranslatesAutoresizingMaskIntoConstraints(false);
        cell.addSubview(&view);
        Some(view)
    };
    if shown.kind == Row::More {
        let more = button(mtm, controller, &shown.title, None, sel!(limitChanged:), &shown.title);
        more.setBordered(false);
        more.setFont(Some(&NSFont::systemFontOfSize(12.0)));
        more.setContentTintColor(Some(&NSColor::controlAccentColor()));
        more.setTranslatesAutoresizingMaskIntoConstraints(false);
        cell.addSubview(&more);
        activate(&[
            more.leadingAnchor().constraintEqualToAnchor_constant(&cell.leadingAnchor(), 2.0),
            more.centerYAnchor().constraintEqualToAnchor(&cell.centerYAnchor()),
        ]);
        return Retained::into_super(cell);
    }

    let label = NSTextField::labelWithString(&ns(&shown.title), mtm);
    if shown.kind.is_heading() {
        // SAFETY: a constant of AppKit.
        // The grey is AppKit's: it colours the words of a group row itself, as in the
        // Finder's sidebar, and darkens them with Increase Contrast.
        label.setFont(Some(&NSFont::systemFontOfSize_weight(11.0, unsafe { NSFontWeightSemibold })));
    } else if shown.kind.is_content() {
        // SAFETY: a constant of AppKit.
        label.setFont(Some(&serif(14.0, unsafe { NSFontWeightRegular }, false)));
    } else {
        label.setFont(Some(&NSFont::systemFontOfSize(13.0)));
    }
    label.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    label.setTranslatesAutoresizingMaskIntoConstraints(false);
    cell.addSubview(&label);
    // SAFETY: the label is a subview of the cell, which keeps it.
    unsafe { cell.setTextField(Some(&label)) };

    // The leading edge: the anchor's symbol, then the words; a word alone starts where an
    // anchor's words do not, as in a sidebar whose folders have symbols and whose tags have none.
    // The symbols stand in a column, each in its middle, and the column is placed so that
    // the widest of them begins on the line the words under them begin on.
    let leading = match shown.kind.symbol().and_then(|name| symbol(name, None)) {
        Some(image) => {
            // Decoration beside the name: VoiceOver reads the name.
            hide_from_voiceover(&image);
            image.setContentTintColor(Some(&NSColor::controlAccentColor()));
            // SAFETY: the image view is a subview of the cell, which keeps it.
            unsafe { cell.setImageView(Some(&image)) };
            activate(&[
                image.leadingAnchor().constraintEqualToAnchor_constant(&cell.leadingAnchor(), -0.5),
                image.centerYAnchor().constraintEqualToAnchor(&cell.centerYAnchor()),
                image.widthAnchor().constraintEqualToConstant(20.0),
            ]);
            label.leadingAnchor().constraintEqualToAnchor_constant(&image.trailingAnchor(), 8.5)
        }
        None => label.leadingAnchor().constraintEqualToAnchor_constant(&cell.leadingAnchor(), 2.0),
    };

    // The trailing edge: the day's chooser, or a word's bookmark, or nothing.
    let trailing: Option<Retained<NSView>> = if let Some((days, chosen)) = &shown.days {
        // A pull-down whose face is the two chevrons: the row says which day, this chooses another.
        let chooser = NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), NSRect::ZERO, true);
        chooser.setBordered(false);
        chooser.setControlSize(NSControlSize::Small);
        chooser.addItemWithTitle(&ns(""));
        if let (Some(face), Some(image)) =
            (chooser.itemAtIndex(0), NSImage::imageWithSystemSymbolName_accessibilityDescription(&ns("chevron.up.chevron.down"), None))
        {
            face.setImage(Some(&image));
        }
        if let Some(cell) = chooser.cell().and_then(|cell| cell.downcast::<objc2_app_kit::NSPopUpButtonCell>().ok()) {
            cell.setArrowPosition(objc2_app_kit::NSPopUpArrowPosition::NoArrow);
        }
        if let Some(menu) = chooser.menu() {
            for (index, day) in days.iter().enumerate() {
                let item = objc2_app_kit::NSMenuItem::new(mtm);
                item.setTitle(&ns(day));
                item.setState(if index == *chosen { objc2_app_kit::NSControlStateValueOn } else { objc2_app_kit::NSControlStateValueOff });
                menu.addItem(&item);
            }
        }
        // SAFETY: the controller implements the action and outlives the control.
        unsafe {
            chooser.setTarget(target(controller));
            chooser.setAction(Some(sel!(dayChanged:)));
        }
        chooser.setAccessibilityLabel(Some(&ns("Choose the day")));
        chooser.setToolTip(Some(&ns("Choose the day")));
        chooser.setTranslatesAutoresizingMaskIntoConstraints(false);
        cell.addSubview(&chooser);
        activate(&[chooser.widthAnchor().constraintEqualToConstant(24.0)]);
        Some(Retained::into_super(Retained::into_super(Retained::into_super(chooser))))
    } else if shown.marked {
        symbol("bookmark.fill", Some("bookmarked")).map(|mark| {
            mark.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
            mark.setSymbolConfiguration(Some(&NSImageSymbolConfiguration::configurationWithScale(objc2_app_kit::NSImageSymbolScale::Small)));
            Retained::into_super(Retained::into_super(mark))
        })
    } else {
        None
    };
    let mut constraints = vec![leading, label.centerYAnchor().constraintEqualToAnchor(&cell.centerYAnchor())];
    // A word's number, at the very edge: the Summary's, for the week up to the day. The
    // row's words say it to VoiceOver.
    let small = |text: &str, size: f64| {
        let small = NSTextField::labelWithString(&ns(text), mtm);
        small.setFont(Some(&NSFont::monospacedDigitSystemFontOfSize_weight(size, 0.0)));
        small.setTextColor(Some(&NSColor::secondaryLabelColor()));
        small.setTranslatesAutoresizingMaskIntoConstraints(false);
        hide_from_voiceover(&small);
        cell.addSubview(&small);
        small
    };
    let mut edge = cell.trailingAnchor();
    let mut gap = -2.0;
    if let Some(speech) = &shown.speech {
        label.setAccessibilityLabel(Some(&ns(&speech.spoken)));
        let number = small(&speech.value, 11.0);
        constraints.extend([
            number.trailingAnchor().constraintEqualToAnchor_constant(&edge, gap),
            number.centerYAnchor().constraintEqualToAnchor(&cell.centerYAnchor()),
        ]);
        (edge, gap) = (number.leadingAnchor(), -6.0);
    }
    if let Some(view) = &trailing {
        constraints.extend([
            view.trailingAnchor().constraintEqualToAnchor_constant(&edge, gap),
            view.centerYAnchor().constraintEqualToAnchor(&cell.centerYAnchor()),
        ]);
        (edge, gap) = (view.leadingAnchor(), -4.0);
    }
    // The dot of a word that was practised, right after the word.
    let mut end = label.trailingAnchor();
    if shown.speech.as_ref().is_some_and(|speech| speech.practised) {
        let dot = small("●", 6.0);
        constraints.extend([
            dot.leadingAnchor().constraintEqualToAnchor_constant(&label.trailingAnchor(), 5.0),
            dot.centerYAnchor().constraintEqualToAnchor(&cell.centerYAnchor()),
        ]);
        end = dot.trailingAnchor();
    }
    constraints.push(end.constraintLessThanOrEqualToAnchor_constant(&edge, gap.min(-4.0)));
    activate(&constraints);
    Retained::into_super(cell)
}
