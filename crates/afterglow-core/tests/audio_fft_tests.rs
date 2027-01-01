use std::f64::consts::PI;

use afterglow_core::audio_fft::{
    AudioAnalysisFrame, AudioSpectrumAnalyzer, DEFAULT_FFT_SIZE, DEFAULT_SAMPLE_RATE,
    HANN_NORM_SCALE, MIN_FFT_SIZE, SPECTRUM_BAND_COUNT,
};

fn sine_wave(count: usize, freq_hz: f64, sample_rate: f64, amp: f32) -> Vec<f32> {
    (0..count)
        .map(|n| (2.0 * PI * freq_hz * n as f64 / sample_rate).sin() as f32 * amp)
        .collect()
}

#[test]
fn audio_fft_matches_swift_testmain_reference_scenario() {
    // Direct port of Tests/TestMain.swift:453-460
    let mut analyzer = AudioSpectrumAnalyzer::new(512);
    assert_eq!(analyzer.fft_size(), 512);

    let silence = analyzer.analyze(&vec![0.0; 512], DEFAULT_SAMPLE_RATE, 1.0);
    assert!(silence.is_silent);
    assert_eq!(silence.rms, 0.0);
    assert_eq!(silence.spectrum.len(), SPECTRUM_BAND_COUNT);
    assert!(silence.spectrum.iter().all(|&v| v == 0.0));
    assert!(silence.is_live_signal);
    assert_eq!(silence.updated_at, 1.0);

    let tone = sine_wave(512, 120.0, DEFAULT_SAMPLE_RATE, 0.5);
    let bass_frame = analyzer.analyze(&tone, DEFAULT_SAMPLE_RATE, 2.0);
    assert!(!bass_frame.is_silent);
    assert!(bass_frame.bass > bass_frame.high);
    assert!(bass_frame.rms > 0.1);
}

#[test]
fn audio_fft_window_matches_vdsp_hann_norm_and_enforces_size_rules() {
    assert_eq!(
        AudioSpectrumAnalyzer::default().fft_size(),
        DEFAULT_FFT_SIZE
    );
    assert_eq!(AudioSpectrumAnalyzer::new(64).fft_size(), MIN_FFT_SIZE);
    // Non-power-of-two floors down like Swift Int(log2(Double(power)))
    assert_eq!(AudioSpectrumAnalyzer::new(1000).fft_size(), 512);

    let analyzer = AudioSpectrumAnalyzer::new(256);
    let w = analyzer.window();
    assert_eq!(w.len(), 256);
    // Endpoint n = 0 is 0; midpoint n = N/2 is 2 * sqrt(2/3)
    assert!(w[0].abs() < 1e-6);
    assert!((w[128] as f64 - 2.0 * HANN_NORM_SCALE).abs() < 1e-5);
    // Periodic symmetry w[n] == w[N - n] for 1..N/2
    for n in 1..128 {
        assert!((w[n] - w[256 - n]).abs() < 1e-5);
    }
}

#[test]
fn audio_fft_separates_bass_mid_high_and_multi_frequency_signals() {
    let sample_rate = DEFAULT_SAMPLE_RATE;

    // Mid-range / vocal tone (1 kHz)
    let mut mid_analyzer = AudioSpectrumAnalyzer::new(1024);
    let mid_tone = sine_wave(1024, 1000.0, sample_rate, 0.6);
    let mid_frame = mid_analyzer.analyze(&mid_tone, sample_rate, 1.0);
    assert!(!mid_frame.is_silent);
    assert!(mid_frame.mid > mid_frame.bass);
    assert!(mid_frame.mid > mid_frame.high);
    assert!(mid_frame.vocal_presence > 0.05);

    // High-frequency tone (8 kHz)
    let mut high_analyzer = AudioSpectrumAnalyzer::new(1024);
    let high_tone = sine_wave(1024, 8000.0, sample_rate, 0.6);
    let high_frame = high_analyzer.analyze(&high_tone, sample_rate, 1.0);
    assert!(!high_frame.is_silent);
    assert!(high_frame.high > high_frame.bass);
    assert!(high_frame.high > high_frame.mid);

    // Combined bass + high signal activates both low and high bands
    let mut mix_analyzer = AudioSpectrumAnalyzer::new(1024);
    let bass = sine_wave(1024, 120.0, sample_rate, 0.4);
    let high = sine_wave(1024, 8000.0, sample_rate, 0.4);
    let mix: Vec<f32> = bass.iter().zip(high.iter()).map(|(a, b)| a + b).collect();
    let mix_frame = mix_analyzer.analyze(&mix, sample_rate, 1.0);
    // High band averages ~256 bins (4–16 kHz) vs ~4 bass bins, so single-tone high energy is smaller
    assert!(mix_frame.bass > 0.05 && mix_frame.high > 0.005);
    assert!(mix_frame.bass > mix_frame.mid && mix_frame.high > mix_frame.mid);
}

#[test]
fn audio_fft_smoothing_transients_and_silent_defaults() {
    let silent_const = AudioAnalysisFrame::silent();
    assert!(silent_const.is_silent);
    assert!(!silent_const.is_live_signal);
    assert_eq!(silent_const.updated_at, 0.0);

    let mut analyzer = AudioSpectrumAnalyzer::new(1024);
    let tone = sine_wave(1024, 440.0, DEFAULT_SAMPLE_RATE, 0.5);

    // First onset after silence creates positive spectral flux and rising smoothed RMS
    let f1 = analyzer.analyze(&tone, DEFAULT_SAMPLE_RATE, 1.0);
    let f2 = analyzer.analyze(&tone, DEFAULT_SAMPLE_RATE, 1.02);
    assert!(f1.spectral_flux > 0.0);
    assert!(f2.rms > f1.rms);
    assert!(f2.bass >= f1.bass);
    assert!(f2.mid >= f1.mid);
    // Steady-state tone has lower flux than initial onset
    assert!(f2.spectral_flux < f1.spectral_flux);
    // Beat intensity decays smoothly (0.86x) when transient drops
    assert!(f2.beat_intensity <= f1.beat_intensity + 1e-9);
}

#[test]
fn audio_fft_handles_boundaries_short_long_buffers_nan_inf_and_invalid_rate() {
    let mut analyzer = AudioSpectrumAnalyzer::new(512);

    // Empty samples and invalid sample rates return AudioAnalysisFrame::silent()
    let empty = analyzer.analyze(&[], DEFAULT_SAMPLE_RATE, 1.0);
    assert_eq!(empty, AudioAnalysisFrame::silent());
    let zero_sr = analyzer.analyze(&[0.5; 512], 0.0, 1.0);
    assert_eq!(zero_sr, AudioAnalysisFrame::silent());
    let neg_sr = analyzer.analyze(&[0.5; 512], -44_100.0, 1.0);
    assert_eq!(neg_sr, AudioAnalysisFrame::silent());
    let nan_sr = analyzer.analyze(&[0.5; 512], f64::NAN, 1.0);
    assert_eq!(nan_sr, AudioAnalysisFrame::silent());

    // Short buffer (zero-padded) and oversized buffer (truncated to fft_size) work cleanly
    let short = sine_wave(100, 120.0, DEFAULT_SAMPLE_RATE, 0.5);
    let f_short = analyzer.analyze(&short, DEFAULT_SAMPLE_RATE, 2.0);
    assert!(!f_short.is_silent && f_short.rms.is_finite());

    let long = sine_wave(2048, 1000.0, DEFAULT_SAMPLE_RATE, 0.5);
    let f_long = analyzer.analyze(&long, DEFAULT_SAMPLE_RATE, 3.0);
    assert!(!f_long.is_silent && f_long.rms.is_finite());

    // NaN / Inf samples are sanitized so output and smoothing state remain finite
    let mut dirty = vec![0.0_f32; 512];
    dirty[10] = f32::NAN;
    dirty[20] = f32::INFINITY;
    dirty[30] = f32::NEG_INFINITY;
    let f_dirty = analyzer.analyze(&dirty, DEFAULT_SAMPLE_RATE, f64::NAN);
    assert!(f_dirty.rms.is_finite());
    assert!(f_dirty.peak.is_finite());
    assert!(f_dirty.bass.is_finite());
    assert!(f_dirty.mid.is_finite());
    assert!(f_dirty.high.is_finite());
    assert!(f_dirty.updated_at == 0.0);
    assert!(f_dirty.spectrum.iter().all(|v| v.is_finite()));

    // Very low valid sample rate (<= 66.7 Hz) avoids NaN in log spectrum
    let f_low_sr = analyzer.analyze(&vec![0.3; 512], 50.0, 4.0);
    assert!(f_low_sr.spectrum.iter().all(|v| v.is_finite()));
}
