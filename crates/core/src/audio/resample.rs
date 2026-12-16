//! Sample-rate conversion by a polyphase windowed-sinc filter.
//!
//! Microphones run at 44.1 or 48 kHz; clips are 16 kHz. The filter stops everything from
//! the new Nyquist frequency up by 80 dB, so the sibilants above 8 kHz do not fold back
//! into the band the scorer listens to. Output is aligned with the input (the filter's
//! delay is taken out) and has `input_len * to / from` samples, rounded up.

/// Zero crossings of the sinc on each side, at the lower of the two rates. More makes the
/// transition band narrower: with 32 the passband reaches about 6.7 kHz for a 16 kHz clip.
const HALF_WIDTH: f64 = 32.0;
const STOPBAND_DB: f64 = 80.0;

pub struct Resampler {
    /// Up by `l`, down by `m`.
    l: usize,
    m: usize,
    /// Coefficients per phase.
    taps: usize,
    /// `l` rows of `taps`: row `p` holds `h[p + t*l]`.
    phases: Vec<f32>,
    /// The filter's delay, in samples at the upsampled rate.
    delay: u64,
    /// Input not yet done with, from input index `buf_start`.
    buf: Vec<f32>,
    buf_start: u64,
    total_in: u64,
    next_out: u64,
}

fn gcd(a: usize, b: usize) -> usize {
    if b == 0 { a } else { gcd(b, a % b) }
}

/// The zeroth-order modified Bessel function of the first kind (for the Kaiser window).
fn bessel_i0(x: f64) -> f64 {
    let (mut sum, mut term, mut k) = (1.0, 1.0, 1.0);
    while term > sum * 1e-12 {
        term *= (x / (2.0 * k)) * (x / (2.0 * k));
        sum += term;
        k += 1.0;
    }
    sum
}

impl Resampler {
    pub fn new(from_hz: u32, to_hz: u32) -> Self {
        assert!(from_hz > 0 && to_hz > 0, "sample rates are positive");
        let g = gcd(from_hz as usize, to_hz as usize);
        let (l, m) = (to_hz as usize / g, from_hz as usize / g);

        let ratio = (m as f64 / l as f64).max(1.0);
        let taps = ((2.0 * HALF_WIDTH * ratio).ceil() as usize).next_multiple_of(2);
        let n = taps * l;

        // Kaiser's design formulas: the window's shape for the wanted attenuation, and the
        // width of the transition band a filter of this length gets. The cutoff sits half a
        // transition below Nyquist, so the stopband begins at Nyquist.
        let beta = 0.1102 * (STOPBAND_DB - 8.7);
        let transition = (STOPBAND_DB - 7.95) / (14.36 * (n as f64 - 1.0));
        let cutoff = (0.5 / l.max(m) as f64 - transition / 2.0).max(0.0);
        // The centre is a whole sample (the filter is one coefficient short of symmetric at
        // its start, where the window is next to nothing), so the delay taken out below is
        // exact and the output lines up with the input to the sample.
        let centre = (n / 2) as f64;
        let i0_beta = bessel_i0(beta);

        let mut phases = vec![0.0f32; n];
        for p in 0..l {
            let row: Vec<f64> = (0..taps)
                .map(|t| {
                    let x = (p + t * l) as f64 - centre;
                    let sinc = if x == 0.0 {
                        2.0 * cutoff
                    } else {
                        (2.0 * std::f64::consts::PI * cutoff * x).sin() / (std::f64::consts::PI * x)
                    };
                    let r = x / centre;
                    let window = bessel_i0(beta * (1.0 - r * r).max(0.0).sqrt()) / i0_beta;
                    sinc * window
                })
                .collect();
            // Every phase passes a constant unchanged: no ripple at the output rate.
            let sum: f64 = row.iter().sum();
            for (t, value) in row.iter().enumerate() {
                phases[p * taps + t] = (value / sum) as f32;
            }
        }

        Self {
            l,
            m,
            taps,
            phases,
            delay: n as u64 / 2,
            buf: Vec::new(),
            buf_start: 0,
            total_in: 0,
            next_out: 0,
        }
    }

    /// Output sample `next_out`, reading input past its end as silence.
    fn output(&self) -> f32 {
        let c = self.next_out * self.m as u64 + self.delay;
        let (q, p) = (c / self.l as u64, (c % self.l as u64) as usize);
        let row = &self.phases[p * self.taps..(p + 1) * self.taps];
        let mut acc = 0.0f32;
        for (t, &h) in row.iter().enumerate() {
            let Some(index) = q.checked_sub(t as u64) else { break };
            if index >= self.total_in {
                continue;
            }
            acc += h * self.buf[(index - self.buf_start) as usize];
        }
        acc
    }

    /// The newest input sample output `next_out` needs.
    fn newest_needed(&self) -> u64 {
        (self.next_out * self.m as u64 + self.delay) / self.l as u64
    }

    /// Takes more input and appends what can be computed from it to `out`.
    pub fn process(&mut self, input: &[f32], out: &mut Vec<f32>) {
        if self.l == self.m {
            out.extend_from_slice(input);
            return;
        }
        self.buf.extend_from_slice(input);
        self.total_in += input.len() as u64;
        while self.newest_needed() < self.total_in {
            out.push(self.output());
            self.next_out += 1;
        }
        // Input older than the next output's first tap is done with.
        let oldest = (self.newest_needed() + 1).saturating_sub(self.taps as u64);
        let done = oldest.saturating_sub(self.buf_start).min(self.buf.len() as u64) as usize;
        if done > 0 {
            self.buf.drain(..done);
            self.buf_start += done as u64;
        }
    }

    /// Appends the samples still owed for the input so far, and starts over.
    pub fn finish(&mut self, out: &mut Vec<f32>) {
        if self.l != self.m {
            let total_out = (self.total_in * self.l as u64).div_ceil(self.m as u64);
            while self.next_out < total_out {
                out.push(self.output());
                self.next_out += 1;
            }
        }
        self.buf.clear();
        self.buf_start = 0;
        self.total_in = 0;
        self.next_out = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(hz: f64, rate: u32, seconds: f64, amplitude: f32) -> Vec<f32> {
        (0..(rate as f64 * seconds) as usize)
            .map(|i| amplitude * (2.0 * std::f64::consts::PI * hz * i as f64 / rate as f64).sin() as f32)
            .collect()
    }

    fn rms(x: &[f32]) -> f64 {
        (x.iter().map(|&v| f64::from(v) * f64::from(v)).sum::<f64>() / x.len() as f64).sqrt()
    }

    /// Resamples in chunks of uneven size, as the capture service does.
    fn resample(input: &[f32], from: u32, to: u32) -> Vec<f32> {
        let mut r = Resampler::new(from, to);
        let mut out = Vec::new();
        for chunk in input.chunks(4_801) {
            r.process(chunk, &mut out);
        }
        r.finish(&mut out);
        out
    }

    #[test]
    fn the_output_has_the_length_of_the_input_at_the_new_rate() {
        assert_eq!(resample(&vec![0.0; 48_000], 48_000, 16_000).len(), 16_000);
        assert_eq!(resample(&vec![0.0; 44_100], 44_100, 16_000).len(), 16_000);
        assert_eq!(resample(&vec![0.0; 44_101], 44_100, 16_000).len(), 16_001);
        assert_eq!(resample(&vec![0.0; 8_000], 8_000, 16_000).len(), 16_000);
        assert_eq!(resample(&vec![0.25; 1_000], 16_000, 16_000), vec![0.25; 1_000]);
    }

    #[test]
    fn a_tone_in_the_speech_band_comes_through_unchanged_and_in_place() {
        for from in [48_000, 44_100, 96_000, 24_000] {
            let out = resample(&sine(1_000.0, from, 1.0, 0.5), from, 16_000);
            let expected = sine(1_000.0, 16_000, 1.0, 0.5);
            // Away from the ends, where the filter runs into the silence around the clip.
            let worst = out[400..15_600]
                .iter()
                .zip(&expected[400..15_600])
                .map(|(a, b)| (a - b).abs())
                .fold(0.0f32, f32::max);
            assert!(worst < 2e-3, "{from} Hz: off by {worst}");
        }
    }

    #[test]
    fn a_tone_near_the_top_of_the_band_keeps_its_level() {
        let out = resample(&sine(6_000.0, 48_000, 1.0, 0.5), 48_000, 16_000);
        let level = rms(&out[400..15_600]) / (0.5 / 2f64.sqrt());
        assert!((0.97..1.03).contains(&level), "level {level}");
    }

    #[test]
    fn what_would_fold_back_is_gone() {
        // 10 kHz at 48 kHz would land on 6 kHz at 16 kHz.
        for (hz, from) in [(10_000.0, 48_000), (9_000.0, 44_100), (15_000.0, 48_000)] {
            let out = resample(&sine(hz, from, 1.0, 0.5), from, 16_000);
            let db = 20.0 * (rms(&out[400..15_600]) / (0.5 / 2f64.sqrt())).log10();
            assert!(db < -70.0, "{hz} Hz from {from}: {db:.1} dB");
        }
    }

    #[test]
    fn a_constant_stays_constant() {
        let out = resample(&vec![0.3; 44_100], 44_100, 16_000);
        for &v in &out[400..15_600] {
            assert!((v - 0.3).abs() < 1e-4, "{v}");
        }
    }

    #[test]
    fn it_can_be_used_again_after_finish() {
        let mut r = Resampler::new(48_000, 16_000);
        let mut first = Vec::new();
        r.process(&sine(440.0, 48_000, 0.5, 0.5), &mut first);
        r.finish(&mut first);
        let mut second = Vec::new();
        r.process(&sine(440.0, 48_000, 0.5, 0.5), &mut second);
        r.finish(&mut second);
        assert_eq!(first, second);
    }
}
