//! Where School of Voice keeps things on a Mac, and keeping them out of backups.

use std::path::{Path, PathBuf};

use objc2::rc::autoreleasepool;
use objc2_foundation::{NSNumber, NSString, NSURL, NSURLIsExcludedFromBackupKey};
use sov_platform::{PlatformError, Result};

/// `SCHOOL_OF_VOICE_HOME` moves everything (data and logs) into one folder: test runs use
/// it to stay away from a person's real data.
const HOME_OVERRIDE: &str = "SCHOOL_OF_VOICE_HOME";
const APP_FOLDER: &str = "School of Voice";

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"))
}

/// `~/Library/Application Support/School of Voice`. Application Support, not Documents or
/// Desktop: the app reaches it without a file-access prompt.
pub fn data_dir() -> PathBuf {
    match std::env::var_os(HOME_OVERRIDE) {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => home().join("Library/Application Support").join(APP_FOLDER),
    }
}

/// Whether the data is in a folder named for this run, and not where a person's own is. What
/// macOS keeps for the app by its bundle ID (a window's place and size) is the person's in
/// both, and is left alone by such a run.
pub fn is_test_run() -> bool {
    std::env::var_os(HOME_OVERRIDE).is_some_and(|dir| !dir.is_empty())
}

/// The folder in iCloud Drive for the copy of the history: `School of Voice` at its top,
/// where a person can see it. `None` while iCloud Drive is not turned on on this Mac. The
/// app makes no connection of its own: macOS carries what is written there.
///
/// A test run (a data folder of its own) gets a folder of its own beside it, never a
/// person's iCloud Drive.
pub fn history_copy_dir() -> Option<PathBuf> {
    match std::env::var_os(HOME_OVERRIDE) {
        Some(dir) if !dir.is_empty() => Some(PathBuf::from(dir).join("copy")),
        _ => {
            let drive = home().join("Library/Mobile Documents/com~apple~CloudDocs");
            drive.is_dir().then(|| drive.join(APP_FOLDER))
        }
    }
}

/// `~/Library/Logs/School of Voice`.
pub fn log_dir() -> PathBuf {
    match std::env::var_os(HOME_OVERRIDE) {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir).join("logs"),
        _ => home().join("Library/Logs").join(APP_FOLDER),
    }
}

/// Marks a file or folder as not to be backed up (Time Machine, and iCloud where it
/// applies). A clip deleted when its retention is over must not live on in a backup.
pub fn exclude_from_backup(path: &Path) -> Result<()> {
    let text = path
        .to_str()
        .ok_or_else(|| PlatformError::Other(format!("not a UTF-8 path: {}", path.display())))?;
    autoreleasepool(|_| {
        let url = NSURL::fileURLWithPath(&NSString::from_str(text));
        // SAFETY: the key is the system's own constant, and its value is a boolean number.
        let result = unsafe {
            url.setResourceValue_forKey_error(Some(&NSNumber::new_bool(true)), NSURLIsExcludedFromBackupKey)
        };
        result.map_err(|err| PlatformError::Other(format!("{}: {}", path.display(), err.localizedDescription())))
    })
}
