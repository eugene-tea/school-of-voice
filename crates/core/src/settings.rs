//! What a person can change. Stored as one JSON value in `coach.db`.

use serde::{Deserialize, Serialize};
use sov_platform::{MicHolder, MicSnapshot, SoundOutput};

use crate::engine::ScorerKind;
use crate::policy::{AppRules, Meetings, Verdict};
use crate::{DEFAULT_RETENTION_DAYS, Language, MAX_RETENTION_DAYS, Scoring, UnixMillis};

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
    /// The language a person practises: the one whose speech is transcribed, scored and
    /// shown. Speech in any other is recognised as such and left out. A code this build does
    /// not know reads as English.
    #[serde(deserialize_with = "known")]
    pub language: Language,
    /// The transcriber's model. A multilingual one, so that speech in another language is
    /// recognised as such and left out. The large one by default: the scorer is told what
    /// was said by the transcriber, and a smaller model's mishearings ("Opus" as "operas")
    /// come back as mispronunciations that never happened.
    pub whisper_model: String,
    /// The engine that scores the night's clips and the practice tries. A value this build
    /// does not know reads as the first engine, and so does an engine that does not score
    /// the language practised.
    #[serde(deserialize_with = "known")]
    pub scorer: ScorerKind,
    /// Whether a person's own side of meetings is recorded, in the places the rules name
    /// and only while the sound is on headphones. On from the first day: meetings are where
    /// most people speak most, and the setup before the first report says that they are
    /// recorded. Absent from stored settings it reads as off: a person who has settings and
    /// never chose this is not switched on by a newer build.
    #[serde(default)]
    pub record_meetings: bool,
    /// Outputs the person said are headphones, by ID, where the system cannot tell (a USB
    /// headset looks like USB loudspeakers).
    pub headphones: Vec<String>,
    /// Outputs the person said are not, where the system takes them for headphones (a
    /// Bluetooth loudspeaker).
    pub speakers: Vec<String>,
    /// Whether the app is in the Dock as well as in the menu bar (where there is a Dock).
    pub show_in_dock: bool,
    /// The apps no list names that a person was recorded in, in front and on headphones
    /// (`policy.rs`), by bundle ID, so that Settings goes on listing each one for them to say
    /// what they use it for. Like the choices it is how the app is set up, and says nothing of
    /// when or what was said: it does not go with the recordings.
    pub met_apps: Vec<String>,
    /// Whether the app asks, when its window is opened, if a newer version is out: the one
    /// connection it makes that no click of that moment asked for, and it says nothing of
    /// the person. A newer version is never downloaded or installed without a click.
    pub check_for_updates: bool,
    /// Whether a word's numbers outlive its week (`history.rs`). Off: only counts that name
    /// no word are kept, and what was kept before stays until it is cleared.
    pub keep_history: bool,
    /// Whether a copy of the history is kept in a folder that something else keeps safe
    /// (iCloud Drive on a Mac). Off until asked for: it is the one thing that leaves the Mac.
    pub history_copy: bool,
    /// How large a page's text is set: steps from the size it comes in, smaller below 0.
    pub text_size: i32,
    /// How much time the chart of speech holds when it is opened.
    #[serde(deserialize_with = "known")]
    pub speech_span: crate::trend::Span,
    /// The order the bookmarked words are listed in.
    #[serde(deserialize_with = "known")]
    pub bookmarks_order: crate::history::WordOrder,
    /// The way chosen to practise, and the reading chosen, by its title: a choice, which
    /// says nothing of what was said. A text of a person's own is not kept.
    #[serde(deserialize_with = "known")]
    pub practice_way: crate::readings::Way,
    pub practice_reading: Option<String>,
    /// The day the report was last opened, as a local date: the Summary opens on the
    /// stretch that has come since ([`crate::trend::span_since`]).
    pub last_look: Option<String>,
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
            language: Language::default(),
            whisper_model: "large-v3-turbo".into(),
            scorer: ScorerKind::default(),
            record_meetings: true,
            headphones: Vec::new(),
            speakers: Vec::new(),
            show_in_dock: false,
            met_apps: Vec::new(),
            check_for_updates: true,
            keep_history: true,
            history_copy: false,
            text_size: 0,
            speech_span: crate::trend::Span::default(),
            last_look: None,
            bookmarks_order: crate::history::WordOrder::default(),
            practice_way: crate::readings::Way::default(),
            practice_reading: None,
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
    /// Remembers that a person was recorded in `bundle_id`, if it is an app no list names
    /// and no choice was made for. Says whether that was news.
    pub fn meet(&mut self, bundle_id: &str) -> bool {
        let known = self.rules.role(bundle_id).is_some() || self.met_apps.iter().any(|each| each.eq_ignore_ascii_case(bundle_id));
        if !known {
            self.met_apps.push(bundle_id.to_owned());
        }
        !known
    }

    pub fn sanitized(mut self) -> Self {
        self.retention_days = self.retention_days.clamp(1, MAX_RETENTION_DAYS);
        self.min_speech_ms = self.min_speech_ms.clamp(100, 5_000);
        self.max_clip_secs = self.max_clip_secs.clamp(10, 900);
        self.text_size = self.text_size.clamp(TEXT_SIZES.0, TEXT_SIZES.1);
        if !self.scorer.scores(self.language) {
            self.scorer = ScorerKind::default();
        }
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

    /// Whose numbers are made and shown: the chosen engine's, of the language practised.
    pub fn scoring(&self) -> Scoring {
        Scoring::new(self.language, self.scorer)
    }

    /// The languages whose speech is transcribed and scored. One today; the nightly run and
    /// everything kept take a list, so that a person with two or three can have them all.
    pub fn languages(&self) -> Vec<Language> {
        vec![self.language]
    }

    /// Whether the person asked for `word` (lower case) to be left out of every count.
    pub fn ignores(&self, word: &str) -> bool {
        self.ignore_words.iter().any(|ignored| ignored.to_lowercase() == word)
    }

    /// Whether `output` is worn on the ears: what the person said about it, else what the
    /// system knows.
    pub fn is_headphones(&self, output: &SoundOutput) -> bool {
        let said = |list: &[String]| list.contains(&output.id);
        !output.own_speakers && !said(&self.speakers) && (output.headphones || said(&self.headphones))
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

    /// The verdict on what the system says right now, with `front` the app in front.
    pub fn verdict(&self, now: &MicSnapshot, front: Option<&str>) -> Verdict {
        self.rules.evaluate(&now.holders, front, self.record_meetings, |holder| self.alone(holder, now.output.as_ref()))
    }

    /// Whether the microphone hears the person alone while `holder` has it: all of the sound
    /// its app plays is on headphones. An app chooses where it plays, and may play on the
    /// speakers of a Mac whose own sound is on headphones. Of one that plays nothing, and with
    /// no holder, it is the system's `output` that says so.
    fn alone(&self, holder: Option<&MicHolder>, output: Option<&SoundOutput>) -> bool {
        match holder.map(|holder| holder.outputs.as_slice()) {
            Some([_, ..]) => holder.is_some_and(|holder| holder.outputs.iter().all(|output| self.is_headphones(output))),
            _ => output.is_some_and(|output| self.is_headphones(output)),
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
    fn settings_of_an_earlier_version_are_read_whole_whatever_choice_is_gone_since() {
        // As 0.3.0 wrote them: an order of the bookmarks and two settings that are no more.
        let kept = r#"{"bookmarks_order":"highest","words_rank":"changed","pause_in_menu":false,"text_size":3,"record_meetings":false}"#;
        let settings: Settings = serde_json::from_str(kept).unwrap();
        assert_eq!((settings.bookmarks_order, settings.text_size, settings.record_meetings), (crate::history::WordOrder::Lowest, 3, false));
        assert_eq!((settings.practice_way, settings.practice_reading), (crate::readings::Way::Free, None));
    }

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

    #[test]
    fn a_new_app_a_person_was_recorded_in_is_remembered_once_and_an_app_with_a_role_is_not() {
        let mut settings = Settings::default();
        assert!(settings.meet("com.example.NewChat"));
        assert!(!settings.meet("com.example.newchat"), "the same app, however it is spelled");
        assert!(!settings.meet("com.microsoft.VSCode"), "the lists know it");
        settings.rules.choose("com.example.Mine", crate::policy::Role::Never);
        assert!(!settings.meet("com.example.Mine"), "the person chose for it");
        assert_eq!(settings.met_apps, ["com.example.NewChat"]);
        // It is stored with the settings, and settings stored before it was there have none.
        let stored = serde_json::to_string(&settings).unwrap();
        assert_eq!(serde_json::from_str::<Settings>(&stored).unwrap().met_apps, ["com.example.NewChat"]);
        assert!(serde_json::from_str::<Settings>("{}").unwrap().met_apps.is_empty());
    }

    fn output(id: &str, headphones: bool) -> SoundOutput {
        SoundOutput { id: id.into(), name: id.into(), headphones, own_speakers: false }
    }

    #[test]
    fn meetings_are_recorded_from_the_first_day_on_headphones_only_and_can_be_turned_off() {
        let (airpods, display) = (output("airpods", true), output("display", false));
        // The call case: on from the first day, and still never where the others would be heard.
        let settings = Settings::default();
        assert!(settings.record_meetings);
        assert_eq!(settings.meetings(Some(&airpods)), Meetings::Headphones);
        assert_eq!(settings.meetings(Some(&display)), Meetings::Speakers);
        assert_eq!(settings.meetings(None), Meetings::Speakers, "no output known is not headphones");

        let off = Settings { record_meetings: false, ..Settings::default() };
        assert_eq!(off.meetings(Some(&airpods)), Meetings::Off);
        assert!(!serde_json::from_str::<Settings>(&serde_json::to_string(&off).unwrap()).unwrap().record_meetings, "off stays off");
    }

    #[test]
    fn a_meeting_is_judged_by_where_it_plays_and_not_by_where_the_mac_does() {
        const ZOOM: &str = "us.zoom.xos";
        let (airpods, display) = (output("airpods", true), output("display", false));
        let settings = Settings::default();
        let verdict = |system: &SoundOutput, plays: &[&SoundOutput]| {
            let outputs = plays.iter().map(|output| (*output).clone()).collect();
            let holder = MicHolder { pid: 1, app_bundle_id: Some(ZOOM.into()), process_bundle_id: None, executable: None, outputs };
            settings.verdict(&MicSnapshot { holders: vec![holder], output: Some(system.clone()) }, Some(ZOOM))
        };
        let (recorded, speakers) = (Verdict::Meeting { app: ZOOM.into(), trigger: ZOOM.into() }, Verdict::Speakers { by: ZOOM.into() });
        // The call case: the Mac's sound is on headphones, and the call was put on the display.
        assert_eq!(verdict(&airpods, &[&display]), speakers);
        assert_eq!(verdict(&airpods, &[&airpods, &display]), speakers, "a part of it is heard");
        // The other way round the others are in the person's ears, and music may be in the room.
        assert_eq!(verdict(&display, &[&airpods]), recorded);
        // One that plays nothing yet is taken to play where the Mac does.
        assert_eq!((verdict(&airpods, &[]), verdict(&display, &[])), (recorded, speakers));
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

        // The call case: the computer's own loudspeakers are heard by the microphone,
        // whatever was said of them in an earlier version.
        let own = SoundOutput { own_speakers: true, ..output("built-in", false) };
        settings.say_headphones(&own, true);
        assert_eq!(settings.meetings(Some(&own)), Meetings::Speakers);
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
    fn english_is_practised_until_another_language_is_chosen() {
        let stored: Settings = serde_json::from_str(r#"{"nightly_at":"03:00"}"#).unwrap();
        assert_eq!((stored.language, stored.languages()), (Language::English, vec![Language::English]));

        let german = Settings { language: Language::German, ..Settings::default() };
        let json = serde_json::to_string(&german).unwrap();
        assert!(json.contains(r#""language":"de""#), "{json}");
        let read: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(read.scoring(), Scoring::new(Language::German, ScorerKind::Pronunciada));

        // The second engine scores English alone: with another language the first one scores.
        let odd = Settings { language: Language::German, scorer: ScorerKind::OpenPronounce, ..Settings::default() }.sanitized();
        assert_eq!(odd.scorer, ScorerKind::Pronunciada);
        let english = Settings { scorer: ScorerKind::OpenPronounce, ..Settings::default() }.sanitized();
        assert_eq!(english.scorer, ScorerKind::OpenPronounce, "an engine that is not offered is still one that can be chosen");

        // Written by a build with a ninth language: the rest of the settings must still load.
        let newer: Settings = serde_json::from_str(r#"{"language":"nl","retention_days":3}"#).unwrap();
        assert_eq!((newer.language, newer.retention_days), (Language::English, 3));

        let words = Settings { ignore_words: vec!["Über".into(), "Kubernetes".into()], ..Settings::default() };
        assert!(words.ignores("über") && words.ignores("kubernetes") && !words.ignores("uber"));
    }

    #[test]
    fn a_choice_a_newer_build_wrote_reads_as_the_default_and_the_rest_still_loads() {
        let stored = r#"{"speech_span":"decade","bookmarks_order":"newest","practice_way":"singing","scorer":7,"record_meetings":true}"#;
        let settings: Settings = serde_json::from_str(stored).unwrap();
        assert_eq!(settings.speech_span, crate::trend::Span::default());
        assert_eq!(settings.bookmarks_order, crate::history::WordOrder::default());
        assert_eq!(settings.practice_way, crate::readings::Way::default());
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

        let odd = Settings { keep_history: false, history_copy: true, ..Settings::default() }.sanitized();
        assert!(!odd.history_copy, "no copy of a history that is not kept");
        // A goal of words to practise in a day was a setting once: what is stored of it is passed over.
        let old: Settings = serde_json::from_str(r#"{"daily_goal":10,"retention_days":3}"#).unwrap();
        assert_eq!(old.retention_days, 3);
    }

    #[test]
    fn settings_stored_before_meetings_existed_still_load() {
        let stored = r#"{"nightly_at":"03:00","rules":{"allow":["a"],"dictation":[],"block":["com.apple.Safari*"]}}"#;
        let settings: Settings = serde_json::from_str(stored).unwrap();
        assert!(!settings.record_meetings, "a person who never chose it is not switched on by a newer build");
        assert_eq!(settings.nightly_at, "03:00");
        // What the stored lists had beyond the app's own was the person's, and is their choice now.
        assert_eq!(settings.rules.choices.iter().collect::<Vec<_>>(), [(&"a".to_owned(), &crate::policy::Role::Dictation)]);
        assert!(settings.rules.allows("a") && settings.rules.allows("com.microsoft.VSCode"));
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
