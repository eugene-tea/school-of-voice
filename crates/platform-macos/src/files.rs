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

/// `~/Library/Logs/School of Voice`.
pub fn log_dir() -> PathBuf {
    match std::env::var_os(HOME_OVERRIDE) {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir).join("logs"),
        _ => home().join("Library/Logs").join(APP_FOLDER),
    }
}

/// Marks a file or folder as not to be backed up (Time Machine, and iCloud where it
/// applies). A clip deleted after seven days must not live on in a backup.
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
