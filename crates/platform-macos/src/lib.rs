//! macOS for School of Voice: who has the microphone open (Core Audio), which app is in
//! front (NSWorkspace), and where the data lives.
//!
//! Only public system calls, with one exception named in `process.rs`.

#![cfg(target_os = "macos")]

mod files;
mod frontmost;
mod mic;
mod process;

pub use files::{data_dir, exclude_from_backup, history_copy_dir, is_test_run, log_dir};
pub use frontmost::MacFrontmost;
pub use mic::{MacMicActivity, playing, sound_output};
