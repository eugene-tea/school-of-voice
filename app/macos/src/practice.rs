//! A practice try: record a word, or a line of the person's own speech with the word in
//! it, and score it at once.
//!
//! The person starts it, so this is the one time the microphone is opened by the app's own
//! choice and the one time the scoring engine runs during the day. The recording is scored
//! and then kept only in memory, to be heard back, until the next try or the window closes.
//! A line is practice as a word alone is: it says how the word came out this once, said on
//! purpose, and counts for nothing in the speech the nights score.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use sov_core::audio::resample::Resampler;
use sov_core::audio::vad::{EnergyVad, SpeechDetector, trim};
use sov_core::audio::{self, CLIP_RATE, ms_to_samples};
use sov_core::db::PracticeAttempt;
use sov_core::engine::{Launch, Scored, ScoredWord, Scorer, ScorerKind, Sidecar, Weakness};
use sov_core::paths::local_date;
use sov_core::nightly::word_key;
use sov_core::report::ACCEPT;
use sov_core::scale::{self, Manner};
use sov_core::{DataPaths, Db, Language, Scoring, engine, now_ms};
use sov_platform::AudioCapture;
use sov_platform::cpal_capture::CpalCapture;

const POLL: Duration = Duration::from_millis(40);

/// How long a try is listened to: at the longest, and how much silence after speech ends it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Pace {
    longest: Duration,
    silence_ms: u32,
}

/// A word is over long before six seconds, and has no pause in it.
const WORD_PACE: Pace = Pace { longest: Duration::from_secs(6), silence_ms: 800 };

/// A line has pauses in it, between its parts and for breath, and takes as long as it has
/// words: room for a slow reading of each, and never more than half a minute.
fn line_pace(text: &str) -> Pace {
    let words = text.split_whitespace().count() as u64;
    Pace { longest: Duration::from_secs((6 + words).min(30)), silence_ms: 1_500 }
}

/// What a try is of: the page's word, alone or in a line of the person's own speech.
#[derive(Debug, Clone, PartialEq)]
pub struct Asked {
    pub word: String,
    /// The line it is said in; `None`: the word alone.
    pub line: Option<Line>,
}

/// A line to say again: a sentence the person said, or the part of it around the word.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub text: String,
    /// Where the page's word is in `text`, in UTF-16 units: a place and a length.
    pub mark: Option<(usize, usize)>,
    /// The sentence of the page it is of: its clip, and when in the clip the word was said.
    pub clip_id: i64,
    pub at_ms: i64,
    /// Whether the word came out weak there, in speech.
    pub was_weak: bool,
}

impl Asked {
    pub fn word(word: &str) -> Self {
        Self { word: word.to_owned(), line: None }
    }
}

/// A word of a line as it is written: where it is, in UTF-16 units (a place and a
/// length), and the word in lower case.
pub type Written = ((usize, usize), String);

/// How the page's word came out in a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// A listener would take it.
    Right,
    /// Something to work on, by the bar the nights use, and how far off it was.
    Weak(Weakness),
    /// The engine did not find it in what was said.
    Missed,
}

/// A line as it came out in a try. The engine rates the line as a whole and gives each
/// word a verdict: the page's word has its own here, and the other words of content that
/// came out weak are marked.
#[derive(Debug, Clone, PartialEq)]
pub struct LineTry {
    pub scorer: ScorerKind,
    /// The language it was judged in, whose sounds `off` are.
    pub language: Language,
    pub word: String,
    pub text: String,
    /// Where the page's word is in `text`, in UTF-16 units, and how it came out.
    pub mark: Option<(usize, usize)>,
    pub verdict: Verdict,
    /// What was off in it, where it came out weak ([`sov_core::report::off_in`]).
    pub off: Vec<String>,
    /// Whether the word came out weak in this line in speech: what the try stands against.
    pub was_weak: bool,
    /// The other words that came out weak.
    pub weak: Vec<WeakOther>,
    /// Why the engine doubts its own answer about this recording, when it does.
    pub doubt: Option<String>,
    /// What was said, 16 kHz, silence cut: to hear it back.
    pub pcm: Vec<f32>,
}

/// Another word of a line that came out weak.
#[derive(Debug, Clone, PartialEq)]
pub struct WeakOther {
    pub written: Written,
    pub how: Weakness,
    /// What was off in it, as of the page's word.
    pub off: Vec<String>,
}

/// How the words of a line came out: the page's word, with what was off in it, and the
/// others that came out weak.
#[derive(Debug, Clone, PartialEq)]
pub struct LineVerdicts {
    pub verdict: Verdict,
    pub off: Vec<String>,
    pub weak: Vec<WeakOther>,
}

/// The engine process of the practice, shared with the window so that closing it ends the
/// process.
pub type SharedEngine = Arc<Mutex<Option<Sidecar>>>;

/// How long the engines stay in memory after the last try or session: long enough to think
/// and say it again, and no longer, because the transcriber alone takes near four gigabytes.
pub const ENGINES_KEPT: Duration = Duration::from_secs(5 * 60);

/// The waits for the engines to be let go, one after each time they were used. Only the
/// one that began last counts, and nobody looks at a clock meanwhile.
#[derive(Debug, Default)]
pub struct Waits(u64);

impl Waits {
    /// The engines have done what they were asked for: a wait begins, and this is which.
    pub fn begin(&mut self) -> u64 {
        self.0 += 1;
        self.0
    }

    /// Whether the engines go now that `wait` is over. While they are in use they stay: a
    /// wait of its own begins after that.
    pub fn ends(&self, wait: u64, in_use: bool) -> bool {
        wait == self.0 && !in_use
    }
}

/// How a try is judged.
///
/// An engine gives two kinds of number. Its probabilities are verdicts: would a listener
/// take this word, this sound? They sit near 1 for anything a listener would take, an
/// accent included, so they say "not yet" and little else. Its rating is the grade: how
/// accurately the recording was said, on the scale of the people the engine learned from.
/// The app's score is made of it ([`sov_core::scale`]), and a try is clean from where a
/// score is good ([`scale::GOOD`]) with every sound in place.
///
/// The number itself is not shown. A word alone is too short to tell an accent by, and what is
/// left tells nobody apart: of 4657 words of the Speech Accent Archive, each by itself, the
/// middle one of 110 natives is at 96 and of 80 Russians at 95, and the second engine does no
/// better (97 and 95; 2026-12-26). What can be said of one word is whether it was the word,
/// and which sound was off. A number is for a sentence (`report_model::to_read`).
///
/// Measured on 2026-12-09 with a voice of the Mac saying 17 words right and 18 near misses
/// of them ("sink" for "think", "directly" for "directory"): the first engine called 15 of
/// the right ones clean and 3 of the near misses; the second 12 and 1. A right word is asked
/// for once more that often.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grade {
    /// A good score, and no sound under the bar.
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
    /// What the engine heard in its place, when it would not accept the sound and names
    /// one; empty when it heard none. The engine's hearing, not a fact.
    pub heard: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Attempt {
    /// The engine that judged it, and the language it judged it in.
    pub scorer: ScorerKind,
    pub language: Language,
    /// The engine's own rating of the try, 0 to 1: for a terminal, where engines are compared,
    /// and not for a person ([`Grade`]).
    pub rating: f64,
    pub grade: Grade,
    /// Why the engine doubts its own answer about this recording, when it does.
    pub doubt: Option<String>,
    /// The word's sounds, in order.
    pub sounds: Vec<TriedSound>,
    /// What was said, 16 kHz, silence cut: to hear it back.
    pub pcm: Vec<f32>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Scored(Attempt),
    /// A line was said, and this is how the word came out in it.
    Said(LineTry),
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

/// The engine a try is scored by: which one, in which language, where its environment is,
/// how it is started.
#[derive(Debug, Clone)]
pub struct Judge {
    pub scorer: ScorerKind,
    pub language: Language,
    pub engines: engine::EnginePaths,
    pub launch: Launch,
    /// Whether the try joins the word's history (a setting).
    pub history: bool,
}

impl Judge {
    /// Whose numbers a try's are.
    pub fn scoring(&self) -> Scoring {
        Scoring::new(self.language, self.scorer)
    }
}

/// Starts recording what was `asked` from `device`. `done` gets the outcome on the
/// recording's thread.
pub fn start(
    asked: Asked,
    device: Option<String>,
    paths: DataPaths,
    by: Judge,
    shared: SharedEngine,
    done: impl FnOnce(Outcome) + Send + 'static,
) -> Recording {
    let stop = Arc::new(AtomicBool::new(false));
    let stopped = stop.clone();
    let spawned = std::thread::Builder::new().name("practice".into()).spawn(move || {
        let pace = asked.line.as_ref().map_or(WORD_PACE, |line| line_pace(&line.text));
        let outcome = match (record(device.as_deref(), &stopped, pace), &asked.line) {
            (Ok(Some(pcm)), None) => judge(&asked.word, pcm, &paths, &by, &shared, true),
            (Ok(Some(pcm)), Some(line)) => judge_line(&asked.word, line, pcm, &paths, &by, &shared, true),
            (Ok(None), _) => Outcome::NothingHeard,
            (Err(why), _) => Outcome::Failed(why),
        };
        done(outcome);
    });
    if let Err(err) = spawned {
        tracing::warn!("the practice thread did not start: {err}");
    }
    Recording { stop }
}

/// Records until what is said is over, the person stops it, or `pace` runs out. `None`: no
/// speech.
fn record(device: Option<&str>, stop: &AtomicBool, pace: Pace) -> Result<Option<Vec<f32>>, String> {
    let mut capture = CpalCapture::new();
    let format = capture.start(device).map_err(|err| err.to_string())?;
    let mut listening = Listening::new(format.sample_rate, pace.silence_ms);
    let mut resampler = Resampler::new(format.sample_rate, CLIP_RATE);
    let (mut raw, mut pcm) = (Vec::new(), Vec::new());
    let began = Instant::now();
    while !stop.load(Ordering::SeqCst) && !listening.finished() && began.elapsed() < pace.longest {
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

/// Has the engine score `pcm` (16 kHz) as someone saying `text`.
/// An error says why it could not.
fn scored(text: &str, pcm: &[f32], paths: &DataPaths, by: &Judge, shared: &SharedEngine) -> Result<Scored, String> {
    let failed = |err: sov_core::Error| err.to_string();
    // A folder of this try's own: a try that was stopped is still being scored while the
    // next one is recorded, and neither may read or remove the other's recording.
    static TRIES: AtomicU64 = AtomicU64::new(0);
    let dir = paths.work_dir().join(work_folder(std::process::id(), TRIES.fetch_add(1, Ordering::Relaxed)));
    if let Err(err) = std::fs::create_dir_all(&dir) {
        return Err(format!("{}: {err}", dir.display()));
    }
    let wav = dir.join("speech.wav");
    if let Err(err) = audio::wav::write_private(&wav, pcm) {
        return Err(failed(err));
    }
    let scored = {
        let mut engine = shared.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let started = match engine.as_mut() {
            Some(sidecar) => Ok(sidecar),
            None => Sidecar::start(&by.engines, &by.launch).map(|sidecar| engine.insert(sidecar)),
        };
        let scored = started.and_then(|sidecar| sidecar.score(&wav, text, by.language, Manner::Aloud.aim()));
        if matches!(scored, Err(sov_core::Error::EngineDown(_))) {
            *engine = None;
        }
        scored
    };
    let _ = std::fs::remove_file(&wav);
    let _ = std::fs::remove_dir(&dir);
    scored.map_err(failed)
}

/// Why the engine doubts its own answer about a recording, when it does.
fn doubt_of(scored: &Scored) -> Option<String> {
    scored
        .audio
        .as_ref()
        .filter(|check| check.retry_recommended)
        .map(|check| if check.issues.is_empty() { "a poor recording".into() } else { check.issues.join(", ").replace('_', " ") })
}

/// Has `pcm` (16 kHz) scored as a try of `word`. `note`: the try is kept, to measure the
/// next one against; a recording scored from a terminal is not a try of the person's.
pub fn judge(word: &str, pcm: Vec<f32>, paths: &DataPaths, by: &Judge, shared: &SharedEngine, note: bool) -> Outcome {
    let scored = match scored(word, &pcm, paths, by, shared) {
        Ok(scored) => scored,
        Err(why) => return Outcome::Failed(why),
    };
    let Some((rating, grade, sounds)) = grade(&scored, by.scoring()) else {
        return Outcome::NothingHeard;
    };
    let doubt = doubt_of(&scored);
    if note {
        remember(word, rating, &pcm, by, paths);
    }
    Outcome::Scored(Attempt { scorer: by.scorer, language: by.language, rating, grade, doubt, sounds, pcm })
}

/// Has `pcm` (16 kHz) scored as `line` said again, for how `word` came out in it. The day
/// counts as one the word was practised on when a history is kept; nothing of the line is
/// kept, and no rating of the word: the engine rates the line, not the word. `note`: as
/// for [`judge`].
pub fn judge_line(word: &str, line: &Line, pcm: Vec<f32>, paths: &DataPaths, by: &Judge, shared: &SharedEngine, note: bool) -> Outcome {
    let scored = match scored(&line.text, &pcm, paths, by, shared) {
        Ok(scored) => scored,
        Err(why) => return Outcome::Failed(why),
    };
    let Some(LineVerdicts { verdict, off, weak }) = line_verdicts(&scored, line, by.language) else {
        return Outcome::NothingHeard;
    };
    if note && by.history && verdict != Verdict::Missed {
        // Asked again: the person may have turned the history off while the try was scored.
        let noted = Db::open(&paths.db()).and_then(|db| match db.load_settings()?.keep_history {
            true => sov_core::history::note_practice(&db, &local_date(now_ms()), by.scoring(), word),
            false => Ok(()),
        });
        if let Err(err) = noted {
            tracing::warn!("a practice try could not be noted: {err}");
        }
    }
    Outcome::Said(LineTry {
        scorer: by.scorer,
        language: by.language,
        word: word.to_owned(),
        text: line.text.clone(),
        mark: line.mark,
        verdict,
        off,
        was_weak: line.was_weak,
        weak,
        doubt: doubt_of(&scored),
        pcm,
    })
}

/// The words of `text` as they are written.
pub fn written(text: &str) -> Vec<Written> {
    let inside = |c: char| c.is_alphanumeric() || c == '\'' || c == '\u{2019}';
    let mut words = Vec::new();
    let mut start = None;
    for (at, c) in text.char_indices().chain([(text.len(), ' ')]) {
        match (start, inside(c)) {
            (None, true) => start = Some(at),
            (Some(from), false) => {
                let key = word_key(&text[from..at]);
                if !key.is_empty() {
                    words.push(((text[..from].encode_utf16().count(), text[from..at].encode_utf16().count()), key));
                }
                start = None;
            }
            _ => {}
        }
    }
    words
}

/// How the page's word came out in a line, and the other words that came out weak, those of
/// grammar too, as in a text that is read ([`Weakness::aloud`]). `None`: the engine found nothing of the line in the recording.
///
/// The engine answers word by word in the order of the text; where it cut the text into
/// words otherwise than it is written (a number, a hyphen), each of its words is given to
/// the next written word of the same letters.
pub fn line_verdicts(scored: &Scored, line: &Line, language: Language) -> Option<LineVerdicts> {
    if scored.words.iter().all(|word| word.omitted) {
        return None;
    }
    let written = written(&line.text);
    let mut said: Vec<Option<&ScoredWord>> = vec![None; written.len()];
    let verdict = |word: &ScoredWord| match word.weakness(ACCEPT, language.is_content(&word_key(&word.text))) {
        _ if word.omitted => Verdict::Missed,
        Some(how) => Verdict::Weak(how),
        None => Verdict::Right,
    };
    if scored.words.len() == written.len() {
        for (place, word) in said.iter_mut().zip(&scored.words) {
            *place = Some(word);
        }
    } else {
        let mut from = 0;
        for word in &scored.words {
            let key = word_key(&word.text);
            if let Some(at) = (from..written.len()).find(|&at| written[at].1 == key) {
                said[at] = Some(word);
                from = at + 1;
            }
        }
    }
    let target = line.mark.and_then(|mark| written.iter().position(|(place, _)| *place == mark));
    let of_the_word = target.and_then(|at| said[at]).map_or((Verdict::Missed, Vec::new()), |word| match verdict(word) {
        Verdict::Weak(how) => (Verdict::Weak(how), word.off(how)),
        other => (other, Vec::new()),
    });
    let weak = written
        .iter()
        .zip(&said)
        .enumerate()
        .filter(|(at, _)| Some(*at) != target)
        .filter_map(|(_, (written, word))| match word.map(verdict) {
            Some(Verdict::Weak(how)) => Some(WeakOther { written: written.clone(), how, off: word.map(|word| word.off(how)).unwrap_or_default() }),
            _ => None,
        })
        .collect();
    Some(LineVerdicts { verdict: of_the_word.0, off: of_the_word.1, weak })
}

/// The folder, under the work folder, that holds the recording of this process's `nth` try
/// while the engine reads it.
fn work_folder(process: u32, nth: u64) -> String {
    format!("practice-{process}-{nth}")
}

/// The engine's rating, the grade and the sounds of a try. `None`: the engine did not find the word
/// in the recording.
pub fn grade(scored: &Scored, by: Scoring) -> Option<(f64, Grade, Vec<TriedSound>)> {
    if scored.words.iter().any(|word| word.omitted) {
        return None;
    }
    // One word was asked for; a word the engine cut in two is judged by its weakest part.
    let accepted = scored.words.iter().map(|word| word.prob).min_by(f64::total_cmp)?;
    // An engine that gives no rating is shown by its verdict.
    let score = scored.rating.unwrap_or(accepted);
    let phones: Vec<_> = scored.words.iter().flat_map(|word| &word.phones).collect();
    // A near twin of a sound passes the first question and not the second: "sink" for "think".
    let mut sounds: Vec<TriedSound> = phones
        .iter()
        .map(|phone| {
            let weak = phone.prob < ACCEPT || phone.distinct.is_some_and(|distinct| distinct < ACCEPT);
            TriedSound { ipa: phone.ipa.clone(), weak, heard: phone.heard.clone().filter(|_| weak) }
        })
        .collect();
    let in_place = !sounds.iter().any(|sound| sound.weak);
    let grade = match score {
        _ if accepted < ACCEPT => Grade::NotYet,
        score if by.score(score, None, Manner::Aloud) >= scale::GOOD && in_place => Grade::Clean,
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

/// Notes the try (the word and its rating, never the sound), with a connection of this
/// thread's own. The try joins the word's day in the history when one is kept, and its
/// recording is kept when it is the best try of the word so far (`sov_core::tries`), to be
/// heard again.
fn remember(word: &str, rating: f64, pcm: &[f32], by: &Judge, paths: &DataPaths) {
    let now = now_ms();
    let engine = by.scoring();
    let noted = Db::open(&paths.db()).and_then(|db| {
        let previous = db.last_practice_attempt(word, engine)?.map(|attempt| attempt.score);
        db.insert_practice_attempt(&PracticeAttempt {
            date: local_date(now),
            word: word.to_owned(),
            scoring: engine,
            score: rating,
            previous_score: previous,
            attempted_at: now,
        })?;
        if by.history && db.load_settings()?.keep_history {
            sov_core::history::record_try(&db, &local_date(now), engine, word, rating)?;
        }
        sov_core::tries::keep_if_best(&db, paths, word, engine, rating, pcm, now)
    });
    if let Err(err) = noted {
        tracing::warn!("a practice try could not be noted: {err}");
    }
}

/// How loud the last of what the open microphone heard was, for the page to show that it
/// hears: a level as [`Listening`] measures it, kept as its bits. One microphone of the
/// app's is open at a time.
static HEARD: AtomicU32 = AtomicU32::new(0);

/// That level, 0 to 1, as an ear takes it: from a whisper to a voice raised at the
/// microphone. Nothing is measured while no microphone of the app's is open.
pub fn heard_now() -> f64 {
    let level = f64::from(f32::from_bits(HEARD.load(Ordering::Relaxed)));
    let decibels = 20.0 * level.max(1e-6).log10();
    ((decibels + 55.0) / 45.0).clamp(0.0, 1.0)
}

/// Hears when what is said is over: speech, then a while without it.
pub struct Listening {
    frame: usize,
    pending: Vec<f32>,
    /// The quietest frame so far: the room.
    floor: f32,
    heard_ms: u32,
    quiet_ms: u32,
    silence_ms: u32,
}

const FRAME_MS: u32 = 20;
const ENOUGH_SPEECH_MS: u32 = 160;

impl Listening {
    /// `silence_ms`: how long without speech, after speech, is the end.
    pub fn new(sample_rate: u32, silence_ms: u32) -> Self {
        HEARD.store(0, Ordering::Relaxed);
        Self {
            frame: (sample_rate * FRAME_MS / 1000).max(1) as usize,
            pending: Vec::new(),
            floor: f32::MAX,
            heard_ms: 0,
            quiet_ms: 0,
            silence_ms,
        }
    }

    pub fn feed(&mut self, samples: &[f32]) {
        self.pending.extend_from_slice(samples);
        let whole = self.pending.len() / self.frame * self.frame;
        // The loudest of what came: one slice of it alone is a vowel or the gap after it,
        // as it happens to fall.
        let mut loudest = 0.0f32;
        for frame in self.pending[..whole].chunks_exact(self.frame) {
            let level = (frame.iter().map(|s| s * s).sum::<f32>() / frame.len() as f32).sqrt();
            self.floor = self.floor.min(level);
            loudest = loudest.max(level);
            // Speech is well above the room, and above what any microphone hums at.
            if level > (self.floor * 4.0).max(0.004) {
                self.heard_ms += FRAME_MS;
                self.quiet_ms = 0;
            } else if self.heard_ms > 0 {
                self.quiet_ms += FRAME_MS;
            }
        }
        if whole > 0 {
            HEARD.store(loudest.to_bits(), Ordering::Relaxed);
        }
        self.pending.drain(..whole);
    }

    pub fn finished(&self) -> bool {
        self.heard_ms >= ENOUGH_SPEECH_MS && self.quiet_ms >= self.silence_ms
    }

    /// Whether speech was heard, and how long it has been quiet since.
    pub fn quiet_after_speech_ms(&self) -> Option<u32> {
        (self.heard_ms >= ENOUGH_SPEECH_MS).then_some(self.quiet_ms)
    }

    /// Listens afresh for what is said next, in the room it knows.
    pub fn again(&mut self) {
        self.heard_ms = 0;
        self.quiet_ms = 0;
    }
}

#[cfg(test)]
mod tests {
    use sov_core::engine::ScoredPhone;

    use super::*;

    use ScorerKind::{OpenPronounce, Pronunciada};

    /// A try of one word: the engine's rating of it, its verdict on the word, and each
    /// sound with its two probabilities.
    fn tried(rating: f64, prob: f64, phones: &[(&str, f64, Option<f64>)]) -> Scored {
        let phones = phones
            .iter()
            .map(|(ipa, prob, distinct)| ScoredPhone {
                ipa: (*ipa).into(),
                prob: *prob,
                start: 0.0,
                end: 0.0,
                distinct: *distinct,
                heard: None,
            })
            .collect();
        let word =
            ScoredWord { text: "word".into(), prob, start: 0.0, end: 0.5, omitted: false, strict: None, stress_prob: None, phones, syllables: vec![] };
        Scored { engine: "test".into(), rating: Some(rating), nativeness: None, words: vec![word], warnings: vec![], audio: None }
    }

    fn weak(sounds: &[TriedSound]) -> Vec<&str> {
        sounds.iter().filter(|sound| sound.weak).map(|sound| sound.ipa.as_str()).collect()
    }

    #[test]
    fn the_engines_go_after_the_last_use_and_never_during_one() {
        let mut waits = Waits::default();
        let first = waits.begin();
        assert!(waits.ends(first, false));
        // A microphone was opened meanwhile, or a try is still being scored.
        assert!(!waits.ends(first, true));
        // Another try since: its own wait is the one that counts.
        let second = waits.begin();
        assert!(!waits.ends(first, false) && waits.ends(second, false));
    }

    #[test]
    fn a_careful_try_is_clean_and_a_careless_one_is_only_close() {
        // What the first engine gave "directory" said right by a voice of the Mac, and said
        // as "tirectory".
        let right = tried(0.89, 0.94, &[("d", 0.62, Some(0.95)), ("ɜ˞", 0.97, None), ("k", 0.98, Some(1.0))]);
        let (score, grade_of, sounds) = grade(&right, Scoring::new(Language::English, Pronunciada)).unwrap();
        assert_eq!((score, grade_of), (0.89, Grade::Clean), "with the engine's own rating");
        assert!(weak(&sounds).is_empty());

        let off = tried(0.84, 0.61, &[("d", 0.26, Some(0.82)), ("ɜ˞", 0.37, None), ("k", 0.94, Some(1.0))]);
        let (_, grade_of, sounds) = grade(&off, Scoring::new(Language::English, Pronunciada)).unwrap();
        assert_eq!(grade_of, Grade::Close, "a listener would take it, and it is not clean");
        assert_eq!(weak(&sounds), ["d", "ɜ˞"]);
    }

    #[test]
    fn a_word_a_listener_would_take_is_not_clean_for_that_alone() {
        // Said with an accent: the verdict is near 1 on the word and on every sound, and the
        // rating is where the first person's own words were (0.77 in the middle).
        let accented = tried(0.77, 0.99, &[("n", 0.99, Some(1.0)), ("ɛ", 0.98, None), ("v", 0.97, Some(0.9)), ("ɜ˞", 0.71, None)]);
        let (score, grade_of, sounds) = grade(&accented, Scoring::new(Language::English, Pronunciada)).unwrap();
        assert_eq!((score, grade_of), (0.77, Grade::Close));
        assert_eq!(weak(&sounds), ["ɜ˞"], "with no sound under the bar, the lowest is the one to look at");
    }

    #[test]
    fn each_engine_has_a_bar_of_its_own() {
        // The second engine gives a fluent voice about 0.8: 0.78 is clean by it and not by the first.
        let sounds = [("w", 0.99, None), ("ɚ", 0.98, None), ("k", 0.99, None)];
        assert_eq!(grade(&tried(0.78, 1.0, &sounds), Scoring::new(Language::English, OpenPronounce)).unwrap().1, Grade::Clean);
        assert_eq!(grade(&tried(0.78, 1.0, &sounds), Scoring::new(Language::English, Pronunciada)).unwrap().1, Grade::Close);
        // A language has a scale of its own: a rating short of clean in English is clean in
        // German, where a fluent voice gets less.
        let tried = tried(0.82, 1.0, &sounds);
        assert_eq!(grade(&tried, Scoring::new(Language::English, Pronunciada)).unwrap().1, Grade::Close);
        assert_eq!(grade(&tried, Scoring::new(Language::German, Pronunciada)).unwrap().1, Grade::Clean);
    }

    #[test]
    fn a_near_twin_is_not_clean_however_high_the_word_scores() {
        // "sink" for "think" by the first engine: the word passes, the th did not come out as itself.
        let (_, grade_of, sounds) =
            grade(&tried(0.88, 0.89, &[("θ", 0.58, Some(0.03)), ("ɪ", 0.9, None), ("k", 0.9, Some(1.0))]), Scoring::new(Language::English, Pronunciada)).unwrap();
        assert_eq!(grade_of, Grade::Close);
        assert_eq!(weak(&sounds), ["θ"]);
    }

    #[test]
    fn what_the_second_engine_heard_is_kept_for_the_sounds_it_would_not_accept() {
        // "doze" for "those": the word passes; it heard a d for the th and an s for the z.
        let mut doze = tried(0.62, 0.82, &[("ð", 0.48, None), ("oʊ", 0.93, None), ("z", 0.40, None)]);
        doze.words[0].phones[0].heard = Some("d".into());
        doze.words[0].phones[1].heard = Some("o".into());
        doze.words[0].phones[2].heard = Some("s".into());
        let (score, grade_of, sounds) = grade(&doze, Scoring::new(Language::English, OpenPronounce)).unwrap();
        assert_eq!((score, grade_of), (0.62, Grade::Close));
        let heard: Vec<_> = sounds.iter().map(|sound| sound.heard.as_deref()).collect();
        assert_eq!(heard, [Some("d"), None, Some("s")], "a sound it accepted is not second-guessed");
    }

    #[test]
    fn an_engine_without_a_rating_is_shown_by_its_verdict() {
        let mut plain = tried(0.0, 0.93, &[("d", 0.9, None)]);
        plain.rating = None;
        assert_eq!(grade(&plain, Scoring::new(Language::English, Pronunciada)).unwrap().0, 0.93);
    }

    #[test]
    fn a_word_a_listener_would_not_take_is_not_yet_and_a_word_not_found_is_no_try() {
        // A rating that would be close does not save a word the engine would not accept.
        let (_, grade_of, _) = grade(&tried(0.63, 0.24, &[("θ", 0.20, Some(0.28)), ("ɹ", 0.9, Some(1.0))]), Scoring::new(Language::English, Pronunciada)).unwrap();
        assert_eq!(grade_of, Grade::NotYet);

        let mut missing = tried(0.0, 0.0, &[("d", 0.1, None)]);
        missing.words[0].omitted = true;
        assert_eq!(grade(&missing, Scoring::new(Language::English, Pronunciada)), None);
        let empty = Scored { engine: "test".into(), rating: None, nativeness: None, words: vec![], warnings: vec![], audio: None };
        assert_eq!(grade(&empty, Scoring::new(Language::English, Pronunciada)), None);
    }

    /// A line as an engine scored it: each of its words with the verdict on it, and
    /// whether one of its sounds came out as another.
    fn line(words: &[(&str, f64, bool)]) -> Scored {
        let words = words
            .iter()
            .map(|(text, prob, another)| {
                let phone = ScoredPhone { ipa: "x".into(), prob: 0.9, start: 0.0, end: 0.0, distinct: another.then_some(0.1), heard: None };
                ScoredWord { text: (*text).into(), prob: *prob, start: 0.0, end: 0.5, omitted: false, strict: None, stress_prob: None, phones: vec![phone], syllables: vec![] }
            })
            .collect();
        Scored { engine: "test".into(), rating: Some(0.8), nativeness: None, words, warnings: vec![], audio: None }
    }

    fn asked(text: &str, word: &str) -> Line {
        let at = text.find(word).unwrap();
        Line { text: text.into(), mark: Some((text[..at].encode_utf16().count(), word.encode_utf16().count())), clip_id: 1, at_ms: 0, was_weak: true }
    }

    #[test]
    fn a_line_gives_the_words_verdict_and_the_other_words_that_came_out_weak() {
        let text = "I think the second option is really close.";
        let right = line(&[("i", 0.9, false), ("think", 0.9, false), ("the", 0.2, false), ("second", 0.3, false), ("option", 0.9, true), ("is", 0.9, false), ("really", 0.9, false), ("close", 0.9, false)]);
        let LineVerdicts { verdict, off, weak } = line_verdicts(&right, &asked(text, "really"), Language::English).unwrap();
        assert_eq!((verdict, off), (Verdict::Right, Vec::new()));
        let weak: Vec<_> = weak.into_iter().map(|other| (other.written, other.how)).collect();
        // "the" is a word of grammar: a low score on it says little, and it is not marked.
        // The one was not taken for the word; of the other one sound came out as another.
        assert_eq!(weak, [(((12, 6), "second".to_owned()), Weakness::Word), (((19, 6), "option".to_owned()), Weakness::Accent)]);

        // The same bar as the night's: not accepted, or a sound that came out as another.
        let mut off = right.clone();
        off.words[6].prob = 0.4;
        assert_eq!(line_verdicts(&off, &asked(text, "really"), Language::English).unwrap().verdict, Verdict::Weak(Weakness::Word));
        let mut twin = right.clone();
        twin.words[6].phones[0].distinct = Some(0.2);
        assert_eq!(line_verdicts(&twin, &asked(text, "really"), Language::English).unwrap().off, ["x"], "with the sound that was off");
        assert_eq!(line_verdicts(&twin, &asked(text, "really"), Language::English).unwrap().verdict, Verdict::Weak(Weakness::Accent));
        // A small word is marked for a sound that came out as another, as in a text read.
        let mut small = right.clone();
        small.words[2].phones[0].distinct = Some(0.1);
        assert_eq!(line_verdicts(&small, &asked(text, "really"), Language::English).unwrap().weak[0], WeakOther { written: ((8, 3), "the".to_owned()), how: Weakness::Accent, off: vec!["x".into()] });
        // The page's word is not among the others, weak or not.
        assert!(line_verdicts(&off, &asked(text, "really"), Language::English).unwrap().weak.iter().all(|other| other.written.1 != "really"));

        // Said without the word: the rest still has its verdicts.
        let mut without = right.clone();
        without.words[6].omitted = true;
        assert_eq!(line_verdicts(&without, &asked(text, "really"), Language::English).unwrap().verdict, Verdict::Missed);
        // Nothing of the line was found: no try.
        let mut nothing = right.clone();
        nothing.words.iter_mut().for_each(|word| word.omitted = true);
        assert_eq!(line_verdicts(&nothing, &asked(text, "really"), Language::English), None);
    }

    #[test]
    fn a_line_the_engine_cut_otherwise_than_it_is_written_still_finds_its_word() {
        // The engine read "2.5" as two words and left the dash out: each of its words goes
        // to the next written word of the same letters, and the second "really" is the
        // one that was asked for.
        let text = "Really, it is 2.5 times - really close.";
        let scored = line(&[("really", 0.9, false), ("it", 0.9, false), ("is", 0.9, false), ("two", 0.9, false), ("five", 0.9, false), ("times", 0.9, false), ("really", 0.3, false), ("close", 0.9, false)]);
        let second = Line { mark: Some((26, 6)), ..asked(text, "Really") };
        assert_eq!(line_verdicts(&scored, &second, Language::English).unwrap().verdict, Verdict::Weak(Weakness::Word));
        assert_eq!(line_verdicts(&scored, &asked(text, "Really"), Language::English).unwrap().verdict, Verdict::Right);
    }

    #[test]
    fn a_line_is_given_longer_than_a_word_and_a_pause_does_not_end_it() {
        let short = line_pace("It is really close.");
        assert!(short.longest > WORD_PACE.longest && short.silence_ms > WORD_PACE.silence_ms);
        let long = line_pace(&"word ".repeat(60));
        assert_eq!(long.longest, Duration::from_secs(30), "and never longer than half a minute");
        // A second without speech inside the line: a word would be over, the line is not.
        let mut listening = Listening::new(48_000, short.silence_ms);
        listening.feed(&tone(200, 0.001));
        listening.feed(&tone(400, 0.2));
        listening.feed(&tone(1_000, 0.001));
        assert!(!listening.finished());
        listening.feed(&tone(600, 0.001));
        assert!(listening.finished());
    }

    #[test]
    fn two_tries_of_one_process_never_share_a_recording() {
        assert_ne!(work_folder(7, 0), work_folder(7, 1));
        assert_ne!(work_folder(7, 1), work_folder(71, 0), "nor do two processes");
    }

    fn tone(ms: u32, level: f32) -> Vec<f32> {
        (0..48 * ms).map(|i| (i as f32 * 0.2).sin() * level).collect()
    }

    #[test]
    fn a_word_is_over_after_speech_and_then_silence() {
        let mut listening = Listening::new(48_000, WORD_PACE.silence_ms);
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
        let mut listening = Listening::new(16_000, WORD_PACE.silence_ms);
        listening.feed(&vec![0.0; 16_000 * 3]);
        assert!(!listening.finished());

        let mut listening = Listening::new(48_000, WORD_PACE.silence_ms);
        listening.feed(&tone(200, 0.001));
        listening.feed(&tone(40, 0.3));
        listening.feed(&tone(2_000, 0.001));
        assert!(!listening.finished());
    }

    #[test]
    fn samples_may_arrive_in_pieces_of_any_size() {
        let mut whole = Listening::new(48_000, WORD_PACE.silence_ms);
        let mut pieces = Listening::new(48_000, WORD_PACE.silence_ms);
        let audio = [tone(200, 0.001), tone(300, 0.2), tone(900, 0.001)].concat();
        whole.feed(&audio);
        for piece in audio.chunks(777) {
            pieces.feed(piece);
        }
        assert!(whole.finished() && pieces.finished());
    }
}
