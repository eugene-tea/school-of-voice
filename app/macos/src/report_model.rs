//! What the report window shows, as plain data and plain words. No AppKit here: the window
//! (`report_window.rs`) only lays these out.

use chrono::NaiveDate;
use sov_core::UnixMillis;
use sov_core::db::StoredTranscript;
use sov_core::engine::ScorerKind;
use sov_core::nightly::{Progress, Stage};
use sov_core::report::{FocusWord, Occurrence, Report, STRESS, SoundHabit, Trouble};
use sov_core::sounds;

use crate::engines::Missing;
use crate::practice::{Attempt, Grade};

/// One line of the list on the left.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    /// The day as a whole.
    Overview,
    /// "Level 1 · every time": not selectable.
    Level(u8),
    /// "Sounds": not selectable.
    SoundsHeading,
    /// A word, by its place in the report's focus list.
    Word(usize),
    /// A sound that is a habit, by its place in the report's list.
    Sound(usize),
}

impl Row {
    pub fn is_heading(self) -> bool {
        matches!(self, Row::Level(_) | Row::SoundsHeading)
    }
}

pub fn level_name(level: u8) -> &'static str {
    match level {
        1 => "every time",
        2 => "often",
        3 => "sometimes",
        _ => "once",
    }
}

/// The list: the day, then the first `limit` words under their levels, then the sounds.
pub fn rows(report: &Report, limit: usize) -> Vec<Row> {
    let mut rows = vec![Row::Overview];
    let mut level = None;
    for (index, word) in report.top(limit).iter().enumerate() {
        if level != Some(word.level) {
            level = Some(word.level);
            rows.push(Row::Level(word.level));
        }
        rows.push(Row::Word(index));
    }
    if !report.sounds.is_empty() {
        rows.push(Row::SoundsHeading);
        rows.extend((0..report.sounds.len()).map(Row::Sound));
    }
    rows
}

/// The row to open a day on: its first word, or the day itself when nothing was weak.
pub fn first_choice(rows: &[Row]) -> usize {
    rows.iter().position(|row| matches!(row, Row::Word(_))).unwrap_or(0)
}

pub fn row_title(report: &Report, row: Row) -> String {
    match row {
        Row::Overview => "The Day".into(),
        Row::Level(level) => format!("Level {level} · {}", level_name(level)),
        Row::SoundsHeading => "Sounds".into(),
        Row::Word(index) => report.focus.get(index).map(|word| word.word.clone()).unwrap_or_default(),
        Row::Sound(index) => report.sounds.get(index).map(|sound| sound_name(&sound.ipa)).unwrap_or_default(),
    }
}

/// A sound for someone who does not read phonetic symbols: "th as in think".
pub fn sound_name(ipa: &str) -> String {
    if ipa == STRESS { "word stress".into() } else { sounds::label(ipa) }
}

/// A day as a person names it, seen from `today`.
pub fn day_title(date: &str, today: &str) -> String {
    let parse = |text: &str| NaiveDate::parse_from_str(text, "%Y-%m-%d").ok();
    match (parse(date), parse(today)) {
        (Some(day), Some(today)) if day == today => "Today".into(),
        (Some(day), Some(today)) if today.pred_opt() == Some(day) => "Yesterday".into(),
        (Some(day), _) => day.format("%A, %-d %B").to_string(),
        _ => date.to_owned(),
    }
}

/// The page on the right.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Page {
    pub title: String,
    /// The word's sounds between slashes, and where in that text (in UTF-16 units, as
    /// AppKit counts) the sound to work on is.
    pub sounds: Option<(String, Vec<(usize, usize)>)>,
    pub summary: String,
    /// What "Hear It" says aloud.
    pub say: Option<String>,
    /// The word "Practice" records, when the page is a word's.
    pub practice: Option<String>,
    /// Headed sections of text, in order.
    pub sections: Vec<Section>,
    /// Where the word was said on the day, each with a play button.
    pub sentences: Vec<Sentence>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    pub heading: String,
    /// A line set apart above the text: the name of what the text is about.
    pub lead: Option<String>,
    pub text: String,
}

fn section(heading: &str, text: impl Into<String>) -> Section {
    Section { heading: heading.to_owned(), lead: None, text: text.into() }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Sentence {
    pub text: String,
    /// "Claude · 20:48".
    pub source: String,
    pub clip_id: i64,
    /// The sentence in its clip, to play.
    pub start_ms: i64,
    pub end_ms: i64,
    /// The word in its clip.
    pub word_start_ms: i64,
    pub word_end_ms: i64,
}

/// The line under the window's title: how much there is to work on, and whose judgment it is.
pub fn subtitle(report: Option<&Report>, scorer: ScorerKind) -> String {
    let count = match report.map(|report| report.focus.len()) {
        None => return format!("Nothing scored by {} yet", scorer.name()),
        Some(0) => "Nothing to work on".to_owned(),
        Some(1) => "1 word to work on".to_owned(),
        Some(count) => format!("{count} words to work on"),
    };
    format!("{count} · scored by {}", scorer.name())
}

/// The day as a whole.
pub fn overview(report: &Report, today: &str) -> Page {
    let mut page = Page { title: day_title(&report.date, today), ..Page::default() };
    let Some(overall) = report.overall() else {
        page.summary = "No words were scored on this day.".into();
        return page;
    };
    page.summary = format!(
        "{} words counted in {}. A listener would accept {:.0}% of them.",
        report.words,
        if report.clips == 1 { "one clip".to_owned() } else { format!("{} clips", report.clips) },
        (overall * 100.0).floor()
    );
    let count = if report.focus.len() == 1 { "One word".to_owned() } else { format!("{} words", report.focus.len()) };
    let work = match report.level {
        None => "Nothing came out weak.".to_owned(),
        Some(4) => format!(
            "{count} came out weak, and none of them more than once. Nothing here is a habit yet: a single low \
             score is as likely the engine's doubt as yours."
        ),
        Some(level) => format!(
            "{count} came out weak. Start with level {level}, {}: the list on the left is in that order, and the \
             rest can wait.",
            level_name(level),
        ),
    };
    page.sections.push(section("To work on", work));
    page.sections.push(section(
        "The levels",
        "Level 1, every time: a sound or a word that comes out weak most of the times you say it. One habit fixed \
         here is heard all day.\nLevel 2, often. Level 3, sometimes.\nLevel 4, once: a single low score.\n\nThe \
         evidence is everything from the last seven days. The small words of grammar (the, to, of) are left out: \
         fluent speakers shorten them too.",
    ));
    page
}

/// What to work on in a word.
fn advice(word: &FocusWord) -> Section {
    match &word.trouble {
        Trouble::Sound { ipa, .. } => Section {
            heading: "The sound to work on".into(),
            lead: Some(sound_name(ipa)),
            text: sounds::lookup(ipa).map(|sound| sound.how).unwrap_or("Listen to it, then to yourself.").to_owned(),
        },
        Trouble::Stress => section(
            "The stress",
            "The stress is on the wrong part of the word. Listen for the part that is longest and loudest, and say \
             it the same way.",
        ),
        Trouble::Whole => section(
            "The word as a whole",
            "No single sound stands out. Listen to it, then to yourself, and say it again a little slower.",
        ),
    }
}

fn word_summary(word: &FocusWord) -> String {
    let evidence = if word.said == 1 {
        "Said once this week, and it came out weak.".to_owned()
    } else {
        format!("Weak {} of the {} times you said it this week.", word.weak, word.said)
    };
    let heard = match (&word.trouble, &word.heard) {
        (Trouble::Sound { ipa, .. }, Some(heard)) => {
            format!(" In place of the {}, the engine heard {}.", sound_name(ipa), heard_name(heard))
        }
        _ => String::new(),
    };
    format!("Level {}, {}. {evidence}{heard}", word.level, level_name(word.level))
}

/// A sound an engine says it heard in place of another: its name, or "nothing".
pub fn heard_name(heard: &str) -> String {
    if heard.is_empty() { "nothing".into() } else { sound_name(heard) }
}

/// A word's sounds between slashes, and where the `marked` one is in UTF-16 units.
pub fn sounds_text(phones: &[String], marked: &[usize]) -> (String, Vec<(usize, usize)>) {
    let mut text = String::from("/");
    let mut mark = Vec::new();
    for (index, phone) in phones.iter().enumerate() {
        if index > 0 {
            text.push(' ');
        }
        if marked.contains(&index) {
            mark.push((text.encode_utf16().count(), phone.encode_utf16().count()));
        }
        text.push_str(phone);
    }
    text.push('/');
    (text, mark)
}

/// A word's page. `transcript` finds a clip's transcript, `name_of` an app's name, `clock` a
/// time of day.
pub fn word_page(
    word: &FocusWord,
    transcript: impl Fn(i64) -> Option<StoredTranscript>,
    name_of: impl Fn(&str) -> String,
    clock: impl Fn(UnixMillis) -> String,
) -> Page {
    let marked: Vec<usize> = match &word.trouble {
        Trouble::Sound { index, .. } => vec![*index],
        _ => Vec::new(),
    };
    let sentences = word
        .occurrences
        .iter()
        .filter(|occurrence| occurrence.weak)
        .take(5)
        .filter_map(|occurrence| sentence(occurrence, &transcript, &name_of, &clock))
        .collect();
    Page {
        title: word.word.clone(),
        sounds: Some(sounds_text(&word.phones, &marked)),
        summary: word_summary(word),
        say: Some(word.word.clone()),
        practice: Some(word.word.clone()),
        sections: vec![advice(word)],
        sentences,
    }
}

fn sentence(
    occurrence: &Occurrence,
    transcript: &impl Fn(i64) -> Option<StoredTranscript>,
    name_of: &impl Fn(&str) -> String,
    clock: &impl Fn(UnixMillis) -> String,
) -> Option<Sentence> {
    let transcript = transcript(occurrence.clip_id)?;
    let segment = transcript.segments.get(usize::try_from(occurrence.segment).ok()?)?;
    let time = clock(occurrence.clip_started_at + occurrence.start_ms);
    let source = match occurrence.bundle_id.as_deref() {
        Some(app) => format!("{} · {time}", name_of(app)),
        None => time,
    };
    Some(Sentence {
        text: segment.text.clone(),
        source,
        clip_id: occurrence.clip_id,
        start_ms: segment.start_ms,
        end_ms: segment.end_ms,
        word_start_ms: occurrence.start_ms,
        word_end_ms: occurrence.end_ms,
    })
}

/// The page of a sound that is a habit.
pub fn sound_page(habit: &SoundHabit) -> Page {
    let known = sounds::lookup(&habit.ipa);
    let mut sections = Vec::new();
    match known {
        Some(sound) => sections.push(section("How it is made", sound.how)),
        None if habit.ipa == STRESS => sections.push(section(
            "What to listen for",
            "In an English word one part is longer and louder than the rest. When it is the wrong part, the word \
             is hard to recognise even with every sound right.",
        )),
        None => {}
    }
    if !habit.words.is_empty() {
        sections.push(section("Your words with it", habit.words.join(", ")));
    }
    if !habit.heard.is_empty() {
        let heard: Vec<String> = habit
            .heard
            .iter()
            .map(|(heard, count)| format!("{}, {}", heard_name(heard), if *count == 1 { "once".into() } else { format!("{count} times") }))
            .collect();
        sections.push(section(
            "What the engine heard in its place",
            format!(
                "{}. This is the engine's hearing: by its authors' count it mishears about one sound in ten, of a \
                 fluent speaker too.",
                heard.join("; ")
            ),
        ));
    }
    Page {
        title: sound_name(&habit.ipa),
        sounds: known.map(|sound| (format!("/{}/", sound.ipa), Vec::new())),
        summary: format!(
            "Level {}, {}. Weak {} of the {} times you said it this week.",
            habit.level,
            level_name(habit.level),
            habit.weak,
            habit.said
        ),
        say: known.map(|sound| sound.example.to_owned()),
        practice: None,
        sections,
        sentences: Vec::new(),
    }
}

/// When there is nothing to report at all.
pub fn empty_page() -> Page {
    Page {
        title: "Nothing to show yet".into(),
        summary: "School of Voice records your dictation during the day and scores it at night. The words worth \
                  working on appear here the morning after."
            .into(),
        ..Page::default()
    }
}

/// What a practice try came to, in words. `weak`: the sounds that did not pass, as the
/// engine names them.
/// The verdict on a practice try: the score out of 100, the grade, the sounds to work on,
/// and the try before it to measure against.
pub fn attempt_text(attempt: &Attempt) -> String {
    let score = |rating: f64| (rating * 100.0).round() as i64;
    let mut text = format!("{}: ", attempt.scorer.name());
    text.push_str(&match attempt.grade {
        Grade::Clean => format!("✓ {} of 100. Clean.", score(attempt.score)),
        Grade::Close => format!("≈ {} of 100. Close: a listener would follow, but it is not clean yet.", score(attempt.score)),
        Grade::NotYet => format!("✗ {} of 100. Not yet: a listener would not take it for the word.", score(attempt.score)),
    });
    // The scale has no 100 on it for anyone: without this, 80 reads as a fifth missing.
    if attempt.grade != Grade::Clean {
        text.push_str(&format!(" A fluent voice gets about {}.", score(attempt.scorer.fluent_rating())));
    }
    let mut names: Vec<String> = Vec::new();
    for sound in attempt.sounds.iter().filter(|sound| sound.weak) {
        let name = match sound.heard.as_deref() {
            Some(heard) => format!("{} (the engine heard {})", sound_name(&sound.ipa), heard_name(heard)),
            None => sound_name(&sound.ipa),
        };
        if !names.contains(&name) {
            names.push(name);
        }
    }
    if !names.is_empty() {
        text.push_str(&format!(" Work on: {}.", names.join(", ")));
    }
    if let Some(doubt) = &attempt.doubt {
        text.push_str(&format!(" The engine is not sure of this recording ({doubt}): try once more."));
    }
    if let Some(previous) = attempt.previous {
        text.push_str(&format!(" The try before: {}.", score(previous)));
    }
    text
}

/// The sounds of a practice try as one line, with the ranges of the ones to work on.
pub fn attempt_sounds(attempt: &Attempt) -> (String, Vec<(usize, usize)>) {
    let phones: Vec<String> = attempt.sounds.iter().map(|sound| sound.ipa.clone()).collect();
    let marked: Vec<usize> = attempt.sounds.iter().enumerate().filter(|(_, sound)| sound.weak).map(|(index, _)| index).collect();
    sounds_text(&phones, &marked)
}

/// What the app is doing behind the window, or needs before it can do anything.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Work {
    #[default]
    Idle,
    Installing(String),
    Scoring(Option<Progress>),
}

/// The line at the foot of the list, and the title of the button beside it (if one shows).
pub fn footer(
    work: &Work,
    missing: Option<Missing>,
    waiting: i64,
    problem: Option<&str>,
) -> (String, Option<&'static str>) {
    let installed = missing.is_none();
    match work {
        Work::Installing(step) => (format!("Installing: {step}…"), None),
        Work::Scoring(None) => ("Starting the engines…".into(), None),
        Work::Scoring(Some(progress)) => {
            let what = if progress.stage == Stage::Transcribing { "Transcribing" } else { "Scoring" };
            (format!("{what} clip {} of {}…", progress.done + 1, progress.of), None)
        }
        Work::Idle => match (problem, installed, waiting) {
            (Some(problem), false, _) => (problem.to_owned(), Some("Install")),
            (Some(problem), true, _) => (problem.to_owned(), (waiting > 0).then_some("Score Now")),
            (None, false, _) => (
                match missing {
                    Some(Missing::Scorer(kind)) => format!(
                        "{} is chosen in Settings and is not installed. It takes about 2.3 GB and runs only on this \
                         Mac.",
                        kind.name()
                    ),
                    _ => "The transcriber and the scoring engine are not installed. They take about 1.9 GB and run \
                          only on this Mac."
                        .into(),
                },
                Some("Install"),
            ),
            (None, true, 0) => (String::new(), None),
            (None, true, 1) => ("1 clip is waiting to be scored.".into(), Some("Score Now")),
            (None, true, n) => (format!("{n} clips are waiting to be scored."), Some("Score Now")),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sov_core::db::{StoredSegment, StoredWord};
    use sov_core::report::ACCEPT;

    use crate::practice::TriedSound;

    fn occurrence(score: f64) -> Occurrence {
        Occurrence {
            clip_id: 7,
            position: 2,
            segment: 1,
            start_ms: 2_400,
            end_ms: 2_900,
            weak: score < ACCEPT,
            score,
            bundle_id: Some("com.anthropic.claudefordesktop".into()),
            clip_started_at: 1_000_000,
        }
    }

    fn focus(word: &str, level: u8, trouble: Trouble) -> FocusWord {
        FocusWord {
            word: word.into(),
            level,
            said: 7,
            weak: 5,
            said_today: 2,
            weak_today: 1,
            phones: ["θ", "ɪ", "ŋ", "k"].map(String::from).to_vec(),
            weak_phones: vec![5, 0, 0, 0],
            heard: None,
            trouble,
            occurrences: vec![occurrence(0.2), occurrence(0.9)],
        }
    }

    fn th() -> Trouble {
        Trouble::Sound { index: 0, ipa: "θ".into() }
    }

    fn report(focus: Vec<FocusWord>, sounds: Vec<SoundHabit>) -> Report {
        Report {
            date: "2026-12-07".into(),
            clips: 4,
            words: 34,
            accepted: 28,
            level: focus.first().map(|word| word.level),
            focus,
            sounds,
        }
    }

    fn habit() -> SoundHabit {
        SoundHabit {
            ipa: "θ".into(),
            level: 1,
            said: 40,
            weak: 30,
            words: vec!["think".into(), "method".into()],
            heard: Vec::new(),
        }
    }

    #[test]
    fn the_list_is_the_day_then_the_words_under_their_levels_then_the_sounds() {
        let report = report(
            vec![focus("think", 1, th()), focus("method", 1, th()), focus("already", 4, Trouble::Whole)],
            vec![habit()],
        );
        use Row::*;
        assert_eq!(rows(&report, 10), [Overview, Level(1), Word(0), Word(1), Level(4), Word(2), SoundsHeading, Sound(0)]);
        // No more words than asked for, and no heading for a level that has none of them.
        assert_eq!(rows(&report, 2), [Overview, Level(1), Word(0), Word(1), SoundsHeading, Sound(0)]);
        assert_eq!(first_choice(&rows(&report, 10)), 2);

        assert_eq!(row_title(&report, Level(1)), "Level 1 · every time");
        assert_eq!(row_title(&report, Level(4)), "Level 4 · once");
        assert_eq!(row_title(&report, Word(1)), "method");
        assert_eq!(row_title(&report, Sound(0)), "th as in think");
        assert!(Level(2).is_heading() && SoundsHeading.is_heading() && !Word(0).is_heading() && !Overview.is_heading());

        let quiet = self::report(vec![], vec![]);
        assert_eq!(rows(&quiet, 10), [Overview]);
        assert_eq!(first_choice(&rows(&quiet, 10)), 0);
    }

    #[test]
    fn a_day_is_named_as_a_person_names_it() {
        assert_eq!(day_title("2026-12-07", "2026-12-07"), "Today");
        assert_eq!(day_title("2026-12-06", "2026-12-07"), "Yesterday");
        assert_eq!(day_title("2026-12-03", "2026-12-07"), "Thursday, 3 December");
        assert_eq!(day_title("not a date", "2026-12-07"), "not a date");
    }

    #[test]
    fn the_sound_to_work_on_is_found_in_the_text_as_appkit_counts_it() {
        let phones: Vec<String> = ["b", "ɜ˞", "θ", "d", "eɪ"].map(String::from).to_vec();
        let (text, mark) = sounds_text(&phones, &[2]);
        assert_eq!(text, "/b ɜ˞ θ d eɪ/");
        // "/b ɜ˞ " is six UTF-16 units; θ is one.
        assert_eq!(mark, [(6, 1)]);
        assert_eq!(sounds_text(&phones, &[1]).1, [(3, 2)], "a sound of two code points is marked whole");
        assert_eq!(sounds_text(&phones, &[0, 2]).1.len(), 2);
        assert!(sounds_text(&phones, &[]).1.is_empty());
    }

    #[test]
    fn a_words_page_says_what_to_work_on_and_where_it_was_said() {
        let transcript = |clip_id: i64| {
            let segment = |start_ms: i64, text: &str| StoredSegment {
                start_ms,
                end_ms: start_ms + 1_500,
                text: text.into(),
                confidence: 0.9,
                words: Vec::<StoredWord>::new(),
            };
            Some(StoredTranscript {
                clip_id,
                text: String::new(),
                segments: vec![segment(0, "Okay."), segment(2_000, "I think so.")],
                confidence: 0.9,
                model: "m".into(),
            })
        };
        let page = word_page(&focus("think", 1, th()), transcript, |_| "Claude".into(), |at| format!("@{at}"));

        assert_eq!(page.title, "think");
        assert_eq!(page.sounds, Some(("/θ ɪ ŋ k/".into(), vec![(1, 1)])));
        assert_eq!(page.summary, "Level 1, every time. Weak 5 of the 7 times you said it this week.");
        assert_eq!(page.say.as_deref(), Some("think"));
        assert_eq!(page.practice.as_deref(), Some("think"));
        assert_eq!(page.sections[0].heading, "The sound to work on");
        assert_eq!(page.sections[0].lead.as_deref(), Some("th as in think"));
        assert!(page.sections[0].text.starts_with("Put the tip of your tongue"));
        // Only where it came out weak, with the sentence, the app and the time.
        assert_eq!(page.sentences.len(), 1);
        let sentence = &page.sentences[0];
        assert_eq!((sentence.text.as_str(), sentence.source.as_str()), ("I think so.", "Claude · @1002400"));
        assert_eq!((sentence.start_ms, sentence.end_ms), (2_000, 3_500));
        assert_eq!((sentence.word_start_ms, sentence.word_end_ms), (2_400, 2_900));

        // The second engine's hearing of the sound to work on is part of the summary.
        let heard = FocusWord { heard: Some("s".into()), ..focus("think", 1, th()) };
        let page = word_page(&heard, |_| None, |_| String::new(), |_| String::new());
        assert_eq!(
            page.summary,
            "Level 1, every time. Weak 5 of the 7 times you said it this week. In place of the th as in think, the \
             engine heard s as in see."
        );

        let once = FocusWord { said: 1, weak: 1, level: 4, ..focus("already", 4, Trouble::Whole) };
        let page = word_page(&once, |_| None, |_| String::new(), |_| String::new());
        assert_eq!(page.summary, "Level 4, once. Said once this week, and it came out weak.");
        assert_eq!(page.sections[0].heading, "The word as a whole");
        assert!(page.sentences.is_empty(), "a clip whose transcript is gone has no sentence to show");
        let stressed = word_page(&focus("record", 2, Trouble::Stress), |_| None, |_| String::new(), |_| String::new());
        assert_eq!(stressed.sections[0].heading, "The stress");
    }

    #[test]
    fn a_sounds_page_says_how_it_is_made_and_in_which_words() {
        let page = sound_page(&habit());
        assert_eq!(page.title, "th as in think");
        assert_eq!(page.sounds, Some(("/θ/".into(), vec![])));
        assert_eq!(page.summary, "Level 1, every time. Weak 30 of the 40 times you said it this week.");
        assert_eq!(page.say.as_deref(), Some("think"));
        assert_eq!(page.practice, None);
        assert_eq!(page.sections[1], section("Your words with it", "think, method"));
        assert_eq!(page.sections.len(), 2, "the first engine names nothing in its place");

        // The second engine's symbol for a sound is read as the sound, and what it heard is listed.
        let z = SoundHabit { ipa: "ɚ".into(), heard: vec![("a".into(), 12), (String::new(), 1)], ..habit() };
        let page = sound_page(&z);
        assert_eq!(page.title, "er as in bird");
        assert_eq!(page.sections[2].heading, "What the engine heard in its place");
        assert!(page.sections[2].text.starts_with("/a/, 12 times; nothing, once. This is the engine's hearing"), "{}", page.sections[2].text);

        let stress = sound_page(&SoundHabit { ipa: STRESS.into(), words: vec![], ..habit() });
        assert_eq!(stress.title, "word stress");
        assert_eq!((stress.sounds, stress.say), (None, None));
        assert_eq!(stress.sections.len(), 1);
    }

    #[test]
    fn the_days_page_counts_and_points_at_the_level_to_start_with() {
        let page = overview(&report(vec![focus("think", 2, th())], vec![]), "2026-12-07");
        assert_eq!(page.title, "Today");
        assert_eq!(page.summary, "34 words counted in 4 clips. A listener would accept 82% of them.");
        assert!(page.sections[0].text.starts_with("One word came out weak. Start with level 2, often"));
        let once = overview(&report(vec![focus("a", 4, th()), focus("b", 4, th())], vec![]), "2026-12-07");
        assert!(once.sections[0].text.starts_with("2 words came out weak, and none of them more than once."));

        let clean = overview(&report(vec![], vec![]), "2026-12-08");
        assert_eq!(clean.title, "Yesterday");
        assert_eq!(clean.sections[0].text, "Nothing came out weak.");

        let empty = overview(&Report { words: 0, accepted: 0, ..report(vec![], vec![]) }, "2026-12-07");
        assert_eq!(empty.summary, "No words were scored on this day.");
        assert!(empty.sections.is_empty());
    }

    #[test]
    fn a_try_is_judged_against_the_bar_and_not_against_the_last_try() {
        let tried = |score: f64, grade: Grade, sounds: &[(&str, bool)], previous: Option<f64>| Attempt {
            scorer: ScorerKind::Pronunciada,
            score,
            grade,
            doubt: None,
            sounds: sounds.iter().map(|(ipa, weak)| TriedSound { ipa: (*ipa).into(), weak: *weak, heard: None }).collect(),
            previous,
            pcm: Vec::new(),
        };
        let clean = tried(0.915, Grade::Clean, &[("θ", false), ("ɪ", false)], None);
        assert_eq!(attempt_text(&clean), "Pronunciada: ✓ 92 of 100. Clean.");

        let close = tried(0.77, Grade::Close, &[("θ", true), ("ɪ", false), ("θ", true)], Some(0.915));
        assert_eq!(
            attempt_text(&close),
            "Pronunciada: ≈ 77 of 100. Close: a listener would follow, but it is not clean yet. A fluent voice gets \
             about 90. Work on: th as in think. The try before: 92."
        );
        assert_eq!(attempt_sounds(&close), ("/θ ɪ θ/".into(), vec![(1, 1), (5, 1)]));

        let not_yet = tried(0.45, Grade::NotYet, &[("θ", true), ("ɪ", true)], None);
        assert_eq!(
            attempt_text(&not_yet),
            "Pronunciada: ✗ 45 of 100. Not yet: a listener would not take it for the word. A fluent voice gets about \
             90. Work on: th as in think, i as in sit."
        );
    }

    #[test]
    fn the_second_engine_says_what_it_heard_and_when_it_doubts_the_recording() {
        let heard = |ipa: &str, heard: Option<&str>| TriedSound { ipa: ipa.into(), weak: heard.is_some(), heard: heard.map(str::to_owned) };
        let doze = Attempt {
            scorer: ScorerKind::OpenPronounce,
            score: 0.62,
            grade: Grade::Close,
            doubt: Some("recording too short".into()),
            sounds: vec![heard("ð", Some("d")), heard("oʊ", None), heard("z", Some(""))],
            previous: None,
            pcm: Vec::new(),
        };
        assert_eq!(
            attempt_text(&doze),
            "OpenPronounce: ≈ 62 of 100. Close: a listener would follow, but it is not clean yet. A fluent voice gets \
             about 80. Work on: th as in this (the engine heard d as in day), z as in zoo (the engine heard \
             nothing). The engine is not sure of this recording (recording too short): try once more."
        );
    }

    #[test]
    fn the_line_under_the_title_counts_the_words_and_names_the_engine() {
        assert_eq!(subtitle(None, ScorerKind::OpenPronounce), "Nothing scored by OpenPronounce yet");
        let day = |words: Vec<FocusWord>| report(words, vec![]);
        assert_eq!(subtitle(Some(&day(vec![])), ScorerKind::Pronunciada), "Nothing to work on · scored by Pronunciada");
        assert_eq!(subtitle(Some(&day(vec![focus("think", 1, th())])), ScorerKind::Pronunciada), "1 word to work on · scored by Pronunciada");
        let two = day(vec![focus("think", 1, th()), focus("three", 2, th())]);
        assert_eq!(subtitle(Some(&two), ScorerKind::OpenPronounce), "2 words to work on · scored by OpenPronounce");
    }

    #[test]
    fn the_foot_of_the_list_says_what_is_needed_or_going_on() {
        let idle = Work::Idle;
        assert_eq!(footer(&idle, None, 0, None), (String::new(), None));
        assert_eq!(footer(&idle, None, 1, None), ("1 clip is waiting to be scored.".into(), Some("Score Now")));
        assert_eq!(footer(&idle, None, 12, None).0, "12 clips are waiting to be scored.");
        assert_eq!(footer(&idle, Some(Missing::Engines), 12, None).1, Some("Install"));
        let second = footer(&idle, Some(Missing::Scorer(ScorerKind::OpenPronounce)), 12, None);
        assert!(second.0.starts_with("OpenPronounce is chosen in Settings and is not installed."), "{}", second.0);
        assert_eq!(second.1, Some("Install"));
        assert_eq!(footer(&idle, None, 3, Some("It stopped.")), ("It stopped.".into(), Some("Score Now")));
        assert_eq!(
            footer(&Work::Installing("the models".into()), Some(Missing::Engines), 0, None),
            ("Installing: the models…".into(), None)
        );
        let progress = Progress { stage: Stage::Scoring, done: 2, of: 12 };
        assert_eq!(footer(&Work::Scoring(Some(progress)), None, 12, None).0, "Scoring clip 3 of 12…");
        assert_eq!(footer(&Work::Scoring(None), None, 12, None).0, "Starting the engines…");
    }
}
