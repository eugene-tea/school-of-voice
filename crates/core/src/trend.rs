//! How a person's speech was said, over time: the day's rating ([`DayPoint::score`]) laid
//! out by the hours of a day, the days of a week or a month, or the months of a year.
//!
//! This is the number to watch for years, so it is made of what stays: a day's rating is
//! part of the history and is never purged. The hours of a day are made of its clips'
//! ratings and go with the clips; a day older than the retention still has its rating and
//! no hours. A UI words the bars and draws them; nothing is decided there.

use chrono::{Datelike, Days, Months, NaiveDate, Weekday};
use serde::{Deserialize, Serialize};

use crate::history::{DayPoint, HourPoint};

/// How much time a chart of speech holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Span {
    /// One day, by the hour.
    Day,
    /// A week, by the day.
    #[default]
    Week,
    /// A calendar month, by the day.
    Month,
    /// A calendar year, by the month.
    Year,
}

impl Span {
    pub const ALL: [Span; 4] = [Span::Day, Span::Week, Span::Month, Span::Year];
}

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
    pub words: u32,
    /// How many days of the stretch have a rating.
    pub days: u32,
    /// Whether there is anything to see before this stretch, and whether a later stretch
    /// has begun.
    pub earlier: bool,
    pub later: bool,
}

/// The first and the last day of the stretch `anchor` is in.
pub fn period(span: Span, anchor: NaiveDate, week_start: Weekday) -> (NaiveDate, NaiveDate) {
    match span {
        Span::Day => (anchor, anchor),
        Span::Week => {
            let first = anchor - Days::new(u64::from(anchor.weekday().days_since(week_start)));
            (first, first + Days::new(6))
        }
        Span::Month => {
            let first = anchor.with_day(1).unwrap_or(anchor);
            let last = (first + Months::new(1)).pred_opt().unwrap_or(first);
            (first, last)
        }
        Span::Year => {
            let first = NaiveDate::from_ymd_opt(anchor.year(), 1, 1).unwrap_or(anchor);
            let last = NaiveDate::from_ymd_opt(anchor.year(), 12, 31).unwrap_or(anchor);
            (first, last)
        }
    }
}

/// A day in the stretch `by` stretches after the one `anchor` is in (before it when
/// negative), never later than `today`.
pub fn step(span: Span, anchor: NaiveDate, by: i32, today: NaiveDate) -> NaiveDate {
    let size = by.unsigned_abs();
    let moved = match (span, by >= 0) {
        (Span::Day, true) => anchor.checked_add_days(Days::new(u64::from(size))),
        (Span::Day, false) => anchor.checked_sub_days(Days::new(u64::from(size))),
        (Span::Week, true) => anchor.checked_add_days(Days::new(7 * u64::from(size))),
        (Span::Week, false) => anchor.checked_sub_days(Days::new(7 * u64::from(size))),
        (Span::Month, true) => anchor.checked_add_months(Months::new(size)),
        (Span::Month, false) => anchor.checked_sub_months(Months::new(size)),
        (Span::Year, true) => anchor.checked_add_months(Months::new(size.saturating_mul(12))),
        (Span::Year, false) => anchor.checked_sub_months(Months::new(size.saturating_mul(12))),
    };
    moved.unwrap_or(anchor).min(today)
}

fn rated(sum: f64, words: u32) -> Option<f64> {
    (words > 0).then(|| sum / f64::from(words))
}

/// The stretch `anchor` is in. `days` are the days kept, the oldest first
/// ([`crate::history::Standing::days`]); `hours` are those of `anchor`, wanted for a day
/// alone ([`crate::history::hours`]).
pub fn trend(span: Span, anchor: NaiveDate, today: NaiveDate, days: &[DayPoint], hours: &[HourPoint], week_start: Weekday) -> Trend {
    let (start, end) = period(span, anchor, week_start);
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
        Span::Year => (1..=12)
            .map(|month| {
                let key = format!("{:04}-{month:02}", start.year());
                let (sum, words) = inside
                    .iter()
                    .filter(|day| day.date.starts_with(&key))
                    .fold((0.0, 0), |(sum, words), day| (sum + day.score_sum, words + day.score_words));
                Bar { key, score: rated(sum, words), words }
            })
            .collect(),
    };
    let (sum, words) = inside.iter().fold((0.0, 0), |(sum, words), day| (sum + day.score_sum, words + day.score_words));
    Trend {
        span,
        bars,
        average: rated(sum, words),
        words,
        days: inside.iter().filter(|day| day.score_words > 0).count() as u32,
        earlier: days.iter().any(|day| day.score_words > 0 && day.date < first),
        later: end < today,
        start: first,
        end: last,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(text: &str) -> NaiveDate {
        NaiveDate::parse_from_str(text, "%Y-%m-%d").unwrap()
    }

    fn day(text: &str, score: f64, words: u32) -> DayPoint {
        DayPoint {
            date: text.into(),
            tries: 0,
            words_tried: 0,
            rating: None,
            spoken: None,
            score_sum: score * f64::from(words),
            score_words: words,
            goal_met: false,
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
    fn a_week_is_seven_days_from_the_day_weeks_begin_on() {
        assert_eq!(period(Span::Week, date("2026-12-09"), Weekday::Mon), (date("2026-12-07"), date("2026-12-13")));
        assert_eq!(period(Span::Week, date("2026-12-09"), Weekday::Sun), (date("2026-12-06"), date("2026-12-12")));
        assert_eq!(period(Span::Week, date("2026-12-06"), Weekday::Sun), (date("2026-12-06"), date("2026-12-12")));
        assert_eq!(period(Span::Month, date("2028-02-10"), Weekday::Mon), (date("2028-02-01"), date("2028-02-29")));
        assert_eq!(period(Span::Year, date("2026-12-09"), Weekday::Mon), (date("2026-01-01"), date("2026-12-31")));
    }

    #[test]
    fn a_week_has_a_bar_for_each_day_and_its_average_weighs_every_word_alike() {
        let week = trend(Span::Week, date("2026-12-09"), date("2026-12-10"), &days(), &[], Weekday::Mon);
        assert_eq!((week.start.as_str(), week.end.as_str()), ("2026-12-07", "2026-12-13"));
        let scores: Vec<Option<i64>> = week.bars.iter().map(|bar| bar.score.map(|score| (score * 100.0).round() as i64)).collect();
        assert_eq!(scores, [Some(80), Some(90), None, Some(60), None, None, None], "a day with nothing rated has no bar");
        // (80 + 270 + 60) / 500: the long day counts for more than the short ones.
        assert!((week.average.unwrap() - 0.82).abs() < 1e-9);
        assert_eq!((week.words, week.days), (500, 3));
        assert!(week.earlier, "the week before has a day");
        assert!(!week.later, "today is in this week");
    }

    #[test]
    fn a_year_has_a_bar_for_each_month() {
        let year = trend(Span::Year, date("2026-12-09"), date("2026-12-10"), &days(), &[], Weekday::Mon);
        assert_eq!(year.bars.len(), 12);
        assert_eq!(year.bars[10].key, "2026-11");
        assert!((year.bars[10].score.unwrap() - 0.70).abs() < 1e-9);
        assert!((year.bars[11].score.unwrap() - 0.82).abs() < 1e-9);
        assert_eq!(year.bars[0].score, None);
        assert!(!year.earlier && !year.later);
        let month = trend(Span::Month, date("2026-11-15"), date("2026-12-10"), &days(), &[], Weekday::Mon);
        assert_eq!((month.bars.len(), month.days), (30, 1));
        assert!(month.later && !month.earlier);
    }

    #[test]
    fn a_day_is_laid_out_by_the_hour_and_keeps_its_rating_when_its_hours_are_gone() {
        let hours = [
            HourPoint { hour: 9, score_sum: 90.0, score_words: 100 },
            HourPoint { hour: 21, score_sum: 140.0, score_words: 200 },
        ];
        let kept = trend(Span::Day, date("2026-12-08"), date("2026-12-10"), &days(), &hours, Weekday::Mon);
        assert_eq!(kept.bars.len(), 24);
        assert_eq!((kept.bars[9].key.as_str(), kept.bars[9].score, kept.bars[9].words), ("09", Some(0.9), 100));
        assert!((kept.bars[21].score.unwrap() - 0.7).abs() < 1e-9);
        assert_eq!(kept.bars[10].score, None);
        assert!((kept.average.unwrap() - 0.9).abs() < 1e-9, "the day's own rating, which stays");

        let gone = trend(Span::Day, date("2026-11-30"), date("2026-12-10"), &days(), &[], Weekday::Mon);
        assert!(gone.bars.iter().all(|bar| bar.score.is_none()));
        assert!((gone.average.unwrap() - 0.7).abs() < 1e-9);
    }

    #[test]
    fn a_step_moves_a_whole_stretch_and_never_past_today() {
        let today = date("2026-12-10");
        assert_eq!(step(Span::Week, date("2026-12-09"), -1, today), date("2026-12-02"));
        assert_eq!(step(Span::Month, date("2026-03-31"), -1, today), date("2026-02-28"));
        assert_eq!(step(Span::Year, date("2026-12-09"), -1, today), date("2025-12-09"));
        assert_eq!(step(Span::Day, date("2026-12-09"), 1, today), today);
        assert_eq!(step(Span::Week, date("2026-12-09"), 1, today), today, "not into a week that has not begun");
        // Further than the calendar goes: the day stays where it is.
        assert_eq!(step(Span::Year, date("2026-12-09"), i32::MIN, today), date("2026-12-09"));
    }

    #[test]
    fn a_span_is_kept_in_the_settings_by_its_name() {
        assert_eq!(serde_json::to_string(&Span::Month).unwrap(), "\"month\"");
        assert_eq!(serde_json::from_str::<Span>("\"day\"").unwrap(), Span::Day);
    }
}
