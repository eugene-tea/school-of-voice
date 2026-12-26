-- School of Voice, schema 12: the recordings still kept are asked how native they sounded.
--
-- A clip that has scores and no rating is scored once more by the next run. The first
-- engine's ratings from before it was asked are taken away for that, so that the days
-- whose recordings are still there have the number as well. What was kept of the days
-- themselves stays as it is until then. The second engine has no such number to give.
DELETE FROM clip_ratings WHERE engine = 'pronunciada' AND words > 0 AND native_words = 0;
