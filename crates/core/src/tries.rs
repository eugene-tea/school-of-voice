//! The best practice try of a word, kept as a recording.
//!
//! A try is heard back once and gone with the next one. The best one of a word (by the
//! engine's rating, for each engine) is kept as a file, so that a person can hear what
//! they did best and measure the next try against it. It is sound, so it goes with the
//! retention like a clip: after the days the settings give, the recording is deleted and
//! the next try is the best again. The number stays in the history (`history.rs`).

use rusqlite::{OptionalExtension, params};
use serde::Serialize;

use crate::{DataPaths, Db, IoContext, Result, UnixMillis, audio};

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BestTry {
    pub word: String,
    pub engine: String,
    pub rating: f64,
    /// Relative to the data folder.
    pub path: String,
    pub made_at: UnixMillis,
}

/// Where the best try of `word` by `engine` is kept, relative to the data folder. A word
/// that is not plain letters is named by its bytes, so that no word can name a path.
pub fn rel_path(word: &str, engine: &str) -> String {
    let plain = !word.is_empty() && word.len() <= 64 && word.chars().all(|c| c.is_ascii_alphanumeric() || c == '\'' || c == '-');
    let name = if plain { word.to_ascii_lowercase() } else { word.bytes().map(|byte| format!("{byte:02x}")).collect() };
    let engine: String = engine.chars().filter(char::is_ascii_alphanumeric).collect();
    format!("tries/{engine}/{name}.opus")
}

/// The best try kept of `word` by `engine`, when its recording is still there.
pub fn best(db: &Db, paths: &DataPaths, word: &str, engine: &str) -> Result<Option<BestTry>> {
    let kept = db
        .conn()
        .query_row(
            "SELECT word, engine, rating, path, made_at FROM best_tries WHERE word = ?1 AND engine = ?2",
            params![word, engine],
            |row| {
                Ok(BestTry { word: row.get(0)?, engine: row.get(1)?, rating: row.get(2)?, path: row.get(3)?, made_at: row.get(4)? })
            },
        )
        .optional()?;
    Ok(kept.filter(|best| paths.resolve(&best.path).is_file()))
}

/// Keeps `pcm` (mono, 16 kHz) as the best try of `word` when it beats the one kept, or
/// none is. Says whether it was kept.
pub fn keep_if_best(db: &Db, paths: &DataPaths, word: &str, engine: &str, rating: f64, pcm: &[f32], now: UnixMillis) -> Result<bool> {
    if best(db, paths, word, engine)?.is_some_and(|best| best.rating >= rating) {
        return Ok(false);
    }
    let rel = rel_path(word, engine);
    let file = paths.resolve(&rel);
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).at(dir)?;
        crate::paths::owner_only(dir)?;
    }
    audio::opus_ogg::write(&file, pcm)?;
    db.conn().execute(
        "INSERT INTO best_tries (word, engine, rating, path, made_at) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (word, engine) DO UPDATE SET rating = excluded.rating, path = excluded.path, made_at = excluded.made_at",
        params![word, engine, rating, rel, now],
    )?;
    Ok(true)
}

/// The recording of a best try, to play.
pub fn read(paths: &DataPaths, best: &BestTry) -> Result<Vec<f32>> {
    audio::opus_ogg::read(&paths.resolve(&best.path))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home() -> (tempfile::TempDir, DataPaths, Db) {
        let dir = tempfile::tempdir().unwrap();
        let paths = DataPaths::new(dir.path());
        paths.ensure().unwrap();
        let db = Db::open(&paths.db()).unwrap();
        (dir, paths, db)
    }

    /// A second of a tone, to tell one recording from another by its length.
    fn tone(ms: usize) -> Vec<f32> {
        (0..16 * ms).map(|i| (i as f32 * 0.05).sin() * 0.3).collect()
    }

    #[test]
    fn the_best_try_is_kept_and_a_lesser_one_does_not_replace_it() {
        let (_dir, paths, db) = home();
        assert_eq!(best(&db, &paths, "never", "pronunciada").unwrap(), None);

        assert!(keep_if_best(&db, &paths, "never", "pronunciada", 0.80, &tone(400), 10).unwrap());
        assert!(!keep_if_best(&db, &paths, "never", "pronunciada", 0.74, &tone(900), 20).unwrap());
        assert!(!keep_if_best(&db, &paths, "never", "pronunciada", 0.80, &tone(900), 20).unwrap(), "a tie keeps the first");
        let kept = best(&db, &paths, "never", "pronunciada").unwrap().unwrap();
        assert_eq!((kept.rating, kept.made_at, kept.path.as_str()), (0.80, 10, "tries/pronunciada/never.opus"));
        let heard = read(&paths, &kept).unwrap();
        assert!(heard.len() < 16 * 700, "the first recording, not the longer one: {}", heard.len());

        assert!(keep_if_best(&db, &paths, "never", "pronunciada", 0.91, &tone(900), 30).unwrap());
        let kept = best(&db, &paths, "never", "pronunciada").unwrap().unwrap();
        assert_eq!((kept.rating, kept.made_at), (0.91, 30));
        assert!(read(&paths, &kept).unwrap().len() > 16 * 700);

        // Each engine has its own: their ratings are on different scales.
        assert_eq!(best(&db, &paths, "never", "openpronounce").unwrap(), None);
        assert!(keep_if_best(&db, &paths, "never", "openpronounce", 0.60, &tone(400), 40).unwrap());
    }

    #[test]
    fn a_best_try_whose_recording_is_gone_is_no_best_try() {
        let (_dir, paths, db) = home();
        keep_if_best(&db, &paths, "never", "pronunciada", 0.90, &tone(400), 10).unwrap();
        std::fs::remove_file(paths.resolve("tries/pronunciada/never.opus")).unwrap();
        assert_eq!(best(&db, &paths, "never", "pronunciada").unwrap(), None);
        assert!(keep_if_best(&db, &paths, "never", "pronunciada", 0.70, &tone(400), 20).unwrap(), "the next try is the best again");
    }

    #[test]
    fn no_word_can_name_a_path() {
        assert_eq!(rel_path("don't", "pronunciada"), "tries/pronunciada/don't.opus");
        assert_eq!(rel_path("Never", "pronunciada"), "tries/pronunciada/never.opus");
        assert_eq!(rel_path("../x", "pronunciada"), "tries/pronunciada/2e2e2f78.opus");
        assert_eq!(rel_path("naïve", "open/pronounce"), "tries/openpronounce/6e61c3af7665.opus");
    }
}
