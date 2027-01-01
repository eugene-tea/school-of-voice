//! From a process ID to the app a person would name for it.
//!
//! The audio system reports the process that opened the microphone, and that is seldom the
//! app itself: an editor records from a helper inside its bundle, a browser from a renderer
//! or a system XPC service, a command-line tool has no bundle at all. The rules are written
//! in apps, so each holder is traced back to one:
//!
//! 1. the app bundle the process's own executable is inside (the outermost `.app`);
//! 2. else the app of the process macOS holds responsible for it, the one whose name the
//!    microphone permission is granted under (a tool run in a terminal is the terminal);
//! 3. else the nearest ancestor that is inside an app.

use std::collections::HashMap;
use std::ffi::{CStr, OsStr, c_int, c_void};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use objc2::rc::autoreleasepool;
use objc2_foundation::{NSBundle, NSString};
use sov_platform::MicHolder;

/// More than any process tree is deep; the bound is against a loop in a tree read while it
/// changes.
const MAX_ANCESTORS: usize = 32;

pub fn describe(pid: i32, process_bundle_id: Option<String>) -> MicHolder {
    let path = executable(pid);
    MicHolder {
        pid,
        app_bundle_id: app_of(pid, path.as_deref()),
        process_bundle_id: process_bundle_id.filter(|id| !id.is_empty()),
        executable: path
            .as_deref()
            .and_then(Path::file_name)
            .map(|name| name.to_string_lossy().into_owned()),
        outputs: Vec::new(),
    }
}

fn app_of(pid: i32, path: Option<&Path>) -> Option<String> {
    if let Some(id) = path.and_then(app_bundle_id) {
        return Some(id);
    }
    if let Some(responsible) = responsible_pid(pid)
        && responsible != pid
        && let Some(id) = executable(responsible).as_deref().and_then(app_bundle_id)
    {
        return Some(id);
    }
    let mut current = pid;
    for _ in 0..MAX_ANCESTORS {
        current = parent_pid(current)?;
        if current <= 1 {
            return None;
        }
        if let Some(id) = executable(current).as_deref().and_then(app_bundle_id) {
            return Some(id);
        }
    }
    None
}

fn executable(pid: i32) -> Option<PathBuf> {
    let mut buf = [0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: the buffer is valid for the size given; the call writes at most that much.
    let len = unsafe { libc::proc_pidpath(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
    (len > 0).then(|| PathBuf::from(OsStr::from_bytes(&buf[..len as usize])))
}

fn parent_pid(pid: i32) -> Option<i32> {
    // SAFETY: `proc_bsdinfo` is plain data, valid when zeroed; the size given is its own.
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = size_of::<libc::proc_bsdinfo>() as c_int;
    // SAFETY: `info` is valid for `size` bytes.
    let read = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), size) };
    (read == size).then_some(info.pbi_ppid as i32)
}

/// The process macOS holds responsible for `pid`: for a tool run in a terminal, the
/// terminal. The one call here that is not in the SDK's headers (it is how the system
/// itself decides whose microphone permission applies); looked up by name, so a macOS
/// without it only loses step 2 above.
fn responsible_pid(pid: i32) -> Option<i32> {
    type Responsible = unsafe extern "C" fn(libc::pid_t) -> libc::pid_t;
    static LOOKUP: OnceLock<Option<Responsible>> = OnceLock::new();
    let function = LOOKUP.get_or_init(|| {
        const NAME: &CStr = c"responsibility_get_pid_responsible_for_pid";
        // SAFETY: a symbol lookup by a valid C string in the images already loaded.
        let symbol: *mut c_void = unsafe { libc::dlsym(libc::RTLD_DEFAULT, NAME.as_ptr()) };
        // SAFETY: the symbol, when present, is a C function of exactly this signature.
        (!symbol.is_null()).then(|| unsafe { std::mem::transmute::<*mut c_void, Responsible>(symbol) })
    });
    // SAFETY: any pid is a valid argument; a dead one gives a negative answer.
    let responsible = unsafe { (*function)?(pid) };
    (responsible > 0).then_some(responsible)
}

/// The path up to and including its first `.app`: the bundle a person sees in Applications,
/// whichever helper inside it the executable is.
fn outermost_app(path: &Path) -> Option<PathBuf> {
    let mut app = PathBuf::new();
    for component in path.components() {
        app.push(component);
        if component.as_os_str().as_bytes().ends_with(b".app") {
            return Some(app);
        }
    }
    None
}

/// The bundle ID of the app `path` is inside. Asked once per app: the answer does not change
/// while the app is installed, and a holder is described on every change of the microphone.
fn app_bundle_id(path: &Path) -> Option<String> {
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, Option<String>>>> = OnceLock::new();
    let app = outermost_app(path)?;
    let cache = CACHE.get_or_init(Default::default);
    if let Some(known) = cache.lock().ok()?.get(&app) {
        return known.clone();
    }
    let id = autoreleasepool(|_| {
        let bundle = NSBundle::bundleWithPath(&NSString::from_str(app.to_str()?))?;
        Some(bundle.bundleIdentifier()?.to_string())
    });
    cache.lock().ok()?.insert(app, id.clone());
    id
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_app_is_the_outermost_bundle() {
        let helper = Path::new(
            "/Applications/Visual Studio Code.app/Contents/Frameworks/Code Helper (Plugin).app/Contents/MacOS/Code Helper (Plugin)",
        );
        assert_eq!(outermost_app(helper), Some(PathBuf::from("/Applications/Visual Studio Code.app")));
        assert_eq!(outermost_app(Path::new("/usr/bin/ssh")), None);
        assert_eq!(outermost_app(Path::new("/Users/someone/my.apps/tool")), None);
    }

    #[test]
    fn a_system_app_has_its_bundle_id() {
        let finder = Path::new("/System/Library/CoreServices/Finder.app/Contents/MacOS/Finder");
        assert_eq!(app_bundle_id(finder).as_deref(), Some("com.apple.finder"));
        // And again, from the cache.
        assert_eq!(app_bundle_id(finder).as_deref(), Some("com.apple.finder"));
        assert_eq!(app_bundle_id(Path::new("/usr/bin/ssh")), None);
    }

    #[test]
    fn this_process_can_be_described() {
        let me = std::process::id() as i32;
        let holder = describe(me, Some(String::new()));
        assert_eq!(holder.pid, me);
        assert!(holder.executable.is_some());
        assert_eq!(holder.process_bundle_id, None, "an empty ID is no ID");
        assert!(parent_pid(me).is_some_and(|parent| parent > 0));
    }

    #[test]
    fn a_process_that_does_not_exist_has_nothing() {
        let holder = describe(i32::MAX - 7, None);
        assert_eq!((holder.app_bundle_id, holder.executable), (None, None));
    }
}
