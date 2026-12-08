//! What a person can change. Stored as one JSON value in `coach.db`.

use serde::{Deserialize, Serialize};

use crate::policy::AppRules;
use crate::{MAX_RETENTION_DAYS, UnixMillis};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// The input device to record from. `None` follows the system's default input, which is
    /// what dictation tools use.
    pub input_device: Option<String>,
    pub rules: AppRules,
    /// When the nightly run starts, local time, `HH:MM`.
    pub nightly_at: String,
    /// Days anything about a day's speech is kept: 1 to [`MAX_RETENTION_DAYS`].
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
    /// How many words the report puts forward for a day.
    pub report_words: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            input_device: None,
            rules: AppRules::default(),
            nightly_at: "02:00".into(),
            retention_days: MAX_RETENTION_DAYS,
            pause: Pause::Off,
            min_speech_ms: 400,
            max_clip_secs: 300,
            ignore_words: Vec::new(),
            whisper_model: "large-v3-turbo".into(),
            report_words: 10,
        }
    }
}

impl Settings {
    /// The same settings with every value inside its range. Retention can be shortened and
    /// never extended past [`MAX_RETENTION_DAYS`], whatever the stored value says.
    pub fn sanitized(mut self) -> Self {
        self.retention_days = self.retention_days.clamp(1, MAX_RETENTION_DAYS);
        self.min_speech_ms = self.min_speech_ms.clamp(100, 5_000);
        self.max_clip_secs = self.max_clip_secs.clamp(10, 900);
        self.report_words = self.report_words.clamp(5, 50);
        if self.whisper_model.trim().is_empty() {
            self.whisper_model = Settings::default().whisper_model;
        }
        if parse_clock(&self.nightly_at).is_none() {
            self.nightly_at = Settings::default().nightly_at;
        }
        self
    }
}

/// `HH:MM` as (hour, minute).
pub fn parse_clock(text: &str) -> Option<(u32, u32)> {
    let (h, m) = text.split_once(':')?;
    if h.len() != 2 || m.len() != 2 {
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
    fn retention_is_never_longer_than_seven_days() {
        let settings = Settings { retention_days: 30, ..Settings::default() }.sanitized();
        assert_eq!(settings.retention_days, 7);
        let settings = Settings { retention_days: 0, ..Settings::default() }.sanitized();
        assert_eq!(settings.retention_days, 1);
        let settings = Settings { retention_days: 3, ..Settings::default() }.sanitized();
        assert_eq!(settings.retention_days, 3);
    }

    #[test]
    fn a_clock_is_two_digits_each() {
        assert_eq!(parse_clock("02:00"), Some((2, 0)));
        assert_eq!(parse_clock("23:59"), Some((23, 59)));
        assert_eq!(parse_clock("24:00"), None);
        assert_eq!(parse_clock("2:00"), None);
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
