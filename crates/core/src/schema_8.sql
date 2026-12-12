-- School of Voice, schema 8: the apps that had the microphone and were not recorded.
--
-- An app no list names is not recorded: it may be a call. A person who dictates in such
-- an app gets no clips and no word of why, so the app's bundle ID is kept with the day and
-- how many times it happened, for the report to say so and offer the choice. Nothing the
-- app heard is kept, and no time of day. It says where someone worked, so it goes with the
-- retention like a clip.
CREATE TABLE unrecorded_apps (
    date      TEXT    NOT NULL,
    bundle_id TEXT    NOT NULL,
    times     INTEGER NOT NULL,
    PRIMARY KEY (date, bundle_id)
) STRICT, WITHOUT ROWID;
