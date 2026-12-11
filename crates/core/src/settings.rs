//! What a person can change. Stored as one JSON value in `coach.db`.

use serde::{Deserialize, Serialize};
use sov_platform::SoundOutput;

use crate::engine::ScorerKind;
use crate::policy::{AppRules, Meetings};
use crate::{DEFAULT_RETENTION_DAYS, MAX_RETENTION_DAYS, UnixMillis};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// The input device to record from. `None` follows the system's default input, which is
    /// what dictation tools use.
    pub input_device: Option<String>,
    pub rules: AppRules,
    /// When the nightly run starts, local time, `HH:MM`.
    pub nightly_at: String,
    /// Days anything about a day's speech is kept: 1 to [`MAX_RETENTION_DAYS`], a week
    /// unless a person chooses otherwise.
    pub retention_days: u32,
    pub pause: Pause,
    /// A recording with less speech than this is not kept.
    pub min_speech_ms: u32,
    /// A recording longer than this is cut into clips of this length.
    pub max_clip_secs: u32,
    /// Words never reported (project names, jargon the scorer gets wrong).
    pub ignore_words: Vec<String>,
    /// The transcriber's model. A multilingual one, so that speech in another language is
    /// recognised as such and left out. The large one by default: the scorer is told what
    /// was said by the transcriber, and a smaller model's mishearings ("Opus" as "operas")
    /// come back as mispronunciations that never happened.
    pub whisper_model: String,
    /// The engine that scores the night's clips and the practice tries. A value this build
    /// does not know reads as the first engine.
    #[serde(deserialize_with = "known")]
    pub scorer: ScorerKind,
    /// How many words the report puts forward for a day.
    pub report_words: u32,
    /// Whether a person's own side of meetings is recorded, in the places the rules name
    /// and only while the sound is on headphones. Off until asked for.
    pub record_meetings: bool,
    /// Outputs the person said are headphones, by ID, where the system cannot tell (a USB
    /// headset looks like USB loudspeakers).
    pub headphones: Vec<String>,
    /// Outputs the person said are not, where the system takes them for headphones (a
    /// Bluetooth loudspeaker).
    pub speakers: Vec<String>,
    /// Whether the app is in the Dock as well as in the menu bar (where there is a Dock).
    pub show_in_dock: bool,
    /// Whether the menu bar item's menu offers to pause. A pause going on can be ended there
    /// either way.
    pub pause_in_menu: bool,
    /// Whether a word's numbers outlive its week (`history.rs`). Off: only counts that name
    /// no word are kept, and what was kept before stays until it is cleared.
    pub keep_history: bool,
    /// Whether a copy of the history is kept in a folder that something else keeps safe
    /// (iCloud Drive on a Mac). Off until asked for: it is the one thing that leaves the Mac.
    pub history_copy: bool,
    /// How many words to practise in a day: what a day needs to count in a run of days.
    pub daily_goal: u32,
    /// How large a page's text is set: steps from the size it comes in, smaller below 0.
    pub text_size: i32,
    /// How much time the chart of speech holds when it is opened.
    #[serde(deserialize_with = "known")]
    pub speech_span: crate::trend::Span,
    /// The order the bookmarked words are listed in.
    #[serde(deserialize_with = "known")]
    pub bookmarks_order: crate::history::WordOrder,
    /// The order the Summary lists a stretch's words in.
    #[serde(deserialize_with = "known")]
    pub words_rank: crate::trend::WordRank,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            input_device: None,
            rules: AppRules::default(),
            nightly_at: "02:00".into(),
            retention_days: DEFAULT_RETENTION_DAYS,
            pause: Pause::Off,
            min_speech_ms: 400,
            max_clip_secs: 300,
            ignore_words: Vec::new(),
            whisper_model: "large-v3-turbo".into(),
            scorer: ScorerKind::default(),
            report_words: 10,
            record_meetings: false,
            headphones: Vec::new(),
            speakers: Vec::new(),
            show_in_dock: false,
            pause_in_menu: true,
            keep_history: true,
            history_copy: false,
            daily_goal: 10,
            text_size: 0,
            speech_span: crate::trend::Span::default(),
            bookmarks_order: crate::history::WordOrder::default(),
            words_rank: crate::trend::WordRank::default(),
        }
    }
}

/// The smallest and the largest step of [`Settings::text_size`].
pub const TEXT_SIZES: (i32, i32) = (-2, 6);

/// A choice among a few names. A name this build does not know reads as the default: with
/// settings a newer build wrote, the rest must still load, or nothing could be recorded.
fn known<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned + Default,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

impl Settings {
    /// The same settings with every value inside its range. Retention is never longer than
    /// [`MAX_RETENTION_DAYS`], whatever the stored value says.
    pub fn sanitized(mut self) -> Self {
        self.retention_days = self.retention_days.clamp(1, MAX_RETENTION_DAYS);
        self.min_speech_ms = self.min_speech_ms.clamp(100, 5_000);
        self.max_clip_secs = self.max_clip_secs.clamp(10, 900);
        self.report_words = self.report_words.clamp(5, 50);
        self.daily_goal = self.daily_goal.clamp(1, 50);
        self.text_size = self.text_size.clamp(TEXT_SIZES.0, TEXT_SIZES.1);
        // A copy of a history that is not kept would be a copy of nothing.
        self.history_copy &= self.keep_history;
        if self.whisper_model.trim().is_empty() {
            self.whisper_model = Settings::default().whisper_model;
        }
        if parse_clock(&self.nightly_at).is_none() {
            self.nightly_at = Settings::default().nightly_at;
        }
        self
    }

    /// Whether `output` is worn on the ears: what the person said about it, else what the
    /// system knows.
    pub fn is_headphones(&self, output: &SoundOutput) -> bool {
        let said = |list: &[String]| list.contains(&output.id);
        !said(&self.speakers) && (output.headphones || said(&self.headphones))
    }

    /// Keeps what the person said about `output`. Nothing is kept where they agree with
    /// the system.
    pub fn say_headphones(&mut self, output: &SoundOutput, headphones: bool) {
        self.headphones.retain(|id| *id != output.id);
        self.speakers.retain(|id| *id != output.id);
        match (headphones, output.headphones) {
            (true, false) => self.headphones.push(output.id.clone()),
            (false, true) => self.speakers.push(output.id.clone()),
            _ => {}
        }
    }

    /// Whether a meeting may be recorded while the sound goes to `output`. With no output
    /// known it may not: the rule is that the others are not heard, not that they probably
    /// are not.
    pub fn meetings(&self, output: Option<&SoundOutput>) -> Meetings {
        match output {
            _ if !self.record_meetings => Meetings::Off,
            Some(output) if self.is_headphones(output) => Meetings::Headphones,
            _ => Meetings::Speakers,
        }
    }
}

/// `HH:MM` as (hour, minute).
pub fn parse_clock(text: &str) -> Option<(u32, u32)> {
    let (h, m) = text.split_once(':')?;
    // Digits alone: a number may be written with a sign, and a clock may not.
    if h.len() != 2 || m.len() != 2 || !text.bytes().all(|byte| byte.is_ascii_digit() || byte == b':') {
        return None;
    }
    let (h, m) = (h.parse::<u32>().ok()?, m.parse::<u32>().ok()?);
    (h < 24 && m < 60).then_some((h, m))
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Pause {
    #[default]
    Off,
    /// Nothing is recorded until this instant.
    Until { at: UnixMillis },
    /// Nothing is recorded until someone resumes.
    Indefinite,
}

impl Pause {
    pub fn is_active(self, now: UnixMillis) -> bool {
        match self {
            Pause::Off => false,
            Pause::Until { at } => now < at,
            Pause::Indefinite => true,
        }
    }

    /// The pause with an expired `Until` turned into `Off`.
    pub fn at(self, now: UnixMillis) -> Pause {
        if self.is_active(now) { self } else { Pause::Off }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retention_is_a_week_unless_chosen_and_never_longer_than_three() {
        assert_eq!(Settings::default().retention_days, 7);
        let settings = Settings { retention_days: 30, ..Settings::default() }.sanitized();
        assert_eq!(settings.retention_days, 21);
        let settings = Settings { retention_days: 14, ..Settings::default() }.sanitized();
        assert_eq!(settings.retention_days, 14);
        let settings = Settings { retention_days: 0, ..Settings::default() }.sanitized();
        assert_eq!(settings.retention_days, 1);
        let settings = Settings { retention_days: 3, ..Settings::default() }.sanitized();
        assert_eq!(settings.retention_days, 3);
    }

    fn output(id: &str, headphones: bool) -> SoundOutput {
        SoundOutput { id: id.into(), name: id.into(), headphones }
    }

    #[test]
    fn meetings_are_off_until_asked_for_and_then_need_headphones() {
        let (airpods, display) = (output("airpods", true), output("display", false));
        let settings = Settings::default();
        assert_eq!(settings.meetings(Some(&airpods)), Meetings::Off);

        let settings = Settings { record_meetings: true, ..Settings::default() };
        assert_eq!(settings.meetings(Some(&airpods)), Meetings::Headphones);
        assert_eq!(settings.meetings(Some(&display)), Meetings::Speakers);
        assert_eq!(settings.meetings(None), Meetings::Speakers, "no output known is not headphones");
    }

    #[test]
    fn what_a_person_says_about_an_output_wins_over_what_the_system_knows() {
        let (headset, boombox) = (output("usb-headset", false), output("bt-boombox", true));
        let mut settings = Settings { record_meetings: true, ..Settings::default() };

        settings.say_headphones(&headset, true);
        settings.say_headphones(&boombox, false);
        assert_eq!(settings.meetings(Some(&headset)), Meetings::Headphones);
        assert_eq!(settings.meetings(Some(&boombox)), Meetings::Speakers);
        assert_eq!((settings.headphones.len(), settings.speakers.len()), (1, 1));

        // Taking it back leaves nothing behind, and saying what the system knows keeps nothing.
        settings.say_headphones(&headset, false);
        settings.say_headphones(&boombox, true);
        settings.say_headphones(&boombox, true);
        assert_eq!(settings.meetings(Some(&headset)), Meetings::Speakers);
        assert_eq!(settings.meetings(Some(&boombox)), Meetings::Headphones);
        assert!(settings.headphones.is_empty() && settings.speakers.is_empty());
    }

    #[test]
    fn the_first_engine_scores_until_another_is_chosen_and_an_unknown_one_reads_as_the_first() {
        let stored: Settings = serde_json::from_str(r#"{"nightly_at":"03:00"}"#).unwrap();
        assert_eq!(stored.scorer, ScorerKind::Pronunciada);

        let chosen = Settings { scorer: ScorerKind::OpenPronounce, ..Settings::default() };
        let json = serde_json::to_string(&chosen).unwrap();
        assert!(json.contains(r#""scorer":"openpronounce""#), "{json}");
        assert_eq!(serde_json::from_str::<Settings>(&json).unwrap().scorer, ScorerKind::OpenPronounce);

        // Written by a build with a third engine: the rest of the settings must still load.
        let newer: Settings = serde_json::from_str(r#"{"scorer":"another","retention_days":3}"#).unwrap();
        assert_eq!((newer.scorer, newer.retention_days), (ScorerKind::Pronunciada, 3));
    }

    #[test]
    fn a_choice_a_newer_build_wrote_reads_as_the_default_and_the_rest_still_loads() {
        let stored = r#"{"speech_span":"decade","bookmarks_order":"newest","words_rank":"loudest","scorer":7,"record_meetings":true}"#;
        let settings: Settings = serde_json::from_str(stored).unwrap();
        assert_eq!(settings.speech_span, crate::trend::Span::default());
        assert_eq!(settings.bookmarks_order, crate::history::WordOrder::default());
        assert_eq!(settings.words_rank, crate::trend::WordRank::default());
        assert_eq!(settings.scorer, ScorerKind::default());
        assert!(settings.record_meetings);

        let kept = r#"{"speech_span":"year","bookmarks_order":"lowest"}"#;
        let settings: Settings = serde_json::from_str(kept).unwrap();
        assert_eq!((settings.speech_span, settings.bookmarks_order), (crate::trend::Span::Year, crate::history::WordOrder::Lowest));
    }

    #[test]
    fn a_history_is_kept_and_nothing_leaves_the_mac_until_asked() {
        let settings = Settings::default();
        assert!(settings.keep_history && !settings.history_copy && !settings.show_in_dock);
        assert!(settings.pause_in_menu, "the pauses are a click away until a person says they are in the way");
        assert_eq!(settings.daily_goal, 10);

        let odd = Settings { keep_history: false, history_copy: true, daily_goal: 0, ..Settings::default() }.sanitized();
        assert!(!odd.history_copy, "no copy of a history that is not kept");
        assert_eq!(odd.daily_goal, 1);
    }

    #[test]
    fn settings_stored_before_meetings_existed_still_load() {
        let stored = r#"{"nightly_at":"03:00","rules":{"allow":["a"],"dictation":[],"block":["com.apple.Safari*"]}}"#;
        let settings: Settings = serde_json::from_str(stored).unwrap();
        assert!(!settings.record_meetings);
        assert_eq!(settings.nightly_at, "03:00");
        assert_eq!(settings.rules.allow, ["a"]);
        // The places for meetings come with the defaults, and the stored block still holds.
        assert!(settings.rules.is_meeting_place("com.apple.Safari") && settings.rules.blocks("com.apple.Safari"));
    }

    #[test]
    fn a_clock_is_two_digits_each() {
        assert_eq!(parse_clock("02:00"), Some((2, 0)));
        assert_eq!(parse_clock("23:59"), Some((23, 59)));
        assert_eq!(parse_clock("24:00"), None);
        assert_eq!(parse_clock("2:00"), None);
        assert_eq!(parse_clock("+2:+5"), None);
        assert_eq!(parse_clock("night"), None);
        let settings = Settings { nightly_at: "25:99".into(), ..Settings::default() }.sanitized();
        assert_eq!(settings.nightly_at, "02:00");
    }

    #[test]
    fn a_pause_until_ends_by_itself() {
        let pause = Pause::Until { at: 1_000 };
        assert!(pause.is_active(999));
        assert!(!pause.is_active(1_000));
        assert_eq!(pause.at(1_000), Pause::Off);
        assert_eq!(Pause::Indefinite.at(i64::MAX), Pause::Indefinite);
    }
}
