//! The app in front, from NSWorkspace.
//!
//! NSWorkspace keeps this up to date from the main thread's run loop, so the answer is
//! current only in a process whose main thread runs one (the app does; the command-line
//! subcommands run one for this reason). The same run loop brings the word that another
//! app came to the front.

use std::ptr::NonNull;

use block2::RcBlock;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyObject, NSObjectProtocol, ProtocolObject};
use objc2_app_kit::{NSWorkspace, NSWorkspaceDidActivateApplicationNotification};
use objc2_foundation::{NSNotification, NSNotificationCenter};
use sov_platform::{AppInfo, FrontSink, FrontmostApp, Result, Subscription};

#[derive(Debug, Default, Clone, Copy)]
pub struct MacFrontmost;

/// What ends a subscription: the workspace's notification center and what it gave for the
/// observer.
struct Observer {
    center: Retained<NSNotificationCenter>,
    token: Retained<ProtocolObject<dyn NSObjectProtocol>>,
}

// SAFETY: the token is never used, only handed back to the notification center, which may
// be called from any thread.
unsafe impl Send for Observer {}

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

    fn subscribe(&self, sink: FrontSink) -> Result<Subscription> {
        let center = NSWorkspace::sharedWorkspace().notificationCenter();
        let block = RcBlock::new(move |_: NonNull<NSNotification>| sink());
        // SAFETY: the name is AppKit's own; with no queue the block runs where the workspace
        // posts, and all it holds is the sink, which may be called from any thread.
        let token = unsafe {
            center.addObserverForName_object_queue_usingBlock(
                Some(NSWorkspaceDidActivateApplicationNotification),
                None,
                None,
                &block,
            )
        };
        let observer = Observer { center, token };
        Ok(Subscription::new(move || {
            let Observer { center, token } = &observer;
            let token: &AnyObject = token.as_ref();
            // SAFETY: the object is the one this center gave for the observer.
            unsafe { center.removeObserver(token) };
        }))
    }
}
