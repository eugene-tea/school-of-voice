-- School of Voice, schema 6: how a day's speech was said, as a number that stays.

-- An engine's rating of a clip: how accurately the whole of it was said, on the scale of a
-- practice try. Kept as a sum over the clip's stretches of rating times words, and the
-- words, so that clips add up to an hour or a day. It says when someone spoke, so it goes
-- with its clip.
CREATE TABLE clip_ratings (
    clip_id    INTEGER NOT NULL REFERENCES clips (id) ON DELETE CASCADE,
    engine     TEXT    NOT NULL,
    rating_sum REAL    NOT NULL,
    words      INTEGER NOT NULL,
    PRIMARY KEY (clip_id, engine)
) STRICT, WITHOUT ROWID;

-- The day's rating, in the same two numbers. Like the day's counts it names no word and no
-- hour, and stays until the history is cleared.
ALTER TABLE day_totals ADD COLUMN rating_sum REAL NOT NULL DEFAULT 0;
ALTER TABLE day_totals ADD COLUMN rated INTEGER NOT NULL DEFAULT 0;
