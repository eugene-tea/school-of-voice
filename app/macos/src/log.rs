//! The log: one file a day in `~/Library/Logs/School of Voice`, removed once it is a week
//! old, whatever is chosen for the recordings.
//!
//! It says what the app did (a clip of so many seconds was kept for such an app), never what
//! was said: nothing here ever sees a transcript.

use std::fs::File;
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use tracing_subscriber::EnvFilter;

fn filter() -> EnvFilter {
    EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"))
}

/// For the subcommands: to the terminal.
pub fn to_stderr() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter())
        .with_writer(std::io::stderr)
        .with_target(false)
        .try_init();
}

/// For the app: to the day's file.
pub fn to_file(dir: PathBuf) {
    let daily = Arc::new(Daily { dir, open: Mutex::new(None) });
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter())
        .with_writer(move || DailyWriter(daily.clone()))
        .with_ansi(false)
        .with_target(false)
        .try_init();
}

struct Daily {
    dir: PathBuf,
    /// The day the open file is for, and the file.
    open: Mutex<Option<(String, File)>>,
}

struct DailyWriter(Arc<Daily>);

impl Write for DailyWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let today = chrono::Local::now().format("%Y-%m-%d").to_string();
        let mut open = self.0.open.lock().map_err(|_| std::io::Error::other("log lock"))?;
        if open.as_ref().is_none_or(|(day, _)| *day != today) {
            // Readable by the owner alone, as the data is.
            std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&self.0.dir)?;
            let file = File::options()
                .create(true)
                .append(true)
                .mode(0o600)
                .open(self.0.dir.join(format!("{today}.log")))?;
            *open = Some((today, file));
        }
        match open.as_mut() {
            Some((_, file)) => file.write(buf),
            None => Ok(buf.len()),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
