-- School of Voice, schema 9: how a word of practice stands at the engine's strictest.
--
-- Someone who practises is understood already and wants to sound like a native speaker, so
-- the engine is asked twice about what is said into the Practice page: whether a listener
-- would accept the word (score, as for all speech), and the same at its strictest. The
-- second is kept beside the first and is null for speech, which is held to the first alone,
-- and for practice from before.
ALTER TABLE word_scores ADD COLUMN strict REAL;
