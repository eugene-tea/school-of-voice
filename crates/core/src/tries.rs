//! The best practice try of a word, kept as a recording.
//!
//! A try is heard back once and gone with the next one. The best one of a word (by the
//! engine's rating, for each engine and language) is kept as a file, so that a person can hear what
//! they did best and measure the next try against it. It is sound, so it goes with the
//! retention like a clip: after the days the settings give, the recording is deleted and
//! the next try is the best again. The number stays in the history (`history.rs`).

use rusqlite::{OptionalExtension, params};
use serde::Serialize;

use crate::{DataPaths, Db, Error, IoContext, Result, Scoring, UnixMillis, audio};

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BestTry {
    pub word: String,
    #[serde(flatten)]
    pub scoring: Scoring,
    /// As the engine gave it.
    pub rating: f64,
    /// Relative to the data folder.
    pub path: String,
    pub made_at: UnixMillis,
}

impl BestTry {
    /// The app's score of it ([`crate::scale`]).
    pub fn score(&self) -> f64 {
        self.scoring.score(self.rating, None, crate::scale::Manner::Aloud)
    }
}

/// Where the best try of `word` by `by` is kept, relative to the data folder. A word that
/// is not plain letters is named by its bytes, so that no word can name a path.
pub fn rel_path(word: &str, by: Scoring) -> String {
    let plain = !word.is_empty() && word.len() <= 64 && word.chars().all(|c| c.is_ascii_alphanumeric() || c == '\'' || c == '-');
    let name = if plain { word.to_ascii_lowercase() } else { word.bytes().map(|byte| format!("{byte:02x}")).collect() };
    format!("tries/{}-{}/{name}.opus", by.engine(), by.language.id())
}

/// What went wrong with a try's file, said without the file's name. The name is the word,
/// and an error ends in the log, which says what the app did and never what was said: the
/// folder is named in the file's place.
fn unnamed(err: Error, file: &std::path::Path) -> Error {
    let (named, folder) = (file.display().to_string(), file.parent().unwrap_or(file).display().to_string());
    match err {
        Error::Io { context, source } => Error::Io { context: context.replace(&named, &folder), source },
        Error::Audio(what) => Error::Audio(what.replace(&named, &folder)),
        other => other,
    }
}

/// The best try kept of `word` by `by`, when its recording is still there.
pub fn best(db: &Db, paths: &DataPaths, word: &str, by: Scoring) -> Result<Option<BestTry>> {
    let kept = db
        .conn()
        .query_row(
            "SELECT word, rating, path, made_at FROM best_tries WHERE word = ?1 AND language = ?2 AND engine = ?3",
            params![word, by.language.id(), by.engine()],
            |row| Ok(BestTry { word: row.get(0)?, scoring: by, rating: row.get(1)?, path: row.get(2)?, made_at: row.get(3)? }),
        )
        .optional()?;
    Ok(kept.filter(|best| paths.resolve(&best.path).is_file()))
}

/// Keeps `pcm` (mono, 16 kHz) as the best try of `word` when it beats the one kept, or
/// none is. Says whether it was kept.
pub fn keep_if_best(db: &Db, paths: &DataPaths, word: &str, by: Scoring, rating: f64, pcm: &[f32], now: UnixMillis) -> Result<bool> {
    if best(db, paths, word, by)?.is_some_and(|best| best.rating >= rating) {
        return Ok(false);
    }
    let rel = rel_path(word, by);
    let file = paths.resolve(&rel);
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).at(dir)?;
        crate::paths::owner_only(dir)?;
    }
    audio::opus_ogg::write(&file, pcm).map_err(|err| unnamed(err, &file))?;
    db.conn().execute(
        "INSERT INTO best_tries (word, language, engine, rating, path, made_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT (word, language, engine) DO UPDATE SET rating = excluded.rating, path = excluded.path, made_at = excluded.made_at",
        params![word, by.language.id(), by.engine(), rating, rel, now],
    )?;
    Ok(true)
}

/// The recording of a best try, to play.
pub fn read(paths: &DataPaths, best: &BestTry) -> Result<Vec<f32>> {
    let file = paths.resolve(&best.path);
    audio::opus_ogg::read(&file).map_err(|err| unnamed(err, &file))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Language;
    use crate::engine::ScorerKind;

    const FIRST: Scoring = Scoring::new(Language::English, ScorerKind::Pronunciada);
    const SECOND: Scoring = Scoring::new(Language::English, ScorerKind::OpenPronounce);
    const GERMAN: Scoring = Scoring::new(Language::German, ScorerKind::Pronunciada);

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
        assert_eq!(best(&db, &paths, "never", FIRST).unwrap(), None);

        assert!(keep_if_best(&db, &paths, "never", FIRST, 0.80, &tone(400), 10).unwrap());
        assert!(!keep_if_best(&db, &paths, "never", FIRST, 0.74, &tone(900), 20).unwrap());
        assert!(!keep_if_best(&db, &paths, "never", FIRST, 0.80, &tone(900), 20).unwrap(), "a tie keeps the first");
        let kept = best(&db, &paths, "never", FIRST).unwrap().unwrap();
        assert_eq!((kept.rating, kept.made_at, kept.path.as_str()), (0.80, 10, "tries/pronunciada-en/never.opus"));
        let heard = read(&paths, &kept).unwrap();
        assert!(heard.len() < 16 * 700, "the first recording, not the longer one: {}", heard.len());

        assert!(keep_if_best(&db, &paths, "never", FIRST, 0.91, &tone(900), 30).unwrap());
        let kept = best(&db, &paths, "never", FIRST).unwrap().unwrap();
        assert_eq!((kept.rating, kept.made_at), (0.91, 30));
        assert!(read(&paths, &kept).unwrap().len() > 16 * 700);

        // Each engine has its own: their ratings are on different scales.
        assert_eq!(best(&db, &paths, "never", SECOND).unwrap(), None);
        assert!(keep_if_best(&db, &paths, "never", SECOND, 0.60, &tone(400), 40).unwrap());
        // And each language: a word of one is not the word of another.
        assert_eq!(best(&db, &paths, "never", GERMAN).unwrap(), None);
        assert!(keep_if_best(&db, &paths, "never", GERMAN, 0.50, &tone(400), 50).unwrap());
        assert_eq!(best(&db, &paths, "never", FIRST).unwrap().unwrap().rating, 0.91);
    }

    #[test]
    fn a_best_try_whose_recording_is_gone_is_no_best_try() {
        let (_dir, paths, db) = home();
        keep_if_best(&db, &paths, "never", FIRST, 0.90, &tone(400), 10).unwrap();
        std::fs::remove_file(paths.resolve("tries/pronunciada-en/never.opus")).unwrap();
        assert_eq!(best(&db, &paths, "never", FIRST).unwrap(), None);
        assert!(keep_if_best(&db, &paths, "never", FIRST, 0.70, &tone(400), 20).unwrap(), "the next try is the best again");
    }

    #[test]
    fn an_error_about_a_trys_file_does_not_name_the_word() {
        let (_dir, paths, db) = home();
        keep_if_best(&db, &paths, "never", FIRST, 0.90, &tone(400), 10).unwrap();
        let kept = best(&db, &paths, "never", FIRST).unwrap().unwrap();
        // A recording that cannot be read: the error is logged, and the log never says what was said.
        std::fs::write(paths.resolve(&kept.path), b"not a recording").unwrap();
        let said = read(&paths, &kept).unwrap_err().to_string();
        assert!(!said.contains("never"), "{said}");
        assert!(said.contains("pronunciada-en"), "the folder is named in the file's place: {said}");
        // And one that cannot be written, a folder standing where the file goes.
        std::fs::create_dir_all(paths.resolve("tries/pronunciada-en/thorough.opus")).unwrap();
        let said = keep_if_best(&db, &paths, "thorough", FIRST, 0.90, &tone(400), 20).unwrap_err().to_string();
        assert!(!said.contains("thorough"), "{said}");
    }

    #[test]
    fn no_word_can_name_a_path() {
        assert_eq!(rel_path("don't", FIRST), "tries/pronunciada-en/don't.opus");
        assert_eq!(rel_path("Never", FIRST), "tries/pronunciada-en/never.opus");
        assert_eq!(rel_path("../x", FIRST), "tries/pronunciada-en/2e2e2f78.opus");
        assert_eq!(rel_path("naïve", SECOND), "tries/openpronounce-en/6e61c3af7665.opus");
        assert_eq!(rel_path("über", GERMAN), "tries/pronunciada-de/c3bc626572.opus");
    }
}
