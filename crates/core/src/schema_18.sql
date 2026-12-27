-- School of Voice, schema 18: the numbers of a person's other Macs, beside this one's.
--
-- The Macs shared one file, and where two had heard the same day the one that heard more of
-- it stood for both: what was said on the other was in no number any more, on that Mac
-- either. Each Mac has a file of its own now and keeps its numbers in the tables it had
-- (`word_days`, `day_totals`, `hour_totals`). What the others' files say is here, a Mac's
-- rows replaced together whenever its file has changed. The views add everything up; the
-- words of a year are too many for one, and are added up as they are read (`history::word_days`).
-- This Mac's file is written from its own tables alone.
CREATE TABLE macs (
    id         TEXT    NOT NULL PRIMARY KEY,
    -- Its file was written then, as it was last taken in.
    written_at INTEGER NOT NULL,
    -- How long that file was and when it was changed: one that is as it was is not opened.
    stamp      TEXT    NOT NULL
) STRICT, WITHOUT ROWID;

CREATE TABLE other_word_days (
    mac        TEXT    NOT NULL,
    date       TEXT    NOT NULL,
    language   TEXT    NOT NULL,
    engine     TEXT    NOT NULL,
    word       TEXT    NOT NULL,
    said       INTEGER NOT NULL,
    weak       INTEGER NOT NULL,
    tries      INTEGER NOT NULL,
    rating_sum REAL    NOT NULL,
    best       REAL,
    last       REAL,
    PRIMARY KEY (language, word, engine, date, mac)
) STRICT, WITHOUT ROWID;

CREATE TABLE other_day_totals (
    mac          TEXT    NOT NULL,
    date         TEXT    NOT NULL,
    language     TEXT    NOT NULL,
    engine       TEXT    NOT NULL,
    words        INTEGER NOT NULL DEFAULT 0,
    accepted     INTEGER NOT NULL DEFAULT 0,
    rating_sum   REAL    NOT NULL DEFAULT 0,
    rated        INTEGER NOT NULL DEFAULT 0,
    native_sum   REAL    NOT NULL DEFAULT 0,
    native_words INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (date, language, engine, mac)
) STRICT, WITHOUT ROWID;

CREATE TABLE other_hour_totals (
    mac          TEXT    NOT NULL,
    date         TEXT    NOT NULL,
    hour         INTEGER NOT NULL,
    language     TEXT    NOT NULL,
    engine       TEXT    NOT NULL,
    kind         TEXT    NOT NULL,
    spoken_ms    INTEGER NOT NULL,
    rating_sum   REAL    NOT NULL,
    rated        INTEGER NOT NULL,
    native_sum   REAL    NOT NULL,
    native_words INTEGER NOT NULL,
    PRIMARY KEY (date, language, engine, kind, hour, mac)
) STRICT, WITHOUT ROWID;

CREATE VIEW all_day_totals AS
SELECT date, language, engine, SUM(words) AS words, SUM(accepted) AS accepted, SUM(rating_sum) AS rating_sum, SUM(rated) AS rated,
       SUM(native_sum) AS native_sum, SUM(native_words) AS native_words
  FROM (SELECT date, language, engine, words, accepted, rating_sum, rated, native_sum, native_words FROM day_totals
        UNION ALL
        SELECT date, language, engine, words, accepted, rating_sum, rated, native_sum, native_words FROM other_day_totals)
 GROUP BY date, language, engine;

CREATE VIEW all_hour_totals AS
SELECT date, hour, language, engine, kind, SUM(spoken_ms) AS spoken_ms, SUM(rating_sum) AS rating_sum, SUM(rated) AS rated,
       SUM(native_sum) AS native_sum, SUM(native_words) AS native_words
  FROM (SELECT date, hour, language, engine, kind, spoken_ms, rating_sum, rated, native_sum, native_words FROM hour_totals
        UNION ALL
        SELECT date, hour, language, engine, kind, spoken_ms, rating_sum, rated, native_sum, native_words FROM other_hour_totals)
 GROUP BY date, hour, language, engine, kind;
