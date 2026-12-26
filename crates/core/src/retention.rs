//! The purge: nothing about a day's speech outlives the retention.
//!
//! Clips, their transcripts and scores, daily reports, practice attempts and the recordings
//! of best tries go once they are older than the retention (a week unless a person chose
//! otherwise, three at most: [`crate::MAX_RETENTION_DAYS`]). What stays
//! is the history (`history.rs`), which is numbers: averages by sound and a day's two
//! counts, which name no word, and, while the person keeps a history, a word's day, with
//! no audio, sentence, app or time of day. The history goes when the person clears it.
//!
//! The files are the ground truth. A clip file older than the retention is deleted whether
//! or not the database knows it, so a damaged or replaced database cannot keep audio alive.

use std::collections::HashSet;
use std::path::Path;

use rusqlite::params;
use serde::Serialize;

use crate::paths::local_date;
use crate::{DataPaths, Db, MAX_RETENTION_DAYS, Result, UnixMillis};

const DAY_MS: i64 = 86_400_000;
/// A file no row points to is left alone this long: the capture thread writes a clip's file
/// a moment before its row.
const ORPHAN_GRACE_MS: i64 = 3_600_000;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct PurgeReport {
    /// Clip rows removed (their transcripts and scores go with them).
    pub clips: u64,
    /// Files removed from the clips folder.
    pub files: u64,
    pub bytes: u64,
    pub daily_reports: u64,
    pub practice_attempts: u64,
    /// Best tries whose recordings went.
    pub best_tries: u64,
    /// Notes of an app that had the microphone and was not recorded.
    pub unrecorded_apps: u64,
    /// What could not be removed, and why. The purge goes on past each.
    pub problems: Vec<String>,
}

/// The instant before which everything goes.
pub fn cutoff(now: UnixMillis, retention_days: u32) -> UnixMillis {
    now - i64::from(retention_days.clamp(1, MAX_RETENTION_DAYS)) * DAY_MS
}

pub fn purge(db: &Db, paths: &DataPaths, now: UnixMillis, retention_days: u32) -> Result<PurgeReport> {
    let cutoff = cutoff(now, retention_days);
    let mut report = PurgeReport::default();

    // Rows first: were the run to stop halfway, a row without its file is the lesser evil
    // (the nightly run skips it), a file without its row would wait for the sweep below.
    let conn = db.conn();
    report.clips = conn.execute("DELETE FROM clips WHERE started_at < ?1", [cutoff])? as u64;
    // A report holds the words of its whole day: it goes as soon as that day began longer
    // ago than the retention.
    report.daily_reports =
        conn.execute("DELETE FROM daily_reports WHERE date <= ?1", [local_date(cutoff)])? as u64;
    report.practice_attempts =
        conn.execute("DELETE FROM practice_attempts WHERE attempted_at < ?1", [cutoff])? as u64;
    report.best_tries = conn.execute("DELETE FROM best_tries WHERE made_at < ?1", [cutoff])? as u64;
    // Which app someone worked in on a day: it goes with that day's clips.
    report.unrecorded_apps = conn.execute("DELETE FROM unrecorded_apps WHERE date <= ?1", [local_date(cutoff)])? as u64;

    crate::history::forget_sounds(conn)?;

    let known: HashSet<String> = {
        let mut stmt = conn.prepare("SELECT path FROM clips")?;
        stmt.query_map([], |row| row.get::<_, String>(0))?
            .collect::<rusqlite::Result<_>>()?
    };
    sweep_folders(paths, &paths.clips_dir(), &known, now, cutoff, &mut report);
    let best: HashSet<String> = {
        let mut stmt = conn.prepare("SELECT path FROM best_tries")?;
        stmt.query_map([], |row| row.get::<_, String>(0))?.collect::<rusqlite::Result<_>>()?
    };
    sweep_folders(paths, &paths.tries_dir(), &best, now, cutoff, &mut report);
    sweep_work(paths, now, &mut report);

    // Rows whose file is gone (deleted by hand, or by the sweep above).
    let mut missing = Vec::new();
    for rel in &known {
        if !paths.resolve(rel).exists() {
            missing.push(rel.as_str());
        }
    }
    for rel in missing {
        report.clips += conn.execute("DELETE FROM clips WHERE path = ?1", params![rel])? as u64;
    }

    // The write-ahead log still holds the deleted rows until it is folded back into the file.
    if let Err(err) = conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(())) {
        report.problems.push(format!("checkpoint: {err}"));
    }
    Ok(report)
}

/// Deletes, from a folder of folders of recordings (the clips by day, the best tries by
/// engine), the files older than `cutoff`, the files no row points to, and the folders left
/// empty. `known` are the files rows point to, relative to the data folder.
fn sweep_folders(paths: &DataPaths, dir: &Path, known: &HashSet<String>, now: UnixMillis, cutoff: UnixMillis, report: &mut PurgeReport) {
    let Ok(days) = std::fs::read_dir(dir) else { return };
    for day in days.flatten() {
        let day_path = day.path();
        if !day_path.is_dir() {
            continue;
        }
        let Ok(files) = std::fs::read_dir(&day_path) else { continue };
        for file in files.flatten() {
            let path = file.path();
            let Ok(meta) = file.metadata() else { continue };
            if !meta.is_file() {
                continue;
            }
            let modified = modified_ms(&meta).unwrap_or(now);
            let rel = path
                .strip_prefix(paths.root())
                .ok()
                .and_then(Path::to_str)
                .map(|rel| rel.replace(std::path::MAIN_SEPARATOR, "/"));
            let orphan = rel.as_deref().is_none_or(|rel| !known.contains(rel));
            if modified < cutoff || (orphan && modified < now - ORPHAN_GRACE_MS) {
                match std::fs::remove_file(&path) {
                    Ok(()) => {
                        report.files += 1;
                        report.bytes += meta.len();
                    }
                    Err(err) => report.problems.push(format!("{}: {err}", path.display())),
                }
            }
        }
        // Fails, as it should, while the folder still holds something.
        let _ = std::fs::remove_dir(&day_path);
    }
}

/// Deletes what a nightly run left unpacked for the engines. A run removes each recording
/// as soon as the engine has read it, so anything an hour old was left by a run that died.
fn sweep_work(paths: &DataPaths, now: UnixMillis, report: &mut PurgeReport) {
    let Ok(runs) = std::fs::read_dir(paths.work_dir()) else { return };
    for run in runs.flatten() {
        let run_path = run.path();
        let Ok(files) = std::fs::read_dir(&run_path) else { continue };
        for file in files.flatten() {
            let Ok(meta) = file.metadata() else { continue };
            if meta.is_file() && modified_ms(&meta).unwrap_or(now) < now - ORPHAN_GRACE_MS {
                match std::fs::remove_file(file.path()) {
                    Ok(()) => {
                        report.files += 1;
                        report.bytes += meta.len();
                    }
                    Err(err) => report.problems.push(format!("{}: {err}", file.path().display())),
                }
            }
        }
        let _ = std::fs::remove_dir(&run_path);
    }
}

/// Deletes the files directly in `dir` that were last written before `cutoff` (the logs).
pub fn purge_files_older_than(dir: &Path, cutoff: UnixMillis) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else { return 0 };
    let mut removed = 0;
    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else { continue };
        if meta.is_file()
            && modified_ms(&meta).is_some_and(|at| at < cutoff)
            && std::fs::remove_file(entry.path()).is_ok()
        {
            removed += 1;
        }
    }
    removed
}

fn modified_ms(meta: &std::fs::Metadata) -> Option<UnixMillis> {
    let since = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
    i64::try_from(since.as_millis()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::ScorerKind;
    use crate::{Language, Scoring};

    const FIRST: Scoring = Scoring::new(Language::English, ScorerKind::Pronunciada);
    use crate::NewClip;
    use std::time::{Duration, UNIX_EPOCH};

    const NOW: UnixMillis = 1_796_666_400_000;

    struct Fixture {
        _dir: tempfile::TempDir,
        paths: DataPaths,
        db: Db,
    }

    fn fixture() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let paths = DataPaths::new(dir.path());
        paths.ensure().unwrap();
        let db = Db::open(&paths.db()).unwrap();
        Fixture { _dir: dir, paths, db }
    }

    impl Fixture {
        /// A clip that started `age_days` ago, with its file dated the same.
        fn clip(&self, age_days: f64) -> (i64, std::path::PathBuf) {
            let started_at = NOW - (age_days * DAY_MS as f64) as i64;
            let rel = DataPaths::clip_rel_path(started_at);
            let path = self.file(&rel, started_at);
            let id = self
                .db
                .insert_clip(&NewClip {
                    path: &rel,
                    started_at,
                    duration_ms: 3_000,
                    bundle_id: Some("com.apple.Terminal"),
                    frontmost_bundle_id: None,
                    trigger: None,
                })
                .unwrap();
            (id, path)
        }

        fn file(&self, rel: &str, modified: UnixMillis) -> std::path::PathBuf {
            let path = self.paths.resolve(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, b"OggS not really").unwrap();
            let file = std::fs::File::options().write(true).open(&path).unwrap();
            file.set_modified(UNIX_EPOCH + Duration::from_millis(modified as u64)).unwrap();
            path
        }

        fn count(&self, table: &str) -> i64 {
            self.db
                .conn()
                .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| row.get(0))
                .unwrap()
        }
    }

    #[test]
    fn clips_older_than_the_retention_go_with_their_files_and_the_rest_stay() {
        let fx = fixture();
        let (old_id, old_file) = fx.clip(7.01);
        let (new_id, new_file) = fx.clip(6.99);

        let report = purge(&fx.db, &fx.paths, NOW, 7).unwrap();

        assert_eq!((report.clips, report.files), (1, 1));
        assert!(report.problems.is_empty(), "{:?}", report.problems);
        assert!(!old_file.exists());
        assert!(fx.db.clip(old_id).unwrap().is_none());
        assert!(new_file.exists());
        assert!(fx.db.clip(new_id).unwrap().is_some());
    }

    #[test]
    fn what_was_said_in_practice_goes_as_any_clip_does() {
        let fx = fixture();
        let pcm = vec![0.1_f32; crate::audio::CLIP_RATE as usize];
        let old = crate::session::keep(&fx.db, &fx.paths, &pcm, NOW - 8 * DAY_MS).unwrap();
        let new = crate::session::keep(&fx.db, &fx.paths, &pcm, NOW - DAY_MS).unwrap();
        let file = |id: i64| fx.paths.resolve(&fx.db.clip(id).unwrap().unwrap().path);
        let (old_file, new_file) = (file(old), file(new));
        // The recording is as old as what it holds.
        let aged = std::fs::File::options().write(true).open(&old_file).unwrap();
        aged.set_modified(UNIX_EPOCH + Duration::from_millis((NOW - 8 * DAY_MS) as u64)).unwrap();

        purge(&fx.db, &fx.paths, NOW, 7).unwrap();
        assert!(fx.db.clip(old).unwrap().is_none() && !old_file.exists());
        assert!(fx.db.clip(new).unwrap().is_some() && new_file.exists());
    }

    #[test]
    fn a_clips_rating_goes_with_the_clip_and_the_days_rating_stays() {
        let mut fx = fixture();
        let (old_id, _) = fx.clip(7.01);
        fx.db.conn().execute("UPDATE clips SET language = 'en' WHERE id = ?1", [old_id]).unwrap();
        fx.db.save_word_scores(old_id, FIRST, &[], crate::db::ClipRating { rating_sum: 45.0, rated: 50, ..Default::default() }).unwrap();
        let date = crate::paths::local_date(NOW - (7.01 * DAY_MS as f64) as i64);
        crate::history::record_rating(&fx.db, &date, FIRST).unwrap();

        purge(&fx.db, &fx.paths, NOW, 7).unwrap();

        let kept: i64 = fx.db.conn().query_row("SELECT COUNT(*) FROM clip_ratings", [], |row| row.get(0)).unwrap();
        assert_eq!(kept, 0, "it says when someone spoke");
        assert!(crate::history::hours(&fx.db, FIRST, &date).unwrap().is_empty());
        let day = &crate::history::day_totals(&fx.db, FIRST).unwrap()[0];
        assert_eq!((day.rating_sum, day.rated), (45.0, 50), "the day's one number is history");
    }

    #[test]
    fn a_shorter_retention_is_honoured_and_a_longer_one_is_not() {
        let fx = fixture();
        let (_, two_days) = fx.clip(2.0);
        let (_, eight_days) = fx.clip(8.0);

        // 90 days asked for: three weeks applied.
        let (_, twenty_two_days) = fx.clip(22.0);
        purge(&fx.db, &fx.paths, NOW, 90).unwrap();
        assert!(eight_days.exists() && !twenty_two_days.exists());
        // Two weeks keep what a week does not.
        purge(&fx.db, &fx.paths, NOW, 14).unwrap();
        assert!(eight_days.exists());
        purge(&fx.db, &fx.paths, NOW, 7).unwrap();
        assert!(two_days.exists());
        assert!(!eight_days.exists());

        purge(&fx.db, &fx.paths, NOW, 1).unwrap();
        assert!(!two_days.exists());
        assert_eq!(fx.count("clips"), 0);
    }

    #[test]
    fn a_recording_left_unpacked_by_a_run_that_died_goes_within_the_hour() {
        let fx = fixture();
        let stale = fx.file("work/4242/speech.wav", NOW - 2 * 3_600_000);
        let in_use = fx.file("work/77/speech.wav", NOW - 60_000);

        let report = purge(&fx.db, &fx.paths, NOW, 7).unwrap();

        assert!(!stale.exists());
        assert!(!stale.parent().unwrap().exists(), "and its folder with it");
        assert!(in_use.exists(), "a run that is going keeps its file");
        assert_eq!(report.files, 1);
    }

    #[test]
    fn transcripts_and_scores_go_with_their_clip() {
        let fx = fixture();
        let (old, _) = fx.clip(9.0);
        let (new, _) = fx.clip(1.0);
        for id in [old, new] {
            fx.db
                .conn()
                .execute(
                    "INSERT INTO transcripts (clip_id, text, segments, confidence, model, created_at)
                     VALUES (?1, 'hello world', '[]', 0.9, 'base.en', ?2)",
                    params![id, NOW],
                )
                .unwrap();
            fx.db
                .conn()
                .execute(
                    "INSERT INTO word_scores (clip_id, engine, word, position, score) VALUES (?1, 'pronunciada', 'world', 1, 0.7)",
                    [id],
                )
                .unwrap();
            fx.db.skip_clip(id, FIRST.by(ScorerKind::OpenPronounce), "too noisy").unwrap();
        }

        purge(&fx.db, &fx.paths, NOW, 7).unwrap();

        assert_eq!(fx.count("transcripts"), 1);
        assert_eq!(fx.count("word_scores"), 1);
        assert_eq!(fx.count("clip_skips"), 1);
    }

    #[test]
    fn reports_and_practice_go_and_progress_stays() {
        let fx = fixture();
        let conn = fx.db.conn();
        for age_days in [8, 3] {
            let at = NOW - age_days * DAY_MS;
            conn.execute(
                "INSERT INTO daily_reports (date, language, engine, overall_score, top_words, problem_sounds, clip_count, created_at)
                 VALUES (?1, 'en', 'pronunciada', 0.8, '[]', '[]', 4, ?2)",
                params![local_date(at), at],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO practice_attempts (date, word, language, engine, score, attempted_at)
                 VALUES (?1, 'thorough', 'en', 'pronunciada', 0.6, ?2)",
                params![local_date(at), at],
            )
            .unwrap();
            fx.db.note_unrecorded(&local_date(at), "com.example.Editor").unwrap();
            if age_days == 3 {
                fx.db.note_unrecorded(&local_date(at), "com.example.Editor").unwrap();
            }
            conn.execute(
                "INSERT INTO progress_stats (date, kind, key, language, engine, avg_score, count)
                 VALUES (?1, 'sound', 'TH', 'en', 'pronunciada', 0.6, 12)",
                params![local_date(at)],
            )
            .unwrap();
        }

        let report = purge(&fx.db, &fx.paths, NOW, 7).unwrap();

        assert_eq!((report.daily_reports, report.practice_attempts, report.unrecorded_apps), (1, 1, 1));
        assert_eq!(fx.db.unrecorded("2000-01-01", "2999-12-31").unwrap(), [("com.example.Editor".to_owned(), 2)], "the newer day's stays");
        assert_eq!(fx.count("daily_reports"), 1);
        assert_eq!(fx.count("practice_attempts"), 1);
        assert_eq!(fx.count("progress_stats"), 2);
    }

    #[test]
    fn the_recording_of_a_best_try_goes_with_the_retention_and_one_no_row_knows_goes_too() {
        let fx = fixture();
        let pcm: Vec<f32> = (0..8_000).map(|i| (i as f32 * 0.05).sin() * 0.3).collect();
        let keep = |word: &str, age_days: f64| {
            let at = NOW - (age_days * DAY_MS as f64) as i64;
            assert!(crate::tries::keep_if_best(&fx.db, &fx.paths, word, FIRST, 0.8, &pcm, at).unwrap());
            let file = fx.paths.resolve(&crate::tries::rel_path(word, FIRST));
            std::fs::File::options().write(true).open(&file).unwrap().set_modified(UNIX_EPOCH + Duration::from_millis(at as u64)).unwrap();
            file
        };
        let old = keep("thorough", 7.5);
        let new = keep("method", 2.0);
        let stray = fx.file("tries/pronunciada-en/gone.opus", NOW - 2 * 3_600_000);

        let report = purge(&fx.db, &fx.paths, NOW, 7).unwrap();

        assert_eq!(report.best_tries, 1);
        assert!(!old.exists() && new.exists() && !stray.exists());
        assert_eq!(fx.count("best_tries"), 1);
        assert_eq!(crate::tries::best(&fx.db, &fx.paths, "thorough", FIRST).unwrap(), None);
        // Kept for three weeks when a person chose that.
        let older = keep("rather", 20.0);
        purge(&fx.db, &fx.paths, NOW, 21).unwrap();
        assert!(older.exists());
    }

    #[test]
    fn the_history_is_not_the_purges_to_take() {
        let mut fx = fixture();
        for age_days in [300, 8, 3] {
            let date = local_date(NOW - age_days * DAY_MS);
            crate::history::record_try(&fx.db, &date, FIRST, "thorough", 0.7).unwrap();
            crate::history::record_speech(&mut fx.db, &date, FIRST, &[("thorough".into(), 3, 1)], 40, 30, true).unwrap();
        }

        purge(&fx.db, &fx.paths, NOW, 7).unwrap();
        assert_eq!((fx.count("word_days"), fx.count("day_totals")), (3, 3), "kept until the person clears it");

        // Clearing is the person's, and takes all of it.
        crate::history::clear(&mut fx.db, "2026-01-01").unwrap();
        assert_eq!((fx.count("word_days"), fx.count("day_totals"), fx.count("progress_stats")), (0, 0, 0));
    }

    #[test]
    fn the_sounds_of_a_word_stay_no_longer_than_the_word_does() {
        struct Dictionary;
        impl crate::engine::Speller for Dictionary {
            fn sounds(&mut self, words: &[String], _: Language) -> Result<Vec<Vec<String>>> {
                Ok(words.iter().map(|word| word.chars().map(String::from).collect()).collect())
            }
        }
        let mut fx = fixture();
        let old = local_date(NOW - 300 * DAY_MS);
        crate::history::record_try(&fx.db, &old, FIRST, "thorough", 0.7).unwrap();
        for word in ["method", "rather"] {
            crate::history::set_bookmark(&fx.db, FIRST.language, word, true, NOW).unwrap();
        }
        for (language, words) in crate::history::unspelled(&fx.db).unwrap() {
            crate::history::spell(&mut fx.db, language, &words, &mut Dictionary).unwrap();
        }
        let kept = |fx: &Fixture| ["thorough", "method", "rather"].map(|word| crate::history::sounds_of(&fx.db, FIRST.language, word).unwrap().is_some());

        purge(&fx.db, &fx.paths, NOW, 7).unwrap();
        assert_eq!(kept(&fx), [true, true, true], "of the history and the bookmarks, whatever their age");

        crate::history::set_bookmark(&fx.db, FIRST.language, "rather", false, NOW).unwrap();
        purge(&fx.db, &fx.paths, NOW, 7).unwrap();
        assert_eq!(kept(&fx), [true, true, false], "a bookmark that was taken off");

        crate::history::clear(&mut fx.db, "2026-01-01").unwrap();
        assert_eq!(kept(&fx), [false, true, false], "clearing takes it at once, and leaves the bookmarks");
    }

    #[test]
    fn an_old_file_goes_even_when_the_database_never_heard_of_it() {
        let fx = fixture();
        let old = fx.file("clips/2026-11-20/101500-000.opus", NOW - 10 * DAY_MS);

        let report = purge(&fx.db, &fx.paths, NOW, 7).unwrap();

        assert_eq!(report.files, 1);
        assert!(!old.exists());
        assert!(!old.parent().unwrap().exists(), "the empty day folder goes too");
    }

    #[test]
    fn a_file_without_a_row_goes_after_an_hour_and_not_before() {
        let fx = fixture();
        let fresh = fx.file("clips/2026-12-07/120000-000.opus", NOW - 60_000);
        let stale = fx.file("clips/2026-12-07/090000-000.opus.part", NOW - 2 * ORPHAN_GRACE_MS);

        purge(&fx.db, &fx.paths, NOW, 7).unwrap();

        assert!(fresh.exists());
        assert!(!stale.exists());
    }

    #[test]
    fn a_row_whose_file_is_gone_goes_too() {
        let fx = fixture();
        let (id, file) = fx.clip(1.0);
        std::fs::remove_file(file).unwrap();

        let report = purge(&fx.db, &fx.paths, NOW, 7).unwrap();

        assert_eq!(report.clips, 1);
        assert!(fx.db.clip(id).unwrap().is_none());
    }

    #[test]
    fn old_logs_are_removed_by_age() {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, age_days: i64| {
            let path = dir.path().join(name);
            std::fs::write(&path, b"log").unwrap();
            let file = std::fs::File::options().write(true).open(&path).unwrap();
            file.set_modified(UNIX_EPOCH + Duration::from_millis((NOW - age_days * DAY_MS) as u64)).unwrap();
            path
        };
        let old = write("2026-11-28.log", 9);
        let new = write("2026-12-06.log", 1);

        assert_eq!(purge_files_older_than(dir.path(), cutoff(NOW, 7)), 1);
        assert!(!old.exists());
        assert!(new.exists());
    }
}
