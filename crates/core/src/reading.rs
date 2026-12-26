//! A reading: a text on the Practice page, followed by the engine while it is read aloud.
//!
//! The text is cut into sentences ([`sentences`]) and read one sentence at a time. The
//! engine is told the sentence and handed what is said as it comes
//! ([`crate::engine::Follower`]); it tells each word once the word has been said well, and
//! at the end of the sentence it scores the whole of it as it scores any recording. A
//! sentence that was read is kept as a stretch of a practice session is
//! ([`crate::session::keep_read`]): a clip, the text in the transcript's place, the
//! scores. So the page reads a reading back as it reads back anything said into it, and
//! none of it counts as speech.
//!
//! What decides here, and so in no UI: where a sentence ends, which of what was heard is
//! its sound, and when a sentence was not read at all.

use std::ops::Range;

use serde::Serialize;

use crate::audio::{CLIP_RATE, ms_to_samples, samples_to_ms};
use crate::engine::{Follower, Scored};
use crate::{Error, Language, Result};

/// What is said is handed to the engine this much at a time: it hears the sentence again
/// at each, so less would be work for nothing, and more would tell a word later.
const BLOCK_MS: u32 = 100;
/// Before anyone speaks, this much of the room is kept: the first sound of a sentence is
/// said before it can be told from the room.
const LEAD_MS: u32 = 500;
/// A reader at the end of a sentence pauses at least this long, when its last word did not
/// come out well enough to be told at once. Short, so that the page is with the reader
/// when they begin the next sentence: it counts only once the sentence has been heard for
/// as long as saying it takes, with all but its last word told.
const END_PAUSE_MS: u32 = 350;
/// Where the last words did not come out well either, a longer pause ends a sentence that
/// has been heard for as long as saying it takes at its fastest: a reader who stops to
/// think in the middle of one is rarely quiet this long.
const LONG_PAUSE_MS: u32 = 1_500;
const LEAST_WORD_MS: u32 = 250;
/// A sentence was read when at least one word in this many was told as said well while it
/// was read. With fewer, what was said was something else, or so far from the sentence
/// that marking every word of it weak would teach nothing: it is read again.
const TOLD_ONE_IN: usize = 3;
/// The sound kept after a sentence's last word: the word's own tail.
const TAIL_MS: u32 = 250;
/// A sentence is given up, or ended wherever the reader is, once this long has been heard
/// of it: someone reading on without a pause, or speaking of something else.
const LEAST_BUDGET_MS: u32 = 6_000;
const BUDGET_PER_WORD_MS: u32 = 1_200;
const BUDGET_SLACK_MS: u32 = 3_000;
/// The engine is told this many words of what comes after a sentence: one of them said
/// well is a reader who has gone on.
const AHEAD_WORDS: usize = 4;
/// What is left after a sentence's last word is the next sentence's beginning when it is
/// at least this long.
const CARRIED_MS: u32 = 200;

/// A sentence longer than this is cut where it pauses: the engine tells a mistake only at
/// the end, and a reader should not wait half a minute for it.
const LONG_WORDS: usize = 30;
const LEAST_PART_WORDS: usize = 6;
/// The most that is read in one go. What a person pastes may be a book.
pub const MOST_SENTENCES: usize = 120;

/// Titles that end in a full stop without ending a sentence.
const TITLES: [&str; 8] = ["mr", "mrs", "ms", "dr", "st", "vs", "prof", "no"];

/// A text as it is read: its sentences, in order, without what is not for reading (the
/// marks of a list or a heading, emphasis, a line broken in the middle of a sentence).
/// What a person pastes comes from anywhere, an assistant's answer among them.
pub fn sentences(text: &str) -> Vec<String> {
    let mut plain = String::new();
    for line in text.lines() {
        let line = line.trim().trim_start_matches(['#', '>', '•', '–', '—']).trim_start();
        let line = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")).unwrap_or(line);
        // "1. " and "2) " at the start of a line number a list.
        let digits = line.chars().take_while(char::is_ascii_digit).count();
        let line = match &line[digits..] {
            rest if digits > 0 && (rest.starts_with(". ") || rest.starts_with(") ")) => &rest[2..],
            _ => line,
        };
        if line.is_empty() {
            continue;
        }
        if !plain.is_empty() {
            plain.push(' ');
        }
        plain.extend(line.chars().filter(|c| !matches!(c, '*' | '`' | '_')));
    }
    let plain: String = plain.split_whitespace().collect::<Vec<_>>().join(" ");

    let mut out = Vec::new();
    let mut start = 0;
    let chars: Vec<(usize, char)> = plain.char_indices().collect();
    for (index, &(at, c)) in chars.iter().enumerate() {
        if !matches!(c, '.' | '!' | '?' | '…') {
            continue;
        }
        // What closes with the sentence stays with it: a quotation mark, a bracket.
        let mut end = index + 1;
        while chars.get(end).is_some_and(|(_, c)| matches!(c, '"' | '\'' | '”' | '’' | '»' | ')' | ']')) {
            end += 1;
        }
        let next = chars.get(end).map(|(_, c)| *c);
        let after = chars.get(end + 1).map(|(_, c)| *c);
        let ends = match (next, after) {
            (None, _) => true,
            (Some(' '), Some(after)) => !after.is_lowercase(),
            _ => false,
        };
        let before = plain[start..at].rsplit(|c: char| !c.is_alphanumeric()).next().unwrap_or("");
        let short = c == '.' && (before.chars().count() == 1 && before.chars().all(char::is_uppercase) || TITLES.contains(&before.to_lowercase().as_str()));
        if ends && !short {
            let until = chars.get(end).map_or(plain.len(), |(at, _)| *at);
            out.push(plain[start..until].trim().to_owned());
            start = until;
        }
    }
    out.push(plain[start..].trim().to_owned());
    out.into_iter()
        .filter(|sentence| sentence.chars().any(char::is_alphabetic))
        .flat_map(|sentence| parts(&sentence))
        .take(MOST_SENTENCES)
        .collect()
}

/// A long sentence as the parts it is read in: cut at the pause nearest its middle, and
/// each part again while it is long.
fn parts(sentence: &str) -> Vec<String> {
    let words = sentence.split_whitespace().count();
    if words <= LONG_WORDS {
        return vec![sentence.to_owned()];
    }
    let pauses = sentence.char_indices().filter(|(at, c)| matches!(c, ',' | ';' | ':') && sentence[at + c.len_utf8()..].starts_with(' '));
    let best = pauses
        .map(|(at, c)| (at + c.len_utf8(), sentence[..at].split_whitespace().count()))
        .filter(|(_, before)| *before >= LEAST_PART_WORDS && words - before >= LEAST_PART_WORDS)
        .min_by_key(|(_, before)| before.abs_diff(words / 2));
    match best {
        Some((at, _)) => parts(sentence[..at].trim()).into_iter().chain(parts(sentence[at..].trim())).collect(),
        None => vec![sentence.to_owned()],
    }
}

/// What the room sounds like to the one who listens for pauses: whether speech has been
/// heard since they began to listen, and how long it has been quiet since.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ear {
    pub speaking: bool,
    pub quiet_ms: u32,
}

/// What came of handing a reading what was just said.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    /// Words of the sentence being read have been said well: all of them so far, as where
    /// each is in the sentence's text, in bytes.
    Said { sentence: usize, said: Vec<Range<usize>> },
    /// The reader has come to the end of the sentence, and is taken to be on the next one
    /// from now. What the engine makes of the sentence follows, with the next thing
    /// handed over ([`Step::Read`], or [`Step::Missed`] if it was not the sentence after
    /// all): scoring it takes a moment, and a page should not wait for that to move on.
    Ending { sentence: usize },
    /// A sentence was read to its end.
    Read(Box<Read>),
    /// What was heard was not the sentence, or could not be judged (`unclear`: the engine's
    /// own words for what was wrong with the recording, "too_noisy"): none of it is kept.
    /// The sentence is still the one to read, unless it was missed before: then the next
    /// one is (`next`), so that no sentence the engine cannot follow holds a reader for
    /// good. Whoever listens for pauses listens afresh.
    Missed { sentence: usize, unclear: Option<String>, next: usize },
    /// The last sentence was read.
    Over,
}

/// A sentence that was read: its sound, and what the engine made of it.
#[derive(Debug, Clone, PartialEq)]
pub struct Read {
    pub sentence: usize,
    pub text: String,
    /// The sound of it, 16 kHz, from a little before its first word to a little after its
    /// last. The times in `scored` are from its start.
    pub pcm: Vec<f32>,
    pub scored: Scored,
    /// How much has been heard since its first sample, in samples: when it began, counted
    /// back from now.
    pub behind: usize,
    /// How many of its words were told while it was read, and what ended it: for a log.
    pub told: usize,
    pub ended: Ended,
}

/// What ended a sentence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Ended {
    /// Its last word was told.
    LastWord,
    /// A word of the next sentence was told.
    GoneOn,
    /// A pause, with all but its last word told.
    Pause,
    /// A long pause, once it had been heard for as long as saying it takes.
    LongPause,
    /// It had been heard for longer than any reading of it would take.
    Budget,
    /// The microphone was closed.
    Stopped,
}

/// Where a reading stands, for a page to draw: plain data.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct Place {
    /// The sentence being read; the number of sentences once all are read.
    pub sentence: usize,
    /// The words of it said well so far, as byte ranges of its text.
    pub said: Vec<(usize, usize)>,
}

/// A text being read, a sentence at a time.
pub struct Reading {
    sentences: Vec<String>,
    language: Language,
    at: usize,
    /// Whether the engine has been told the sentence and is being handed its sound.
    begun: bool,
    /// The room before the sentence's first word, while nobody speaks.
    lead: Vec<f32>,
    /// What has been heard of the sentence.
    pcm: Vec<f32>,
    /// How much of `pcm` the engine has been handed.
    handed: usize,
    /// Where each of the engine's words is in the sentence's text, when it is found there.
    places: Vec<Option<Range<usize>>>,
    said: Vec<bool>,
    /// Whether a word of what comes after the sentence has been said well.
    gone_on: bool,
    /// Whether the sentence was missed once already.
    missed: bool,
    /// What ended the sentence, once it has ended and is still to be scored.
    ending: Option<Ended>,
}

impl Reading {
    /// A reading of `sentences` that begins at the sentence `from`.
    pub fn new(sentences: Vec<String>, language: Language, from: usize) -> Self {
        let at = from.min(sentences.len());
        Self { sentences, language, at, begun: false, lead: Vec::new(), pcm: Vec::new(), handed: 0, places: Vec::new(), said: Vec::new(), gone_on: false, missed: false, ending: None }
    }

    /// The sentence being read, and whether there is one.
    pub fn sentence(&self) -> usize {
        self.at
    }

    pub fn is_over(&self) -> bool {
        self.at >= self.sentences.len()
    }

    /// Takes in what was just said, with what the room sounds like after it.
    pub fn feed(&mut self, follower: &mut dyn Follower, heard: &[f32], ear: Ear) -> Result<Vec<Step>> {
        let mut steps = Vec::new();
        if self.is_over() {
            return Ok(steps);
        }
        // A sentence that ended with what was handed over last is scored now, before
        // anything of the next one is taken in.
        if let Some(ended) = self.ending.take() {
            self.end(follower, ended, &mut steps)?;
            // What the room sounded like was said of the sentence that ended: whether
            // anyone is speaking the next one is known with what is handed over next.
            if !self.is_over() {
                if self.begun {
                    self.pcm.extend_from_slice(heard);
                    self.hand(follower, false, &mut steps)?;
                } else {
                    self.lead.extend_from_slice(heard);
                }
            }
            return Ok(steps);
        }
        if !self.begun {
            self.lead.extend_from_slice(heard);
            let most = ms_to_samples(LEAD_MS);
            if !ear.speaking {
                let over = self.lead.len().saturating_sub(most);
                self.lead.drain(..over);
                return Ok(steps);
            }
            let lead = std::mem::take(&mut self.lead);
            self.begin(follower, &lead)?;
        } else {
            self.pcm.extend_from_slice(heard);
        }
        self.hand(follower, false, &mut steps)?;
        if let Some(ended) = self.ends(ear) {
            self.ending = Some(ended);
            steps.push(Step::Ending { sentence: self.at });
        }
        Ok(steps)
    }

    /// The microphone is closed: a sentence of which something was said well is ended where
    /// the reader stopped, and one that was only begun is let go.
    pub fn stop(&mut self, follower: &mut dyn Follower) -> Result<Vec<Step>> {
        let mut steps = Vec::new();
        if self.begun && !self.is_over() {
            self.hand(follower, true, &mut steps)?;
            let ended = self.ending.take();
            if ended.is_some() || self.said.iter().any(|said| *said) {
                self.end(follower, ended.unwrap_or(Ended::Stopped), &mut steps)?;
            } else {
                self.reset();
            }
        }
        Ok(steps)
    }

    fn begin(&mut self, follower: &mut dyn Follower, first: &[f32]) -> Result<()> {
        let text = &self.sentences[self.at];
        // The first words of the next sentence, as they are written.
        let ahead = self.sentences.get(self.at + 1).map_or("", |next| {
            let end = crate::session::written(next).get(AHEAD_WORDS - 1).map_or(next.len(), |((at, long), _)| at + long);
            &next[..end]
        });
        let words = follower.follow(text, ahead, self.language)?;
        self.places = places(text, &words);
        self.said = vec![false; words.len()];
        self.pcm = first.to_vec();
        self.handed = 0;
        self.begun = true;
        Ok(())
    }

    /// The sentence was not read, or not so that it could be judged: it is read again, and
    /// passed over when that was so before.
    fn miss(&mut self, unclear: Option<String>, steps: &mut Vec<Step>) {
        let sentence = self.at;
        if self.missed {
            self.at += 1;
        }
        self.missed = !self.missed;
        steps.push(Step::Missed { sentence, unclear, next: self.at });
        self.reset();
        if self.is_over() {
            steps.push(Step::Over);
        }
    }

    fn reset(&mut self) {
        self.begun = false;
        self.lead.clear();
        self.pcm.clear();
        self.handed = 0;
        self.said.clear();
        self.places.clear();
        self.gone_on = false;
        self.ending = None;
    }

    /// Hands the engine what it has not heard yet, a block at a time; `all`: the rest too.
    fn hand(&mut self, follower: &mut dyn Follower, all: bool, steps: &mut Vec<Step>) -> Result<()> {
        let waiting = self.pcm.len() - self.handed;
        if waiting == 0 || (!all && waiting < ms_to_samples(BLOCK_MS)) {
            return Ok(());
        }
        let said = follower.hear(&self.pcm[self.handed..])?;
        self.handed = self.pcm.len();
        // A word once told stays told, whatever the engine says of it later.
        let mut news = false;
        for (index, now) in said.iter().enumerate().take(self.said.len()) {
            news |= *now && !self.said[index];
            self.said[index] |= *now;
        }
        self.gone_on |= said.iter().skip(self.said.len()).any(|now| *now);
        if news {
            let said = self.said.iter().zip(&self.places).filter(|(said, _)| **said).filter_map(|(_, place)| place.clone()).collect();
            steps.push(Step::Said { sentence: self.at, said });
        }
        Ok(())
    }

    fn ends(&self, ear: Ear) -> Option<Ended> {
        let count = self.said.len();
        let last = self.said.last().copied().unwrap_or(false);
        // All but the last word said well, and a pause: the last was said too, less well.
        let near = count < 2 || self.said[count - 2];
        let heard = samples_to_ms(self.pcm.len());
        let whole = heard >= i64::from(LEAST_WORD_MS * count as u32);
        let budget = (BUDGET_PER_WORD_MS * count as u32 + BUDGET_SLACK_MS).max(LEAST_BUDGET_MS);
        let paused = |ms: u32| ear.speaking && ear.quiet_ms >= ms;
        if last {
            Some(Ended::LastWord)
        } else if self.gone_on {
            Some(Ended::GoneOn)
        } else if near && whole && paused(END_PAUSE_MS) {
            Some(Ended::Pause)
        } else if whole && paused(LONG_PAUSE_MS) {
            Some(Ended::LongPause)
        } else if heard >= i64::from(budget) {
            Some(Ended::Budget)
        } else {
            None
        }
    }

    fn end(&mut self, follower: &mut dyn Follower, ended: Ended, steps: &mut Vec<Step>) -> Result<()> {
        self.hand(follower, true, steps)?;
        let told = self.said.iter().filter(|said| **said).count();
        if told * TOLD_ONE_IN < self.said.len().max(1) {
            // The engine is not asked what it made of it: the next sentence it is told
            // takes this one's place.
            self.miss(None, steps);
            return Ok(());
        }
        let scored = match follower.followed() {
            Ok(scored) => Some(scored),
            // The engine could make nothing of what it was handed.
            Err(Error::Engine(_)) => None,
            Err(err) => return Err(err),
        };
        // A recording the engine would not judge anything from: it says what is wrong with it.
        let poor = scored.as_ref().and_then(|scored| scored.audio.as_ref()).filter(|audio| audio.retry_recommended);
        let unclear = poor.map(|audio| if audio.issues.is_empty() { "poor recording".to_owned() } else { audio.issues.join(", ") });
        let judged = scored.filter(|scored| !scored.audio.as_ref().is_some_and(|audio| audio.retry_recommended)).map(|mut scored| {
            scored.words.truncate(self.said.len());
            scored
        });
        let found = judged.as_ref().and_then(|scored| scored.words.iter().rfind(|word| !word.omitted).map(|word| word.end));
        let (Some(scored), Some(last_end)) = (judged, found) else {
            self.miss(unclear, steps);
            return Ok(());
        };
        let behind = self.pcm.len();
        let cut = (((last_end * f64::from(CLIP_RATE)) as usize) + ms_to_samples(TAIL_MS)).min(behind);
        let rest = self.pcm.split_off(cut);
        let pcm = std::mem::take(&mut self.pcm);
        steps.push(Step::Read(Box::new(Read { sentence: self.at, text: self.sentences[self.at].clone(), pcm, scored, behind, told, ended })));
        self.at += 1;
        self.missed = false;
        self.reset();
        if self.is_over() {
            steps.push(Step::Over);
        } else if rest.len() >= ms_to_samples(CARRIED_MS) {
            // Read on without a pause: what came after the last word is the next sentence.
            self.begin(follower, &rest)?;
            self.hand(follower, true, steps)?;
        } else {
            self.lead = rest;
        }
        Ok(())
    }
}

/// Where each of the engine's `words` is in `text`. The two run in step; where the engine
/// cut the text otherwise than it is written (a number read out), a word is looked for a
/// few written words on, and one that is not found has no place.
fn places(text: &str, words: &[String]) -> Vec<Option<Range<usize>>> {
    let written = crate::session::written(text);
    let mut next = 0;
    words
        .iter()
        .map(|word| {
            let key = crate::nightly::word_key(word);
            let found = (next..written.len().min(next + 4)).find(|&index| written[index].1 == key)?;
            next = found + 1;
            let (at, long) = written[found].0;
            Some(at..at + long)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::ScoredWord;

    const RATE: usize = CLIP_RATE as usize;

    /// An engine that hears a word for every `per_word` seconds of sound it is handed,
    /// those ahead after the sentence's own, tells each but those of `weak`, and at the
    /// end gives every word of the sentence that it heard its time.
    struct Fake {
        per_word: f64,
        weak: Vec<&'static str>,
        words: Vec<String>,
        own: usize,
        heard: usize,
        log: Vec<String>,
    }

    impl Fake {
        fn new(per_word: f64, weak: &[&'static str]) -> Self {
            Self { per_word, weak: weak.to_vec(), words: Vec::new(), own: 0, heard: 0, log: Vec::new() }
        }

        fn reached(&self) -> usize {
            ((self.heard as f64 / RATE as f64 / self.per_word) as usize).min(self.words.len())
        }
    }

    impl Follower for Fake {
        fn follow(&mut self, text: &str, ahead: &str, _language: Language) -> Result<Vec<String>> {
            self.log.push(if ahead.is_empty() { format!("follow {text}") } else { format!("follow {text} | {ahead}") });
            let keys = |text: &str| -> Vec<String> { crate::session::written(text).into_iter().map(|(_, key)| key).collect() };
            self.words = keys(text);
            self.own = self.words.len();
            self.words.extend(keys(ahead));
            self.heard = 0;
            Ok(self.words[..self.own].to_vec())
        }

        fn hear(&mut self, pcm: &[f32]) -> Result<Vec<bool>> {
            self.heard += pcm.len();
            let reached = self.reached();
            Ok(self.words.iter().enumerate().map(|(index, word)| index < reached && !self.weak.contains(&word.as_str())).collect())
        }

        fn followed(&mut self) -> Result<Scored> {
            self.log.push(format!("followed after {} ms", self.heard * 1000 / RATE));
            let reached = self.reached();
            if reached == 0 {
                return Err(Error::Engine("nothing was heard of the reading".into()));
            }
            let words = self.words[..self.own]
                .iter()
                .enumerate()
                .map(|(index, word)| ScoredWord {
                    text: word.clone(),
                    prob: if self.weak.contains(&word.as_str()) { 0.2 } else { 0.9 },
                    strict: None,
                    start: index as f64 * self.per_word,
                    end: (index + 1) as f64 * self.per_word,
                    omitted: index >= reached,
                    stress_prob: None,
                    phones: Vec::new(),
                    syllables: Vec::new(),
                })
                .collect();
            Ok(Scored { engine: "fake".into(), rating: Some(0.8), nativeness: None, words, warnings: Vec::new(), audio: None })
        }
    }

    fn sound(ms: usize) -> Vec<f32> {
        vec![0.1; RATE * ms / 1000]
    }

    const SPEAKING: Ear = Ear { speaking: true, quiet_ms: 0 };
    const ROOM: Ear = Ear { speaking: false, quiet_ms: 0 };

    /// Hands `ms` of sound to the reading in blocks of 100 ms, the room as `ear` hears it.
    /// A sentence that ends is scored at once, as a session has it done: with nothing more
    /// handed over.
    fn say(reading: &mut Reading, fake: &mut Fake, ms: usize, ear: Ear) -> Vec<Step> {
        let mut steps = Vec::new();
        for _ in 0..ms / 100 {
            steps.extend(reading.feed(fake, &sound(100), ear).unwrap());
            if matches!(steps.last(), Some(Step::Ending { .. })) {
                steps.extend(reading.feed(fake, &[], ear).unwrap());
            }
        }
        steps
    }

    fn read(steps: &[Step]) -> Vec<&Read> {
        steps.iter().filter_map(|step| if let Step::Read(read) = step { Some(&**read) } else { None }).collect()
    }

    #[test]
    fn a_text_is_read_a_sentence_at_a_time_without_what_is_not_for_reading() {
        let pasted = "# A title\n\n**The ferry** leaves at nine. It is a _rough_ crossing,\nthey say! \"Is it far?\" asked Dr. Lee.\n\n- First, we wait.\n2. Then we go.\n";
        assert_eq!(
            sentences(pasted),
            ["A title The ferry leaves at nine.", "It is a rough crossing, they say!", "\"Is it far?\" asked Dr. Lee.", "First, we wait.", "Then we go."]
        );
        assert_eq!(sentences("It costs 3.50 today. Ok"), ["It costs 3.50 today.", "Ok"]);
        assert_eq!(sentences("Пришли. Сели. ¿Dónde está? Aquí."), ["Пришли.", "Сели.", "¿Dónde está?", "Aquí."]);
        assert!(sentences(" \n ... \n").is_empty(), "nothing with a letter in it");

        // A sentence of fifty words is read in parts, cut at the pause nearest its middle, and
        // a part that is still long is cut again.
        let long = format!("{}, {}, {}.", ["one"; 10].join(" "), ["two"; 22].join(" "), ["three"; 18].join(" "));
        let cut = sentences(&long);
        assert_eq!(cut.len(), 3);
        assert!(cut[0].ends_with("one,") && cut[1].ends_with("two,") && cut[2].starts_with("three"), "{cut:?}");
        let short = format!("{}, {}.", ["one"; 14].join(" "), ["two"; 14].join(" "));
        assert_eq!(sentences(&short).len(), 1, "a sentence of under thirty words is read whole");
        let many = vec!["Go."; MOST_SENTENCES + 20].join(" ");
        assert_eq!(sentences(&many).len(), MOST_SENTENCES);
    }

    #[test]
    fn words_are_told_as_they_are_said_and_a_sentence_ends_with_its_last_word() {
        let text = vec!["The ferry leaves at nine.".to_owned(), "It is far.".to_owned()];
        let mut reading = Reading::new(text, Language::English, 0);
        let mut fake = Fake::new(0.4, &[]);
        // The room before anyone speaks is not handed to the engine, but for its last half second.
        assert!(say(&mut reading, &mut fake, 3_000, ROOM).is_empty());
        assert!(fake.log.is_empty());

        let steps = say(&mut reading, &mut fake, 1_000, SPEAKING);
        assert_eq!(fake.log, ["follow The ferry leaves at nine. | It is far."], "with the first words of what comes next");
        // 500 ms of the room and a second of speech: three words of 400 ms.
        let Some(Step::Said { sentence: 0, said }) = steps.last() else { panic!("{steps:?}") };
        assert_eq!(said, &[0..3, 4..9, 10..16], "The, ferry, leaves, as places in the text");

        let steps = say(&mut reading, &mut fake, 700, SPEAKING);
        let done = read(&steps);
        assert_eq!(done.len(), 1, "the last word was told: {steps:?}");
        // The page is told that the reader has gone on before the sentence is scored.
        let ending = steps.iter().position(|step| *step == Step::Ending { sentence: 0 }).expect("it is said to have ended");
        assert!(matches!(steps[ending + 1], Step::Read(_)), "{steps:?}");
        assert_eq!((done[0].told, done[0].ended), (5, Ended::LastWord));
        assert_eq!((done[0].sentence, done[0].text.as_str()), (0, "The ferry leaves at nine."));
        // Half a second of the room and five words of 400 ms, of which the last was told as
        // it ended: all that was heard is the sentence's.
        assert_eq!((done[0].pcm.len(), done[0].behind), (RATE * 2, RATE * 2));
        assert_eq!(reading.sentence(), 1);
        assert!(!steps.contains(&Step::Over));
    }

    #[test]
    fn a_weak_last_word_ends_the_sentence_at_the_pause_after_it() {
        let mut reading = Reading::new(vec!["It is far.".to_owned()], Language::English, 0);
        let mut fake = Fake::new(0.4, &["far"]);
        let steps = say(&mut reading, &mut fake, 1_500, SPEAKING);
        assert!(read(&steps).is_empty(), "the last word is not told, and the reader may still be saying it");
        // A pause at a comma is not the end; the pause after a sentence is.
        assert!(read(&say(&mut reading, &mut fake, 300, Ear { speaking: true, quiet_ms: 300 })).is_empty());
        let steps = say(&mut reading, &mut fake, 100, Ear { speaking: true, quiet_ms: 600 });
        let done = read(&steps);
        assert_eq!(done.len(), 1);
        assert_eq!(done[0].scored.words[2].prob, 0.2, "the engine's verdict on the word comes with the sentence");
        assert_eq!((done[0].told, done[0].ended), (2, Ended::Pause));
        assert_eq!(done[0].pcm.len(), RATE * 1_450 / 1000, "to the word's end and its tail");
    }

    #[test]
    fn a_reader_who_has_gone_on_has_finished_the_sentence() {
        let mut reading = Reading::new(vec!["It is far.".to_owned(), "Go on now.".to_owned()], Language::English, 0);
        // The last word is weak and the reader does not pause: the first word of the next
        // sentence, said well, ends this one.
        let mut fake = Fake::new(0.4, &["far"]);
        assert!(read(&say(&mut reading, &mut fake, 1_500, SPEAKING)).is_empty());
        let steps = say(&mut reading, &mut fake, 100, SPEAKING);
        let done = read(&steps);
        assert_eq!(done.len(), 1, "{:?}", fake.log);
        assert_eq!(fake.log, ["follow It is far. | Go on now.", "followed after 1600 ms"]);
        // Its sound ends with its last word; its words are its own, without those ahead.
        assert_eq!((done[0].pcm.len(), done[0].behind), (RATE * 1_450 / 1000, RATE * 1_600 / 1000));
        assert_eq!(done[0].scored.words.len(), 3);
        // The next sentence is read from what came after, and the text is over with it.
        let steps = say(&mut reading, &mut fake, 1_200, SPEAKING);
        assert_eq!(fake.log[2], "follow Go on now.", "nothing comes after the last sentence");
        assert_eq!(read(&steps).len(), 1);
        assert_eq!(steps.last(), Some(&Step::Over));
        assert!(reading.is_over() && say(&mut reading, &mut fake, 1_000, SPEAKING).is_empty());
    }

    #[test]
    fn a_sentence_heard_for_longer_than_any_reading_of_it_ends_where_the_reader_is() {
        // The last sentence, its last word weak, and no pause after it: it ends when it has
        // been heard for as long as any reading of it would take.
        let mut reading = Reading::new(vec!["It is far.".to_owned()], Language::English, 0);
        let mut fake = Fake::new(0.4, &["far"]);
        let steps = say(&mut reading, &mut fake, 6_600, SPEAKING);
        let done = read(&steps);
        assert_eq!(done.len(), 1, "{:?}", fake.log);
        assert_eq!((done[0].pcm.len(), done[0].behind), (RATE * 1_450 / 1000, RATE * 6_600 / 1000));
        assert_eq!(steps.last(), Some(&Step::Over));
    }

    #[test]
    fn something_else_said_is_not_kept_and_the_sentence_is_still_to_read() {
        let mut reading = Reading::new(vec!["It is far.".to_owned()], Language::English, 0);
        // An engine that hears none of the sentence in what is said.
        let mut fake = Fake::new(1_000.0, &[]);
        let steps = say(&mut reading, &mut fake, 6_600, SPEAKING);
        assert_eq!(steps, [Step::Ending { sentence: 0 }, Step::Missed { sentence: 0, unclear: None, next: 0 }]);
        assert_eq!(reading.sentence(), 0);
        // And then it is read.
        let mut fake = Fake::new(0.4, &[]);
        let steps = say(&mut reading, &mut fake, 1_300, SPEAKING);
        assert_eq!(read(&steps).len(), 1);
    }

    #[test]
    fn a_sentence_of_which_few_words_were_told_was_not_read() {
        // Something else was said for as long as a reading takes: one word in five seemed
        // to be there. Nothing is kept, and the engine is not asked for its verdict.
        let mut reading = Reading::new(vec!["The ferry leaves at nine.".to_owned()], Language::English, 0);
        let mut fake = Fake::new(0.4, &["ferry", "leaves", "at", "nine"]);
        let steps = say(&mut reading, &mut fake, 9_000, SPEAKING);
        assert_eq!(steps.last(), Some(&Step::Missed { sentence: 0, unclear: None, next: 0 }), "{steps:?}");
        assert_eq!(fake.log, ["follow The ferry leaves at nine."]);
        assert_eq!(reading.sentence(), 0);
        // Missed a second time, it is passed over: an engine that cannot follow a sentence
        // does not hold the reader at it for good.
        let steps = say(&mut reading, &mut fake, 9_000, SPEAKING);
        assert_eq!(steps[steps.len() - 2..], [Step::Missed { sentence: 0, unclear: None, next: 1 }, Step::Over]);
        assert!(reading.is_over());

        // A poor reading, of which two words in five were told, ends at a long pause: the
        // reader was heard for as long as the sentence takes, and has stopped.
        let mut reading = Reading::new(vec!["The ferry leaves at nine.".to_owned()], Language::English, 0);
        let mut fake = Fake::new(0.4, &["leaves", "at", "nine"]);
        assert!(read(&say(&mut reading, &mut fake, 2_000, SPEAKING)).is_empty());
        assert!(read(&say(&mut reading, &mut fake, 600, Ear { speaking: true, quiet_ms: 700 })).is_empty(), "not at the pause a sentence ends in");
        let steps = say(&mut reading, &mut fake, 100, Ear { speaking: true, quiet_ms: 1_500 });
        assert_eq!(read(&steps).len(), 1, "{steps:?}");
        // The same pause a second into the sentence is the reader thinking.
        let mut reading = Reading::new(vec!["The ferry leaves at nine.".to_owned()], Language::English, 0);
        let mut fake = Fake::new(0.4, &["leaves", "at", "nine"]);
        assert!(read(&say(&mut reading, &mut fake, 1_000, Ear { speaking: true, quiet_ms: 1_500 })).is_empty());
    }

    #[test]
    fn closing_the_microphone_ends_a_sentence_that_was_being_read_and_lets_one_go_that_was_not() {
        let mut reading = Reading::new(vec!["The ferry leaves at nine.".to_owned()], Language::English, 0);
        let mut fake = Fake::new(0.4, &[]);
        say(&mut reading, &mut fake, 1_000, SPEAKING);
        let steps = reading.stop(&mut fake).unwrap();
        let done = read(&steps);
        assert_eq!(done.len(), 1, "two of its words were said: {steps:?}");
        assert_eq!(done[0].scored.words.iter().filter(|word| word.omitted).count(), 3);

        let mut reading = Reading::new(vec!["The ferry leaves at nine.".to_owned()], Language::English, 0);
        let mut fake = Fake::new(0.4, &[]);
        say(&mut reading, &mut fake, 300, SPEAKING);
        assert!(reading.stop(&mut fake).unwrap().is_empty(), "a cough is no reading");
        assert_eq!(reading.sentence(), 0);
        assert!(Reading::new(Vec::new(), Language::English, 0).is_over());
    }

    #[test]
    fn a_word_the_engine_cut_otherwise_than_it_is_written_has_no_place() {
        let words: Vec<String> = ["it", "costs", "three", "fifty", "today"].iter().map(|word| (*word).to_owned()).collect();
        let found = places("It costs 3.50 today.", &words);
        assert_eq!(found, [Some(0..2), Some(3..8), None, None, Some(14..19)]);
    }
}
