-- School of Voice, schema 16: no time of day in the bookmarks.
--
-- When a bookmark was put on or taken off is needed to tell which of two Macs has it
-- right, and the day says that. The history has no time of day.
UPDATE bookmarks SET changed_at = changed_at - changed_at % 86400000;
