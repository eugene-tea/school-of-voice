//! Clips on disk: Opus in an Ogg container (RFC 7845), mono, 16 kHz.
//!
//! The codec is libopus transpiled to Rust (`unsafe-libopus`): the same bitstream as the C
//! library, with no C toolchain in the build. Its API is the C one, so every call is
//! `unsafe`; the two wrappers below own the encoder and decoder states and are the only
//! code that touches them.

use std::fs::File;
use std::io::{BufReader, BufWriter, Write};
use std::path::Path;

use ogg::writing::{PacketWriteEndInfo, PacketWriter};

use super::CLIP_RATE;
use crate::{Error, IoContext, Result};

/// 20 ms, the frame length libopus is tuned for.
const FRAME: usize = (CLIP_RATE / 50) as usize;
/// Granule positions count 48 kHz samples whatever the stream's own rate.
const GRANULE_PER_SAMPLE: u64 = 48_000 / CLIP_RATE as u64;
/// Transparent for wideband speech, and about 14 MB for an hour of it.
pub const BITRATE: i32 = 32_000;
/// A page a second: a reader can seek, and a crash loses little.
const PACKETS_PER_PAGE: usize = 50;
/// The largest packet libopus recommends room for.
const MAX_PACKET: usize = 4_000;

fn opus_error(what: &str, code: i32) -> Error {
    Error::Audio(format!("{what}: opus error {code}"))
}

struct Encoder(*mut unsafe_libopus::OpusEncoder);

impl Encoder {
    fn new() -> Result<Self> {
        let mut err = 0;
        // SAFETY: the arguments are a rate, channel count and application libopus accepts;
        // `err` outlives the call.
        let st = unsafe {
            unsafe_libopus::opus_encoder_create(CLIP_RATE as i32, 1, unsafe_libopus::OPUS_APPLICATION_VOIP, &mut err)
        };
        if st.is_null() || err != unsafe_libopus::OPUS_OK {
            return Err(opus_error("encoder", err));
        }
        let encoder = Self(st);
        // SAFETY: `st` is the live encoder just created; each request takes one i32.
        unsafe {
            unsafe_libopus::opus_encoder_ctl!(st, unsafe_libopus::OPUS_SET_BITRATE_REQUEST, BITRATE);
            unsafe_libopus::opus_encoder_ctl!(st, unsafe_libopus::OPUS_SET_SIGNAL_REQUEST, unsafe_libopus::OPUS_SIGNAL_VOICE);
        }
        Ok(encoder)
    }

    /// Samples the decoder must drop from the start (the codec's algorithmic delay).
    fn lookahead(&self) -> Result<usize> {
        let mut value = 0i32;
        // SAFETY: a live encoder; the request writes one i32 through the reference.
        let code = unsafe { unsafe_libopus::opus_encoder_ctl!(self.0, unsafe_libopus::OPUS_GET_LOOKAHEAD_REQUEST, &mut value) };
        if code != unsafe_libopus::OPUS_OK {
            return Err(opus_error("lookahead", code));
        }
        Ok(value.max(0) as usize)
    }

    fn encode(&mut self, frame: &[f32; FRAME], packet: &mut [u8; MAX_PACKET]) -> Result<usize> {
        // SAFETY: a live encoder; `frame` holds exactly the FRAME samples announced, and
        // `packet` has the MAX_PACKET bytes announced.
        let written = unsafe {
            unsafe_libopus::opus_encode_float(self.0, frame.as_ptr(), FRAME as i32, packet.as_mut_ptr(), MAX_PACKET as i32)
        };
        if written < 0 {
            return Err(opus_error("encode", written));
        }
        Ok(written as usize)
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        // SAFETY: created by opus_encoder_create, destroyed once.
        unsafe { unsafe_libopus::opus_encoder_destroy(self.0) }
    }
}

struct Decoder(*mut unsafe_libopus::OpusDecoder);

impl Decoder {
    fn new() -> Result<Self> {
        let mut err = 0;
        // SAFETY: as for the encoder.
        let st = unsafe { unsafe_libopus::opus_decoder_create(CLIP_RATE as i32, 1, &mut err) };
        if st.is_null() || err != unsafe_libopus::OPUS_OK {
            return Err(opus_error("decoder", err));
        }
        Ok(Self(st))
    }

    fn decode(&mut self, packet: &[u8], out: &mut [f32]) -> Result<usize> {
        // SAFETY: a live decoder; `packet` and `out` are valid for the lengths given.
        let samples = unsafe {
            unsafe_libopus::opus_decode_float(self.0, packet.as_ptr(), packet.len() as i32, out.as_mut_ptr(), out.len() as i32, 0)
        };
        if samples < 0 {
            return Err(opus_error("decode", samples));
        }
        Ok(samples as usize)
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        // SAFETY: created by opus_decoder_create, destroyed once.
        unsafe { unsafe_libopus::opus_decoder_destroy(self.0) }
    }
}

fn id_header(pre_skip: u16) -> Vec<u8> {
    let mut head = Vec::with_capacity(19);
    head.extend_from_slice(b"OpusHead");
    head.push(1); // version
    head.push(1); // channels
    head.extend_from_slice(&pre_skip.to_le_bytes());
    head.extend_from_slice(&CLIP_RATE.to_le_bytes()); // the rate of the original
    head.extend_from_slice(&0i16.to_le_bytes()); // output gain
    head.push(0); // channel mapping family: mono or stereo
    head
}

fn comment_header() -> Vec<u8> {
    let vendor = concat!("school-of-voice ", env!("CARGO_PKG_VERSION"));
    let mut tags = Vec::new();
    tags.extend_from_slice(b"OpusTags");
    tags.extend_from_slice(&(vendor.len() as u32).to_le_bytes());
    tags.extend_from_slice(vendor.as_bytes());
    tags.extend_from_slice(&0u32.to_le_bytes()); // no comments: nothing about the clip
    tags
}

/// Writes `pcm` (mono, 16 kHz) to `path`. The file appears under its name only once it is
/// whole: it is written beside it as `.part` and renamed.
pub fn write(path: &Path, pcm: &[f32]) -> Result<()> {
    let part = path.with_extension("opus.part");
    let result = write_to(&part, pcm).and_then(|()| std::fs::rename(&part, path).at(path));
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result
}

fn write_to(path: &Path, pcm: &[f32]) -> Result<()> {
    let mut encoder = Encoder::new()?;
    let lookahead = encoder.lookahead()?;
    let pre_skip = lookahead as u64 * GRANULE_PER_SAMPLE;

    let file = crate::paths::create_private(path).at(path)?;
    let mut writer = PacketWriter::new(BufWriter::new(file));
    // Any number will do for a file with one stream; this one differs from clip to clip.
    let serial = (crate::now_ms() as u32) ^ (pcm.len() as u32).rotate_left(16);
    let io = |err: std::io::Error| Error::Io { context: path.display().to_string(), source: err };

    writer.write_packet(id_header(pre_skip as u16), serial, PacketWriteEndInfo::EndPage, 0).map_err(io)?;
    writer.write_packet(comment_header(), serial, PacketWriteEndInfo::EndPage, 0).map_err(io)?;

    // The decoder drops the first `lookahead` samples it produces, so that many more must be
    // encoded after the last real one for it to reach the end.
    let total = pcm.len() + lookahead;
    let frames = total.div_ceil(FRAME).max(1);
    let end_granule = pre_skip + pcm.len() as u64 * GRANULE_PER_SAMPLE;

    let mut frame = [0.0f32; FRAME];
    let mut packet = [0u8; MAX_PACKET];
    for index in 0..frames {
        let from = index * FRAME;
        frame.fill(0.0);
        if from < pcm.len() {
            let n = (pcm.len() - from).min(FRAME);
            frame[..n].copy_from_slice(&pcm[from..from + n]);
        }
        let len = encoder.encode(&frame, &mut packet)?;
        let last = index + 1 == frames;
        // The last page's position is where the clip really ends, short of the padding.
        let granule = if last { end_granule } else { (index as u64 + 1) * FRAME as u64 * GRANULE_PER_SAMPLE };
        let end = if last {
            PacketWriteEndInfo::EndStream
        } else if (index + 1) % PACKETS_PER_PAGE == 0 {
            PacketWriteEndInfo::EndPage
        } else {
            PacketWriteEndInfo::NormalPacket
        };
        writer.write_packet(packet[..len].to_vec(), serial, end, granule).map_err(io)?;
    }
    let mut inner = writer.into_inner();
    inner.flush().at(path)?;
    inner.get_ref().sync_all().at(path)
}

/// Reads a clip written by [`write`] back to mono 16 kHz samples.
pub fn read(path: &Path) -> Result<Vec<f32>> {
    let bad = |what: &str| Error::Audio(format!("{}: {what}", path.display()));
    let file = File::open(path).at(path)?;
    let mut reader = ogg::PacketReader::new(BufReader::new(file));
    let mut next = || reader.read_packet().map_err(|err| Error::Audio(format!("{}: {err}", path.display())));

    let head = next()?.ok_or_else(|| bad("empty"))?;
    if head.data.len() < 19 || &head.data[..8] != b"OpusHead" || head.data[9] != 1 {
        return Err(bad("not a mono Opus clip"));
    }
    let pre_skip = u64::from(u16::from_le_bytes([head.data[10], head.data[11]]));
    let tags = next()?.ok_or_else(|| bad("no comment header"))?;
    if !tags.data.starts_with(b"OpusTags") {
        return Err(bad("no comment header"));
    }

    let mut decoder = Decoder::new()?;
    let mut pcm = Vec::new();
    // 120 ms, the longest an Opus packet can be.
    let mut buf = vec![0.0f32; FRAME * 6];
    let mut end_granule = 0u64;
    while let Some(packet) = next()? {
        let n = decoder.decode(&packet.data, &mut buf)?;
        pcm.extend_from_slice(&buf[..n]);
        end_granule = packet.absgp_page();
    }

    let skip = ((pre_skip / GRANULE_PER_SAMPLE) as usize).min(pcm.len());
    pcm.drain(..skip);
    let len = (end_granule.saturating_sub(pre_skip) / GRANULE_PER_SAMPLE) as usize;
    pcm.truncate(len);
    Ok(pcm)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Something voice-like: a buzz with overtones, in syllables. Its pitch rises all the
    /// way (120 Hz and 40 Hz more each second), so no shift in time makes it match itself.
    fn tone(samples: usize) -> Vec<f32> {
        (0..samples)
            .map(|i| {
                let t = i as f32 / CLIP_RATE as f32;
                let phase = 2.0 * std::f32::consts::PI * (120.0 * t + 20.0 * t * t);
                let buzz: f32 = (1..=12).map(|k| (phase * k as f32).sin() / k as f32).sum();
                let syllable = 0.5 + 0.5 * (2.0 * std::f32::consts::PI * 3.0 * t).sin();
                0.15 * syllable * buzz
            })
            .collect()
    }

    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
    }

    /// How alike `a` is to `b` moved `lag` samples later: 1 for the same sound.
    fn likeness(a: &[f32], b: &[f32], lag: isize) -> f32 {
        let range = 1_000..a.len() - 1_000;
        let (mut ab, mut aa, mut bb) = (0.0f32, 0.0f32, 0.0f32);
        for i in range {
            let (x, y) = (a[i], b[(i as isize + lag) as usize]);
            ab += x * y;
            aa += x * x;
            bb += y * y;
        }
        ab / (aa.sqrt() * bb.sqrt())
    }

    #[test]
    fn a_clip_reads_back_with_its_length_and_its_sound_in_place() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("clip.opus");
        // Not a whole number of frames, and more than one page.
        let pcm = tone(CLIP_RATE as usize * 2 + 123);

        write(&path, &pcm).unwrap();
        let back = read(&path).unwrap();

        assert_eq!(back.len(), pcm.len());
        assert!(!dir.path().join("clip.opus.part").exists());
        // A lossy codec keeps the sound, not the samples: the level must hold, and the
        // decoded clip must be most like the original where it is. A wrong pre-skip would
        // move it by the codec's delay, a hundred samples or so; the codec's own filters
        // account for a quarter of a millisecond at most.
        assert!((rms(&pcm) - rms(&back)).abs() < 0.15 * rms(&pcm), "{} vs {}", rms(&pcm), rms(&back));
        let scores: Vec<(isize, f32)> = (-400..=400).map(|lag| (lag, likeness(&pcm, &back, lag))).collect();
        let (best, score) = scores.iter().copied().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
        assert!(best.abs() <= 4, "best match {best} samples off");
        // 0.89 measured at 32 kb/s; a decode gone wrong is near 0.
        assert!(score > 0.8, "likeness {score}");
    }

    #[test]
    fn the_file_is_ogg_opus_and_small() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("clip.opus");
        write(&path, &tone(CLIP_RATE as usize * 5)).unwrap();

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        }
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(&bytes[..4], b"OggS");
        assert_eq!(&bytes[28..36], b"OpusHead");
        // 5 s at 32 kb/s is 20 kB; raw 16-bit PCM would be 160 kB.
        assert!((8_000..30_000).contains(&bytes.len()), "{} bytes", bytes.len());
    }

    #[test]
    fn very_short_and_empty_clips_survive() {
        let dir = tempfile::tempdir().unwrap();
        for len in [0, 1, 319, 320, 321] {
            let path = dir.path().join(format!("{len}.opus"));
            write(&path, &tone(len)).unwrap();
            assert_eq!(read(&path).unwrap().len(), len);
        }
    }

    #[test]
    fn something_else_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("clip.opus");
        std::fs::write(&path, b"not an ogg file at all").unwrap();
        assert!(read(&path).is_err());
    }
}
