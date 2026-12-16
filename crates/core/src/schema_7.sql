-- School of Voice, schema 7: a language beside the engine.
--
-- A number means what it does in one language: a word of one is not the same word in
-- another, and an engine's scale in one was not measured in another. So everything scored
-- or kept names its language (its ISO 639-1 code) in its key, and a person who practises
-- a second language gets a second history, not a mixed one.
--
-- A clip's language is what the transcriber heard in it, known once it has a transcript;
-- its words and ratings are that language's. What stays after the clip (the history) and
-- what a person made themselves (bookmarks, tries) carry the language in their own rows.
-- Everything kept until here was English.

ALTER TABLE clips ADD COLUMN language TEXT;
UPDATE clips SET language = 'en' WHERE id IN (SELECT clip_id FROM transcripts);

ALTER TABLE practice_attempts ADD COLUMN language TEXT NOT NULL DEFAULT 'en';

ALTER TABLE word_days RENAME TO word_days_6;
CREATE TABLE word_days (
    date       TEXT    NOT NULL,
    language   TEXT    NOT NULL,
    engine     TEXT    NOT NULL,
    word       TEXT    NOT NULL,
    said       INTEGER NOT NULL DEFAULT 0,
    weak       INTEGER NOT NULL DEFAULT 0,
    tries      INTEGER NOT NULL DEFAULT 0,
    rating_sum REAL    NOT NULL DEFAULT 0,
    best       REAL,
    last       REAL,
    PRIMARY KEY (date, language, engine, word)
) STRICT, WITHOUT ROWID;
INSERT INTO word_days SELECT date, 'en', engine, word, said, weak, tries, rating_sum, best, last FROM word_days_6;
DROP TABLE word_days_6;
CREATE INDEX word_days_by_word ON word_days (language, engine, word);

ALTER TABLE day_totals RENAME TO day_totals_6;
CREATE TABLE day_totals (
    date       TEXT    NOT NULL,
    language   TEXT    NOT NULL,
    engine     TEXT    NOT NULL,
    words      INTEGER NOT NULL,
    accepted   INTEGER NOT NULL,
    rating_sum REAL    NOT NULL DEFAULT 0,
    rated      INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (date, language, engine)
) STRICT, WITHOUT ROWID;
INSERT INTO day_totals SELECT date, 'en', engine, words, accepted, rating_sum, rated FROM day_totals_6;
DROP TABLE day_totals_6;

ALTER TABLE progress_stats RENAME TO progress_stats_6;
CREATE TABLE progress_stats (
    date      TEXT    NOT NULL,
    kind      TEXT    NOT NULL CHECK (kind IN ('sound', 'word')),
    key       TEXT    NOT NULL,
    language  TEXT    NOT NULL,
    engine    TEXT    NOT NULL,
    avg_score REAL    NOT NULL,
    count     INTEGER NOT NULL,
    PRIMARY KEY (date, kind, key, language, engine)
) STRICT;
INSERT INTO progress_stats SELECT date, kind, key, 'en', engine, avg_score, count FROM progress_stats_6;
DROP TABLE progress_stats_6;

ALTER TABLE daily_reports RENAME TO daily_reports_6;
CREATE TABLE daily_reports (
    date           TEXT    NOT NULL,
    language       TEXT    NOT NULL,
    engine         TEXT    NOT NULL,
    overall_score  REAL,
    top_words      TEXT    NOT NULL,
    problem_sounds TEXT    NOT NULL,
    tips           TEXT,
    clip_count     INTEGER NOT NULL,
    created_at     INTEGER NOT NULL,
    PRIMARY KEY (date, language, engine)
) STRICT;
INSERT INTO daily_reports
SELECT date, 'en', engine, overall_score, top_words, problem_sounds, tips, clip_count, created_at FROM daily_reports_6;
DROP TABLE daily_reports_6;

-- A word bookmarked in one language is not bookmarked in another that spells one the same.
ALTER TABLE bookmarks RENAME TO bookmarks_6;
CREATE TABLE bookmarks (
    language   TEXT    NOT NULL,
    word       TEXT    NOT NULL,
    marked     INTEGER NOT NULL,
    changed_at INTEGER NOT NULL,
    PRIMARY KEY (language, word)
) STRICT, WITHOUT ROWID;
INSERT INTO bookmarks SELECT 'en', word, marked, changed_at FROM bookmarks_6;
DROP TABLE bookmarks_6;

ALTER TABLE best_tries RENAME TO best_tries_6;
CREATE TABLE best_tries (
    word     TEXT    NOT NULL,
    language TEXT    NOT NULL,
    engine   TEXT    NOT NULL,
    rating   REAL    NOT NULL,
    -- Relative to the data folder: tries/pronunciada-en/never.opus
    path     TEXT    NOT NULL,
    made_at  INTEGER NOT NULL,
    PRIMARY KEY (word, language, engine)
) STRICT, WITHOUT ROWID;
INSERT INTO best_tries SELECT word, 'en', engine, rating, path, made_at FROM best_tries_6;
DROP TABLE best_tries_6;
