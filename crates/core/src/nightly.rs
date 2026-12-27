//! The nightly run: the day's clips become transcripts, and the transcripts become scores.
//!
//! Each clip goes `captured` → `transcribed` → `scored`, or to `dropped` with the reason
//! (a language the person does not practise, a transcript the transcriber was unsure of, a recording too poor to
//! judge), or to `failed`, to be tried again the next night. A run that is stopped halfway
//! loses nothing: the next one picks every clip up in the state it was left in.
//!
//! The scorer needs the text that was said, and the only text there is comes from the
//! transcriber. So everything the transcriber was unsure of is left out before scoring, and
//! each word keeps the transcriber's confidence in it, for the report to weigh.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::audio::{self, CLIP_RATE};
use crate::db::{Clip, ClipRating, NewWordScore, StoredPhone, StoredSegment, StoredTranscript, StoredWord};
use crate::engine::{Scored, Scorer, Segment, Transcriber};
use crate::{DataPaths, Db, Error, IoContext, Language, Result, Scoring, Settings, UnixMillis, report};

/// A segment the transcriber gave a mean token probability below e^-0.8 (0.45) is a guess.
const MIN_AVG_LOGPROB: f64 = -0.8;
/// The transcriber's own mark of silence it wrote words over.
const MAX_NO_SPEECH: f64 = 0.6;
/// Above this the text repeats itself: the transcriber's own mark of having lost the thread.
const MAX_COMPRESSION: f64 = 2.4;
const MIN_LANGUAGE_PROBABILITY: f64 = 0.5;
/// The scorer is given this much speech at a time. Its memory grows with the length, and
/// its authors advise a sentence at a time.
const MAX_CHUNK_MS: i64 = 15_000;
/// Kept around a chunk, so that its first and last sounds are whole.
const CHUNK_PAD_MS: i64 = 250;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Transcribing,
    Scoring,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub stage: Stage,
    /// Clips of this stage finished, and how many it has.
    pub done: u32,
    pub of: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Summary {
    pub transcribed: u32,
    pub scored: u32,
    pub dropped: u32,
    pub failed: u32,
    /// Words scored.
    pub words: u32,
    /// The days that got new scores, and so a new report, each with whose scores they were.
    pub dates: Vec<(Scoring, String)>,
    /// The run was asked to stop before it was through.
    pub stopped: bool,
}

/// What a run works with.
pub struct Night<'a> {
    pub db: &'a mut Db,
    pub paths: &'a DataPaths,
    pub transcriber: &'a mut dyn Transcriber,
    pub scorer: &'a mut dyn Scorer,
    pub settings: &'a Settings,
    pub now: UnixMillis,
}

/// Runs both stages over every clip that is waiting, then renews the report of each day
/// that got new scores. `stop` is asked between clips.
pub fn run(mut night: Night<'_>, stop: &dyn Fn() -> bool, progress: &mut dyn FnMut(Progress)) -> Result<Summary> {
    let mut summary = Summary::default();
    let ended = stages(&mut night, stop, progress, &mut summary);
    // However the run ended, the days it scored are renewed: the clips left over may all be
    // of other days, and then no later run would come back to these.
    let renewed = summary
        .dates
        .iter()
        .try_for_each(|(by, date)| report::save_day(night.db, date, *by, night.settings));
    ended.and(renewed).map(|()| summary)
}

/// Transcribes, then scores, and notes in `summary` what came of each clip. An error is
/// what ended the run early ([`fail`]).
fn stages(
    night: &mut Night<'_>,
    stop: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(Progress),
    summary: &mut Summary,
) -> Result<()> {
    let Night { db, paths, transcriber, scorer, settings, now } = night;
    let work = Work::new(paths)?;
    // What failed last night may have failed for a reason that is gone.
    db.retry_failed()?;

    // A clip an engine ended on before has its turn last: by then the engine has answered for
    // others, and that it ends again is the clip's doing.
    let last = db.clips_an_engine_ended_on()?;
    let mut waiting = db.clips_with_status("captured")?;
    waiting.sort_by_key(|clip| last.contains(&clip.id));
    let mut ended = Ended::new(&last);
    for (index, clip) in waiting.iter().enumerate() {
        if stop() {
            summary.stopped = true;
            return Ok(());
        }
        progress(Progress { stage: Stage::Transcribing, done: index as u32, of: waiting.len() as u32 });
        match transcribe(db, paths, &work, *transcriber, clip, &settings.languages(), *now) {
            Ok(None) => {
                ended.answered(db, summary)?;
                summary.transcribed += 1;
            }
            Ok(Some(reason)) => {
                ended.answered(db, summary)?;
                db.set_clip_status(clip.id, "dropped", Some(&reason))?;
                summary.dropped += 1;
            }
            Err(err) => ended.or_failed(db, clip, err, summary)?,
        }
    }
    // The scorer is another process: what was written down is scored, however this ended.
    let transcriber = ended.err;
    let mut ended = Ended::new(&last);

    // Each language practised is scored by the engine chosen, where it scores the language.
    let scorings: Vec<Scoring> =
        settings.languages().into_iter().map(|language| Scoring::new(language, settings.scorer)).filter(|by| by.scorer.scores(by.language)).collect();
    let mut waiting = Vec::new();
    for by in scorings {
        waiting.extend(db.clips_to_score(by)?.into_iter().map(|clip| (by, clip)));
    }
    waiting.sort_by_key(|(_, clip)| (last.contains(&clip.id), clip.started_at, clip.id));
    for (index, (by, clip)) in waiting.iter().enumerate() {
        if stop() {
            summary.stopped = true;
            break;
        }
        progress(Progress { stage: Stage::Scoring, done: index as u32, of: waiting.len() as u32 });
        match score(db, paths, &work, *scorer, clip, *by) {
            Ok(Ok(words)) => {
                ended.answered(db, summary)?;
                summary.scored += 1;
                summary.words += words;
                let day = (*by, clip.local_date.clone());
                // A day is renewed by its speech: what was said into the Practice page is
                // no part of a day's report.
                if !crate::session::is_of(clip) && !summary.dates.contains(&day) {
                    summary.dates.push(day);
                }
            }
            Ok(Err(reason)) => {
                ended.answered(db, summary)?;
                // What another engine made of the clip stays, with a note that this one
                // has looked.
                if clip.status == "scored" {
                    db.skip_clip(clip.id, *by, &reason)?;
                } else {
                    db.set_clip_status(clip.id, "dropped", Some(&reason))?;
                }
                summary.dropped += 1;
            }
            Err(err) => ended.or_failed(db, clip, err, summary)?,
        }
    }
    match transcriber.or(ended.err) {
        Some((_, err)) => Err(err),
        None => Ok(()),
    }
}

/// An engine that went down in a run, and the clip it was on.
///
/// One recording can take an engine down with it (a fault in a library, memory, no answer in
/// half an hour), and so can an engine that is not there to begin with. Which of the two it is shows
/// with the next clip: an engine started again that answers was not gone, and the clip is
/// set aside for the night. Were the run to end there, the same clip would be the first of the
/// next night, and the next, and nothing after it would be scored for as long as it is kept.
///
/// Two such recordings in a row do look like an engine that is gone, and end the run once. From
/// the next night on they are known, and each is set aside by itself.
struct Ended<'a> {
    err: Option<(i64, Error)>,
    /// The engine answered in this run.
    answers: bool,
    /// The clips it ended on in earlier runs.
    known: &'a HashSet<i64>,
}

impl<'a> Ended<'a> {
    fn new(known: &'a HashSet<i64>) -> Self {
        Self { err: None, answers: false, known }
    }

    fn set_aside(db: &Db, clip: i64, summary: &mut Summary) -> Result<()> {
        tracing::warn!(clip, "the engine ended on a clip, which is set aside for tonight");
        db.set_clip_status(clip, "failed", Some(crate::db::ENGINE_ENDED))?;
        summary.failed += 1;
        Ok(())
    }

    /// The engine answered: one that ended before is not gone, and the clip it ended on is
    /// what ended it.
    fn answered(&mut self, db: &Db, summary: &mut Summary) -> Result<()> {
        self.answers = true;
        match self.err.take() {
            Some((clip, _)) => Self::set_aside(db, clip, summary),
            None => Ok(()),
        }
    }

    /// What came of a clip that was not done. An error is what ends the run: the engine went
    /// down on two clips in a row, and both are left to be done.
    fn or_failed(&mut self, db: &Db, clip: &Clip, err: Error, summary: &mut Summary) -> Result<()> {
        match err {
            Error::EngineDown(_) if self.answers && self.known.contains(&clip.id) => Self::set_aside(db, clip.id, summary),
            err @ Error::EngineDown(_) => {
                db.note_engine_ended(clip.id)?;
                if self.err.is_some() {
                    return Err(err);
                }
                self.err = Some((clip.id, err));
                Ok(())
            }
            err @ Error::Db(_) => Err(err),
            err => {
                // Only what an engine said is an answer of the engine's.
                if matches!(err, Error::Engine(_)) {
                    self.answered(db, summary)?;
                }
                fail(db, clip, err, summary)
            }
        }
    }
}

/// What came of a clip that was transcribed and scored at once ([`clip_now`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Now {
    Scored,
    /// Left out, as a night would leave it out: the reason, which names nothing that was said.
    Dropped(String),
    /// Left for the night: the engine chosen does not score its language, or could not
    /// read it this once.
    Waiting,
}

/// Transcribes and scores one clip now, as a night would: for what a person says into the
/// Practice page ([`crate::session`]), which is read back to them while they speak. No
/// day's report is renewed by it.
pub fn clip_now<E: Transcriber + Scorer>(
    db: &mut Db,
    paths: &DataPaths,
    engine: &mut E,
    clip_id: i64,
    settings: &Settings,
    now: UnixMillis,
) -> Result<Now> {
    // A folder beside the night's own: a run may be going on in this very process.
    let work = Work::named(paths, &format!("{}-now", std::process::id()))?;
    let gone = || Error::Invalid(format!("clip {clip_id} is no longer kept"));
    let clip = db.clip(clip_id)?.ok_or_else(gone)?;
    match transcribe(db, paths, &work, engine, &clip, &settings.languages(), now) {
        Ok(None) => {}
        Ok(Some(reason)) => {
            db.set_clip_status(clip.id, "dropped", Some(&reason))?;
            return Ok(Now::Dropped(reason));
        }
        Err(err) => return fail(db, &clip, err, &mut Summary::default()).map(|()| Now::Waiting),
    }
    let clip = db.clip(clip_id)?.ok_or_else(gone)?;
    let by = clip.language.map(|language| Scoring::new(language, settings.scorer)).filter(|by| by.scorer.scores(by.language));
    let Some(by) = by else { return Ok(Now::Waiting) };
    match score(db, paths, &work, engine, &clip, by) {
        Ok(Ok(_)) => {
            crate::history::record_hours(db, &clip.local_date, by, crate::history::Recount::AsMany)?;
            Ok(Now::Scored)
        }
        Ok(Err(reason)) => {
            db.set_clip_status(clip.id, "dropped", Some(&reason))?;
            Ok(Now::Dropped(reason))
        }
        Err(err) => fail(db, &clip, err, &mut Summary::default()).map(|()| Now::Waiting),
    }
}

/// A clip that cannot be read or that the engine refused is marked and the run goes on. An
/// engine that is gone, or a database that cannot be written, ends the run: every clip
/// after this one would fail the same way, and they are better left for the next night.
fn fail(db: &Db, clip: &Clip, err: Error, summary: &mut Summary) -> Result<()> {
    match err {
        Error::EngineDown(_) | Error::Db(_) => Err(err),
        err => {
            // An engine that cannot read a text may name the word it could not: that is kept
            // with the clip and goes with it, and the log says only that it was so.
            let why = if matches!(err, Error::Engine(_)) { "the engine could not do it".to_owned() } else { err.to_string() };
            tracing::warn!(clip = clip.id, why, "clip failed");
            db.set_clip_status(clip.id, "failed", Some(&err.to_string()))?;
            summary.failed += 1;
            Ok(())
        }
    }
}

/// `Ok(None)`: transcribed and kept. `Ok(Some(reason))`: to be dropped.
fn transcribe(
    db: &mut Db,
    paths: &DataPaths,
    work: &Work,
    transcriber: &mut dyn Transcriber,
    clip: &Clip,
    languages: &[Language],
    now: UnixMillis,
) -> Result<Option<String>> {
    let pcm = audio::opus_ogg::read(&paths.resolve(&clip.path))?;
    let wav = work.wav(&pcm)?;
    let heard = transcriber.transcribe(&wav, languages);
    work.clear();
    let heard = heard?;

    // The reason names the language heard and nothing that was said in it.
    let language = Language::from_id(&heard.language).filter(|language| languages.contains(language));
    let Some(language) = language.filter(|_| heard.language_probability >= MIN_LANGUAGE_PROBABILITY) else {
        return Ok(Some(format!("another language ({})", heard.language)));
    };
    let kept: Vec<&Segment> = heard.segments.iter().filter(|segment| is_clear(segment)).collect();
    if kept.is_empty() {
        return Ok(Some(if heard.segments.is_empty() { "no words".into() } else { "transcript not certain enough".into() }));
    }

    let ms = |seconds: f64| (seconds * 1000.0).round() as i64;
    let segments: Vec<StoredSegment> = kept
        .iter()
        .map(|segment| StoredSegment {
            start_ms: ms(segment.start),
            end_ms: ms(segment.end),
            text: segment.text.trim().to_owned(),
            confidence: segment.avg_logprob.exp(),
            words: segment
                .words
                .iter()
                .map(|word| StoredWord {
                    word: word.word.trim().to_owned(),
                    start_ms: ms(word.start),
                    end_ms: ms(word.end),
                    confidence: word.probability,
                })
                .collect(),
        })
        .collect();
    let seconds: f64 = kept.iter().map(|segment| (segment.end - segment.start).max(0.1)).sum();
    let confidence = kept
        .iter()
        .map(|segment| segment.avg_logprob.exp() * (segment.end - segment.start).max(0.1))
        .sum::<f64>()
        / seconds;
    let text = segments.iter().map(|segment| segment.text.as_str()).collect::<Vec<_>>().join(" ");
    db.save_transcript(
        &StoredTranscript { clip_id: clip.id, language, text, segments, confidence, model: heard.model },
        now,
    )?;
    Ok(None)
}

fn is_clear(segment: &Segment) -> bool {
    segment.avg_logprob >= MIN_AVG_LOGPROB
        && segment.no_speech_prob <= MAX_NO_SPEECH
        && segment.compression_ratio <= MAX_COMPRESSION
        && segment.text.chars().any(char::is_alphanumeric)
}

/// `Ok(Ok(words))`: scored, with how many words. `Ok(Err(reason))`: to be dropped.
fn score(
    db: &mut Db,
    paths: &DataPaths,
    work: &Work,
    scorer: &mut dyn Scorer,
    clip: &Clip,
    by: Scoring,
) -> Result<std::result::Result<u32, String>> {
    let Some(transcript) = db.transcript(clip.id)? else {
        return Err(Error::Invalid("the clip is marked transcribed and has no transcript".into()));
    };
    let pcm = audio::opus_ogg::read(&paths.resolve(&clip.path))?;
    let total_ms = audio::samples_to_ms(pcm.len());

    let aim = crate::session::manner_of(&transcript).aim();
    let chunks = chunks(&transcript.segments);
    let mut words: Vec<NewWordScore> = Vec::new();
    let mut issues: Vec<String> = Vec::new();
    // The clip's rating: each stretch's, weighted by its words.
    let mut rating = ClipRating::default();
    for (index, chunk) in chunks.iter().enumerate() {
        // No further than halfway into the silence shared with the neighbouring chunk.
        let earliest = if index == 0 { 0 } else { (chunks[index - 1].end_ms + chunk.start_ms) / 2 };
        let latest = chunks.get(index + 1).map_or(total_ms, |next| (chunk.end_ms + next.start_ms) / 2);
        let from_ms = (chunk.start_ms - CHUNK_PAD_MS).max(earliest).max(0);
        let to_ms = (chunk.end_ms + CHUNK_PAD_MS).min(latest).min(total_ms);
        let sample = |ms: i64| ((ms.max(0) as u64 * u64::from(CLIP_RATE) / 1000) as usize).min(pcm.len());
        let slice = &pcm[sample(from_ms)..sample(to_ms).max(sample(from_ms))];
        if slice.is_empty() {
            continue;
        }

        let text =
            chunk.segments.clone().map(|i| transcript.segments[i].text.as_str()).collect::<Vec<_>>().join(" ");
        let wav = work.wav(slice)?;
        let scored = scorer.score(&wav, &text, by.language, aim);
        work.clear();
        let scored = match scored {
            Ok(scored) => scored,
            // The engine could not read this stretch (no sound it can score, say). The rest
            // of the clip may still be fine.
            Err(Error::Engine(reason)) => {
                issues.push(reason);
                continue;
            }
            Err(err) => return Err(err),
        };
        if let Some(check) = scored.audio.as_ref().filter(|check| check.retry_recommended) {
            issues.push(if check.issues.is_empty() { "poor recording".into() } else { check.issues.join(", ") });
            continue;
        }
        let first = words.len() as i64;
        words.extend(words_of(&scored, &transcript.segments, chunk.segments.clone(), from_ms, first));
        rating.add(&scored, (words.len() as i64 - first) as u32);
    }

    if words.is_empty() {
        issues.sort();
        issues.dedup();
        return Ok(Err(if issues.is_empty() { "nothing to score".into() } else { issues.join("; ") }));
    }
    let count = words.len() as u32;
    db.save_word_scores(clip.id, by, &words, rating)?;
    Ok(Ok(count))
}

/// Consecutive segments handed to the scorer as one recording.
#[derive(Debug, Clone, PartialEq)]
struct Chunk {
    segments: std::ops::Range<usize>,
    start_ms: i64,
    end_ms: i64,
}

fn chunks(segments: &[StoredSegment]) -> Vec<Chunk> {
    let mut chunks: Vec<Chunk> = Vec::new();
    for (index, segment) in segments.iter().enumerate() {
        match chunks.last_mut() {
            Some(chunk) if segment.end_ms - chunk.start_ms <= MAX_CHUNK_MS => {
                chunk.segments.end = index + 1;
                chunk.end_ms = segment.end_ms;
            }
            _ => chunks.push(Chunk { segments: index..index + 1, start_ms: segment.start_ms, end_ms: segment.end_ms }),
        }
    }
    chunks
}

/// How a word is compared and counted: lower case, without what is not a letter, a digit or
/// an apostrophe inside it.
pub fn word_key(word: &str) -> String {
    let lower: String = word
        .chars()
        .map(|c| if c == '\u{2019}' { '\'' } else { c })
        .filter(|c| c.is_alphanumeric() || *c == '\'')
        .flat_map(char::to_lowercase)
        .collect();
    lower.trim_matches('\'').to_owned()
}

/// A written word cut the way the scorer cuts text: runs of letters (apostrophes inside
/// them) and runs of digits.
fn tokens(word: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut digits = false;
    for c in word.chars().map(|c| if c == '\u{2019}' { '\'' } else { c }) {
        let is_digit = c.is_numeric();
        let joins = if is_digit { true } else { c.is_alphabetic() || (c == '\'' && !current.is_empty() && !digits) };
        if !joins || (!current.is_empty() && is_digit != digits) {
            tokens.push(std::mem::take(&mut current));
        }
        if joins {
            digits = is_digit;
            current.push(c);
        }
    }
    tokens.push(current);
    tokens.into_iter().map(|token| word_key(&token)).filter(|token| !token.is_empty()).collect()
}

/// The scorer's words as rows, with clip times, and with the transcriber's confidence in
/// each where the two agree on the word.
pub(crate) fn words_of(
    scored: &Scored,
    segments: &[StoredSegment],
    range: std::ops::Range<usize>,
    offset_ms: i64,
    first_position: i64,
) -> Vec<NewWordScore> {
    // The transcriber's words of these segments, in order, cut like the scorer's, each with
    // its confidence and its segment.
    let heard: Vec<(String, f64, usize)> = range
        .clone()
        .flat_map(|index| segments[index].words.iter().map(move |word| (index, word)))
        .flat_map(|(index, word)| tokens(&word.word).into_iter().map(move |token| (token, word.confidence, index)))
        .collect();
    let unknown: Vec<String> =
        scored.warnings.iter().filter_map(|warning| warning.strip_prefix("oov:")).map(word_key).collect();

    let ms = |seconds: f64| offset_ms + (seconds * 1000.0).round() as i64;
    let mut next = 0;
    let mut segment = range.start;
    scored
        .words
        .iter()
        .enumerate()
        .map(|(index, word)| {
            let key = word_key(&word.text);
            // The two lists are the same text, so they run in step; a few words of slack
            // cover what one of them cut differently.
            let found = (next..heard.len().min(next + 4)).find(|&i| heard[i].0 == key);
            // A word the transcriber's list does not have stays in the segment of the one before.
            if let Some(found) = found {
                next = found + 1;
                segment = heard[found].2;
            }
            NewWordScore {
                position: first_position + index as i64,
                segment: segment as i64,
                score: word.prob,
                strict: word.strict,
                start_ms: ms(word.start),
                end_ms: ms(word.end),
                omitted: word.omitted,
                heard: found.map(|i| heard[i].1),
                in_dictionary: !unknown.contains(&key),
                stress: word.stress_prob.filter(|_| word.syllables.len() > 1),
                phones: word
                    .phones
                    .iter()
                    .map(|phone| StoredPhone {
                        ipa: phone.ipa.clone(),
                        prob: phone.prob,
                        start_ms: ms(phone.start),
                        end_ms: ms(phone.end),
                        distinct: phone.distinct,
                        heard: phone.heard.clone(),
                    })
                    .collect(),
                word: key,
            }
        })
        .collect()
}

/// A folder of this run's own for the recordings handed to the engines. Never holds more
/// than one file, and is gone when the run ends.
struct Work {
    dir: PathBuf,
}

impl Work {
    fn new(paths: &DataPaths) -> Result<Self> {
        Self::named(paths, &std::process::id().to_string())
    }

    /// The folder `name` among the work folders.
    fn named(paths: &DataPaths, name: &str) -> Result<Self> {
        let dir = paths.work_dir().join(name);
        std::fs::create_dir_all(&dir).at(&dir)?;
        crate::paths::owner_only(&paths.work_dir())?;
        crate::paths::owner_only(&dir)?;
        let work = Self { dir };
        work.clear();
        Ok(work)
    }

    fn wav(&self, pcm: &[f32]) -> Result<PathBuf> {
        let path = self.dir.join("speech.wav");
        audio::wav::write_private(&path, pcm)?;
        Ok(path)
    }

    fn clear(&self) {
        remove_files(&self.dir);
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        self.clear();
        let _ = std::fs::remove_dir(&self.dir);
    }
}

fn remove_files(dir: &Path) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let _ = std::fs::remove_file(entry.path());
    }
}

#[cfg(test)]
mod tests {
    use crate::engine::Aim;
    use std::cell::RefCell;

    use super::*;
    use crate::NewClip;
    use crate::engine::{AudioCheck, HeardWord, ScoredPhone, ScoredSyllable, ScoredWord, ScorerKind, Transcript};

    const FIRST: Scoring = Scoring::new(Language::English, ScorerKind::Pronunciada);
    const SECOND: Scoring = Scoring::new(Language::English, ScorerKind::OpenPronounce);
    const GERMAN: Scoring = Scoring::new(Language::German, ScorerKind::Pronunciada);

    /// A transcriber that answers from a script, one answer per call.
    struct Heard(Vec<Result<Transcript>>);

    impl Transcriber for Heard {
        fn transcribe(&mut self, wav: &Path, _languages: &[Language]) -> Result<Transcript> {
            assert!(wav.exists(), "the recording is on the disk while the engine reads it");
            self.0.remove(0)
        }
    }

    /// A scorer that gives every word of the text the same result, and notes what it was asked.
    #[derive(Default)]
    struct Judge {
        asked: RefCell<Vec<(String, f64)>>,
        /// The language of each call.
        languages: RefCell<Vec<Language>>,
        /// What each was held to.
        aims: Vec<Aim>,
        audio: Option<AudioCheck>,
        warnings: Vec<String>,
        /// The calls it fails, by their number from 0, and how.
        fails: Option<fn(usize) -> Option<Error>>,
        /// The sound it says it heard in place of every th.
        hears: Option<String>,
        /// A clip that is purged while it is being scored: the database, and the clip.
        purged: Option<(PathBuf, i64)>,
    }

    impl Scorer for Judge {
        fn score(&mut self, wav: &Path, text: &str, language: Language, aim: Aim) -> Result<Scored> {
            self.languages.borrow_mut().push(language);
            self.aims.push(aim);
            let seconds = (std::fs::metadata(wav).unwrap().len() - 44) as f64 / 2.0 / f64::from(CLIP_RATE);
            let call = self.asked.borrow().len();
            self.asked.borrow_mut().push((text.to_owned(), seconds));
            if let Some(err) = self.fails.and_then(|fails| fails(call)) {
                return Err(err);
            }
            if let Some((db, clip)) = self.purged.take() {
                Db::open(&db).unwrap().conn().execute("DELETE FROM clips WHERE id = ?1", [clip]).unwrap();
            }
            let words = text
                .split_whitespace()
                .flat_map(tokens)
                .enumerate()
                .map(|(index, text)| ScoredWord {
                    prob: if text == "think" { 0.2 } else { 0.9 },
                    strict: (aim == Aim::Native).then_some(0.1),
                    start: 0.25 + index as f64 * 0.3,
                    end: 0.5 + index as f64 * 0.3,
                    omitted: false,
                    stress_prob: Some(0.4),
                    phones: vec![ScoredPhone {
                        ipa: "θ".into(),
                        prob: 0.1,
                        start: 0.25,
                        end: 0.3,
                        distinct: Some(0.2),
                        heard: self.hears.clone(),
                    }],
                    syllables: vec![
                        ScoredSyllable { stress_expected: Some(1), stress_prob: Some(0.4) };
                        if text == "pronunciation" { 5 } else { 1 }
                    ],
                    text,
                })
                .collect();
            Ok(Scored {
                engine: "judge 1".into(),
                rating: Some(0.5),
                nativeness: Some(0.2),
                words,
                warnings: self.warnings.clone(),
                audio: self.audio.clone(),
            })
        }
    }

    fn segment(start: f64, text: &str) -> Segment {
        let count = text.split_whitespace().count() as f64;
        Segment {
            start,
            end: start + count * 0.3,
            text: format!(" {text}"),
            avg_logprob: -0.2,
            no_speech_prob: 0.01,
            compression_ratio: 1.0,
            words: text
                .split_whitespace()
                .enumerate()
                .map(|(i, word)| HeardWord {
                    word: format!(" {word}"),
                    start: start + i as f64 * 0.3,
                    end: start + (i + 1) as f64 * 0.3,
                    probability: if word.starts_with("frob") { 0.3 } else { 0.95 },
                })
                .collect(),
        }
    }

    fn english(segments: Vec<Segment>) -> Result<Transcript> {
        Ok(english_said(segments))
    }

    fn english_said(segments: Vec<Segment>) -> Transcript {
        Transcript { model: "small".into(), language: "en".into(), language_probability: 0.99, segments }
    }

    struct Home {
        _dir: tempfile::TempDir,
        paths: DataPaths,
        db: Db,
    }

    fn home() -> Home {
        let dir = tempfile::tempdir().unwrap();
        let paths = DataPaths::new(dir.path().join("data"));
        paths.ensure().unwrap();
        let db = Db::open(&paths.db()).unwrap();
        Home { _dir: dir, paths, db }
    }

    /// A clip of `seconds` of a tone, on the disk and in the database.
    fn clip(home: &Home, started_at: UnixMillis, seconds: f64) -> i64 {
        let rel = DataPaths::clip_rel_path(started_at);
        let path = home.paths.resolve(&rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let pcm: Vec<f32> =
            (0..(seconds * f64::from(CLIP_RATE)) as usize).map(|i| (i as f32 * 0.05).sin() * 0.3).collect();
        audio::opus_ogg::write(&path, &pcm).unwrap();
        home.db
            .insert_clip(&NewClip {
                path: &rel,
                started_at,
                duration_ms: (seconds * 1000.0) as i64,
                bundle_id: Some("com.microsoft.VSCode"),
                frontmost_bundle_id: None,
                trigger: None,
            })
            .unwrap()
    }

    fn night(home: &mut Home, heard: Vec<Result<Transcript>>, judge: &mut Judge) -> Result<Summary> {
        night_of(home, heard, judge, ScorerKind::Pronunciada)
    }

    /// A run with `scorer` as the engine chosen in the settings.
    fn night_of(home: &mut Home, heard: Vec<Result<Transcript>>, judge: &mut Judge, scorer: ScorerKind) -> Result<Summary> {
        night_with(home, heard, judge, &Settings { scorer, ..Settings::default() })
    }

    fn night_with(home: &mut Home, heard: Vec<Result<Transcript>>, judge: &mut Judge, settings: &Settings) -> Result<Summary> {
        run(
            Night {
                db: &mut home.db,
                paths: &home.paths,
                transcriber: &mut Heard(heard),
                scorer: judge,
                settings,
                now: 1_796_700_000_000,
            },
            &|| false,
            &mut |_| {},
        )
    }

    const NOON: UnixMillis = 1_796_666_400_000;

    fn status(home: &Home, id: i64) -> (String, Option<String>) {
        (home.db.clip(id).unwrap().unwrap().status, home.db.drop_reason(id).unwrap())
    }

    #[test]
    fn a_dictation_becomes_a_transcript_and_a_score_for_each_word() {
        let mut home = home();
        let id = clip(&home, NOON, 3.0);
        let mut judge = Judge { warnings: vec!["oov:frobnicate".into()], ..Judge::default() };
        let heard = vec![english(vec![segment(0.2, "I think, we frobnicate the pronunciation.")])];

        let summary = night(&mut home, heard, &mut judge).unwrap();

        assert_eq!((summary.transcribed, summary.scored, summary.words), (1, 1, 6));
        assert_eq!(summary.dates, [(FIRST, crate::paths::local_date(NOON))]);
        assert_eq!(status(&home, id).0, "scored");
        let date = crate::paths::local_date(NOON);
        let words = home.db.scored_words(FIRST, &date, &date).unwrap();
        let said: Vec<&str> = words.iter().map(|w| w.word.as_str()).collect();
        assert_eq!(said, ["i", "think", "we", "frobnicate", "the", "pronunciation"]);

        let think = &words[1];
        assert_eq!((think.position, think.segment, think.score), (1, 0, 0.2));
        assert_eq!(think.heard, Some(0.95));
        assert!(think.in_dictionary);
        assert_eq!((think.phones[0].ipa.as_str(), think.phones[0].distinct), ("θ", Some(0.2)));
        assert_eq!(think.stress, None, "a word of one syllable has no stress to judge");
        // The scorer's times are from the start of what it was given, which began where the
        // segment did; the stored ones are from the start of the clip.
        assert_eq!((think.start_ms, think.end_ms), (550, 800));

        let frobnicate = &words[3];
        assert!(!frobnicate.in_dictionary, "a word the engine read by rule is marked");
        assert_eq!(frobnicate.heard, Some(0.3), "and keeps how unsure the transcriber was");
        assert_eq!(words[5].stress, Some(0.4));

        // The engine was given the sentence as written and only the stretch that holds it.
        let asked = judge.asked.borrow();
        assert_eq!(asked[0].0, "I think, we frobnicate the pronunciation.");
        assert!((asked[0].1 - 2.25).abs() < 0.05, "{} s", asked[0].1);
        assert!(std::fs::read_dir(home.paths.work_dir()).unwrap().next().is_none(), "nothing is left unpacked");
    }

    #[test]
    fn speech_in_another_language_is_dropped_and_never_scored() {
        let mut home = home();
        let id = clip(&home, NOON, 2.0);
        let mut judge = Judge::default();
        let heard = vec![Ok(Transcript {
            model: "small".into(),
            language: "uk".into(),
            language_probability: 0.97,
            segments: vec![],
        })];
        let summary = night(&mut home, heard, &mut judge).unwrap();
        assert_eq!((summary.dropped, summary.scored), (1, 0));
        assert_eq!(status(&home, id), ("dropped".into(), Some("another language (uk)".into())));
        assert!(judge.asked.borrow().is_empty());
    }

    #[test]
    fn the_language_practised_is_the_one_scored_and_english_is_another_language_then() {
        let mut home = home();
        let (german, other) = (clip(&home, NOON, 2.0), clip(&home, NOON + 60_000, 2.0));
        let mut judge = Judge::default();
        let heard = vec![
            Ok(Transcript { language: "de".into(), ..english_said(vec![segment(0.2, "ich möchte sprechen")]) }),
            english(vec![segment(0.2, "I think so")]),
        ];
        let settings = Settings { language: Language::German, ..Settings::default() };
        let summary = night_with(&mut home, heard, &mut judge, &settings).unwrap();
        assert_eq!((summary.transcribed, summary.scored, summary.dropped), (1, 1, 1));
        assert_eq!(status(&home, other), ("dropped".into(), Some("another language (en)".into())));
        assert_eq!(home.db.clip(german).unwrap().unwrap().language, Some(Language::German));
        assert_eq!(judge.languages.borrow().as_slice(), [Language::German], "the engine is told the language");

        let date = crate::paths::local_date(NOON);
        assert_eq!(summary.dates, [(GERMAN, date.clone())]);
        let words: Vec<String> = home.db.scored_words(GERMAN, &date, &date).unwrap().into_iter().map(|word| word.word).collect();
        assert_eq!(words, ["ich", "möchte", "sprechen"]);
        assert!(home.db.scored_words(FIRST, &date, &date).unwrap().is_empty());
        assert_eq!(crate::history::day_totals(&home.db, GERMAN).unwrap().len(), 1, "the day is kept as a German one");
        assert!(crate::history::day_totals(&home.db, FIRST).unwrap().is_empty());

        // Back to English: what was scored as German stays German's, and is not scored again.
        let summary = night_with(&mut home, vec![], &mut Judge::default(), &Settings::default()).unwrap();
        assert_eq!((summary.scored, summary.dropped), (0, 0));
        assert_eq!(home.db.count_clips_to_score(FIRST).unwrap(), 0);
    }

    #[test]
    fn what_the_transcriber_was_unsure_of_is_left_out() {
        let mut home = home();
        let kept = clip(&home, NOON, 3.0);
        let dropped = clip(&home, NOON + 60_000, 3.0);
        let guess = |text: &str| Segment { avg_logprob: -1.3, ..segment(1.5, text) };
        let silence = Segment { no_speech_prob: 0.9, ..segment(2.0, "Thanks for watching") };
        let stuck = Segment { compression_ratio: 3.1, ..segment(2.2, "no no no no no no") };
        let heard = vec![
            english(vec![segment(0.2, "I think so"), guess("mumble mumble"), silence, stuck]),
            english(vec![guess("something or other")]),
        ];
        let mut judge = Judge::default();
        let summary = night(&mut home, heard, &mut judge).unwrap();

        assert_eq!((summary.transcribed, summary.dropped, summary.scored), (1, 1, 1));
        assert_eq!(home.db.transcript(kept).unwrap().unwrap().text, "I think so");
        assert_eq!(status(&home, dropped), ("dropped".into(), Some("transcript not certain enough".into())));
        assert_eq!(judge.asked.borrow().len(), 1);
    }

    #[test]
    fn a_recording_the_engine_would_not_judge_is_dropped_with_its_reason() {
        let mut home = home();
        let id = clip(&home, NOON, 2.0);
        let mut judge = Judge {
            audio: Some(AudioCheck { issues: vec!["too_noisy".into()], retry_recommended: true }),
            ..Judge::default()
        };
        let summary = night(&mut home, vec![english(vec![segment(0.2, "I think so")])], &mut judge).unwrap();
        assert_eq!((summary.dropped, summary.scored, summary.words), (1, 0, 0));
        assert_eq!(status(&home, id), ("dropped".into(), Some("too_noisy".into())));
    }

    #[test]
    fn a_long_dictation_is_scored_a_stretch_at_a_time() {
        let mut home = home();
        // No longer than two stretches take: writing the clip is most of the test's time.
        clip(&home, NOON, 18.0);
        let heard = vec![english(vec![
            segment(0.5, "one two three"),
            segment(9.0, "four five six"),
            segment(16.5, "seven eight nine"),
        ])];
        let mut judge = Judge::default();
        let summary = night(&mut home, heard, &mut judge).unwrap();
        assert_eq!(summary.words, 9);

        let asked = judge.asked.borrow();
        let texts: Vec<&str> = asked.iter().map(|(text, _)| text.as_str()).collect();
        assert_eq!(texts, ["one two three four five six", "seven eight nine"]);
        // Each with a quarter second around it, and no more.
        assert!((asked[0].1 - 9.9).abs() < 0.05 && (asked[1].1 - 1.4).abs() < 0.05, "{asked:?}");

        let date = crate::paths::local_date(NOON);
        let words = home.db.scored_words(FIRST, &date, &date).unwrap();
        assert_eq!(words.iter().map(|w| w.position).collect::<Vec<_>>(), (0..9).collect::<Vec<_>>());
        // "seven" is the first word of the second stretch, which was cut 250 ms before its segment.
        assert_eq!((words[6].word.as_str(), words[6].segment, words[6].start_ms), ("seven", 2, 16_500));
        assert_eq!((words[3].word.as_str(), words[3].segment), ("four", 1));
    }

    #[test]
    fn an_engine_that_is_gone_ends_the_run_and_the_clips_wait_for_the_next() {
        let mut home = home();
        let clips = [0, 1, 2, 3].map(|minute| clip(&home, NOON + minute * 60_000, 2.0));
        let gone = || Err(Error::EngineDown("ended".into()));
        let heard = vec![english(vec![segment(0.2, "I think so")]), gone(), gone(), english(vec![segment(0.2, "we think")])];
        let mut judge = Judge::default();
        assert!(matches!(night(&mut home, heard, &mut judge), Err(Error::EngineDown(_))));
        // On two in a row it is the engine and neither of them: they are left as they were.
        assert_eq!(clips.map(|id| status(&home, id).0), ["transcribed", "captured", "captured", "captured"]);

        // The next night: the first is scored from the transcript it already has.
        let heard = (0..3).map(|_| english(vec![segment(0.2, "we think")])).collect();
        let summary = night(&mut home, heard, &mut judge).unwrap();
        assert_eq!((summary.transcribed, summary.scored), (3, 4));
        assert!(clips.iter().all(|id| status(&home, *id).0 == "scored"));
    }

    #[test]
    fn one_recording_that_takes_the_engine_down_does_not_keep_the_others_from_being_scored() {
        let mut home = home();
        let clips = [0, 1, 2].map(|minute| clip(&home, NOON + minute * 60_000, 2.0));
        let states = |home: &Home| clips.map(|id| status(home, id).0);
        // The oldest takes the transcriber with it; the one after it is written down by the next process.
        let heard = vec![Err(Error::EngineDown("no answer in 1800 s".into())), english(vec![segment(0.2, "I think so")]), english(vec![segment(0.2, "we think")])];
        let mut judge = Judge::default();
        let summary = night(&mut home, heard, &mut judge).unwrap();
        assert_eq!((summary.transcribed, summary.scored, summary.failed), (2, 2, 1));
        assert_eq!(states(&home), ["failed", "scored", "scored"]);
        assert_eq!(status(&home, clips[0]).1.as_deref(), Some("the engine ended on it"));

        // It has its turn again the next night, after what was said since, which is scored all
        // the same.
        let later = clip(&home, NOON + 86_400_000, 2.0);
        let again = vec![english(vec![segment(0.2, "I think so")]), Err(Error::EngineDown("no answer in 1800 s".into()))];
        let summary = night(&mut home, again, &mut judge).unwrap();
        assert_eq!((summary.scored, summary.failed, status(&home, later).0.as_str()), (1, 1, "scored"));

        // The same of the scorer. The last clip of a night has none after it to tell by: the
        // run says that the engine ended, and the clip is left as it was.
        let two = [clip(&home, NOON + 2 * 86_400_000, 2.0), clip(&home, NOON + 2 * 86_400_000 + 60_000, 2.0)];
        home.db.conn().execute("DELETE FROM clips WHERE id = ?1", [clips[0]]).unwrap();
        let mut judge = Judge { fails: Some(|call| (call == 0).then(|| Error::EngineDown("ended".into()))), ..Judge::default() };
        let heard = (0..2).map(|_| english(vec![segment(0.2, "we think")])).collect();
        assert_eq!(night(&mut home, heard, &mut judge).unwrap().failed, 1);
        assert_eq!(two.map(|id| status(&home, id).0), ["failed", "scored"]);
        let mut judge = Judge { fails: Some(|_| Some(Error::EngineDown("ended".into()))), ..Judge::default() };
        assert!(matches!(night(&mut home, vec![], &mut judge), Err(Error::EngineDown(_))));
        assert_eq!(status(&home, two[0]).0, "transcribed");
    }

    #[test]
    fn two_recordings_that_take_the_engine_down_stand_in_the_way_of_the_others_once() {
        let mut home = home();
        let clips = [0, 1, 2, 3].map(|minute| clip(&home, NOON + minute * 60_000, 2.0));
        let gone = || Err(Error::EngineDown("ended".into()));
        let fine = || english(vec![segment(0.2, "we think")]);
        let mut judge = Judge::default();
        assert!(night(&mut home, vec![gone(), gone()], &mut judge).is_err());
        // From the next night on they have their turn last, and the rest is scored.
        let summary = night(&mut home, vec![fine(), fine(), gone(), gone()], &mut judge).unwrap();
        assert_eq!((summary.scored, summary.failed), (2, 2));
        assert_eq!(clips.map(|id| status(&home, id).0), ["failed", "failed", "scored", "scored"]);
        let later = clip(&home, NOON + 86_400_000, 2.0);
        // One of them is answered after all, and what was noted of it is gone.
        night(&mut home, vec![fine(), gone(), fine()], &mut judge).unwrap();
        assert_eq!(status(&home, later).0, "scored");
        assert_eq!((status(&home, clips[0]).0.as_str(), status(&home, clips[1])), ("failed", ("scored".into(), None)));
        // And one that was set aside is last again.
        let newest = clip(&home, NOON + 2 * 86_400_000, 2.0);
        night(&mut home, vec![fine(), fine()], &mut judge).unwrap();
        assert!([newest, clips[0]].iter().all(|id| status(&home, *id).0 == "scored"));
    }

    #[test]
    fn a_run_an_engine_ends_still_renews_the_days_it_scored() {
        let mut home = home();
        let (yesterday, today) = (NOON - 86_400_000, NOON);
        clip(&home, yesterday, 2.0);
        let left = clip(&home, today, 2.0);
        let heard = vec![english(vec![segment(0.2, "I think so")]), english(vec![segment(0.2, "we think")])];
        let mut judge = Judge { fails: Some(|call| (call == 1).then(|| Error::EngineDown("ended".into()))), ..Judge::default() };

        assert!(matches!(night(&mut home, heard, &mut judge), Err(Error::EngineDown(_))));

        // The clip left over is of another day: no later run would come back to yesterday.
        assert_eq!(status(&home, left).0, "transcribed");
        let date = crate::paths::local_date(yesterday);
        let days = crate::history::day_totals(&home.db, FIRST).unwrap();
        assert_eq!(days.iter().map(|day| (day.date.as_str(), day.rated)).collect::<Vec<_>>(), [(date.as_str(), 3)]);
    }

    #[test]
    fn a_clip_that_cannot_be_read_fails_alone() {
        let mut home = home();
        let broken = clip(&home, NOON, 2.0);
        let fine = clip(&home, NOON + 60_000, 2.0);
        std::fs::write(home.paths.resolve(&home.db.clip(broken).unwrap().unwrap().path), b"not audio").unwrap();
        let mut judge = Judge::default();
        let summary = night(&mut home, vec![english(vec![segment(0.2, "I think so")])], &mut judge).unwrap();
        assert_eq!((summary.failed, summary.scored), (1, 1));
        assert_eq!(status(&home, broken).0, "failed");
        assert_eq!(status(&home, fine).0, "scored");

        // It is tried again the next night, and fails again for as long as it is broken.
        let summary = night(&mut home, vec![], &mut judge).unwrap();
        assert_eq!((summary.failed, summary.scored), (1, 0));
        assert_eq!(status(&home, broken).0, "failed");
    }

    #[test]
    fn a_clip_purged_while_it_is_scored_fails_alone() {
        let mut home = home();
        let old = clip(&home, NOON, 2.0);
        let new = clip(&home, NOON + 60_000, 2.0);
        let heard = vec![english(vec![segment(0.2, "I think so")]), english(vec![segment(0.2, "we think")])];
        let mut judge = Judge { purged: Some((home.paths.db(), old)), ..Judge::default() };

        let summary = night(&mut home, heard, &mut judge).unwrap();

        assert_eq!((summary.failed, summary.scored, summary.words), (1, 1, 2));
        assert!(home.db.clip(old).unwrap().is_none());
        assert_eq!(status(&home, new).0, "scored");
    }

    #[test]
    fn a_stretch_the_engine_refuses_does_not_lose_the_rest_and_a_refused_clip_is_dropped() {
        let mut home = home();
        let partly = clip(&home, NOON, 17.5);
        let wholly = clip(&home, NOON + 60_000, 2.0);
        let heard = vec![
            english(vec![segment(0.5, "hmm"), segment(16.0, "I think so")]),
            english(vec![segment(0.2, "hmm")]),
        ];
        // Refused: the first stretch of the first clip, and the second clip's only one.
        let mut judge = Judge {
            fails: Some(|call| (call != 1).then(|| Error::Engine("ValueError: no scorable sounds".into()))),
            ..Judge::default()
        };

        let summary = night(&mut home, heard, &mut judge).unwrap();

        assert_eq!((summary.scored, summary.words, summary.dropped, summary.failed), (1, 3, 1, 0));
        assert_eq!(status(&home, partly).0, "scored");
        let date = crate::paths::local_date(NOON);
        let words = home.db.scored_words(FIRST, &date, &date).unwrap();
        assert_eq!(words.iter().map(|w| (w.word.as_str(), w.segment)).collect::<Vec<_>>(), [("i", 1), ("think", 1), ("so", 1)]);
        assert_eq!(crate::history::day_totals(&home.db, FIRST).unwrap()[0].rated, 3, "rated by the words it judged");
        assert_eq!(status(&home, wholly), ("dropped".into(), Some("ValueError: no scorable sounds".into())));
    }

    #[test]
    fn a_clip_scored_by_one_engine_is_scored_again_by_the_other_once_it_is_chosen() {
        let mut home = home();
        let id = clip(&home, NOON, 3.0);
        let date = crate::paths::local_date(NOON);
        night(&mut home, vec![english(vec![segment(0.2, "I think so")])], &mut Judge::default()).unwrap();
        assert_eq!(home.db.count_clips_to_score(FIRST).unwrap(), 0);
        assert_eq!(home.db.count_clips_to_score(SECOND).unwrap(), 1, "the other engine has not seen it");

        // No transcriber answer is scripted: the transcript of the first night is used again.
        let mut second = Judge { hears: Some("s".into()), ..Judge::default() };
        let summary = night_of(&mut home, vec![], &mut second, ScorerKind::OpenPronounce).unwrap();

        assert_eq!((summary.transcribed, summary.scored, summary.words), (0, 1, 3));
        assert_eq!(summary.dates, [(SECOND, date.clone())], "the day gets a report of the second engine");
        let words = home.db.scored_words(SECOND, &date, &date).unwrap();
        assert_eq!(words[1].phones[0].heard.as_deref(), Some("s"), "what it heard in place of a sound is kept");
        assert_eq!(home.db.scored_words(FIRST, &date, &date).unwrap().len(), 3, "the first engine's scores stay");
        assert_eq!(status(&home, id).0, "scored");

        // Chosen again, each engine finds nothing left to do.
        let summary = night_of(&mut home, vec![], &mut Judge::default(), ScorerKind::OpenPronounce).unwrap();
        assert_eq!((summary.scored, summary.dropped), (0, 0));
    }

    #[test]
    fn a_clips_rating_is_kept_and_one_scored_before_ratings_were_kept_is_scored_once_more() {
        let mut home = home();
        clip(&home, NOON, 3.0);
        let date = crate::paths::local_date(NOON);
        night(&mut home, vec![english(vec![segment(0.2, "I think so")])], &mut Judge::default()).unwrap();

        // The judge rates every stretch 0.5; the clip has three words.
        let day = &crate::history::day_totals(&home.db, FIRST).unwrap()[0];
        assert_eq!((day.date.as_str(), day.rated, day.rating_sum), (date.as_str(), 3, 1.5));
        assert_eq!(day.native_words, 0, "three words are too few to tell an accent by");
        let hours = crate::history::hours(&home.db, FIRST, &date).unwrap();
        assert_eq!(hours.len(), 1, "the clip's hour");
        assert_eq!((hours[0].score_words, hours[0].score_sum / 3.0), (3, day.score(None).unwrap()));

        home.db.conn().execute("DELETE FROM clip_ratings", []).unwrap();
        let summary = night(&mut home, vec![], &mut Judge::default()).unwrap();
        assert_eq!((summary.transcribed, summary.scored), (0, 1), "scored again, from the transcript it has");
        assert_eq!(crate::history::hours(&home.db, FIRST, &date).unwrap().len(), 1);
        let summary = night(&mut home, vec![], &mut Judge::default()).unwrap();
        assert_eq!(summary.scored, 0, "and then left alone");
    }

    #[test]
    fn a_clip_the_second_engine_would_not_judge_keeps_what_the_first_made_of_it() {
        let mut home = home();
        let id = clip(&home, NOON, 3.0);
        let date = crate::paths::local_date(NOON);
        night(&mut home, vec![english(vec![segment(0.2, "I think so")])], &mut Judge::default()).unwrap();

        let poor = AudioCheck { issues: vec!["the recording does not match the sentence".into()], retry_recommended: true };
        let mut second = Judge { audio: Some(poor), ..Judge::default() };
        let summary = night_of(&mut home, vec![], &mut second, ScorerKind::OpenPronounce).unwrap();

        assert_eq!((summary.scored, summary.dropped), (0, 1));
        assert_eq!(status(&home, id), ("scored".into(), None));
        assert_eq!(home.db.scored_words(FIRST, &date, &date).unwrap().len(), 3);
        // And it does not look again the next night.
        assert_eq!(home.db.count_clips_to_score(SECOND).unwrap(), 0);
        let summary = night_of(&mut home, vec![], &mut Judge::default(), ScorerKind::OpenPronounce).unwrap();
        assert_eq!((summary.scored, summary.dropped), (0, 0));
    }

    /// One engine that both transcribes and scores, as the app's own is.
    struct Both<'a>(Heard, &'a mut Judge);

    impl Transcriber for Both<'_> {
        fn transcribe(&mut self, wav: &Path, languages: &[Language]) -> Result<Transcript> {
            self.0.transcribe(wav, languages)
        }
    }

    impl Scorer for Both<'_> {
        fn score(&mut self, wav: &Path, text: &str, language: Language, aim: Aim) -> Result<Scored> {
            self.1.score(wav, text, language, aim)
        }
    }

    /// A stretch of a practice session, kept as a session keeps it.
    fn practised(home: &Home, started_at: UnixMillis) -> i64 {
        let pcm: Vec<f32> = (0..3 * CLIP_RATE as usize).map(|i| (i as f32 * 0.05).sin() * 0.3).collect();
        crate::session::keep(&home.db, &home.paths, &pcm, started_at).unwrap()
    }

    #[test]
    fn a_clip_is_transcribed_and_scored_at_once_as_a_night_would() {
        let mut home = home();
        let settings = Settings::default();
        let id = practised(&home, NOON);
        let mut judge = Judge::default();
        let mut engine = Both(Heard(vec![english(vec![segment(0.2, "I think so")])]), &mut judge);
        assert_eq!(clip_now(&mut home.db, &home.paths, &mut engine, id, &settings, NOON).unwrap(), Now::Scored);
        assert_eq!(status(&home, id).0, "scored");
        let words: Vec<String> = home.db.scored_words_in(FIRST, id).unwrap().into_iter().map(|word| word.word).collect();
        assert_eq!(words, ["i", "think", "so"]);
        assert_eq!(home.db.clip_rating(id, FIRST).unwrap().map(|rating| (rating.rating_sum, rating.rated)), Some((1.5, 3)));
        // Said freely, it is held to what all speech is.
        let kept: Vec<(f64, Option<f64>)> = home.db.scored_words_in(FIRST, id).unwrap().iter().map(|word| (word.score, word.strict)).collect();
        assert_eq!(kept, [(0.9, None), (0.2, None), (0.9, None)]);
        assert_eq!(judge.aims, [Aim::Understood]);
        assert!(std::fs::read_dir(home.paths.work_dir()).unwrap().next().is_none(), "nothing is left unpacked");

        // What a night would leave out is left out, with the night's reason.
        let unclear = practised(&home, NOON + 10_000);
        let mut engine = Both(Heard(vec![english(vec![])]), &mut judge);
        assert_eq!(clip_now(&mut home.db, &home.paths, &mut engine, unclear, &settings, NOON).unwrap(), Now::Dropped("no words".into()));
        assert_eq!(status(&home, unclear), ("dropped".into(), Some("no words".into())));

        // A recording the engine could not read waits for the night; an engine that is
        // gone is the caller's to hear of.
        let unread = practised(&home, NOON + 20_000);
        let mut engine = Both(Heard(vec![Err(Error::Engine("unreadable".into()))]), &mut judge);
        assert_eq!(clip_now(&mut home.db, &home.paths, &mut engine, unread, &settings, NOON).unwrap(), Now::Waiting);
        assert_eq!(status(&home, unread).0, "failed");
        let mut engine = Both(Heard(vec![Err(Error::EngineDown("gone".into()))]), &mut judge);
        assert!(matches!(clip_now(&mut home.db, &home.paths, &mut engine, unread, &settings, NOON), Err(Error::EngineDown(_))));
    }

    #[test]
    fn a_night_renews_no_day_for_what_was_said_in_practice() {
        let mut home = home();
        let id = practised(&home, NOON);
        let summary = night(&mut home, vec![english(vec![segment(0.2, "I think so")])], &mut Judge::default()).unwrap();
        assert_eq!((summary.scored, summary.dates.len()), (1, 0));
        assert_eq!(status(&home, id).0, "scored");
        let date = crate::paths::local_date(NOON);
        assert!(home.db.scored_words(FIRST, &date, &date).unwrap().is_empty(), "and its words are no speech of the day");
    }

    #[test]
    fn a_run_asked_to_stop_stops_between_clips() {
        let mut home = home();
        let id = clip(&home, NOON, 2.0);
        let mut judge = Judge::default();
        let summary = run(
            Night {
                db: &mut home.db,
                paths: &home.paths,
                transcriber: &mut Heard(vec![]),
                scorer: &mut judge,
                settings: &Settings::default(),
                now: 0,
            },
            &|| true,
            &mut |_| {},
        )
        .unwrap();
        assert!(summary.stopped);
        assert_eq!(status(&home, id).0, "captured");
    }

    #[test]
    fn written_words_are_cut_the_way_the_scorer_cuts_them() {
        assert_eq!(tokens(" lines,"), ["lines"]);
        assert_eq!(tokens("don\u{2019}t"), ["don't"]);
        assert_eq!(tokens("snake_case"), ["snake", "case"]);
        assert_eq!(tokens("v2"), ["v", "2"]);
        assert_eq!(tokens("well-known"), ["well", "known"]);
        assert_eq!(tokens("'quoted'"), ["quoted"]);
        assert_eq!(tokens("..."), Vec::<String>::new());
        assert_eq!(word_key("Think!"), "think");
        assert_eq!(word_key("I\u{2019}m"), "i'm");
    }

    #[test]
    fn segments_are_grouped_up_to_the_longest_stretch() {
        let at = |start_ms: i64, end_ms: i64| StoredSegment {
            start_ms,
            end_ms,
            text: String::new(),
            confidence: 1.0,
            words: vec![],
        };
        let grouped = chunks(&[at(0, 5_000), at(5_500, 14_000), at(14_500, 16_000), at(20_000, 45_000)]);
        assert_eq!(
            grouped,
            [
                Chunk { segments: 0..2, start_ms: 0, end_ms: 14_000 },
                Chunk { segments: 2..3, start_ms: 14_500, end_ms: 16_000 },
                Chunk { segments: 3..4, start_ms: 20_000, end_ms: 45_000 },
            ]
        );
    }
}
