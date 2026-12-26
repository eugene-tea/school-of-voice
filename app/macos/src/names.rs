//! An app's name, for the menu: "Visual Studio Code", not `com.microsoft.VSCode`.

use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSFileManager, NSString};

/// The name of the installed app with this bundle ID, as its file is called. An app that
/// is not on this Mac has the name the lists know it by, and the ID itself when they know
/// none.
pub fn app_name(bundle_id: &str) -> String {
    // What was said into the Practice page is this app's own, wherever its copy is and
    // whatever its file is called.
    if bundle_id.eq_ignore_ascii_case(sov_core::session::APP) {
        return crate::updates::NAME.to_owned();
    }
    let workspace = NSWorkspace::sharedWorkspace();
    workspace
        .URLForApplicationWithBundleIdentifier(&NSString::from_str(bundle_id))
        .and_then(|url| url.path())
        .map(|path| file_name(&path))
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| sov_core::policy::name_of(bundle_id).unwrap_or(bundle_id).to_owned())
}

/// What the app at `path` is called: as the Finder shows it, which is not always what its
/// file is called ("Voice Memos", of `VoiceMemos.app`).
pub fn file_name(path: &NSString) -> String {
    let name = NSFileManager::defaultManager().displayNameAtPath(path).to_string();
    name.strip_suffix(".app").map(str::to_string).unwrap_or(name)
}
