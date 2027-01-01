//! Where the data lives: one folder holding `coach.db` and `clips/YYYY-MM-DD/`.

use std::path::{Path, PathBuf};

use chrono::{DateTime, Local, TimeZone, Utc};

use crate::{IoContext, Result, UnixMillis};

#[derive(Debug, Clone)]
pub struct DataPaths {
    root: PathBuf,
}

impl DataPaths {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn db(&self) -> PathBuf {
        self.root.join("coach.db")
    }

    pub fn clips_dir(&self) -> PathBuf {
        self.root.join("clips")
    }

    /// The best practice try of each word, as recordings (`tries.rs`).
    pub fn tries_dir(&self) -> PathBuf {
        self.root.join("tries")
    }

    /// Where a recording is unpacked for the engines to read; emptied after every use.
    pub fn work_dir(&self) -> PathBuf {
        self.root.join("work")
    }

    /// The transcriber and the scoring engine, with their models.
    pub fn engines_dir(&self) -> PathBuf {
        self.root.join("engines")
    }

    /// Creates the folders and the database file, readable by the owner alone. (SQLite
    /// gives its journal files the permissions of the database file, so it is made here,
    /// empty, before SQLite first opens it.)
    pub fn ensure(&self) -> Result<()> {
        for dir in [self.root.clone(), self.clips_dir()] {
            std::fs::create_dir_all(&dir).at(&dir)?;
            owner_only(&dir)?;
        }
        let db = self.db();
        if !db.exists() {
            create_private(&db).at(&db)?;
        }
        Ok(())
    }

    /// The path of a clip that started at `started_at`, relative to the root:
    /// `clips/2026-12-07/183455-217.opus`. The date and time are the local ones, the last
    /// number the milliseconds, so two clips of one second do not collide.
    pub fn clip_rel_path(started_at: UnixMillis) -> String {
        let local = local_time(started_at);
        format!(
            "clips/{}/{}-{:03}.opus",
            local.format("%Y-%m-%d"),
            local.format("%H%M%S"),
            started_at.rem_euclid(1000)
        )
    }

    /// The path of a clip that is to be written: [`Self::clip_rel_path`], unless a recording is
    /// there already. The hour that comes twice in autumn has every millisecond twice, and a
    /// try may begin with a dictation: neither is to be written over.
    pub fn new_clip_path(&self, started_at: UnixMillis) -> String {
        let rel = Self::clip_rel_path(started_at);
        if !self.resolve(&rel).exists() {
            return rel;
        }
        let plain = rel.trim_end_matches(".opus");
        (2..).map(|nth| format!("{plain}-{nth}.opus")).find(|rel| !self.resolve(rel).exists()).unwrap_or(rel.clone())
    }

    pub fn resolve(&self, rel: &str) -> PathBuf {
        self.root.join(rel)
    }
}

pub fn local_time(at: UnixMillis) -> DateTime<Local> {
    Utc.timestamp_millis_opt(at)
        .single()
        .unwrap_or_default()
        .with_timezone(&Local)
}

/// The local calendar day of an instant, `YYYY-MM-DD`: the day a clip is reported under.
pub fn local_date(at: UnixMillis) -> String {
    local_time(at).format("%Y-%m-%d").to_string()
}

/// Creates (or empties) a file only its owner can read.
pub fn create_private(path: &Path) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::File::options();
    options.create(true).truncate(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

#[cfg(unix)]
pub(crate) fn owner_only(dir: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).at(dir)
}

#[cfg(not(unix))]
pub(crate) fn owner_only(_dir: &Path) -> Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn the_folders_and_the_database_are_the_owners_alone() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let paths = DataPaths::new(dir.path().join("data"));
        paths.ensure().unwrap();
        crate::Db::open(&paths.db()).unwrap();
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(paths.root()), 0o700);
        assert_eq!(mode(&paths.clips_dir()), 0o700);
        assert_eq!(mode(&paths.db()), 0o600);
        for journal in ["coach.db-wal", "coach.db-shm"] {
            let journal = paths.root().join(journal);
            assert!(!journal.exists() || mode(&journal) == 0o600, "{}", journal.display());
        }
    }

    #[test]
    fn clip_paths_sort_by_time_and_differ_within_a_second() {
        let a = DataPaths::clip_rel_path(1_796_666_400_123);
        let b = DataPaths::clip_rel_path(1_796_666_400_456);
        assert!(a.starts_with("clips/") && a.ends_with("-123.opus"), "{a}");
        assert_ne!(a, b);
        assert!(a < b);
    }

    #[test]
    fn a_recording_is_never_written_over_another_of_the_same_moment() {
        let dir = tempfile::tempdir().unwrap();
        let paths = DataPaths::new(dir.path());
        let at = 1_796_666_400_123;
        let mut taken = Vec::new();
        for _ in 0..3 {
            let rel = paths.new_clip_path(at);
            std::fs::create_dir_all(paths.resolve(&rel).parent().unwrap()).unwrap();
            std::fs::write(paths.resolve(&rel), b"x").unwrap();
            taken.push(rel);
        }
        assert_eq!(taken[0], DataPaths::clip_rel_path(at));
        assert!(taken[1].ends_with("-2.opus") && taken[2].ends_with("-3.opus"), "{taken:?}");
    }
}
