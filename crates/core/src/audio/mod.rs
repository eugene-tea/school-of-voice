//! From what the microphone gave to a clip on disk: resample to 16 kHz, find the speech,
//! cut the silence, write Opus.

pub mod level;
pub mod opus_ogg;
pub mod resample;
pub mod vad;
pub mod wav;

/// Every clip is mono at this rate: what the transcriber and the scoring engines read.
pub const CLIP_RATE: u32 = 16_000;

pub fn ms_to_samples(ms: u32) -> usize {
    (u64::from(ms) * u64::from(CLIP_RATE) / 1000) as usize
}

pub fn samples_to_ms(samples: usize) -> i64 {
    (samples as u64 * 1000 / u64::from(CLIP_RATE)) as i64
}
