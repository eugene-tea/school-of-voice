-- School of Voice, schema 2: what the nightly run keeps about a recording.
--
-- A transcript is kept as the transcriber's segments, each with its words:
--   [{"start_ms": 0, "end_ms": 0, "text": "...", "confidence": 0.0,
--     "words": [{"word": "...", "start_ms": 0, "end_ms": 0, "confidence": 0.0}, ...]}, ...]
-- A scored word keeps where it is in the recording (to play it back), which segment it is
-- in (its sentence), and what decides whether it counts: whether it was said at all, how
-- sure the transcriber was of it, and whether the engine knew the word or read it by rule.
-- `phonemes` is [{"ipa": "θ", "prob": 0.0, "start_ms": 0, "end_ms": 0}, ...].

ALTER TABLE transcripts RENAME COLUMN words TO segments;

ALTER TABLE word_scores ADD COLUMN segment INTEGER NOT NULL DEFAULT 0;
ALTER TABLE word_scores ADD COLUMN start_ms INTEGER NOT NULL DEFAULT 0;
ALTER TABLE word_scores ADD COLUMN end_ms INTEGER NOT NULL DEFAULT 0;
ALTER TABLE word_scores ADD COLUMN omitted INTEGER NOT NULL DEFAULT 0;
ALTER TABLE word_scores ADD COLUMN heard REAL;
ALTER TABLE word_scores ADD COLUMN in_dictionary INTEGER NOT NULL DEFAULT 1;
-- The probability that the stress is on the right syllable; NULL for a word of one syllable.
ALTER TABLE word_scores ADD COLUMN stress REAL;
