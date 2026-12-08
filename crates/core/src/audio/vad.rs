//! Where the speech is in a recording, and the recording with its silence cut.
//!
//! [`SpeechDetector`] is the seam: [`EnergyVad`] is the detector of the first build, a
//! level threshold set from the recording itself. It is enough to cut the silence around
//! push-to-talk dictation. A model-based detector (Silero) can take its place without the
//! capture service noticing.

use std::ops::Range;

use super::{CLIP_RATE, ms_to_samples};

pub trait SpeechDetector {
    /// The stretches of speech in `pcm` (mono, 16 kHz), in order, not overlapping, as
    /// sample ranges.
    fn speech_ranges(&mut self, pcm: &[f32]) -> Vec<Range<usize>>;
}

/// 20 ms.
const FRAME: usize = (CLIP_RATE / 50) as usize;

#[derive(Debug, Clone)]
pub struct EnergyVad {
    /// A recording whose loudest frames are below this is silence throughout (dBFS).
    pub floor_db: f32,
    /// Speech is this far above the recording's quiet frames (dB).
    pub above_noise_db: f32,
    /// And no further than this below its loud frames (dB).
    pub below_peak_db: f32,
    /// Shorter bursts are clicks and key presses, not speech.
    pub min_burst_ms: u32,
    /// Pauses up to this long stay inside a stretch of speech.
    pub bridge_ms: u32,
}

impl Default for EnergyVad {
    fn default() -> Self {
        Self { floor_db: -50.0, above_noise_db: 9.0, below_peak_db: 28.0, min_burst_ms: 60, bridge_ms: 300 }
    }
}

fn percentile(sorted: &[f32], p: f32) -> f32 {
    sorted[((sorted.len() - 1) as f32 * p).round() as usize]
}

impl SpeechDetector for EnergyVad {
    fn speech_ranges(&mut self, pcm: &[f32]) -> Vec<Range<usize>> {
        let levels: Vec<f32> = pcm
            .as_chunks::<FRAME>()
            .0
            .iter()
            .map(|frame| {
                let power = frame.iter().map(|&s| s * s).sum::<f32>() / FRAME as f32;
                10.0 * (power + 1e-10).log10()
            })
            .collect();
        if levels.is_empty() {
            return Vec::new();
        }
        let mut sorted = levels.clone();
        sorted.sort_by(f32::total_cmp);
        let (noise, loud) = (percentile(&sorted, 0.10), percentile(&sorted, 0.95));
        if loud < self.floor_db {
            return Vec::new();
        }
        // Above the quiet frames, but never so high that a recording of speech from end to
        // end (whose "quiet" frames are speech too) loses its softer syllables.
        let threshold = (noise + self.above_noise_db)
            .max(loud - self.below_peak_db)
            .min(loud - 6.0);

        let min_burst = (self.min_burst_ms as usize * CLIP_RATE as usize / 1000).div_ceil(FRAME).max(1);
        let bridge = ms_to_samples(self.bridge_ms);

        let mut ranges: Vec<Range<usize>> = Vec::new();
        let mut start = None;
        for (i, &level) in levels.iter().chain(std::iter::once(&f32::NEG_INFINITY)).enumerate() {
            match (start, level > threshold) {
                (None, true) => start = Some(i),
                (Some(from), false) => {
                    start = None;
                    if i - from < min_burst {
                        continue;
                    }
                    let range = from * FRAME..i * FRAME;
                    match ranges.last_mut() {
                        Some(last) if range.start - last.end <= bridge => last.end = range.end,
                        _ => ranges.push(range),
                    }
                }
                _ => {}
            }
        }
        ranges
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Trimmed {
    pub pcm: Vec<f32>,
    /// Where the kept audio begins in the recording, in samples.
    pub offset: usize,
    /// How much of the kept audio is speech, in samples.
    pub speech: usize,
}

/// The recording with the silence before the first speech and after the last cut down to
/// `pad` samples, and every silence inside cut down to `max_gap`. `None` when there is no
/// speech.
pub fn trim(pcm: &[f32], speech: &[Range<usize>], pad: usize, max_gap: usize) -> Option<Trimmed> {
    let first = speech.first()?;
    let offset = first.start.saturating_sub(pad);
    let mut out = Vec::new();
    let mut cursor = offset;
    for range in speech {
        let gap = range.start.saturating_sub(cursor);
        if gap > max_gap {
            // Half of what is kept from each side of the silence, so neither the end of one
            // word nor the start of the next is clipped.
            out.extend_from_slice(&pcm[cursor..cursor + max_gap / 2]);
            out.extend_from_slice(&pcm[range.start - (max_gap - max_gap / 2)..range.start]);
        } else {
            out.extend_from_slice(&pcm[cursor..range.start]);
        }
        out.extend_from_slice(&pcm[range.start..range.end.min(pcm.len())]);
        cursor = range.end.min(pcm.len());
    }
    let tail = (cursor + pad).min(pcm.len());
    out.extend_from_slice(&pcm[cursor..tail]);
    Some(Trimmed {
        pcm: out,
        offset,
        speech: speech.iter().map(|r| r.len()).sum(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Room noise: white, around -60 dBFS.
    fn noise(samples: usize, seed: &mut u32) -> Vec<f32> {
        (0..samples)
            .map(|_| {
                *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                ((*seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5) * 0.004
            })
            .collect()
    }

    /// Something voice-like: a 180 Hz buzz with syllables at 4 Hz, around -20 dBFS.
    fn voice(samples: usize) -> Vec<f32> {
        (0..samples)
            .map(|i| {
                let t = i as f32 / CLIP_RATE as f32;
                let syllable = 0.55 + 0.45 * (2.0 * std::f32::consts::PI * 4.0 * t).sin();
                0.2 * syllable * (2.0 * std::f32::consts::PI * 180.0 * t).sin()
            })
            .collect()
    }

    fn recording(parts: &[(bool, u32)]) -> Vec<f32> {
        let mut seed = 7;
        let mut pcm = Vec::new();
        for &(is_voice, ms) in parts {
            let n = ms_to_samples(ms);
            let mut part = noise(n, &mut seed);
            if is_voice {
                for (p, v) in part.iter_mut().zip(voice(n)) {
                    *p += v;
                }
            }
            pcm.extend(part);
        }
        pcm
    }

    fn close(actual: usize, expected_ms: u32) -> bool {
        actual.abs_diff(ms_to_samples(expected_ms)) <= ms_to_samples(60)
    }

    #[test]
    fn speech_between_silences_is_found() {
        let pcm = recording(&[(false, 700), (true, 1_500), (false, 900)]);
        let ranges = EnergyVad::default().speech_ranges(&pcm);
        assert_eq!(ranges.len(), 1, "{ranges:?}");
        assert!(close(ranges[0].start, 700) && close(ranges[0].end, 2_200), "{ranges:?}");
    }

    #[test]
    fn a_quiet_room_has_no_speech() {
        let pcm = recording(&[(false, 3_000)]);
        assert!(EnergyVad::default().speech_ranges(&pcm).is_empty());
        assert!(EnergyVad::default().speech_ranges(&vec![0.0; 16_000]).is_empty());
        assert!(EnergyVad::default().speech_ranges(&[]).is_empty());
    }

    #[test]
    fn speech_from_end_to_end_is_one_stretch() {
        let pcm = recording(&[(true, 2_000)]);
        let ranges = EnergyVad::default().speech_ranges(&pcm);
        assert_eq!(ranges.len(), 1, "{ranges:?}");
        assert!(ranges[0].len() >= ms_to_samples(1_800), "{ranges:?}");
    }

    #[test]
    fn a_short_pause_stays_inside_and_a_long_one_splits() {
        let pcm = recording(&[(true, 800), (false, 200), (true, 800), (false, 1_500), (true, 800)]);
        let ranges = EnergyVad::default().speech_ranges(&pcm);
        assert_eq!(ranges.len(), 2, "{ranges:?}");
        assert!(close(ranges[0].end, 1_800) && close(ranges[1].start, 3_300), "{ranges:?}");
    }

    #[test]
    fn a_click_is_not_speech() {
        let mut pcm = recording(&[(false, 1_000), (true, 1_000), (false, 1_000)]);
        for sample in &mut pcm[100..400] {
            *sample = 0.5;
        }
        let ranges = EnergyVad::default().speech_ranges(&pcm);
        assert_eq!(ranges.len(), 1, "{ranges:?}");
        assert!(close(ranges[0].start, 1_000), "{ranges:?}");
    }

    #[test]
    fn trimming_keeps_a_little_silence_around_and_caps_what_is_inside() {
        let pcm: Vec<f32> = (0..16_000 * 10).map(|i| i as f32).collect();
        let speech = [16_000..32_000, 96_000..112_000];
        let (pad, max_gap) = (3_200, 8_000);

        let trimmed = trim(&pcm, &speech, pad, max_gap).unwrap();

        assert_eq!(trimmed.offset, 16_000 - pad);
        assert_eq!(trimmed.speech, 32_000);
        assert_eq!(trimmed.pcm.len(), pad + 16_000 + max_gap + 16_000 + pad);
        assert_eq!(trimmed.pcm[0], (16_000 - pad) as f32);
        // The cut: 4000 samples after the first stretch, then 4000 before the second.
        assert_eq!(trimmed.pcm[pad + 16_000 + 3_999], 35_999.0);
        assert_eq!(trimmed.pcm[pad + 16_000 + 4_000], 92_000.0);
        assert_eq!(*trimmed.pcm.last().unwrap(), (112_000 + pad - 1) as f32);
    }

    #[test]
    fn trimming_never_reaches_outside_the_recording() {
        let pcm = vec![0.1; 1_000];
        let trimmed = trim(&pcm, std::slice::from_ref(&(0..1_000)), 3_200, 8_000).unwrap();
        assert_eq!((trimmed.offset, trimmed.pcm.len()), (0, 1_000));
        assert_eq!(trim(&pcm, &[], 3_200, 8_000), None);
    }
}
