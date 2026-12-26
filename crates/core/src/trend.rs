//! How a person's speech was said, over time: the day's rating ([`DayPoint::score`]) laid
//! out by the hours of a day, the days of a week or a month, or the months of a year.
//!
//! A stretch is counted back from the day it ends with ([`period`]) and is not cut by the
//! calendar: the newest week is the seven days up to its last day, whatever day of the
//! week that is. Cut by the calendar, the week, the month and the year would each begin
//! again with a single day in them, and a word's turn since the stretch before would hold
//! a day against a whole week.
//!
//! This is the number to watch for years, so it is made of what stays: a day's rating is
//! part of the history and is never purged. The hours of a day are made of its clips'
//! ratings and go with the clips; a day older than the retention still has its rating and
//! no hours. A UI words the bars and draws them; nothing is decided there.
//!
//! Under the rating are the words ([`words`]): for the same stretch, each word of the
//! history that was said in it, how often it came out right, and how often in the stretch
//! before. Speech is the measure; that a word was practised is noted beside it and counts
//! for nothing, since a word said well for the microphone is not yet a word said well.
//!
//! A day's own page lists other words ([`day_words`]): the ones that came out weak on it,
//! by that day alone. A day is too short to say how a word stands, and what it can say is
//! what happened: weak both times it was said.

use std::collections::BTreeMap;

use chrono::{Datelike, Days, Months, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::history::{DayPoint, HourPoint, WordStanding, turns};
use crate::report::{self, Report};

/// How much time a chart of speech holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Span {
    /// One day, by the hour.
    Day,
    /// Seven days, by the day.
    #[default]
    Week,
    /// A month, by the day.
    Month,
    /// Twelve months, by the month.
    Year,
}

impl Span {
    pub const ALL: [Span; 4] = [Span::Day, Span::Week, Span::Month, Span::Year];
}

/// A rating is graded, and held against another, only when this many words are behind it.
/// On few words it is mostly luck: on a person's recordings a rating of 20 words lay
/// anywhere in 25 points of 100 nine times in ten, of 50 words in 19 and of 100 in 15; and
/// the shortest clips, of a word or a few, rated some ten points over the long ones, so that
/// an hour somebody hardly spoke in stood as their best.
pub const ENOUGH_TO_GRADE: u32 = 50;

/// One bar: an hour, a day or a month.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Bar {
    /// The hour on the clock ("09"), the day ("2026-12-09") or the month ("2026-12").
    pub key: String,
    /// The rating of the speech in it, every stretch weighed by its words; `None` when
    /// nothing was rated.
    pub score: Option<f64>,
    pub words: u32,
}

impl Bar {
    /// Whether there is a rating, and too few words behind it to say whether it is good.
    pub fn is_thin(&self) -> bool {
        self.score.is_some() && self.words < ENOUGH_TO_GRADE
    }
}

/// A stretch of time as a chart: its bars, and the stretch as a whole.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Trend {
    pub span: Span,
    /// The first and the last day of the stretch.
    pub start: String,
    pub end: String,
    pub bars: Vec<Bar>,
    /// The rating of the whole stretch, and the words behind it.
    pub average: Option<f64>,
    /// The rating of the stretch before, to hold it against; `None` as well when it has too
    /// few words for that ([`ENOUGH_TO_GRADE`]).
    pub before: Option<f64>,
    pub words: u32,
    /// How many days of the stretch have a rating.
    pub days: u32,
    /// Whether there is anything to see before this stretch, and whether anything after it
    /// has begun.
    pub earlier: bool,
    pub later: bool,
    /// The newest day that has a rating, when this is not the stretch that ends with it:
    /// where a way back to the newest numbers leads. It may lie before this stretch, whose
    /// days may all be waiting for tonight's run.
    pub latest: Option<String>,
}

impl Trend {
    /// The same of the stretch as a whole ([`Bar::is_thin`]).
    pub fn is_thin(&self) -> bool {
        self.average.is_some() && self.words < ENOUGH_TO_GRADE
    }
}

/// The first and the last day of the stretch that ends with `end`. A week is the seven
/// days up to it. A month begins the day after the same day a month before, which makes
/// it the calendar's month when `end` is a month's last day. A year is twelve whole
/// months, the last of them the one `end` is in: its bars are months, and a month is not
/// cut in two.
pub fn period(span: Span, end: NaiveDate) -> (NaiveDate, NaiveDate) {
    match span {
        Span::Day => (end, end),
        Span::Week => (end.checked_sub_days(Days::new(6)).unwrap_or(end), end),
        Span::Month => {
            let first = end.succ_opt().and_then(|next| next.checked_sub_months(Months::new(1)));
            (first.unwrap_or(end), end)
        }
        Span::Year => {
            let month = end.with_day(1).unwrap_or(end);
            let first = month.checked_sub_months(Months::new(11)).unwrap_or(month);
            (first, month_end(month).unwrap_or(end))
        }
    }
}

/// The last day of the month that begins on `first`.
fn month_end(first: NaiveDate) -> Option<NaiveDate> {
    first.checked_add_months(Months::new(1))?.pred_opt()
}

/// The narrower stretch a bar of a chart of `span` is, with the day it ends with: a month
/// of a year, the week up to a day of a month, a day of a week. An hour of a day has
/// nothing narrower, and a bar with nothing rated has nothing to show. The month that is
/// not over ends after today: whoever shows it ends it with today.
pub fn inside(span: Span, bar: &Bar) -> Option<(Span, NaiveDate)> {
    bar.score?;
    let day = |text: &str| NaiveDate::parse_from_str(text, "%Y-%m-%d").ok();
    match span {
        Span::Day => None,
        Span::Week => Some((Span::Day, day(&bar.key)?)),
        Span::Month => Some((Span::Week, day(&bar.key)?)),
        Span::Year => Some((Span::Month, month_end(day(&format!("{}-01", bar.key))?)?)),
    }
}

/// The newest day up to `end` that has a rating. `days` are the oldest first.
pub fn rated_day(days: &[DayPoint], end: NaiveDate) -> Option<NaiveDate> {
    let end = end.format("%Y-%m-%d").to_string();
    let day = days.iter().rev().find(|day| day.score_words > 0 && day.date <= end)?;
    NaiveDate::parse_from_str(&day.date, "%Y-%m-%d").ok()
}

/// The day that ends the stretch `by` stretches after the one that ends with `end` (before
/// it when negative), never later than `today`. One step back ends the day before the
/// stretch begins, so that the stretches met going back lie end to end.
pub fn step(span: Span, end: NaiveDate, by: i32, today: NaiveDate) -> NaiveDate {
    let end = end.min(today);
    let size = by.unsigned_abs();
    let months = |from: NaiveDate, count: u32| match by >= 0 {
        true => from.checked_add_months(Months::new(count)),
        false => from.checked_sub_months(Months::new(count)),
    };
    let days = |count: u64| match by >= 0 {
        true => end.checked_add_days(Days::new(count)),
        false => end.checked_sub_days(Days::new(count)),
    };
    let moved = match span {
        Span::Day => days(u64::from(size)),
        Span::Week => days(7 * u64::from(size)),
        // Counted from the day after, as the month's first day is ([`period`]): a calendar
        // month is followed by a calendar month, whatever their lengths.
        Span::Month => end.succ_opt().and_then(|next| months(next, size)).and_then(|next| next.pred_opt()),
        Span::Year => months(end, size.saturating_mul(12)),
    };
    moved.unwrap_or(end).min(today)
}

/// The order a stretch's words are listed in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WordRank {
    /// The words to work on first: the ones that came out weak more often than a person's
    /// words usually do, which is what costs them most ([`crate::report::most_to_work_on`]).
    #[default]
    Weakest,
    /// The words whose share that came out right moved most since the stretch before,
    /// either way.
    Changed,
}

impl WordRank {
    pub const ALL: [WordRank; 2] = [WordRank::Weakest, WordRank::Changed];
}

/// The stretch the Summary opens on, by when it was last looked at: what has come since.
/// Someone who looks every morning opens on the day, and someone back after a week away
/// on the week, without choosing it.
pub fn span_since(last_look: Option<NaiveDate>, today: NaiveDate) -> Span {
    match last_look.map(|last| (today - last).num_days()) {
        None | Some(..=1) => Span::Day,
        Some(2..=7) => Span::Week,
        Some(8..=31) => Span::Month,
        Some(_) => Span::Year,
    }
}

/// A word is compared with the stretch before only when it was said this often in both:
/// once right and once weak is not a turn.
pub const ENOUGH: u32 = 3;

/// A word's speech in a stretch of days, and in the stretch before it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WordTrend {
    pub word: String,
    /// In the stretch: times said and counted, and times weak. Said at least once.
    pub said: u32,
    pub weak: u32,
    /// Each of those times, the oldest first ([`crate::history::turns`]).
    pub turns: Vec<bool>,
    /// The same counts in the stretch before.
    pub before_said: u32,
    pub before_weak: u32,
    /// Whether the word was practised on a day of the stretch.
    pub practised: bool,
}

impl WordTrend {
    /// The share of the times it was said in the stretch that it came out right.
    pub fn right(&self) -> f64 {
        f64::from(self.said - self.weak.min(self.said)) / f64::from(self.said.max(1))
    }

    /// The same in the stretch before, when there is [`ENOUGH`] on both sides to compare.
    pub fn before(&self) -> Option<f64> {
        (self.said >= ENOUGH && self.before_said >= ENOUGH)
            .then(|| f64::from(self.before_said - self.before_weak.min(self.before_said)) / f64::from(self.before_said))
    }

    /// How far the share that came out right moved since the stretch before.
    pub fn change(&self) -> Option<f64> {
        Some(self.right() - self.before()?)
    }
}

/// The words of a stretch, and the stretch as a whole.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Words {
    pub rank: WordRank,
    /// Every word of the history said in the stretch, in the order of `rank`.
    pub words: Vec<WordTrend>,
    /// All of the stretch's speech, the words no list has among it: the words that counted
    /// and how many a listener would accept. The same for the stretch before.
    pub counted: u32,
    pub accepted: u32,
    pub before_counted: u32,
    pub before_accepted: u32,
}

/// The words said in the stretch that ends with `end`, against the stretch before it. A
/// day is held against the seven days before it: one day is too few words to compare with
/// one other day. `words` and `days` are the history's ([`crate::history::Standing`]).
pub fn words(span: Span, end: NaiveDate, words: &[WordStanding], days: &[DayPoint], rank: WordRank) -> Words {
    let write = |day: NaiveDate| day.format("%Y-%m-%d").to_string();
    let (start, end) = period(span, end);
    let before = start.pred_opt().unwrap_or(start);
    let (earlier_start, earlier_end) = match span {
        Span::Day => period(Span::Week, before),
        _ => period(span, before),
    };
    let (first, last) = (write(start), write(end));
    let (earlier_first, earlier_last) = (write(earlier_start), write(earlier_end));

    let mut listed: Vec<WordTrend> = words
        .iter()
        .filter_map(|word| {
            let mut trend = WordTrend {
                word: word.word.clone(),
                said: 0,
                weak: 0,
                turns: Vec::new(),
                before_said: 0,
                before_weak: 0,
                practised: false,
            };
            for day in &word.days {
                if day.date >= first && day.date <= last {
                    trend.said += day.said;
                    trend.weak += day.weak;
                    trend.practised |= day.tries > 0;
                } else if day.date >= earlier_first && day.date <= earlier_last {
                    trend.before_said += day.said;
                    trend.before_weak += day.weak;
                }
            }
            trend.turns = turns(word.days.iter().filter(|day| day.date >= first && day.date <= last).map(|day| (day.said, day.weak)));
            (trend.said > 0).then_some(trend)
        })
        .collect();
    let (counted, accepted) = spoken(days, &first, &last);
    match rank {
        // As the report ranks a day's words: by the weak times that are a word's own, over
        // what the stretch's usual rate brings a word said as often.
        WordRank::Weakest => {
            let usual = match counted {
                0 => 0.0,
                counted => f64::from(counted - accepted.min(counted)) / f64::from(counted),
            };
            listed.sort_by(|a, b| report::most_to_work_on((a.weak, a.said), (b.weak, b.said), usual).then(a.word.cmp(&b.word)));
        }
        WordRank::Changed => listed.sort_by(most_changed),
    }

    let (before_counted, before_accepted) = spoken(days, &earlier_first, &earlier_last);
    Words { rank, words: listed, counted, accepted, before_counted, before_accepted }
}

/// The order of [`WordRank::Changed`]: the word that moved furthest first, and a word with
/// nothing to compare after every word that has. Of words alike in that, the one that came
/// out right least often is first, as the lists of words to work on have it.
fn most_changed(a: &WordTrend, b: &WordTrend) -> std::cmp::Ordering {
    let moved = |word: &WordTrend| word.change().map(f64::abs);
    match (moved(a), moved(b)) {
        (Some(a), Some(b)) => b.total_cmp(&a),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    }
    .then(a.right().total_cmp(&b.right()))
    .then(b.weak.cmp(&a.weak))
    .then(a.word.cmp(&b.word))
}

/// All the speech of the days `from..=to`, the words no list has among it: the words that
/// counted, and how many of them a listener would accept.
fn spoken(days: &[DayPoint], from: &str, to: &str) -> (u32, u32) {
    days.iter()
        .filter(|day| day.date.as_str() >= from && day.date.as_str() <= to)
        .filter_map(|day| day.spoken)
        .fold((0, 0), |(counted, accepted), (words, right)| (counted + words, accepted + right))
}

/// The words that came out weak on the day `date`, counted on that day alone and held
/// against nothing: the ones right least often first, and of two alike the one weak more
/// often. They are the history's (`words`), which has every word that was weak on a day and
/// has them when the recordings are gone, and the ones of the day's `report`, for a person
/// who keeps no history. The stretch as a whole is the day against the seven days before
/// it, as in [`words`].
pub fn day_words(date: &str, report: Option<&Report>, words: &[WordStanding], days: &[DayPoint]) -> Words {
    let write = |day: NaiveDate| day.format("%Y-%m-%d").to_string();
    let mut found: BTreeMap<&str, (u32, u32, bool)> = BTreeMap::new();
    for (word, day) in words.iter().flat_map(|word| word.days.iter().filter(|day| day.date == date).map(|day| (word.word.as_str(), day))) {
        found.insert(word, (day.said, day.weak, day.tries > 0));
    }
    // The newest words may not have come to the history yet, nor all of a word's times.
    for focus in report.filter(|report| report.date == date).iter().flat_map(|report| &report.focus) {
        let known = found.entry(&focus.word).or_default();
        if focus.said_today > known.0 {
            (known.0, known.1) = (focus.said_today, focus.weak_today);
        }
    }
    let mut listed: Vec<WordTrend> = found
        .into_iter()
        .filter(|(_, (_, weak, _))| *weak > 0)
        .map(|(word, (said, weak, practised))| WordTrend { word: word.to_owned(), said, weak, turns: turns([(said, weak)]), before_said: 0, before_weak: 0, practised })
        .collect();
    listed.sort_by(most_changed);
    let (counted, accepted) = spoken(days, date, date);
    let (before_counted, before_accepted) = match NaiveDate::parse_from_str(date, "%Y-%m-%d") {
        Ok(day) => spoken(days, &write(day - chrono::Duration::days(7)), &write(day - chrono::Duration::days(1))),
        Err(_) => (0, 0),
    };
    Words { rank: WordRank::Weakest, words: listed, counted, accepted, before_counted, before_accepted }
}

fn rated(sum: f64, words: u32) -> Option<f64> {
    (words > 0).then(|| sum / f64::from(words))
}

/// The stretch that ends with `end`. `days` are the days kept, the oldest first
/// ([`crate::history::Standing::days`]); `hours` are those of `end`, wanted for a day
/// alone ([`crate::history::hours`]).
pub fn trend(span: Span, end: NaiveDate, today: NaiveDate, days: &[DayPoint], hours: &[HourPoint]) -> Trend {
    let (start, end) = period(span, end);
    let write = |day: NaiveDate| day.format("%Y-%m-%d").to_string();
    let (first, last) = (write(start), write(end));
    let inside: Vec<&DayPoint> = days.iter().filter(|day| day.date >= first && day.date <= last).collect();
    let of = |date: &str| inside.iter().find(|day| day.date == date);

    let bars = match span {
        Span::Day => (0..24)
            .map(|hour| {
                let at = hours.iter().find(|point| point.hour == hour);
                Bar {
                    key: format!("{hour:02}"),
                    score: at.and_then(|point| rated(point.score_sum, point.score_words)),
                    words: at.map_or(0, |point| point.score_words),
                }
            })
            .collect(),
        Span::Week | Span::Month => start
            .iter_days()
            .take_while(|day| *day <= end)
            .map(|day| {
                let key = write(day);
                let at = of(&key);
                Bar { score: at.and_then(|day| day.score()), words: at.map_or(0, |day| day.score_words), key }
            })
            .collect(),
        Span::Year => (0..12)
            .filter_map(|month| start.checked_add_months(Months::new(month)))
            .map(|month| {
                let key = month.format("%Y-%m").to_string();
                let (sum, words) = inside
                    .iter()
                    .filter(|day| day.date.starts_with(&key))
                    .fold((0.0, 0), |(sum, words), day| (sum + day.score_sum, words + day.score_words));
                Bar { key, score: rated(sum, words), words }
            })
            .collect(),
    };
    let (sum, words) = inside.iter().fold((0.0, 0), |(sum, words), day| (sum + day.score_sum, words + day.score_words));
    let before = start.pred_opt().and_then(|end| {
        let (start, end) = period(span, end);
        let (first, last) = (write(start), write(end));
        let (sum, words) = days.iter().filter(|day| day.date >= first && day.date <= last).fold((0.0, 0), |(sum, words), day| (sum + day.score_sum, words + day.score_words));
        rated(sum, words).filter(|_| words >= ENOUGH_TO_GRADE)
    });
    let latest = rated_day(days, today).filter(|day| period(span, *day) != (start, end));
    Trend {
        span,
        bars,
        average: rated(sum, words),
        before,
        words,
        days: inside.iter().filter(|day| day.score_words > 0).count() as u32,
        earlier: days.iter().any(|day| day.score_words > 0 && day.date < first),
        later: days.iter().any(|day| day.score_words > 0 && day.date > last),
        latest: latest.map(write),
        start: first,
        end: last,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_summary_opens_on_what_has_come_since_the_last_look() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 15).unwrap();
        let ago = |days: i64| Some(today - chrono::Duration::days(days));
        // A first look, one the same day and one the day before: the day.
        assert_eq!(span_since(None, today), Span::Day);
        assert_eq!((span_since(ago(0), today), span_since(ago(1), today)), (Span::Day, Span::Day));
        assert_eq!((span_since(ago(2), today), span_since(ago(7), today)), (Span::Week, Span::Week));
        assert_eq!((span_since(ago(8), today), span_since(ago(31), today)), (Span::Month, Span::Month));
        assert_eq!(span_since(ago(32), today), Span::Year);
        // A clock set back since the last look is no reason for a longer stretch.
        assert_eq!(span_since(ago(-3), today), Span::Day);
    }

    #[test]
    fn a_bar_is_the_stretch_one_step_narrower() {
        let bar = |key: &str, score| Bar { key: key.into(), score, words: 10 };
        let day = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).expect("a date");
        assert_eq!(inside(Span::Year, &bar("2026-12", Some(0.8))), Some((Span::Month, day(2026, 12, 31))));
        assert_eq!(inside(Span::Year, &bar("2028-02", Some(0.8))), Some((Span::Month, day(2028, 2, 29))));
        assert_eq!(inside(Span::Month, &bar("2026-12-09", Some(0.8))), Some((Span::Week, day(2026, 12, 9))));
        assert_eq!(inside(Span::Week, &bar("2026-12-09", Some(0.8))), Some((Span::Day, day(2026, 12, 9))));
        // An hour has nothing inside it, and a day nothing was rated on has nothing to show.
        assert_eq!(inside(Span::Day, &bar("09", Some(0.8))), None);
        assert_eq!(inside(Span::Week, &bar("2026-12-10", None)), None);
    }

    fn date(text: &str) -> NaiveDate {
        NaiveDate::parse_from_str(text, "%Y-%m-%d").unwrap()
    }

    fn day(text: &str, score: f64, words: u32) -> DayPoint {
        DayPoint {
            date: text.into(),
            spoken: None,
            score_sum: score * f64::from(words),
            score_words: words,
        }
    }

    fn days() -> Vec<DayPoint> {
        vec![
            day("2026-11-30", 0.70, 100),
            day("2026-12-07", 0.80, 100),
            day("2026-12-08", 0.90, 300),
            day("2026-12-09", 0.0, 0),
            day("2026-12-10", 0.60, 100),
        ]
    }

    #[test]
    fn a_stretch_is_counted_back_from_its_last_day_and_not_cut_by_the_calendar() {
        // A Monday: the week is the seven days up to it, and not the week that began on it.
        assert_eq!(period(Span::Week, date("2026-12-14")), (date("2026-12-08"), date("2026-12-14")));
        assert_eq!(period(Span::Month, date("2026-12-14")), (date("2026-11-15"), date("2026-12-14")));
        assert_eq!(period(Span::Month, date("2026-03-30")), (date("2026-02-28"), date("2026-03-30")));
        // Up to a month's last day it is the calendar's month, whatever the month before had.
        assert_eq!(period(Span::Month, date("2026-11-30")), (date("2026-11-01"), date("2026-11-30")));
        assert_eq!(period(Span::Month, date("2028-02-29")), (date("2028-02-01"), date("2028-02-29")));
        // Twelve whole months, the last of them the one the day is in.
        assert_eq!(period(Span::Year, date("2026-12-09")), (date("2026-01-01"), date("2026-12-31")));
        assert_eq!(period(Span::Year, date("2027-01-02")), (date("2026-02-01"), date("2027-01-31")));
        assert_eq!(period(Span::Day, date("2026-12-09")), (date("2026-12-09"), date("2026-12-09")));
    }

    #[test]
    fn a_rating_of_few_words_is_shown_and_neither_graded_nor_held_against() {
        let hours = [HourPoint { hour: 9, score_sum: 37.5, score_words: 50 }, HourPoint { hour: 14, score_sum: 18.06, score_words: 21 }];
        let days = [day("2026-12-08", 0.90, 49), day("2026-12-09", 0.80, 71)];
        let of = |end: &str, hours: &[HourPoint]| trend(Span::Day, date(end), date("2026-12-09"), &days, hours);
        let shown = of("2026-12-09", &hours);
        assert_eq!((shown.bars[9].is_thin(), shown.bars[14].is_thin()), (false, true));
        assert!(shown.bars[14].score.is_some(), "its rating is still there to see");
        assert!(!shown.bars[3].is_thin(), "an hour with nothing rated has nothing to grade");
        assert!(!shown.is_thin());
        assert_eq!(shown.before, None, "the day before had 49 words");
        assert!(of("2026-12-08", &[]).is_thin());
    }

    #[test]
    fn a_week_has_a_bar_for_each_day_and_its_average_weighs_every_word_alike() {
        let week = trend(Span::Week, date("2026-12-10"), date("2026-12-10"), &days(), &[]);
        assert_eq!((week.start.as_str(), week.end.as_str()), ("2026-12-04", "2026-12-10"));
        let scores: Vec<Option<i64>> = week.bars.iter().map(|bar| bar.score.map(|score| (score * 100.0).round() as i64)).collect();
        assert_eq!(scores, [None, None, None, Some(80), Some(90), None, Some(60)], "a day with nothing rated has no bar");
        // (80 + 270 + 60) / 500: the long day counts for more than the short ones.
        assert!((week.average.unwrap() - 0.82).abs() < 1e-9);
        assert_eq!((week.words, week.days), (500, 3));
        assert!(week.earlier, "the week before has a day");
        assert!(!week.later, "it ends today");
        assert!(trend(Span::Week, date("2026-12-09"), date("2026-12-10"), &days(), &[]).later, "the 10th is rated and comes after it");
        assert!(!trend(Span::Week, date("2026-12-10"), date("2026-12-12"), &days(), &[]).later, "what comes after it has no rating yet");
    }

    #[test]
    fn the_way_to_the_latest_is_offered_wherever_the_newest_rated_day_does_not_end_the_stretch() {
        // Rated last on the 10th, and today is the 12th: the two days since wait for a run.
        let today = date("2026-12-12");
        let latest = |span, end: &str| trend(span, date(end), today, &days(), &[]).latest;
        let tenth = Some("2026-12-10".to_owned());
        assert_eq!(latest(Span::Day, "2026-12-10"), None, "it is the one shown");
        assert_eq!(latest(Span::Day, "2026-12-09"), tenth, "from a day before it");
        assert_eq!(latest(Span::Day, "2026-12-12"), tenth, "and from an empty day after it");
        assert_eq!((latest(Span::Week, "2026-12-10"), latest(Span::Week, "2026-12-03")), (None, tenth.clone()));
        assert_eq!((latest(Span::Month, "2026-12-10"), latest(Span::Month, "2026-11-30")), (None, tenth.clone()));
        // A year is whole months: any day of the newest one's month ends the same year.
        assert_eq!((latest(Span::Year, "2026-12-02"), latest(Span::Year, "2026-11-30")), (None, tenth));
        assert_eq!(trend(Span::Day, date("2026-12-09"), today, &[], &[]).latest, None, "nothing was ever rated");

        assert_eq!(rated_day(&days(), date("2026-12-09")), Some(date("2026-12-08")), "a day with nothing rated is passed over");
        assert_eq!(rated_day(&days(), date("2026-11-29")), None);
    }

    #[test]
    fn a_year_has_a_bar_for_each_month() {
        let year = trend(Span::Year, date("2026-12-09"), date("2026-12-10"), &days(), &[]);
        assert_eq!(year.bars.len(), 12);
        assert_eq!(year.bars[10].key, "2026-11");
        assert!((year.bars[10].score.unwrap() - 0.70).abs() < 1e-9);
        assert!((year.bars[11].score.unwrap() - 0.82).abs() < 1e-9);
        assert_eq!(year.bars[0].score, None);
        assert!(!year.earlier && !year.later);
        // In January the year still has twelve months, and last year's are among them.
        let turned = trend(Span::Year, date("2027-01-02"), date("2027-01-02"), &days(), &[]);
        let keys: Vec<&str> = turned.bars.iter().map(|bar| bar.key.as_str()).collect();
        assert_eq!((keys.len(), keys[0], keys[9], keys[11]), (12, "2026-02", "2026-11", "2027-01"));
        assert!((turned.bars[10].score.unwrap() - 0.82).abs() < 1e-9 && turned.bars[11].score.is_none());
        assert!(!turned.later);

        let month = trend(Span::Month, date("2026-11-30"), date("2026-12-10"), &days(), &[]);
        assert_eq!((month.bars.len(), month.days), (30, 1));
        assert!(month.later && !month.earlier);
        let newest = trend(Span::Month, date("2026-12-10"), date("2026-12-10"), &days(), &[]);
        assert_eq!((newest.start.as_str(), newest.bars.len(), newest.days), ("2026-11-11", 30, 4), "ten days into December, a month of days");
    }

    #[test]
    fn a_day_is_laid_out_by_the_hour_and_keeps_its_rating_when_its_hours_are_gone() {
        let hours = [
            HourPoint { hour: 9, score_sum: 90.0, score_words: 100 },
            HourPoint { hour: 21, score_sum: 140.0, score_words: 200 },
        ];
        let kept = trend(Span::Day, date("2026-12-08"), date("2026-12-10"), &days(), &hours);
        assert_eq!(kept.bars.len(), 24);
        assert_eq!((kept.bars[9].key.as_str(), kept.bars[9].score, kept.bars[9].words), ("09", Some(0.9), 100));
        assert!((kept.bars[21].score.unwrap() - 0.7).abs() < 1e-9);
        assert_eq!(kept.bars[10].score, None);
        assert!((kept.average.unwrap() - 0.9).abs() < 1e-9, "the day's own rating, which stays");

        let gone = trend(Span::Day, date("2026-11-30"), date("2026-12-10"), &days(), &[]);
        assert!(gone.bars.iter().all(|bar| bar.score.is_none()));
        assert!((gone.average.unwrap() - 0.7).abs() < 1e-9);
    }

    #[test]
    fn a_step_moves_a_whole_stretch_and_never_past_today() {
        let today = date("2026-12-10");
        assert_eq!(step(Span::Week, date("2026-12-09"), -1, today), date("2026-12-02"));
        assert_eq!(step(Span::Year, date("2026-12-09"), -1, today), date("2025-12-09"));
        assert_eq!(step(Span::Day, date("2026-12-09"), 1, today), today);
        assert_eq!(step(Span::Week, date("2026-12-09"), 1, today), today, "not past today");
        // The stretch before ends the day before this one begins.
        for span in [Span::Week, Span::Month, Span::Year] {
            for end in ["2026-12-10", "2026-03-30", "2026-03-31", "2026-02-28"] {
                let before = step(span, date(end), -1, today);
                assert_eq!(Some(period(span, before).1), period(span, date(end)).0.pred_opt(), "{span:?} up to {end}");
            }
        }
        // A calendar month is followed by one and comes after one, whatever their lengths.
        assert_eq!(step(Span::Month, date("2026-03-31"), -1, today), date("2026-02-28"));
        assert_eq!(step(Span::Month, date("2026-02-28"), 1, today), date("2026-03-31"));
        // A stretch said to end after today ends today, and is stepped from there.
        assert_eq!(step(Span::Week, date("2026-12-31"), -1, today), date("2026-12-03"));
        // Further than the calendar goes: the day stays where it is.
        assert_eq!(step(Span::Year, date("2026-12-09"), i32::MIN, today), date("2026-12-09"));
    }

    fn word(name: &str, days: &[(&str, u32, u32, u32)]) -> WordStanding {
        let days: Vec<crate::history::WordDay> = days
            .iter()
            .map(|&(date, said, weak, tries)| crate::history::WordDay {
                date: date.into(),
                scoring: crate::Scoring::default(),
                word: name.into(),
                said,
                weak,
                tries,
                rating_sum: 0.9 * f64::from(tries),
                best: (tries > 0).then_some(0.9),
                last: (tries > 0).then_some(0.9),
            })
            .collect();
        crate::history::standing(crate::Scoring::default(), &days, &[], "2026-12-10").words.remove(0)
    }

    #[test]
    fn a_stretchs_words_are_measured_by_speech_alone_against_the_stretch_before() {
        let history = [
            // Weak most often, and better than the week before.
            word("kind", &[("2026-12-01", 10, 6, 0), ("2026-12-08", 9, 3, 2)]),
            // Worse, and never practised: it is listed all the same.
            word("like", &[("2026-12-02", 20, 2, 0), ("2026-12-09", 10, 2, 0)]),
            // Too little before it to say which way it went.
            word("settings", &[("2026-12-02", 1, 1, 0), ("2026-12-09", 4, 3, 0)]),
            // Practised this week and not said: practice alone is not on the list.
            word("thorough", &[("2026-12-01", 3, 3, 0), ("2026-12-08", 0, 0, 5)]),
        ];
        let mut spoken = days();
        spoken[0].spoken = Some((200, 170));
        spoken[2].spoken = Some((300, 270));
        // The seven days up to the 9th, against the seven up to the 2nd.
        let week = |rank| words(Span::Week, date("2026-12-09"), &history, &spoken, rank);

        let weakest = week(WordRank::Weakest);
        let names = |listed: &Words| listed.words.iter().map(|word| word.word.clone()).collect::<Vec<_>>();
        assert_eq!(names(&weakest), ["settings", "kind", "like"], "by the times weak; of two as often weak, the one said less");
        let kind = &weakest.words[1];
        assert_eq!((kind.said, kind.weak, kind.before_said, kind.before_weak, kind.practised), (9, 3, 10, 6, true));
        assert!((kind.right() - 6.0 / 9.0).abs() < 1e-9 && (kind.before().unwrap() - 0.4).abs() < 1e-9);
        assert!(kind.change().unwrap() > 0.26);
        let settings = &weakest.words[0];
        assert_eq!((settings.right(), settings.before(), settings.practised), (0.25, None, false), "said once before: nothing to compare");
        assert_eq!((weakest.counted, weakest.accepted, weakest.before_counted, weakest.before_accepted), (300, 270, 200, 170));

        assert_eq!(names(&week(WordRank::Changed)), ["kind", "like", "settings"], "the furthest moved first, either way");

        // A day against the seven days before it, and a stretch nothing was said in.
        let day = words(Span::Day, date("2026-12-09"), &history, &spoken, WordRank::Weakest);
        assert_eq!(names(&day), ["settings", "like"]);
        assert!(day.words[1].before().is_some(), "held against the seven days before, where it was said, and not the one day, where it was not");
        let empty = words(Span::Week, date("2026-11-18"), &history, &spoken, WordRank::Weakest);
        assert!(empty.words.is_empty() && empty.counted == 0);
    }

    #[test]
    fn a_span_is_kept_in_the_settings_by_its_name() {
        assert_eq!(serde_json::to_string(&Span::Month).unwrap(), "\"month\"");
        assert_eq!(serde_json::from_str::<Span>("\"day\"").unwrap(), Span::Day);
    }
}
