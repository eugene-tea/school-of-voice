//! A practice session as it is recorded: the microphone stays open for as long as the
//! person speaks into the Practice page, what they say is cut at its pauses, and each
//! stretch is kept, transcribed and scored while the next one is being said
//! (`sov_core::session`).
//!
//! The person starts it, as they start a try: the microphone is opened by the app's own
//! choice, and the engines run during the day, only here.
//!
//! A session is of one of two kinds. With no text, whatever is said is written down and
//! scored ([`start`]). With a text on the page, the engine follows the reading of it a
//! sentence at a time and nothing is transcribed ([`start_reading`], `sov_core::reading`).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use sov_core::audio::resample::Resampler;
use sov_core::audio::vad::{EnergyVad, SpeechDetector, trim};
use sov_core::audio::{CLIP_RATE, ms_to_samples, samples_to_ms};
use sov_core::engine::{Aim, Launch, Scored, Scorer, Sidecar, Transcriber, Transcript};
use sov_core::nightly;
use sov_core::reading::{Ear, Reading, Step};
use sov_core::{DataPaths, Db, Language, Settings, UnixMillis, engine, now_ms};
use sov_platform::AudioCapture;
use sov_platform::cpal_capture::CpalCapture;

use crate::practice::{Listening, SharedEngine};

const POLL: Duration = Duration::from_millis(40);

/// A microphone somebody left open closes by itself after this long with nothing said into it:
/// it hears the room, and what waits for it to close (the night, a newer version) would wait on.
const QUIET_ENDS_MS: i64 = 5 * 60_000;

/// How long nothing has been said, from what comes in.
#[derive(Default)]
struct Quiet(i64);

impl Quiet {
    /// Counts `block` in, which `listening` has heard. Whether it has been quiet for too long.
    fn feed(&mut self, block: &[f32], listening: &Listening) -> bool {
        self.0 += samples_to_ms(block.len());
        if listening.quiet_after_speech_ms().is_some_and(|quiet| quiet < 1_000) {
            self.0 = 0;
        }
        self.0 >= QUIET_ENDS_MS
    }
}

/// A sentence read aloud ends in a pause of about this long; the pause at a comma is
/// shorter. A stretch is cut here, so what was said is read back a sentence at a time.
const PAUSE_MS: u32 = 700;
/// Someone who does not pause that long is cut at less and less of a pause once a stretch
/// is long, down to a breath, and wherever they are at the longest: what they said is read
/// back while they still remember saying it, and a cut in the middle of a word, which
/// costs the word its score, is the last resort.
const LONG_MS: i64 = 8_000;
const BREATH_AT_MS: i64 = 20_000;
const BREATH_MS: u32 = 120;
const LONGEST_MS: i64 = 25_000;

/// How long a pause ends a stretch that is `long_ms` long.
fn pause_that_ends(long_ms: i64) -> u32 {
    let along = (long_ms - LONG_MS).clamp(0, BREATH_AT_MS - LONG_MS) as f64 / (BREATH_AT_MS - LONG_MS) as f64;
    (f64::from(PAUSE_MS) - along * f64::from(PAUSE_MS - BREATH_MS)).round() as u32
}
/// Less speech than this is a cough or a click.
const LEAST_SPEECH_MS: i64 = 300;

/// What a session says of itself, on a thread of its own.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// A stretch has its transcript and its scores, or was left out: what is kept of the
    /// session has changed.
    Heard,
    /// Nothing was said for [`QUIET_ENDS_MS`], and the microphone closes by itself.
    Quiet,
    /// The microphone is closed and every stretch is done. With a reason: it ended by
    /// itself, and this is why.
    Over(Option<String>),
    /// Of a reading: words of the sentence being read have been said well, all of them so
    /// far, as where each is in the sentence's text.
    Said { sentence: usize, said: Vec<std::ops::Range<usize>> },
    /// Of a reading: the reader has come to the end of a sentence and is on the next one.
    /// What became of the sentence follows, once it is scored.
    Ending { sentence: usize },
    /// Of a reading: a sentence was read to its end and is kept with its scores as the
    /// clip `clip`.
    Read { sentence: usize, clip: i64 },
    /// Of a reading: what was said was not the sentence, or could not be judged (`unclear`:
    /// what the engine says was wrong with the recording). `next` is the sentence to read
    /// now: the same one, or the one after it when it was missed before.
    Missed { sentence: usize, unclear: Option<String>, next: usize },
}

/// A session whose microphone is open. Dropping it, or [`Session::stop`], closes the
/// microphone; what was said is still scored, and [`Event::Over`] still comes.
pub struct Session {
    stop: Arc<AtomicBool>,
}

impl Session {
    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The engines of a session: where each one's environment is and how it is started.
#[derive(Debug, Clone)]
pub struct Engines {
    pub transcriber: engine::EnginePaths,
    pub scorer: engine::EnginePaths,
    pub launch: Launch,
}

/// The two engine processes, each kept by the window so that closing it ends them.
#[derive(Clone)]
pub struct Shared {
    pub transcriber: SharedEngine,
    pub scorer: SharedEngine,
}

/// Opens the microphone `device` and keeps what is said. `tell` hears of it on the
/// session's threads.
pub fn start(
    device: Option<String>,
    paths: DataPaths,
    engines: Engines,
    settings: Settings,
    shared: Shared,
    tell: impl Fn(Event) + Send + Sync + 'static,
) -> Session {
    let stop = Arc::new(AtomicBool::new(false));
    let (stopped, tell) = (stop.clone(), Arc::new(tell));
    let told = tell.clone();
    let spawned = std::thread::Builder::new().name("session".into()).spawn(move || {
        let (stretches, waiting) = mpsc::channel::<(Vec<f32>, UnixMillis)>();
        let (ending, heard) = (stopped.clone(), tell.clone());
        let scoring = std::thread::Builder::new().name("session-scoring".into()).spawn(move || {
            let mut problem = None;
            for (pcm, started_at) in waiting {
                // Once a stretch could not be kept or scored, the ones after it would not
                // be either: they are let go, and the microphone closes.
                if problem.is_some() {
                    continue;
                }
                match keep(&paths, &engines, &settings, &shared, &pcm, started_at) {
                    Ok(()) => heard(Event::Heard),
                    Err(why) => {
                        problem = Some(why);
                        ending.store(true, Ordering::SeqCst);
                    }
                }
            }
            problem
        });
        let hand_on = |pcm, started_at| {
            let _ = stretches.send((pcm, started_at));
        };
        let recorded = record(device.as_deref(), &stopped, hand_on, || tell(Event::Quiet));
        drop(stretches);
        let scored = match scoring {
            Ok(scoring) => scoring.join().unwrap_or_else(|_| Some("the scoring stopped".into())),
            Err(err) => Some(format!("the scoring did not start: {err}")),
        };
        tell(Event::Over(recorded.err().or(scored)));
    });
    if let Err(err) = spawned {
        told(Event::Over(Some(format!("the recording did not start: {err}"))));
    }
    Session { stop }
}

/// A text to read, and the sentence of it to begin at.
pub struct Text {
    pub sentences: Vec<String>,
    pub from: usize,
}

/// Opens the microphone `device` and follows a reading of `text`: each sentence read is
/// kept with its scores, and the microphone closes by itself after the last. `tell` hears
/// of it on the session's thread.
pub fn start_reading(
    device: Option<String>,
    paths: DataPaths,
    engines: Engines,
    settings: Settings,
    shared: Shared,
    text: Text,
    tell: impl Fn(Event) + Send + Sync + 'static,
) -> Session {
    let stop = Arc::new(AtomicBool::new(false));
    let (stopped, tell) = (stop.clone(), Arc::new(tell));
    let told = tell.clone();
    let spawned = std::thread::Builder::new().name("reading".into()).spawn(move || {
        let mut read = Reader::new(&paths, &engines, &settings, &shared, text.sentences, text.from);
        let mut listening = Listening::new(CLIP_RATE, 0);
        let mut quiet = Quiet::default();
        let recorded = listen(device.as_deref(), &stopped, |block, last| {
            listening.feed(block);
            if quiet.feed(block, &listening) {
                tell(Event::Quiet);
                return Ok(true);
            }
            read.hear(block, last, &mut listening, now_ms(), &|event| tell(event))
        });
        tell(Event::Over(recorded.err()));
    });
    if let Err(err) = spawned {
        told(Event::Over(Some(format!("the recording did not start: {err}"))));
    }
    Session { stop }
}

/// A reading as a session carries it: the text and where the reader is in it, the engine
/// that follows, and where what was read is kept.
struct Reader<'a> {
    paths: &'a DataPaths,
    engines: &'a Engines,
    settings: &'a Settings,
    shared: &'a Shared,
    reading: Reading,
}

impl<'a> Reader<'a> {
    fn new(paths: &'a DataPaths, engines: &'a Engines, settings: &'a Settings, shared: &'a Shared, sentences: Vec<String>, from: usize) -> Self {
        Self { paths, engines, settings, shared, reading: Reading::new(sentences, settings.language, from) }
    }

    /// Takes in what was just recorded, at `now`; `last`: the microphone is closed. Says
    /// whether the text has been read to its end. An error says why the reading cannot go on.
    fn hear(&mut self, block: &[f32], last: bool, listening: &mut Listening, now: UnixMillis, tell: &dyn Fn(Event)) -> Result<bool, String> {
        let failed = |err: sov_core::Error| err.to_string();
        let mut engine = self.shared.scorer.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let quiet = listening.quiet_after_speech_ms();
        let ear = Ear { speaking: quiet.is_some(), quiet_ms: quiet.unwrap_or(0) };
        let mut scored_ms = 0;
        let steps = started(&mut engine, &self.engines.scorer, &self.engines.launch).and_then(|()| {
            let follower = engine.as_mut().ok_or_else(|| sov_core::Error::EngineDown("the engine did not start".into()))?;
            let mut steps = self.reading.feed(follower, block, ear)?;
            // The page moves on before the sentence is scored: the reader already has.
            if let Some(Step::Ending { sentence }) = steps.last() {
                tell(Event::Ending { sentence: *sentence });
                let began = std::time::Instant::now();
                steps.extend(self.reading.feed(follower, &[], ear)?);
                scored_ms = began.elapsed().as_millis();
            }
            if last {
                steps.extend(self.reading.stop(follower)?);
            }
            Ok(steps)
        });
        let steps = match steps {
            Ok(steps) => steps,
            // An engine that is gone is started again by the next session.
            Err(err @ sov_core::Error::EngineDown(_)) => {
                *engine = None;
                return Err(failed(err));
            }
            Err(err) => return Err(failed(err)),
        };
        drop(engine);
        let mut over = false;
        for step in steps {
            match step {
                Step::Said { sentence, said } => tell(Event::Said { sentence, said }),
                // Told as it happened.
                Step::Ending { .. } => {}
                Step::Read(read) => {
                    // What ended it and how long things took, never what was read.
                    tracing::info!(
                        sentence = read.sentence,
                        words = read.scored.words.len(),
                        told = read.told,
                        ended = ?read.ended,
                        heard_ms = samples_to_ms(read.behind),
                        kept_ms = samples_to_ms(read.pcm.len()),
                        scored_ms,
                        "a sentence was read"
                    );
                    let mut db = Db::open(&self.paths.db()).map_err(failed)?;
                    let began = now - samples_to_ms(read.behind);
                    let clip = sov_core::session::keep_read(&mut db, self.paths, self.settings.scoring(), &read, began, now).map_err(failed)?;
                    // The pause after it is the last sentence's, and no end of the next.
                    listening.again();
                    tell(Event::Read { sentence: read.sentence, clip });
                }
                Step::Missed { sentence, unclear, next } => {
                    tracing::info!(sentence, unclear = ?unclear, passed = next != sentence, "a sentence was not kept");
                    listening.again();
                    tell(Event::Missed { sentence, unclear, next });
                }
                Step::Over => over = true,
            }
        }
        Ok(over)
    }
}

/// Puts a recording (16 kHz, begun at `began`) through a reading of `sentences` as if it
/// were being read: for a test data folder, from a terminal. `tell` hears what a page
/// would. Gives whether the text was read to its end.
pub fn reading_of_recording(
    pcm: &[f32],
    began: UnixMillis,
    paths: &DataPaths,
    engines: &Engines,
    settings: &Settings,
    sentences: Vec<String>,
    tell: &dyn Fn(Event, i64),
) -> Result<bool, String> {
    let shared = Shared { transcriber: SharedEngine::default(), scorer: SharedEngine::default() };
    let mut read = Reader::new(paths, engines, settings, &shared, sentences, 0);
    let mut listening = Listening::new(CLIP_RATE, 0);
    // A microphone hears the room before anyone speaks, and what speech is is told from
    // that: a recording that begins with its first word is given a moment of room.
    let room = vec![0.0; ms_to_samples(300)];
    listening.feed(&room);
    read.hear(&room, false, &mut listening, began, &|_| {})?;
    let mut at = 0;
    let mut blocks = pcm.chunks(ms_to_samples(POLL.as_millis() as u32).max(1)).peekable();
    while let Some(block) = blocks.next() {
        at += block.len();
        let heard_ms = samples_to_ms(at);
        listening.feed(block);
        if read.hear(block, blocks.peek().is_none(), &mut listening, began + heard_ms, &|event| tell(event, heard_ms))? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Records from the microphone `device` until `stop`, or until `heard` says that it has
/// all it wants, and hands it what comes in (16 kHz) as it comes; with `true` for what
/// comes last, after `stop`.
///
/// The microphone has a thread to itself. `heard` waits for the engines, for as long as one
/// takes to start, and a person who presses Stop meanwhile, or who is called, is not heard
/// until it is done.
fn listen(device: Option<&str>, stop: &AtomicBool, heard: impl FnMut(&[f32], bool) -> Result<bool, String>) -> Result<(), String> {
    listen_with(CpalCapture::new, device, stop, heard)
}

/// [`listen`], through the microphone `open` makes on the thread it belongs to.
fn listen_with<C: AudioCapture>(
    open: impl FnOnce() -> C + Send,
    device: Option<&str>,
    stop: &AtomicBool,
    mut heard: impl FnMut(&[f32], bool) -> Result<bool, String>,
) -> Result<(), String> {
    let enough = AtomicBool::new(false);
    let (blocks, waiting) = mpsc::channel::<(Vec<f32>, bool)>();
    std::thread::scope(|scope| {
        let enough = &enough;
        let recording = std::thread::Builder::new()
            .name("practice-microphone".into())
            .spawn_scoped(scope, move || record_blocks(open(), device, &|| stop.load(Ordering::SeqCst), &|| enough.load(Ordering::SeqCst), &blocks))
            .map_err(|err| format!("the recording did not start: {err}"))?;
        let mut ended = Ok(());
        while let Ok((mut block, mut last)) = waiting.recv() {
            // What came in while the last was being heard is heard with it.
            while let Ok((more, ends)) = waiting.try_recv() {
                block.extend(more);
                last |= ends;
            }
            match heard(&block, last) {
                Ok(false) => {}
                Ok(true) => enough.store(true, Ordering::SeqCst),
                Err(why) => {
                    ended = Err(why);
                    enough.store(true, Ordering::SeqCst);
                }
            }
            if last || enough.load(Ordering::SeqCst) {
                break;
            }
        }
        let recorded = recording.join().unwrap_or_else(|_| Err("the recording stopped".into()));
        ended.and(recorded)
    })
}

/// The microphone's side of [`listen`]: opens it, hands on what comes in, and closes it as
/// soon as `stopped` (what came before that is handed on as the last) or `enough` says so.
fn record_blocks(mut capture: impl AudioCapture, device: Option<&str>, stopped: &dyn Fn() -> bool, enough: &dyn Fn() -> bool, blocks: &mpsc::Sender<(Vec<f32>, bool)>) -> Result<(), String> {
    let format = capture.start(device).map_err(|err| err.to_string())?;
    let mut resampler = Resampler::new(format.sample_rate, CLIP_RATE);
    let mut raw = Vec::new();
    loop {
        let last = stopped();
        if last {
            capture.stop();
        } else {
            std::thread::sleep(POLL);
        }
        if enough() {
            capture.stop();
            return Ok(());
        }
        let mut block = Vec::new();
        raw.clear();
        capture.drain(&mut raw);
        resampler.process(&raw, &mut block);
        if last {
            resampler.finish(&mut block);
        }
        let problem = capture.take_error();
        if blocks.send((block, last || problem.is_some())).is_err() || last {
            return problem.map_or(Ok(()), Err);
        }
        if let Some(problem) = problem {
            capture.stop();
            return Err(problem);
        }
    }
}

/// What is said, cut into stretches as it comes in (16 kHz): a stretch ends at a pause, at
/// a shorter one the longer it is, and at its longest wherever the person is.
struct Stretches {
    listening: Listening,
    pcm: Vec<f32>,
}

impl Stretches {
    fn new() -> Self {
        Self { listening: Listening::new(CLIP_RATE, PAUSE_MS), pcm: Vec::new() }
    }

    /// Takes in what was just recorded, and gives the stretch that ended with it, if one did.
    fn feed(&mut self, heard: &[f32]) -> Option<Vec<f32>> {
        self.listening.feed(heard);
        self.pcm.extend_from_slice(heard);
        self.ends().then(|| self.take())
    }

    fn ends(&self) -> bool {
        let long = samples_to_ms(self.pcm.len());
        let paused = self.listening.quiet_after_speech_ms().is_some_and(|quiet| quiet >= pause_that_ends(long));
        paused || long >= LONGEST_MS
    }

    /// What was taken in since the last stretch; what is said next is listened to afresh.
    fn take(&mut self) -> Vec<f32> {
        self.listening.again();
        std::mem::take(&mut self.pcm)
    }
}

/// Records until `stop`, and hands on each stretch that has speech in it: 16 kHz, its
/// silence cut, with when it began. After [`QUIET_ENDS_MS`] with nothing said it ends by itself, and
/// says so with `left`.
fn record(device: Option<&str>, stop: &AtomicBool, mut hand_on: impl FnMut(Vec<f32>, UnixMillis), left: impl Fn()) -> Result<(), String> {
    let mut stretches = Stretches::new();
    let mut quiet = Quiet::default();
    listen(device, stop, |heard, last| {
        let ended = stretches.feed(heard).or_else(|| last.then(|| stretches.take()));
        if let Some(stretch) = ended {
            let began = now_ms() - samples_to_ms(stretch.len());
            if let Some((speech, offset)) = speech_of(&stretch) {
                hand_on(speech, began + samples_to_ms(offset));
                quiet.0 = 0;
            }
        }
        let over = quiet.feed(heard, &stretches.listening);
        if over {
            left();
        }
        Ok(over)
    })
}

/// Puts a recording (16 kHz, begun at `began`) through a session as if it were being said:
/// cut at its pauses, each stretch kept, transcribed and scored. For a test data folder,
/// from a terminal. Gives how many stretches were kept.
pub fn of_recording(pcm: &[f32], began: UnixMillis, paths: &DataPaths, engines: &Engines, settings: &Settings) -> Result<u32, String> {
    let shared = Shared { transcriber: SharedEngine::default(), scorer: SharedEngine::default() };
    let mut stretches = Stretches::new();
    let (mut kept, mut at) = (0, 0);
    let mut blocks = pcm.chunks(ms_to_samples(POLL.as_millis() as u32).max(1)).peekable();
    while let Some(block) = blocks.next() {
        let ended = stretches.feed(block).or_else(|| blocks.peek().is_none().then(|| stretches.take()));
        let Some(stretch) = ended else { continue };
        let from = at;
        at += stretch.len();
        if let Some((speech, offset)) = speech_of(&stretch) {
            keep(paths, engines, settings, &shared, &speech, began + samples_to_ms(from + offset))?;
            kept += 1;
        }
    }
    Ok(kept)
}

/// The speech of a stretch, and where in the stretch it begins, in samples. `None`: there
/// is none to speak of.
fn speech_of(stretch: &[f32]) -> Option<(Vec<f32>, usize)> {
    let speech = EnergyVad::default().speech_ranges(stretch);
    let trimmed = trim(stretch, &speech, ms_to_samples(200), ms_to_samples(300))?;
    (samples_to_ms(trimmed.speech) >= LEAST_SPEECH_MS).then_some((trimmed.pcm, trimmed.offset))
}

/// Keeps a stretch as a clip of the session and has it transcribed and scored. An error
/// says why the session cannot go on.
fn keep(paths: &DataPaths, engines: &Engines, settings: &Settings, shared: &Shared, pcm: &[f32], started_at: UnixMillis) -> Result<(), String> {
    let failed = |err: sov_core::Error| err.to_string();
    let mut db = Db::open(&paths.db()).map_err(failed)?;
    let clip = sov_core::session::keep(&db, paths, pcm, started_at).map_err(failed)?;

    let mut transcriber = shared.transcriber.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut scorer = shared.scorer.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let scored = started(&mut transcriber, &engines.transcriber, &engines.launch)
        .and_then(|()| started(&mut scorer, &engines.scorer, &engines.launch))
        .and_then(|()| match (transcriber.as_mut(), scorer.as_mut()) {
            (Some(transcriber), Some(scorer)) => nightly::clip_now(&mut db, paths, &mut Pair { transcriber, scorer }, clip, settings, now_ms()),
            _ => Err(sov_core::Error::EngineDown("the engines did not start".into())),
        });
    match scored {
        Ok(_) => Ok(()),
        // An engine that is gone is started again by the next session.
        Err(err @ sov_core::Error::EngineDown(_)) => {
            *transcriber = None;
            *scorer = None;
            Err(failed(err))
        }
        Err(err) => Err(failed(err)),
    }
}

/// Starts the engine of `paths` unless it is running.
fn started(engine: &mut Option<Sidecar>, paths: &engine::EnginePaths, launch: &Launch) -> sov_core::Result<()> {
    if engine.is_none() {
        *engine = Some(Sidecar::start(paths, launch)?);
    }
    Ok(())
}

/// The two engine processes as the one engine a clip is transcribed and scored by.
struct Pair<'a> {
    transcriber: &'a mut Sidecar,
    scorer: &'a mut Sidecar,
}

impl Transcriber for Pair<'_> {
    fn transcribe(&mut self, wav: &std::path::Path, languages: &[Language]) -> sov_core::Result<Transcript> {
        self.transcriber.transcribe(wav, languages)
    }
}

impl Scorer for Pair<'_> {
    fn score(&mut self, wav: &std::path::Path, text: &str, language: Language, aim: Aim) -> sov_core::Result<Scored> {
        self.scorer.score(wav, text, language, aim)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = CLIP_RATE;

    fn sound(ms: u32, level: f32) -> Vec<f32> {
        (0..RATE * ms / 1000).map(|i| (i as f32 * 0.3).sin() * level).collect()
    }

    /// What comes of the room, then `said` (each a length and whether it is speech): the
    /// stretches that ended, as their lengths in milliseconds, and whether one is still open.
    fn after(said: &[(u32, bool)]) -> (Vec<i64>, bool) {
        let mut stretches = Stretches::new();
        stretches.feed(&sound(200, 0.001));
        stretches.take();
        let mut ended = Vec::new();
        for (ms, speech) in said {
            for block in sound(*ms, if *speech { 0.2 } else { 0.001 }).chunks(640) {
                ended.extend(stretches.feed(block).map(|stretch| samples_to_ms(stretch.len())));
            }
        }
        (ended, !stretches.pcm.is_empty())
    }

    /// A microphone that hears a constant, and says when it is open.
    struct Constant(Arc<AtomicBool>);

    impl AudioCapture for Constant {
        fn start(&mut self, _device: Option<&str>) -> sov_platform::Result<sov_platform::CaptureFormat> {
            self.0.store(true, Ordering::SeqCst);
            Ok(sov_platform::CaptureFormat { sample_rate: CLIP_RATE })
        }
        fn drain(&mut self, out: &mut Vec<f32>) {
            out.extend([0.1; 160]);
        }
        fn stop(&mut self) {
            self.0.store(false, Ordering::SeqCst);
        }
        fn take_error(&mut self) -> Option<String> {
            None
        }
        fn dropped_samples(&self) -> u64 {
            0
        }
    }

    #[test]
    fn stop_closes_the_microphone_while_what_was_said_is_still_being_heard() {
        let (open, stop) = (Arc::new(AtomicBool::new(false)), AtomicBool::new(false));
        let (mut heard, mut lasts) = (0, 0);
        let microphone = open.clone();
        let ended = listen_with(|| Constant(microphone), None, &stop, |block, last| {
            heard += block.len();
            lasts += u32::from(last);
            if !last {
                // An engine that takes its time, and a person who presses Stop meanwhile.
                assert!(open.load(Ordering::SeqCst));
                stop.store(true, Ordering::SeqCst);
                let began = std::time::Instant::now();
                while open.load(Ordering::SeqCst) {
                    assert!(began.elapsed() < Duration::from_secs(5), "the microphone waits for the engine");
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
            Ok(false)
        });
        assert_eq!(ended, Ok(()));
        // What came in until then is heard, once, and with word that it is the last.
        assert!(heard >= 320 && lasts == 1, "{heard} {lasts}");
    }

    #[test]
    fn a_microphone_that_was_left_open_is_told_from_one_that_is_spoken_into() {
        // A minute at a time: the room, then a voice, then the room again.
        let (room, voice): (Vec<f32>, Vec<f32>) = (vec![0.0005; CLIP_RATE as usize * 60], (0..CLIP_RATE as usize * 60).map(|i| (i as f32 * 0.07).sin() * 0.2).collect());
        let mut listening = Listening::new(CLIP_RATE, PAUSE_MS);
        let mut quiet = Quiet::default();
        let mut hear = |minute: &[f32]| {
            listening.feed(minute);
            quiet.feed(minute, &listening)
        };
        assert_eq!([&room, &room, &room, &room, &voice, &room, &room, &room, &room, &room].map(|minute| hear(minute)), [false, false, false, false, false, false, false, false, false, true]);
    }

    #[test]
    fn a_microphone_closes_when_enough_was_heard_and_when_it_cannot_be() {
        for answer in [Ok(true), Err("no engine".to_owned())] {
            let open = Arc::new(AtomicBool::new(false));
            let microphone = open.clone();
            let ended = listen_with(|| Constant(microphone), None, &AtomicBool::new(false), |_, _| answer.clone());
            assert_eq!(ended, answer.map(|_| ()));
            assert!(!open.load(Ordering::SeqCst));
        }
    }

    #[test]
    fn a_stretch_is_cut_at_the_pause_after_a_sentence_and_not_at_a_comma() {
        assert_eq!(after(&[(2_000, true)]), (vec![], true), "not while it is being said");
        assert_eq!(after(&[(2_000, true), (400, false), (1_000, true)]), (vec![], true), "not at a comma");
        let (ended, open) = after(&[(2_000, true), (900, false), (1_000, true)]);
        assert_eq!(ended.len(), 1);
        assert!((2_700..=2_760).contains(&ended[0]) && open, "at the pause, with what comes next in a stretch of its own: {ended:?}");
        assert_eq!(after(&[(5_000, false)]).0, Vec::<i64>::new(), "and silence alone is nothing to cut");
    }

    #[test]
    fn someone_who_does_not_pause_is_cut_at_a_breath_and_at_the_longest_anywhere() {
        assert_eq!((pause_that_ends(3_000), pause_that_ends(8_000), pause_that_ends(14_000), pause_that_ends(22_000)), (700, 700, 410, 120));
        assert_eq!(after(&[(13_000, true), (300, false), (1_000, true)]).0, Vec::<i64>::new(), "a comma is no end yet");
        let (ended, _) = after(&[(13_000, true), (500, false), (1_000, true)]);
        assert!(ended.len() == 1 && (13_400..=13_500).contains(&ended[0]), "{ended:?}");
        let (ended, _) = after(&[(21_000, true), (200, false), (1_000, true)]);
        assert!(ended.len() == 1 && (21_100..=21_200).contains(&ended[0]), "{ended:?}");
        let (ended, _) = after(&[(26_000, true)]);
        assert!(ended.len() == 1 && (25_000..=25_040).contains(&ended[0]), "{ended:?}");
    }

    #[test]
    fn a_stretch_with_no_speech_to_speak_of_is_not_kept() {
        assert_eq!(speech_of(&sound(3_000, 0.0)), None);
        let mut said = sound(1_000, 0.0);
        said.extend(sound(1_500, 0.2));
        said.extend(sound(1_000, 0.0));
        let (speech, offset) = speech_of(&said).unwrap();
        assert!(offset > 0 && speech.len() < said.len(), "its silence is cut");
    }
}
