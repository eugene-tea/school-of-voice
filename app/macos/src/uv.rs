//! uv, the tool that builds the engines' Python environments from their lock files. A Mac
//! need not have it: the app downloads one build of it, named here by version and
//! checksum, into the engines' folder, as the first step of an install a person started.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The version the app downloads. A newer one is taken by changing this and [`SHA256`]
/// together.
const VERSION: &str = "0.13.13";
/// The build for Apple silicon, as uv's releases name it. The archive holds a folder of
/// this name with the binary in it.
const BUILD: &str = "uv-aarch64-apple-darwin";
/// SHA-256 of that archive, as the release gives it. Nothing else is unpacked or run under
/// uv's name, whatever the download brought.
const SHA256: &str = "9e859ab62a9ad9a37ad8f33bb6982fd1529f1d6cd166355b77eb30fec703a5e5";

fn url() -> String {
    format!("https://github.com/astral-sh/uv/releases/download/{VERSION}/{BUILD}.tar.gz")
}

/// Where the app keeps its uv: in the engines' folder, so that it goes with them.
fn own(engines: &Path) -> PathBuf {
    engines.join("uv").join(VERSION).join("uv")
}

/// The uv to install with, downloaded first when the app has none. `SCHOOL_OF_VOICE_UV`
/// names another. `say` gets a line when there is a download to wait for.
pub fn ready(engines: &Path, say: &mut dyn FnMut(&str)) -> Result<PathBuf, String> {
    if let Some(named) = std::env::var_os("SCHOOL_OF_VOICE_UV").map(PathBuf::from) {
        return match named.is_file() {
            true => Ok(named),
            false => Err(format!("SCHOOL_OF_VOICE_UV names {}, which is not a file.", named.display())),
        };
    }
    let own = own(engines);
    if own.is_file() {
        return Ok(own);
    }
    say("uv, which installs the rest");
    match put_in(&own, SHA256, |to| download(&url(), to)) {
        Ok(()) => {
            tracing::info!(version = VERSION, "uv downloaded");
            Ok(own)
        }
        // A network that does not reach GitHub may still reach the packages, and a Mac
        // that has a uv of its own can install with that one.
        Err(why) => match on_this_mac() {
            Some(found) => {
                tracing::warn!("uv was not downloaded ({why}); the one on this Mac is used");
                Ok(found)
            }
            None => Err(format!("uv, which installs the engines, could not be downloaded: {why}. Check that the Mac is online and try again.")),
        },
    }
}

/// A uv that is on this Mac already: on the PATH, or where its installers put it. (An app
/// started by the Finder has only the system's PATH.)
fn on_this_mac() -> Option<PathBuf> {
    let on_path = std::env::var_os("PATH").into_iter().flat_map(|path| std::env::split_paths(&path).collect::<Vec<_>>());
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let usual = [home.as_ref().map(|home| home.join(".local/bin")), home.as_ref().map(|home| home.join(".cargo/bin"))]
        .into_iter()
        .flatten()
        .chain(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    on_path.chain(usual).map(|dir| dir.join("uv")).find(|path| path.is_file())
}

/// Puts the binary at `own` from the archive that `fetch` writes, if the archive is the one
/// `sha256` names. All of it or nothing: a download that stopped, or brought something
/// else, leaves no uv behind.
fn put_in(own: &Path, sha256: &str, fetch: impl FnOnce(&Path) -> Result<(), String>) -> Result<(), String> {
    let words = |err: std::io::Error| format!("the engines' folder could not be written ({err})");
    let (Some(home), Some(all)) = (own.parent(), own.parent().and_then(Path::parent)) else {
        return Err("its folder has no place".into());
    };
    let work = all.join(format!("download-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(words)?;
    let put = || {
        let archive = work.join("uv.tar.gz");
        fetch(&archive)?;
        let bytes = std::fs::read(&archive).map_err(words)?;
        if sha256_hex(&bytes).as_deref() != Some(sha256) {
            return Err("what came is not the file that was expected".to_owned());
        }
        let unpacked = Command::new("/usr/bin/tar")
            .arg("-xzf")
            .arg(&archive)
            .arg("-C")
            .arg(&work)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(words)?;
        let binary = work.join(BUILD).join("uv");
        if !unpacked.success() || !binary.is_file() {
            return Err("its archive could not be unpacked".to_owned());
        }
        // One uv is kept: another version's goes when this one is in.
        for other in std::fs::read_dir(all).map_err(words)?.flatten() {
            // Not another install's download, were one going on beside this one.
            if !other.file_name().to_string_lossy().starts_with("download-") {
                let _ = std::fs::remove_dir_all(other.path());
            }
        }
        std::fs::create_dir_all(home).map_err(words)?;
        std::fs::rename(&binary, own).map_err(words)
    };
    let result = put();
    let _ = std::fs::remove_dir_all(&work);
    result
}

/// Downloads `url` into the file `to`, over HTTPS only. The reason it did not come goes
/// into the log; a person is told that it did not.
fn download(url: &str, to: &Path) -> Result<(), String> {
    let curl = Command::new("/usr/bin/curl")
        .args(["--fail", "--location", "--silent", "--show-error"])
        .args(["--proto", "=https", "--proto-redir", "=https"])
        .args(["--connect-timeout", "30", "--max-time", "900", "--retry", "2"])
        // Several times the archive's size: more than that is not uv.
        .args(["--max-filesize", "100000000"])
        .arg("--output")
        .arg(to)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .map_err(|err| format!("the download could not be started ({err})"))?;
    if curl.status.success() {
        return Ok(());
    }
    tracing::warn!("uv download: {}", String::from_utf8_lossy(&curl.stderr).trim());
    Err("github.com could not be reached".into())
}

/// SHA-256 of `bytes` in hex, by the system's own library. `None` for more than it takes
/// in one call, which no archive here comes near.
fn sha256_hex(bytes: &[u8]) -> Option<String> {
    unsafe extern "C" {
        fn CC_SHA256(data: *const std::ffi::c_void, len: u32, md: *mut u8) -> *mut u8;
    }
    let len = u32::try_from(bytes.len()).ok()?;
    let mut digest = [0u8; 32];
    // SAFETY: `bytes` is `len` readable bytes, and CC_SHA256 writes the 32 bytes of a
    // SHA-256 digest into `digest`, which holds 32.
    unsafe { CC_SHA256(bytes.as_ptr().cast(), len, digest.as_mut_ptr()) };
    Some(digest.iter().map(|byte| format!("{byte:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of this test's own, empty.
    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("sov-uv-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// An archive laid out as uv's is, with `content` for the binary. Gives its checksum.
    fn archive(dir: &Path, content: &str) -> (PathBuf, String) {
        let folder = dir.join("made").join(BUILD);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("uv"), content).unwrap();
        let file = dir.join("made.tar.gz");
        let made = Command::new("/usr/bin/tar").arg("-czf").arg(&file).arg("-C").arg(dir.join("made")).arg(BUILD).status().unwrap();
        assert!(made.success());
        let sum = sha256_hex(&std::fs::read(&file).unwrap()).unwrap();
        (file, sum)
    }

    #[test]
    fn the_checksum_is_sha_256() {
        assert_eq!(sha256_hex(b"abc").unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!((SHA256.len(), SHA256.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())), (64, true));
        assert!(url().starts_with("https://github.com/astral-sh/uv/releases/download/") && url().contains(VERSION));
    }

    #[test]
    fn the_archive_that_was_expected_is_unpacked_and_another_versions_copy_goes() {
        let dir = scratch("put-in");
        let (file, sum) = archive(&dir, "the binary");
        let engines = dir.join("engines");
        let own = own(&engines);
        let older = engines.join("uv").join("0.0.1");
        std::fs::create_dir_all(&older).unwrap();
        std::fs::write(older.join("uv"), "an older one").unwrap();

        put_in(&own, &sum, |to| std::fs::copy(&file, to).map(|_| ()).map_err(|err| err.to_string())).unwrap();
        assert_eq!(std::fs::read_to_string(&own).unwrap(), "the binary");
        let kept: Vec<_> = std::fs::read_dir(engines.join("uv")).unwrap().flatten().map(|entry| entry.file_name()).collect();
        assert_eq!(kept, [std::ffi::OsString::from(VERSION)], "one uv, and nothing of the download");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn anything_else_leaves_no_uv_behind() {
        let dir = scratch("refused");
        let (file, _) = archive(&dir, "not what was expected");
        let own = own(&dir.join("engines"));

        // Another file than the one named, though it unpacks as uv does.
        let other = put_in(&own, SHA256, |to| std::fs::copy(&file, to).map(|_| ()).map_err(|err| err.to_string()));
        assert_eq!(other.unwrap_err(), "what came is not the file that was expected");
        // A download that did not come.
        let none = put_in(&own, SHA256, |_| Err("github.com could not be reached".into()));
        assert_eq!(none.unwrap_err(), "github.com could not be reached");
        assert!(!own.exists());
        assert_eq!(std::fs::read_dir(dir.join("engines").join("uv")).unwrap().count(), 0, "nothing of the download is left");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
