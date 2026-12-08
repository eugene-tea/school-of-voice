//! The engines: the transcriber and the pronunciation scorer, as their authors publish
//! them, in a process of their own.
//!
//! Nothing of theirs is copied into this repository. `scoring/` pins the packages
//! (`uv.lock` holds the version and checksum of each), [`install`] builds a Python
//! environment from that lock inside the data folder, and [`Sidecar`] runs
//! `scoring/sidecar.py` in it and talks to it in lines of JSON. The process exists only
//! during the nightly run and while someone practises.
//!
//! The rest of the core sees two traits, [`Transcriber`] and [`Scorer`], so another engine,
//! or one that runs in this process, takes nothing but a new implementation.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{Error, IoContext, Result};

/// The name scores are stored under.
pub const SCORER: &str = "pronunciada";

const PYPROJECT: &str = include_str!("../../../scoring/pyproject.toml");
const LOCK: &str = include_str!("../../../scoring/uv.lock");
const SIDECAR: &str = include_str!("../../../scoring/sidecar.py");
const PYTHON_VERSION: &str = include_str!("../../../scoring/.python-version");

/// What the transcriber heard in a recording.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Transcript {
    pub model: String,
    pub language: String,
    pub language_probability: f64,
    pub segments: Vec<Segment>,
}

/// A stretch of speech the transcriber wrote down as one piece, times in seconds from the
/// start of the recording.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Segment {
    pub start: f64,
    pub end: f64,
    pub text: String,
    /// The mean log probability of its tokens: 0 is certain, below -1 is a guess.
    pub avg_logprob: f64,
    pub no_speech_prob: f64,
    /// High when the text repeats itself, which a transcriber does when it has lost the thread.
    pub compression_ratio: f64,
    #[serde(default)]
    pub words: Vec<HeardWord>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct HeardWord {
    /// As written, with the punctuation and space around it.
    pub word: String,
    pub start: f64,
    pub end: f64,
    pub probability: f64,
}

/// What the scorer said about a recording read against a text.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Scored {
    pub engine: String,
    /// The probability that a listener would accept the whole utterance.
    pub prob: f64,
    #[serde(default)]
    pub words: Vec<ScoredWord>,
    /// Notes of the engine: among them `oov:<word>` for a word it did not know and read by
    /// spelling rules.
    #[serde(default)]
    pub warnings: Vec<String>,
    pub audio: Option<AudioCheck>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct AudioCheck {
    /// `clipped`, `too_noisy`, `too_quiet`, `too_short`, `mostly_silence`, `not_heard`.
    #[serde(default)]
    pub issues: Vec<String>,
    /// The engine's own advice not to judge anything from this recording.
    #[serde(default)]
    pub retry_recommended: bool,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ScoredWord {
    pub text: String,
    /// The probability that a listener would accept the word.
    pub prob: f64,
    pub start: f64,
    pub end: f64,
    /// The word was not found in the recording at all.
    #[serde(default)]
    pub omitted: bool,
    pub stress_prob: Option<f64>,
    #[serde(default)]
    pub phones: Vec<ScoredPhone>,
    #[serde(default)]
    pub syllables: Vec<ScoredSyllable>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ScoredPhone {
    pub ipa: String,
    /// The probability that a listener would accept the sound.
    pub prob: f64,
    pub start: f64,
    pub end: f64,
    /// For a consonant: the probability that it came out as itself and not as the sound
    /// nearest to it. The first probability lets a near twin pass ("sink" for "think");
    /// this one does not.
    pub distinct: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ScoredSyllable {
    pub stress_expected: Option<i64>,
    pub stress_prob: Option<f64>,
}

pub trait Transcriber {
    /// `wav`: 16 kHz mono.
    fn transcribe(&mut self, wav: &Path) -> Result<Transcript>;
}

pub trait Scorer {
    /// `wav`: 16 kHz mono, someone saying `text`.
    fn score(&mut self, wav: &Path, text: &str) -> Result<Scored>;
}

/// Where the engines are kept: one folder that can be deleted as a whole.
#[derive(Debug, Clone)]
pub struct EnginePaths {
    root: PathBuf,
}

/// What [`install`] left, read back by [`EnginePaths::installed`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Installed {
    pub python: String,
    pub pronunciada: String,
    pub faster_whisper: String,
    pub whisper_model: String,
    /// Bytes of the transcriber's and the scorer's model files.
    pub whisper_bytes: u64,
    pub scorer_bytes: u64,
}

impl EnginePaths {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn project(&self) -> PathBuf {
        self.root.join("scoring")
    }

    fn venv(&self) -> PathBuf {
        self.root.join("venv")
    }

    fn models(&self) -> PathBuf {
        self.root.join("models")
    }

    fn marker(&self) -> PathBuf {
        self.root.join("installed.json")
    }

    fn interpreter(&self) -> Option<PathBuf> {
        [self.venv().join("bin").join("python"), self.venv().join("Scripts").join("python.exe")]
            .into_iter()
            .find(|path| path.exists())
    }

    /// The environment on the disk, if it is the one this build pins and its models are
    /// there. A build with another lock, or another transcriber model, needs [`install`].
    pub fn installed(&self, whisper_model: &str) -> Option<Installed> {
        self.interpreter()?;
        if std::fs::read_to_string(self.project().join("uv.lock")).ok()? != LOCK {
            return None;
        }
        let installed: Installed = serde_json::from_slice(&std::fs::read(self.marker()).ok()?).ok()?;
        (installed.whisper_model == whisper_model).then_some(installed)
    }

    fn write_project(&self) -> Result<()> {
        let project = self.project();
        std::fs::create_dir_all(&project).at(&project)?;
        for (name, text) in [
            ("pyproject.toml", PYPROJECT),
            ("uv.lock", LOCK),
            ("sidecar.py", SIDECAR),
            (".python-version", PYTHON_VERSION),
        ] {
            let file = project.join(name);
            std::fs::write(&file, text).at(&file)?;
        }
        Ok(())
    }
}

/// How the engine process is started.
#[derive(Debug, Clone, Default)]
pub struct Launch {
    /// The transcriber's model.
    pub whisper_model: String,
    /// A command to start the process through, for an OS's way of running something at
    /// background priority (`taskpolicy -b` on macOS). Empty: started directly.
    pub wrapper: Vec<String>,
    /// CPU threads the engines may use; 0 leaves it to them.
    pub threads: u32,
    /// Lets the process download a model that is missing. Off for every run but [`install`]:
    /// the nightly run and practice open no connection.
    pub online: bool,
    /// Shows what the process prints (download progress), for a run in a terminal.
    pub show_output: bool,
}

/// Builds the Python environment from the lock and downloads the models, into
/// [`EnginePaths::root`] and nowhere else. `uv` is the uv binary; `say` gets a line per step.
/// Safe to run again: what is there and current is kept.
pub fn install(paths: &EnginePaths, uv: &Path, launch: &Launch, say: &mut dyn FnMut(&str)) -> Result<Installed> {
    std::fs::create_dir_all(paths.root()).at(paths.root())?;
    // A marker from an earlier install must not vouch for a half-finished new one.
    let _ = std::fs::remove_file(paths.marker());
    paths.write_project()?;

    say("Python and the packages of the lock file");
    let mut sync = Command::new(uv);
    sync.args(["sync", "--frozen", "--no-dev", "--no-cache", "--project"])
        .arg(paths.project())
        .env("UV_PROJECT_ENVIRONMENT", paths.venv())
        // A Python of our own, beside the environment, so that nothing else on the machine
        // can change it or take it away.
        .env("UV_PYTHON_INSTALL_DIR", paths.root().join("python"))
        .env("UV_PYTHON_PREFERENCE", "only-managed")
        .env_remove("VIRTUAL_ENV")
        .stdin(Stdio::null());
    if !launch.show_output {
        sync.stdout(Stdio::null()).stderr(Stdio::null());
    }
    let status = sync.status().at(uv)?;
    if !status.success() {
        return Err(Error::Engine(format!("uv sync ended with {status}")));
    }

    say("the models");
    let mut sidecar = Sidecar::start(paths, &Launch { online: true, ..launch.clone() })?;
    let prepared = sidecar.call(
        json!({"op": "prepare", "whisper_model": launch.whisper_model}),
        Duration::from_secs(3 * 3600),
    )?;
    let hello = sidecar.call(json!({"op": "hello"}), Duration::from_secs(120))?;
    drop(sidecar);

    let text = |value: &Value, key: &str| value[key].as_str().unwrap_or_default().to_owned();
    let installed = Installed {
        python: text(&hello, "python"),
        pronunciada: text(&hello, "pronunciada"),
        faster_whisper: text(&hello, "faster_whisper"),
        whisper_model: launch.whisper_model.clone(),
        whisper_bytes: prepared["whisper_bytes"].as_u64().unwrap_or(0),
        scorer_bytes: prepared["scorer_bytes"].as_u64().unwrap_or(0),
    };
    let marker = paths.marker();
    std::fs::write(&marker, serde_json::to_vec_pretty(&installed)?).at(&marker)?;
    Ok(installed)
}

/// The engine process. Dropping it ends the process.
pub struct Sidecar {
    child: Child,
    stdin: Option<ChildStdin>,
    answers: mpsc::Receiver<std::io::Result<String>>,
    whisper_model: String,
}

/// Transcribing is the slow call: this covers a five-minute clip on a slow machine.
const CALL_TIMEOUT: Duration = Duration::from_secs(30 * 60);

impl Sidecar {
    pub fn start(paths: &EnginePaths, launch: &Launch) -> Result<Self> {
        let python = paths
            .interpreter()
            .ok_or_else(|| Error::EngineDown("the engines are not installed".into()))?;
        // The script of this build, whatever build made the environment.
        paths.write_project()?;
        std::fs::create_dir_all(paths.models()).at(paths.models())?;

        let script = paths.project().join("sidecar.py");
        let mut command = match launch.wrapper.split_first() {
            Some((wrapper, args)) => {
                let mut command = Command::new(wrapper);
                command.args(args).arg(&python);
                command
            }
            None => Command::new(&python),
        };
        command
            .arg("-I") // isolated: no site of the user's, no PYTHON* variables, no current folder
            .arg(&script)
            .env("SOV_MODELS", paths.models())
            .env("SOV_THREADS", launch.threads.to_string())
            .env("SOV_ALLOW_NETWORK", if launch.online { "1" } else { "0" })
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(if launch.show_output { Stdio::inherit() } else { Stdio::null() });
        let mut child = command.spawn().at(&python)?;
        let stdin = child.stdin.take();
        let stdout = child.stdout.take().ok_or_else(|| Error::EngineDown("the engine has no output".into()))?;

        // A reader of its own, so that a call can give up on a process that hangs.
        let (tx, answers) = mpsc::channel();
        std::thread::Builder::new()
            .name("engine-answers".into())
            .spawn(move || {
                for line in BufReader::new(stdout).lines() {
                    if tx.send(line).is_err() {
                        break;
                    }
                }
            })
            .at("engine-answers thread")?;

        Ok(Self { child, stdin, answers, whisper_model: launch.whisper_model.clone() })
    }

    fn call(&mut self, request: Value, timeout: Duration) -> Result<Value> {
        let down = |why: String| Err(Error::EngineDown(why));
        let Some(stdin) = self.stdin.as_mut() else { return down("the engine has ended".into()) };
        if let Err(err) = writeln!(stdin, "{request}").and_then(|()| stdin.flush()) {
            return down(format!("the engine has ended ({err})"));
        }
        let line = match self.answers.recv_timeout(timeout) {
            Ok(Ok(line)) => line,
            Ok(Err(err)) => return down(format!("reading the engine's answer: {err}")),
            Err(RecvTimeoutError::Timeout) => {
                let _ = self.child.kill();
                return down(format!("no answer in {} s", timeout.as_secs()));
            }
            Err(RecvTimeoutError::Disconnected) => return down("the engine ended without an answer".into()),
        };
        let answer: Value = serde_json::from_str(&line)?;
        if answer["ok"].as_bool() == Some(true) {
            return Ok(answer);
        }
        let reason = answer["error"].as_str().unwrap_or("the engine gave no reason").to_owned();
        // "setup": a model or a package is missing. Every later request would fail the same way.
        if answer["setup"].as_bool() == Some(true) { down(reason) } else { Err(Error::Engine(reason)) }
    }
}

impl Transcriber for Sidecar {
    fn transcribe(&mut self, wav: &Path) -> Result<Transcript> {
        let answer = self.call(json!({"op": "transcribe", "wav": wav, "model": self.whisper_model}), CALL_TIMEOUT)?;
        Ok(serde_json::from_value(answer)?)
    }
}

impl Scorer for Sidecar {
    fn score(&mut self, wav: &Path, text: &str) -> Result<Scored> {
        let answer = self.call(json!({"op": "score", "wav": wav, "text": text}), CALL_TIMEOUT)?;
        Ok(serde_json::from_value(answer)?)
    }
}

impl Drop for Sidecar {
    fn drop(&mut self) {
        // The end of its input is its signal to finish.
        self.stdin = None;
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            if matches!(self.child.try_wait(), Ok(Some(_)) | Err(_)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lock_pins_the_engines_this_code_was_written_against() {
        for package in ["pronunciada", "faster-whisper"] {
            let pinned = PYPROJECT.lines().any(|line| line.trim().starts_with(&format!("\"{package}==")));
            assert!(pinned, "{package} is not pinned to one version in scoring/pyproject.toml");
            assert!(LOCK.contains(&format!("name = \"{package}\"")), "{package} is not in uv.lock");
        }
        assert!(LOCK.contains("sha256:"), "the lock holds no checksums");
    }

    #[test]
    fn nothing_is_installed_in_an_empty_folder() {
        let dir = tempfile::tempdir().unwrap();
        let paths = EnginePaths::new(dir.path());
        assert_eq!(paths.installed("small"), None);
        let started = Sidecar::start(&paths, &Launch::default());
        assert!(matches!(started, Err(Error::EngineDown(_))));
    }

    #[test]
    fn an_environment_of_another_lock_or_model_does_not_count_as_installed() {
        let dir = tempfile::tempdir().unwrap();
        let paths = EnginePaths::new(dir.path());
        paths.write_project().unwrap();
        std::fs::create_dir_all(paths.venv().join("bin")).unwrap();
        std::fs::write(paths.venv().join("bin").join("python"), "").unwrap();
        let installed = Installed {
            python: "3.12.0".into(),
            pronunciada: "1.3.0".into(),
            faster_whisper: "1.2.1".into(),
            whisper_model: "small".into(),
            whisper_bytes: 1,
            scorer_bytes: 1,
        };
        std::fs::write(paths.marker(), serde_json::to_vec(&installed).unwrap()).unwrap();
        assert_eq!(paths.installed("small"), Some(installed));
        assert_eq!(paths.installed("large-v3-turbo"), None);

        std::fs::write(paths.project().join("uv.lock"), "another lock").unwrap();
        assert_eq!(paths.installed("small"), None);
    }

    #[test]
    fn what_the_engines_answer_is_read_as_they_write_it() {
        let transcript: Transcript = serde_json::from_value(json!({
            "ok": true, "model": "small", "language": "en", "language_probability": 0.98,
            "segments": [{"start": 0.2, "end": 1.4, "text": " I think so.", "avg_logprob": -0.21,
                "no_speech_prob": 0.01, "compression_ratio": 0.7,
                "words": [{"word": " I", "start": 0.2, "end": 0.3, "probability": 0.99}]}]
        }))
        .unwrap();
        assert_eq!(transcript.segments[0].words[0].word, " I");

        let scored: Scored = serde_json::from_value(json!({
            "ok": true, "engine": "pronunciada 1.3.0", "lang": "en", "text": "I think so", "prob": 0.7,
            "strictness": 0.5, "fluency": 0.8, "completeness": 1.0, "nativeness": null, "scores": {},
            "warnings": ["oov:frobnicate"],
            "audio": {"issues": ["too_noisy"], "retry_recommended": true, "snr_db": 9.0},
            "words": [{"text": "think", "prob": 0.2, "start": 0.42, "end": 0.8, "omitted": false,
                "present_prob": 0.99, "sounds_prob": 0.2, "stress_prob": null, "score": 0.4,
                "phones": [{"ipa": "θ", "prob": 0.1, "start": 0.42, "end": 0.5, "score": 0.3,
                            "length_expected": null, "length_prob": null, "distinct": 0.03},
                           {"ipa": "ɪ", "prob": 0.9, "start": 0.5, "end": 0.6}],
                "syllables": [{"text": "think", "start": 0.42, "end": 0.8, "stress_expected": 1,
                               "stress_prob": 0.9, "tone_expected": null}]}]
        }))
        .unwrap();
        assert_eq!(scored.words[0].phones[0].ipa, "θ");
        assert_eq!(scored.words[0].phones[0].distinct, Some(0.03));
        assert_eq!(scored.words[0].phones[1].distinct, None, "a vowel has no such answer");
        assert!(scored.audio.unwrap().retry_recommended);
    }
}
