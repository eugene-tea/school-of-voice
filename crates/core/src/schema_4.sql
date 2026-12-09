-- School of Voice, schema 4: a history that outlives the week.
--
-- What a person works on over months: a word, a day, and numbers. No audio, no sentence,
-- no app, no time of day. It is kept until the person clears it, and only while they keep
-- a history (a setting). A word gets a row for a day when it came out weak that day, when
-- it was practised that day, or when it already has a row: a word that never gave trouble
-- and was never practised is never listed.

CREATE TABLE word_days (
    date       TEXT    NOT NULL,
    engine     TEXT    NOT NULL,
    word       TEXT    NOT NULL,
    -- In the day's speech: the times it was said and counted, and the times it was weak.
    said       INTEGER NOT NULL DEFAULT 0,
    weak       INTEGER NOT NULL DEFAULT 0,
    -- In the day's practice: the tries, the sum of their ratings, the best and the last.
    tries      INTEGER NOT NULL DEFAULT 0,
    rating_sum REAL    NOT NULL DEFAULT 0,
    best       REAL,
    last       REAL,
    PRIMARY KEY (date, engine, word)
) STRICT, WITHOUT ROWID;
CREATE INDEX word_days_by_word ON word_days (engine, word);

-- A day's speech as two counts: the words that counted, and how many of them a listener
-- would accept. It names no word, and stays like the averages by sound.
CREATE TABLE day_totals (
    date     TEXT    NOT NULL,
    engine   TEXT    NOT NULL,
    words    INTEGER NOT NULL,
    accepted INTEGER NOT NULL,
    PRIMARY KEY (date, engine)
) STRICT, WITHOUT ROWID;

-- The tries still kept become the first days of the history.
INSERT INTO word_days (date, engine, word, tries, rating_sum, best, last)
SELECT a.date, a.engine, a.word, COUNT(*), SUM(a.score), MAX(a.score),
       (SELECT p.score FROM practice_attempts p
         WHERE p.date = a.date AND p.engine = a.engine AND p.word = a.word
         ORDER BY p.attempted_at DESC, p.id DESC LIMIT 1)
  FROM practice_attempts a
 GROUP BY a.date, a.engine, a.word;
