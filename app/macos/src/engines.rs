//! The engines on this Mac: where they are kept, how they are started, and the nightly run
//! as the app and the subcommands both start it.

use std::fs::File;
use std::os::fd::AsRawFd;
use std::path::PathBuf;

use sov_core::engine::{self, EnginePaths, Installed, Launch, ScorerKind, Sidecar};
use sov_core::nightly::{self, Night, Progress, Summary};
use sov_core::{DataPaths, Db, Settings, now_ms};
use sov_platform_macos::data_dir;

/// `SCHOOL_OF_VOICE_ENGINES` moves the engines, so that a test folder need not install its own.
pub fn engine_paths() -> EnginePaths {
    match std::env::var_os("SCHOOL_OF_VOICE_ENGINES") {
        Some(dir) => EnginePaths::new(dir),
        None => EnginePaths::new(DataPaths::new(data_dir()).engines_dir()),
    }
}

/// The uv binary: named by `SCHOOL_OF_VOICE_UV`, on the PATH, or where its installers put
/// it. (An app started by the Finder has only the system's PATH.)
pub fn find_uv() -> Option<PathBuf> {
    if let Some(named) = std::env::var_os("SCHOOL_OF_VOICE_UV") {
        return Some(PathBuf::from(named)).filter(|path| path.is_file());
    }
    let on_path = std::env::var_os("PATH").into_iter().flat_map(|path| std::env::split_paths(&path).collect::<Vec<_>>());
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let usual = [home.as_ref().map(|home| home.join(".local/bin")), home.as_ref().map(|home| home.join(".cargo/bin"))]
        .into_iter()
        .flatten()
        .chain(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    on_path.chain(usual).map(|dir| dir.join("uv")).find(|path| path.is_file())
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
    }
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
}

pub fn missing(settings: &Settings) -> Option<Missing> {
    if installed(settings).is_none() {
        Some(Missing::Engines)
    } else if !scorer_installed(settings.scorer, settings) {
        Some(Missing::Scorer(settings.scorer))
    } else {
        None
    }
}

/// What the install of `missing` puts on the Mac, with `scorer` as the engine chosen: for the
/// line under an Install button.
pub fn install_note(missing: Missing, scorer: ScorerKind) -> &'static str {
    match (missing, scorer) {
        (Missing::Scorer(_), _) => "A download of about 2.3 GB. It runs only on this Mac.",
        (Missing::Engines, ScorerKind::Pronunciada) => {
            "The transcriber and the scoring engine: a download of about 1.9 GB. They run only on this Mac."
        }
        (Missing::Engines, ScorerKind::OpenPronounce) => {
            "The transcriber and both scoring engines: a download of about 4.2 GB. They run only on this Mac."
        }
    }
}

/// Installs what [`missing`] names, and then what is still missing after it: on a Mac with
/// nothing and the second engine chosen, both. `say` gets a line per step.
pub fn install_missing(settings: &Settings, show_output: bool, say: &mut dyn FnMut(&str)) -> Result<(), String> {
    // One at a time: the report window and the Settings window can both ask.
    static INSTALLING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let Ok(_one) = INSTALLING.try_lock() else {
        return Err("An install is already going on.".into());
    };
    let text = |err: sov_core::Error| err.to_string();
    let uv = find_uv().ok_or(
        "uv is needed to install the engines and was not found. It is at docs.astral.sh/uv; install it and try again \
         (SCHOOL_OF_VOICE_UV names it).",
    )?;
    let launch = launch(settings, false, show_output);
    install_each(
        || missing(settings),
        |missing| match missing {
            Missing::Engines => engine::install(&engine_paths(), &uv, &launch, say).map(|_| ()).map_err(text),
            Missing::Scorer(kind) => {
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
        engines: engine_paths().scorer(settings.scorer),
        launch: launch(settings, false, false),
        history: settings.keep_history,
    }
}

/// The clips the next run has work to do on, with `settings.scorer` as the engine.
pub fn waiting(db: &Db, settings: &Settings) -> i64 {
    let count = |status: &str| db.count_clips_with_status(status).unwrap_or(0);
    count("captured") + count("failed") + db.count_clips_to_score(settings.scorer.id()).unwrap_or(0)
}

/// Whether every clip that waits was made on `date`, the local day.
pub fn waiting_is_of(db: &Db, settings: &Settings, date: &str) -> bool {
    db.count_clips_waiting_from_other_days(settings.scorer.id(), date).is_ok_and(|others| others == 0)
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
        None => {}
    }
    if waiting(&db, &settings) == 0 {
        return Ok(Summary::default());
    }

    let engines = engine_paths();
    let launch = launch(&settings, background, show_output);
    // A process for each role: the run holds the two separately, and each loads only the
    // model of its own role.
    let mut transcriber = Sidecar::start(&engines, &launch).map_err(text)?;
    let mut scorer = Sidecar::start(&engines.scorer(settings.scorer), &launch).map_err(text)?;
    nightly::run(
        Night {
            db: &mut db,
            paths: &paths,
            transcriber: &mut transcriber,
            scorer: &mut scorer,
            settings: &settings,
            now: now_ms(),
        },
        stop,
        progress,
    )
    .map_err(text)
}

#[cfg(test)]
mod tests {
    use chrono::{Local, TimeZone};

    use super::*;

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
