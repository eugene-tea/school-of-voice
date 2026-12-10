-- School of Voice, schema 5: what a person marks and what they did best.

-- The words a person bookmarked: theirs to add and remove, and followed in the history
-- from then on whether or not they give trouble. A bookmark taken off stays as a row that
-- says so, with when: a copy of the history made before must not bring it back.
CREATE TABLE bookmarks (
    word       TEXT    PRIMARY KEY,
    marked     INTEGER NOT NULL,
    changed_at INTEGER NOT NULL
) STRICT, WITHOUT ROWID;

-- The best practice try of a word by an engine, kept as a recording to hear again and to
-- measure the next try against. It is sound, so it goes with the retention like a clip:
-- the row here, the file under tries/.
CREATE TABLE best_tries (
    word    TEXT    NOT NULL,
    engine  TEXT    NOT NULL,
    rating  REAL    NOT NULL,
    -- Relative to the data folder: tries/pronunciada/never.opus
    path    TEXT    NOT NULL,
    made_at INTEGER NOT NULL,
    PRIMARY KEY (word, engine)
) STRICT, WITHOUT ROWID;
