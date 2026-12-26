-- School of Voice, schema 10: how the words a person follows are made of sounds.
--
-- The sounds of a word are read from its recordings while those are kept. The history and
-- the bookmarks go back further than that, and hold words that were never recorded at all,
-- so what the engine's dictionary gives for their words is kept beside them: a list of
-- sounds as JSON, empty for a word the dictionary has not got. It is of the word and says
-- nothing of the person, and goes when the word is no longer in either.
CREATE TABLE word_sounds (
    language TEXT NOT NULL,
    word     TEXT NOT NULL,
    sounds   TEXT NOT NULL,
    PRIMARY KEY (language, word)
) STRICT, WITHOUT ROWID;
