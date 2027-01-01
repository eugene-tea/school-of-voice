//! The capture service: record while a tool we keep speech for has the microphone, and
//! turn each recording into a clip.
//!
//! [`Engine`] is the whole behaviour with the clock and the OS passed in, so the tests drive
//! it step by step. [`spawn`] runs one on a thread of its own: it sleeps until the
//! microphone's holders change, and only while recording wakes ten times a second to move
//! audio along. Nothing is transcribed or scored here.

use std::sync::Arc;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread::JoinHandle;
use std::time::Duration;

use serde::Serialize;
use sov_platform::{AudioCapture, FrontmostApp, MicActivity, MicSnapshot, SoundOutput, Subscription};

use crate::audio::resample::Resampler;
use crate::audio::vad::{EnergyVad, SpeechDetector, trim};
use crate::audio::{CLIP_RATE, ms_to_samples, opus_ogg, samples_to_ms};
use crate::policy::Verdict;
use crate::retention::{self, PurgeReport};
use crate::settings::{Pause, Settings};
use crate::{Clip, DataPaths, Db, IoContext, NewClip, Result, UnixMillis, now_ms};

/// Silence kept before the first word and after the last.
const PAD_MS: u32 = 200;
/// The longest silence left inside a clip.
const MAX_GAP_MS: u32 = 700;
/// How often audio is moved from the device to the recording.
const TICK: Duration = Duration::from_millis(100);

/// A clip near its longest is cut early at a pause: this long before the end at the most,
/// and never more than the last quarter of it.
const EARLY_CUT_SECS: u32 = 15;
/// A pause to cut at: this long without speech at the end of what is recorded, against
/// the seconds before it.
const PAUSE_MS: u32 = 400;
const BEFORE_A_PAUSE_MS: u32 = 5_000;

/// Whether a recording is to be cut into a clip now: it is as long as a clip may be, or
/// near that and at a pause. The microphone is opened again for the next clip, and what
/// is said meanwhile is lost: a cut in the middle of a meeting's sentence costs the word
/// it falls on, and one at a pause costs nothing.
fn long_enough(pcm: &[f32], max_clip_secs: u32) -> bool {
    let longest = max_clip_secs as usize * CLIP_RATE as usize;
    let early = (max_clip_secs - EARLY_CUT_SECS.min(max_clip_secs / 4)) as usize * CLIP_RATE as usize;
    pcm.len() >= longest || (pcm.len() >= early && at_a_pause(pcm))
}

/// Whether what is recorded ends in a pause: its last [`PAUSE_MS`] are far quieter (14 dB)
/// than the seconds before them. A stretch that is quiet all through is no pause in
/// anything, and waits for the clip's full length.
fn at_a_pause(pcm: &[f32]) -> bool {
    let level = |samples: &[f32]| (samples.iter().map(|sample| sample * sample).sum::<f32>() / samples.len().max(1) as f32).sqrt();
    let (pause, before) = (ms_to_samples(PAUSE_MS), ms_to_samples(BEFORE_A_PAUSE_MS));
    if pcm.len() < pause + before {
        return false;
    }
    let (earlier, last) = pcm[pcm.len() - pause - before..].split_at(before);
    level(last) < level(earlier) * 0.2
}
/// While recording the holders are also asked for outright this often, in case a change
/// notice was lost: recording past the end of dictation is the one thing that must not
/// happen.
const HOLDER_POLL_MS: i64 = 500;
const PURGE_EVERY_MS: i64 = 6 * 3_600_000;
/// And this much after one that could not finish.
const PURGE_AGAIN_MS: i64 = 5 * 60_000;
/// Settings that could not be written (a disk that is full, a database that is busy) are
/// tried again this much later: a pause that is lost with the app would be a recording.
const SAVE_AGAIN_MS: i64 = 5_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Status {
    /// Waiting for dictation.
    Idle,
    /// Recording speech meant for `app`.
    Recording { app: Option<String> },
    /// Paused by the person, for good or until an instant.
    Paused { until: Option<UnixMillis> },
    /// Recording a person's own side of a meeting held in `app`.
    Meeting { app: String },
    /// A blocked app has the microphone or is in front (a call).
    Blocked { by: String },
    /// A meeting in `by` that would be recorded, were the sound not on speakers.
    Speakers { by: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Discard {
    /// Nobody spoke.
    NoSpeech,
    /// Less speech than the settings' minimum.
    TooShort,
    /// The device gave nothing but zeros: usually microphone access is off.
    Silent,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    Status { status: Status },
    ClipSaved { clip: Clip },
    ClipDiscarded { reason: Discard, recorded_ms: i64 },
    /// A purge ran, whatever it found. An app purges what it keeps beside the data (its
    /// log) on this word, and that must not wait for a day on which a clip goes.
    Purged { report: PurgeReport },
    /// The sound goes somewhere else now, or nowhere.
    Output { output: Option<SoundOutput> },
    /// The apps that may have the microphone for a call have changed, whatever is recorded or
    /// not: `now` are all of them, and `begun` the one that took it, if one did. For what else
    /// a person records with, which must not go on through a call.
    Calls { now: Vec<String>, begun: Option<String> },
    /// Something a person should know, in words for them.
    Problem { message: String },
}

pub type EventSink = Box<dyn Fn(Event) + Send>;

pub enum Command {
    Pause(Pause),
    Resume,
    /// Changes the settings. Every change goes through here, so there is one writer.
    UpdateSettings(Box<dyn FnOnce(&mut Settings) + Send>),
    Shutdown,
}

struct Recording {
    started_at: UnixMillis,
    /// A person's own side of a meeting, not dictation.
    meeting: bool,
    app: Option<String>,
    frontmost: Option<String>,
    trigger: String,
    resampler: Resampler,
    /// Straight from the device, between a drain and the resampler.
    raw: Vec<f32>,
    /// At [`CLIP_RATE`].
    pcm: Vec<f32>,
    peak: f32,
    /// What the device had lost before this recording began.
    lost_before: u64,
}

pub struct Engine {
    paths: DataPaths,
    db: Db,
    settings: Settings,
    frontmost: Arc<dyn FrontmostApp>,
    audio: Box<dyn AudioCapture>,
    detector: Box<dyn SpeechDetector>,
    events: EventSink,
    holders: MicSnapshot,
    recording: Option<Recording>,
    status: Option<Status>,
    /// The apps no list names that have the microphone now with nothing recorded: each was
    /// noted once, when it took it.
    unrecorded: Vec<String>,
    next_purge: UnixMillis,
    /// Whether the microphone can be opened without the system asking the person first.
    may_open: Box<dyn Fn() -> bool>,
    /// When the settings are to be written: they were changed and are not on the disk yet.
    save_at: Option<UnixMillis>,
    save_fails: u32,
}

impl Engine {
    pub fn new(
        paths: DataPaths,
        db: Db,
        frontmost: Arc<dyn FrontmostApp>,
        audio: Box<dyn AudioCapture>,
        events: EventSink,
    ) -> Result<Self> {
        let settings = db.load_settings()?;
        Ok(Self {
            paths,
            db,
            settings,
            frontmost,
            audio,
            detector: Box::new(EnergyVad::default()),
            events,
            holders: MicSnapshot::default(),
            recording: None,
            status: None,
            unrecorded: Vec::new(),
            next_purge: 0,
            may_open: Box::new(|| true),
            save_at: None,
            save_fails: 0,
        })
    }

    /// Records nothing for as long as `may_open` says no ([`Deps::may_open`]).
    pub fn opens_when(mut self, may_open: impl Fn() -> bool + 'static) -> Self {
        self.may_open = Box::new(may_open);
        self
    }

    pub fn is_recording(&self) -> bool {
        self.recording.is_some()
    }

    /// Whether the verdict may change when another app comes to the front with nothing else
    /// changing: someone has the microphone and nothing is recorded (a call app in front,
    /// dictation into an app it is not kept for). A recording asks for the app in front at
    /// every step, and with nobody on the microphone nobody is asked at all.
    pub fn waits_on_front(&self) -> bool {
        self.recording.is_none() && !self.holders.holders.is_empty()
    }

    /// The microphone's holders changed, or where the sound goes.
    pub fn set_holders(&mut self, holders: MicSnapshot, now: UnixMillis) {
        let moved = holders.output != self.holders.output;
        self.tell_calls(&holders);
        self.holders = holders;
        if moved {
            (self.events)(Event::Output { output: self.holders.output.clone() });
        }
        self.reconcile(now);
    }

    /// Says which apps may be on a call when that has changed: while paused too, when no
    /// verdict is taken, and beside another that has had the microphone all day.
    fn tell_calls(&self, holders: &MicSnapshot) {
        let calls = |snapshot: &MicSnapshot| -> Vec<(i32, String)> {
            snapshot.holders.iter().filter(|holder| self.settings.rules.may_be_call(holder)).map(|holder| (holder.pid, holder.label())).collect()
        };
        let (before, now) = (calls(&self.holders), calls(holders));
        if before != now {
            let begun = now.iter().find(|call| !before.contains(call)).map(|(_, name)| name.clone());
            (self.events)(Event::Calls { now: now.into_iter().map(|(_, name)| name).collect(), begun });
        }
    }

    pub fn command(&mut self, command: Command, now: UnixMillis) {
        match command {
            Command::Pause(pause) => self.update_settings(|s| s.pause = pause),
            Command::Resume => self.update_settings(|s| s.pause = Pause::Off),
            Command::UpdateSettings(change) => self.update_settings(change),
            Command::Shutdown => {
                // Told apart from a pause: what was said so far is kept.
                self.finish();
                self.save_settings(now);
                return;
            }
        }
        // The microphone first, and the disk after it: whoever pauses is not to be heard for
        // as long as the database is busy.
        self.reconcile(now);
        self.save_settings(now);
    }

    fn update_settings(&mut self, change: impl FnOnce(&mut Settings)) {
        let mut settings = self.settings.clone();
        change(&mut settings);
        let settings = settings.sanitized();
        if settings != self.settings {
            // Whoever asks for less to be kept is not to wait for it.
            if settings.retention_days < self.settings.retention_days {
                self.next_purge = 0;
            }
            self.settings = settings;
            self.save_at = Some(0);
        }
    }

    /// Writes the settings when they are to be written, and says so when they cannot be.
    fn save_settings(&mut self, now: UnixMillis) {
        if self.save_at.is_none_or(|at| now < at) {
            return;
        }
        self.save_at = match self.db.save_settings(&self.settings) {
            Ok(()) => {
                self.save_fails = 0;
                None
            }
            Err(err) => {
                // Said once, and tried less and less often: a disk that is full stays so.
                if self.save_fails == 0 {
                    self.problem(format!("The settings could not be saved, and are tried again: {err}"));
                }
                let again = now + (SAVE_AGAIN_MS << self.save_fails.min(7));
                self.save_fails += 1;
                Some(again)
            }
        };
    }

    /// Time passed. Moves audio along, ends a pause that ran out, purges when due.
    pub fn tick(&mut self, now: UnixMillis) {
        if let Some(recording) = &mut self.recording {
            recording.pull(self.audio.as_mut());
            if let Some(err) = self.audio.take_error() {
                self.problem(format!("The microphone stopped: {err}"));
                self.finish();
            } else if long_enough(&recording.pcm, self.settings.max_clip_secs) {
                // Cut here; `reconcile` starts the next clip while the tool is still listening.
                self.finish();
            }
        }
        self.reconcile(now);
        self.save_settings(now);
        // While recording too: an app can keep the microphone for days, and what is being
        // recorded is not among what is kept yet.
        if now >= self.next_purge {
            self.purge(now);
        }
    }

    /// How long the service may sleep when nothing else wakes it: a step while recording,
    /// else until a pause runs out or the purge is due.
    pub fn sleep(&self, now: UnixMillis) -> Duration {
        if self.recording.is_some() {
            return TICK;
        }
        let mut wake = self.next_purge.min(self.save_at.unwrap_or(UnixMillis::MAX));
        if let Pause::Until { at } = self.settings.pause {
            wake = wake.min(at);
        }
        Duration::from_millis((wake - now).max(0) as u64)
    }

    fn reconcile(&mut self, now: UnixMillis) {
        let pause = self.settings.pause.at(now);
        if pause != self.settings.pause {
            self.update_settings(|s| s.pause = pause);
        }

        // While paused there is no verdict at all. The app in front is only asked for when
        // someone has the microphone.
        let paused = pause.is_active(now);
        let front = if paused || self.holders.holders.is_empty() {
            None
        } else {
            self.frontmost.frontmost().and_then(|app| app.bundle_id)
        };
        let verdict = (!paused).then(|| self.settings.verdict(&self.holders, front.as_deref()));

        self.note_unrecorded(verdict.as_ref(), now);

        match (&verdict, self.recording.as_ref().map(|recording| recording.meeting)) {
            // Opening the microphone would have the system ask for it here, in the middle of
            // what the person is doing.
            (Some(Verdict::Record { .. } | Verdict::Meeting { .. }), None) if !(self.may_open)() => {}
            (Some(Verdict::Record { app, trigger }), None) => {
                self.start(app.clone(), trigger.clone(), front, false, now);
            }
            (Some(Verdict::Meeting { app, trigger }), None) => {
                self.start(Some(app.clone()), trigger.clone(), front, true, now);
            }
            // The verdict is a meeting only once no dictation is left. The dictation's clip
            // ends with the dictation, and what follows is the meeting's, under its name.
            (Some(Verdict::Meeting { app, trigger }), Some(false)) => {
                self.finish();
                self.start(Some(app.clone()), trigger.clone(), front, true, now);
            }
            // Recording goes on for the app it began for, whoever else joins.
            (Some(Verdict::Record { .. } | Verdict::Meeting { .. }), Some(_)) | (_, None) => {}
            // Among the rest: the headphones came off in a meeting. What follows would have
            // the others in it.
            (_, Some(_)) => {
                // Why a recording ended is asked afterwards, of a meeting that went on longer
                // than its clips: the log says what the verdict became and how many apps then
                // had the microphone. No app is named: which ones a person had open, with the
                // time of day, is not the log's to keep.
                let why = match &verdict {
                    Some(Verdict::Idle) => "nobody has the microphone",
                    Some(Verdict::Blocked { .. }) => "an app that is never recorded",
                    Some(Verdict::Speakers { .. }) => "a meeting with the sound on speakers",
                    Some(Verdict::NotAllowed) => "no app speech is kept for",
                    Some(Verdict::Record { .. } | Verdict::Meeting { .. }) | None => "paused",
                };
                tracing::info!(why, holders = self.holders.holders.len(), "recording ended");
                self.finish();
            }
        }

        let status = match (&self.recording, pause, verdict) {
            (Some(Recording { meeting: true, app: Some(app), .. }), _, _) => Status::Meeting { app: app.clone() },
            (Some(recording), _, _) => Status::Recording { app: recording.app.clone() },
            (None, Pause::Until { at }, _) => Status::Paused { until: Some(at) },
            (None, Pause::Indefinite, _) => Status::Paused { until: None },
            (None, Pause::Off, Some(Verdict::Blocked { by })) => Status::Blocked { by },
            (None, Pause::Off, Some(Verdict::Speakers { by })) => Status::Speakers { by },
            (None, Pause::Off, _) => Status::Idle,
        };
        if self.status.as_ref() != Some(&status) {
            self.status = Some(status.clone());
            (self.events)(Event::Status { status });
        }
    }

    /// An app no list names has the microphone and nothing is recorded: its bundle ID and
    /// the day are kept, once for each time it takes the microphone, so that a person can
    /// be told and can choose. A system daemon has no app to name and is passed over.
    fn note_unrecorded(&mut self, verdict: Option<&Verdict>, now: UnixMillis) {
        let mut unknown: Vec<String> = Vec::new();
        if matches!(verdict, Some(Verdict::NotAllowed | Verdict::Speakers { .. })) && self.recording.is_none() {
            for id in self.holders.holders.iter().filter_map(|holder| holder.app_bundle_id.as_deref()) {
                if self.settings.rules.role(id).is_none() && !unknown.iter().any(|known| known == id) {
                    unknown.push(id.to_owned());
                }
            }
        }
        for id in unknown.iter().filter(|id| !self.unrecorded.contains(id)) {
            if let Err(err) = self.db.note_unrecorded(&crate::paths::local_date(now), id) {
                tracing::warn!(%err, "an app that was not recorded could not be noted");
            }
        }
        self.unrecorded = unknown;
    }

    fn start(
        &mut self,
        app: Option<String>,
        trigger: String,
        frontmost: Option<String>,
        meeting: bool,
        now: UnixMillis,
    ) {
        match self.audio.start(self.settings.input_device.as_deref()) {
            Ok(format) => {
                self.recording = Some(Recording {
                    started_at: now,
                    meeting,
                    app,
                    frontmost,
                    trigger,
                    resampler: Resampler::new(format.sample_rate, CLIP_RATE),
                    raw: Vec::new(),
                    pcm: Vec::new(),
                    peak: 0.0,
                    lost_before: self.audio.dropped_samples(),
                });
            }
            Err(err) => self.problem(format!("The microphone could not be opened: {err}")),
        }
    }

    /// Ends the recording, if any, and keeps it as a clip when there is speech in it.
    fn finish(&mut self) {
        let Some(mut recording) = self.recording.take() else { return };
        self.audio.stop();
        recording.pull(self.audio.as_mut());
        recording.resampler.finish(&mut recording.pcm);
        let recorded_ms = samples_to_ms(recording.pcm.len());
        let lost = self.audio.dropped_samples().saturating_sub(recording.lost_before);
        if lost > 0 {
            tracing::warn!(lost, recorded_ms, "the device gave samples faster than they were taken; the clip has gaps");
        }

        match self.keep(&recording) {
            Ok(Ok(clip)) => (self.events)(Event::ClipSaved { clip }),
            Ok(Err(reason)) => {
                (self.events)(Event::ClipDiscarded { reason, recorded_ms });
                if reason == Discard::Silent {
                    self.problem(
                        "The microphone gave only silence. Microphone access may be off for \
                         School of Voice: System Settings, Privacy & Security, Microphone."
                            .into(),
                    );
                }
            }
            Err(err) => self.problem(format!("A clip could not be saved: {err}")),
        }
    }

    fn keep(&mut self, recording: &Recording) -> Result<std::result::Result<Clip, Discard>> {
        let pcm = &recording.pcm;
        if recording.peak == 0.0 && pcm.len() >= CLIP_RATE as usize / 2 {
            return Ok(Err(Discard::Silent));
        }
        let speech = self.detector.speech_ranges(pcm);
        let Some(trimmed) = trim(pcm, &speech, ms_to_samples(PAD_MS), ms_to_samples(MAX_GAP_MS)) else {
            return Ok(Err(Discard::NoSpeech));
        };
        if samples_to_ms(trimmed.speech) < i64::from(self.settings.min_speech_ms) {
            return Ok(Err(Discard::TooShort));
        }

        let started_at = recording.started_at + samples_to_ms(trimmed.offset);
        let rel = self.paths.new_clip_path(started_at);
        let path = self.paths.resolve(&rel);
        if let Some(day) = path.parent() {
            std::fs::create_dir_all(day).at(day)?;
            crate::paths::owner_only(day)?;
        }
        opus_ogg::write(&path, &trimmed.pcm)?;

        let inserted = self.db.insert_clip(&NewClip {
            path: &rel,
            started_at,
            duration_ms: samples_to_ms(trimmed.pcm.len()),
            bundle_id: recording.app.as_deref(),
            frontmost_bundle_id: recording.frontmost.as_deref(),
            trigger: Some(&recording.trigger),
        });
        match inserted.and_then(|id| self.db.clip(id)) {
            Ok(Some(clip)) => Ok(Ok(clip)),
            Ok(None) => Err(crate::Error::Invalid("the clip's row vanished".into())),
            Err(err) => {
                // No audio without its row.
                let _ = std::fs::remove_file(&path);
                Err(err)
            }
        }
    }

    fn purge(&mut self, now: UnixMillis) {
        self.next_purge = now + PURGE_EVERY_MS;
        // While something is recorded this thread has the microphone to look after: it does not
        // wait for a database that is busy, and purges a little later.
        let recording = self.recording.is_some();
        if recording {
            let _ = self.db.conn().busy_timeout(Duration::from_millis(20));
        }
        let purged = retention::purge(&self.db, &self.paths, now, self.settings.retention_days);
        if recording {
            let _ = self.db.conn().busy_timeout(crate::db::BUSY_TIMEOUT);
        }
        match purged {
            Err(_) if recording => self.next_purge = now + PURGE_AGAIN_MS,
            Ok(report) => {
                if report.again {
                    self.next_purge = now + PURGE_AGAIN_MS;
                }
                (self.events)(Event::Purged { report });
            }
            Err(err) => self.problem(format!("Old clips could not be removed: {err}")),
        }
    }

    fn problem(&self, message: String) {
        tracing::warn!("{message}");
        (self.events)(Event::Problem { message });
    }
}

impl Recording {
    fn pull(&mut self, audio: &mut dyn AudioCapture) {
        self.raw.clear();
        audio.drain(&mut self.raw);
        for &sample in &self.raw {
            self.peak = self.peak.max(sample.abs());
        }
        self.resampler.process(&self.raw, &mut self.pcm);
    }
}

enum Input {
    Holders(MicSnapshot),
    /// Another app came to the front.
    Front,
    Command(Command),
}

/// What [`spawn`] needs from the app: where the data is, and the OS.
pub struct Deps {
    pub paths: DataPaths,
    pub mic: Arc<dyn MicActivity>,
    pub frontmost: Arc<dyn FrontmostApp>,
    /// Called on the service's thread: an audio stream stays on the thread that opened it.
    pub audio: Box<dyn FnOnce() -> Box<dyn AudioCapture> + Send>,
    pub events: EventSink,
    /// Whether the person was asked for the microphone: until then opening it is what asks,
    /// over whatever they are doing. Asked each time a recording would begin.
    pub may_open: Box<dyn Fn() -> bool + Send>,
}

/// The running service. Dropping it shuts the service down and waits for it.
pub struct CaptureHandle {
    tx: mpsc::Sender<Input>,
    thread: Option<JoinHandle<()>>,
}

impl CaptureHandle {
    pub fn send(&self, command: Command) {
        // A send fails only once the service is gone, and then there is nothing to command.
        let _ = self.tx.send(Input::Command(command));
    }

    pub fn pause(&self, pause: Pause) {
        self.send(Command::Pause(pause));
    }

    pub fn resume(&self) {
        self.send(Command::Resume);
    }

    /// Saves what is being recorded and stops.
    pub fn shutdown(mut self) {
        self.stop();
    }

    fn stop(&mut self) {
        if let Some(thread) = self.thread.take() {
            self.send(Command::Shutdown);
            let _ = thread.join();
        }
    }
}

impl Drop for CaptureHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Opens the database, subscribes to the microphone and starts the service's thread.
pub fn spawn(deps: Deps) -> Result<CaptureHandle> {
    let Deps { paths, mic, frontmost, audio, events, may_open } = deps;
    paths.ensure()?;
    let db = Db::open(&paths.db())?;

    let (tx, rx) = mpsc::channel();
    let sink = tx.clone();
    let front_tx = tx.clone();
    let subscription = mic.subscribe(Box::new(move |holders| {
        let _ = sink.send(Input::Holders(holders));
    }))?;

    let thread = std::thread::Builder::new()
        .name("capture".into())
        .spawn(move || {
            // Ends the subscription when the thread does.
            let _subscription = subscription;
            let mut engine = match Engine::new(paths, db, frontmost.clone(), audio(), events) {
                Ok(engine) => engine.opens_when(may_open),
                Err(err) => {
                    tracing::error!("the capture service could not start: {err}");
                    return;
                }
            };
            let mut polled = now_ms();
            match mic.snapshot() {
                Ok(holders) => engine.set_holders(holders, polled),
                Err(err) => engine.problem(format!("The microphone cannot be watched: {err}")),
            }
            // Asked to tell of another app coming to the front only while that can change
            // the verdict: through the day, with nobody on the microphone, a person goes
            // from app to app unwatched.
            let mut front_watch: Option<Subscription> = None;
            loop {
                let input = rx.recv_timeout(engine.sleep(now_ms()));
                let now = now_ms();
                match input {
                    Ok(Input::Holders(holders)) => engine.set_holders(holders, now),
                    // The step below takes the verdict again.
                    Ok(Input::Front) => {}
                    Ok(Input::Command(Command::Shutdown)) | Err(RecvTimeoutError::Disconnected) => {
                        engine.command(Command::Shutdown, now);
                        break;
                    }
                    Ok(Input::Command(command)) => engine.command(command, now),
                    Err(RecvTimeoutError::Timeout) => {}
                }
                engine.tick(now);
                if engine.is_recording() && now - polled >= HOLDER_POLL_MS {
                    polled = now;
                    if let Ok(holders) = mic.snapshot() {
                        engine.set_holders(holders, now);
                    }
                }
                if !engine.waits_on_front() {
                    front_watch = None;
                } else if front_watch.is_none() {
                    let sink = front_tx.clone();
                    let watch = frontmost.subscribe(Box::new(move || {
                        let _ = sink.send(Input::Front);
                    }));
                    match watch {
                        Ok(watch) => front_watch = Some(watch),
                        Err(err) => tracing::warn!("the app in front cannot be watched: {err}"),
                    }
                }
            }
        })
        .at("capture thread")?;

    Ok(CaptureHandle { tx, thread: Some(thread) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use sov_platform::{AppInfo, CaptureFormat, MicHolder, PlatformError};
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

    const T0: UnixMillis = 1_796_666_400_000;
    const DEVICE_RATE: u32 = 48_000;
    const VSCODE: &str = "com.microsoft.VSCode";
    const SAFARI: &str = "com.apple.Safari";

    #[derive(Default)]
    struct Mic {
        open: AtomicBool,
        opened: AtomicU32,
        fail: AtomicBool,
        /// What the device has for the next drain.
        pending: Mutex<Vec<f32>>,
        error: Mutex<Option<String>>,
    }

    struct FakeAudio(Arc<Mic>);

    impl AudioCapture for FakeAudio {
        fn start(&mut self, _device: Option<&str>) -> sov_platform::Result<CaptureFormat> {
            if self.0.fail.load(Ordering::SeqCst) {
                return Err(PlatformError::NoInputDevice);
            }
            self.0.open.store(true, Ordering::SeqCst);
            self.0.opened.fetch_add(1, Ordering::SeqCst);
            Ok(CaptureFormat { sample_rate: DEVICE_RATE })
        }
        fn drain(&mut self, out: &mut Vec<f32>) {
            out.append(&mut self.0.pending.lock().unwrap());
        }
        fn stop(&mut self) {
            self.0.open.store(false, Ordering::SeqCst);
        }
        fn take_error(&mut self) -> Option<String> {
            self.0.error.lock().unwrap().take()
        }
        fn dropped_samples(&self) -> u64 {
            0
        }
    }

    struct Front(Mutex<Option<String>>);

    impl FrontmostApp for Front {
        fn frontmost(&self) -> Option<AppInfo> {
            Some(AppInfo { pid: 1, bundle_id: self.0.lock().unwrap().clone(), name: None })
        }

        fn subscribe(&self, _sink: sov_platform::FrontSink) -> sov_platform::Result<Subscription> {
            Ok(Subscription::noop())
        }
    }

    struct Rig {
        _dir: tempfile::TempDir,
        paths: DataPaths,
        mic: Arc<Mic>,
        front: Arc<Front>,
        events: Arc<Mutex<Vec<Event>>>,
        engine: Engine,
    }

    /// A person who has left meetings out in Settings: what is asked of dictation alone.
    fn rig() -> Rig {
        rig_of(Some(Settings { record_meetings: false, ..Settings::default() }))
    }

    /// A rig with `settings` stored, or with none: a person on their first day.
    fn rig_of(settings: Option<Settings>) -> Rig {
        let dir = tempfile::tempdir().unwrap();
        let paths = DataPaths::new(dir.path());
        paths.ensure().unwrap();
        let db = Db::open(&paths.db()).unwrap();
        if let Some(settings) = settings {
            db.save_settings(&settings).unwrap();
        }
        let mic = Arc::new(Mic::default());
        let front = Arc::new(Front(Mutex::new(Some(VSCODE.into()))));
        let events = Arc::new(Mutex::new(Vec::new()));
        let sink = events.clone();
        let mut engine = Engine::new(
            paths.clone(),
            db,
            front.clone(),
            Box::new(FakeAudio(mic.clone())),
            Box::new(move |event| sink.lock().unwrap().push(event)),
        )
        .unwrap();
        // The first purge of an empty folder, out of the way.
        engine.tick(T0);
        Rig { _dir: dir, paths, mic, front, events, engine }
    }

    fn holder(app: &str) -> MicSnapshot {
        MicSnapshot {
            holders: vec![MicHolder {
                pid: 42,
                app_bundle_id: Some(app.into()),
                process_bundle_id: Some(format!("{app}.helper")),
                executable: None,
                outputs: Vec::new(),
            }],
            output: None,
        }
    }

    /// The same moment with the sound on headphones, or on speakers.
    fn on(mut snapshot: MicSnapshot, headphones: bool) -> MicSnapshot {
        snapshot.output = Some(SoundOutput { id: "out".into(), name: "Out".into(), headphones, own_speakers: false });
        snapshot
    }

    fn asked_for_meetings() -> Rig {
        let mut rig = rig();
        rig.engine.command(Command::UpdateSettings(Box::new(|s| s.record_meetings = true)), T0);
        *rig.front.0.lock().unwrap() = Some(SAFARI.into());
        rig
    }

    fn nobody() -> MicSnapshot {
        MicSnapshot::default()
    }

    /// What a microphone at the device's rate hears: room noise, with a voice-like buzz over
    /// the stretches marked `true`.
    fn sound(parts: &[(bool, u32)]) -> Vec<f32> {
        let mut seed = 99u32;
        let mut out = Vec::new();
        for &(voice, ms) in parts {
            for i in 0..(DEVICE_RATE as usize * ms as usize / 1000) {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let mut sample = ((seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5) * 0.004;
                if voice {
                    let t = i as f32 / DEVICE_RATE as f32;
                    let syllable = 0.55 + 0.45 * (2.0 * std::f32::consts::PI * 4.0 * t).sin();
                    sample += 0.2 * syllable * (2.0 * std::f32::consts::PI * 180.0 * t).sin();
                }
                out.push(sample);
            }
        }
        out
    }

    impl Rig {
        fn hear(&mut self, parts: &[(bool, u32)], at: UnixMillis) {
            self.mic.pending.lock().unwrap().extend(sound(parts));
            self.engine.tick(at);
        }

        fn statuses(&self) -> Vec<Status> {
            self.events
                .lock()
                .unwrap()
                .iter()
                .filter_map(|e| match e {
                    Event::Status { status } => Some(status.clone()),
                    _ => None,
                })
                .collect()
        }

        fn saved(&self) -> Vec<Clip> {
            self.events
                .lock()
                .unwrap()
                .iter()
                .filter_map(|e| match e {
                    Event::ClipSaved { clip } => Some(clip.clone()),
                    _ => None,
                })
                .collect()
        }

        fn discarded(&self) -> Vec<Discard> {
            self.events
                .lock()
                .unwrap()
                .iter()
                .filter_map(|e| match e {
                    Event::ClipDiscarded { reason, .. } => Some(*reason),
                    _ => None,
                })
                .collect()
        }

        fn problems(&self) -> usize {
            self.events.lock().unwrap().iter().filter(|e| matches!(e, Event::Problem { .. })).count()
        }

        fn rows(&self) -> i64 {
            Db::open(&self.paths.db()).unwrap().clip_totals().unwrap().count
        }
    }

    #[test]
    fn dictation_in_an_allowed_app_becomes_one_clip_with_its_details() {
        let mut rig = rig();

        rig.engine.set_holders(holder(VSCODE), T0);
        assert!(rig.mic.open.load(Ordering::SeqCst), "recording starts with dictation");
        rig.hear(&[(false, 600), (true, 2_000), (false, 900)], T0 + 3_500);
        rig.engine.set_holders(nobody(), T0 + 3_500);

        assert!(!rig.mic.open.load(Ordering::SeqCst), "and ends with it");
        assert_eq!(
            rig.statuses(),
            [Status::Idle, Status::Recording { app: Some(VSCODE.into()) }, Status::Idle]
        );
        let saved = rig.saved();
        assert_eq!(saved.len(), 1);
        let clip = &saved[0];
        assert_eq!(clip.bundle_id.as_deref(), Some(VSCODE));
        assert_eq!(clip.frontmost_bundle_id.as_deref(), Some(VSCODE));
        assert_eq!(clip.trigger.as_deref(), Some(VSCODE));
        // 2 s of speech with 200 ms kept on each side; it began 400 ms into the recording.
        assert!((2_250..=2_550).contains(&clip.duration_ms), "{} ms", clip.duration_ms);
        assert!((T0 + 300..=T0 + 500).contains(&clip.started_at), "{}", clip.started_at - T0);

        let file = rig.paths.resolve(&clip.path);
        let pcm = opus_ogg::read(&file).unwrap();
        assert_eq!(samples_to_ms(pcm.len()), clip.duration_ms);
        assert_eq!(rig.rows(), 1);
    }

    #[test]
    fn a_call_produces_no_clip() {
        for app in ["us.zoom.xos", "com.apple.FaceTime"] {
            let mut rig = rig();
            *rig.front.0.lock().unwrap() = Some(app.into());

            rig.engine.set_holders(holder(app), T0);
            rig.hear(&[(true, 3_000)], T0 + 3_000);
            rig.engine.set_holders(nobody(), T0 + 3_000);

            assert_eq!(rig.mic.opened.load(Ordering::SeqCst), 0, "{app}: the microphone is never opened");
            assert_eq!(rig.statuses(), [Status::Idle, Status::Blocked { by: app.into() }, Status::Idle]);
            assert_eq!(rig.rows(), 0);
            assert!(rig.paths.clips_dir().read_dir().unwrap().next().is_none());
        }
    }

    #[test]
    fn a_meeting_on_headphones_becomes_a_clip_of_ones_own_side_when_asked_for() {
        let mut rig = asked_for_meetings();

        rig.engine.set_holders(on(holder(SAFARI), true), T0);
        rig.hear(&[(false, 400), (true, 1_500), (false, 400)], T0 + 2_300);
        rig.engine.set_holders(on(nobody(), true), T0 + 2_300);

        assert_eq!(rig.statuses(), [Status::Idle, Status::Meeting { app: SAFARI.into() }, Status::Idle]);
        let saved = rig.saved();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].bundle_id.as_deref(), Some(SAFARI));
    }

    const TELEGRAM: &str = "ru.keepcoder.Telegram";

    #[test]
    fn a_chat_opened_beside_a_meeting_does_not_end_its_recording() {
        let mut rig = asked_for_meetings();

        rig.engine.set_holders(on(holder(SAFARI), true), T0);
        rig.hear(&[(false, 400), (true, 1_500)], T0 + 1_900);
        // The person reads a chat; the meeting goes on in the browser.
        *rig.front.0.lock().unwrap() = Some(TELEGRAM.into());
        rig.hear(&[(true, 1_500), (false, 400)], T0 + 3_800);
        assert_eq!(rig.statuses(), [Status::Idle, Status::Meeting { app: SAFARI.into() }]);

        // A call in the chat app is another matter: it has the microphone itself.
        let mut both = on(holder(SAFARI), true);
        both.holders.extend(holder(TELEGRAM).holders);
        rig.engine.set_holders(both, T0 + 3_800);
        assert_eq!(rig.statuses().last(), Some(&Status::Blocked { by: TELEGRAM.into() }));
        assert_eq!(rig.saved().len(), 1, "what was said before the call is kept, and nothing of the call");
        assert!(!rig.engine.is_recording());
    }

    #[test]
    fn the_verdict_is_taken_again_when_another_app_comes_to_the_front() {
        const DICTATION: &str = "com.superduper.superwhisper";
        let mut rig = rig();
        assert!(!rig.engine.waits_on_front(), "nobody on the microphone: no app is watched");

        // Dictation with a chat in front is not kept.
        *rig.front.0.lock().unwrap() = Some(TELEGRAM.into());
        rig.engine.set_holders(holder(DICTATION), T0);
        assert_eq!(rig.statuses().last(), Some(&Status::Blocked { by: TELEGRAM.into() }));
        assert!(rig.engine.waits_on_front());

        // The person goes to their notes with the tool still listening: the service is told
        // of it, takes a step, and the dictation is recorded from there.
        *rig.front.0.lock().unwrap() = Some("com.apple.Notes".into());
        rig.engine.tick(T0 + 500);
        assert_eq!(rig.statuses().last(), Some(&Status::Recording { app: Some("com.apple.Notes".into()) }));
        assert!(!rig.engine.waits_on_front(), "a recording asks at every step");

        rig.engine.set_holders(nobody(), T0 + 600);
        assert!(!rig.engine.waits_on_front());
    }

    #[test]
    fn a_meeting_is_not_recorded_unasked_or_on_speakers_and_a_private_call_never() {
        // Not asked for, on headphones.
        let mut rig = rig();
        *rig.front.0.lock().unwrap() = Some(SAFARI.into());
        rig.engine.set_holders(on(holder(SAFARI), true), T0);
        rig.hear(&[(true, 2_000)], T0 + 2_000);
        assert_eq!(rig.statuses().last(), Some(&Status::Blocked { by: SAFARI.into() }));
        assert_eq!(rig.mic.opened.load(Ordering::SeqCst), 0);

        // Asked for: on speakers, with no output known, and in a private call on headphones.
        for (moment, status) in [
            (on(holder(SAFARI), false), Status::Speakers { by: SAFARI.into() }),
            (holder(SAFARI), Status::Speakers { by: SAFARI.into() }),
            (on(holder("com.apple.FaceTime"), true), Status::Blocked { by: "com.apple.FaceTime".into() }),
        ] {
            let mut rig = asked_for_meetings();
            rig.engine.set_holders(moment, T0);
            rig.hear(&[(true, 2_000)], T0 + 2_000);
            assert_eq!(rig.statuses().last(), Some(&status));
            assert_eq!(rig.mic.opened.load(Ordering::SeqCst), 0, "{status:?}: the microphone is never opened");
            assert_eq!(rig.rows(), 0);
        }
    }

    #[test]
    fn on_the_first_day_a_meeting_is_recorded_on_headphones_and_never_on_speakers() {
        // Nothing chosen yet. On headphones the person's own side is recorded.
        let mut rig = rig_of(None);
        *rig.front.0.lock().unwrap() = Some(SAFARI.into());
        rig.engine.set_holders(on(holder(SAFARI), true), T0);
        rig.hear(&[(false, 300), (true, 1_500), (false, 300)], T0 + 2_100);
        assert_eq!(rig.statuses().last(), Some(&Status::Meeting { app: SAFARI.into() }));
        rig.engine.set_holders(nobody(), T0 + 2_100);
        assert_eq!(rig.saved().len(), 1);

        // On speakers, with no output known, and in a private call on headphones: the
        // others would be heard, or the call is nobody's to record. The microphone stays shut.
        for (moment, status) in [
            (on(holder(SAFARI), false), Status::Speakers { by: SAFARI.into() }),
            (holder(SAFARI), Status::Speakers { by: SAFARI.into() }),
            (on(holder("com.apple.FaceTime"), true), Status::Blocked { by: "com.apple.FaceTime".into() }),
        ] {
            let mut rig = rig_of(None);
            *rig.front.0.lock().unwrap() = Some(SAFARI.into());
            rig.engine.set_holders(moment, T0);
            rig.hear(&[(true, 2_000)], T0 + 2_000);
            assert_eq!(rig.statuses().last(), Some(&status));
            assert_eq!(rig.mic.opened.load(Ordering::SeqCst), 0, "{status:?}: the microphone is never opened");
            assert_eq!(rig.rows(), 0);
        }
    }

    #[test]
    fn an_app_no_list_names_is_recorded_in_front_on_headphones_and_else_noted_by_name_once_each_time() {
        let mut rig = rig();
        let day = crate::paths::local_date(T0);
        let unrecorded = |rig: &Rig| Db::open(&rig.paths.db()).unwrap().unrecorded(&day, &day).unwrap();
        // Behind another app it may be anything that listens: nothing of it is heard.
        *rig.front.0.lock().unwrap() = Some("com.apple.Notes".into());

        rig.engine.set_holders(holder("com.example.NewEditor"), T0);
        rig.hear(&[(true, 2_000)], T0 + 2_000);
        assert_eq!(rig.mic.opened.load(Ordering::SeqCst), 0, "nothing of it is heard");
        assert_eq!(unrecorded(&rig), [("com.example.NewEditor".to_owned(), 1)], "once, however long it holds the microphone");
        rig.engine.set_holders(nobody(), T0 + 2_000);
        rig.engine.set_holders(holder("com.example.NewEditor"), T0 + 5_000);
        assert_eq!(unrecorded(&rig), [("com.example.NewEditor".to_owned(), 2)]);
        rig.engine.set_holders(nobody(), T0 + 6_000);

        // A call app is refused, not unknown, and a daemon has no app to name: neither is noted.
        rig.engine.set_holders(holder("com.apple.FaceTime"), T0 + 7_000);
        let mut daemon = holder("com.apple.corespeechd");
        daemon.holders[0].app_bundle_id = None;
        rig.engine.set_holders(daemon, T0 + 8_000);
        rig.engine.set_holders(nobody(), T0 + 9_000);
        assert_eq!(unrecorded(&rig).len(), 1);

        // Chosen for dictation, it is recorded wherever it is and no longer noted.
        rig.engine.command(Command::UpdateSettings(Box::new(|s| s.rules.choose("com.example.NewEditor", crate::policy::Role::Dictation))), T0 + 9_000);
        rig.engine.set_holders(holder("com.example.NewEditor"), T0 + 10_000);
        rig.hear(&[(false, 300), (true, 1_500), (false, 300)], T0 + 12_100);
        rig.engine.set_holders(nobody(), T0 + 12_100);
        assert_eq!(rig.saved().len(), 1);
        assert_eq!(unrecorded(&rig), [("com.example.NewEditor".to_owned(), 2)]);

        // The call case: another new app, in front with the microphone and the sound on
        // speakers. It may be a call app no list knows: nothing is heard, and it is noted.
        *rig.front.0.lock().unwrap() = Some("com.example.NewCalls".into());
        rig.engine.set_holders(on(holder("com.example.NewCalls"), false), T0 + 15_000);
        rig.hear(&[(true, 1_500)], T0 + 16_500);
        assert_eq!((rig.saved().len(), rig.statuses().last()), (1, Some(&Status::Idle)));
        assert_eq!(unrecorded(&rig), [("com.example.NewEditor".to_owned(), 2), ("com.example.NewCalls".to_owned(), 1)]);
        let mut playing = on(holder("com.example.NewCalls"), false);
        playing.holders[0].outputs = playing.output.clone().into_iter().collect();
        rig.engine.set_holders(nobody(), T0 + 16_600);
        rig.engine.set_holders(playing, T0 + 16_700);
        assert_eq!(rig.statuses().last(), Some(&Status::Speakers { by: "com.example.NewCalls".into() }), "the menu says why");
        assert_eq!(unrecorded(&rig)[0..2].iter().map(|(_, times)| *times).collect::<Vec<_>>(), [2, 2]);
        rig.engine.set_holders(nobody(), T0 + 17_000);

        // On headphones nobody but the person is heard, whatever the app is: it is recorded
        // with no choice made, and there is nothing to note.
        *rig.front.0.lock().unwrap() = Some("com.example.NewChat".into());
        rig.engine.set_holders(on(holder("com.example.NewChat"), true), T0 + 20_000);
        assert_eq!(rig.statuses().last(), Some(&Status::Recording { app: Some("com.example.NewChat".into()) }));
        rig.hear(&[(false, 300), (true, 1_500), (false, 300)], T0 + 22_100);
        rig.engine.set_holders(nobody(), T0 + 22_100);
        assert_eq!(rig.saved().len(), 2);
        assert_eq!(unrecorded(&rig).len(), 2, "the new app in front is not among the ones passed over");
        // Its clip names it, which is how the app comes to remember it for Settings.
        assert_eq!(rig.saved().last().and_then(|clip| clip.bundle_id.clone()).as_deref(), Some("com.example.NewChat"));
    }

    #[test]
    fn taking_the_headphones_off_in_a_meeting_ends_the_recording_there() {
        let mut rig = asked_for_meetings();
        rig.engine.set_holders(on(holder(SAFARI), true), T0);
        rig.hear(&[(false, 300), (true, 1_500), (false, 300)], T0 + 2_100);

        rig.engine.set_holders(on(holder(SAFARI), false), T0 + 2_100);
        assert!(!rig.mic.open.load(Ordering::SeqCst), "the others would be heard from here on");
        assert_eq!(rig.statuses().last(), Some(&Status::Speakers { by: SAFARI.into() }));
        assert_eq!(rig.saved().len(), 1, "what was said on headphones is kept");

        // Back on, the rest of the meeting is recorded again.
        rig.engine.set_holders(on(holder(SAFARI), true), T0 + 5_000);
        assert!(rig.mic.open.load(Ordering::SeqCst));
        assert_eq!(rig.statuses().last(), Some(&Status::Meeting { app: SAFARI.into() }));
    }

    #[test]
    fn dictation_that_ends_in_a_meeting_ends_its_clip_and_the_meeting_gets_its_own() {
        let mut rig = asked_for_meetings();
        *rig.front.0.lock().unwrap() = Some(VSCODE.into());
        let mut both = on(holder(VSCODE), true);
        both.holders.extend(holder(SAFARI).holders);
        rig.engine.set_holders(both, T0);
        rig.hear(&[(false, 300), (true, 1_500), (false, 300)], T0 + 2_100);
        assert_eq!(rig.statuses().last(), Some(&Status::Recording { app: Some(VSCODE.into()) }));

        // The dictation tool lets go, and the meeting goes on.
        rig.engine.set_holders(on(holder(SAFARI), true), T0 + 2_100);
        assert_eq!(rig.statuses().last(), Some(&Status::Meeting { app: SAFARI.into() }), "the menu says what is recorded");
        rig.hear(&[(true, 1_500)], T0 + 3_600);
        rig.engine.set_holders(on(nobody(), true), T0 + 3_600);

        let apps: Vec<Option<String>> = rig.saved().into_iter().map(|clip| clip.bundle_id).collect();
        assert_eq!(apps, [Some(VSCODE.into()), Some(SAFARI.into())]);

        // Dictation that begins in a meeting joins the recording there is.
        rig.engine.set_holders(on(holder(SAFARI), true), T0 + 5_000);
        let mut both = on(holder(SAFARI), true);
        both.holders.extend(holder(VSCODE).holders);
        rig.engine.set_holders(both, T0 + 5_100);
        assert_eq!(rig.statuses().last(), Some(&Status::Meeting { app: SAFARI.into() }));
        assert_eq!(rig.mic.opened.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn the_app_is_told_when_the_sound_goes_somewhere_else_and_only_then() {
        let mut rig = rig();
        let outputs = |rig: &Rig| -> Vec<Option<bool>> {
            let events = rig.events.lock().unwrap();
            events
                .iter()
                .filter_map(|event| match event {
                    Event::Output { output } => Some(output.as_ref().map(|output| output.headphones)),
                    _ => None,
                })
                .collect()
        };
        rig.engine.set_holders(MicSnapshot::default(), T0);
        assert_eq!(outputs(&rig), [], "no output before, none now");

        rig.engine.set_holders(on(MicSnapshot::default(), false), T0);
        // Someone takes the microphone and lets go of it: the sound has not moved.
        rig.engine.set_holders(on(holder(VSCODE), false), T0 + 100);
        rig.engine.set_holders(on(MicSnapshot::default(), false), T0 + 200);
        assert_eq!(outputs(&rig), [Some(false)]);

        rig.engine.set_holders(on(MicSnapshot::default(), true), T0 + 300);
        rig.engine.set_holders(MicSnapshot::default(), T0 + 400);
        assert_eq!(outputs(&rig), [Some(false), Some(true), None]);
    }

    #[test]
    fn turning_meetings_off_in_a_meeting_ends_the_recording_there() {
        let mut rig = asked_for_meetings();
        rig.engine.set_holders(on(holder(SAFARI), true), T0);
        rig.hear(&[(true, 1_500)], T0 + 1_500);

        rig.engine.command(Command::UpdateSettings(Box::new(|s| s.record_meetings = false)), T0 + 1_500);
        assert!(!rig.mic.open.load(Ordering::SeqCst));
        assert_eq!(rig.statuses().last(), Some(&Status::Blocked { by: SAFARI.into() }));
        assert_eq!(rig.saved().len(), 1);
    }

    #[test]
    fn a_call_that_starts_during_dictation_ends_the_recording_there() {
        let mut rig = rig();
        rig.engine.set_holders(holder(VSCODE), T0);
        rig.hear(&[(false, 300), (true, 1_500), (false, 300)], T0 + 2_100);

        let mut both = holder(VSCODE);
        both.holders.extend(holder("us.zoom.xos").holders);
        rig.engine.set_holders(both, T0 + 2_100);

        assert!(!rig.mic.open.load(Ordering::SeqCst));
        assert_eq!(rig.statuses().last(), Some(&Status::Blocked { by: "us.zoom.xos".into() }));
        assert_eq!(rig.saved().len(), 1, "what was dictated before the call is kept");
    }

    #[test]
    fn silence_is_not_kept() {
        let mut rig = rig();
        rig.engine.set_holders(holder(VSCODE), T0);
        rig.hear(&[(false, 2_500)], T0 + 2_500);
        rig.engine.set_holders(nobody(), T0 + 2_500);

        assert_eq!(rig.discarded(), [Discard::NoSpeech]);
        assert_eq!(rig.rows(), 0);
        assert_eq!(rig.problems(), 0);
    }

    #[test]
    fn a_word_too_short_is_not_kept() {
        let mut rig = rig();
        rig.engine.set_holders(holder(VSCODE), T0);
        rig.hear(&[(false, 800), (true, 200), (false, 800)], T0 + 1_800);
        rig.engine.set_holders(nobody(), T0 + 1_800);

        assert_eq!(rig.discarded(), [Discard::TooShort]);
        assert_eq!(rig.rows(), 0);
    }

    #[test]
    fn a_microphone_that_gives_zeros_is_reported() {
        let mut rig = rig();
        rig.engine.set_holders(holder(VSCODE), T0);
        rig.mic.pending.lock().unwrap().extend(vec![0.0; DEVICE_RATE as usize * 2]);
        rig.engine.tick(T0 + 2_000);
        rig.engine.set_holders(nobody(), T0 + 2_000);

        assert_eq!(rig.discarded(), [Discard::Silent]);
        assert_eq!(rig.problems(), 1);
        assert_eq!(rig.rows(), 0);
    }

    #[test]
    fn nothing_is_recorded_while_paused_and_resuming_picks_dictation_up() {
        let mut rig = rig();
        rig.engine.command(Command::Pause(Pause::Indefinite), T0);
        rig.engine.set_holders(holder(VSCODE), T0 + 10);
        assert_eq!(rig.mic.opened.load(Ordering::SeqCst), 0);
        assert_eq!(rig.statuses().last(), Some(&Status::Paused { until: None }));

        rig.engine.command(Command::Resume, T0 + 20);
        assert!(rig.mic.open.load(Ordering::SeqCst), "the tool is still listening");

        // Pausing in the middle keeps nothing more.
        rig.hear(&[(true, 1_000)], T0 + 1_000);
        rig.engine.command(Command::Pause(Pause::Indefinite), T0 + 1_000);
        assert!(!rig.mic.open.load(Ordering::SeqCst));
        assert_eq!(rig.saved().len(), 1);
    }

    #[test]
    fn a_pause_closes_the_microphone_before_it_is_written_and_is_written_again_until_it_is() {
        let mut rig = rig();
        rig.engine.set_holders(holder(VSCODE), T0);
        rig.engine.db.conn().busy_timeout(Duration::from_millis(1)).unwrap();
        let other = Db::open(&rig.paths.db()).unwrap();
        other.conn().execute_batch("BEGIN IMMEDIATE").unwrap();
        // The database is busy: nothing more is heard all the same, and the person is told
        // that the pause would not outlive the app.
        rig.engine.command(Command::Pause(Pause::Indefinite), T0 + 100);
        assert!(!rig.mic.open.load(Ordering::SeqCst));
        assert_eq!(rig.statuses().last(), Some(&Status::Paused { until: None }));
        assert_eq!(rig.problems(), 1);
        assert_eq!(rig.engine.sleep(T0 + 100), Duration::from_millis(SAVE_AGAIN_MS as u64));
        other.conn().execute_batch("ROLLBACK").unwrap();
        assert_eq!(other.load_settings().unwrap().pause, Pause::Off);
        rig.engine.tick(T0 + 100 + SAVE_AGAIN_MS);
        assert_eq!(other.load_settings().unwrap().pause, Pause::Indefinite);
    }

    #[test]
    fn settings_that_cannot_be_saved_are_cried_over_once_and_tried_less_and_less() {
        let mut rig = rig();
        rig.engine.db.conn().busy_timeout(Duration::from_millis(1)).unwrap();
        let other = Db::open(&rig.paths.db()).unwrap();
        other.conn().execute_batch("BEGIN IMMEDIATE").unwrap();
        rig.engine.command(Command::Pause(Pause::Indefinite), T0);
        let mut now = T0;
        let mut waits = Vec::new();
        for _ in 0..3 {
            let wait = rig.engine.sleep(now).as_millis() as i64;
            waits.push(wait);
            now += wait;
            rig.engine.tick(now);
        }
        assert_eq!((waits, rig.problems()), (vec![SAVE_AGAIN_MS, 2 * SAVE_AGAIN_MS, 4 * SAVE_AGAIN_MS], 1));
    }

    #[test]
    fn a_call_is_told_of_whatever_the_service_does() {
        let mut rig = rig();
        let calls = |rig: &Rig| -> Vec<(Vec<String>, Option<String>)> {
            let events = rig.events.lock().unwrap();
            events.iter().filter_map(|event| if let Event::Calls { now, begun } = event { Some((now.clone(), begun.clone())) } else { None }).collect()
        };
        // Paused: no verdict is taken, and the status stays as it was.
        rig.engine.command(Command::Pause(Pause::Indefinite), T0);
        rig.engine.set_holders(holder("com.apple.FaceTime"), T0 + 1_000);
        assert_eq!(calls(&rig), [(vec!["com.apple.FaceTime".to_owned()], Some("com.apple.FaceTime".to_owned()))]);
        rig.engine.set_holders(nobody(), T0 + 2_000);
        assert_eq!(calls(&rig).last(), Some(&(vec![], None)));
        rig.engine.command(Command::Resume, T0 + 3_000);

        // An app no list names, on speakers; and a second one beside a tab that has had the
        // microphone all day.
        rig.engine.set_holders(on(holder("com.example.Calls"), false), T0 + 4_000);
        assert_eq!(calls(&rig).last().and_then(|(_, begun)| begun.as_deref()), Some("com.example.Calls"));
        let tab = on(holder(SAFARI), false);
        rig.engine.set_holders(tab.clone(), T0 + 5_000);
        let mut both = tab;
        both.holders.push(MicHolder { pid: 43, ..holder("us.zoom.xos").holders[0].clone() });
        rig.engine.set_holders(both, T0 + 6_000);
        assert_eq!(calls(&rig).last(), Some(&(vec![SAFARI.to_owned(), "us.zoom.xos".to_owned()], Some("us.zoom.xos".to_owned()))));

        // Dictation is no call.
        let told = calls(&rig).len();
        rig.engine.set_holders(nobody(), T0 + 7_000);
        rig.engine.set_holders(holder(VSCODE), T0 + 8_000);
        assert_eq!(calls(&rig).len(), told + 1, "only that they are over");
    }

    #[test]
    fn a_purge_does_not_keep_the_microphone_waiting_for_a_database_that_is_busy() {
        let mut rig = rig();
        rig.engine.set_holders(holder(VSCODE), T0);
        let other = Db::open(&rig.paths.db()).unwrap();
        other.conn().execute_batch("BEGIN IMMEDIATE").unwrap();
        let began = std::time::Instant::now();
        rig.hear(&[(true, 1_000)], T0 + PURGE_EVERY_MS);
        assert!(began.elapsed() < Duration::from_secs(1), "{:?}", began.elapsed());
        assert!(rig.engine.is_recording() && rig.problems() == 0);
        other.conn().execute_batch("ROLLBACK").unwrap();
        // It is made up for a little later.
        let purges = |rig: &Rig| rig.events.lock().unwrap().iter().filter(|event| matches!(event, Event::Purged { .. })).count();
        let before = purges(&rig);
        rig.hear(&[(true, 1_000)], T0 + PURGE_EVERY_MS + PURGE_AGAIN_MS);
        assert_eq!(purges(&rig), before + 1);
    }

    #[test]
    fn nothing_is_opened_before_the_person_was_asked_for_the_microphone() {
        // On the first day, with the setup not done: opening the microphone is what asks.
        let mut rig = rig();
        let asked = std::rc::Rc::new(std::cell::Cell::new(false));
        let answer = asked.clone();
        rig.engine = rig.engine.opens_when(move || answer.get());
        rig.engine.set_holders(holder(VSCODE), T0);
        rig.engine.tick(T0 + 1_000);
        assert_eq!((rig.mic.opened.load(Ordering::SeqCst), rig.problems()), (0, 0));
        assert_eq!(rig.statuses(), [Status::Idle]);
        // Answered while the dictation goes on: it is recorded from here.
        asked.set(true);
        rig.engine.tick(T0 + 2_000);
        assert!(rig.mic.open.load(Ordering::SeqCst));
    }

    #[test]
    fn a_pause_until_ends_by_itself_and_is_remembered_until_then() {
        let mut rig = rig();
        rig.engine.command(Command::Pause(Pause::Until { at: T0 + 60_000 }), T0);
        assert_eq!(rig.statuses().last(), Some(&Status::Paused { until: Some(T0 + 60_000) }));
        assert_eq!(rig.engine.sleep(T0), Duration::from_millis(60_000));
        assert_eq!(
            Db::open(&rig.paths.db()).unwrap().load_settings().unwrap().pause,
            Pause::Until { at: T0 + 60_000 }
        );

        rig.engine.tick(T0 + 60_000);
        assert_eq!(rig.statuses().last(), Some(&Status::Idle));
        assert_eq!(Db::open(&rig.paths.db()).unwrap().load_settings().unwrap().pause, Pause::Off);
    }

    #[test]
    fn a_clip_near_its_longest_is_cut_at_a_pause_and_not_before() {
        let mut rig = rig();
        rig.engine.command(Command::UpdateSettings(Box::new(|s| s.max_clip_secs = 20)), T0);
        rig.engine.set_holders(holder(VSCODE), T0);
        // A pause early in the clip cuts nothing: the clip has room for what follows.
        for step in 1..=80 {
            rig.hear(&[(step % 40 != 0, 100)], T0 + step * 100);
        }
        assert_eq!(rig.mic.opened.load(Ordering::SeqCst), 1, "8 s in, pauses and all");
        // In its last quarter, speech goes on to 16 s and then stops for half a second.
        for step in 81..=160 {
            rig.hear(&[(true, 100)], T0 + step * 100);
        }
        assert_eq!(rig.mic.opened.load(Ordering::SeqCst), 1, "no pause yet, and not yet 20 s");
        for step in 161..=166 {
            rig.hear(&[(false, 100)], T0 + step * 100);
        }
        assert_eq!(rig.mic.opened.load(Ordering::SeqCst), 2, "cut at the pause, 3 s before its longest");
        assert!(rig.engine.is_recording(), "the tool is still listening, and the next clip has begun");
        rig.engine.set_holders(nobody(), T0 + 17_000);
        let first = &rig.saved()[0];
        assert!((16_000..17_000).contains(&first.duration_ms), "{first:?}");
    }

    #[test]
    fn a_long_recording_is_cut_into_clips() {
        let mut rig = rig();
        // The shortest length a clip can be cut at.
        rig.engine.command(Command::UpdateSettings(Box::new(|s| s.max_clip_secs = 10)), T0);
        rig.engine.set_holders(holder(VSCODE), T0);
        // In the service's own steps: a clip runs over by one step at most.
        for step in 1..=125 {
            rig.hear(&[(true, 100)], T0 + step * 100);
        }
        assert!(rig.engine.is_recording(), "the tool is still listening, and the next clip has begun");
        rig.engine.set_holders(nobody(), T0 + 12_500);

        let saved = rig.saved();
        assert_eq!(saved.len(), 2, "10 s and the rest");
        assert!(saved.iter().all(|clip| clip.duration_ms <= 10_200), "{saved:?}");
        assert!(saved[1].started_at > saved[0].started_at + 9_900, "{saved:?}");
        assert_eq!(rig.mic.opened.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn a_microphone_that_cannot_be_opened_is_a_problem_not_a_crash() {
        let mut rig = rig();
        rig.mic.fail.store(true, Ordering::SeqCst);
        rig.engine.set_holders(holder(VSCODE), T0);
        assert!(!rig.engine.is_recording());
        assert_eq!(rig.problems(), 1);

        // The next dictation works again.
        rig.mic.fail.store(false, Ordering::SeqCst);
        rig.engine.set_holders(nobody(), T0 + 100);
        rig.engine.set_holders(holder(VSCODE), T0 + 200);
        assert!(rig.engine.is_recording());
    }

    #[test]
    fn a_device_error_ends_the_recording_and_keeps_what_was_said() {
        let mut rig = rig();
        rig.engine.set_holders(holder(VSCODE), T0);
        rig.hear(&[(true, 1_500)], T0 + 1_500);
        *rig.mic.error.lock().unwrap() = Some("device unplugged".into());
        rig.engine.tick(T0 + 1_600);

        assert_eq!(rig.saved().len(), 1);
        assert_eq!(rig.problems(), 1);
    }

    #[test]
    fn shutting_down_keeps_what_is_being_recorded() {
        let mut rig = rig();
        rig.engine.set_holders(holder(VSCODE), T0);
        rig.hear(&[(true, 1_200)], T0 + 1_200);
        rig.engine.command(Command::Shutdown, T0 + 1_200);

        assert!(!rig.mic.open.load(Ordering::SeqCst));
        assert_eq!(rig.saved().len(), 1);
    }

    #[test]
    fn the_purge_runs_at_the_start_and_every_six_hours_while_idle() {
        let mut rig = rig();
        let old = rig.paths.resolve("clips/2026-11-20/101500-000.opus");
        let plant = |path: &std::path::Path, age_days: i64, now: UnixMillis| {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, b"x").unwrap();
            let at = std::time::UNIX_EPOCH + Duration::from_millis((now - age_days * 86_400_000) as u64);
            std::fs::File::options().write(true).open(path).unwrap().set_modified(at).unwrap();
        };
        plant(&old, 8, T0);

        let purges = |rig: &Rig| -> Vec<u64> {
            let events = rig.events.lock().unwrap();
            events.iter().filter_map(|e| if let Event::Purged { report } = e { Some(report.files) } else { None }).collect()
        };

        rig.engine.tick(T0 + PURGE_EVERY_MS - 1);
        assert!(old.exists(), "not due yet");
        assert_eq!(purges(&rig), [0], "the one at the start found nothing, and said so: the app's log goes on that word");
        rig.engine.tick(T0 + PURGE_EVERY_MS);
        assert!(!old.exists());
        assert_eq!(purges(&rig), [0, 1]);

        // Less is to be kept: at once, and not at the next purge.
        plant(&old, 3, T0 + PURGE_EVERY_MS);
        rig.engine.command(Command::UpdateSettings(Box::new(|s| s.retention_days = 2)), T0 + PURGE_EVERY_MS + 1_000);
        rig.engine.tick(T0 + PURGE_EVERY_MS + 1_000);
        assert!(!old.exists());
        rig.engine.command(Command::UpdateSettings(Box::new(|s| s.retention_days = 7)), T0 + PURGE_EVERY_MS + 2_000);

        // An app that keeps the microphone for days does not keep what is due to go.
        plant(&old, 8, T0 + PURGE_EVERY_MS);
        rig.engine.set_holders(holder(VSCODE), T0 + PURGE_EVERY_MS);
        rig.hear(&[(true, 1_000)], T0 + 2 * PURGE_EVERY_MS + 1_000);
        assert!(rig.engine.is_recording() && !old.exists());
        assert_eq!(purges(&rig), [0, 1, 1, 1]);
    }

    #[test]
    fn the_service_runs_on_its_own_thread_and_stops_cleanly() {
        struct NoMic;
        impl MicActivity for NoMic {
            fn snapshot(&self) -> sov_platform::Result<MicSnapshot> {
                Ok(MicSnapshot::default())
            }
            fn subscribe(&self, _sink: sov_platform::MicSink) -> sov_platform::Result<sov_platform::Subscription> {
                Ok(sov_platform::Subscription::noop())
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let (tx, rx) = mpsc::channel();
        let mic = Arc::new(Mic::default());
        let handle = spawn(Deps {
            paths: DataPaths::new(dir.path().join("data")),
            mic: Arc::new(NoMic),
            frontmost: Arc::new(Front(Mutex::new(None))),
            audio: Box::new(move || Box::new(FakeAudio(mic))),
            events: Box::new(move |event| {
                let _ = tx.send(event);
            }),
            may_open: Box::new(|| true),
        })
        .unwrap();

        let status = || loop {
            match rx.recv_timeout(Duration::from_secs(5)).unwrap() {
                Event::Status { status } => break status,
                Event::Purged { .. } => {}
                other => panic!("{other:?}"),
            }
        };
        assert_eq!(status(), Status::Idle);
        handle.pause(Pause::Indefinite);
        assert_eq!(status(), Status::Paused { until: None });
        handle.shutdown();
        assert!(dir.path().join("data/coach.db").exists());
    }
}
