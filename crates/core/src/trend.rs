//! How a person's speech was said, over time: the day's rating ([`DayPoint::score`]) laid
//! out by the hours of a day, the days of a week or a month, or the months of a year.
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
//! A day's own page lists other words ([`day_words`]): the ones its report puts forward,
//! in the report's order and by the report's week of evidence, so that the page and any
//! list of the day's words beside it are one list.

use chrono::{Datelike, Days, Months, NaiveDate, Weekday};
use serde::{Deserialize, Serialize};

use crate::history::{DayPoint, HourPoint, WordStanding};
use crate::report::{self, Report};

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

/// The narrower stretch a bar of a chart of `span` is: a month of a year, the week a day of
/// a month is in, a day of a week, each with a day in it. An hour of a day has nothing
/// narrower, and a bar with nothing rated has nothing to show.
pub fn inside(span: Span, bar: &Bar) -> Option<(Span, NaiveDate)> {
    bar.score?;
    let day = |text: &str| NaiveDate::parse_from_str(text, "%Y-%m-%d").ok();
    match span {
        Span::Day => None,
        Span::Week => Some((Span::Day, day(&bar.key)?)),
        Span::Month => Some((Span::Week, day(&bar.key)?)),
        Span::Year => Some((Span::Month, day(&format!("{}-01", bar.key))?)),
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

/// The order a stretch's words are listed in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WordRank {
    /// The words that came out weak most often first: what costs a person most. Of two as
    /// often weak, the one said less, which came out weak more of the time.
    #[default]
    Weakest,
    /// The words whose share that came out right moved most since the stretch before,
    /// either way.
    Changed,
}

impl WordRank {
    pub const ALL: [WordRank; 2] = [WordRank::Weakest, WordRank::Changed];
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
    /// The same in the stretch before.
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

/// The words said in the stretch `anchor` is in, against the stretch before it. A day is
/// held against the seven days before it: one day is too few words to compare with one
/// other day. `words` and `days` are the history's ([`crate::history::Standing`]).
pub fn words(
    span: Span,
    anchor: NaiveDate,
    today: NaiveDate,
    words: &[WordStanding],
    days: &[DayPoint],
    week_start: Weekday,
    rank: WordRank,
) -> Words {
    let write = |day: NaiveDate| day.format("%Y-%m-%d").to_string();
    let (start, end) = period(span, anchor, week_start);
    let (earlier_start, earlier_end) = match span {
        Span::Day => (start - chrono::Duration::days(7), start - chrono::Duration::days(1)),
        _ => period(span, step(span, start, -1, today), week_start),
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
            (trend.said > 0).then_some(trend)
        })
        .collect();
    match rank {
        WordRank::Weakest => listed.sort_by(|a, b| b.weak.cmp(&a.weak).then(a.said.cmp(&b.said)).then(a.word.cmp(&b.word))),
        WordRank::Changed => listed.sort_by(most_changed),
    }

    let (counted, accepted) = spoken(days, &first, &last);
    let (before_counted, before_accepted) = spoken(days, &earlier_first, &earlier_last);
    Words { rank, words: listed, counted, accepted, before_counted, before_accepted }
}

/// The order of [`WordRank::Changed`]: the word that moved furthest first, and a word with
/// nothing to compare after every word that has.
fn most_changed(a: &WordTrend, b: &WordTrend) -> std::cmp::Ordering {
    let moved = |word: &WordTrend| word.change().map(f64::abs);
    match (moved(a), moved(b)) {
        (Some(a), Some(b)) => b.total_cmp(&a),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    }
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

/// The words of a day's page: the ones `report` puts forward, which came out weak on its
/// day. Each is counted as the report counts it, over the week of evidence up to the day,
/// against the week before that, which the history has (`words`; a word it does not
/// follow has nothing to compare). Weakest first is the report's own order, kept as it is:
/// one day is too little to rank a word by, and a second order beside the report's would
/// be another list of the same words. The stretch as a whole is the day against the seven
/// days before it, as in [`words`].
pub fn day_words(report: &Report, words: &[WordStanding], days: &[DayPoint], rank: WordRank) -> Words {
    let write = |day: NaiveDate| day.format("%Y-%m-%d").to_string();
    let parse = |date: &str| NaiveDate::parse_from_str(date, "%Y-%m-%d").ok();
    let first = report::window_start(&report.date);
    // The week before the week of evidence.
    let earlier = parse(&first).map(|start| (write(start - chrono::Duration::days(7)), write(start - chrono::Duration::days(1))));
    let mut listed: Vec<WordTrend> = report
        .focus
        .iter()
        .map(|focus| {
            let mut trend = WordTrend {
                word: focus.word.clone(),
                said: focus.said,
                weak: focus.weak,
                before_said: 0,
                before_weak: 0,
                practised: false,
            };
            for day in words.iter().filter(|kept| kept.word == focus.word).flat_map(|kept| &kept.days) {
                if day.date >= first && day.date <= report.date {
                    trend.practised |= day.tries > 0;
                } else if earlier.as_ref().is_some_and(|(from, to)| day.date >= *from && day.date <= *to) {
                    trend.before_said += day.said;
                    trend.before_weak += day.weak;
                }
            }
            trend
        })
        .collect();
    if rank == WordRank::Changed {
        listed.sort_by(most_changed);
    }
    let (counted, accepted) = spoken(days, &report.date, &report.date);
    let (before_counted, before_accepted) = match parse(&report.date) {
        Some(day) => spoken(days, &write(day - chrono::Duration::days(7)), &write(day - chrono::Duration::days(1))),
        None => (0, 0),
    };
    Words { rank, words: listed, counted, accepted, before_counted, before_accepted }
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

    #[test]
    fn a_bar_is_the_stretch_one_step_narrower() {
        let bar = |key: &str, score| Bar { key: key.into(), score, words: 10 };
        let day = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).expect("a date");
        assert_eq!(inside(Span::Year, &bar("2026-12", Some(0.8))), Some((Span::Month, day(2026, 12, 1))));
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
            word("settings", &[("2026-12-03", 1, 1, 0), ("2026-12-09", 4, 3, 0)]),
            // Practised this week and not said: practice alone is not on the list.
            word("thorough", &[("2026-12-01", 3, 3, 0), ("2026-12-08", 0, 0, 5)]),
        ];
        let mut spoken = days();
        spoken[0].spoken = Some((200, 170));
        spoken[2].spoken = Some((300, 270));
        let week = |rank| words(Span::Week, date("2026-12-09"), date("2026-12-10"), &history, &spoken, Weekday::Mon, rank);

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
        let day = words(Span::Day, date("2026-12-09"), date("2026-12-10"), &history, &spoken, Weekday::Mon, WordRank::Weakest);
        assert_eq!(names(&day), ["settings", "like"]);
        assert!(day.words[1].before().is_some(), "held against the seven days before, where it was said, and not the one day, where it was not");
        let empty = words(Span::Week, date("2026-11-18"), date("2026-12-10"), &history, &spoken, Weekday::Mon, WordRank::Weakest);
        assert!(empty.words.is_empty() && empty.counted == 0);
    }

    #[test]
    fn a_span_is_kept_in_the_settings_by_its_name() {
        assert_eq!(serde_json::to_string(&Span::Month).unwrap(), "\"month\"");
        assert_eq!(serde_json::from_str::<Span>("\"day\"").unwrap(), Span::Day);
    }
}
