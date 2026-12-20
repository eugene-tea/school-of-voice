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

use serde::Serialize;

use crate::audio::{opus_ogg, samples_to_ms};
use crate::db::WordRow;
use crate::nightly::word_key;
use crate::{Clip, DataPaths, Db, IoContext, NewClip, Result, Scoring, Settings, UnixMillis, report};

/// The app a session's clips are of: this one, by its bundle ID.
pub const APP: &str = "dev.eugene.schoolofvoice";

/// What a session's clips name as what opened the microphone.
const TRIGGER: &str = "practice";

/// Whether a clip was said into the Practice page.
pub fn is_of(clip: &Clip) -> bool {
    clip.bundle_id.as_deref() == Some(APP)
}

/// Keeps a stretch of a session (`pcm`, 16 kHz, begun at `started_at`) as a clip, and
/// gives the clip.
pub fn keep(db: &Db, paths: &DataPaths, pcm: &[f32], started_at: UnixMillis) -> Result<i64> {
    let rel = DataPaths::clip_rel_path(started_at);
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

/// A stretch of a session, what was said between two pauses, as the transcriber wrote it
/// down. The transcriber cuts a stretch into segments wherever a line of its own ends, in
/// the middle of a sentence as often as not: a stretch is read back whole.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Line {
    pub clip_id: i64,
    pub text: String,
    /// What was said, in its clip, to play.
    pub start_ms: i64,
    pub end_ms: i64,
    /// The words of it that came out weak, by the bar the nights use: where each is in
    /// `text`, as a place and a length in bytes.
    pub weak: Vec<(usize, usize)>,
}

/// What was said in a session so far.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct Said {
    /// Its stretches, in the order said.
    pub lines: Vec<Line>,
    /// How it was said: the engine's ratings of its clips, as their sum over `rated` words.
    pub rating_sum: f64,
    pub rated: u32,
    /// The words that count as evidence, and how many of them came out weak.
    pub words: u32,
    pub weak: u32,
    /// The stretches that were left out: too unclear to write down or to judge.
    pub unclear: u32,
}

impl Said {
    /// The engine's rating of the session, 0 to 1. `None`: nothing of it is rated.
    pub fn rating(&self) -> Option<f64> {
        (self.rated > 0).then(|| self.rating_sum / f64::from(self.rated))
    }
}

/// What was said into the Practice page from `since` on, in the language and by the engine
/// of `by`: a stretch heard as another language is none of it.
pub fn said(db: &Db, by: Scoring, since: UnixMillis, settings: &Settings) -> Result<Said> {
    let mut said = Said::default();
    for clip in db.clips_of_app_since(APP, since)? {
        if clip.status == "dropped" {
            said.unclear += 1;
            continue;
        }
        if clip.language != Some(by.language) {
            continue;
        }
        let Some(transcript) = db.transcript(clip.id)? else { continue };
        let rows = db.scored_words_in(by, clip.id)?;
        if let Some((sum, words)) = db.clip_rating(clip.id, by)? {
            said.rating_sum += sum;
            said.rated += words;
        }
        for row in rows.iter().filter(|row| report::counts(row, by.language, settings)) {
            said.words += 1;
            said.weak += u32::from(report::is_weak(row));
        }
        let mut line = Line { clip_id: clip.id, text: String::new(), start_ms: 0, end_ms: 0, weak: Vec::new() };
        for (index, segment) in transcript.segments.iter().enumerate() {
            let text = segment.text.trim();
            let all: Vec<&WordRow> = rows.iter().filter(|row| row.segment == index as i64).collect();
            let weak: Vec<&WordRow> =
                all.iter().copied().filter(|row| report::counts(row, by.language, settings) && report::is_weak(row)).collect();
            if line.text.is_empty() {
                line.start_ms = segment.start_ms;
            } else {
                line.text.push(' ');
            }
            let from = line.text.len();
            line.weak.extend(places(text, &all, &weak).into_iter().map(|(at, long)| (from + at, long)));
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
fn written(text: &str) -> Vec<((usize, usize), String)> {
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

/// Where the `weak` ones of a sentence's scored words (`all`, in the order said) are in
/// its `text`. The two run in step; where the engine cut the text into words otherwise
/// than it is written (a number read out), a scored word is looked for a few written words
/// on, and one that is not found marks nothing.
fn places(text: &str, all: &[&WordRow], weak: &[&WordRow]) -> Vec<(usize, usize)> {
    let written = written(text);
    let mut next = 0;
    let mut marks = Vec::new();
    for row in all {
        let Some(found) = (next..written.len().min(next + 4)).find(|&at| written[at].1 == row.word) else { continue };
        next = found + 1;
        if weak.iter().any(|weak| weak.position == row.position) {
            marks.push(written[found].0);
        }
    }
    marks
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{NewWordScore, StoredPhone, StoredSegment, StoredTranscript, StoredWord};
    use crate::engine::ScorerKind;
    use crate::{Language, search};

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
        home.db.save_word_scores(id, by, &words, 0.8 * words.len() as f64, words.len() as u32).unwrap();
        id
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
    fn what_was_said_is_read_back_with_its_weak_words_marked() {
        let mut home = home();
        spoken(&mut home, NOON - 60_000, None, Language::English, &["an earlier session"]);
        let id = spoken(&mut home, NOON, None, Language::English, &["I THINK it is three o'clock.", "The WEATHER, they say, is fine."]);
        // Speech of another app, and a stretch heard as another language, are none of it.
        spoken(&mut home, NOON + 1_000, Some("com.microsoft.VSCode"), Language::English, &["dictated elsewhere"]);
        spoken(&mut home, NOON + 2_000, None, Language::German, &["Ich DENKE schon"]);
        let unclear = keep(&home.db, &home.paths, &tone(1.0), NOON + 3_000).unwrap();
        home.db.set_clip_status(unclear, "dropped", Some("transcript not certain enough")).unwrap();

        let said = said(&home.db, FIRST, NOON, &Settings::default()).unwrap();
        let lines: Vec<(&str, Vec<&str>)> =
            said.lines.iter().map(|line| (line.text.as_str(), line.weak.iter().map(|(at, long)| &line.text[*at..at + long]).collect())).collect();
        // A stretch is read back whole, however the transcriber cut it.
        assert_eq!(lines, [("I THINK it is three o'clock. The WEATHER, they say, is fine.", vec!["THINK", "WEATHER"])]);
        assert_eq!((said.lines[0].clip_id, said.lines[0].start_ms, said.lines[0].end_ms), (id, 0, 3_800));
        assert!((said.rating().unwrap() - 0.8).abs() < 1e-9);
        assert_eq!(said.weak, 2);
        assert!(said.words >= 2 && said.words < 12, "the small words of grammar are no evidence: {}", said.words);
        assert_eq!(said.unclear, 1);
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
}
