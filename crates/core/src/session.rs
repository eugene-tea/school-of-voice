//! A practice session: what a person says into the app's own Practice page.
//!
//! It is kept as the speech of any app is: each stretch between two pauses is a clip, with
//! a transcript and scores, found by a search and gone with the retention. What sets it
//! apart is the app it was said in, which is School of Voice itself ([`APP`]). By that it
//! is left out of everything that says how a person speaks (the report, the days and their
//! hours, the history, the apps speech came from): reading aloud with care is not speech
//! in the middle of work, and would flatter every number it joined.
//!
//! A stretch is transcribed and scored as soon as it is said
//! ([`crate::nightly::clip_now`]), by the bars the nights use, and read back from what is
//! kept ([`said`]).

use std::collections::HashMap;

use serde::Serialize;

use crate::audio::{opus_ogg, samples_to_ms};
use crate::db::{ClipRating, WordRow};
use crate::engine::Weakness;
use crate::nightly::word_key;
use crate::scale::Manner;
use crate::{Clip, DataPaths, Db, IoContext, Language, NewClip, Result, Scoring, Settings, UnixMillis, report};

/// The app a session's clips are of: this one, by its bundle ID.
pub const APP: &str = "dev.eugene.schoolofvoice";

/// What a session's clips name as what opened the microphone.
const TRIGGER: &str = "practice";

/// Whether a clip was said into the Practice page.
pub fn is_of(clip: &Clip) -> bool {
    clip.bundle_id.as_deref().is_some_and(is_here)
}

/// Whether what was said for the app `bundle_id` was said to this one: practice.
pub fn is_here(bundle_id: &str) -> bool {
    bundle_id == APP
}

/// Keeps a stretch of a session (`pcm`, 16 kHz, begun at `started_at`) as a clip, and
/// gives the clip.
pub fn keep(db: &Db, paths: &DataPaths, pcm: &[f32], started_at: UnixMillis) -> Result<i64> {
    let rel = paths.new_clip_path(started_at);
    let path = paths.resolve(&rel);
    if let Some(day) = path.parent() {
        std::fs::create_dir_all(day).at(day)?;
        crate::paths::owner_only(day)?;
    }
    opus_ogg::write(&path, pcm)?;
    let inserted = db.insert_clip(&NewClip {
        path: &rel,
        started_at,
        duration_ms: samples_to_ms(pcm.len()),
        bundle_id: Some(APP),
        frontmost_bundle_id: Some(APP),
        trigger: Some(TRIGGER),
    });
    // No audio without its row.
    inserted.inspect_err(|_| {
        let _ = std::fs::remove_file(&path);
    })
}

/// What stands where a transcriber's model is named, for a sentence that was read from the
/// page: nothing wrote it down, since what was meant was known.
pub const READ: &str = "read";

/// How the words of a transcript were said: a text read from the page was given, and
/// everything a transcriber wrote down was talk, on that page as anywhere.
pub fn manner_of(transcript: &crate::db::StoredTranscript) -> Manner {
    if transcript.model == READ { Manner::Aloud } else { Manner::Talking }
}

/// Keeps a sentence that was read from the page ([`crate::reading`]) as a stretch of a
/// session is kept: its sound as a clip, the text it was read from in a transcript's
/// place, and the engine's scores of the reading, by `by`. Gives the clip.
pub fn keep_read(db: &mut Db, paths: &DataPaths, by: Scoring, read: &crate::reading::Read, started_at: UnixMillis, now: UnixMillis) -> Result<i64> {
    let clip = keep(db, paths, &read.pcm, started_at)?;
    let ms = |seconds: f64| (seconds * 1000.0).round() as i64;
    let segments = vec![crate::db::StoredSegment {
        start_ms: 0,
        end_ms: samples_to_ms(read.pcm.len()),
        text: read.text.clone(),
        confidence: 1.0,
        // The engine's own words, each surely the word that was meant.
        words: read
            .scored
            .words
            .iter()
            .map(|word| crate::db::StoredWord { word: word.text.clone(), start_ms: ms(word.start), end_ms: ms(word.end), confidence: 1.0 })
            .collect(),
    }];
    let words = crate::nightly::words_of(&read.scored, &segments, 0..1, 0, 0);
    let transcript =
        crate::db::StoredTranscript { clip_id: clip, language: by.language, text: read.text.clone(), segments, confidence: 1.0, model: READ.into() };
    db.save_transcript(&transcript, now)?;
    let mut rating = ClipRating::default();
    rating.add(&read.scored, words.len() as u32);
    db.save_word_scores(clip, by, &words, rating)?;
    Ok(clip)
}

/// A stretch of a session, what was said between two pauses, as the transcriber wrote it
/// down. The transcriber cuts a stretch into segments wherever a line of its own ends, in
/// the middle of a sentence as often as not: a stretch is read back whole.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Line {
    pub clip_id: i64,
    /// When it was said.
    pub said_at: UnixMillis,
    pub text: String,
    /// Whether it was read from the page: the text is the one it was read from.
    pub read: bool,
    /// What was said, in its clip, to play.
    pub start_ms: i64,
    pub end_ms: i64,
    /// The words of it that came out weak, by how it was said ([`report::judged`]).
    pub weak: Vec<WeakWord>,
    /// The score of the clip it is ([`crate::scale`]). None where the engine rated none of it.
    pub rating: Option<f64>,
    /// The words that score is of: what it weighs in the score of several lines.
    pub rated: u32,
}

/// Lines said one after another belong to one sitting while no more than this passes
/// between two of them.
const SITTING_MS: i64 = 10 * MINUTE_MS;

/// What was said in one go: a text read, once, or speech without one.
#[derive(Debug, Clone, PartialEq)]
pub struct Sitting<'a> {
    /// The reading of the app's that its lines are of, by what it is called. None of a text
    /// of the person's own, and of speech.
    pub title: Option<&'static str>,
    /// In the order said.
    pub lines: &'a [Line],
}

/// The lines, in the order said, as the sittings they were said in: a log of forty lines is
/// read by what was read, and when. A new one begins after a longer pause, with another
/// text, and with the same one begun again, which is what one reading is held against the
/// next by.
pub fn sittings(lines: &[Line], language: Language) -> Vec<Sitting<'_>> {
    // Where each sentence of the app's readings is: a text read is kept in its own words.
    let mut known: HashMap<String, (&'static str, usize)> = HashMap::new();
    for reading in crate::readings::of(language) {
        for (at, sentence) in crate::reading::sentences(reading.text).into_iter().enumerate() {
            known.entry(sentence).or_insert((reading.title, at));
        }
    }
    let place = |line: &Line| line.read.then(|| known.get(&line.text)).flatten().copied();
    let mut sittings: Vec<Sitting> = Vec::new();
    let mut from = 0;
    for at in 1..=lines.len() {
        let goes_on = lines.get(at).is_some_and(|line| {
            let before = &lines[at - 1];
            let on = match (place(before), place(line)) {
                (Some((one, was)), Some((other, now))) => one == other && now > was,
                // A text of one's own has no places: it is begun again where a sentence of it comes back.
                (None, None) => !(line.read && lines[from..at].iter().any(|said| said.text == line.text)),
                _ => false,
            };
            on && before.read == line.read && line.said_at - before.said_at <= SITTING_MS
        });
        if !goes_on {
            sittings.push(Sitting { title: place(&lines[from]).map(|(title, _)| title), lines: &lines[from..at] });
            from = at;
        }
    }
    sittings
}

/// The score of several lines together, 0 to 1. None where none is rated.
pub fn rating_of(lines: &[Line]) -> Option<f64> {
    let (sum, words) = lines.iter().filter_map(|line| Some((line.rating?, line.rated))).fold((0.0, 0), |(sum, words), (rating, rated)| (sum + rating * f64::from(rated), words + rated));
    (words > 0).then(|| sum / f64::from(words))
}

/// A word of a line that came out weak: where it is in the line's text, as a place and a
/// length in bytes, and the word as it is scored, which is how it is looked up.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WeakWord {
    pub at: usize,
    pub long: usize,
    pub word: String,
    pub how: Weakness,
}

/// What was said into the Practice page and is still kept, and how the last of it came out.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct Said {
    /// Every stretch still kept, in the order said: the page is a log of the practice, and
    /// goes with the retention as the clips do.
    pub lines: Vec<Line>,
    /// How the session came out, and the day it is part of ([`Since`]).
    pub session: Tally,
    pub day: Tally,
    /// The day's rating a minute at a time, in the order said: what a chart of it draws.
    pub minutes: Vec<Minute>,
}

/// How what was said from a moment on came out.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize)]
pub struct Tally {
    /// The scores of its clips, as their sum over `rated` words.
    pub rating_sum: f64,
    pub rated: u32,
    /// The words that count as evidence, and how many of them came out weak
    /// ([`report::judged`]).
    pub words: u32,
    pub weak: u32,
    /// The stretches that were left out: too unclear to write down or to judge.
    pub unclear: u32,
}

/// A minute of practice: the ratings of the stretches begun within a minute of its first.
/// A minute nothing was said in is none: the next begins with the next stretch, so the
/// time between two readings leaves no hole.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Minute {
    /// When its first stretch began.
    pub at: UnixMillis,
    pub rating_sum: f64,
    pub rated: u32,
}

impl Minute {
    /// The score of the minute, 0 to 1.
    pub fn rating(&self) -> Option<f64> {
        (self.rated > 0).then(|| self.rating_sum / f64::from(self.rated))
    }
}

const MINUTE_MS: i64 = 60_000;

impl Tally {
    /// The score of it, 0 to 1. `None`: nothing of it is rated.
    pub fn rating(&self) -> Option<f64> {
        (self.rated > 0).then(|| self.rating_sum / f64::from(self.rated))
    }
}

/// The moments a reading back of practice counts from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Since {
    /// When the session began: the reading under way, or the last one.
    pub session: UnixMillis,
    /// When the day it is part of began, so that a reading stands beside the ones before it.
    pub day: UnixMillis,
}

impl Since {
    /// A session that is all there is of its day.
    pub fn one(at: UnixMillis) -> Self {
        Self { session: at, day: at }
    }
}

/// What was said into the Practice page and is still kept, in the language and by the
/// engine of `by` (a stretch heard as another language is none of it), with how what was
/// said since the session and since the day began came out: a person holds one reading
/// against another, and a week's practice in one number would say nothing of either.
pub fn said(db: &Db, by: Scoring, since: Since, settings: &Settings) -> Result<Said> {
    let mut said = Said::default();
    let clips = db.clips_of_app_since(APP, 0)?;
    // A sentence of a few words has the accent of the others.
    let mut all = ClipRating::default();
    for clip in clips.iter().filter(|clip| clip.language == Some(by.language)) {
        all += db.clip_rating(clip.id, by)?.unwrap_or_default();
    }
    // And the first sentence of a person who practises, that of their speech.
    let usual = match all.native() {
        Some(native) => Some(native),
        None => crate::history::usual(db, by)?,
    };
    for clip in clips {
        let of_day = clip.started_at >= since.day;
        let of_session = clip.started_at >= since.session;
        if clip.status == "dropped" {
            said.day.unclear += u32::from(of_day);
            said.session.unclear += u32::from(of_session);
            continue;
        }
        if clip.language != Some(by.language) {
            continue;
        }
        let Some(transcript) = db.transcript(clip.id)? else { continue };
        let rows = db.scored_words_in(by, clip.id)?;
        let manner = manner_of(&transcript);
        let rating = db.clip_rating(clip.id, by)?.and_then(|rating| Some((rating.score(by, usual, manner)? * f64::from(rating.rated), rating.rated)));
        if let Some((sum, words)) = rating.filter(|_| of_day) {
            match said.minutes.last_mut() {
                Some(minute) if clip.started_at < minute.at + MINUTE_MS => {
                    minute.rating_sum += sum;
                    minute.rated += words;
                }
                _ => said.minutes.push(Minute { at: clip.started_at, rating_sum: sum, rated: words }),
            }
        }
        for tally in [(&mut said.day, of_day), (&mut said.session, of_session)].into_iter().filter_map(|(tally, of)| of.then_some(tally)) {
            if let Some((sum, words)) = rating {
                tally.rating_sum += sum;
                tally.rated += words;
            }
            for weak in rows.iter().filter_map(|row| report::judged(row, by.language, settings, manner)) {
                tally.words += 1;
                tally.weak += u32::from(weak.is_some());
            }
        }
        let mut line = Line {
            clip_id: clip.id,
            said_at: clip.started_at,
            text: String::new(),
            read: transcript.model == READ,
            start_ms: 0,
            end_ms: 0,
            weak: Vec::new(),
            rating: rating.map(|(sum, words)| sum / f64::from(words)),
            rated: rating.map_or(0, |(_, words)| words),
        };
        for (index, segment) in transcript.segments.iter().enumerate() {
            let text = segment.text.trim();
            let all: Vec<&WordRow> = rows.iter().filter(|row| row.segment == index as i64).collect();
            let weak: Vec<(i64, Weakness)> =
                all.iter().filter_map(|row| Some((row.position, report::judged(row, by.language, settings, manner)??))).collect();
            if line.text.is_empty() {
                line.start_ms = segment.start_ms;
                line.said_at = clip.started_at + segment.start_ms;
            } else {
                line.text.push(' ');
            }
            let from = line.text.len();
            line.weak.extend(places(text, &all, &weak).into_iter().map(|mark| WeakWord { at: from + mark.at, ..mark }));
            line.text.push_str(text);
            line.end_ms = segment.end_ms;
        }
        if !line.text.is_empty() {
            said.lines.push(line);
        }
    }
    Ok(said)
}

/// The words of `text` as they are written: where each is, in bytes, and how it is compared.
pub(crate) fn written(text: &str) -> Vec<((usize, usize), String)> {
    let inside = |c: char| c.is_alphanumeric() || c == '\'' || c == '\u{2019}';
    let mut words = Vec::new();
    let mut start = None;
    for (at, c) in text.char_indices().chain([(text.len(), ' ')]) {
        match (start, inside(c)) {
            (None, true) => start = Some(at),
            (Some(from), false) => {
                let key = word_key(&text[from..at]);
                if !key.is_empty() {
                    words.push(((from, at - from), key));
                }
                start = None;
            }
            _ => {}
        }
    }
    words
}

/// Where the `weak` ones (by their positions) of a sentence's scored words (`all`, in the
/// order said) are in its `text`. The two run in step; where the engine cut the text into words otherwise
/// than it is written (a number read out), a scored word is looked for a few written words
/// on, and one that is not found marks nothing.
fn places(text: &str, all: &[&WordRow], weak: &[(i64, Weakness)]) -> Vec<WeakWord> {
    let written = written(text);
    let mut next = 0;
    let mut marks = Vec::new();
    for row in all {
        let Some(found) = (next..written.len().min(next + 4)).find(|&at| written[at].1 == row.word) else { continue };
        next = found + 1;
        if let Some((_, how)) = weak.iter().find(|(position, _)| *position == row.position) {
            let (at, long) = written[found].0;
            marks.push(WeakWord { at, long, word: row.word.clone(), how: *how });
        }
    }
    marks
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{NewWordScore, StoredPhone, StoredSegment, StoredTranscript, StoredWord};
    use crate::engine::ScorerKind;
    use crate::search;

    const FIRST: Scoring = Scoring::new(Language::English, ScorerKind::Pronunciada);
    const NOON: UnixMillis = 1_796_666_400_000;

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

    fn tone(seconds: f64) -> Vec<f32> {
        (0..(seconds * f64::from(crate::audio::CLIP_RATE)) as usize).map(|i| (i as f32 * 0.05).sin() * 0.3).collect()
    }

    fn word(position: i64, segment: i64, word: &str, score: f64) -> NewWordScore {
        NewWordScore {
            word: word.into(),
            position,
            segment,
            score,
            strict: None,
            start_ms: 100 + position * 300,
            end_ms: 350 + position * 300,
            omitted: false,
            heard: Some(0.97),
            in_dictionary: true,
            stress: None,
            phones: vec![StoredPhone { ipa: "θ".into(), prob: score, start_ms: 100, end_ms: 160, distinct: None, heard: None }],
        }
    }

    /// A clip of `app` (`None`: a session's) with sentences, each word scored 0.9 but those
    /// spelled in capitals, which come out weak.
    fn spoken(home: &mut Home, at: UnixMillis, app: Option<&str>, language: Language, sentences: &[&str]) -> i64 {
        let id = match app {
            None => keep(&home.db, &home.paths, &tone(1.0), at).unwrap(),
            Some(app) => home
                .db
                .insert_clip(&NewClip {
                    path: &DataPaths::clip_rel_path(at),
                    started_at: at,
                    duration_ms: 1_000,
                    bundle_id: Some(app),
                    frontmost_bundle_id: None,
                    trigger: None,
                })
                .unwrap(),
        };
        let segments: Vec<StoredSegment> = sentences
            .iter()
            .enumerate()
            .map(|(index, text)| StoredSegment {
                start_ms: index as i64 * 2_000,
                end_ms: index as i64 * 2_000 + 1_800,
                text: (*text).to_owned(),
                confidence: 0.9,
                words: text.split_whitespace().map(|word| StoredWord { word: word.into(), start_ms: 0, end_ms: 0, confidence: 0.97 }).collect(),
            })
            .collect();
        let mut words = Vec::new();
        for (index, text) in sentences.iter().enumerate() {
            for said in text.split_whitespace() {
                let weak = said.chars().any(char::is_uppercase) && said.len() > 1;
                words.push(word(words.len() as i64, index as i64, &word_key(said), if weak { 0.2 } else { 0.9 }));
            }
        }
        let text = sentences.join(" ");
        home.db.save_transcript(&StoredTranscript { clip_id: id, language, text, segments, confidence: 0.9, model: "small".into() }, at).unwrap();
        let by = Scoring::new(language, ScorerKind::Pronunciada);
        home.db.save_word_scores(id, by, &words, ClipRating { rating_sum: 0.8 * words.len() as f64, rated: words.len() as u32, ..Default::default() }).unwrap();
        id
    }

    #[test]
    fn the_bookmarks_make_a_reading_of_the_persons_own_sentences() {
        let mut home = home();
        let day = 86_400_000;
        spoken(&mut home, NOON, Some("notes"), Language::English, &["We THINK about the third plan every day."]);
        // Weak, and newer; and the newest of all, where the word came out right.
        spoken(&mut home, NOON + day, Some("notes"), Language::English, &["So.", "Then I THINK we should wait a while."]);
        spoken(&mut home, NOON + 2 * day, Some("notes"), Language::English, &["Now I think it is all fine."]);
        // Too short to be read as a sentence, and one said for practice.
        spoken(&mut home, NOON + 60_000, Some("notes"), Language::English, &["The METHOD works."]);
        spoken(&mut home, NOON + day + 60_000, None, Language::English, &["Read the METHOD out loud to me."]);
        spoken(&mut home, NOON + 120_000, Some("notes"), Language::English, &["One MONTH and a third of a WINTER."]);
        let bookmark = |word: &str| crate::history::set_bookmark(&home.db, Language::English, word, true, NOON).unwrap();
        ["think", "method", "month", "winter", "never"].into_iter().for_each(bookmark);
        let read = |settings: &Settings| crate::readings::of_bookmarks(&home.db, settings, "2026-12-08").unwrap();
        assert_eq!(
            read(&Settings::default()),
            ["One MONTH and a third of a WINTER.", "Then I THINK we should wait a while."],
            "one for each word there is a sentence of, and one that has two of them once"
        );
        assert!(read(&Settings { language: Language::German, ..Settings::default() }).is_empty(), "the bookmarks of another language");

        // One word has a reading of its own, bookmarked or not: all of its sentences.
        let of_word = |word: &str, settings: &Settings| crate::readings::of_word(&home.db, word, settings).unwrap();
        assert_eq!(
            of_word("think", &Settings::default()),
            ["Then I THINK we should wait a while.", "We THINK about the third plan every day.", "Now I think it is all fine."],
            "the ones it was weak in first, the newest of them before the others"
        );
        assert!(of_word("method", &Settings::default()).is_empty(), "what was said for practice is not read again");
        assert!(of_word("never", &Settings::default()).is_empty() && of_word("think", &Settings { language: Language::German, ..Settings::default() }).is_empty());
    }

    #[test]
    fn a_reading_of_a_word_is_long_enough_to_be_scored() {
        let mut home = home();
        spoken(&mut home, NOON, Some("notes"), Language::English, &["Not this MONTH then."]);
        let read = |home: &Home| crate::readings::of_word(&home.db, "month", &Settings::default()).unwrap();
        assert!(read(&home).is_empty(), "four words have a score no accent is in");
        // The same words said twice are read once.
        spoken(&mut home, NOON + 60_000, Some("notes"), Language::English, &["Not this MONTH then."]);
        assert!(read(&home).is_empty());
        for day in 0..9 {
            spoken(&mut home, NOON + 120_000 + day, Some("notes"), Language::English, &[&format!("One MONTH is day {day}.")]);
        }
        assert_eq!(read(&home).len(), 6, "and no more of them than a minute");
    }

    #[test]
    fn a_stretch_is_kept_as_a_clip_of_the_app_itself() {
        let home = home();
        let id = keep(&home.db, &home.paths, &tone(1.5), NOON).unwrap();
        let clip = home.db.clip(id).unwrap().unwrap();
        assert!(is_of(&clip));
        assert_eq!((clip.bundle_id.as_deref(), clip.status.as_str(), clip.duration_ms), (Some(APP), "captured", 1_500));
        assert!(home.paths.resolve(&clip.path).exists(), "with its recording");
        assert!(crate::db::SPEECH.contains(APP), "the app that speech leaves out is this one");
    }

    #[test]
    fn a_sentence_read_from_the_page_is_kept_and_read_back_as_a_stretch_is() {
        use crate::engine::{Scored, ScoredPhone, ScoredWord};
        let mut home = home();
        let heard = |text: &str, prob: f64, index: usize| ScoredWord {
            text: text.into(),
            prob,
            strict: None,
            start: 0.2 + index as f64 * 0.4,
            end: 0.5 + index as f64 * 0.4,
            omitted: false,
            stress_prob: None,
            phones: vec![ScoredPhone { ipa: "θ".into(), prob, start: 0.2, end: 0.3, distinct: None, heard: None }],
            syllables: Vec::new(),
        };
        let read = crate::reading::Read {
            sentence: 0,
            text: "I think the weather is fine.".into(),
            pcm: tone(2.8),
            scored: Scored {
                engine: "pronunciada 1.6.0".into(),
                nativeness: None,
                rating: Some(0.82),
                words: ["I", "think", "the", "weather", "is", "fine"].iter().enumerate().map(|(index, word)| heard(word, if *word == "weather" { 0.2 } else { 0.9 }, index)).collect(),
                warnings: Vec::new(),
                audio: None,
            },
            behind: 0,
            told: 6,
            ended: crate::reading::Ended::LastWord,
        };
        let by = Scoring::new(Language::English, ScorerKind::Pronunciada);
        let id = keep_read(&mut home.db, &home.paths, by, &read, NOON, NOON + 3_000).unwrap();

        let clip = home.db.clip(id).unwrap().unwrap();
        assert!(is_of(&clip), "practice, so none of it counts as speech");
        assert_eq!((clip.status.as_str(), clip.language, clip.duration_ms), ("scored", Some(Language::English), 2_800));
        let transcript = home.db.transcript(id).unwrap().unwrap();
        assert_eq!((transcript.text.as_str(), transcript.model.as_str()), ("I think the weather is fine.", READ));

        let back = said(&home.db, by, Since::one(NOON), &Settings::default()).unwrap();
        assert_eq!(back.lines.len(), 1);
        let line = &back.lines[0];
        assert_eq!((line.text.as_str(), line.start_ms, line.end_ms), ("I think the weather is fine.", 0, 2_800));
        assert_eq!(line.weak, [WeakWord { at: 12, long: 7, word: "weather".into(), how: Weakness::Word }]);
        // Read from the page, so held to what a native gets who reads.
        let score = by.score(0.82, None, Manner::Aloud);
        assert!((back.session.rating().unwrap() - score).abs() < 1e-9);
        assert!((line.rating.unwrap() - score).abs() < 1e-9, "the sentence's own score, to set beside it");
        assert_eq!((back.session.words, back.session.weak), (6, 1), "in practice every word counts, those of grammar too");
        // And it goes with the retention as any clip does: the rows are the clip's.
        assert_eq!(home.db.scored_words_in(by, id).unwrap().len(), 6);
    }

    #[test]
    fn what_was_said_is_read_back_with_its_weak_words_marked() {
        let mut home = home();
        spoken(&mut home, NOON - 60_000, None, Language::English, &["an earlier session"]);
        let id = spoken(&mut home, NOON, None, Language::English, &["I THINK it is three o'clock.", "The WEATHER, they say, is fine."]);
        // Speech of another app, and a stretch heard as another language, are none of it.
        spoken(&mut home, NOON + 1_000, Some("com.microsoft.VSCode"), Language::English, &["dictated elsewhere"]);
        spoken(&mut home, NOON + 2_000, None, Language::German, &["Ich DENKE schon"]);
        let unclear = keep(&home.db, &home.paths, &tone(1.0), NOON + 3_000).unwrap();
        home.db.set_clip_status(unclear, "dropped", Some("transcript not certain enough")).unwrap();

        let said = said(&home.db, FIRST, Since::one(NOON), &Settings::default()).unwrap();
        let lines: Vec<(&str, Vec<&str>)> = said
            .lines
            .iter()
            .map(|line| (line.text.as_str(), line.weak.iter().map(|weak| &line.text[weak.at..weak.at + weak.long]).collect()))
            .collect();
        // Everything kept is read back, each stretch whole, however the transcriber cut it.
        assert_eq!(
            lines,
            [("an earlier session", vec![]), ("I THINK it is three o'clock. The WEATHER, they say, is fine.", vec!["THINK", "WEATHER"])]
        );
        let line = &said.lines[1];
        assert_eq!((line.clip_id, line.said_at, line.start_ms, line.end_ms), (id, NOON, 0, 3_800));
        // A weak word is named as it is scored: that is the word its page is of.
        assert_eq!(line.weak.iter().map(|weak| weak.word.as_str()).collect::<Vec<_>>(), ["think", "weather"]);
        // The numbers are of what was said from the moment asked for, and not of the log.
        let session = said.session;
        let score = FIRST.score(0.8, None, Manner::Talking);
        assert!((session.rating().unwrap() - score).abs() < 1e-9);
        assert_eq!((session.rated, session.weak, session.unclear), (12, 2, 1));
        assert_eq!(session.words, 5, "said freely, so the words of content count, as in all speech");
        assert_eq!(said.day, session, "a session that is all there is of its day");
        assert_eq!(said.minutes, [Minute { at: NOON, rating_sum: session.rating_sum, rated: 12 }]);
        // A line has its own rating, counted into those numbers or not.
        assert!((line.rating.unwrap() - score).abs() < 1e-9);
        assert!(said.lines[0].rating.is_some());
    }

    #[test]
    fn a_rating_is_cut_into_the_minutes_something_was_said_in() {
        let mut home = home();
        spoken(&mut home, NOON - 5_000, None, Language::English, &["said before the moment asked for"]);
        spoken(&mut home, NOON, None, Language::English, &["one two"]);
        spoken(&mut home, NOON + 59_000, None, Language::English, &["three"]);
        spoken(&mut home, NOON + 61_000, None, Language::English, &["four five six"]);
        // Half an hour on, another reading: its minute begins with it.
        spoken(&mut home, NOON + 30 * MINUTE_MS, None, Language::English, &["seven"]);
        // Speech elsewhere is in no minute of practice.
        spoken(&mut home, NOON + 30 * MINUTE_MS + 1_000, Some("com.microsoft.VSCode"), Language::English, &["dictated elsewhere"]);

        let said = said(&home.db, FIRST, Since::one(NOON), &Settings::default()).unwrap();
        let minutes: Vec<(UnixMillis, u32)> = said.minutes.iter().map(|minute| (minute.at, minute.rated)).collect();
        assert_eq!(minutes, [(NOON, 3), (NOON + 61_000, 3), (NOON + 30 * MINUTE_MS, 1)]);
        assert!(said.minutes.iter().all(|minute| (minute.rating().unwrap() - FIRST.score(0.8, None, Manner::Talking)).abs() < 1e-9));
        assert_eq!(said.minutes.iter().map(|minute| minute.rated).sum::<u32>(), said.day.rated);
        assert_eq!(said.lines.len(), 5, "the log is of everything kept");
        // The day's last session has numbers of its own, and the day keeps all of it.
        let last = super::said(&home.db, FIRST, Since { session: NOON + 30 * MINUTE_MS, day: NOON }, &Settings::default()).unwrap();
        assert_eq!((last.session.rated, last.day.rated, last.minutes.len()), (1, 7, 3));
    }

    #[test]
    fn a_session_is_found_by_a_search_and_is_no_part_of_how_a_person_speaks() {
        let mut home = home();
        spoken(&mut home, NOON, Some("com.microsoft.VSCode"), Language::English, &["I think so"]);
        spoken(&mut home, NOON + 60_000, None, Language::English, &["I THINK it is the WEATHER"]);
        let date = crate::paths::local_date(NOON);

        // Speech: the dictation alone.
        let words = home.db.scored_words(FIRST, &date, &date).unwrap();
        assert_eq!(words.iter().map(|word| word.word.as_str()).collect::<Vec<_>>(), ["i", "think", "so"]);
        assert_eq!(home.db.sources(Language::English, &date, &date).unwrap(), [(Some("com.microsoft.VSCode".to_owned()), 1, 1_000)]);
        crate::history::record_rating(&home.db, &date, FIRST).unwrap();
        let hours = crate::history::hours(&home.db, FIRST, &date).unwrap();
        assert_eq!(hours.iter().map(|hour| hour.score_words).sum::<u32>(), 3);
        let report = report::load(&home.db, &date, &Settings::default()).unwrap();
        assert!(report.focus.iter().all(|word| word.word != "weather"));

        // A search looks through all that is kept.
        let found = search::search(&home.db, FIRST, "weather", 10).unwrap();
        assert_eq!(found.words.iter().map(|word| word.word.as_str()).collect::<Vec<_>>(), ["weather"]);
        assert_eq!(found.sentences.iter().map(|sentence| sentence.bundle_id.as_deref()).collect::<Vec<_>>(), [Some(APP)]);
    }

    #[test]
    fn a_day_of_practice_alone_is_no_day_of_speech() {
        let mut home = home();
        spoken(&mut home, NOON, None, Language::English, &["I THINK so"]);
        let date = crate::paths::local_date(NOON);
        assert!(home.db.scored_dates(FIRST).unwrap().is_empty());
        assert!(!home.db.has_scores(FIRST, &date).unwrap());
        assert_eq!(home.db.sources_from(Language::English, &date, &date).unwrap(), None);
        assert!(crate::history::hours(&home.db, FIRST, &date).unwrap().is_empty());
    }

    #[test]
    fn a_log_is_read_by_the_sittings_it_was_said_in() {
        let line = |minute: i64, text: &str, read: bool, rating: Option<f64>, rated| Line {
            clip_id: minute,
            said_at: NOON + minute * MINUTE_MS,
            text: text.into(),
            read,
            start_ms: 0,
            end_ms: 900,
            weak: Vec::new(),
            rating,
            rated,
        };
        let told = |lines: &[Line]| sittings(lines, Language::English).iter().map(|sitting| (sitting.title, sitting.lines.len())).collect::<Vec<_>>();
        // Speech goes by its pauses.
        let lines = [line(0, "So.", false, Some(0.9), 1), line(9, "So.", false, Some(0.6), 2), line(30, "Now.", false, None, 0), line(31, "So.", false, Some(0.8), 5)];
        assert_eq!(told(&lines), [(None, 2), (None, 2)]);
        // Every line weighs what it has of words, as in the rating of a session.
        assert!((rating_of(&lines[..2]).unwrap() - 0.7).abs() < 1e-9);
        assert_eq!((rating_of(&lines[2..]), rating_of(&lines[2..3])), (Some(0.8), None));

        // A text goes by its name, and begins again where it is begun again.
        let readings = crate::readings::of(Language::English);
        let (first, second) = (crate::reading::sentences(readings[0].text), crate::reading::sentences(readings[1].text));
        let read = |minute, text: &String| line(minute, text, true, None, 0);
        let lines = [read(0, &first[0]), read(0, &first[2]), read(1, &first[0]), read(1, &first[1]), read(2, &second[0]), line(3, "And that is it.", false, None, 0)];
        assert_eq!(told(&lines), [(Some(readings[0].title), 2), (Some(readings[0].title), 2), (Some(readings[1].title), 1), (None, 1)]);
        // The same words said without the text on the page are speech.
        assert_eq!(told(&[line(0, &first[0], false, None, 0)]), [(None, 1)]);
        // A text of one's own has no name; it is begun again where a sentence comes back.
        let own = |minute, text: &str| line(minute, text, true, None, 0);
        assert_eq!(told(&[own(0, "Mine."), own(0, "All of it."), own(1, "Mine."), own(1, "All of it.")]), [(None, 2), (None, 2)]);
        assert!(told(&[]).is_empty());
    }
}
