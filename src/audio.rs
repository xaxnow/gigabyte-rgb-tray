use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::SampleFormat;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// Captures Windows system audio via WASAPI loopback and exposes
/// smoothed Bass (<180 Hz), Mid (180-2200 Hz), and High (>2200 Hz) energy in [0.0, 1.0].
pub struct AudioMonitor {
    bass: Arc<AtomicU32>,
    mid: Arc<AtomicU32>,
    high: Arc<AtomicU32>,
    running: Arc<AtomicBool>,
    _handle: Option<JoinHandle<()>>,
}

impl AudioMonitor {
    pub fn start() -> Self {
        let bass = Arc::new(AtomicU32::new(0.0f32.to_bits()));
        let mid = Arc::new(AtomicU32::new(0.0f32.to_bits()));
        let high = Arc::new(AtomicU32::new(0.0f32.to_bits()));
        let running = Arc::new(AtomicBool::new(true));

        let bass_clone = Arc::clone(&bass);
        let mid_clone = Arc::clone(&mid);
        let high_clone = Arc::clone(&high);
        let running_clone = Arc::clone(&running);

        let handle = thread::spawn(move || {
            run_loopback(bass_clone, mid_clone, high_clone, running_clone);
        });

        Self {
            bass,
            mid,
            high,
            running,
            _handle: Some(handle),
        }
    }

    /// Returns `(bass, mid, high)` energy each in `[0.0, 1.0]`.
    pub fn current_bands(&self) -> (f32, f32, f32) {
        let b = f32::from_bits(self.bass.load(Ordering::Relaxed)).clamp(0.0, 1.0);
        let m = f32::from_bits(self.mid.load(Ordering::Relaxed)).clamp(0.0, 1.0);
        let h = f32::from_bits(self.high.load(Ordering::Relaxed)).clamp(0.0, 1.0);
        (b, m, h)
    }
}

impl Drop for AudioMonitor {
    fn drop(&mut self) {
        self.running.store(false, Ordering::Relaxed);
    }
}

fn run_loopback(
    bass_out: Arc<AtomicU32>,
    mid_out: Arc<AtomicU32>,
    high_out: Arc<AtomicU32>,
    running: Arc<AtomicBool>,
) {
    let host = cpal::default_host();
    let Some(device) = host.default_output_device() else {
        eprintln!("[Audio] No default output device found for WASAPI loopback.");
        return;
    };

    let Ok(config) = device.default_output_config() else {
        eprintln!("[Audio] Failed to query default output config.");
        return;
    };

    let sample_format = config.sample_format();
    let channels = config.channels().max(1) as usize;
    let sample_rate = config.sample_rate().0.max(8000) as f32;
    let stream_config: cpal::StreamConfig = config.into();

    // Two 1st-order RC low-pass filters:
    // - 180 Hz: Bass (<180 Hz)
    // - 2200 Hz: Mid (180..2200 Hz) and High (>2200 Hz)
    let rc_low = 2.0 * std::f32::consts::PI * 180.0 / sample_rate;
    let alpha_low = rc_low / (1.0 + rc_low);

    let rc_mid = 2.0 * std::f32::consts::PI * 2200.0 / sample_rate;
    let alpha_mid = rc_mid / (1.0 + rc_mid);

    let lp_low_state = Arc::new(AtomicU32::new(0.0f32.to_bits()));
    let lp_mid_state = Arc::new(AtomicU32::new(0.0f32.to_bits()));
    let peak_ref = Arc::new(AtomicU32::new(0.015f32.to_bits()));
    let smooth_bass = Arc::new(AtomicU32::new(0.0f32.to_bits()));
    let smooth_mid = Arc::new(AtomicU32::new(0.0f32.to_bits()));
    let smooth_high = Arc::new(AtomicU32::new(0.0f32.to_bits()));

    let process_mono = move |mono_iter: &mut dyn Iterator<Item = f32>| {
        let mut lp_low = f32::from_bits(lp_low_state.load(Ordering::Relaxed));
        let mut lp_mid = f32::from_bits(lp_mid_state.load(Ordering::Relaxed));
        let mut sum_bass_sq = 0.0f32;
        let mut sum_mid_sq = 0.0f32;
        let mut sum_high_sq = 0.0f32;
        let mut sum_total_sq = 0.0f32;
        let mut count = 0usize;

        for s in mono_iter {
            lp_low += alpha_low * (s - lp_low);
            lp_mid += alpha_mid * (s - lp_mid);

            let bass = lp_low;
            let mid = lp_mid - lp_low;
            let high = s - lp_mid;

            sum_bass_sq += bass * bass;
            sum_mid_sq += mid * mid;
            sum_high_sq += high * high;
            sum_total_sq += s * s;
            count += 1;
        }

        if count == 0 {
            return;
        }
        lp_low_state.store(lp_low.to_bits(), Ordering::Relaxed);
        lp_mid_state.store(lp_mid.to_bits(), Ordering::Relaxed);

        let inv_n = 1.0 / count as f32;
        let bass_rms = (sum_bass_sq * inv_n).sqrt();
        let mid_rms = (sum_mid_sq * inv_n).sqrt();
        let high_rms = (sum_high_sq * inv_n).sqrt();
        let total_rms = (sum_total_sq * inv_n).sqrt();

        // Very slow-adapting reference peak (~1% per sec) so quiet verses stay dim and drops pop bright
        let mut peak = f32::from_bits(peak_ref.load(Ordering::Relaxed));
        peak = (peak * 0.9999).max(total_rms).max(0.015);
        peak_ref.store(peak.to_bits(), Ordering::Relaxed);

        // Normalize each band against the reference peak
        let gate = 0.0005;
        let bass_norm = ((bass_rms - gate).max(0.0) / (peak * 0.95)).clamp(0.0, 1.0);
        let mid_norm = ((mid_rms - gate).max(0.0) / (peak * 0.85)).clamp(0.0, 1.0);
        let high_norm = ((high_rms - gate * 0.5).max(0.0) / (peak * 0.55)).clamp(0.0, 1.0);

        let prev_b = f32::from_bits(smooth_bass.load(Ordering::Relaxed));
        let prev_m = f32::from_bits(smooth_mid.load(Ordering::Relaxed));
        let prev_h = f32::from_bits(smooth_high.load(Ordering::Relaxed));

        let next_b = prev_b + (if bass_norm > prev_b { 0.65 } else { 0.20 }) * (bass_norm - prev_b);
        let next_m = prev_m + (if mid_norm > prev_m { 0.55 } else { 0.20 }) * (mid_norm - prev_m);
        let next_h = prev_h + (if high_norm > prev_h { 0.60 } else { 0.22 }) * (high_norm - prev_h);

        smooth_bass.store(next_b.to_bits(), Ordering::Relaxed);
        smooth_mid.store(next_m.to_bits(), Ordering::Relaxed);
        smooth_high.store(next_h.to_bits(), Ordering::Relaxed);

        bass_out.store(next_b.to_bits(), Ordering::Relaxed);
        mid_out.store(next_m.to_bits(), Ordering::Relaxed);
        high_out.store(next_h.to_bits(), Ordering::Relaxed);
    };

    let err_fn = |err| eprintln!("[Audio] Loopback stream error: {err}");

    let stream = match sample_format {
        SampleFormat::F32 => {
            let proc_fn = process_mono;
            device.build_input_stream(
                &stream_config,
                move |data: &[f32], _| {
                    let mut iter = data.chunks_exact(channels).map(|ch| ch[0]);
                    proc_fn(&mut iter);
                },
                err_fn,
                None,
            )
        }
        SampleFormat::I16 => {
            let proc_fn = process_mono;
            device.build_input_stream(
                &stream_config,
                move |data: &[i16], _| {
                    let mut iter = data
                        .chunks_exact(channels)
                        .map(|ch| ch[0] as f32 / i16::MAX as f32);
                    proc_fn(&mut iter);
                },
                err_fn,
                None,
            )
        }
        SampleFormat::U16 => {
            let proc_fn = process_mono;
            device.build_input_stream(
                &stream_config,
                move |data: &[u16], _| {
                    let mut iter = data
                        .chunks_exact(channels)
                        .map(|ch| (ch[0] as f32 / u16::MAX as f32) * 2.0 - 1.0);
                    proc_fn(&mut iter);
                },
                err_fn,
                None,
            )
        }
        _ => {
            eprintln!("[Audio] Unsupported sample format: {:?}", sample_format);
            return;
        }
    };

    let Ok(stream) = stream else {
        eprintln!("[Audio] Could not open WASAPI loopback stream.");
        return;
    };

    if stream.play().is_err() {
        eprintln!("[Audio] Could not start WASAPI loopback stream.");
        return;
    }

    while running.load(Ordering::Relaxed) {
        thread::sleep(Duration::from_millis(100));
    }
}
