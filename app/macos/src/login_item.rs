//! Opening at login: whether macOS starts the app when the person logs in.
//!
//! macOS keeps this, not the app: it is in System Settings under Login Items, where a
//! person can turn it off too. So nothing of it is in the settings; the Settings window
//! shows what macOS says each time it comes to the front. Started at login the app shows
//! what it shows at any launch: the menu bar item, and no window.

use objc2_service_management::{SMAppService, SMAppServiceStatus};

/// What macOS says of the app as a login item.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Login {
    #[default]
    Off,
    On,
    /// Asked for, and macOS wants the person to allow it in System Settings first.
    Waiting,
    /// Turning it on or off did not work, and why.
    Problem(String),
}

impl Login {
    /// Where the switch stands.
    pub fn is_on(&self) -> bool {
        matches!(self, Login::On | Login::Waiting)
    }
}

pub fn status() -> Login {
    // SAFETY: a class method and a getter of the object it returns, with no arguments.
    let status = unsafe { SMAppService::mainAppService().status() };
    if status == SMAppServiceStatus::Enabled {
        Login::On
    } else if status == SMAppServiceStatus::RequiresApproval {
        Login::Waiting
    } else {
        // "Not found" is what macOS says of an app it was never asked about.
        Login::Off
    }
}

/// Has macOS start the app at login, or no longer. What it says afterwards is the result:
/// a refusal comes back as [`Login::Problem`] with the reason macOS gives.
pub fn set(on: bool) -> Login {
    // SAFETY: as in `status`; both calls take no arguments and report failure as an error.
    let result = unsafe {
        let service = SMAppService::mainAppService();
        if on { service.registerAndReturnError() } else { service.unregisterAndReturnError() }
    };
    match (result, status()) {
        // Asked to wait for approval, macOS reports an error as well: the state says more.
        (_, Login::Waiting) if on => Login::Waiting,
        (Ok(()), now) => now,
        (Err(error), _) => Login::Problem(error.localizedDescription().to_string()),
    }
}
