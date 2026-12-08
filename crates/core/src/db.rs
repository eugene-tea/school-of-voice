//! `coach.db`: the SQLite file beside the clips.

use std::path::Path;

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use crate::settings::Settings;
use crate::{Result, UnixMillis};

/// One entry per schema version, applied in order; `PRAGMA user_version` is how many ran.
const MIGRATIONS: &[&str] = &[include_str!("schema.sql")];

pub struct Db {
    conn: Connection,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Clip {
    pub id: i64,
    pub path: String,
    pub started_at: UnixMillis,
    pub local_date: String,
    pub duration_ms: i64,
    pub bundle_id: Option<String>,
    pub frontmost_bundle_id: Option<String>,
    pub trigger: Option<String>,
    pub status: String,
}

#[derive(Debug, Clone)]
pub struct NewClip<'a> {
    pub path: &'a str,
    pub started_at: UnixMillis,
    pub duration_ms: i64,
    pub bundle_id: Option<&'a str>,
    pub frontmost_bundle_id: Option<&'a str>,
    pub trigger: Option<&'a str>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ClipTotals {
    pub count: i64,
    pub duration_ms: i64,
    pub oldest_started_at: Option<UnixMillis>,
}

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        Self::init(Connection::open(path)?)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(mut conn: Connection) -> Result<Self> {
        // WAL: the capture thread writes while the UI reads. secure_delete: a purged row's
        // bytes are overwritten, not left in the file's free pages.
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.pragma_update(None, "secure_delete", "ON")?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;

        let version = conn.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))? as usize;
        if version > MIGRATIONS.len() {
            return Err(crate::Error::Invalid(format!(
                "coach.db is schema {version}, newer than this build knows ({})",
                MIGRATIONS.len()
            )));
        }
        for (index, sql) in MIGRATIONS.iter().enumerate().skip(version) {
            let tx = conn.transaction()?;
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", index as i64 + 1)?;
            tx.commit()?;
        }
        Ok(Self { conn })
    }

    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    pub fn insert_clip(&self, clip: &NewClip<'_>) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO clips (path, started_at, local_date, duration_ms, bundle_id, frontmost_bundle_id, trigger)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                clip.path,
                clip.started_at,
                crate::paths::local_date(clip.started_at),
                clip.duration_ms,
                clip.bundle_id,
                clip.frontmost_bundle_id,
                clip.trigger,
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// The newest clips first.
    pub fn recent_clips(&self, limit: u32) -> Result<Vec<Clip>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, path, started_at, local_date, duration_ms, bundle_id, frontmost_bundle_id, trigger, status
             FROM clips ORDER BY started_at DESC, id DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map([limit], Self::clip_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn clip(&self, id: i64) -> Result<Option<Clip>> {
        Ok(self
            .conn
            .query_row(
                "SELECT id, path, started_at, local_date, duration_ms, bundle_id, frontmost_bundle_id, trigger, status
                 FROM clips WHERE id = ?1",
                [id],
                Self::clip_from_row,
            )
            .optional()?)
    }

    fn clip_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Clip> {
        Ok(Clip {
            id: row.get(0)?,
            path: row.get(1)?,
            started_at: row.get(2)?,
            local_date: row.get(3)?,
            duration_ms: row.get(4)?,
            bundle_id: row.get(5)?,
            frontmost_bundle_id: row.get(6)?,
            trigger: row.get(7)?,
            status: row.get(8)?,
        })
    }

    pub fn clip_totals(&self) -> Result<ClipTotals> {
        Ok(self.conn.query_row(
            "SELECT COUNT(*), COALESCE(SUM(duration_ms), 0), MIN(started_at) FROM clips",
            [],
            |row| {
                Ok(ClipTotals {
                    count: row.get(0)?,
                    duration_ms: row.get(1)?,
                    oldest_started_at: row.get(2)?,
                })
            },
        )?)
    }

    /// The stored settings, or the defaults when none were saved yet. Fields a newer or
    /// older build does not know fall back to their defaults.
    pub fn load_settings(&self) -> Result<Settings> {
        let json: Option<String> = self
            .conn
            .query_row("SELECT value FROM settings WHERE key = 'settings'", [], |row| row.get(0))
            .optional()?;
        match json {
            Some(json) => Ok(serde_json::from_str::<Settings>(&json)?.sanitized()),
            None => Ok(Settings::default()),
        }
    }

    pub fn save_settings(&self, settings: &Settings) -> Result<()> {
        let json = serde_json::to_string(&settings.clone().sanitized())?;
        self.conn.execute(
            "INSERT INTO settings (key, value) VALUES ('settings', ?1)
             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            [json],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_database_has_every_table_of_the_schema() {
        let db = Db::open_in_memory().unwrap();
        let mut stmt = db
            .conn()
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")
            .unwrap();
        let tables: Vec<String> = stmt
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(
            tables,
            [
                "clips",
                "daily_reports",
                "practice_attempts",
                "progress_stats",
                "settings",
                "transcripts",
                "word_scores"
            ]
        );
        let version: i64 = db.conn().pragma_query_value(None, "user_version", |r| r.get(0)).unwrap();
        assert_eq!(version, MIGRATIONS.len() as i64);
    }

    #[test]
    fn opening_twice_migrates_once() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("coach.db");
        Db::open(&path).unwrap();
        let db = Db::open(&path).unwrap();
        assert_eq!(db.clip_totals().unwrap(), ClipTotals::default());
    }

    #[test]
    fn a_clip_row_keeps_its_path_start_duration_and_app() {
        let db = Db::open_in_memory().unwrap();
        let id = db
            .insert_clip(&NewClip {
                path: "clips/2026-12-07/183455-217.opus",
                started_at: 1_796_666_095_217,
                duration_ms: 4_200,
                bundle_id: Some("com.microsoft.VSCode"),
                frontmost_bundle_id: Some("com.microsoft.VSCode"),
                trigger: Some("com.microsoft.VSCode.helper"),
            })
            .unwrap();
        let clip = db.clip(id).unwrap().unwrap();
        assert_eq!(clip.path, "clips/2026-12-07/183455-217.opus");
        assert_eq!(clip.started_at, 1_796_666_095_217);
        assert_eq!(clip.duration_ms, 4_200);
        assert_eq!(clip.bundle_id.as_deref(), Some("com.microsoft.VSCode"));
        assert_eq!(clip.status, "captured");
        assert_eq!(db.recent_clips(10).unwrap(), vec![clip]);
    }

    #[test]
    fn settings_round_trip_and_default_when_absent() {
        let db = Db::open_in_memory().unwrap();
        assert_eq!(db.load_settings().unwrap(), Settings::default());
        let mut settings = Settings { retention_days: 3, ..Settings::default() };
        settings.rules.allow.push("com.example.Editor".into());
        db.save_settings(&settings).unwrap();
        assert_eq!(db.load_settings().unwrap(), settings);
    }

    #[test]
    fn settings_from_a_build_with_fewer_fields_still_load() {
        let db = Db::open_in_memory().unwrap();
        db.conn()
            .execute("INSERT INTO settings (key, value) VALUES ('settings', '{\"retention_days\": 99}')", [])
            .unwrap();
        let settings = db.load_settings().unwrap();
        assert_eq!(settings.retention_days, crate::MAX_RETENTION_DAYS);
        assert_eq!(settings.rules, Settings::default().rules);
    }
}
