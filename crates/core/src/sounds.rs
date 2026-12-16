//! The sounds of English as the first scoring engine counts them, with what a person needs
//! to work on one: how it is usually spelled, a word that has it, and how it is made.
//!
//! An engine says which sound of a word was weak. The advice here is about the sound the
//! word calls for, written once per sound, and never "you said X": the first engine does not
//! say what was said instead, and the second one's hearing is right nine times in ten.
//!
//! The second engine writes a few of the sounds in its own way and joins a vowel to the r
//! after it; [`lookup`] reads those as the sounds listed here.
//!
//! The list is English's. A symbol stands for a sound of one language (the r of German is
//! not the r of English, and "as in red" would mislead), so a sound of any other language
//! has no entry and is shown as its symbol until that language has a list of its own.

use crate::Language;

/// What kind of sound it is; decides the wording around it and the order in a list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    Consonant,
    Vowel,
    /// A vowel that moves from one position to another.
    Glide,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sound {
    /// The symbol the engine uses.
    pub ipa: &'static str,
    /// The letters that usually spell it, for people who do not read IPA.
    pub spelling: &'static str,
    /// A common word that has it.
    pub example: &'static str,
    pub kind: Kind,
    /// How the sound is made, in plain words.
    pub how: &'static str,
}

impl Sound {
    /// "th as in think": the sound for someone who does not read IPA.
    pub fn label(&self) -> String {
        format!("{} as in {}", self.spelling, self.example)
    }
}

pub fn lookup(language: Language, ipa: &str) -> Option<&'static Sound> {
    if language != Language::English {
        return None;
    }
    let ipa = listed(ipa);
    ENGLISH.iter().find(|sound| sound.ipa == ipa)
}

/// The symbol of the list for one the second engine writes differently. A vowel it joins to
/// its r is read as the vowel: the r has an entry of its own.
fn listed(ipa: &str) -> &str {
    match ipa {
        "ɚ" => "ɜ˞",
        "ɡ" => "g",
        "ʌ" => "ə",
        "əl" => "l̴",
        "ɑɹ" => "ɑ",
        "oɹ" => "ɔ",
        "ɛɹ" => "ɛ",
        "ɪɹ" => "ɪ",
        "ʊɹ" => "ʊ",
        other => other,
    }
}

/// A label for any symbol, known or not.
pub fn label(language: Language, ipa: &str) -> String {
    lookup(language, ipa).map(Sound::label).unwrap_or_else(|| format!("/{ipa}/"))
}

const fn consonant(ipa: &'static str, spelling: &'static str, example: &'static str, how: &'static str) -> Sound {
    Sound { ipa, spelling, example, kind: Kind::Consonant, how }
}

const fn vowel(ipa: &'static str, spelling: &'static str, example: &'static str, how: &'static str) -> Sound {
    Sound { ipa, spelling, example, kind: Kind::Vowel, how }
}

const fn glide(ipa: &'static str, spelling: &'static str, example: &'static str, how: &'static str) -> Sound {
    Sound { ipa, spelling, example, kind: Kind::Glide, how }
}

/// General American, the 40 sounds of the engine's English.
pub const ENGLISH: &[Sound] = &[
    consonant(
        "θ",
        "th",
        "think",
        "Put the tip of your tongue lightly between your teeth and blow air over it, with no \
         voice. The air keeps flowing, so it is not a t; the tongue stays forward, so it is not \
         an s.",
    ),
    consonant(
        "ð",
        "th",
        "this",
        "The tip of your tongue goes lightly between your teeth, as for the th of think, with \
         your voice on: you can feel the tongue buzz. The tongue does not tap the ridge behind \
         the teeth (that is a d) and does not pull back (that is a z).",
    ),
    consonant(
        "ɹ",
        "r",
        "red",
        "Pull the tongue back and curl its tip up without touching anything, and round your \
         lips a little. The tongue never taps or rolls.",
    ),
    consonant(
        "l",
        "l",
        "light",
        "Touch the tip of your tongue to the ridge behind your top teeth and keep your voice \
         on while the air goes around the sides of the tongue. Hold it a moment before the \
         vowel.",
    ),
    consonant(
        "l̴",
        "l",
        "full",
        "The l at the end of a syllable. The tip of the tongue goes up to the ridge behind the \
         top teeth, and the back of the tongue rises too, which gives it a hollow sound. Do \
         not let it turn into an o or a w: the tip has to arrive.",
    ),
    consonant(
        "w",
        "w",
        "we",
        "Round your lips tightly, as for the oo of food, then open them into the next vowel. \
         The teeth do not touch the lip: that would be a v.",
    ),
    consonant(
        "v",
        "v",
        "very",
        "Rest your top teeth on your lower lip and turn your voice on, so the lip buzzes. The \
         lips do not round: that would be a w.",
    ),
    consonant(
        "f",
        "f",
        "fine",
        "Rest your top teeth lightly on your lower lip and blow air through, with no voice.",
    ),
    consonant(
        "h",
        "h",
        "hat",
        "A soft breath out through an open mouth, already shaped for the vowel that follows. \
         There is no scraping at the back of the mouth.",
    ),
    consonant(
        "ŋ",
        "ng",
        "sing",
        "The back of the tongue closes against the soft part of the roof of the mouth and the \
         air goes out through the nose. No g or k follows it: singer has no hard g.",
    ),
    consonant(
        "n",
        "n",
        "no",
        "Touch the tip of your tongue to the ridge behind your top teeth and let the air out \
         through your nose, voice on.",
    ),
    consonant("m", "m", "man", "Close your lips and let the air out through your nose, voice on."),
    consonant(
        "s",
        "s",
        "see",
        "Bring the tip of your tongue close to the ridge behind your top teeth and push a \
         narrow stream of air through, with no voice.",
    ),
    consonant(
        "z",
        "z",
        "zoo",
        "Like an s with your voice on. At the end of a word the buzz stays to the end: eyes is \
         not ice.",
    ),
    consonant(
        "ʃ",
        "sh",
        "she",
        "The tongue sits a little further back than for an s, the lips push forward a little, \
         and the air flows with no voice.",
    ),
    consonant("ʒ", "s", "vision", "Like the sh of she with your voice on."),
    consonant(
        "tʃ",
        "ch",
        "chair",
        "Start as a t, with the tongue against the ridge behind the top teeth, and release it \
         into the sh of she. It is one sound, not two.",
    ),
    consonant(
        "dʒ",
        "j",
        "job",
        "Start as a d and release it into the s of vision, with your voice on from the start \
         to the end.",
    ),
    consonant(
        "p",
        "p",
        "pen",
        "Close your lips, then let them pop open with a small puff of air. At the start of a \
         stressed syllable the puff is strong enough to feel on your hand.",
    ),
    consonant(
        "b",
        "b",
        "big",
        "Close your lips and open them with your voice on and no puff of air. At the end of a \
         word the voice stays on: cab is not cap.",
    ),
    consonant(
        "t",
        "t",
        "ten",
        "Touch the tip of your tongue to the ridge behind your top teeth, not to the teeth, \
         and release it with a puff of air.",
    ),
    consonant(
        "d",
        "d",
        "day",
        "The tip of the tongue goes to the ridge behind the top teeth, voice on, and releases \
         with no puff. At the end of a word the voice stays on: bad is not bat.",
    ),
    consonant(
        "k",
        "k",
        "key",
        "The back of the tongue closes against the soft part of the roof of the mouth and \
         releases with a puff of air.",
    ),
    consonant(
        "g",
        "g",
        "go",
        "The same place as a k, with your voice on and no puff. At the end of a word the voice \
         stays on: bag is not back.",
    ),
    consonant(
        "j",
        "y",
        "yes",
        "Start with the tongue high and forward, as for the ee of see, and glide quickly into \
         the next vowel.",
    ),
    vowel(
        "ɪ",
        "i",
        "sit",
        "Shorter and more relaxed than the ee of see: the tongue is a little lower and the jaw \
         a little more open. Ship is not sheep.",
    ),
    vowel(
        "i",
        "ee",
        "see",
        "The tongue is high and forward and the lips are spread. Hold it: it is long and tense.",
    ),
    vowel(
        "æ",
        "a",
        "cat",
        "Open your jaw more than for the e of bed and spread your lips; the tongue stays low \
         and forward. Bad is not bed.",
    ),
    vowel("ɛ", "e", "bed", "The mouth is half open, the tongue forward and relaxed. It is short."),
    vowel(
        "ə",
        "u",
        "cup",
        "The relaxed middle vowel: the mouth a little open, the tongue in the middle, the lips \
         doing nothing. In a syllable without stress, as the a of about, it is very short and \
         quiet.",
    ),
    vowel(
        "ɜ˞",
        "er",
        "bird",
        "Say an r and hold it as a vowel: the tongue is pulled back, the lips are a little \
         rounded, and nothing moves while it lasts. The same sound ends teacher, shorter.",
    ),
    vowel(
        "ɑ",
        "o",
        "hot",
        "Open your jaw wide, with the tongue low and back and the lips not rounded. The same \
         sound is the a of father.",
    ),
    vowel("ɔ", "aw", "law", "The tongue is low and back and the lips are a little rounded."),
    vowel(
        "ʊ",
        "oo",
        "book",
        "Short and relaxed, with the lips loosely rounded. Full is not fool.",
    ),
    vowel(
        "u",
        "oo",
        "food",
        "Round your lips tightly, with the tongue high and back. Hold it: it is long and tense.",
    ),
    glide(
        "eɪ",
        "ay",
        "day",
        "Start at the e of bed and glide up towards the ee of see. The movement is the sound: \
         a flat e is not enough.",
    ),
    glide("aɪ", "i", "my", "Start with the jaw open, as for ah, and glide up towards the ee of see."),
    glide(
        "oʊ",
        "o",
        "go",
        "Start with the lips rounded and the mouth half open, and glide towards the oo of \
         food. It moves: a flat o is not enough.",
    ),
    glide("aʊ", "ow", "now", "Start with the jaw open, as for ah, and glide towards the oo of food, rounding your lips."),
    glide(
        "ɔɪ",
        "oy",
        "boy",
        "Start at the aw of law, lips rounded, and glide up towards the ee of see.",
    ),
];

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    /// The engine's English inventory (its docs/PHONES.md, version 1.3.0).
    const ENGINE_INVENTORY: &str =
        "aɪ aʊ b d dʒ eɪ f g h i j k l l̴ m n oʊ p s t tʃ u v w z æ ð ŋ ɑ ɔ ɔɪ ə ɛ ɜ˞ ɪ ɹ ʃ ʊ ʒ θ";

    #[test]
    fn every_sound_of_the_engine_has_an_entry_and_no_other_does() {
        let engine: HashSet<&str> = ENGINE_INVENTORY.split(' ').collect();
        let ours: HashSet<&str> = ENGLISH.iter().map(|sound| sound.ipa).collect();
        assert_eq!(engine.len(), 40);
        assert_eq!(ours.len(), ENGLISH.len(), "a sound is listed twice");
        assert_eq!(ours, engine);
    }

    /// Every symbol the second engine gave for a twenty-fifth of its dictionary (version 1.1.0).
    const SECOND_INVENTORY: &str = "aɪ aʊ b d dʒ eɪ f h i j k l m n oɹ oʊ p s t tʃ u v w z æ ð ŋ ɑ ɑɹ ɔɪ ə əl ɚ ɛ ɛɹ ɡ ɪ ɪɹ \
                                    ɹ ʃ ʊ ʊɹ ʌ ʒ θ";

    #[test]
    fn every_sound_of_the_second_engine_is_read_as_one_of_the_list() {
        for ipa in SECOND_INVENTORY.split(' ') {
            assert!(lookup(Language::English, ipa).is_some(), "/{ipa}/ has no advice");
        }
        assert_eq!(label(Language::English, "ɚ"), label(Language::English, "ɜ˞"));
        assert_eq!(label(Language::English, "ɡ"), "g as in go");
    }

    #[test]
    fn every_entry_can_be_shown_to_a_person() {
        for sound in ENGLISH {
            assert!(!sound.spelling.is_empty() && !sound.example.is_empty(), "{}", sound.ipa);
            assert!(sound.how.ends_with('.'), "{}: the advice is a sentence", sound.ipa);
            assert!(!sound.how.contains("  "), "{}: a line break left two spaces", sound.ipa);
        }
        assert_eq!(label(Language::English, "θ"), "th as in think");
        assert_eq!(label(Language::English, "ʘ"), "/ʘ/");
        // The same symbol in another language is another sound, and has no words here yet.
        assert_eq!(label(Language::German, "θ"), "/θ/");
        assert_eq!(lookup(Language::German, "ʃ"), None);
    }
}
