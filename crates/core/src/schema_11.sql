-- School of Voice, schema 11: how close to a native speaker's a day's speech sounded.
--
-- The engine gives each stretch of speech a probability that a native speaker said it. It is
-- to become a part of the rating, and how much of one can only be told from days: so it is
-- kept with them, beside the rating and as the rating is, as a sum over words and those
-- words. The sum is of log odds, since the probability itself is pressed flat near 0 and 1,
-- where a person who is getting better would not be seen to be, with 0 words for
-- what an engine said nothing of. It is shown nowhere.
ALTER TABLE clip_ratings ADD COLUMN native_sum REAL NOT NULL DEFAULT 0;
ALTER TABLE clip_ratings ADD COLUMN native_words INTEGER NOT NULL DEFAULT 0;
ALTER TABLE day_totals ADD COLUMN native_sum REAL NOT NULL DEFAULT 0;
ALTER TABLE day_totals ADD COLUMN native_words INTEGER NOT NULL DEFAULT 0;
