//! A practice try: record a word, score it at once.
//!
//! The person starts it, so this is the one time the microphone is opened by the app's own
//! choice and the one time the scoring engine runs during the day. The recording is scored
//! and then kept only in memory, to be heard back, until the next try or the window closes.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use sov_core::audio::resample::Resampler;
use sov_core::audio::vad::{EnergyVad, SpeechDetector, trim};
use sov_core::audio::{self, CLIP_RATE, ms_to_samples};
use sov_core::db::PracticeAttempt;
use sov_core::engine::{Launch, Scored, Scorer, Sidecar};
use sov_core::paths::local_date;
use sov_core::report::ACCEPT;
use sov_core::{DataPaths, Db, engine, now_ms};
use sov_platform::AudioCapture;
use sov_platform::cpal_capture::CpalCapture;

/// A word is over long before this.
const LONGEST: Duration = Duration::from_secs(6);
const POLL: Duration = Duration::from_millis(40);

/// The engine process of the practice, shared with the window so that closing it ends the
/// process.
pub type SharedEngine = Arc<Mutex<Option<Sidecar>>>;

/// A try is clean from here up, with every sound in place.
///
/// The bar of the nightly run ([`ACCEPT`]) asks whether a listener would take the word at
/// all, and that is too little to practise against: with it, "directly" and "tirectory"
/// passed as "directory" (0.66 and 0.60), and so did every careless try of the first person
/// to use this (0.61 to 0.77, next to 0.97 for a careful one). Said right in the Mac's own
/// voices the word scored 0.82 to 0.95. The price of the higher bar: about one right word in
/// seven of the Mac's best voice lands under it, and is asked for once more.
pub const CLEAN: f64 = 0.8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grade {
    /// [`CLEAN`] or better, and no sound under the bar.
    Clean,
    /// A listener would take it, and would hear that something is off.
    Close,
    /// A listener would not take it for the word.
    NotYet,
}

/// One sound of the word as it came out in a try.
#[derive(Debug, Clone, PartialEq)]
pub struct TriedSound {
    pub ipa: String,
    /// The one to work on: under the bar, or the lowest of a try that was not clean.
    pub weak: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Attempt {
    /// The probability that a listener would accept the word.
    pub score: f64,
    pub grade: Grade,
    /// The word's sounds, in order.
    pub sounds: Vec<TriedSound>,
    /// The score of the try before this one, on any day still remembered.
    pub previous: Option<f64>,
    /// What was said, 16 kHz, silence cut: to hear it back.
    pub pcm: Vec<f32>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Scored(Attempt),
    NothingHeard,
    Failed(String),
}

/// A try that is being recorded. Dropping it, or [`Recording::stop`], ends the recording;
/// the outcome still arrives.
pub struct Recording {
    stop: Arc<AtomicBool>,
}

impl Recording {
    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Starts recording `word` from `device`. `done` gets the outcome on the recording's thread.
pub fn start(
    word: String,
    device: Option<String>,
    paths: DataPaths,
    engines: engine::EnginePaths,
    launch: Launch,
    shared: SharedEngine,
    done: impl FnOnce(Outcome) + Send + 'static,
) -> Recording {
    let stop = Arc::new(AtomicBool::new(false));
    let asked = stop.clone();
    let spawned = std::thread::Builder::new().name("practice".into()).spawn(move || {
        let outcome = match record(device.as_deref(), &asked) {
            Ok(Some(pcm)) => judge(&word, pcm, &paths, &engines, &launch, &shared),
            Ok(None) => Outcome::NothingHeard,
            Err(why) => Outcome::Failed(why),
        };
        done(outcome);
    });
    if let Err(err) = spawned {
        tracing::warn!("the practice thread did not start: {err}");
    }
    Recording { stop }
}

/// Records until the word is over, the person stops it, or [`LONGEST`]. `None`: no speech.
fn record(device: Option<&str>, stop: &AtomicBool) -> Result<Option<Vec<f32>>, String> {
    let mut capture = CpalCapture::new();
    let format = capture.start(device).map_err(|err| err.to_string())?;
    let mut listening = Listening::new(format.sample_rate);
    let mut resampler = Resampler::new(format.sample_rate, CLIP_RATE);
    let (mut raw, mut pcm) = (Vec::new(), Vec::new());
    let began = Instant::now();
    while !stop.load(Ordering::SeqCst) && !listening.finished() && began.elapsed() < LONGEST {
        std::thread::sleep(POLL);
        raw.clear();
        capture.drain(&mut raw);
        listening.feed(&raw);
        resampler.process(&raw, &mut pcm);
    }
    capture.stop();
    raw.clear();
    capture.drain(&mut raw);
    resampler.process(&raw, &mut pcm);
    resampler.finish(&mut pcm);
    if let Some(problem) = capture.take_error() {
        return Err(problem);
    }
    let speech = EnergyVad::default().speech_ranges(&pcm);
    Ok(trim(&pcm, &speech, ms_to_samples(200), ms_to_samples(300)).map(|trimmed| trimmed.pcm))
}

fn judge(
    word: &str,
    pcm: Vec<f32>,
    paths: &DataPaths,
    engines: &engine::EnginePaths,
    launch: &Launch,
    shared: &SharedEngine,
) -> Outcome {
    let text = |err: sov_core::Error| Outcome::Failed(err.to_string());
    let dir = paths.work_dir().join(format!("practice-{}", std::process::id()));
    if let Err(err) = std::fs::create_dir_all(&dir) {
        return Outcome::Failed(format!("{}: {err}", dir.display()));
    }
    let wav = dir.join("speech.wav");
    if let Err(err) = audio::wav::write_private(&wav, &pcm) {
        return text(err);
    }
    let scored = {
        let mut engine = shared.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let started = match engine.as_mut() {
            Some(sidecar) => Ok(sidecar),
            None => Sidecar::start(engines, launch).map(|sidecar| engine.insert(sidecar)),
        };
        let scored = started.and_then(|sidecar| sidecar.score(&wav, word));
        if matches!(scored, Err(sov_core::Error::EngineDown(_))) {
            *engine = None;
        }
        scored
    };
    let _ = std::fs::remove_file(&wav);
    let _ = std::fs::remove_dir(&dir);
    let scored = match scored {
        Ok(scored) => scored,
        Err(err) => return text(err),
    };
    let Some((score, grade, sounds)) = grade(&scored) else {
        return Outcome::NothingHeard;
    };
    let previous = remember(word, score, paths);
    Outcome::Scored(Attempt { score, grade, sounds, previous, pcm })
}

/// The score, the grade and the sounds of a try. `None`: the engine did not find the word
/// in the recording.
pub fn grade(scored: &Scored) -> Option<(f64, Grade, Vec<TriedSound>)> {
    if scored.words.iter().any(|word| word.omitted) {
        return None;
    }
    // One word was asked for; a word the engine cut in two is judged by its weakest part.
    let score = scored.words.iter().map(|word| word.prob).min_by(f64::total_cmp)?;
    let phones: Vec<_> = scored.words.iter().flat_map(|word| &word.phones).collect();
    // A near twin of a sound passes the first question and not the second: "sink" for "think".
    let mut sounds: Vec<TriedSound> = phones
        .iter()
        .map(|phone| TriedSound {
            ipa: phone.ipa.clone(),
            weak: phone.prob < ACCEPT || phone.distinct.is_some_and(|distinct| distinct < ACCEPT),
        })
        .collect();
    let in_place = !sounds.iter().any(|sound| sound.weak);
    let grade = match score {
        score if score < ACCEPT => Grade::NotYet,
        score if score >= CLEAN && in_place => Grade::Clean,
        _ => Grade::Close,
    };
    // A try that is not clean always says where to look: with no sound under the bar, at
    // the lowest one.
    if grade != Grade::Clean && in_place {
        let lowest = phones.iter().enumerate().min_by(|a, b| a.1.prob.total_cmp(&b.1.prob));
        if let Some((index, _)) = lowest {
            sounds[index].weak = true;
        }
    }
    Some((score, grade, sounds))
}

/// Notes the try (the word and its score, never the sound), with a connection of this
/// thread's own, and gives the score of the try before it.
fn remember(word: &str, score: f64, paths: &DataPaths) -> Option<f64> {
    let now = now_ms();
    let noted = Db::open(&paths.db()).and_then(|db| {
        let previous = db.last_practice_attempt(word, engine::SCORER)?.map(|attempt| attempt.score);
        db.insert_practice_attempt(&PracticeAttempt {
            date: local_date(now),
            word: word.to_owned(),
            engine: engine::SCORER.to_owned(),
            score,
            previous_score: previous,
            attempted_at: now,
        })?;
        Ok(previous)
    });
    noted.unwrap_or_else(|err| {
        tracing::warn!("a practice try could not be noted: {err}");
        None
    })
}

/// Hears when a word is over: speech, then most of a second without it.
pub struct Listening {
    frame: usize,
    pending: Vec<f32>,
    /// The quietest frame so far: the room.
    floor: f32,
    heard_ms: u32,
    quiet_ms: u32,
}

const FRAME_MS: u32 = 20;
const ENOUGH_SPEECH_MS: u32 = 160;
const SILENCE_AFTER_MS: u32 = 800;

impl Listening {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            frame: (sample_rate * FRAME_MS / 1000).max(1) as usize,
            pending: Vec::new(),
            floor: f32::MAX,
            heard_ms: 0,
            quiet_ms: 0,
        }
    }

    pub fn feed(&mut self, samples: &[f32]) {
        self.pending.extend_from_slice(samples);
        let whole = self.pending.len() / self.frame * self.frame;
        for frame in self.pending[..whole].chunks_exact(self.frame) {
            let level = (frame.iter().map(|s| s * s).sum::<f32>() / frame.len() as f32).sqrt();
            self.floor = self.floor.min(level);
            // Speech is well above the room, and above what any microphone hums at.
            if level > (self.floor * 4.0).max(0.004) {
                self.heard_ms += FRAME_MS;
                self.quiet_ms = 0;
            } else if self.heard_ms > 0 {
                self.quiet_ms += FRAME_MS;
            }
        }
        self.pending.drain(..whole);
    }

    pub fn finished(&self) -> bool {
        self.heard_ms >= ENOUGH_SPEECH_MS && self.quiet_ms >= SILENCE_AFTER_MS
    }
}

#[cfg(test)]
mod tests {
    use sov_core::engine::{ScoredPhone, ScoredWord};

    use super::*;

    /// A try of one word: its score, and each sound with its two probabilities.
    fn tried(prob: f64, phones: &[(&str, f64, Option<f64>)]) -> Scored {
        let phones = phones
            .iter()
            .map(|(ipa, prob, distinct)| ScoredPhone { ipa: (*ipa).into(), prob: *prob, start: 0.0, end: 0.0, distinct: *distinct })
            .collect();
        let word =
            ScoredWord { text: "word".into(), prob, start: 0.0, end: 0.5, omitted: false, stress_prob: None, phones, syllables: vec![] };
        Scored { engine: "test".into(), prob, words: vec![word], warnings: vec![], audio: None }
    }

    fn weak(sounds: &[TriedSound]) -> Vec<&str> {
        sounds.iter().filter(|sound| sound.weak).map(|sound| sound.ipa.as_str()).collect()
    }

    #[test]
    fn a_careful_try_is_clean_and_a_careless_one_is_only_close() {
        // The scores of the engine for "directory" said right, and said as "tirectory".
        let right = tried(0.95, &[("d", 0.61, Some(0.95)), ("ɜ˞", 0.97, None), ("k", 0.98, Some(1.0))]);
        let (score, grade_of, sounds) = grade(&right).unwrap();
        assert_eq!((score, grade_of), (0.95, Grade::Clean));
        assert!(weak(&sounds).is_empty());

        let off = tried(0.60, &[("d", 0.26, Some(0.82)), ("ɜ˞", 0.37, None), ("k", 0.94, Some(1.0))]);
        let (_, grade_of, sounds) = grade(&off).unwrap();
        assert_eq!(grade_of, Grade::Close, "the nightly bar would have let it pass");
        assert_eq!(weak(&sounds), ["d", "ɜ˞"]);
    }

    #[test]
    fn a_try_under_the_clean_bar_with_no_sound_under_its_own_names_the_lowest_sound() {
        let (_, grade_of, sounds) = grade(&tried(0.72, &[("d", 0.71, Some(0.9)), ("ɜ˞", 0.58, None), ("i", 0.9, None)])).unwrap();
        assert_eq!(grade_of, Grade::Close);
        assert_eq!(weak(&sounds), ["ɜ˞"]);
    }

    #[test]
    fn a_near_twin_is_not_clean_however_high_the_word_scores() {
        // "sink" for "think": the word passes, the th did not come out as itself.
        let (_, grade_of, sounds) = grade(&tried(0.89, &[("θ", 0.7, Some(0.03)), ("ɪ", 0.9, None), ("k", 0.9, Some(1.0))])).unwrap();
        assert_eq!(grade_of, Grade::Close);
        assert_eq!(weak(&sounds), ["θ"]);
    }

    #[test]
    fn a_word_a_listener_would_not_take_is_not_yet_and_a_word_not_found_is_no_try() {
        let (_, grade_of, _) = grade(&tried(0.15, &[("d", 0.42, Some(0.8)), ("ɜ˞", 0.25, None)])).unwrap();
        assert_eq!(grade_of, Grade::NotYet);

        let mut missing = tried(0.0, &[("d", 0.1, None)]);
        missing.words[0].omitted = true;
        assert_eq!(grade(&missing), None);
        assert_eq!(grade(&Scored { engine: "test".into(), prob: 0.0, words: vec![], warnings: vec![], audio: None }), None);
    }

    fn tone(ms: u32, level: f32) -> Vec<f32> {
        (0..48 * ms).map(|i| (i as f32 * 0.2).sin() * level).collect()
    }

    #[test]
    fn a_word_is_over_after_speech_and_then_silence() {
        let mut listening = Listening::new(48_000);
        listening.feed(&tone(300, 0.001));
        assert!(!listening.finished(), "the room alone never ends it");
        listening.feed(&tone(400, 0.2));
        assert!(!listening.finished(), "nor does the word while it lasts");
        listening.feed(&tone(700, 0.001));
        assert!(!listening.finished(), "nor a pause inside it");
        listening.feed(&tone(200, 0.001));
        assert!(listening.finished());
    }

    #[test]
    fn a_click_is_not_a_word_and_silence_is_never_one() {
        let mut listening = Listening::new(16_000);
        listening.feed(&vec![0.0; 16_000 * 3]);
        assert!(!listening.finished());

        let mut listening = Listening::new(48_000);
        listening.feed(&tone(200, 0.001));
        listening.feed(&tone(40, 0.3));
        listening.feed(&tone(2_000, 0.001));
        assert!(!listening.finished());
    }

    #[test]
    fn samples_may_arrive_in_pieces_of_any_size() {
        let mut whole = Listening::new(48_000);
        let mut pieces = Listening::new(48_000);
        let audio = [tone(200, 0.001), tone(300, 0.2), tone(900, 0.001)].concat();
        whole.feed(&audio);
        for piece in audio.chunks(777) {
            pieces.feed(piece);
        }
        assert!(whole.finished() && pieces.finished());
    }
}
