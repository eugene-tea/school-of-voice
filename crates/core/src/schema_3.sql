-- School of Voice, schema 3: two scoring engines.
--
-- The score kept of a practice try is the engine's rating. Until here it was the engine's
-- probability that a listener would accept the word, which is near 1 for any word that
-- passes. The two are not on one scale, and a try is shown next to the one before it, so the
-- tries kept on the old scale go.

DELETE FROM practice_attempts;

-- A clip that one engine scored and another looked at and would not judge. Without the
-- note the other engine would look at it again every night. It goes with its clip.
CREATE TABLE clip_skips (
    clip_id INTEGER NOT NULL REFERENCES clips (id) ON DELETE CASCADE,
    engine  TEXT    NOT NULL,
    -- The engine's reason: about the recording (noise, a mismatch), never what was said.
    reason  TEXT    NOT NULL,
    PRIMARY KEY (clip_id, engine)
) STRICT;
