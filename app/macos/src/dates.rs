//! How a day and a time of day are written. The app is in English, so the words are
//! English; their order and the clock are those of the Mac's region ("Dec 9" and "1:17 PM"
//! in the United States, "9 Dec" and "13:17" in Britain): a date in another order than
//! every other app's is read twice. The days are the Gregorian calendar's whatever
//! calendar the Mac shows, since the report's weeks and months are cut by it.
//!
//! Under test a day is written one fixed way, without asking the system: what a test
//! compares must not change with the Mac it runs on. The system's way has its own tests
//! here, for regions given by name.

use chrono::NaiveDate;
use objc2::rc::Retained;
use objc2_foundation::{
    NSCalendar, NSCalendarIdentifierGregorian, NSDate, NSDateFormatter, NSDateIntervalFormatter, NSLocale, NSString, NSTimeZone,
};
use sov_core::UnixMillis;
use sov_core::paths::local_time;

/// The parts of a day that are written. The examples are Britain's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// "9 Dec"
    Short,
    /// "9 December"
    DayMonth,
    /// "9 December 2026"
    DayMonthYear,
    /// "Wednesday, 9 December"
    Long,
    /// "Wednesday, 9 December 2026"
    LongYear,
    /// "December 2026"
    MonthYear,
    /// "2026"
    Year,
    /// "Wednesday"
    Weekday,
    /// "Wed"
    WeekdayShort,
    /// "December"
    Month,
    /// "Dec"
    MonthShort,
    /// "9"
    DayNumber,
}

impl Form {
    /// The parts as the system is asked for them; it puts them in the region's order.
    fn template(self) -> &'static str {
        match self {
            Form::Short => "dMMM",
            Form::DayMonth => "dMMMM",
            Form::DayMonthYear => "dMMMMy",
            Form::Long => "EEEEdMMMM",
            Form::LongYear => "EEEEdMMMMy",
            Form::MonthYear => "MMMMy",
            Form::Year => "y",
            Form::Weekday => "EEEE",
            Form::WeekdayShort => "EEE",
            Form::Month => "MMMM",
            Form::MonthShort => "MMM",
            Form::DayNumber => "d",
        }
    }

    /// The parts in the one fixed order of a test.
    fn plain(self) -> &'static str {
        match self {
            Form::Short => "%-d %b",
            Form::DayMonth => "%-d %B",
            Form::DayMonthYear => "%-d %B %Y",
            Form::Long => "%A, %-d %B",
            Form::LongYear => "%A, %-d %B %Y",
            Form::MonthYear => "%B %Y",
            Form::Year => "%Y",
            Form::Weekday => "%A",
            Form::WeekdayShort => "%a",
            Form::Month => "%B",
            Form::MonthShort => "%b",
            Form::DayNumber => "%-d",
        }
    }
}

/// A day of the calendar.
pub fn day(day: NaiveDate, form: Form) -> String {
    if cfg!(test) { day.format(form.plain()).to_string() } else { Region::of_the_mac().day(day, form) }
}

/// A stretch of days from `first` to `last`, with what the two share written once:
/// "9 – 15 December 2026".
pub fn days(first: NaiveDate, last: NaiveDate, form: Form) -> String {
    if cfg!(test) { plain_days(first, last, form) } else { Region::of_the_mac().days(first, last, form) }
}

/// A time of day, in twelve hours or twenty-four as the person has their clock.
pub fn time(at: UnixMillis) -> String {
    if cfg!(test) { local_time(at).format("%H:%M").to_string() } else { Region::of_the_mac().time(at, false) }
}

/// A time of day of any day, as the person's clock writes it: "2:00 AM", "02:00".
pub fn time_of_day(hour: u32, minute: u32) -> String {
    let today = local_time(sov_core::now_ms()).date_naive();
    let at = today.and_hms_opt(hour, minute, 0).and_then(|at| at.and_local_timezone(chrono::Local).earliest());
    at.map_or_else(|| format!("{hour:02}:{minute:02}"), |at| time(at.timestamp_millis()))
}

/// A day and a time of day, for something that happened on one of many days.
pub fn day_and_time(at: UnixMillis) -> String {
    if cfg!(test) { local_time(at).format("%-d %b, %H:%M").to_string() } else { Region::of_the_mac().time(at, true) }
}

/// The same beside what is going on now: "Today at 1:17 PM", "Yesterday at 1:17 PM", and
/// before that the day by its date.
pub fn day_and_time_lately(at: UnixMillis, now: UnixMillis) -> String {
    match (local_time(now).date_naive() - local_time(at).date_naive()).num_days() {
        0 => format!("Today at {}", time(at)),
        1 => format!("Yesterday at {}", time(at)),
        _ => day_and_time(at),
    }
}

/// An hour of the clock without its minutes: "9 AM", or "09".
pub fn hour(hour: u32) -> String {
    if cfg!(test) { format!("{hour:02}") } else { Region::of_the_mac().hour(hour) }
}

fn plain_days(first: NaiveDate, last: NaiveDate, form: Form) -> String {
    let same = |part: &str| first.format(part).to_string() == last.format(part).to_string();
    match form {
        Form::Short if same("%Y-%m") => format!("{} – {}", first.format("%-d"), last.format("%-d %b")),
        Form::DayMonth if same("%Y-%m") => format!("{} – {}", first.format("%-d"), last.format("%-d %B")),
        Form::DayMonthYear if same("%Y-%m") => format!("{} – {}", first.format("%-d"), last.format("%-d %B %Y")),
        Form::DayMonthYear if same("%Y") => format!("{} – {}", first.format("%-d %B"), last.format("%-d %B %Y")),
        _ => format!("{} – {}", first.format(form.plain()), last.format(form.plain())),
    }
}

/// Whose way of writing: a locale, and whether its clock has twelve hours.
struct Region {
    locale: Retained<NSLocale>,
    twelve: bool,
}

impl Region {
    /// The person's: English as their region writes it, with the clock they chose in
    /// System Settings. A Mac in another language is asked for its region only, so that
    /// no word of that language comes into an English page.
    fn of_the_mac() -> Self {
        let current = NSLocale::currentLocale();
        let clock = NSDateFormatter::dateFormatFromTemplate_options_locale(&NSString::from_str("j"), 0, Some(&current));
        let twelve = clock.is_some_and(|format| has_day_period(&format.to_string()));
        if current.languageCode().to_string() == "en" {
            return Self { locale: current, twelve };
        }
        // English as the world outside its own countries writes it, where the Mac names
        // no region.
        let region = current.regionCode().map_or_else(|| "001".to_owned(), |code| code.to_string());
        Self::named(&format!("en_{region}"), twelve)
    }

    fn named(identifier: &str, twelve: bool) -> Self {
        Self { locale: NSLocale::localeWithLocaleIdentifier(&NSString::from_str(identifier)), twelve }
    }

    fn day(&self, day: NaiveDate, form: Form) -> String {
        self.formatter(form.template(), true).stringFromDate(&noon(day)).to_string()
    }

    fn days(&self, first: NaiveDate, last: NaiveDate, form: Form) -> String {
        let formatter = NSDateIntervalFormatter::new();
        formatter.setLocale(Some(&self.locale));
        formatter.setCalendar(gregorian().as_deref());
        formatter.setTimeZone(Some(&NSTimeZone::timeZoneForSecondsFromGMT(0)));
        formatter.setDateTemplate(Some(&NSString::from_str(form.template())));
        formatter.stringFromDate_toDate(&noon(first), &noon(last)).to_string()
    }

    fn time(&self, at: UnixMillis, with_day: bool) -> String {
        let clock = if self.twelve { "hmma" } else { "Hmm" };
        let template = if with_day { format!("dMMM{clock}") } else { clock.to_owned() };
        let at = NSDate::dateWithTimeIntervalSince1970(at as f64 / 1000.0);
        self.formatter(&template, false).stringFromDate(&at).to_string()
    }

    fn hour(&self, hour: u32) -> String {
        // An hour of a day far from any change of the clocks, read in the time zone it
        // was made in: the name of an hour is the same every day.
        let at = NSDate::dateWithTimeIntervalSince1970(f64::from(hour.min(23)) * 3600.0);
        self.formatter(if self.twelve { "ha" } else { "HH" }, true).stringFromDate(&at).to_string()
    }

    /// A formatter of the parts of `template`. A day of the calendar is read in the time
    /// zone it was written in (`utc`); a moment is read where the Mac is.
    fn formatter(&self, template: &str, utc: bool) -> Retained<NSDateFormatter> {
        let formatter = NSDateFormatter::new();
        formatter.setLocale(Some(&self.locale));
        formatter.setCalendar(gregorian().as_deref());
        if utc {
            formatter.setTimeZone(Some(&NSTimeZone::timeZoneForSecondsFromGMT(0)));
        }
        formatter.setLocalizedDateFormatFromTemplate(&NSString::from_str(template));
        formatter
    }
}

fn gregorian() -> Option<Retained<NSCalendar>> {
    // SAFETY: a constant of Foundation, there for the life of the process.
    NSCalendar::calendarWithIdentifier(unsafe { NSCalendarIdentifierGregorian })
}

/// The middle of `day` in the time zone the formatters of days read in, so that no
/// rounding and no time zone can move it to a neighbour.
fn noon(day: NaiveDate) -> Retained<NSDate> {
    let seconds = day.and_hms_opt(12, 0, 0).map_or(0, |at| at.and_utc().timestamp());
    NSDate::dateWithTimeIntervalSince1970(seconds as f64)
}

/// Whether a format of the clock writes AM and PM: an `a` outside the words it quotes
/// (France's "HH 'h'" has none; a quoted word may have the letter).
fn has_day_period(format: &str) -> bool {
    let mut quoted = false;
    format.chars().any(|c| {
        quoted ^= c == '\'';
        !quoted && c == 'a'
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn the(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    /// The places of `parts` in `text`, which says the order they are written in without
    /// holding a test to the system's commas and spaces.
    fn order(text: &str, parts: [&str; 2]) -> bool {
        matches!((text.find(parts[0]), text.find(parts[1])), (Some(first), Some(second)) if first < second)
    }

    #[test]
    fn today_and_yesterday_are_called_so_and_a_day_before_them_by_its_date() {
        let at = |day: u32, hour: u32| {
            let at = the(2026, 12, day).and_hms_opt(hour, 17, 0).unwrap().and_local_timezone(chrono::Local).earliest().unwrap();
            at.timestamp_millis()
        };
        let now = at(10, 9);
        assert_eq!(day_and_time_lately(at(10, 8), now), "Today at 08:17");
        assert_eq!(day_and_time_lately(at(9, 23), now), "Yesterday at 23:17", "by the calendar, not by the hours between");
        assert_eq!(day_and_time_lately(at(8, 23), now), day_and_time(at(8, 23)));
    }

    #[test]
    fn a_day_is_in_the_order_of_the_region_and_in_english() {
        let (states, britain, germany) = (Region::named("en_US", true), Region::named("en_GB", false), Region::named("en_DE", false));
        let day = the(2026, 12, 9);
        assert!(order(&states.day(day, Form::Short), ["Dec", "9"]), "{}", states.day(day, Form::Short));
        assert!(order(&britain.day(day, Form::Short), ["9", "Dec"]), "{}", britain.day(day, Form::Short));
        assert!(order(&germany.day(day, Form::Long), ["Wednesday", "December"]), "English words in a region of another language");
        assert!(order(&states.day(day, Form::LongYear), ["December", "2026"]));
        assert_eq!((states.day(day, Form::Weekday), states.day(day, Form::Month), states.day(day, Form::DayNumber)), ("Wednesday".into(), "December".into(), "9".into()));
        assert_eq!((britain.day(day, Form::WeekdayShort), britain.day(day, Form::MonthShort), britain.day(day, Form::Year)), ("Wed".into(), "Dec".into(), "2026".into()));
    }

    #[test]
    fn a_day_is_the_one_asked_for_at_both_ends_of_a_year() {
        let region = Region::named("en_US", true);
        assert!(order(&region.day(the(2026, 12, 31), Form::DayMonthYear), ["December 31", "2026"]));
        assert!(order(&region.day(the(2027, 1, 1), Form::DayMonthYear), ["January 1", "2027"]));
    }

    #[test]
    fn a_stretch_writes_once_what_its_two_days_share() {
        let (states, britain) = (Region::named("en_US", true), Region::named("en_GB", false));
        let week = britain.days(the(2026, 12, 9), the(2026, 12, 15), Form::DayMonthYear);
        assert!(order(&week, ["9", "15"]) && week.matches("December").count() == 1 && week.matches("2026").count() == 1, "{week}");
        let week = states.days(the(2026, 12, 9), the(2026, 12, 15), Form::DayMonth);
        assert!(order(&week, ["December", "9"]) && order(&week, ["9", "15"]), "{week}");
        let months = states.days(the(2026, 11, 28), the(2027, 1, 3), Form::DayMonthYear);
        assert!(order(&months, ["November", "2026"]) && order(&months, ["2026", "January"]) && months.ends_with("2027"), "{months}");
    }

    #[test]
    fn a_time_is_in_twelve_hours_or_twenty_four_as_the_clock_is_set() {
        // A quarter past one in the afternoon, where the Mac is.
        let at = the(2026, 12, 9).and_hms_opt(13, 17, 0).unwrap().and_local_timezone(chrono::Local).unwrap().timestamp_millis();
        let (twelve, all_day) = (Region::named("en_US", true), Region::named("en_US", false));
        assert!(twelve.time(at, false).starts_with("1:17") && twelve.time(at, false).ends_with("PM"), "{}", twelve.time(at, false));
        assert_eq!(all_day.time(at, false), "13:17");
        let both = twelve.time(at, true);
        assert!(order(&both, ["Dec", "9"]) && order(&both, ["9", "1:17"]), "{both}");
        assert_eq!((all_day.hour(0), all_day.hour(18)), ("00".into(), "18".into()));
        let (morning, evening) = (twelve.hour(9), twelve.hour(18));
        assert!(morning.starts_with('9') && morning.ends_with("AM") && evening.starts_with('6') && evening.ends_with("PM"), "{morning} {evening}");
    }

    #[test]
    fn the_clock_is_read_from_its_format_and_not_from_a_quoted_word() {
        assert!(has_day_period("h a") && has_day_period("a h:mm"));
        assert!(!has_day_period("HH") && !has_day_period("HH 'h'") && !has_day_period("H 'na'"));
    }

    #[test]
    fn under_test_a_day_is_written_one_way() {
        assert_eq!(day(the(2026, 12, 9), Form::Long), "Wednesday, 9 December");
        assert_eq!(days(the(2026, 12, 9), the(2026, 12, 15), Form::DayMonth), "9 – 15 December");
        assert_eq!(days(the(2026, 11, 28), the(2026, 12, 4), Form::DayMonthYear), "28 November – 4 December 2026");
        assert_eq!(days(the(2026, 12, 28), the(2027, 1, 3), Form::DayMonthYear), "28 December 2026 – 3 January 2027");
        assert_eq!(days(the(2026, 2, 1), the(2027, 1, 31), Form::MonthYear), "February 2026 – January 2027");
    }
}
