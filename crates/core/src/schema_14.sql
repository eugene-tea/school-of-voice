-- School of Voice, schema 14: speech is speech wherever it is said.
--
-- What was said freely into the Practice page was held to what is asked of reading: its
-- vowels were asked about too, which marks natives who talk as often as learners. It is held to
-- what all speech is, and what is still kept of it is scored once more for that. Its rating
-- stands until then (schema 12).
UPDATE clip_ratings SET native_words = -1
 WHERE engine = 'pronunciada' AND words > 0
   AND clip_id IN (SELECT c.id FROM clips c JOIN transcripts t ON t.clip_id = c.id
                    WHERE c.bundle_id = 'dev.eugene.schoolofvoice' AND t.model <> 'read');
