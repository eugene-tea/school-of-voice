//! The engines on this Mac: where they are kept, how they are started, and the nightly run
//! as the app and the subcommands both start it.

use std::fs::File;
use std::os::fd::AsRawFd;
use std::path::PathBuf;

use sov_core::engine::{EnginePaths, Installed, Launch, Sidecar};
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

pub fn installed(settings: &Settings) -> Option<Installed> {
    engine_paths().installed(&settings.whisper_model)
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
    if installed(&settings).is_none() {
        return Err("the engines are not installed".into());
    }
    let mut waiting = 0;
    for status in ["captured", "transcribed", "failed"] {
        waiting += db.count_clips_with_status(status).map_err(text)?;
    }
    if waiting == 0 {
        return Ok(Summary::default());
    }

    let engines = engine_paths();
    let launch = launch(&settings, background, show_output);
    // A process for each role: the run holds the two separately, and each loads only the
    // model of its own role.
    let mut transcriber = Sidecar::start(&engines, &launch).map_err(text)?;
    let mut scorer = Sidecar::start(&engines, &launch).map_err(text)?;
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
