//! The app's own scale, and how an engine's numbers are put on it.
//!
//! A person sees one score, and what it means is the app's to say: 100 is a typical native
//! speaker, an accent takes from it, and the colours begin where they begin. None of that
//! changes with the engine that listens, its version or the language. An engine rates on a
//! scale of its own, learned from people who grade learners, on which a native who reads gets
//! 90 and one who talks 82, and which forgives an accent that can be followed. So what an
//! engine says is kept as it said it, and is turned into the app's score here, where it is
//! read: a new fitting, or a new engine, rates the days that are kept as well.
//!
//! The fittings are measured on the same recorded people for every engine
//! (`scripts/fit-scale.py`), and a test holds those people to where they are.

use serde::{Deserialize, Serialize};

use crate::engine::{Aim, ScorerKind};
use crate::{Language, Scoring};

/// How something was said. A person is held to what natives manage who do the same: by the
/// score, since anyone is rated higher reading than talking, and by what makes a word weak
/// ([`Manner::aim`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Manner {
    /// As people talk: dictation, a meeting, speaking freely on the Practice page.
    Talking,
    /// With the words given: a text read, a word or a sentence said for its own sake.
    Aloud,
}

impl Manner {
    /// What an engine is asked of it, and with that how much a word is held to
    /// (`report::judged`). Aloud, the vowels are asked about too and the small words count: that
    /// marks learners two to four times as often as natives. Natives who talk blur vowels and
    /// swallow small words as learners do (6 and 9 of 100 words by either), so of talk neither
    /// is asked (2026-12-26, in meetings).
    pub fn aim(self) -> Aim {
        match self {
            Manner::Talking => Aim::Understood,
            Manner::Aloud => Aim::Native,
        }
    }
}

/// A score is good from here up: nine of ten natives of North America who talk are above it.
pub const GOOD: f64 = 0.95;
/// And poor under this: an accent, or words, that most learners who talk have less of.
pub const POOR: f64 = 0.78;

/// What an accent takes from an engine's rating at the most.
const ACCENT_MOST: f64 = 0.15;
/// The log odds of being a native speaker from which it begins to, and how far under them
/// it has taken all of that. Natives are at 2 and the first person's days at -1.5
/// (2026-12-26): who has no accent loses nothing.
const ACCENT_FROM: f64 = 1.0;
const ACCENT_WIDTH: f64 = 4.0;
/// What is added to the log odds of the version pinned, to have those of the version the
/// accent was fitted with ([`native_odds`]).
const NATIVE_SHIFT: f64 = 0.6;
/// An accent is told from this many words up. By a word alone natives and learners are told
/// apart hardly better than by chance (0.65, where chance is 0.5), by six in a row 0.92.
/// So nothing shorter that stands by itself is given a number.
pub const ACCENT_WORDS: u32 = 6;

/// Where a score stands between poor and good, for its colour: under a quarter it is poor,
/// from three quarters up it is good. One rule for every score wherever it is shown, of speech
/// and of practice, by any engine. It is of the score as it is written, so that no two 95s
/// differ.
pub fn grade(score: f64) -> f64 {
    let written = (score * 100.0).round() / 100.0;
    (0.25 + 0.5 * (written - POOR) / (GOOD - POOR) + 1e-9).clamp(0.0, 1.0)
}

/// How native something sounded, in the log odds that are kept and that the accent is taken
/// by, from the probability `said` by the version of the engine that is pinned.
///
/// A new version may say it of everybody a little differently. The days that are kept do not
/// tell which version heard them, so it is put on one footing here, before it is kept, or a
/// chart would have a step where nobody's speech changed. Pronunciada 2.0.0 gives natives and
/// learners alike 0.6 less than 1.6.0 (0.41 to 0.87 less by group: 38 people in meetings, 189
/// reading, a person's eight days; 2026-12-29), and with that given back a day's score is within a point.
/// 2.1.0 says the same as 2.0.0, within 0.04.
pub fn native_odds(said: f64) -> f64 {
    // A certainty has no odds, and one stretch is not to outweigh a day.
    let said = said.clamp(0.001, 0.999);
    (said / (1.0 - said)).ln() + NATIVE_SHIFT
}

impl Scoring {
    /// The app's score, 0 to 1, of something an engine rated `rating`. `native`: how native
    /// it sounded, in log odds; `None` where nothing says, as of a single word.
    pub fn score(self, rating: f64, native: Option<f64>, manner: Manner) -> f64 {
        let accent = native.map_or(0.0, |native| ACCENT_MOST * ((ACCENT_FROM - native) / ACCENT_WIDTH).clamp(0.0, 1.0));
        ((rating - accent) / self.native_level(manner)).clamp(0.0, 1.0)
    }

    /// What this engine rates a typical native speaker of the language.
    ///
    /// Talking, in English: the middle one of 25 people of North America in meetings, by the
    /// app's own path (`scripts/fit-scale.py`, 2026-12-26). Aloud: a little under the middle
    /// of a Mac voice's single words, and where native readers of LibriSpeech are (0.90).
    /// Other languages were measured with voices of the Mac alone, and what is lost by
    /// talking is taken to be what it is in English (PLAN.md).
    fn native_level(self, manner: Manner) -> f64 {
        match (self.scorer, self.language, manner) {
            (ScorerKind::Pronunciada, Language::English, Manner::Talking) => 0.824,
            (ScorerKind::Pronunciada, Language::English, Manner::Aloud) => 0.90,
            (ScorerKind::Pronunciada, _, Manner::Talking) => 0.78,
            (ScorerKind::Pronunciada, _, Manner::Aloud) => 0.85,
            (ScorerKind::OpenPronounce, _, Manner::Talking) => 0.72,
            (ScorerKind::OpenPronounce, _, Manner::Aloud) => 0.80,
        }
    }

    /// Whose word is taken for the accent in this scoring: its own engine's, or the first
    /// engine's where its own hears none. It is a part of the score whichever engine is
    /// chosen, or the same speech would be worth ten points more by one of them.
    pub fn accent_by(self) -> Scoring {
        if self.scorer.hears_accent() { self } else { self.by(ScorerKind::Pronunciada) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BY: Scoring = Scoring::new(Language::English, ScorerKind::Pronunciada);

    #[test]
    fn a_native_who_talks_gets_a_hundred_and_an_accent_takes_from_it() {
        assert_eq!(BY.score(0.824, Some(2.0), Manner::Talking), 1.0);
        assert_eq!(BY.score(0.9, Some(2.0), Manner::Talking), 1.0, "and nobody more");
        let accent = |native| (BY.score(0.76, Some(native), Manner::Talking) * 100.0).round();
        assert_eq!([2.0, 1.0, -1.0, -3.0, -5.0].map(accent), [92.0, 92.0, 83.0, 74.0, 74.0]);
        assert_eq!(BY.score(0.76, None, Manner::Talking), BY.score(0.76, Some(1.0), Manner::Talking), "nothing is taken for what nobody heard");
        // The same rating is worth less where natives get more.
        assert!(BY.score(0.8, None, Manner::Aloud) < BY.score(0.8, None, Manner::Talking));
        assert_eq!((BY.score(0.0, Some(-5.0), Manner::Talking), BY.score(1.0, None, Manner::Aloud)), (0.0, 1.0));
    }

    /// What two versions of the engine said of the same people, a native's middle and a
    /// learner's (`scripts/fit-scale.py`): kept, it is the same, so a chart has no step.
    #[test]
    fn an_accent_is_kept_on_one_footing_whichever_version_heard_it() {
        let probability = |odds: f64| 1.0 / (1.0 + (-odds).exp());
        for (before, now) in [(2.06, 1.41), (-0.94, -1.54)] {
            let kept = native_odds(probability(now));
            assert!((kept - before).abs() < 0.1, "{before} is kept as {kept:.2}");
        }
        assert!(native_odds(0.0).is_finite() && native_odds(1.0).is_finite());
    }

    #[test]
    fn a_score_has_one_colour_wherever_it_is_shown_and_whoever_listened() {
        let of = |score| {
            let grade = grade(score);
            if grade < 0.25 { "red" } else if grade < 0.75 { "orange" } else { "green" }
        };
        assert_eq!([0.95, 0.94, 0.78, 0.77].map(of), ["green", "orange", "orange", "red"]);
        // It is the number as it is written that has the colour: two 95s are alike.
        assert_eq!([0.9451, 0.9549, 0.9449].map(of), ["green", "green", "orange"]);
        assert_eq!((grade(0.2), grade(1.0) > 0.75), (0.0, true));
    }

    /// The people every engine is fitted on: whether each is a native or a learner, the
    /// engine's rating of them talking, and how native they sounded.
    #[derive(Deserialize)]
    struct Reference {
        engines: std::collections::BTreeMap<String, Vec<(String, f64, f64)>>,
    }

    /// The app's scale does not move when an engine does. What is measured of an engine, or
    /// of a new version of it, is written by `scripts/fit-scale.py --write`; when this fails,
    /// it is the fitting that is to be mended (`native_level`) and not the test.
    #[test]
    fn the_people_the_engines_are_fitted_on_stay_where_they_are() {
        let reference: Reference = serde_json::from_str(include_str!("../../../scoring/reference.json")).unwrap();
        for scorer in ScorerKind::ALL {
            let by = Scoring::new(Language::English, scorer);
            let people = &reference.engines[scorer.id()];
            let of = |kind: &str| {
                let mut scores: Vec<f64> = people.iter().filter(|(of, ..)| of == kind).map(|(_, rating, native)| by.score(*rating, Some(*native), Manner::Talking) * 100.0).collect();
                scores.sort_by(f64::total_cmp);
                scores
            };
            let (natives, learners) = (of("native"), of("learner"));
            assert!(natives.len() >= 20 && learners.len() >= 10, "{scorer:?}: {} and {}", natives.len(), learners.len());
            let middle = |scores: &[f64]| scores[scores.len() / 2];
            assert!(middle(&natives) >= 99.0, "{scorer:?}: a typical native is at {:.1}", middle(&natives));
            assert!(natives[natives.len() / 4] >= 95.0, "{scorer:?}: a quarter of the natives are under {:.1}", natives[natives.len() / 4]);
            assert!((85.0..GOOD * 100.0).contains(&middle(&learners)), "{scorer:?}: a typical learner is at {:.1}", middle(&learners));
        }
    }
}
