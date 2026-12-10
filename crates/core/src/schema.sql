-- School of Voice, schema 1.
--
-- Every instant is milliseconds since 1970 (UTC); every `date` is a local calendar day,
-- YYYY-MM-DD. The retention purge (src/retention.rs) removes rows once they are older than
-- the retention (a week unless a person chose otherwise, three at most), from every table
-- but settings, the bookmarks of schema 5 and the history: here progress_stats, and
-- word_days and day_totals of schema 4.
-- `engine` is in the keys of everything scored, so two scoring engines can score the same
-- day side by side.

CREATE TABLE clips (
    id                  INTEGER PRIMARY KEY,
    -- Relative to the data folder: clips/2026-12-07/183455-217.opus
    path                TEXT    NOT NULL UNIQUE,
    started_at          INTEGER NOT NULL,
    local_date          TEXT    NOT NULL,
    duration_ms         INTEGER NOT NULL,
    -- The app the words were for.
    bundle_id           TEXT,
    -- The app in front when the recording began (often the same).
    frontmost_bundle_id TEXT,
    -- The process that had the microphone open and started the recording.
    trigger             TEXT,
    status              TEXT    NOT NULL DEFAULT 'captured'
                        CHECK (status IN ('captured', 'transcribed', 'scored', 'dropped', 'failed')),
    -- Why the nightly run dropped it (low confidence, too short, noise).
    drop_reason         TEXT
) STRICT;
CREATE INDEX clips_by_start ON clips (started_at);
CREATE INDEX clips_by_date ON clips (local_date);

CREATE TABLE transcripts (
    clip_id    INTEGER PRIMARY KEY REFERENCES clips (id) ON DELETE CASCADE,
    text       TEXT    NOT NULL,
    -- [{"word": "...", "start_ms": 0, "end_ms": 0, "confidence": 0.0}, ...]
    words      TEXT    NOT NULL,
    confidence REAL    NOT NULL,
    model      TEXT    NOT NULL,
    created_at INTEGER NOT NULL
) STRICT;

CREATE TABLE word_scores (
    id       INTEGER PRIMARY KEY,
    clip_id  INTEGER NOT NULL REFERENCES clips (id) ON DELETE CASCADE,
    engine   TEXT    NOT NULL,
    word     TEXT    NOT NULL,
    -- The word's index in the transcript.
    position INTEGER NOT NULL,
    score    REAL    NOT NULL,
    -- [{"phoneme": "...", "score": 0.0, ...}, ...] as the engine gave them.
    phonemes TEXT,
    UNIQUE (clip_id, engine, position)
) STRICT;
CREATE INDEX word_scores_by_word ON word_scores (word);

CREATE TABLE daily_reports (
    date           TEXT    NOT NULL,
    engine         TEXT    NOT NULL,
    overall_score  REAL,
    top_words      TEXT    NOT NULL,
    problem_sounds TEXT    NOT NULL,
    tips           TEXT,
    clip_count     INTEGER NOT NULL,
    created_at     INTEGER NOT NULL,
    PRIMARY KEY (date, engine)
) STRICT;

CREATE TABLE practice_attempts (
    id             INTEGER PRIMARY KEY,
    date           TEXT    NOT NULL,
    word           TEXT    NOT NULL,
    engine         TEXT    NOT NULL,
    score          REAL    NOT NULL,
    previous_score REAL,
    attempted_at   INTEGER NOT NULL
) STRICT;
CREATE INDEX practice_by_time ON practice_attempts (attempted_at);

-- Part of the history, kept until a person clears it: averages by sound, with no audio,
-- word, sentence, app or time of day.
CREATE TABLE progress_stats (
    date      TEXT    NOT NULL,
    kind      TEXT    NOT NULL CHECK (kind IN ('sound', 'word')),
    key       TEXT    NOT NULL,
    engine    TEXT    NOT NULL,
    avg_score REAL    NOT NULL,
    count     INTEGER NOT NULL,
    PRIMARY KEY (date, kind, key, engine)
) STRICT;

CREATE TABLE settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
) STRICT;
