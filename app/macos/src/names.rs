//! An app's name, for the menu: "Visual Studio Code", not `com.microsoft.VSCode`.

use objc2_app_kit::NSWorkspace;
use objc2_foundation::NSString;

/// The name of the installed app with this bundle ID, as its file is called. The ID itself
/// when no such app is found.
pub fn app_name(bundle_id: &str) -> String {
    let workspace = NSWorkspace::sharedWorkspace();
    workspace
        .URLForApplicationWithBundleIdentifier(&NSString::from_str(bundle_id))
        .and_then(|url| url.lastPathComponent())
        .map(|name| name.to_string())
        .map(|name| name.strip_suffix(".app").map(str::to_string).unwrap_or(name))
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| bundle_id.to_string())
}
