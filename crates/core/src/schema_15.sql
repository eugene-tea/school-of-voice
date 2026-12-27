-- School of Voice, schema 15: less is kept, and none of it by the hour.
--
-- A day's report was kept beside what it was made of. It held words of the week before the
-- day, so that a word outlived its recordings by up to six days, and nothing read it.
DROP TABLE daily_reports;
-- When a bookmark was put on or taken off is needed to tell which of two Macs has it
-- right, and the day says that. The history has no time of day.
UPDATE bookmarks SET changed_at = changed_at - changed_at % 86400000;
