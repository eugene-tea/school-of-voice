//! `coach.db`: the SQLite file beside the clips.

use std::path::Path;

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::scale::Manner;
use crate::settings::Settings;
use crate::{Language, Result, Scoring, UnixMillis};

/// One entry per schema version, applied in order; `PRAGMA user_version` is how many ran.
const MIGRATIONS: &[&str] = &[
    include_str!("schema.sql"),
    include_str!("schema_2.sql"),
    include_str!("schema_3.sql"),
    include_str!("schema_4.sql"),
    include_str!("schema_5.sql"),
    include_str!("schema_6.sql"),
    include_str!("schema_7.sql"),
    include_str!("schema_8.sql"),
    include_str!("schema_9.sql"),
    include_str!("schema_10.sql"),
    include_str!("schema_11.sql"),
    include_str!("schema_12.sql"),
    include_str!("schema_13.sql"),
    include_str!("schema_14.sql"),
    include_str!("schema_15.sql"),
    include_str!("schema_16.sql"),
    include_str!("schema_17.sql"),
    include_str!("schema_18.sql"),
];

/// What an engine made of a clip as a whole. Sums over its words, so that the stretches of a
/// clip, and the clips of a day, add up with every word weighing the same.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ClipRating {
    /// The rating (0 to 1) times the words it is of, and those words.
    pub rating_sum: f64,
    pub rated: u32,
    /// How native it sounded, in log odds, times the words it is of, and those words.
    pub native_sum: f64,
    pub native_words: u32,
}

impl ClipRating {
    /// Counts in a stretch of `words` words. What the engine did not say is not counted.
    pub fn add(&mut self, scored: &crate::engine::Scored, words: u32) {
        let said = |value: Option<f64>| value.filter(|value| value.is_finite()).map(|value| value.clamp(0.0, 1.0));
        if let Some(rating) = said(scored.rating) {
            self.rating_sum += rating * f64::from(words);
            self.rated += words;
        }
        if let Some(native) = said(scored.nativeness).filter(|_| words >= crate::scale::ACCENT_WORDS) {
            // A certainty has no odds, and one stretch is not to outweigh a day.
            let native = native.clamp(0.001, 0.999);
            self.native_sum += (native / (1.0 - native)).ln() * f64::from(words);
            self.native_words += words;
        }
    }

    /// How native it sounded, in log odds, where there was enough said to tell.
    pub fn native(&self) -> Option<f64> {
        (self.native_words >= crate::scale::ACCENT_WORDS).then(|| self.native_sum / f64::from(self.native_words))
    }

    /// The app's score of it ([`crate::scale`]). `usual`: how native its speaker sounds
    /// otherwise, for something too short to tell. `None`: no engine rated it.
    pub fn score(&self, by: Scoring, usual: Option<f64>, manner: Manner) -> Option<f64> {
        (self.rated > 0).then(|| by.score(self.rating_sum / f64::from(self.rated), self.native().or(usual), manner))
    }
}

impl std::ops::AddAssign for ClipRating {
    fn add_assign(&mut self, other: Self) {
        self.rating_sum += other.rating_sum;
        self.rated += other.rated;
        self.native_sum += other.native_sum;
        self.native_words += other.native_words;
    }
}

pub struct Db {
    conn: Connection,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Clip {
    pub id: i64,
    pub path: String,
    pub started_at: UnixMillis,
    pub local_date: String,
    pub duration_ms: i64,
    pub bundle_id: Option<String>,
    pub frontmost_bundle_id: Option<String>,
    pub trigger: Option<String>,
    pub status: String,
    /// The language the transcriber heard in it; none before it has a transcript.
    pub language: Option<Language>,
}

#[derive(Debug, Clone)]
pub struct NewClip<'a> {
    pub path: &'a str,
    pub started_at: UnixMillis,
    pub duration_ms: i64,
    pub bundle_id: Option<&'a str>,
    pub frontmost_bundle_id: Option<&'a str>,
    pub trigger: Option<&'a str>,
}

/// A transcript as it is kept: the transcriber's segments, each with its words.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredTranscript {
    pub clip_id: i64,
    pub language: Language,
    pub text: String,
    pub segments: Vec<StoredSegment>,
    pub confidence: f64,
    pub model: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StoredSegment {
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
    pub confidence: f64,
    pub words: Vec<StoredWord>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StoredWord {
    pub word: String,
    pub start_ms: i64,
    pub end_ms: i64,
    pub confidence: f64,
}

/// One sound of a scored word.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StoredPhone {
    pub ipa: String,
    /// The probability that a listener would accept the sound.
    pub prob: f64,
    pub start_ms: i64,
    pub end_ms: i64,
    /// For a consonant, and in practice for a vowel too: the probability that it came out
    /// as itself and not as the sound nearest to it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distinct: Option<f64>,
    /// The sound an engine heard in its place, when it names one; empty when it heard none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heard: Option<String>,
}

impl StoredPhone {
    /// Whether the sound is something to work on: a listener would not accept it, or it
    /// came out as another sound.
    pub fn is_weak(&self, bar: f64) -> bool {
        self.prob < bar || self.distinct.is_some_and(|distinct| distinct < bar)
    }

    /// Whether an engine says the sound came out as another one: by its second question,
    /// or by naming what it heard in place of a sound it would not accept.
    pub fn is_another(&self, bar: f64) -> bool {
        self.distinct.is_some_and(|distinct| distinct < bar) || (self.heard.is_some() && self.prob < bar)
    }
}

/// A word as the scoring engine judged it, ready to be stored.
#[derive(Debug, Clone, PartialEq)]
pub struct NewWordScore {
    /// Lower case, without the punctuation around it.
    pub word: String,
    /// The word's index among the scored words of the clip.
    pub position: i64,
    /// The index of its segment in the transcript.
    pub segment: i64,
    /// The probability that a listener would accept the word.
    pub score: f64,
    /// The same at the engine's strictest, for a word of practice: kept, and judges nothing
    /// (`engine::STRICTEST`).
    pub strict: Option<f64>,
    pub start_ms: i64,
    pub end_ms: i64,
    pub omitted: bool,
    /// How sure the transcriber was that this is the word; `None` when it could not be matched.
    pub heard: Option<f64>,
    pub in_dictionary: bool,
    pub stress: Option<f64>,
    pub phones: Vec<StoredPhone>,
}

/// A scored word with what the report needs from its clip.
#[derive(Debug, Clone, PartialEq)]
pub struct WordRow {
    pub clip_id: i64,
    pub clip_started_at: UnixMillis,
    pub local_date: String,
    pub bundle_id: Option<String>,
    pub word: String,
    pub position: i64,
    pub segment: i64,
    pub score: f64,
    pub strict: Option<f64>,
    pub start_ms: i64,
    pub end_ms: i64,
    pub omitted: bool,
    pub heard: Option<f64>,
    pub in_dictionary: bool,
    pub stress: Option<f64>,
    pub phones: Vec<StoredPhone>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PracticeAttempt {
    pub date: String,
    pub word: String,
    pub scoring: Scoring,
    pub score: f64,
    pub previous_score: Option<f64>,
    pub attempted_at: UnixMillis,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ClipTotals {
    pub count: i64,
    pub duration_ms: i64,
    pub oldest_started_at: Option<UnixMillis>,
}

/// The clips of a language (`?2`) an engine (`?1`) has still to score: those with a
/// transcript and no scores, and those another engine scored. An engine is done with a clip
/// once the clip has its rating, or its note that it would not judge it. A rating that is
/// marked for one more scoring (fewer than no native words, schema 12) stands until then.
const TO_SCORE: &str = "language = ?2 AND (status = 'transcribed' OR (status = 'scored'
    AND NOT EXISTS (SELECT 1 FROM clip_ratings r WHERE r.clip_id = clips.id AND r.engine = ?1 AND r.native_words >= 0)
    AND NOT EXISTS (SELECT 1 FROM clip_skips s WHERE s.clip_id = clips.id AND s.engine = ?1)))";

/// Speech: every clip but those of a practice session ([`crate::session::APP`]), which
/// are kept and looked through like any other and count for nothing in how a person
/// speaks. For a query that names the clips `c`.
pub(crate) const SPEECH: &str = "c.bundle_id IS NOT 'dev.eugene.schoolofvoice'";

/// How long a statement waits for another connection that writes.
pub(crate) const BUSY_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

/// What is noted with a clip an engine ended on.
pub(crate) const ENGINE_ENDED: &str = "the engine ended on it";

const CLIP_COLUMNS: &str =
    "id, path, started_at, local_date, duration_ms, bundle_id, frontmost_bundle_id, trigger, status, language";

/// Moves a clip on to `status`. A clip that is gone is this clip's failure and not the
/// database's: the purge runs beside the nightly run, and may take a clip the run is on.
fn mark(tx: &rusqlite::Transaction<'_>, clip_id: i64, status: &str) -> Result<()> {
    match tx.execute("UPDATE clips SET status = ?2, drop_reason = NULL WHERE id = ?1", params![clip_id, status])? {
        0 => Err(crate::Error::Invalid(format!("clip {clip_id} is no longer kept"))),
        _ => Ok(()),
    }
}

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        Self::init(Connection::open(path)?)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(mut conn: Connection) -> Result<Self> {
        // WAL: the capture thread writes while the UI reads. secure_delete: a purged row's
        // bytes are overwritten, not left in the file's free pages.
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.pragma_update(None, "secure_delete", "ON")?;
        conn.busy_timeout(BUSY_TIMEOUT)?;

        let version = conn.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))? as usize;
        if version > MIGRATIONS.len() {
            return Err(crate::Error::Invalid(format!(
                "coach.db is schema {version}, newer than this build knows ({})",
                MIGRATIONS.len()
            )));
        }
        for (index, sql) in MIGRATIONS.iter().enumerate().skip(version) {
            let tx = conn.transaction()?;
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", index as i64 + 1)?;
            tx.commit()?;
        }
        Ok(Self { conn })
    }

    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    /// For a change of several rows that happens whole or not at all.
    pub fn conn_mut(&mut self) -> &mut Connection {
        &mut self.conn
    }

    /// Keeps a clip, under a number no clip had before: a run may still be on one that was
    /// purged under it, and what it has to say of that one must not be said of the next.
    pub fn insert_clip(&self, clip: &NewClip<'_>) -> Result<i64> {
        // Begun as a writer: one that begins as a reader is refused at once where another
        // connection wrote meanwhile, and the recording would be lost for want of its row.
        let tx = rusqlite::Transaction::new_unchecked(&self.conn, rusqlite::TransactionBehavior::Immediate)?;
        let id: i64 = tx.query_row(
            "SELECT 1 + MAX((SELECT COALESCE(MAX(id), 0) FROM clips),
                            (SELECT COALESCE(MAX(CAST(value AS INTEGER)), 0) FROM settings WHERE key = 'last_clip'))",
            [],
            |row| row.get(0),
        )?;
        tx.execute("INSERT INTO settings (key, value) VALUES ('last_clip', ?1) ON CONFLICT (key) DO UPDATE SET value = excluded.value", [id.to_string()])?;
        tx.execute(
            "INSERT INTO clips (id, path, started_at, local_date, duration_ms, bundle_id, frontmost_bundle_id, trigger)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                id,
                clip.path,
                clip.started_at,
                crate::paths::local_date(clip.started_at),
                clip.duration_ms,
                clip.bundle_id,
                clip.frontmost_bundle_id,
                clip.trigger,
            ],
        )?;
        tx.commit()?;
        Ok(id)
    }

    /// The newest clips first.
    pub fn recent_clips(&self, limit: u32) -> Result<Vec<Clip>> {
        let mut stmt =
            self.conn.prepare(&format!("SELECT {CLIP_COLUMNS} FROM clips ORDER BY started_at DESC, id DESC LIMIT ?1"))?;
        let rows = stmt.query_map([limit], Self::clip_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn clip(&self, id: i64) -> Result<Option<Clip>> {
        Ok(self
            .conn
            .query_row(&format!("SELECT {CLIP_COLUMNS} FROM clips WHERE id = ?1"), [id], Self::clip_from_row)
            .optional()?)
    }

    fn clip_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Clip> {
        Ok(Clip {
            id: row.get(0)?,
            path: row.get(1)?,
            started_at: row.get(2)?,
            local_date: row.get(3)?,
            duration_ms: row.get(4)?,
            bundle_id: row.get(5)?,
            frontmost_bundle_id: row.get(6)?,
            trigger: row.get(7)?,
            status: row.get(8)?,
            // A code this build does not know is a language it does nothing with.
            language: row.get::<_, Option<String>>(9)?.as_deref().and_then(Language::from_id),
        })
    }

    pub fn clip_totals(&self) -> Result<ClipTotals> {
        Ok(self.conn.query_row(
            "SELECT COUNT(*), COALESCE(SUM(duration_ms), 0), MIN(started_at) FROM clips",
            [],
            |row| {
                Ok(ClipTotals {
                    count: row.get(0)?,
                    duration_ms: row.get(1)?,
                    oldest_started_at: row.get(2)?,
                })
            },
        )?)
    }

    /// The clips in one state of the nightly run, the oldest first.
    pub fn clips_with_status(&self, status: &str) -> Result<Vec<Clip>> {
        let mut stmt = self.conn.prepare(&format!("SELECT {CLIP_COLUMNS} FROM clips WHERE status = ?1 ORDER BY started_at, id"))?;
        let rows = stmt.query_map([status], Self::clip_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn count_clips_with_status(&self, status: &str) -> Result<i64> {
        Ok(self.conn.query_row("SELECT COUNT(*) FROM clips WHERE status = ?1", [status], |row| row.get(0))?)
    }

    /// The clips `by` has still to score, the oldest first: the ones of its language just
    /// transcribed, and the ones only another engine has scored (after the engine was changed).
    pub fn clips_to_score(&self, by: Scoring) -> Result<Vec<Clip>> {
        let mut stmt = self.conn.prepare(&format!("SELECT {CLIP_COLUMNS} FROM clips WHERE {TO_SCORE} ORDER BY started_at, id"))?;
        let rows = stmt.query_map([by.engine(), by.language.id()], Self::clip_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Notes that `engine` looked at a clip another engine has scored and found nothing it
    /// would judge, so that it does not look again.
    pub fn skip_clip(&self, clip_id: i64, by: Scoring, reason: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO clip_skips (clip_id, engine, reason) VALUES (?1, ?2, ?3)
             ON CONFLICT (clip_id, engine) DO UPDATE SET reason = excluded.reason",
            params![clip_id, by.engine(), reason],
        )?;
        Ok(())
    }

    /// How many of the clips that wait for `by` (for their transcript, after a failure,
    /// or for its scores) were made on another local day than `date`: whether what waits is
    /// that day's alone.
    pub fn count_clips_waiting_from_other_days(&self, by: Scoring, date: &str) -> Result<i64> {
        Ok(self.conn.query_row(
            &format!("SELECT COUNT(*) FROM clips WHERE (status IN ('captured', 'failed') OR ({TO_SCORE})) AND local_date <> ?3"),
            [by.engine(), by.language.id(), date],
            |row| row.get(0),
        )?)
    }

    pub fn count_clips_to_score(&self, by: Scoring) -> Result<i64> {
        Ok(self.conn.query_row(
            &format!("SELECT COUNT(*) FROM clips WHERE {TO_SCORE}"),
            [by.engine(), by.language.id()],
            |row| row.get(0),
        )?)
    }

    pub fn set_clip_status(&self, id: i64, status: &str, drop_reason: Option<&str>) -> Result<()> {
        self.conn.execute(
            "UPDATE clips SET status = ?2, drop_reason = ?3 WHERE id = ?1",
            params![id, status, drop_reason],
        )?;
        Ok(())
    }

    /// Puts every failed clip back where it stopped, to be tried again: before its
    /// transcript, or before its scores.
    pub fn retry_failed(&self) -> Result<usize> {
        Ok(self.conn.execute(
            "UPDATE clips SET drop_reason = CASE WHEN drop_reason = ?1 THEN drop_reason END, status = CASE
                 WHEN EXISTS (SELECT 1 FROM transcripts t WHERE t.clip_id = clips.id) THEN 'transcribed'
                 ELSE 'captured' END
             WHERE status = 'failed'",
            [ENGINE_ENDED],
        )?)
    }

    /// Notes that an engine ended on a clip, for the clip to have its turn after the others from
    /// here on: whether it was the clip's doing is not always known, and it is not to stand in
    /// the way of the rest twice. The note goes once the clip is done.
    pub fn note_engine_ended(&self, id: i64) -> Result<()> {
        self.conn.execute("UPDATE clips SET drop_reason = ?2 WHERE id = ?1", params![id, ENGINE_ENDED])?;
        Ok(())
    }

    /// The clips an engine ended on ([`Db::note_engine_ended`]).
    pub fn clips_an_engine_ended_on(&self) -> Result<std::collections::HashSet<i64>> {
        let mut stmt = self.conn.prepare("SELECT id FROM clips WHERE drop_reason = ?1")?;
        let rows = stmt.query_map([ENGINE_ENDED], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Forgets every transcript and score, so that the next run does all the clips again:
    /// for after the transcriber's model or an engine was changed.
    pub fn forget_processing(&mut self) -> Result<usize> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM transcripts", [])?;
        tx.execute("DELETE FROM word_scores", [])?;
        tx.execute("DELETE FROM clip_ratings", [])?;
        tx.execute("DELETE FROM clip_skips", [])?;
        let clips = tx.execute(
            "UPDATE clips SET status = 'captured', drop_reason = NULL, language = NULL WHERE status != 'captured'",
            [],
        )?;
        tx.commit()?;
        Ok(clips)
    }

    pub fn drop_reason(&self, id: i64) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT drop_reason FROM clips WHERE id = ?1", [id], |row| row.get(0))
            .optional()?
            .flatten())
    }

    /// Keeps a clip's transcript and its language and marks the clip transcribed, together.
    pub fn save_transcript(&mut self, transcript: &StoredTranscript, now: UnixMillis) -> Result<()> {
        let segments = serde_json::to_string(&transcript.segments)?;
        let tx = self.conn.transaction()?;
        mark(&tx, transcript.clip_id, "transcribed")?;
        tx.execute("UPDATE clips SET language = ?2 WHERE id = ?1", params![transcript.clip_id, transcript.language.id()])?;
        tx.execute(
            "INSERT INTO transcripts (clip_id, text, segments, confidence, model, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (clip_id) DO UPDATE SET text = excluded.text, segments = excluded.segments,
                 confidence = excluded.confidence, model = excluded.model, created_at = excluded.created_at",
            params![transcript.clip_id, transcript.text, segments, transcript.confidence, transcript.model, now],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn transcript(&self, clip_id: i64) -> Result<Option<StoredTranscript>> {
        let row: Option<(String, String, f64, String, Option<String>)> = self
            .conn
            .query_row(
                "SELECT t.text, t.segments, t.confidence, t.model, c.language
                   FROM transcripts t JOIN clips c ON c.id = t.clip_id WHERE t.clip_id = ?1",
                [clip_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
            )
            .optional()?;
        let Some((text, segments, confidence, model, language)) = row else { return Ok(None) };
        // A transcript in a language this build does not know is one it cannot use.
        let Some(language) = language.as_deref().and_then(Language::from_id) else { return Ok(None) };
        Ok(Some(StoredTranscript { clip_id, language, text, segments: serde_json::from_str(&segments)?, confidence, model }))
    }

    /// Keeps an engine's words of a clip and what it made of the clip as a whole in place of what it
    /// made of the clip before, and marks the clip scored, together.
    pub fn save_word_scores(&mut self, clip_id: i64, by: Scoring, words: &[NewWordScore], rating: ClipRating) -> Result<()> {
        let engine = by.engine();
        let tx = self.conn.transaction()?;
        mark(&tx, clip_id, "scored")?;
        tx.execute("DELETE FROM word_scores WHERE clip_id = ?1 AND engine = ?2", params![clip_id, engine])?;
        tx.execute(
            "INSERT INTO clip_ratings (clip_id, engine, rating_sum, words, native_sum, native_words) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (clip_id, engine) DO UPDATE SET rating_sum = excluded.rating_sum, words = excluded.words,
                 native_sum = excluded.native_sum, native_words = excluded.native_words",
            params![clip_id, engine, rating.rating_sum, rating.rated, rating.native_sum, rating.native_words],
        )?;
        {
            let mut insert = tx.prepare(
                "INSERT INTO word_scores (clip_id, engine, word, position, score, phonemes, segment, start_ms, end_ms,
                                          omitted, heard, in_dictionary, stress, strict)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            )?;
            for word in words {
                insert.execute(params![
                    clip_id,
                    engine,
                    word.word,
                    word.position,
                    word.score,
                    serde_json::to_string(&word.phones)?,
                    word.segment,
                    word.start_ms,
                    word.end_ms,
                    word.omitted,
                    word.heard,
                    word.in_dictionary,
                    word.stress,
                    word.strict,
                ])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Every word `by` scored in the speech of the days `from..=to`, in the order said.
    pub fn scored_words(&self, by: Scoring, from: &str, to: &str) -> Result<Vec<WordRow>> {
        self.word_rows(
            &format!("w.engine = ?1 AND c.language = ?2 AND c.local_date BETWEEN ?3 AND ?4 AND {SPEECH}"),
            params![by.engine(), by.language.id(), from, to],
        )
    }

    /// Every word `by` scored in one clip, in the order said.
    pub fn scored_words_in(&self, by: Scoring, clip_id: i64) -> Result<Vec<WordRow>> {
        self.word_rows("w.engine = ?1 AND c.language = ?2 AND c.id = ?3", params![by.engine(), by.language.id(), clip_id])
    }

    /// What an engine made of a clip as a whole, with the accent as it is heard for that
    /// engine ([`Scoring::accent_by`]).
    pub fn clip_rating(&self, clip_id: i64, by: Scoring) -> Result<Option<ClipRating>> {
        Ok(self
            .conn
            .query_row(
                "SELECT r.rating_sum, r.words, COALESCE(a.native_sum, 0.0), MAX(COALESCE(a.native_words, 0), 0)
                   FROM clip_ratings r LEFT JOIN clip_ratings a ON a.clip_id = r.clip_id AND a.engine = ?3
                  WHERE r.clip_id = ?1 AND r.engine = ?2",
                params![clip_id, by.engine(), by.accent_by().engine()],
                |row| Ok(ClipRating { rating_sum: row.get(0)?, rated: row.get(1)?, native_sum: row.get(2)?, native_words: row.get(3)? }),
            )
            .optional()?)
    }

    /// The clips recorded for `app` from `since` on, in the order said.
    pub fn clips_of_app_since(&self, app: &str, since: UnixMillis) -> Result<Vec<Clip>> {
        let mut stmt = self
            .conn
            .prepare(&format!("SELECT {CLIP_COLUMNS} FROM clips WHERE bundle_id = ?1 AND started_at >= ?2 ORDER BY started_at, id"))?;
        let rows = stmt.query_map(params![app, since], Self::clip_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Every time one word was scored by `by`, in everything still kept: a practice
    /// session's clips with the rest, as a search looks through them all.
    pub fn scored_words_of(&self, by: Scoring, word: &str) -> Result<Vec<WordRow>> {
        self.word_rows("w.engine = ?1 AND c.language = ?2 AND w.word = ?3", params![by.engine(), by.language.id(), word])
    }

    fn word_rows(&self, which: &str, values: &[&dyn rusqlite::ToSql]) -> Result<Vec<WordRow>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT c.id, c.started_at, c.local_date, c.bundle_id, w.word, w.position, w.segment, w.score,
                    w.start_ms, w.end_ms, w.omitted, w.heard, w.in_dictionary, w.stress, w.phonemes, w.strict
             FROM word_scores w JOIN clips c ON c.id = w.clip_id
             WHERE {which}
             ORDER BY c.started_at, c.id, w.position"
        ))?;
        let rows = stmt.query_map(values, |row| {
            let phones: Option<String> = row.get(14)?;
            Ok((
                WordRow {
                    clip_id: row.get(0)?,
                    clip_started_at: row.get(1)?,
                    local_date: row.get(2)?,
                    bundle_id: row.get(3)?,
                    word: row.get(4)?,
                    position: row.get(5)?,
                    segment: row.get(6)?,
                    score: row.get(7)?,
                    strict: row.get(15)?,
                    start_ms: row.get(8)?,
                    end_ms: row.get(9)?,
                    omitted: row.get(10)?,
                    heard: row.get(11)?,
                    in_dictionary: row.get(12)?,
                    stress: row.get(13)?,
                    phones: Vec::new(),
                },
                phones,
            ))
        })?;
        let mut words = Vec::new();
        for row in rows {
            let (mut word, phones) = row?;
            if let Some(phones) = phones {
                word.phones = serde_json::from_str(&phones)?;
            }
            words.push(word);
        }
        Ok(words)
    }

    /// The days that have speech scored by `by`, the newest first.
    pub fn scored_dates(&self, by: Scoring) -> Result<Vec<String>> {
        // By the clips, a few hundred, and not by their words, tens of thousands: this is
        // asked every time a report is shown.
        let mut stmt = self.conn.prepare(&format!(
            "SELECT DISTINCT c.local_date FROM clips c
              WHERE c.language = ?2 AND {SPEECH} AND EXISTS (SELECT 1 FROM word_scores w WHERE w.clip_id = c.id AND w.engine = ?1)
              ORDER BY c.local_date DESC",
        ))?;
        let rows = stmt.query_map([by.engine(), by.language.id()], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Whether `by` has scored any word of a day's speech.
    pub fn has_scores(&self, by: Scoring, date: &str) -> Result<bool> {
        Ok(self.conn.query_row(
            &format!(
                "SELECT EXISTS (SELECT 1 FROM clips c JOIN word_scores w ON w.clip_id = c.id
                                 WHERE c.local_date = ?3 AND c.language = ?2 AND w.engine = ?1 AND {SPEECH})"
            ),
            [by.engine(), by.language.id(), date],
            |row| row.get(0),
        )?)
    }

    /// Replaces a day's averages by sound: what stays after the day's recordings are gone.
    pub fn save_sound_progress(&mut self, date: &str, by: Scoring, sounds: &[(String, f64, i64)]) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute(
            "DELETE FROM progress_stats WHERE date = ?1 AND language = ?2 AND engine = ?3 AND kind = 'sound'",
            params![date, by.language.id(), by.engine()],
        )?;
        {
            let mut insert = tx.prepare(
                "INSERT INTO progress_stats (date, kind, key, language, engine, avg_score, count)
                 VALUES (?1, 'sound', ?2, ?3, ?4, ?5, ?6)",
            )?;
            for (sound, average, count) in sounds {
                insert.execute(params![date, sound, by.language.id(), by.engine(), average, count])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn insert_practice_attempt(&self, attempt: &PracticeAttempt) -> Result<()> {
        self.conn.execute(
            "INSERT INTO practice_attempts (date, word, language, engine, score, previous_score, attempted_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                attempt.date,
                attempt.word,
                attempt.scoring.language.id(),
                attempt.scoring.engine(),
                attempt.score,
                attempt.previous_score,
                attempt.attempted_at
            ],
        )?;
        Ok(())
    }

    /// The newest attempt at a word, if it was practised.
    pub fn last_practice_attempt(&self, word: &str, by: Scoring) -> Result<Option<PracticeAttempt>> {
        Ok(self
            .conn
            .query_row(
                "SELECT date, word, score, previous_score, attempted_at FROM practice_attempts
                 WHERE word = ?1 AND language = ?2 AND engine = ?3 ORDER BY attempted_at DESC, id DESC LIMIT 1",
                params![word, by.language.id(), by.engine()],
                |row| {
                    Ok(PracticeAttempt {
                        date: row.get(0)?,
                        word: row.get(1)?,
                        scoring: by,
                        score: row.get(2)?,
                        previous_score: row.get(3)?,
                        attempted_at: row.get(4)?,
                    })
                },
            )
            .optional()?)
    }

    /// Where the scored speech of the days `from..=to` in a language came from: each app
    /// with its clips and how long they are together, the longest first. An app is its
    /// bundle ID, or none where the capture could name none. It is read from the clips, so
    /// it reaches back only as far as they are kept ([`Db::sources_from`]): which app a
    /// person spoke in is never kept longer.
    pub fn sources(&self, language: Language, from: &str, to: &str) -> Result<Vec<(Option<String>, u32, i64)>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT c.bundle_id, COUNT(*), SUM(c.duration_ms) FROM clips c
              WHERE c.local_date BETWEEN ?1 AND ?2 AND c.language = ?3 AND c.status = 'scored' AND {SPEECH}
              GROUP BY c.bundle_id ORDER BY SUM(c.duration_ms) DESC, c.bundle_id",
        ))?;
        let rows = stmt.query_map([from, to, language.id()], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The first of the days `from..=to` that [`Db::sources`] has a clip of, if any.
    pub fn sources_from(&self, language: Language, from: &str, to: &str) -> Result<Option<String>> {
        Ok(self.conn.query_row(
            &format!(
                "SELECT MIN(c.local_date) FROM clips c
                  WHERE c.local_date BETWEEN ?1 AND ?2 AND c.language = ?3 AND c.status = 'scored' AND {SPEECH}"
            ),
            [from, to, language.id()],
            |row| row.get(0),
        )?)
    }

    /// Notes that the app `bundle_id` had the microphone on `date` and nothing was recorded.
    pub fn note_unrecorded(&self, date: &str, bundle_id: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO unrecorded_apps (date, bundle_id, times) VALUES (?1, ?2, 1)
             ON CONFLICT (date, bundle_id) DO UPDATE SET times = times + 1",
            params![date, bundle_id],
        )?;
        Ok(())
    }

    /// The apps that had the microphone and were not recorded on the days `from..=to`, each
    /// with how many times, the most often first.
    pub fn unrecorded(&self, from: &str, to: &str) -> Result<Vec<(String, u32)>> {
        let mut stmt = self.conn.prepare(
            "SELECT bundle_id, SUM(times) FROM unrecorded_apps WHERE date BETWEEN ?1 AND ?2
              GROUP BY bundle_id ORDER BY SUM(times) DESC, bundle_id",
        )?;
        let rows = stmt.query_map([from, to], |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The stored settings, or the defaults when none were saved yet. Fields a newer or
    /// older build does not know fall back to their defaults.
    pub fn load_settings(&self) -> Result<Settings> {
        let json: Option<String> = self
            .conn
            .query_row("SELECT value FROM settings WHERE key = 'settings'", [], |row| row.get(0))
            .optional()?;
        match json {
            Some(json) => Ok(serde_json::from_str::<Settings>(&json)?.sanitized()),
            None => Ok(Settings::default()),
        }
    }

    pub fn save_settings(&self, settings: &Settings) -> Result<()> {
        let json = serde_json::to_string(&settings.clone().sanitized())?;
        self.conn.execute(
            "INSERT INTO settings (key, value) VALUES ('settings', ?1)
             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            [json],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::ScorerKind;

    const FIRST: Scoring = Scoring::new(Language::English, ScorerKind::Pronunciada);
    const SECOND: Scoring = Scoring::new(Language::English, ScorerKind::OpenPronounce);
    const GERMAN: Scoring = Scoring::new(Language::German, ScorerKind::Pronunciada);

    #[test]
    fn a_new_database_has_every_table_of_the_schema() {
        let db = Db::open_in_memory().unwrap();
        let mut stmt = db
            .conn()
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")
            .unwrap();
        let tables: Vec<String> = stmt
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(
            tables,
            [
                "best_tries",
                "bookmarks",
                "clip_ratings",
                "clip_skips",
                "clips",
                "day_totals",
                "hour_totals",
                "macs",
                "other_day_totals",
                "other_hour_totals",
                "other_word_days",
                "practice_attempts",
                "progress_stats",
                "settings",
                "transcripts",
                "unrecorded_apps",
                "word_days",
                "word_scores",
                "word_sounds"
            ]
        );
        let version: i64 = db.conn().pragma_query_value(None, "user_version", |r| r.get(0)).unwrap();
        assert_eq!(version, MIGRATIONS.len() as i64);
    }

    #[test]
    fn opening_twice_migrates_once() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("coach.db");
        Db::open(&path).unwrap();
        let db = Db::open(&path).unwrap();
        assert_eq!(db.clip_totals().unwrap(), ClipTotals::default());
    }

    #[test]
    fn a_clip_rated_before_it_was_asked_how_native_it_sounded_is_scored_once_more() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("coach.db");
        {
            let conn = rusqlite::Connection::open(&path).unwrap();
            for step in &MIGRATIONS[..11] {
                conn.execute_batch(step).unwrap();
            }
            conn.pragma_update(None, "user_version", 11).unwrap();
            conn.execute_batch(
                "INSERT INTO clips (id, path, started_at, local_date, duration_ms, status, language) VALUES
                     (1, 'a.opus', 1000, '2026-12-19', 3000, 'scored', 'en'), (2, 'b.opus', 2000, '2026-12-19', 3000, 'scored', 'en');
                 INSERT INTO clip_ratings (clip_id, engine, rating_sum, words, native_sum, native_words) VALUES
                     (1, 'pronunciada', 0.8, 1, 0, 0), (1, 'openpronounce', 0.6, 1, 0, 0), (2, 'pronunciada', 0.8, 1, -1.5, 1);
                 INSERT INTO day_totals (date, language, engine, words, accepted, rating_sum, rated) VALUES ('2026-12-19', 'en', 'pronunciada', 2, 2, 1.6, 2);",
            )
            .unwrap();
        }
        let db = Db::open(&path).unwrap();
        let waits = |by| db.clips_to_score(by).unwrap().iter().map(|clip| clip.id).collect::<Vec<_>>();
        assert_eq!((waits(FIRST), waits(SECOND)), (vec![1], vec![2]), "the second engine has no such number to be asked for");
        // Until then it is what it was: the hours of its day are there to be seen.
        assert_eq!(db.clip_rating(1, FIRST).unwrap().map(|rating| (rating.rating_sum, rating.rated)), Some((0.8, 1)));
        crate::history::keep_hours(&db, crate::UnixMillis::MAX).unwrap();
        assert_eq!(crate::history::hours(&db, FIRST, "2026-12-19").unwrap().iter().map(|hour| hour.score_words).sum::<u32>(), 2);
        crate::history::record_rating(&db, "2026-12-19", FIRST).unwrap();
        let day = &crate::history::day_totals(&db, FIRST).unwrap()[0];
        assert_eq!((day.rated, day.native_words, day.native_sum), (2, 1, -1.5), "what was not asked counts for nothing");

        let asked = ClipRating { rating_sum: 0.7, rated: 1, native_sum: 0.0, native_words: 0 };
        let mut db = db;
        db.save_word_scores(1, FIRST, &[word(0, "think", 0.8)], asked).unwrap();
        assert!(db.clips_to_score(FIRST).unwrap().is_empty(), "asked once, whatever came of it");
    }

    #[test]
    fn an_accent_is_told_from_six_words_and_not_from_fewer() {
        let scored = |rating, nativeness| crate::engine::Scored { engine: "test".into(), rating, nativeness, words: vec![], warnings: vec![], audio: None };
        let mut clip = ClipRating::default();
        clip.add(&scored(Some(0.9), Some(0.99)), 5);
        assert_eq!((clip.rated, clip.native()), (5, None));
        clip.add(&scored(Some(0.7), Some(0.2)), 15);
        assert_eq!((clip.rated, clip.native_words), (20, 15));
        assert!((clip.rating_sum - 15.0).abs() < 1e-9 && (clip.native().unwrap() - 0.25f64.ln()).abs() < 1e-9);
        clip.add(&scored(None, None), 10);
        assert_eq!((clip.rated, clip.native_words), (20, 15), "what the engine did not say is not counted");
        assert_eq!(ClipRating::default().score(FIRST, Some(-1.0), Manner::Talking), None);
    }

    #[test]
    fn the_days_from_before_an_accent_was_listened_for_get_the_usual_one() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("coach.db");
        {
            let conn = rusqlite::Connection::open(&path).unwrap();
            for step in &MIGRATIONS[..12] {
                conn.execute_batch(step).unwrap();
            }
            conn.pragma_update(None, "user_version", 12).unwrap();
            conn.execute_batch(
                "INSERT INTO day_totals (date, language, engine, words, accepted, rating_sum, rated, native_sum, native_words) VALUES
                     ('2026-12-07', 'en', 'pronunciada', 40, 30, 70, 100, 0, 0),
                     ('2026-12-08', 'en', 'openpronounce', 40, 30, 70, 100, 0, 0),
                     ('2026-12-08', 'de', 'pronunciada', 40, 30, 70, 100, 0, 0),
                     ('2026-12-20', 'en', 'pronunciada', 40, 30, 75, 100, -100, 100),
                     ('2026-12-21', 'en', 'pronunciada', 40, 30, 225, 300, -600, 300);",
            )
            .unwrap();
        }
        let db = Db::open(&path).unwrap();
        let score = |by: Scoring| -> Vec<f64> {
            let settings = Settings { language: by.language, scorer: by.scorer, ..Settings::default() };
            let standing = crate::history::load_by(&db, &settings, "2026-12-21", by).unwrap();
            standing.days.iter().filter_map(|day| day.score()).collect()
        };
        let told = |by: Scoring, rating, native| by.score(rating, native, Manner::Talking);
        let close = |a: Vec<f64>, b: Vec<f64>| assert!(a.len() == b.len() && a.iter().zip(&b).all(|(a, b)| (a - b).abs() < 1e-9), "{a:?} {b:?}");
        // The usual one, weighed by the words, and the others as they are.
        close(score(FIRST), vec![told(FIRST, 0.7, Some(-1.75)), told(FIRST, 0.75, Some(-1.0)), told(FIRST, 0.75, Some(-2.0))]);
        close(score(GERMAN), vec![told(GERMAN, 0.7, None)]);
        // It is written into no day: one that is measured later has its own.
        let kept: i64 = db.conn().query_row("SELECT native_words FROM day_totals WHERE date = '2026-12-07'", [], |row| row.get(0)).unwrap();
        assert_eq!(kept, 0);
    }

    #[test]
    fn a_clip_that_ends_while_a_run_writes_waits_for_it_and_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("coach.db");
        let (db, mut run) = (Db::open(&path).unwrap(), Db::open(&path).unwrap());
        let clip = |db: &Db, path: &str| db.insert_clip(&NewClip { path, started_at: 1, duration_ms: 1, bundle_id: None, frontmost_bundle_id: None, trigger: None });
        clip(&db, "a").unwrap();
        std::thread::scope(|scope| {
            let writing = run.conn_mut().transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).unwrap();
            writing.execute("INSERT INTO settings (key, value) VALUES ('x', '1')", []).unwrap();
            let path = &path;
            let kept = scope.spawn(move || clip(&Db::open(path).unwrap(), "b"));
            std::thread::sleep(std::time::Duration::from_millis(150));
            writing.commit().unwrap();
            assert!(kept.join().unwrap().is_ok());
        });
        assert_eq!(db.count_clips_with_status("captured").unwrap(), 2);
    }

    #[test]
    fn a_clip_never_has_the_number_of_one_that_is_gone() {
        let mut db = Db::open_in_memory().unwrap();
        let clip = |db: &Db, path: &str| db.insert_clip(&NewClip { path, started_at: 1, duration_ms: 1, bundle_id: None, frontmost_bundle_id: None, trigger: None }).unwrap();
        let first = clip(&db, "a");
        db.conn().execute("DELETE FROM clips", []).unwrap();
        let second = clip(&db, "b");
        assert!(second > first);
        // What a run still had to say of the first is said of nothing.
        let late = StoredTranscript { clip_id: first, language: Language::English, text: "late".into(), segments: vec![], confidence: 1.0, model: "small".into() };
        assert!(db.save_transcript(&late, 2).is_err());
        assert!(db.transcript(second).unwrap().is_none());
    }

    #[test]
    fn a_days_averages_and_practice_are_kept() {
        let mut db = Db::open_in_memory().unwrap();
        db.save_sound_progress("2026-12-07", FIRST, &[("θ".into(), 0.4, 12)]).unwrap();
        db.save_sound_progress("2026-12-07", FIRST, &[("θ".into(), 0.5, 14)]).unwrap();
        let (average, count): (f64, i64) = db
            .conn()
            .query_row("SELECT avg_score, count FROM progress_stats WHERE key = 'θ'", [], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap();
        assert_eq!((average, count), (0.5, 14));

        let attempt = PracticeAttempt {
            date: "2026-12-08".into(),
            word: "think".into(),
            scoring: FIRST,
            score: 0.7,
            previous_score: Some(0.2),
            attempted_at: 9,
        };
        assert_eq!(db.last_practice_attempt("think", FIRST).unwrap(), None);
        db.insert_practice_attempt(&attempt).unwrap();
        assert_eq!(db.last_practice_attempt("think", FIRST).unwrap(), Some(attempt));
    }

    #[test]
    fn what_was_said_freely_in_practice_is_scored_once_more_as_speech() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("coach.db");
        {
            let conn = rusqlite::Connection::open(&path).unwrap();
            for step in &MIGRATIONS[..13] {
                conn.execute_batch(step).unwrap();
            }
            conn.pragma_update(None, "user_version", 13).unwrap();
            for (id, app, model) in [(1, "dev.eugene.schoolofvoice", "small"), (2, "dev.eugene.schoolofvoice", "read"), (3, "com.apple.Notes", "small")] {
                conn.execute(
                    "INSERT INTO clips (id, path, started_at, local_date, duration_ms, status, language, bundle_id) VALUES (?1, ?1, ?1, '2026-12-19', 3000, 'scored', 'en', ?2)",
                    params![id, app],
                )
                .unwrap();
                conn.execute("INSERT INTO transcripts (clip_id, text, segments, confidence, model, created_at) VALUES (?1, 'hello', '[]', 1.0, ?2, 1)", params![id, model]).unwrap();
                conn.execute("INSERT INTO clip_ratings (clip_id, engine, rating_sum, words, native_sum, native_words) VALUES (?1, 'pronunciada', 8, 10, -10, 10)", [id]).unwrap();
            }
        }
        let db = Db::open(&path).unwrap();
        assert_eq!(db.clips_to_score(FIRST).unwrap().iter().map(|clip| clip.id).collect::<Vec<_>>(), [1]);
        assert_eq!(db.clip_rating(1, FIRST).unwrap().unwrap().rated, 10, "and its rating stands until then");
    }

    #[test]
    fn a_clip_row_keeps_its_path_start_duration_and_app() {
        let db = Db::open_in_memory().unwrap();
        let id = db
            .insert_clip(&NewClip {
                path: "clips/2026-12-07/183455-217.opus",
                started_at: 1_796_666_095_217,
                duration_ms: 4_200,
                bundle_id: Some("com.microsoft.VSCode"),
                frontmost_bundle_id: Some("com.microsoft.VSCode"),
                trigger: Some("com.microsoft.VSCode.helper"),
            })
            .unwrap();
        let clip = db.clip(id).unwrap().unwrap();
        assert_eq!(clip.path, "clips/2026-12-07/183455-217.opus");
        assert_eq!(clip.started_at, 1_796_666_095_217);
        assert_eq!(clip.duration_ms, 4_200);
        assert_eq!(clip.bundle_id.as_deref(), Some("com.microsoft.VSCode"));
        assert_eq!(clip.status, "captured");
        assert_eq!(db.recent_clips(10).unwrap(), vec![clip]);
    }

    fn clip(db: &Db, at: UnixMillis) -> i64 {
        db.insert_clip(&NewClip {
            path: &format!("clips/2026-12-07/{at}.opus"),
            started_at: at,
            duration_ms: 3_000,
            bundle_id: Some("com.microsoft.VSCode"),
            frontmost_bundle_id: None,
            trigger: None,
        })
        .unwrap()
    }

    fn transcript(clip_id: i64) -> StoredTranscript {
        StoredTranscript {
            clip_id,
            language: Language::English,
            text: "I think so".into(),
            segments: vec![StoredSegment {
                start_ms: 200,
                end_ms: 1_400,
                text: "I think so".into(),
                confidence: 0.9,
                words: vec![StoredWord { word: "think".into(), start_ms: 420, end_ms: 800, confidence: 0.97 }],
            }],
            confidence: 0.9,
            model: "small".into(),
        }
    }

    fn word(position: i64, word: &str, score: f64) -> NewWordScore {
        NewWordScore {
            word: word.into(),
            position,
            segment: 0,
            score,
            strict: None,
            start_ms: 420,
            end_ms: 800,
            omitted: false,
            heard: Some(0.97),
            in_dictionary: true,
            stress: None,
            phones: vec![StoredPhone { ipa: "θ".into(), prob: 0.2, start_ms: 420, end_ms: 480, distinct: Some(0.1), heard: None }],
        }
    }

    #[test]
    fn a_database_of_the_first_schema_is_brought_up_to_date_with_its_rows() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("coach.db");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(MIGRATIONS[0]).unwrap();
            conn.pragma_update(None, "user_version", 1).unwrap();
            conn.execute(
                "INSERT INTO clips (path, started_at, local_date, duration_ms) VALUES ('clips/a.opus', 1, '2026-12-07', 5)",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO practice_attempts (date, word, engine, score, attempted_at)
                 VALUES ('2026-12-07', 'never', 'pronunciada', 0.99, 1)",
                [],
            )
            .unwrap();
        }
        let mut db = Db::open(&path).unwrap();
        let clips = db.recent_clips(10).unwrap();
        assert_eq!(clips.len(), 1);
        db.save_transcript(&transcript(clips[0].id), 10).unwrap();
        db.save_word_scores(clips[0].id, FIRST, &[word(0, "think", 0.2)], ClipRating::default()).unwrap();
        assert_eq!(db.scored_words(FIRST, "2026-12-07", "2026-12-07").unwrap().len(), 1);
        // A try kept as a probability is not put next to one kept as a rating.
        assert_eq!(db.last_practice_attempt("never", FIRST).unwrap(), None);
    }

    #[test]
    fn the_tries_kept_become_the_first_days_of_the_history() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("coach.db");
        {
            let conn = Connection::open(&path).unwrap();
            for sql in &MIGRATIONS[..3] {
                conn.execute_batch(sql).unwrap();
            }
            conn.pragma_update(None, "user_version", 3).unwrap();
            for (date, word, engine, score, at) in [
                ("2026-12-08", "never", "pronunciada", 0.74, 1),
                ("2026-12-09", "never", "pronunciada", 0.80, 3),
                ("2026-12-09", "never", "pronunciada", 0.77, 4),
                ("2026-12-09", "never", "openpronounce", 0.60, 5),
            ] {
                conn.execute(
                    "INSERT INTO practice_attempts (date, word, engine, score, attempted_at) VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![date, word, engine, score, at],
                )
                .unwrap();
            }
        }
        let db = Db::open(&path).unwrap();
        let days = crate::history::word_days(&db, FIRST).unwrap();
        assert_eq!(days.len(), 2);
        assert_eq!((days[1].tries, days[1].best, days[1].last), (2, Some(0.80), Some(0.77)));
        assert!((days[1].rating_sum - 1.57).abs() < 1e-9);
        assert_eq!(crate::history::word_days(&db, SECOND).unwrap().len(), 1);
    }

    #[test]
    fn everything_kept_before_languages_is_english() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("coach.db");
        {
            let conn = Connection::open(&path).unwrap();
            for sql in &MIGRATIONS[..6] {
                conn.execute_batch(sql).unwrap();
            }
            conn.pragma_update(None, "user_version", 6).unwrap();
            conn.execute_batch(
                "INSERT INTO clips (id, path, started_at, local_date, duration_ms, status) VALUES
                     (1, 'clips/a.opus', 1, '2026-12-07', 5, 'scored'), (2, 'clips/b.opus', 2, '2026-12-07', 5, 'captured');
                 INSERT INTO transcripts (clip_id, text, segments, confidence, model, created_at) VALUES (1, 'I think so', '[]', 0.9, 'small', 3);
                 INSERT INTO word_scores (clip_id, engine, word, position, score) VALUES (1, 'pronunciada', 'think', 0, 0.2);
                 INSERT INTO clip_ratings (clip_id, engine, rating_sum, words) VALUES (1, 'pronunciada', 0.8, 1);
                 INSERT INTO word_days (date, engine, word, said, weak, tries, rating_sum, best, last)
                     VALUES ('2026-12-07', 'pronunciada', 'think', 3, 2, 1, 0.7, 0.7, 0.7);
                 INSERT INTO day_totals (date, engine, words, accepted, rating_sum, rated) VALUES ('2026-12-07', 'pronunciada', 40, 30, 32.0, 40);
                 INSERT INTO progress_stats (date, kind, key, engine, avg_score, count) VALUES ('2026-12-07', 'sound', 'θ', 'pronunciada', 0.4, 12);
                 INSERT INTO bookmarks (word, marked, changed_at) VALUES ('think', 1, 5);
                 INSERT INTO best_tries (word, engine, rating, path, made_at) VALUES ('think', 'pronunciada', 0.7, 'tries/pronunciada/think.opus', 6);
                 INSERT INTO practice_attempts (date, word, engine, score, attempted_at) VALUES ('2026-12-07', 'think', 'pronunciada', 0.7, 6);
                 INSERT INTO daily_reports (date, engine, overall_score, top_words, problem_sounds, clip_count, created_at)
                     VALUES ('2026-12-07', 'pronunciada', 0.75, '[]', '[]', 1, 7);",
            )
            .unwrap();
        }
        let db = Db::open(&path).unwrap();
        assert_eq!(db.clip(1).unwrap().unwrap().language, Some(Language::English));
        assert_eq!(db.clip(2).unwrap().unwrap().language, None, "not heard yet: no language yet");
        assert_eq!(db.transcript(1).unwrap().unwrap().language, Language::English);
        assert_eq!(db.scored_words(FIRST, "2026-12-07", "2026-12-07").unwrap().len(), 1);
        assert_eq!(db.count_clips_to_score(SECOND).unwrap(), 1, "it waits for the other engine as it did");

        let day = &crate::history::word_days(&db, FIRST).unwrap()[0];
        assert_eq!((day.word.as_str(), day.said, day.weak, day.tries, day.best), ("think", 3, 2, 1, Some(0.7)));
        let total = &crate::history::day_totals(&db, FIRST).unwrap()[0];
        assert_eq!((total.words, total.accepted, total.rated), (40, 30, 40));
        assert_eq!(crate::history::bookmarks(&db, Language::English).unwrap(), ["think"]);
        assert_eq!(crate::history::export(&db, 1).unwrap().languages["en"].sounds.len(), 1);
        assert_eq!(db.last_practice_attempt("think", FIRST).unwrap().unwrap().score, 0.7);
        let best: (String, String) =
            db.conn().query_row("SELECT language, path FROM best_tries WHERE word = 'think'", [], |row| Ok((row.get(0)?, row.get(1)?))).unwrap();
        assert_eq!(best, ("en".to_owned(), "tries/pronunciada/think.opus".to_owned()), "the recording stays where it is");
        assert!(crate::history::word_days(&db, GERMAN).unwrap().is_empty());
    }

    #[test]
    fn a_clip_waits_for_each_engine_that_has_not_scored_it() {
        let mut db = Db::open_in_memory().unwrap();
        let id = clip(&db, 1);
        assert_eq!(db.count_clips_to_score(FIRST).unwrap(), 0, "not before it has a transcript");
        // It waits from its first moment, and is its own day's.
        let day: String = db.conn().query_row("SELECT local_date FROM clips WHERE id = ?1", [id], |row| row.get(0)).unwrap();
        assert_eq!(db.count_clips_waiting_from_other_days(FIRST, &day).unwrap(), 0);
        assert_eq!(db.count_clips_waiting_from_other_days(FIRST, "2026-12-10").unwrap(), 1);
        db.save_transcript(&transcript(id), 10).unwrap();
        assert_eq!(db.count_clips_to_score(FIRST).unwrap(), 1);
        assert_eq!(db.count_clips_waiting_from_other_days(FIRST, "2026-12-10").unwrap(), 1);
        assert_eq!(db.count_clips_to_score(SECOND).unwrap(), 1);

        db.save_word_scores(id, FIRST, &[word(0, "think", 0.2)], ClipRating::default()).unwrap();
        assert_eq!(db.count_clips_to_score(FIRST).unwrap(), 0);
        assert_eq!(db.count_clips_waiting_from_other_days(FIRST, "2026-12-10").unwrap(), 0);
        assert_eq!(db.count_clips_waiting_from_other_days(SECOND, "2026-12-10").unwrap(), 1);
        assert_eq!(db.clips_to_score(SECOND).unwrap().iter().map(|clip| clip.id).collect::<Vec<_>>(), [id]);

        db.save_word_scores(id, SECOND, &[word(0, "think", 0.7)], ClipRating::default()).unwrap();
        assert_eq!(db.count_clips_to_score(SECOND).unwrap(), 0);

        // A clip an engine would not judge waits for it no longer, and still waits for another.
        db.conn().execute("DELETE FROM word_scores WHERE engine = 'openpronounce'", []).unwrap();
        db.skip_clip(id, SECOND, "the recording does not match the sentence").unwrap();
        assert_eq!(db.count_clips_to_score(SECOND).unwrap(), 0);
        assert_eq!(db.count_clips_to_score(GERMAN).unwrap(), 0, "and it never waited for another language's");
        assert_eq!(db.forget_processing().unwrap(), 1);
        let skips: i64 = db.conn().query_row("SELECT COUNT(*) FROM clip_skips", [], |row| row.get(0)).unwrap();
        assert_eq!(skips, 0, "doing every clip again forgets who would not judge it");
        db.save_transcript(&transcript(id), 10).unwrap();
        db.save_word_scores(id, FIRST, &[word(0, "think", 0.2)], ClipRating::default()).unwrap();

        // A clip that was dropped is nobody's to score.
        assert_eq!(db.count_clips_to_score(SECOND).unwrap(), 1);
        db.set_clip_status(id, "dropped", Some("poor recording")).unwrap();
        assert_eq!(db.count_clips_to_score(SECOND).unwrap(), 0);
    }

    #[test]
    fn a_transcript_and_its_scores_move_the_clip_through_the_nightly_states() {
        let mut db = Db::open_in_memory().unwrap();
        let id = clip(&db, 1_796_666_095_217);
        assert_eq!(db.clips_with_status("captured").unwrap().len(), 1);

        db.save_transcript(&transcript(id), 10).unwrap();
        assert_eq!(db.clip(id).unwrap().unwrap().status, "transcribed");
        assert_eq!(db.transcript(id).unwrap().unwrap(), transcript(id));

        db.save_word_scores(id, FIRST, &[word(0, "i", 0.9), word(1, "think", 0.2)], ClipRating::default()).unwrap();
        assert_eq!(db.clip(id).unwrap().unwrap().status, "scored");
        let date = crate::paths::local_date(1_796_666_095_217);
        let words = db.scored_words(FIRST, &date, &date).unwrap();
        assert_eq!(words.iter().map(|w| w.word.as_str()).collect::<Vec<_>>(), ["i", "think"]);
        assert_eq!(words[1].phones, word(1, "think", 0.2).phones);
        assert_eq!(words[1].bundle_id.as_deref(), Some("com.microsoft.VSCode"));
        assert_eq!(db.scored_dates(FIRST).unwrap(), std::slice::from_ref(&date));
        assert!(db.has_scores(FIRST, &date).unwrap() && !db.has_scores(FIRST, "2001-01-01").unwrap());
        for other in [SECOND, GERMAN] {
            assert!(db.scored_words(other, &date, &date).unwrap().is_empty());
            assert!(db.scored_dates(other).unwrap().is_empty() && !db.has_scores(other, &date).unwrap());
        }

        // Scoring again replaces, it does not add.
        db.save_word_scores(id, FIRST, &[word(0, "think", 0.8)], ClipRating::default()).unwrap();
        assert_eq!(db.scored_words(FIRST, &date, &date).unwrap().len(), 1);

        // The day's speech is said to have come from the clip's app.
        assert_eq!(db.sources(Language::English, &date, &date).unwrap(), [(Some("com.microsoft.VSCode".to_owned()), 1, 3_000)]);
        assert!(db.sources(Language::German, &date, &date).unwrap().is_empty());
        // A stretch of days: what is kept of it, and from which day.
        assert_eq!(db.sources(Language::English, "2000-01-01", "2999-12-31").unwrap().len(), 1);
        assert_eq!(db.sources_from(Language::English, "2000-01-01", "2999-12-31").unwrap(), Some(date.clone()));
        assert_eq!(db.sources_from(Language::German, "2000-01-01", "2999-12-31").unwrap(), None, "another language's clips stay out");
        assert_eq!(db.sources_from(Language::English, "2000-01-01", "2000-01-31").unwrap(), None);
        assert!(db.sources(Language::English, "2000-01-01", "2000-01-31").unwrap().is_empty());

        // A clip that went meanwhile is said to be gone, and nothing of it is kept.
        db.conn().execute("DELETE FROM clips WHERE id = ?1", [id]).unwrap();
        assert!(matches!(db.save_transcript(&transcript(id), 10), Err(crate::Error::Invalid(_))));
        let scored = db.save_word_scores(id, FIRST, &[word(0, "think", 0.8)], ClipRating { rating_sum: 0.4, rated: 1, ..ClipRating::default() });
        assert!(matches!(scored, Err(crate::Error::Invalid(_))));
        let left: i64 = db
            .conn()
            .query_row(
                "SELECT (SELECT COUNT(*) FROM transcripts) + (SELECT COUNT(*) FROM word_scores)
                      + (SELECT COUNT(*) FROM clip_ratings)",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(left, 0);
    }

    #[test]
    fn forgetting_the_processing_leaves_every_clip_to_be_done_again() {
        let mut db = Db::open_in_memory().unwrap();
        let scored = clip(&db, 1);
        let dropped = clip(&db, 2);
        db.save_transcript(&transcript(scored), 10).unwrap();
        db.save_word_scores(scored, FIRST, &[word(0, "think", 0.2)], crate::db::ClipRating { rating_sum: 0.4, rated: 1, ..Default::default() }).unwrap();
        db.set_clip_status(dropped, "dropped", Some("another language (uk)")).unwrap();
        assert_eq!(db.clip(dropped).unwrap().unwrap().status, "dropped");
        assert_eq!(db.drop_reason(dropped).unwrap().as_deref(), Some("another language (uk)"));
        assert_eq!(db.count_clips_with_status("captured").unwrap(), 0);

        assert_eq!(db.forget_processing().unwrap(), 2);

        assert_eq!(db.clips_with_status("captured").unwrap().len(), 2);
        assert_eq!(db.transcript(scored).unwrap(), None);
        assert_eq!(db.drop_reason(dropped).unwrap(), None);
        assert!(db.scored_dates(FIRST).unwrap().is_empty());
        // A clip that is dropped the second time must not go on counting in its day's hours.
        let ratings: i64 = db.conn().query_row("SELECT COUNT(*) FROM clip_ratings", [], |row| row.get(0)).unwrap();
        assert_eq!(ratings, 0);
    }

    #[test]
    fn settings_round_trip_default_when_absent_and_are_read_within_their_ranges() {
        let db = Db::open_in_memory().unwrap();
        assert_eq!(db.load_settings().unwrap(), Settings::default());
        let mut settings = Settings { retention_days: 3, ..Settings::default() };
        settings.rules.choose("com.example.Editor", crate::policy::Role::Dictation);
        db.save_settings(&settings).unwrap();
        assert_eq!(db.load_settings().unwrap(), settings);

        // Written by hand, or by a build with fewer fields.
        db.conn().execute("UPDATE settings SET value = '{\"retention_days\": 99}' WHERE key = 'settings'", []).unwrap();
        let settings = db.load_settings().unwrap();
        assert_eq!(settings.retention_days, crate::MAX_RETENTION_DAYS, "no longer than the longest");
        assert_eq!(settings.rules, Settings::default().rules);
    }
}
