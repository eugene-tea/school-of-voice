//! The engines on this Mac: where they are kept, how they are started, and the nightly run
//! as the app and the subcommands both start it.

use std::cell::RefCell;
use std::fs::File;
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex};

use sov_core::engine::{self, Aim, EnginePaths, Installed, Launch, Scored, Scorer, ScorerKind, Sidecar, Transcriber, Transcript, Update};
use sov_core::history;
use sov_core::nightly::{self, Night, Progress, Summary};
use sov_core::{DataPaths, Db, Language, Settings, now_ms};
use sov_platform_macos::data_dir;

/// `SCHOOL_OF_VOICE_ENGINES` moves the engines, so that a test folder need not install its own.
pub fn engine_paths() -> EnginePaths {
    match std::env::var_os("SCHOOL_OF_VOICE_ENGINES") {
        Some(dir) => EnginePaths::new(dir),
        None => EnginePaths::new(DataPaths::new(data_dir()).engines_dir()),
    }
}

/// How the engine process is started. `background`: at the priority macOS gives work nobody
/// is waiting for, on the efficiency cores, so a run in the morning is not felt.
pub fn launch(settings: &Settings, background: bool, show_output: bool) -> Launch {
    Launch {
        whisper_model: settings.whisper_model.clone(),
        wrapper: if background { vec!["/usr/sbin/taskpolicy".into(), "-b".into()] } else { Vec::new() },
        threads: if background { 4 } else { 0 },
        online: false,
        show_output,
        whisper_from: None,
    }
}

/// A copy of the transcriber's model that is on this Mac already, in the form the
/// transcriber reads: another program's download, or what an earlier install of the app's
/// own left. An install starts from it and has that much less to fetch.
pub fn found_whisper(settings: &Settings) -> Option<engine::FoundModel> {
    let env = |name: &str| std::env::var_os(name).map(PathBuf::from);
    let hubs: Vec<PathBuf> = [
        env("HF_HUB_CACHE"),
        env("HF_HOME").map(|home| home.join("hub")),
        env("HOME").map(|home| home.join(".cache").join("huggingface").join("hub")),
        // The app's own: an install that stopped after the model came has it already.
        Some(engine_paths().root().join("models").join("whisper")),
    ]
    .into_iter()
    .flatten()
    .collect();
    engine::find_whisper(&settings.whisper_model, &hubs)
}

/// The next time the clock shows `at` (hour, minute), after `now`.
pub fn next_run(now: chrono::DateTime<chrono::Local>, at: (u32, u32)) -> chrono::DateTime<chrono::Local> {
    use chrono::{Days, TimeZone};
    let on = |day: chrono::NaiveDate| {
        day.and_hms_opt(at.0, at.1, 0).and_then(|time| chrono::Local.from_local_datetime(&time).earliest())
    };
    let today = now.date_naive();
    on(today)
        .filter(|time| *time > now)
        .or_else(|| today.checked_add_days(Days::new(1)).and_then(on))
        // A time the clock skips on the day it changes: a day from now will do.
        .unwrap_or(now + chrono::Duration::days(1))
}

pub fn installed(settings: &Settings) -> Option<Installed> {
    engine_paths().installed(&settings.whisper_model)
}

/// Whether `kind` can score on this Mac.
pub fn scorer_installed(kind: ScorerKind, settings: &Settings) -> bool {
    match kind {
        ScorerKind::Pronunciada => installed(settings).is_some(),
        ScorerKind::OpenPronounce => engine_paths().scorer(kind).installed_scorer().is_some(),
    }
}

/// What has to be installed before the night's clips can be scored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Missing {
    /// The transcriber and the first scoring engine: nothing is installed.
    Engines,
    /// The engine chosen in Settings, which is a download of its own.
    Scorer(ScorerKind),
    /// What is installed is what an earlier version of the app pinned, and this version
    /// pins other engines: the environment of the transcriber and the first engine
    /// (`Pronunciada`), or the second engine's own. [`update`] says what changes.
    Update(ScorerKind),
}

/// Whether a file a lock names is one this Mac installs: a package for any system, or
/// one built for macOS on Apple silicon.
fn fits_this_mac(file: &str) -> bool {
    file.ends_with("-any.whl") || (file.contains("macosx") && (file.contains("arm64") || file.contains("universal2")))
}

/// What the update of `kind`'s environment changes, when it is one an earlier version of
/// the app installed.
pub fn update(kind: ScorerKind) -> Option<Update> {
    engine_paths().scorer(kind).update(&fits_this_mac)
}

pub fn missing(settings: &Settings) -> Option<Missing> {
    missing_of(
        installed(settings).is_some(),
        // An update keeps the transcriber's model: with another model chosen meanwhile,
        // what comes is that model's download, and the install says so.
        update(ScorerKind::Pronunciada).is_some() && engine_paths().whisper_model_before().as_deref() == Some(settings.whisper_model.as_str()),
        settings.scorer,
        || scorer_installed(settings.scorer, settings),
        || update(settings.scorer).is_some(),
    )
}

/// [`missing`], of what is on the disk: whether the first environment is this build's
/// (`first`) or an earlier version's (`first_outdated`), and the same of the engine chosen.
fn missing_of(
    first: bool,
    first_outdated: bool,
    scorer: ScorerKind,
    chosen: impl FnOnce() -> bool,
    chosen_outdated: impl FnOnce() -> bool,
) -> Option<Missing> {
    if !first {
        Some(if first_outdated { Missing::Update(ScorerKind::Pronunciada) } else { Missing::Engines })
    } else if chosen() {
        None
    } else if chosen_outdated() {
        Some(Missing::Update(scorer))
    } else {
        Some(Missing::Scorer(scorer))
    }
}

/// A size as a line under a button says it: megabytes to the ten, gigabytes to the tenth.
fn about(bytes: u64) -> String {
    let megabytes = bytes as f64 / 1e6;
    if megabytes < 950.0 { format!("{:.0} MB", (megabytes / 10.0).round().max(1.0) * 10.0) } else { format!("{:.1} GB", megabytes / 1e3) }
}

/// The name a person knows a package by, for the ones they were told of at the install.
fn part_name(package: &str) -> Option<&'static str> {
    match package {
        "pronunciada" => Some(ScorerKind::Pronunciada.name()),
        "openpronounce" => Some(ScorerKind::OpenPronounce.name()),
        "faster-whisper" => Some("Whisper’s library"),
        _ => None,
    }
}

/// `text` as the first words of a line.
pub fn capital(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map_or_else(String::new, |first| first.to_uppercase().chain(letters).collect())
}

/// The update that `missing` is, when it is one.
pub fn update_of(missing: Option<Missing>) -> Option<Update> {
    match missing {
        Some(Missing::Update(kind)) => update(kind),
        _ => None,
    }
}

/// What an update is of, in a few words: "Pronunciada", or "the engines" when it changes
/// nothing a person knows by name.
pub fn update_name(update: Option<&Update>) -> String {
    let named: Vec<&str> = update.iter().flat_map(|update| &update.changes).filter_map(|change| part_name(&change.package)).collect();
    match named.as_slice() {
        [] => "the engines".to_owned(),
        [one] => (*one).to_owned(),
        [first, rest @ ..] => format!("{first} and {}", rest.join(" and ")),
    }
}

/// What the update brings, for the line beside its button: the versions of what a person
/// knows by name, the size of the download, and that the transcriber's model stays.
pub fn update_note(update: Option<&Update>) -> String {
    let Some(update) = update else { return "A newer version of the engines comes with this version of School of Voice.".to_owned() };
    let versions: Vec<String> = update
        .changes
        .iter()
        .filter_map(|change| {
            let name = part_name(&change.package)?;
            Some(match &change.from {
                Some(from) => format!("{name} {} (yours is {from})", change.to),
                None => format!("{name} {}", change.to),
            })
        })
        .collect();
    let comes = match versions.as_slice() {
        [] => "This version of School of Voice comes with newer parts of the engines".to_owned(),
        versions => format!("This version of School of Voice comes with {}", versions.join(" and ")),
    };
    format!("{comes}: a download of about {}. Whisper’s model stays as it is.", about(update.bytes))
}

/// What the install of `missing` puts on the Mac, with `scorer` as the engine chosen: for the
/// line under an Install button.
/// `whisper_found`: a copy of the transcriber's model is on the Mac already ([`found_whisper`]).
pub fn install_note(missing: Missing, scorer: ScorerKind, whisper_found: bool, update: Option<&Update>) -> String {
    let whisper = if whisper_found { "Whisper, found on this Mac" } else { "Whisper (1.5 GB)" };
    match (missing, scorer) {
        (Missing::Update(_), _) => update_note(update),
        (Missing::Scorer(_), _) => "A download of about 2.3 GB. It runs only on this Mac.".to_owned(),
        (Missing::Engines, ScorerKind::Pronunciada) => {
            format!("{whisper} writes down what you said, and Pronunciada (0.4 GB) scores it. Both run only on this Mac.")
        }
        (Missing::Engines, ScorerKind::OpenPronounce) => format!(
            "{whisper} writes down what you said; Pronunciada (0.4 GB) and OpenPronounce (2.3 GB) score it. All run only \
             on this Mac."
        ),
    }
}

/// The step of the install that is going on, whoever started it.
static GOING: Mutex<Option<String>> = Mutex::new(None);

fn set_going(step: Option<&str>) {
    if let Ok(mut going) = GOING.lock() {
        *going = step.map(str::to_owned);
    }
}

/// The step of an install that is going on now, for a window that did not start it: one
/// the app began by itself, or the other window did.
pub fn going() -> Option<String> {
    GOING.lock().ok()?.clone()
}

/// Installs what [`missing`] names, and then what is still missing after it: on a Mac with
/// nothing and the second engine chosen, both. `say` gets a line per step.
pub fn install_missing(settings: &Settings, show_output: bool, say: &mut dyn FnMut(&str)) -> Result<(), String> {
    // One at a time: the report window and the Settings window can both ask, and the app
    // starts an update by itself.
    static INSTALLING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let Ok(_one) = INSTALLING.try_lock() else {
        return Err("An install is already going on.".into());
    };
    struct Going;
    impl Drop for Going {
        fn drop(&mut self) {
            set_going(None);
        }
    }
    let _going = Going;
    set_going(Some("starting"));
    let say = &mut |step: &str| {
        set_going(Some(step));
        say(step);
    };
    let text = |err: sov_core::Error| err.to_string();
    let uv = crate::uv::ready(engine_paths().root(), say)?;
    let mut launch = launch(settings, false, show_output);
    launch.whisper_from = found_whisper(settings).map(|found| found.dir);
    install_each(
        || missing(settings),
        |missing| match missing {
            Missing::Engines | Missing::Update(ScorerKind::Pronunciada) => {
                engine::install(&engine_paths(), &uv, &launch, say).map(|_| ()).map_err(text)
            }
            Missing::Scorer(kind) | Missing::Update(kind) => {
                say(kind.name());
                engine::install_scorer(&engine_paths().scorer(kind), &uv, &launch, say).map(|_| ()).map_err(text)
            }
        },
    )
}

/// Installs what `missing` names, one thing after another, until nothing is. An install
/// that ended well and left its own thing missing is not tried again: it would be for ever.
fn install_each(
    missing: impl Fn() -> Option<Missing>,
    mut install: impl FnMut(Missing) -> Result<(), String>,
) -> Result<(), String> {
    let mut installed = None;
    while let Some(missing) = missing() {
        if installed == Some(missing) {
            let what = match missing {
                Missing::Engines => "The engines were",
                Missing::Scorer(kind) => &format!("{} was", kind.name()),
                Missing::Update(_) => "The update of the engines was",
            };
            return Err(format!("{what} installed and still cannot be found."));
        }
        install(missing)?;
        installed = Some(missing);
    }
    Ok(())
}

/// The engine a practice try is scored by.
pub fn judge(settings: &Settings) -> crate::practice::Judge {
    crate::practice::Judge {
        scorer: settings.scorer,
        language: settings.language,
        engines: engine_paths().scorer(settings.scorer),
        launch: launch(settings, false, false),
        history: settings.keep_history,
    }
}

/// The engines of a practice session: the transcriber, and the engine chosen to score.
pub fn session(settings: &Settings) -> crate::session::Engines {
    crate::session::Engines {
        transcriber: engine_paths(),
        scorer: engine_paths().scorer(settings.scorer),
        launch: launch(settings, false, false),
    }
}

/// The clips the next run has work to do on, with `settings.scorer` as the engine.
pub fn waiting(db: &Db, settings: &Settings) -> i64 {
    let count = |status: &str| db.count_clips_with_status(status).unwrap_or(0);
    // Where the engine chosen hears no accent, the clips wait for the one that does as well.
    let by = settings.scoring();
    let to_score = |by| db.count_clips_to_score(by).unwrap_or(0);
    count("captured") + count("failed") + to_score(by).max(to_score(by.accent_by()))
}

/// Whether every clip that waits was made on `date`, the local day.
pub fn waiting_is_of(db: &Db, settings: &Settings, date: &str) -> bool {
    db.count_clips_waiting_from_other_days(settings.scoring(), date).is_ok_and(|others| others == 0)
}

/// Holds `nightly.lock` for as long as it lives: one run at a time, whoever starts it.
struct RunLock(#[allow(dead_code)] File);

impl RunLock {
    fn take(paths: &DataPaths) -> Result<Self, String> {
        let path = paths.root().join("nightly.lock");
        let file = sov_core::paths::create_private(&path).map_err(|err| format!("{}: {err}", path.display()))?;
        // SAFETY: flock on a descriptor this function owns.
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            return Err("the recordings are already being processed".into());
        }
        Ok(Self(file))
    }
}

/// Transcribes and scores every clip that is waiting. Opens the database for itself, so it
/// can run on any thread, beside the capture service.
pub fn run_nightly(
    background: bool,
    show_output: bool,
    stop: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(Progress),
) -> Result<Summary, String> {
    let text = |err: sov_core::Error| err.to_string();
    let paths = DataPaths::new(data_dir());
    if !paths.db().exists() {
        return Err(format!("no data yet in {}", paths.root().display()));
    }
    let _lock = RunLock::take(&paths)?;
    let mut db = Db::open(&paths.db()).map_err(text)?;
    let settings = db.load_settings().map_err(text)?;
    match missing(&settings) {
        Some(Missing::Engines) => return Err("the engines are not installed".into()),
        Some(Missing::Scorer(kind)) => return Err(format!("{} is chosen in Settings and is not installed", kind.name())),
        // The person put this version of the app in, and its engines come with it: an
        // update that did not go in at the app's start (no network then) is tried again
        // before the night's work, which could not be done without it.
        Some(Missing::Update(kind)) => {
            tracing::info!(engine = kind.id(), "the engines are an earlier version's: bringing them up to date first");
            install_missing(&settings, false, &mut |_| {}).map_err(|why| format!("the update of the engines did not go in: {why}"))?;
        }
        None => {}
    }
    let engines = engine_paths();
    let launch = launch(&settings, background, show_output);
    let summary = if waiting(&db, &settings) == 0 {
        Summary::default()
    } else {
        let summary = score_waiting(&mut db, &paths, &settings, &engines, &launch, stop, progress)?;
        // The accent is a part of every score. An engine that hears none has it listened
        // for by the first one, which is there whichever is chosen.
        let accent = settings.scoring().accent_by();
        if accent.scorer != settings.scorer && !stop() && db.count_clips_to_score(accent).map_err(text)? > 0 {
            let settings = Settings { scorer: accent.scorer, ..settings.clone() };
            score_waiting(&mut db, &paths, &settings, &engines, &launch, stop, progress)?;
        }
        summary
    };
    // The night's numbers are kept by now. Words without their sounds are listed all the
    // same, and are looked up again after the next run.
    if !stop()
        && let Err(why) = look_up_sounds(&mut db, &engines, &launch)
    {
        tracing::warn!("the sounds of the history's words were not looked up: {why}");
    }
    Ok(summary)
}

/// Looks up the sounds of the words that came into the history or the bookmarks since it
/// was last done. The first engine's environment is there whichever engine scores, and no
/// process starts when there is no such word.
fn look_up_sounds(db: &mut Db, engines: &EnginePaths, launch: &Launch) -> sov_core::Result<()> {
    let words = history::unspelled(db)?;
    if words.is_empty() {
        return Ok(());
    }
    let mut speller = Sidecar::start(engines, launch)?;
    for (language, words) in words {
        history::spell(db, language, &words, &mut speller)?;
    }
    Ok(())
}

/// Transcribes and scores the clips that wait.
fn score_waiting(
    db: &mut Db,
    paths: &DataPaths,
    settings: &Settings,
    engines: &EnginePaths,
    launch: &Launch,
    stop: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(Progress),
) -> Result<Summary, String> {
    // A process for each role, which loads only the model of its own role, and one of
    // them at a time.
    let turns = RefCell::new(Turns::new(|role| {
        let paths = match role {
            Role::Transcriber => engines.clone(),
            Role::Scorer => engines.scorer(settings.scorer),
        };
        Sidecar::start(&paths, launch)
    }));
    nightly::run(
        Night {
            db,
            paths,
            transcriber: &mut Transcribing(&turns),
            scorer: &mut Scoring(&turns),
            settings,
            now: now_ms(),
        },
        stop,
        progress,
    )
    .map_err(|err| err.to_string())
}

/// Whether the person is being recorded now, and whether a run that waits for them to be
/// done has been told to go on.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
struct Speaking {
    now: bool,
    hurried: bool,
}

impl Speaking {
    /// Whether a run that nobody asked for waits before its next clip.
    fn holds(self) -> bool {
        self.now && !self.hurried
    }
}

static SPEAKING: (Mutex<Speaking>, Condvar) = (Mutex::new(Speaking { now: false, hurried: false }), Condvar::new());

fn speaking(change: impl FnOnce(&mut Speaking)) {
    let mut speaking = SPEAKING.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    change(&mut speaking);
    SPEAKING.1.notify_all();
}

/// The app says whether the person is being recorded: from the capture's status.
pub fn set_speaking(now: bool) {
    speaking(|speaking| {
        speaking.now = now;
        // Asked once, for the speaking that was going on then.
        if !now {
            speaking.hurried = false;
        }
    });
}

/// A person asked for the clips to be scored now: a run that is waiting goes on, for as
/// long as the speaking that held it lasts.
pub fn hurry() {
    speaking(|speaking| speaking.hurried = speaking.now);
}

/// For the run that starts by itself, between two clips: waits for as long as the person
/// is being recorded. The run is at the lowest priority and still takes memory
/// and the efficiency cores; a Mac that slept through the night starts it when it wakes,
/// which is when its person starts to talk. The clip in hand is finished; the next one,
/// and an engine process not yet started, wait. Nothing is polled: the status wakes it.
pub fn wait_while_speaking() {
    let (lock, woken) = &SPEAKING;
    let mut speaking = lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if speaking.holds() {
        tracing::info!("the nightly run waits: the microphone is in use");
        while speaking.holds() {
            speaking = woken.wait(speaking).unwrap_or_else(|poisoned| poisoned.into_inner());
        }
        tracing::info!("the nightly run goes on");
    }
}

/// What an engine process does in a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    Transcriber,
    Scorer,
}

/// The engine processes of a run, one at a time and each only when it is first asked for
/// something. A run transcribes every clip that waits before it scores one, so the two
/// models, more than a gigabyte each, need never be in memory together; and a run with
/// nothing to transcribe (the clips are waiting for another engine's scores) starts no
/// transcriber at all.
struct Turns<P, F> {
    start: F,
    running: Option<(Role, P)>,
}

impl<P, F: FnMut(Role) -> sov_core::Result<P>> Turns<P, F> {
    fn new(start: F) -> Self {
        Self { start, running: None }
    }

    /// The process of `role`, started now if it is not the one running. The other one
    /// ends first: its model has left memory before this one's is loaded.
    fn of(&mut self, role: Role) -> sov_core::Result<&mut P> {
        if self.running.as_ref().is_none_or(|(running, _)| *running != role) {
            self.running = None;
            // A process that will not start is an engine that is gone: the run ends, and
            // the clips are left for the next one.
            let started = (self.start)(role).map_err(|err| match err {
                down @ sov_core::Error::EngineDown(_) => down,
                other => sov_core::Error::EngineDown(other.to_string()),
            })?;
            self.running = Some((role, started));
        }
        match &mut self.running {
            Some((_, process)) => Ok(process),
            None => Err(sov_core::Error::EngineDown("the engine did not start".into())),
        }
    }

    /// Puts a question to the process of `role`. One that is gone is let go of, so that the next
    /// question has a new one.
    fn ask<T>(&mut self, role: Role, question: impl FnOnce(&mut P) -> sov_core::Result<T>) -> sov_core::Result<T> {
        let answer = question(self.of(role)?);
        if matches!(answer, Err(sov_core::Error::EngineDown(_))) {
            self.running = None;
        }
        answer
    }
}

struct Transcribing<'a, P, F>(&'a RefCell<Turns<P, F>>);

impl<P: Transcriber, F: FnMut(Role) -> sov_core::Result<P>> Transcriber for Transcribing<'_, P, F> {
    fn transcribe(&mut self, wav: &Path, languages: &[Language]) -> sov_core::Result<Transcript> {
        self.0.borrow_mut().ask(Role::Transcriber, |process| process.transcribe(wav, languages))
    }
}

struct Scoring<'a, P, F>(&'a RefCell<Turns<P, F>>);

impl<P: Scorer, F: FnMut(Role) -> sov_core::Result<P>> Scorer for Scoring<'_, P, F> {
    fn score(&mut self, wav: &Path, text: &str, language: Language, aim: Aim) -> sov_core::Result<Scored> {
        self.0.borrow_mut().ask(Role::Scorer, |process| process.score(wav, text, language, aim))
    }
}

/// Ends every process the app has going, for one that is quitting: the engines' and an
/// install's. A process in the middle of a clip would otherwise work on for minutes with
/// nobody to answer to; its clip is left as it was, for the next run. An install that is ended
/// begins again where it was, when it is next asked for.
pub fn end_all() {
    for pid in engine::running() {
        let Ok(pid) = libc::pid_t::try_from(pid) else { continue };
        // SAFETY: a signal to a process this app started and has not yet waited for.
        unsafe { libc::kill(pid, libc::SIGTERM) };
    }
}

/// Whether recordings of a day before today wait for a run: the Mac was off at its hour, or
/// the app was not running.
pub fn owed() -> bool {
    let paths = DataPaths::new(data_dir());
    let today = sov_core::paths::local_date(now_ms());
    let owed = Db::open(&paths.db()).and_then(|db| {
        let settings = db.load_settings()?;
        let by = settings.scoring();
        Ok(missing(&settings).is_none() && db.count_clips_owed(by, &today)?.max(db.count_clips_owed(by.accent_by(), &today)?) > 0)
    });
    owed.unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use chrono::{Local, TimeZone};
    use sov_core::engine::Change;

    use super::*;

    fn newer(package: &str, from: &str, to: &str) -> Change {
        Change { package: package.into(), from: Some(from.into()), to: to.into() }
    }

    #[test]
    fn engines_an_earlier_version_installed_are_an_update_and_not_an_install() {
        use ScorerKind::{OpenPronounce, Pronunciada};
        let never = || -> bool { unreachable!("the first environment is not there: the second is not looked at") };
        assert_eq!(missing_of(false, false, Pronunciada, never, never), Some(Missing::Engines));
        assert_eq!(missing_of(false, true, OpenPronounce, never, never), Some(Missing::Update(Pronunciada)), "the first environment, whichever engine is chosen");
        assert_eq!(missing_of(true, false, Pronunciada, || true, || false), None);
        assert_eq!(missing_of(true, false, OpenPronounce, || false, || false), Some(Missing::Scorer(OpenPronounce)));
        assert_eq!(missing_of(true, false, OpenPronounce, || false, || true), Some(Missing::Update(OpenPronounce)));
    }

    #[test]
    fn an_update_says_what_comes_how_large_it_is_and_what_stays() {
        let update = Update { changes: vec![newer("pronunciada", "1.3.0", "1.6.0")], bytes: 124_006_216 };
        assert_eq!(update_name(Some(&update)), "Pronunciada");
        assert_eq!(
            update_note(Some(&update)),
            "This version of School of Voice comes with Pronunciada 1.6.0 (yours is 1.3.0): a download of about 120 MB. Whisper’s model stays as it is."
        );
        assert_eq!(install_note(Missing::Update(ScorerKind::Pronunciada), ScorerKind::Pronunciada, false, Some(&update)), update_note(Some(&update)));

        // Parts nobody was told of by name are not named now: the size is what matters.
        let parts = Update { changes: vec![newer("numpy", "2.5.4", "2.5.5")], bytes: 6_400_000 };
        assert_eq!(update_name(Some(&parts)), "the engines");
        assert!(update_note(Some(&parts)).starts_with("This version of School of Voice comes with newer parts of the engines: a download of about 10 MB."));
        let both = Update { changes: vec![newer("faster-whisper", "1.2.1", "1.3.0"), newer("numpy", "1", "2"), newer("pronunciada", "1.6.0", "1.7.0")], bytes: 2_300_000_000 };
        assert_eq!(update_name(Some(&both)), "Whisper’s library and Pronunciada");
        assert!(update_note(Some(&both)).contains("a download of about 2.3 GB"), "{}", update_note(Some(&both)));
        // What is on the disk could not be read as a list of packages.
        assert_eq!(update_name(None), "the engines");
        assert_eq!(capital(&update_name(None)), "The engines");
    }

    #[test]
    fn a_file_of_a_lock_counts_when_this_mac_installs_it() {
        assert!(fits_this_mac("pronunciada-1.6.0-py3-none-any.whl"));
        assert!(fits_this_mac("onnxruntime-1.32.0-cp312-cp312-macosx_14_0_arm64.whl"));
        assert!(fits_this_mac("numpy-2.5.5-cp312-cp312-macosx_11_0_universal2.whl"));
        assert!(!fits_this_mac("onnxruntime-1.32.0-cp312-cp312-manylinux_2_28_aarch64.whl"));
        assert!(!fits_this_mac("onnxruntime-1.32.0-cp312-cp312-macosx_14_0_x86_64.whl"));
    }

    /// An engine process that notes in a log what it was started as, what it was asked,
    /// and when it ended.
    struct Fake<'a>(Role, &'a RefCell<Vec<String>>);

    impl Drop for Fake<'_> {
        fn drop(&mut self) {
            self.1.borrow_mut().push(format!("{:?} ends", self.0));
        }
    }

    impl Transcriber for Fake<'_> {
        fn transcribe(&mut self, _wav: &Path, _languages: &[Language]) -> sov_core::Result<Transcript> {
            self.1.borrow_mut().push("transcribes".into());
            Err(sov_core::Error::Engine("no speech".into()))
        }
    }

    impl Scorer for Fake<'_> {
        fn score(&mut self, _wav: &Path, _text: &str, _language: Language, _aim: Aim) -> sov_core::Result<Scored> {
            self.1.borrow_mut().push("scores".into());
            Err(sov_core::Error::Engine("no speech".into()))
        }
    }

    #[test]
    fn an_engine_process_starts_when_its_stage_does_and_the_two_are_never_up_together() {
        let log = RefCell::new(Vec::new());
        let wav = Path::new("speech.wav");
        {
            let turns = RefCell::new(Turns::new(|role| {
                log.borrow_mut().push(format!("{role:?} starts"));
                Ok(Fake(role, &log))
            }));
            assert!(log.borrow().is_empty(), "a run with nothing to do starts nothing");
            let (mut transcriber, mut scorer) = (Transcribing(&turns), Scoring(&turns));
            let _ = transcriber.transcribe(wav, &[Language::English]);
            let _ = transcriber.transcribe(wav, &[Language::English]);
            let _ = scorer.score(wav, "so", Language::English, Aim::Understood);
            let _ = scorer.score(wav, "so", Language::English, Aim::Understood);
        }
        assert_eq!(
            log.borrow().as_slice(),
            ["Transcriber starts", "transcribes", "transcribes", "Transcriber ends", "Scorer starts", "scores", "scores", "Scorer ends"]
        );

        // Clips that wait for another engine's scores: no transcriber is started at all.
        log.borrow_mut().clear();
        {
            let turns = RefCell::new(Turns::new(|role| {
                log.borrow_mut().push(format!("{role:?} starts"));
                Ok(Fake(role, &log))
            }));
            let _ = Scoring(&turns).score(wav, "so", Language::English, Aim::Understood);
        }
        assert_eq!(log.borrow().as_slice(), ["Scorer starts", "scores", "Scorer ends"]);
    }

    #[test]
    fn a_process_that_will_not_start_ends_the_run_and_marks_no_clip() {
        let turns: RefCell<Turns<Fake, _>> = RefCell::new(Turns::new(|_| Err(sov_core::Error::Engine("no interpreter".into()))));
        let failed = Transcribing(&turns).transcribe(Path::new("speech.wav"), &[Language::English]);
        assert!(matches!(failed, Err(sov_core::Error::EngineDown(_))), "{failed:?}");
    }

    #[test]
    fn a_run_nobody_asked_for_waits_while_the_person_is_recorded_until_it_is_asked_for() {
        let mut speaking = Speaking::default();
        assert!(!speaking.holds());
        speaking.now = true;
        assert!(speaking.holds());
        // Score Today's Clips, pressed in the middle of a meeting: the run goes on.
        speaking.hurried = true;
        assert!(!speaking.holds());
    }

    #[test]
    fn an_install_goes_on_to_what_is_still_missing_and_gives_up_on_what_stays_missing() {
        use std::cell::RefCell;
        let second = Missing::Scorer(ScorerKind::OpenPronounce);
        // Nothing on the Mac and the second engine chosen: the engines, then that one.
        let left = RefCell::new(vec![second, Missing::Engines]);
        let done = RefCell::new(Vec::new());
        let result = install_each(
            || left.borrow().last().copied(),
            |missing| {
                done.borrow_mut().push(missing);
                left.borrow_mut().pop();
                Ok(())
            },
        );
        assert_eq!((result, done.into_inner()), (Ok(()), vec![Missing::Engines, second]));

        // An install that says it went well and left the engine missing is tried once.
        let tries = RefCell::new(0);
        let result = install_each(
            || Some(second),
            |_| {
                *tries.borrow_mut() += 1;
                Ok(())
            },
        );
        assert_eq!(tries.into_inner(), 1);
        assert!(result.is_err_and(|why| why.starts_with("OpenPronounce was installed and still cannot be found.")));

        // One that fails says why, and nothing after it is tried.
        assert_eq!(install_each(|| Some(Missing::Engines), |_| Err("no network".into())), Err("no network".into()));
        assert_eq!(install_each(|| None, |_| Err("not asked".into())), Ok(()));
    }

    #[test]
    fn the_nightly_run_is_at_the_next_time_the_clock_shows_its_hour() {
        let at = |day, hour, minute| Local.with_ymd_and_hms(2026, 12, day, hour, minute, 0).unwrap();
        assert_eq!(next_run(at(7, 21, 30), (2, 0)), at(8, 2, 0));
        assert_eq!(next_run(at(8, 1, 59), (2, 0)), at(8, 2, 0));
        // At the time itself the run is the next day's: it has just been started.
        assert_eq!(next_run(at(8, 2, 0), (2, 0)), at(9, 2, 0));
        assert_eq!(next_run(at(8, 2, 1), (23, 45)), at(8, 23, 45));
    }
}
