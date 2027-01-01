-- School of Voice, schema 17: the hours of a day are kept.
--
-- The retention is for recordings and for what was said. When someone spoke, for how long
-- and how it came out are numbers, which say nothing of it: they were lost with the
-- recordings and are kept now, as a day's rating is, until the person clears them. The hour is
-- the one on the Mac's clock when it was counted. The ratings are the engine's own
-- (`clip_ratings`), added up; `spoken_ms` is how long the recordings of the hour are.
--
-- `kind`: `speech`, what was said in the day; and of the Practice page `talk`, said freely,
-- and `read`, a text read aloud. No chart shows those two over time yet, and none could if
-- they were not collected.
CREATE TABLE hour_totals (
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
    PRIMARY KEY (date, language, engine, kind, hour)
) STRICT, WITHOUT ROWID;
