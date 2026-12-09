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

/// Reads a file of the kind [`write`] makes: 16-bit mono at the clip rate, with whatever
/// other chunks a tool put around the samples.
pub fn read(path: &Path) -> Result<Vec<f32>> {
    let bytes = std::fs::read(path).at(path)?;
    let invalid = |what: &str| crate::Error::Invalid(format!("{}: {what}", path.display()));
    if bytes.len() < 12 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err(invalid("not a WAV file"));
    }
    let u16_at = |at: usize| u16::from_le_bytes([bytes[at], bytes[at + 1]]);
    let u32_at = |at: usize| u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
    let mut format = None;
    let mut at = 12;
    while at + 8 <= bytes.len() {
        let (id, len) = (&bytes[at..at + 4], u32_at(at + 4) as usize);
        let body = at + 8;
        // A tool that streams its output leaves the length of the last chunk open.
        let end = body.saturating_add(len).min(bytes.len());
        match id {
            b"fmt " if end - body >= 16 => format = Some((u16_at(body), u16_at(body + 2), u32_at(body + 4), u16_at(body + 14))),
            b"data" => {
                if format != Some((1, 1, CLIP_RATE, 16)) {
                    return Err(invalid("expected 16-bit mono at 16 kHz"));
                }
                let (samples, _) = bytes[body..end].as_chunks::<2>();
                return Ok(samples.iter().map(|sample| f32::from(i16::from_le_bytes(*sample)) / 32_768.0).collect());
            }
            _ => {}
        }
        // Chunks are padded to an even length.
        at = end + (len & 1);
    }
    Err(invalid("no samples in it"))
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

    #[test]
    fn a_file_reads_back_and_one_of_another_kind_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("clip.wav");
        write(&path, &[0.0, 0.5, -0.5]).unwrap();
        let pcm = read(&path).unwrap();
        assert_eq!(pcm.len(), 3);
        assert!((pcm[1] - 0.5).abs() < 1e-3 && (pcm[2] + 0.5).abs() < 1e-3);

        // Another tool's file: a chunk before the samples, and stereo.
        let mut other = encode(&[0.25, 0.25]);
        other.splice(36..36, *b"LIST\x02\x00\x00\x00ab");
        std::fs::write(&path, &other).unwrap();
        assert_eq!(read(&path).unwrap().len(), 2, "a chunk it does not know is stepped over");
        other[22] = 2;
        std::fs::write(&path, &other).unwrap();
        assert!(read(&path).is_err(), "two channels are not what the engines are given");
        std::fs::write(&path, b"not sound").unwrap();
        assert!(read(&path).is_err());
    }
}
