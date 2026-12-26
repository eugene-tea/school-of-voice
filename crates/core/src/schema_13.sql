-- School of Voice, schema 13: the days from before an accent was listened for.
--
-- The score has the accent in it from here on, and the recordings of the first days are
-- gone. They get, once, what the days since have in the middle: a person's accent is much the
-- same from one week to the next, and without it those days would stand ten points above the
-- ones after them. A day that was listened to is left as it is.
UPDATE day_totals SET
    native_sum = rated * (SELECT SUM(d.native_sum) / SUM(d.native_words) FROM day_totals d
                           WHERE d.language = day_totals.language AND d.engine = day_totals.engine AND d.native_words > 0),
    native_words = rated
 WHERE engine = 'pronunciada' AND rated > 0 AND native_words = 0
   AND EXISTS (SELECT 1 FROM day_totals d
                WHERE d.language = day_totals.language AND d.engine = day_totals.engine AND d.native_words > 0);
