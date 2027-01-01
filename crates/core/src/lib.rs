//! The part of School of Voice that is the same on every OS: where things are kept, how long,
//! which speech is recorded, how a recording becomes a clip, and how a day's clips become a
//! report.
//!
//! Nothing here touches the OS directly. The microphone, the frontmost app and the audio
//! device come in through the traits of `sov-platform`.

pub mod audio;
pub mod capture;
pub mod db;
pub mod engine;
pub mod history;
pub mod language;
pub mod nightly;
pub mod paths;
pub mod policy;
pub mod reading;
pub mod readings;
pub mod report;
pub mod retention;
pub mod scale;
pub mod search;
pub mod session;
pub mod settings;
pub mod sounds;
pub mod trend;
pub mod tries;

pub use db::{Clip, Db, NewClip};
pub use language::{Language, Scoring};
pub use paths::DataPaths;
pub use settings::Settings;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("database: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("{context}: {source}")]
    Io {
        context: String,
        #[source]
        source: std::io::Error,
    },
    #[error("stored data: {0}")]
    Json(#[from] serde_json::Error),
    /// The engine answered that it could not do what was asked of this recording.
    #[error("engine: {0}")]
    Engine(String),
    /// The engine process is not there to ask: not installed, ended, or silent.
    #[error("engine not running: {0}")]
    EngineDown(String),
    #[error("audio: {0}")]
    Audio(String),
    #[error(transparent)]
    Platform(#[from] sov_platform::PlatformError),
    #[error("{0}")]
    Invalid(String),
}

pub type Result<T> = std::result::Result<T, Error>;

pub(crate) trait IoContext<T> {
    /// Names the file or folder an I/O error is about.
    fn at(self, what: impl AsRef<std::path::Path>) -> Result<T>;
}

impl<T> IoContext<T> for std::io::Result<T> {
    fn at(self, what: impl AsRef<std::path::Path>) -> Result<T> {
        self.map_err(|source| Error::Io {
            context: what.as_ref().display().to_string(),
            source,
        })
    }
}

/// Milliseconds since 1970 (UTC): how every instant is stored.
pub type UnixMillis = i64;

pub fn now_ms() -> UnixMillis {
    chrono::Utc::now().timestamp_millis()
}

/// The longest anything about a day's speech is kept, in days. Settings choose within it,
/// never beyond it.
pub const MAX_RETENTION_DAYS: u32 = 21;
/// How long it is kept unless a person chooses otherwise.
pub const DEFAULT_RETENTION_DAYS: u32 = 7;
