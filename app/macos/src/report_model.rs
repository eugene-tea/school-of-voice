//! What the report window shows, as plain data and plain words. No AppKit here: the window
//! (`report_window.rs`) only lays these out.

use std::collections::HashSet;

use chrono::NaiveDate;
use sov_core::{Language, Scoring, UnixMillis};
use sov_core::db::{StoredSegment, StoredTranscript};
use sov_core::engine::{ScorerKind, Weakness};
use sov_core::history::{self, Marked, Standing, WordOrder, WordStanding};
use sov_core::nightly::{Progress, Stage, word_key};
use sov_core::report::{FocusWord, Occurrence, Report, STRESS, SoundHabit, Trouble};
use sov_core::scale;
use sov_core::search::{Found, FoundSentence};
use sov_core::session::{Said, Tally, WeakWord};
use sov_core::sounds;
use sov_core::trend::{self, Span, Trend};

use crate::chart::{Bars, Chart, Times};
use crate::dates::{self, Form};
use crate::engines::Missing;
use crate::login_item::Login;
use crate::mic_access::MicAccess;
use crate::practice::{Asked, Attempt, Grade, Line, LineTry, Outcome, Verdict};

/// One line of the list on the left.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    /// Where the person stands over the weeks: the page the window is anchored on.
    Summary,
    /// "Words to work on": not selectable.
    WordsHeading,
    /// A word, by its place in the report's focus list.
    Word(usize),
    /// "Sounds": not selectable.
    SoundsHeading,
    /// A sound that is a habit, by its place in the report's list.
    Sound(usize),
    /// The bookmarked words, as a page of their own: always there, under the Summary.
    Bookmarks,
    /// Where a person speaks into the app itself and has it read back, scored: always there.
    Practice,
    /// What a search found: "Words", a word, "Sentences", a sentence.
    FoundWordsHeading,
    FoundWord(usize),
    FoundSentencesHeading,
    FoundSentence(usize),
}

impl Row {
    pub fn is_heading(self) -> bool {
        matches!(
            self,
            Row::WordsHeading | Row::SoundsHeading | Row::FoundWordsHeading | Row::FoundSentencesHeading
        )
    }

    /// Whether choosing the row shows a page.
    pub fn is_place(self) -> bool {
        !self.is_heading()
    }

    /// Whether the row is one of the anchors: the pages that are always there, which the
    /// list keeps in sight over the rows that scroll.
    pub fn is_anchor(self) -> bool {
        matches!(self, Row::Summary | Row::Bookmarks | Row::Practice)
    }

    /// Whether the row is something of the person's own speech (a word, a sound, a
    /// sentence), which the list sets in the page's serif face; the rest is the app's.
    pub fn is_content(self) -> bool {
        matches!(self, Row::Word(_) | Row::Sound(_) | Row::FoundWord(_) | Row::FoundSentence(_))
    }

    /// The symbol before an anchor row (SF Symbols, all on macOS 14): the rows that are
    /// always there, set apart from the lists that change with the day.
    pub fn symbol(self) -> Option<&'static str> {
        match self {
            Row::Summary => Some("chart.bar"),
            Row::Bookmarks => Some("bookmark"),
            Row::Practice => Some("mic"),
            _ => None,
        }
    }
}

/// A word or a sound of the week as the sidebar shows it beside its name.
#[derive(Debug, Clone, PartialEq)]
pub struct WordSpeech {
    /// How often it came out right in the week up to the day: "57%".
    pub value: String,
    /// It was practised in that week.
    pub practised: bool,
    /// The row in words, for VoiceOver.
    pub spoken: String,
    /// The same without the name, under the pointer.
    pub tip: String,
}

/// How the week of a report is called beside a count of it. The night's run scores the day
/// before, so a week that ends yesterday is this week as far as it is known. One that ended
/// earlier (days without speech, a Mac that was off) is named by its last day: "this week"
/// would claim days it has nothing of.
pub fn week_name(last: &str, today: &str) -> String {
    match (parse_day(last), parse_day(today)) {
        (Some(last), Some(today)) if (today - last).num_days() > 1 => format!("in the week to {}", dates::day(last, Form::Short)),
        _ => "this week".to_owned(),
    }
}

/// `in_week` is the week the counts are of, as [`week_name`] calls it.
pub fn word_speech(word: &FocusWord, practised: bool, in_week: &str) -> WordSpeech {
    speech_of(&word.word, word.said, word.weak, practised, in_week)
}

/// The same for a sound, called `name`.
pub fn sound_speech(habit: &SoundHabit, name: &str, in_week: &str) -> WordSpeech {
    speech_of(name, habit.said, habit.weak, false, in_week)
}

fn speech_of(name: &str, said: u32, weak: u32, practised: bool, in_week: &str) -> WordSpeech {
    let mut tip = right_of(said, weak, in_week);
    if practised {
        tip.push_str(", practiced");
    }
    WordSpeech { value: format!("{}%", history::right(said, weak).map_or(0, hundred)), practised, spoken: format!("{name}: {tip}"), tip }
}

/// How often something came out right, of the times it was said: the one way a count of a
/// word or of a sound is put, wherever it stands.
pub fn right_of(said: u32, weak: u32, when: &str) -> String {
    format!("Right {} of {} {} {when}", thousands(said.saturating_sub(weak)), thousands(said), if said == 1 { "time" } else { "times" })
}

/// What the lists of the sidebar hold besides the day's report.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Lists {
    /// The bookmarked words.
    pub bookmarks: Vec<String>,
    /// What a search found, while one is on.
    pub found: Option<Found>,
}

/// The list: the summary, the bookmarks and practice (the anchors, each a page of its own),
/// and under them what a search found while one is on, and else what the week's report puts
/// forward: its words to work on, then the sounds.
pub fn rows(report: Option<&Report>, lists: &Lists) -> Vec<Row> {
    // The places are there from the first day, each saying what it will hold: a list with
    // nothing in it reads as a window that failed to load. They stay while a search is on,
    // which has them as its way out. First where one stands and where one practises, the two a
    // person goes to; the bookmarks are a list of words, and stand over the other one.
    let mut rows = vec![Row::Summary, Row::Practice, Row::Bookmarks];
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
    // The words and the sounds are the week's, whatever stretch the Summary is on.
    if let Some(report) = report {
        if !report.focus.is_empty() {
            rows.push(Row::WordsHeading);
        }
        rows.extend((0..report.top().len()).map(Row::Word));
        if !report.sounds.is_empty() {
            rows.push(Row::SoundsHeading);
            rows.extend((0..report.sounds.len()).map(Row::Sound));
        }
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

/// The row to open on. With no search on it is the Summary, before any word: it says how
/// the speech went and how much there is to work on, and a person with no report yet opens
/// on the same row. `searching`: the first thing found, and past the last row, which is no
/// row, when nothing was.
pub fn first_choice(rows: &[Row], searching: bool) -> usize {
    if !searching {
        return 0;
    }
    rows.iter().position(|row| row.is_place() && !row.is_anchor()).unwrap_or(rows.len())
}

/// What the numbers under a heading are, at its trailing edge: how often a word came out
/// right, in the week (`in_week`, as [`week_name`] calls it) whatever stretch the Summary
/// beside them is on.
pub fn heading_days(report: Option<&Report>, row: Row, in_week: &str) -> Option<String> {
    let last = parse_day(&report?.date)?;
    // A sidebar too narrow for the line has its first word alone: the others hold together.
    matches!(row, Row::WordsHeading | Row::SoundsHeading).then(|| match in_week {
        "this week" => "Right this\u{a0}week".to_owned(),
        _ => format!("Right to\u{a0}{}", dates::day(last, Form::Short).replace(' ', "\u{a0}")),
    })
}

/// Where and when a found sentence was said, under it in the list.
pub fn found_source(found: &sov_core::search::FoundSentence, name_of: impl Fn(&str) -> String) -> String {
    let day = parse_day(&sov_core::paths::local_date(found.clip_started_at)).map(|day| dates::day(day, Form::Short)).unwrap_or_default();
    match found.bundle_id.as_deref() {
        Some(id) => format!("{} · {day}", said_in(id, name_of)),
        None => day,
    }
}

/// What a person calls the place a sentence was said in: an app by its name, and this one
/// by its page.
pub fn said_in(bundle_id: &str, name_of: impl Fn(&str) -> String) -> String {
    if sov_core::session::is_here(bundle_id) { "Practice".to_owned() } else { name_of(bundle_id) }
}

/// What a heading of the list says under the pointer: which days its rows are of, and in
/// what order. The list does not move with the stretch the Summary is on, and says so here.
pub fn heading_tip(report: Option<&Report>, row: Row) -> Option<String> {
    let report = report?;
    let days = week_days(report)?;
    match row {
        Row::WordsHeading => Some(format!(
            "Your speech of {days}, the seven days up to the newest one scored: the words that cost you most, the one that comes out right least often first."
        )),
        Row::SoundsHeading => Some(format!("Your speech of {days}: the sounds that came out weak often, across all your words.")),
        _ => None,
    }
}

/// The seven days a report is of, as a person writes them: "9 – 15 December".
fn week_days(report: &Report) -> Option<String> {
    let last = parse_day(&report.date)?;
    let first = parse_day(&sov_core::report::window_start(&report.date))?;
    Some(dates::days(first, last, Form::DayMonth))
}

pub fn row_title(report: Option<&Report>, lists: &Lists, row: Row) -> String {
    let word = |index: usize| report.and_then(|report| report.focus.get(index)).map(|word| word.word.clone());
    let sound = |index: usize| report.and_then(|report| report.sounds.get(index)).map(|sound| sound_name(report.map_or(Language::English, |report| report.language), &sound.ipa));
    match row {
        Row::Summary => "Summary".into(),
        Row::WordsHeading => "Words to work on".into(),
        Row::SoundsHeading => "Sounds".into(),
        Row::Bookmarks => "Bookmarks".into(),
        Row::Practice => "Practice".into(),
        Row::FoundWordsHeading => "Words".into(),
        Row::FoundSentencesHeading => "Sentences".into(),
        Row::Word(index) => word(index).unwrap_or_default(),
        Row::Sound(index) => sound(index).unwrap_or_default(),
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
        Row::Word(_) | Row::FoundWord(_) => Some(row_title(report, lists, row)),
        _ => None,
    }
}

/// The word whose page is shown while `row` is chosen: the one opened from the row's page,
/// which stays under the row, or the row's own when it is a word's. The Summary, the
/// bookmarks and a sound's page each have a list of words, a line of practice has the weak ones, and
/// a try on a word's page names the others of its sentence. Wherever a word is named it opens.
pub fn page_word(report: Option<&Report>, lists: &Lists, row: Row, opened: Option<&str>) -> Option<String> {
    let holds = matches!(row, Row::Summary | Row::Bookmarks | Row::Practice | Row::Sound(_) | Row::Word(_) | Row::FoundWord(_));
    opened.filter(|_| holds).map(str::to_owned).or_else(|| row_word(report, lists, row))
}

/// A place the window can show and come back to.
#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    Summary,
    Word(String),
    Sound(String),
    /// The page of bookmarked words.
    Bookmarks,
    /// The page a person speaks into.
    Practice,
    /// A weak word opened from a line of that page: the list stays on Practice.
    Spoken(String),
    /// A word opened from that page: the list stays on the bookmarks.
    Marked(String),
    /// A word opened from the Summary's list of words: the list stays on the Summary.
    Listed(String),
    /// A word opened from the page of a sound, by the sound and the word: the list stays
    /// on the sound.
    OfSound(String, String),
    /// A word opened from another word's page, by that word and this: the list stays on
    /// the one it was opened from.
    OfWord(String, String),
    FoundWord(String),
    /// A sentence, by its clip and its place in it.
    FoundSentence(i64, usize),
}

/// The place a row is, by what it holds and not by where it stands in the list.
pub fn target_of(report: Option<&Report>, lists: &Lists, row: Row) -> Option<Target> {
    let word = || row_word(report, lists, row);
    Some(match row {
        Row::Summary => Target::Summary,
        Row::Word(_) => Target::Word(word()?),
        Row::Bookmarks => Target::Bookmarks,
        Row::Practice => Target::Practice,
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
        Target::Spoken(_) => return rows.iter().position(|row| *row == Row::Practice),
        Target::OfSound(ipa, _) => {
            let is = |index: usize| report.and_then(|report| report.sounds.get(index)).is_some_and(|sound| sound.ipa == *ipa);
            return rows.iter().position(|row| matches!(row, Row::Sound(index) if is(*index)));
        }
        Target::OfWord(from, _) => return rows.iter().position(|row| row_word(report, lists, *row).as_ref() == Some(from)),
        _ => {}
    }
    let exact = rows.iter().position(|row| target_of(report, lists, *row).as_ref() == Some(target));
    exact.or_else(|| {
        let word = match target {
            Target::Word(word) | Target::FoundWord(word) => word,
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

/// A sound of `language` for someone who does not read phonetic symbols: "th as in think".
/// A language whose sounds have no such names yet gets the symbol.
pub fn sound_name(language: Language, ipa: &str) -> String {
    if ipa == STRESS { "word stress".into() } else { sounds::label(language, ipa) }
}

/// The page on the right.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Page {
    /// A place with nothing in it yet: this is shown in the middle of the page, alone.
    pub empty: Option<Empty>,
    /// Under that, for someone who has no report yet: what has to be in place for one.
    pub setup: Option<Setup>,
    /// The apps that had the microphone on the page's day and were not recorded, each with
    /// the choice to record it from now on or never: under the ones that were.
    pub unrecorded: Vec<Unrecorded>,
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
    /// Whether the page's sentences can be read for a score ([`to_read`]).
    pub reads: bool,
    /// How the person's speech was said over time: the chart the Summary opens with.
    pub speech: Option<Speech>,
    /// The bookmarked words, as a glossary: the Bookmarks page.
    pub glossary: Option<Glossary>,
    /// The words of the stretch the chart of speech shows: the Summary's second part.
    pub words: Option<WordsPart>,
    /// How the page's word comes out in speech over the weeks, from the history: what a
    /// word's page ends with.
    pub history: Option<Section>,
    /// Headed sections of text, in order.
    pub sections: Vec<Section>,
    /// The apps the speech of the page's day or stretch came from.
    pub sources: Option<Sources>,
    /// Where the word was said on the day, each with what there is to hear of it. On the
    /// Practice page: what was said into it, the newest first.
    pub sentences: Vec<Sentence>,
    /// The microphone of the Practice page, and what it says beside it.
    pub speak: Option<Speak>,
}

/// The Practice page's microphone: whether it is open, and what stands beside it.
#[derive(Debug, Clone, PartialEq)]
pub struct Speak {
    pub open: bool,
    /// Whether there is something to record: not before a text of one's own is written.
    pub ready: bool,
    /// Beside the microphone: what to say, or what is going on.
    pub note: String,
    /// Under that, once a session is over: how many of its words came out weak.
    pub came: Option<Came>,
    /// How the session is coming out, set large at the row's end, to be read at a glance
    /// from a book. None until something of it is rated: the page keeps its room.
    pub now: Option<Rated>,
    /// How the day's practice came out. None until something of it is rated, and while a
    /// text is being read.
    pub day: Option<PracticeDay>,
    /// How the session came out in a sentence or two, which VoiceOver is told when the
    /// microphone closes.
    pub said: String,
    /// How many of the page's sentences, its first, were said since the microphone was
    /// opened to speak freely, the newest first: while it is open they are all there is.
    pub live: usize,
    /// The log under it all, a row for each sitting, the newest first.
    pub log: Vec<Sitting>,
    /// The sittings still kept that the page does not list yet.
    pub more: usize,
    /// The ways to practise, as a bar to choose one of, with what the one chosen has to
    /// choose or to press. None where the engine chosen does not follow a reading: the
    /// page is then for speaking freely alone.
    pub texts: Option<TextBar>,
    /// The sentences of the text chosen, each where it stands: the text is set whole and
    /// stays where it is while it is read, and only its ink changes. Empty for speaking
    /// freely, and while a text of one's own is being written.
    pub reading: Vec<ReadLine>,
}

/// How many words of a session came out weak, by how far off they were: the page writes
/// each number with the line under it that such a word has, which is where the two lines
/// are told apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Came {
    pub very_weak: u32,
    pub weak: u32,
}

impl Came {
    /// The two in words, each with what is counted; empty where nothing is.
    pub fn words(self) -> [String; 2] {
        let named = |n: u32, what: &str| if n == 0 { String::new() } else { format!("{n} {what}") };
        [named(self.very_weak, "very weak"), named(self.weak, "weak")]
    }
}

/// A row of the log: what was said in one sitting, by what was read or how it began.
#[derive(Debug, Clone, PartialEq)]
pub struct Sitting {
    /// The reading's name, or the first words said.
    pub name: String,
    /// Whether that is the person's own words, and not a name.
    pub words: bool,
    /// Under it: "Yesterday at 2:48 PM · 3 weak words".
    pub when: String,
    pub rated: Option<Rated>,
    /// Its first line's clip: which of the sittings it is, whatever is said after it.
    pub first: i64,
    /// How many of the page's sentences are its, in the order said. None while it is closed.
    pub lines: Option<usize>,
    /// The whole row in words, for VoiceOver.
    pub spoken: String,
}

pub use sov_core::readings::Way as Mode;

/// What a way to practise is called on its button.
pub fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Free => "Speak Freely",
        Mode::Readings => "Readings",
        Mode::Own => "Your Text",
    }
}

/// The bar of the three ways to practise, and under it what the one chosen has: the list
/// of readings, or the place a text of one's own is written into.
#[derive(Debug, Clone, PartialEq)]
pub struct TextBar {
    pub mode: Mode,
    /// Not while the microphone is open: what is read is not changed under the reader.
    pub enabled: bool,
    /// The readings, under the names of their kinds, with the one read.
    pub list: Option<ReadingList>,
    /// The place a text of one's own is written into, while it is being written.
    pub own: Option<OwnText>,
    /// The text of one's own is set to be read, and can be gone back to.
    pub edit: bool,
    /// "3 of 8". Empty with no text to read.
    pub place: String,
}

/// The place a text of one's own is typed or pasted into, and under it what an assistant
/// can be asked for one with.
#[derive(Debug, Clone, PartialEq)]
pub struct OwnText {
    /// What is in it.
    pub text: String,
    /// The request, whole, while it is shown: what goes on the clipboard is seen before it does.
    pub request: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReadingList {
    pub items: Vec<TextItem>,
    /// The item that is the reading now read.
    pub selected: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TextItem {
    pub title: String,
    /// The reading it is, by its place among the language's; none for the name of a kind,
    /// which stands over its readings and is not to be chosen.
    pub reading: Option<usize>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReadLine {
    pub text: String,
    pub state: ReadState,
    /// The word it is read for, where it is in the text, heavier as on the word's own page.
    pub strong: Vec<(usize, usize)>,
    /// For a sentence that was read, which of the page's sentences it is, to hear it and to
    /// open its words; not while the microphone is open.
    pub sentence: Option<usize>,
}

/// Where a sentence of the text stands. Places are in UTF-16 units, as AppKit counts a text.
#[derive(Debug, Clone, PartialEq)]
pub enum ReadState {
    /// The microphone is closed and it was not read: set to be looked over.
    Waiting,
    /// Read: with its words that came out weak, to underline, and its rating out of 100
    /// with where that stands between poor and fluent (0 to 1), to set after it. No rating
    /// while it is still being scored.
    Read { weak: Vec<WeakPlace>, rated: Option<(i64, f64)> },
    /// Passed over: it was not read so that it could be judged, twice.
    Passed,
    /// The one to read now, with its words said well so far, which stand out from the rest.
    Now { said: Vec<(usize, usize)> },
    /// Still to come.
    Ahead,
}

/// What is read on the Practice page, and where the reader is in it.
pub struct TextRead<'a> {
    pub sentences: &'a [String],
    /// The sentence to read; the number of sentences once all are read.
    pub at: usize,
    /// The words of that sentence said well so far, as byte ranges of it.
    pub said: &'a [std::ops::Range<usize>],
    /// Whether the microphone is open.
    pub listening: bool,
    /// Whether it is the beginning of a longer text.
    pub cut: bool,
    /// The sentences read since the text was chosen, each with the clip it was kept as.
    pub read: &'a [(usize, i64)],
    /// What there is to tell the reader of the last thing they said, if it was not kept.
    pub told: Option<&'a str>,
    /// The sentence the reader has just finished, which is still being scored.
    pub pending: Option<usize>,
}

/// What a reader is told when what they said was not kept as the sentence: that it was
/// something else, or what the engine says was wrong with the recording (`unclear`, in the
/// engine's own words); and whether the sentence is read again or `passed` over.
pub fn missed_note(unclear: Option<&str>, passed: bool) -> String {
    let what = match unclear {
        None => "That was not the sentence".to_owned(),
        Some(issue) => {
            let wrong: Vec<&str> = issue
                .split(", ")
                .map(|issue| match issue {
                    "too_noisy" => "too much noise",
                    "too_quiet" => "too quiet",
                    "clipped" => "too loud",
                    "too_short" => "too short",
                    _ => "not clear enough",
                })
                .collect();
            format!("That could not be judged: {}", wrong.join(", "))
        }
    };
    if passed { format!("{what}. Skipped.") } else { format!("{what}. Read it again.") }
}

/// The ways there are to practise, and which is chosen.
pub struct Texts<'a> {
    pub readings: &'a [sov_core::readings::Reading],
    /// Whether there is a reading of the bookmarked words too ([`sov_core::readings::of_bookmarks`]).
    pub bookmarked: bool,
    pub mode: Mode,
    /// The word there is a reading of ([`to_read`]), once it was asked for.
    pub word: Option<&'a str>,
    /// The reading chosen, by its place among `readings`; the bookmarks' comes after them, and
    /// the word's after that.
    pub reading: usize,
    /// The text of one's own, as it was typed or pasted in this window.
    pub own: &'a str,
    /// Whether that text is being written, and not set to be read.
    pub writing: bool,
    /// The request for an assistant, while it is shown.
    pub request: Option<&'a str>,
}

impl<'a> Texts<'a> {
    /// The word whose sentences are being read, while they are the text on the page.
    fn practises(&self) -> Option<&'a str> {
        self.word.filter(|_| self.mode == Mode::Readings && self.reading == self.readings.len() + 1)
    }
}

/// Where `word` is written in `text`, each time, in UTF-16 units.
fn places_of(word: &str, text: &str) -> Vec<(usize, usize)> {
    let key = word_key(word);
    crate::practice::written(text).into_iter().filter(|(_, written)| *written == key).map(|(place, _)| place).collect()
}

fn text_bar(texts: &Texts, open: bool, place: String) -> TextBar {
    let list = (texts.mode == Mode::Readings).then(|| {
        let mut items = Vec::new();
        let after = texts.readings.len();
        let bookmarked = texts.bookmarked.then(|| TextItem { title: sov_core::readings::BOOKMARKED.to_owned(), reading: Some(after) });
        let of_word = texts.word.map(|word| TextItem { title: format!("Sentences with “{word}”"), reading: Some(after + 1) });
        if bookmarked.is_some() || of_word.is_some() {
            items.push(TextItem { title: "From Your Speech".to_owned(), reading: None });
            items.extend(bookmarked.into_iter().chain(of_word));
        }
        for kind in sov_core::readings::Kind::ALL {
            let of_kind: Vec<(usize, &sov_core::readings::Reading)> = texts.readings.iter().enumerate().filter(|(_, reading)| reading.kind == kind).collect();
            if of_kind.is_empty() {
                continue;
            }
            items.push(TextItem { title: kind.name().to_owned(), reading: None });
            items.extend(of_kind.iter().map(|(index, reading)| TextItem { title: reading.title.to_owned(), reading: Some(*index) }));
        }
        let selected = items.iter().position(|item| item.reading == Some(texts.reading)).unwrap_or(1);
        ReadingList { items, selected }
    });
    let own = texts.mode == Mode::Own;
    TextBar {
        mode: texts.mode,
        enabled: !open,
        list,
        own: (own && texts.writing).then(|| OwnText { text: texts.own.to_owned(), request: texts.request.map(str::to_owned) }),
        edit: own && !texts.writing,
        place,
    }
}

/// Where a reader is in a text of `sentences`: "3 of 8", and before any of it is read how
/// long it is (`at` is None). `cut`: the text is the beginning of a longer one, which is
/// said with it.
pub fn reading_place(at: Option<usize>, sentences: usize, cut: bool) -> String {
    let place = match at {
        Some(at) => format!("{} of {sentences}", (at + 1).min(sentences)),
        None => count(sentences, "sentence", "sentences"),
    };
    if cut { format!("{place}, the beginning of your text") } else { place }
}

/// What stands beside the microphone while nothing is going on: what to say, by the way to
/// practise. `text`: whether there is one on the page to read, and none for speaking freely.
pub fn idle_note(text: Option<bool>) -> &'static str {
    match text {
        None => "Read aloud, or just talk",
        Some(_) => "Read the text",
    }
}

/// How a sentence came out when it was read and kept: its words that came out weak (places
/// in UTF-16 units), and its rating as [`ReadState::Read`] has it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Kept {
    pub weak: Vec<WeakPlace>,
    pub rated: Option<(i64, f64)>,
}

/// Where the sentence `index` of a text stands, with how it came out if it was read and
/// kept.
pub fn read_state(text: &TextRead, index: usize, kept: Option<Kept>) -> ReadState {
    let utf16 = |line: &str, at: usize, long: usize| (line[..at].encode_utf16().count(), line[at..at + long].encode_utf16().count());
    let line = &text.sentences[index];
    if index >= text.at {
        if !text.listening {
            ReadState::Waiting
        } else if index == text.at {
            ReadState::Now { said: text.said.iter().filter(|place| place.end <= line.len()).map(|place| utf16(line, place.start, place.len())).collect() }
        } else {
            ReadState::Ahead
        }
    } else {
        match kept {
            Some(kept) => ReadState::Read { weak: kept.weak, rated: kept.rated },
            // Just finished, and still being scored: read, with nothing known of how yet.
            None if text.pending == Some(index) => ReadState::Read { weak: Vec::new(), rated: None },
            // Not kept: it was passed over.
            None => ReadState::Passed,
        }
    }
}

/// How the sentence `index` of a text came out as it was last kept, if it was read and
/// kept since the text was chosen.
pub fn kept_of(text: &TextRead, index: usize, said: &Said) -> Option<Kept> {
    let line = &text.sentences[index];
    let clip = text.read.iter().rev().find(|(sentence, _)| *sentence == index).map(|(_, clip)| *clip)?;
    let kept = said.lines.iter().find(|kept| kept.clip_id == clip && kept.text == *line);
    Some(kept.map_or_else(Kept::default, |kept| Kept {
        weak: kept.weak.iter().map(|weak| WeakPlace::of(line, weak)).collect(),
        rated: kept.rating.map(|rating| (hundred(rating), scale::grade(rating))),
    }))
}

/// A rating set large.
#[derive(Debug, Clone, PartialEq)]
pub struct Rated {
    /// "86"
    pub value: String,
    /// Where it stands between poor and fluent, 0 to 1, for its colour.
    pub grade: f64,
    /// What it is of, for VoiceOver and under the pointer.
    pub of: String,
}

/// The day's practice, as the Summary has a day's speech: its rating, and a chart with a
/// bar for each minute of it.
#[derive(Debug, Clone, PartialEq)]
pub struct PracticeDay {
    pub rated: Rated,
    pub chart: Chart,
}

/// What the Practice page is made from.
pub struct Practising<'a> {
    pub said: &'a Said,
    pub speaking: Speaking,
    /// When the session began, and whether there was one in this window.
    pub since: UnixMillis,
    pub begun: bool,
    pub by: Scoring,
    /// The rating of the week's speech, to hold the practice against.
    pub week: Option<f64>,
    /// Why the last session could not go on.
    pub problem: Option<&'a str>,
    /// How many sittings the page lists.
    pub shown: usize,
    /// The sittings the person opened or closed, by their first clips: the last one said
    /// is open to begin with, and the others are not.
    pub turned: &'a HashSet<i64>,
    /// The texts to choose from, where the engine follows a reading.
    pub texts: Option<Texts<'a>>,
    /// The text chosen, if one is.
    pub text: Option<TextRead<'a>>,
}

/// The sittings of the Practice page that are listed at first, and with each "more".
pub const LOG_STEP: usize = 10;

/// A practice session as the window knows it, beside what is kept of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Speaking {
    /// The microphone is closed, and all that was said is scored.
    Over,
    /// The microphone is open.
    Open,
    /// It is closed, and the last of what was said is still being scored.
    Scoring,
}

/// How a practice session came out, in a sentence or two: its rating, how many of its
/// words came out weak, and the week's speech to hold it against. Empty before anything
/// of it is scored.
pub fn said_summary(said: &Tally, week: Option<f64>) -> String {
    let mut parts = Vec::new();
    if let Some(rating) = said.rating() {
        parts.push(format!("Rated {}.", hundred(rating)));
    }
    if said.words > 0 {
        parts.push(match said.weak {
            0 => format!("None of {} came out weak.", count(said.words as usize, "word", "words")),
            weak => format!("{weak} of {} came out weak.", count(said.words as usize, "word", "words")),
        });
    }
    // Reading aloud is held against speech only once there is something of it to hold.
    if let Some(week) = week.filter(|_| said.rating().is_some()) {
        parts.push(format!("Your speech this week is rated {}.", hundred(week)));
    }
    parts.extend(unclear(said));
    parts.join(" ")
}

/// How the session is coming out: one number in one place in every way to practise, set
/// again there as each sentence is rated.
pub fn rated_now(said: &Said) -> Option<Rated> {
    let rating = said.session.rating()?;
    Some(Rated { value: hundred(rating).to_string(), grade: scale::grade(rating), of: "this session".to_owned() })
}

/// The bars the chart of practice has at the most: an hour of it, the last.
const CHART_MINUTES: usize = 60;

/// How the day's practice came out: its rating, and a chart a minute at a time, so that a
/// reading stands beside the ones before it. None for a day of a single minute: its rating
/// is the one its sitting has. `time` writes a time of day.
fn practice_day(of: &Practising, time: &dyn Fn(UnixMillis) -> String) -> Option<PracticeDay> {
    let day = &of.said.day;
    let rating = day.rating()?;
    let all: Vec<(UnixMillis, f64)> = of.said.minutes.iter().filter_map(|minute| Some((minute.at, minute.rating()?))).collect();
    let minutes = &all[all.len().saturating_sub(CHART_MINUTES)..];
    let words = if day.words == 1 { "1 word".to_owned() } else { format!("{} words", thousands(day.words)) };
    let mut whose = format!("average of today’s practice, {} of {words} weak", thousands(day.weak));
    if let Some(week) = of.week {
        whose.push_str(&format!("; your speech this week is rated {}", hundred(week)));
    }
    let rated = Rated { value: hundred(rating).to_string(), grade: scale::grade(rating), of: whose };
    // Each bar has its time under it: the bars of a day are minutes apart or hours, and
    // nothing else says which. The chart leaves out the ones it has no room for.
    let ticks: Vec<(usize, String)> = minutes.iter().enumerate().map(|(slot, (at, _))| (slot, time(*at))).collect();
    let lowest = minutes.iter().map(|(_, rating)| *rating).min_by(f64::total_cmp);
    let highest = minutes.iter().map(|(_, rating)| *rating).max_by(f64::total_cmp);
    let (lowest, highest) = lowest.zip(highest).filter(|_| minutes.len() > 1)?;
    let chart = Chart {
        // The scale of the chart of speech: two charts of ratings that look alike are read
        // alike.
        bars: Bars::Ratings {
            values: minutes.iter().map(|(_, rating)| Some(*rating)).collect(),
            // A text read aloud is the same text each time, and a minute of it is few words.
            thin: Vec::new(),
            low: BOTTOM,
            high: 1.0,
        },
        level: Some((1.0, NATIVE)),
        ticks,
        tips: minutes.iter().map(|(at, rating)| Some(format!("{}: {}", time(*at), hundred(*rating)))).collect(),
        spoken: format!(
            "Today’s practice: {} over {}. Lowest {}, highest {}, the last {}.",
            hundred(rating),
            count(minutes.len(), "minute", "minutes"),
            hundred(lowest),
            hundred(highest),
            hundred(minutes[minutes.len() - 1].1)
        ),
        ..Chart::default()
    };
    Some(PracticeDay { rated, chart })
}

/// Where a chart of scores begins. One scale for every stretch and for practice, so that two
/// charts that look alike are read alike. A score under it has no bar, and its number.
const BOTTOM: f64 = 0.5;

/// What the level of 100 is called on a chart.
const NATIVE: &str = "Native";

/// That stretches were left out, when any was.
fn unclear(said: &Tally) -> Option<String> {
    match said.unclear {
        0 => None,
        1 => Some("One stretch was not clear enough to score.".to_owned()),
        unclear => Some(format!("{unclear} stretches were not clear enough to score.")),
    }
}

/// The Practice page: a microphone, with what to say beside it and the rating of the
/// session; the text to read, if one is chosen; how the day's practice came out; and a log
/// of everything said into it that is still kept, a row for each sitting, the newest first,
/// which opens in place on its lines in the order said, each with its weak words
/// underlined. A weak word opens its page. While the microphone is open the page has what a
/// person speaking has a use for, and no more. `clock` writes a day and a time, `time` a
/// time of day.
pub fn practice_page(of: &Practising, clock: impl Fn(UnixMillis) -> String, time: impl Fn(UnixMillis) -> String) -> Page {
    let said = of.said;
    let open = of.speaking == Speaking::Open;
    let writing = of.texts.as_ref().is_some_and(|texts| texts.mode == Mode::Own && texts.writing) && !open;
    let read = of.text.as_ref().filter(|text| !text.sentences.is_empty());
    let read_to_the_end = read.is_some_and(|text| text.at >= text.sentences.len());
    let unclear = unclear(&said.session).filter(|_| of.begun && !open);
    // Whether there is a text to read, and whether it has a sentence in it.
    let text = of.text.as_ref().map(|text| !text.sentences.is_empty());
    let note = match (of.speaking, of.problem) {
        (Speaking::Open, _) => read.and_then(|text| text.told).unwrap_or("Listening").to_owned(),
        (Speaking::Scoring, _) => "Scoring…".to_owned(),
        (Speaking::Over, Some(problem)) => problem.to_owned(),
        (Speaking::Over, None) if read_to_the_end => "Read it again".to_owned(),
        (Speaking::Over, None) => unclear.unwrap_or_else(|| idle_note(text).to_owned()),
    };
    let sentence_of = |line: &sov_core::session::Line| Sentence {
        text: line.text.clone(),
        mark: None,
        weak_places: line.weak.iter().map(|weak| WeakPlace::of(&line.text, weak)).collect(),
        notes: line.weak.iter().map(|weak| note_of(of.by.language, &weak.sounds, Some(&weak.word))).collect(),
        // The sitting it is under says when.
        source: String::new(),
        app: None,
        clip_id: line.clip_id,
        start_ms: line.start_ms,
        end_ms: line.end_ms,
        word_start_ms: line.start_ms,
        word_end_ms: line.end_ms,
        weak: false,
        line: None,
    };
    // The log: what the text on the page has already is not in it again. While a person
    // speaks freely it is what they have said since they began, and while they read it is
    // not there.
    let of_text = |line: &sov_core::session::Line| read.is_some_and(|text| text.read.iter().any(|(_, clip)| *clip == line.clip_id));
    let mut sentences: Vec<Sentence> = Vec::new();
    let mut log: Vec<Sitting> = Vec::new();
    let mut more = 0;
    if open {
        if read.is_none() {
            sentences.extend(said.lines.iter().rev().filter(|line| line.said_at >= of.since).map(&sentence_of));
        }
    } else {
        let logged: Vec<sov_core::session::Line> = said.lines.iter().filter(|line| !of_text(line)).cloned().collect();
        let sittings = sov_core::session::sittings(&logged, of.by.language);
        more = sittings.len().saturating_sub(of.shown);
        for sitting in sittings.into_iter().rev().take(of.shown) {
            let begun = &sitting.lines[0];
            let just_said = of.begun && begun.said_at >= of.since;
            let shows = just_said != of.turned.contains(&begun.clip_id);
            if shows {
                sentences.extend(sitting.lines.iter().map(&sentence_of));
            }
            let weak = sitting.lines.iter().map(|line| line.weak.len()).sum::<usize>();
            let rated = sov_core::session::rating_of(sitting.lines).map(|rating| Rated { value: hundred(rating).to_string(), grade: scale::grade(rating), of: "this sitting".to_owned() });
            let when = format!("{} · {}", clock(begun.said_at), if weak == 0 { "no weak words".to_owned() } else { count(weak, "weak word", "weak words") });
            let name = sitting.title.map_or_else(|| begun.text.clone(), str::to_owned);
            let rating = rated.as_ref().map_or_else(String::new, |rated| format!(", rated {}", rated.value));
            log.push(Sitting {
                spoken: format!("{name}, {when}{rating}"),
                words: sitting.title.is_none(),
                name,
                when,
                rated,
                first: begun.clip_id,
                lines: shows.then_some(sitting.lines.len()),
            });
        }
    }
    let live = sentences.len() * usize::from(open);
    let practises = of.texts.as_ref().and_then(Texts::practises);
    let reading = match read.filter(|_| !writing) {
        Some(text) => (0..text.sentences.len())
            .map(|index| {
                let kept = kept_of(text, index, said);
                // What was read of the text can be heard and opened where it stands.
                let clip = text.read.iter().rev().find(|(sentence, _)| *sentence == index).map(|(_, clip)| *clip).filter(|_| !open && index < text.at);
                let sentence = clip.and_then(|clip| said.lines.iter().find(|line| line.clip_id == clip)).map(|line| {
                    sentences.push(sentence_of(line));
                    sentences.len() - 1
                });
                let strong = practises.map(|word| places_of(word, &text.sentences[index])).unwrap_or_default();
                ReadLine { text: text.sentences[index].clone(), state: read_state(text, index, kept), strong, sentence }
            })
            .collect(),
        None => Vec::new(),
    };
    let came = (of.begun && of.speaking == Speaking::Over && said.session.words > 0).then(|| {
        let of_kind = |how: Weakness| said.lines.iter().filter(|line| line.said_at >= of.since).flat_map(|line| &line.weak).filter(|weak| weak.how == how).count() as u32;
        Came { very_weak: of_kind(Weakness::Word), weak: of_kind(Weakness::Accent) }
    });
    let place = read.filter(|_| !writing).map(|text| reading_place(Some(text.at).filter(|at| open || *at > 0), text.sentences.len(), text.cut)).unwrap_or_default();
    Page {
        title: "Practice".into(),
        sentences,
        speak: Some(Speak {
            open,
            ready: text != Some(false),
            note,
            came,
            now: rated_now(said),
            day: practice_day(of, &time).filter(|_| !(open && read.is_some())),
            said: said_summary(&said.session, of.week),
            live,
            log,
            more,
            texts: of.texts.as_ref().map(|texts| text_bar(texts, open, place)),
            reading,
        }),
        ..Page::default()
    }
}

/// What a place with nothing in it says, as the Mac's own apps say it: a symbol, what is
/// missing, and a sentence on when it comes or what to do.
#[derive(Debug, Clone, PartialEq)]
pub struct Empty {
    /// The name of a system symbol.
    pub symbol: &'static str,
    pub title: String,
    pub text: String,
    /// The one thing to press, where there is one, or what is going on in its place.
    pub action: Option<EmptyAction>,
}

/// What an empty place offers.
#[derive(Debug, Clone, PartialEq)]
pub enum EmptyAction {
    Press(&'static str, EmptyDoes),
    /// Under way: said beside a spinner.
    Busy(String),
}

/// What the button of an empty place does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmptyDoes {
    Install,
    AllowMicrophone,
    OpenMicrophoneSettings,
    Practise,
}

impl EmptyDoes {
    pub const ALL: [EmptyDoes; 4] = [EmptyDoes::Install, EmptyDoes::AllowMicrophone, EmptyDoes::OpenMicrophoneSettings, EmptyDoes::Practise];
}

/// What has to be in place before there is a first report, each with the one control that
/// puts it right: a person who comes back the next morning to an empty window has no way to
/// tell which of them was missing.
#[derive(Debug, Clone, PartialEq)]
pub struct Setup {
    /// The language practised, which the first step chooses.
    pub language: Language,
    pub steps: Vec<Step>,
    /// When the report comes.
    pub closing: String,
    /// Whether practice can begin: the part of the app that says something in a minute, and
    /// not in the morning.
    pub practice: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepKind {
    Language,
    Microphone,
    Engines,
    /// Whether the person's own side of meetings is recorded: on from the first day, so the
    /// first day says so where it can be turned off.
    Meetings,
    Login,
}

/// What stands at the end of a step.
#[derive(Debug, Clone, PartialEq)]
pub enum StepEnd {
    /// The languages to choose from.
    Languages,
    Press(&'static str),
    Switch(bool),
    /// Being done now.
    Busy,
    /// It is in place.
    Done,
    /// Nothing to press: what the step says is to be done elsewhere.
    Nothing,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub kind: StepKind,
    pub title: String,
    /// Under it, where its name and its control leave something out.
    pub detail: String,
    pub end: StepEnd,
}

/// What the app knows of whether a first report can come.
#[derive(Debug, Clone, Copy)]
pub struct Ready<'a> {
    pub language: Language,
    /// The languages that have a history.
    pub kept: &'a [Language],
    pub microphone: MicAccess,
    pub missing: Option<Missing>,
    /// Whether a copy of the transcriber's model is on this Mac already: an install starts
    /// from it, and has that much less to download.
    pub whisper_found: bool,
    /// What the update changes, when what is missing is one ([`Missing::Update`]).
    pub update: Option<&'a sov_core::engine::Update>,
    pub work: &'a Work,
    /// Whether macOS opens the app at login.
    pub login: &'a Login,
    /// Whether the person's side of meetings is recorded.
    pub meetings: bool,
    /// Clips recorded and not scored yet.
    pub clips: i64,
    /// When the nightly run starts, as the person's clock has it.
    pub nightly_at: &'a str,
}

/// An app that had the microphone and was not recorded: no list names it.
#[derive(Debug, Clone, PartialEq)]
pub struct Unrecorded {
    pub bundle_id: String,
    pub name: String,
    pub times: u32,
}

impl Unrecorded {
    /// What its row says after its name.
    pub fn detail(&self) -> String {
        if self.times == 1 { "not recorded, once".to_owned() } else { format!("not recorded, {} times", self.times) }
    }
}

/// Where a stretch's speech came from: the apps, the one spoken in longest first.
#[derive(Debug, Clone, PartialEq)]
pub struct Sources {
    pub rows: Vec<Source>,
    /// Under them, small, where the stretch is longer than what the rows are of.
    pub note: Option<String>,
}

/// One app a stretch's speech came from.
#[derive(Debug, Clone, PartialEq)]
pub struct Source {
    /// The app, for its icon. None where the capture could name none.
    pub bundle_id: Option<String>,
    pub name: String,
    /// It is a place of meetings: what was recorded in it is the person's side of calls.
    pub meeting: bool,
    /// How long the person spoke in it: "12 min", "1 h 5 min".
    pub time: String,
    /// The whole row in words, for VoiceOver.
    pub spoken: String,
}

/// How long someone spoke, as a table says it: whole minutes.
fn spoken_time(ms: i64) -> String {
    let minutes = (ms as f64 / 60_000.0).round() as i64;
    match (minutes / 60, minutes % 60) {
        _ if ms < 60_000 => "<1 min".to_owned(),
        (0, minutes) => format!("{minutes} min"),
        (hours, 0) => format!("{hours} h"),
        (hours, minutes) => format!("{hours} h {minutes} min"),
    }
}

/// Where a stretch's speech came from. `apps` are an app's bundle ID, its name, whether
/// it is a meeting place, its clips and their length together, the longest first.
pub fn sources(apps: &[(Option<String>, String, bool, u32, i64)], note: Option<String>) -> Option<Sources> {
    if apps.is_empty() {
        return None;
    }
    let rows = apps
        .iter()
        .map(|(bundle_id, name, meeting, clips, ms)| {
            let minutes = match (*ms as f64 / 60_000.0).round() as usize {
                _ if *ms < 60_000 => "less than a minute".to_owned(),
                minutes => count(minutes, "minute", "minutes"),
            };
            let recordings = count(*clips as usize, "recording", "recordings");
            Source {
                bundle_id: bundle_id.clone(),
                name: name.clone(),
                meeting: *meeting,
                time: spoken_time(*ms),
                spoken: format!("{name}{}: {minutes} in {recordings}", if *meeting { ", in meetings" } else { "" }),
            }
        })
        .collect();
    Some(Sources { rows, note })
}

/// What is said under the apps of a stretch that reaches back further than the clips
/// do: `kept_from` is the first day the apps are of, `speech_before` whether the stretch
/// has speech before that day. Which app someone spoke in goes with the recordings.
pub fn sources_note(kept_from: &str, speech_before: bool) -> Option<String> {
    speech_before.then(|| format!("Since {}, as far back as the recordings go", long_day(kept_from)))
}

impl Empty {
    fn page(title: &str, symbol: &'static str, heading: impl Into<String>, text: impl Into<String>) -> Page {
        Page { title: title.to_owned(), empty: Some(Empty { symbol, title: heading.into(), text: text.into(), action: None }), ..Page::default() }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    pub heading: String,
    /// A line set apart above the text: the name of what the text is about.
    pub lead: Option<Lead>,
    /// A chart between the heading and the text.
    pub chart: Option<Chart>,
    pub text: String,
    /// Words the part lists, each of which opens its page.
    pub words: Vec<WordRow>,
    /// A reading to practise with, by its place among the language's.
    pub reading: Option<usize>,
}

/// The name of the sound a part is about.
#[derive(Debug, Clone, PartialEq)]
pub struct Lead {
    /// "th as in think"
    pub name: String,
    /// What was heard in its place: "s". Empty for nothing said of it.
    pub heard: String,
    /// The sound, where it has a page of its own to go to.
    pub opens: Option<String>,
}

impl Lead {
    /// The line as it is written: "th as in think, heard as s".
    pub fn written(&self) -> String {
        if self.heard.is_empty() { self.name.clone() } else { format!("{}, heard as {}", self.name, self.heard) }
    }
}

/// A sound's name without its example, for a line that has another sound's example in it.
fn short_name(name: &str) -> String {
    name.split(" as in ").next().unwrap_or(name).to_owned()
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
    /// Whether it has too few words behind it to be graded, and is set without a grade's colour.
    pub thin: bool,
    /// Beside it, how it stands against the stretch before: "up from 81 the week before".
    pub compared: String,
    /// What the number is, under the pointer and to VoiceOver.
    pub help: String,
    pub chart: Chart,
    /// Whether the chart is worth its room. One of a day is from its second hour with words
    /// enough to be graded: a single bar beside the day's number, which counts the other
    /// hours too, read as a mistake in one of them.
    pub charted: bool,
    /// Under the chart, only what it cannot show: that the hours of a day are gone, or
    /// that nothing is rated yet.
    pub note: String,
    /// Whether there is an earlier stretch to go to, and a later one.
    pub earlier: bool,
    pub later: bool,
    /// The newest day that has a rating, while the stretch shown is not the one that ends
    /// with it.
    pub latest: Option<NaiveDate>,
    /// For each bar, the narrower stretch a click on it opens: how much time, and the day
    /// it ends with. None for a bar with nothing rated, and for the hours of a day.
    pub opens: Vec<Option<(Span, NaiveDate)>>,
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

/// The stretch a trend covers, as a person writes it. A month or a year that is the
/// calendar's own is called by its name: a month lies within one of the calendar's only
/// when it is that month, and twelve months within one year only when they are that year
/// (`trend::period`). Any other stretch is called by its first and last day or month.
fn period_name(trend: &Trend) -> String {
    let (Some(start), Some(end)) = (parse_day(&trend.start), parse_day(&trend.end)) else { return trend.start.clone() };
    let same = |part: &str| start.format(part).to_string() == end.format(part).to_string();
    match trend.span {
        Span::Day => dates::day(start, Form::LongYear),
        Span::Month if same("%Y-%m") => dates::day(start, Form::MonthYear),
        Span::Year if same("%Y") => dates::day(start, Form::Year),
        Span::Year => dates::days(start, end, Form::MonthYear),
        Span::Week | Span::Month => dates::days(start, end, Form::DayMonthYear),
    }
}

/// What a bar stands for, in words: "9 AM", "Tuesday", "8 December", "March".
fn bar_name(span: Span, key: &str, hour_name: &dyn Fn(u32) -> String) -> String {
    match span {
        Span::Day => key.parse().map_or_else(|_| key.to_owned(), hour_name),
        Span::Week => parse_day(key).map_or_else(|| key.to_owned(), |day| dates::day(day, Form::Weekday)),
        Span::Month => parse_day(key).map_or_else(|| key.to_owned(), |day| dates::day(day, Form::DayMonth)),
        Span::Year => parse_day(&format!("{key}-01")).map_or_else(|| key.to_owned(), |day| dates::day(day, Form::Month)),
    }
}

/// The hours of a day the chart draws: from the first one with a rating to the last, and
/// at least this many, so that a single hour does not stand as wide as a week.
const FEWEST_HOURS: usize = 6;

/// Which of a day's hours are drawn, as the first and one past the last: the day is not
/// drawn from midnight, most of which nobody speaks in.
fn hours_shown(bars: &[sov_core::trend::Bar]) -> (usize, usize) {
    let rated = |bar: &sov_core::trend::Bar| bar.score.is_some();
    let (Some(first), Some(last)) = (bars.iter().position(rated), bars.iter().rposition(rated)) else { return (0, bars.len()) };
    let long = (last + 1 - first).max(FEWEST_HOURS).min(bars.len());
    let first = first.saturating_sub((long - (last + 1 - first)) / 2).min(bars.len() - long);
    (first, first + long)
}

/// The chart of speech for a stretch of time. `hour_name` writes an hour of the clock as
/// the person's Mac does ("9 AM"); `rated_ever` is whether any day has a rating yet;
/// `words` is how the stretch's words came out, which the number's help says beside it.
pub fn speech(trend: &Trend, by: Scoring, hour_name: &dyn Fn(u32) -> String, rated_ever: bool, words: Option<&trend::Words>) -> Speech {
    let (from, to) = if trend.span == Span::Day { hours_shown(&trend.bars) } else { (0, trend.bars.len()) };
    let bars = &trend.bars[from..to];
    let ticks: Vec<(usize, String)> = match trend.span {
        // Every hour of a short day, and of a long one the hours a clock face marks.
        Span::Day => (from..to)
            .filter(|hour| bars.len() <= crate::chart::WRITTEN || hour.is_multiple_of(3))
            .map(|hour| (hour - from, hour_name(hour as u32)))
            .collect(),
        Span::Week => bars
            .iter()
            .enumerate()
            .filter_map(|(index, bar)| Some((index, dates::day(parse_day(&bar.key)?, Form::WeekdayShort))))
            .collect(),
        Span::Month => {
            // A month that runs from one of the calendar's into the next says which at the
            // first day marked of each: "15 Nov", "22", "29", "6 Dec", "13".
            let crosses = trend.start.get(..7) != trend.end.get(..7);
            let mut named = None;
            bars.iter()
                .enumerate()
                .filter(|(index, _)| index.is_multiple_of(7))
                .filter_map(|(index, bar)| {
                    let day = parse_day(&bar.key)?;
                    let month = day.format("%m").to_string();
                    let new = crosses && named.replace(month.clone()) != Some(month);
                    Some((index, dates::day(day, if new { Form::Short } else { Form::DayNumber })))
                })
                .collect()
        }
        Span::Year => bars
            .iter()
            .enumerate()
            .filter_map(|(index, bar)| Some((index, dates::day(parse_day(&format!("{}-01", bar.key))?, Form::MonthShort))))
            .collect(),
    };
    let period = period_name(trend);
    let (one, many) = match trend.span {
        Span::Day => ("hour", "hours"),
        Span::Week | Span::Month => ("day", "days"),
        Span::Year => ("month", "months"),
    };
    let whole = span_name(trend.span).to_lowercase();
    // The lowest and the highest are told of the bars that can be graded, where there are any.
    let all: Vec<(&sov_core::trend::Bar, f64)> = bars.iter().filter_map(|bar| Some((bar, bar.score?))).collect();
    let solid: Vec<(&sov_core::trend::Bar, f64)> = all.iter().filter(|(bar, _)| !bar.is_thin()).copied().collect();
    let thin = all.len() - solid.len();
    let charted = trend.span != Span::Day || solid.len() > 1;
    let rated = if solid.is_empty() { all } else { solid };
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
    let spoken = match thin {
        0 => spoken,
        thin => format!("{spoken} {} had too few words to grade.", count(thin, one, many)),
    };
    let mut notes: Vec<String> = Vec::new();
    if trend.span == Span::Day && rated.is_empty() && trend.average.is_some() {
        notes.push("This day’s hours were not kept.".to_owned());
    }
    if !rated_ever {
        notes.push("Nothing is rated yet. That happens tonight, or now with Score Now.".to_owned());
    }
    let tip = |bar: &sov_core::trend::Bar, score: f64| {
        let when = match trend.span {
            Span::Week | Span::Month => parse_day(&bar.key).map_or_else(|| bar.key.clone(), |day| dates::day(day, Form::Long)),
            _ => name(bar),
        };
        let only = if bar.is_thin() { "only " } else { "" };
        format!("{when}: {}, {only}{}", hundred(score), words_said(bar.words))
    };
    let compared = match (trend.average.map(hundred), trend.before.map(hundred)) {
        (None, _) if trend.span == Span::Day => "Nothing rated on this day".to_owned(),
        (None, _) => format!("Nothing rated in this {whole}"),
        // What few words come to is no news, up or down.
        (Some(_), _) if trend.is_thin() => format!("only {}", words_said(trend.words)),
        (Some(now), Some(before)) if now > before => format!("up from {before} the {whole} before"),
        (Some(now), Some(before)) if now < before => format!("down from {before} the {whole} before"),
        (Some(_), Some(_)) => format!("same as the {whole} before"),
        // Nothing to hold it against: what it is made of.
        (Some(_), None) if trend.days > 1 => format!("over {}", count(trend.days as usize, "day", "days")),
        (Some(_), None) => words_said(trend.words),
    };
    let mut help = format!("100 is a native speaker who talks as people talk; an accent takes from it. Scored by {}.", by.scorer.name());
    if trend.average.is_some() {
        let of = if trend.span == Span::Day { String::new() } else { format!(" on {}", count(trend.days as usize, "day", "days")) };
        help = format!("Your average over {}{of}. {help}", words_said(trend.words));
    }
    if let Some(share) = words.and_then(share_right) {
        help.push_str(&format!(" {share}"));
    }
    Speech {
        span: trend.span,
        value: trend.average.map_or_else(|| "–".to_owned(), |average| hundred(average).to_string()),
        grade: trend.average.map(scale::grade),
        thin: trend.is_thin(),
        compared,
        help,
        chart: Chart {
            // One scale for every stretch, so that a week and a year read alike.
            bars: Bars::Ratings {
                values: bars.iter().map(|bar| bar.score).collect(),
                thin: bars.iter().enumerate().filter(|(_, bar)| bar.is_thin()).map(|(slot, bar)| (slot, bar.words)).collect(),
                low: BOTTOM,
                high: 1.0,
            },
            level: Some((1.0, NATIVE)),
            ticks,
            tips: bars.iter().map(|bar| bar.score.map(|score| tip(bar, score))).collect(),
            tall: true,
            spoken,
            ..Chart::default()
        },
        charted,
        note: notes.join(" "),
        period,
        earlier: trend.earlier,
        later: trend.later,
        latest: trend.latest.as_deref().and_then(parse_day),
        opens: bars.iter().map(|bar| trend::inside(trend.span, bar)).collect(),
    }
}

/// "1,372 words"
fn words_said(words: u32) -> String {
    if words == 1 { "1 word".to_owned() } else { format!("{} words", thousands(words)) }
}

/// The bookmarked words as a glossary.
#[derive(Debug, Clone, PartialEq)]
pub struct Glossary {
    pub order: WordOrder,
    /// Whether there are sentences of the person's own with these words, to read aloud.
    pub practice: bool,
    pub groups: Vec<GlossaryGroup>,
}

impl Glossary {
    /// Every word, in the order shown: a word's button names it by its place here.
    pub fn words(&self) -> impl Iterator<Item = &WordRow> {
        self.groups.iter().flat_map(|group| group.words.iter())
    }
}

/// The words under one letter; all of them under no letter when they are few or are listed
/// by how they come out.
#[derive(Debug, Clone, PartialEq)]
pub struct GlossaryGroup {
    pub letter: Option<String>,
    pub words: Vec<WordRow>,
}

/// From this many words on they are set under their first letters: fewer are found at a
/// glance, and a letter over each would take more room than the words.
const LETTERS_FROM: usize = 25;

/// What an order is called on its button.
pub fn order_name(order: WordOrder) -> &'static str {
    match order {
        WordOrder::Alphabet => "A to Z",
        WordOrder::Lowest => "Weakest First",
    }
}

/// The page of bookmarked words, in one run or under their first letters as a dictionary
/// has them, each as it came out in the week the list beside the page is of, from `first`
/// to `last`, which a row calls `in_week`.
pub fn bookmarks_page(marked: &[Marked], order: WordOrder, (first, last): (&str, &str), in_week: &str) -> Page {
    let days = parse_day(first).zip(parse_day(last)).map(|(first, last)| dates::days(first, last, Form::DayMonthYear));
    let mut page = Page { title: "Bookmarks".into(), summary: days.unwrap_or_default(), ..Page::default() };
    if marked.is_empty() {
        return Empty::page("Bookmarks", "bookmark", "No Bookmarks", "Bookmark a word on its page to keep it here.");
    }
    let letters = order == WordOrder::Alphabet && marked.len() >= LETTERS_FROM;
    let mut groups: Vec<GlossaryGroup> = Vec::new();
    for word in marked {
        let letter = letters.then(|| {
            word.word.chars().next().filter(|first| first.is_alphabetic()).map_or_else(|| "#".to_owned(), |first| first.to_uppercase().collect())
        });
        let row = WordRow::of(&word.word, word.weak, &word.turns, in_week).against(word.right().unwrap_or_default(), word.before(), "week before");
        match groups.last_mut() {
            Some(group) if group.letter == letter => group.words.push(row),
            _ => groups.push(GlossaryGroup { letter, words: vec![row] }),
        }
    }
    page.glossary = Some(Glossary { order, practice: false, groups });
    page
}

fn section(heading: &str, text: impl Into<String>) -> Section {
    Section { heading: heading.to_owned(), lead: None, chart: None, text: text.into(), words: Vec::new(), reading: None }
}

/// The words of a stretch of days, by how they came out in speech.
#[derive(Debug, Clone, PartialEq)]
pub struct WordsPart {
    pub heading: &'static str,
    /// The words shown.
    pub rows: Vec<WordRow>,
    /// How many more words the stretch has than are shown.
    pub more: usize,
    /// In place of the words, when there are none.
    pub none: &'static str,
}

/// One word of a list: how often it comes out right in speech, and where it stood before
/// when that is known. The same wherever words are listed on a page.
#[derive(Debug, Clone, PartialEq)]
pub struct WordRow {
    pub word: String,
    /// The share of the times it came out right: "67%". None for a word not said in the
    /// days the list is of.
    pub now: Option<String>,
    /// How that is against the stretch before, when there is enough on both sides to
    /// compare: "up from 25%".
    pub change: Option<String>,
    /// Each time it was said in those days, the oldest first, and whether it came out
    /// right: how much there is behind the share, and which way it is going.
    pub turns: Vec<bool>,
    /// In place of them, for a word not said: "not said this week".
    pub unsaid: String,
    /// The word written out in its sounds, and where the one to work on is: what is wrong
    /// with a word beside how often it is. None where nothing of the word is kept.
    pub sounds: Option<(String, Vec<(usize, usize)>)>,
    /// The whole row in words, with the counts: for VoiceOver, and under the pointer.
    pub spoken: String,
}

impl WordRow {
    /// A word said as often as there are `turns` in the days `when` names, `weak` of them
    /// weak.
    pub fn of(word: &str, weak: u32, turns: &[bool], when: &str) -> Self {
        let said = turns.len() as u32;
        let now = history::right(said, weak).map(|right| format!("{}%", hundred(right)));
        let unsaid = if now.is_some() { String::new() } else { format!("not said {when}") };
        let spoken = if now.is_some() { format!("{word}: {}", right_of(said, weak, when)) } else { format!("{word}: {unsaid}") };
        WordRow { word: word.to_owned(), now, change: None, turns: turns.to_vec(), unsaid, sounds: None, spoken }
    }

    /// The same held against where it stood `before`, in what `earlier` names.
    fn against(mut self, right: f64, before: Option<f64>, earlier: &str) -> Self {
        let Some(before) = before.map(hundred) else { return self };
        let (change, spoken) = match hundred(right).cmp(&before) {
            std::cmp::Ordering::Greater => (format!("up from {before}%"), format!("up from {before}% in the {earlier}")),
            std::cmp::Ordering::Less => (format!("down from {before}%"), format!("down from {before}% in the {earlier}")),
            std::cmp::Ordering::Equal => ("unchanged".to_owned(), format!("as in the {earlier}")),
        };
        self.change = Some(change);
        self.spoken.push_str(&format!(", {spoken}"));
        self
    }
}

/// A word's sounds and the one to work on among them, as its page has them.
pub fn word_sounds(word: &FocusWord) -> (String, Vec<(usize, usize)>) {
    let marked: Vec<usize> = match &word.trouble {
        Trouble::Sound { index, .. } if word.weak > 0 => vec![*index],
        _ => Vec::new(),
    };
    sounds_text(&word.phones, &marked)
}

/// How many words the Summary lists, and how many more each time more are asked for.
pub const WORDS_FIRST: usize = 10;
pub const WORDS_STEP: usize = 20;

/// The words of a stretch as the Summary lists them, the first `shown` of them: the ones
/// that moved furthest since the stretch before, and after them, when more are asked for,
/// all the others. The words to work on are the list beside the page and are not set out
/// here a second time. `words` are in the order of what changed most.
pub fn words_part(words: &trend::Words, span: Span, shown: usize) -> WordsPart {
    let unit = span_name(span).to_lowercase();
    let changed = words.words.iter().filter(|word| word.change().is_some_and(|change| hundred(change) != 0)).count();
    // With more asked for, the list goes on into the words nothing is known of before.
    let first = if changed == 0 { words.words.len().min(WORDS_FIRST) } else { changed.min(WORDS_FIRST) };
    let shown = if shown <= WORDS_FIRST { first } else { shown };
    WordsPart {
        heading: if changed == 0 { "Words" } else { "What Changed" },
        rows: word_rows(words, shown, &format!("in the {unit}"), &format!("{unit} before")),
        more: words.words.len().saturating_sub(shown),
        none: "Nothing was said often enough to follow.",
    }
}

/// The words of a day's page (`trend::day_words`): the ones that came out weak on the
/// day, each by that day alone. It was said a time or two, and is told by its times: a
/// share of one is all or nothing.
pub fn day_words_part(words: &trend::Words, shown: usize) -> WordsPart {
    let mut rows = word_rows(words, shown, "on this day", "");
    for (row, word) in rows.iter_mut().zip(&words.words) {
        row.now = Some(format!("{} of {}", word.said - word.weak.min(word.said), word.said));
    }
    WordsPart {
        heading: "Weak on This Day",
        rows,
        more: words.words.len().saturating_sub(shown),
        none: if words.counted == 0 { "No speech of this day is scored yet." } else { "No word came out weak." },
    }
}

/// How many of a stretch's words came out right, in a sentence beside the stretch before.
/// None while nothing of it is scored.
fn share_right(words: &trend::Words) -> Option<String> {
    let share = |accepted: u32, counted: u32| (counted > 0).then(|| (f64::from(accepted) * 100.0 / f64::from(counted)).round() as i64);
    let now = share(words.accepted, words.counted)?;
    Some(match share(words.before_accepted, words.before_counted) {
        Some(before) => format!("Of every 100 words {now} came out right, {before} in the time before."),
        None => format!("Of every 100 words {now} came out right."),
    })
}

/// The first `shown` words as rows. `when` says where each was counted, and `earlier` what
/// it is held against.
fn word_rows(words: &trend::Words, shown: usize, when: &str, earlier: &str) -> Vec<WordRow> {
    words
        .words
        .iter()
        .take(shown)
        .map(|word| {
            let mut row = WordRow::of(&word.word, word.weak, &word.turns, when).against(word.right(), word.before(), earlier);
            if word.practised {
                row.spoken.push_str(", practiced");
            }
            row
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq)]
pub struct Sentence {
    pub text: String,
    /// Where the page's word is in `text`, in UTF-16 units: a place and a length.
    pub mark: Option<(usize, usize)>,
    /// The words of it that came out weak, as places in `text`: underlined, as in a try of
    /// a line. On a word's page the page's word alone is looked at.
    pub weak_places: Vec<WeakPlace>,
    /// What is told of each of `weak_places`, in their order.
    pub notes: Vec<Note>,
    /// "Claude · 20:48".
    pub source: String,
    /// The app the words were for, by its identifier, when that is known.
    pub app: Option<String>,
    pub clip_id: i64,
    /// The sentence in its clip, to play.
    pub start_ms: i64,
    pub end_ms: i64,
    /// The word in its clip.
    pub word_start_ms: i64,
    pub word_end_ms: i64,
    /// Whether the word came out weak here, in speech.
    pub weak: bool,
    /// The part of `text` to say again in a practice try, in UTF-16 units (a place and a
    /// length): the whole of a short sentence. `None`: the word is not found in the text,
    /// so there is nothing a try could say of it.
    pub line: Option<(usize, usize)>,
}

/// What an underlined word tells the pointer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    /// What was off in it this time, by the names sounds have everywhere: "r as in red". It
    /// stands under the pointer by itself: how weak the word was, its line says.
    pub off: String,
    /// The word whose page a click on it opens, as it is scored. None on that page itself.
    pub opens: Option<String>,
}

/// How many sounds of a word are named: what one more reading can hold in mind.
const OFF_NAMED: usize = 2;

/// What was off in a weak word of a line, by its sounds, the furthest off first; None where
/// nothing of it stands out. Which sound was said in place of one is not told: the engine's
/// guess at it is right half the time.
fn what_was_off(language: Language, sounds: &[String]) -> Option<String> {
    let mut names: Vec<String> = Vec::new();
    for name in sounds.iter().map(|ipa| sound_name(language, ipa)) {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names.truncate(OFF_NAMED);
    (!names.is_empty()).then(|| names.join(", "))
}

/// The same as an underlined word tells it, with the word whose page it opens.
fn note_of(language: Language, sounds: &[String], opens: Option<&str>) -> Note {
    let off = what_was_off(language, sounds).unwrap_or_else(|| "No single sound stands out".to_owned());
    Note { off, opens: opens.map(str::to_owned) }
}

/// What was off in each underlined word of a line, for VoiceOver: "crossing: r as in red."
pub fn notes_spoken(sentence: &Sentence) -> String {
    let notes = sentence.weak_places.iter().zip(&sentence.notes);
    let notes: Vec<String> = notes.map(|(place, note)| format!("{}: {}.", part_of(&sentence.text, (place.at, place.long)), note.off)).collect();
    notes.join(" ")
}

/// A sentence as VoiceOver says it, when it has weak words underlined: the sentence, then
/// those words by name.
pub fn sentence_spoken(sentence: &Sentence) -> Option<String> {
    if sentence.weak_places.is_empty() {
        return None;
    }
    Some(format!("{}{}", sentence.text, weak_spoken(&sentence.text, &sentence.weak_places)))
}

/// A word of a text that came out weak, as the page underlines it: where it is, in UTF-16
/// units, and how far off it was, which its line says by its shape and its colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WeakPlace {
    pub at: usize,
    pub long: usize,
    pub how: Weakness,
}

impl WeakPlace {
    fn of(text: &str, weak: &WeakWord) -> Self {
        let units = |part: &str| part.encode_utf16().count();
        Self { at: units(&text[..weak.at]), long: units(&text[weak.at..weak.at + weak.long]), how: weak.how }
    }
}

/// The weak words of `text` by name, for a reader who cannot see their lines, the ones that
/// were furthest off first and called so: " Very weak: boat. Weak: twelfth." Empty when
/// there is none.
pub fn weak_spoken(text: &str, weak: &[WeakPlace]) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    let named = |how: Weakness, called: &str| {
        let words: Vec<String> =
            weak.iter().filter(|weak| weak.how == how).filter_map(|weak| units.get(weak.at..weak.at + weak.long)).map(String::from_utf16_lossy).collect();
        if words.is_empty() { String::new() } else { format!(" {called}: {}.", words.join(", ")) }
    };
    named(Weakness::Word, "Very weak") + &named(Weakness::Accent, "Weak")
}

/// A line to say again has this many words at the most: what is said in one breath.
pub const LINE_WORDS: usize = 15;

/// The part of `text` to say again for the word at `mark` (UTF-16 units): its sentence;
/// of a sentence longer than [`LINE_WORDS`], that many words around the word, begun and
/// ended at a comma where one is near. In UTF-16 units, a place and a length.
pub fn line_of(text: &str, mark: (usize, usize)) -> (usize, usize) {
    let byte = |units: usize| {
        let mut counted = 0;
        text.char_indices().find(|(_, c)| {
            let here = counted >= units;
            counted += c.len_utf16();
            here
        })
        .map_or(text.len(), |(at, _)| at)
    };
    let (word_from, word_to) = (byte(mark.0), byte(mark.0 + mark.1));
    let ends = |c: char| matches!(c, '.' | '!' | '?' | '\u{2026}');
    // The sentence: from after the last full stop before the word that a space follows, to
    // the first one after it.
    let from = text[..word_from]
        .char_indices()
        .rfind(|(at, c)| ends(*c) && text[at + c.len_utf8()..].starts_with(char::is_whitespace))
        .map_or(0, |(at, c)| at + c.len_utf8());
    let to = text[word_to..]
        .char_indices()
        .find(|(at, c)| ends(*c) && (text[word_to + at + c.len_utf8()..].starts_with(char::is_whitespace) || word_to + at + c.len_utf8() == text.len()))
        .map_or(text.len(), |(at, c)| word_to + at + c.len_utf8());
    // Its words, each with where it begins and ends.
    let mut words: Vec<(usize, usize)> = Vec::new();
    let mut begun = None;
    for (at, c) in text[from..to].char_indices().chain([(to - from, ' ')]) {
        match (begun, c.is_whitespace()) {
            (None, false) => begun = Some(from + at),
            (Some(start), true) => {
                words.push((start, from + at));
                begun = None;
            }
            _ => {}
        }
    }
    let Some(at) = words.iter().position(|(start, end)| *start <= word_from && word_from < *end) else {
        return (text[..from].encode_utf16().count(), text[from..to].encode_utf16().count());
    };
    let (mut first, mut last) = (0, words.len() - 1);
    if words.len() > LINE_WORDS {
        first = at.saturating_sub(LINE_WORDS / 2).min(words.len() - LINE_WORDS);
        last = first + LINE_WORDS - 1;
        // A line reads better from one part of the sentence to another: up to three words
        // are given up at either end to begin after a comma, or to end at one.
        let parts = |word: usize| text[words[word].0..words[word].1].ends_with([',', ';', ':', '\u{2014}']);
        if let Some(part) = (first..at.min(first + 3)).rev().find(|word| *word > 0 && parts(word - 1)).filter(|_| first > 0) {
            first = part;
        }
        if let Some(part) = (at.max(last.saturating_sub(3))..last).find(|word| parts(*word)).filter(|_| last + 1 < words.len()) {
            last = part;
        }
    }
    let (start, end) = (words[first].0, words[last].1);
    (text[..start].encode_utf16().count(), text[start..end].encode_utf16().count())
}

/// The part of `text` that is `length` UTF-16 units from `place`.
pub fn part_of(text: &str, (place, length): (usize, usize)) -> String {
    String::from_utf16_lossy(&text.encode_utf16().skip(place).take(length).collect::<Vec<u16>>())
}

/// Where on a word's page a try is made: at the word alone, or at one of its sentences.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spot {
    Word,
    Sentence(usize),
}

/// What the Mac's voice says as the model: the page's word, or of a sentence the part a
/// try of it would be asked to say, and the whole of one that has no such part.
pub fn model_says(page: &Page, sentence: Option<usize>) -> Option<String> {
    let Some(index) = sentence else { return page.say.clone() };
    let sentence = page.sentences.get(index)?;
    Some(sentence.line.map_or_else(|| sentence.text.clone(), |line| part_of(&sentence.text, line)))
}

/// What there is to read of `page`'s sentences for a score: of each the part a try of it asks
/// for, in the order of the page, with the recording it is from. Nothing where they have too
/// few words together for a score ([`sov_core::scale::ACCENT_WORDS`]).
pub fn to_read(page: &Page) -> Vec<(String, i64)> {
    let lines = (0..page.sentences.len()).filter_map(|index| asked_at(page, Spot::Sentence(index))?.line);
    let lines: Vec<(String, i64)> = lines.map(|line| (line.text, line.clip_id)).collect();
    let words: usize = lines.iter().map(|(text, _)| text.split_whitespace().count()).sum();
    if words < sov_core::scale::ACCENT_WORDS as usize { Vec::new() } else { lines }
}

/// How many of a word's sentences its page has before the rest is asked for: what is under
/// them, how the word came out by the day, is in sight then in a window as it opens.
pub const SENTENCES_FIRST: usize = 3;

/// How many of `all` sentences are on the page. One more than the first ones is not worth a
/// button. `whole`: the rest was asked for.
pub fn sentences_shown(all: usize, whole: bool) -> usize {
    if whole || all <= SENTENCES_FIRST + 1 { all } else { SENTENCES_FIRST }
}

/// What a try at `spot` of `page` asks for. `None`: the page is no word's, or the
/// sentence has nothing to say again.
pub fn asked_at(page: &Page, spot: Spot) -> Option<Asked> {
    let word = page.practice.clone()?;
    let line = match spot {
        Spot::Word => None,
        Spot::Sentence(index) => {
            let sentence = page.sentences.get(index)?;
            let (place, length) = sentence.line?;
            let mark = sentence.mark.filter(|mark| mark.0 >= place && mark.0 + mark.1 <= place + length).map(|mark| (mark.0 - place, mark.1));
            Some(Line {
                text: part_of(&sentence.text, (place, length)),
                mark,
                clip_id: sentence.clip_id,
                at_ms: sentence.word_start_ms,
                was_weak: sentence.weak,
            })
        }
    };
    Some(Asked { word, line })
}

/// Where on `page` a try of `asked` shows: `None` when it is of a sentence the page no
/// longer has.
pub fn spot_of(page: &Page, asked: &Asked) -> Option<Spot> {
    match &asked.line {
        None => Some(Spot::Word),
        Some(line) => page
            .sentences
            .iter()
            .position(|sentence| sentence.clip_id == line.clip_id && sentence.word_start_ms == line.at_ms)
            .map(Spot::Sentence),
    }
}

/// What numbers that are another engine's than the one chosen are of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Borrowed {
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
        Borrowed::History => format!("{}, chosen in Settings, has no history yet: this is {}'s.", chosen.name(), shown.name()),
        Borrowed::Word => format!("Rated by {}: {} has not rated this word yet.", shown.name(), chosen.name()),
    })
}

/// Which engines the numbers on a page can be of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Engines {
    /// The engine chosen in Settings: the one that scores tonight, and a practice try now.
    pub chosen: ScorerKind,
    /// The engine whose scores the list beside the page is made of.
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

/// What to work on in a word. `has_page`: whether a sound is a habit, with a page of its
/// own to go to.
fn advice(word: &FocusWord, language: Language, has_page: &dyn Fn(&str) -> bool) -> Section {
    match &word.trouble {
        // A practice try can come out weak in another sound, and says so beside its
        // result: this one is the habit.
        Trouble::Sound { ipa, .. } => Section {
            lead: Some(Lead {
                name: sound_name(language, ipa),
                heard: word.heard.as_deref().map(|heard| short_name(&heard_name(language, heard))).unwrap_or_default(),
                opens: has_page(ipa).then(|| ipa.clone()),
            }),
            ..section("The Sound to Work On", sounds::lookup(language, ipa).map(|sound| sound.how).unwrap_or("Listen to it, then to yourself."))
        },
        Trouble::Stress => section(
            "The Stress",
            "The stress is on the wrong part of the word. Listen for the part that is longest and loudest, and say \
             it the same way.",
        ),
        Trouble::Whole => section(
            "The Word as a Whole",
            "No single sound stands out. Listen to it, then to yourself, and say it again a little slower.",
        ),
    }
}

/// A sound an engine says it heard in place of another: its name, or "nothing".
pub fn heard_name(language: Language, heard: &str) -> String {
    if heard.is_empty() { "nothing".into() } else { sound_name(language, heard) }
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

/// A word's page. `in_week` is the week its counts are of ([`week_name`]), `transcript`
/// finds a clip's transcript, `name_of` an app's name, `clock` writes when a sentence was
/// said: its day as well as its time, since they are of a week.
pub fn word_page(
    word: &FocusWord,
    language: Language,
    in_week: &str,
    has_page: &dyn Fn(&str) -> bool,
    transcript: impl Fn(i64) -> Option<StoredTranscript>,
    name_of: impl Fn(&str) -> String,
    clock: impl Fn(UnixMillis) -> String,
) -> Page {
    let weak = word.occurrences.iter().filter(|occurrence| occurrence.weak.is_some());
    let sentences = each_once(weak.filter_map(|occurrence| sentence(&word.word, language, occurrence, &transcript, &name_of, &clock)), 5);
    Page {
        title: word.word.clone(),
        sounds: Some(word_sounds(word)),
        summary: right_of(word.said, word.weak, in_week),
        say: Some(word.word.clone()),
        practice: Some(word.word.clone()),
        hear_word: true,
        sections: vec![advice(word, language, has_page)],
        sentences,
        ..Page::default()
    }
}

/// The sentences to list, `most` of them at most, each wording once: a line said twice in
/// the same words is one line to practise, and the first of them is the one listed.
fn each_once(sentences: impl Iterator<Item = Sentence>, most: usize) -> Vec<Sentence> {
    let wording = |text: &str| -> String { text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect() };
    let mut listed = std::collections::HashSet::new();
    sentences.filter(|sentence| listed.insert(wording(&sentence.text))).take(most).collect()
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
    language: Language,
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
    let mark = place_of(word, segment, occurrence.start_ms);
    let weak = mark.zip(occurrence.weak);
    Some(Sentence {
        text: segment.text.clone(),
        mark,
        weak_places: weak.map(|((at, long), how)| WeakPlace { at, long, how }).into_iter().collect(),
        notes: weak.map(|_| note_of(language, &occurrence.off, None)).into_iter().collect(),
        weak: occurrence.weak.is_some(),
        line: mark.map(|mark| line_of(&segment.text, mark)),
        source,
        app: occurrence.bundle_id.clone(),
        clip_id: occurrence.clip_id,
        start_ms: segment.start_ms,
        end_ms: segment.end_ms,
        word_start_ms: occurrence.start_ms,
        word_end_ms: occurrence.end_ms,
    })
}

/// The page of a sound that is a habit: how often it comes out right, how it is made, a
/// reading written for it, and the person's own words it is weak in.
pub fn sound_page(habit: &SoundHabit, language: Language, in_week: &str) -> Page {
    let known = sounds::lookup(language, &habit.ipa);
    let mut sections = Vec::new();
    let reading = sov_core::readings::for_sound(language, &habit.ipa);
    match known {
        Some(sound) => sections.push(Section { reading, ..section("How It Is Made", sound.how) }),
        None if habit.ipa == STRESS => {
            let name = language.name();
            let article = if name.starts_with(['A', 'E', 'I', 'O', 'U']) { "an" } else { "a" };
            let text = format!(
                "In {article} {name} word one part is longer and louder than the rest. When it is the wrong part, the \
                 word is hard to recognize even with every sound right."
            );
            sections.push(Section { reading, ..section("What to Listen For", text) });
        }
        None => {}
    }
    if !habit.words.is_empty() {
        // How the word came out, whatever the sound did in it.
        let words = habit.words.iter().map(|word| WordRow::of(&word.word, word.weak, &word.turns, in_week)).collect();
        sections.push(Section { words, ..section("Words", "") });
    }
    if !habit.heard.is_empty() {
        let heard: Vec<String> = habit
            .heard
            .iter()
            .map(|(heard, count)| format!("{}, {}", heard_name(language, heard), if *count == 1 { "once".into() } else { format!("{count} times") }))
            .collect();
        sections.push(section(
            "Heard in Its Place",
            format!(
                "{}. This is the engine's hearing: by its authors' count it mishears about one sound in ten, of a \
                 fluent speaker too.",
                heard.join("; ")
            ),
        ));
    }
    Page {
        title: sound_name(language, &habit.ipa),
        sounds: known.map(|sound| (format!("/{}/", sound.ipa), Vec::new())),
        summary: right_of(habit.said, habit.weak, in_week),
        say: known.map(|sound| sound.example.to_owned()),
        sections,
        ..Page::default()
    }
}

/// Whether the window opens by itself when the app starts: while the app cannot do its
/// work (the microphone is not allowed, or an engine is missing) and nothing is scored
/// yet. A menu-bar app shows nothing at its start otherwise, so someone who has just
/// opened it would have no sign of what is left to do. Once anything is scored the
/// window holds a person's own words and is opened only by them.
pub fn opens_at_launch(microphone: MicAccess, missing: Option<Missing>, scored: bool) -> bool {
    !scored && (microphone != MicAccess::Allowed || missing.is_some())
}

/// Whether the app brings its engines up to date as it starts: when what is on the disk is
/// what an earlier version of the app installed. A first install is never begun by itself
/// (it is gigabytes, and the person has not been told of it yet), and neither is an engine
/// that was chosen in Settings and not installed.
pub fn updates_engines_at_launch(missing: Option<Missing>) -> bool {
    matches!(missing, Some(Missing::Update(_)))
}

/// The day's page before anything is scored in the language practised. Someone who chose
/// another language a moment ago is told that what they had is kept. Someone with no report
/// yet gets what has to be in place for one, each with the control that puts it right, when
/// the report comes, and what can be done meanwhile.
pub fn nothing_scored_page(ready: &Ready) -> Page {
    let language = ready.language;
    let kept: Vec<&str> = ready.kept.iter().filter(|other| **other != language).map(|other| other.name()).collect();
    if !kept.is_empty() {
        return Empty::page(
            "Summary",
            "waveform",
            format!("No {} Scored Yet", language.name()),
            format!("Your {} history is kept: choose that language in Settings to see it.", kept.join(" and ")),
        );
    }
    let step = |kind, title: &str, detail: String, end| Step { kind, title: title.to_owned(), detail, end };
    let microphone = match ready.microphone {
        MicAccess::Allowed => step(StepKind::Microphone, "Microphone", "The menu bar shows a dot while you are recorded.".into(), StepEnd::Done),
        MicAccess::NotAsked => step(StepKind::Microphone, "Microphone", "The menu bar shows a dot while you are recorded.".into(), StepEnd::Press("Allow…")),
        MicAccess::Denied => step(StepKind::Microphone, "Microphone", "Turned off for School of Voice, so nothing is recorded.".into(), StepEnd::Press("Open System Settings")),
    };
    let engines = {
        let (title, detail, end) = match (ready.work, ready.missing) {
            (Work::Installing(step), Some(Missing::Update(_))) => {
                (crate::engines::capital(&crate::engines::update_name(ready.update)), format!("Updating: {step}…"), StepEnd::Busy)
            }
            (Work::Installing(step), _) => ("Scoring engines".to_owned(), format!("Installing: {step}…"), StepEnd::Busy),
            (_, None) => ("Scoring engines".to_owned(), "They run on this Mac.".to_owned(), StepEnd::Done),
            // Two things in one go: what writes down the speech, which may be on the Mac
            // already, and what scores it. The other engine is a second download on top of
            // them, and is offered where it is chosen, in Settings.
            (_, Some(Missing::Engines)) => (
                "Scoring engines".to_owned(),
                format!("{}, run on this Mac", engines_size(ready.whisper_found)),
                StepEnd::Press("Install"),
            ),
            (_, Some(Missing::Scorer(kind))) => (kind.name().to_owned(), "2.3 GB, runs on this Mac".to_owned(), StepEnd::Press("Install")),
            // It starts by itself when this version of the app first runs: the button is
            // for an update that did not go in then.
            (_, Some(Missing::Update(_))) => {
                (crate::engines::capital(&crate::engines::update_name(ready.update)), crate::engines::update_note(ready.update), StepEnd::Press("Update"))
            }
        };
        step(StepKind::Engines, &title, detail, end)
    };
    let meetings = step(StepKind::Meetings, "Record my side of meetings", "Your voice only, and only while you wear headphones.".into(), StepEnd::Switch(ready.meetings));
    let login = match ready.login {
        Login::Waiting => step(StepKind::Login, "Open at login", "Allow it first: System Settings, General, Login Items & Extensions.".into(), StepEnd::Nothing),
        Login::Problem(why) => step(StepKind::Login, "Open at login", format!("macOS would not open School of Voice at login: {why}"), StepEnd::Press("Try Again")),
        login => step(StepKind::Login, "Open at login", "It records only while it is running.".into(), StepEnd::Switch(login.is_on())),
    };
    let mut page = Empty::page("Summary", "waveform", "Set Up School of Voice", "It records you as you dictate and in your meetings, and scores your pronunciation each night, on this Mac.");
    // Nothing is recorded without the microphone and nothing scored without the engines:
    // until both are there no hour is promised.
    let in_place = ready.missing.is_none() && ready.microphone == MicAccess::Allowed;
    let report = if in_place { format!("Your first report comes after {}.", ready.nightly_at) } else { String::new() };
    page.setup = Some(Setup {
        language,
        steps: vec![step(StepKind::Language, "Language", String::new(), StepEnd::Languages), microphone, engines, meetings, login],
        closing: match ready.clips {
            0 => report,
            clips => format!("{} waiting to be scored. {report}", count(clips as usize, "recording", "recordings")).trim_end().to_owned(),
        },
        practice: in_place,
    });
    page
}

/// What a first install downloads: the transcriber's model, unless a copy of it is on the
/// Mac already, and the engine that scores.
fn engines_size(whisper_found: bool) -> &'static str {
    if whisper_found { "0.4 GB" } else { "1.9 GB" }
}

/// The Practice page while nothing can be said into it: what it needs, and the one button
/// that brings it. None once it can.
pub fn practice_needs(microphone: MicAccess, missing: Option<Missing>, whisper_found: bool, work: &Work) -> Option<Page> {
    let installs = |title: String, text: &str, name| {
        let action = match work {
            Work::Installing(step) => EmptyAction::Busy(format!("Installing: {step}…")),
            _ => EmptyAction::Press(name, EmptyDoes::Install),
        };
        (title, text.to_owned(), action)
    };
    let (title, text, action) = match (missing, microphone) {
        (Some(Missing::Engines), _) => {
            installs("Practice Needs the Scoring Engines".into(), &format!("{}, once. They run on this Mac.", engines_size(whisper_found)), "Install")
        }
        (Some(Missing::Scorer(kind)), _) => installs(format!("{} Is Not Installed", kind.name()), "2.3 GB, once. It runs on this Mac.", "Install"),
        (Some(Missing::Update(_)), _) => installs("The Engines Need an Update".into(), "This version of School of Voice comes with newer ones.", "Update"),
        (None, MicAccess::NotAsked) => {
            ("Practice Needs the Microphone".into(), "It is open here only while you record.".into(), EmptyAction::Press("Allow…", EmptyDoes::AllowMicrophone))
        }
        (None, MicAccess::Denied) => (
            "Practice Needs the Microphone".into(),
            "It is turned off for School of Voice.".into(),
            EmptyAction::Press("Open System Settings", EmptyDoes::OpenMicrophoneSettings),
        ),
        (None, MicAccess::Allowed) => return None,
    };
    let mut page = Empty::page("Practice", "mic", title, text);
    if let Some(empty) = &mut page.empty {
        empty.action = Some(action);
    }
    Some(page)
}

/// The verdict on a practice try, in words: the engine, the grade and the sounds to work on.
pub fn attempt_text(attempt: &Attempt) -> String {
    let mut text = format!("{}: ", attempt.scorer.name());
    text.push_str(match attempt.grade {
        Grade::Clean => "✓ Right.",
        Grade::Close => "≈ Almost: a listener would follow, and it is not clean yet.",
        Grade::NotYet => "✗ Not yet: a listener would not take it for the word.",
    });
    let mut names: Vec<String> = Vec::new();
    for sound in attempt.sounds.iter().filter(|sound| sound.weak) {
        let name = match sound.heard.as_deref() {
            Some(heard) => {
                format!("{} (the engine heard {})", sound_name(attempt.language, &sound.ipa), heard_name(attempt.language, heard))
            }
            None => sound_name(attempt.language, &sound.ipa),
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
    text
}

/// How the page's word came out in a line said again, in a sentence: the verdict, how
/// that stands against the same line in speech, and the other words that came out weak.
pub fn said_text(said: &LineTry) -> String {
    let word = &said.word;
    let with_off = |sounds: &[String]| what_was_off(said.language, sounds).map(|off| format!(" ({off})")).unwrap_or_default();
    let mut text = format!("{}: ", said.scorer.name());
    text.push_str(&match (said.verdict, said.was_weak) {
        (Verdict::Right, true) => format!("✓ “{word}” came out right. In your speech it was weak in this line."),
        (Verdict::Right, false) => format!("✓ “{word}” came out right, as it did in your speech."),
        (Verdict::Weak(_), true) => format!("✗ “{word}” came out weak{}, as it did in your speech.", with_off(&said.off)),
        (Verdict::Weak(_), false) => format!("✗ “{word}” came out weak{}. In your speech it was right in this line.", with_off(&said.off)),
        (Verdict::Missed, _) => format!("“{word}” was not heard in this try. Say the whole line once more."),
    });
    if !said.weak.is_empty() {
        let others: Vec<String> = said.weak.iter().map(|other| format!("{}{}", other.written.1, with_off(&other.off))).collect();
        text.push_str(&format!(" Also weak: {}.", others.join(", ")));
    }
    if let Some(doubt) = &said.doubt {
        text.push_str(&format!(" The engine is not sure of this recording ({doubt}): try once more."));
    }
    text
}

/// How a practice try came out, in a sentence: on the page, and to VoiceOver.
pub fn outcome_text(outcome: &Outcome) -> String {
    match outcome {
        Outcome::Scored(attempt) => attempt_text(attempt),
        Outcome::Said(said) => said_text(said),
        Outcome::NothingHeard => "Nothing was heard. Try again, a little closer to the microphone.".into(),
        Outcome::Failed(why) => format!("That try could not be scored: {why}"),
    }
}

/// Whether one of `page`'s sections is about the sound of this name.
fn explains(page: &Page, name: &str) -> bool {
    page.sections.iter().any(|section| section.lead.as_ref().is_some_and(|lead| lead.name == name))
}

/// How a try came out. Its line says it in words, and a dot before them has its colour, as a
/// sentence that was read has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdicts {
    Right,
    /// A listener would follow, and something of it was off.
    Almost,
    Wrong,
}

/// What a try came to, on one line: a mark and a few words, with no number: of one word none
/// would mean anything ([`Grade`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Verdicted {
    /// None where nothing was judged.
    pub mark: Option<Verdicts>,
    /// "Almost: the th was weak"
    pub words: String,
    /// The words named in it that came out weak, to underline as everywhere, and what is
    /// told of each.
    pub weak: Vec<WeakPlace>,
    pub notes: Vec<Note>,
    /// At the line's end: that the recording was poor, where it was.
    pub aside: &'static str,
}

/// What came of a try, for its line.
pub fn verdicted(outcome: &Outcome) -> Verdicted {
    let plain = |words: String| Verdicted { mark: None, words, weak: Vec::new(), notes: Vec::new(), aside: "" };
    let clear = |doubt: &Option<String>| if doubt.is_some() { "not a clear recording, try again" } else { "" };
    match outcome {
        Outcome::Scored(attempt) => {
            let (mark, called) = match attempt.grade {
                Grade::Clean => (Verdicts::Right, "Right"),
                Grade::Close => (Verdicts::Almost, "Almost"),
                Grade::NotYet => (Verdicts::Wrong, "Not yet"),
            };
            let weak = if attempt.grade == Grade::Clean { None } else { weak_sounds(attempt) };
            let words = weak.map_or_else(|| called.to_owned(), |weak| format!("{called}: {weak}"));
            Verdicted { mark: Some(mark), words, weak: Vec::new(), notes: Vec::new(), aside: clear(&attempt.doubt) }
        }
        Outcome::Said(said) => {
            let (mark, words) = match (said.verdict, said.was_weak) {
                (Verdict::Right, true) => (Some(Verdicts::Right), "Right this time"),
                (Verdict::Right, false) => (Some(Verdicts::Right), "Right again"),
                (Verdict::Weak(_), true) => (Some(Verdicts::Wrong), "Still weak"),
                (Verdict::Weak(_), false) => (Some(Verdicts::Wrong), "Weak this time"),
                (Verdict::Missed, _) => (None, "Not heard. Say the whole line."),
            };
            let off = what_was_off(said.language, &said.off);
            let (words, weak) = with_the_others(words, off.as_deref(), said);
            let notes = said.weak.iter().take(weak.len()).map(|other| note_of(said.language, &other.off, Some(&other.written.1))).collect();
            Verdicted { mark, words, weak, notes, aside: clear(&said.doubt) }
        }
        Outcome::NothingHeard => plain("Nothing was heard. Try again, a little closer to the microphone.".into()),
        Outcome::Failed(why) => plain(format!("That try could not be scored: {why}")),
    }
}

/// How many of a try's sounds are named: what one more try can hold in mind. Of a sentence it
/// is as many of its other words.
const TRY_ADVICE: usize = 2;

/// `words`, how the page's word came out in a sentence, with what was `off` in it, and after
/// it the sentence's other words that came out weak, by name, with where they are in the line:
/// "Right this time, but wait was weak", "Still weak: r as in red. Also: wait". It is
/// said in one breath which of them is of which word, because an underline under a green dot,
/// with nothing to say so, was read as the one taking back the other.
fn with_the_others(words: &str, off: Option<&str>, said: &LineTry) -> (String, Vec<WeakPlace>) {
    let mut line = words.to_owned();
    if let Some(off) = off {
        line.push_str(&format!(": {off}"));
    }
    let mut places = Vec::new();
    if said.weak.is_empty() || said.verdict == Verdict::Missed {
        return (line, places);
    }
    let right = said.verdict == Verdict::Right;
    let verb = if said.weak.len() == 1 { "was" } else { "were" };
    line.push_str(&match (right, off) {
        (true, _) => ", but ".to_owned(),
        (false, Some(_)) => ". Also: ".to_owned(),
        (false, None) => format!(", and so {verb} "),
    });
    let more = said.weak.len().saturating_sub(TRY_ADVICE);
    for (nth, other) in said.weak.iter().take(TRY_ADVICE).enumerate() {
        line.push_str(match nth {
            0 => "",
            _ if more > 0 => ", ",
            _ => " and ",
        });
        let name = part_of(&said.text, other.written.0);
        places.push(WeakPlace { at: line.encode_utf16().count(), long: name.encode_utf16().count(), how: other.how });
        line.push_str(&name);
    }
    if more > 0 {
        line.push_str(&format!(" and {more} more"));
    }
    if right {
        line.push_str(&format!(" {verb} weak"));
    }
    (line, places)
}

/// What was off in a try, in a few words: "the th was weak", and of a sound that came out
/// as another, "the th came out as s".
fn weak_sounds(attempt: &Attempt) -> Option<String> {
    let mut weak: Vec<(String, Option<String>)> = Vec::new();
    for sound in attempt.sounds.iter().filter(|sound| sound.weak) {
        let name = short_name(&sound_name(attempt.language, &sound.ipa));
        if !weak.iter().any(|(known, _)| *known == name) {
            weak.push((name, sound.heard.as_deref().map(|heard| short_name(&heard_name(attempt.language, heard)))));
        }
    }
    weak.truncate(TRY_ADVICE);
    match weak.as_slice() {
        [] => None,
        [(name, Some(heard))] if !heard.is_empty() => Some(format!("the {name} came out as {heard}")),
        [(name, _)] => Some(format!("the {name} was weak")),
        [(first, _), (second, _), ..] => Some(format!("the {first} and the {second} were weak")),
    }
}

/// How the sounds a practice try came out weak in are made, in the word's order, each with
/// what was heard in its place. A try goes wrong in a sound the day's speech did not as
/// often as in the same one, and the name alone is no direction. A sound that `page`
/// explains how to make already is not explained twice.
pub fn attempt_advice(attempt: &Attempt, page: &Page) -> Vec<(String, String)> {
    let mut advice: Vec<(String, String)> = Vec::new();
    for sound in attempt.sounds.iter().filter(|sound| sound.weak) {
        let name = sound_name(attempt.language, &sound.ipa);
        let heard = sound.heard.as_deref().map(|heard| short_name(&heard_name(attempt.language, heard))).unwrap_or_default();
        if explains(page, &name) {
            continue;
        }
        let line = Lead { name, heard, opens: None };
        let Some(known) = sounds::lookup(attempt.language, &sound.ipa) else { continue };
        if !advice.iter().any(|(told, _)| *told == line.written()) {
            advice.push((line.written(), known.how.to_owned()));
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

pub fn hundred(rating: f64) -> i64 {
    (rating * 100.0).round() as i64
}

fn parse_day(date: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()
}

/// A day as written under a chart and in a list: "9 Dec".
pub fn short_day(date: &str) -> String {
    parse_day(date).map_or_else(|| date.to_owned(), |day| dates::day(day, Form::Short))
}

fn long_day(date: &str) -> String {
    parse_day(date).map_or_else(|| date.to_owned(), |day| dates::day(day, Form::Long))
}

/// A day the history has kept, which may be of another year than `today`: it is written
/// with its year then, since the history is not cleared with the weeks.
fn kept_day(date: &str, today: &str) -> String {
    use chrono::Datelike;
    match (parse_day(date), parse_day(today)) {
        (Some(day), Some(today)) if day.year() != today.year() => dates::day(day, Form::LongYear),
        _ => long_day(date),
    }
}

fn count(n: usize, one: &str, many: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {many}") }
}

/// The Summary: how the person's speech goes over the weeks, by `scorer`'s numbers. The
/// window adds the chart of speech and the words of its stretch (`speech`, `words_part`).
/// `chosen` is the engine chosen in Settings: another one's history says whose it is.
/// `keeping`: whether a history of words is kept.
pub fn summary_page(standing: &Standing, scorer: ScorerKind, chosen: ScorerKind, keeping: bool) -> Page {
    let mut page = Page { title: "Summary".into(), ..Page::default() };
    if standing.days.is_empty() {
        return Empty::page(
            "Summary",
            "chart.bar",
            "No History Yet",
            format!(
                "Nothing is kept of your {} yet. It starts with tonight's run, or with a word you practice.",
                standing.scoring.language.name()
            ),
        );
    }
    if !keeping {
        page.summary.push_str("The history of words is turned off in Settings.");
    }
    page.summary = with_whose(&page.summary, borrowed(Borrowed::History, scorer, chosen));
    page
}

/// How a word comes out in speech over the weeks, for its page: the days as a chart, and in
/// words only what no chart shows. That it was practised is said, and how well is not: a
/// try is rated where it is made, and says nothing of the word in speech.
fn history_section(word: &WordStanding, today: &str) -> Section {
    let chart = word_chart(word, today);
    let mut parts: Vec<String> = Vec::new();
    if history::right(word.said, word.weak).is_none() {
        parts.push("Not counted in your speech yet.".to_owned());
    }
    if chart.is_none() {
        match (word.practised_days, &word.last_practised) {
            (1, Some(date)) => parts.push(format!("Practiced on {}.", kept_day(date, today))),
            (days @ 2.., Some(date)) => parts.push(format!("Practiced on {days} days, the last on {}.", kept_day(date, today))),
            _ => {}
        }
    }
    Section { chart, ..section("Times You Said It", parts.join(" ")) }
}

/// A word's chart goes back this many days: the days it is being worked on.
const WORD_CHART_DAYS: i64 = 30;

/// A word by the day: a bar for each day it was said, as tall as the times it was said, the
/// ones that came out right full and the others hollow. A day it was practised on has a mark
/// under it, and no more: where the person put their attention, beside what their speech did.
/// Every day up to `today` has a slot. `None` when the word has nothing in the days shown.
fn word_chart(word: &WordStanding, today: &str) -> Option<Chart> {
    let today = parse_day(today)?;
    let first = word.days.iter().filter_map(|day| parse_day(&day.date)).min()?;
    let from = first.max(today - chrono::Duration::days(WORD_CHART_DAYS - 1));
    let dates: Vec<String> = from.iter_days().take_while(|day| *day <= today).map(|day| day.format("%Y-%m-%d").to_string()).collect();
    let days: Vec<Option<&history::WordDay>> = dates.iter().map(|date| word.days.iter().find(|day| day.date == *date)).collect();
    let times: Vec<Option<Times>> =
        days.iter().map(|day| day.filter(|day| day.said > 0).map(|day| Times { right: day.said - day.weak.min(day.said), said: day.said })).collect();
    let practised: Vec<bool> = days.iter().map(|day| day.is_some_and(|day| day.tries > 0)).collect();
    if times.iter().all(Option::is_none) && !practised.contains(&true) {
        return None;
    }
    let tips = dates
        .iter()
        .zip(times.iter().zip(&practised))
        .map(|(date, (times, practised))| {
            let said = times.map(|times| format!("right {} of {}", times.right, times.said));
            let parts: Vec<String> = said.into_iter().chain(practised.then(|| "practiced".to_owned())).collect();
            (!parts.is_empty()).then(|| format!("{}: {}", long_day(date), parts.join(", ")))
        })
        .collect();
    // A name under every day while the days are few (the chart leaves out the ones a
    // narrow window has no room for); under a longer stretch, under today and each day a
    // whole number of weeks before it.
    let last = dates.len() - 1;
    let ticks = (0..dates.len())
        .filter(|slot| dates.len() <= crate::chart::WRITTEN || (last - slot).is_multiple_of(7))
        .map(|slot| (slot, short_day(&dates[slot])))
        .collect();
    let on = times.iter().flatten().count();
    let (right, said) = times.iter().flatten().fold((0, 0), |(right, said), day| (right + day.right, said + day.said));
    let marked = practised.iter().filter(|practised| **practised).count();
    let mut spoken = match (dates.iter().zip(&times).find(|(_, day)| day.is_some()), dates.iter().zip(&times).rfind(|(_, day)| day.is_some())) {
        (Some((first, _)), Some((last, _))) => format!(
            "By the day: right {right} of {said} times on {}, from {} to {}.",
            count(on, "day", "days"),
            short_day(first),
            short_day(last)
        ),
        _ => "By the day: not said.".to_owned(),
    };
    if marked > 0 {
        spoken.push_str(&format!(" Practiced on {}.", count(marked, "day", "days")));
    }
    Some(Chart { bars: Bars::Said(times), marks: practised, ticks, tips, spoken, ..Chart::default() })
}

/// How far back what is kept goes, as a page says when something was last said in it.
pub fn kept_for(days: u32) -> String {
    match days {
        1 => "in the last day".to_owned(),
        14 => "in the last 2 weeks".to_owned(),
        21 => "in the last 3 weeks".to_owned(),
        days => format!("in the last {days} days"),
    }
}

/// The page of a bookmarked word that has no history and was not said in what is kept.
fn plain_word_page(word: &str, kept: &str) -> Page {
    Page {
        title: word.to_owned(),
        summary: format!("Not said {kept}"),
        say: Some(word.to_owned()),
        practice: Some(word.to_owned()),
        ..Page::default()
    }
}

/// The page of a word that was looked for: every time it is still kept, the weak ones
/// first. `clock` writes the day as well as the time, since they are of many days.
pub fn found_word_page(
    word: &FocusWord,
    language: Language,
    kept: &str,
    has_page: &dyn Fn(&str) -> bool,
    transcript: impl Fn(i64) -> Option<StoredTranscript>,
    name_of: impl Fn(&str) -> String,
    clock: impl Fn(UnixMillis) -> String,
) -> Page {
    let sentences = each_once(word.occurrences.iter().filter_map(|occurrence| sentence(&word.word, language, occurrence, &transcript, &name_of, &clock)), 8);
    Page {
        title: word.word.clone(),
        sounds: Some(word_sounds(word)),
        summary: right_of(word.said, word.weak, kept),
        say: Some(word.word.clone()),
        practice: Some(word.word.clone()),
        hear_word: true,
        sections: if word.weak > 0 { vec![advice(word, language, has_page)] } else { Vec::new() },
        sentences,
        ..Page::default()
    }
}

/// Where `query` (in lower case, as a search matches) is first found in `text`, as a
/// start and a length in UTF-16 units, which is how a sentence's marks are counted.
fn found_at(text: &str, query: &str) -> Option<(usize, usize)> {
    if query.is_empty() {
        return None;
    }
    text.char_indices().find_map(|(at, _)| {
        // The match is as long as the letters of `text` whose lower case spells the query.
        let mut spelled = String::new();
        let mut end = at;
        for letter in text[at..].chars() {
            if spelled.len() >= query.len() {
                break;
            }
            spelled.extend(letter.to_lowercase());
            end += letter.len_utf8();
        }
        (spelled == query).then(|| (text[..at].encode_utf16().count(), text[at..end].encode_utf16().count()))
    })
}

/// A sentence that was found, as a narrow row of the list shows it: from the word before
/// the one that holds what was looked for, so that the row shows why it is there. A row
/// that began with the sentence showed its first words and cut off before the match. One
/// that has the match among its first words is shown from its start.
pub fn found_excerpt(text: &str, query: &str) -> String {
    let Some((start, _)) = found_at(text, query) else { return text.to_owned() };
    // `found_at` counts as AppKit does; the cut is made where Rust counts.
    let mut units = 0;
    let at = text
        .char_indices()
        .find(|(_, letter)| {
            let before = units;
            units += letter.len_utf16();
            before >= start
        })
        .map_or(text.len(), |(at, _)| at);
    let word_start = |end: usize| text[..end].char_indices().rev().find(|(_, letter)| letter.is_whitespace()).map_or(0, |(space, letter)| space + letter.len_utf8());
    let word = word_start(at);
    let from = word_start(text[..word].trim_end().len());
    // A match the row shows anyway, from the sentence's start, is left where it is.
    if text[..from].chars().count() <= EXCERPT_KEEPS { text.to_owned() } else { format!("…{}", &text[from..]) }
}

/// A found sentence is shown from its start when no more than this many letters come
/// before the word ahead of the match: about half of what a row of the list has room for.
const EXCERPT_KEEPS: usize = 12;

/// The page of a sentence that was found: the sentence, set large with what was looked for
/// heavier in it, and the one before it and the one after it standing back as what was said
/// around it; each can be played. Where and when it was said is over them, once: the three
/// are of one recording, moments apart.
pub fn found_sentence_page(
    found: &FoundSentence,
    query: &str,
    transcript: Option<&StoredTranscript>,
    name_of: impl Fn(&str) -> String,
    clock: impl Fn(UnixMillis) -> String,
) -> Page {
    let when = clock(found.clip_started_at + found.start_ms);
    let source = match found.bundle_id.as_deref() {
        Some(app) => format!("{} · {when}", said_in(app, name_of)),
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
                .map(|(index, segment)| (index == found.segment, segment))
                .map(|(hit, segment)| Sentence {
                    text: segment.text.trim().to_owned(),
                    mark: if hit { found_at(segment.text.trim(), query) } else { None },
                    weak_places: Vec::new(),
                    notes: Vec::new(),
                    source: String::new(),
                    app: None,
                    clip_id: found.clip_id,
                    start_ms: segment.start_ms,
                    end_ms: segment.end_ms,
                    word_start_ms: segment.start_ms,
                    word_end_ms: segment.end_ms,
                    weak: false,
                    // Nothing of a sentence around the one found is the one: all of it stands back.
                    line: if hit { None } else { Some((0, 0)) },
                })
                .collect()
        }
        None => Vec::new(),
    };
    Page { summary: source, sentences: around, ..Page::default() }
}

/// When a search finds nothing.
pub fn nothing_found_page(query: &str, kept: &str) -> Page {
    Empty::page("Nothing found", "magnifyingglass", format!("No Results for “{query}”"), format!("Nothing you said {kept} has it. Check the spelling, or try another word."))
}

/// The page of a word nothing is kept of but its history: it is not in the week's list, and
/// no recording of it is left.
fn kept_word_page(word: &WordStanding, kept: &str, today: &str) -> Page {
    let last = word.days.iter().rfind(|day| day.said > 0);
    Page {
        title: word.word.clone(),
        summary: match last {
            Some(day) => format!("Last said {}: right {} of {}", kept_day(&day.date, today), day.said - day.weak.min(day.said), count(day.said as usize, "time", "times")),
            None => format!("Not said {kept}"),
        },
        say: Some(word.word.clone()),
        practice: Some(word.word.clone()),
        ..Page::default()
    }
}

/// A word's page, from whatever is known of the word. `said` is its page from what is kept
/// of its speech (the day's list, or every time it is still kept), when anything is;
/// `history` is what the history has of it, and whose numbers those are. A word of the
/// history alone gets its name, the buttons and its history, and a word nothing is known
/// of its name and the buttons. `today` is where the history's chart ends, and `kept` says
/// how far back what is kept goes ([`kept_for`]).
pub fn word_with_history(
    word: &str,
    said: Option<Page>,
    history: Option<(&WordStanding, ScorerKind)>,
    engines: Engines,
    today: &str,
    kept: &str,
) -> Page {
    let Some((history, rated)) = history else { return said.unwrap_or_else(|| plain_word_page(word, kept)) };
    let mut section = history_section(history, today);
    section.text = with_whose(&section.text, rated_by(rated, engines));
    Page { history: Some(section), ..said.unwrap_or_else(|| kept_word_page(history, kept, today)) }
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
    pending: Option<(u64, Asked, Option<R>)>,
    /// The last try that has its result, and what it was of.
    last: Option<(Asked, Outcome)>,
}

impl<R> Default for Practice<R> {
    fn default() -> Self {
        Self { pending: None, last: None }
    }
}

impl<R> Practice<R> {
    /// A try has begun: the one before it, if its result is still out, is no longer
    /// waited for.
    pub fn begin(&mut self, number: u64, asked: Asked, recording: R) {
        self.pending = Some((number, asked, Some(recording)));
    }

    /// Closes the microphone of the try being recorded; its result is still waited for.
    /// `false` when nothing was being recorded.
    pub fn stop(&mut self) -> bool {
        self.pending.as_mut().and_then(|(_, _, recording)| recording.take()).is_some()
    }

    /// A try could not begin, and why is what there is to show of it.
    pub fn refuse(&mut self, asked: Asked, why: Outcome) {
        self.pending = None;
        self.last = Some((asked, why));
    }

    /// The result of try `number` is here. `false`: nobody waits for it, and it is dropped.
    pub fn arrived(&mut self, number: u64, outcome: Outcome) -> bool {
        match self.pending.take_if(|(waited, _, _)| *waited == number) {
            Some((_, asked, _)) => {
                self.last = Some((asked, outcome));
                true
            }
            None => false,
        }
    }

    /// The page is `word`'s now, or no word's: a try of another word goes, its microphone
    /// closed and its result not waited for.
    pub fn keep_to(&mut self, word: Option<&str>) {
        self.pending.take_if(|(_, tried, _)| Some(tried.word.as_str()) != word);
        self.last.take_if(|(tried, _)| Some(tried.word.as_str()) != word);
    }

    /// Whether the microphone is open.
    pub fn is_recording(&self) -> bool {
        matches!(self.pending, Some((_, _, Some(_))))
    }

    /// The last try that has its result.
    pub fn last(&self) -> Option<&Outcome> {
        self.last.as_ref().map(|(_, outcome)| outcome)
    }

    /// What the last try that has its result was of.
    pub fn last_asked(&self) -> Option<&Asked> {
        self.last.as_ref().map(|(asked, _)| asked)
    }

    /// What the try on its way is of.
    pub fn awaited(&self) -> Option<&Asked> {
        self.pending.as_ref().map(|(_, asked, _)| asked)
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
/// what it does. Clips that wait are said in the line, short, and the button under it
/// scores them. `waiting`: how many, and whether all of them are today's.
pub fn footer(
    work: &Work,
    missing: Option<Missing>,
    waiting: (i64, bool),
    problem: Option<&str>,
) -> (String, Option<(String, FootAction)>) {
    let installed = missing.is_none();
    let (waiting, _today) = waiting;
    let score = || (waiting > 0).then_some(("Score Now".to_owned(), FootAction::Score));
    // Short: it stands beside its button in the narrowest sidebar.
    let waits = if waiting == 0 { String::new() } else { count(waiting as usize, "recording", "recordings") };
    let update = matches!(missing, Some(Missing::Update(_)));
    let install = || Some((if update { "Update" } else { "Install" }.to_owned(), FootAction::Install));
    match work {
        Work::Installing(step) if update => (format!("Updating the engines: {step}…"), None),
        Work::Installing(step) => (format!("Installing: {step}…"), None),
        Work::Scoring(None) => ("Starting the engines…".into(), None),
        Work::Scoring(Some(progress)) => {
            let what = if progress.stage == Stage::Transcribing { "Transcribing" } else { "Scoring" };
            (format!("{what} {} of {}…", progress.done + 1, progress.of), None)
        }
        Work::Idle => match (problem, installed, waiting) {
            (Some(problem), false, _) => (problem.to_owned(), install()),
            (Some(problem), true, _) => (problem.to_owned(), score()),
            (None, false, _) => (
                // Reached only by someone whose engines went missing after their first
                // report, or who chose an engine and did not install it: said in a line,
                // since nothing new is scored until then. The sizes are in Settings.
                match missing {
                    Some(Missing::Scorer(kind)) => format!("{} is not installed, so nothing new is scored.", kind.name()),
                    // After an update that did not go in by itself (no network when this
                    // version of the app first ran).
                    Some(Missing::Update(_)) => "The engines’ update is not in yet, so nothing new is scored.".into(),
                    _ => "The engines are not installed, so nothing new is scored.".into(),
                },
                install(),
            ),
            (None, true, _) => (waits, score()),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_week_that_ended_before_yesterday_is_called_by_its_last_day() {
        assert_eq!(week_name("2026-12-16", "2026-12-16"), "this week");
        assert_eq!(week_name("2026-12-15", "2026-12-16"), "this week", "the night's run scores the day before");
        assert_eq!(week_name("2026-12-14", "2026-12-16"), "in the week to 14 Dec");
        let word = FocusWord { said: 7, weak: 2, ..focus("think", 1, th()) };
        let page = page_of_week(&word, "in the week to 14 Dec");
        assert_eq!(page.summary, "Right 5 of 7 times in the week to 14 Dec");
        assert_eq!(word_speech(&word, false, "in the week to 14 Dec").spoken, "think: Right 5 of 7 times in the week to 14 Dec");
    }

    /// A word's page with nothing kept of its sentences, and no sound with a page.
    fn page_of_week(word: &FocusWord, in_week: &str) -> Page {
        word_page(word, ENGLISH, in_week, &|_| false, |_| None, |_| String::new(), |_| String::new())
    }

    #[test]
    fn a_day_the_history_kept_from_another_year_is_written_with_its_year() {
        assert_eq!(kept_day("2026-11-03", "2026-12-16"), "Tuesday, 3 November");
        assert_eq!(kept_day("2025-12-16", "2026-12-16"), "Tuesday, 16 December 2025", "a year ago to the day is not today");
    }

    #[test]
    fn the_window_opens_by_itself_only_while_the_setup_is_not_done() {
        // The first start: macOS has not asked about the microphone and nothing is installed.
        // Engines of an earlier version are brought up to date as the app starts; a first
        // install, and an engine chosen and not installed, wait for the person.
        assert!(updates_engines_at_launch(Some(Missing::Update(ScorerKind::Pronunciada))));
        assert!(updates_engines_at_launch(Some(Missing::Update(ScorerKind::OpenPronounce))));
        assert!(!updates_engines_at_launch(Some(Missing::Engines)));
        assert!(!updates_engines_at_launch(Some(Missing::Scorer(ScorerKind::OpenPronounce))));
        assert!(!updates_engines_at_launch(None));
        assert!(opens_at_launch(MicAccess::NotAsked, Some(Missing::Engines), false));
        // One of the two is enough to leave the app unable to work.
        assert!(opens_at_launch(MicAccess::Denied, None, false));
        assert!(opens_at_launch(MicAccess::Allowed, Some(Missing::Engines), false));
        assert!(opens_at_launch(MicAccess::Allowed, Some(Missing::Scorer(ScorerKind::OpenPronounce)), false));
        // Set up, with the first night still to come: the menu bar alone.
        assert!(!opens_at_launch(MicAccess::Allowed, None, false));
        // With anything scored the window shows a person's words, and stays shut whatever
        // has gone missing since.
        assert!(!opens_at_launch(MicAccess::Denied, Some(Missing::Engines), true));
    }
    use sov_core::Scoring;

    const ENGLISH: Language = Language::English;
    use crate::practice::{TriedSound, WeakOther};
    use sov_core::db::{StoredSegment, StoredWord};
    use sov_core::report::{ACCEPT, HabitWord};

    fn occurrence(score: f64) -> Occurrence {
        Occurrence {
            clip_id: 7,
            position: 2,
            segment: 1,
            start_ms: 2_400,
            end_ms: 2_900,
            weak: (score < ACCEPT).then_some(Weakness::Word),
            off: if score < ACCEPT { vec!["θ".into()] } else { Vec::new() },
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
            language: ENGLISH,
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
            words: vec![
                HabitWord { word: "think".into(), said: 7, weak: 5, turns: history::turns([(4, 4), (3, 1)]) },
                HabitWord { word: "method".into(), said: 3, weak: 0, turns: vec![true; 3] },
            ],
            heard: Vec::new(),
        }
    }

    #[test]
    fn a_word_opened_from_the_summary_or_the_bookmarks_has_its_page_under_their_row() {
        let none = Lists::default();
        for row in [Row::Summary, Row::Bookmarks] {
            assert_eq!(page_word(None, &none, row, Some("kind")).as_deref(), Some("kind"), "{row:?}");
            assert_eq!(page_word(None, &none, row, None), None, "{row:?}: nothing opened, the row's own page");
        }
        assert_eq!(page_word(None, &none, Row::Sound(0), Some("kind")).as_deref(), Some("kind"), "nor does one opened from a sound's words leave the sound");
        assert_eq!(page_word(None, &none, Row::WordsHeading, Some("kind")), None);
        // One named by a try on a word's page is shown over that word, which is the row's own.
        let week = report(vec![focus("think", 1, th())], Vec::new());
        assert_eq!(page_word(Some(&week), &none, Row::Word(0), Some("wait")).as_deref(), Some("wait"));
        assert_eq!(page_word(Some(&week), &none, Row::Word(0), None).as_deref(), Some("think"));
    }

    fn lists(bookmarks: &[&str]) -> Lists {
        Lists { bookmarks: bookmarks.iter().map(|word| (*word).to_owned()).collect(), found: None }
    }

    #[test]
    fn the_list_is_the_places_then_the_words_to_work_on_then_the_sounds() {
        let report = report(
            vec![focus("think", 1, th()), focus("method", 1, th()), focus("already", 4, Trouble::Whole)],
            vec![habit()],
        );
        use Row::*;
        let (day, none) = (Some(&report), Lists::default());
        assert_eq!(rows(day, &none), [Summary, Practice, Bookmarks, WordsHeading, Word(0), Word(1), Word(2), SoundsHeading, Sound(0)]);
        assert_eq!(first_choice(&rows(day, &none), false), 0, "the Summary, not the first word");

        let title = |row| row_title(day, &none, row);
        assert_eq!(title(WordsHeading), "Words to work on");
        assert_eq!(title(Word(1)), "method");
        assert_eq!(title(Sound(0)), "th as in think");

        let quiet = self::report(vec![], vec![]);
        assert_eq!(rows(Some(&quiet), &none), [Summary, Practice, Bookmarks]);
        assert_eq!(anchors(&rows(day, &none)), 3, "the places stay in sight over the words");
        assert_eq!((title(Practice), Practice.symbol()), ("Practice".to_owned(), Some("mic")));
        assert_eq!(first_choice(&rows(Some(&quiet), &none), false), 0);
    }

    #[test]
    fn a_heading_of_the_list_says_which_days_its_rows_are_of() {
        // The report of the tests is of 7 December: the week up to it began in November.
        let week = report(vec![focus("think", 1, th())], vec![habit()]);
        let words = heading_tip(Some(&week), Row::WordsHeading).unwrap();
        assert!(words.starts_with("Your speech of 1 – 7 December, the seven days up to the newest one scored"), "{words}");
        let sounds = heading_tip(Some(&week), Row::SoundsHeading).unwrap();
        assert!(sounds.starts_with("Your speech of 1 – 7 December:"), "{sounds}");
        // A week that began in another month names both.
        let early = Report { date: "2026-12-03".into(), ..week.clone() };
        assert!(heading_tip(Some(&early), Row::WordsHeading).unwrap().starts_with("Your speech of 27 November – 3 December,"));
        // What the numbers are stands beside the heading. Its first word can stand alone.
        assert_eq!(heading_days(Some(&week), Row::SoundsHeading, "this week").as_deref(), Some("Right this\u{a0}week"));
        assert_eq!(heading_days(Some(&week), Row::WordsHeading, "in the week to 7 Dec").as_deref(), Some("Right to\u{a0}7\u{a0}Dec"));
        assert_eq!((heading_days(Some(&week), Row::FoundWordsHeading, "this week"), heading_days(None, Row::WordsHeading, "this week")), (None, None));
        // Only a heading has one, and only with a report to be of.
        assert_eq!(heading_tip(Some(&week), Row::Word(0)), None);
        assert_eq!(heading_tip(None, Row::WordsHeading), None);
    }

    #[test]
    fn a_row_is_an_anchor_a_heading_a_button_or_something_of_the_persons_own() {
        use Row::*;
        // The anchors have symbols, are places, and lead the list; a search has none.
        for row in [Summary, Bookmarks] {
            assert!(row.is_anchor() && row.symbol().is_some() && row.is_place() && !row.is_heading() && !row.is_content(), "{row:?}");
        }
        assert_eq!(anchors(&[Summary, Bookmarks, WordsHeading, Word(0)]), 2);
        assert_eq!(anchors(&[Bookmarks, SoundsHeading, Sound(0)]), 1);
        assert_eq!(anchors(&[FoundWordsHeading, FoundWord(0)]), 0);
        // What is the person's own is set in the page's face, and is a place.
        for row in [Word(0), Sound(0), FoundWord(0), FoundSentence(0)] {
            assert!(row.is_content() && row.is_place() && row.symbol().is_none() && !row.is_anchor() && !row.is_heading(), "{row:?}");
        }
        // A heading is no place.
        for row in [WordsHeading, SoundsHeading, FoundWordsHeading, FoundSentencesHeading] {
            assert!(row.is_heading() && !row.is_place() && !row.is_content() && !row.is_anchor(), "{row:?}");
        }
    }

    #[test]
    fn the_arrow_keys_cross_between_the_anchors_and_the_first_place_under_them() {
        use Row::*;
        let list = [Summary, Bookmarks, WordsHeading, Word(0), Word(1)];
        assert_eq!(crossing(&list, 1, true), Some(3), "down from the last anchor, past the heading");
        assert_eq!(crossing(&list, 3, false), Some(1), "and up again");
        // Every other key stays in the table it was pressed in.
        for (chosen, down) in [(0, true), (0, false), (1, false), (3, true), (4, false), (4, true)] {
            assert_eq!(crossing(&list, chosen, down), None, "{chosen} {down}");
        }
        // Nothing under the anchors, or no anchors over what a search found: nowhere to cross to.
        assert_eq!(crossing(&[Summary, Bookmarks], 1, true), None);
        assert_eq!(crossing(&[Bookmarks, SoundsHeading], 0, true), None);
        assert_eq!(crossing(&[FoundWordsHeading, FoundWord(0)], 1, false), None);
        assert_eq!(crossing(&[], 0, true), None);
    }

    #[test]
    fn a_long_day_lists_its_first_twenty_words_and_no_more() {
        let words: Vec<FocusWord> = (0..25).map(|index| focus(&format!("word{index}"), 4, Trouble::Whole)).collect();
        let long = report(words, vec![]);
        // The three places, the heading and twenty words: one list of one length.
        assert_eq!(rows(Some(&long), &Lists::default()).len(), 3 + 1 + 20);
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
        let lists = lists(&["method", "thorough"]);
        let rows = rows(Some(&day), &lists);
        use Row::*;
        assert_eq!(rows, [Summary, Practice, Bookmarks, WordsHeading, Word(0), Word(1), SoundsHeading, Sound(0)]);
        let target = |row| target_of(Some(&day), &lists, row);
        assert_eq!(target(Word(1)), Some(Target::Word("method".into())));
        assert_eq!(target(Bookmarks), Some(Target::Bookmarks));
        assert_eq!(target(Practice), Some(Target::Practice));
        assert_eq!(target(Sound(0)), Some(Target::Sound("θ".into())));
        assert_eq!(target(WordsHeading), None);
        let find = |target: Target| row_of(Some(&day), &lists, &rows, &target);
        assert_eq!(find(Target::Bookmarks), Some(2));
        assert_eq!(find(Target::Marked("method".into())), Some(2), "a word opened from the bookmarks is under them, though the day lists it too");
        assert_eq!(find(Target::Practice), Some(1));
        assert_eq!(find(Target::FoundWord("method".into())), Some(5), "a word a search found, when the search is over: in the week's list");
        assert_eq!(find(Target::OfSound("θ".into(), "method".into())), Some(7), "a word opened from a sound's page is under the sound");
        assert_eq!(find(Target::OfWord("think".into(), "wait".into())), Some(4), "a word opened from another word's page is under that word");
        assert_eq!(find(Target::OfWord("gone".into(), "wait".into())), None);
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
    fn a_search_shows_what_it_found_under_the_places() {
        use sov_core::search::{Found, FoundWord};
        let found = Found { query: "think".into(), words: vec![FoundWord { word: "think".into(), said: 3 }], sentences: vec![found_sentence()] };
        let lists = Lists { found: Some(found), ..lists(&["method"]) };
        let day = report(vec![focus("think", 1, th())], vec![habit()]);
        use Row::*;
        let rows = rows(Some(&day), &lists);
        assert_eq!(rows, [Summary, Practice, Bookmarks, FoundWordsHeading, FoundWord(0), FoundSentencesHeading, FoundSentence(0)]);
        assert_eq!(first_choice(&rows, true), 4, "the first thing found, and not a place");
        assert_eq!(row_title(Some(&day), &lists, FoundSentence(0)), "I think the method works.");
        assert_eq!(target_of(Some(&day), &lists, FoundSentence(0)), Some(Target::FoundSentence(7, 1)));
        // Under it where it was said, and what was said on the Practice page by that name.
        assert!(found_source(&found_sentence(), |_| "Claude".into()).starts_with("Claude · "));
        let here = sov_core::search::FoundSentence { bundle_id: Some(sov_core::session::APP.into()), ..found_sentence() };
        assert!(found_source(&here, |id| id.to_owned()).starts_with("Practice · "));

        let nothing = Lists { found: Some(Found::default()), ..Lists::default() };
        let rows = self::rows(Some(&day), &nothing);
        assert_eq!(rows, [Summary, Practice, Bookmarks]);
        assert_eq!(first_choice(&rows, true), 3, "past the last row: the page says that nothing was found");
        let said = nothing_found_page("xyz", &kept_for(7)).empty.unwrap();
        assert_eq!((said.symbol, said.title.as_str()), ("magnifyingglass", "No Results for “xyz”"));
        assert_eq!(said.text, "Nothing you said in the last 7 days has it. Check the spelling, or try another word.");
        assert_eq!((kept_for(1).as_str(), kept_for(14).as_str(), kept_for(21).as_str()), ("in the last day", "in the last 2 weeks", "in the last 3 weeks"));
    }

    #[test]
    fn a_sentence_that_was_found_is_shown_with_the_one_before_it_and_the_one_after() {
        let sentence = found_sentence();
        let segment = |text: &str, start_ms| StoredSegment { start_ms, end_ms: start_ms + 1_800, text: text.into(), confidence: 0.9, words: Vec::<StoredWord>::new() };
        let transcript = StoredTranscript {
            language: ENGLISH,
            clip_id: 7,
            text: String::new(),
            segments: vec![segment("First.", 0), segment("I think the method works.", 2_000), segment("Third.", 4_000), segment("Fourth.", 6_000)],
            confidence: 0.9,
            model: "test".into(),
        };
        let page = found_sentence_page(&sentence, "th", Some(&transcript), |_| "Claude".into(), |at| format!("t{at}"));
        assert_eq!(page.summary, "Claude · t1002000");
        let texts: Vec<&str> = page.sentences.iter().map(|sentence| sentence.text.as_str()).collect();
        assert_eq!(texts, ["First.", "I think the method works.", "Third."]);
        assert_eq!((page.sentences[1].start_ms, page.sentences[1].end_ms, page.hear_word), (2_000, 3_800, false));
        assert!(page.practice.is_none());
        // Where and when is said once, under the title: the three are of one recording.
        assert!(page.sentences.iter().all(|sentence| sentence.source.is_empty()));
        // In the list's narrow row the sentence is shown from the word before the match.
        assert_eq!(found_excerpt("The tide comes in under any circumstances at noon", "stance"), "…any circumstances at noon");
        assert_eq!(found_excerpt("His stance is clear", "stance"), "His stance is clear", "among the first words: from the start");
        assert_eq!(found_excerpt("Stance matters", "stance"), "Stance matters");
        assert_eq!(found_excerpt("Always verify the checksum", "the"), "Always verify the checksum", "the row shows the match anyway");
        assert_eq!(found_excerpt("né très bien, the method works", "meth"), "…the method works", "counted as AppKit counts, cut as Rust does");
        assert_eq!(found_excerpt("nothing of it here", "xyz"), "nothing of it here");
        // What was looked for is heavier in the one found, and the ones around it stand back whole.
        let marks: Vec<_> = page.sentences.iter().map(|sentence| (sentence.mark, sentence.line)).collect();
        assert_eq!(marks, [(None, Some((0, 0))), (Some((2, 2)), None), (None, Some((0, 0)))]);
        // Found whatever its case, counted as the sentence's marks are, and only where it is.
        assert_eq!(found_at("Thé method", "th"), Some((0, 2)));
        assert_eq!(found_at("né method", "meth"), Some((3, 4)));
        assert_eq!((found_at("First.", "th"), found_at("First.", "")), (None, None));
        // The first sentence of a clip has none before it, and a clip whose transcript went has none at all.
        let first = FoundSentence { segment: 0, ..sentence.clone() };
        assert_eq!(found_sentence_page(&first, "th", Some(&transcript), |_| "Claude".into(), |at| format!("t{at}")).sentences.len(), 2);
        assert!(found_sentence_page(&sentence, "th", None, |_| "Claude".into(), |at| format!("t{at}")).sentences.is_empty());
    }

    #[test]
    fn a_word_looked_for_shows_every_time_it_is_kept() {
        let page_of = |word: &FocusWord| found_word_page(word, ENGLISH, "in the last 7 days", &|_| false, |_| None, |_| String::new(), |_| String::new());
        let never = FocusWord { weak: 0, weak_today: 0, said: 4, weak_phones: vec![0, 0, 0, 0], trouble: Trouble::Whole, ..focus("think", 4, Trouble::Whole) };
        let page = page_of(&never);
        assert_eq!(page.summary, "Right 4 of 4 times in the last 7 days");
        assert!(page.sections.is_empty() && page.hear_word);
        assert_eq!(page.sounds, Some(("/θ ɪ ŋ k/".into(), vec![])), "nothing to mark");
        assert_eq!((page.practice.as_deref(), page.say.as_deref()), (Some("think"), Some("think")));

        let weak = page_of(&focus("think", 1, th()));
        assert_eq!(weak.summary, "Right 2 of 7 times in the last 7 days");
        assert_eq!(weak.sections.len(), 1);
        let plain = plain_word_page("morning", "in the last 7 days");
        assert_eq!((plain.practice.as_deref(), plain.summary.as_str()), (Some("morning"), "Not said in the last 7 days"));
    }

    /// A day's practice of a word: every try, in the order made.
    fn tried(date: &str, word: &str, ratings: &[f64]) -> history::WordDay {
        history::WordDay {
            date: date.into(),
            scoring: Scoring::default(),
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

    fn standing(rows: &[history::WordDay]) -> Standing {
        let totals = [
            // What the engine says of a day that is 82 on the app's scale, and of one that is 88.
            history::DayTotal { date: "2026-12-08".into(), scoring: Scoring::default(), words: 200, accepted: 150, rating_sum: 164.0 * 0.824, rated: 200, native_sum: 0.0, native_words: 0 },
            history::DayTotal { date: "2026-12-10".into(), scoring: Scoring::default(), words: 100, accepted: 81, rating_sum: 88.0 * 0.824, rated: 100, native_sum: 0.0, native_words: 0 },
        ];
        history::standing(Scoring::default(), rows, &totals, "2026-12-11")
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
    fn the_places_are_listed_from_the_first_day() {
        use Row::*;
        // With nothing at all the list is not empty: an empty one reads as a window that failed.
        let rows = rows(None, &Lists::default());
        assert_eq!(rows, [Summary, Practice, Bookmarks]);
        assert_eq!(first_choice(&rows, false), 0, "the Summary");
        let day = report(vec![focus("thorough", 1, th())], vec![habit()]);
        let rows = self::rows(Some(&day), &Lists::default());
        assert_eq!(rows, [Summary, Practice, Bookmarks, WordsHeading, Word(0), SoundsHeading, Sound(0)]);
        let title = |row| row_title(Some(&day), &Lists::default(), row);
        assert_eq!((title(Summary), title(Bookmarks)), ("Summary".to_owned(), "Bookmarks".to_owned()));
    }

    #[test]
    fn a_first_report_has_a_line_for_each_thing_it_needs_with_its_control_at_the_end() {
        let (idle, off, on) = (Work::Idle, Login::Off, Login::On);
        let new = Ready {
            language: ENGLISH,
            kept: &[],
            microphone: MicAccess::NotAsked,
            missing: Some(Missing::Engines),
            whisper_found: false,
            update: None,
            work: &idle,
            login: &off,
            meetings: false,
            clips: 0,
            nightly_at: "02:00",
        };
        let page = nothing_scored_page(&new);
        assert_eq!(page.empty.as_ref().unwrap().title, "Set Up School of Voice");
        let setup = page.setup.unwrap();
        let ends = |setup: &Setup| -> Vec<(StepKind, StepEnd)> { setup.steps.iter().map(|step| (step.kind, step.end.clone())).collect() };
        assert_eq!(
            ends(&setup),
            [
                (StepKind::Language, StepEnd::Languages),
                (StepKind::Microphone, StepEnd::Press("Allow…")),
                (StepKind::Engines, StepEnd::Press("Install")),
                (StepKind::Meetings, StepEnd::Switch(false)),
                (StepKind::Login, StepEnd::Switch(false)),
            ]
        );
        // One download, with its size, whatever it is made of; less of it with a copy of
        // the transcriber's model on the Mac already.
        assert_eq!((setup.steps[2].title.as_str(), setup.steps[2].detail.as_str()), ("Scoring engines", "1.9 GB, run on this Mac"));
        let found = nothing_scored_page(&Ready { whisper_found: true, ..new }).setup.unwrap();
        assert_eq!(found.steps[2].detail, "0.4 GB, run on this Mac");
        let second = nothing_scored_page(&Ready { missing: Some(Missing::Scorer(ScorerKind::OpenPronounce)), ..new }).setup.unwrap();
        assert_eq!((second.steps[2].title.as_str(), &second.steps[2].end), ("OpenPronounce", &StepEnd::Press("Install")));
        assert_eq!(setup.closing, "", "no hour is promised before there is anything to score with");
        let waiting = nothing_scored_page(&Ready { microphone: MicAccess::Allowed, clips: 3, ..new }).setup.unwrap();
        assert_eq!(waiting.closing, "3 recordings waiting to be scored.");
        assert!(!setup.practice, "nothing can be said into it yet");

        // Engines an earlier version of the app installed: the line says what comes and how
        // large it is.
        let update = sov_core::engine::Update {
            changes: vec![sov_core::engine::Change { package: "pronunciada".into(), from: Some("1.3.0".into()), to: "1.6.0".into() }],
            bytes: 124_000_000,
        };
        let outdated = Ready { missing: Some(Missing::Update(ScorerKind::Pronunciada)), update: Some(&update), ..new };
        let older = nothing_scored_page(&outdated).setup.unwrap();
        assert_eq!((older.steps[2].title.as_str(), &older.steps[2].end), ("Pronunciada", &StepEnd::Press("Update")));
        assert!(older.steps[2].detail.contains("Pronunciada 1.6.0 (yours is 1.3.0)") && older.steps[2].detail.contains("120 MB"), "{}", older.steps[2].detail);

        // What goes on has nothing to press; refused access is put right in System Settings.
        let installing = Work::Installing("the models".into());
        let going = nothing_scored_page(&Ready { work: &installing, ..outdated }).setup.unwrap();
        assert_eq!((&going.steps[2].end, going.steps[2].detail.as_str()), (&StepEnd::Busy, "Updating: the models…"));
        let refused = nothing_scored_page(&Ready { microphone: MicAccess::Denied, work: &installing, ..new }).setup.unwrap();
        assert_eq!(refused.steps[1].end, StepEnd::Press("Open System Settings"));
        assert_eq!((&refused.steps[2].end, refused.steps[2].detail.as_str()), (&StepEnd::Busy, "Installing: the models…"));

        // Everything in place: practice is there tonight, before the first report is.
        let ready = Ready { microphone: MicAccess::Allowed, missing: None, login: &on, meetings: true, clips: 3, ..new };
        let done = nothing_scored_page(&ready).setup.unwrap();
        let ended: Vec<StepEnd> = done.steps.iter().map(|step| step.end.clone()).collect();
        assert_eq!(ended, [StepEnd::Languages, StepEnd::Done, StepEnd::Done, StepEnd::Switch(true), StepEnd::Switch(true)]);
        assert_eq!((done.closing.as_str(), done.practice), ("3 recordings waiting to be scored. Your first report comes after 02:00.", true));
        // macOS may want the person's word in System Settings before it opens the app at login.
        let asked = nothing_scored_page(&Ready { login: &Login::Waiting, ..ready }).setup.unwrap();
        assert_eq!(asked.steps[4].end, StepEnd::Nothing);
        assert!(asked.steps[4].detail.contains("Login Items"), "{}", asked.steps[4].detail);

        // One who chose another language is told that what they had is kept, and is not set up again.
        let switched = nothing_scored_page(&Ready { language: Language::Russian, kept: &[ENGLISH, Language::Russian], ..ready });
        assert!(switched.setup.is_none());
        let said = switched.empty.unwrap();
        assert_eq!(said.title, "No Russian Scored Yet");
        assert!(said.text.contains("Your English history is kept"), "{}", said.text);
        let two = nothing_scored_page(&Ready { language: Language::Russian, kept: &[ENGLISH, Language::German], ..ready }).empty.unwrap();
        assert!(two.text.contains("Your English and German history is kept"), "{}", two.text);
    }

    #[test]
    fn practice_that_cannot_begin_says_what_it_needs_and_has_the_button_for_it() {
        let asks = |microphone, missing, work: &Work| practice_needs(microphone, missing, false, work).map(|page| (page.title, page.empty.unwrap()));
        assert_eq!(asks(MicAccess::Allowed, None, &Work::Idle), None);
        let (title, engines) = asks(MicAccess::NotAsked, Some(Missing::Engines), &Work::Idle).unwrap();
        assert_eq!((title.as_str(), engines.title.as_str()), ("Practice", "Practice Needs the Scoring Engines"), "one thing at a time, the longer first");
        assert_eq!(engines.action, Some(EmptyAction::Press("Install", EmptyDoes::Install)));
        assert!(engines.text.starts_with("1.9 GB"));
        let found = practice_needs(MicAccess::Allowed, Some(Missing::Engines), true, &Work::Idle).unwrap().empty.unwrap();
        assert!(found.text.starts_with("0.4 GB"), "less with the transcriber's model on the Mac already");
        let (_, going) = asks(MicAccess::Allowed, Some(Missing::Engines), &Work::Installing("the models".into())).unwrap();
        assert_eq!(going.action, Some(EmptyAction::Busy("Installing: the models…".into())));
        let (_, microphone) = asks(MicAccess::NotAsked, None, &Work::Idle).unwrap();
        assert_eq!(microphone.action, Some(EmptyAction::Press("Allow…", EmptyDoes::AllowMicrophone)));
        let (_, refused) = asks(MicAccess::Denied, None, &Work::Idle).unwrap();
        assert_eq!(refused.action, Some(EmptyAction::Press("Open System Settings", EmptyDoes::OpenMicrophoneSettings)));
        // Each thing a button does is one of the list its tag is a place in.
        for does in [EmptyDoes::Install, EmptyDoes::AllowMicrophone, EmptyDoes::OpenMicrophoneSettings, EmptyDoes::Practise] {
            assert!(EmptyDoes::ALL.contains(&does), "{does:?}");
        }
    }

    #[test]
    fn the_summary_says_in_words_only_what_its_chart_and_the_windows_title_do_not() {
        let page = summary_page(&standing(&weeks()), ScorerKind::Pronunciada, ScorerKind::Pronunciada, true);
        assert_eq!(page.title, "Summary");
        // The engine is in the window's title and the days are the chart's.
        assert_eq!(page.summary, "");
        assert!(page.sections.is_empty(), "the page is the chart of speech and the words of its stretch");

        let nothing = history::standing(Scoring::default(), &[], &[], "2026-12-11");
        let page = summary_page(&nothing, ScorerKind::Pronunciada, ScorerKind::Pronunciada, true);
        let said = page.empty.as_ref().unwrap();
        assert_eq!((said.symbol, said.title.as_str()), ("chart.bar", "No History Yet"));
        assert!(said.text.starts_with("Nothing is kept of your English yet."), "{}", said.text);
        assert!(page.words.is_none() && page.sections.is_empty() && page.summary.is_empty());

        let off = summary_page(&standing(&weeks()), ScorerKind::Pronunciada, ScorerKind::Pronunciada, false);
        assert_eq!(off.summary, "The history of words is turned off in Settings.");
        // Another engine's history than the chosen one's says whose it is, after all else.
        let other = summary_page(&standing(&weeks()), ScorerKind::Pronunciada, ScorerKind::OpenPronounce, true);
        assert_eq!(
            other.summary,
            "OpenPronounce, chosen in Settings, has no history yet: this is Pronunciada's."
        );
    }

    /// A word of a stretch, by how it came out in it and in the one before.
    fn listed(word: &str, said: u32, weak: u32, before_said: u32, before_weak: u32, practised: bool) -> trend::WordTrend {
        trend::WordTrend { word: word.into(), said, weak, turns: history::turns([(said, weak)]), before_said, before_weak, practised }
    }

    #[test]
    fn the_summarys_words_are_the_ones_that_changed_and_then_all_the_others() {
        let words = trend::Words {
            rank: trend::WordRank::Changed,
            words: vec![listed("kind", 9, 3, 105, 48, true), listed("like", 21, 5, 114, 17, false), listed("well", 10, 1, 10, 1, false), listed("settings", 4, 3, 0, 0, false)],
            counted: 890,
            accepted: 772,
            before_counted: 4069,
            before_accepted: 3310,
        };
        // As many as moved, and how many are left to ask for.
        let part = words_part(&words, Span::Week, WORDS_FIRST);
        assert_eq!((part.heading, part.rows.len(), part.more), ("What Changed", 2, 2));
        let kind = &part.rows[0];
        assert_eq!((kind.change.as_deref(), kind.now.as_deref(), kind.turns.len()), (Some("up from 54%"), Some("67%"), 9));
        assert_eq!(kind.spoken, "kind: Right 6 of 9 times in the week, up from 54% in the week before, practiced");
        assert_eq!((part.rows[1].change.as_deref(), part.rows[1].spoken.as_str()), (Some("down from 85%"), "like: Right 16 of 21 times in the week, down from 85% in the week before"));

        let all = words_part(&words, Span::Week, WORDS_FIRST + WORDS_STEP);
        assert_eq!((all.rows.len(), all.more), (4, 0));
        assert_eq!((all.rows[2].change.as_deref(), all.rows[2].spoken.as_str()), (Some("unchanged"), "well: Right 9 of 10 times in the week, as in the week before"));
        // Nothing to hold it against: its number alone.
        assert_eq!((all.rows[3].change.as_deref(), all.rows[3].now.as_deref()), (None, Some("25%")));

        // Where nothing moved, or there is no stretch before, they are the stretch's words.
        let first = trend::Words { words: vec![listed("settings", 4, 3, 0, 0, false)], ..words.clone() };
        assert_eq!((words_part(&first, Span::Year, WORDS_FIRST).heading, words_part(&first, Span::Year, WORDS_FIRST).rows.len()), ("Words", 1));
        let nothing = words_part(&trend::Words { words: Vec::new(), ..words.clone() }, Span::Week, WORDS_FIRST);
        assert_eq!((nothing.rows.len(), nothing.more, nothing.none), (0, 0, "Nothing was said often enough to follow."));

        // How many came out right of all that was said is part of the number's help.
        assert_eq!(share_right(&words).as_deref(), Some("Of every 100 words 87 came out right, 81 in the time before."));
        assert_eq!(share_right(&trend::Words { counted: 0, accepted: 0, ..words }), None);
    }

    #[test]
    fn a_days_words_are_told_by_their_times_on_that_day() {
        let words = trend::Words {
            rank: trend::WordRank::Weakest,
            words: vec![listed("settings", 2, 2, 0, 0, false), listed("kind", 3, 1, 0, 0, true)],
            counted: 100,
            accepted: 94,
            before_counted: 700,
            before_accepted: 630,
        };
        let part = day_words_part(&words, 1);
        assert_eq!((part.heading, part.rows.len(), part.more), ("Weak on This Day", 1, 1));
        let rows = day_words_part(&words, 20).rows;
        assert_eq!((rows[0].now.as_deref(), rows[1].now.as_deref()), (Some("0 of 2"), Some("2 of 3")), "a share of two times would say more than it knows");
        assert_eq!((rows[1].turns.as_slice(), rows[1].change.as_deref()), (&[true, true, false][..], None));
        assert_eq!(rows[1].spoken, "kind: Right 2 of 3 times on this day, practiced");

        let quiet = trend::Words { words: Vec::new(), ..words };
        assert_eq!(day_words_part(&quiet, 20).none, "No word came out weak.");
        assert_eq!(day_words_part(&trend::Words { counted: 0, accepted: 0, ..quiet }, 20).none, "No speech of this day is scored yet.");
    }

    #[test]
    fn the_apps_a_stretch_came_from_are_rows_with_their_time() {
        let apps = [
            (Some("us.zoom.xos".to_owned()), "Zoom".to_owned(), true, 2, 3_900_000),
            (Some("com.anthropic.claudefordesktop".to_owned()), "Claude".to_owned(), false, 5, 725_000),
            (None, "Another app".to_owned(), false, 1, 4_000),
        ];
        let shown = sources(&apps, None).expect("apps");
        let row = |at: usize| (shown.rows[at].name.as_str(), shown.rows[at].time.as_str(), shown.rows[at].spoken.as_str());
        assert_eq!(row(0), ("Zoom", "1 h 5 min", "Zoom, in meetings: 65 minutes in 2 recordings"));
        assert_eq!(row(1), ("Claude", "12 min", "Claude: 12 minutes in 5 recordings"));
        assert_eq!(row(2), ("Another app", "<1 min", "Another app: less than a minute in 1 recording"));
        assert_eq!(spoken_time(7_200_000), "2 h");
        assert_eq!(sources(&[], None), None);

        assert_eq!(sources_note("2026-12-07", false), None, "the apps are of the whole stretch");
        assert_eq!(sources_note("2026-12-07", true).as_deref(), Some("Since Monday, 7 December, as far back as the recordings go"));
    }

    #[test]
    fn a_word_of_the_list_carries_how_it_came_out_and_whether_it_was_practised() {
        let word = FocusWord { said: 7, weak: 5, ..focus("think", 1, th()) };
        let shown = word_speech(&word, true, "this week");
        assert_eq!((shown.value.as_str(), shown.practised), ("29%", true));
        assert_eq!((shown.spoken.as_str(), shown.tip.as_str()), ("think: Right 2 of 7 times this week, practiced", "Right 2 of 7 times this week, practiced"));
        assert_eq!(word_speech(&word, false, "this week").spoken, "think: Right 2 of 7 times this week");
        // A sound has its number as a word has.
        let sound = sound_speech(&habit(), "th as in think", "this week");
        assert_eq!((sound.value.as_str(), sound.spoken.as_str()), ("25%", "th as in think: Right 10 of 40 times this week"));
    }

    #[test]
    fn a_word_opened_from_the_summary_is_under_the_summary() {
        use Row::*;
        let rows = [Summary, Bookmarks];
        let lists = Lists::default();
        assert_eq!(row_of(None, &lists, &rows, &Target::Listed("kind".into())), Some(0));
        assert_eq!(row_of(None, &lists, &rows, &Target::Marked("kind".into())), Some(1));
        assert_eq!(page_word(None, &lists, Row::Summary, Some("kind")).as_deref(), Some("kind"));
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
        let standing = standing(&[]);
        let scorer = Scoring::default();
        let week = sov_core::trend::trend(Span::Week, day("2026-12-11"), day("2026-12-11"), &standing.days, &[]);
        let shown = speech(&week, scorer, &hour, true, None);
        assert_eq!((shown.period.as_str(), shown.value.as_str()), ("5 – 11 December 2026", "84"));
        // Beside the number how it stands against the stretch before, or with none how much
        // it is of; the rest is its help.
        assert_eq!(shown.compared, "over 2 days");
        assert_eq!(shown.help, "Your average over 300 words on 2 days. 100 is a native speaker who talks as people talk; an accent takes from it. Scored by Pronunciada.");
        let Bars::Ratings { values, thin, low, high } = &shown.chart.bars else { panic!("ratings") };
        assert_eq!(values.iter().map(|value| value.map(hundred)).collect::<Vec<_>>(), [None, None, None, Some(82), None, Some(88), None]);
        assert!(thin.is_empty() && !shown.thin);
        let names: Vec<&str> = shown.chart.ticks.iter().map(|(_, name)| name.as_str()).collect();
        assert_eq!(names, ["Sat", "Sun", "Mon", "Tue", "Wed", "Thu", "Fri"], "the days up to the last, whatever day that is");
        // One scale whatever the stretch, up to a native speaker's.
        assert_eq!((*low, *high, shown.chart.level), (0.5, 1.0, Some((1.0, "Native"))));
        assert!(shown.chart.tall && shown.chart.marks.is_empty());
        // Under the pointer each bar says its day in full.
        assert_eq!(shown.chart.tips[3].as_deref(), Some("Tuesday, 8 December: 82, 200 words"));
        assert_eq!(shown.chart.tips[4], None);
        assert_eq!(shown.chart.spoken, "Your speech, 5 – 11 December 2026: 84 on average over 2 days. Lowest 82 (Tuesday), highest 88 (Thursday).");
        assert!((shown.grade.unwrap() - scale::grade(0.84)).abs() < 1e-9);
        assert!(!shown.earlier && !shown.later);

        // A stretch is called by its first and last day, and a month or a year that is the
        // calendar's own by its name.
        let of = |span, end: &str, today: &str| speech(&sov_core::trend::trend(span, day(end), day(today), &standing.days, &[]), scorer, &hour, true, None);
        let ticks = |shown: &Speech| shown.chart.ticks.iter().map(|(_, name)| name.clone()).collect::<Vec<_>>();
        let year = of(Span::Year, "2026-12-11", "2026-12-11");
        assert_eq!((year.period.as_str(), year.chart.ticks.len(), year.chart.ticks[11].1.as_str()), ("2026", 12, "Dec"));
        let turned = of(Span::Year, "2027-01-02", "2027-01-02");
        assert_eq!((turned.period.as_str(), turned.chart.ticks[0].1.as_str(), turned.chart.ticks[11].1.as_str()), ("February 2026 – January 2027", "Feb", "Jan"));
        assert_eq!(turned.value, "84", "the year's first days still have a year behind them");
        let month = of(Span::Month, "2026-12-11", "2026-12-11");
        assert_eq!((month.period.as_str(), ticks(&month)), ("12 November – 11 December 2026", vec!["12 Nov".to_owned(), "19".into(), "26".into(), "3 Dec".into(), "10".into()]));
        let november = of(Span::Month, "2026-11-30", "2026-12-11");
        assert_eq!((november.period.as_str(), ticks(&november)), ("November 2026", vec!["1".to_owned(), "8".into(), "15".into(), "22".into(), "29".into()]));
        assert_eq!(of(Span::Month, "2027-01-10", "2027-01-10").period, "11 December 2026 – 10 January 2027");
        assert_eq!(of(Span::Week, "2026-12-03", "2026-12-11").period, "27 November – 3 December 2026");
        assert_eq!(of(Span::Week, "2027-01-02", "2027-01-02").period, "27 December 2026 – 2 January 2027");
        // Against the stretch before.
        let against = |before| speech(&Trend { before, ..week.clone() }, scorer, &hour, true, None).compared;
        assert_eq!(against(Some(0.81)), "up from 81 the week before");
        assert_eq!(against(Some(0.86)), "down from 86 the week before");
        assert_eq!(against(Some(0.842)), "same as the week before", "what does not show in the number is no change");
        // From a stretch before it, the way to the newest day that has a rating.
        assert_eq!(of(Span::Week, "2026-12-03", "2026-12-11").latest, Some(day("2026-12-10")));
        // A bar opens the stretch that ends with it: the month's 8th, the week up to the 8th.
        assert_eq!(month.opens[26], Some((Span::Week, day("2026-12-08"))));
        assert_eq!(year.opens[11], Some((Span::Month, day("2026-12-31"))), "the month that is not over, which is shown up to today");
    }

    #[test]
    fn a_rating_of_few_words_says_how_few_and_is_not_the_best_hour() {
        let days = [history::DayPoint { date: "2026-12-10".into(), spoken: None, score_sum: 170.0, score_words: 221 }, history::DayPoint { date: "2026-12-11".into(), spoken: None, score_sum: 18.0, score_words: 21 }];
        let at = |hour: u32, rating: f64, words: u32| history::HourPoint { hour, score_sum: rating * f64::from(words), score_words: words };
        let of = |end: &str, hours: &[history::HourPoint]| speech(&sov_core::trend::trend(Span::Day, day(end), day("2026-12-11"), &days, hours), Scoring::default(), &hour, true, None);
        let shown = of("2026-12-10", &[at(9, 0.75, 100), at(10, 0.77, 100), at(14, 0.86, 21)]);
        let Bars::Ratings { thin, .. } = &shown.chart.bars else { panic!("ratings") };
        assert_eq!((thin.as_slice(), shown.chart.tips[5].as_deref()), (&[(5, 21)][..], Some("14h: 86, only 21 words")));
        assert_eq!(shown.chart.tips[0].as_deref(), Some("9h: 75, 100 words"));
        assert!(shown.chart.spoken.ends_with("Lowest 75 (9h), highest 77 (10h). 1 hour had too few words to grade."), "{}", shown.chart.spoken);
        // Of a whole day of few words the same is said beside its number, and nothing of up or down.
        let little = of("2026-12-11", &[at(14, 0.86, 21)]);
        assert_eq!((little.value.as_str(), little.compared.as_str(), little.thin), ("86", "only 21 words", true));
        // A chart is of two hours that can be graded, or more; of a week it always is.
        assert!(shown.charted && !little.charted && !of("2026-12-10", &[at(9, 0.93, 100), at(14, 0.86, 21)]).charted);
        assert!(speech(&sov_core::trend::trend(Span::Week, day("2026-12-11"), day("2026-12-11"), &days[..1], &[]), Scoring::default(), &hour, true, None).charted);
    }

    #[test]
    fn a_day_is_shown_by_the_hour_and_says_so_when_its_hours_are_gone() {
        let standing = standing(&[]);
        let scorer = Scoring::default();
        let at = |hour: u32, score_sum: f64| history::HourPoint { hour, score_sum, score_words: 100 };
        let of = |hours: &[history::HourPoint]| {
            speech(&sov_core::trend::trend(Span::Day, day("2026-12-10"), day("2026-12-11"), &standing.days, hours), scorer, &hour, true, None)
        };
        let shown = of(&[at(9, 90.0), at(21, 70.0)]);
        assert_eq!(shown.period, "Thursday, 10 December 2026");
        assert!(shown.help.starts_with("Your average over 100 words. "), "{}", shown.help);
        // From the first hour with a rating to the last; of so many, every third has its name.
        let names = |shown: &Speech| shown.chart.ticks.iter().map(|(_, name)| name.clone()).collect::<Vec<_>>();
        assert_eq!((shown.chart.bars.len(), names(&shown)), (13, ["9h", "12h", "15h", "18h", "21h"].map(str::to_owned).to_vec()));
        assert_eq!(shown.opens.len(), 13);
        assert!(shown.chart.spoken.ends_with("Lowest 70 (21h), highest 90 (9h)."), "{}", shown.chart.spoken);
        assert_eq!(shown.note, "");
        assert!(shown.earlier && !shown.later, "nothing after it is rated yet");
        // One hour alone does not stand as wide as a day, and the first and the last hour
        // of the clock have as many beside them.
        assert_eq!(names(&of(&[at(9, 90.0)])), ["7h", "8h", "9h", "10h", "11h", "12h"]);
        assert_eq!((names(&of(&[at(0, 90.0)]))[0].as_str(), names(&of(&[at(23, 90.0)]))[5].as_str()), ("0h", "23h"));

        // The newest day with a rating is the one shown: there is no way to it to offer.
        assert_eq!(shown.latest, None);

        let gone = sov_core::trend::trend(Span::Day, day("2026-12-08"), day("2026-12-11"), &standing.days, &[]);
        let shown = speech(&gone, scorer, &hour, true, None);
        assert_eq!(shown.value, "82");
        assert_eq!(shown.note, "This day’s hours were not kept.");

        let empty = sov_core::trend::trend(Span::Week, day("2026-11-02"), day("2026-12-11"), &standing.days, &[]);
        let shown = speech(&empty, scorer, &hour, false, None);
        assert_eq!((shown.value.as_str(), shown.compared.as_str(), shown.grade), ("–", "Nothing rated in this week", None));
        assert_eq!(shown.note, "Nothing is rated yet. That happens tonight, or now with Score Now.");
    }

    #[test]
    fn the_bookmarks_are_one_run_and_a_glossary_by_letter_when_they_are_many() {
        let mut rows = weeks();
        rows.push(spoken_on("2026-12-08", "report", 4, 3));
        rows.push(spoken_on("2026-12-10", "right", 10, 1));
        // Said before the week the list beside the page is of: no part of its number.
        rows.push(spoken_on("2026-12-01", "right", 10, 10));
        let mut marked = standing(&rows);
        marked.bookmarks = vec!["morning".into(), "report".into(), "right".into(), "Never".into(), "42".into()];
        let page = |marked: &Standing, order| bookmarks_page(&history::marked(marked, order, "2026-12-05", "2026-12-11"), order, ("2026-12-05", "2026-12-11"), "this week");
        let few = page(&marked, WordOrder::Alphabet);
        assert_eq!((few.title.as_str(), few.summary.as_str()), ("Bookmarks", "5 – 11 December 2026"), "the days its numbers are of");
        let glossary = few.glossary.unwrap();
        assert_eq!((glossary.groups.len(), &glossary.groups[0].letter), (1, &None), "a letter over each of five words is more than the words");
        let words = |glossary: &Glossary| glossary.words().map(|word| word.word.clone()).collect::<Vec<_>>();
        assert_eq!(words(&glossary), ["42", "morning", "Never", "report", "right"]);
        let right = glossary.words().nth(4).unwrap();
        // Held against the week before, as the Summary holds a word.
        assert_eq!((right.now.as_deref(), right.change.as_deref(), right.turns.len()), (Some("90%"), Some("up from 0%"), 10));
        assert_eq!(right.spoken, "right: Right 9 of 10 times this week, up from 0% in the week before");
        let morning = glossary.words().nth(1).unwrap();
        assert_eq!((morning.now.as_deref(), morning.unsaid.as_str(), morning.spoken.as_str()), (None, "not said this week", "morning: not said this week"));

        let lowest = page(&marked, WordOrder::Lowest).glossary.unwrap();
        assert_eq!(words(&lowest), ["report", "right", "42", "morning", "Never"]);

        // Many of them are found by their letter, in the order that has letters.
        marked.bookmarks.extend((0..LETTERS_FROM).map(|nth| format!("word{nth}")));
        let glossary = page(&marked, WordOrder::Alphabet).glossary.unwrap();
        let letters: Vec<Option<&str>> = glossary.groups.iter().map(|group| group.letter.as_deref()).collect();
        assert_eq!(letters, [Some("#"), Some("M"), Some("N"), Some("R"), Some("W")]);
        assert_eq!(page(&marked, WordOrder::Lowest).glossary.unwrap().groups.len(), 1);

        let none = bookmarks_page(&[], WordOrder::Alphabet, ("2026-12-05", "2026-12-11"), "this week");
        let said = none.empty.as_ref().unwrap();
        assert_eq!((said.symbol, said.title.as_str(), none.title.as_str()), ("bookmark", "No Bookmarks", "Bookmarks"));
        assert!(none.glossary.is_none() && said.text == "Bookmark a word on its page to keep it here.");
    }

    #[test]
    fn a_words_history_is_its_speech_by_the_day_with_a_mark_where_it_was_practised() {
        let mut rows = weeks();
        rows.push(spoken_on("2026-12-08", "report", 3, 2));
        rows.push(spoken_on("2026-12-11", "report", 2, 0));
        let standing = standing(&rows);
        let section = history_section(standing.word("report").unwrap(), "2026-12-11");
        // The chart says how it came out and when it was practised: no sentence says it again.
        assert_eq!((section.heading.as_str(), &section.lead, section.text.as_str()), ("Times You Said It", &None, ""));
        // Every day from the word's first to today has a slot: a bar as tall as the times it
        // was said, with the ones that came out right told apart, and a mark where it was practised.
        let chart = section.chart.unwrap();
        let times = |right, said| Some(Times { right, said });
        assert_eq!(chart.bars, Bars::Said(vec![times(1, 3), None, None, times(2, 2)]));
        assert_eq!(chart.marks, [false, true, true, false]);
        assert_eq!(chart.level, None, "no level to reach: practice has no number here");
        let tips: Vec<Option<&str>> = chart.tips.iter().map(Option::as_deref).collect();
        assert_eq!(tips, [Some("Tuesday, 8 December: right 1 of 3"), Some("Wednesday, 9 December: practiced"), Some("Thursday, 10 December: practiced"), Some("Friday, 11 December: right 2 of 2")]);
        let names: Vec<&str> = chart.ticks.iter().map(|(_, name)| name.as_str()).collect();
        assert_eq!(names, ["8 Dec", "9 Dec", "10 Dec", "11 Dec"]);
        assert_eq!(chart.spoken, "By the day: right 3 of 5 times on 2 days, from 8 Dec to 11 Dec. Practiced on 2 days.");

        // Practised and never said: a mark and no bar.
        let once = history_section(standing.word("right").unwrap(), "2026-12-11");
        assert_eq!(once.text, "Not counted in your speech yet.");
        let chart = once.chart.unwrap();
        assert_eq!((&chart.bars, &chart.marks), (&Bars::Said(vec![None]), &vec![true]));
        assert_eq!(chart.spoken, "By the day: not said. Practiced on 1 day.");

        // Said and never practised: bars alone.
        let thorough = history_section(standing.word("thorough").unwrap(), "2026-12-11");
        let chart = thorough.chart.as_ref().unwrap();
        assert_eq!((&chart.bars, &chart.marks, thorough.text.as_str()), (&Bars::Said(vec![times(1, 4), None]), &vec![false, false], ""));
    }

    #[test]
    fn a_words_chart_goes_back_thirty_days_and_names_a_day_a_week() {
        let rows = vec![spoken_on("2026-10-01", "report", 2, 2), spoken_on("2026-11-20", "report", 4, 1), tried("2026-12-11", "report", &[0.9])];
        let standing = standing(&rows);
        let chart = word_chart(standing.word("report").unwrap(), "2026-12-11").unwrap();
        let Bars::Said(days) = &chart.bars else { panic!("times said") };
        assert_eq!(days.len(), 30, "12 November to 11 December");
        assert_eq!((days[8], chart.marks[29]), (Some(Times { right: 3, said: 4 }), true));
        assert_eq!(days.iter().flatten().count(), 1, "the day in October is further back than the chart goes");
        let names: Vec<(usize, &str)> = chart.ticks.iter().map(|(slot, name)| (*slot, name.as_str())).collect();
        assert_eq!(names, [(1, "13 Nov"), (8, "20 Nov"), (15, "27 Nov"), (22, "4 Dec"), (29, "11 Dec")]);

        // Nothing in the days shown: no chart, and the text says what there is.
        let old = vec![spoken_on("2026-10-01", "report", 2, 2), tried("2026-10-02", "report", &[0.9])];
        let standing = self::standing(&old);
        let section = history_section(standing.word("report").unwrap(), "2026-12-11");
        assert_eq!((section.chart, section.text.as_str()), (None, "Practiced on Friday, 2 October."));
    }

    #[test]
    fn a_words_page_says_whose_its_history_is_where_that_is_not_plain() {
        let standing = standing(&weeks());
        let (first, second) = (ScorerKind::Pronunciada, ScorerKind::OpenPronounce);
        let history = Some((standing.word("report").unwrap(), first));
        let said = || page_of_week(&focus("report", 1, th()), "this week");
        let kept_days = "in the last 7 days";
        let history_of = |page: &Page| page.history.as_ref().map(|section| section.text.clone()).unwrap_or_default();
        let practised = "Not counted in your speech yet.";

        // One engine for everything on the page: the window's title has named it.
        let plain = word_with_history("report", Some(said()), history, Engines { chosen: first, day: first }, "2026-12-11", kept_days);
        assert_eq!((plain.sections.len(), history_of(&plain).as_str()), (1, practised), "what to work on, and the history after it");
        // The history of another engine than the one chosen.
        let borrowed = word_with_history("report", Some(said()), history, Engines { chosen: second, day: first }, "2026-12-11", kept_days);
        assert_eq!(history_of(&borrowed), format!("{practised} Rated by Pronunciada: OpenPronounce has not rated this word yet."));
        // The chosen engine's history under a day the other one scored: two scales on one page.
        let mixed = word_with_history("report", Some(said()), history, Engines { chosen: first, day: second }, "2026-12-11", kept_days);
        assert_eq!(history_of(&mixed), format!("{practised} Rated by Pronunciada."));

        // A word of the history alone has its name, the buttons and its history, and says the same.
        let kept = word_with_history("report", None, history, Engines { chosen: second, day: second }, "2026-12-11", kept_days);
        assert_eq!(kept.summary, "Not said in the last 7 days");
        assert_eq!((kept.sections.len(), kept.sounds.as_ref(), kept.practice.as_deref()), (0, None, Some("report")));
        assert!(history_of(&kept).ends_with("OpenPronounce has not rated this word yet."), "{}", history_of(&kept));
        // One whose recordings are gone says when it was last said, and how it came out.
        let thorough = word_with_history("thorough", None, Some((standing.word("thorough").unwrap(), first)), Engines { chosen: first, day: first }, "2026-12-30", kept_days);
        assert_eq!(thorough.summary, "Last said Thursday, 10 December: right 1 of 4 times");
        // Without a history the page is what speech gave, and without that a name and the buttons.
        let engines = Engines { chosen: first, day: first };
        assert_eq!(word_with_history("report", Some(said()), None, engines, "2026-12-11", kept_days), said());
        assert_eq!(word_with_history("morning", None, None, engines, "2026-12-11", kept_days), plain_word_page("morning", kept_days));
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
    fn a_line_said_twice_in_the_same_words_is_listed_once() {
        let line = |text: &str, clip_id| Sentence {
            text: text.into(),
            mark: None,
            weak_places: Vec::new(),
            notes: Vec::new(),
            source: String::new(),
            app: None,
            clip_id,
            start_ms: 0,
            end_ms: 0,
            word_start_ms: 0,
            word_end_ms: 0,
            weak: true,
            line: None,
        };
        let said = [line("Check the version.", 1), line("check the version", 2), line("This version works.", 3), line("A third version.", 4)];
        let listed: Vec<i64> = each_once(said.into_iter(), 2).iter().map(|sentence| sentence.clip_id).collect();
        assert_eq!(listed, [1, 3], "the first of a wording, and as many wordings as there is room for");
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
                language: ENGLISH,
                clip_id,
                text: String::new(),
                segments: vec![segment(0, "Okay."), segment(2_000, "I think so.")],
                confidence: 0.9,
                model: "m".into(),
            })
        };
        let page = word_page(&focus("think", 1, th()), ENGLISH, "this week", &|ipa| ipa == "θ", transcript, |_| "Claude".into(), |at| format!("@{at}"));

        assert_eq!(page.title, "think");
        assert_eq!(page.sounds, Some(("/θ ɪ ŋ k/".into(), vec![(1, 1)])));
        assert_eq!(page.summary, "Right 2 of 7 times this week");
        assert_eq!(page.say.as_deref(), Some("think"));
        assert_eq!(page.practice.as_deref(), Some("think"));
        assert_eq!(page.sections[0].heading, "The Sound to Work On");
        let lead = page.sections[0].lead.as_ref().unwrap();
        assert_eq!((lead.written().as_str(), lead.opens.as_deref()), ("th as in think", Some("θ")), "a habit has a page of its own to go to");
        assert!(page.sections[0].text.starts_with("Put the tip of your tongue"));
        // Only where it came out weak, with the sentence, the app and the time.
        assert_eq!(page.sentences.len(), 1);
        let sentence = &page.sentences[0];
        assert_eq!((sentence.text.as_str(), sentence.source.as_str()), ("I think so.", "Claude · @1002400"));
        assert_eq!((sentence.start_ms, sentence.end_ms), (2_000, 3_500));
        assert_eq!((sentence.word_start_ms, sentence.word_end_ms), (2_400, 2_900));
        assert_eq!(sentence.mark, Some((2, 5)), "the word is marked in its sentence");
        assert_eq!(sentence.weak_places, [WeakPlace { at: 2, long: 5, how: Weakness::Word }], "and underlined where it came out weak");
        assert_eq!(sentence.notes, [Note { off: "th as in think".into(), opens: None }], "with what was off, and no way to the page it is on");
        assert_eq!((sentence.weak, sentence.line), (true, Some((0, 11))), "a short sentence is said again whole");

        // A try at the word alone asks for the word; one at the sentence, for its line,
        // with the word marked where it is in the line. Each shows where it was made.
        assert_eq!(asked_at(&page, Spot::Word), Some(Asked::word("think")));
        let asked = asked_at(&page, Spot::Sentence(0)).unwrap();
        let line = asked.line.as_ref().unwrap();
        assert_eq!((line.text.as_str(), line.mark, line.was_weak), ("I think so.", Some((2, 5)), true));
        assert_eq!((spot_of(&page, &asked), spot_of(&page, &Asked::word("think"))), (Some(Spot::Sentence(0)), Some(Spot::Word)));
        assert_eq!(asked_at(&page, Spot::Sentence(1)), None, "the page has no such sentence");

        // The Mac's voice says the word beside the word, and beside a sentence what a try
        // of it is asked to say: its part, or the whole of one with nothing to say again.
        assert_eq!(model_says(&page, None).as_deref(), Some("think"));
        assert_eq!(model_says(&page, Some(0)).as_deref(), Some("I think so."));
        let mut long = page.clone();
        long.sentences[0].line = Some((2, 5));
        assert_eq!(model_says(&long, Some(0)).as_deref(), Some("think"));
        long.sentences[0].line = None;
        assert_eq!(model_says(&long, Some(0)).as_deref(), Some("I think so."));
        assert_eq!(model_says(&page, Some(1)), None, "the page has no such sentence");
        let gone = Asked { line: Some(Line { clip_id: 99, ..line.clone() }), ..asked.clone() };
        assert_eq!(spot_of(&page, &gone), None, "a try of a sentence the page no longer has shows nowhere");

        // What the second engine heard is said on the sound's own line.
        let heard = FocusWord { heard: Some("s".into()), ..focus("think", 1, th()) };
        let page = page_of_week(&heard, "this week");
        assert_eq!(page.summary, "Right 2 of 7 times this week");
        let lead = page.sections[0].lead.as_ref().unwrap();
        assert_eq!((lead.written().as_str(), &lead.opens), ("th as in think, heard as s", &None));

        let once = FocusWord { said: 1, weak: 1, level: 4, ..focus("already", 4, Trouble::Whole) };
        let page = page_of_week(&once, "this week");
        assert_eq!((page.summary.as_str(), page.sections[0].heading.as_str()), ("Right 0 of 1 time this week", "The Word as a Whole"));
        assert!(page.sentences.is_empty(), "a clip whose transcript is gone has no sentence to show");
        assert_eq!(page_of_week(&focus("record", 2, Trouble::Stress), "this week").sections[0].heading, "The Stress");
    }

    #[test]
    fn the_line_to_say_again_is_the_words_sentence_and_of_a_long_one_the_part_around_the_word() {
        let said = |text: &str, word: &str| {
            let at = text.find(word).unwrap();
            let mark = (text[..at].encode_utf16().count(), word.encode_utf16().count());
            part_of(text, line_of(text, mark))
        };
        // One sentence of a stretch of several, with its own full stop.
        let stretch = "It still looks off. Look at the other app, it is so aligned. I see why, but it is really good.";
        assert_eq!(said(stretch, "really"), "I see why, but it is really good.");
        assert_eq!(said(stretch, "aligned"), "Look at the other app, it is so aligned.");
        assert_eq!(said(stretch, "still"), "It still looks off.");
        assert_eq!(said("no stop at its end really", "really"), "no stop at its end really");
        // A point inside a number or an abbreviation ends nothing.
        assert_eq!(said("It is 2.5 times really", "really"), "It is 2.5 times really");

        // A sentence too long for one breath: fifteen words around the word, begun after
        // a comma and ended at one where they are near.
        let long = "so what I was trying to say before we got cut off, I think the second option is really close to what we want, and the first one is not worth the time we would spend on it";
        let line = said(long, "really");
        assert_eq!(line, "I think the second option is really close to what we want,");
        assert!(line.split_whitespace().count() <= LINE_WORDS);
        let flat = "one two three four five six seven eight nine ten eleven really thirteen fourteen fifteen sixteen seventeen eighteen nineteen twenty";
        assert_eq!(said(flat, "really").split_whitespace().count(), LINE_WORDS);
        assert_eq!(said(flat, "one").split_whitespace().next(), Some("one"), "a word at the start has the start");
        assert_eq!(said(flat, "twenty").split_whitespace().last(), Some("twenty"));

        // Counted as the window counts: in UTF-16 units.
        let marked = "\u{1F600} done. Na\u{EF}ve, really.";
        assert_eq!(said(marked, "really"), "Na\u{EF}ve, really.");
        assert_eq!(line_of(marked, (16, 6)), (9, 14));
    }

    #[test]
    fn a_line_said_again_says_how_the_word_came_out_against_how_it_was_in_speech() {
        let said = |verdict: Verdict, was_weak: bool| LineTry {
            scorer: ScorerKind::Pronunciada,
            language: ENGLISH,
            word: "really".into(),
            text: "It is really close.".into(),
            mark: Some((6, 6)),
            verdict,
            off: Vec::new(),
            was_weak,
            weak: Vec::new(),
            doubt: None,
            pcm: Vec::new(),
        };
        assert_eq!(said_text(&said(Verdict::Right, true)), "Pronunciada: ✓ “really” came out right. In your speech it was weak in this line.");
        assert_eq!(said_text(&said(Verdict::Weak(Weakness::Accent), true)), "Pronunciada: ✗ “really” came out weak, as it did in your speech.");
        assert_eq!(said_text(&said(Verdict::Right, false)), "Pronunciada: ✓ “really” came out right, as it did in your speech.");
        assert!(said_text(&said(Verdict::Missed, true)).contains("was not heard in this try"));
        let more = LineTry { off: vec!["ɹ".into()], weak: vec![WeakOther { written: ((12, 5), "close".into()), how: Weakness::Accent, off: vec!["l".into()] }], doubt: Some("clipping".into()), ..said(Verdict::Weak(Weakness::Word), false) };
        assert_eq!(
            outcome_text(&Outcome::Said(more)),
            "Pronunciada: ✗ “really” came out weak (r as in red). In your speech it was right in this line. Also weak: close (l as in light). The engine is \
             not sure of this recording (clipping): try once more."
        );

        // On the page: a mark and two or three words.
        let short = |outcome: Outcome| {
            let came_to = verdicted(&outcome);
            (came_to.mark, came_to.words)
        };
        assert_eq!(short(Outcome::Said(said(Verdict::Right, true))), (Some(Verdicts::Right), "Right this time".to_owned()));
        assert_eq!(short(Outcome::Said(said(Verdict::Right, false))), (Some(Verdicts::Right), "Right again".to_owned()));
        assert_eq!(short(Outcome::Said(said(Verdict::Weak(Weakness::Word), true))), (Some(Verdicts::Wrong), "Still weak".to_owned()));
        assert_eq!(short(Outcome::Said(said(Verdict::Weak(Weakness::Word), false))), (Some(Verdicts::Wrong), "Weak this time".to_owned()));
        assert_eq!(short(Outcome::Said(said(Verdict::Missed, false))), (None, "Not heard. Say the whole line.".to_owned()));
        assert_eq!(short(Outcome::NothingHeard).0, None);

        // The other words that came out weak are named in the same line, and underlined in it.
        let line = |verdict, was_weak, weak: &[(usize, usize, Weakness)]| {
            let text = "I really want Monday, or the week after.";
            let weak = weak.iter().map(|(at, long, how)| WeakOther { written: ((*at, *long), part_of(text, (*at, *long)).to_lowercase()), how: *how, off: vec!["w".into()] }).collect();
            let came_to = verdicted(&Outcome::Said(LineTry { text: text.into(), weak, ..said(verdict, was_weak) }));
            let named: Vec<(String, Weakness)> = came_to.weak.iter().map(|place| (part_of(&came_to.words, (place.at, place.long)), place.how)).collect();
            (came_to.words, named)
        };
        let (want, monday, week, after) = ((9, 4, Weakness::Word), (14, 6, Weakness::Accent), (29, 4, Weakness::Word), (34, 5, Weakness::Word));
        assert_eq!(line(Verdict::Right, true, &[want]), ("Right this time, but want was weak".into(), vec![("want".into(), Weakness::Word)]));
        assert_eq!(
            line(Verdict::Right, false, &[want, monday]),
            ("Right again, but want and Monday were weak".into(), vec![("want".into(), Weakness::Word), ("Monday".into(), Weakness::Accent)])
        );
        assert_eq!(line(Verdict::Right, true, &[want, monday, week, after]).0, "Right this time, but want, Monday and 2 more were weak");
        assert_eq!(line(Verdict::Weak(Weakness::Word), true, &[want]).0, "Still weak, and so was want");
        assert_eq!(line(Verdict::Weak(Weakness::Word), false, &[want, monday]).0, "Weak this time, and so were want and Monday");
        assert_eq!(line(Verdict::Missed, false, &[want]), ("Not heard. Say the whole line.".into(), Vec::new()));

        // The page's word names its own sound in the line, and each of the others under the
        // pointer, where a click opens its page.
        let other = |at, word: &str, off: &str| WeakOther { written: (at, word.into()), how: Weakness::Accent, off: vec![off.into()] };
        let three = vec![other((0, 2), "it", "t"), other((3, 2), "is", "z"), other((13, 5), "close", "l")];
        let named = |was_weak, weak| verdicted(&Outcome::Said(LineTry { off: vec!["ɹ".into(), "l".into()], weak, ..said(Verdict::Weak(Weakness::Word), was_weak) }));
        assert_eq!(named(true, Vec::new()).words, "Still weak: r as in red, l as in light");
        let all = named(false, three);
        assert_eq!(all.words, "Weak this time: r as in red, l as in light. Also: It, is and 1 more");
        assert_eq!(all.notes, [Note { off: "t as in ten".into(), opens: Some("it".into()) }, Note { off: "z as in zoo".into(), opens: Some("is".into()) }], "a note for each word named");
    }

    #[test]
    fn what_is_read_for_a_score_is_what_the_words_page_has() {
        let sentence = |text: &str, line: Option<(usize, usize)>, clip_id| Sentence {
            text: text.into(),
            mark: Some((2, 5)),
            weak_places: Vec::new(),
            notes: Vec::new(),
            source: String::new(),
            app: None,
            clip_id,
            start_ms: 0,
            end_ms: 0,
            word_start_ms: 0,
            word_end_ms: 0,
            weak: true,
            line,
        };
        let page = |sentences| Page { practice: Some("think".into()), sentences, ..Page::default() };
        // In the page's order, and of a long one the part a try of it asks for.
        let both = page(vec![sentence("I think so.", Some((0, 11)), 4), sentence("I think we can. The rest is for later.", Some((0, 15)), 7), sentence("I think", None, 9)]);
        assert_eq!(to_read(&both), [("I think so.".to_owned(), 4), ("I think we can.".to_owned(), 7)]);
        // Fewer words than a score is made of are no reading.
        assert!(to_read(&page(vec![sentence("I think so.", Some((0, 11)), 4)])).is_empty());
        assert_eq!((3..=6).map(|all| sentences_shown(all, false)).collect::<Vec<_>>(), [3, 4, 3, 3]);
        assert_eq!(sentences_shown(6, true), 6);
    }

    #[test]
    fn a_sounds_page_says_how_it_is_made_and_in_which_words() {
        let page = sound_page(&habit(), ENGLISH, "this week");
        assert_eq!((page.title.as_str(), &page.sounds), ("th as in think", &Some(("/θ/".into(), vec![]))));
        // It counts what the word's page counts: the times it came out right.
        assert_eq!(page.summary, "Right 10 of 40 times this week");
        assert_eq!((page.say.as_deref(), &page.practice), (Some("think"), &None));
        // How it is made has a text beside it that leans on the sound.
        assert_eq!((page.sections[0].heading.as_str(), page.sections[0].reading), ("How It Is Made", sov_core::readings::for_sound(ENGLISH, "θ")));
        assert!(page.sections[0].reading.is_some());
        // A word is listed as every list of words has one: how often it came out right, and its page.
        let rows: Vec<(&str, Option<&str>)> = page.sections[1].words.iter().map(|word| (word.word.as_str(), word.now.as_deref())).collect();
        assert_eq!((page.sections[1].heading.as_str(), rows), ("Words", vec![("think", Some("29%")), ("method", Some("100%"))]));
        assert_eq!(page.sections[1].words[0].spoken, "think: Right 2 of 7 times this week");
        assert_eq!(page.sections.len(), 2, "the first engine names nothing in its place");

        // The second engine's symbol for a sound is read as the sound, and what it heard is listed.
        let z = SoundHabit { ipa: "ɚ".into(), heard: vec![("a".into(), 12), (String::new(), 1)], ..habit() };
        let page = sound_page(&z, ENGLISH, "this week");
        assert_eq!((page.title.as_str(), page.sections[2].heading.as_str()), ("er as in bird", "Heard in Its Place"));
        assert!(page.sections[2].text.starts_with("/a/, 12 times; nothing, once. This is the engine's hearing"), "{}", page.sections[2].text);

        let stress = sound_page(&SoundHabit { ipa: STRESS.into(), words: vec![], ..habit() }, ENGLISH, "this week");
        let german = sound_page(&SoundHabit { ipa: STRESS.into(), words: vec![], ..habit() }, Language::German, "this week");
        assert!(german.sections[0].text.starts_with("In a German word one part"), "{}", german.sections[0].text);
        assert!(stress.sections[0].text.starts_with("In an English word one part"), "{}", stress.sections[0].text);
        assert_eq!((stress.title.as_str(), &stress.sounds, &stress.say, stress.sections.len()), ("word stress", &None, &None, 1));
    }

    /// A try by the first engine: its rating, its grade, and each sound with whether it is
    /// one to work on.
    fn a_try(rating: f64, grade: Grade, sounds: &[(&str, bool)]) -> Attempt {
        Attempt {
            language: ENGLISH,
            scorer: ScorerKind::Pronunciada,
            rating,
            grade,
            doubt: None,
            sounds: sounds.iter().map(|(ipa, weak)| TriedSound { ipa: (*ipa).into(), weak: *weak, heard: None }).collect(),
            pcm: Vec::new(),
        }
    }

    /// A page with a section about one sound.
    fn page_about(ipa: &str) -> Page {
        Page { sections: vec![Section { lead: Some(Lead { name: sound_name(ENGLISH, ipa), heard: String::new(), opens: None }), ..section("", "") }], ..Page::default() }
    }

    #[test]
    fn a_try_says_how_it_came_out_and_which_sound_was_off_and_gives_no_number() {
        let clean = a_try(0.915, Grade::Clean, &[("θ", false), ("ɪ", false)]);
        assert_eq!(attempt_text(&clean), "Pronunciada: ✓ Right.");
        let close = a_try(0.77, Grade::Close, &[("θ", true), ("ɪ", false), ("θ", true)]);
        assert_eq!(attempt_text(&close), "Pronunciada: ≈ Almost: a listener would follow, and it is not clean yet. Work on: th as in think.");
        assert_eq!(attempt_sounds(&close), ("/θ ɪ θ/".into(), vec![(1, 1), (5, 1)]));
        let not_yet = a_try(0.45, Grade::NotYet, &[("θ", true), ("ɪ", true)]);
        assert_eq!(attempt_text(&not_yet), "Pronunciada: ✗ Not yet: a listener would not take it for the word. Work on: th as in think, i as in sit.");

        // On the page: a dot and a few words, and at the line's end only what was wrong with the recording.
        let short = |attempt: &Attempt| verdicted(&Outcome::Scored(attempt.clone()));
        let line = |mark, words: &str, aside| Verdicted { mark: Some(mark), words: words.to_owned(), weak: Vec::new(), notes: Vec::new(), aside };
        assert_eq!(short(&clean), line(Verdicts::Right, "Right", ""));
        assert_eq!(short(&close), line(Verdicts::Almost, "Almost: the th was weak", ""));
        assert_eq!(short(&not_yet), line(Verdicts::Wrong, "Not yet: the th and the i were weak", ""));
        assert_eq!(short(&Attempt { doubt: Some("clipping".into()), ..clean.clone() }), line(Verdicts::Right, "Right", "not a clear recording, try again"));
        let said = |attempt: &Attempt| [attempt_text(attempt), short(attempt).words, short(attempt).aside.to_owned()].concat();
        assert!([&clean, &close, &not_yet].iter().all(|attempt| !said(attempt).contains(|c: char| c.is_ascii_digit())), "of one word a number would mean nothing");

        // A try with no verdict says why in the verdict's place.
        assert_eq!(outcome_text(&Outcome::Scored(not_yet.clone())), attempt_text(&not_yet));
        assert_eq!(outcome_text(&Outcome::NothingHeard), "Nothing was heard. Try again, a little closer to the microphone.");
        assert_eq!(outcome_text(&Outcome::Failed("no engine".into())), "That try could not be scored: no engine");
    }

    #[test]
    fn under_a_try_is_how_to_make_the_sounds_it_came_out_weak_in() {
        // Each once, and none of the one the page explains already.
        let other = a_try(0.87, Grade::Close, &[("dʒ", false), ("ŋ", true), ("ŋ", true), ("z", true)]);
        let advice = attempt_advice(&other, &page_about("z"));
        assert_eq!((advice.len(), advice[0].0.as_str()), (1, "ng as in sing"));
        assert!(advice[0].1.starts_with("The back of the tongue"), "{}", advice[0].1);
        assert_eq!(verdicted(&Outcome::Scored(other)).words, "Almost: the ng and the z were weak", "and the line names both");
        // What an engine that names it heard is on the sound's own line.
        let mut heard = a_try(0.5, Grade::NotYet, &[("θ", true)]);
        heard.sounds[0].heard = Some("s".into());
        assert_eq!(verdicted(&Outcome::Scored(heard.clone())).words, "Not yet: the th came out as s");
        assert_eq!(attempt_advice(&heard, &Page::default())[0].0, "th as in think, heard as s");
        assert!(attempt_advice(&heard, &page_about("θ")).is_empty());
        // No more than a try can hold in mind.
        let many = a_try(0.5, Grade::NotYet, &[("θ", true), ("ɪ", true), ("ŋ", true)]);
        let names: Vec<String> = attempt_advice(&many, &Page::default()).into_iter().map(|(name, _)| name).collect();
        assert_eq!(names, ["th as in think", "i as in sit"]);
        // A clean try has nothing under it.
        let clean = a_try(0.915, Grade::Clean, &[("θ", false), ("ɪ", false)]);
        assert!(attempt_advice(&clean, &page_about("z")).is_empty());
    }

    #[test]
    fn a_result_is_taken_only_from_the_try_that_is_waited_for() {
        use std::rc::Rc;
        // The microphone is open for as long as someone holds it.
        let microphone = Rc::new(());
        let open = |microphone: &Rc<()>| Rc::strong_count(microphone) > 1;
        let mut practice: Practice<Rc<()>> = Practice::default();
        assert!(!practice.awaited().is_some() && !practice.stop() && practice.last().is_none());

        practice.begin(1, Asked::word("think"), microphone.clone());
        assert!(practice.is_recording() && practice.awaited().is_some() && open(&microphone));
        // Stop closes the microphone; what was said is still being scored.
        assert!(practice.stop());
        assert!(!practice.is_recording() && practice.awaited().is_some() && !open(&microphone));
        assert!(!practice.stop(), "a second Stop finds nothing to stop, and starts nothing");

        // The next try begins before that result is here: the result is nobody's, and the
        // try being said goes on.
        practice.begin(2, Asked::word("think"), microphone.clone());
        assert!(!practice.arrived(1, Outcome::Failed("late".into())));
        assert!(practice.is_recording() && open(&microphone) && practice.last().is_none());
        assert!(practice.arrived(2, Outcome::NothingHeard));
        assert_eq!((practice.last(), practice.awaited().is_some(), open(&microphone)), (Some(&Outcome::NothingHeard), false, false));

        // The page shown again keeps its try; another word's page ends it and is not told
        // how it came out.
        practice.begin(3, Asked::word("think"), microphone.clone());
        practice.keep_to(Some("think"));
        assert!(practice.is_recording() && practice.last().is_some());
        practice.keep_to(Some("method"));
        assert!(!practice.awaited().is_some() && practice.last().is_none() && !open(&microphone));
        assert!(!practice.arrived(3, Outcome::NothingHeard));
        assert!(practice.last().is_none());

        // A try that could not begin says why where a result would be, on its word's page.
        practice.refuse(Asked::word("method"), Outcome::Failed("no engine".into()));
        assert_eq!(practice.last(), Some(&Outcome::Failed("no engine".into())));
        practice.keep_to(None);
        assert!(practice.last().is_none());
    }

    #[test]
    fn the_second_engine_says_what_it_heard_and_when_it_doubts_the_recording() {
        let heard = |ipa: &str, heard: Option<&str>| TriedSound { ipa: ipa.into(), weak: heard.is_some(), heard: heard.map(str::to_owned) };
        let doze = Attempt {
            language: ENGLISH,
            scorer: ScorerKind::OpenPronounce,
            rating: 0.62,
            grade: Grade::Close,
            doubt: Some("recording too short".into()),
            sounds: vec![heard("ð", Some("d")), heard("oʊ", None), heard("z", Some(""))],
            pcm: Vec::new(),
        };
        assert_eq!(
            attempt_text(&doze),
            "OpenPronounce: ≈ Almost: a listener would follow, and it is not clean yet. Work on: th as in this (the engine heard d as in day), z as in zoo (the engine heard \
             nothing). The engine is not sure of this recording (recording too short): try once more."
        );
    }

    #[test]
    fn a_sound_of_another_language_has_no_words_of_english_put_on_it() {
        assert_eq!((sound_name(Language::German, "ʃ"), sound_name(ENGLISH, "ʃ")), ("/ʃ/".to_owned(), "sh as in she".to_owned()));
        assert_eq!(sound_name(Language::German, STRESS), "word stress");
    }

    #[test]
    fn the_foot_of_the_list_says_what_is_needed_or_going_on() {
        use FootAction::{Install, Score};
        let idle = Work::Idle;
        let button = |title: &str, does: FootAction| Some((title.to_owned(), does));
        // Clips that wait are counted in the line, short, beside the button that scores them.
        assert_eq!(footer(&idle, None, (0, false), None), (String::new(), None));
        assert_eq!(footer(&idle, None, (1, false), None), ("1 recording".into(), button("Score Now", Score)));
        assert_eq!(footer(&idle, None, (12, false), None), ("12 recordings".into(), button("Score Now", Score)));
        assert_eq!(footer(&idle, None, (33, true), None), ("33 recordings".into(), button("Score Now", Score)));

        // Nothing can be scored before what is missing is installed.
        let nothing = footer(&idle, Some(Missing::Engines), (12, false), None);
        assert_eq!(nothing.0, "The engines are not installed, so nothing new is scored.");
        assert_eq!(nothing.1, button("Install", Install));
        let second = footer(&idle, Some(Missing::Scorer(ScorerKind::OpenPronounce)), (12, false), None);
        assert_eq!(second.0, "OpenPronounce is not installed, so nothing new is scored.");
        assert_eq!(second.1, button("Install", Install));

        // What went wrong is said over the button that tries again.
        assert_eq!(footer(&idle, None, (3, false), Some("It stopped.")), ("It stopped.".into(), button("Score Now", Score)));
        assert_eq!(footer(&idle, None, (0, false), Some("It stopped.")), ("It stopped.".into(), None));
        assert_eq!(footer(&idle, Some(Missing::Engines), (3, false), Some("No uv.")), ("No uv.".into(), button("Install", Install)));
        // An update of the engines goes in by itself; the foot says so while it does, and
        // has the button when it did not.
        let outdated = Some(Missing::Update(ScorerKind::Pronunciada));
        assert_eq!(footer(&Work::Installing("the models".into()), outdated, (12, false), None), ("Updating the engines: the models…".into(), None));
        assert_eq!(
            footer(&idle, outdated, (12, false), None),
            ("The engines’ update is not in yet, so nothing new is scored.".into(), button("Update", Install))
        );
        assert_eq!(footer(&idle, outdated, (0, false), Some("No network.")), ("No network.".into(), button("Update", Install)));

        // While something goes on the line says what, and there is nothing to press.
        assert_eq!(
            footer(&Work::Installing("the models".into()), Some(Missing::Engines), (0, false), None),
            ("Installing: the models…".into(), None)
        );
        let progress = |stage| Progress { stage, done: 2, of: 12 };
        assert_eq!(footer(&Work::Scoring(Some(progress(Stage::Scoring))), None, (12, false), None), ("Scoring 3 of 12…".into(), None));
        assert_eq!(footer(&Work::Scoring(Some(progress(Stage::Transcribing))), None, (12, false), None).0, "Transcribing 3 of 12…");
        assert_eq!(footer(&Work::Scoring(None), None, (12, false), None), ("Starting the engines…".into(), None));
    }

    /// A session of two sentences, the second with two weak words, in two minutes.
    fn session() -> Said {
        use sov_core::session::{Line, Minute};
        let line = |nth: i64, text: &str, weak: &[(usize, usize, &str, Weakness, &str)]| Line {
            clip_id: 7 + nth,
            said_at: 1_000 + nth * 70_000,
            text: text.into(),
            read: false,
            start_ms: 200,
            end_ms: 2_000,
            weak: weak.iter().map(|(at, long, word, how, off)| WeakWord { at: *at, long: *long, word: (*word).into(), how: *how, sounds: vec![(*off).into()] }).collect(),
            rating: Some(0.9 - 0.08 * nth as f64),
            rated: 5,
        };
        let session = Tally { rating_sum: 8.6, rated: 10, words: 6, weak: 2, unclear: 0 };
        Said {
            lines: vec![
                line(0, "The ferry leaves at nine.", &[]),
                line(1, "It’s a rough crossing, they say.", &[(9, 5, "rough", Weakness::Accent, "f"), (15, 8, "crossing", Weakness::Word, "ɹ")]),
            ],
            session,
            day: session,
            minutes: vec![Minute { at: 1_000, rating_sum: 4.5, rated: 5 }, Minute { at: 71_000, rating_sum: 4.1, rated: 5 }],
        }
    }

    const BY: Scoring = Scoring::new(Language::English, ScorerKind::Pronunciada);

    /// Rough and crossing in the session's second line, as AppKit counts its text.
    fn weak_two() -> Vec<WeakPlace> {
        vec![WeakPlace { at: 7, long: 5, how: Weakness::Accent }, WeakPlace { at: 13, long: 8, how: Weakness::Word }]
    }

    fn none_turned() -> &'static HashSet<i64> {
        static NONE: std::sync::LazyLock<HashSet<i64>> = std::sync::LazyLock::new(HashSet::new);
        &NONE
    }

    fn practising(said: &Said, speaking: Speaking) -> Practising<'_> {
        Practising { said, speaking, since: 0, begun: true, by: BY, week: Some(0.78), problem: None, shown: LOG_STEP, turned: none_turned(), texts: None, text: None }
    }

    fn practice(of: &Practising) -> Page {
        practice_page(of, |at| format!("d{at}"), |at| format!("t{at}"))
    }

    #[test]
    fn the_practice_page_has_a_bar_of_the_three_ways_to_practise() {
        let said = session();
        let readings = sov_core::readings::of(Language::English);
        let texts = |mode| Texts { readings, bookmarked: false, word: None, mode, reading: 2, own: "", writing: false, request: None };
        let page = |texts, speaking| practice(&Practising { texts: Some(texts), ..practising(&said, speaking) }).speak.unwrap();
        assert_eq!(Mode::ALL.map(mode_name), ["Speak Freely", "Readings", "Your Text"]);

        // Speaking freely is what the page starts as, and has nothing more to choose.
        let free = page(texts(Mode::Free), Speaking::Over);
        let bar = free.texts.as_ref().unwrap();
        assert_eq!((bar.mode, bar.enabled, &bar.list, &bar.own, bar.edit), (Mode::Free, true, &None, &None, false));
        assert!(free.reading.is_empty() && free.ready);

        // The readings are a list to choose from, under the names of their kinds: nothing
        // in it does anything but choose.
        let listed = page(texts(Mode::Readings), Speaking::Open);
        let bar = listed.texts.as_ref().unwrap();
        assert!(!bar.enabled, "the text is not changed while it is read");
        let list = bar.list.as_ref().unwrap();
        assert_eq!((list.items[0].title.as_str(), list.items[0].reading), ("Short Sentences", None));
        assert_eq!(list.items[1].reading, Some(0));
        assert_eq!(list.items.iter().filter(|item| item.reading.is_none()).count(), 4, "a name over each kind");
        assert_eq!(list.items.iter().filter(|item| item.reading.is_some()).count(), readings.len());
        assert_eq!(list.items[list.selected].reading, Some(2));
        // What is made of the person's own speech stands before them, under one name.
        let own = |bookmarked, word| {
            let texts = Texts { bookmarked, word, reading: readings.len() + 1, ..texts(Mode::Readings) };
            let list = page(texts, Speaking::Over).texts.unwrap().list.unwrap();
            (list.items.iter().take(3).map(|item| item.title.clone()).collect::<Vec<_>>(), list.selected)
        };
        assert_eq!(own(true, Some("third")), (vec!["From Your Speech".into(), "Bookmarked Words".into(), "Sentences with “third”".into()], 2));
        assert_eq!(own(false, Some("third")), (vec!["From Your Speech".into(), "Sentences with “third”".into(), "Short Sentences".into()], 1));

        // A text of one's own is a place to write it into until it is read, and then a text
        // with a way back to writing.
        let written = page(Texts { own: "Mine. All of it.", writing: true, request: Some("Write a text."), ..texts(Mode::Own) }, Speaking::Over).texts.unwrap();
        assert_eq!((written.own, written.edit, written.list), (Some(OwnText { text: "Mine. All of it.".into(), request: Some("Write a text.".into()) }), false, None));
        let set = page(Texts { own: "Mine. All of it.", ..texts(Mode::Own) }, Speaking::Over).texts.unwrap();
        assert_eq!((set.own, set.edit), (None, true));
        // Where the engine does not follow a reading, there is no bar.
        assert!(practice(&practising(&said, Speaking::Over)).speak.unwrap().texts.is_none());
    }

    #[test]
    fn a_text_is_set_around_the_sentence_to_read() {
        let said = session();
        let sentences: Vec<String> = ["One is read.", "It’s a rough crossing, they say.", "Now this one, please.", "Four.", "Five.", "Six.", "Seven.", "Eight."]
            .iter()
            .map(|sentence| (*sentence).to_owned())
            .collect();
        let readings = sov_core::readings::of(Language::English);
        let bar = || Some(Texts { readings, bookmarked: false, word: None, mode: Mode::Readings, reading: 0, own: "", writing: false, request: None });
        // The second was kept as the session's second line, whose weak words are known.
        let read = [(0, 77), (1, said.lines[1].clip_id)];
        let now = [0..3, 4..8];
        let text = |at, said| Some(TextRead { sentences: &sentences, at, said, listening: true, cut: false, read: &read, told: None, pending: None });
        let page = practice(&Practising { texts: bar(), text: text(2, &now), ..practising(&said, Speaking::Open) });
        let speak = page.speak.unwrap();
        assert_eq!((speak.note.as_str(), speak.texts.as_ref().unwrap().place.as_str()), ("Listening", "3 of 8"));
        // The text is set whole, and stays where it is while it is read.
        let lines = &speak.reading;
        assert_eq!(lines.len(), 8);
        assert_eq!(lines[0].state, ReadState::Read { weak: Vec::new(), rated: None }, "read, and what it was kept as is gone");
        // Rough and crossing, as AppKit counts the text; and its own rating, to set after it.
        let rated = Some((82, scale::grade(said.lines[1].rating.unwrap())));
        assert_eq!(lines[1].state, ReadState::Read { weak: weak_two(), rated });
        // Read for a word, each has the word heavier, wherever it is in it.
        let own = Texts { word: Some("crossing"), reading: readings.len() + 1, ..bar().unwrap() };
        let of_word = practice(&Practising { texts: Some(own), text: text(2, &now), ..practising(&said, Speaking::Open) }).speak.unwrap().reading;
        assert_eq!((of_word[0].strong.as_slice(), of_word[1].strong.as_slice()), (&[][..], &[(13, 8)][..]));
        assert!(lines.iter().all(|line| line.strong.is_empty()), "a reading of the app's own is of no one word");
        // The rating of the session is the one the page sets again beside the microphone
        // as a sentence is rated.
        assert_eq!(speak.now, rated_now(&said));
        assert_eq!(lines[2], ReadLine { text: "Now this one, please.".into(), state: ReadState::Now { said: vec![(0, 3), (4, 4)] }, strong: Vec::new(), sentence: None });
        assert!(lines[3..].iter().all(|line| line.state == ReadState::Ahead));
        // While it is read the page has the text alone: nothing to open, and no log.
        assert!(lines.iter().all(|line| line.sentence.is_none()) && speak.log.is_empty() && page.sentences.is_empty());

        // A sentence the reader has just finished is read, with nothing known of how yet;
        // one that was never kept was passed over.
        let finished = TextRead { at: 4, said: &[], pending: Some(3), ..text(4, &[]).unwrap() };
        assert_eq!(read_state(&finished, 3, None), ReadState::Read { weak: Vec::new(), rated: None });
        assert_eq!(read_state(&finished, 2, None), ReadState::Passed);
        assert_eq!(read_state(&finished, 2, Some(Kept { weak: weak_two(), rated: None })), ReadState::Read { weak: weak_two(), rated: None });
        assert_eq!(kept_of(&finished, 1, &said), Some(Kept { weak: weak_two(), rated }));
        assert_eq!(kept_of(&finished, 2, &said), None);

        // Before the microphone is pressed: the text to look over, and how long it is.
        let closed = Some(TextRead { listening: false, read: &[], ..text(0, &[]).unwrap() });
        let waiting = practice(&Practising { texts: bar(), text: closed, ..practising(&Said::default(), Speaking::Over) }).speak.unwrap();
        assert_eq!((waiting.note.as_str(), waiting.texts.as_ref().unwrap().place.as_str(), waiting.ready), ("Read the text", "8 sentences", true));
        assert!(waiting.reading.iter().all(|line| line.state == ReadState::Waiting));
        // Once it is read, a sentence that was kept can be heard and opened where it stands,
        // and is not in the log a second time.
        let over = Some(TextRead { listening: false, ..text(8, &[]).unwrap() });
        let done = practice(&Practising { texts: bar(), text: over, ..practising(&said, Speaking::Over) });
        let speak = done.speak.as_ref().unwrap();
        assert_eq!((speak.note.as_str(), speak.texts.as_ref().unwrap().place.as_str()), ("Read it again", "8 of 8"));
        assert!(speak.reading.iter().all(|line| matches!(line.state, ReadState::Read { .. } | ReadState::Passed)), "none of it is to read");
        let opened = speak.reading[1].sentence.map(|index| &done.sentences[index]).unwrap();
        assert_eq!((opened.text.as_str(), opened.notes.len()), ("It’s a rough crossing, they say.", 2));
        let logged: usize = speak.log.iter().filter_map(|sitting| sitting.lines).sum();
        assert_eq!((logged, done.sentences[0].text.as_str(), done.sentences.len()), (1, "The ferry leaves at nine.", 2));

        // What was said was not kept: the reader is told why, where "Listening" stood.
        let told = missed_note(Some("too_noisy"), false);
        assert_eq!(told, "That could not be judged: too much noise. Read it again.");
        assert_eq!(missed_note(None, true), "That was not the sentence. Skipped.");
        let missed = TextRead { told: Some(&told), ..text(2, &[]).unwrap() };
        assert_eq!(practice(&Practising { text: Some(missed), ..practising(&said, Speaking::Open) }).speak.unwrap().note, told);
        // With no text written there is nothing to record.
        let none = TextRead { sentences: &[], listening: false, read: &[], ..text(0, &[]).unwrap() };
        let blank = practice(&Practising { text: Some(none), ..practising(&Said::default(), Speaking::Over) }).speak.unwrap();
        assert_eq!((blank.note.as_str(), blank.ready, blank.reading.len()), ("Read the text", false, 0), "what to do first is said in the empty place itself");
        assert_eq!(reading_place(Some(2), 120, true), "3 of 120, the beginning of your text");
        assert_eq!((reading_place(None, 1, false).as_str(), reading_place(Some(8), 8, false).as_str()), ("1 sentence", "8 of 8"));
        assert_eq!((idle_note(None), idle_note(Some(true))), ("Read aloud, or just talk", "Read the text"));
    }

    #[test]
    fn a_weak_word_of_a_line_says_which_of_its_sounds_were_off() {
        let off = |sounds: &[&str]| note_of(Language::English, &sounds.iter().map(|ipa| (*ipa).to_owned()).collect::<Vec<_>>(), None).off;
        assert_eq!(off(&["θ"]), "th as in think");
        assert_eq!(off(&["t", "ɔ", "s"]), "t as in ten, aw as in law", "two at the most, the furthest off first");
        assert_eq!(off(&["ə", "ʌ", "t"]), "u as in cup, t as in ten", "two symbols of one sound are one sound");
        assert_eq!(off(&[STRESS]), "word stress");
        assert_eq!(off(&[]), "No single sound stands out");
        assert_eq!(note_of(Language::German, &["ʁ".to_owned()], None).off, "/ʁ/", "a language with no names for its sounds has their symbols");
    }

    #[test]
    fn the_practice_page_reads_back_what_was_said_the_newest_first() {
        let said = session();
        let page = practice(&practising(&said, Speaking::Open));
        assert_eq!(page.title, "Practice");
        let speak = page.speak.as_ref().unwrap();
        assert!(speak.open && speak.note == "Listening");
        assert_eq!(speak.said, "Rated 86. 2 of 6 words came out weak. Your speech this week is rated 78.");
        assert_eq!(page.practice, None, "it is no word's page: nothing on it is a try of a word");

        let texts: Vec<&str> = page.sentences.iter().map(|sentence| sentence.text.as_str()).collect();
        assert_eq!(texts, ["It’s a rough crossing, they say.", "The ferry leaves at nine."]);
        assert_eq!((speak.live, speak.log.len()), (2, 0), "what was said since the microphone was opened, and nothing else");
        // The weak words are where AppKit counts them: the apostrophe is three bytes and one unit.
        assert_eq!(page.sentences[0].weak_places, weak_two());
        assert_eq!(sentence_spoken(&page.sentences[0]).as_deref(), Some("It’s a rough crossing, they say. Very weak: crossing. Weak: rough."));
        assert_eq!(sentence_spoken(&page.sentences[1]), None);
        // Each says under the pointer what was off in it, and VoiceOver has the same.
        assert_eq!(notes_spoken(&page.sentences[0]), "rough: f as in fine. crossing: r as in red.");
        // The Mac says a sentence whole, and the person's own is played from its clip.
        assert_eq!(model_says(&page, Some(1)).as_deref(), Some("The ferry leaves at nine."));
        assert_eq!((page.sentences[0].clip_id, page.sentences[0].start_ms, page.sentences[0].end_ms), (8, 200, 2_000));

        // While a person speaks, the log is what they have said since they began.
        let since = practice(&Practising { since: 50_000, ..practising(&said, Speaking::Open) });
        assert_eq!(since.sentences.len(), 1);
        // Closed, it is a row of the log, open on its lines in the order said.
        let over = practice(&practising(&said, Speaking::Over));
        let speak = over.speak.as_ref().unwrap();
        assert_eq!((speak.live, speak.log.len()), (0, 1));
        let sitting = &speak.log[0];
        assert_eq!((sitting.name.as_str(), sitting.words, sitting.when.as_str()), ("The ferry leaves at nine.", true, "d1000 · 2 weak words"), "speech goes by its first words");
        assert_eq!((sitting.rated.as_ref().map(|rated| rated.value.as_str()), sitting.lines), (Some("86"), Some(2)));
        assert_eq!(sitting.spoken, "The ferry leaves at nine., d1000 · 2 weak words, rated 86");
        assert_eq!(over.sentences[0].text, "The ferry leaves at nine.");
        // An hour later is another sitting, over the first; what was said before the window
        // was opened is closed until it is asked for.
        let mut two = session();
        two.lines[1].said_at += 3_600_000;
        let told = |turned: &HashSet<i64>| {
            let page = practice(&Practising { since: 50_000, turned, ..practising(&two, Speaking::Over) });
            (page.speak.unwrap().log.iter().map(|sitting| (sitting.first, sitting.lines)).collect::<Vec<_>>(), page.sentences.len())
        };
        assert_eq!(told(none_turned()), (vec![(8, Some(1)), (7, None)], 1));
        assert_eq!(told(&HashSet::from([7, 8])), (vec![(8, None), (7, Some(1))], 1), "each turned over");
    }

    #[test]
    fn a_weak_word_of_a_line_opens_its_page() {
        let said = session();
        let page = practice(&practising(&said, Speaking::Over));
        let line = &page.sentences[1];
        let opens = |word: &str, off: &str| Note { off: off.into(), opens: Some(word.into()) };
        assert_eq!(line.notes, [opens("rough", "f as in fine"), opens("crossing", "r as in red")], "each says what was off in it");
        assert_eq!(line.weak_places, weak_two(), "in the order of the places they are at");
        assert!(page.sentences[0].notes.is_empty(), "words that came out well open nothing");

        // The word stays under Practice, and the way back is to Practice.
        let lists = Lists::default();
        let rows = rows(None, &lists);
        assert_eq!(page_word(None, &lists, Row::Practice, Some("rough")).as_deref(), Some("rough"));
        assert_eq!(page_word(None, &lists, Row::Practice, None), None);
        let at = row_of(None, &lists, &rows, &Target::Spoken("rough".into()));
        assert_eq!(at.map(|at| rows[at]), Some(Row::Practice));
    }

    #[test]
    fn the_session_has_its_number_beside_the_microphone_in_every_way_to_practise() {
        // The session is the last reading of a day that had others.
        let said = Said { day: Tally { rating_sum: 1_040.0, rated: 1_300, words: 1_200, weak: 14, unclear: 0 }, ..session() };
        let readings = sov_core::readings::of(Language::English);
        let sentences = vec!["The ferry leaves at nine.".to_owned()];
        let of = |said: &Said, mode, speaking| {
            let texts = Some(Texts { readings, bookmarked: false, word: None, mode, reading: 0, own: "", writing: false, request: None });
            let text = (mode != Mode::Free).then(|| TextRead { sentences: &sentences, at: 0, said: &[], listening: true, cut: false, read: &[], told: None, pending: None });
            practice(&Practising { texts, text, ..practising(said, speaking) }).speak.unwrap()
        };
        let free = of(&said, Mode::Free, Speaking::Open);
        assert_eq!(free.now.as_ref().map(|now| (now.value.as_str(), now.of.as_str())), Some(("86", "this session")));
        let day = free.day.as_ref().unwrap();
        assert_eq!((day.rated.value.as_str(), day.rated.of.as_str()), ("80", "average of today’s practice, 14 of 1,200 words weak; your speech this week is rated 78"));
        // Both are the same in every way to practise; while a text is read it has the page.
        for mode in [Mode::Readings, Mode::Own] {
            let other = of(&said, mode, Speaking::Over);
            assert_eq!((&other.now, &other.day), (&free.now, &free.day));
            assert_eq!(of(&said, mode, Speaking::Open).day, None);
        }

        // The microphone has just been opened again: no number yet, and the day is as it was.
        let opened = Said { session: Tally::default(), ..said.clone() };
        let again = of(&opened, Mode::Free, Speaking::Open);
        assert_eq!((&again.now, &again.day), (&None, &free.day));
        // With no practice in the day, its place on the page is not taken.
        let nothing = of(&Said::default(), Mode::Free, Speaking::Open);
        assert_eq!((nothing.now, nothing.day), (None, None));
    }

    #[test]
    fn a_days_practice_is_rated_over_a_chart_of_its_minutes() {
        let said = session();
        let day_of = |said: &Said, week| practice(&Practising { week, ..practising(said, Speaking::Over) }).speak.unwrap().day;
        let day = day_of(&said, None).unwrap();
        assert_eq!((day.rated.value.as_str(), day.rated.of.as_str()), ("86", "average of today’s practice, 2 of 6 words weak"));
        let chart = &day.chart;
        // The scale of the chart of speech, and its line.
        assert_eq!(chart.bars, Bars::Ratings { values: vec![Some(0.9), Some(0.82)], thin: vec![], low: 0.5, high: 1.0 });
        assert_eq!(chart.level, Some((1.0, "Native")));
        assert_eq!(chart.ticks, [(0, "t1000".to_owned()), (1, "t71000".to_owned())], "each bar says when it was");
        assert_eq!(chart.tips[1].as_deref(), Some("t71000: 82"));
        assert_eq!(chart.spoken, "Today’s practice: 86 over 2 minutes. Lowest 82, highest 90, the last 82.");

        // A single minute is its sitting's, and has its rating there.
        let short = Said { minutes: said.minutes[..1].to_vec(), ..session() };
        assert_eq!(day_of(&short, None), None);

        // Of a long day the chart holds the last hour of practice.
        let minute = |nth: i64| sov_core::session::Minute { at: nth * 60_000, rating_sum: 0.8, rated: 1 };
        let longer = Said { minutes: (0..75).map(minute).collect(), ..session() };
        let chart = day_of(&longer, None).unwrap().chart;
        assert_eq!((chart.bars.len(), chart.ticks[0].1.as_str()), (60, "t900000"));
    }

    #[test]
    fn the_log_of_practice_is_listed_a_step_at_a_time() {
        // Two sittings, an hour apart.
        let mut said = session();
        said.lines[1].said_at += 3_600_000;
        let first = practice(&Practising { shown: 1, ..practising(&said, Speaking::Over) });
        assert_eq!(first.sentences.len(), 1);
        assert_eq!(first.sentences[0].text, "It’s a rough crossing, they say.", "the newest");
        assert_eq!(first.speak.as_ref().unwrap().more, 1);
        let all = practice(&practising(&said, Speaking::Over)).speak.unwrap();
        assert_eq!((all.log.len(), all.more), (2, 0));
    }

    #[test]
    fn the_practice_page_says_what_to_do_and_what_is_going_on() {
        let nothing = Said::default();
        let page = practice(&practising(&nothing, Speaking::Over));
        let speak = page.speak.as_ref().unwrap();
        assert_eq!((speak.note.as_str(), speak.came), ("Read aloud, or just talk", None));
        assert!(speak.day.is_none() && speak.said.is_empty(), "the week's speech is said only beside practice to hold against it");
        assert!(page.sentences.is_empty() && page.empty.is_none());

        let said = session();
        assert_eq!(practice(&practising(&said, Speaking::Scoring)).speak.unwrap().note, "Scoring…");
        let over = practice(&Practising { week: None, ..practising(&said, Speaking::Over) });
        let speak = over.speak.unwrap();
        assert_eq!((speak.note.as_str(), speak.said.as_str()), ("Read aloud, or just talk", "Rated 86. 2 of 6 words came out weak."));
        // How many words came out weak, by how far off they were: each has its own line under it.
        let came = speak.came.unwrap();
        assert_eq!((came.very_weak, came.weak), (1, 1));
        assert_eq!(came.words(), ["1 very weak", "1 weak"]);
        assert_eq!(Came { very_weak: 0, weak: 0 }.words(), ["", ""]);
        // Of a session that is over in another window nothing is said.
        assert_eq!(practice(&Practising { begun: false, ..practising(&said, Speaking::Over) }).speak.unwrap().came, None);
        let failed = practice(&Practising { problem: Some("The engines are not installed yet."), ..practising(&nothing, Speaking::Over) });
        assert_eq!(failed.speak.unwrap().note, "The engines are not installed yet.");

        let clean = Tally { weak: 0, unclear: 2, ..said.session };
        assert_eq!(said_summary(&clean, None), "Rated 86. None of 6 words came out weak. 2 stretches were not clear enough to score.");
        // With no rating to say it under, a stretch left out is said beside the microphone.
        let one = Tally { unclear: 1, ..Tally::default() };
        let unheard = Said { session: one, day: one, ..Said::default() };
        assert_eq!(said_summary(&one, Some(0.78)), "One stretch was not clear enough to score.");
        assert_eq!(practice(&practising(&unheard, Speaking::Over)).speak.unwrap().note, "One stretch was not clear enough to score.");
    }
}
