//! The history: what stays of a person's words after their week, and what it says.
//!
//! Everything else about a day's speech goes with the retention, a week unless a person
//! chose otherwise. Getting better takes longer than that, so these are kept until the
//! person clears them, as numbers only (no audio, no sentence, no app, and of a word no
//! time of day):
//!
//! - **a word on a day** (`word_days`): how often it was said in that day's speech and how
//!   often it came out weak, and how its practice went (the tries, their average rating,
//!   the best, the last). Only for words that gave trouble or were practised; a word that
//!   never did either is never listed. Only while the person keeps a history.
//! - **a day's speech** (`day_totals`): the words that counted and how many of them a
//!   listener would accept. It names no word.
//! - **an hour** (`hour_totals`): how long someone spoke in it and how that was rated, in the
//!   day's speech and in practice. It names no word and no app.
//! - the averages by sound, which the report keeps (`progress_stats`).
//!
//! The retention is for recordings and for what was said. A number that says nothing of it is
//! not lost to it, and is kept from the day it can be counted, whether or not a chart shows it yet.
//!
//! A person can also **bookmark** a word. A bookmarked word is theirs to list and to take
//! off the list, and is followed from then on whether or not it gives trouble.
//!
//! Two measures are kept and never mixed. **Speech** is what the nightly run found: weak 2
//! of 5 times. **Practice** is the engine's rating of a try, on its raters' scale.
//!
//! Speech is the measure of a word. From the rows comes where a person stands
//! ([`Standing`]): each word with its days and how often it came out right, and the days
//! as points for a chart. Practice stays beside it as the days a word was practised on,
//! where the person put their attention, and is never turned into a judgement of the
//! word: a word said well for the microphone is not yet a word said well.
//!
//! Each engine has its own history: their ratings are on different scales. So has each
//! language: a word of one is not a word of another. [`load`] shows the history of the
//! language practised by the chosen engine, or while it has none by another, under that
//! engine's name.
//!
//! A copy of the history can be kept as one file in a folder that something else keeps
//! safe (iCloud Drive on a Mac): [`sync`] takes in what the file has and the database has
//! not, and writes the file again. The app makes no connection for it.

use std::collections::BTreeMap;
use std::path::Path;

use chrono::NaiveDate;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::db::WordRow;
use crate::db::ClipRating;
use crate::engine::Speller;
use crate::paths::local_date;
use crate::scale::Manner;
use crate::{Db, IoContext, Language, Result, Scoring, Settings, UnixMillis, report};

/// The file a copy of the history is kept in.
/// The one file the Macs shared before each had its own. Taken in once, and then it goes.
pub const SHARED_FILE: &str = "history.json";
const COPY_FORMAT: u32 = 2;

/// A word on a day, by one engine, in one language.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WordDay {
    pub date: String,
    #[serde(flatten)]
    pub scoring: Scoring,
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
    /// The day's speech of the word: the share of the times it was said that it came out
    /// right. A verdict counted, where the practice's is a rating.
    pub fn right(&self) -> Option<f64> {
        right(self.said, self.weak)
    }

    /// Adds what another Mac counted of the word that day.
    fn add(&mut self, other: &WordDay) {
        self.said += other.said;
        self.weak += other.weak;
        self.tries += other.tries;
        self.rating_sum += other.rating_sum;
        self.best = [self.best, other.best].into_iter().flatten().reduce(f64::max);
        self.last = self.last.or(other.last);
    }
}

/// A day's speech: the words that counted, and how many a listener would accept.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DayTotal {
    pub date: String,
    #[serde(flatten)]
    pub scoring: Scoring,
    pub words: u32,
    pub accepted: u32,
    /// How the day's speech was said: the sum over its clips of rating times words, and
    /// those words. Both are 0 for a day none of whose clips an engine rated.
    pub rating_sum: f64,
    pub rated: u32,
    /// How native the day's speech sounded, in log odds, over the words it was asked of: the
    /// accent, which is a part of the day's score and no number of its own.
    pub native_sum: f64,
    pub native_words: u32,
}

impl DayTotal {
    /// The day's score ([`crate::scale`]): every stretch of speech weighed by its words. A
    /// day that says nothing of the accent has the person's `usual` one: it is from before
    /// one was listened for, or was all said in stretches too short to tell, and without it
    /// it would stand ten points above the days beside it.
    pub fn score(&self, usual: Option<f64>) -> Option<f64> {
        let day = ClipRating { rating_sum: self.rating_sum, rated: self.rated, native_sum: self.native_sum, native_words: self.native_words };
        day.score(self.scoring, usual, Manner::Talking)
    }
}

/// How native the days of `totals` that say so sounded together, every word weighing the same.
fn usual_accent(totals: &[DayTotal]) -> Option<f64> {
    let (sum, words) = totals.iter().fold((0.0, 0), |(sum, words), day| (sum + day.native_sum, words + day.native_words));
    ClipRating { native_sum: sum, native_words: words, ..ClipRating::default() }.native()
}

/// How native the person's speech usually sounds, in log odds, from every day kept: for what
/// is too short to tell by itself.
pub fn usual(db: &Db, by: Scoring) -> Result<Option<f64>> {
    Ok(usual_accent(&day_totals(db, by)?))
}

/// What the history has of one word.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WordStanding {
    pub word: String,
    /// Every day kept of the word, the oldest first.
    pub days: Vec<WordDay>,
    /// Speech, over every day kept: the times said and counted, and the times weak.
    pub said: u32,
    pub weak: u32,
    /// Practice: on how many days, and the last of them. Where the person put their
    /// attention; it says nothing of how the word is said.
    pub practised_days: u32,
    pub last_practised: Option<String>,
}

impl WordStanding {
    /// Speech on the days from `since` on: the times said and the times weak.
    pub fn spoken_since(&self, since: &str) -> (u32, u32) {
        self.days.iter().filter(|day| day.date.as_str() >= since).fold((0, 0), |(said, weak), day| (said + day.said, weak + day.weak))
    }
}

/// The share of `said` times that were not among the `weak`: how often a word came out
/// right. `None` for a word not said.
pub fn right(said: u32, weak: u32) -> Option<f64> {
    (said > 0).then(|| f64::from(said - weak.min(said)) / f64::from(said))
}

/// The times a word was said over `days` (how often on each, and how often weak), the
/// oldest day first: whether each came out right. Only a day's counts are kept, so within
/// one the times that came out right are first.
pub fn turns(days: impl IntoIterator<Item = (u32, u32)>) -> Vec<bool> {
    days.into_iter().flat_map(|(said, weak)| (0..said).map(move |nth| nth < said - weak.min(said))).collect()
}

/// One calendar day.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DayPoint {
    pub date: String,
    /// Speech: the words that counted and how many were accepted, when the day was scored.
    pub spoken: Option<(u32, u32)>,
    /// Speech: the day's score, as score times words and those words, so that days add up.
    pub score_sum: f64,
    pub score_words: u32,
}

impl DayPoint {
    /// How the day's speech was said, on the scale of a practice try.
    pub fn score(&self) -> Option<f64> {
        (self.score_words > 0).then(|| self.score_sum / f64::from(self.score_words))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Standing {
    #[serde(flatten)]
    pub scoring: Scoring,
    pub today: String,
    /// Every day from the first one kept to today, the oldest first. Empty with no history.
    pub days: Vec<DayPoint>,
    /// By word.
    pub words: Vec<WordStanding>,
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
}

/// The order a list of words is put in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WordOrder {
    /// By the word, as a dictionary has them.
    #[default]
    Alphabet,
    /// By how often the word came out right in speech, the least often first. Settings of
    /// 0.3.0 can name the reverse of it: a word this app does not know would have all of
    /// them read as none.
    #[serde(alias = "highest")]
    Lowest,
}

impl WordOrder {
    pub const ALL: [WordOrder; 2] = [WordOrder::Alphabet, WordOrder::Lowest];
}

/// A bookmarked word and how it comes out in speech.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Marked {
    pub word: String,
    /// Over the days asked for: the times said and counted, and the times weak. Both 0 for
    /// a word not said in them.
    pub said: u32,
    pub weak: u32,
    /// Each of those times, the oldest first ([`turns`]).
    pub turns: Vec<bool>,
    /// The same counts over as many days before those.
    pub before_said: u32,
    pub before_weak: u32,
}

impl Marked {
    pub fn right(&self) -> Option<f64> {
        right(self.said, self.weak)
    }

    /// The same in the days before, when the word was said often enough on both sides to
    /// compare, as the Summary compares one ([`crate::trend::ENOUGH`]).
    pub fn before(&self) -> Option<f64> {
        (self.said >= crate::trend::ENOUGH && self.before_said >= crate::trend::ENOUGH).then(|| right(self.before_said, self.before_weak)).flatten()
    }
}

/// The bookmarked words in `order`, each as it came out on the days from `first` to `last`:
/// the week the list of words to work on is of, so that a word has one number wherever it is
/// shown. A word not said in them has nothing to be placed by: it comes after the others,
/// by the word.
pub fn marked(standing: &Standing, order: WordOrder, first: &str, last: &str) -> Vec<Marked> {
    let between = |days: &[WordDay], first: &str, last: &str| {
        days.iter().filter(|day| day.date.as_str() >= first && day.date.as_str() <= last).fold((0, 0), |(said, weak), day| (said + day.said, weak + day.weak))
    };
    // As many days as these, up to the day before them.
    let earlier = day(first).zip(day(last)).and_then(|(first, last)| {
        let end = first.pred_opt()?;
        let write = |day: NaiveDate| day.format("%Y-%m-%d").to_string();
        Some((write(end - (last - first)), write(end)))
    });
    let mut words: Vec<Marked> = standing
        .bookmarks
        .iter()
        .map(|word| {
            let days = standing.word(word).map_or(&[][..], |known| &known.days);
            let (said, weak) = between(days, first, last);
            let (before_said, before_weak) = earlier.as_ref().map_or((0, 0), |(first, last)| between(days, first, last));
            let inside = days.iter().filter(|day| day.date.as_str() >= first && day.date.as_str() <= last);
            Marked { word: word.clone(), said, weak, turns: turns(inside.map(|day| (day.said, day.weak))), before_said, before_weak }
        })
        .collect();
    let by_word = |a: &Marked, b: &Marked| a.word.to_lowercase().cmp(&b.word.to_lowercase());
    match order {
        WordOrder::Alphabet => words.sort_by(by_word),
        WordOrder::Lowest => words.sort_by(|a, b| match (a.right(), b.right()) {
            (Some(x), Some(y)) => x.total_cmp(&y).then_with(|| by_word(a, b)),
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

fn stand(days: Vec<WordDay>) -> WordStanding {
    let practised: Vec<&WordDay> = days.iter().filter(|day| day.tries > 0).collect();
    WordStanding {
        word: days.first().map(|day| day.word.clone()).unwrap_or_default(),
        said: days.iter().map(|day| day.said).sum(),
        weak: days.iter().map(|day| day.weak).sum(),
        practised_days: practised.len() as u32,
        last_practised: practised.last().map(|day| day.date.clone()),
        days,
    }
}

/// The days, from the first one kept to `today` with none left out: a day with nothing in
/// it is a gap in a chart.
fn day_points(rows: &[WordDay], totals: &[DayTotal], today: &str) -> Vec<DayPoint> {
    let spoken: BTreeMap<&str, &DayTotal> = totals.iter().map(|total| (total.date.as_str(), total)).collect();
    let usual = usual_accent(totals);
    let first = rows.iter().map(|row| row.date.as_str()).chain(spoken.keys().copied()).min().and_then(day);
    let (Some(first), Some(last)) = (first, day(today)) else { return Vec::new() };
    first
        .iter_days()
        .take_while(|at| *at <= last)
        .map(|at| {
            let date = at.format("%Y-%m-%d").to_string();
            let said = spoken.get(date.as_str());
            DayPoint {
                spoken: said.filter(|total| total.words > 0).map(|total| (total.words, total.accepted)),
                score_sum: said.and_then(|total| Some(total.score(usual)? * f64::from(total.rated))).unwrap_or(0.0),
                score_words: said.map_or(0, |total| total.rated),
                date,
            }
        })
        .collect()
}

/// Where a person stands, from the rows of one engine in one language.
pub fn standing(by: Scoring, rows: &[WordDay], totals: &[DayTotal], today: &str) -> Standing {
    let mut by_word: BTreeMap<&str, Vec<WordDay>> = BTreeMap::new();
    for row in rows {
        by_word.entry(row.word.as_str()).or_default().push(row.clone());
    }
    let words: Vec<WordStanding> = by_word
        .into_values()
        .map(|mut days| {
            days.sort_by(|a, b| a.date.cmp(&b.date));
            stand(days)
        })
        .collect();
    Standing {
        scoring: by,
        today: today.to_owned(),
        days: day_points(rows, totals, today),
        words,
        bookmarks: Vec::new(),
    }
}

/// Where a person stands in the language they practise, from what is kept: with the engine
/// chosen when it has a history, else with another that has (the standing names its
/// engine), else with the one chosen and nothing to show. An engine that was chosen a
/// moment ago has no history yet, and the one the person has is not to seem lost.
pub fn load(db: &Db, settings: &Settings, today: &str) -> Result<Standing> {
    let chosen = load_by(db, settings, today, settings.scoring())?;
    if !chosen.days.is_empty() {
        return Ok(chosen);
    }
    for by in settings.scoring().first().skip(1) {
        let other = load_by(db, settings, today, by)?;
        if !other.days.is_empty() {
            return Ok(other);
        }
    }
    Ok(chosen)
}

/// Where a person stands by `by`'s numbers alone. The words they asked to have left out
/// are left out here too.
pub fn load_by(db: &Db, settings: &Settings, today: &str, by: Scoring) -> Result<Standing> {
    let mut rows = word_days(db, by)?;
    rows.retain(|row| !settings.ignores(&row.word) && !by.language.is_shorthand(&row.word));
    let totals = day_totals(db, by)?;
    let mut standing = standing(by, &rows, &totals, today);
    standing.bookmarks = bookmarks(db, by.language)?;
    Ok(standing)
}

/// The words of a language that are bookmarked, by word.
pub fn bookmarks(db: &Db, language: Language) -> Result<Vec<String>> {
    let mut stmt = db.conn().prepare("SELECT word FROM bookmarks WHERE language = ?1 AND marked = 1 ORDER BY word")?;
    let rows = stmt.query_map([language.id()], |row| row.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// The words the history and the bookmarks hold whose sounds have not been looked up, by
/// language.
pub fn unspelled(db: &Db) -> Result<Vec<(Language, Vec<String>)>> {
    let mut stmt = db.conn().prepare(
        "SELECT word FROM (SELECT word FROM word_days WHERE language = ?1
                           UNION SELECT word FROM other_word_days WHERE language = ?1
                           UNION SELECT word FROM bookmarks WHERE language = ?1 AND marked = 1)
          WHERE word NOT IN (SELECT word FROM word_sounds WHERE language = ?1) ORDER BY word",
    )?;
    let mut all = Vec::new();
    for language in Language::ALL {
        let mut words: Vec<String> = stmt.query_map([language.id()], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?;
        words.retain(|word| !language.is_shorthand(word));
        if !words.is_empty() {
            all.push((language, words));
        }
    }
    Ok(all)
}

/// Looks up the sounds of `words` and keeps them beside the history, so that a word is
/// written out in them after its recordings have gone. A word the dictionary has not got is
/// kept with none, and is not asked about again.
pub fn spell(db: &mut Db, language: Language, words: &[String], speller: &mut dyn Speller) -> Result<()> {
    let sounds = speller.sounds(words, language)?;
    let tx = db.conn_mut().transaction()?;
    {
        let mut insert = tx.prepare("INSERT OR REPLACE INTO word_sounds (language, word, sounds) VALUES (?1, ?2, ?3)")?;
        for (word, sounds) in words.iter().zip(&sounds) {
            insert.execute(params![language.id(), word, serde_json::to_string(sounds)?])?;
        }
    }
    tx.commit()?;
    Ok(())
}

/// The sounds of a word as they were looked up, where the dictionary had it.
pub fn sounds_of(db: &Db, language: Language, word: &str) -> Result<Option<Vec<String>>> {
    let kept: Option<String> = db
        .conn()
        .query_row("SELECT sounds FROM word_sounds WHERE language = ?1 AND word = ?2", params![language.id(), word], |row| row.get(0))
        .optional()?;
    let sounds: Option<Vec<String>> = kept.map(|json| serde_json::from_str(&json)).transpose()?;
    Ok(sounds.filter(|sounds| !sounds.is_empty()))
}

/// Takes away the sounds of the words that neither the history nor the bookmarks hold any
/// longer: a word that is listed nowhere else is not to be found here.
pub(crate) fn forget_sounds(conn: &rusqlite::Connection) -> Result<()> {
    conn.execute(
        "DELETE FROM word_sounds
          WHERE NOT EXISTS (SELECT 1 FROM word_days d WHERE d.language = word_sounds.language AND d.word = word_sounds.word)
            AND NOT EXISTS (SELECT 1 FROM other_word_days o WHERE o.language = word_sounds.language AND o.word = word_sounds.word)
            AND NOT EXISTS (SELECT 1 FROM bookmarks b WHERE b.language = word_sounds.language AND b.word = word_sounds.word AND b.marked = 1)",
        [],
    )?;
    Ok(())
}

/// How long it is remembered that a word was taken off the bookmarks, for the copy to tell
/// another Mac, which has it still. After that the word is nowhere.
const TAKEN_OFF_DAYS: i64 = 30;
const DAY_MS: i64 = 86_400_000;

/// When a bookmark changed, as a copy has it, by the day: a build from before schema 16 wrote
/// the time of day into the copy, and it would come back from there. What this one adds to a
/// day is a count of that day's changes, which never comes near a second's worth.
fn by_the_day(changed_at: UnixMillis) -> UnixMillis {
    let past = changed_at.rem_euclid(DAY_MS);
    if past < 1_000 { changed_at } else { changed_at - past }
}

/// Puts a bookmark on a word of a language, or takes it off. One that is taken off is gone,
/// but for the word that it was where a copy has to be told ([`TAKEN_OFF_DAYS`]). When it
/// changed is kept by the day and not by the hour, and a second change of the day comes after
/// the first by one: a copy has to be told which of the two was the last.
pub fn set_bookmark(db: &Db, language: Language, word: &str, marked: bool, now: UnixMillis) -> Result<()> {
    if !marked && !db.load_settings()?.history_copy {
        db.conn().execute("DELETE FROM bookmarks WHERE language = ?1 AND word = ?2", params![language.id(), word])?;
        return Ok(());
    }
    let now = now - now.rem_euclid(DAY_MS);
    db.conn().execute(
        "INSERT INTO bookmarks (language, word, marked, changed_at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (language, word) DO UPDATE SET marked = excluded.marked, changed_at = MAX(excluded.changed_at, changed_at + 1)",
        params![language.id(), word, marked, now],
    )?;
    Ok(())
}

/// Forgets the words taken off the bookmarks long enough ago ([`TAKEN_OFF_DAYS`]).
pub(crate) fn forget_taken_off(conn: &rusqlite::Connection, now: UnixMillis) -> Result<()> {
    conn.execute("DELETE FROM bookmarks WHERE marked = 0 AND changed_at < ?1", [now - TAKEN_OFF_DAYS * DAY_MS])?;
    Ok(())
}

/// Where a person stands as JSON: the whole model, for a UI that is not this program.
pub fn to_json(standing: &Standing) -> Result<String> {
    Ok(serde_json::to_string_pretty(standing)?)
}

/// Where a statistic is read from: this Mac's own `table`, or with the numbers of the person's
/// other Macs added to it, once there are any. A person is one, on however many Macs they
/// speak: whatever is shown is the sum. What is counted here is counted into the table itself.
fn of_every_mac(db: &Db, table: &str) -> Result<String> {
    let others: bool = db.conn().query_row("SELECT EXISTS (SELECT 1 FROM macs)", [], |row| row.get(0))?;
    Ok(if others { format!("all_{table}") } else { table.to_owned() })
}

/// The rows kept of one engine in one language, by word and day, of every Mac together. They
/// are read after every try, and a year has tens of thousands: both tables are read in one order and
/// joined, where a view had them sorted once more and took four times as long.
pub fn word_days(db: &Db, by: Scoring) -> Result<Vec<WordDay>> {
    let (own, others) = (word_days_in(db, by, "word_days")?, word_days_in(db, by, "other_word_days")?);
    if others.is_empty() {
        return Ok(own);
    }
    let mut all: Vec<WordDay> = Vec::with_capacity(own.len() + others.len());
    let (mut own, mut others) = (own.into_iter().peekable(), others.into_iter().peekable());
    loop {
        let own_first = match (own.peek(), others.peek()) {
            (None, None) => return Ok(all),
            (Some(_), None) => true,
            (None, Some(_)) => false,
            // This Mac's first, of the same day: of the last tries it says its own.
            (Some(own), Some(other)) => (&own.word, &own.date) <= (&other.word, &other.date),
        };
        let Some(next) = (if own_first { own.next() } else { others.next() }) else { return Ok(all) };
        match all.last_mut().filter(|last| last.date == next.date && last.word == next.word) {
            Some(day) => day.add(&next),
            None => all.push(next),
        }
    }
}

/// The rows of one of the two tables that hold words by the day, by word and day.
fn word_days_in(db: &Db, by: Scoring, table: &str) -> Result<Vec<WordDay>> {
    let mut stmt = db.conn().prepare(&format!(
        "SELECT date, word, said, weak, tries, rating_sum, best, last FROM {table}
         WHERE language = ?1 AND engine = ?2 ORDER BY word, date",
    ))?;
    let rows = stmt.query_map([by.language.id(), by.engine()], |row| {
        Ok(WordDay {
            date: row.get(0)?,
            scoring: by,
            word: row.get(1)?,
            said: row.get(2)?,
            weak: row.get(3)?,
            tries: row.get(4)?,
            rating_sum: row.get(5)?,
            best: row.get(6)?,
            last: row.get(7)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn day_totals(db: &Db, by: Scoring) -> Result<Vec<DayTotal>> {
    let table = of_every_mac(db, "day_totals")?;
    let mut stmt = db.conn().prepare(&format!(
        "SELECT d.date, d.words, d.accepted, d.rating_sum, d.rated, COALESCE(a.native_sum, 0.0), COALESCE(a.native_words, 0)
           FROM {table} d LEFT JOIN {table} a ON a.date = d.date AND a.language = d.language AND a.engine = ?3
          WHERE d.language = ?1 AND d.engine = ?2 ORDER BY d.date",
    ))?;
    let rows = stmt.query_map([by.language.id(), by.engine(), by.accent_by().engine()], |row| {
        Ok(DayTotal {
            date: row.get(0)?,
            scoring: by,
            words: row.get(1)?,
            accepted: row.get(2)?,
            rating_sum: row.get(3)?,
            rated: row.get(4)?,
            native_sum: row.get(5)?,
            native_words: row.get(6)?,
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
    by: Scoring,
    words: &[(String, u32, u32)],
    counted: u32,
    accepted: u32,
    keep_words: bool,
) -> Result<()> {
    let (language, engine) = (by.language.id(), by.engine());
    let tx = db.conn_mut().transaction()?;
    tx.execute(
        "INSERT INTO day_totals (date, language, engine, words, accepted) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (date, language, engine) DO UPDATE SET words = excluded.words, accepted = excluded.accepted",
        params![date, language, engine, counted, accepted],
    )?;
    if keep_words {
        tx.execute(
            "DELETE FROM word_days WHERE date = ?1 AND language = ?2 AND engine = ?3 AND tries = 0",
            params![date, language, engine],
        )?;
        tx.execute(
            "UPDATE word_days SET said = 0, weak = 0 WHERE date = ?1 AND language = ?2 AND engine = ?3",
            params![date, language, engine],
        )?;
        let mut insert = tx.prepare(
            "INSERT INTO word_days (date, language, engine, word, said, weak)
             SELECT ?1, ?2, ?3, ?4, ?5, ?6
              WHERE ?6 > 0 OR EXISTS (SELECT 1 FROM word_days WHERE language = ?2 AND engine = ?3 AND word = ?4)
                 OR EXISTS (SELECT 1 FROM other_word_days WHERE language = ?2 AND engine = ?3 AND word = ?4)
                 OR EXISTS (SELECT 1 FROM bookmarks WHERE language = ?2 AND word = ?4 AND marked = 1)
             ON CONFLICT (date, language, engine, word) DO UPDATE SET said = excluded.said, weak = excluded.weak",
        )?;
        for (word, said, weak) in words {
            insert.execute(params![date, language, engine, word, said, weak])?;
        }
    }
    tx.commit()?;
    Ok(())
}

/// Keeps a day's speech from the words scored on it.
pub fn record_day(db: &mut Db, date: &str, by: Scoring, settings: &Settings) -> Result<()> {
    let rows = db.scored_words(by, date, date)?;
    record_words(db, date, by, &rows, settings)
}

/// Keeps a day's speech from the words an engine scored, already read: those of `date`
/// among `rows` are counted the way the report counts them.
pub(crate) fn record_words(db: &mut Db, date: &str, by: Scoring, rows: &[WordRow], settings: &Settings) -> Result<()> {
    // What was said before the history was cleared is not kept again, whoever scores it now.
    let since = said_since(db)?;
    if !said_on(db, date, by, since)? {
        return Ok(());
    }
    // A run may have begun before the person turned the history off.
    let keeps = settings.keep_history && db.load_settings()?.keep_history;
    let (kept, counted) = kept_and_counted(db, date, by, since)?;
    if kept >= counted {
        let tally = report::tally(&said_from(rows, since), date, by.language, settings);
        record_speech(db, date, by, &tally.words, tally.counted, tally.accepted, keeps)?;
    }
    record_rating(db, date, by)?;
    if keeps {
        take_in_kept_days(db, by, settings)?;
    }
    Ok(())
}

/// The words among `rows` said from `since` on.
fn said_from(rows: &[WordRow], since: UnixMillis) -> std::borrow::Cow<'_, [WordRow]> {
    match rows.iter().all(|row| row.clip_started_at >= since) {
        true => rows.into(),
        false => rows.iter().filter(|row| row.clip_started_at >= since).cloned().collect::<Vec<_>>().into(),
    }
}

/// Whether anything `by` scored was said on `date`, and from `since` on.
fn said_on(db: &Db, date: &str, by: Scoring, since: UnixMillis) -> Result<bool> {
    Ok(db.conn().query_row(
        &format!(
            "SELECT EXISTS (SELECT 1 FROM clips c WHERE c.local_date = ?1 AND c.language = ?2 AND c.started_at >= ?4 AND {}
                             AND (EXISTS (SELECT 1 FROM clip_ratings r WHERE r.clip_id = c.id AND r.engine = ?3)
                               OR EXISTS (SELECT 1 FROM word_scores w WHERE w.clip_id = c.id AND w.engine = ?3)))",
            crate::db::SPEECH
        ),
        params![date, by.language.id(), by.engine(), since],
        |row| row.get(0),
    )?)
}

/// How many words of a day's speech are still kept with a rating, and how many its rating in
/// the history was made of. A day's clips go a few at a time, and what is left of one that is
/// scored again is not the day: its counts stay, as its rating does ([`record_rating`]). And a
/// day with more kept than counted was not finished: the app ended between the two.
fn kept_and_counted(db: &Db, date: &str, by: Scoring, since: UnixMillis) -> Result<(u32, u32)> {
    Ok(db.conn().query_row(
        &format!(
            "SELECT (SELECT COALESCE(SUM(r.words), 0) FROM clip_ratings r JOIN clips c ON c.id = r.clip_id
                      WHERE c.local_date = ?1 AND c.language = ?2 AND r.engine = ?3 AND c.started_at >= ?4 AND {}),
                    COALESCE((SELECT rated FROM day_totals WHERE date = ?1 AND language = ?2 AND engine = ?3), 0)",
            crate::db::SPEECH
        ),
        params![date, by.language.id(), by.engine(), since],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?)
}

/// The words the history follows, in `by`'s language: those it has a day of from `by`'s
/// engine, on this Mac or on another, and the bookmarked ones. A word that gave trouble at work
/// and comes out right at home is right that often.
fn words_followed(db: &Db, by: Scoring) -> Result<std::collections::HashSet<String>> {
    let mut stmt = db.conn().prepare(
        "SELECT word FROM word_days WHERE language = ?1 AND engine = ?2
         UNION SELECT word FROM other_word_days WHERE language = ?1 AND engine = ?2
         UNION SELECT word FROM bookmarks WHERE language = ?1 AND marked = 1",
    )?;
    let rows = stmt.query_map([by.language.id(), by.engine()], |row| row.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Gives each word the history follows the days it was said on, among those the history
/// has taken in and whose recordings are still kept: a word that came out right six times
/// and then weak once came out right six times of seven that week, and not none of one.
/// The same goes for a word that is followed since it was practised, bookmarked or brought
/// by a copy. Only a day the word has no speech on is written: what a day's row holds was
/// counted when more of the day was kept, since a day's clips go a few at a time.
fn take_in_kept_days(db: &mut Db, by: Scoring, settings: &Settings) -> Result<()> {
    let words = words_followed(db, by)?;
    if words.is_empty() {
        return Ok(());
    }
    let since = said_since(db)?;
    let mut days = Vec::new();
    for day in db.scored_dates(by)? {
        let known: Option<i64> = db
            .conn()
            .query_row(
                "SELECT 1 FROM day_totals WHERE date = ?1 AND language = ?2 AND engine = ?3",
                params![day, by.language.id(), by.engine()],
                |row| row.get(0),
            )
            .optional()?;
        // A day not taken in yet is taken whole when its turn comes, these words with it.
        if known.is_some() && said_on(db, &day, by, since)? {
            days.push(day);
        }
    }
    let (Some(first), Some(last)) = (days.iter().min().cloned(), days.iter().max().cloned()) else { return Ok(()) };
    let rows = db.scored_words(by, &first, &last)?;
    let rows = said_from(&rows, since);
    let tx = db.conn_mut().transaction()?;
    {
        let mut insert = tx.prepare(
            "INSERT INTO word_days (date, language, engine, word, said, weak) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (date, language, engine, word) DO UPDATE SET said = excluded.said, weak = excluded.weak
             WHERE word_days.said = 0",
        )?;
        for day in &days {
            let tally = report::tally(&rows, day, by.language, settings);
            for (word, said, weak) in tally.words.iter().filter(|(word, _, _)| words.contains(word)) {
                insert.execute(params![day, by.language.id(), by.engine(), word, said, weak])?;
            }
        }
    }
    tx.commit()?;
    Ok(())
}

/// Keeps how native a day's speech sounded, unless what is kept of the day is of more words.
/// Of as many it is a later measurement of the same.
const KEEP_NATIVE: &str = "INSERT INTO day_totals (date, language, engine, words, accepted, native_sum, native_words)
     VALUES (?1, ?2, ?3, 0, 0, ?4, ?5)
     ON CONFLICT (date, language, engine) DO UPDATE SET native_sum = excluded.native_sum, native_words = excluded.native_words
     WHERE excluded.native_words >= native_words";
/// The same from a copy, where as many is what is here already.
const TAKE_NATIVE: &str = "INSERT INTO day_totals (date, language, engine, words, accepted, native_sum, native_words)
     VALUES (?1, ?2, ?3, 0, 0, ?4, ?5)
     ON CONFLICT (date, language, engine) DO UPDATE SET native_sum = excluded.native_sum, native_words = excluded.native_words
     WHERE excluded.native_words > native_words";

/// Keeps how a day's speech was said: the ratings of its clips, added up. It is the one
/// number of a day meant to be looked at years later, so a day's rating is never replaced
/// by one made of fewer words (the day's clips go a few at a time once they are a week old).
pub fn record_rating(db: &Db, date: &str, by: Scoring) -> Result<()> {
    let (language, engine) = (by.language.id(), by.engine());
    let (sum, words, native, native_words): (f64, u32, f64, u32) = db.conn().query_row(
        &format!(
            "SELECT COALESCE(SUM(r.rating_sum), 0.0), COALESCE(SUM(r.words), 0),
                    COALESCE(SUM(r.native_sum), 0.0), COALESCE(SUM(MAX(r.native_words, 0)), 0) FROM clip_ratings r
               JOIN clips c ON c.id = r.clip_id
              WHERE c.local_date = ?1 AND c.language = ?2 AND r.engine = ?3 AND c.started_at >= ?4 AND {}",
            crate::db::SPEECH
        ),
        params![date, language, engine, said_since(db)?],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    )?;
    if words > 0 {
        db.conn().execute(
            "INSERT INTO day_totals (date, language, engine, words, accepted, rating_sum, rated) VALUES (?1, ?2, ?3, 0, 0, ?4, ?5)
             ON CONFLICT (date, language, engine) DO UPDATE SET rating_sum = excluded.rating_sum, rated = excluded.rated
             WHERE excluded.rated >= rated",
            params![date, language, engine, sum, words],
        )?;
    }
    if native_words > 0 {
        db.conn().execute(KEEP_NATIVE, params![date, language, engine, native, native_words])?;
    }
    record_hours(db, date, by, Recount::AsMany)
}

/// Whether hours counted anew take the place of the ones kept when both are of as many words: a
/// day that was scored again is a later measurement of the same, and one that is only looked
/// through is the same.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Recount {
    AsMany,
    More,
}

/// The kinds of speech an hour is kept of (`hour_totals.kind`): the day's own, and what was
/// said into the Practice page, freely or from a text.
const SPOKEN: &str = "speech";
const PRACTISED_TALKING: &str = "talk";
const PRACTISED_READING: &str = "read";

/// Keeps a day by its hours, for each kind of speech: how long it was, and the ratings of its
/// clips added up. The clips go with the retention and these numbers do not. They are of the
/// whole day or not taken: a day's clips go a few at a time, and what is left of one is never put in its
/// place; nor are hours of it added to others that a Mac in another time zone counted.
pub(crate) fn record_hours(db: &Db, date: &str, by: Scoring, recount: Recount) -> Result<()> {
    let (language, engine) = (by.language.id(), by.engine());
    let mut stmt = db.conn().prepare_cached(&format!(
        "SELECT c.started_at, c.duration_ms, r.rating_sum, r.words, r.native_sum, MAX(r.native_words, 0),
                CASE WHEN {} THEN '{SPOKEN}' WHEN t.model = '{}' THEN '{PRACTISED_READING}' ELSE '{PRACTISED_TALKING}' END
           FROM clip_ratings r JOIN clips c ON c.id = r.clip_id LEFT JOIN transcripts t ON t.clip_id = c.id
          WHERE c.local_date = ?1 AND c.language = ?2 AND r.engine = ?3 AND c.started_at >= ?4",
        crate::db::SPEECH,
        crate::session::READ,
    ))?;
    let clips = stmt.query_map(params![date, language, engine, said_since(db)?], |row| {
        let rating = ClipRating { rating_sum: row.get(2)?, rated: row.get(3)?, native_sum: row.get(4)?, native_words: row.get(5)? };
        Ok((row.get::<_, UnixMillis>(0)?, row.get::<_, i64>(1)?, rating, row.get::<_, String>(6)?))
    })?;
    let mut kinds: BTreeMap<String, BTreeMap<u32, (i64, ClipRating)>> = BTreeMap::new();
    for clip in clips {
        let (started_at, spoken_ms, rating, kind) = clip?;
        let hour = kinds.entry(kind).or_default().entry(chrono::Timelike::hour(&crate::paths::local_time(started_at))).or_default();
        hour.0 += spoken_ms;
        hour.1 += rating;
    }
    for (kind, hours) in kinds {
        let counted = hours.values().fold((0, 0), |(rated, native), (_, hour)| (rated + hour.rated, native + hour.native_words));
        let kept: (u32, u32) = db.conn().query_row(
            "SELECT COALESCE(SUM(rated), 0), COALESCE(SUM(native_words), 0) FROM hour_totals
              WHERE date = ?1 AND language = ?2 AND engine = ?3 AND kind = ?4",
            params![date, language, engine, kind],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        // First by the words that were rated, then by those an accent was told by.
        if counted < kept || (counted == kept && recount == Recount::More) {
            continue;
        }
        let tx = db.conn().unchecked_transaction()?;
        tx.execute("DELETE FROM hour_totals WHERE date = ?1 AND language = ?2 AND engine = ?3 AND kind = ?4", params![date, language, engine, kind])?;
        for (hour, (spoken_ms, rating)) in hours {
            tx.execute(
                "INSERT INTO hour_totals (date, hour, language, engine, kind, spoken_ms, rating_sum, rated, native_sum, native_words)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![date, hour, language, engine, kind, spoken_ms, rating.rating_sum, rating.rated, rating.native_sum, rating.native_words],
            )?;
        }
        tx.commit()?;
    }
    Ok(())
}

/// Keeps the hours of every day that has rated clips begun before `before`, where they are not
/// kept yet: before those clips are deleted, and once for the days from before hours were kept.
pub(crate) fn keep_hours(db: &Db, before: UnixMillis) -> Result<()> {
    let mut stmt = db.conn().prepare(
        "SELECT DISTINCT c.local_date, c.language, r.engine FROM clip_ratings r JOIN clips c ON c.id = r.clip_id WHERE c.started_at < ?1",
    )?;
    let days: std::collections::HashSet<(String, String, String)> =
        stmt.query_map([before], |row| Ok((row.get(0)?, row.get::<_, Option<String>>(1)?.unwrap_or_default(), row.get(2)?)))?.collect::<rusqlite::Result<_>>()?;
    for by in Language::ALL.into_iter().flat_map(Scoring::all) {
        for (date, ..) in days.iter().filter(|(_, language, engine)| language == by.language.id() && engine == by.engine()) {
            record_hours(db, date, by, Recount::More)?;
        }
    }
    Ok(())
}

/// An hour of a day's speech: the hour on the clock (0 to 23) and its score, as score times
/// words and those words.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct HourPoint {
    pub hour: u32,
    pub score_sum: f64,
    pub score_words: u32,
}

/// A day's speech by the hour ([`record_hours`]).
pub fn hours(db: &Db, by: Scoring, date: &str) -> Result<Vec<HourPoint>> {
    let table = of_every_mac(db, "hour_totals")?;
    let mut stmt = db.conn().prepare(&format!(
        "SELECT h.hour, h.rating_sum, h.rated, COALESCE(a.native_sum, 0.0), COALESCE(a.native_words, 0)
           FROM {table} h
           LEFT JOIN {table} a ON a.date = h.date AND a.hour = h.hour AND a.language = h.language AND a.kind = h.kind AND a.engine = ?4
          WHERE h.date = ?1 AND h.language = ?2 AND h.engine = ?3 AND h.kind = ?5 AND h.rated > 0
          ORDER BY h.hour",
    ))?;
    let kept = stmt.query_map(params![date, by.language.id(), by.engine(), by.accent_by().engine(), SPOKEN], |row| {
        Ok((row.get::<_, u32>(0)?, ClipRating { rating_sum: row.get(1)?, rated: row.get(2)?, native_sum: row.get(3)?, native_words: row.get(4)? }))
    })?;
    let by_hour: Vec<(u32, ClipRating)> = kept.collect::<rusqlite::Result<_>>()?;
    let mut day = ClipRating::default();
    by_hour.iter().for_each(|(_, rating)| day += *rating);
    // An hour of a few words has the accent of its day, and a day of them the usual one.
    let usual = match day.native() {
        Some(native) => Some(native),
        None => self::usual(db, by)?,
    };
    let score = |rating: &ClipRating| rating.score(by, usual, Manner::Talking);
    Ok(by_hour
        .iter()
        .filter_map(|(hour, rating)| Some(HourPoint { hour: *hour, score_sum: score(rating)? * f64::from(rating.rated), score_words: rating.rated }))
        .collect())
}

/// Brings the history up to date with what is scored, for each engine in each language.
/// Every scored day that has no totals yet is kept, the oldest first: the days scored
/// before there was a history. So is one that has more scored than its totals were made of:
/// the app ended before it was renewed. Then each word the history follows gets the kept days it
/// was said on, which a word practised, bookmarked or brought by a copy since the last
/// scoring does not have yet. Gives how many days it took in.
pub fn catch_up(db: &mut Db, settings: &Settings) -> Result<usize> {
    let mut taken = 0;
    // What was said before the history was cleared is what was cleared: its recordings are
    // still kept for their week, and it is not history again for that.
    let since = said_since(db)?;
    for by in Language::ALL.into_iter().flat_map(Scoring::all) {
        let mut dates = db.scored_dates(by)?;
        dates.reverse();
        for date in dates {
            if !said_on(db, &date, by, since)? {
                continue;
            }
            let known: Option<i64> = db
                .conn()
                .query_row(
                    "SELECT 1 FROM day_totals WHERE date = ?1 AND language = ?2 AND engine = ?3",
                    params![date, by.language.id(), by.engine()],
                    |row| row.get(0),
                )
                .optional()?;
            let (kept, counted) = kept_and_counted(db, &date, by, since)?;
            if known.is_none() || kept > counted {
                record_day(db, &date, by, settings)?;
                taken += 1;
            }
        }
        if settings.keep_history {
            take_in_kept_days(db, by, settings)?;
        }
    }
    keep_hours(db, UnixMillis::MAX)?;
    Ok(taken)
}

/// Adds a practice try to its day, and gives the best try of the word before this one.
pub fn record_try(db: &Db, date: &str, by: Scoring, word: &str, rating: f64) -> Result<Option<f64>> {
    let (language, engine) = (by.language.id(), by.engine());
    let best: Option<f64> = db.conn().query_row(
        "SELECT MAX(best) FROM (SELECT best FROM word_days WHERE language = ?1 AND engine = ?2 AND word = ?3
                                UNION ALL SELECT best FROM other_word_days WHERE language = ?1 AND engine = ?2 AND word = ?3)",
        params![language, engine, word],
        |row| row.get(0),
    )?;
    db.conn().execute(
        "INSERT INTO word_days (date, language, engine, word, tries, rating_sum, best, last) VALUES (?1, ?2, ?3, ?4, 1, ?5, ?5, ?5)
         ON CONFLICT (date, language, engine, word) DO UPDATE SET tries = tries + 1, rating_sum = rating_sum + ?5,
             best = MAX(COALESCE(best, ?5), ?5), last = ?5",
        params![date, language, engine, word, rating],
    )?;
    Ok(best)
}

/// Notes that a word was practised on a day without a rating of its own: said in a line of
/// the person's speech, where the engine rates the line and gives the word a verdict. The
/// day counts as one the word was practised on; the ratings of its tries stay as they are.
pub fn note_practice(db: &Db, date: &str, by: Scoring, word: &str) -> Result<()> {
    db.conn().execute(
        "INSERT INTO word_days (date, language, engine, word, tries, rating_sum) VALUES (?1, ?2, ?3, ?4, 1, 0.0)
         ON CONFLICT (date, language, engine, word) DO UPDATE SET tries = tries + 1",
        params![date, by.language.id(), by.engine(), word],
    )?;
    Ok(())
}

/// The languages that have a history, in the order of the list: what a person has, in
/// whichever language they practise now.
pub fn languages(db: &Db) -> Result<Vec<Language>> {
    let mut stmt = db.conn().prepare("SELECT language FROM day_totals UNION SELECT language FROM word_days
                                         UNION SELECT language FROM other_day_totals UNION SELECT language FROM other_word_days")?;
    let kept: Vec<String> = stmt.query_map([], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?;
    Ok(Language::ALL.into_iter().filter(|language| kept.iter().any(|code| code == language.id())).collect())
}

/// Forgets the history: every word's days, the days' counts and the averages by sound.
/// Gives how many rows went. The bookmarks stay: a person put each one there, and takes
/// each one off. The words they took off go. `copied`: the person keeps a copy, and was
/// asked with that in mind: it tells their other Macs to clear theirs. A clearing from when there was
/// none is this Mac's alone, however late a copy is turned on.
pub fn clear(db: &mut Db, now: UnixMillis, copied: bool) -> Result<usize> {
    let tx = db.conn_mut().transaction()?;
    let mut gone = clear_up_to(&tx, now)?;
    // Whatever a clock that ran ahead left in days to come, too.
    for table in KEPT_BY_DAY {
        gone += tx.execute(&format!("DELETE FROM {table}"), [])?;
    }
    tx.execute("DELETE FROM bookmarks WHERE marked = 0", [])?;
    forget_sounds(&tx)?;
    if copied {
        tell_cleared(&tx, now)?;
    }
    tx.commit()?;
    Ok(gone)
}

/// The tables of the history that are kept by the day.
const KEPT_BY_DAY: [&str; 4] = ["word_days", "day_totals", "hour_totals", "progress_stats"];
/// The ones that hold what the other Macs counted, and the Macs: read again from their files.
const OF_OTHER_MACS: [&str; 4] = ["other_word_days", "other_day_totals", "other_hour_totals", "macs"];

/// Clears what the history has up to the instant `at`, by the days it is kept in, and keeps
/// that it did: what was cleared would else come back from the recordings still kept
/// ([`catch_up`]) and from a copy written before ([`merge`]).
fn clear_up_to(tx: &rusqlite::Transaction<'_>, at: UnixMillis) -> Result<usize> {
    let day = local_date(at);
    let mut gone = 0;
    for table in KEPT_BY_DAY {
        gone += tx.execute(&format!("DELETE FROM {table} WHERE date <= ?1"), [&day])?;
    }
    for table in OF_OTHER_MACS {
        tx.execute(&format!("DELETE FROM {table}"), [])?;
    }
    forget_sounds(tx)?;
    for (key, value) in [(CLEARED_KEY, day), (CLEARED_AT_KEY, at.to_string())] {
        tx.execute("INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = excluded.value", params![key, value])?;
    }
    Ok(gone)
}

/// Under these keys, beside the settings, are the day and the instant the history was last
/// cleared, and the instant of the last clearing that the other Macs are to be told of.
const CLEARED_KEY: &str = "history_cleared";
const CLEARED_AT_KEY: &str = "history_cleared_at";
const CLEARED_TOLD_KEY: &str = "history_cleared_told";

fn tell_cleared(tx: &rusqlite::Transaction<'_>, at: UnixMillis) -> Result<()> {
    tx.execute("INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = excluded.value", params![CLEARED_TOLD_KEY, at.to_string()])?;
    Ok(())
}

fn cleared_told(db: &Db) -> Result<Option<UnixMillis>> {
    let kept: Option<String> = db.conn().query_row("SELECT value FROM settings WHERE key = ?1", [CLEARED_TOLD_KEY], |row| row.get(0)).optional()?;
    Ok(kept.and_then(|at| at.parse().ok()))
}

/// When the history was last cleared.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cleared {
    pub on: String,
    pub at: UnixMillis,
}

/// When the history was last cleared, if it ever was. Nothing said before it comes back into
/// the history from the recordings still kept, and nothing of that day or of the days
/// before it from a copy, which is taken in by the day.
pub fn cleared(db: &Db) -> Result<Option<Cleared>> {
    let kept = |key: &str| db.conn().query_row("SELECT value FROM settings WHERE key = ?1", [key], |row| row.get::<_, String>(0)).optional();
    let Some(on) = kept(CLEARED_KEY)? else { return Ok(None) };
    // An earlier version kept the day alone: all of it is what was cleared.
    let end_of_day = || {
        let next = day(&on)?.succ_opt()?.and_time(chrono::NaiveTime::MIN);
        next.and_local_timezone(chrono::Local).earliest().map(|at| at.timestamp_millis())
    };
    let at = kept(CLEARED_AT_KEY)?.and_then(|at| at.parse().ok()).or_else(end_of_day).unwrap_or(UnixMillis::MAX);
    Ok(Some(Cleared { on, at }))
}

/// The instant from which what is said is history: that of the last clearing.
pub(crate) fn said_since(db: &Db) -> Result<UnixMillis> {
    Ok(cleared(db)?.map_or(UnixMillis::MIN, |cleared| cleared.at))
}

/// A word's day as the copy writes it: `[date, engine, word, said, weak, tries, rating_sum,
/// best, last]`.
pub type CopiedWordDay = (String, String, String, u32, u32, u32, f64, Option<f64>, Option<f64>);

/// An hour as the copy writes it: `[date, hour, engine, kind, spoken_ms, rating_sum, rated,
/// native_sum, native_words]`.
pub type CopiedHour = (String, u32, String, String, i64, f64, u32, f64, u32);

/// The history as one value: what the copy holds, a part for each language. Rows are
/// lists, in the order of the structs' fields, to keep a year of them small. Every statistic
/// that is kept is in it: the data folder is in no backup, because of the recordings, and what
/// a copy does not hold is lost with the Mac.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Copy {
    pub format: u32,
    pub written_at: UnixMillis,
    /// When the history was cleared, on whichever Mac: the others clear theirs up to it, or
    /// they would bring it all back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cleared_at: Option<UnixMillis>,
    /// The last day something may have come to this Mac from another through the one file they
    /// shared: the day it began a file of its own, or last found that one there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<String>,
    /// By the language's code.
    #[serde(default)]
    pub languages: BTreeMap<String, CopiedLanguage>,
}

/// What the copy holds of one language.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CopiedLanguage {
    pub word_days: Vec<CopiedWordDay>,
    /// `[date, engine, words, accepted]`
    pub day_totals: Vec<(String, String, u32, u32)>,
    /// `[date, engine, sound, average, count]`
    pub sounds: Vec<(String, String, String, f64, i64)>,
    /// `[word, marked, changed_at]`: a bookmark, or one taken off and when.
    pub bookmarks: Vec<(String, bool, UnixMillis)>,
    /// `[date, engine, rating_sum, rated]`: how a day's speech was said.
    pub day_ratings: Vec<(String, String, f64, u32)>,
    /// `[date, engine, native_sum, native_words]`: how native it sounded.
    pub day_nativeness: Vec<(String, String, f64, u32)>,
    /// The same by the hour, of speech and of practice.
    pub hours: Vec<CopiedHour>,
}

impl Copy {
    /// Reads a copy as a file holds it. One of format 1 has the rows of a single language,
    /// English, where a later one has its languages.
    pub fn from_json(bytes: &[u8]) -> Result<Copy> {
        let mut value: serde_json::Value = serde_json::from_slice(bytes)?;
        if value["format"] == 1 {
            let english: serde_json::Map<String, serde_json::Value> = ["word_days", "day_totals", "sounds", "bookmarks", "day_ratings"]
                .into_iter()
                .filter_map(|rows| Some((rows.to_owned(), value.get_mut(rows)?.take())))
                .collect();
            value["languages"] = serde_json::json!({ Language::English.id(): english });
        }
        Ok(serde_json::from_value(value)?)
    }
}

pub fn export(db: &Db, now: UnixMillis) -> Result<Copy> {
    // Every row as it is kept, whatever its language or engine: a copy written by this
    // build must not lose what a newer one put into the database.
    let mut copy = Copy { format: COPY_FORMAT, written_at: now, cleared_at: cleared_told(db)?, since: None, languages: BTreeMap::new() };
    let conn = db.conn();
    {
        let mut stmt = conn.prepare(
            "SELECT language, date, engine, word, said, weak, tries, rating_sum, best, last FROM word_days
              ORDER BY language, engine, word, date",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let day = (row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?, row.get(6)?, row.get(7)?, row.get(8)?, row.get(9)?);
            copy.languages.entry(row.get(0)?).or_default().word_days.push(day);
        }
    }
    {
        let mut stmt = conn
            .prepare("SELECT language, date, engine, words, accepted, rating_sum, rated, native_sum, native_words FROM day_totals
                       ORDER BY language, engine, date")?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let (date, engine, rated): (String, String, u32) = (row.get(1)?, row.get(2)?, row.get(6)?);
            let language = copy.languages.entry(row.get(0)?).or_default();
            if rated > 0 {
                language.day_ratings.push((date.clone(), engine.clone(), row.get(5)?, rated));
            }
            let native_words: u32 = row.get(8)?;
            if native_words > 0 {
                language.day_nativeness.push((date.clone(), engine.clone(), row.get(7)?, native_words));
            }
            language.day_totals.push((date, engine, row.get(3)?, row.get(4)?));
        }
    }
    {
        let mut stmt = conn.prepare(
            "SELECT language, date, hour, engine, kind, spoken_ms, rating_sum, rated, native_sum, native_words FROM hour_totals
              ORDER BY language, engine, kind, date, hour",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let hour = (row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?, row.get(6)?, row.get(7)?, row.get(8)?, row.get(9)?);
            copy.languages.entry(row.get(0)?).or_default().hours.push(hour);
        }
    }
    {
        let mut stmt = conn.prepare(
            "SELECT language, date, engine, key, avg_score, count FROM progress_stats WHERE kind = 'sound'
              ORDER BY language, date, engine, key",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let sound = (row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?);
            copy.languages.entry(row.get(0)?).or_default().sounds.push(sound);
        }
    }
    {
        let mut stmt = conn.prepare("SELECT language, word, marked, changed_at FROM bookmarks ORDER BY language, word")?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let bookmark = (row.get(1)?, row.get(2)?, row.get(3)?);
            copy.languages.entry(row.get(0)?).or_default().bookmarks.push(bookmark);
        }
    }
    Ok(copy)
}

/// Takes the one file the Macs shared into this Mac's own numbers: what it has and the
/// database has not. Where both have the same word on
/// the same day, the row with more behind it stays (more times said and tried): two Macs
/// that both heard a day cannot be added up, since neither knows what the other counted.
/// A bookmark is as it was last changed, on whichever side. A language or an engine this
/// build does not know is passed over. A history that was cleared on another Mac is cleared
/// here too. Gives how many rows were taken.
pub fn merge(db: &mut Db, copy: &Copy) -> Result<usize> {
    if copy.format > COPY_FORMAT {
        return Err(crate::Error::Invalid(format!(
            "the copy of the history is format {}, newer than this build knows ({COPY_FORMAT})",
            copy.format
        )));
    }
    // A copy written before the history was cleared, or by another Mac that still has
    // those days, does not bring them back to this one.
    let before = cleared(db)?;
    let tx = db.conn_mut().transaction()?;
    let cleared = clear_as_told(&tx, before, copy)?;
    let mut taken = 0;
    {
        let mut word = tx.prepare(
            "INSERT INTO word_days (date, language, engine, word, said, weak, tries, rating_sum, best, last)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT (date, language, engine, word) DO UPDATE SET said = excluded.said, weak = excluded.weak,
                 tries = excluded.tries, rating_sum = excluded.rating_sum, best = excluded.best, last = excluded.last
             WHERE excluded.said + excluded.tries > said + tries",
        )?;
        let mut total = tx.prepare(
            "INSERT INTO day_totals (date, language, engine, words, accepted) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (date, language, engine) DO UPDATE SET words = excluded.words, accepted = excluded.accepted
             WHERE excluded.words > words",
        )?;
        let mut rating = tx.prepare(
            "INSERT INTO day_totals (date, language, engine, words, accepted, rating_sum, rated) VALUES (?1, ?2, ?3, 0, 0, ?4, ?5)
             ON CONFLICT (date, language, engine) DO UPDATE SET rating_sum = excluded.rating_sum, rated = excluded.rated
             WHERE excluded.rated > rated",
        )?;
        let mut native = tx.prepare(TAKE_NATIVE)?;
        let mut sound = tx.prepare(
            "INSERT INTO progress_stats (date, kind, key, language, engine, avg_score, count) VALUES (?1, 'sound', ?4, ?2, ?3, ?5, ?6)
             ON CONFLICT (date, kind, key, language, engine) DO UPDATE SET avg_score = excluded.avg_score, count = excluded.count
             WHERE excluded.count > count",
        )?;
        for (language, rows) in &copy.languages {
            if Language::from_id(language).is_none() {
                continue;
            }
            let known = |date: &str, engine: &str| is_history(language, date, engine, cleared.as_ref());
            for (date, engine, name, said, weak, tries, rating_sum, best, last) in &rows.word_days {
                // A row with nothing behind it, or with a date that is none, is not history.
                if said + tries > 0 && known(date, engine) {
                    taken += word.execute(params![date, language, engine, name, said, (*weak).min(*said), tries, rating_sum, best, last])?;
                }
            }
            for (date, engine, words, accepted) in &rows.day_totals {
                if known(date, engine) {
                    taken += total.execute(params![date, language, engine, words, (*accepted).min(*words)])?;
                }
            }
            for (date, engine, sum, rated) in &rows.day_ratings {
                let whole = sum.is_finite() && *sum >= 0.0 && *sum <= f64::from(*rated) && *rated > 0;
                if whole && known(date, engine) {
                    taken += rating.execute(params![date, language, engine, sum, rated])?;
                }
            }
            for (date, engine, sum, words) in &rows.day_nativeness {
                if sum.is_finite() && *words > 0 && known(date, engine) {
                    taken += native.execute(params![date, language, engine, sum, words])?;
                }
            }
            // A day's hours are of one Mac, the one that heard more of the day: hours of two
            // put beside each other would be a day neither of them had.
            let mut days: BTreeMap<(&str, &str, &str), Vec<&CopiedHour>> = BTreeMap::new();
            for row in whole_hours(rows).filter(|(date, _, engine, ..)| known(date, engine)) {
                days.entry((&row.0, &row.2, &row.3)).or_default().push(row);
            }
            for ((date, engine, kind), hours) in days {
                let of_the_day = params![date, language, engine, kind];
                let here: Option<u32> =
                    tx.query_row("SELECT SUM(rated) FROM hour_totals WHERE date = ?1 AND language = ?2 AND engine = ?3 AND kind = ?4", of_the_day, |row| row.get(0))?;
                if here.is_some_and(|here| here >= hours.iter().map(|hour| hour.6).sum()) {
                    continue;
                }
                tx.execute("DELETE FROM hour_totals WHERE date = ?1 AND language = ?2 AND engine = ?3 AND kind = ?4", of_the_day)?;
                for (_, hour, _, _, spoken_ms, sum, rated, native, native_words) in hours {
                    taken += tx.execute(
                        "INSERT OR REPLACE INTO hour_totals (date, hour, language, engine, kind, spoken_ms, rating_sum, rated, native_sum, native_words)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                        params![date, hour, language, engine, kind, spoken_ms, sum, rated, native, native_words],
                    )?;
                }
            }
            for (date, engine, key, average, count) in &rows.sounds {
                if known(date, engine) {
                    taken += sound.execute(params![date, language, engine, key, average, count])?;
                }
            }
        }
    }
    taken += take_bookmarks(&tx, copy)?;
    tx.commit()?;
    Ok(taken)
}

/// Clears what this Mac has, where `copy` says that the history was cleared on another since it
/// was `cleared` here. Gives when it was cleared last, then.
fn clear_as_told(tx: &rusqlite::Transaction<'_>, cleared: Option<Cleared>, copy: &Copy) -> Result<Option<Cleared>> {
    let told = copy.cleared_at.filter(|at| *at <= crate::now_ms() + DAY_MS && cleared.as_ref().is_none_or(|cleared| cleared.at < *at));
    let Some(at) = told else { return Ok(cleared) };
    clear_up_to(tx, at)?;
    tell_cleared(tx, at)?;
    Ok(Some(Cleared { on: local_date(at), at }))
}

/// Whether a copy's row of `date` is history here: a day, by an engine that scores the
/// language, and since the history was `cleared`.
fn is_history(language: &str, date: &str, engine: &str, cleared: Option<&Cleared>) -> bool {
    day(date).is_some() && Scoring::from_ids(language, engine).is_some() && cleared.is_none_or(|cleared| date > cleared.on.as_str())
}

/// Takes in the bookmarks of `copy`: each is as it was last changed, on whichever Mac.
fn take_bookmarks(tx: &rusqlite::Transaction<'_>, copy: &Copy) -> Result<usize> {
    let mut bookmark = tx.prepare(
        "INSERT INTO bookmarks (language, word, marked, changed_at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (language, word) DO UPDATE SET marked = excluded.marked, changed_at = excluded.changed_at
         WHERE excluded.changed_at > changed_at OR (excluded.changed_at = changed_at AND excluded.marked < marked)",
    )?;
    let mut taken = 0;
    for (language, rows) in copy.languages.iter().filter(|(language, _)| Language::from_id(language).is_some()) {
        for (name, marked, changed_at) in rows.bookmarks.iter().filter(|(name, ..)| !name.is_empty()) {
            taken += bookmark.execute(params![language, name, marked, by_the_day(*changed_at)])?;
        }
    }
    Ok(taken)
}

/// The hours of `rows` that are ones, by the day they are of.
fn whole_hours(rows: &CopiedLanguage) -> impl Iterator<Item = &CopiedHour> {
    rows.hours.iter().filter(|(_, hour, _, kind, spoken_ms, sum, rated, native, _)| {
        let whole = *hour < 24 && *spoken_ms >= 0 && sum.is_finite() && *sum >= 0.0 && *sum <= f64::from(*rated) && native.is_finite();
        whole && [SPOKEN, PRACTISED_TALKING, PRACTISED_READING].contains(&kind.as_str())
    })
}

/// Which Mac this is in the copy, and until when it may have shared a file ([`Copy::since`]).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Mac {
    id: String,
    since: String,
}

/// Under these keys, beside the settings. The name is made up once: it is the name of a file
/// and says nothing of the Mac or of its person.
const MAC_KEY: &str = "mac";
const MAC_SINCE_KEY: &str = "mac_since";

fn this_mac(db: &Db, now: UnixMillis) -> Result<Mac> {
    let conn = db.conn();
    conn.execute("INSERT INTO settings (key, value) VALUES (?1, lower(hex(randomblob(6)))) ON CONFLICT (key) DO NOTHING", [MAC_KEY])?;
    conn.execute("INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT (key) DO NOTHING", params![MAC_SINCE_KEY, local_date(now)])?;
    let kept = |key: &str| conn.query_row("SELECT value FROM settings WHERE key = ?1", [key], |row| row.get(0));
    Ok(Mac { id: kept(MAC_KEY)?, since: kept(MAC_SINCE_KEY)? })
}

fn file_of(mac: &str) -> String {
    format!("history-{mac}.json")
}

/// The Mac whose file is called `name`; none of a file that is no Mac's, such as one iCloud
/// Drive put beside another when both were written at once.
fn mac_of(name: &str) -> Option<&str> {
    let mac = name.strip_prefix("history-")?.strip_suffix(".json")?;
    (mac.len() == 12 && mac.bytes().all(|byte| byte.is_ascii_hexdigit())).then_some(mac)
}

fn read_file(path: &Path) -> Result<Option<Copy>> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(Copy::from_json(&bytes)?)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err).at(path),
    }
}

/// The other Macs that have a file in `folder`, by their names.
fn other_macs(folder: &Path, this: &str) -> Result<Vec<String>> {
    let files = match std::fs::read_dir(folder) {
        Ok(files) => files,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(err).at(folder),
    };
    let names = files.filter_map(|file| file.ok()?.file_name().into_string().ok());
    let mut macs: Vec<String> = names.filter_map(|name| mac_of(&name).filter(|mac| *mac != this).map(str::to_owned)).collect();
    macs.sort_unstable();
    Ok(macs)
}

/// Writes this Mac's file into `folder` (made if it is not there), whole or not at all, and not
/// when it would say what it says already: a file that is new is one the other Macs read.
pub fn write_copy(db: &Db, folder: &Path, now: UnixMillis) -> Result<()> {
    let mac = this_mac(db, now)?;
    let copy = Copy { since: Some(mac.since), ..export(db, now)? };
    std::fs::create_dir_all(folder).at(folder)?;
    let path = folder.join(file_of(&mac.id));
    // One that cannot be read is written anew.
    if read_file(&path).ok().flatten().is_some_and(|there| Copy { written_at: now, ..there } == copy) {
        return Ok(());
    }
    let partial = folder.join(format!(".{}.partial", file_of(&mac.id)));
    let written = std::fs::write(&partial, serde_json::to_vec(&copy)?).at(&partial).and_then(|()| std::fs::rename(&partial, &path).at(&path));
    if written.is_err() {
        let _ = std::fs::remove_file(&partial);
    }
    written
}

/// Takes the copies in `folder` away, once the history was cleared: the other Macs' too, and the one they
/// shared. This Mac's, written after it, tells them to clear theirs.
pub fn remove_copies(db: &Db, folder: &Path, now: UnixMillis) -> Result<()> {
    let this = this_mac(db, now)?.id;
    let others = other_macs(folder, &this)?.into_iter().map(|mac| file_of(&mac));
    for file in others.chain([SHARED_FILE.to_owned()]) {
        let path = folder.join(file);
        match std::fs::remove_file(&path) {
            Err(err) if err.kind() != std::io::ErrorKind::NotFound => return Err(err).at(&path),
            _ => {}
        }
    }
    Ok(())
}

/// What bringing the copy up to date came to.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Synced {
    /// Rows that came from the copy.
    pub taken: usize,
    /// The other Macs whose numbers are in this one's.
    pub macs: usize,
    /// The ones whose file could not be read, or is of a newer version of the app: what was
    /// taken from it before stays.
    pub passed_over: usize,
}

/// Brings the database and the copies in `folder` to the same state: takes in what the other
/// Macs' files have, each beside this Mac's own numbers, and writes this Mac's file. No
/// two Macs write one file, and none counts what another did.
pub fn sync(db: &mut Db, folder: &Path, now: UnixMillis) -> Result<Synced> {
    let before = said_since(db)?;
    let mut synced = Synced::default();
    let shared = folder.join(SHARED_FILE);
    let was_shared = read_file(&shared)?;
    if let Some(copy) = &was_shared {
        synced.taken += merge(db, copy)?;
        // An older version on another Mac still writes it. What came through it is of that Mac
        // too, up to today, whenever that one begins a file of its own.
        db.conn().execute("DELETE FROM settings WHERE key = ?1", [MAC_SINCE_KEY])?;
    }
    let mac = this_mac(db, now)?;
    let files: Vec<(String, String)> = other_macs(folder, &mac.id)?.into_iter().map(|other| { let stamp = stamp_of(&folder.join(file_of(&other))); (other, stamp) }).collect();
    let known: BTreeMap<String, String> = {
        let mut stmt = db.conn().prepare("SELECT id, stamp FROM macs")?;
        stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?.collect::<rusqlite::Result<_>>()?
    };
    // Most of the time nothing is new, and nothing is opened. When something is, all of them
    // are: what a day is worth depends on what the others have of it ([`Past`]).
    if files.iter().any(|(other, stamp)| known.get(other) != Some(stamp)) {
        let mut others = Vec::new();
        for (other, stamp) in files {
            match read_file(&folder.join(file_of(&other))) {
                Ok(Some(copy)) if copy.format <= COPY_FORMAT => others.push(OtherMac { id: other, stamp, copy }),
                Ok(None) => {}
                _ => synced.passed_over += 1,
            }
        }
        synced.taken += take_others(db, &mac, &others)?;
    }
    // Cleared by another Mac: what was said here since is still history.
    if said_since(db)? != before {
        let settings = db.load_settings()?;
        catch_up(db, &settings)?;
    }
    write_copy(db, folder, now)?;
    // All it had is in this Mac's file.
    if was_shared.is_some() {
        std::fs::remove_file(&shared).at(&shared)?;
    }
    synced.macs = db.conn().query_row("SELECT COUNT(*) FROM macs", [], |row| row.get::<_, u32>(0))? as usize;
    Ok(synced)
}

/// How long the file at `path` is and when it was changed, by which it is known to be the one that was
/// read. Taken before it is read: a change in between is one to read again.
fn stamp_of(path: &Path) -> String {
    let changed = |file: &std::fs::Metadata| file.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok().map(|since| since.as_nanos());
    std::fs::metadata(path).map_or_else(|_| String::new(), |file| format!("{} {}", file.len(), changed(&file).unwrap_or_default()))
}

/// What another Mac's file says, and which file that was.
struct OtherMac {
    id: String,
    stamp: String,
    copy: Copy,
}

/// Takes in the files of the other Macs that have changed since they were last read, each in place
/// of what was taken from it before. Gives how many rows that was.
fn take_others(db: &mut Db, this: &Mac, others: &[OtherMac]) -> Result<usize> {
    if others.is_empty() {
        return Ok(0);
    }
    let mut cleared = cleared(db)?;
    let mut past = Past::default();
    past.add(&export(db, 0)?, &this.since);
    let newest = others.iter().map(|other| other.copy.written_at).max().unwrap_or_default();
    let tx = db.conn_mut().transaction()?;
    // Whichever of them was cleared last, first: nothing from before it is taken from any.
    for other in others {
        cleared = clear_as_told(&tx, cleared, &other.copy)?;
    }
    let mut taken = 0;
    for OtherMac { id: mac, stamp, copy } in others {
        let since = copy.since.as_deref().unwrap_or_default();
        let read: Option<UnixMillis> = tx.query_row("SELECT written_at FROM macs WHERE id = ?1", [mac], |row| row.get(0)).optional()?;
        if read != Some(copy.written_at) {
            // One that knows of the clearing has nothing from before it, and of its day what came after.
            let cleared = cleared.as_ref().filter(|cleared| copy.cleared_at.is_none_or(|at| at < cleared.at));
            taken += take_mac(&tx, mac, copy, cleared, &past)?;
            // A Mac that is out of use keeps the bookmarks it had. A word taken off since is
            // remembered as that for a while, and after it nothing would say so.
            if copy.written_at >= newest - TAKEN_OFF_DAYS * DAY_MS {
                taken += take_bookmarks(&tx, copy)?;
            }
        }
        tx.execute("INSERT INTO macs (id, written_at, stamp) VALUES (?1, ?2, ?3) ON CONFLICT (id) DO UPDATE SET written_at = ?2, stamp = ?3", params![mac, copy.written_at, stamp])?;
        past.add(copy, since);
    }
    forget_sounds(&tx)?;
    tx.commit()?;
    Ok(taken)
}

/// Puts the numbers of `mac` in place of the ones taken from it before.
fn take_mac(tx: &rusqlite::Transaction<'_>, mac: &str, copy: &Copy, cleared: Option<&Cleared>, past: &Past) -> Result<usize> {
    for table in ["other_word_days", "other_day_totals", "other_hour_totals"] {
        tx.execute(&format!("DELETE FROM {table} WHERE mac = ?1"), [mac])?;
    }
    let since = copy.since.as_deref().unwrap_or_default();
    let mut taken = 0;
    {
        let mut word = tx.prepare("INSERT OR REPLACE INTO other_word_days VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)")?;
        let on_the_day = |columns: &str, values: &str, set: &str| {
            format!("INSERT INTO other_day_totals (mac, date, language, engine, {columns}) VALUES (?1, ?2, ?3, ?4, {values}) ON CONFLICT DO UPDATE SET {set}")
        };
        let mut total = tx.prepare(&on_the_day("words, accepted", "?5, ?6", "words = ?5, accepted = ?6"))?;
        let mut rating = tx.prepare(&on_the_day("rating_sum, rated", "?5, ?6", "rating_sum = ?5, rated = ?6"))?;
        let mut native = tx.prepare(&on_the_day("native_sum, native_words", "?5, ?6", "native_sum = ?5, native_words = ?6"))?;
        let mut hour = tx.prepare("INSERT OR REPLACE INTO other_hour_totals VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)")?;
        for (language, rows) in copy.languages.iter().filter(|(language, _)| Language::from_id(language).is_some()) {
            let shared = past.shared_with(language, rows, since);
            let new = |date: &str, engine: &str, row: String| is_history(language, date, engine, cleared) && !(shared.contains(&(date.to_owned(), engine.to_owned())) && past.has(language, &row));
            for row in &rows.word_days {
                let (date, engine, name, said, weak, tries, rating_sum, best, last) = row;
                if said + tries > 0 && new(date, engine, Past::row("word", row)) {
                    taken += word.execute(params![mac, date, language, engine, name, said, (*weak).min(*said), tries, rating_sum, best, last])?;
                }
            }
            for row in &rows.day_totals {
                let (date, engine, words, accepted) = row;
                if new(date, engine, Past::row("total", row)) {
                    taken += total.execute(params![mac, date, language, engine, words, (*accepted).min(*words)])?;
                }
            }
            for row in &rows.day_ratings {
                let (date, engine, sum, rated) = row;
                let whole = sum.is_finite() && *sum >= 0.0 && *sum <= f64::from(*rated) && *rated > 0;
                if whole && new(date, engine, Past::row("rating", row)) {
                    taken += rating.execute(params![mac, date, language, engine, sum, rated])?;
                }
            }
            for row in &rows.day_nativeness {
                let (date, engine, sum, words) = row;
                if sum.is_finite() && *words > 0 && new(date, engine, Past::row("native", row)) {
                    taken += native.execute(params![mac, date, language, engine, sum, words])?;
                }
            }
            for row in whole_hours(rows) {
                let (date, at, engine, kind, spoken_ms, sum, rated, native, native_words) = row;
                if new(date, engine, Past::row("hour", row)) {
                    taken += hour.execute(params![mac, date, at, language, engine, kind, spoken_ms, sum, rated, native, native_words])?;
                }
            }
        }
    }
    Ok(taken)
}

/// What Macs that shared one file both have of the days up to when they stopped: the same rows,
/// which are counted once. A day they shared is one both have the very same rating of, to the
/// last digit; on any other day two rows that are alike (a word said once, on each) are two.
#[derive(Default)]
struct Past {
    /// The rows of the days before a Mac had a file of its own, each with its language.
    rows: std::collections::HashSet<String>,
}

impl Past {
    /// A row as it is written, by which it is known again.
    fn row(kind: &str, row: &impl Serialize) -> String {
        format!("{kind}{}", serde_json::to_string(row).unwrap_or_default())
    }

    fn has(&self, language: &str, row: &str) -> bool {
        self.rows.contains(&format!("{language} {row}"))
    }

    /// Adds what a Mac has of the days up to `since`, when it began its own file.
    fn add(&mut self, copy: &Copy, since: &str) {
        for (language, rows) in &copy.languages {
            let words = rows.word_days.iter().filter(|row| row.0.as_str() <= since).map(|row| Past::row("word", row));
            let totals = rows.day_totals.iter().filter(|row| row.0.as_str() <= since).map(|row| Past::row("total", row));
            let ratings = rows.day_ratings.iter().filter(|row| row.0.as_str() <= since).map(|row| Past::row("rating", row));
            let natives = rows.day_nativeness.iter().filter(|row| row.0.as_str() <= since).map(|row| Past::row("native", row));
            let hours = rows.hours.iter().filter(|row| row.0.as_str() <= since).map(|row| Past::row("hour", row));
            self.rows.extend(words.chain(totals).chain(ratings).chain(natives).chain(hours).map(|row| format!("{language} {row}")));
        }
    }

    /// The days and engines of `rows`, up to `since`, that another Mac has the same rating of.
    fn shared_with(&self, language: &str, rows: &CopiedLanguage, since: &str) -> std::collections::HashSet<(String, String)> {
        let past = rows.day_ratings.iter().filter(|row| row.0.as_str() <= since);
        past.filter(|row| self.has(language, &Past::row("rating", row))).map(|row| (row.0.clone(), row.1.clone())).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A dictionary that has every word but one, and remembers what it was asked.
    #[derive(Default)]
    struct Dictionary(Vec<(Language, Vec<String>)>);

    impl Speller for Dictionary {
        fn sounds(&mut self, words: &[String], language: Language) -> Result<Vec<Vec<String>>> {
            self.0.push((language, words.to_vec()));
            Ok(words.iter().map(|word| if word == "kubectl" { Vec::new() } else { word.chars().map(String::from).collect() }).collect())
        }
    }

    fn spell_all(db: &mut Db) -> Vec<(Language, Vec<String>)> {
        let mut dictionary = Dictionary::default();
        for (language, words) in unspelled(db).unwrap() {
            spell(db, language, &words, &mut dictionary).unwrap();
        }
        dictionary.0
    }

    #[test]
    fn the_sounds_of_the_historys_words_and_the_bookmarks_are_looked_up_once() {
        let mut db = Db::open_in_memory().unwrap();
        record_try(&db, "2026-12-07", ENGINE, "think", 0.7).unwrap();
        record_try(&db, "2026-12-07", ENGINE, "kubectl", 0.7).unwrap();
        record_try(&db, "2026-12-08", SECOND, "think", 0.7).unwrap();
        record_try(&db, "2026-12-07", GERMAN, "die", 0.7).unwrap();
        set_bookmark(&db, Language::English, "schedule", true, 1).unwrap();
        set_bookmark(&db, Language::English, "rather", false, 1).unwrap();
        record_try(&db, "2026-12-07", ENGINE, "dr", 0.7).unwrap();

        let words = |words: &[&str]| words.iter().map(|word| (*word).to_owned()).collect::<Vec<_>>();
        assert_eq!(spell_all(&mut db), [(Language::English, words(&["kubectl", "schedule", "think"])), (Language::German, words(&["die"]))]);
        assert_eq!(spell_all(&mut db), [], "a word the dictionary has not got is not asked about every night");

        assert_eq!(sounds_of(&db, Language::English, "schedule").unwrap(), Some(words(&["s", "c", "h", "e", "d", "u", "l", "e"])));
        assert_eq!(sounds_of(&db, Language::English, "kubectl").unwrap(), None, "a guess is not shown");
        assert_eq!(sounds_of(&db, Language::English, "die").unwrap(), None, "a word of another language");
    }

    #[test]
    fn a_short_form_the_history_took_in_is_not_among_the_words() {
        let db = Db::open_in_memory().unwrap();
        for word in ["dr", "d", "doctor"] {
            record_try(&db, "2026-12-07", ENGINE, word, 0.7).unwrap();
        }
        let standing = load(&db, &Settings::default(), "2026-12-08").unwrap();
        assert_eq!(standing.words.iter().map(|word| word.word.as_str()).collect::<Vec<_>>(), ["doctor"]);
    }

    use crate::engine::ScorerKind;

    const ENGINE: Scoring = Scoring::new(Language::English, ScorerKind::Pronunciada);
    const SECOND: Scoring = Scoring::new(Language::English, ScorerKind::OpenPronounce);
    const GERMAN: Scoring = Scoring::new(Language::German, ScorerKind::Pronunciada);
    const ENGLISH: Language = Language::English;

    /// Every row kept, whatever its language and engine.
    fn all_word_days(db: &Db) -> Vec<WordDay> {
        Language::ALL.into_iter().flat_map(Scoring::all).flat_map(|by| word_days(db, by).unwrap()).collect()
    }

    fn all_day_totals(db: &Db) -> Vec<DayTotal> {
        Language::ALL.into_iter().flat_map(Scoring::all).flat_map(|by| day_totals(db, by).unwrap()).collect()
    }

    fn spoken(date: &str, word: &str, said: u32, weak: u32) -> WordDay {
        WordDay {
            date: date.into(),
            scoring: ENGINE,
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

    #[test]
    fn a_days_speech_of_a_word_is_the_share_that_came_out_right() {
        assert_eq!(spoken("2026-12-09", "never", 4, 1).right(), Some(0.75));
        assert_eq!(spoken("2026-12-09", "never", 2, 2).right(), Some(0.0), "weak every time is a day with a value");
        assert_eq!(tried("2026-12-09", "never", &[0.9]).right(), None, "not said that day");
    }

    #[test]
    fn a_word_stands_by_its_speech_and_practice_is_only_the_days_it_was_practised_on() {
        let rows = [
            spoken("2026-12-08", "never", 3, 2),
            tried("2026-12-09", "never", &[0.70, 0.80]),
            tried("2026-12-11", "never", &[0.80, 0.84, 0.91]),
            spoken("2026-12-12", "never", 2, 0),
        ];
        let word = &standing(ENGINE, &rows, &[], "2026-12-12").words[0];
        assert_eq!((word.said, word.weak, word.practised_days, word.last_practised.as_deref()), (5, 2, 2, Some("2026-12-11")));
        assert_eq!(word.spoken_since("2026-12-09"), (2, 0), "what it did after the practice began");
        assert_eq!((right(5, 2), right(0, 0), right(2, 3)), (Some(0.6), None, Some(0.0)));
    }

    #[test]
    fn the_days_run_from_the_first_kept_to_today_with_none_left_out() {
        let rows = [tried("2026-12-09", "never", &[0.8]), tried("2026-12-12", "never", &[0.8])];
        let totals = [DayTotal { date: "2026-12-08".into(), scoring: ENGINE, words: 200, accepted: 150, rating_sum: 164.0, rated: 200, native_sum: 0.0, native_words: 0 }];
        let standing = standing(ENGINE, &rows, &totals, "2026-12-12");
        let dates: Vec<&str> = standing.days.iter().map(|day| day.date.as_str()).collect();
        assert_eq!(dates, ["2026-12-08", "2026-12-09", "2026-12-10", "2026-12-11", "2026-12-12"]);
        assert_eq!(standing.days[0].spoken, Some((200, 150)));
        assert!((standing.days[0].score().unwrap() - ENGINE.score(0.82, None, Manner::Talking)).abs() < 1e-9);
        assert_eq!((standing.days[1].spoken, standing.days[1].score()), (None, None), "practised, and nothing scored");
        assert_eq!(standing.word("nothing"), None);
        assert!(self::standing(ENGINE, &[], &[], "2026-12-12").days.is_empty());
    }

    #[test]
    fn a_days_speech_keeps_the_troubled_words_and_those_with_a_history() {
        let mut db = Db::open_in_memory().unwrap();
        record_try(&db, "2026-12-09", ENGINE, "report", 0.78).unwrap();
        let words = [("never".to_owned(), 3, 2), ("report".to_owned(), 2, 0), ("morning".to_owned(), 5, 0)];
        record_speech(&mut db, "2026-12-10", ENGINE, &words, 40, 30, true).unwrap();

        let kept = word_days(&db, ENGINE).unwrap();
        let listed: Vec<(&str, &str, u32, u32)> =
            kept.iter().map(|day| (day.word.as_str(), day.date.as_str(), day.said, day.weak)).collect();
        assert_eq!(
            listed,
            [("never", "2026-12-10", 3, 2), ("report", "2026-12-09", 0, 0), ("report", "2026-12-10", 2, 0)],
            "a word that gave no trouble and was never practised is not listed"
        );
        assert_eq!(day_totals(&db, ENGINE).unwrap()[0].accepted, 30);

        // Scored again, the day's speech is replaced and its practice stays.
        record_try(&db, "2026-12-10", ENGINE, "never", 0.7).unwrap();
        record_speech(&mut db, "2026-12-10", ENGINE, &[("never".to_owned(), 1, 0), ("report".to_owned(), 2, 1)], 20, 19, true).unwrap();
        let kept = word_days(&db, ENGINE).unwrap();
        let never = kept.iter().find(|day| day.word == "never").unwrap();
        assert_eq!((never.said, never.weak, never.tries), (1, 0, 1));
        assert_eq!(kept.iter().filter(|day| day.word == "report" && day.weak == 1).count(), 1);
        assert_eq!(day_totals(&db, ENGINE).unwrap().len(), 1);

        // With no history kept, the day's counts stay and no word does.
        record_speech(&mut db, "2026-12-11", ENGINE, &[("thorough".to_owned(), 2, 2)], 10, 8, false).unwrap();
        assert!(word_days(&db, ENGINE).unwrap().iter().all(|day| day.word != "thorough"));
        assert_eq!(day_totals(&db, ENGINE).unwrap().len(), 2);
    }

    #[test]
    fn an_engine_without_a_history_shows_the_one_another_engine_has() {
        let mut db = Db::open_in_memory().unwrap();
        let other = Settings { scorer: ScorerKind::OpenPronounce, ..Settings::default() };
        assert_eq!(load(&db, &other, "2026-12-10").unwrap().scoring, SECOND, "nobody has one: the one chosen, empty");

        record_speech(&mut db, "2026-12-09", ENGINE, &[("thorough".to_owned(), 3, 2)], 20, 15, true).unwrap();
        let shown = load(&db, &other, "2026-12-10").unwrap();
        assert_eq!(shown.scoring, ENGINE, "the standing says whose numbers it is");
        assert!(shown.word("thorough").is_some() && !shown.days.is_empty());
        assert!(load_by(&db, &other, "2026-12-10", SECOND).unwrap().days.is_empty());

        // The chosen engine's first number makes the standing its own.
        record_try(&db, "2026-12-10", SECOND, "thorough", 0.7).unwrap();
        let own = load(&db, &other, "2026-12-10").unwrap();
        assert_eq!(own.scoring, SECOND);
        assert_eq!(load(&db, &Settings::default(), "2026-12-10").unwrap().scoring, ENGINE);
    }

    #[test]
    fn each_language_has_a_history_of_its_own() {
        let mut db = Db::open_in_memory().unwrap();
        record_speech(&mut db, "2026-12-09", ENGINE, &[("die".to_owned(), 3, 2)], 20, 15, true).unwrap();
        record_speech(&mut db, "2026-12-09", GERMAN, &[("die".to_owned(), 9, 1), ("sprechen".to_owned(), 2, 2)], 30, 27, true).unwrap();
        record_try(&db, "2026-12-09", GERMAN, "sprechen", 0.8).unwrap();
        set_bookmark(&db, Language::German, "sprechen", true, 1).unwrap();

        let english = load(&db, &Settings::default(), "2026-12-10").unwrap();
        assert_eq!((english.scoring, english.words.len(), english.word("die").unwrap().said), (ENGINE, 1, 3));
        assert_eq!(english.days[0].spoken, Some((20, 15)));
        assert!(english.bookmarks.is_empty(), "a bookmark is a word of one language");

        let german = Settings { language: Language::German, ..Settings::default() };
        let german = load(&db, &german, "2026-12-10").unwrap();
        assert_eq!((german.scoring, german.words.len(), german.word("die").unwrap().said), (GERMAN, 2, 9));
        assert_eq!((german.days[0].spoken, german.bookmarks.as_slice()), (Some((30, 27)), ["sprechen".to_owned()].as_slice()));
        assert_eq!(record_try(&db, "2026-12-10", ENGINE, "sprechen", 0.5).unwrap(), None, "a try in one is no try in the other");

        // The language is in what a UI that is not this program reads.
        let json: serde_json::Value = serde_json::from_str(&to_json(&german).unwrap()).unwrap();
        assert_eq!((json["language"].as_str(), json["engine"].as_str()), (Some("de"), Some("pronunciada")));

        // A copy carries each language apart, and brings both to another Mac.
        let copy = export(&db, 1).unwrap();
        assert_eq!(copy.languages.keys().collect::<Vec<_>>(), ["de", "en"]);
        let mut other = Db::open_in_memory().unwrap();
        merge(&mut other, &copy).unwrap();
        assert_eq!(all_word_days(&other), all_word_days(&db));
        assert_eq!(bookmarks(&other, Language::German).unwrap(), ["sprechen"]);

        assert_eq!(languages(&db).unwrap(), [Language::English, Language::German]);

        // Clearing takes every language's.
        clear(&mut db, 1, false).unwrap();
        assert!(languages(&db).unwrap().is_empty());
        assert!(all_word_days(&db).is_empty() && all_day_totals(&db).is_empty());
    }

    #[test]
    fn a_bookmarked_word_is_followed_whether_or_not_it_gives_trouble() {
        let mut db = Db::open_in_memory().unwrap();
        set_bookmark(&db, ENGLISH, "morning", true, 1).unwrap();
        set_bookmark(&db, ENGLISH, "evening", true, 2).unwrap();
        set_bookmark(&db, ENGLISH, "evening", false, 3).unwrap();
        assert_eq!(bookmarks(&db, ENGLISH).unwrap(), ["morning"]);

        let words = [("morning".to_owned(), 5, 0), ("evening".to_owned(), 4, 0)];
        record_speech(&mut db, "2026-12-10", ENGINE, &words, 40, 40, true).unwrap();
        let kept = word_days(&db, ENGINE).unwrap();
        assert_eq!(kept.iter().map(|day| day.word.as_str()).collect::<Vec<_>>(), ["morning"], "said 5 times, never weak, and kept");
        assert_eq!(load(&db, &Settings::default(), "2026-12-10").unwrap().bookmarks, ["morning"]);

        // Clearing the history leaves the bookmarks where the person put them.
        clear(&mut db, 1, false).unwrap();
        assert_eq!(bookmarks(&db, ENGLISH).unwrap(), ["morning"]);
    }

    /// The file `db`'s Mac has in `folder`.
    fn file_in(folder: &Path, db: &Db) -> std::path::PathBuf {
        folder.join(file_of(&this_mac(db, 0).unwrap().id))
    }

    fn copy_of(folder: &Path, db: &Db) -> Copy {
        read_file(&file_in(folder, db)).unwrap().unwrap()
    }

    #[test]
    fn a_bookmark_taken_off_is_not_brought_back_by_an_older_copy() {
        let folder = tempfile::tempdir().unwrap();
        let mut db = Db::open_in_memory().unwrap();
        db.save_settings(&Settings { history_copy: true, ..Settings::default() }).unwrap();
        set_bookmark(&db, ENGLISH, "morning", true, 10 * DAY_MS + 7).unwrap();
        sync(&mut db, folder.path(), 11).unwrap();
        set_bookmark(&db, ENGLISH, "morning", false, 10 * DAY_MS + 9).unwrap();
        assert_eq!(sync(&mut db, folder.path(), 21).unwrap().taken, 0, "the copy says it is marked, as of earlier that day");
        assert!(bookmarks(&db, ENGLISH).unwrap().is_empty());

        // And one put on elsewhere arrives.
        let mut other = Db::open_in_memory().unwrap();
        set_bookmark(&other, ENGLISH, "morning", true, 30 * DAY_MS).unwrap();
        set_bookmark(&other, ENGLISH, "thorough", true, 31 * DAY_MS).unwrap();
        sync(&mut other, folder.path(), 32).unwrap();
        assert_eq!(sync(&mut db, folder.path(), 33).unwrap().taken, 2);
        assert_eq!(bookmarks(&db, ENGLISH).unwrap(), ["morning", "thorough"]);

        // No hour is kept of any, and a word that was taken off is forgotten after a month.
        let kept = |db: &Db| -> Vec<(String, i64)> {
            let mut stmt = db.conn().prepare("SELECT word, changed_at FROM bookmarks ORDER BY word").unwrap();
            stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?))).unwrap().collect::<rusqlite::Result<_>>().unwrap()
        };
        set_bookmark(&db, ENGLISH, "morning", false, 40 * DAY_MS + 12_345).unwrap();
        assert_eq!(kept(&db), [("morning".to_owned(), 40 * DAY_MS), ("thorough".to_owned(), 31 * DAY_MS)]);
        // On and off again on one day are told apart, and the last of them holds against the copy.
        set_bookmark(&db, ENGLISH, "morning", true, 40 * DAY_MS + 20_000).unwrap();
        sync(&mut db, folder.path(), 41).unwrap();
        set_bookmark(&db, ENGLISH, "morning", false, 40 * DAY_MS + 30_000).unwrap();
        assert_eq!((sync(&mut db, folder.path(), 42).unwrap().taken, &kept(&db)[0]), (0, &("morning".to_owned(), 40 * DAY_MS + 2)));
        // An older build on another Mac still writes the one file, with the time of day in it. It says
        // which day, and no more.
        let shared = folder.path().join(SHARED_FILE);
        let mut copy = copy_of(folder.path(), &db);
        for (_, _, changed_at) in &mut copy.languages.get_mut("en").unwrap().bookmarks {
            *changed_at += 35_425_801;
        }
        std::fs::write(&shared, serde_json::to_vec(&copy).unwrap()).unwrap();
        assert_eq!(sync(&mut db, folder.path(), 43).unwrap().taken, 0);
        copy.languages.get_mut("en").unwrap().bookmarks[0].2 = 41 * DAY_MS + 35_425_801;
        std::fs::write(&shared, serde_json::to_vec(&copy).unwrap()).unwrap();
        let mut newer = Db::open_in_memory().unwrap();
        sync(&mut newer, folder.path(), 44).unwrap();
        assert_eq!(kept(&newer)[0], ("morning".to_owned(), 41 * DAY_MS));

        forget_taken_off(db.conn(), 70 * DAY_MS + 2).unwrap();
        assert_eq!(kept(&db).len(), 2);
        forget_taken_off(db.conn(), 70 * DAY_MS + 3).unwrap();
        assert_eq!(kept(&db), [("thorough".to_owned(), 31 * DAY_MS)]);
        // With no copy to tell of it, it is gone at once.
        db.save_settings(&Settings::default()).unwrap();
        set_bookmark(&db, ENGLISH, "thorough", false, 72 * DAY_MS).unwrap();
        assert!(kept(&db).is_empty());
    }

    #[test]
    fn a_try_joins_its_day_and_says_what_the_best_was_before() {
        let db = Db::open_in_memory().unwrap();
        assert_eq!(record_try(&db, "2026-12-09", ENGINE, "never", 0.74).unwrap(), None);
        assert_eq!(record_try(&db, "2026-12-09", ENGINE, "never", 0.80).unwrap(), Some(0.74));
        assert_eq!(record_try(&db, "2026-12-10", ENGINE, "never", 0.78).unwrap(), Some(0.80));
        assert_eq!(record_try(&db, "2026-12-10", SECOND, "never", 0.6).unwrap(), None, "each engine has its own");

        let days = word_days(&db, ENGINE).unwrap();
        assert_eq!(days.len(), 2);
        assert_eq!((days[0].tries, days[0].best, days[0].last), (2, Some(0.80), Some(0.80)));
        assert!((days[0].rating_sum - 1.54).abs() < 1e-9);
    }

    #[test]
    fn a_word_said_in_a_line_is_practised_that_day_and_keeps_its_ratings_and_clearing_takes_it() {
        let mut db = Db::open_in_memory().unwrap();
        note_practice(&db, "2026-12-09", ENGINE, "really").unwrap();
        record_try(&db, "2026-12-09", ENGINE, "really", 0.80).unwrap();
        note_practice(&db, "2026-12-09", ENGINE, "really").unwrap();
        let days = word_days(&db, ENGINE).unwrap();
        assert_eq!((days[0].tries, days[0].best, days[0].last), (3, Some(0.80), Some(0.80)));
        let standing = standing(ENGINE, &days, &[], "2026-12-09");
        assert_eq!(standing.word("really").unwrap().practised_days, 1);

        clear(&mut db, 1, false).unwrap();
        assert!(word_days(&db, ENGINE).unwrap().is_empty());
    }

    #[test]
    fn a_new_mac_has_everything_from_the_copy_and_what_two_macs_hear_is_added_up() {
        let folder = tempfile::tempdir().unwrap();
        let mut first = Db::open_in_memory().unwrap();
        record_try(&first, "2026-12-09", ENGINE, "never", 0.74).unwrap();
        record_try(&first, "2026-12-09", ENGINE, "never", 0.80).unwrap();
        record_speech(&mut first, "2026-12-09", ENGINE, &[("report".to_owned(), 3, 1)], 50, 40, true).unwrap();
        first.save_sound_progress("2026-12-09", ENGINE, &[("θ".to_owned(), 0.4, 12)]).unwrap();
        assert_eq!(sync(&mut first, folder.path(), 1).unwrap(), Synced::default(), "nothing there yet to take in");

        // A new Mac: everything comes from the copy, and none of it is said to be its own.
        let mut second = Db::open_in_memory().unwrap();
        assert_eq!(sync(&mut second, folder.path(), 2).unwrap(), Synced { taken: 3, macs: 1, passed_over: 0 });
        assert_eq!(all_word_days(&second), all_word_days(&first));
        assert_eq!(all_day_totals(&second), all_day_totals(&first));
        assert!(copy_of(folder.path(), &second).languages.is_empty());
        assert_eq!(sync(&mut second, folder.path(), 3).unwrap().taken, 0, "a second time takes nothing");
        assert_eq!(copy_of(folder.path(), &second).written_at, 2, "nor is a file written that says the same");

        // Both practise the word on one day, and both say another in their speech.
        assert_eq!(record_try(&second, "2026-12-09", ENGINE, "never", 0.90).unwrap(), Some(0.80), "the best before was on the other Mac");
        record_speech(&mut second, "2026-12-09", ENGINE, &[("report".to_owned(), 4, 0), ("quiet".to_owned(), 2, 0)], 20, 19, true).unwrap();
        for now in [4, 6] {
            sync(&mut second, folder.path(), now).unwrap();
            sync(&mut first, folder.path(), now + 1).unwrap();
        }
        for db in [&first, &second] {
            let words = all_word_days(db);
            let of = |word: &str| words.iter().find(|day| day.word == word).map(|day| (day.said, day.weak, day.tries, day.best));
            assert_eq!(of("never"), Some((0, 0, 3, Some(0.90))));
            assert_eq!(of("report"), Some((7, 1, 0, None)), "the word gave trouble on one Mac and is counted on both");
            assert_eq!(of("quiet"), None);
            assert_eq!(all_day_totals(db).iter().map(|day| (day.words, day.accepted)).collect::<Vec<_>>(), [(70, 59)]);
        }
        // Of the last tries each Mac says its own.
        let last = |db: &Db| all_word_days(db).into_iter().find(|day| day.word == "never").unwrap().last;
        assert_eq!((last(&first), last(&second)), (Some(0.80), Some(0.90)));
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 2, "a file for each Mac, and nothing else");
    }

    #[test]
    fn a_day_at_work_and_an_evening_at_home_are_one_day() {
        let folder = tempfile::tempdir().unwrap();
        let (mut work, mut home) = (Db::open_in_memory().unwrap(), Db::open_in_memory().unwrap());
        rated_clip(&mut work, 9, 15, 0.9, 200);
        rated_clip(&mut work, 16, 0, 0.8, 200);
        rated_clip(&mut home, 16, 30, 0.6, 50);
        rated_clip(&mut home, 21, 0, 0.7, 50);
        for db in [&work, &home] {
            record_rating(db, "2026-12-09", ENGINE).unwrap();
        }
        let day = |db: &Db| (day_totals(db, ENGINE).unwrap()[0].rated, hours(db, ENGINE, "2026-12-09").unwrap().iter().map(|hour| (hour.hour, hour.score_words)).collect::<Vec<_>>());
        sync(&mut work, folder.path(), 1).unwrap();
        sync(&mut home, folder.path(), 2).unwrap();
        sync(&mut work, folder.path(), 3).unwrap();
        let whole = (500, vec![(9, 200), (16, 250), (21, 50)]);
        assert_eq!((day(&work), day(&home)), (whole.clone(), whole));
        // One scale for one person: the two Macs score the day alike.
        let score = |db: &Db| day_totals(db, ENGINE).unwrap()[0].score(None).unwrap();
        assert!((score(&work) - score(&home)).abs() < 1e-9);

        // Nothing is new, and no file is opened: one of the same length and time could say anything.
        let (file, was) = (file_in(folder.path(), &home), std::fs::read(file_in(folder.path(), &home)).unwrap());
        let changed = std::fs::metadata(&file).unwrap().modified().unwrap();
        std::fs::write(&file, vec![b' '; was.len()]).unwrap();
        std::fs::File::options().write(true).open(&file).unwrap().set_modified(changed).unwrap();
        assert_eq!(sync(&mut work, folder.path(), 3).unwrap(), Synced { taken: 0, macs: 1, passed_over: 0 });
        std::fs::write(&file, was).unwrap();
        // More is said at home, and what was taken from it before is replaced, not added to.
        rated_clip(&mut home, 22, 0, 0.7, 30);
        record_rating(&home, "2026-12-09", ENGINE).unwrap();
        sync(&mut home, folder.path(), 4).unwrap();
        sync(&mut work, folder.path(), 5).unwrap();
        assert_eq!(day(&work).0, 530);
        // The recordings go on one Mac: its numbers are its own, and nobody's else change them.
        home.conn().execute("DELETE FROM clips", []).unwrap();
        record_rating(&home, "2026-12-09", ENGINE).unwrap();
        catch_up(&mut home, &Settings::default()).unwrap();
        sync(&mut home, folder.path(), 6).unwrap();
        assert_eq!((day(&home).0, copy_of(folder.path(), &home).languages["en"].day_ratings[0].3), (530, 130));

        // A third has both, and a Mac that is out of use is still in the sum.
        let mut third = Db::open_in_memory().unwrap();
        assert_eq!((sync(&mut third, folder.path(), 7).unwrap().macs, day(&third).0), (2, 530));
    }

    #[test]
    fn what_two_macs_had_through_the_one_file_is_counted_once() {
        let folder = tempfile::tempdir().unwrap();
        let shared = folder.path().join(SHARED_FILE);
        // Both kept the one copy: each has the other's days as its own.
        let mut first = Db::open_in_memory().unwrap();
        rated_clip(&mut first, 9, 15, 0.9, 200);
        record_rating(&first, "2026-12-09", ENGINE).unwrap();
        record_speech(&mut first, "2026-12-09", ENGINE, &[("report".to_owned(), 3, 1)], 200, 180, true).unwrap();
        std::fs::write(&shared, serde_json::to_vec(&export(&first, 1).unwrap()).unwrap()).unwrap();
        let mut second = Db::open_in_memory().unwrap();
        merge(&mut second, &read_file(&shared).unwrap().unwrap()).unwrap();

        let now = at(10, 12, 0);
        sync(&mut first, folder.path(), now).unwrap();
        assert!(!shared.exists(), "all it had is in the Mac's own file");
        sync(&mut second, folder.path(), now + 1).unwrap();
        sync(&mut first, folder.path(), now + 2).unwrap();
        for db in [&first, &second] {
            assert_eq!(all_day_totals(db).iter().map(|day| (day.words, day.rated)).collect::<Vec<_>>(), [(200, 200)]);
            assert_eq!(all_word_days(db).iter().map(|day| (day.said, day.weak)).collect::<Vec<_>>(), [(3, 1)]);
            assert_eq!(hours(db, ENGINE, "2026-12-09").unwrap()[0].score_words, 200);
        }
        // An older version on a Mac writes the one file still, and is brought up to date days later: what it
        // heard meanwhile came to the others through that file, and is counted once.
        let mut late = Db::open_in_memory().unwrap();
        record_speech(&mut late, "2026-12-10", ENGINE, &[("report".to_owned(), 9, 1)], 90, 80, true).unwrap();
        late.conn().execute("UPDATE day_totals SET rating_sum = 70.5, rated = 90", []).unwrap();
        std::fs::write(&shared, serde_json::to_vec(&export(&late, 1).unwrap()).unwrap()).unwrap();
        sync(&mut first, folder.path(), at(12, 9, 0)).unwrap();
        sync(&mut late, folder.path(), at(14, 9, 0)).unwrap();
        sync(&mut first, folder.path(), at(14, 10, 0)).unwrap();
        for db in [&first, &late] {
            assert_eq!(all_day_totals(db).iter().map(|day| (day.date.as_str(), day.words)).collect::<Vec<_>>(), [("2026-12-09", 200), ("2026-12-10", 90)]);
        }
        let now = at(15, 12, 0);
        // A third that begins now has them once too; and what each hears from now on is its own, alike or not.
        for db in [&mut first, &mut second] {
            record_speech(db, "2026-12-15", ENGINE, &[("report".to_owned(), 1, 1)], 1, 0, true).unwrap();
        }
        sync(&mut first, folder.path(), now + 3).unwrap();
        sync(&mut second, folder.path(), now + 4).unwrap();
        let mut third = Db::open_in_memory().unwrap();
        sync(&mut third, folder.path(), now + 5).unwrap();
        assert_eq!(all_word_days(&third).iter().map(|day| (day.date.as_str(), day.said)).collect::<Vec<_>>(), [("2026-12-09", 3), ("2026-12-10", 9), ("2026-12-15", 2)]);
    }

    #[test]
    fn a_file_of_another_mac_that_cannot_be_read_changes_nothing() {
        let folder = tempfile::tempdir().unwrap();
        let (mut here, mut there) = (Db::open_in_memory().unwrap(), Db::open_in_memory().unwrap());
        record_try(&there, "2026-12-09", ENGINE, "never", 0.8).unwrap();
        sync(&mut there, folder.path(), 1).unwrap();
        sync(&mut here, folder.path(), 2).unwrap();
        let file = file_in(folder.path(), &there);
        let whole = std::fs::read(&file).unwrap();
        let newer = serde_json::to_vec(&Copy { format: COPY_FORMAT + 1, written_at: 9, ..Copy::default() }).unwrap();
        for odd in [&whole[..whole.len() / 2], b"", newer.as_slice()] {
            std::fs::write(&file, odd).unwrap();
            assert_eq!(sync(&mut here, folder.path(), 3).unwrap(), Synced { taken: 0, macs: 1, passed_over: 1 });
            assert_eq!(all_word_days(&here).len(), 1, "what it said before stays");
            assert_eq!(std::fs::read(&file).unwrap(), odd, "and it is not written over");
        }
        // What iCloud Drive puts beside a file, or a person does, is no Mac's.
        std::fs::write(&file, &whole).unwrap();
        let name = file.file_stem().unwrap().to_str().unwrap().to_owned();
        for name in [format!("{name} 2.json"), format!(".{name}.json.partial"), "history-notes.json".to_owned()] {
            std::fs::write(folder.path().join(name), &whole).unwrap();
        }
        assert_eq!(sync(&mut here, folder.path(), 4).unwrap(), Synced { taken: 0, macs: 1, passed_over: 0 });
        assert_eq!(all_word_days(&here)[0].tries, 1);
        // A Mac whose file is gone was there all the same.
        std::fs::remove_file(&file).unwrap();
        sync(&mut here, folder.path(), 5).unwrap();
        assert_eq!(all_word_days(&here).len(), 1);
    }

    #[test]
    fn a_mac_out_of_use_brings_no_bookmark_back() {
        let folder = tempfile::tempdir().unwrap();
        let day = |day: i64| day * DAY_MS;
        let [mut old, mut here, mut new] = [(); 3].map(|()| Db::open_in_memory().unwrap());
        here.save_settings(&Settings { history_copy: true, ..Settings::default() }).unwrap();
        set_bookmark(&old, ENGLISH, "morning", true, day(10)).unwrap();
        sync(&mut old, folder.path(), day(10)).unwrap();
        sync(&mut here, folder.path(), day(11)).unwrap();
        assert_eq!(bookmarks(&here, ENGLISH).unwrap(), ["morning"]);
        // Taken off, and so long ago that nothing remembers it: the old Mac's file still has it.
        set_bookmark(&here, ENGLISH, "morning", false, day(12)).unwrap();
        forget_taken_off(here.conn(), day(60)).unwrap();
        set_bookmark(&here, ENGLISH, "thorough", true, day(60)).unwrap();
        sync(&mut here, folder.path(), day(60)).unwrap();
        assert_eq!(bookmarks(&here, ENGLISH).unwrap(), ["thorough"]);
        sync(&mut new, folder.path(), day(61)).unwrap();
        assert_eq!(bookmarks(&new, ENGLISH).unwrap(), ["thorough"]);
    }

    /// `hour`:`minute` on a day of December by the clock on the wall.
    fn at(day: u32, hour: u32, minute: u32) -> UnixMillis {
        use chrono::TimeZone;
        chrono::Local.with_ymd_and_hms(2026, 12, day, hour, minute, 0).unwrap().timestamp_millis()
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
        db.conn().execute("UPDATE clips SET language = 'en' WHERE id = ?1", [id]).unwrap();
        // As native as it is well said, for a number that is another one for each clip.
        let rating = crate::db::ClipRating { rating_sum: rating * f64::from(words), rated: words, native_sum: -2.0 * rating * f64::from(words), native_words: words };
        db.save_word_scores(id, ENGINE, &[], rating).unwrap();
        id
    }

    #[test]
    fn a_days_rating_is_its_clips_weighed_by_their_words_and_outlives_them() {
        let mut db = Db::open_in_memory().unwrap();
        let morning = rated_clip(&mut db, 9, 15, 0.9, 100);
        rated_clip(&mut db, 9, 40, 0.8, 100);
        rated_clip(&mut db, 21, 30, 0.6, 200);
        record_rating(&db, "2026-12-09", ENGINE).unwrap();

        let day = day_totals(&db, ENGINE).unwrap().remove(0);
        // The long evening counts for more, in the rating as in the accent (log odds
        // of -1.8, -1.6 and -1.2), and the score is made of both.
        let whole = ENGINE.score(0.725, Some(-1.45), Manner::Talking);
        assert!((day.score(None).unwrap() - whole).abs() < 1e-9);
        let by_hour = hours(&db, ENGINE, "2026-12-09").unwrap();
        let read: Vec<(u32, u32)> = by_hour.iter().map(|hour| (hour.hour, hour.score_words)).collect();
        assert_eq!(read, [(9, 200), (21, 200)], "two clips of one hour are one hour");
        assert!((by_hour[0].score_sum / 200.0 - ENGINE.score(0.85, Some(-1.7), Manner::Talking)).abs() < 1e-9);
        let standing = standing(ENGINE, &[], &[day], "2026-12-09");
        assert!((standing.days[0].score().unwrap() - whole).abs() < 1e-9);
        assert_eq!(standing.days[0].spoken, None, "a rating alone is no count of words accepted");

        // A clip goes with its week. What is left of the day does not become the day, nor
        // what is left of an hour the hour.
        db.conn().execute("DELETE FROM clips WHERE id = ?1", [morning]).unwrap();
        record_rating(&db, "2026-12-09", ENGINE).unwrap();
        assert_eq!(hours(&db, ENGINE, "2026-12-09").unwrap(), by_hour);
        let day = day_totals(&db, ENGINE).unwrap().remove(0);
        assert_eq!((day.rated, day.native_words), (400, 400));
        assert!((day.score(None).unwrap() - whole).abs() < 1e-9 && (day.native_sum + 580.0).abs() < 1e-9);

        // It is in the copy, and the fuller of two ratings of a day stays.
        let copy = export(&db, 1).unwrap();
        assert_eq!((copy.languages["en"].day_ratings.len(), copy.languages["en"].day_nativeness.len()), (1, 1));
        let mut other = Db::open_in_memory().unwrap();
        rated_clip(&mut other, 10, 0, 0.5, 50);
        record_rating(&other, "2026-12-09", ENGINE).unwrap();
        assert_eq!(merge(&mut other, &copy).unwrap(), 4, "the rating, how native it sounded, and its two hours");
        assert_eq!(hours(&other, ENGINE, "2026-12-09").unwrap(), by_hour, "and none of the hour it had itself");
        let whole = &day_totals(&other, ENGINE).unwrap()[0];
        assert_eq!((whole.rated, whole.native_words), (400, 400));
        assert!((whole.native_sum + 580.0).abs() < 1e-9);
        assert_eq!(merge(&mut db, &export(&other, 2).unwrap()).unwrap(), 0);
        // A copy with no ratings and no bookmarks in it reads as one that has none.
        let bare: Copy = serde_json::from_str(r#"{"format":2,"written_at":1,"languages":{"en":{"word_days":[]}}}"#).unwrap();
        assert!(bare.languages["en"].day_ratings.is_empty() && bare.languages["en"].bookmarks.is_empty() && bare.languages["en"].hours.is_empty());

        // Clearing the history takes it, with its hours.
        clear(&mut db, 1, false).unwrap();
        assert!(all_day_totals(&db).is_empty() && hours(&db, ENGINE, "2026-12-09").unwrap().is_empty());
    }

    #[test]
    fn the_hours_say_how_long_and_how_of_speech_and_of_practice_apart() {
        let mut db = Db::open_in_memory().unwrap();
        rated_clip(&mut db, 9, 15, 0.9, 100);
        rated_clip(&mut db, 9, 40, 0.8, 50);
        let (talked, read) = (rated_clip(&mut db, 9, 50, 0.7, 30), rated_clip(&mut db, 20, 0, 0.6, 20));
        for (clip, model) in [(talked, "small"), (read, crate::session::READ)] {
            db.conn().execute("UPDATE clips SET bundle_id = 'dev.eugene.schoolofvoice' WHERE id = ?1", [clip]).unwrap();
            db.conn().execute("INSERT INTO transcripts (clip_id, text, segments, confidence, model, created_at) VALUES (?1, '', '[]', 1, ?2, 1)", params![clip, model]).unwrap();
        }
        let kept = |db: &Db| -> Vec<(String, u32, i64, u32)> {
            let mut stmt = db.conn().prepare("SELECT kind, hour, spoken_ms, rated FROM hour_totals ORDER BY kind, hour").unwrap();
            stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))).unwrap().map(|row| row.unwrap()).collect()
        };
        // The days from before hours were kept get theirs from what is there.
        catch_up(&mut db, &Settings::default()).unwrap();
        let of = |kind: &str, hour, ms, rated| (kind.to_owned(), hour, ms, rated);
        let all = [of("read", 20, 3_000, 20), of("speech", 9, 6_000, 150), of("talk", 9, 3_000, 30)];
        assert_eq!(kept(&db), all);
        // A new Mac has all of it from the copy, practice too; and hours that are none are not taken.
        let mut copy = Copy::from_json(&serde_json::to_vec(&export(&db, 1).unwrap()).unwrap()).unwrap();
        let hour = |hour, kind: &str, sum, rated| ("2026-12-10".to_owned(), hour, "pronunciada".to_owned(), kind.to_owned(), 1_000, sum, rated, 0.0, 0);
        copy.languages.get_mut("en").unwrap().hours.extend([hour(24, "speech", 1.0, 2), hour(9, "speech", 3.0, 2), hour(9, "song", 1.0, 2), hour(9, "speech", f64::NAN, 2)]);
        let mut new = Db::open_in_memory().unwrap();
        merge(&mut new, &copy).unwrap();
        assert_eq!(kept(&new), all);
        assert_eq!(merge(&mut new, &copy).unwrap(), 0, "taken once");
        // The chart of speech has nothing of practice in it.
        assert_eq!(hours(&db, ENGINE, "2026-12-09").unwrap().iter().map(|hour| hour.score_words).collect::<Vec<_>>(), [150]);

        // Another hour of the day is counted in, and a day scored once more takes the place of itself.
        rated_clip(&mut db, 11, 0, 0.9, 10);
        record_rating(&db, "2026-12-09", ENGINE).unwrap();
        assert_eq!(kept(&db).iter().filter(|(kind, ..)| kind == "speech").map(|(_, hour, ..)| *hour).collect::<Vec<_>>(), [9, 11]);
        db.conn().execute("UPDATE clip_ratings SET rating_sum = words * 0.5", []).unwrap();
        keep_hours(&db, UnixMillis::MAX).unwrap();
        let rating = |db: &Db| db.conn().query_row("SELECT SUM(rating_sum) FROM hour_totals WHERE kind = 'speech'", [], |row| row.get::<_, f64>(0)).unwrap();
        assert!((rating(&db) - 139.0).abs() < 1e-9, "looked through again, it is what it was");
        record_rating(&db, "2026-12-09", ENGINE).unwrap();
        assert!((rating(&db) - 80.0).abs() < 1e-9, "scored again, it is what it is now");

        // What was said before the history was cleared does not come back into the hours.
        clear(&mut db, crate::now_ms(), false).unwrap();
        catch_up(&mut db, &Settings::default()).unwrap();
        assert!(kept(&db).is_empty());
    }

    #[test]
    fn an_engine_that_hears_no_accent_has_it_from_the_one_that_does() {
        let mut db = Db::open_in_memory().unwrap();
        let clip = rated_clip(&mut db, 9, 15, 0.75, 100);
        let evening = rated_clip(&mut db, 21, 0, 0.75, 4);
        db.conn().execute("UPDATE clip_ratings SET native_sum = 0, native_words = 0 WHERE clip_id = ?1", [evening]).unwrap();
        for (clip, words) in [(clip, 100), (evening, 4)] {
            let second = ClipRating { rating_sum: 0.7 * f64::from(words), rated: words, ..Default::default() };
            db.save_word_scores(clip, SECOND, &[], second).unwrap();
        }
        for by in [ENGINE, SECOND] {
            record_rating(&db, "2026-12-09", by).unwrap();
        }
        let day = |by| day_totals(&db, by).unwrap()[0].score(None).unwrap();
        assert!((day(SECOND) - SECOND.score(0.7, Some(-1.5), Manner::Talking)).abs() < 1e-9);
        assert!((day(ENGINE) - ENGINE.score(0.75, Some(-1.5), Manner::Talking)).abs() < 1e-9);
        // Four words are too few to tell an accent by: the evening has its day's.
        let evening = &hours(&db, SECOND, "2026-12-09").unwrap()[1];
        assert!((evening.score_sum / 4.0 - SECOND.score(0.7, Some(-1.5), Manner::Talking)).abs() < 1e-9);
        assert_eq!(db.clip_rating(clip, SECOND).unwrap().unwrap().native(), Some(-1.5));
    }

    #[test]
    fn bookmarked_words_are_listed_by_the_word_or_by_how_they_come_out_in_speech() {
        let rows = [
            spoken("2026-12-08", "thorough", 4, 1),
            spoken("2026-12-09", "thorough", 4, 1),
            spoken("2026-12-09", "Author", 5, 4),
            // Practised and never said: nothing to place it by.
            tried("2026-12-09", "width", &[0.95]),
        ];
        let mut standing = standing(ENGINE, &rows, &[], "2026-12-09");
        standing.bookmarks = vec!["width".into(), "thorough".into(), "morning".into(), "Author".into()];
        let (first, last) = ("2026-12-03", "2026-12-09");
        let words = |order| marked(&standing, order, first, last).into_iter().map(|word| word.word).collect::<Vec<_>>();

        assert_eq!(words(WordOrder::Alphabet), ["Author", "morning", "thorough", "width"], "whatever the case");
        assert_eq!(words(WordOrder::Lowest), ["Author", "thorough", "morning", "width"], "the unsaid last, by the word");
        let thorough = &marked(&standing, WordOrder::Lowest, first, last)[1];
        assert_eq!((thorough.said, thorough.weak, thorough.right()), (8, 2, Some(0.75)), "every time alike, not every day");
        assert_eq!(marked(&standing, WordOrder::Alphabet, first, last)[3].right(), None);
        // Of the days asked for alone, against as many before them.
        let of_the_day = &marked(&standing, WordOrder::Lowest, last, last)[1];
        assert_eq!((of_the_day.said, of_the_day.before_said, of_the_day.before()), (4, 4, Some(0.75)));
        assert_eq!((thorough.before_said, thorough.before()), (0, None), "nothing of the week before to compare");
    }

    #[test]
    fn a_copy_this_build_cannot_read_is_left_alone() {
        let folder = tempfile::tempdir().unwrap();
        let mut db = Db::open_in_memory().unwrap();
        let newer = Copy { format: COPY_FORMAT + 1, ..Copy::default() };
        let shared = folder.path().join(SHARED_FILE);
        std::fs::write(&shared, serde_json::to_vec(&newer).unwrap()).unwrap();
        assert!(sync(&mut db, folder.path(), 1).is_err());
        assert_eq!(read_file(&shared).unwrap().unwrap().format, COPY_FORMAT + 1, "not taken away");

        // Rows that are no history are passed by.
        let first = || ENGINE.engine().to_owned();
        let day = |date: &str, engine: String, said| (date.to_owned(), engine, "never".to_owned(), said, 0, 0, 0.0, None, None);
        let rows = |word_days| CopiedLanguage { word_days, ..CopiedLanguage::default() };
        let odd = Copy {
            format: COPY_FORMAT,
            written_at: 1,
            cleared_at: None,
            since: None,
            languages: BTreeMap::from([
                ("en".to_owned(), rows(vec![day("not a day", first(), 1), day("2026-12-09", "an engine of tomorrow".into(), 1), day("2026-12-09", first(), 0)])),
                ("a language of tomorrow".to_owned(), rows(vec![day("2026-12-09", first(), 1)])),
                // The second engine does not score German: a row that says it did is no history.
                ("de".to_owned(), rows(vec![day("2026-12-09", SECOND.engine().to_owned(), 1)])),
            ]),
        };
        assert_eq!(merge(&mut db, &odd).unwrap(), 0);
    }

    #[test]
    fn a_copy_written_before_languages_is_read_as_english() {
        let folder = tempfile::tempdir().unwrap();
        let old = r#"{"format":1,"written_at":1,
            "word_days":[["2026-12-09","pronunciada","never",3,1,2,1.5,0.8,0.7]],
            "day_totals":[["2026-12-09","pronunciada",50,40]],
            "sounds":[["2026-12-09","pronunciada","θ",0.4,12]],
            "bookmarks":[["never",true,5]]}"#;
        std::fs::write(folder.path().join(SHARED_FILE), old).unwrap();
        let mut db = Db::open_in_memory().unwrap();
        assert_eq!(sync(&mut db, folder.path(), 2).unwrap().taken, 4);
        let never = &word_days(&db, ENGINE).unwrap()[0];
        assert_eq!((never.word.as_str(), never.said, never.weak, never.tries, never.best), ("never", 3, 1, 2, Some(0.8)));
        assert_eq!(day_totals(&db, ENGINE).unwrap()[0].accepted, 40);
        assert_eq!(bookmarks(&db, ENGLISH).unwrap(), ["never"]);
        // And it is written back with its language named.
        let written = copy_of(folder.path(), &db);
        assert_eq!((written.format, written.languages["en"].sounds.len()), (COPY_FORMAT, 1));
    }

    #[test]
    fn a_cleared_history_does_not_come_back_from_what_is_still_kept() {
        let settings = Settings::default();
        let folder = tempfile::tempdir().unwrap();
        let mut db = Db::open_in_memory().unwrap();
        // A day that was scored, whose recording is still kept for its week, with practice
        // on it; and a copy of the history as it then was.
        let clip = rated_clip(&mut db, 9, 15, 0.9, 100);
        let weak = crate::db::NewWordScore {
            word: "never".into(),
            position: 0,
            segment: 0,
            score: 0.2,
            strict: None,
            start_ms: 0,
            end_ms: 300,
            omitted: false,
            heard: Some(0.9),
            in_dictionary: true,
            stress: None,
            phones: Vec::new(),
        };
        db.save_word_scores(clip, ENGINE, std::slice::from_ref(&weak), crate::db::ClipRating { rating_sum: 0.9, rated: 1, ..Default::default() }).unwrap();
        assert_eq!(catch_up(&mut db, &settings).unwrap(), 1);
        assert!(!all_day_totals(&db).is_empty(), "the day is in the history");
        record_try(&db, "2026-12-09", ENGINE, "never", 0.74).unwrap();
        sync(&mut db, folder.path(), 1).unwrap();
        let before = copy_of(folder.path(), &db);

        let noon = at(9, 12, 0);
        clear(&mut db, noon, false).unwrap();
        assert_eq!(cleared(&db).unwrap(), Some(Cleared { on: "2026-12-09".into(), at: noon }));
        // Not at the next start, from the recording.
        assert_eq!(catch_up(&mut db, &settings).unwrap(), 0);
        // Not from a copy written before, by this Mac or another.
        assert_eq!(merge(&mut db, &before).unwrap(), 0);
        // Nor from an earlier day scored again, by another engine or the same.
        record_day(&mut db, "2026-12-08", ENGINE, &settings).unwrap();
        assert!(all_word_days(&db).is_empty() && all_day_totals(&db).is_empty());
        // Nor with what is said later that same day: the day begins again at the clearing.
        report::save_day(&mut db, "2026-12-09", ENGINE, &settings).unwrap();
        assert!(all_day_totals(&db).is_empty());
        let evening = rated_clip(&mut db, 21, 0, 0.9, 40);
        db.save_word_scores(evening, ENGINE, &[crate::db::NewWordScore { word: "method".into(), phones: vec![crate::db::StoredPhone { ipa: "θ".into(), prob: 0.2, start_ms: 0, end_ms: 50, distinct: None, heard: None }], ..weak }], crate::db::ClipRating { rating_sum: 30.0, rated: 40, ..Default::default() }).unwrap();
        report::save_day(&mut db, "2026-12-09", ENGINE, &settings).unwrap();
        assert_eq!(all_word_days(&db).iter().map(|day| day.word.as_str()).collect::<Vec<_>>(), ["method"]);
        assert_eq!(all_day_totals(&db).iter().map(|day| (day.words, day.rated)).collect::<Vec<_>>(), [(1, 40)]);
        clear(&mut db, at(9, 23, 0), false).unwrap();

        // What is said and practised from then on is history again, a copy's too.
        record_try(&db, "2026-12-10", ENGINE, "never", 0.80).unwrap();
        assert_eq!(all_word_days(&db).len(), 1);
        let other = Db::open_in_memory().unwrap();
        record_try(&other, "2026-12-11", ENGINE, "right", 0.70).unwrap();
        record_try(&other, "2026-12-05", ENGINE, "right", 0.60).unwrap();
        assert_eq!(merge(&mut db, &export(&other, 0).unwrap()).unwrap(), 1, "the day after the clearing, not the one before");
    }

    #[test]
    fn a_day_whose_recordings_have_begun_to_go_keeps_its_counts_when_the_rest_is_scored_again() {
        let settings = Settings::default();
        let mut db = Db::open_in_memory().unwrap();
        let word = |word: &str, score: f64| crate::db::NewWordScore {
            word: word.into(),
            position: 0,
            segment: 0,
            score,
            strict: None,
            start_ms: 0,
            end_ms: 300,
            omitted: false,
            heard: Some(0.9),
            in_dictionary: true,
            stress: None,
            phones: vec![crate::db::StoredPhone { ipa: "θ".into(), prob: score, start_ms: 0, end_ms: 50, distinct: None, heard: None }],
        };
        let score = |db: &mut Db, clip: i64, name: &str| {
            let rating = crate::db::ClipRating { rating_sum: 0.8, rated: 1, ..Default::default() };
            db.save_word_scores(clip, ENGINE, &[word(name, 0.2)], rating).unwrap();
        };
        let (morning, evening) = (rated_clip(&mut db, 9, 15, 0.9, 1), rated_clip(&mut db, 21, 30, 0.9, 1));
        score(&mut db, morning, "thorough");
        score(&mut db, evening, "method");
        record_day(&mut db, "2026-12-09", ENGINE, &settings).unwrap();
        let kept = |db: &Db| {
            let mut words: Vec<String> = word_days(db, ENGINE).unwrap().into_iter().filter(|day| day.said > 0).map(|day| day.word).collect();
            words.sort();
            (words, day_totals(db, ENGINE).unwrap()[0].words)
        };
        let whole = (vec!["method".to_owned(), "thorough".to_owned()], 2);
        assert_eq!(kept(&db), whole);

        // The morning's recording goes, and the evening's is scored once more.
        db.conn().execute("DELETE FROM clips WHERE id = ?1", [morning]).unwrap();
        score(&mut db, evening, "method");
        record_day(&mut db, "2026-12-09", ENGINE, &settings).unwrap();
        assert_eq!(kept(&db), whole, "the evening is not the day");

        // A day that is all there takes what it is counted to be now.
        let later = rated_clip(&mut db, 22, 0, 0.9, 1);
        score(&mut db, later, "rather");
        record_day(&mut db, "2026-12-09", ENGINE, &settings).unwrap();
        assert_eq!(kept(&db).1, 2);
        assert!(kept(&db).0.contains(&"rather".to_owned()));
    }

    #[test]
    fn a_word_that_gives_trouble_takes_in_the_days_still_kept_on_which_it_came_out_right() {
        use chrono::TimeZone;
        let settings = Settings::default();
        let said = |db: &mut Db, day: u32, minute: u32, word: &str, score: f64| {
            let at = chrono::Local.with_ymd_and_hms(2026, 12, day, 9, minute, 0).unwrap().timestamp_millis();
            let path = format!("clips/2026-12-{day:02}/09{minute:02}.opus");
            let clip = crate::db::NewClip { path: &path, started_at: at, duration_ms: 3_000, bundle_id: None, frontmost_bundle_id: None, trigger: None };
            let id = db.insert_clip(&clip).unwrap();
            db.conn().execute("UPDATE clips SET language = 'en' WHERE id = ?1", [id]).unwrap();
            let scored = crate::db::NewWordScore {
                word: word.into(),
                position: 0,
                segment: 0,
                score,
                strict: None,
                start_ms: 0,
                end_ms: 300,
                omitted: false,
                heard: Some(0.9),
                in_dictionary: true,
                stress: None,
                phones: vec![crate::db::StoredPhone { ipa: "θ".into(), prob: score, start_ms: 0, end_ms: 50, distinct: None, heard: None }],
            };
            db.save_word_scores(id, ENGINE, &[scored], crate::db::ClipRating { rating_sum: score, rated: 1, ..Default::default() }).unwrap();
        };
        let days_of = |db: &Db, word: &str| -> Vec<(String, u32, u32)> {
            all_word_days(db).into_iter().filter(|day| day.word == word).map(|day| (day.date, day.said, day.weak)).collect()
        };

        // Right twice on the 8th, weak once on the 9th: two of three, whichever day is taken in first.
        for order in [["2026-12-08", "2026-12-09"], ["2026-12-09", "2026-12-08"]] {
            let mut db = Db::open_in_memory().unwrap();
            said(&mut db, 8, 10, "method", 0.95);
            said(&mut db, 8, 20, "method", 0.95);
            said(&mut db, 8, 30, "other", 0.95);
            said(&mut db, 9, 10, "method", 0.2);
            for date in order {
                record_day(&mut db, date, ENGINE, &settings).unwrap();
            }
            assert_eq!(days_of(&db, "method"), [("2026-12-08".to_owned(), 2, 0), ("2026-12-09".to_owned(), 1, 1)], "{order:?}");
            assert!(days_of(&db, "other").is_empty(), "a word that gave no trouble has no history");
        }

        // A word followed for another reason than trouble in speech gets its days at the
        // start: one practised on a day it was said on, one bookmarked, one a copy brought.
        let mut db = Db::open_in_memory().unwrap();
        said(&mut db, 8, 10, "method", 0.95);
        said(&mut db, 8, 20, "other", 0.95);
        said(&mut db, 8, 30, "third", 0.95);
        said(&mut db, 8, 40, "quiet", 0.95);
        said(&mut db, 9, 10, "third", 0.95);
        for date in ["2026-12-08", "2026-12-09"] {
            record_day(&mut db, date, ENGINE, &settings).unwrap();
        }
        assert!(all_word_days(&db).is_empty());
        record_try(&db, "2026-12-08", ENGINE, "method", 0.7).unwrap();
        set_bookmark(&db, ENGLISH, "other", true, 1).unwrap();
        let other_mac = Db::open_in_memory().unwrap();
        record_try(&other_mac, "2026-12-10", ENGINE, "third", 0.6).unwrap();
        merge(&mut db, &export(&other_mac, 0).unwrap()).unwrap();
        assert_eq!(catch_up(&mut db, &settings).unwrap(), 0, "no day is new");
        assert_eq!(days_of(&db, "method"), [("2026-12-08".to_owned(), 1, 0)]);
        assert_eq!(all_word_days(&db).iter().find(|day| day.word == "method").unwrap().tries, 1, "the try stays on its day");
        assert_eq!(days_of(&db, "other"), [("2026-12-08".to_owned(), 1, 0)]);
        assert_eq!(days_of(&db, "third"), [("2026-12-08".to_owned(), 1, 0), ("2026-12-09".to_owned(), 1, 0), ("2026-12-10".to_owned(), 0, 0)]);
        assert!(days_of(&db, "quiet").is_empty(), "a word nobody follows has no history");

        // A day's row is not replaced by a count of the clips that are left of the day.
        db.conn().execute("UPDATE word_days SET said = 5, weak = 2 WHERE word = 'other'", []).unwrap();
        catch_up(&mut db, &settings).unwrap();
        assert_eq!(days_of(&db, "other"), [("2026-12-08".to_owned(), 5, 2)]);

        // And not while no history of words is kept.
        let mut db = Db::open_in_memory().unwrap();
        said(&mut db, 8, 10, "method", 0.95);
        record_day(&mut db, "2026-12-08", ENGINE, &settings).unwrap();
        set_bookmark(&db, ENGLISH, "method", true, 1).unwrap();
        catch_up(&mut db, &Settings { keep_history: false, ..Settings::default() }).unwrap();
        assert!(all_word_days(&db).is_empty());

        // A day from before the history was cleared stays out, though its recording is kept.
        let mut db = Db::open_in_memory().unwrap();
        said(&mut db, 8, 10, "method", 0.95);
        record_day(&mut db, "2026-12-08", ENGINE, &settings).unwrap();
        clear(&mut db, at(9, 7, 0), false).unwrap();
        said(&mut db, 9, 10, "method", 0.2);
        record_day(&mut db, "2026-12-09", ENGINE, &settings).unwrap();
        assert_eq!(days_of(&db, "method"), [("2026-12-09".to_owned(), 1, 1)]);
    }

    #[test]
    fn a_words_turns_are_in_the_order_of_its_days() {
        // Weak on the first day, half right on the second, right on the third.
        assert_eq!(turns([(2, 2), (2, 1), (0, 0), (1, 0)]), [false, false, true, false, true]);
        assert_eq!(turns([(1, 3)]), [false], "never more than it was said");
        assert!(turns([]).is_empty());
    }

    #[test]
    fn a_history_cleared_on_one_mac_is_cleared_on_the_other_and_comes_back_from_neither() {
        let folder = tempfile::tempdir().unwrap();
        let (mut here, mut there) = (Db::open_in_memory().unwrap(), Db::open_in_memory().unwrap());
        for db in [&mut here, &mut there] {
            record_try(db, "2026-12-08", ENGINE, "never", 0.74).unwrap();
            record_speech(db, "2026-12-09", ENGINE, &[], 50, 40, true).unwrap();
            db.save_sound_progress("2026-12-09", ENGINE, &[("θ".to_owned(), 0.4, 12)]).unwrap();
        }
        // The other Mac heard something after the clearing too, and is asked later.
        record_try(&there, "2026-12-10", ENGINE, "method", 0.8).unwrap();
        sync(&mut here, folder.path(), 1).unwrap();

        // A Mac that is out of use has a file there too, which would keep all of it.
        let mut old = Db::open_in_memory().unwrap();
        record_try(&old, "2026-11-08", ENGINE, "never", 0.74).unwrap();
        sync(&mut old, folder.path(), 1).unwrap();
        sync(&mut here, folder.path(), 1).unwrap();

        assert_eq!(clear(&mut here, at(9, 12, 0), true).unwrap(), 3);
        write_copy(&here, folder.path(), at(9, 12, 0)).unwrap();
        remove_copies(&here, folder.path(), at(9, 12, 0)).unwrap();
        let nowhere = |word: &str| std::fs::read_dir(folder.path()).unwrap().all(|file| !std::fs::read_to_string(file.unwrap().path()).unwrap().contains(word));
        assert!(nowhere("never"));
        assert_eq!(sync(&mut here, folder.path(), 2).unwrap(), Synced::default());
        assert!(all_word_days(&here).is_empty() && all_day_totals(&here).is_empty());

        sync(&mut there, folder.path(), 3).unwrap();
        let left = |db: &Db| all_word_days(db).into_iter().map(|day| day.word).collect::<Vec<_>>();
        assert_eq!((left(&there), all_day_totals(&there).len()), (vec!["method".to_owned()], 0));
        assert!(nowhere("never"));
        sync(&mut here, folder.path(), 4).unwrap();
        assert_eq!(left(&here), ["method"], "and what came after it is both's");
        // What the other said later on the day of the clearing is history, because it knows of it.
        record_try(&there, "2026-12-09", ENGINE, "evening", 0.8).unwrap();
        sync(&mut there, folder.path(), 5).unwrap();
        sync(&mut here, folder.path(), 6).unwrap();
        assert_eq!(left(&here), ["evening", "method"]);

        // One made with no copy kept was this Mac's alone: turned on later, the copy takes
        // nothing from the other.
        let (mut laptop, mut desk) = (Db::open_in_memory().unwrap(), Db::open_in_memory().unwrap());
        record_try(&laptop, "2026-12-05", ENGINE, "never", 0.7).unwrap();
        clear(&mut laptop, at(9, 12, 0), false).unwrap();
        record_try(&desk, "2026-12-01", ENGINE, "third", 0.7).unwrap();
        let shared = tempfile::tempdir().unwrap();
        sync(&mut laptop, shared.path(), 1).unwrap();
        sync(&mut desk, shared.path(), 2).unwrap();
        sync(&mut laptop, shared.path(), 3).unwrap();
        assert_eq!((left(&desk), left(&laptop)), (vec!["third".to_owned()], vec![]));

        // A clearing that a clock running ahead put into next year clears nothing.
        let mut odd = export(&there, 5).unwrap();
        odd.cleared_at = Some(crate::now_ms() + 300 * DAY_MS);
        merge(&mut here, &odd).unwrap();
        assert_eq!(left(&here), ["evening", "method"]);
    }

    #[test]
    fn a_day_that_was_scored_and_not_counted_is_counted_at_the_next_start() {
        // The app ended between the last recording's scores and the day's renewal.
        let settings = Settings::default();
        let mut db = Db::open_in_memory().unwrap();
        let scored = |db: &mut Db, hour: u32, words: u32| {
            let clip = rated_clip(db, hour, 0, 0.9, words);
            db.conn().execute("INSERT INTO word_scores (clip_id, engine, word, position, score) VALUES (?1, 'pronunciada', 'method', 0, 0.9)", [clip]).unwrap();
        };
        scored(&mut db, 9, 40);
        assert_eq!(catch_up(&mut db, &settings).unwrap(), 1);
        scored(&mut db, 21, 60);
        assert_eq!(all_day_totals(&db)[0].rated, 40);
        assert_eq!((catch_up(&mut db, &settings).unwrap(), all_day_totals(&db)[0].rated), (1, 100));
        assert_eq!(catch_up(&mut db, &settings).unwrap(), 0, "once");
    }

    #[test]
    fn a_run_that_began_before_the_history_was_turned_off_adds_no_word_to_it() {
        let mut db = Db::open_in_memory().unwrap();
        let began_with = Settings::default();
        let clip = rated_clip(&mut db, 9, 0, 0.9, 1);
        let weak = crate::db::NewWordScore {
            word: "never".into(), position: 0, segment: 0, score: 0.2, strict: None, start_ms: 0, end_ms: 300, omitted: false,
            heard: Some(0.9), in_dictionary: true, stress: None,
            phones: vec![crate::db::StoredPhone { ipa: "n".into(), prob: 0.2, start_ms: 0, end_ms: 50, distinct: None, heard: None }],
        };
        db.save_word_scores(clip, ENGINE, &[weak], crate::db::ClipRating { rating_sum: 0.9, rated: 1, ..Default::default() }).unwrap();
        db.save_settings(&Settings { keep_history: false, ..Settings::default() }).unwrap();
        report::save_day(&mut db, "2026-12-09", ENGINE, &began_with).unwrap();
        assert_eq!((all_word_days(&db).len(), all_day_totals(&db).len()), (0, 1), "the day's counts name no word");
    }

    #[test]
    fn a_day_of_short_stretches_has_the_persons_usual_accent() {
        let day = |date: &str, native_sum, native_words| DayTotal { date: date.into(), scoring: ENGINE, words: 60, accepted: 50, rating_sum: 45.0, rated: 60, native_sum, native_words };
        let totals = [day("2026-12-08", -90.0, 60), day("2026-12-09", 0.0, 0)];
        let standing = standing(ENGINE, &[], &totals, "2026-12-09");
        assert_eq!(standing.days[0].score(), standing.days[1].score(), "the same speech is worth the same");
        // And a measurement is taken over one of as many words.
        let mut db = Db::open_in_memory().unwrap();
        let clip = rated_clip(&mut db, 9, 0, 0.75, 100);
        record_rating(&db, "2026-12-09", ENGINE).unwrap();
        db.conn().execute("UPDATE clip_ratings SET native_sum = -300 WHERE clip_id = ?1", [clip]).unwrap();
        record_rating(&db, "2026-12-09", ENGINE).unwrap();
        assert_eq!(all_day_totals(&db)[0].native_sum, -300.0);
    }
}
