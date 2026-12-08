//! The app in front, from NSWorkspace.
//!
//! NSWorkspace keeps this up to date from the main thread's run loop, so the answer is
//! current only in a process whose main thread runs one (the app does; the command-line
//! subcommands run one for this reason).

use objc2::rc::autoreleasepool;
use objc2_app_kit::NSWorkspace;
use sov_platform::{AppInfo, FrontmostApp};

#[derive(Debug, Default, Clone, Copy)]
pub struct MacFrontmost;

impl FrontmostApp for MacFrontmost {
    fn frontmost(&self) -> Option<AppInfo> {
        autoreleasepool(|_| {
            let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
            Some(AppInfo {
                pid: app.processIdentifier(),
                bundle_id: app.bundleIdentifier().map(|id| id.to_string()),
                name: app.localizedName().map(|name| name.to_string()),
            })
        })
    }
}
