//! Search: a word or a phrase, looked for in everything still kept.
//!
//! Two things are found. **Words**: the scored words that hold what was typed, the word
//! itself first, then those that begin with it, then the most often said. **Sentences**:
//! what the transcriber wrote down, wherever it holds the phrase, the newest first. What is
//! found reaches no further back than the retention: nothing older exists.

use rusqlite::params;
use serde::Serialize;

use crate::db::StoredSegment;
use crate::{Db, Result, Scoring, UnixMillis};

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FoundWord {
    pub word: String,
    /// Times it was said in what is kept.
    pub said: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FoundSentence {
    pub clip_id: i64,
    /// Its place among the clip's segments.
    pub segment: usize,
    pub text: String,
    pub start_ms: i64,
    pub end_ms: i64,
    pub clip_started_at: UnixMillis,
    pub bundle_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct Found {
    /// What was looked for, as it was matched: trimmed, in lower case.
    pub query: String,
    pub words: Vec<FoundWord>,
    pub sentences: Vec<FoundSentence>,
}

impl Found {
    pub fn is_empty(&self) -> bool {
        self.words.is_empty() && self.sentences.is_empty()
    }
}

/// What is typed, as it is matched. Empty: nothing to look for.
pub fn normalized(query: &str) -> String {
    query.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// `text` as a pattern for LIKE that matches it anywhere and takes none of it as a wildcard.
fn anywhere(text: &str) -> String {
    let mut pattern = String::from("%");
    for c in text.chars() {
        if matches!(c, '%' | '_' | '\\') {
            pattern.push('\\');
        }
        pattern.push(c);
    }
    pattern.push('%');
    pattern
}

/// Looks for `query` among the words `by` scored and in the transcripts of its language,
/// and gives at most `limit` of each.
pub fn search(db: &Db, by: Scoring, query: &str, limit: usize) -> Result<Found> {
    let query = normalized(query);
    if query.is_empty() {
        return Ok(Found::default());
    }
    let pattern = anywhere(&query);
    let begins = format!("{}%", &pattern[1..pattern.len() - 1]);

    let mut words = Vec::new();
    // A phrase is no word.
    if !query.contains(' ') {
        let mut stmt = db.conn().prepare(
            "SELECT w.word, COUNT(*) FROM word_scores w JOIN clips c ON c.id = w.clip_id
              WHERE w.engine = ?1 AND c.language = ?6 AND w.omitted = 0 AND w.word LIKE ?2 ESCAPE '\\'
              GROUP BY w.word
              ORDER BY w.word = ?3 DESC, w.word LIKE ?4 ESCAPE '\\' DESC, COUNT(*) DESC, w.word
              LIMIT ?5",
        )?;
        let rows = stmt.query_map(params![by.engine(), pattern, query, begins, limit as i64, by.language.id()], |row| {
            Ok(FoundWord { word: row.get(0)?, said: row.get(1)? })
        })?;
        words = rows.collect::<rusqlite::Result<_>>()?;
    }

    let mut sentences = Vec::new();
    let mut stmt = db.conn().prepare(
        "SELECT t.clip_id, t.segments, c.started_at, c.bundle_id FROM transcripts t JOIN clips c ON c.id = t.clip_id
          WHERE c.language = ?2 AND t.text LIKE ?1 ESCAPE '\\' ORDER BY c.started_at DESC, c.id DESC",
    )?;
    let mut rows = stmt.query(params![pattern, by.language.id()])?;
    'clips: while let Some(row) = rows.next()? {
        let (clip_id, segments, clip_started_at, bundle_id): (i64, String, UnixMillis, Option<String>) =
            (row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?);
        let segments: Vec<StoredSegment> = serde_json::from_str(&segments)?;
        for (index, segment) in segments.iter().enumerate() {
            if normalized(&segment.text).contains(&query) {
                if sentences.len() == limit {
                    break 'clips;
                }
                sentences.push(FoundSentence {
                    clip_id,
                    segment: index,
                    text: segment.text.trim().to_owned(),
                    start_ms: segment.start_ms,
                    end_ms: segment.end_ms,
                    clip_started_at,
                    bundle_id: bundle_id.clone(),
                });
            }
        }
    }
    Ok(Found { query, words, sentences })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Language;
    use crate::engine::ScorerKind;

    const FIRST: Scoring = Scoring::new(Language::English, ScorerKind::Pronunciada);
    use crate::NewClip;
    use crate::db::{NewWordScore, StoredTranscript, StoredWord};

    fn clip(db: &mut Db, started_at: UnixMillis, sentences: &[&str]) -> i64 {
        let path = format!("clips/2026-12-07/{started_at}.opus");
        let id = db
            .insert_clip(&NewClip {
                path: &path,
                started_at,
                duration_ms: 4_000,
                bundle_id: Some("com.microsoft.VSCode"),
                frontmost_bundle_id: None,
                trigger: None,
            })
            .unwrap();
        let segments: Vec<StoredSegment> = sentences
            .iter()
            .enumerate()
            .map(|(index, text)| StoredSegment {
                start_ms: index as i64 * 2_000,
                end_ms: index as i64 * 2_000 + 1_800,
                text: (*text).to_owned(),
                confidence: 0.9,
                words: text.split_whitespace().map(|word| StoredWord { word: word.into(), start_ms: 0, end_ms: 0, confidence: 0.9 }).collect(),
            })
            .collect();
        let text = sentences.join(" ");
        db.save_transcript(&StoredTranscript { clip_id: id, language: Language::English, text, segments, confidence: 0.9, model: "test".into() }, started_at).unwrap();
        let words: Vec<NewWordScore> = sentences
            .iter()
            .flat_map(|sentence| sentence.split_whitespace())
            .enumerate()
            .map(|(position, word)| NewWordScore {
                word: word.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase(),
                position: position as i64,
                segment: 0,
                score: 0.9,
                strict: None,
                start_ms: 0,
                end_ms: 100,
                omitted: false,
                heard: Some(0.9),
                in_dictionary: true,
                stress: None,
                phones: Vec::new(),
            })
            .collect();
        db.save_word_scores(id, FIRST, &words, crate::db::ClipRating::default()).unwrap();
        id
    }

    #[test]
    fn a_word_is_found_itself_first_then_those_that_begin_with_it_then_the_rest() {
        let mut db = Db::open_in_memory().unwrap();
        clip(&mut db, 1_000, &["The method is thorough.", "Methods think, I think."]);
        clip(&mut db, 2_000, &["I think the rethink went through."]);

        let found = search(&db, FIRST, "  Think ", 10).unwrap();
        assert_eq!(found.query, "think");
        let words: Vec<(&str, u32)> = found.words.iter().map(|word| (word.word.as_str(), word.said)).collect();
        assert_eq!(words, [("think", 3), ("rethink", 1)]);
        let th = search(&db, FIRST, "th", 10).unwrap();
        let words: Vec<&str> = th.words.iter().map(|word| word.word.as_str()).collect();
        assert_eq!(words, ["think", "the", "thorough", "through", "method", "methods", "rethink"], "said three times, then twice");
        assert_eq!(search(&db, FIRST, "th", 2).unwrap().words.len(), 2);
        assert!(search(&db, FIRST.by(ScorerKind::OpenPronounce), "think", 10).unwrap().words.is_empty(), "the other engine scored nothing");
        let german = Scoring::new(Language::German, ScorerKind::Pronunciada);
        assert!(search(&db, german, "think", 10).unwrap().is_empty(), "and nothing of it is German");
    }

    #[test]
    fn a_phrase_is_found_in_the_sentences_that_hold_it_the_newest_first() {
        let mut db = Db::open_in_memory().unwrap();
        let first = clip(&mut db, 1_000, &["The method is thorough.", "Methods think, I think."]);
        let second = clip(&mut db, 2_000, &["I think the rethink went through."]);

        let found = search(&db, FIRST, "i think", 10).unwrap();
        assert!(found.words.is_empty(), "a phrase is no word");
        let sentences: Vec<(i64, usize, &str)> =
            found.sentences.iter().map(|sentence| (sentence.clip_id, sentence.segment, sentence.text.as_str())).collect();
        assert_eq!(sentences, [(second, 0, "I think the rethink went through."), (first, 1, "Methods think, I think.")]);
        assert_eq!((found.sentences[1].start_ms, found.sentences[1].end_ms), (2_000, 3_800));
        assert_eq!(found.sentences[0].bundle_id.as_deref(), Some("com.microsoft.VSCode"));

        assert_eq!(search(&db, FIRST, "think", 1).unwrap().sentences.len(), 1);
        assert!(search(&db, FIRST, "nothing of the kind", 10).unwrap().is_empty());
        assert!(search(&db, FIRST, "   ", 10).unwrap().is_empty());
    }

    #[test]
    fn what_is_typed_is_looked_for_as_it_stands() {
        let mut db = Db::open_in_memory().unwrap();
        clip(&mut db, 1_000, &["It is 100% done.", "A snake_case name."]);
        assert_eq!(search(&db, FIRST, "100%", 10).unwrap().sentences.len(), 1);
        assert_eq!(search(&db, FIRST, "%", 10).unwrap().sentences.len(), 1, "a percent sign, not anything");
        assert_eq!(search(&db, FIRST, "e_c", 10).unwrap().sentences.len(), 1);
        assert!(search(&db, FIRST, "s_a", 10).unwrap().sentences.is_empty(), "an underscore is not any letter");
    }
}
