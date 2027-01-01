use std::f64::consts::PI;

pub const SPECTRUM_BAND_COUNT: usize = 16;
pub const MIN_FFT_SIZE: usize = 256;
pub const DEFAULT_FFT_SIZE: usize = 1024;
pub const DEFAULT_SAMPLE_RATE: f64 = 48_000.0;

/// Mirrors Apple Accelerate's `vDSP_HANN_NORM` scale factor `sqrt(2 / 3)`
/// used by `vDSP_hann_window(&window, N, vDSP_HANN_NORM)`.
pub const HANN_NORM_SCALE: f64 = 0.816_496_580_927_726;

/// Mirrors Swift `AudioAnalysisFrame` (`UniversalAudioEngine.swift:35-65`).
#[derive(Debug, Clone, PartialEq)]
pub struct AudioAnalysisFrame {
    pub rms: f64,
    pub peak: f64,
    pub bass: f64,
    pub mid: f64,
    pub high: f64,
    pub spectral_flux: f64,
    pub transient: f64,
    pub beat_intensity: f64,
    pub vocal_presence: f64,
    pub is_silent: bool,
    pub spectrum: [f64; SPECTRUM_BAND_COUNT],
    pub is_live_signal: bool,
    pub updated_at: f64,
}

impl Default for AudioAnalysisFrame {
    fn default() -> Self {
        Self::silent()
    }
}

impl AudioAnalysisFrame {
    pub const fn silent() -> Self {
        Self {
            rms: 0.0,
            peak: 0.0,
            bass: 0.0,
            mid: 0.0,
            high: 0.0,
            spectral_flux: 0.0,
            transient: 0.0,
            beat_intensity: 0.0,
            vocal_presence: 0.0,
            is_silent: true,
            spectrum: [0.0; SPECTRUM_BAND_COUNT],
            is_live_signal: false,
            updated_at: 0.0,
        }
    }
}

/// Pure, portable, zero-dependency equivalent of Swift `AudioSpectrumAnalyzer`
/// (`UniversalAudioEngine.swift:67-202`).
///
/// Algorithm parity with Apple Accelerate `vDSP`:
/// - `vDSP_hann_window(..., vDSP_HANN_NORM)`: `sqrt(2/3) * (1 - cos(2*pi*n/N))`
/// - `vDSP_fft_zrip(..., kFFTRadix2, FFT_FORWARD)`: radix-2 DIT FFT scaled by `2x`
///   relative to the standard mathematical DFT
/// - `vDSP_vsmul(1.0 / (fftSize / 4))`: combined magnitude scale `(8.0 / N) * |X_dft[k]|`
///
/// Audio capture (WASAPI / Core Audio Tap / ScreenCaptureKit) is intentionally out of scope.
pub struct AudioSpectrumAnalyzer {
    fft_size: usize,
    window: Vec<f32>,
    fft_re: Vec<f32>,
    fft_im: Vec<f32>,
    magnitudes: Vec<f32>,
    prev_magnitudes: Vec<f32>,
    smooth_rms: f64,
    smooth_bass: f64,
    smooth_mid: f64,
    smooth_high: f64,
    smooth_beat: f64,
    smooth_bands: [f64; SPECTRUM_BAND_COUNT],
    avg_flux: f64,
}

impl Default for AudioSpectrumAnalyzer {
    fn default() -> Self {
        Self::new(DEFAULT_FFT_SIZE)
    }
}

impl AudioSpectrumAnalyzer {
    /// Creates an analyzer with `fft_size` floored to a power of two `>= 256`
    /// (matching Swift's `power = max(256, fftSize); log2n = Int(log2(Double(power)))`).
    pub fn new(fft_size: usize) -> Self {
        let clamped = fft_size.max(MIN_FFT_SIZE);
        let log2n = clamped.ilog2();
        let size = 1usize << log2n;
        let half = size / 2;

        let window: Vec<f32> = (0..size)
            .map(|n| {
                let phase = 2.0 * PI * n as f64 / size as f64;
                (HANN_NORM_SCALE * (1.0 - phase.cos())) as f32
            })
            .collect();

        Self {
            fft_size: size,
            window,
            fft_re: vec![0.0; size],
            fft_im: vec![0.0; size],
            magnitudes: vec![0.0; half],
            prev_magnitudes: vec![0.0; half],
            smooth_rms: 0.0,
            smooth_bass: 0.0,
            smooth_mid: 0.0,
            smooth_high: 0.0,
            smooth_beat: 0.0,
            smooth_bands: [0.0; SPECTRUM_BAND_COUNT],
            avg_flux: 0.02,
        }
    }

    pub fn fft_size(&self) -> usize {
        self.fft_size
    }

    pub fn window(&self) -> &[f32] {
        &self.window
    }

    /// Mirrors Swift `AudioSpectrumAnalyzer.analyze(samples:sampleRate:now:)`.
    /// Non-finite input samples (`NaN`, `±Inf`) are sanitized to `0.0` so smoothing state
    /// can never be permanently poisoned.
    pub fn analyze(&mut self, samples: &[f32], sample_rate: f64, now: f64) -> AudioAnalysisFrame {
        let count = samples.len().min(self.fft_size);
        if count == 0 || !sample_rate.is_finite() || sample_rate <= 0.0 {
            return AudioAnalysisFrame::silent();
        }

        // Unwindowed RMS and peak over samples[..count]
        let mut sum_sq: f64 = 0.0;
        let mut peak_val: f32 = 0.0;
        for (i, &raw) in samples[..count].iter().enumerate() {
            let s = if raw.is_finite() { raw } else { 0.0 };
            sum_sq += (s as f64) * (s as f64);
            let abs_s = s.abs();
            if abs_s > peak_val {
                peak_val = abs_s;
            }
            self.fft_re[i] = s * self.window[i];
            self.fft_im[i] = 0.0;
        }
        for i in count..self.fft_size {
            self.fft_re[i] = 0.0;
            self.fft_im[i] = 0.0;
        }
        let rms_val = (sum_sq / count as f64).sqrt() as f32;

        // Iterative radix-2 Cooley-Tukey DIT forward FFT (matches vDSP_fft_zrip radix-2)
        radix2_fft_in_place(&mut self.fft_re, &mut self.fft_im);

        // vDSP_fft_zrip outputs 2x standard DFT, then Swift multiplies by 1 / (fftSize / 4).
        let half = self.fft_size / 2;
        let norm_scale: f32 = 2.0 * (1.0 / (self.fft_size / 4) as f32);
        self.magnitudes[0] = (self.fft_re[0].abs()) * norm_scale;
        for k in 1..half {
            let re = self.fft_re[k];
            let im = self.fft_im[k];
            self.magnitudes[k] = (re * re + im * im).sqrt() * norm_scale;
        }

        let bin_hz = sample_rate / self.fft_size as f64;
        let bass_end = ((250.0 / bin_hz) as usize).max(2).min(half - 1);
        let mid_end = ((4000.0 / bin_hz) as usize).max(bass_end + 1).min(half - 1);
        let high_end = ((16_000.0 / bin_hz) as usize)
            .max(mid_end + 1)
            .min(half - 1);
        let vocal_start = ((300.0 / bin_hz) as usize).max(1).min(half - 2);
        let vocal_end = ((3400.0 / bin_hz) as usize)
            .max(vocal_start + 1)
            .min(half - 1);

        let raw_bass = band_energy(&self.magnitudes, 1, bass_end);
        let raw_mid = band_energy(&self.magnitudes, bass_end + 1, mid_end);
        let raw_high = band_energy(&self.magnitudes, mid_end + 1, high_end);
        let vocal = band_energy(&self.magnitudes, vocal_start, vocal_end);

        // Positive spectral flux across bins 1..<high_end
        let mut flux_sum: f64 = 0.0;
        for i in 1..high_end {
            let diff = (self.magnitudes[i] - self.prev_magnitudes[i]) as f64;
            if diff > 0.0 {
                flux_sum += diff;
            }
            self.prev_magnitudes[i] = self.magnitudes[i];
        }
        let flux = (flux_sum / high_end.max(1) as f64 * 8.0).min(1.0);
        self.avg_flux = self.avg_flux * 0.92 + flux * 0.08;
        let transient = ((flux - self.avg_flux * 1.35) * 3.0).clamp(0.0, 1.0);

        let clamped_rms = (rms_val as f64 * 3.5).min(1.0);
        let clamped_peak = (peak_val as f64).min(1.0);
        let is_silent = clamped_rms < 0.012 && clamped_peak < 0.015;

        self.smooth_rms = self.smooth_rms * 0.72 + clamped_rms * 0.28;
        self.smooth_bass = self.smooth_bass * 0.65 + raw_bass * 0.35;
        self.smooth_mid = self.smooth_mid * 0.70 + raw_mid * 0.30;
        self.smooth_high = self.smooth_high * 0.68 + raw_high * 0.32;
        self.smooth_beat = transient.max(self.smooth_beat * 0.86);

        let mut bands = [0.0; SPECTRUM_BAND_COUNT];
        let log_min = 30.0_f64.log10();
        let max_freq = 16_000.0_f64.min(sample_rate * 0.45);
        if max_freq > 30.0 {
            let log_max = max_freq.log10();
            for (b, slot) in bands.iter_mut().enumerate() {
                let f0 = 10.0_f64
                    .powf(log_min + (log_max - log_min) * (b as f64 / SPECTRUM_BAND_COUNT as f64));
                let f1 = 10.0_f64.powf(
                    log_min + (log_max - log_min) * ((b + 1) as f64 / SPECTRUM_BAND_COUNT as f64),
                );
                let i0 = ((f0 / bin_hz) as usize).max(1).min(half - 2);
                let i1 = ((f1 / bin_hz) as usize).max(i0).min(half - 1);
                let val = band_energy(&self.magnitudes, i0, i1);
                self.smooth_bands[b] = self.smooth_bands[b] * 0.65 + val * 0.35;
                *slot = self.smooth_bands[b];
            }
        } else {
            for b in 0..SPECTRUM_BAND_COUNT {
                self.smooth_bands[b] *= 0.65;
                bands[b] = self.smooth_bands[b];
            }
        }

        AudioAnalysisFrame {
            rms: if is_silent { 0.0 } else { self.smooth_rms },
            peak: if is_silent { 0.0 } else { clamped_peak },
            bass: if is_silent { 0.0 } else { self.smooth_bass },
            mid: if is_silent { 0.0 } else { self.smooth_mid },
            high: if is_silent { 0.0 } else { self.smooth_high },
            spectral_flux: if is_silent { 0.0 } else { flux },
            transient: if is_silent { 0.0 } else { transient },
            beat_intensity: if is_silent { 0.0 } else { self.smooth_beat },
            vocal_presence: if is_silent { 0.0 } else { vocal },
            is_silent,
            spectrum: if is_silent {
                [0.0; SPECTRUM_BAND_COUNT]
            } else {
                bands
            },
            is_live_signal: true,
            updated_at: if now.is_finite() { now } else { 0.0 },
        }
    }
}

/// Exact Swift `bandEnergy`: returns `0.0` when `end <= start` (note strict `>` check).
fn band_energy(magnitudes: &[f32], start: usize, end: usize) -> f64 {
    if end <= start || end >= magnitudes.len() {
        return 0.0;
    }
    let mut sum: f32 = 0.0;
    for &m in &magnitudes[start..=end] {
        sum += m;
    }
    let avg = sum as f64 / (end - start + 1) as f64;
    (avg * 3.2).clamp(0.0, 1.0)
}

/// In-place iterative Cooley-Tukey radix-2 DIT forward complex FFT.
/// Requires `re.len() == im.len()` to be a power of two.
fn radix2_fft_in_place(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    debug_assert_eq!(n, im.len());
    debug_assert!(n.is_power_of_two());

    // Bit-reversal permutation
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while (j & bit) != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }

    // Butterfly stages
    let mut len = 2usize;
    while len <= n {
        let half_len = len / 2;
        let angle_step = -2.0 * PI / len as f64;
        for start in (0..n).step_by(len) {
            for k in 0..half_len {
                let angle = angle_step * k as f64;
                let wr = angle.cos() as f32;
                let wi = angle.sin() as f32;
                let idx_a = start + k;
                let idx_b = idx_a + half_len;
                let tr = wr * re[idx_b] - wi * im[idx_b];
                let ti = wr * im[idx_b] + wi * re[idx_b];
                re[idx_b] = re[idx_a] - tr;
                im[idx_b] = im[idx_a] - ti;
                re[idx_a] += tr;
                im[idx_a] += ti;
            }
        }
        len <<= 1;
    }
}
