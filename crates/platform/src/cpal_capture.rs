//! [`AudioCapture`] on `cpal`: Core Audio on macOS, WASAPI on Windows, ALSA/PipeWire on Linux.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat, SizedSample};

use crate::{AudioCapture, CaptureFormat, InputDevice, PlatformError, Result};

/// Seconds of audio the ring between the audio thread and `drain` holds. The capture service
/// drains ten times a second; this is the slack for a stalled thread.
const RING_SECONDS: usize = 4;

#[derive(Default)]
pub struct CpalCapture {
    active: Option<Active>,
    /// Left over from a stopped stream, still to be drained.
    tail: Option<rtrb::Consumer<f32>>,
    error: Arc<Mutex<Option<String>>>,
    dropped: Arc<AtomicU64>,
}

struct Active {
    // Dropped first: closes the device and ends the callbacks.
    _stream: cpal::Stream,
    consumer: rtrb::Consumer<f32>,
}

impl CpalCapture {
    pub fn new() -> Self {
        Self::default()
    }
}

fn audio(err: impl std::fmt::Display) -> PlatformError {
    PlatformError::Audio(err.to_string())
}

/// The input devices, the system's default marked.
pub fn input_devices() -> Result<Vec<InputDevice>> {
    let host = cpal::default_host();
    let default_id = host
        .default_input_device()
        .and_then(|d| d.id().ok())
        .map(|id| id.to_string());
    let mut out = Vec::new();
    for device in host.input_devices().map_err(audio)? {
        let Ok(id) = device.id() else { continue };
        let id = id.to_string();
        let name = device
            .description()
            .map(|d| d.name().to_string())
            .unwrap_or_else(|_| id.clone());
        out.push(InputDevice {
            is_default: default_id.as_deref() == Some(id.as_str()),
            id,
            name,
        });
    }
    Ok(out)
}

fn build<T>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    channels: usize,
    mut producer: rtrb::Producer<f32>,
    dropped: Arc<AtomicU64>,
    error: Arc<Mutex<Option<String>>>,
) -> Result<cpal::Stream>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    device
        .build_input_stream(
            config,
            // The audio thread: no allocation, no locks. Channels are averaged to mono.
            move |data: &[T], _: &cpal::InputCallbackInfo| {
                let scale = 1.0 / channels as f32;
                let mut lost = 0u64;
                for frame in data.chunks_exact(channels) {
                    let mut sum = 0.0f32;
                    for &sample in frame {
                        sum += f32::from_sample(sample);
                    }
                    if producer.push(sum * scale).is_err() {
                        lost += 1;
                    }
                }
                if lost > 0 {
                    dropped.fetch_add(lost, Ordering::Relaxed);
                }
            },
            move |err: cpal::Error| {
                if let Ok(mut slot) = error.lock() {
                    *slot = Some(err.to_string());
                }
            },
            None,
        )
        .map_err(audio)
}

impl AudioCapture for CpalCapture {
    fn start(&mut self, device_id: Option<&str>) -> Result<CaptureFormat> {
        self.stop();
        self.tail = None;
        if let Ok(mut slot) = self.error.lock() {
            *slot = None;
        }

        let host = cpal::default_host();
        let device = match device_id {
            Some(id) => {
                let id: cpal::DeviceId = id
                    .parse()
                    .map_err(|_| PlatformError::Other(format!("not a device id: {id}")))?;
                host.device_by_id(&id)
            }
            None => host.default_input_device(),
        }
        .ok_or(PlatformError::NoInputDevice)?;

        let supported = device.default_input_config().map_err(audio)?;
        let sample_rate = supported.sample_rate();
        let channels = supported.channels() as usize;
        if channels == 0 || sample_rate == 0 {
            return Err(PlatformError::Audio("the device reports no input format".into()));
        }
        let (producer, consumer) = rtrb::RingBuffer::new(sample_rate as usize * RING_SECONDS);
        let config = supported.config();
        let (dropped, error) = (self.dropped.clone(), self.error.clone());

        let stream = match supported.sample_format() {
            SampleFormat::F32 => build::<f32>(&device, config, channels, producer, dropped, error),
            SampleFormat::I16 => build::<i16>(&device, config, channels, producer, dropped, error),
            SampleFormat::I32 => build::<i32>(&device, config, channels, producer, dropped, error),
            SampleFormat::U16 => build::<u16>(&device, config, channels, producer, dropped, error),
            SampleFormat::I8 => build::<i8>(&device, config, channels, producer, dropped, error),
            SampleFormat::U8 => build::<u8>(&device, config, channels, producer, dropped, error),
            SampleFormat::F64 => build::<f64>(&device, config, channels, producer, dropped, error),
            other => Err(PlatformError::Audio(format!("sample format {other} is not handled"))),
        }?;
        stream.play().map_err(audio)?;

        self.active = Some(Active { _stream: stream, consumer });
        Ok(CaptureFormat { sample_rate })
    }

    fn drain(&mut self, out: &mut Vec<f32>) {
        let consumer = match (&mut self.active, &mut self.tail) {
            (Some(active), _) => &mut active.consumer,
            (None, Some(tail)) => tail,
            (None, None) => return,
        };
        let available = consumer.slots();
        if available == 0 {
            return;
        }
        if let Ok(chunk) = consumer.read_chunk(available) {
            let (a, b) = chunk.as_slices();
            out.extend_from_slice(a);
            out.extend_from_slice(b);
            chunk.commit_all();
        }
    }

    fn stop(&mut self) {
        if let Some(Active { _stream, consumer }) = self.active.take() {
            drop(_stream);
            self.tail = Some(consumer);
        }
    }

    fn take_error(&mut self) -> Option<String> {
        self.error.lock().ok().and_then(|mut slot| slot.take())
    }

    fn dropped_samples(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }
}
