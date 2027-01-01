//! The history's copy in iCloud Drive, and the history's own upkeep.
//!
//! The copy is a file for each of a person's Macs, in a folder of iCloud Drive that they can see.
//! The app writes its own Mac's and reads the others; macOS carries them. Nothing here runs on a
//! timer: the copy is brought up to date when something changed it (a nightly run, practice in the
//! report window), when the app starts and when the report window is opened, and only while the
//! person keeps one.

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use sov_core::{DataPaths, Db, Settings, history, now_ms};
use sov_platform_macos::{data_dir, history_copy_dir};

use crate::settings_window::Drive;

/// One at a time: a copy that was read from the database before the history was cleared must
/// not be written after it.
static WRITING: Mutex<()> = Mutex::new(());
/// Whether the person keeps a copy, as of now: work that was begun before they turned it off
/// writes nothing.
static KEPT: AtomicBool = AtomicBool::new(false);

/// Says whether the person keeps a copy: at the start, and whenever that may have changed.
pub fn keep(copy: bool) {
    KEPT.store(copy, Ordering::SeqCst);
}

/// Whether there is a place for the copy on this Mac.
pub fn drive() -> Drive {
    if history_copy_dir().is_some() { Drive::Ready } else { Drive::Off }
}

/// A failure in words a person can act on. macOS answers "not permitted" when the app was
/// refused the folder in Privacy & Security.
fn in_words(err: &sov_core::Error) -> String {
    let refused = matches!(err, sov_core::Error::Io { source, .. } if source.kind() == std::io::ErrorKind::PermissionDenied);
    if refused {
        "macOS did not let School of Voice into iCloud Drive. Allow it in System Settings, Privacy & Security, Files \
         and Folders, then turn this on again."
            .into()
    } else {
        format!("The copy could not be made: {err}")
    }
}

fn folder() -> Result<PathBuf, String> {
    history_copy_dir().ok_or_else(|| "iCloud Drive is not turned on on this Mac.".to_owned())
}

fn open() -> Result<Db, String> {
    Db::open(&DataPaths::new(data_dir()).db()).map_err(|err| err.to_string())
}

/// Brings the history and its copy to the same state, with a connection of the caller's
/// thread. Gives how many rows came from the other Macs. The log gets the counts, never a word.
pub fn sync() -> Result<usize, String> {
    let _writing = WRITING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if !KEPT.load(Ordering::SeqCst) {
        return Ok(0);
    }
    let folder = folder()?;
    let mut db = open()?;
    let synced = history::sync(&mut db, &folder, now_ms()).map_err(|err| in_words(&err))?;
    tracing::info!(taken = synced.taken, other_macs = synced.macs, "history copy brought up to date");
    if synced.passed_over > 0 {
        tracing::warn!(files = synced.passed_over, "a file of another Mac could not be read, or is of a newer version");
    }
    Ok(synced.taken)
}

/// The same on a thread of its own, when the person keeps a copy; `done` gets a failure.
pub fn sync_later(settings: &Settings, done: impl FnOnce(Result<usize, String>) + Send + 'static) {
    if !settings.history_copy {
        return;
    }
    let spawned = std::thread::Builder::new().name("history copy".into()).spawn(move || {
        let result = sync();
        if let Err(why) = &result {
            tracing::warn!("history copy: {why}");
        }
        done(result);
    });
    if let Err(err) = spawned {
        tracing::warn!("the history copy thread did not start: {err}");
    }
}

/// Forgets the history on this Mac, and in the copy when one is kept: with what was there it would
/// come back at the next start. The other Macs' files go too; this one's says that the history was
/// cleared, and a Mac that reads it clears its own.
pub fn clear(settings: &Settings) -> Result<usize, String> {
    let _writing = WRITING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut db = open()?;
    let gone = history::clear(&mut db, now_ms(), settings.history_copy).map_err(|err| err.to_string())?;
    if settings.history_copy {
        let folder = folder()?;
        // First what says that it was cleared, or another Mac would find its file gone and write it again.
        history::write_copy(&db, &folder, now_ms()).and_then(|()| history::remove_copies(&db, &folder, now_ms())).map_err(|err| in_words(&err))?;
    }
    tracing::info!(rows = gone, "history cleared");
    Ok(gone)
}

/// Takes into the history every scored day it does not have yet (the days scored before
/// there was a history), and gives the words it follows the kept days they were said on.
/// Once, at the start.
pub fn catch_up() {
    let taken = open().and_then(|mut db| {
        let settings = db.load_settings().map_err(|err| err.to_string())?;
        history::catch_up(&mut db, &settings).map_err(|err| err.to_string())
    });
    match taken {
        Ok(0) => {}
        Ok(days) => tracing::info!(days, "scored days taken into the history"),
        Err(why) => tracing::warn!("the history could not be brought up to date: {why}"),
    }
}
