//! 16-bit mono WAV, for handing a clip to tools that do not read Opus.

use std::io::Write;
use std::path::Path;

use super::CLIP_RATE;
use crate::{IoContext, Result};

pub fn write(path: &Path, pcm: &[f32]) -> Result<()> {
    let mut file = std::fs::File::create(path).at(path)?;
    file.write_all(&encode(pcm)).at(path)
}

/// The bytes of the file: for a player that takes a recording from memory.
pub fn encode(pcm: &[f32]) -> Vec<u8> {
    let data_len = (pcm.len() * 2) as u32;
    let mut bytes = Vec::with_capacity(44 + pcm.len() * 2);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes()); // PCM
    bytes.extend_from_slice(&1u16.to_le_bytes()); // mono
    bytes.extend_from_slice(&CLIP_RATE.to_le_bytes());
    bytes.extend_from_slice(&(CLIP_RATE * 2).to_le_bytes()); // bytes a second
    bytes.extend_from_slice(&2u16.to_le_bytes()); // bytes a sample
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_len.to_le_bytes());
    for &sample in pcm {
        bytes.extend_from_slice(&((sample.clamp(-1.0, 1.0) * 32_767.0) as i16).to_le_bytes());
    }
    bytes
}

/// The same, in a file only its owner can read: for speech that stays inside the data folder.
pub fn write_private(path: &Path, pcm: &[f32]) -> Result<()> {
    crate::paths::create_private(path).at(path)?;
    write(path, pcm)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_header_says_mono_sixteen_bit_at_the_clip_rate() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("clip.wav");
        write(&path, &[0.0, 1.0, -1.0, 2.0]).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(bytes.len(), 44 + 8);
        assert_eq!(&bytes[..4], b"RIFF");
        assert_eq!(u32::from_le_bytes(bytes[24..28].try_into().unwrap()), CLIP_RATE);
        assert_eq!(i16::from_le_bytes([bytes[46], bytes[47]]), 32_767);
        assert_eq!(i16::from_le_bytes([bytes[50], bytes[51]]), 32_767, "clipped, not wrapped");
    }
}
