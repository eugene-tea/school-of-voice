//! The history: what stays of a person's words after their week, and what it says.
//!
//! Everything else about a day's speech goes with the retention, a week unless a person
//! chose otherwise. Getting better at a word takes longer than that, so three things are
//! kept until the person clears them, as numbers only (no audio, no sentence, no app, no
//! time of day):
//!
//! - **a word on a day** (`word_days`): how often it was said in that day's speech and how
//!   often it came out weak, and how its practice went (the tries, their average rating,
//!   the best, the last). Only for words that gave trouble or were practised; a word that
//!   never did either is never listed. Only while the person keeps a history.
//! - **a day's speech** (`day_totals`): the words that counted and how many of them a
//!   listener would accept. It names no word.
//! - the averages by sound, which the report keeps (`progress_stats`).
//!
//! A person can also **bookmark** a word. A bookmarked word is theirs to list and to take
//! off the list, and is followed from then on whether or not it gives trouble.
//!
//! Two measures run side by side and are never mixed. **Speech** is what the nightly run
//! found: weak 2 of 5 times. **Practice** is the engine's rating of a try, on its raters'
//! scale. A day's practice of a word is the average of that day's tries, so one lucky try
//! does not make a day.
//!
//! From those rows comes where a person stands ([`Standing`]): each word's stage, the days
//! as points for a chart, the run of days on which the goal was met, and the words to
//! practise next (the slipping, then those in the works that were left alone longest, then
//! those never started that came out weak more than once). The stages, in plain rules:
//!
//! - **to start**: weak in speech, never practised;
//! - **learning**: practised, and none of the below;
//! - **improving**: the last day's practice is better than the days before it (the average
//!   of up to [`BEFORE`] of them, so that one odd day is not a turn) by more than the
//!   engine's own wobble ([`MARGIN`]), or the word came out right in speech after practice
//!   where it was weak before;
//! - **slipping**: the last day's practice is worse than the days before it by more than
//!   the wobble, or the word was clean in practice and came out weak in speech afterwards;
//! - **mastered**: clean in practice on the last two days it was practised, and not weak in
//!   speech since.
//!
//! Each engine has its own history: their ratings are on different scales. [`load`] shows
//! the chosen engine's, or while it has none another's, under that engine's name.
//!
//! A copy of the history can be kept as one file in a folder that something else keeps
//! safe (iCloud Drive on a Mac): [`sync`] takes in what the file has and the database has
//! not, and writes the file again. The app makes no connection for it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use chrono::NaiveDate;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::db::WordRow;
use crate::engine::ScorerKind;
use crate::{Db, IoContext, Result, Settings, UnixMillis, report};

/// A difference between two days' practice smaller than this says nothing: an engine rates
/// the same recording of a word a little differently in another sentence of silence.
pub const MARGIN: f64 = 0.03;
/// The last day of practice is measured against this many practised days before it.
pub const BEFORE: usize = 5;
/// A word never practised is put forward once it came out weak this often.
pub const TO_START_WEAK: u32 = 2;
/// How many words are put forward to practise next.
pub const NEXT: usize = 10;
/// The file a copy of the history is kept in.
pub const COPY_FILE: &str = "history.json";
const COPY_FORMAT: u32 = 1;

/// A word on a day, by one engine.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WordDay {
    pub date: String,
    pub engine: String,
    pub word: String,
    /// In the day's speech: times said and counted, and times weak.
    pub said: u32,
    pub weak: u32,
    /// In the day's practice.
    pub tries: u32,
    pub rating_sum: f64,
    pub best: Option<f64>,
    pub last: Option<f64>,
}

impl WordDay {
    /// The day's practice of the word: the average rating of its tries.
    pub fn rating(&self) -> Option<f64> {
        (self.tries > 0).then(|| self.rating_sum / f64::from(self.tries))
    }

    /// The day's speech of the word: the share of the times it was said that it came out
    /// right. A verdict counted, where the practice's is a rating.
    pub fn right(&self) -> Option<f64> {
        (self.said > 0).then(|| f64::from(self.said - self.weak.min(self.said)) / f64::from(self.said))
    }

    /// How much there is behind the row: what decides between two copies of one day.
    fn evidence(&self) -> u32 {
        self.said + self.tries
    }
}

/// A day's speech: the words that counted, and how many a listener would accept.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DayTotal {
    pub date: String,
    pub engine: String,
    pub words: u32,
    pub accepted: u32,
    /// How the day's speech was said: the sum over its clips of rating times words, and
    /// those words. Both are 0 for a day none of whose clips an engine rated.
    pub rating_sum: f64,
    pub rated: u32,
}

impl DayTotal {
    /// The day's rating: every stretch of speech weighed by its words.
    pub fn score(&self) -> Option<f64> {
        (self.rated > 0).then(|| self.rating_sum / f64::from(self.rated))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub enum Stage {
    ToStart,
    Learning,
    Improving,
    Slipping,
    Mastered,
}

/// Where a person stands with one word.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WordStanding {
    pub word: String,
    pub stage: Stage,
    /// Every day kept of the word, the oldest first.
    pub days: Vec<WordDay>,
    /// Practice: the first day's rating, the last day's, the average of the days before
    /// the last (up to [`BEFORE`] of them), and the best single try ever.
    pub first: Option<f64>,
    pub latest: Option<f64>,
    pub before: Option<f64>,
    pub best: Option<f64>,
    /// Practice: the average rating of every try kept.
    pub average: Option<f64>,
    pub tries: u32,
    pub practised_days: u32,
    pub last_practised: Option<String>,
    /// Speech, over every day kept.
    pub said: u32,
    pub weak: u32,
    /// The newest day it was said after the last day it was practised: the date, times
    /// said, times weak. What practice did to speech.
    pub since: Option<(String, u32, u32)>,
}

impl WordStanding {
    /// The last day's practice against the days before it.
    pub fn change(&self) -> Option<f64> {
        Some(self.latest? - self.before?)
    }
}

/// One calendar day.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DayPoint {
    pub date: String,
    /// Practice: the tries, the words tried, and the average rating of the tries.
    pub tries: u32,
    pub words_tried: u32,
    pub rating: Option<f64>,
    /// Speech: the words that counted and how many were accepted, when the day was scored.
    pub spoken: Option<(u32, u32)>,
    /// Speech: the day's rating, as the sum of rating times words and those words.
    pub score_sum: f64,
    pub score_words: u32,
    pub goal_met: bool,
}

impl DayPoint {
    /// How the day's speech was said, on the scale of a practice try.
    pub fn score(&self) -> Option<f64> {
        (self.score_words > 0).then(|| self.score_sum / f64::from(self.score_words))
    }
}

/// The run of days on which the goal was met.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Streak {
    /// The run that is alive: up to today when today's goal is met, else up to yesterday.
    pub days: u32,
    pub longest: u32,
    /// Whether today is part of it already.
    pub today: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Standing {
    pub engine: String,
    pub today: String,
    /// Words to practise in a day.
    pub goal: u32,
    /// Every day from the first one kept to today, the oldest first. Empty with no history.
    pub days: Vec<DayPoint>,
    pub streak: Streak,
    /// By word.
    pub words: Vec<WordStanding>,
    /// The words to practise next: the slipping ones, then those in the works that were
    /// not practised today (the longest left alone first), then those never started that
    /// came out weak more than once.
    pub next: Vec<String>,
    /// The words the person bookmarked, by word.
    pub bookmarks: Vec<String>,
}

impl Standing {
    pub fn today(&self) -> Option<&DayPoint> {
        self.days.last()
    }

    pub fn word(&self, word: &str) -> Option<&WordStanding> {
        self.words.binary_search_by(|standing| standing.word.as_str().cmp(word)).ok().map(|index| &self.words[index])
    }

    pub fn count(&self, stage: Stage) -> usize {
        self.words.iter().filter(|word| word.stage == stage).count()
    }

    pub fn in_stage(&self, stage: Stage) -> impl Iterator<Item = &WordStanding> {
        self.words.iter().filter(move |word| word.stage == stage)
    }
}

/// The order a list of words is put in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WordOrder {
    /// By the word, as a dictionary has them.
    #[default]
    Alphabet,
    /// By the average rating of the word's practice, the lowest first.
    Lowest,
    /// The same, the highest first.
    Highest,
}

impl WordOrder {
    pub const ALL: [WordOrder; 3] = [WordOrder::Alphabet, WordOrder::Lowest, WordOrder::Highest];
}

/// A bookmarked word and where the person stands with it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Marked {
    pub word: String,
    /// The average rating of every practice try kept; `None` for a word never practised.
    pub average: Option<f64>,
    pub tries: u32,
    pub stage: Option<Stage>,
}

/// The bookmarked words in `order`. A word never practised has no rating to be placed by:
/// it comes after the rated ones, by the word.
pub fn marked(standing: &Standing, order: WordOrder) -> Vec<Marked> {
    let mut words: Vec<Marked> = standing
        .bookmarks
        .iter()
        .map(|word| {
            let known = standing.word(word);
            Marked {
                word: word.clone(),
                average: known.and_then(|known| known.average),
                tries: known.map_or(0, |known| known.tries),
                stage: known.map(|known| known.stage),
            }
        })
        .collect();
    let by_word = |a: &Marked, b: &Marked| a.word.to_lowercase().cmp(&b.word.to_lowercase());
    match order {
        WordOrder::Alphabet => words.sort_by(by_word),
        WordOrder::Lowest | WordOrder::Highest => words.sort_by(|a, b| match (a.average, b.average) {
            (Some(x), Some(y)) if order == WordOrder::Lowest => x.total_cmp(&y).then_with(|| by_word(a, b)),
            (Some(x), Some(y)) => y.total_cmp(&x).then_with(|| by_word(a, b)),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => by_word(a, b),
        }),
    }
    words
}

fn day(date: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()
}

fn stand(days: Vec<WordDay>, clean: f64) -> WordStanding {
    let practised: Vec<&WordDay> = days.iter().filter(|day| day.tries > 0).collect();
    let latest = practised.last().copied();
    let previous = practised.len().checked_sub(2).map(|index| practised[index]);
    let earlier = &practised[practised.len().saturating_sub(BEFORE + 1)..practised.len().saturating_sub(1)];
    let before = (!earlier.is_empty())
        .then(|| earlier.iter().filter_map(|day| day.rating()).sum::<f64>() / earlier.len() as f64);
    let is_clean = |day: &WordDay| day.best.is_some_and(|best| best >= clean);
    let since = latest.and_then(|latest| days.iter().rev().find(|day| day.said > 0 && day.date > latest.date));
    let weak_since = latest.is_some_and(|latest| days.iter().any(|day| day.weak > 0 && day.date > latest.date));
    let weak_earlier = latest.is_some_and(|latest| days.iter().any(|day| day.weak > 0 && day.date <= latest.date));
    let change = latest.and_then(WordDay::rating).zip(before).map(|(latest, before)| latest - before);

    let stage = match latest {
        None => Stage::ToStart,
        Some(latest) if is_clean(latest) && weak_since => Stage::Slipping,
        Some(latest) if is_clean(latest) && previous.is_some_and(is_clean) => Stage::Mastered,
        // A hair of give: three points kept as a float are a little under three.
        Some(_) if change.is_some_and(|change| change <= -MARGIN + 1e-9) => Stage::Slipping,
        Some(_) if change.is_some_and(|change| change >= MARGIN - 1e-9) => Stage::Improving,
        Some(_) if weak_earlier && since.is_some_and(|day| day.weak == 0) => Stage::Improving,
        Some(_) => Stage::Learning,
    };
    WordStanding {
        word: days.first().map(|day| day.word.clone()).unwrap_or_default(),
        stage,
        first: practised.first().and_then(|day| day.rating()),
        latest: latest.and_then(WordDay::rating),
        before,
        best: practised.iter().filter_map(|day| day.best).reduce(f64::max),
        average: (!practised.is_empty()).then(|| {
            practised.iter().map(|day| day.rating_sum).sum::<f64>() / f64::from(practised.iter().map(|day| day.tries).sum::<u32>())
        }),
        tries: practised.iter().map(|day| day.tries).sum(),
        practised_days: practised.len() as u32,
        last_practised: latest.map(|day| day.date.clone()),
        said: days.iter().map(|day| day.said).sum(),
        weak: days.iter().map(|day| day.weak).sum(),
        since: since.map(|day| (day.date.clone(), day.said, day.weak)),
        days,
    }
}

fn streak(days: &[DayPoint]) -> Streak {
    let mut longest = 0;
    let mut run = 0;
    for day in days {
        run = if day.goal_met { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    let today = days.last().is_some_and(|day| day.goal_met);
    // A day not yet over does not end a run: it counts from yesterday back until its goal is met.
    let closed = if today { days } else { &days[..days.len().saturating_sub(1)] };
    let alive = closed.iter().rev().take_while(|day| day.goal_met).count() as u32;
    Streak { days: alive, longest, today }
}

/// The days, from the first one kept to `today` with none left out: a day with nothing in
/// it ends a run and is a gap in a chart.
fn day_points(rows: &[WordDay], totals: &[DayTotal], today: &str, goal: u32) -> Vec<DayPoint> {
    #[derive(Default)]
    struct Practice {
        tries: u32,
        words: u32,
        sum: f64,
    }
    let mut practice: BTreeMap<&str, Practice> = BTreeMap::new();
    for row in rows.iter().filter(|row| row.tries > 0) {
        let day = practice.entry(row.date.as_str()).or_default();
        day.tries += row.tries;
        day.words += 1;
        day.sum += row.rating_sum;
    }
    let spoken: BTreeMap<&str, &DayTotal> = totals.iter().map(|total| (total.date.as_str(), total)).collect();
    let first = practice.keys().chain(spoken.keys()).min().and_then(|date| day(date));
    let (Some(first), Some(last)) = (first, day(today)) else { return Vec::new() };
    first
        .iter_days()
        .take_while(|at| *at <= last)
        .map(|at| {
            let date = at.format("%Y-%m-%d").to_string();
            let tried = practice.get(date.as_str());
            let said = spoken.get(date.as_str());
            DayPoint {
                tries: tried.map_or(0, |day| day.tries),
                words_tried: tried.map_or(0, |day| day.words),
                rating: tried.map(|day| day.sum / f64::from(day.tries)),
                spoken: said.filter(|total| total.words > 0).map(|total| (total.words, total.accepted)),
                score_sum: said.map_or(0.0, |total| total.rating_sum),
                score_words: said.map_or(0, |total| total.rated),
                goal_met: tried.is_some_and(|day| day.words >= goal.max(1)),
                date,
            }
        })
        .collect()
}

/// The words to practise next ([`Standing::next`]).
fn next_words(words: &[WordStanding], today: &str) -> Vec<String> {
    let waiting = |word: &&WordStanding| word.last_practised.as_deref() != Some(today);
    let mut slipping: Vec<&WordStanding> = words.iter().filter(|word| word.stage == Stage::Slipping).filter(waiting).collect();
    slipping.sort_by(|a, b| b.last_practised.cmp(&a.last_practised).then(a.word.cmp(&b.word)));
    let mut in_the_works: Vec<&WordStanding> =
        words.iter().filter(|word| matches!(word.stage, Stage::Learning | Stage::Improving)).filter(waiting).collect();
    in_the_works.sort_by(|a, b| a.last_practised.cmp(&b.last_practised).then(a.word.cmp(&b.word)));
    // Weak once is as likely the engine's doubt as the speaker's: not a word to send anyone to.
    let mut to_start: Vec<&WordStanding> =
        words.iter().filter(|word| word.stage == Stage::ToStart && word.weak >= TO_START_WEAK).collect();
    to_start.sort_by(|a, b| b.weak.cmp(&a.weak).then(a.word.cmp(&b.word)));
    slipping.into_iter().chain(in_the_works).chain(to_start).take(NEXT).map(|word| word.word.clone()).collect()
}

/// Where a person stands, from the rows of one engine. `clean` is that engine's rating of
/// a word said well.
pub fn standing(engine: &str, rows: &[WordDay], totals: &[DayTotal], today: &str, goal: u32, clean: f64) -> Standing {
    let mut by_word: BTreeMap<&str, Vec<WordDay>> = BTreeMap::new();
    for row in rows {
        by_word.entry(row.word.as_str()).or_default().push(row.clone());
    }
    let words: Vec<WordStanding> = by_word
        .into_values()
        .map(|mut days| {
            days.sort_by(|a, b| a.date.cmp(&b.date));
            stand(days, clean)
        })
        .collect();
    let days = day_points(rows, totals, today, goal);
    Standing {
        engine: engine.to_owned(),
        today: today.to_owned(),
        goal,
        streak: streak(&days),
        days,
        next: next_words(&words, today),
        words,
        bookmarks: Vec::new(),
    }
}

/// Where a person stands, from what is kept: with the engine chosen when it has a history,
/// else with another that has (the standing names its engine), else with the one chosen
/// and nothing to show. An engine that was chosen a moment ago has no history yet, and the
/// one the person has is not to seem lost.
pub fn load(db: &Db, settings: &Settings, today: &str) -> Result<Standing> {
    let chosen = load_by(db, settings, today, settings.scorer)?;
    if !chosen.days.is_empty() {
        return Ok(chosen);
    }
    for kind in settings.scorer.first().skip(1) {
        let other = load_by(db, settings, today, kind)?;
        if !other.days.is_empty() {
            return Ok(other);
        }
    }
    Ok(chosen)
}

/// Where a person stands by `kind`'s numbers alone. The words they asked to have left out
/// are left out here too.
pub fn load_by(db: &Db, settings: &Settings, today: &str, kind: ScorerKind) -> Result<Standing> {
    let engine = kind.id();
    let mut rows = word_days(db, Some(engine))?;
    rows.retain(|row| !settings.ignore_words.iter().any(|ignored| ignored.eq_ignore_ascii_case(&row.word)));
    let totals = day_totals(db, Some(engine))?;
    let mut standing = standing(engine, &rows, &totals, today, settings.daily_goal, kind.clean_rating());
    standing.bookmarks = bookmarks(db)?;
    Ok(standing)
}

/// The words bookmarked, by word.
pub fn bookmarks(db: &Db) -> Result<Vec<String>> {
    let mut stmt = db.conn().prepare("SELECT word FROM bookmarks WHERE marked = 1 ORDER BY word")?;
    let rows = stmt.query_map([], |row| row.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Puts a bookmark on `word`, or takes it off.
pub fn set_bookmark(db: &Db, word: &str, marked: bool, now: UnixMillis) -> Result<()> {
    db.conn().execute(
        "INSERT INTO bookmarks (word, marked, changed_at) VALUES (?1, ?2, ?3)
         ON CONFLICT (word) DO UPDATE SET marked = excluded.marked, changed_at = excluded.changed_at",
        params![word, marked, now],
    )?;
    Ok(())
}

/// Where a person stands as JSON: the whole model, for a UI that is not this program.
pub fn to_json(standing: &Standing) -> Result<String> {
    Ok(serde_json::to_string_pretty(standing)?)
}

/// The rows kept, of one engine or of all, by word and day.
pub fn word_days(db: &Db, engine: Option<&str>) -> Result<Vec<WordDay>> {
    let mut stmt = db.conn().prepare(
        "SELECT date, engine, word, said, weak, tries, rating_sum, best, last FROM word_days
         WHERE ?1 IS NULL OR engine = ?1 ORDER BY engine, word, date",
    )?;
    let rows = stmt.query_map([engine], |row| {
        Ok(WordDay {
            date: row.get(0)?,
            engine: row.get(1)?,
            word: row.get(2)?,
            said: row.get(3)?,
            weak: row.get(4)?,
            tries: row.get(5)?,
            rating_sum: row.get(6)?,
            best: row.get(7)?,
            last: row.get(8)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn day_totals(db: &Db, engine: Option<&str>) -> Result<Vec<DayTotal>> {
    let mut stmt = db.conn().prepare(
        "SELECT date, engine, words, accepted, rating_sum, rated FROM day_totals
         WHERE ?1 IS NULL OR engine = ?1 ORDER BY engine, date",
    )?;
    let rows = stmt.query_map([engine], |row| {
        Ok(DayTotal {
            date: row.get(0)?,
            engine: row.get(1)?,
            words: row.get(2)?,
            accepted: row.get(3)?,
            rating_sum: row.get(4)?,
            rated: row.get(5)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Keeps what a day's speech came to: its two counts, and, when a history of words is
/// kept, each word that was weak that day, has a history already or is bookmarked, as
/// `(word, said, weak)`. Doing it again for the same day replaces what the day's speech had.
pub fn record_speech(
    db: &mut Db,
    date: &str,
    engine: &str,
    words: &[(String, u32, u32)],
    counted: u32,
    accepted: u32,
    keep_words: bool,
) -> Result<()> {
    let tx = db.conn_mut().transaction()?;
    tx.execute(
        "INSERT INTO day_totals (date, engine, words, accepted) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (date, engine) DO UPDATE SET words = excluded.words, accepted = excluded.accepted",
        params![date, engine, counted, accepted],
    )?;
    if keep_words {
        tx.execute("DELETE FROM word_days WHERE date = ?1 AND engine = ?2 AND tries = 0", params![date, engine])?;
        tx.execute("UPDATE word_days SET said = 0, weak = 0 WHERE date = ?1 AND engine = ?2", params![date, engine])?;
        let mut insert = tx.prepare(
            "INSERT INTO word_days (date, engine, word, said, weak)
             SELECT ?1, ?2, ?3, ?4, ?5
              WHERE ?5 > 0 OR EXISTS (SELECT 1 FROM word_days WHERE engine = ?2 AND word = ?3)
                 OR EXISTS (SELECT 1 FROM bookmarks WHERE word = ?3 AND marked = 1)
             ON CONFLICT (date, engine, word) DO UPDATE SET said = excluded.said, weak = excluded.weak",
        )?;
        for (word, said, weak) in words {
            insert.execute(params![date, engine, word, said, weak])?;
        }
    }
    tx.commit()?;
    Ok(())
}

/// Keeps a day's speech from the words scored on it.
pub fn record_day(db: &mut Db, date: &str, engine: &str, settings: &Settings) -> Result<()> {
    let rows = db.scored_words(engine, date, date)?;
    record_words(db, date, engine, &rows, settings)
}

/// Keeps a day's speech from the words an engine scored, already read: those of `date`
/// among `rows` are counted the way the report counts them.
pub(crate) fn record_words(db: &mut Db, date: &str, engine: &str, rows: &[WordRow], settings: &Settings) -> Result<()> {
    let tally = report::tally(rows, date, &settings.ignore_words);
    record_speech(db, date, engine, &tally.words, tally.counted, tally.accepted, settings.keep_history)?;
    record_rating(db, date, engine)
}

/// Keeps how a day's speech was said: the ratings of its clips, added up. It is the one
/// number of a day meant to be looked at years later, so a day's rating is never replaced
/// by one made of fewer words (the day's clips go a few at a time once they are a week old).
pub fn record_rating(db: &Db, date: &str, engine: &str) -> Result<()> {
    let (sum, words): (f64, u32) = db.conn().query_row(
        "SELECT COALESCE(SUM(r.rating_sum), 0.0), COALESCE(SUM(r.words), 0) FROM clip_ratings r
           JOIN clips c ON c.id = r.clip_id WHERE c.local_date = ?1 AND r.engine = ?2",
        params![date, engine],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    if words > 0 {
        db.conn().execute(
            "INSERT INTO day_totals (date, engine, words, accepted, rating_sum, rated) VALUES (?1, ?2, 0, 0, ?3, ?4)
             ON CONFLICT (date, engine) DO UPDATE SET rating_sum = excluded.rating_sum, rated = excluded.rated
             WHERE excluded.rated >= rated",
            params![date, engine, sum, words],
        )?;
    }
    Ok(())
}

/// An hour of a day's speech: the hour on the clock (0 to 23) and its rating, as the sum
/// of rating times words and those words.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct HourPoint {
    pub hour: u32,
    pub score_sum: f64,
    pub score_words: u32,
}

/// A day's speech by the hour, from the clips of the day that are still kept: the hours
/// go with the recordings, and only the day's own rating stays.
pub fn hours(db: &Db, engine: &str, date: &str) -> Result<Vec<HourPoint>> {
    let mut stmt = db.conn().prepare(
        "SELECT c.started_at, r.rating_sum, r.words FROM clip_ratings r JOIN clips c ON c.id = r.clip_id
          WHERE c.local_date = ?1 AND r.engine = ?2 AND r.words > 0",
    )?;
    let clips = stmt.query_map(params![date, engine], |row| Ok((row.get::<_, UnixMillis>(0)?, row.get::<_, f64>(1)?, row.get::<_, u32>(2)?)))?;
    let mut by_hour: BTreeMap<u32, (f64, u32)> = BTreeMap::new();
    for clip in clips {
        let (started_at, sum, words) = clip?;
        let hour = by_hour.entry(chrono::Timelike::hour(&crate::paths::local_time(started_at))).or_default();
        hour.0 += sum;
        hour.1 += words;
    }
    Ok(by_hour.into_iter().map(|(hour, (score_sum, score_words))| HourPoint { hour, score_sum, score_words }).collect())
}

/// Keeps every scored day that has no totals yet: the days scored before there was a
/// history, the oldest first, for each engine. Gives how many days it took in.
pub fn catch_up(db: &mut Db, settings: &Settings) -> Result<usize> {
    let mut taken = 0;
    for kind in ScorerKind::ALL {
        let mut dates = db.scored_dates(kind.id())?;
        dates.reverse();
        for date in dates {
            let known: Option<i64> = db
                .conn()
                .query_row("SELECT 1 FROM day_totals WHERE date = ?1 AND engine = ?2", params![date, kind.id()], |row| row.get(0))
                .optional()?;
            if known.is_none() {
                record_day(db, &date, kind.id(), settings)?;
                taken += 1;
            }
        }
    }
    Ok(taken)
}

/// Adds a practice try to its day, and gives the best try of the word before this one.
pub fn record_try(db: &Db, date: &str, engine: &str, word: &str, rating: f64) -> Result<Option<f64>> {
    let best: Option<f64> = db.conn().query_row(
        "SELECT MAX(best) FROM word_days WHERE engine = ?1 AND word = ?2",
        params![engine, word],
        |row| row.get(0),
    )?;
    db.conn().execute(
        "INSERT INTO word_days (date, engine, word, tries, rating_sum, best, last) VALUES (?1, ?2, ?3, 1, ?4, ?4, ?4)
         ON CONFLICT (date, engine, word) DO UPDATE SET tries = tries + 1, rating_sum = rating_sum + ?4,
             best = MAX(COALESCE(best, ?4), ?4), last = ?4",
        params![date, engine, word, rating],
    )?;
    Ok(best)
}

/// Forgets the history: every word's days, the days' counts and the averages by sound.
/// Gives how many rows went. The bookmarks stay: a person put each one there, and takes
/// each one off.
pub fn clear(db: &mut Db) -> Result<usize> {
    let tx = db.conn_mut().transaction()?;
    let mut gone = tx.execute("DELETE FROM word_days", [])?;
    gone += tx.execute("DELETE FROM day_totals", [])?;
    gone += tx.execute("DELETE FROM progress_stats", [])?;
    tx.commit()?;
    Ok(gone)
}

/// A word's day as the copy writes it: `[date, engine, word, said, weak, tries, rating_sum,
/// best, last]`.
pub type CopiedWordDay = (String, String, String, u32, u32, u32, f64, Option<f64>, Option<f64>);

/// The history as one value: what the copy holds. Rows are lists, in the order of the
/// structs' fields, to keep a year of them small.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Copy {
    pub format: u32,
    pub written_at: UnixMillis,
    pub word_days: Vec<CopiedWordDay>,
    /// `[date, engine, words, accepted]`
    pub day_totals: Vec<(String, String, u32, u32)>,
    /// `[date, engine, sound, average, count]`
    pub sounds: Vec<(String, String, String, f64, i64)>,
    /// `[word, marked, changed_at]`: a bookmark, or one taken off and when.
    #[serde(default)]
    pub bookmarks: Vec<(String, bool, UnixMillis)>,
    /// `[date, engine, rating_sum, rated]`: how a day's speech was said.
    #[serde(default)]
    pub day_ratings: Vec<(String, String, f64, u32)>,
}

pub fn export(db: &Db, now: UnixMillis) -> Result<Copy> {
    let mut stmt = db
        .conn()
        .prepare("SELECT date, engine, key, avg_score, count FROM progress_stats WHERE kind = 'sound' ORDER BY date, engine, key")?;
    let sounds = stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let totals = day_totals(db, None)?;
    Ok(Copy {
        format: COPY_FORMAT,
        written_at: now,
        word_days: word_days(db, None)?
            .into_iter()
            .map(|day| (day.date, day.engine, day.word, day.said, day.weak, day.tries, day.rating_sum, day.best, day.last))
            .collect(),
        day_ratings: totals
            .iter()
            .filter(|day| day.rated > 0)
            .map(|day| (day.date.clone(), day.engine.clone(), day.rating_sum, day.rated))
            .collect(),
        day_totals: totals.into_iter().map(|day| (day.date, day.engine, day.words, day.accepted)).collect(),
        sounds,
        bookmarks: {
            let mut stmt = db.conn().prepare("SELECT word, marked, changed_at FROM bookmarks ORDER BY word")?;
            stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?.collect::<rusqlite::Result<_>>()?
        },
    })
}

/// Takes in what `copy` has and the database has not. Where both have the same word on
/// the same day, the row with more behind it stays (more times said and tried): two Macs
/// that both heard a day cannot be added up, since neither knows what the other counted.
/// A bookmark is as it was last changed, on whichever side. Gives how many rows were taken.
pub fn merge(db: &mut Db, copy: &Copy) -> Result<usize> {
    if copy.format > COPY_FORMAT {
        return Err(crate::Error::Invalid(format!(
            "the copy of the history is format {}, newer than this build knows ({COPY_FORMAT})",
            copy.format
        )));
    }
    let tx = db.conn_mut().transaction()?;
    let mut taken = 0;
    {
        let mut word = tx.prepare(
            "INSERT INTO word_days (date, engine, word, said, weak, tries, rating_sum, best, last)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT (date, engine, word) DO UPDATE SET said = excluded.said, weak = excluded.weak,
                 tries = excluded.tries, rating_sum = excluded.rating_sum, best = excluded.best, last = excluded.last
             WHERE excluded.said + excluded.tries > said + tries",
        )?;
        for row in &copy.word_days {
            let it = WordDay {
                date: row.0.clone(),
                engine: row.1.clone(),
                word: row.2.clone(),
                said: row.3,
                weak: row.4.min(row.3),
                tries: row.5,
                rating_sum: row.6,
                best: row.7,
                last: row.8,
            };
            // A row with nothing behind it, or with a date that is none, is not history.
            if it.evidence() == 0 || day(&it.date).is_none() || ScorerKind::from_id(&it.engine).is_none() {
                continue;
            }
            taken += word.execute(params![it.date, it.engine, it.word, it.said, it.weak, it.tries, it.rating_sum, it.best, it.last])?;
        }
        let mut total = tx.prepare(
            "INSERT INTO day_totals (date, engine, words, accepted) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (date, engine) DO UPDATE SET words = excluded.words, accepted = excluded.accepted
             WHERE excluded.words > words",
        )?;
        for (date, engine, words, accepted) in &copy.day_totals {
            if day(date).is_some() && ScorerKind::from_id(engine).is_some() {
                taken += total.execute(params![date, engine, words, (*accepted).min(*words)])?;
            }
        }
        let mut rating = tx.prepare(
            "INSERT INTO day_totals (date, engine, words, accepted, rating_sum, rated) VALUES (?1, ?2, 0, 0, ?3, ?4)
             ON CONFLICT (date, engine) DO UPDATE SET rating_sum = excluded.rating_sum, rated = excluded.rated
             WHERE excluded.rated > rated",
        )?;
        for (date, engine, sum, rated) in &copy.day_ratings {
            let whole = sum.is_finite() && *sum >= 0.0 && *sum <= f64::from(*rated) && *rated > 0;
            if whole && day(date).is_some() && ScorerKind::from_id(engine).is_some() {
                taken += rating.execute(params![date, engine, sum, rated])?;
            }
        }
        let mut sound = tx.prepare(
            "INSERT INTO progress_stats (date, kind, key, engine, avg_score, count) VALUES (?1, 'sound', ?3, ?2, ?4, ?5)
             ON CONFLICT (date, kind, key, engine) DO UPDATE SET avg_score = excluded.avg_score, count = excluded.count
             WHERE excluded.count > count",
        )?;
        for (date, engine, key, average, count) in &copy.sounds {
            if day(date).is_some() && ScorerKind::from_id(engine).is_some() {
                taken += sound.execute(params![date, engine, key, average, count])?;
            }
        }
        let mut bookmark = tx.prepare(
            "INSERT INTO bookmarks (word, marked, changed_at) VALUES (?1, ?2, ?3)
             ON CONFLICT (word) DO UPDATE SET marked = excluded.marked, changed_at = excluded.changed_at
             WHERE excluded.changed_at > changed_at",
        )?;
        for (word, marked, changed_at) in &copy.bookmarks {
            if !word.is_empty() {
                taken += bookmark.execute(params![word, marked, changed_at])?;
            }
        }
    }
    tx.commit()?;
    Ok(taken)
}

fn copy_path(folder: &Path) -> PathBuf {
    folder.join(COPY_FILE)
}

/// The copy in `folder`, if there is one.
pub fn read_copy(folder: &Path) -> Result<Option<Copy>> {
    let path = copy_path(folder);
    match std::fs::read(&path) {
        Ok(bytes) => Ok(Some(serde_json::from_slice(&bytes)?)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err).at(&path),
    }
}

/// Writes the copy into `folder` (made if it is not there), whole or not at all.
pub fn write_copy(db: &Db, folder: &Path, now: UnixMillis) -> Result<()> {
    std::fs::create_dir_all(folder).at(folder)?;
    let path = copy_path(folder);
    let partial = folder.join(format!(".{COPY_FILE}.partial"));
    std::fs::write(&partial, serde_json::to_vec(&export(db, now)?)?).at(&partial)?;
    std::fs::rename(&partial, &path).at(&path)
}

/// Brings the database and the copy in `folder` to the same state: takes in what the copy
/// has, then writes the copy. Gives how many rows came from the copy.
pub fn sync(db: &mut Db, folder: &Path, now: UnixMillis) -> Result<usize> {
    let taken = match read_copy(folder)? {
        Some(copy) => merge(db, &copy)?,
        None => 0,
    };
    write_copy(db, folder, now)?;
    Ok(taken)
}

/// Removes the copy from `folder`: with it there, a cleared history would come back.
pub fn remove_copy(folder: &Path) -> Result<()> {
    let path = copy_path(folder);
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err).at(&path),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENGINE: &str = "pronunciada";
    const CLEAN: f64 = 0.85;

    fn spoken(date: &str, word: &str, said: u32, weak: u32) -> WordDay {
        WordDay {
            date: date.into(),
            engine: ENGINE.into(),
            word: word.into(),
            said,
            weak,
            tries: 0,
            rating_sum: 0.0,
            best: None,
            last: None,
        }
    }

    /// A day's practice of a word: every try, in the order made.
    fn tried(date: &str, word: &str, ratings: &[f64]) -> WordDay {
        WordDay {
            tries: ratings.len() as u32,
            rating_sum: ratings.iter().sum(),
            best: ratings.iter().copied().reduce(f64::max),
            last: ratings.last().copied(),
            ..spoken(date, word, 0, 0)
        }
    }

    fn stage_of(rows: &[WordDay]) -> Stage {
        standing(ENGINE, rows, &[], "2026-12-20", 10, CLEAN).words[0].stage
    }

    #[test]
    fn a_days_speech_of_a_word_is_the_share_that_came_out_right() {
        assert_eq!(spoken("2026-12-09", "never", 4, 1).right(), Some(0.75));
        assert_eq!(spoken("2026-12-09", "never", 2, 2).right(), Some(0.0), "weak every time is a day with a value");
        assert_eq!(tried("2026-12-09", "never", &[0.9]).right(), None, "not said that day");
    }

    #[test]
    fn a_word_goes_through_its_stages_by_what_practice_and_speech_say() {
        assert_eq!(stage_of(&[spoken("2026-12-09", "never", 3, 2)]), Stage::ToStart, "weak, never practised");
        assert_eq!(stage_of(&[tried("2026-12-09", "never", &[0.74, 0.78])]), Stage::Learning, "one day says nothing yet");

        let better = [tried("2026-12-09", "never", &[0.74, 0.78]), tried("2026-12-10", "never", &[0.80, 0.82])];
        assert_eq!(stage_of(&better), Stage::Improving, "0.76 to 0.81 by the day");
        let same = [tried("2026-12-09", "never", &[0.76]), tried("2026-12-10", "never", &[0.78])];
        assert_eq!(stage_of(&same), Stage::Learning, "two points is the engine's wobble");
        let worse = [tried("2026-12-09", "never", &[0.80]), tried("2026-12-10", "never", &[0.74])];
        assert_eq!(stage_of(&worse), Stage::Slipping);

        let clean = [tried("2026-12-09", "never", &[0.80, 0.87]), tried("2026-12-10", "never", &[0.86, 0.90])];
        assert_eq!(stage_of(&clean), Stage::Mastered, "clean on the last two days it was practised");
        let once = [tried("2026-12-09", "never", &[0.70]), tried("2026-12-10", "never", &[0.90])];
        assert_eq!(stage_of(&once), Stage::Improving, "one clean day is not mastery");
    }

    #[test]
    fn a_slow_climb_shows_against_the_days_before_and_one_odd_day_is_not_a_turn() {
        // A point a day: no day is much better than the one before it, and the word is improving.
        let climb: Vec<WordDay> =
            (0..7).map(|day| tried(&format!("2026-12-{:02}", 9 + day), "never", &[0.70 + 0.01 * f64::from(day)])).collect();
        let word = &standing(ENGINE, &climb, &[], "2026-12-20", 10, CLEAN).words[0];
        assert!((word.before.unwrap() - 0.73).abs() < 1e-9, "the average of the five days before the last");
        assert_eq!(word.stage, Stage::Improving);

        // A good day after a bad one, back where the word was all week.
        let mut dip: Vec<WordDay> = (0..4).map(|day| tried(&format!("2026-12-{:02}", 9 + day), "never", &[0.78])).collect();
        dip.push(tried("2026-12-13", "never", &[0.70]));
        dip.push(tried("2026-12-14", "never", &[0.78]));
        assert_eq!(stage_of(&dip), Stage::Learning);
    }

    #[test]
    fn speech_after_practice_has_the_last_word() {
        let clean = [tried("2026-12-09", "never", &[0.87]), tried("2026-12-10", "never", &[0.90])];
        let mut weak_again = clean.to_vec();
        weak_again.push(spoken("2026-12-11", "never", 4, 1));
        let word = &standing(ENGINE, &weak_again, &[], "2026-12-20", 10, CLEAN).words[0];
        assert_eq!(word.stage, Stage::Slipping, "clean in practice, weak in a meeting the day after");
        assert_eq!(word.since, Some(("2026-12-11".into(), 4, 1)));

        // The same day as the practice says nothing: which came first is not kept.
        let mut same_day = clean.to_vec();
        same_day[1].said = 4;
        same_day[1].weak = 1;
        assert_eq!(stage_of(&same_day), Stage::Mastered);

        let carried = [spoken("2026-12-08", "report", 3, 2), tried("2026-12-09", "report", &[0.78]), spoken("2026-12-10", "report", 5, 0)];
        assert_eq!(stage_of(&carried), Stage::Improving, "weak before the practice, right in speech after it");
        let still = [spoken("2026-12-08", "report", 3, 2), tried("2026-12-09", "report", &[0.78]), spoken("2026-12-10", "report", 5, 2)];
        assert_eq!(stage_of(&still), Stage::Learning);
    }

    #[test]
    fn a_words_numbers_are_the_days_averages_and_its_best_try() {
        let rows = [
            tried("2026-12-09", "never", &[0.70, 0.80]),
            tried("2026-12-11", "never", &[0.80, 0.84, 0.91]),
            spoken("2026-12-12", "never", 2, 0),
        ];
        let word = &standing(ENGINE, &rows, &[], "2026-12-12", 10, CLEAN).words[0];
        assert_eq!((word.tries, word.practised_days, word.said, word.weak), (5, 2, 2, 0));
        assert!((word.first.unwrap() - 0.75).abs() < 1e-9 && (word.latest.unwrap() - 0.85).abs() < 1e-9);
        assert!((word.change().unwrap() - 0.10).abs() < 1e-9);
        assert_eq!((word.best, word.last_practised.as_deref()), (Some(0.91), Some("2026-12-11")));
    }

    #[test]
    fn the_days_run_from_the_first_kept_to_today_and_a_run_needs_the_goal_each_day() {
        // A goal of two words a day: met on the 9th and the 10th, missed on the 11th, met on the 12th.
        let mut rows = Vec::new();
        for date in ["2026-12-09", "2026-12-10", "2026-12-12"] {
            rows.push(tried(date, "never", &[0.8]));
            rows.push(tried(date, "report", &[0.7, 0.9]));
        }
        rows.push(tried("2026-12-11", "never", &[0.8]));
        let totals = [DayTotal { date: "2026-12-08".into(), engine: ENGINE.into(), words: 200, accepted: 150, rating_sum: 164.0, rated: 200 }];

        let at = |today: &str| standing(ENGINE, &rows, &totals, today, 2, CLEAN);
        let standing = at("2026-12-12");
        let dates: Vec<&str> = standing.days.iter().map(|day| day.date.as_str()).collect();
        assert_eq!(dates, ["2026-12-08", "2026-12-09", "2026-12-10", "2026-12-11", "2026-12-12"]);
        assert_eq!(standing.days[0].spoken, Some((200, 150)));
        assert_eq!((standing.days[1].tries, standing.days[1].words_tried), (3, 2));
        assert!((standing.days[1].rating.unwrap() - 0.8).abs() < 1e-9, "the average of the day's tries");
        assert_eq!(standing.streak, Streak { days: 1, longest: 2, today: true });

        // The morning after: the run of yesterday is alive until today ends.
        assert_eq!(at("2026-12-13").streak, Streak { days: 1, longest: 2, today: false });
        // A day missed: it is over.
        assert_eq!(at("2026-12-14").streak, Streak { days: 0, longest: 2, today: false });
        assert!(standing_of_nothing().days.is_empty());
    }

    fn standing_of_nothing() -> Standing {
        standing(ENGINE, &[], &[], "2026-12-12", 10, CLEAN)
    }

    #[test]
    fn what_to_practise_next_is_the_slipping_then_the_longest_left_alone_then_the_new() {
        let rows = [
            // Slipping.
            tried("2026-12-09", "version", &[0.86]),
            tried("2026-12-10", "version", &[0.80]),
            // In the works, left alone since the 8th and since the 10th.
            tried("2026-12-08", "comments", &[0.75]),
            tried("2026-12-10", "right", &[0.76]),
            // Practised today already.
            tried("2026-12-12", "never", &[0.70]),
            // Mastered.
            tried("2026-12-09", "report", &[0.90]),
            tried("2026-12-10", "report", &[0.92]),
            // Never started: the one more often weak first, and not the one weak a single time.
            spoken("2026-12-11", "directory", 3, 2),
            spoken("2026-12-11", "thorough", 4, 3),
            spoken("2026-12-11", "morning", 6, 1),
        ];
        let standing = standing(ENGINE, &rows, &[], "2026-12-12", 10, CLEAN);
        assert_eq!(standing.next, ["version", "comments", "right", "thorough", "directory"]);
        assert_eq!((standing.count(Stage::Mastered), standing.count(Stage::Slipping)), (1, 1));
        assert_eq!(standing.word("report").map(|word| word.stage), Some(Stage::Mastered));
        assert_eq!(standing.word("nothing"), None);
    }

    #[test]
    fn a_days_speech_keeps_the_troubled_words_and_those_with_a_history() {
        let mut db = Db::open_in_memory().unwrap();
        record_try(&db, "2026-12-09", ENGINE, "report", 0.78).unwrap();
        let words = [("never".to_owned(), 3, 2), ("report".to_owned(), 2, 0), ("morning".to_owned(), 5, 0)];
        record_speech(&mut db, "2026-12-10", ENGINE, &words, 40, 30, true).unwrap();

        let kept = word_days(&db, Some(ENGINE)).unwrap();
        let listed: Vec<(&str, &str, u32, u32)> =
            kept.iter().map(|day| (day.word.as_str(), day.date.as_str(), day.said, day.weak)).collect();
        assert_eq!(
            listed,
            [("never", "2026-12-10", 3, 2), ("report", "2026-12-09", 0, 0), ("report", "2026-12-10", 2, 0)],
            "a word that gave no trouble and was never practised is not listed"
        );
        assert_eq!(day_totals(&db, Some(ENGINE)).unwrap()[0].accepted, 30);

        // Scored again, the day's speech is replaced and its practice stays.
        record_try(&db, "2026-12-10", ENGINE, "never", 0.7).unwrap();
        record_speech(&mut db, "2026-12-10", ENGINE, &[("never".to_owned(), 1, 0), ("report".to_owned(), 2, 1)], 20, 19, true).unwrap();
        let kept = word_days(&db, Some(ENGINE)).unwrap();
        let never = kept.iter().find(|day| day.word == "never").unwrap();
        assert_eq!((never.said, never.weak, never.tries), (1, 0, 1));
        assert_eq!(kept.iter().filter(|day| day.word == "report" && day.weak == 1).count(), 1);
        assert_eq!(day_totals(&db, Some(ENGINE)).unwrap().len(), 1);

        // With no history kept, the day's counts stay and no word does.
        record_speech(&mut db, "2026-12-11", ENGINE, &[("thorough".to_owned(), 2, 2)], 10, 8, false).unwrap();
        assert!(word_days(&db, Some(ENGINE)).unwrap().iter().all(|day| day.word != "thorough"));
        assert_eq!(day_totals(&db, Some(ENGINE)).unwrap().len(), 2);
    }

    #[test]
    fn an_engine_without_a_history_shows_the_one_another_engine_has() {
        let mut db = Db::open_in_memory().unwrap();
        let other = Settings { scorer: ScorerKind::OpenPronounce, ..Settings::default() };
        assert_eq!(load(&db, &other, "2026-12-10").unwrap().engine, "openpronounce", "nobody has one: the one chosen, empty");

        record_speech(&mut db, "2026-12-09", ENGINE, &[("thorough".to_owned(), 3, 2)], 20, 15, true).unwrap();
        let shown = load(&db, &other, "2026-12-10").unwrap();
        assert_eq!(shown.engine, ENGINE, "the standing says whose numbers it is");
        assert!(shown.word("thorough").is_some() && !shown.days.is_empty());
        assert!(load_by(&db, &other, "2026-12-10", ScorerKind::OpenPronounce).unwrap().days.is_empty());

        // The chosen engine's first number makes the standing its own.
        record_try(&db, "2026-12-10", "openpronounce", "thorough", 0.7).unwrap();
        let own = load(&db, &other, "2026-12-10").unwrap();
        assert_eq!(own.engine, "openpronounce");
        assert_eq!(load(&db, &Settings::default(), "2026-12-10").unwrap().engine, ENGINE);
    }

    #[test]
    fn a_bookmarked_word_is_followed_whether_or_not_it_gives_trouble() {
        let mut db = Db::open_in_memory().unwrap();
        set_bookmark(&db, "morning", true, 1).unwrap();
        set_bookmark(&db, "evening", true, 2).unwrap();
        set_bookmark(&db, "evening", false, 3).unwrap();
        assert_eq!(bookmarks(&db).unwrap(), ["morning"]);

        let words = [("morning".to_owned(), 5, 0), ("evening".to_owned(), 4, 0)];
        record_speech(&mut db, "2026-12-10", ENGINE, &words, 40, 40, true).unwrap();
        let kept = word_days(&db, Some(ENGINE)).unwrap();
        assert_eq!(kept.iter().map(|day| day.word.as_str()).collect::<Vec<_>>(), ["morning"], "said 5 times, never weak, and kept");
        assert_eq!(load(&db, &Settings::default(), "2026-12-10").unwrap().bookmarks, ["morning"]);

        // Clearing the history leaves the bookmarks where the person put them.
        clear(&mut db).unwrap();
        assert_eq!(bookmarks(&db).unwrap(), ["morning"]);
    }

    #[test]
    fn a_bookmark_taken_off_is_not_brought_back_by_an_older_copy() {
        let folder = tempfile::tempdir().unwrap();
        let mut db = Db::open_in_memory().unwrap();
        set_bookmark(&db, "morning", true, 10).unwrap();
        sync(&mut db, folder.path(), 11).unwrap();
        set_bookmark(&db, "morning", false, 20).unwrap();
        assert_eq!(sync(&mut db, folder.path(), 21).unwrap(), 0, "the copy says it is marked, as of earlier");
        assert!(bookmarks(&db).unwrap().is_empty());

        // And one put on elsewhere arrives.
        let mut other = Db::open_in_memory().unwrap();
        set_bookmark(&other, "morning", true, 30).unwrap();
        set_bookmark(&other, "thorough", true, 31).unwrap();
        sync(&mut other, folder.path(), 32).unwrap();
        assert_eq!(sync(&mut db, folder.path(), 33).unwrap(), 2);
        assert_eq!(bookmarks(&db).unwrap(), ["morning", "thorough"]);
    }

    #[test]
    fn a_try_joins_its_day_and_says_what_the_best_was_before() {
        let db = Db::open_in_memory().unwrap();
        assert_eq!(record_try(&db, "2026-12-09", ENGINE, "never", 0.74).unwrap(), None);
        assert_eq!(record_try(&db, "2026-12-09", ENGINE, "never", 0.80).unwrap(), Some(0.74));
        assert_eq!(record_try(&db, "2026-12-10", ENGINE, "never", 0.78).unwrap(), Some(0.80));
        assert_eq!(record_try(&db, "2026-12-10", "openpronounce", "never", 0.6).unwrap(), None, "each engine has its own");

        let days = word_days(&db, Some(ENGINE)).unwrap();
        assert_eq!(days.len(), 2);
        assert_eq!((days[0].tries, days[0].best, days[0].last), (2, Some(0.80), Some(0.80)));
        assert!((days[0].rating().unwrap() - 0.77).abs() < 1e-9);
    }

    #[test]
    fn a_copy_brings_a_history_to_an_empty_database_and_the_fuller_row_wins() {
        let folder = tempfile::tempdir().unwrap();
        let mut first = Db::open_in_memory().unwrap();
        record_try(&first, "2026-12-09", ENGINE, "never", 0.74).unwrap();
        record_try(&first, "2026-12-09", ENGINE, "never", 0.80).unwrap();
        record_speech(&mut first, "2026-12-09", ENGINE, &[("report".to_owned(), 3, 1)], 50, 40, true).unwrap();
        first.save_sound_progress("2026-12-09", ENGINE, &[("θ".to_owned(), 0.4, 12)]).unwrap();
        assert_eq!(sync(&mut first, folder.path(), 1).unwrap(), 0, "nothing there yet to take in");

        // A new Mac: everything comes from the copy.
        let mut second = Db::open_in_memory().unwrap();
        assert_eq!(sync(&mut second, folder.path(), 2).unwrap(), 4);
        assert_eq!(word_days(&second, None).unwrap(), word_days(&first, None).unwrap());
        assert_eq!(day_totals(&second, None).unwrap(), day_totals(&first, None).unwrap());
        assert_eq!(export(&second, 0).unwrap().sounds, export(&first, 0).unwrap().sounds);
        assert_eq!(sync(&mut second, folder.path(), 3).unwrap(), 0, "a second time takes nothing");

        // Both practise the word on one day: the Mac with more tries has the day.
        record_try(&second, "2026-12-09", ENGINE, "never", 0.90).unwrap();
        record_try(&first, "2026-12-10", ENGINE, "right", 0.70).unwrap();
        sync(&mut second, folder.path(), 4).unwrap();
        assert_eq!(sync(&mut first, folder.path(), 5).unwrap(), 1);
        let never = word_days(&first, None).unwrap().into_iter().find(|day| day.word == "never").unwrap();
        assert_eq!((never.tries, never.best), (3, Some(0.90)));
        sync(&mut second, folder.path(), 6).unwrap();
        assert_eq!(word_days(&second, None).unwrap(), word_days(&first, None).unwrap(), "and both end the same");
        assert!(!folder.path().join(format!(".{COPY_FILE}.partial")).exists());
    }

    /// A clip of `words` words that began at `hour`:`minute` on 9 December by the clock on
    /// the wall, rated `rating` throughout.
    fn rated_clip(db: &mut Db, hour: u32, minute: u32, rating: f64, words: u32) -> i64 {
        use chrono::TimeZone;
        let at = chrono::Local.with_ymd_and_hms(2026, 12, 9, hour, minute, 0).unwrap().timestamp_millis();
        let id = db
            .insert_clip(&crate::db::NewClip {
                path: &format!("clips/2026-12-09/{hour:02}{minute:02}.opus"),
                started_at: at,
                duration_ms: 3_000,
                bundle_id: None,
                frontmost_bundle_id: None,
                trigger: None,
            })
            .unwrap();
        db.save_word_scores(id, ENGINE, &[], rating * f64::from(words), words).unwrap();
        id
    }

    #[test]
    fn a_days_rating_is_its_clips_weighed_by_their_words_and_outlives_them() {
        let mut db = Db::open_in_memory().unwrap();
        let morning = rated_clip(&mut db, 9, 15, 0.9, 100);
        rated_clip(&mut db, 9, 40, 0.8, 100);
        rated_clip(&mut db, 21, 30, 0.6, 200);
        record_rating(&db, "2026-12-09", ENGINE).unwrap();

        let day = day_totals(&db, Some(ENGINE)).unwrap().remove(0);
        assert!((day.score().unwrap() - 0.725).abs() < 1e-9, "the long evening counts for more");
        let by_hour = hours(&db, ENGINE, "2026-12-09").unwrap();
        let read: Vec<(u32, u32)> = by_hour.iter().map(|hour| (hour.hour, hour.score_words)).collect();
        assert_eq!(read, [(9, 200), (21, 200)], "two clips of one hour are one hour");
        assert!((by_hour[0].score_sum / 200.0 - 0.85).abs() < 1e-9);
        let standing = standing(ENGINE, &[], &[day], "2026-12-09", 10, CLEAN);
        assert!((standing.days[0].score().unwrap() - 0.725).abs() < 1e-9);
        assert_eq!(standing.days[0].spoken, None, "a rating alone is no count of words accepted");

        // A clip goes with its week. What is left of the day does not become the day.
        db.conn().execute("DELETE FROM clips WHERE id = ?1", [morning]).unwrap();
        assert_eq!(hours(&db, ENGINE, "2026-12-09").unwrap()[0].score_words, 100);
        record_rating(&db, "2026-12-09", ENGINE).unwrap();
        let day = day_totals(&db, Some(ENGINE)).unwrap().remove(0);
        assert_eq!(day.rated, 400);
        assert!((day.score().unwrap() - 0.725).abs() < 1e-9);

        // It is in the copy, and the fuller of two ratings of a day stays.
        let copy = export(&db, 1).unwrap();
        assert_eq!(copy.day_ratings.len(), 1);
        let mut other = Db::open_in_memory().unwrap();
        rated_clip(&mut other, 10, 0, 0.5, 50);
        record_rating(&other, "2026-12-09", ENGINE).unwrap();
        assert_eq!(merge(&mut other, &copy).unwrap(), 1);
        assert_eq!(day_totals(&other, Some(ENGINE)).unwrap()[0].rated, 400);
        assert_eq!(merge(&mut db, &export(&other, 2).unwrap()).unwrap(), 0);
        // A copy with no ratings and no bookmarks in it reads as one that has none.
        let bare: Copy = serde_json::from_str(r#"{"format":1,"written_at":1,"word_days":[],"day_totals":[],"sounds":[]}"#).unwrap();
        assert!(bare.day_ratings.is_empty() && bare.bookmarks.is_empty());

        // Clearing the history takes it.
        clear(&mut db).unwrap();
        assert!(day_totals(&db, None).unwrap().is_empty());
    }

    #[test]
    fn bookmarked_words_are_listed_by_the_word_or_by_how_their_practice_went() {
        let rows = [
            tried("2026-12-08", "thorough", &[0.70, 0.80]),
            tried("2026-12-09", "thorough", &[0.90]),
            tried("2026-12-09", "Author", &[0.60]),
            spoken("2026-12-09", "width", 3, 2),
        ];
        let mut standing = standing(ENGINE, &rows, &[], "2026-12-09", 10, CLEAN);
        standing.bookmarks = vec!["width".into(), "thorough".into(), "morning".into(), "Author".into()];
        let words = |order| marked(&standing, order).into_iter().map(|word| word.word).collect::<Vec<_>>();

        assert_eq!(words(WordOrder::Alphabet), ["Author", "morning", "thorough", "width"], "whatever the case");
        assert_eq!(words(WordOrder::Lowest), ["Author", "thorough", "morning", "width"], "the unrated last, by the word");
        assert_eq!(words(WordOrder::Highest), ["thorough", "Author", "morning", "width"]);
        let thorough = &marked(&standing, WordOrder::Highest)[0];
        assert!((thorough.average.unwrap() - 0.8).abs() < 1e-9, "every try alike, not every day");
        assert_eq!((thorough.tries, marked(&standing, WordOrder::Alphabet)[1].average), (3, None));
    }

    #[test]
    fn a_copy_this_build_cannot_read_is_left_alone() {
        let folder = tempfile::tempdir().unwrap();
        let mut db = Db::open_in_memory().unwrap();
        let newer = Copy { format: COPY_FORMAT + 1, ..Copy::default() };
        std::fs::write(folder.path().join(COPY_FILE), serde_json::to_vec(&newer).unwrap()).unwrap();
        assert!(sync(&mut db, folder.path(), 1).is_err());
        assert_eq!(read_copy(folder.path()).unwrap().unwrap().format, COPY_FORMAT + 1, "not written over");

        // Rows that are no history are passed by.
        let odd = Copy {
            format: COPY_FORMAT,
            word_days: vec![
                ("not a day".into(), ENGINE.into(), "never".into(), 1, 0, 0, 0.0, None, None),
                ("2026-12-09".into(), "an engine of tomorrow".into(), "never".into(), 1, 0, 0, 0.0, None, None),
                ("2026-12-09".into(), ENGINE.into(), "never".into(), 0, 0, 0, 0.0, None, None),
            ],
            ..Copy::default()
        };
        assert_eq!(merge(&mut db, &odd).unwrap(), 0);
    }

    #[test]
    fn clearing_forgets_the_history_and_removing_the_copy_keeps_it_from_coming_back() {
        let folder = tempfile::tempdir().unwrap();
        let mut db = Db::open_in_memory().unwrap();
        record_try(&db, "2026-12-09", ENGINE, "never", 0.74).unwrap();
        record_speech(&mut db, "2026-12-09", ENGINE, &[], 50, 40, true).unwrap();
        db.save_sound_progress("2026-12-09", ENGINE, &[("θ".to_owned(), 0.4, 12)]).unwrap();
        sync(&mut db, folder.path(), 1).unwrap();

        assert_eq!(clear(&mut db).unwrap(), 3);
        remove_copy(folder.path()).unwrap();
        remove_copy(folder.path()).unwrap();
        assert_eq!(sync(&mut db, folder.path(), 2).unwrap(), 0);
        assert!(word_days(&db, None).unwrap().is_empty() && day_totals(&db, None).unwrap().is_empty());
    }
}
