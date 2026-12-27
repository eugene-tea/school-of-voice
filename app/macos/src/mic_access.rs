//! Microphone access: whether macOS has given it to this app, and asking for it.
//!
//! The app asks once: on the click of **Allow…** where its setup is still to be done, else at
//! its start, while the person is looking at it. Until then nothing opens the microphone
//! (`capture::Deps::may_open`): the first recording would bring the question up in the
//! middle of someone's dictation, and that clip would be silence.

use block2::RcBlock;
use objc2::runtime::Bool;
use objc2_app_kit::NSWorkspace;
use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaTypeAudio};
use objc2_foundation::{NSString, NSURL};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum MicAccess {
    Allowed,
    /// macOS has not asked the person yet.
    #[default]
    NotAsked,
    /// The person said no, or a profile forbids it. Only System Settings changes that.
    Denied,
}

pub fn status() -> MicAccess {
    // SAFETY: the media type is AVFoundation's own constant, set once the framework loads.
    let Some(audio) = (unsafe { AVMediaTypeAudio }) else { return MicAccess::Denied };
    // SAFETY: a class method with a valid media type.
    let status = unsafe { AVCaptureDevice::authorizationStatusForMediaType(audio) };
    if status == AVAuthorizationStatus::Authorized {
        MicAccess::Allowed
    } else if status == AVAuthorizationStatus::NotDetermined {
        MicAccess::NotAsked
    } else {
        MicAccess::Denied
    }
}

/// Has macOS ask the person. `done` hears the answer, on a thread of the system's choosing.
pub fn request(done: impl Fn(bool) + Send + 'static) {
    // SAFETY: as in `status`.
    let Some(audio) = (unsafe { AVMediaTypeAudio }) else { return done(false) };
    let handler = RcBlock::new(move |granted: Bool| done(granted.as_bool()));
    // SAFETY: a valid media type, and a block of the signature the method wants; AVFoundation
    // copies the block and calls it once.
    unsafe { AVCaptureDevice::requestAccessForMediaType_completionHandler(audio, &handler) };
}

/// Opens System Settings at Privacy & Security, Microphone.
pub fn open_settings() {
    let url = NSString::from_str("x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone");
    if let Some(url) = NSURL::URLWithString(&url) {
        NSWorkspace::sharedWorkspace().openURL(&url);
    }
}
