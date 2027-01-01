//! What School of Voice needs from the operating system, as traits.
//!
//! The core (`sov-core`) is written against these and nothing else, so a port to another
//! OS adds implementations and leaves the core alone. macOS has them in
//! `sov-platform-macos`. Audio capture is the exception: `cpal` already covers every
//! desktop OS, so its implementation lives here (the `cpal-capture` feature).

use serde::Serialize;

#[cfg(feature = "cpal-capture")]
pub mod cpal_capture;

#[derive(Debug, thiserror::Error)]
pub enum PlatformError {
    #[error("{0} is not available on this system")]
    Unsupported(&'static str),
    #[error("no audio input device")]
    NoInputDevice,
    #[error("audio: {0}")]
    Audio(String),
    #[error("{0}")]
    Other(String),
}

pub type Result<T> = std::result::Result<T, PlatformError>;

/// A process that has the microphone open right now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MicHolder {
    pub pid: i32,
    /// The app a person would name for this process: the bundle ID of the app the process
    /// belongs to (a helper inside `Foo.app` is Foo) or, for a command-line tool, of the app
    /// that is responsible for it (the terminal it runs in). `None` for system daemons.
    pub app_bundle_id: Option<String>,
    /// The ID the audio system reports for the process itself. For a helper or a daemon it
    /// differs from `app_bundle_id` (`com.apple.WebKit.GPU`, `com.microsoft.VSCode.helper`).
    pub process_bundle_id: Option<String>,
    /// The executable's file name, for diagnostics. Never the full path: it can hold a
    /// person's folder names.
    pub executable: Option<String>,
    /// Where the sound of the holder's app goes right now, by any of its processes: a call
    /// app can play on another output than the system's. Empty while it plays nothing, and
    /// where the system cannot say.
    pub outputs: Vec<SoundOutput>,
}

impl MicHolder {
    /// Every ID the rules may match, the app's first.
    pub fn ids(&self) -> impl Iterator<Item = &str> {
        self.app_bundle_id
            .as_deref()
            .into_iter()
            .chain(self.process_bundle_id.as_deref())
    }

    /// The best single name for a log line or a status row.
    pub fn label(&self) -> String {
        self.app_bundle_id
            .clone()
            .or_else(|| self.process_bundle_id.clone())
            .or_else(|| self.executable.clone())
            .unwrap_or_else(|| format!("pid {}", self.pid))
    }
}

/// Where the system's sound goes: what decides whether a microphone hears the other side of
/// a call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SoundOutput {
    /// Stable across restarts; what the settings store.
    pub id: String,
    pub name: String,
    /// The system knows it as something worn on the ears: a Bluetooth headset. `false` for
    /// speakers, and for everything that cannot be told from speakers (a USB headset looks
    /// like a USB loudspeaker, and the Mac's own jack may have either on it).
    pub headphones: bool,
    /// The system knows it as the computer's own loudspeakers, which nothing a person says
    /// makes headphones.
    pub own_speakers: bool,
}

/// Who has the microphone open, this process left out, and where the sound goes meanwhile.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct MicSnapshot {
    pub holders: Vec<MicHolder>,
    /// `None` when the system has no output, or cannot say.
    pub output: Option<SoundOutput>,
}

pub type MicSink = Box<dyn Fn(MicSnapshot) + Send + Sync + 'static>;

/// Tells which *other* processes are recording from an input device.
///
/// This process is always left out of the answer. That is the point of asking per process
/// instead of per device: once we record alongside a dictation tool the device stays "in
/// use" because of us, and only the per-process view shows the tool letting go.
pub trait MicActivity: Send + Sync {
    fn snapshot(&self) -> Result<MicSnapshot>;

    /// Calls `sink` with a fresh snapshot whenever the set of holders changes, or the sound
    /// goes somewhere else. Costs nothing while nothing changes. Dropping the
    /// [`Subscription`] ends it.
    fn subscribe(&self, sink: MicSink) -> Result<Subscription>;
}

/// Ends a subscription when dropped.
pub struct Subscription(Option<Box<dyn FnOnce() + Send>>);

impl Subscription {
    pub fn new(cancel: impl FnOnce() + Send + 'static) -> Self {
        Self(Some(Box::new(cancel)))
    }

    /// A subscription with nothing to undo (tests, fakes).
    pub fn noop() -> Self {
        Self(None)
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        if let Some(cancel) = self.0.take() {
            cancel();
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AppInfo {
    pub pid: i32,
    pub bundle_id: Option<String>,
    pub name: Option<String>,
}

pub type FrontSink = Box<dyn Fn() + Send + Sync + 'static>;

/// The app whose window has the keyboard.
pub trait FrontmostApp: Send + Sync {
    fn frontmost(&self) -> Option<AppInfo>;

    /// Calls `sink` whenever another app comes to the front. Costs nothing while none does.
    /// Dropping the [`Subscription`] ends it.
    fn subscribe(&self, sink: FrontSink) -> Result<Subscription>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CaptureFormat {
    /// Samples per second of what [`AudioCapture::drain`] hands out. Always mono `f32`.
    pub sample_rate: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InputDevice {
    /// Stable across restarts; what the settings store.
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

/// Records from an input device. Not `Send`: on macOS the stream belongs to the thread that
/// opened it, so the capture service builds its own on the thread it runs on.
pub trait AudioCapture {
    /// Opens the device (`None`: the system's default input) and starts recording.
    fn start(&mut self, device_id: Option<&str>) -> Result<CaptureFormat>;

    /// Appends everything recorded since the last call to `out`.
    fn drain(&mut self, out: &mut Vec<f32>);

    /// Stops and closes the device. What was recorded and not yet drained stays drainable.
    fn stop(&mut self);

    /// An error the device reported since the last call (unplugged, format changed).
    fn take_error(&mut self) -> Option<String>;

    /// Samples lost because `drain` was not called often enough.
    fn dropped_samples(&self) -> u64;
}
