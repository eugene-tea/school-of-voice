//! What the report window shows, as plain data and plain words. No AppKit here: the window
//! (`report_window.rs`) only lays these out.

use chrono::NaiveDate;
use sov_core::UnixMillis;
use sov_core::db::{StoredSegment, StoredTranscript};
use sov_core::engine::ScorerKind;
use sov_core::history::{self, Marked, Standing, WordOrder, WordStanding};
use sov_core::nightly::{Progress, Stage, word_key};
use sov_core::report::{FocusWord, Occurrence, Report, STRESS, SoundHabit, Trouble};
use sov_core::search::{Found, FoundSentence};
use sov_core::sounds;
use sov_core::trend::{self, Span, Trend, WordRank};

use crate::chart::Chart;
use crate::engines::Missing;
use crate::practice::{Attempt, Grade, Outcome, TriedSound};

/// One line of the list on the left.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    /// Where the person stands over the weeks: the page the window is anchored on.
    Summary,
    /// The day as a whole. The row holds the chooser of the day.
    Day,
    /// "Level 1 · every time": not selectable.
    Level(u8),
    /// A word, by its place in the report's focus list.
    Word(usize),
    /// "Show 20 words", or 10: a button, not a place.
    More,
    /// "Sounds": not selectable.
    SoundsHeading,
    /// A sound that is a habit, by its place in the report's list.
    Sound(usize),
    /// The bookmarked words, as a page of their own: the third row that is always there.
    Bookmarks,
    /// "Practise again": not selectable.
    AgainHeading,
    /// A word from the history to practise again, by its place in that list.
    Again(usize),
    /// What a search found: "Words", a word, "Said", a sentence.
    FoundWordsHeading,
    FoundWord(usize),
    FoundSentencesHeading,
    FoundSentence(usize),
}

impl Row {
    pub fn is_heading(self) -> bool {
        matches!(
            self,
            Row::Level(_) | Row::SoundsHeading | Row::AgainHeading | Row::FoundWordsHeading | Row::FoundSentencesHeading
        )
    }

    /// Whether choosing the row shows a page.
    pub fn is_place(self) -> bool {
        !self.is_heading() && self != Row::More
    }

    /// Whether the row is one of the anchors: the pages that are always there, which the
    /// list keeps in sight over the rows that scroll.
    pub fn is_anchor(self) -> bool {
        matches!(self, Row::Summary | Row::Day | Row::Bookmarks)
    }

    /// Whether the row is something of the person's own speech (a word, a sound, a
    /// sentence), which the list sets in the page's serif face; the rest is the app's.
    pub fn is_content(self) -> bool {
        matches!(self, Row::Word(_) | Row::Sound(_) | Row::Again(_) | Row::FoundWord(_) | Row::FoundSentence(_))
    }

    /// The symbol before an anchor row (SF Symbols, all on macOS 14): the rows that are
    /// always there, set apart from the lists that change with the day.
    pub fn symbol(self) -> Option<&'static str> {
        match self {
            Row::Summary => Some("chart.bar.xaxis"),
            Row::Day => Some("calendar"),
            Row::Bookmarks => Some("bookmark"),
            _ => None,
        }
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

/// The shorter and the longer list of a day's words.
const LIST_LENGTHS: (usize, usize) = (10, 20);

/// The other of the two lengths than the one a list of `limit` words has.
pub fn other_length(limit: usize) -> usize {
    if limit > LIST_LENGTHS.0 { LIST_LENGTHS.0 } else { LIST_LENGTHS.1 }
}

/// What the lists of the sidebar hold besides the day's report.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Lists {
    /// The bookmarked words.
    pub bookmarks: Vec<String>,
    /// The words of the history to practise again.
    pub again: Vec<String>,
    /// What a search found, while one is on.
    pub found: Option<Found>,
}

/// The words of the history to practise again that the day's list does not already have.
pub fn again(report: Option<&Report>, standing: &Standing, limit: usize) -> Vec<String> {
    let listed = |word: &String| report.is_some_and(|report| report.top(limit).iter().any(|focus| focus.word == *word));
    standing.next.iter().filter(|word| !listed(word)).cloned().collect()
}

/// The list. With a search on, what it found. Else: the summary, the day and the bookmarks
/// (the anchors, each a page of its own), the first `limit` words of the day under their
/// levels with the button that lengthens or shortens the list, the sounds, then the words
/// to practise again. Empty with nothing to show at all.
pub fn rows(report: Option<&Report>, summary: bool, lists: &Lists, limit: usize) -> Vec<Row> {
    let mut rows = Vec::new();
    if let Some(found) = &lists.found {
        if !found.words.is_empty() {
            rows.push(Row::FoundWordsHeading);
            rows.extend((0..found.words.len()).map(Row::FoundWord));
        }
        if !found.sentences.is_empty() {
            rows.push(Row::FoundSentencesHeading);
            rows.extend((0..found.sentences.len()).map(Row::FoundSentence));
        }
        return rows;
    }
    if summary {
        rows.push(Row::Summary);
    }
    if report.is_some() {
        rows.push(Row::Day);
    }
    if summary || report.is_some() || !lists.bookmarks.is_empty() {
        rows.push(Row::Bookmarks);
    }
    if let Some(report) = report {
        let mut level = None;
        for (index, word) in report.top(limit).iter().enumerate() {
            if level != Some(word.level) {
                level = Some(word.level);
                rows.push(Row::Level(word.level));
            }
            rows.push(Row::Word(index));
        }
        if report.focus.len() > LIST_LENGTHS.0 {
            rows.push(Row::More);
        }
        if !report.sounds.is_empty() {
            rows.push(Row::SoundsHeading);
            rows.extend((0..report.sounds.len()).map(Row::Sound));
        }
    }
    if !lists.again.is_empty() {
        rows.push(Row::AgainHeading);
        rows.extend((0..lists.again.len()).map(Row::Again));
    }
    rows
}

/// How many of the list's first rows are anchors.
pub fn anchors(rows: &[Row]) -> usize {
    rows.iter().take_while(|row| row.is_anchor()).count()
}

/// Where an arrow key takes the selection out of one of the list's two tables into the
/// other, from row `chosen` of the list: down from the last anchor to the first place
/// under the anchors, and up from that place to the last anchor. `None`: the key stays in
/// its table.
pub fn crossing(rows: &[Row], chosen: usize, down: bool) -> Option<usize> {
    let anchors = anchors(rows);
    let below = (anchors..rows.len()).find(|row| rows[*row].is_place())?;
    match down {
        true if chosen + 1 == anchors => Some(below),
        false if anchors > 0 && chosen == below => Some(anchors - 1),
        _ => None,
    }
}

/// The row to open on: the day's first word, else a word to practise again, else the day,
/// else whatever is first that is a place.
pub fn first_choice(rows: &[Row]) -> usize {
    let first = |wanted: fn(&Row) -> bool| rows.iter().position(wanted);
    first(|row| matches!(row, Row::Word(_) | Row::FoundWord(_)))
        .or_else(|| first(|row| matches!(row, Row::Again(_))))
        .or_else(|| first(|row| matches!(row, Row::Day)))
        .or_else(|| first(|row| row.is_place()))
        .unwrap_or(0)
}

/// What the button under a day's words says, with `limit` of them listed.
pub fn more_title(limit: usize) -> String {
    format!("Show {} Words", other_length(limit))
}

pub fn row_title(report: Option<&Report>, lists: &Lists, today: &str, limit: usize, row: Row) -> String {
    let word = |index: usize| report.and_then(|report| report.focus.get(index)).map(|word| word.word.clone());
    let sound = |index: usize| report.and_then(|report| report.sounds.get(index)).map(|sound| sound_name(&sound.ipa));
    match row {
        Row::Summary => "Summary".into(),
        Row::Day => report.map(|report| day_title(&report.date, today)).unwrap_or_default(),
        Row::Level(level) => format!("Level {level} · {}", level_name(level)),
        Row::More => more_title(limit),
        Row::SoundsHeading => "Sounds".into(),
        Row::Bookmarks => "Bookmarks".into(),
        Row::AgainHeading => "Practise again".into(),
        Row::FoundWordsHeading => "Words".into(),
        Row::FoundSentencesHeading => "Said".into(),
        Row::Word(index) => word(index).unwrap_or_default(),
        Row::Sound(index) => sound(index).unwrap_or_default(),
        Row::Again(index) => lists.again.get(index).cloned().unwrap_or_default(),
        Row::FoundWord(index) => {
            lists.found.as_ref().and_then(|found| found.words.get(index)).map(|word| word.word.clone()).unwrap_or_default()
        }
        Row::FoundSentence(index) => {
            lists.found.as_ref().and_then(|found| found.sentences.get(index)).map(|sentence| sentence.text.clone()).unwrap_or_default()
        }
    }
}

/// The word a row is of, when it is a word's.
pub fn row_word(report: Option<&Report>, lists: &Lists, row: Row) -> Option<String> {
    match row {
        Row::Word(_) | Row::Again(_) | Row::FoundWord(_) => Some(row_title(report, lists, "", 0, row)),
        _ => None,
    }
}

/// A place the window can show and come back to.
#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    Summary,
    Day,
    Word(String),
    Sound(String),
    /// The page of bookmarked words.
    Bookmarks,
    /// A word opened from that page: the list stays on the bookmarks.
    Marked(String),
    /// A word opened from the Summary's list of words: the list stays on the Summary.
    Listed(String),
    Again(String),
    FoundWord(String),
    /// A sentence, by its clip and its place in it.
    FoundSentence(i64, usize),
}

/// The place a row is, by what it holds and not by where it stands in the list.
pub fn target_of(report: Option<&Report>, lists: &Lists, row: Row) -> Option<Target> {
    let word = || row_word(report, lists, row);
    Some(match row {
        Row::Summary => Target::Summary,
        Row::Day => Target::Day,
        Row::Word(_) => Target::Word(word()?),
        Row::Bookmarks => Target::Bookmarks,
        Row::Again(_) => Target::Again(word()?),
        Row::FoundWord(_) => Target::FoundWord(word()?),
        Row::Sound(index) => Target::Sound(report?.sounds.get(index)?.ipa.clone()),
        Row::FoundSentence(index) => {
            let sentence = lists.found.as_ref()?.sentences.get(index)?;
            Target::FoundSentence(sentence.clip_id, sentence.segment)
        }
        _ => return None,
    })
}

/// The row of `target` among `rows`. A word that left the list it was in is found in
/// another list that has it; a word opened from the bookmarks is under the bookmarks.
pub fn row_of(report: Option<&Report>, lists: &Lists, rows: &[Row], target: &Target) -> Option<usize> {
    match target {
        Target::Marked(_) => return rows.iter().position(|row| *row == Row::Bookmarks),
        Target::Listed(_) => return rows.iter().position(|row| *row == Row::Summary),
        _ => {}
    }
    let exact = rows.iter().position(|row| target_of(report, lists, *row).as_ref() == Some(target));
    exact.or_else(|| {
        let word = match target {
            Target::Word(word) | Target::Again(word) | Target::FoundWord(word) => word,
            _ => return None,
        };
        rows.iter().position(|row| row_word(report, lists, *row).as_ref() == Some(word))
    })
}

/// Where the window was, to come back to: the day shown, what was searched for, and the place.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub date: Option<String>,
    pub query: String,
    pub target: Target,
}

/// The places visited, as a browser keeps them: back and forward along them, and a new
/// place after going back drops what was ahead.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Trail {
    places: Vec<Place>,
    at: usize,
}

impl Trail {
    /// How many places are kept: the oldest go first.
    const LONGEST: usize = 100;

    pub fn visit(&mut self, place: Place) {
        if self.places.get(self.at) == Some(&place) {
            return;
        }
        self.places.truncate(self.at + 1);
        self.places.push(place);
        if self.places.len() > Self::LONGEST {
            self.places.remove(0);
        }
        self.at = self.places.len() - 1;
    }

    pub fn can_go_back(&self) -> bool {
        self.at > 0
    }

    pub fn can_go_forward(&self) -> bool {
        self.at + 1 < self.places.len()
    }

    pub fn back(&mut self) -> Option<Place> {
        self.can_go_back().then(|| {
            self.at -= 1;
            self.places[self.at].clone()
        })
    }

    pub fn forward(&mut self) -> Option<Place> {
        self.can_go_forward().then(|| {
            self.at += 1;
            self.places[self.at].clone()
        })
    }
}

/// How much larger than it comes a page's text is set at `step` of the setting.
pub fn text_scale(step: i32) -> f64 {
    1.0 + 0.1 * f64::from(step)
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
    /// Whether "Hear Yourself" plays the word out of the first sentence: a word's page.
    pub hear_word: bool,
    /// How the person's speech was said over time: the chart the Summary opens with.
    pub speech: Option<Speech>,
    /// The bookmarked words, as a glossary: the Bookmarks page.
    pub glossary: Option<Glossary>,
    /// The words of the stretch the chart of speech shows: the Summary's second part.
    pub words: Option<WordsPart>,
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
    /// A chart between the heading and the text.
    pub chart: Option<Chart>,
    /// Under the chart, small: what its marks are.
    pub note: Option<String>,
    pub text: String,
}

/// The chart of speech, with what stands around it.
#[derive(Debug, Clone, PartialEq)]
pub struct Speech {
    pub span: Span,
    /// The stretch shown: "7 – 13 December 2026".
    pub period: String,
    /// Its rating, set large: "84", or a dash when nothing in it was rated.
    pub value: String,
    /// Where that rating stands between poor and fluent, 0 to 1, for its colour.
    pub grade: Option<f64>,
    /// "average of the week · 1,240 words on 5 days"
    pub detail: String,
    pub chart: Chart,
    /// Under the chart: what the number is, and what cannot be shown.
    pub note: String,
    /// Whether there is an earlier stretch to go to, and a later one.
    pub earlier: bool,
    pub later: bool,
}

/// What a span is called on its button.
pub fn span_name(span: Span) -> &'static str {
    match span {
        Span::Day => "Day",
        Span::Week => "Week",
        Span::Month => "Month",
        Span::Year => "Year",
    }
}

fn thousands(n: u32) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// The stretch a trend covers, as a person writes it.
fn period_name(trend: &Trend) -> String {
    let (Some(start), Some(end)) = (parse_day(&trend.start), parse_day(&trend.end)) else { return trend.start.clone() };
    match trend.span {
        Span::Day => start.format("%A, %-d %B %Y").to_string(),
        Span::Week if start.format("%Y-%m").to_string() == end.format("%Y-%m").to_string() => {
            format!("{} – {}", start.format("%-d"), end.format("%-d %B %Y"))
        }
        Span::Week if start.format("%Y").to_string() == end.format("%Y").to_string() => {
            format!("{} – {}", start.format("%-d %B"), end.format("%-d %B %Y"))
        }
        Span::Week => format!("{} – {}", start.format("%-d %B %Y"), end.format("%-d %B %Y")),
        Span::Month => start.format("%B %Y").to_string(),
        Span::Year => start.format("%Y").to_string(),
    }
}

/// What a bar stands for, in words: "9 AM", "Tuesday", "8 December", "March".
fn bar_name(span: Span, key: &str, hour_name: &dyn Fn(u32) -> String) -> String {
    match span {
        Span::Day => key.parse().map_or_else(|_| key.to_owned(), hour_name),
        Span::Week => parse_day(key).map_or_else(|| key.to_owned(), |day| day.format("%A").to_string()),
        Span::Month => parse_day(key).map_or_else(|| key.to_owned(), |day| day.format("%-d %B").to_string()),
        Span::Year => parse_day(&format!("{key}-01")).map_or_else(|| key.to_owned(), |day| day.format("%B").to_string()),
    }
}

/// The chart of speech for a stretch of time. `hour_name` writes an hour of the clock as
/// the person's Mac does ("9 AM"); `kept_days` is how long recordings are kept, which is
/// how long a day's hours can be shown; `rated_ever` is whether any day has a rating yet.
pub fn speech(trend: &Trend, scorer: ScorerKind, hour_name: &dyn Fn(u32) -> String, kept_days: u32, rated_ever: bool) -> Speech {
    let fluent = scorer.fluent_rating();
    let values: Vec<Option<f64>> = trend.bars.iter().map(|bar| bar.score).collect();
    let ticks: Vec<(usize, String)> = match trend.span {
        Span::Day => [0, 6, 12, 18].into_iter().map(|hour| (hour as usize, hour_name(hour))).collect(),
        Span::Week => trend
            .bars
            .iter()
            .enumerate()
            .filter_map(|(index, bar)| Some((index, parse_day(&bar.key)?.format("%a").to_string())))
            .collect(),
        Span::Month => trend
            .bars
            .iter()
            .enumerate()
            .filter(|(index, _)| index.is_multiple_of(7))
            .filter_map(|(index, bar)| Some((index, parse_day(&bar.key)?.format("%-d").to_string())))
            .collect(),
        Span::Year => trend
            .bars
            .iter()
            .enumerate()
            .filter_map(|(index, bar)| Some((index, parse_day(&format!("{}-01", bar.key))?.format("%b").to_string())))
            .collect(),
    };
    let period = period_name(trend);
    let (one, many, whole) = match trend.span {
        Span::Day => ("hour", "hours", "day"),
        Span::Week => ("day", "days", "week"),
        Span::Month => ("day", "days", "month"),
        Span::Year => ("month", "months", "year"),
    };
    let rated: Vec<(&sov_core::trend::Bar, f64)> = trend.bars.iter().filter_map(|bar| Some((bar, bar.score?))).collect();
    let name = |bar: &sov_core::trend::Bar| bar_name(trend.span, &bar.key, hour_name);
    let spoken = match (trend.average, rated.iter().min_by(|a, b| a.1.total_cmp(&b.1)), rated.iter().max_by(|a, b| a.1.total_cmp(&b.1))) {
        (Some(average), Some(lowest), Some(highest)) if rated.len() > 1 => format!(
            "Your speech, {period}: {} on average over {}. Lowest {} ({}), highest {} ({}).",
            hundred(average),
            count(rated.len(), one, many),
            hundred(lowest.1),
            name(lowest.0),
            hundred(highest.1),
            name(highest.0)
        ),
        (Some(average), ..) => format!("Your speech, {period}: {}.", hundred(average)),
        _ => format!("Your speech, {period}: nothing rated."),
    };
    let mut note = format!(
        "How the speech of each {} was said, every stretch of it rated by {} on the scale of a practice try and weighed by \
         its words. The dashed line is a fluent voice ({}); nobody gets 100.",
        if trend.span == Span::Year { "month" } else if trend.span == Span::Day { "hour" } else { "day" },
        scorer.name(),
        hundred(fluent)
    );
    if trend.span == Span::Day && rated.is_empty() && trend.average.is_some() {
        note.push_str(&format!(
            " The hours of a day go with its recordings, after {}; the day's own rating stays.",
            count(kept_days as usize, "day", "days")
        ));
    }
    if !rated_ever {
        note.push_str(
            " Nothing is rated yet: the recordings still kept are rated at tonight's run, or at once with the Score \
             button under the list.",
        );
    }
    Speech {
        span: trend.span,
        value: trend.average.map_or_else(|| "–".to_owned(), |average| hundred(average).to_string()),
        grade: trend.average.map(|average| scorer.grade(average)),
        detail: match (trend.average, trend.span) {
            (None, Span::Day) => "Nothing rated on this day".to_owned(),
            (None, _) => format!("Nothing rated in this {whole}"),
            (Some(_), Span::Day) => format!("average of the day · {} words", thousands(trend.words)),
            (Some(_), _) => format!("average of the {whole} · {} words on {}", thousands(trend.words), count(trend.days as usize, "day", "days")),
        },
        chart: Chart {
            // One scale for every stretch, so that a week and a year read alike.
            low: fluent - 0.4,
            high: 1.0,
            mark: Some(fluent),
            ticks,
            graded: Some((fluent - 0.3, fluent)),
            tall: true,
            spoken,
            values,
            ..Chart::default()
        },
        note,
        period,
        earlier: trend.earlier,
        later: trend.later,
    }
}

/// The bookmarked words as a glossary.
#[derive(Debug, Clone, PartialEq)]
pub struct Glossary {
    pub order: WordOrder,
    pub groups: Vec<GlossaryGroup>,
}

impl Glossary {
    /// Every word, in the order shown: a word's button names it by its place here.
    pub fn words(&self) -> impl Iterator<Item = &GlossaryWord> {
        self.groups.iter().flat_map(|group| group.words.iter())
    }
}

/// The words under one letter; all of them under no letter when they are listed by rating.
#[derive(Debug, Clone, PartialEq)]
pub struct GlossaryGroup {
    pub letter: Option<String>,
    pub words: Vec<GlossaryWord>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GlossaryWord {
    pub word: String,
    /// The average rating of the word's practice, out of 100; none for a word never practised.
    pub score: Option<String>,
    /// Where that rating stands between poor and fluent, 0 to 1.
    pub grade: Option<f64>,
    /// The word and its rating in words, for VoiceOver.
    pub spoken: String,
}

/// What an order is called on its button.
pub fn order_name(order: WordOrder) -> &'static str {
    match order {
        WordOrder::Alphabet => "A to Z",
        WordOrder::Lowest => "Lowest First",
        WordOrder::Highest => "Highest First",
    }
}

/// The page of bookmarked words: under their first letters as a dictionary has them, or in
/// one run by the rating of their practice.
pub fn bookmarks_page(marked: &[Marked], order: WordOrder, scorer: ScorerKind) -> Page {
    let mut page = Page { title: "Bookmarks".into(), ..Page::default() };
    if marked.is_empty() {
        page.summary = "No word is bookmarked yet. The bookmark beside a word's name puts the word here.".into();
        return page;
    }
    page.summary = format!(
        "{}. The number beside a word is the average rating of its practice, by {}.",
        count(marked.len(), "word", "words"),
        scorer.name()
    );
    let entry = |word: &Marked| GlossaryWord {
        word: word.word.clone(),
        score: word.average.map(|average| hundred(average).to_string()),
        grade: word.average.map(|average| scorer.grade(average)),
        spoken: match word.average {
            Some(average) => format!("{}, {} on average over {}", word.word, hundred(average), count(word.tries as usize, "try", "tries")),
            None => format!("{}, not practised yet", word.word),
        },
    };
    let mut groups: Vec<GlossaryGroup> = Vec::new();
    for word in marked {
        let letter = (order == WordOrder::Alphabet).then(|| {
            word.word.chars().next().filter(|first| first.is_alphabetic()).map_or_else(|| "#".to_owned(), |first| first.to_uppercase().collect())
        });
        match groups.last_mut() {
            Some(group) if group.letter == letter => group.words.push(entry(word)),
            _ => groups.push(GlossaryGroup { letter, words: vec![entry(word)] }),
        }
    }
    page.glossary = Some(Glossary { order, groups });
    page
}

fn section(heading: &str, text: impl Into<String>) -> Section {
    Section { heading: heading.to_owned(), lead: None, chart: None, note: None, text: text.into() }
}

/// The words of a stretch of days, by how they came out in speech.
#[derive(Debug, Clone, PartialEq)]
pub struct WordsPart {
    pub rank: WordRank,
    /// The stretch as a whole: "87 of every 100 words came out right in the week, 81 in the
    /// week before."
    pub detail: String,
    /// The words shown, in the order of `rank`.
    pub rows: Vec<WordRow>,
    /// How many more words the stretch has than are shown.
    pub more: usize,
    /// Under the list, small: what the marks are.
    pub note: String,
}

/// One word of a stretch: where it stands in speech and where it stood before.
#[derive(Debug, Clone, PartialEq)]
pub struct WordRow {
    pub word: String,
    /// The share of the times it came out right, and the same in the stretch before when
    /// there is enough on both sides to compare.
    pub now: f64,
    pub before: Option<f64>,
    /// `now` out of a hundred, as written: "67".
    pub value: String,
    /// "weak 3 of 9"
    pub count: String,
    /// It was practised in the stretch: where the person put their attention.
    pub practised: bool,
    /// The whole row in words, for VoiceOver.
    pub spoken: String,
}

/// How many words the Summary lists, and how many more each time more are asked for.
pub const WORDS_STEP: usize = 20;

pub fn rank_name(rank: WordRank) -> &'static str {
    match rank {
        WordRank::Weakest => "Weak Most Often",
        WordRank::Changed => "Changed Most",
    }
}

/// The words of a stretch as the Summary lists them, the first `shown` of them.
pub fn words_part(words: &trend::Words, span: Span, shown: usize) -> WordsPart {
    let unit = match span {
        Span::Day => "day",
        Span::Week => "week",
        Span::Month => "month",
        Span::Year => "year",
    };
    let share = |accepted: u32, counted: u32| (f64::from(accepted) * 100.0 / f64::from(counted)).round() as i64;
    let detail = match (words.counted, words.before_counted) {
        (0, _) => format!("No speech of this {unit} is scored yet."),
        (counted, 0) => format!("{} of every 100 words came out right in the {unit}.", share(words.accepted, counted)),
        (counted, before) => format!(
            "{} of every 100 words came out right in the {unit}, {} in the {unit} before.",
            share(words.accepted, counted),
            share(words.before_accepted, before)
        ),
    };
    let rows = words
        .words
        .iter()
        .take(shown)
        .map(|word| {
            let (now, before) = (word.right(), word.before());
            let moved = match before {
                Some(before) if hundred(now) > hundred(before) => format!(", up from {} in the {unit} before", hundred(before)),
                Some(before) if hundred(now) < hundred(before) => format!(", down from {} in the {unit} before", hundred(before)),
                Some(_) => format!(", as in the {unit} before"),
                None if word.before_said == 0 => format!(", not said in the {unit} before"),
                None => ", said too little to compare".to_owned(),
            };
            WordRow {
                word: word.word.clone(),
                now,
                before,
                value: hundred(now).to_string(),
                count: format!("weak {} of {}", word.weak, word.said),
                practised: word.practised,
                spoken: format!(
                    "{}: right {} of 100 times{moved}; weak {} of {}{}",
                    word.word,
                    hundred(now),
                    word.weak,
                    count(word.said as usize, "time", "times"),
                    if word.practised { format!("; practised in the {unit}") } else { String::new() }
                ),
            }
        })
        .collect();
    WordsPart {
        rank: words.rank,
        detail,
        rows,
        more: words.words.len().saturating_sub(shown),
        note: format!(
            "An arrow goes from how often a word came out right in the {unit} before to how often in the {unit}, out \
             of 100. A ring: too little was said, in the {unit} or before it, to compare. A dot after a word: you practised it in the \
             {unit}."
        ),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Sentence {
    pub text: String,
    /// Where the page's word is in `text`, in UTF-16 units: a place and a length.
    pub mark: Option<(usize, usize)>,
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

/// The engine whose numbers `standing` is made of.
pub fn engine_of(standing: &Standing, chosen: ScorerKind) -> ScorerKind {
    ScorerKind::from_id(&standing.engine).unwrap_or(chosen)
}

/// The day a chart of a day by the hour opens on: the newest one up to `anchor` that has a
/// rating. Today's speech is rated tonight, so today would open empty every time.
pub fn rated_day(standing: &Standing, anchor: NaiveDate) -> Option<NaiveDate> {
    let anchor = anchor.format("%Y-%m-%d").to_string();
    standing.days.iter().rev().find(|day| day.score_words > 0 && day.date <= anchor).and_then(|day| parse_day(&day.date))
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

/// What numbers that are another engine's than the one chosen are of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Borrowed {
    /// A day's scores.
    Day,
    /// Where the person stands over the weeks.
    History,
    /// One word's history.
    Word,
}

/// The sentence a page adds where the numbers on it are `shown`'s and another engine is
/// chosen: whose they are, and why the chosen one's are not there. Its scale is not the
/// other's, so a number is never left without the name of the engine that gave it.
fn borrowed(what: Borrowed, shown: ScorerKind, chosen: ScorerKind) -> Option<String> {
    (shown != chosen).then(|| match what {
        Borrowed::Day => format!("Scored by {}: {}, chosen in Settings, has not scored this day yet.", shown.name(), chosen.name()),
        Borrowed::History => format!("{}, chosen in Settings, has no history yet: this is {}'s.", chosen.name(), shown.name()),
        Borrowed::Word => format!("Rated by {}: {} has not rated this word yet.", shown.name(), chosen.name()),
    })
}

/// Which engines the numbers on a page can be of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Engines {
    /// The engine chosen in Settings: the one that scores tonight, and a practice try now.
    pub chosen: ScorerKind,
    /// The engine whose scores the day shown is made of: the one the window's title names.
    pub day: ScorerKind,
}

/// The sentence after a word's history where it is not plain whose ratings those are:
/// another engine's than the one chosen, or the chosen one's on a page whose day another
/// engine scored.
fn rated_by(rated: ScorerKind, engines: Engines) -> Option<String> {
    borrowed(Borrowed::Word, rated, engines.chosen)
        .or_else(|| (rated != engines.day).then(|| format!("Rated by {}.", rated.name())))
}

/// `text` with the sentence that says whose its numbers are, when there is one.
fn with_whose(text: &str, whose: Option<String>) -> String {
    match whose {
        Some(whose) => format!("{text} {whose}").trim().to_owned(),
        None => text.to_owned(),
    }
}

/// The day as a whole. `chosen` is the engine chosen in Settings: a day another engine
/// scored says so.
pub fn overview(report: &Report, today: &str, chosen: ScorerKind) -> Page {
    let whose = borrowed(Borrowed::Day, report.engine, chosen);
    let mut page = Page { title: day_title(&report.date, today), ..Page::default() };
    let Some(overall) = report.overall() else {
        page.summary = with_whose("No words were scored on this day.", whose);
        return page;
    };
    page.summary = with_whose(
        &format!(
            "{} words counted in {}. A listener would accept {:.0}% of them.",
            report.words,
            if report.clips == 1 { "one clip".to_owned() } else { format!("{} clips", report.clips) },
            (overall * 100.0).floor()
        ),
        whose,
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
            // A practice try can come out weak in another sound, and says so beside its
            // result: this one is the habit.
            heading: "The sound to work on in your speech".into(),
            lead: Some(sound_name(ipa)),
            chart: None,
            note: None,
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
        .filter_map(|occurrence| sentence(&word.word, occurrence, &transcript, &name_of, &clock))
        .collect();
    Page {
        title: word.word.clone(),
        sounds: Some(sounds_text(&word.phones, &marked)),
        summary: word_summary(word),
        say: Some(word.word.clone()),
        practice: Some(word.word.clone()),
        hear_word: true,
        speech: None,
        glossary: None,
        words: None,
        sections: vec![advice(word)],
        sentences,
    }
}

/// Where `word` is in a sentence, in UTF-16 units: a place and a length. A sentence that
/// has it more than once has it marked where it was said at `at_ms`.
fn place_of(word: &str, segment: &StoredSegment, at_ms: i64) -> Option<(usize, usize)> {
    let key = word_key(word);
    let text = segment.text.as_str();
    let inside = |c: char| c.is_alphanumeric() || c == '\'' || c == '\u{2019}';
    let mut written: Vec<(usize, usize)> = Vec::new();
    let mut start = None;
    for (at, c) in text.char_indices().chain([(text.len(), ' ')]) {
        match (start, inside(c)) {
            (None, true) => start = Some(at),
            (Some(from), false) => {
                if word_key(&text[from..at]) == key {
                    written.push((from, at));
                }
                start = None;
            }
            _ => {}
        }
    }
    let said: Vec<i64> = segment.words.iter().filter(|heard| word_key(&heard.word) == key).map(|heard| heard.start_ms).collect();
    let nearest = if said.len() == written.len() {
        (0..said.len()).min_by_key(|&index| (said[index] - at_ms).abs())
    } else {
        // The transcriber cut its words otherwise than they are written: the one as far
        // into the text as the word was into the time.
        let along = (at_ms - segment.start_ms) as f64 / (segment.end_ms - segment.start_ms).max(1) as f64;
        let off = |index: usize| (written[index].0 as f64 / text.len().max(1) as f64 - along).abs();
        (0..written.len()).min_by(|&a, &b| off(a).total_cmp(&off(b)))
    };
    let (from, to) = written[nearest?];
    Some((text[..from].encode_utf16().count(), text[from..to].encode_utf16().count()))
}

fn sentence(
    word: &str,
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
        mark: place_of(word, segment, occurrence.start_ms),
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
        hear_word: false,
        speech: None,
        glossary: None,
        words: None,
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

/// The verdict on a practice try, in words: the engine, the score out of 100, the grade,
/// the sounds to work on, and the try before it and the best one to measure against.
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
    // Said only when it shows in the number: 84.2 after 83.8 is the same 84.
    match attempt.best_before {
        Some(best) if score(attempt.score) > score(best) => text.push_str(" Your best yet for this word."),
        Some(best) => text.push_str(&format!(" Your best: {}.", score(best))),
        None => {}
    }
    text
}

/// How a practice try came out, in a sentence: on the page, and to VoiceOver.
pub fn outcome_text(outcome: &Outcome) -> String {
    match outcome {
        Outcome::Scored(attempt) => attempt_text(attempt),
        Outcome::NothingHeard => "Nothing was heard. Try again, a little closer to the microphone.".into(),
        Outcome::Failed(why) => format!("That try could not be scored: {why}"),
    }
}

/// Whether one of `page`'s sections is about the sound of this name.
fn explains(page: &Page, name: &str) -> bool {
    page.sections.iter().any(|section| section.lead.as_deref() == Some(name))
}

/// The practice try with the longest verdict `page`'s word can have: close, with a try
/// before it and a best, and to work on the two of its sounds whose names are longest. A
/// page keeps room for it under its buttons, so that nothing under them moves as tries
/// come and go.
pub fn fullest_try(page: &Page, scorer: ScorerKind) -> Attempt {
    let phones: Vec<&str> = match &page.sounds {
        Some((text, _)) => text.trim_matches('/').split(' ').filter(|phone| !phone.is_empty()).collect(),
        None => Vec::new(),
    };
    let mut longest: Vec<&str> = Vec::new();
    for phone in &phones {
        if !longest.contains(phone) {
            longest.push(phone);
        }
    }
    longest.sort_by_key(|phone| std::cmp::Reverse(sound_name(phone).len()));
    longest.truncate(2);
    Attempt {
        scorer,
        score: 0.88,
        grade: Grade::Close,
        doubt: None,
        sounds: phones.iter().map(|phone| TriedSound { ipa: (*phone).to_owned(), weak: longest.contains(phone), heard: None }).collect(),
        previous: Some(0.88),
        best_before: Some(0.5),
        pcm: Vec::new(),
    }
}

/// How many of a try's sounds are explained under it: what one more try can hold in mind.
const TRY_ADVICE: usize = 2;

/// How to make the sounds a practice try came out weak in, in the word's order: each
/// sound's name and how it is made. A try goes wrong in a sound the day's speech did not
/// as often as in the same one, and the name alone is no direction. A sound `page` already
/// explains is left to the page.
pub fn attempt_advice(attempt: &Attempt, page: &Page) -> Vec<(String, String)> {
    let mut advice: Vec<(String, String)> = Vec::new();
    for sound in attempt.sounds.iter().filter(|sound| sound.weak) {
        let name = sound_name(&sound.ipa);
        if explains(page, &name) || advice.iter().any(|(known, _)| *known == name) {
            continue;
        }
        if let Some(known) = sounds::lookup(&sound.ipa) {
            advice.push((name, known.how.to_owned()));
        }
    }
    advice.truncate(TRY_ADVICE);
    advice
}

/// The sounds of a practice try as one line, with the ranges of the ones to work on.
pub fn attempt_sounds(attempt: &Attempt) -> (String, Vec<(usize, usize)>) {
    let phones: Vec<String> = attempt.sounds.iter().map(|sound| sound.ipa.clone()).collect();
    let marked: Vec<usize> = attempt.sounds.iter().enumerate().filter(|(_, sound)| sound.weak).map(|(index, _)| index).collect();
    sounds_text(&phones, &marked)
}

fn hundred(rating: f64) -> i64 {
    (rating * 100.0).round() as i64
}

fn parse_day(date: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()
}

/// A day as written under a chart and in a list: "9 Dec".
pub fn short_day(date: &str) -> String {
    parse_day(date).map_or_else(|| date.to_owned(), |day| day.format("%-d %b").to_string())
}

fn long_day(date: &str) -> String {
    parse_day(date).map_or_else(|| date.to_owned(), |day| day.format("%A, %-d %B").to_string())
}

fn count(n: usize, one: &str, many: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {many}") }
}

pub fn stage_name(stage: history::Stage) -> &'static str {
    match stage {
        history::Stage::ToStart => "To start",
        history::Stage::Learning => "In the works",
        history::Stage::Improving => "Getting better",
        history::Stage::Slipping => "Slipping",
        history::Stage::Mastered => "Mastered",
    }
}

/// A chart in words: how many days have a value, and the first and the newest of them.
fn spoken(name: &str, dates: &[&str], values: &[Option<f64>]) -> String {
    let with: Vec<(&str, f64)> = dates.iter().zip(values).filter_map(|(date, value)| Some((*date, (*value)?))).collect();
    match (with.first(), with.last()) {
        (Some(first), Some(last)) if with.len() > 1 => format!(
            "{name}: {} with a value, from {} on {} to {} on {}.",
            count(with.len(), "day", "days"),
            hundred(first.1),
            short_day(first.0),
            hundred(last.1),
            short_day(last.0)
        ),
        (Some(only), _) => format!("{name}: {} on {}.", hundred(only.1), short_day(only.0)),
        _ => format!("{name}: nothing yet."),
    }
}

/// The Summary: how the person's speech goes over the weeks, by `scorer`'s numbers. The
/// window adds the chart of speech and the words of its stretch (`speech`, `words_part`).
/// `chosen` is the engine chosen in Settings: another one's history says whose it is.
/// `keeping`: whether a history of words is kept.
pub fn summary_page(standing: &Standing, scorer: ScorerKind, chosen: ScorerKind, keeping: bool) -> Page {
    let mut page = Page { title: "Summary".into(), ..Page::default() };
    let Some(first) = standing.days.first() else {
        page.summary = "Nothing is kept yet. Practise a word, or wait for tonight's run: the numbers start with the \
                        first of either."
            .into();
        return page;
    };
    page.summary = format!("Scored by {}. Kept since {}.", scorer.name(), long_day(&first.date));
    if !keeping {
        page.summary.push_str(" A history of words is turned off in Settings, so no word is followed from here on.");
    }
    page.summary = with_whose(&page.summary, borrowed(Borrowed::History, scorer, chosen));

    page
}

/// A word's history, for its page: its stage, its speech and its practice by the day as a
/// chart, and what practice and speech came to in words.
fn history_section(word: &WordStanding, scorer: ScorerKind, today: &str) -> Section {
    let practised: Vec<&history::WordDay> = word.days.iter().filter(|day| day.tries > 0).collect();
    let tries = count(word.tries as usize, "try", "tries");
    let mut text = match (practised.len(), word.first, word.latest, word.best) {
        (0, ..) => "Not practised yet.".to_owned(),
        (1, _, Some(latest), Some(best)) => {
            format!("Practised on one day: {tries}, {} on average, the best {}.", hundred(latest), hundred(best))
        }
        (days, Some(first), Some(latest), Some(best)) => format!(
            "Practised on {days} days, {tries}: {} on the first day and {} on the last. Your best try: {}.",
            hundred(first),
            hundred(latest),
            hundred(best)
        ),
        _ => String::new(),
    };
    if word.said > 0 {
        text.push_str(&format!(" In your speech it was weak {} of the {} times it was counted.", word.weak, word.said));
    }
    if let Some((date, said, weak)) = &word.since {
        let how = match (*said, *weak) {
            (1, 0) => "said once, and not weak".to_owned(),
            (said, 0) => format!("said {said} times, none of them weak"),
            (said, weak) => format!("weak {weak} of {said} times"),
        };
        text.push_str(&format!(" After your last practice, on {}: {how}.", long_day(date)));
    }
    let chart = word_chart(word, scorer, today);
    let note = chart.as_ref().map(|_| {
        format!(
            "The bars are how often the word came out right in each day's speech, out of 100. The line is your best \
             practice try of the day, as {} rated it; the dashed line is a clean try ({}).",
            scorer.name(),
            hundred(scorer.clean_rating())
        )
    });
    Section { heading: "Your history".into(), lead: Some(stage_name(word.stage).to_owned()), chart, note, text }
}

/// A word's chart goes back this many days: the days it is being worked on.
const WORD_CHART_DAYS: i64 = 30;

/// A word by the day, in the manner of the Summary's chart of speech: a bar for each day
/// it was said, as high as the share of the times it came out right, and over the bars a
/// line through each day's best practice try. Speech is a count of verdicts and practice a
/// rating: the two are not one measure, and are drawn as two kinds of mark for it. Every
/// day up to `today` has a slot, so that a day of practice shows where it is in the week.
/// `None` when the word has nothing in the days shown.
fn word_chart(word: &WordStanding, scorer: ScorerKind, today: &str) -> Option<Chart> {
    let today = parse_day(today)?;
    let first = word.days.iter().filter_map(|day| parse_day(&day.date)).min()?;
    let from = first.max(today - chrono::Duration::days(WORD_CHART_DAYS - 1));
    let dates: Vec<String> = from.iter_days().take_while(|day| *day <= today).map(|day| day.format("%Y-%m-%d").to_string()).collect();
    let on = |date: &str| word.days.iter().find(|day| day.date == date);
    let right: Vec<Option<f64>> = dates.iter().map(|date| on(date).and_then(history::WordDay::right)).collect();
    let best: Vec<Option<f64>> = dates.iter().map(|date| on(date).filter(|day| day.tries > 0).and_then(|day| day.best)).collect();
    if right.iter().chain(&best).all(Option::is_none) {
        return None;
    }
    // A name under every day of a week or less; under a longer stretch, under today and
    // each day a whole number of weeks before it.
    let last = dates.len() - 1;
    let ticks = (0..dates.len())
        .filter(|slot| dates.len() <= 7 || (last - slot).is_multiple_of(7))
        .map(|slot| (slot, short_day(&dates[slot])))
        .collect();
    let names: Vec<&str> = dates.iter().map(String::as_str).collect();
    Some(Chart {
        low: 0.0,
        high: 1.0,
        mark: Some(scorer.clean_rating()),
        ticks,
        graded: Some((0.0, 1.0)),
        spoken: format!(
            "{} {}",
            spoken("Right in your speech, out of 100", &names, &right),
            spoken("Best practice try", &names, &best)
        ),
        values: right,
        line: best,
        ..Chart::default()
    })
}

/// The page of a bookmarked word that has no history and is not in the day's list.
fn plain_word_page(word: &str) -> Page {
    Page {
        title: word.to_owned(),
        summary: "Not said weak in what is kept, and not practised yet.".into(),
        say: Some(word.to_owned()),
        practice: Some(word.to_owned()),
        ..Page::default()
    }
}

/// The page of a word that was looked for: every time it is still kept, the weak ones
/// first. `clock` writes the day as well as the time, since they are of many days.
pub fn found_word_page(
    word: &FocusWord,
    transcript: impl Fn(i64) -> Option<StoredTranscript>,
    name_of: impl Fn(&str) -> String,
    clock: impl Fn(UnixMillis) -> String,
) -> Page {
    let times = |n: u32| if n == 1 { "once".to_owned() } else { format!("{n} times") };
    let marked: Vec<usize> = match &word.trouble {
        Trouble::Sound { index, .. } if word.weak > 0 => vec![*index],
        _ => Vec::new(),
    };
    let sentences = word.occurrences.iter().take(8).filter_map(|occurrence| sentence(&word.word, occurrence, &transcript, &name_of, &clock)).collect();
    Page {
        title: word.word.clone(),
        sounds: Some(sounds_text(&word.phones, &marked)),
        summary: match word.weak {
            0 => format!("Said {} in what is kept, and never weak.", times(word.said)),
            weak => format!("Said {} in what is kept, and weak {}.", times(word.said), times(weak)),
        },
        say: Some(word.word.clone()),
        practice: Some(word.word.clone()),
        hear_word: true,
        sections: if word.weak > 0 { vec![advice(word)] } else { Vec::new() },
        sentences,
        ..Page::default()
    }
}

/// The page of a sentence that was found: the sentence, with the one before it and the one
/// after it, each to be played.
pub fn found_sentence_page(
    found: &FoundSentence,
    transcript: Option<&StoredTranscript>,
    name_of: impl Fn(&str) -> String,
    clock: impl Fn(UnixMillis) -> String,
) -> Page {
    let when = clock(found.clip_started_at + found.start_ms);
    let source = match found.bundle_id.as_deref() {
        Some(app) => format!("{} · {when}", name_of(app)),
        None => when,
    };
    let around: Vec<Sentence> = match transcript {
        Some(transcript) => {
            let first = found.segment.saturating_sub(1);
            transcript
                .segments
                .iter()
                .enumerate()
                .skip(first)
                .take(found.segment - first + 2)
                .map(|(index, segment)| Sentence {
                    text: segment.text.trim().to_owned(),
                    mark: None,
                    source: if index == found.segment { source.clone() } else { clock(found.clip_started_at + segment.start_ms) },
                    clip_id: found.clip_id,
                    start_ms: segment.start_ms,
                    end_ms: segment.end_ms,
                    word_start_ms: segment.start_ms,
                    word_end_ms: segment.end_ms,
                })
                .collect()
        }
        None => Vec::new(),
    };
    Page { title: "As you said it".into(), summary: source, sentences: around, ..Page::default() }
}

/// When a search finds nothing.
pub fn nothing_found_page(query: &str, days: u32) -> Page {
    Page {
        title: "Nothing found".into(),
        summary: format!(
            "“{query}” is not among the words scored or in what was written down of your speech. What is kept goes back {}.",
            if days == 1 { "one day".to_owned() } else { format!("{days} days") }
        ),
        ..Page::default()
    }
}

/// The page of a word that is not in the day's list: one from the history, to practise again.
fn again_page(word: &WordStanding, scorer: ScorerKind, today: &str) -> Page {
    let summary = match (word.stage, &word.last_practised) {
        (history::Stage::ToStart, _) => format!("Weak {} of the {} times it was counted in your speech, and not practised yet.", word.weak, word.said),
        (stage, Some(date)) => format!("{}. Last practised on {}.", stage_name(stage), long_day(date)),
        (stage, None) => format!("{}.", stage_name(stage)),
    };
    Page {
        title: word.word.clone(),
        summary,
        say: Some(word.word.clone()),
        practice: Some(word.word.clone()),
        sections: vec![history_section(word, scorer, today)],
        ..Page::default()
    }
}

/// A word's page, from whatever is known of the word. `said` is its page from what is kept
/// of its speech (the day's list, or every time it is still kept), when anything is;
/// `history` is what the history has of it, and whose ratings those are. A word of the
/// history alone gets the page of a word to practise again, and a word nothing is known of
/// its name and the buttons. `today` is where the history's chart ends.
pub fn word_with_history(
    word: &str,
    said: Option<Page>,
    history: Option<(&WordStanding, ScorerKind)>,
    engines: Engines,
    today: &str,
) -> Page {
    let Some((history, rated)) = history else { return said.unwrap_or_else(|| plain_word_page(word)) };
    let mut section = history_section(history, rated, today);
    section.text = with_whose(&section.text, rated_by(rated, engines));
    match said {
        Some(mut page) => {
            page.sections.push(section);
            page
        }
        None => Page { sections: vec![section], ..again_page(history, rated, today) },
    }
}

/// The practice of the page's word: the try that is on its way, and the last one that has
/// its result. `R` is the open microphone, which closes when it is let go of.
///
/// A try's result comes seconds after its recording ended, on another thread's word, and
/// the page may be another's by then, or a later try may be on its way: a result is taken
/// only from the try that is waited for.
#[derive(Debug)]
pub struct Practice<R> {
    /// The try on its way: which of the tries it is, its word, and the microphone while it
    /// is open. After that the try is being scored.
    pending: Option<(u64, String, Option<R>)>,
    /// The last try that has its result, and the word it was of.
    last: Option<(String, Outcome)>,
}

impl<R> Default for Practice<R> {
    fn default() -> Self {
        Self { pending: None, last: None }
    }
}

impl<R> Practice<R> {
    /// A try of `word` has begun: the one before it, if its result is still out, is no
    /// longer waited for.
    pub fn begin(&mut self, number: u64, word: String, recording: R) {
        self.pending = Some((number, word, Some(recording)));
    }

    /// Closes the microphone of the try being recorded; its result is still waited for.
    /// `false` when nothing was being recorded.
    pub fn stop(&mut self) -> bool {
        self.pending.as_mut().and_then(|(_, _, recording)| recording.take()).is_some()
    }

    /// A try of `word` could not begin, and why is what there is to show of it.
    pub fn refuse(&mut self, word: String, why: Outcome) {
        self.pending = None;
        self.last = Some((word, why));
    }

    /// The result of try `number` is here. `false`: nobody waits for it, and it is dropped.
    pub fn arrived(&mut self, number: u64, outcome: Outcome) -> bool {
        match self.pending.take_if(|(waited, _, _)| *waited == number) {
            Some((_, word, _)) => {
                self.last = Some((word, outcome));
                true
            }
            None => false,
        }
    }

    /// The page is `word`'s now, or no word's: a try of another word goes, its microphone
    /// closed and its result not waited for.
    pub fn keep_to(&mut self, word: Option<&str>) {
        self.pending.take_if(|(_, tried, _)| Some(tried.as_str()) != word);
        self.last.take_if(|(tried, _)| Some(tried.as_str()) != word);
    }

    /// Whether the microphone is open.
    pub fn is_recording(&self) -> bool {
        matches!(self.pending, Some((_, _, Some(_))))
    }

    /// Whether a try is on its way: being recorded, or being scored.
    pub fn is_awaited(&self) -> bool {
        self.pending.is_some()
    }

    /// The last try that has its result.
    pub fn last(&self) -> Option<&Outcome> {
        self.last.as_ref().map(|(_, outcome)| outcome)
    }
}

/// What the app is doing behind the window, or needs before it can do anything.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Work {
    #[default]
    Idle,
    Installing(String),
    Scoring(Option<Progress>),
}

/// What the button at the foot of the list does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FootAction {
    /// Installs what the engine chosen still needs.
    Install,
    /// Has the clips that wait scored now.
    Score,
}

/// The line at the foot of the list, and the button under it when one shows: its title and
/// what it does. Clips that wait are said on the button that scores them, and take no
/// line. `waiting`: how many, and whether all of them are today's, which is said when it
/// is so; after a night without a run or a change of engine, older ones wait too.
pub fn footer(
    work: &Work,
    missing: Option<Missing>,
    waiting: (i64, bool),
    problem: Option<&str>,
) -> (String, Option<(String, FootAction)>) {
    let installed = missing.is_none();
    let (waiting, today) = waiting;
    let score = || {
        let title = match (waiting, today) {
            (1, true) => "Score Today’s Clip".to_owned(),
            (1, false) => "Score 1 Clip".to_owned(),
            (n, true) => format!("Score Today’s {n} Clips"),
            (n, false) => format!("Score {n} Clips"),
        };
        (waiting > 0).then_some((title, FootAction::Score))
    };
    let install = || Some(("Install".to_owned(), FootAction::Install));
    match work {
        Work::Installing(step) => (format!("Installing: {step}…"), None),
        Work::Scoring(None) => ("Starting the engines…".into(), None),
        Work::Scoring(Some(progress)) => {
            let what = if progress.stage == Stage::Transcribing { "Transcribing" } else { "Scoring" };
            (format!("{what} clip {} of {}…", progress.done + 1, progress.of), None)
        }
        Work::Idle => match (problem, installed, waiting) {
            (Some(problem), false, _) => (problem.to_owned(), install()),
            (Some(problem), true, _) => (problem.to_owned(), score()),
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
                install(),
            ),
            (None, true, _) => (String::new(), score()),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sov_core::db::{StoredSegment, StoredWord};
    use sov_core::report::ACCEPT;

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
            engine: ScorerKind::Pronunciada,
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

    fn lists(bookmarks: &[&str], again: &[&str]) -> Lists {
        Lists { bookmarks: bookmarks.iter().map(|word| (*word).to_owned()).collect(), again: again.iter().map(|word| (*word).to_owned()).collect(), found: None }
    }

    #[test]
    fn the_list_is_the_day_then_the_words_under_their_levels_then_the_sounds() {
        let report = report(
            vec![focus("think", 1, th()), focus("method", 1, th()), focus("already", 4, Trouble::Whole)],
            vec![habit()],
        );
        use Row::*;
        let (day, none) = (Some(&report), Lists::default());
        assert_eq!(rows(day, false, &none, 10), [Day, Bookmarks, Level(1), Word(0), Word(1), Level(4), Word(2), SoundsHeading, Sound(0)]);
        // No more words than asked for, and no heading for a level that has none of them.
        assert_eq!(rows(day, false, &none, 2), [Day, Bookmarks, Level(1), Word(0), Word(1), SoundsHeading, Sound(0)]);
        assert_eq!(first_choice(&rows(day, false, &none, 10)), 3);

        let title = |row| row_title(day, &none, "2026-12-08", 10, row);
        assert_eq!(title(Day), "Yesterday", "the day's row is named after its day");
        assert_eq!(title(Level(1)), "Level 1 · every time");
        assert_eq!(title(Level(4)), "Level 4 · once");
        assert_eq!(title(Word(1)), "method");
        assert_eq!(title(Sound(0)), "th as in think");

        let quiet = self::report(vec![], vec![]);
        assert_eq!(rows(Some(&quiet), false, &none, 10), [Day, Bookmarks]);
        assert_eq!(first_choice(&rows(Some(&quiet), false, &none, 10)), 0);
        assert!(self::rows(None, false, &Lists::default(), 10).is_empty(), "nothing at all: no list");
    }

    #[test]
    fn a_row_is_an_anchor_a_heading_a_button_or_something_of_the_persons_own() {
        use Row::*;
        // The anchors have symbols, are places, and lead the list; a search has none.
        for row in [Summary, Day, Bookmarks] {
            assert!(row.is_anchor() && row.symbol().is_some() && row.is_place() && !row.is_heading() && !row.is_content(), "{row:?}");
        }
        assert_eq!(anchors(&[Summary, Day, Bookmarks, Level(1), Word(0)]), 3);
        assert_eq!(anchors(&[Bookmarks, AgainHeading, Again(0)]), 1);
        assert_eq!(anchors(&[FoundWordsHeading, FoundWord(0)]), 0);
        // What is the person's own is set in the page's face, and is a place.
        for row in [Word(0), Sound(0), Again(0), FoundWord(0), FoundSentence(0)] {
            assert!(row.is_content() && row.is_place() && row.symbol().is_none() && !row.is_anchor() && !row.is_heading(), "{row:?}");
        }
        // A heading is no place, and neither is the button under the day's words.
        for row in [Level(2), SoundsHeading, AgainHeading, FoundWordsHeading, FoundSentencesHeading] {
            assert!(row.is_heading() && !row.is_place() && !row.is_content() && !row.is_anchor(), "{row:?}");
        }
        assert!(!More.is_place() && !More.is_heading() && !More.is_content());
    }

    #[test]
    fn the_arrow_keys_cross_between_the_anchors_and_the_first_place_under_them() {
        use Row::*;
        let list = [Summary, Day, Bookmarks, Level(1), Word(0), Word(1)];
        assert_eq!(crossing(&list, 2, true), Some(4), "down from the last anchor, past the heading");
        assert_eq!(crossing(&list, 4, false), Some(2), "and up again");
        // Every other key stays in the table it was pressed in.
        for (chosen, down) in [(0, true), (1, true), (1, false), (2, false), (4, true), (5, false), (5, true)] {
            assert_eq!(crossing(&list, chosen, down), None, "{chosen} {down}");
        }
        // Nothing under the anchors, or no anchors over what a search found: nowhere to cross to.
        assert_eq!(crossing(&[Summary, Bookmarks], 1, true), None);
        assert_eq!(crossing(&[Bookmarks, AgainHeading], 0, true), None);
        assert_eq!(crossing(&[FoundWordsHeading, FoundWord(0)], 1, false), None);
        assert_eq!(crossing(&[], 0, true), None);
    }

    #[test]
    fn a_long_day_has_a_button_that_lengthens_the_list_and_then_shortens_it() {
        let words: Vec<FocusWord> = (0..12).map(|index| focus(&format!("word{index}"), 4, Trouble::Whole)).collect();
        let long = report(words, vec![]);
        use Row::*;
        let short = rows(Some(&long), false, &Lists::default(), 10);
        // The day, the bookmarks, the level's heading, ten words and the button.
        assert_eq!(short.len(), 2 + 1 + 10 + 1);
        assert_eq!(short.last(), Some(&More));
        assert_eq!(rows(Some(&long), false, &Lists::default(), 20).len(), 2 + 1 + 12 + 1);
        assert_eq!((more_title(10), more_title(20)), ("Show 20 Words".to_owned(), "Show 10 Words".to_owned()));
        assert_eq!((other_length(10), other_length(20)), (20, 10), "which is what the button then does");
        // A day with no more words than the short list has nothing to lengthen.
        let day = report(vec![focus("think", 1, th())], vec![]);
        assert!(!rows(Some(&day), false, &Lists::default(), 10).contains(&More));
    }

    #[test]
    fn the_places_visited_are_gone_back_and_forward_along() {
        let place = |word: &str| Place { date: Some("2026-12-08".into()), query: String::new(), target: Target::Word(word.into()) };
        let mut trail = Trail::default();
        assert!(!trail.can_go_back() && !trail.can_go_forward() && trail.back().is_none());
        for word in ["think", "method", "method", "already"] {
            trail.visit(place(word));
        }
        assert_eq!(trail.back(), Some(place("method")), "the same place twice is one place");
        assert_eq!(trail.back(), Some(place("think")));
        assert!(!trail.can_go_back() && trail.can_go_forward());
        assert_eq!(trail.forward(), Some(place("method")));
        // Somewhere new from the middle: what was ahead is dropped.
        trail.visit(place("three"));
        assert!(!trail.can_go_forward());
        assert_eq!(trail.back(), Some(place("method")));
        // Arriving by going back is not a visit.
        trail.visit(place("method"));
        assert!(trail.can_go_forward());
    }

    #[test]
    fn a_place_is_found_again_by_what_it_holds() {
        let day = report(vec![focus("think", 1, th()), focus("method", 1, th())], vec![habit()]);
        let lists = lists(&["method", "thorough"], &["version"]);
        let rows = rows(Some(&day), true, &lists, 10);
        use Row::*;
        assert_eq!(rows, [Summary, Day, Bookmarks, Level(1), Word(0), Word(1), SoundsHeading, Sound(0), AgainHeading, Again(0)]);
        let target = |row| target_of(Some(&day), &lists, row);
        assert_eq!(target(Word(1)), Some(Target::Word("method".into())));
        assert_eq!(target(Bookmarks), Some(Target::Bookmarks));
        assert_eq!(target(Sound(0)), Some(Target::Sound("θ".into())));
        assert_eq!((target(Level(1)), target(More)), (None, None));
        let find = |target: Target| row_of(Some(&day), &lists, &rows, &target);
        assert_eq!(find(Target::Bookmarks), Some(2));
        assert_eq!(find(Target::Marked("method".into())), Some(2), "a word opened from the bookmarks is under them, though the day lists it too");
        assert_eq!(find(Target::Again("method".into())), Some(5), "no longer to practise again: found in the day's list");
        assert_eq!(find(Target::Summary), Some(0));
        assert_eq!(find(Target::Word("gone".into())), None);
    }

    /// The second sentence of clip 7, as a search finds it.
    fn found_sentence() -> FoundSentence {
        FoundSentence {
            clip_id: 7,
            segment: 1,
            text: "I think the method works.".into(),
            start_ms: 2_000,
            end_ms: 3_800,
            clip_started_at: 1_000_000,
            bundle_id: Some("com.anthropic.claudefordesktop".into()),
        }
    }

    #[test]
    fn a_search_shows_what_it_found_in_place_of_the_list() {
        use sov_core::search::{Found, FoundWord};
        let found = Found { query: "think".into(), words: vec![FoundWord { word: "think".into(), said: 3 }], sentences: vec![found_sentence()] };
        let lists = Lists { found: Some(found), ..lists(&["method"], &["version"]) };
        let day = report(vec![focus("think", 1, th())], vec![habit()]);
        use Row::*;
        let rows = rows(Some(&day), true, &lists, 10);
        assert_eq!(rows, [FoundWordsHeading, FoundWord(0), FoundSentencesHeading, FoundSentence(0)]);
        assert_eq!(first_choice(&rows), 1);
        assert_eq!(row_title(Some(&day), &lists, "", 10, FoundSentence(0)), "I think the method works.");
        assert_eq!(target_of(Some(&day), &lists, FoundSentence(0)), Some(Target::FoundSentence(7, 1)));

        let nothing = Lists { found: Some(Found::default()), ..Lists::default() };
        assert!(self::rows(Some(&day), true, &nothing, 10).is_empty());
        let page = nothing_found_page("xyz", 7);
        assert!(page.summary.starts_with("“xyz” is not among") && page.summary.ends_with("goes back 7 days."), "{}", page.summary);
        assert!(nothing_found_page("xyz", 1).summary.ends_with("goes back one day."));
    }

    #[test]
    fn a_sentence_that_was_found_is_shown_with_the_one_before_it_and_the_one_after() {
        let sentence = found_sentence();
        let segment = |text: &str, start_ms| StoredSegment { start_ms, end_ms: start_ms + 1_800, text: text.into(), confidence: 0.9, words: Vec::<StoredWord>::new() };
        let transcript = StoredTranscript {
            clip_id: 7,
            text: String::new(),
            segments: vec![segment("First.", 0), segment("I think the method works.", 2_000), segment("Third.", 4_000), segment("Fourth.", 6_000)],
            confidence: 0.9,
            model: "test".into(),
        };
        let page = found_sentence_page(&sentence, Some(&transcript), |_| "Claude".into(), |at| format!("t{at}"));
        assert_eq!(page.summary, "Claude · t1002000");
        let texts: Vec<&str> = page.sentences.iter().map(|sentence| sentence.text.as_str()).collect();
        assert_eq!(texts, ["First.", "I think the method works.", "Third."]);
        assert_eq!((page.sentences[1].start_ms, page.sentences[1].end_ms, page.hear_word), (2_000, 3_800, false));
        assert!(page.practice.is_none());
        // Only the one that was looked for says which app it was for.
        let sources: Vec<&str> = page.sentences.iter().map(|sentence| sentence.source.as_str()).collect();
        assert_eq!(sources, ["t1000000", "Claude · t1002000", "t1004000"]);
        // The first sentence of a clip has none before it, and a clip whose transcript went has none at all.
        let first = FoundSentence { segment: 0, ..sentence.clone() };
        assert_eq!(found_sentence_page(&first, Some(&transcript), |_| "Claude".into(), |at| format!("t{at}")).sentences.len(), 2);
        assert!(found_sentence_page(&sentence, None, |_| "Claude".into(), |at| format!("t{at}")).sentences.is_empty());
    }

    #[test]
    fn a_word_looked_for_shows_every_time_it_is_kept_and_says_so_when_it_was_never_weak() {
        let transcript = |_| None;
        let never = FocusWord { weak: 0, weak_today: 0, said: 4, weak_phones: vec![0, 0, 0, 0], trouble: Trouble::Whole, ..focus("think", 4, Trouble::Whole) };
        let page = found_word_page(&never, transcript, |_| String::new(), |_| String::new());
        assert_eq!(page.summary, "Said 4 times in what is kept, and never weak.");
        assert!(page.sections.is_empty() && page.hear_word);
        assert_eq!(page.sounds, Some(("/θ ɪ ŋ k/".into(), vec![])), "nothing to mark");
        assert_eq!((page.practice.as_deref(), page.say.as_deref()), (Some("think"), Some("think")));

        let weak = found_word_page(&focus("think", 1, th()), transcript, |_| String::new(), |_| String::new());
        assert_eq!(weak.summary, "Said 7 times in what is kept, and weak 5 times.");
        assert_eq!(weak.sections.len(), 1);
        assert_eq!(plain_word_page("morning").practice.as_deref(), Some("morning"));
    }

    /// A day's practice of a word: every try, in the order made.
    fn tried(date: &str, word: &str, ratings: &[f64]) -> history::WordDay {
        history::WordDay {
            date: date.into(),
            engine: "pronunciada".into(),
            word: word.into(),
            said: 0,
            weak: 0,
            tries: ratings.len() as u32,
            rating_sum: ratings.iter().sum(),
            best: ratings.iter().copied().reduce(f64::max),
            last: ratings.last().copied(),
        }
    }

    fn spoken_on(date: &str, word: &str, said: u32, weak: u32) -> history::WordDay {
        history::WordDay { said, weak, ..tried(date, word, &[]) }
    }

    fn standing(rows: &[history::WordDay], goal: u32) -> Standing {
        let totals = [
            history::DayTotal { date: "2026-12-08".into(), engine: "pronunciada".into(), words: 200, accepted: 150, rating_sum: 164.0, rated: 200 },
            history::DayTotal { date: "2026-12-10".into(), engine: "pronunciada".into(), words: 100, accepted: 81, rating_sum: 88.0, rated: 100 },
        ];
        history::standing("pronunciada", rows, &totals, "2026-12-11", goal, ScorerKind::Pronunciada.clean_rating())
    }

    fn weeks() -> Vec<history::WordDay> {
        vec![
            tried("2026-12-09", "report", &[0.70, 0.72]),
            tried("2026-12-10", "report", &[0.80, 0.88]),
            tried("2026-12-09", "version", &[0.87]),
            tried("2026-12-10", "version", &[0.80]),
            tried("2026-12-09", "never", &[0.86]),
            tried("2026-12-10", "never", &[0.90]),
            spoken_on("2026-12-10", "thorough", 4, 3),
            tried("2026-12-11", "right", &[0.76, 0.80]),
        ]
    }

    #[test]
    fn the_words_to_practise_again_are_those_no_other_list_has() {
        let mut standing = standing(&weeks(), 2);
        assert_eq!(standing.next, ["version", "report", "thorough"]);
        let day = report(vec![focus("thorough", 1, th())], vec![habit()]);
        assert_eq!(again(Some(&day), &standing, 10), ["version", "report"], "thorough is in the day's list already");
        standing.bookmarks = vec!["report".into()];
        let again = again(Some(&day), &standing, 10);
        assert_eq!(again, ["version", "report"], "a bookmark does not take a word off the list: the bookmarks are a page of their own");

        use Row::*;
        let lists = Lists { bookmarks: standing.bookmarks.clone(), again, found: None };
        let rows = rows(Some(&day), true, &lists, 10);
        assert_eq!(rows, [Summary, Day, Bookmarks, Level(1), Word(0), SoundsHeading, Sound(0), AgainHeading, Again(0), Again(1)]);
        assert_eq!(first_choice(&rows), 4, "the day's first word");
        let title = |row| row_title(Some(&day), &lists, "", 10, row);
        assert_eq!((title(Again(0)), title(AgainHeading)), ("version".to_owned(), "Practise again".to_owned()));
        assert_eq!((title(Summary), title(Bookmarks)), ("Summary".to_owned(), "Bookmarks".to_owned()));

        // An engine with a history and no scored day: the summary, the bookmarks and the list.
        let own = Lists { again: vec!["a".into(), "b".into()], ..Lists::default() };
        let rows = self::rows(None, true, &own, 10);
        assert_eq!(rows, [Summary, Bookmarks, AgainHeading, Again(0), Again(1)]);
        assert_eq!(first_choice(&rows), 3, "a word to practise again");
    }

    #[test]
    fn the_summary_says_whose_numbers_it_shows_and_since_when() {
        let page = summary_page(&standing(&weeks(), 2), ScorerKind::Pronunciada, ScorerKind::Pronunciada, true);
        assert_eq!(page.title, "Summary");
        assert_eq!(page.summary, "Scored by Pronunciada. Kept since Tuesday, 8 December.");
        assert!(page.sections.is_empty(), "the page is the chart of speech and the words of its stretch");

        let nothing = history::standing("pronunciada", &[], &[], "2026-12-11", 10, 0.85);
        let page = summary_page(&nothing, ScorerKind::Pronunciada, ScorerKind::Pronunciada, true);
        assert!(page.summary.starts_with("Nothing is kept yet."), "{}", page.summary);
        assert!(page.words.is_none() && page.sections.is_empty());

        let off = summary_page(&standing(&weeks(), 2), ScorerKind::Pronunciada, ScorerKind::Pronunciada, false);
        assert!(off.summary.ends_with("turned off in Settings, so no word is followed from here on."), "{}", off.summary);
        // A history names its engine; one that names none known is taken for the chosen one's.
        let (first, second) = (ScorerKind::Pronunciada, ScorerKind::OpenPronounce);
        let named = |engine: &str| history::standing(engine, &[], &[], "2026-12-11", 10, 0.85);
        assert_eq!((engine_of(&named("openpronounce"), first), engine_of(&named("?"), first)), (second, first));
        // Another engine's history than the chosen one's says whose it is, after all else.
        let other = summary_page(&standing(&weeks(), 2), ScorerKind::Pronunciada, ScorerKind::OpenPronounce, true);
        assert_eq!(
            other.summary,
            "Scored by Pronunciada. Kept since Tuesday, 8 December. OpenPronounce, chosen in Settings, has no history \
             yet: this is Pronunciada's."
        );
    }

    #[test]
    fn the_summarys_words_are_worded_by_speech_with_practice_as_a_mark() {
        let listed = |word: &str, said, weak, before_said, before_weak, practised| trend::WordTrend {
            word: word.into(),
            said,
            weak,
            before_said,
            before_weak,
            practised,
        };
        let words = trend::Words {
            rank: WordRank::Weakest,
            words: vec![listed("kind", 9, 3, 105, 48, true), listed("like", 21, 5, 114, 17, false), listed("settings", 4, 3, 0, 0, false)],
            counted: 890,
            accepted: 772,
            before_counted: 4069,
            before_accepted: 3310,
        };
        let part = words_part(&words, Span::Day, 2);
        assert_eq!(part.detail, "87 of every 100 words came out right in the day, 81 in the day before.");
        assert_eq!((part.rows.len(), part.more), (2, 1), "as many as asked for, and how many are left");
        let kind = &part.rows[0];
        assert_eq!((kind.value.as_str(), kind.count.as_str(), kind.practised), ("67", "weak 3 of 9", true));
        assert_eq!(kind.before.map(hundred), Some(54));
        assert_eq!(kind.spoken, "kind: right 67 of 100 times, up from 54 in the day before; weak 3 of 9 times; practised in the day");
        assert_eq!(part.rows[1].spoken, "like: right 76 of 100 times, down from 85 in the day before; weak 5 of 21 times");
        assert!(part.note.contains("A dot after a word: you practised it in the day."));

        let all = words_part(&words, Span::Week, 20);
        assert_eq!((all.rows.len(), all.more), (3, 0));
        assert_eq!(all.rows[2].before, None);
        assert_eq!(all.rows[2].spoken, "settings: right 25 of 100 times, not said in the week before; weak 3 of 4 times");
        assert_eq!((rank_name(WordRank::Weakest), rank_name(WordRank::Changed)), ("Weak Most Often", "Changed Most"));

        let nothing = trend::Words { words: Vec::new(), counted: 0, accepted: 0, before_counted: 0, before_accepted: 0, ..words };
        let part = words_part(&nothing, Span::Week, 20);
        assert_eq!((part.detail.as_str(), part.rows.len()), ("No speech of this week is scored yet.", 0));
    }

    #[test]
    fn a_word_opened_from_the_summary_is_under_the_summary() {
        use Row::*;
        let rows = [Summary, Day, Bookmarks];
        let lists = Lists::default();
        assert_eq!(row_of(None, &lists, &rows, &Target::Listed("kind".into())), Some(0));
        assert_eq!(row_of(None, &lists, &rows, &Target::Marked("kind".into())), Some(2));
    }

    fn day(text: &str) -> NaiveDate {
        NaiveDate::parse_from_str(text, "%Y-%m-%d").unwrap()
    }

    fn hour(hour: u32) -> String {
        format!("{hour}h")
    }

    #[test]
    fn the_chart_of_speech_names_its_stretch_its_average_and_its_bars() {
        // Rated 82 on the 8th (200 words) and 88 on the 10th (100 words); today is the 11th.
        let standing = standing(&[], 2);
        let scorer = ScorerKind::Pronunciada;
        let week = sov_core::trend::trend(Span::Week, day("2026-12-11"), day("2026-12-11"), &standing.days, &[], chrono::Weekday::Mon);
        let shown = speech(&week, scorer, &hour, 7, true);
        assert_eq!((shown.period.as_str(), shown.value.as_str()), ("7 – 13 December 2026", "84"));
        assert_eq!(shown.detail, "average of the week · 300 words on 2 days");
        assert_eq!(shown.chart.values, [None, Some(0.82), None, Some(0.88), None, None, None]);
        let names: Vec<&str> = shown.chart.ticks.iter().map(|(_, name)| name.as_str()).collect();
        assert_eq!(names, ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]);
        // One scale whatever the stretch; red thirty points under a fluent voice, green at it.
        assert_eq!((shown.chart.low, shown.chart.high, shown.chart.mark), (0.5, 1.0, Some(0.9)));
        let (red, green) = shown.chart.graded.unwrap();
        assert!((red - 0.6).abs() < 1e-9 && (green - 0.9).abs() < 1e-9);
        assert!(shown.chart.tall && shown.chart.line.is_empty());
        assert_eq!(shown.chart.spoken, "Your speech, 7 – 13 December 2026: 84 on average over 2 days. Lowest 82 (Tuesday), highest 88 (Thursday).");
        assert!((shown.grade.unwrap() - 0.8).abs() < 1e-9);
        assert!(!shown.earlier && !shown.later);

        let of = |span, at: &str, today: &str| sov_core::trend::trend(span, day(at), day(today), &standing.days, &[], chrono::Weekday::Mon);
        let year = speech(&of(Span::Year, "2026-12-11", "2026-12-11"), scorer, &hour, 7, true);
        assert_eq!((year.period.as_str(), year.chart.ticks.len(), year.chart.ticks[11].1.as_str()), ("2026", 12, "Dec"));
        assert_eq!(year.detail, "average of the year · 300 words on 2 days");
        let month = speech(&of(Span::Month, "2026-12-11", "2026-12-11"), scorer, &hour, 7, true);
        let names: Vec<&str> = month.chart.ticks.iter().map(|(_, name)| name.as_str()).collect();
        assert_eq!((month.period.as_str(), names), ("December 2026", vec!["1", "8", "15", "22", "29"]));
        assert_eq!(speech(&of(Span::Week, "2026-12-30", "2027-01-02"), scorer, &hour, 7, true).period, "28 December 2026 – 3 January 2027");
    }

    #[test]
    fn a_day_is_shown_by_the_hour_and_says_so_when_its_hours_are_gone() {
        let standing = standing(&[], 2);
        let scorer = ScorerKind::Pronunciada;
        let hours = [
            history::HourPoint { hour: 9, score_sum: 90.0, score_words: 100 },
            history::HourPoint { hour: 21, score_sum: 70.0, score_words: 100 },
        ];
        let kept = sov_core::trend::trend(Span::Day, day("2026-12-10"), day("2026-12-11"), &standing.days, &hours, chrono::Weekday::Mon);
        let shown = speech(&kept, scorer, &hour, 7, true);
        assert_eq!((shown.period.as_str(), shown.detail.as_str()), ("Thursday, 10 December 2026", "average of the day · 100 words"));
        assert_eq!(shown.chart.values.len(), 24);
        assert_eq!(shown.chart.ticks, [(0, "0h".to_owned()), (6, "6h".to_owned()), (12, "12h".to_owned()), (18, "18h".to_owned())]);
        assert!(shown.chart.spoken.ends_with("Lowest 70 (21h), highest 90 (9h)."), "{}", shown.chart.spoken);
        assert!(!shown.note.contains("go with its recordings"));
        assert!(shown.later);

        // A day by the hour opens on the newest day that has a rating: today's comes tonight.
        assert_eq!(rated_day(&standing, day("2026-12-11")), Some(day("2026-12-10")));
        assert_eq!(rated_day(&standing, day("2026-12-09")), Some(day("2026-12-08")));
        assert_eq!(rated_day(&standing, day("2026-12-07")), None, "nothing rated that early: the day asked for");

        let gone = sov_core::trend::trend(Span::Day, day("2026-12-08"), day("2026-12-11"), &standing.days, &[], chrono::Weekday::Mon);
        let shown = speech(&gone, scorer, &hour, 7, true);
        assert_eq!(shown.value, "82");
        assert!(shown.note.ends_with("The hours of a day go with its recordings, after 7 days; the day's own rating stays."), "{}", shown.note);

        let empty = sov_core::trend::trend(Span::Week, day("2026-11-02"), day("2026-12-11"), &standing.days, &[], chrono::Weekday::Mon);
        let shown = speech(&empty, scorer, &hour, 7, false);
        assert_eq!((shown.value.as_str(), shown.detail.as_str(), shown.grade), ("–", "Nothing rated in this week", None));
        assert!(shown.note.ends_with("Nothing is rated yet: the recordings still kept are rated at tonight's run, or at once with the Score button under the list."), "{}", shown.note);
    }

    #[test]
    fn the_bookmarks_are_a_glossary_by_letter_or_one_run_by_rating() {
        let mut marked = standing(&weeks(), 2);
        marked.bookmarks = vec!["morning".into(), "report".into(), "right".into(), "Never".into(), "42".into()];
        let scorer = ScorerKind::Pronunciada;
        let by_letter = bookmarks_page(&history::marked(&marked, WordOrder::Alphabet), WordOrder::Alphabet, scorer);
        assert_eq!(by_letter.title, "Bookmarks");
        assert_eq!(by_letter.summary, "5 words. The number beside a word is the average rating of its practice, by Pronunciada.");
        let glossary = by_letter.glossary.unwrap();
        let groups: Vec<(Option<&str>, Vec<&str>)> = glossary
            .groups
            .iter()
            .map(|group| (group.letter.as_deref(), group.words.iter().map(|word| word.word.as_str()).collect()))
            .collect();
        assert_eq!(groups, [(Some("#"), vec!["42"]), (Some("M"), vec!["morning"]), (Some("N"), vec!["Never"]), (Some("R"), vec!["report", "right"])]);
        let report = glossary.words().nth(3).unwrap();
        assert_eq!((report.score.as_deref(), report.spoken.as_str()), (Some("78"), "report, 78 on average over 4 tries"));
        assert_eq!(glossary.words().next().unwrap().spoken, "42, not practised yet");

        let by_rating = bookmarks_page(&history::marked(&marked, WordOrder::Lowest), WordOrder::Lowest, scorer).glossary.unwrap();
        assert_eq!(by_rating.groups.len(), 1, "one run, under no letter");
        assert_eq!(by_rating.groups[0].letter, None);
        let words: Vec<&str> = by_rating.words().map(|word| word.word.as_str()).collect();
        assert_eq!(words, ["report", "right", "42", "morning", "Never"]);

        let none = bookmarks_page(&[], WordOrder::Alphabet, scorer);
        assert!(none.glossary.is_none() && none.summary.starts_with("No word is bookmarked yet."));
    }

    #[test]
    fn a_words_history_says_its_stage_and_what_practice_and_speech_came_to() {
        let mut rows = weeks();
        rows.push(spoken_on("2026-12-08", "report", 3, 2));
        rows.push(spoken_on("2026-12-11", "report", 2, 0));
        let standing = standing(&rows, 2);
        let report = standing.word("report").unwrap();
        let section = history_section(report, ScorerKind::Pronunciada, "2026-12-11");
        assert_eq!((section.heading.as_str(), section.lead.as_deref()), ("Your history", Some("Getting better")));
        assert_eq!(
            section.text,
            "Practised on 2 days, 4 tries: 71 on the first day and 84 on the last. Your best try: 88. In your speech \
             it was weak 2 of the 5 times it was counted. After your last practice, on Friday, 11 December: said 2 \
             times, none of them weak."
        );
        // Every day from the word's first to today has a slot: a bar where it was said, as
        // high as the share that came out right, and the best try where it was practised.
        let chart = section.chart.unwrap();
        assert_eq!(chart.values, [Some(1.0 / 3.0), None, None, Some(1.0)]);
        assert_eq!(chart.line, [None, Some(0.72), Some(0.88), None]);
        assert_eq!((chart.low, chart.high, chart.mark), (0.0, 1.0, Some(0.85)));
        let names: Vec<&str> = chart.ticks.iter().map(|(_, name)| name.as_str()).collect();
        assert_eq!(names, ["8 Dec", "9 Dec", "10 Dec", "11 Dec"]);
        assert_eq!(
            chart.spoken,
            "Right in your speech, out of 100: 2 days with a value, from 33 on 8 Dec to 100 on 11 Dec. Best practice \
             try: 2 days with a value, from 72 on 9 Dec to 88 on 10 Dec."
        );
        let note = section.note.unwrap();
        assert!(note.contains("as Pronunciada rated it") && note.ends_with("a clean try (85)."), "{note}");

        let once = history_section(standing.word("right").unwrap(), ScorerKind::Pronunciada, "2026-12-11");
        assert_eq!(once.text, "Practised on one day: 2 tries, 78 on average, the best 80.");
        let chart = once.chart.unwrap();
        assert_eq!((once.lead.as_deref(), &chart.values, &chart.line), (Some("In the works"), &vec![None], &vec![Some(0.80)]));

        let page = again_page(standing.word("thorough").unwrap(), ScorerKind::Pronunciada, "2026-12-11");
        let chart = page.sections[0].chart.as_ref().unwrap();
        assert_eq!((&chart.values, &chart.line), (&vec![Some(0.25), None], &vec![None, None]), "said and never practised: bars alone");
        assert_eq!(page.summary, "Weak 3 of the 4 times it was counted in your speech, and not practised yet.");
        assert_eq!((page.practice.as_deref(), page.say.as_deref(), page.sounds), (Some("thorough"), Some("thorough"), None));
        assert_eq!(page.sections[0].text, "Not practised yet. In your speech it was weak 3 of the 4 times it was counted.");
        let slipping = again_page(standing.word("version").unwrap(), ScorerKind::Pronunciada, "2026-12-11");
        assert_eq!(slipping.summary, "Slipping. Last practised on Thursday, 10 December.");
    }

    #[test]
    fn a_words_chart_goes_back_thirty_days_and_names_a_day_a_week() {
        let rows = vec![spoken_on("2026-10-01", "report", 2, 2), spoken_on("2026-11-20", "report", 4, 1), tried("2026-12-11", "report", &[0.9])];
        let standing = standing(&rows, 2);
        let chart = word_chart(standing.word("report").unwrap(), ScorerKind::Pronunciada, "2026-12-11").unwrap();
        assert_eq!(chart.values.len(), 30, "12 November to 11 December");
        assert_eq!((chart.values[8], chart.line[29]), (Some(0.75), Some(0.9)));
        assert_eq!(chart.values.iter().flatten().count(), 1, "the day in October is further back than the chart goes");
        let names: Vec<(usize, &str)> = chart.ticks.iter().map(|(slot, name)| (*slot, name.as_str())).collect();
        assert_eq!(names, [(1, "13 Nov"), (8, "20 Nov"), (15, "27 Nov"), (22, "4 Dec"), (29, "11 Dec")]);

        // Nothing in the days shown: no chart, and the text says what there is.
        let old = vec![spoken_on("2026-10-01", "report", 2, 2)];
        let standing = self::standing(&old, 2);
        assert_eq!(word_chart(standing.word("report").unwrap(), ScorerKind::Pronunciada, "2026-12-11"), None);
    }

    #[test]
    fn a_words_page_says_whose_its_history_is_where_that_is_not_plain() {
        let standing = standing(&weeks(), 2);
        let (first, second) = (ScorerKind::Pronunciada, ScorerKind::OpenPronounce);
        let history = Some((standing.word("report").unwrap(), first));
        let said = || word_page(&focus("report", 1, th()), |_| None, |_| String::new(), |_| String::new());
        let last = |page: &Page| page.sections.last().map(|section| section.text.clone()).unwrap_or_default();
        let practised = "Practised on 2 days, 4 tries: 71 on the first day and 84 on the last. Your best try: 88.";

        // One engine for everything on the page: the window's title has named it.
        let plain = word_with_history("report", Some(said()), history, Engines { chosen: first, day: first }, "2026-12-11");
        assert_eq!((plain.sections.len(), last(&plain).as_str()), (2, practised), "what to work on, then the history");
        // The history of another engine than the one chosen.
        let borrowed = word_with_history("report", Some(said()), history, Engines { chosen: second, day: first }, "2026-12-11");
        assert_eq!(last(&borrowed), format!("{practised} Rated by Pronunciada: OpenPronounce has not rated this word yet."));
        // The chosen engine's history under a day the other one scored: two scales on one page.
        let mixed = word_with_history("report", Some(said()), history, Engines { chosen: first, day: second }, "2026-12-11");
        assert_eq!(last(&mixed), format!("{practised} Rated by Pronunciada."));

        // A word of the history alone is a word to practise again, and says the same.
        let again = word_with_history("report", None, history, Engines { chosen: second, day: second }, "2026-12-11");
        assert_eq!(again.summary, "Getting better. Last practised on Thursday, 10 December.");
        assert_eq!((again.sections.len(), again.sounds.as_ref()), (1, None));
        assert!(last(&again).ends_with("OpenPronounce has not rated this word yet."), "{}", last(&again));
        // Without a history the page is what speech gave, and without that a name and the buttons.
        let engines = Engines { chosen: first, day: first };
        assert_eq!(word_with_history("report", Some(said()), None, engines, "2026-12-11"), said());
        assert_eq!(word_with_history("morning", None, None, engines, "2026-12-11"), plain_word_page("morning"));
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
    fn a_word_is_marked_where_it_was_said_in_its_sentence() {
        let heard = |word: &str, start_ms: i64| StoredWord { word: word.into(), start_ms, end_ms: start_ms + 300, confidence: 0.9 };
        let mut segment = StoredSegment {
            start_ms: 10_000,
            end_ms: 14_000,
            text: " Desktop they do switch, but in the same desktop they don\u{2019}t".into(),
            confidence: 0.9,
            words: vec![heard(" Desktop", 10_000), heard(" they", 10_600), heard(" desktop", 12_800), heard(" don\u{2019}t", 13_700)],
        };
        // Written twice: the one that was said then, whatever its capital.
        assert_eq!(place_of("desktop", &segment, 10_050), Some((1, 7)));
        assert_eq!(place_of("desktop", &segment, 12_700), Some((41, 7)));
        // An apostrophe is part of a word, and a comma is not.
        assert_eq!(place_of("don't", &segment, 13_700), Some((54, 5)));
        assert_eq!(place_of("switch", &segment, 11_500), Some((17, 6)));
        // No part of a longer word, and nothing where the word is not written.
        assert_eq!(place_of("desk", &segment, 10_000), None);

        // Without the transcriber's words: the one as far into the text as into the time.
        segment.words.clear();
        assert_eq!(place_of("desktop", &segment, 10_100), Some((1, 7)));
        assert_eq!(place_of("desktop", &segment, 12_900), Some((41, 7)));

        // Counted as the window counts: in UTF-16 units.
        segment.text = "\u{1F600} na\u{EF}ve desktop".into();
        assert_eq!(place_of("desktop", &segment, 10_000), Some((9, 7)));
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
        assert_eq!(page.sections[0].heading, "The sound to work on in your speech");
        assert_eq!(page.sections[0].lead.as_deref(), Some("th as in think"));
        assert!(page.sections[0].text.starts_with("Put the tip of your tongue"));
        // Only where it came out weak, with the sentence, the app and the time.
        assert_eq!(page.sentences.len(), 1);
        let sentence = &page.sentences[0];
        assert_eq!((sentence.text.as_str(), sentence.source.as_str()), ("I think so.", "Claude · @1002400"));
        assert_eq!((sentence.start_ms, sentence.end_ms), (2_000, 3_500));
        assert_eq!((sentence.word_start_ms, sentence.word_end_ms), (2_400, 2_900));
        assert_eq!(sentence.mark, Some((2, 5)), "the word is marked in its sentence");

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
        let chosen = ScorerKind::Pronunciada;
        let page = overview(&report(vec![focus("think", 2, th())], vec![]), "2026-12-07", chosen);
        assert_eq!(page.title, "Today");
        assert_eq!(page.summary, "34 words counted in 4 clips. A listener would accept 82% of them.");
        assert!(page.sections[0].text.starts_with("One word came out weak. Start with level 2, often"));
        let once = overview(&report(vec![focus("a", 4, th()), focus("b", 4, th())], vec![]), "2026-12-07", chosen);
        assert!(once.sections[0].text.starts_with("2 words came out weak, and none of them more than once."));

        let clean = overview(&report(vec![], vec![]), "2026-12-08", chosen);
        assert_eq!(clean.title, "Yesterday");
        assert_eq!(clean.sections[0].text, "Nothing came out weak.");

        let empty = overview(&Report { words: 0, accepted: 0, ..report(vec![], vec![]) }, "2026-12-07", chosen);
        assert_eq!(empty.summary, "No words were scored on this day.");
        assert!(empty.sections.is_empty());

        // A day the chosen engine has not scored is shown by the one that has, under its name.
        let borrowed = overview(&report(vec![], vec![]), "2026-12-08", ScorerKind::OpenPronounce);
        assert_eq!(
            borrowed.summary,
            "34 words counted in 4 clips. A listener would accept 82% of them. Scored by Pronunciada: OpenPronounce, \
             chosen in Settings, has not scored this day yet."
        );
    }

    /// A try by the first engine: its rating, its grade, and each sound with whether it is
    /// one to work on.
    fn a_try(score: f64, grade: Grade, sounds: &[(&str, bool)], previous: Option<f64>) -> Attempt {
        Attempt {
            scorer: ScorerKind::Pronunciada,
            score,
            grade,
            doubt: None,
            sounds: sounds.iter().map(|(ipa, weak)| TriedSound { ipa: (*ipa).into(), weak: *weak, heard: None }).collect(),
            previous,
            best_before: None,
            pcm: Vec::new(),
        }
    }

    /// A page with a section about one sound.
    fn page_about(ipa: &str) -> Page {
        Page { sections: vec![Section { lead: Some(sound_name(ipa)), ..section("", "") }], ..Page::default() }
    }

    #[test]
    fn a_try_is_judged_against_the_bar_and_not_against_the_last_try() {
        let clean = a_try(0.915, Grade::Clean, &[("θ", false), ("ɪ", false)], None);
        assert_eq!(attempt_text(&clean), "Pronunciada: ✓ 92 of 100. Clean.");

        let close = a_try(0.77, Grade::Close, &[("θ", true), ("ɪ", false), ("θ", true)], Some(0.915));
        assert_eq!(
            attempt_text(&close),
            "Pronunciada: ≈ 77 of 100. Close: a listener would follow, but it is not clean yet. A fluent voice gets \
             about 90. Work on: th as in think. The try before: 92."
        );
        assert_eq!(attempt_sounds(&close), ("/θ ɪ θ/".into(), vec![(1, 1), (5, 1)]));

        // A best is said when it shows in the number, and a first try is not a best.
        let best = Attempt { best_before: Some(0.80), ..a_try(0.86, Grade::Clean, &[("θ", false)], Some(0.80)) };
        assert_eq!(attempt_text(&best), "Pronunciada: ✓ 86 of 100. Clean. The try before: 80. Your best yet for this word.");
        let same = Attempt { best_before: Some(0.858), ..best.clone() };
        assert!(attempt_text(&same).ends_with("The try before: 80. Your best: 86."), "86 after 86 is no news: {}", attempt_text(&same));

        let not_yet = a_try(0.45, Grade::NotYet, &[("θ", true), ("ɪ", true)], None);
        assert_eq!(
            attempt_text(&not_yet),
            "Pronunciada: ✗ 45 of 100. Not yet: a listener would not take it for the word. A fluent voice gets about \
             90. Work on: th as in think, i as in sit."
        );

        // A try with no verdict says why in the verdict's place.
        assert_eq!(outcome_text(&Outcome::Scored(not_yet.clone())), attempt_text(&not_yet));
        assert_eq!(outcome_text(&Outcome::NothingHeard), "Nothing was heard. Try again, a little closer to the microphone.");
        assert_eq!(outcome_text(&Outcome::Failed("no engine".into())), "That try could not be scored: no engine");
    }

    #[test]
    fn under_a_try_is_how_to_make_the_sounds_it_came_out_weak_in() {
        // Not the sound the page explains already, nor a sound twice.
        let other = a_try(0.87, Grade::Close, &[("dʒ", false), ("ŋ", true), ("ŋ", true), ("z", true)], None);
        let advice = attempt_advice(&other, &page_about("z"));
        assert_eq!(advice.len(), 1);
        assert_eq!(advice[0].0, "ng as in sing");
        assert!(advice[0].1.starts_with("The back of the tongue"), "{}", advice[0].1);
        // No more than a try can hold in mind, and nothing for a sound that has no known making.
        let many = a_try(0.5, Grade::NotYet, &[("θ", true), ("ɪ", true), ("ŋ", true), ("?", true)], None);
        let names: Vec<String> = attempt_advice(&many, &Page::default()).into_iter().map(|(name, _)| name).collect();
        assert_eq!(names, ["th as in think", "i as in sit"]);
        let unknown = a_try(0.5, Grade::NotYet, &[("?", true)], None);
        assert!(attempt_advice(&unknown, &Page::default()).is_empty());
        // A clean try has nothing under it.
        let clean = a_try(0.915, Grade::Clean, &[("θ", false), ("ɪ", false)], None);
        assert!(attempt_advice(&clean, &page_about("z")).is_empty());
    }

    #[test]
    fn the_room_kept_for_a_try_is_for_the_longest_verdict_its_word_can_have() {
        let think = Page { sounds: Some(("/θ ɪ ŋ k/".into(), vec![])), ..page_about("θ") };
        let fullest = fullest_try(&think, ScorerKind::Pronunciada);
        assert_eq!(fullest.sounds.len(), 4);
        assert_eq!(fullest.sounds.iter().filter(|sound| sound.weak).count(), 2);
        let said = attempt_text(&fullest);
        assert!(said.ends_with("The try before: 88. Your best yet for this word."), "{said}");
        // No try that is close in two of the word's sounds says more.
        for pair in [["θ", "ɪ"], ["θ", "ŋ"], ["θ", "k"], ["ɪ", "ŋ"], ["ɪ", "k"], ["ŋ", "k"]] {
            let sounds: Vec<(&str, bool)> = ["θ", "ɪ", "ŋ", "k"].iter().map(|ipa| (*ipa, pair.contains(ipa))).collect();
            assert!(attempt_text(&a_try(0.7, Grade::Close, &sounds, Some(0.9))).len() <= said.len(), "{pair:?}");
        }
        // A page that shows no sounds keeps room for the verdict alone.
        assert!(fullest_try(&Page::default(), ScorerKind::Pronunciada).sounds.is_empty());
    }

    #[test]
    fn a_result_is_taken_only_from_the_try_that_is_waited_for() {
        use std::rc::Rc;
        // The microphone is open for as long as someone holds it.
        let microphone = Rc::new(());
        let open = |microphone: &Rc<()>| Rc::strong_count(microphone) > 1;
        let mut practice: Practice<Rc<()>> = Practice::default();
        assert!(!practice.is_awaited() && !practice.stop() && practice.last().is_none());

        practice.begin(1, "think".into(), microphone.clone());
        assert!(practice.is_recording() && practice.is_awaited() && open(&microphone));
        // Stop closes the microphone; what was said is still being scored.
        assert!(practice.stop());
        assert!(!practice.is_recording() && practice.is_awaited() && !open(&microphone));
        assert!(!practice.stop(), "a second Stop finds nothing to stop, and starts nothing");

        // The next try begins before that result is here: the result is nobody's, and the
        // try being said goes on.
        practice.begin(2, "think".into(), microphone.clone());
        assert!(!practice.arrived(1, Outcome::Failed("late".into())));
        assert!(practice.is_recording() && open(&microphone) && practice.last().is_none());
        assert!(practice.arrived(2, Outcome::NothingHeard));
        assert_eq!((practice.last(), practice.is_awaited(), open(&microphone)), (Some(&Outcome::NothingHeard), false, false));

        // The page shown again keeps its try; another word's page ends it and is not told
        // how it came out.
        practice.begin(3, "think".into(), microphone.clone());
        practice.keep_to(Some("think"));
        assert!(practice.is_recording() && practice.last().is_some());
        practice.keep_to(Some("method"));
        assert!(!practice.is_awaited() && practice.last().is_none() && !open(&microphone));
        assert!(!practice.arrived(3, Outcome::NothingHeard));
        assert!(practice.last().is_none());

        // A try that could not begin says why where a result would be, on its word's page.
        practice.refuse("method".into(), Outcome::Failed("no engine".into()));
        assert_eq!(practice.last(), Some(&Outcome::Failed("no engine".into())));
        practice.keep_to(None);
        assert!(practice.last().is_none());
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
            best_before: None,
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
        use FootAction::{Install, Score};
        let idle = Work::Idle;
        let button = |title: &str, does: FootAction| Some((title.to_owned(), does));
        // Clips that wait are said on the button that scores them, and take no line.
        assert_eq!(footer(&idle, None, (0, false), None), (String::new(), None));
        assert_eq!(footer(&idle, None, (1, false), None), (String::new(), button("Score 1 Clip", Score)));
        assert_eq!(footer(&idle, None, (12, false), None), (String::new(), button("Score 12 Clips", Score)));
        // Said to be today's only when every one of them is.
        assert_eq!(footer(&idle, None, (33, true), None).1, button("Score Today’s 33 Clips", Score));
        assert_eq!(footer(&idle, None, (1, true), None).1, button("Score Today’s Clip", Score));

        // Nothing can be scored before what is missing is installed.
        let nothing = footer(&idle, Some(Missing::Engines), (12, false), None);
        assert!(nothing.0.starts_with("The transcriber and the scoring engine are not installed."), "{}", nothing.0);
        assert_eq!(nothing.1, button("Install", Install));
        let second = footer(&idle, Some(Missing::Scorer(ScorerKind::OpenPronounce)), (12, false), None);
        assert!(second.0.starts_with("OpenPronounce is chosen in Settings and is not installed."), "{}", second.0);
        assert_eq!(second.1, button("Install", Install));

        // What went wrong is said over the button that tries again.
        assert_eq!(footer(&idle, None, (3, false), Some("It stopped.")), ("It stopped.".into(), button("Score 3 Clips", Score)));
        assert_eq!(footer(&idle, None, (0, false), Some("It stopped.")), ("It stopped.".into(), None));
        assert_eq!(footer(&idle, Some(Missing::Engines), (3, false), Some("No uv.")), ("No uv.".into(), button("Install", Install)));

        // While something goes on the line says what, and there is nothing to press.
        assert_eq!(
            footer(&Work::Installing("the models".into()), Some(Missing::Engines), (0, false), None),
            ("Installing: the models…".into(), None)
        );
        let progress = |stage| Progress { stage, done: 2, of: 12 };
        assert_eq!(footer(&Work::Scoring(Some(progress(Stage::Scoring))), None, (12, false), None), ("Scoring clip 3 of 12…".into(), None));
        assert_eq!(footer(&Work::Scoring(Some(progress(Stage::Transcribing))), None, (12, false), None).0, "Transcribing clip 3 of 12…");
        assert_eq!(footer(&Work::Scoring(None), None, (12, false), None), ("Starting the engines…".into(), None));
    }
}
