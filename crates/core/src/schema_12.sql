-- School of Voice, schema 12: the recordings still kept are asked how native they sounded.
--
-- A clip the first engine rated before it was asked is marked for one more scoring by the
-- next run (-1 words), so that the days whose recordings are still there have the number as
-- well. Its rating stays until the new one takes its place: the hours of those days are
-- made of it. The second engine has no such number to give.
UPDATE clip_ratings SET native_words = -1 WHERE engine = 'pronunciada' AND words > 0 AND native_words = 0;
