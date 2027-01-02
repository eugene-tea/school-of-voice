//! The engines: the transcriber and the pronunciation scorer, as their authors publish
//! them, in a process of their own.
//!
//! Nothing of theirs is copied into this repository. `scoring/` pins the packages
//! (`uv.lock` holds the version and checksum of each), [`install`] builds a Python
//! environment from that lock inside the data folder, and [`Sidecar`] runs
//! `scoring/sidecar.py` in it and talks to it in lines of JSON. The process exists only
//! during the nightly run and while someone practises.
//!
//! There are two scorers to choose between ([`ScorerKind`]). The first comes with the
//! transcriber, in one environment. The second, OpenPronounce, is under the AGPL: it has an
//! environment of its own (`scoring/openpronounce/`, [`install_scorer`]), is downloaded only
//! when a person asks for it, and runs only as a process of its own.
//!
//! The rest of the core sees two traits, [`Transcriber`] and [`Scorer`], so another engine,
//! or one that runs in this process, takes nothing but a new implementation.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Mutex;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::db::StoredPhone;
use crate::{Error, IoContext, Language, Result};

/// The scoring engines the app can run. Each keeps its scores under its own name, so a day
/// can be scored by both and the two compared. A person is offered those of
/// [`ScorerKind::OFFERED`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScorerKind {
    #[default]
    Pronunciada,
    OpenPronounce,
}

impl ScorerKind {
    pub const ALL: [ScorerKind; 2] = [ScorerKind::Pronunciada, ScorerKind::OpenPronounce];

    /// The engines a person is offered. The second hears no accent, does not follow a
    /// reading and knows one language, and which engine scores is not a question for
    /// someone who came to work on how they speak. It is kept in working order, and who
    /// wants it has it by a command (`school-of-voice engines use`): named here, it is a
    /// choice for everyone again.
    pub const OFFERED: [ScorerKind; 1] = [ScorerKind::Pronunciada];

    /// The name scores are stored under.
    pub fn id(self) -> &'static str {
        match self {
            ScorerKind::Pronunciada => "pronunciada",
            ScorerKind::OpenPronounce => "openpronounce",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.id() == id)
    }

    /// Whether the engine scores speech in `language`. The second engine is measured in
    /// English alone, and needs a program this app does not install for any other.
    pub fn scores(self, language: Language) -> bool {
        match self {
            ScorerKind::Pronunciada => true,
            ScorerKind::OpenPronounce => language == Language::English,
        }
    }

    /// Whether the engine can follow a text while it is read ([`Follower`]): the first
    /// engine's own part, which the second has no like of.
    pub fn follows(self) -> bool {
        self == ScorerKind::Pronunciada
    }

    /// Whether the engine tells how native its speaker sounds ([`Scored::nativeness`]). The
    /// second does not: natives and learners who talk are rated alike by it. The accent in its
    /// scores is the first engine's to hear (`Scoring::accent_by`).
    pub fn hears_accent(self) -> bool {
        self == ScorerKind::Pronunciada
    }

    /// Every engine, this one first.
    pub fn first(self) -> impl Iterator<Item = ScorerKind> {
        std::iter::once(self).chain(Self::ALL.into_iter().filter(move |kind| *kind != self))
    }

    pub fn name(self) -> &'static str {
        match self {
            ScorerKind::Pronunciada => "Pronunciada",
            ScorerKind::OpenPronounce => "OpenPronounce",
        }
    }
}

/// The files of one Python environment, compiled into the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Project {
    pyproject: &'static str,
    lock: &'static str,
    sidecar: &'static str,
    python_version: &'static str,
}

/// The transcriber and the first scorer.
const MAIN: Project = Project {
    pyproject: include_str!("../../../scoring/pyproject.toml"),
    lock: include_str!("../../../scoring/uv.lock"),
    sidecar: include_str!("../../../scoring/sidecar.py"),
    python_version: include_str!("../../../scoring/.python-version"),
};

const OPENPRONOUNCE: Project = Project {
    pyproject: include_str!("../../../scoring/openpronounce/pyproject.toml"),
    lock: include_str!("../../../scoring/openpronounce/uv.lock"),
    sidecar: include_str!("../../../scoring/openpronounce/sidecar.py"),
    python_version: include_str!("../../../scoring/openpronounce/.python-version"),
};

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
    /// How accurately the whole recording was said, 0 to 1, on the scale of the people whose
    /// ratings the engine learned from. This is the grade; the probabilities below are
    /// verdicts, and sit near 1 for any word a listener would take.
    pub rating: Option<f64>,
    /// The probability that a native speaker said it, 0 to 1. Of the speaker and not of the
    /// words: it says nothing of which of them gave them away. Not every engine has one.
    #[serde(default)]
    pub nativeness: Option<f64>,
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
    /// The same at [`STRICTEST`], where it was asked for ([`Aim::Native`]).
    #[serde(default)]
    pub strict: Option<f64>,
    /// The word was not found in the recording at all.
    #[serde(default)]
    pub omitted: bool,
    pub stress_prob: Option<f64>,
    #[serde(default)]
    pub phones: Vec<ScoredPhone>,
    #[serde(default)]
    pub syllables: Vec<ScoredSyllable>,
}

/// How far a weak word was from being right.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Weakness {
    /// A listener would not take it for the word.
    Word,
    /// It came across as the word, and not as a native speaker says it: one of its sounds
    /// came out as another.
    Accent,
}

impl Weakness {
    /// Of a word a listener would accept with the probability `accepted`, by the `bar` for
    /// that; `accent` says whether something else of it was off. `None`: it is not weak.
    pub fn of(accepted: f64, bar: f64, accent: bool) -> Option<Self> {
        match (accepted < bar, accent) {
            (true, _) => Some(Self::Word),
            (false, true) => Some(Self::Accent),
            (false, false) => None,
        }
    }

    /// The same of a word said aloud, with the words given. A word of grammar (`content` is
    /// false) is weak only for a sound that came out as another: a native speaker shortens
    /// it, and a verdict on the whole word would call that a fault.
    pub fn aloud(accepted: f64, bar: f64, accent: bool, content: bool) -> Option<Self> {
        if content { Self::of(accepted, bar, accent) } else { accent.then_some(Self::Accent) }
    }
}

impl ScoredWord {
    /// Whether the word, said aloud, is something to work on ([`Weakness::aloud`]), and how
    /// far off it was. `content`: it is a word of content and not of grammar.
    pub fn weakness(&self, bar: f64, content: bool) -> Option<Weakness> {
        let another = |phone: &ScoredPhone| phone.distinct.is_some_and(|distinct| distinct < bar) || (phone.heard.is_some() && phone.prob < bar);
        Weakness::aloud(self.prob, bar, self.phones.iter().any(another), content)
    }

    /// What was off in it, when it was weak by `how` ([`crate::report::off_in`]).
    pub fn off(&self, how: Weakness) -> Vec<String> {
        let phones: Vec<StoredPhone> = self.phones.iter().map(|phone| phone.stored(0)).collect();
        crate::report::off_in(&phones, self.stress(), how)
    }

    /// How likely the stress was where it belongs: said of a word of more syllables than one.
    pub fn stress(&self) -> Option<f64> {
        self.stress_prob.filter(|_| self.syllables.len() > 1)
    }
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
    /// The sound an engine heard in its place, when it names one; empty when it heard none.
    #[serde(default)]
    pub heard: Option<String>,
}

impl ScoredPhone {
    /// As it is kept, with its times in milliseconds of a clip in which what the engine was
    /// given begins at `offset_ms`.
    pub fn stored(&self, offset_ms: i64) -> StoredPhone {
        let ms = |seconds: f64| offset_ms + (seconds * 1000.0).round() as i64;
        StoredPhone { ipa: self.ipa.clone(), prob: self.prob, start_ms: ms(self.start), end_ms: ms(self.end), distinct: self.distinct, heard: self.heard.clone() }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ScoredSyllable {
    pub stress_expected: Option<i64>,
    pub stress_prob: Option<f64>,
}

pub trait Transcriber {
    /// `wav`: 16 kHz mono. The transcriber says which language it heard, whichever it is,
    /// and writes the words down only when it is one of `languages`: speech in any other
    /// is not to be read by anything.
    fn transcribe(&mut self, wav: &Path, languages: &[Language]) -> Result<Transcript>;
}

pub trait Scorer {
    /// `wav`: 16 kHz mono, someone saying `text` in `language`, held to `aim`.
    fn score(&mut self, wav: &Path, text: &str, language: Language, aim: Aim) -> Result<Scored>;
}

/// Tells how words are made of sounds, as a dictionary does: nobody says them.
pub trait Speller {
    /// The sounds of each of `words` by itself, in their order. A word with none is one the
    /// dictionary has not got: what an engine would guess for it is not its sounds.
    fn sounds(&mut self, words: &[String], language: Language) -> Result<Vec<Vec<String>>>;
}

/// What a recording is held to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Aim {
    /// A listener would take each word: how a person's speech is judged, day after day.
    Understood,
    /// A native speaker would have said it so, as far as an engine can tell one: how
    /// practice is judged. The engine is asked about the vowels too, and gives each word's
    /// probability at its strictest beside the usual one, which is unchanged.
    Native,
}

/// The strictest the first engine can be asked to be. Its scale is written for 0 to 1, from
/// "understandable" to "fully correct", and it takes up to this, going on along the same
/// line. Measured on 2026-12-25 with 16 sentences read by voices of the Mac: at 1 it finds
/// fault with 0 to 0.7% of the words of six voices of English and 14% of a Russian voice's
/// reading of the English; at 1.5 with 4 to 9% and 52%. It judges no word: it tells one
/// speaker from another, and not one person's strong accent from their best one (10 and 12
/// words of the same 73), so that what it marks is no use to someone practising. It is
/// kept with a word of practice for as long as the recording, and judges nothing.
const STRICTEST: f64 = 1.5;

impl Aim {
    fn strictness(self) -> Option<f64> {
        match self {
            Self::Understood => None,
            Self::Native => Some(STRICTEST),
        }
    }
}

/// An engine that follows a text while it is read aloud, a sentence at a time. It tells a
/// word once the word has been said well; of a word that was not, it says nothing until
/// the reading is over, since a mistake cannot be told from a slow start before the rest
/// of the sentence is heard.
pub trait Follower {
    /// Begins a reading of `text`, with `ahead` as the first words of what comes after it
    /// (empty at the end of a text). Gives the words of `text` as the engine cuts them.
    fn follow(&mut self, text: &str, ahead: &str, language: Language) -> Result<Vec<String>>;
    /// Hands over what was said since the last call (16 kHz). For each word, whether it
    /// has been said well so far: the words of the text in their order, then those ahead.
    fn hear(&mut self, pcm: &[f32]) -> Result<Vec<bool>>;
    /// Ends the reading: what [`Scorer::score`] would say of the text in all that was
    /// handed over, held to [`Aim::Native`], since a reading is practice.
    fn followed(&mut self) -> Result<Scored>;
}

/// Where an environment is kept: one folder that can be deleted as a whole.
#[derive(Debug, Clone)]
pub struct EnginePaths {
    root: PathBuf,
    /// The Python that uv installs, shared by the environments.
    python: PathBuf,
    project: Project,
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

/// What [`install_scorer`] left, read back by [`EnginePaths::installed_scorer`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InstalledScorer {
    pub python: String,
    /// The engine's version.
    pub version: String,
    /// Bytes of its model files.
    pub scorer_bytes: u64,
}

/// What bringing an installed environment to this build's lock changes: a build pins the
/// engines it was written and measured against, so a newer engine comes with a newer
/// version of the app, and is installed over the one that is there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Update {
    /// The packages pinned at another version than the one installed, in the lock's order.
    pub changes: Vec<Change>,
    /// What is downloaded for them. The first scorer's model is in its package, and the
    /// second's are kept by the library that fetched them, for a newer version to read.
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Change {
    pub package: String,
    /// The version installed; `None` for a package the environment did not have.
    pub from: Option<String>,
    pub to: String,
}

impl Update {
    /// The change of `package`, when the update has one.
    pub fn of(&self, package: &str) -> Option<&Change> {
        self.changes.iter().find(|change| change.package == package)
    }
}

/// A package as a lock file pins it.
struct Pin<'a> {
    name: &'a str,
    version: &'a str,
    /// The names and sizes of the files it can be installed from.
    wheels: Vec<(&'a str, u64)>,
}

/// The packages of a uv lock file. Read by its lines and not as TOML: the file is uv's own
/// writing, one key to a line, and a package nothing is read of counts as changed.
fn pins(lock: &str) -> Vec<Pin<'_>> {
    let mut out = Vec::new();
    for block in lock.split("\n[[package]]\n").skip(1) {
        let field = |key: &str| block.lines().find_map(|line| line.strip_prefix(key)?.strip_prefix(" = \"")?.strip_suffix('"'));
        let (Some(name), Some(version)) = (field("name"), field("version")) else { continue };
        let wheels = block
            .lines()
            .filter_map(|line| {
                let url = line.trim_start().strip_prefix("{ url = \"")?;
                let file = url[..url.find('"')?].rsplit('/').next()?;
                let size = url[url.find("size = ")? + 7..].split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()?;
                file.ends_with(".whl").then_some((file, size))
            })
            .collect();
        out.push(Pin { name, version, wheels });
    }
    out
}

/// What an install over an environment built from the lock `installed` brings, by this
/// `project`'s lock. `fits` says whether a file is one this machine installs (a wheel is
/// built for a system and a processor, and only the platform knows its own); where none
/// fits, the largest is counted.
fn update_between(installed: &str, project: &Project, fits: &dyn Fn(&str) -> bool) -> Update {
    let before = pins(installed);
    let mut update = Update { changes: Vec::new(), bytes: 0 };
    for pin in pins(project.lock) {
        let had = before.iter().find(|had| had.name == pin.name);
        if had.is_some_and(|had| had.version == pin.version) {
            continue;
        }
        let largest = |wheels: &mut dyn Iterator<Item = &(&str, u64)>| wheels.map(|(_, size)| *size).max();
        let size = largest(&mut pin.wheels.iter().filter(|(file, _)| fits(file))).or_else(|| largest(&mut pin.wheels.iter()));
        update.bytes += size.unwrap_or(0);
        update.changes.push(Change { package: pin.name.to_owned(), from: had.map(|had| had.version.to_owned()), to: pin.version.to_owned() });
    }
    update
}

impl EnginePaths {
    /// The environment of the transcriber and the first scorer, in `root`.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        let root = root.into();
        Self { python: root.join("python"), root, project: MAIN }
    }

    /// The environment `kind` runs in: this one, or a folder of its own inside it.
    pub fn scorer(&self, kind: ScorerKind) -> Self {
        match kind {
            ScorerKind::Pronunciada => self.clone(),
            ScorerKind::OpenPronounce => {
                Self { root: self.root.join(kind.id()), python: self.python.clone(), project: OPENPRONOUNCE }
            }
        }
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
        let installed: Installed = self.marked()?;
        (installed.whisper_model == whisper_model).then_some(installed)
    }

    /// The same for an environment that holds a scorer alone.
    pub fn installed_scorer(&self) -> Option<InstalledScorer> {
        self.marked()
    }

    /// What the install left, if the environment on the disk is of this build's lock.
    fn marked<T: serde::de::DeserializeOwned>(&self) -> Option<T> {
        self.interpreter()?;
        if std::fs::read_to_string(self.project().join("uv.lock")).ok()? != self.project.lock {
            return None;
        }
        serde_json::from_slice(&std::fs::read(self.marker()).ok()?).ok()
    }

    /// What an install would change, when a whole environment of another lock is on the
    /// disk: one that an earlier version of the app installed. The same while an update of
    /// one has not finished. `None` when the environment is this build's, when there is none,
    /// and when a first install was left unfinished: that is an install, not an update.
    /// `fits`: [`update_between`].
    pub fn update(&self, fits: &dyn Fn(&str) -> bool) -> Option<Update> {
        if self.marker_before().exists() && !self.marker().exists() {
            let before = std::fs::read_to_string(self.lock_before()).ok()?;
            return Some(update_between(&before, &self.project, fits));
        }
        self.interpreter()?;
        let installed = std::fs::read_to_string(self.project().join("uv.lock")).ok()?;
        (installed != self.project.lock && self.marker().exists()).then(|| update_between(&installed, &self.project, fits))
    }

    /// The transcriber's model that the environment on the disk was installed with,
    /// whichever lock it is of.
    pub fn whisper_model_before(&self) -> Option<String> {
        let left = std::fs::read(self.marker()).or_else(|_| std::fs::read(self.marker_before())).ok()?;
        let left: Value = serde_json::from_slice(&left).ok()?;
        left["whisper_model"].as_str().map(str::to_owned)
    }

    /// Leaves word of a finished install, for [`EnginePaths::marked`] to find.
    fn mark(&self, installed: &impl Serialize) -> Result<()> {
        let marker = self.marker();
        std::fs::write(&marker, serde_json::to_vec_pretty(installed)?).at(&marker)?;
        let _ = std::fs::remove_file(self.marker_before());
        let _ = std::fs::remove_file(self.lock_before());
        Ok(())
    }

    /// What the environment was before an update that has not finished: its marker, which
    /// vouches for nothing by that name, and its lock.
    fn marker_before(&self) -> PathBuf {
        self.marker().with_extension("before.json")
    }

    fn lock_before(&self) -> PathBuf {
        self.project().join("uv.lock.before")
    }

    /// Takes the marker away before the environment is changed: one of an earlier install must
    /// not vouch for a half-finished new one. That there was one is kept, with its lock: an
    /// update that fails (no network) is then still an update, to be tried again without a
    /// question, and not a first install that waits for a click.
    fn unmark(&self) {
        if !self.marker().exists() {
            return;
        }
        let _ = std::fs::copy(self.project().join("uv.lock"), self.lock_before());
        if std::fs::rename(self.marker(), self.marker_before()).is_err() {
            let _ = std::fs::remove_file(self.marker());
        }
    }

    /// Writes what uv builds the environment from, and the script.
    fn write_project(&self) -> Result<()> {
        let project = self.project();
        std::fs::create_dir_all(&project).at(&project)?;
        for (name, text) in [
            ("pyproject.toml", self.project.pyproject),
            ("uv.lock", self.project.lock),
            (".python-version", self.project.python_version),
        ] {
            let file = project.join(name);
            std::fs::write(&file, text).at(&file)?;
        }
        self.write_script().map(drop)
    }

    /// Writes the script this build talks to, and gives where it is. The script alone: the
    /// lock on the disk says which lock the environment was built from ([`Self::marked`]),
    /// and only an install may change it.
    fn write_script(&self) -> Result<PathBuf> {
        let project = self.project();
        std::fs::create_dir_all(&project).at(&project)?;
        let script = project.join("sidecar.py");
        std::fs::write(&script, self.project.sidecar).at(&script)?;
        Ok(script)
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
    /// For an install: a copy of the transcriber's model found on this machine
    /// ([`find_whisper`]), to start from in place of downloading it.
    pub whisper_from: Option<PathBuf>,
}

/// A copy of the transcriber's model that another program on this machine downloaded, in
/// the form the transcriber reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundModel {
    /// The model's folder in that program's cache.
    pub dir: PathBuf,
    pub bytes: u64,
}

/// Where the transcriber's library downloads the model `name` from, `publisher/model`. The
/// library has a table of its own for this (`_MODELS` in `faster_whisper/utils.py`), and it is
/// said here again because the app looks for a copy before there is a library to ask. A name
/// this gets wrong is one no copy is found of, and the model is downloaded.
fn whisper_source(name: &str) -> String {
    match name {
        // The library takes a source itself for a name.
        source if source.contains('/') => source.to_owned(),
        "large-v3-turbo" | "turbo" => "mobiuslabsgmbh/faster-whisper-large-v3-turbo".to_owned(),
        size => format!("Systran/faster-whisper-{size}"),
    }
}

/// Looks in `hubs` for the transcriber's model `name`: the caches its library and others
/// like it keep, a folder for each model, named after where it came from. Only the one the
/// library would download counts, and only when its weights are whole. A model for another
/// transcriber (whisper.cpp, MLX, Core ML, the original) is another form of the same weights
/// and cannot be read; one from another publisher the library does not look at, and nobody
/// has measured what it hears.
pub fn find_whisper(name: &str, hubs: &[PathBuf]) -> Option<FoundModel> {
    let folder = format!("models--{}", whisper_source(name).replace('/', "--"));
    hubs.iter().map(|hub| hub.join(&folder)).find_map(|dir| {
        let snapshots = std::fs::read_dir(dir.join("snapshots")).into_iter().flatten().flatten();
        // The weights by the name the snapshot has them under: a link into the blobs.
        let whole = snapshots.filter_map(|snapshot| std::fs::metadata(snapshot.path().join("model.bin")).ok()).any(|weights| weights.len() > 0);
        if !whole {
            return None;
        }
        let blobs = std::fs::read_dir(dir.join("blobs")).into_iter().flatten().flatten();
        // A cache may keep a large file elsewhere and link to it: the file's size, not the link's.
        let bytes = blobs.filter_map(|blob| std::fs::metadata(blob.path()).ok()).map(|blob| blob.len()).sum();
        Some(FoundModel { dir, bytes })
    })
}

/// Builds the Python environment from the lock and downloads the models, into
/// [`EnginePaths::root`] and nowhere else. `uv` is the uv binary; `say` gets a line per step.
/// Safe to run again: what is there and current is kept.
pub fn install(paths: &EnginePaths, uv: &Path, launch: &Launch, say: &mut dyn FnMut(&str)) -> Result<Installed> {
    say("Python and the packages of the lock file");
    sync(paths, uv, launch)?;

    say("the models");
    let request = json!({"op": "prepare", "whisper_model": launch.whisper_model, "whisper_from": launch.whisper_from});
    let (prepared, hello) = prepare(paths, launch, request)?;
    let installed = Installed {
        python: text(&hello, "python"),
        pronunciada: text(&hello, "pronunciada"),
        faster_whisper: text(&hello, "faster_whisper"),
        whisper_model: launch.whisper_model.clone(),
        whisper_bytes: prepared["whisper_bytes"].as_u64().unwrap_or(0),
        scorer_bytes: prepared["scorer_bytes"].as_u64().unwrap_or(0),
    };
    paths.mark(&installed)?;
    Ok(installed)
}

/// The same for an environment that holds a scorer alone (`paths` from
/// [`EnginePaths::scorer`]): its packages, then its model.
pub fn install_scorer(
    paths: &EnginePaths,
    uv: &Path,
    launch: &Launch,
    say: &mut dyn FnMut(&str),
) -> Result<InstalledScorer> {
    say("the packages of the lock file");
    sync(paths, uv, launch)?;

    say("the model");
    let (prepared, hello) = prepare(paths, launch, json!({"op": "prepare"}))?;
    let installed = InstalledScorer {
        python: text(&hello, "python"),
        version: text(&hello, "openpronounce"),
        scorer_bytes: prepared["scorer_bytes"].as_u64().unwrap_or(0),
    };
    paths.mark(&installed)?;
    Ok(installed)
}

/// Has the engine process download what `request` names, in the one run that may open a
/// connection, and then say what it is made of. Gives both answers.
fn prepare(paths: &EnginePaths, launch: &Launch, request: Value) -> Result<(Value, Value)> {
    let mut sidecar = Sidecar::start(paths, &Launch { online: true, ..launch.clone() })?;
    let prepared = sidecar.call(request, Duration::from_secs(3 * 3600))?;
    let hello = sidecar.call(json!({"op": "hello"}), Duration::from_secs(120))?;
    Ok((prepared, hello))
}

fn text(answer: &Value, key: &str) -> String {
    answer[key].as_str().unwrap_or_default().to_owned()
}

/// Has uv build the environment of `paths` from its lock file.
fn sync(paths: &EnginePaths, uv: &Path, launch: &Launch) -> Result<()> {
    std::fs::create_dir_all(paths.root()).at(paths.root())?;
    paths.unmark();
    paths.write_project()?;

    let mut sync = Command::new(uv);
    sync.args(["sync", "--frozen", "--no-dev", "--no-cache", "--project"])
        .arg(paths.project())
        .env("UV_PROJECT_ENVIRONMENT", paths.venv())
        // A Python of our own, beside the environment, so that nothing else on the machine
        // can change it or take it away.
        .env("UV_PYTHON_INSTALL_DIR", &paths.python)
        .env("UV_PYTHON_PREFERENCE", "only-managed")
        .env_remove("VIRTUAL_ENV")
        .stdin(Stdio::null());
    if !launch.show_output {
        sync.stdout(Stdio::null()).stderr(Stdio::null());
    }
    let mut uv = sync.spawn().at(uv)?;
    let running = Known::new(uv.id());
    let status = uv.wait().at(paths.root())?;
    drop(running);
    if !status.success() {
        return Err(Error::Engine(format!("uv sync ended with {status}")));
    }
    Ok(())
}

/// The processes this program has started and not yet seen end, by their IDs.
static RUNNING: Mutex<Vec<u32>> = Mutex::new(Vec::new());

/// The processes this program has going, an install's and the engines': an app that is
/// quitting ends them, or a download goes on for a gigabyte with nothing to show for it, and an
/// engine works on a clip with nobody to answer to.
pub fn running() -> Vec<u32> {
    RUNNING.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone()
}

/// A process known to [`running`] for as long as this lives.
struct Known(u32);

impl Known {
    fn new(pid: u32) -> Self {
        RUNNING.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).push(pid);
        Self(pid)
    }
}

impl Drop for Known {
    fn drop(&mut self) {
        RUNNING.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).retain(|running| *running != self.0);
    }
}

/// The engine process. Dropping it ends the process.
pub struct Sidecar {
    child: Child,
    /// Let go of after the process was seen to end: its ID is nobody else's until then.
    _known: Known,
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
        let script = paths.write_script()?;
        std::fs::create_dir_all(paths.models()).at(paths.models())?;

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
        let known = Known::new(child.id());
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

        Ok(Self { child, _known: known, stdin, answers, whisper_model: launch.whisper_model.clone() })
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
    fn transcribe(&mut self, wav: &Path, languages: &[Language]) -> Result<Transcript> {
        let request = json!({"op": "transcribe", "wav": wav, "model": self.whisper_model, "languages": languages});
        let answer = self.call(request, CALL_TIMEOUT)?;
        Ok(serde_json::from_value(answer)?)
    }
}

impl Scorer for Sidecar {
    fn score(&mut self, wav: &Path, text: &str, language: Language, aim: Aim) -> Result<Scored> {
        let request = json!({"op": "score", "wav": wav, "text": text, "language": language, "strictness": aim.strictness()});
        let answer = self.call(request, CALL_TIMEOUT)?;
        Ok(serde_json::from_value(answer)?)
    }
}

impl Speller for Sidecar {
    fn sounds(&mut self, words: &[String], language: Language) -> Result<Vec<Vec<String>>> {
        let answer = self.call(json!({"op": "sounds", "words": words, "language": language}), CALL_TIMEOUT)?;
        Ok(serde_json::from_value(answer["sounds"].clone())?)
    }
}

/// A sentence is heard a fifth of a second at a time, and the engine hears it whole again
/// at each: more than a few seconds for an answer is an engine that has stopped.
const HEAR_TIMEOUT: Duration = Duration::from_secs(60);

impl Follower for Sidecar {
    fn follow(&mut self, text: &str, ahead: &str, language: Language) -> Result<Vec<String>> {
        let answer = self.call(json!({"op": "follow", "text": text, "ahead": ahead, "language": language}), CALL_TIMEOUT)?;
        Ok(serde_json::from_value(answer["words"].clone())?)
    }

    fn hear(&mut self, pcm: &[f32]) -> Result<Vec<bool>> {
        let samples: Vec<u8> = pcm.iter().flat_map(|sample| ((sample.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes()).collect();
        let answer = self.call(json!({"op": "hear", "pcm": base64(&samples)}), HEAR_TIMEOUT)?;
        Ok(serde_json::from_value(answer["said"].clone())?)
    }

    fn followed(&mut self) -> Result<Scored> {
        let answer = self.call(json!({"op": "followed", "strictness": Aim::Native.strictness()}), CALL_TIMEOUT)?;
        Ok(serde_json::from_value(answer)?)
    }
}

/// Bytes as text a line of JSON can carry (RFC 4648, with padding).
fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for three in bytes.chunks(3) {
        let all = u32::from(three[0]) << 16 | u32::from(*three.get(1).unwrap_or(&0)) << 8 | u32::from(*three.get(2).unwrap_or(&0));
        for place in 0..4 {
            let letter = LETTERS[(all >> (18 - 6 * place) & 63) as usize] as char;
            out.push(if place <= three.len() { letter } else { '=' });
        }
    }
    out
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
        for (project, package) in [(MAIN, "pronunciada"), (MAIN, "faster-whisper"), (OPENPRONOUNCE, "openpronounce")] {
            let pinned = project.pyproject.lines().any(|line| line.trim().starts_with(&format!("\"{package}==")));
            assert!(pinned, "{package} is not pinned to one version in its pyproject.toml");
            assert!(project.lock.contains(&format!("name = \"{package}\"")), "{package} is not in its uv.lock");
            assert!(project.lock.contains("sha256:"), "the lock of {package} holds no checksums");
        }
    }

    #[test]
    fn the_second_engine_is_in_an_environment_of_its_own_and_never_in_the_first() {
        assert!(!MAIN.lock.contains("openpronounce"), "an AGPL package must not come with the first install");
        let main = EnginePaths::new("/data/engines");
        let second = main.scorer(ScorerKind::OpenPronounce);
        assert_eq!(second.root(), Path::new("/data/engines/openpronounce"));
        assert_eq!(second.venv(), Path::new("/data/engines/openpronounce/venv"));
        assert_eq!(second.python, main.python, "one Python for both");
        assert_eq!(main.scorer(ScorerKind::Pronunciada).root(), main.root());
    }

    #[test]
    fn the_second_engine_is_never_asked_for_what_would_leave_the_machine() {
        // Its reference voice is a service on the network by default, and would be sent the
        // words that were said.
        assert!(OPENPRONOUNCE.sidecar.contains("acoustic=False"));
        assert!(OPENPRONOUNCE.sidecar.contains(r#"os.environ["HF_HUB_OFFLINE"] = "1""#));
    }

    #[test]
    fn the_runtime_of_the_models_is_told_not_to_report_its_use() {
        // ONNX Runtime's official builds send Microsoft a report of each process that loads
        // them (the machine's model, its system, an identifier kept on the disk) unless
        // this is set before they load. The engine sets it too, from 1.5.0; the script does
        // not lean on that.
        let told = r#"os.environ["ORT_DISABLE_TELEMETRY"] = "1""#;
        let set = MAIN.sidecar.find(told).expect("the script sets it");
        assert!(set < MAIN.sidecar.find("def ").unwrap(), "before anything is imported that could load the runtime");
        for project in [MAIN, OPENPRONOUNCE] {
            assert!(!project.lock.contains("name = \"onnxruntime\"") || project.sidecar.contains(told));
        }
    }

    #[test]
    fn sound_is_handed_to_the_engine_as_text_a_line_can_carry() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64(&[0xff, 0xfe, 0xfd]), "//79");
        // The script answers the three requests of a reading, and only the first engine's does.
        for request in ["\"follow\": follow", "\"hear\": hear", "\"followed\": followed"] {
            assert!(MAIN.sidecar.contains(request), "{request}");
        }
        assert!(ScorerKind::Pronunciada.follows() && !ScorerKind::OpenPronounce.follows());
        assert!(!OPENPRONOUNCE.sidecar.contains("\"follow\""));
    }

    #[test]
    fn each_engine_has_a_name_of_its_own_to_keep_scores_under() {
        for kind in ScorerKind::ALL {
            assert_eq!(ScorerKind::from_id(kind.id()), Some(kind));
        }
        assert_eq!(ScorerKind::from_id("another"), None);
        assert_eq!(serde_json::to_string(&ScorerKind::OpenPronounce).unwrap(), "\"openpronounce\"");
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
        // Starting the engine brings its script up to date and vouches for nothing.
        assert!(Sidecar::start(&paths, &Launch::default()).is_err(), "the interpreter here is an empty file");
        assert_eq!(std::fs::read_to_string(paths.project().join("sidecar.py")).unwrap(), MAIN.sidecar);
        assert_eq!(paths.installed("small"), None, "the environment is still of another lock");
    }

    /// This build's lock with `package` pinned at `version`: the lock of another version
    /// of the app.
    fn lock_with(package: &str, version: &str) -> String {
        let now = pins(MAIN.lock).into_iter().find(|pin| pin.name == package).expect("the package is in the lock").version;
        let pinned = |version: &str| format!("name = \"{package}\"\nversion = \"{version}\"\n");
        assert!(MAIN.lock.contains(&pinned(now)));
        MAIN.lock.replace(&pinned(now), &pinned(version))
    }

    #[test]
    fn an_update_names_the_packages_that_change_and_what_they_download() {
        let earlier = lock_with("pronunciada", "0.0.1");
        let update = update_between(&earlier, &MAIN, &|_| true);
        let now = pins(MAIN.lock).into_iter().find(|pin| pin.name == "pronunciada").unwrap();
        assert_eq!(update.changes, [Change { package: "pronunciada".into(), from: Some("0.0.1".into()), to: now.version.into() }]);
        let wheel = now.wheels.iter().map(|(_, size)| *size).max().expect("the lock names its files and their sizes");
        assert!(wheel > 1_000_000, "the engine's package is tens of megabytes: {wheel}");
        assert_eq!(update.bytes, wheel, "the package, with its model in it");
        assert_eq!(update.of("pronunciada").unwrap().from.as_deref(), Some("0.0.1"));
        assert!(update.of("faster-whisper").is_none(), "the transcriber stays as it is");
        // Plain data for a UI that is not this one.
        let json = serde_json::to_value(&update).unwrap();
        assert_eq!((json["changes"][0]["package"].as_str(), json["bytes"].as_u64()), (Some("pronunciada"), Some(update.bytes)));

        // The same lock changes nothing, and a package the environment never had is new.
        assert_eq!(update_between(MAIN.lock, &MAIN, &|_| true), Update { changes: Vec::new(), bytes: 0 });
        let without = "version = 1\n\n[[package]]\nname = \"other\"\nversion = \"1\"\n";
        let all = update_between(without, &MAIN, &|_| true);
        assert_eq!(all.changes.len(), pins(MAIN.lock).len());
        assert!(all.changes.iter().all(|change| change.from.is_none()));
    }

    #[test]
    fn an_update_counts_the_file_this_machine_installs() {
        let lock = |version: &str| {
            format!(
                "version = 1\n\n[[package]]\nname = \"thing\"\nversion = \"{version}\"\nsdist = {{ url = \"https://x/thing-{version}.tar.gz\", hash = \"sha256:0\", size = 900 }}\nwheels = [\n    {{ url = \"https://x/p/thing-{version}-cp312-cp312-macosx_14_0_arm64.whl\", hash = \"sha256:1\", size = 10, upload-time = \"t\" }},\n    {{ url = \"https://x/p/thing-{version}-cp312-cp312-manylinux_2_28_x86_64.whl\", hash = \"sha256:2\", size = 30, upload-time = \"t\" }},\n]\n"
            )
        };
        let newer = lock("2");
        let project = Project { lock: Box::leak(newer.into_boxed_str()), ..MAIN };
        let mac = update_between(&lock("1"), &project, &|file| file.contains("macosx"));
        assert_eq!((mac.changes.len(), mac.bytes), (1, 10), "the Mac's file");
        let unknown = update_between(&lock("1"), &project, &|_| false);
        assert_eq!(unknown.bytes, 30, "no file known to fit: the largest, so the size said is not under");
    }

    #[test]
    fn an_environment_of_an_earlier_version_of_the_app_is_an_update_and_not_an_install() {
        let dir = tempfile::tempdir().unwrap();
        let paths = EnginePaths::new(dir.path());
        assert_eq!(paths.update(&|_| true), None, "nothing is installed");
        paths.write_project().unwrap();
        std::fs::create_dir_all(paths.venv().join("bin")).unwrap();
        std::fs::write(paths.venv().join("bin").join("python"), "").unwrap();
        let installed = Installed {
            python: "3.12.0".into(),
            pronunciada: "0.0.1".into(),
            faster_whisper: "1.2.1".into(),
            whisper_model: "small".into(),
            whisper_bytes: 1,
            scorer_bytes: 1,
        };
        std::fs::write(paths.marker(), serde_json::to_vec(&installed).unwrap()).unwrap();
        assert_eq!(paths.update(&|_| true), None, "the environment is this build's");

        std::fs::write(paths.project().join("uv.lock"), lock_with("pronunciada", "0.0.1")).unwrap();
        assert_eq!(paths.installed("small"), None);
        let update = paths.update(&|_| true).expect("a whole environment of another lock");
        assert_eq!(update.changes.len(), 1);
        assert_eq!(paths.whisper_model_before().as_deref(), Some("small"));

        // An install takes the marker away before it changes anything: one that stopped
        // halfway left an environment nothing is known of.
        std::fs::remove_file(paths.marker()).unwrap();
        assert_eq!(paths.update(&|_| true), None);
        assert_eq!(paths.whisper_model_before(), None);
    }

    #[test]
    fn the_second_engine_counts_as_installed_only_with_its_own_environment() {
        let dir = tempfile::tempdir().unwrap();
        let second = EnginePaths::new(dir.path()).scorer(ScorerKind::OpenPronounce);
        assert_eq!(second.installed_scorer(), None);

        second.write_project().unwrap();
        std::fs::create_dir_all(second.venv().join("bin")).unwrap();
        std::fs::write(second.venv().join("bin").join("python"), "").unwrap();
        assert_eq!(second.installed_scorer(), None, "an install that did not finish left no marker");
        let installed = InstalledScorer { python: "3.12.0".into(), version: "1.1.0".into(), scorer_bytes: 1 };
        std::fs::write(second.marker(), serde_json::to_vec(&installed).unwrap()).unwrap();
        assert_eq!(second.installed_scorer(), Some(installed));
        assert_eq!(EnginePaths::new(dir.path()).installed("small"), None, "and says nothing of the first");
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
            "rating": 0.78, "strictness": 0.5, "fluency": 0.8, "completeness": 1.0, "nativeness": 0.07, "scores": {},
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
        assert_eq!((scored.rating, scored.nativeness), (Some(0.78), Some(0.07)));
        assert!(scored.audio.unwrap().retry_recommended);

        // The second engine: fewer fields, and the sound it heard in place of one.
        let scored: Scored = serde_json::from_value(json!({
            "ok": true, "engine": "openpronounce 1.1.0", "text": "those", "rating": 0.52, "scores": {"accuracy": 52.0},
            "warnings": [], "audio": {"issues": [], "retry_recommended": false},
            "words": [{"text": "those", "prob": 0.4, "start": 0.2, "end": 0.46, "omitted": false,
                "phones": [{"ipa": "ð", "prob": 0.47, "start": 0.2, "end": 0.22, "heard": "d"},
                           {"ipa": "oʊ", "prob": 0.9, "start": 0.26, "end": 0.28},
                           {"ipa": "z", "prob": 0.07, "start": 0.44, "end": 0.46, "heard": ""}]}]
        }))
        .unwrap();
        let heard: Vec<_> = scored.words[0].phones.iter().map(|phone| phone.heard.as_deref()).collect();
        assert_eq!(heard, [Some("d"), None, Some("")]);
        assert_eq!((scored.words[0].stress_prob, scored.nativeness), (None, None));
    }

    #[test]
    fn a_model_another_program_downloaded_is_found_only_when_it_is_the_one_the_library_looks_for() {
        let dir = tempfile::tempdir().unwrap();
        let hub = dir.path().join("hub");
        let model = |folder: &str, weights: &[u8]| {
            let at = hub.join(folder);
            std::fs::create_dir_all(at.join("snapshots").join("abc")).unwrap();
            std::fs::create_dir_all(at.join("blobs")).unwrap();
            std::fs::write(at.join("blobs").join("b1"), weights).unwrap();
            std::fs::write(at.join("snapshots").join("abc").join("model.bin"), weights).unwrap();
            at
        };
        // The same weights for another transcriber, a copy from a publisher the library does
        // not ask, and a download of ours that was cut short.
        model("models--mlx-community--whisper-large-v3-turbo", b"weights");
        model("models--someone--faster-whisper-large-v3-turbo", b"weights");
        model("models--Systran--faster-whisper-small", b"");
        let hubs = [dir.path().join("no such folder"), hub.clone()];
        assert_eq!(find_whisper("large-v3-turbo", &hubs), None);
        assert_eq!(find_whisper("small", &hubs), None, "weights that are not whole are no model");

        let ours = model("models--mobiuslabsgmbh--faster-whisper-large-v3-turbo", b"weights");
        assert_eq!(find_whisper("large-v3-turbo", &hubs), Some(FoundModel { dir: ours, bytes: 7 }));
        assert_eq!(find_whisper("large-v3", &hubs), None, "another size is another model");
        let theirs = find_whisper("someone/faster-whisper-large-v3-turbo", &hubs).expect("a source asked for by its whole name");
        assert!(theirs.dir.ends_with("models--someone--faster-whisper-large-v3-turbo"));
    }

    #[test]
    fn a_new_version_of_the_transcriber_asks_for_a_look_at_where_its_models_come_from() {
        let pinned = pins(MAIN.lock).into_iter().find(|pin| pin.name == "faster-whisper").unwrap().version;
        assert_eq!(pinned, "1.2.1", "compare `whisper_source` with `_MODELS` in this version's faster_whisper/utils.py, then put the version here");
    }

    #[test]
    fn an_update_that_fails_is_still_an_update_and_a_first_install_is_not_one() {
        let dir = tempfile::tempdir().unwrap();
        let paths = EnginePaths::new(dir.path());
        let nowhere = dir.path().join("no-uv");
        let install = || super::install(&paths, &nowhere, &Launch::default(), &mut |_| {});
        // A first install that cannot begin is one still to be asked for.
        assert!(install().is_err());
        assert!(paths.update(&|_| true).is_none());

        // The environment of an earlier version, whole.
        let python = paths.venv().join("bin/python");
        std::fs::create_dir_all(python.parent().unwrap()).unwrap();
        std::fs::write(&python, "").unwrap();
        let earlier = MAIN.lock.replacen("version", "version ", 1);
        std::fs::write(paths.project().join("uv.lock"), &earlier).unwrap();
        std::fs::write(paths.marker(), r#"{"whisper_model":"small"}"#).unwrap();
        let before = paths.update(&|_| true).expect("an update");
        for _ in 0..2 {
            assert!(install().is_err(), "no network");
            assert_eq!(paths.update(&|_| true), Some(before.clone()), "and it is tried again");
            assert_eq!(paths.whisper_model_before().as_deref(), Some("small"));
            assert!(paths.installed("small").is_none(), "what is half in is not used");
        }
        // Once it is in there is nothing left of it.
        paths.mark(&Installed { python: String::new(), pronunciada: String::new(), faster_whisper: String::new(), whisper_model: "small".into(), whisper_bytes: 0, scorer_bytes: 0 }).unwrap();
        assert!(paths.update(&|_| true).is_none() && paths.installed("small").is_some());
        assert!(!paths.marker_before().exists() && !paths.lock_before().exists());
    }

    #[test]
    fn a_process_is_known_for_as_long_as_it_runs() {
        let known = Known::new(4_000_000_001);
        assert!(running().contains(&4_000_000_001));
        drop(known);
        assert!(!running().contains(&4_000_000_001));
    }
}
