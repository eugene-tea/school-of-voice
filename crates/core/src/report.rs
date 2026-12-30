//! The report: a day's scored words turned into a short list of what to work on.
//!
//! A day of dictation is thousands of words, and a scoring engine marks some of every
//! speaker's words down by chance. Listing every low score would bury the few things worth
//! fixing. So the report sorts by evidence, into four levels:
//!
//! 1. **Every time.** A sound that comes out weak most of the times it is said, and words
//!    that came out weak three times or more, most of the times they were said. One habit
//!    fixed here is heard all day.
//! 2. **Often.** The same, on less evidence or less often.
//! 3. **Sometimes.** Weak at least twice.
//! 4. **Once.** Weak a single time: as likely the engine's doubt as the speaker's.
//!
//! The level to work on is the lowest that has anything in it; the rest waits. A word takes
//! the level of the sound that troubles it, when that sound is a habit of its own: "think"
//! said once badly belongs to the th habit, not to chance.
//!
//! The evidence is the week up to the day; the report is of one day, and lists the words
//! that came out weak on that day.
//!
//! What a mistake *is* comes from the engine, which answers two questions with one half as
//! the bar its authors set: the probability that a listener would accept a word or a sound,
//! and, for a consonant, the probability that it came out as itself and not as the sound
//! nearest to it. The first lets a near twin pass ("sink" for "think" scores 0.89); the
//! second does not (0.03). A word is weak when either says so. Which sound was said instead
//! is not asked of that engine: its authors measured that guess and found it right half the
//! time.
//!
//! The second engine has no second question. It names the sound its recogniser heard in
//! place of one it would not accept, and a word with such a sound is weak in the same way.
//! Its recogniser mishears about one sound in ten of a native reading, by its authors'
//! count, so what it heard is shown as the engine's hearing and never as a fact.

use std::collections::{BTreeMap, HashMap};

use serde::Serialize;

use crate::db::{StoredPhone, WordRow};
use crate::engine::{ScorerKind, Weakness};
use crate::scale::Manner;
use crate::{Db, Language, Result, Scoring, Settings, UnixMillis};

/// The engine's bar: below it a listener would probably not accept the word or the sound.
pub const ACCEPT: f64 = 0.5;
/// A word the transcriber gave less than this is not counted: it may be another word.
const MIN_HEARD: f64 = 0.6;
/// A sound is judged as a habit only when it was said this often.
const MIN_SOUND_SAID: u32 = 10;
/// Share of the times weak, at the low end of what the count supports, for each level.
const EVERY_TIME: f64 = 0.5;
const OFTEN: f64 = 0.3;
const SOMETIMES: f64 = 0.15;
/// How far back the evidence goes: a week, however much longer a person keeps things. The
/// levels are counts over a week, and a habit dropped two weeks ago is not a habit.
const WINDOW_DAYS: i64 = 7;
/// The key of word stress among the sounds.
pub const STRESS: &str = "stress";

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Report {
    /// The day the report is of.
    pub date: String,
    /// The language of the speech it is about.
    pub language: Language,
    /// The engine whose scores it is made of.
    pub engine: ScorerKind,
    /// Clips of that day with scored words.
    pub clips: usize,
    /// Words of that day that count, and how many of them a listener would accept.
    pub words: usize,
    pub accepted: usize,
    /// The level to work on now: the lowest that has a word in it.
    pub level: Option<u8>,
    /// The weak words put forward ([`Focus`]): the ones to work on first
    /// ([`most_to_work_on`]) lead, set out among themselves by how seldom they came out
    /// right; the rest follow in the order of what they cost.
    pub focus: Vec<FocusWord>,
    /// The sounds that are habits, the strongest habit first.
    pub sounds: Vec<SoundHabit>,
}

impl Report {
    /// The share of the day's words a listener would accept.
    pub fn overall(&self) -> Option<f64> {
        (self.words > 0).then(|| self.accepted as f64 / self.words as f64)
    }

    /// The day's weak words that are put forward: the first [`TOP_WORDS`] of them.
    pub fn top(&self) -> &[FocusWord] {
        &self.focus[..self.focus.len().min(TOP_WORDS)]
    }
}

/// How many of a day's weak words a report puts forward: enough to work through, in one
/// list of one length.
pub const TOP_WORDS: usize = 20;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SoundHabit {
    /// The engine's symbol, or [`STRESS`].
    pub ipa: String,
    pub level: u8,
    /// Times said in the days of evidence, and times weak.
    pub said: u32,
    pub weak: u32,
    /// The person's own words in which it was weak the most often, the one that came out
    /// right least often first.
    pub words: Vec<HabitWord>,
    /// What an engine that names it heard in its place, and how often, the most often
    /// first; empty for "nothing". The engine's hearing, not a fact.
    pub heard: Vec<(String, u32)>,
}

/// A word a sound that is a habit was weak in, with how the word itself came out over the
/// same days: it can come out right as a word with the sound weak in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HabitWord {
    pub word: String,
    pub said: u32,
    pub weak: u32,
    /// Each of those times, the oldest first ([`crate::history::turns`]).
    pub turns: Vec<bool>,
}

/// What to work on in a word.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub enum Trouble {
    /// One sound: its place among the word's sounds.
    Sound { index: usize, ipa: String },
    /// The stress is on the wrong syllable.
    Stress,
    /// The word as a whole scored low and no single sound did.
    Whole,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FocusWord {
    pub word: String,
    pub level: u8,
    /// Times said in the days of evidence, and times weak.
    pub said: u32,
    pub weak: u32,
    /// The same on the day of the report.
    pub said_today: u32,
    pub weak_today: u32,
    /// The word's sounds, and how many times each was weak.
    pub phones: Vec<String>,
    pub weak_phones: Vec<u32>,
    pub trouble: Trouble,
    /// What an engine that names it heard most often in place of the sound to work on.
    pub heard: Option<String>,
    /// Where it was said on the day of the report, the weak ones first.
    pub occurrences: Vec<Occurrence>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Occurrence {
    pub clip_id: i64,
    pub position: i64,
    pub segment: i64,
    pub start_ms: i64,
    pub end_ms: i64,
    /// Whether the word came out weak, and how far off it was.
    pub weak: Option<Weakness>,
    /// What was off in it then ([`off_in`]); empty where it was right.
    pub off: Vec<String>,
    pub score: f64,
    pub bundle_id: Option<String>,
    /// When the clip began.
    pub clip_started_at: UnixMillis,
}

/// The low end of the share `weak / said` that the counts support (the Wilson interval at
/// one standard deviation). Three of three is 0.75, one of one is 0.5, thirty of forty 0.68:
/// a small count cannot claim a habit.
pub fn lower_share(weak: u32, said: u32) -> f64 {
    if said == 0 {
        return 0.0;
    }
    let (n, p) = (f64::from(said), f64::from(weak) / f64::from(said));
    let centre = p + 1.0 / (2.0 * n);
    let spread = (p * (1.0 - p) / n + 1.0 / (4.0 * n * n)).sqrt();
    ((centre - spread) / (1.0 + 1.0 / n)).max(0.0)
}

/// How many of a word's weak times are its own: the times it came out weak, less the
/// times a word said that often comes out weak at the person's usual rate (`usual`, the
/// share of all their counted words that came out weak in the same days). An engine marks
/// some of every speaker's words down by chance, so a word said two hundred times collects
/// weak marks by being said: ranked by the bare count, the commonest words lead the list
/// whatever their own rate, and a word that is nearly always right stands among the worst.
pub fn beyond_usual(weak: u32, said: u32, usual: f64) -> f64 {
    f64::from(weak) - usual.clamp(0.0, 1.0) * f64::from(said)
}

/// The order of the words to work on: the most weak times of its own first
/// ([`beyond_usual`]); of two alike, the one weak more often, then the one said less.
pub fn most_to_work_on(a: (u32, u32), b: (u32, u32), usual: f64) -> std::cmp::Ordering {
    let ((a_weak, a_said), (b_weak, b_said)) = (a, b);
    beyond_usual(b_weak, b_said, usual)
        .total_cmp(&beyond_usual(a_weak, a_said, usual))
        .then(b_weak.cmp(&a_weak))
        .then(a_said.cmp(&b_said))
}

/// The order words are shown in once they are chosen: the one that came out right least
/// often first; of two alike, the one weak more often.
fn worst_first(a: &FocusWord, b: &FocusWord) -> std::cmp::Ordering {
    right_share(a.weak, a.said).total_cmp(&right_share(b.weak, b.said)).then(b.weak.cmp(&a.weak)).then(a.word.cmp(&b.word))
}

/// The same order for the words of a sound.
fn seldom_right(a: &HabitWord, b: &HabitWord) -> std::cmp::Ordering {
    right_share(a.weak, a.said).total_cmp(&right_share(b.weak, b.said)).then(b.weak.cmp(&a.weak))
}

/// The share of the times a word was said that it came out right.
pub fn right_share(weak: u32, said: u32) -> f64 {
    f64::from(said - weak.min(said)) / f64::from(said.max(1))
}

fn level_of_share(share: f64) -> Option<u8> {
    match share {
        s if s >= EVERY_TIME => Some(1),
        s if s >= OFTEN => Some(2),
        s if s >= SOMETIMES => Some(3),
        _ => None,
    }
}

/// What was counted, the most often first.
fn most_often<'a>(counts: &HashMap<&'a str, u32>) -> Vec<(&'a str, u32)> {
    let mut counted: Vec<(&str, u32)> = counts.iter().map(|(what, count)| (*what, *count)).collect();
    counted.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    counted
}

/// Whether a word that counts is something to work on: a listener would not accept it, or
/// one of its consonants came out as another sound.
pub(crate) fn is_weak(row: &WordRow) -> bool {
    weakness(row).is_some()
}

/// The same, with how far off the word was.
pub(crate) fn weakness(row: &WordRow) -> Option<Weakness> {
    Weakness::of(row.score, ACCEPT, came_out_as_another(row))
}

fn came_out_as_another(row: &WordRow) -> bool {
    row.phones.iter().any(|phone| phone.is_another(ACCEPT))
}

/// How a word came out that was said on the Practice page: `None`, it is evidence of nothing;
/// else whether it was weak, and how. One rule for one way of speaking, wherever it is done
/// ([`Manner`]): what is said freely is held to what all speech is, and of what is read every
/// word counts, those of grammar too ("the", "this"), for a sound that came out as another.
/// Of 100 such words read, natives have one or two of those and Russian speakers eight.
pub(crate) fn judged(row: &WordRow, language: Language, settings: &Settings, manner: Manner) -> Option<Option<Weakness>> {
    if !is_evidence(row) || settings.ignores(&row.word) {
        return None;
    }
    let content = language.is_content(&row.word);
    match manner {
        Manner::Talking => content.then(|| weakness(row)),
        Manner::Aloud => Some(Weakness::aloud(row.score, ACCEPT, came_out_as_another(row), content)),
    }
}

/// What made a word of these sounds and this stress weak, when it was so by `how`: the symbols of its sounds, the one furthest
/// off first. Of a word that came across, the sounds that came out as another, which is what
/// made it weak; of one that did not, every weak sound ([`StoredPhone::is_weak`]), or else
/// the stress ([`STRESS`]). Empty where no part of it stands out from the rest.
pub fn off_in(phones: &[StoredPhone], stress: Option<f64>, how: Weakness) -> Vec<String> {
    let off = |phone: &StoredPhone| match how {
        Weakness::Word => phone.is_weak(ACCEPT),
        Weakness::Accent => phone.is_another(ACCEPT),
    };
    let level = |phone: &StoredPhone| phone.distinct.map_or(phone.prob, |distinct| distinct.min(phone.prob));
    let mut sounds: Vec<&StoredPhone> = phones.iter().filter(|phone| off(phone)).collect();
    sounds.sort_by(|a, b| level(a).total_cmp(&level(b)));
    if sounds.is_empty() && stress.is_some_and(|stress| stress < ACCEPT) {
        return vec![STRESS.to_owned()];
    }
    sounds.into_iter().map(|phone| phone.ipa.clone()).collect()
}

/// Whether a scored word is evidence of anything: it was said, the transcriber was sure of
/// it, the engine knew it, it is a word of content (not a number, a grammar word or a
/// contraction of one), and the person has not asked for it to be left out.
pub(crate) fn counts(row: &WordRow, language: Language, settings: &Settings) -> bool {
    is_evidence(row) && language.is_content(&row.word) && !settings.ignores(&row.word)
}

/// Whether a scored word was surely this word, said: not left out by the engine, known to
/// it, with its sounds, and heard by the transcriber as this word and no other.
fn is_evidence(row: &WordRow) -> bool {
    !row.omitted && row.in_dictionary && row.heard.is_some_and(|heard| heard >= MIN_HEARD) && !row.phones.is_empty()
}

/// The first day of the evidence for a report of `date`.
pub fn window_start(date: &str) -> String {
    chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d")
        .map(|day| (day - chrono::Duration::days(WINDOW_DAYS - 1)).format("%Y-%m-%d").to_string())
        .unwrap_or_else(|_| date.to_owned())
}

/// Whose scores of `date` are shown: the chosen engine's when it has scored that day; else
/// another's that has, of the same language; else the chosen one's, with nothing to show.
pub fn scoring_of(db: &Db, date: &str, chosen: Scoring) -> Result<Scoring> {
    for by in chosen.first() {
        if db.has_scores(by, date)? {
            return Ok(by);
        }
    }
    Ok(chosen)
}

/// The report of `date` from the words scored in the days up to it, in the language
/// practised, by the engine whose scores of that day are shown ([`scoring_of`]).
pub fn load(db: &Db, date: &str, settings: &Settings) -> Result<Report> {
    let by = scoring_of(db, date, settings.scoring())?;
    let rows = db.scored_words(by, &window_start(date), date)?;
    let mut report = build(&rows, date, by, settings);
    count_whole_days(&mut report, &rows, &crate::history::word_days(db, by)?, settings);
    Ok(report)
}

/// The same, with every word that came out weak in the week up to `date` put forward
/// ([`Focus::Week`]): where a person stands, whatever day they look at.
pub fn load_week(db: &Db, date: &str, settings: &Settings) -> Result<Report> {
    let by = scoring_of(db, date, settings.scoring())?;
    let rows = db.scored_words(by, &window_start(date), date)?;
    let mut report = build_with(&rows, date, by, settings, Focus::Week);
    count_whole_days(&mut report, &rows, &crate::history::word_days(db, by)?, settings);
    Ok(report)
}

/// Counts each word of `report` over the whole of its days. The recordings of the oldest
/// day go one by one as each turns a week old, and their words with them: counted from what
/// is still kept, a word had another number here than where the history counts it, and the
/// number moved through the day with nothing said. The history has the day whole. Of a day
/// it has less of, or nothing (it is off, or was cleared), what is kept is what counts.
fn count_whole_days(report: &mut Report, rows: &[WordRow], history: &[crate::history::WordDay], settings: &Settings) {
    let mut days: HashMap<(&str, &str), (u32, u32)> = HashMap::new();
    for row in rows.iter().filter(|row| counts(row, report.language, settings)) {
        let day = days.entry((&row.word, &row.local_date)).or_default();
        day.0 += 1;
        day.1 += u32::from(is_weak(row));
    }
    let first = window_start(&report.date);
    for kept in history.iter().filter(|day| day.date >= first && day.date <= report.date) {
        let day = days.entry((&kept.word, &kept.date)).or_default();
        if kept.said > day.0 {
            *day = (kept.said, kept.weak);
        }
    }
    // By the word, its days in order.
    let mut words: HashMap<&str, BTreeMap<&str, (u32, u32)>> = HashMap::new();
    for ((word, date), day) in days {
        words.entry(word).or_default().insert(date, day);
    }
    let whole = |days: &BTreeMap<&str, (u32, u32)>| days.values().fold((0, 0), |(said, weak), day| (said + day.0, weak + day.1));
    let today = report.date.clone();
    for word in &mut report.focus {
        if let Some(days) = words.get(word.word.as_str()) {
            (word.said, word.weak) = whole(days);
            (word.said_today, word.weak_today) = days.get(today.as_str()).copied().unwrap_or_default();
        }
    }
    for word in report.sounds.iter_mut().flat_map(|sound| &mut sound.words) {
        if let Some(days) = words.get(word.word.as_str()) {
            (word.said, word.weak) = whole(days);
            word.turns = crate::history::turns(days.values().copied());
        }
    }
    let put = report.focus.len().min(TOP_WORDS);
    report.focus[..put].sort_by(worst_first);
    for sound in &mut report.sounds {
        sound.words.sort_by(seldom_right);
    }
}

/// Which of the words of the week of evidence a report puts forward.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    /// The ones that came out weak on the report's day, each with the times of that day:
    /// what a day's own list holds.
    Day,
    /// Every one that came out weak in the week, each with all its times: the list to work
    /// from. It moves a day's worth at a time, and not with the day looked at.
    Week,
}

/// The days any engine has scores of in `language`, the newest first.
pub fn dates(db: &Db, language: Language) -> Result<Vec<String>> {
    let mut dates = Vec::new();
    for by in Scoring::all(language) {
        dates.extend(db.scored_dates(by)?);
    }
    dates.sort_by(|a, b| b.cmp(a));
    dates.dedup();
    Ok(dates)
}

/// The newest day any engine has scores of in `language`, if any.
pub fn latest_date(db: &Db, language: Language) -> Result<Option<String>> {
    Ok(dates(db, language)?.into_iter().next())
}

/// A word as the report shows it, from every time it was said (`said`, not empty). `of_the_day`
/// picks the times that are listed with it, and `sound_level` gives the level of a sound
/// that is a habit of its own.
fn focus_word(
    word: &str,
    said: &[&WordRow],
    of_the_day: impl Fn(&WordRow) -> bool,
    sound_level: &dyn Fn(&str) -> Option<u8>,
) -> Option<FocusWord> {
    let weak_today = said.iter().filter(|row| of_the_day(row) && is_weak(row)).count() as u32;
    let weak = said.iter().filter(|row| is_weak(row)).count() as u32;

    // The word's sounds as it was most often read (a word can have two readings).
    let mut readings: HashMap<Vec<&str>, u32> = HashMap::new();
    for row in said {
        *readings.entry(row.phones.iter().map(|phone| phone.ipa.as_str()).collect()).or_default() += 1;
    }
    let phones = readings.into_iter().max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0)))?.0;
    let mut weak_phones = vec![0u32; phones.len()];
    let mut heard_at: Vec<HashMap<&str, u32>> = vec![HashMap::new(); phones.len()];
    let mut lowest = vec![1.0f64; phones.len()];
    let mut weak_stress = 0;
    for row in said {
        if row.phones.len() == phones.len() && row.phones.iter().zip(&phones).all(|(a, b)| a.ipa == *b) {
            for (index, phone) in row.phones.iter().enumerate() {
                weak_phones[index] += u32::from(phone.is_weak(ACCEPT));
                if let Some(heard) = phone.heard.as_deref().filter(|_| phone.is_weak(ACCEPT)) {
                    *heard_at[index].entry(heard).or_default() += 1;
                }
                lowest[index] = lowest[index].min(phone.prob).min(phone.distinct.unwrap_or(1.0));
            }
        }
        weak_stress += u32::from(row.stress.is_some_and(|stress| stress < ACCEPT));
    }
    let worst = (0..phones.len())
        .filter(|&index| weak_phones[index] > 0)
        .max_by(|&a, &b| weak_phones[a].cmp(&weak_phones[b]).then(lowest[b].total_cmp(&lowest[a])));
    let trouble = match worst {
        Some(index) if weak_phones[index] >= weak_stress => Trouble::Sound { index, ipa: phones[index].to_owned() },
        _ if weak_stress > 0 => Trouble::Stress,
        _ => Trouble::Whole,
    };

    let own = match (weak, lower_share(weak, said.len() as u32)) {
        (3.., share) if share >= EVERY_TIME => 1,
        (2.., share) if share >= OFTEN => 2,
        (2.., _) => 3,
        _ => 4,
    };
    let habit = match &trouble {
        Trouble::Sound { ipa, .. } => sound_level(ipa),
        Trouble::Stress => sound_level(STRESS),
        Trouble::Whole => None,
    };

    let mut occurrences: Vec<Occurrence> = said
        .iter()
        .filter(|row| of_the_day(row))
        .map(|row| Occurrence {
            clip_id: row.clip_id,
            position: row.position,
            segment: row.segment,
            start_ms: row.start_ms,
            end_ms: row.end_ms,
            weak: weakness(row),
            off: weakness(row).map(|how| off_in(&row.phones, row.stress, how)).unwrap_or_default(),
            score: row.score,
            bundle_id: row.bundle_id.clone(),
            clip_started_at: row.clip_started_at,
        })
        .collect();
    // The weak times first, and among them the newest: how the word comes out now is
    // what there is to practise, and a list by day is read as one.
    let said_at = |occurrence: &Occurrence| occurrence.clip_started_at + occurrence.start_ms;
    occurrences.sort_by(|a, b| b.weak.is_some().cmp(&a.weak.is_some()).then(said_at(b).cmp(&said_at(a))).then(a.score.total_cmp(&b.score)));

    Some(FocusWord {
        word: word.to_owned(),
        level: habit.map_or(own, |habit| habit.min(own)),
        said: said.len() as u32,
        weak,
        said_today: occurrences.len() as u32,
        weak_today,
        phones: phones.into_iter().map(str::to_owned).collect(),
        weak_phones,
        heard: match &trouble {
            Trouble::Sound { index, .. } => most_often(&heard_at[*index]).first().map(|(heard, _)| (*heard).to_owned()),
            _ => None,
        },
        trouble,
        occurrences,
    })
}

/// A word looked up, whether or not it is in a day's list: every time it is still kept and
/// was surely this word, as the report and the history count it (a time the transcriber
/// was not sure of is in neither, so the page of a word and its days agree). A word of
/// grammar or one the person leaves out is still found when it is looked up. `None`: it
/// was not said, or is not scored by this engine.
pub fn find_word(db: &Db, word: &str, settings: &Settings) -> Result<Option<FocusWord>> {
    let rows = db.scored_words_of(settings.scoring(), word)?;
    let said: Vec<&WordRow> = rows.iter().filter(|row| is_evidence(row)).collect();
    if said.is_empty() {
        return Ok(None);
    }
    Ok(focus_word(word, &said, |_| true, &|_| None))
}

/// The report of `date` from `rows`: the words `by` scored in the days of evidence.
pub fn build(rows: &[WordRow], date: &str, by: Scoring, settings: &Settings) -> Report {
    build_with(rows, date, by, settings, Focus::Day)
}

/// The report of `date` from `rows`, putting forward the words of `focus`.
pub fn build_with(rows: &[WordRow], date: &str, by: Scoring, settings: &Settings, focus: Focus) -> Report {
    let put_forward = focus;
    let rows: Vec<&WordRow> = rows.iter().filter(|row| counts(row, by.language, settings)).collect();
    let today: Vec<&WordRow> = rows.iter().copied().filter(|row| row.local_date == date).collect();

    // The sounds: how often each was said, how often weak, and in which words.
    #[derive(Default)]
    struct Sound<'a> {
        said: u32,
        weak: u32,
        words: HashMap<&'a str, u32>,
        heard: HashMap<&'a str, u32>,
    }
    let mut sounds: HashMap<&str, Sound> = HashMap::new();
    for row in &rows {
        for phone in &row.phones {
            let sound = sounds.entry(phone.ipa.as_str()).or_default();
            sound.said += 1;
            if phone.is_weak(ACCEPT) {
                sound.weak += 1;
                *sound.words.entry(row.word.as_str()).or_default() += 1;
                if let Some(heard) = &phone.heard {
                    *sound.heard.entry(heard.as_str()).or_default() += 1;
                }
            }
        }
        if let Some(stress) = row.stress {
            let sound = sounds.entry(STRESS).or_default();
            sound.said += 1;
            if stress < ACCEPT {
                sound.weak += 1;
                *sound.words.entry(row.word.as_str()).or_default() += 1;
            }
        }
    }
    let sound_level = |ipa: &str| {
        sounds
            .get(ipa)
            .filter(|sound| sound.said >= MIN_SOUND_SAID)
            .and_then(|sound| level_of_share(lower_share(sound.weak, sound.said)))
    };
    let habit_word = |word: &str| {
        let mut days: BTreeMap<&str, (u32, u32)> = BTreeMap::new();
        for row in rows.iter().filter(|row| row.word == word) {
            let day = days.entry(&row.local_date).or_default();
            day.0 += 1;
            day.1 += u32::from(is_weak(row));
        }
        let (said, weak) = days.values().fold((0, 0), |(said, weak), day| (said + day.0, weak + day.1));
        HabitWord { word: word.to_owned(), said, weak, turns: crate::history::turns(days.into_values()) }
    };
    let mut habits: Vec<SoundHabit> = sounds
        .iter()
        .filter_map(|(ipa, sound)| {
            Some(SoundHabit {
                ipa: (*ipa).to_owned(),
                level: sound_level(ipa)?,
                said: sound.said,
                weak: sound.weak,
                words: {
                    let mut words: Vec<HabitWord> = most_often(&sound.words).into_iter().take(8).map(|(word, _)| habit_word(word)).collect();
                    words.sort_by(seldom_right);
                    words
                },
                heard: most_often(&sound.heard).into_iter().take(3).map(|(heard, count)| (heard.to_owned(), count)).collect(),
            })
        })
        .collect();
    habits.sort_by(|a, b| a.level.cmp(&b.level).then(b.weak.cmp(&a.weak)).then(a.ipa.cmp(&b.ipa)));

    // The words.
    let mut by_word: HashMap<&str, Vec<&WordRow>> = HashMap::new();
    for row in &rows {
        by_word.entry(row.word.as_str()).or_default().push(row);
    }
    let mut focus: Vec<FocusWord> = by_word
        .into_iter()
        .filter_map(|(word, said)| {
            let on = |row: &WordRow| put_forward == Focus::Week || row.local_date == date;
            said.iter().any(|row| on(row) && is_weak(row)).then(|| focus_word(word, &said, on, &sound_level)).flatten()
        })
        .collect();
    // The words with the most weak times of their own first: what costs a person most
    // and is theirs to mend. The usual rate is the week's, over every word that counted.
    // The Summary ranks a stretch's words the same way (`trend::words`).
    let usual = if rows.is_empty() { 0.0 } else { rows.iter().filter(|row| is_weak(row)).count() as f64 / rows.len() as f64 };
    let lowest = |word: &FocusWord| word.occurrences.iter().map(|occurrence| occurrence.score).fold(f64::INFINITY, f64::min);
    focus.sort_by(|a, b| {
        most_to_work_on((a.weak, a.said), (b.weak, b.said), usual)
            .then(lowest(a).total_cmp(&lowest(b)))
            .then(a.word.cmp(&b.word))
    });
    // Which words are put forward is settled by what they cost. Among those, the one that
    // comes out right least often is first: the list is read beside each word's share, and
    // an order that share does not explain reads as no order.
    let put = focus.len().min(TOP_WORDS);
    focus[..put].sort_by(worst_first);

    let mut clips: Vec<i64> = today.iter().map(|row| row.clip_id).collect();
    clips.sort_unstable();
    clips.dedup();
    Report {
        date: date.to_owned(),
        language: by.language,
        engine: by.scorer,
        clips: clips.len(),
        words: today.len(),
        accepted: today.iter().filter(|row| !is_weak(row)).count(),
        level: focus.iter().map(|word| word.level).min(),
        focus,
        sounds: habits,
    }
}

/// A day's speech counted for the history: the words that count, how many of them a
/// listener would accept, and each word with the times it was said and the times weak.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tally {
    pub counted: u32,
    pub accepted: u32,
    pub words: Vec<(String, u32, u32)>,
}

/// Counts the words of `date` among `rows`, said in `language`, the way the report does.
pub fn tally(rows: &[WordRow], date: &str, language: Language, settings: &Settings) -> Tally {
    let mut words: std::collections::BTreeMap<&str, (u32, u32)> = std::collections::BTreeMap::new();
    let mut tally = Tally::default();
    for row in rows.iter().filter(|row| row.local_date == date && counts(row, language, settings)) {
        let weak = is_weak(row);
        tally.counted += 1;
        tally.accepted += u32::from(!weak);
        let word = words.entry(row.word.as_str()).or_default();
        word.0 += 1;
        word.1 += u32::from(weak);
    }
    tally.words = words.into_iter().map(|(word, (said, weak))| (word.to_owned(), said, weak)).collect();
    tally
}

/// Renews what stays of a day after its clips were scored: its averages by sound and its two
/// counts, which name no word, and, while a history is kept, the day of each word that gave
/// trouble or is being practised (`history.rs`). All of it is `by`'s: one engine's, of one
/// language. What was said before the history was cleared is none of it.
pub fn save_day(db: &mut Db, date: &str, by: Scoring, settings: &Settings) -> Result<()> {
    let since = crate::history::said_since(db)?;
    let mut rows = db.scored_words(by, date, date)?;
    rows.retain(|row| row.clip_started_at >= since);

    let mut sounds: HashMap<&str, (f64, i64)> = HashMap::new();
    for row in rows.iter().filter(|row| counts(row, by.language, settings)) {
        for phone in &row.phones {
            let entry = sounds.entry(phone.ipa.as_str()).or_default();
            entry.0 += phone.prob;
            entry.1 += 1;
        }
    }
    let mut averages: Vec<(String, f64, i64)> =
        sounds.into_iter().map(|(ipa, (sum, count))| (ipa.to_owned(), sum / count as f64, count)).collect();
    averages.sort_by(|a, b| a.0.cmp(&b.0));
    db.save_sound_progress(date, by, &averages)?;
    crate::history::record_words(db, date, by, &rows, settings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::StoredPhone;

    const TODAY: &str = "2026-12-07";
    const EARLIER: &str = "2026-12-04";

    /// A word said once: its sounds as `(symbol, probability)`, the word's own score the
    /// lowest of them.
    fn said(date: &str, word: &str, phones: &[(&str, f64)]) -> WordRow {
        WordRow {
            clip_id: 1,
            clip_started_at: 1_000,
            local_date: date.into(),
            bundle_id: Some("com.microsoft.VSCode".into()),
            word: word.into(),
            position: 0,
            segment: 0,
            score: phones.iter().map(|(_, prob)| *prob).fold(1.0, f64::min),
            strict: None,
            start_ms: 100,
            end_ms: 400,
            omitted: false,
            heard: Some(0.95),
            in_dictionary: true,
            stress: None,
            phones: phones
                .iter()
                .map(|(ipa, prob)| StoredPhone {
                    ipa: (*ipa).into(),
                    prob: *prob,
                    start_ms: 100,
                    end_ms: 150,
                    distinct: None,
                    heard: None,
                })
                .collect(),
        }
    }

    fn think(date: &str, th: f64) -> WordRow {
        said(date, "think", &[("θ", th), ("ɪ", 0.9), ("ŋ", 0.9), ("k", 0.9)])
    }

    fn fine(date: &str, word: &str) -> WordRow {
        said(date, word, &[("m", 0.9), ("æ", 0.9), ("n", 0.9)])
    }

    /// A report by the first engine.
    const FIRST: Scoring = Scoring::new(Language::English, ScorerKind::Pronunciada);
    const SECOND: Scoring = Scoring::new(Language::English, ScorerKind::OpenPronounce);
    const GERMAN: Scoring = Scoring::new(Language::German, ScorerKind::Pronunciada);

    fn build(rows: &[WordRow], date: &str, ignore: &[String]) -> Report {
        super::build(rows, date, FIRST, &Settings { ignore_words: ignore.to_vec(), ..Settings::default() })
    }

    fn word<'a>(report: &'a Report, word: &str) -> &'a FocusWord {
        report.focus.iter().find(|w| w.word == word).unwrap_or_else(|| panic!("{word} is not in the report"))
    }

    #[test]
    fn a_small_count_cannot_claim_a_habit() {
        let close = |a: f64, b: f64| (a - b).abs() < 0.005;
        assert!(close(lower_share(3, 3), 0.75));
        assert!(close(lower_share(3, 4), 0.5));
        assert!(close(lower_share(2, 2), 0.667));
        assert!(close(lower_share(1, 1), 0.5));
        assert!(close(lower_share(2, 5), 0.216));
        assert!(close(lower_share(30, 40), 0.676));
        assert_eq!(lower_share(0, 0), 0.0);
        assert!(lower_share(0, 50) < 0.001);
    }

    #[test]
    fn a_days_page_lists_the_words_weak_on_it_by_that_day_alone() {
        use crate::trend::day_words;
        let before = |days: i64| (chrono::NaiveDate::parse_from_str(TODAY, "%Y-%m-%d").unwrap() - chrono::Duration::days(days)).format("%Y-%m-%d").to_string();
        let weak = |date: &str, word: &str| said(date, word, &[("w", 0.9), ("ɛ", 0.2)]);
        let mut rows = Vec::new();
        // Weak once of two on the day, and weak every time earlier in the week.
        rows.push(weak(TODAY, "weather"));
        rows.push(fine(TODAY, "weather"));
        rows.extend((0..3).map(|_| weak(&before(3), "weather")));
        // Weak both times on the day and never before.
        rows.extend((0..2).map(|_| weak(TODAY, "little")));
        rows.extend((0..4).map(|_| fine(&before(2), "little")));
        // Weak in the week and right on the day: not a word of the day's.
        rows.push(weak(&before(1), "figure"));
        rows.push(fine(TODAY, "figure"));
        rows.extend((0..20).map(|_| fine(&before(4), "man")));
        let report = build(&rows, TODAY, &[]);
        let told = |words: &crate::trend::Words| words.words.iter().map(|word| (word.word.clone(), word.said, word.weak)).collect::<Vec<_>>();
        let by_the_day = [("little".to_owned(), 2, 2), ("weather".to_owned(), 2, 1)];

        // With no history kept they are the report's.
        let alone = day_words(TODAY, Some(&report), &[], &[]);
        assert_eq!(told(&alone), by_the_day, "the week's counts, 4 of 5 and 2 of 6, would put them the other way round");
        assert_eq!((alone.words[1].turns.as_slice(), alone.words[1].before(), alone.counted), (&[true, false][..], None, 0));

        let day = |date: String, word: &str, said: u32, weak: u32, tries: u32| crate::history::WordDay {
            date,
            scoring: FIRST,
            word: word.into(),
            said,
            weak,
            tries,
            rating_sum: 0.0,
            best: None,
            last: None,
        };
        // The history has the day whole, though a recording of it is gone; a word the report
        // no longer has; one that was right, and one that was only practised.
        let kept = [
            day(TODAY.into(), "weather", 3, 2, 1),
            day(TODAY.into(), "path", 1, 1, 0),
            day(TODAY.into(), "figure", 1, 0, 0),
            day(TODAY.into(), "month", 0, 0, 2),
            day(before(1), "queue", 2, 2, 0),
        ];
        let standing = crate::history::standing(FIRST, &kept, &[], TODAY);
        let whole = [("little".to_owned(), 2, 2), ("path".to_owned(), 1, 1), ("weather".to_owned(), 3, 2)];
        let listed = day_words(TODAY, Some(&report), &standing.words, &standing.days);
        assert_eq!(told(&listed), whole);
        assert!(listed.words[2].practised && !listed.words[0].practised);
        // The recordings all gone, the history has the words alone.
        assert_eq!(told(&day_words(TODAY, None, &standing.words, &standing.days)), whole[1..]);
        // A report of another day says nothing of this one.
        assert_eq!(told(&day_words(&before(1), Some(&report), &standing.words, &standing.days)), [("queue".to_owned(), 2, 2)]);
    }

    #[test]
    fn the_list_to_work_from_holds_the_week_whichever_day_is_looked_at() {
        let before = |days: i64| (chrono::NaiveDate::parse_from_str(TODAY, "%Y-%m-%d").unwrap() - chrono::Duration::days(days)).format("%Y-%m-%d").to_string();
        let weak = |date: &str, word: &str| said(date, word, &[("w", 0.9), ("ɛ", 0.2)]);
        let mut rows = vec![weak(TODAY, "weather")];
        rows.extend((0..3).map(|_| weak(&before(3), "weather")));
        rows.extend((0..4).map(|_| fine(&before(2), "weather")));
        rows.extend((0..2).map(|_| weak(TODAY, "little")));
        rows.push(weak(&before(1), "figure"));
        rows.push(fine(TODAY, "figure"));
        rows.extend((0..20).map(|_| fine(&before(4), "man")));
        let report = build(&rows, TODAY, &[]);
        let focus: Vec<&str> = report.focus.iter().map(|word| word.word.as_str()).collect();
        assert_eq!(focus, ["little", "weather"], "the day's report puts forward what was weak on the day");
        // The word that was weak on another day of it too, with every time it was said.
        let week = super::build_with(&rows, TODAY, FIRST, &Settings::default(), Focus::Week);
        let listed: Vec<(&str, usize)> = week.focus.iter().map(|word| (word.word.as_str(), word.occurrences.len())).collect();
        assert_eq!(listed.iter().map(|(word, _)| *word).collect::<Vec<_>>(), ["little", "weather", "figure"], "half right, the one weak more often first");
        assert!(listed[1].1 > report.focus[1].occurrences.len(), "the times of the whole week, and not of the day alone");
        assert_eq!((week.words, week.accepted), (report.words, report.accepted), "the day's own counts are the day's");
    }

    #[test]
    fn a_common_word_that_is_mostly_right_does_not_lead_the_list() {
        let weak = |word: &str| said(TODAY, word, &[("w", 0.9), ("ɛ", 0.2)]);
        let mut rows = Vec::new();
        // Said sixty times and weak nine: about what this speaker's usual brings a word
        // said that often.
        rows.extend((0..9).map(|_| weak("like")));
        rows.extend((0..51).map(|_| fine(TODAY, "like")));
        // Said six times and weak five.
        rows.extend((0..5).map(|_| weak("pretty")));
        rows.push(fine(TODAY, "pretty"));
        // The rest of the day, all right: 14 weak of 106 in all.
        rows.extend((0..40).map(|_| fine(TODAY, "man")));

        let report = build(&rows, TODAY, &[]);
        let focus: Vec<(&str, u32, u32)> = report.focus.iter().map(|word| (word.word.as_str(), word.weak, word.said)).collect();
        assert_eq!(focus, [("pretty", 5, 6), ("like", 9, 60)], "fewer weak times, and more of them its own");

        let close = |a: f64, b: f64| (a - b).abs() < 0.05;
        assert!(close(beyond_usual(27, 183, 0.1), 8.7) && close(beyond_usual(64, 162, 0.1), 47.8));
        assert!(beyond_usual(3, 60, 0.1) < 0.0, "better than the usual: after every word that is not");
        // With no usual to hold them against, the words are in the order of their weak times.
        assert_eq!(most_to_work_on((9, 60), (5, 6), 0.0), std::cmp::Ordering::Less);
        assert_eq!(most_to_work_on((2, 2), (2, 6), 0.0), std::cmp::Ordering::Less, "of two as often weak, the one said less");
    }

    #[test]
    fn words_are_listed_by_the_weak_times_that_are_their_own_and_each_has_its_level() {
        let mut rows = Vec::new();
        // Weak every one of four times: a habit of the word's own.
        rows.extend((0..4).map(|_| said(TODAY, "weather", &[("w", 0.9), ("ɛ", 0.2), ("ð", 0.9), ("ɜ˞", 0.9)])));
        // Weak twice of two.
        rows.extend((0..2).map(|_| said(TODAY, "little", &[("l", 0.9), ("ɪ", 0.9), ("t", 0.3), ("l̴", 0.9)])));
        // Weak twice of six.
        rows.extend((0..2).map(|_| said(TODAY, "really", &[("ɹ", 0.4), ("i", 0.9), ("l", 0.9), ("i", 0.9)])));
        rows.extend((0..4).map(|_| said(TODAY, "really", &[("ɹ", 0.9), ("i", 0.9), ("l", 0.9), ("i", 0.9)])));
        // Weak once.
        rows.push(said(TODAY, "figure", &[("f", 0.9), ("ɪ", 0.9), ("g", 0.45), ("j", 0.9), ("ɜ˞", 0.9)]));
        // Never weak.
        rows.extend((0..5).map(|_| fine(TODAY, "man")));

        let report = build(&rows, TODAY, &[]);

        let levels: Vec<(&str, u8)> = report.focus.iter().map(|w| (w.word.as_str(), w.level)).collect();
        // Half of this day's words came out weak. Twice of six is better than that, and
        // comes after once of one.
        assert_eq!(levels, [("weather", 1), ("little", 2), ("figure", 4), ("really", 3)], "twice of two before twice of six");
        assert_eq!(report.level, Some(1));
        assert_eq!(report.top().len(), 4, "all of them, while there are no more than are put forward");
        assert_eq!((report.words, report.accepted), (18, 9));
        assert_eq!(report.overall(), Some(0.5));

        let weather = word(&report, "weather");
        assert_eq!((weather.said, weather.weak, weather.said_today, weather.weak_today), (4, 4, 4, 4));
        assert_eq!(weather.phones, ["w", "ɛ", "ð", "ɜ˞"]);
        assert_eq!(weather.weak_phones, [0, 4, 0, 0]);
        assert_eq!(weather.trouble, Trouble::Sound { index: 1, ipa: "ɛ".into() });
        assert_eq!(weather.occurrences.len(), 4);
        assert!(report.sounds.is_empty(), "no sound was said often enough to be called a habit");
    }

    #[test]
    fn a_word_is_counted_over_whole_days_though_the_oldest_ones_recordings_are_going() {
        let kept = |date: &str, said, weak| crate::history::WordDay { date: date.into(), scoring: Scoring::default(), word: "think".into(), said, weak, tries: 0, rating_sum: 0.0, best: None, last: None };
        // Kept: one of the two times of the earlier day, and today's three.
        let rows = [think(EARLIER, 0.2), think(TODAY, 0.1), think(TODAY, 0.9), think(TODAY, 0.9)];
        let mut report = build(&rows, TODAY, &[]);
        assert_eq!((report.focus[0].said, report.focus[0].weak), (4, 2));
        let by_history = [kept("2025-01-01", 9, 9), kept(EARLIER, 2, 2), kept(TODAY, 1, 1)];
        count_whole_days(&mut report, &rows, &by_history, &Settings::default());
        // The earlier day whole; today as it is kept, which is more than the history has yet;
        // and nothing from before the week.
        assert_eq!((report.focus[0].said, report.focus[0].weak), (5, 3));
        assert_eq!((report.focus[0].said_today, report.focus[0].weak_today), (3, 1));
        // With no history it is what is kept.
        let mut alone = build(&rows, TODAY, &[]);
        count_whole_days(&mut alone, &rows, &[], &Settings::default());
        assert_eq!((alone.focus[0].said, alone.focus[0].weak), (4, 2));
    }

    #[test]
    fn a_sound_that_is_weak_most_of_the_time_is_a_habit_and_its_words_take_its_level() {
        let mut rows = Vec::new();
        // The th of "think" is weak in nine of twelve words, each of which was said once or twice.
        for (word, th) in [("thing", 0.2), ("thanks", 0.3), ("method", 0.1), ("three", 0.2), ("through", 0.4)] {
            rows.push(said(EARLIER, word, &[("θ", th), ("ɪ", 0.9)]));
        }
        rows.extend([think(EARLIER, 0.2), think(EARLIER, 0.3), think(EARLIER, 0.9), think(EARLIER, 0.8)]);
        rows.extend([think(TODAY, 0.1), said(TODAY, "both", &[("b", 0.9), ("oʊ", 0.9), ("θ", 0.2)])]);
        rows.push(said(TODAY, "math", &[("m", 0.9), ("æ", 0.9), ("θ", 0.9)]));
        rows.extend((0..12).map(|_| fine(TODAY, "man")));

        let report = build(&rows, TODAY, &[]);

        assert_eq!(report.sounds.len(), 1);
        let th = &report.sounds[0];
        assert_eq!((th.ipa.as_str(), th.level, th.said, th.weak), ("θ", 1, 12, 9));
        let shares: Vec<f64> = th.words.iter().map(|word| right_share(word.weak, word.said)).collect();
        assert!(shares.is_sorted(), "the word that came out right least often comes first: {shares:?}");
        let think = th.words.iter().find(|word| word.word == "think").unwrap();
        assert_eq!((think.said, think.weak), (5, 3), "with how the word came out, whatever its sound did");

        // "both" was weak once, which alone is level 4; its weak sound is the habit.
        let both = word(&report, "both");
        assert_eq!((both.weak, both.level), (1, 1));
        assert_eq!(both.trouble, Trouble::Sound { index: 2, ipa: "θ".into() });
        // Only what came out weak today is listed; the evidence is the whole week's.
        let listed: Vec<&str> = report.focus.iter().map(|w| w.word.as_str()).collect();
        // Right none of its one time, before right twice of five.
        assert_eq!(listed, ["both", "think"]);
        let think = word(&report, "think");
        assert_eq!((think.said, think.weak, think.said_today, think.weak_today), (5, 3, 1, 1));
        assert_eq!(think.occurrences.len(), 1);
    }

    #[test]
    fn a_text_read_is_held_to_more_than_what_is_said_freely() {
        let settings = Settings::default();
        let came = |row: &WordRow| judged(row, Language::English, &settings, Manner::Aloud);
        let good = fine(TODAY, "man");
        assert_eq!(came(&good), Some(None));
        assert_eq!(came(&WordRow { score: 0.2, ..good.clone() }), Some(Some(Weakness::Word)));
        // What the engine says of a word at its strictest is kept, and judges nothing.
        assert_eq!(came(&WordRow { strict: Some(0.1), ..good.clone() }), Some(None));
        // A vowel is asked about as a consonant is: "man" said as "men".
        let mut men = good.clone();
        men.phones[1].distinct = Some(0.1);
        assert_eq!(came(&men), Some(Some(Weakness::Accent)));

        // A word of grammar counts for a sound that was another, and for nothing else.
        let mut the = said(TODAY, "the", &[("ð", 0.9), ("ə", 0.9)]);
        the.score = 0.3;
        assert_eq!(came(&the), Some(None), "a native speaker shortens it");
        the.phones[0].distinct = Some(0.1);
        assert_eq!(came(&the), Some(Some(Weakness::Accent)));
        assert_eq!(judged(&the, Language::English, &settings, Manner::Talking), None, "of speech it is no evidence, on whichever page");
        assert_eq!(judged(&men, Language::English, &settings, Manner::Talking), Some(weakness(&men)), "and speech has one rule");
        // What was not surely said is evidence of nothing, and a word left out stays out.
        assert_eq!(came(&WordRow { omitted: true, ..men.clone() }), None);
        assert_eq!(judged(&men, Language::English, &Settings { ignore_words: vec!["man".into()], ..Settings::default() }, Manner::Aloud), None);
    }

    #[test]
    fn a_consonant_that_came_out_as_another_sound_makes_the_word_weak_whatever_its_score() {
        // "think" said as "sink": a listener would let the word pass, and the th is not a th.
        let mut sink = think(TODAY, 0.58);
        sink.score = 0.89;
        sink.phones[0].distinct = Some(0.03);
        let mut fine = think(TODAY, 0.87);
        fine.phones[0].distinct = Some(0.97);
        assert_eq!((weakness(&sink), weakness(&fine)), (Some(Weakness::Accent), None));
        // A word no listener would take is that, whatever its sounds came out as.
        let lost = WordRow { score: 0.2, ..sink.clone() };
        assert_eq!(weakness(&lost), Some(Weakness::Word));

        let report = build(&[sink, fine], TODAY, &[]);

        let word = word(&report, "think");
        assert_eq!((word.said, word.weak), (2, 1));
        assert_eq!(word.weak_phones, [1, 0, 0, 0]);
        assert_eq!(word.trouble, Trouble::Sound { index: 0, ipa: "θ".into() });
        assert_eq!(word.occurrences.iter().map(|time| time.weak).collect::<Vec<_>>(), [Some(Weakness::Accent), None], "the weak one comes first");
        assert_eq!(word.occurrences.iter().map(|time| time.off.len()).collect::<Vec<_>>(), [1, 0], "with what was off in it");
        assert_eq!((report.words, report.accepted), (2, 1));
    }

    #[test]
    fn the_times_of_a_word_are_listed_weak_first_and_the_newest_of_them_first() {
        let at = |started: UnixMillis, th: f64| WordRow { clip_started_at: started, ..think(TODAY, th) };
        // The worst of them is the oldest, and a right one is the newest of all.
        let report = build(&[at(1_000, 0.05), at(3_000, 0.3), at(2_000, 0.2), at(4_000, 0.9)], TODAY, &[]);

        let listed: Vec<(bool, UnixMillis)> = word(&report, "think").occurrences.iter().map(|time| (time.weak.is_some(), time.clip_started_at)).collect();
        assert_eq!(listed, [(true, 3_000), (true, 2_000), (true, 1_000), (false, 4_000)]);
    }

    #[test]
    fn a_sound_the_second_engine_heard_as_another_makes_the_word_weak_whatever_its_score() {
        // "though" said as "dough": the word passes, and the engine would not accept the th,
        // in place of which it heard a d.
        let though = |th: f64, heard: Option<&str>| {
            let mut row = said(TODAY, "though", &[("ð", th), ("oʊ", 0.9)]);
            row.score = 0.93;
            row.phones[0].heard = heard.map(str::to_owned);
            row
        };

        let report = build(&[though(0.3, Some("d")), though(0.8, None)], TODAY, &[]);

        let word = word(&report, "though");
        assert_eq!((word.said, word.weak), (2, 1));
        assert_eq!(word.trouble, Trouble::Sound { index: 0, ipa: "ð".into() });
        assert_eq!(word.heard.as_deref(), Some("d"), "what it heard in place of the sound to work on");
        assert_eq!((report.words, report.accepted), (2, 1));

        // Said that way most of the time, the sound is a habit, with what was heard in its place.
        let mut rows: Vec<WordRow> = (0..8).map(|_| though(0.3, Some("d"))).collect();
        rows.extend((0..3).map(|_| though(0.2, Some(""))));
        rows.push(though(0.9, None));
        let report = build(&rows, TODAY, &[]);
        let habit = report.sounds.iter().find(|sound| sound.ipa == "ð").expect("the th is a habit");
        assert_eq!((habit.said, habit.weak), (12, 11));
        assert_eq!(habit.heard, [("d".to_owned(), 8), (String::new(), 3)]);

        // A sound it heard as another and accepted all the same is its recogniser's doubt, not the speaker's.
        let report = build(&[though(0.8, Some("d"))], TODAY, &[]);
        assert!(report.focus.is_empty());
    }

    #[test]
    fn words_that_are_no_evidence_are_left_out() {
        let weak = |word: &str| said(TODAY, word, &[("θ", 0.1), ("ɪ", 0.9)]);
        let rows = vec![
            WordRow { omitted: true, ..weak("skipped") },
            WordRow { heard: Some(0.4), ..weak("misheard") },
            WordRow { heard: None, ..weak("unmatched") },
            WordRow { in_dictionary: false, ..weak("kubectl") },
            weak("3"),
            weak("anthropic"),
            weak("the"),
            weak("that's"),
            weak("thin"),
        ];
        let report = build(&rows, TODAY, &["anthropic".into()]);
        assert_eq!(report.focus.iter().map(|w| w.word.as_str()).collect::<Vec<_>>(), ["thin"]);
        assert_eq!((report.words, report.accepted), (1, 0));
    }

    #[test]
    fn a_weak_word_names_what_made_it_weak_the_furthest_off_first() {
        let mut row = said(TODAY, "third", &[("θ", 0.9), ("ɜ˞", 0.4), ("d", 0.9)]);
        row.phones[0].distinct = Some(0.1);
        row.phones[2].distinct = Some(0.8);
        // It came across: the th came out as another sound, which is what made it weak.
        let off_in = |row: &WordRow, how| off_in(&row.phones, row.stress, how);
        assert_eq!(off_in(&row, Weakness::Accent), ["θ"]);
        // It did not: the sound a listener would not take is a part of why.
        assert_eq!(off_in(&row, Weakness::Word), ["θ", "ɜ˞"]);

        // No sound of it was off: the stress was, or nothing by itself.
        let whole = WordRow { stress: Some(0.2), score: 0.3, ..said(TODAY, "record", &[("ɹ", 0.9), ("ɛ", 0.8)]) };
        assert_eq!(off_in(&whole, Weakness::Word), [STRESS]);
        assert!(off_in(&WordRow { stress: None, ..whole }, Weakness::Word).is_empty());
    }

    #[test]
    fn stress_on_the_wrong_syllable_is_named_as_the_trouble() {
        let record = |stress: f64| WordRow {
            stress: Some(stress),
            score: 0.3,
            ..said(TODAY, "record", &[("ɹ", 0.9), ("ɛ", 0.8), ("k", 0.9), ("ɜ˞", 0.9), ("d", 0.9)])
        };
        let report = build(&[record(0.2), record(0.1)], TODAY, &[]);
        let word = word(&report, "record");
        assert_eq!(word.trouble, Trouble::Stress);
        assert_eq!(word.level, 2);

        let low = WordRow { score: 0.4, ..fine(TODAY, "man") };
        assert_eq!(build(&[low], TODAY, &[]).focus[0].trouble, Trouble::Whole);
    }

    #[test]
    fn a_day_with_nothing_weak_has_nothing_to_work_on() {
        let report = build(&[fine(TODAY, "man"), fine(EARLIER, "man")], TODAY, &[]);
        assert_eq!((report.level, report.focus.len(), report.words), (None, 0, 1));
        assert_eq!(report.overall(), Some(1.0));
        assert_eq!(build(&[], TODAY, &[]).overall(), None);
    }

    #[test]
    fn the_evidence_is_the_week_up_to_the_day() {
        assert_eq!(window_start("2026-12-07"), "2026-12-01");
        assert_eq!(window_start("2026-03-02"), "2026-02-24");
    }

    /// A database with one clip of today, in which the first engine scored "think" twice,
    /// each time with a th of the probability given. Gives the day and the clip too.
    fn scored(th: [f64; 2]) -> (Db, String, i64) {
        let mut db = Db::open_in_memory().unwrap();
        let clip = db
            .insert_clip(&crate::NewClip {
                path: "clips/a.opus",
                started_at: 1_796_666_400_000,
                duration_ms: 3_000,
                bundle_id: None,
                frontmost_bundle_id: None,
                trigger: None,
            })
            .unwrap();
        db.conn().execute("UPDATE clips SET language = 'en' WHERE id = ?1", [clip]).unwrap();
        db.save_word_scores(clip, FIRST, &[think_scored(0, th[0]), think_scored(1, th[1])], crate::db::ClipRating::default()).unwrap();
        (db, crate::paths::local_date(1_796_666_400_000), clip)
    }

    fn think_scored(position: i64, th: f64) -> crate::db::NewWordScore {
        crate::db::NewWordScore {
            word: "think".into(),
            position,
            segment: 0,
            score: th,
            strict: None,
            start_ms: 0,
            end_ms: 300,
            omitted: false,
            heard: Some(0.9),
            in_dictionary: true,
            stress: None,
            phones: vec![StoredPhone { ipa: "θ".into(), prob: th, start_ms: 0, end_ms: 50, distinct: None, heard: None }],
        }
    }

    #[test]
    fn a_days_counts_and_its_averages_by_sound_are_kept() {
        let (mut db, date, _) = scored([0.2, 0.4]);

        save_day(&mut db, &date, FIRST, &Settings::default()).unwrap();

        let (average, count): (f64, i64) = db
            .conn()
            .query_row("SELECT avg_score, count FROM progress_stats WHERE kind = 'sound' AND key = 'θ'", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert!((average - 0.3).abs() < 1e-9);
        assert_eq!(count, 2);
        let words: i64 =
            db.conn().query_row("SELECT COUNT(*) FROM progress_stats WHERE kind = 'word'", [], |r| r.get(0)).unwrap();
        assert_eq!(words, 0, "the averages name no word");

        // The history: the day's two counts, and the day of the word that gave trouble.
        let totals = crate::history::day_totals(&db, FIRST).unwrap();
        assert_eq!((totals[0].words, totals[0].accepted), (2, 0));
        let days = crate::history::word_days(&db, FIRST).unwrap();
        assert_eq!((days[0].word.as_str(), days[0].said, days[0].weak), ("think", 2, 2));

        // With no history kept, the counts are renewed and no word is added.
        crate::history::clear(&mut db, 1, false).unwrap();
        save_day(&mut db, &date, FIRST, &Settings { keep_history: false, ..Settings::default() }).unwrap();
        assert_eq!(crate::history::day_totals(&db, FIRST).unwrap().len(), 1);
        assert!(crate::history::word_days(&db, FIRST).unwrap().is_empty());
    }

    #[test]
    fn a_day_the_chosen_engine_has_not_scored_is_shown_as_the_engine_that_scored_it_has_it() {
        let (mut db, date, clip) = scored([0.2, 0.4]);
        assert_eq!(latest_date(&db, Language::English).unwrap(), Some(date.clone()));
        assert_eq!(dates(&db, Language::English).unwrap(), std::slice::from_ref(&date));

        let other = Settings { scorer: ScorerKind::OpenPronounce, ..Settings::default() };
        let shown = load(&db, &date, &other).unwrap();
        assert_eq!((shown.engine, shown.words), (ScorerKind::Pronunciada, 2), "under the name of the engine it is");
        assert_eq!(load(&db, &date, &Settings::default()).unwrap().engine, ScorerKind::Pronunciada);
        assert_eq!(scoring_of(&db, "2001-01-01", SECOND).unwrap(), SECOND, "nobody's day");

        // Once the chosen one has scored the day, the day is its own, and is listed once.
        db.save_word_scores(clip, SECOND, &[think_scored(0, 0.9)], crate::db::ClipRating::default()).unwrap();
        let own = load(&db, &date, &other).unwrap();
        assert_eq!((own.engine, own.words), (ScorerKind::OpenPronounce, 1));
        assert_eq!(dates(&db, Language::English).unwrap(), std::slice::from_ref(&date));
    }

    /// The page of a word and its days in the history count the same times: one the
    /// transcriber was not sure of may be another word, and is in neither.
    #[test]
    fn a_word_looked_up_is_counted_as_its_history_counts_it() {
        let (mut db, date, clip) = scored([0.2, 0.9]);
        let unsure = crate::db::NewWordScore { heard: Some(0.3), ..think_scored(2, 0.1) };
        db.save_word_scores(clip, FIRST, &[think_scored(0, 0.2), think_scored(1, 0.9), unsure], crate::db::ClipRating::default()).unwrap();

        let found = find_word(&db, "think", &Settings::default()).unwrap().expect("found");
        assert_eq!((found.said, found.weak), (2, 1));
        let rows = db.scored_words(FIRST, &window_start(&date), &date).unwrap();
        let day = tally(&rows, &date, Language::English, &Settings::default());
        assert_eq!(day.words, [("think".to_owned(), 2, 1)]);
    }

    #[test]
    fn a_day_is_reported_in_the_language_practised_and_in_no_other() {
        let (mut db, date, _) = scored([0.2, 0.4]);
        let german = Settings { language: Language::German, ..Settings::default() };
        let report = load(&db, &date, &german).unwrap();
        assert_eq!((report.language, report.words, report.focus.len()), (Language::German, 0, 0));
        assert!(dates(&db, Language::German).unwrap().is_empty());
        assert_eq!(find_word(&db, "think", &german).unwrap(), None);

        // A clip of German the same day: each language's report is of its own words.
        let clip = db
            .insert_clip(&crate::NewClip {
                path: "clips/b.opus",
                started_at: 1_796_666_500_000,
                duration_ms: 3_000,
                bundle_id: None,
                frontmost_bundle_id: None,
                trigger: None,
            })
            .unwrap();
        db.conn().execute("UPDATE clips SET language = 'de' WHERE id = ?1", [clip]).unwrap();
        let word = |position, word: &str, prob| crate::db::NewWordScore { word: word.into(), ..think_scored(position, prob) };
        db.save_word_scores(clip, GERMAN, &[word(0, "sprechen", 0.2), word(1, "die", 0.1)], crate::db::ClipRating::default()).unwrap();
        let report = load(&db, &date, &german).unwrap();
        assert_eq!((report.words, report.focus.len(), report.focus[0].word.as_str()), (1, 1, "sprechen"), "the article is grammar in German");
        assert_eq!(load(&db, &date, &Settings::default()).unwrap().words, 2);

        save_day(&mut db, &date, GERMAN, &german).unwrap();
        save_day(&mut db, &date, FIRST, &Settings::default()).unwrap();
        assert_eq!(crate::history::day_totals(&db, GERMAN).unwrap()[0].words, 1);
        assert_eq!(crate::history::day_totals(&db, FIRST).unwrap()[0].words, 2);
        assert_eq!(crate::history::word_days(&db, GERMAN).unwrap()[0].word, "sprechen");
    }
}
