//! What the report plays: a stretch of a person's own clip, and a word said by the Mac's
//! voice as the model to compare it with. One thing at a time. Main thread only.

use objc2::AnyThread;
use objc2::rc::Retained;
use objc2_avf_audio::{
    AVAudioPlayer, AVSpeechBoundary, AVSpeechSynthesisVoice, AVSpeechSynthesisVoiceQuality, AVSpeechSynthesizer,
    AVSpeechUtterance, AVSpeechUtteranceDefaultSpeechRate,
};
use objc2_foundation::{NSData, NSString};
use sov_core::Language;
use sov_core::audio::{self, CLIP_RATE};

/// Kept around a word cut out of a clip, so its first and last sounds are whole.
const WORD_PAD_MS: i64 = 150;

/// Set (to anything) to play and speak at no volume: test runs.
const MUTE: &str = "SCHOOL_OF_VOICE_MUTE";

/// The Mac's voice is given this long to begin once it is asked to speak: the first use of
/// a voice loads it, and until it has begun the synthesizer says it is not speaking.
const VOICE_BEGINS_WITHIN: std::time::Duration = std::time::Duration::from_secs(3);

pub struct Player {
    player: Option<Retained<AVAudioPlayer>>,
    voice: Retained<AVSpeechSynthesizer>,
    volume: f32,
    /// When the voice was asked to speak, until it has been seen speaking: asked and not
    /// yet begun is busy too, or what shows a stop for it would take the wait for the end.
    asked: std::cell::Cell<Option<std::time::Instant>>,
}

impl Player {
    pub fn new() -> Self {
        let volume = if std::env::var_os(MUTE).is_some() { 0.0 } else { 1.0 };
        // SAFETY: a plain object with no arguments.
        Self { player: None, voice: unsafe { AVSpeechSynthesizer::new() }, volume, asked: std::cell::Cell::new(None) }
    }

    /// Whether something is being played or said, or the voice is about to speak.
    pub fn is_busy(&self) -> bool {
        // SAFETY: getters with no preconditions.
        let (playing, speaking) = unsafe { (self.player.as_ref().is_some_and(|player| player.isPlaying()), self.voice.isSpeaking()) };
        if speaking {
            self.asked.set(None);
        }
        playing || speaking || self.asked.get().is_some_and(|at| at.elapsed() < VOICE_BEGINS_WITHIN)
    }

    pub fn stop(&mut self) {
        // SAFETY: both calls are valid on their objects at any time.
        unsafe {
            if let Some(player) = self.player.take() {
                player.stop();
            }
            self.voice.stopSpeakingAtBoundary(AVSpeechBoundary::Immediate);
        }
        self.asked.set(None);
    }

    /// Plays 16 kHz mono samples, as loud as the voice of [`Player::say`] so that the two
    /// can be compared by ear.
    pub fn play(&mut self, pcm: &[f32]) {
        self.stop();
        let data = NSData::from_vec(audio::wav::encode(&audio::level::at_spoken_level(pcm)));
        // SAFETY: the data is a complete WAV file; the player keeps it.
        match unsafe { AVAudioPlayer::initWithData_error(AVAudioPlayer::alloc(), &data) } {
            Ok(player) => {
                // SAFETY: a player that was just made.
                unsafe {
                    player.setVolume(self.volume);
                    player.play();
                }
                self.player = Some(player);
            }
            Err(err) => tracing::warn!("a clip could not be played: {}", err.localizedDescription()),
        }
    }

    /// Says `text` in the Mac's best voice for `language`, a little slower than it would
    /// read a sentence.
    pub fn say(&mut self, text: &str, language: Language) {
        self.stop();
        // SAFETY: plain calls on objects made here, with valid arguments.
        unsafe {
            let utterance = AVSpeechUtterance::speechUtteranceWithString(&NSString::from_str(text));
            utterance.setVoice(voice(language).as_deref());
            utterance.setRate(AVSpeechUtteranceDefaultSpeechRate * 0.85);
            utterance.setVolume(self.volume);
            self.voice.speakUtterance(&utterance);
        }
        self.asked.set(Some(std::time::Instant::now()));
    }
}

/// The best voice on this Mac for `language`, in the variety the engines were measured
/// against (American English, Brazilian Portuguese): one of the enhanced or premium voices
/// if the person has downloaded any (System Settings, Accessibility, Spoken Content), else
/// the system's own choice for the language.
fn voice(language: Language) -> Option<Retained<AVSpeechSynthesisVoice>> {
    let locale = language.locale();
    // SAFETY: class methods and getters with no preconditions.
    unsafe {
        let best = AVSpeechSynthesisVoice::speechVoices()
            .iter()
            .filter(|voice| voice.language().to_string() == locale)
            .filter(|voice| voice.quality().0 >= AVSpeechSynthesisVoiceQuality::Enhanced.0)
            .max_by_key(|voice| voice.quality().0);
        best.or_else(|| AVSpeechSynthesisVoice::voiceWithLanguage(Some(&NSString::from_str(locale))))
    }
}

/// The samples of `pcm` from `start_ms` to `end_ms`, with `pad_ms` kept on both sides.
pub fn cut(pcm: &[f32], start_ms: i64, end_ms: i64, pad_ms: i64) -> &[f32] {
    let sample = |ms: i64| ((ms.max(0) as u64 * u64::from(CLIP_RATE) / 1000) as usize).min(pcm.len());
    let (from, to) = (sample(start_ms - pad_ms), sample(end_ms + pad_ms));
    &pcm[from..to.max(from)]
}

/// A word cut out of its clip.
pub fn word(pcm: &[f32], start_ms: i64, end_ms: i64) -> &[f32] {
    cut(pcm, start_ms, end_ms, WORD_PAD_MS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_is_cut_with_room_around_it_and_never_outside_the_clip() {
        let pcm = vec![0.0f32; 16_000];
        assert_eq!(word(&pcm, 400, 600).len(), 8_000, "200 ms and 150 ms on each side");
        assert_eq!(word(&pcm, 0, 100).len(), 4_000, "nothing before the start");
        assert_eq!(word(&pcm, 900, 1_500).len(), 4_000, "nothing after the end");
        assert_eq!(cut(&pcm, 5_000, 6_000, 0).len(), 0);
        assert_eq!(cut(&pcm, 600, 400, 0).len(), 0);
    }
}
