//! How loud a recording is played back.
//!
//! A microphone is set for the dictation tool, not for listening: on the first real clips
//! the speech sat 5 to 10 dB under the Mac's own voice, so a person's word next to the
//! model of it sounded far away. What is played is brought to the level the model speaks at.
//! The clips on disk are never changed.

use super::ms_to_samples;

/// The level of the Mac's voice over the frames with speech in them, measured on what the
/// system's synthesizer writes for single words and for a sentence (the voice of American
/// English on macOS 27: -16.3 to -14.9 dBFS): -16 dBFS. Weighted as the ear hears
/// (ITU-R BS.1770) the voice and a clip brought to its level are within half a decibel of
/// one another, so the plain level is what is matched.
pub const SPOKEN: f32 = 0.158;

/// Never turned up by more than this (26 dB): a stretch with no speech in it stays quiet
/// instead of becoming a loud hiss. A headset's microphone gives clips as low as -42 dBFS,
/// and those are still brought all the way up.
const MOST: f32 = 20.0;

/// Where the rounding of peaks begins. Nothing leaves [`at_spoken_level`] above 1.
const KNEE: f32 = 0.7;

/// A frame this far under the loudest one is a pause, not speech.
const PAUSE: f32 = 0.1;

const FRAME_MS: u32 = 20;

/// The level of the speech in `pcm`: the RMS over the frames that are not pauses. `None`
/// for silence and for anything shorter than a frame.
pub fn speech_level(pcm: &[f32]) -> Option<f32> {
    let frame = ms_to_samples(FRAME_MS).max(1);
    let powers: Vec<f32> =
        pcm.chunks_exact(frame).map(|frame| frame.iter().map(|s| s * s).sum::<f32>() / frame.len() as f32).collect();
    let loudest = powers.iter().copied().fold(0.0f32, f32::max);
    if loudest <= 0.0 {
        return None;
    }
    let spoken: Vec<f32> = powers.into_iter().filter(|power| *power > loudest * PAUSE * PAUSE).collect();
    Some((spoken.iter().sum::<f32>() / spoken.len() as f32).sqrt())
}

/// `pcm` with its speech at [`SPOKEN`], peaks rounded off instead of clipped.
pub fn at_spoken_level(pcm: &[f32]) -> Vec<f32> {
    let gain = speech_level(pcm).map_or(1.0, |level| (SPOKEN / level).min(MOST));
    pcm.iter().map(|sample| round_off(sample * gain)).collect()
}

/// Leaves a sample under the knee alone and bends what is above it toward 1.
fn round_off(sample: f32) -> f32 {
    let size = sample.abs();
    if size <= KNEE {
        return sample;
    }
    let room = 1.0 - KNEE;
    (KNEE + room * ((size - KNEE) / room).tanh()).copysign(sample)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(ms: u32, size: f32) -> Vec<f32> {
        (0..ms_to_samples(ms)).map(|i| (i as f32 * 0.3).sin() * size).collect()
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < b * 0.05
    }

    #[test]
    fn quiet_speech_comes_up_to_the_spoken_level_and_loud_speech_comes_down() {
        for size in [0.03, 0.14, 0.6] {
            let played = at_spoken_level(&tone(500, size));
            assert!(close(speech_level(&played).unwrap(), SPOKEN), "from {size}");
        }
    }

    #[test]
    fn the_pauses_do_not_count_toward_the_level() {
        let word = tone(300, 0.05);
        let alone = speech_level(&word).unwrap();
        let with_pauses = [tone(400, 0.0005), word, tone(400, 0.0005)].concat();
        assert!(close(speech_level(&with_pauses).unwrap(), alone));
    }

    #[test]
    fn a_stretch_with_no_speech_is_not_turned_into_noise() {
        assert_eq!(speech_level(&vec![0.0; 16_000]), None);
        assert_eq!(at_spoken_level(&vec![0.0; 16_000]), vec![0.0; 16_000]);
        assert_eq!(at_spoken_level(&[]), Vec::<f32>::new());

        let hiss = tone(500, 0.0004);
        let played = at_spoken_level(&hiss);
        assert!(close(speech_level(&played).unwrap(), 0.0004 * MOST / 2f32.sqrt()));
    }

    #[test]
    fn a_peak_is_rounded_off_and_never_clipped() {
        // Quiet speech with one click in it: the gain that suits the speech would send
        // the click far over full scale.
        let mut pcm = tone(500, 0.03);
        pcm[4_000] = 0.9;
        pcm[4_001] = -0.9;
        let played = at_spoken_level(&pcm);
        let peak = played.iter().fold(0.0f32, |peak, sample| peak.max(sample.abs()));
        assert!(peak <= 1.0 && peak > KNEE, "peak {peak}");
        assert!(played[4_000] > 0.0 && played[4_001] < 0.0, "a peak keeps its sign");
    }
}
