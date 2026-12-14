//! Real-time WASAPI loopback audio capture and FFT spectrum analyzer.

use std::f32::consts::PI;
use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use windows::Win32::Media::Audio::{
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK,
    IAudioCaptureClient, IAudioClient, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator,
    WAVEFORMATEX, WAVEFORMATEXTENSIBLE, eConsole, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree};
use windows_core::GUID;

use super::com::{ComGuard, pwstr_to_string_and_free};
use crate::types::{VISUALIZER_BAND_COUNT, VisualizerSnapshot};

const FFT_SIZE: usize = 2048;
const ACTIVE_FRAME_MS: u64 = 33;
const IDLE_POLL_MS: u64 = 50;
const DEVICE_CHECK_INTERVAL: Duration = Duration::from_millis(1200);

const WAVE_FORMAT_PCM_TAG: u16 = 0x0001;
const WAVE_FORMAT_IEEE_FLOAT_TAG: u16 = 0x0003;
const WAVE_FORMAT_EXTENSIBLE_TAG: u16 = 0xFFFE;

const KSDATAFORMAT_SUBTYPE_PCM: GUID = GUID::from_u128(0x00000001_0000_0010_8000_00aa00389b71);
const KSDATAFORMAT_SUBTYPE_IEEE_FLOAT: GUID =
    GUID::from_u128(0x00000003_0000_0010_8000_00aa00389b71);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct AudioSampleFormat {
    sample_rate: u32,
    channels: u16,
    bits_per_sample: u16,
    is_float: bool,
}

#[derive(Debug, Clone, Copy)]
struct Complex {
    re: f32,
    im: f32,
}

impl Complex {
    const ZERO: Self = Self { re: 0.0, im: 0.0 };

    #[inline]
    fn norm(self) -> f32 {
        self.re.hypot(self.im)
    }
}

/// Pure-Rust iterative Cooley-Tukey radix-2 FFT. `buf.len()` must be a power of two.
fn fft_in_place(buf: &mut [Complex]) {
    let n = buf.len();
    debug_assert!(n.is_power_of_two());
    if n <= 1 {
        return;
    }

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
            buf.swap(i, j);
        }
    }

    let mut len = 2usize;
    while len <= n {
        let half = len >> 1;
        let angle_step = -2.0 * PI / (len as f32);
        let w_len_re = angle_step.cos();
        let w_len_im = angle_step.sin();

        let mut start = 0usize;
        while start < n {
            let mut w_re = 1.0_f32;
            let mut w_im = 0.0_f32;

            for k in 0..half {
                let even = buf[start + k];
                let odd = buf[start + k + half];
                let t_re = odd.re * w_re - odd.im * w_im;
                let t_im = odd.re * w_im + odd.im * w_re;

                buf[start + k] = Complex {
                    re: even.re + t_re,
                    im: even.im + t_im,
                };
                buf[start + k + half] = Complex {
                    re: even.re - t_re,
                    im: even.im - t_im,
                };

                let next_w_re = w_re * w_len_re - w_im * w_len_im;
                w_im = w_re * w_len_im + w_im * w_len_re;
                w_re = next_w_re;
            }
            start += len;
        }
        len <<= 1;
    }
}

/// Real-time ring-buffer FFT analyzer with logarithmic bands, pink-tilt normalization, and peak caps.
pub struct SpectrumAnalyzer {
    ring: Vec<f32>,
    ring_pos: usize,
    hann: Vec<f32>,
    fft_buf: Vec<Complex>,
    mags: Vec<f32>,
    bands: [f32; VISUALIZER_BAND_COUNT],
    peaks: [f32; VISUALIZER_BAND_COUNT],
    peak_hold: [u8; VISUALIZER_BAND_COUNT],
    had_signal: bool,
}

impl SpectrumAnalyzer {
    pub fn new() -> Self {
        let hann: Vec<f32> = (0..FFT_SIZE)
            .map(|i| 0.5 * (1.0 - ((2.0 * PI * i as f32) / ((FFT_SIZE - 1) as f32)).cos()))
            .collect();
        Self {
            ring: vec![0.0; FFT_SIZE],
            ring_pos: 0,
            hann,
            fft_buf: vec![Complex::ZERO; FFT_SIZE],
            mags: vec![0.0; FFT_SIZE / 2],
            bands: [0.0; VISUALIZER_BAND_COUNT],
            peaks: [0.0; VISUALIZER_BAND_COUNT],
            peak_hold: [0; VISUALIZER_BAND_COUNT],
            had_signal: false,
        }
    }

    pub fn push_samples(&mut self, samples: &[f32]) {
        let mut peak_abs = 0.0_f32;
        for &s in samples {
            let clean = if s.is_finite() {
                s.clamp(-1.0, 1.0)
            } else {
                0.0
            };
            peak_abs = peak_abs.max(clean.abs());
            self.ring[self.ring_pos] = clean;
            self.ring_pos = (self.ring_pos + 1) % FFT_SIZE;
        }
        if peak_abs > 1e-4 {
            self.had_signal = true;
        }
    }

    pub fn push_silence(&mut self, frames: usize) {
        let count = frames.min(FFT_SIZE);
        for _ in 0..count {
            self.ring[self.ring_pos] = 0.0;
            self.ring_pos = (self.ring_pos + 1) % FFT_SIZE;
        }
    }

    pub fn is_resting(&self) -> bool {
        !self.had_signal
            && self.bands.iter().all(|&b| b < 0.002)
            && self.peaks.iter().all(|&p| p < 0.002)
    }

    pub fn step(&mut self, sample_rate: u32) -> VisualizerSnapshot {
        let sr = sample_rate.max(8_000) as f32;

        // Gather windowed chronological samples from circular buffer
        let mut max_in = 0.0_f32;
        for i in 0..FFT_SIZE {
            let idx = (self.ring_pos + i) % FFT_SIZE;
            let sample = self.ring[idx];
            max_in = max_in.max(sample.abs());
            self.fft_buf[i] = Complex {
                re: sample * self.hann[i],
                im: 0.0,
            };
        }

        let input_active = max_in > 1e-4;
        self.had_signal = input_active;

        let mut target_bands = [0.0_f32; VISUALIZER_BAND_COUNT];
        if input_active {
            fft_in_place(&mut self.fft_buf);

            // Window coherent gain is 0.5; double-sided -> multiply positive bins by 2 / (N * 0.5)
            let norm = 4.0 / (FFT_SIZE as f32);
            for (k, mag) in self.mags.iter_mut().enumerate() {
                *mag = self.fft_buf[k].norm() * norm;
            }
            self.mags[0] = 0.0; // Exclude DC bin

            let f_min = 32.0_f32;
            let f_max = 15_000.0_f32.min(sr * 0.45).max(f_min + 100.0);
            let ratio = f_max / f_min;
            let hz_per_bin = sr / (FFT_SIZE as f32);

            for (i, target) in target_bands.iter_mut().enumerate() {
                let frac0 = (i as f32) / (VISUALIZER_BAND_COUNT as f32);
                let frac1 = ((i + 1) as f32) / (VISUALIZER_BAND_COUNT as f32);
                let f_lo = f_min * ratio.powf(frac0);
                let f_hi = f_min * ratio.powf(frac1);

                let bin_lo = (f_lo / hz_per_bin).max(1.0);
                let bin_hi = (f_hi / hz_per_bin).min((self.mags.len() - 1) as f32);

                let mag = if bin_hi - bin_lo < 1.0 {
                    // Linearly interpolate between adjacent FFT bins for narrow low-frequency bands
                    let mid = 0.5 * (bin_lo + bin_hi);
                    let k0 = (mid.floor() as usize).min(self.mags.len() - 1);
                    let k1 = (k0 + 1).min(self.mags.len() - 1);
                    let t = mid - (k0 as f32);
                    self.mags[k0] * (1.0 - t) + self.mags[k1] * t
                } else {
                    let k_start = (bin_lo.floor() as usize).clamp(1, self.mags.len() - 1);
                    let k_end = (bin_hi.ceil() as usize).clamp(k_start, self.mags.len() - 1);
                    let mut sum_sq = 0.0_f32;
                    let mut count = 0usize;
                    for k in k_start..=k_end {
                        sum_sq += self.mags[k] * self.mags[k];
                        count += 1;
                    }
                    (sum_sq / (count.max(1) as f32)).sqrt()
                };

                // Compensate natural spectral roll-off so highs stay expressive alongside bass
                let tilt_db = 14.0 * frac0;
                let db = 20.0 * mag.max(1e-7).log10() + tilt_db;
                let normalized = ((db + 54.0) / 46.0).clamp(0.0, 1.0).powf(0.85);
                *target = normalized;
            }
        }

        let mut smoothed_targets = target_bands;
        if input_active {
            for (i, &center) in target_bands.iter().enumerate() {
                let left = if i > 0 { target_bands[i - 1] } else { center };
                let right = if i + 1 < VISUALIZER_BAND_COUNT {
                    target_bands[i + 1]
                } else {
                    center
                };
                smoothed_targets[i] = left * 0.20 + center * 0.60 + right * 0.20;
            }
        }

        let mut any_visible = false;
        for (i, &target) in smoothed_targets.iter().enumerate() {
            let rate = if target > self.bands[i] { 0.38 } else { 0.18 };
            let current = self.bands[i] + (target - self.bands[i]) * rate;
            self.bands[i] = if current < 0.002 { 0.0 } else { current };

            if self.bands[i] >= self.peaks[i] {
                self.peaks[i] = self.bands[i];
                self.peak_hold[i] = 6;
            } else if self.peak_hold[i] > 0 {
                self.peak_hold[i] -= 1;
            } else {
                let next_peak = (self.peaks[i] - 0.032).max(self.bands[i]);
                self.peaks[i] = if next_peak < 0.002 { 0.0 } else { next_peak };
            }

            if self.bands[i] > 0.0 || self.peaks[i] > 0.0 {
                any_visible = true;
            }
        }

        VisualizerSnapshot {
            bands: self.bands,
            peaks: self.peaks,
            active: any_visible,
        }
    }
}

impl Default for SpectrumAnalyzer {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for SpectrumAnalyzer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SpectrumAnalyzer")
            .field("had_signal", &self.had_signal)
            .finish_non_exhaustive()
    }
}

fn default_render_endpoint_and_id(enumerator: &IMMDeviceEnumerator) -> Option<(IMMDevice, String)> {
    // SAFETY: `enumerator` is an active `IMMDeviceEnumerator` on the MTA capture thread,
    // and `GetId()` allocates a COM `PWSTR` freed via `pwstr_to_string_and_free`.
    unsafe {
        let dev = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
        let pwstr = dev.GetId().ok()?;
        let id = pwstr_to_string_and_free(pwstr);
        if id.is_empty() { None } else { Some((dev, id)) }
    }
}

fn current_default_render_id(enumerator: &IMMDeviceEnumerator) -> Option<String> {
    default_render_endpoint_and_id(enumerator).map(|(_, id)| id)
}

/// Parses a COM/WASAPI `WAVEFORMATEX` (or `WAVEFORMATEXTENSIBLE`) pointer into validated sample layout.
///
/// # Safety
///
/// `fmt_ptr` must be null or point to a valid `WAVEFORMATEX` allocation (such as from
/// `IAudioClient::GetMixFormat`). When `wFormatTag == WAVE_FORMAT_EXTENSIBLE_TAG` and
/// `cbSize >= 22`, `fmt_ptr` must point to a full `WAVEFORMATEXTENSIBLE`.
unsafe fn parse_wave_format(fmt_ptr: *const WAVEFORMATEX) -> Option<AudioSampleFormat> {
    if fmt_ptr.is_null() {
        return None;
    }
    // SAFETY: Caller guarantees `fmt_ptr` points to a readable `WAVEFORMATEX` header.
    let wfx = unsafe { std::ptr::read_unaligned(fmt_ptr) };
    let channels = wfx.nChannels;
    let bits_per_sample = wfx.wBitsPerSample;
    if channels == 0 || bits_per_sample == 0 || bits_per_sample % 8 != 0 {
        return None;
    }
    let expected_align = channels.checked_mul(bits_per_sample / 8)?;
    if wfx.nBlockAlign != expected_align {
        return None;
    }

    let sample_rate = wfx.nSamplesPerSec.max(8_000);
    let format_tag = wfx.wFormatTag;
    let cb_size = wfx.cbSize;

    let is_float = match format_tag {
        WAVE_FORMAT_IEEE_FLOAT_TAG => true,
        WAVE_FORMAT_PCM_TAG => false,
        WAVE_FORMAT_EXTENSIBLE_TAG if usize::from(cb_size) >= 22 => {
            // SAFETY: Caller guarantees full `WAVEFORMATEXTENSIBLE` when `cbSize >= 22`.
            let ext = unsafe { std::ptr::read_unaligned(fmt_ptr.cast::<WAVEFORMATEXTENSIBLE>()) };
            let sub = ext.SubFormat;
            if sub == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT {
                true
            } else if sub == KSDATAFORMAT_SUBTYPE_PCM {
                false
            } else {
                return None;
            }
        }
        _ => return None,
    };

    Some(AudioSampleFormat {
        sample_rate,
        channels,
        bits_per_sample,
        is_float,
    })
}

fn decode_interleaved_to_mono(
    bytes: &[u8],
    frames: usize,
    fmt: AudioSampleFormat,
    out: &mut Vec<f32>,
) {
    out.clear();
    let ch = fmt.channels as usize;
    let bps = (fmt.bits_per_sample / 8) as usize;
    if ch == 0 || bps == 0 {
        return;
    }

    let frame_stride = ch * bps;
    let available_frames = frames.min(bytes.len() / frame_stride);
    let inv_ch = 1.0 / (ch as f32);
    out.reserve(available_frames);

    for f in 0..available_frames {
        let frame_off = f * frame_stride;
        let mut sum = 0.0_f32;
        for c in 0..ch {
            let s_off = frame_off + c * bps;
            let sample = match (fmt.is_float, fmt.bits_per_sample) {
                (true, 32) => f32::from_le_bytes([
                    bytes[s_off],
                    bytes[s_off + 1],
                    bytes[s_off + 2],
                    bytes[s_off + 3],
                ]),
                (false, 16) => {
                    let v = i16::from_le_bytes([bytes[s_off], bytes[s_off + 1]]);
                    f32::from(v) / 32_768.0
                }
                (false, 24) => {
                    let b0 = i32::from(bytes[s_off]);
                    let b1 = i32::from(bytes[s_off + 1]);
                    let b2 = i32::from(bytes[s_off + 2] as i8);
                    let v = b0 | (b1 << 8) | (b2 << 16);
                    (v as f32) / 8_388_608.0
                }
                (false, 32) => {
                    let v = i32::from_le_bytes([
                        bytes[s_off],
                        bytes[s_off + 1],
                        bytes[s_off + 2],
                        bytes[s_off + 3],
                    ]);
                    (v as f32) / 2_147_483_648.0
                }
                _ => 0.0,
            };
            sum += sample;
        }
        out.push(sum * inv_ch);
    }
}

struct LoopbackStream {
    // Drop the child capture service before stopping/releasing `audio_client`.
    capture_client: IAudioCaptureClient,
    audio_client: IAudioClient,
    format: AudioSampleFormat,
    device_id: String,
}

impl Drop for LoopbackStream {
    fn drop(&mut self) {
        // SAFETY: `audio_client` is still valid until field drop runs after `drop()`.
        unsafe {
            let _ = self.audio_client.Stop();
        }
    }
}

fn open_loopback_stream(enumerator: &IMMDeviceEnumerator) -> Option<LoopbackStream> {
    let (device, device_id) = default_render_endpoint_and_id(enumerator)?;
    // SAFETY: `device` is active on this MTA thread; `fmt_ptr` returned by `GetMixFormat`
    // is checked for validity and freed unconditionally with `CoTaskMemFree` before `?`.
    unsafe {
        let audio_client: IAudioClient = device.Activate(CLSCTX_ALL, None).ok()?;
        let fmt_ptr = audio_client.GetMixFormat().ok()?;
        let parsed = parse_wave_format(fmt_ptr);

        // 100ms shared-mode loopback buffer ensures packets aren't dropped across 45ms idle wakeups
        let init_res = parsed.and_then(|fmt| {
            audio_client
                .Initialize(
                    AUDCLNT_SHAREMODE_SHARED,
                    AUDCLNT_STREAMFLAGS_LOOPBACK,
                    1_000_000,
                    0,
                    fmt_ptr,
                    None,
                )
                .ok()
                .map(|()| fmt)
        });

        CoTaskMemFree(Some(fmt_ptr.cast::<core::ffi::c_void>()));
        let format = init_res?;

        let capture_client: IAudioCaptureClient = audio_client.GetService().ok()?;
        audio_client.Start().ok()?;

        Some(LoopbackStream {
            capture_client,
            audio_client,
            format,
            device_id,
        })
    }
}

/// Runs WASAPI loopback capture on a dedicated thread, pushing frames only when audio is active or decaying.
pub fn run_loopback_capture_loop(
    stop: Arc<AtomicBool>,
    device_generation: Arc<AtomicU64>,
    mut on_snapshot: impl FnMut(VisualizerSnapshot) -> bool,
) {
    let Ok(_com) = ComGuard::new() else {
        crate::app_log::log_line("visualizer: COM init failed; capture disabled");
        return;
    };
    // SAFETY: `ComGuard` initialized MTA COM on this thread before creating `MMDeviceEnumerator`.
    let Ok(enumerator) = (unsafe {
        CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
    }) else {
        crate::app_log::log_line("visualizer: enumerator creation failed; capture disabled");
        return;
    };

    let mut analyzer = SpectrumAnalyzer::new();
    let mut mono_scratch = Vec::with_capacity(2048);
    let mut stream: Option<LoopbackStream> = open_loopback_stream(&enumerator);
    let mut seen_generation = device_generation.load(Ordering::Relaxed);
    let mut last_device_check = Instant::now();
    let mut sent_resting_after_active = true;
    let mut logged_unavailable = false;

    while !stop.load(Ordering::Relaxed) {
        let frame_start = Instant::now();

        let current_gen = device_generation.load(Ordering::Relaxed);
        let gen_changed = current_gen != seen_generation;
        if gen_changed {
            seen_generation = current_gen;
        }

        if gen_changed || last_device_check.elapsed() >= DEVICE_CHECK_INTERVAL {
            last_device_check = Instant::now();
            let active_id = stream.as_ref().map(|s| s.device_id.as_str());
            let default_id = current_default_render_id(&enumerator);
            if gen_changed || default_id.as_deref() != active_id {
                drop(stream.take());
                stream = open_loopback_stream(&enumerator);
            }
        }

        let Some(active_stream) = stream.as_ref() else {
            if !logged_unavailable {
                logged_unavailable = true;
                crate::app_log::log_line(
                    "visualizer: no loopback stream available; retrying periodically",
                );
            }
            if !sent_resting_after_active {
                analyzer.push_silence(FFT_SIZE);
                let snap = analyzer.step(48_000);
                sent_resting_after_active = !snap.active;
                if !on_snapshot(snap) {
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(250));
            continue;
        };

        logged_unavailable = false;
        let sample_rate = active_stream.format.sample_rate;
        let bytes_per_frame = (active_stream.format.channels as usize)
            * ((active_stream.format.bits_per_sample / 8) as usize);

        let mut packets_drained = false;
        let mut frames_this_tick = 0usize;
        let mut device_invalidated = false;

        loop {
            // SAFETY: `active_stream` holds a started loopback `IAudioCaptureClient` on this thread.
            let Ok(packet_frames) = (unsafe { active_stream.capture_client.GetNextPacketSize() })
            else {
                device_invalidated = true;
                break;
            };
            if packet_frames == 0 {
                break;
            }
            packets_drained = true;

            let mut data_ptr: *mut u8 = std::ptr::null_mut();
            let mut frames_read = 0u32;
            let mut flags = 0u32;

            // SAFETY: `GetBuffer` populates `data_ptr`, `frames_read`, and `flags` for one packet;
            // we pair every successful `GetBuffer` with `ReleaseBuffer` below.
            let get_res = unsafe {
                active_stream.capture_client.GetBuffer(
                    &mut data_ptr,
                    &mut frames_read,
                    &mut flags,
                    None,
                    None,
                )
            };

            if get_res.is_err() {
                device_invalidated = true;
                break;
            }

            let count = frames_read as usize;
            frames_this_tick += count;

            let is_silent = (flags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)) != 0;
            if is_silent || data_ptr.is_null() || count == 0 || bytes_per_frame == 0 {
                analyzer.push_silence(count);
            } else {
                let byte_len = count.saturating_mul(bytes_per_frame);
                // SAFETY: `data_ptr` is non-null and `byte_len` bytes long per
                // the WASAPI contract: GetBuffer just handed us `frames_read`
                // frames of exactly `bytes_per_frame` bytes each from the
                // device mix format, and the buffer stays valid until the
                // matching ReleaseBuffer below. We only read (no write), and
                // `decode_interleaved_to_mono` copies into owned storage
                // without retaining the slice.
                let slice = unsafe { std::slice::from_raw_parts(data_ptr, byte_len) };
                decode_interleaved_to_mono(slice, count, active_stream.format, &mut mono_scratch);
                analyzer.push_samples(&mono_scratch);
            }

            // SAFETY: Releases the exact buffer acquired by `GetBuffer` above with `frames_read`.
            if unsafe { active_stream.capture_client.ReleaseBuffer(frames_read) }.is_err() {
                device_invalidated = true;
                break;
            }
        }

        if device_invalidated {
            drop(stream.take());
            std::thread::sleep(Duration::from_millis(200));
            stream = open_loopback_stream(&enumerator);
            continue;
        }

        // When audio pauses cleanly, Windows often stops delivering packets altogether;
        // feed silence matching ~1 frame so the spectrum smoothly decays to rest instead of freezing.
        if (!packets_drained || frames_this_tick == 0) && !analyzer.is_resting() {
            let silent_frames = ((sample_rate as usize) / 30).max(512);
            analyzer.push_silence(silent_frames);
        }

        if analyzer.is_resting() {
            if !sent_resting_after_active {
                sent_resting_after_active = true;
                if !on_snapshot(VisualizerSnapshot::default()) {
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(IDLE_POLL_MS));
        } else {
            let snap = analyzer.step(sample_rate);
            sent_resting_after_active = !snap.active;
            if !on_snapshot(snap) {
                break;
            }
            let elapsed = frame_start.elapsed();
            let target = Duration::from_millis(ACTIVE_FRAME_MS);
            if let Some(remaining) = target.checked_sub(elapsed) {
                std::thread::sleep(remaining);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fft_detects_1khz_sine_peak_in_correct_frequency_region() {
        let sr = 48_000u32;
        let freq = 1000.0_f32;
        let samples: Vec<f32> = (0..FFT_SIZE)
            .map(|i| 0.5 * ((2.0 * PI * freq * (i as f32)) / (sr as f32)).sin())
            .collect();

        let mut analyzer = SpectrumAnalyzer::new();
        let mut snap = VisualizerSnapshot::default();
        for _ in 0..4 {
            analyzer.push_samples(&samples);
            snap = analyzer.step(sr);
        }

        assert!(snap.active);
        let (peak_idx, &peak_val) = snap
            .bands
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.partial_cmp(b.1).unwrap())
            .expect("non-empty spectrum");

        assert!(peak_val > 0.4, "expected strong 1kHz band, got {peak_val}");
        // 1kHz sits cleanly in upper-middle bands (~band 17..20 on 32Hz..15kHz log scale)
        assert!(
            (15..=21).contains(&peak_idx),
            "expected peak band near 1kHz (15..=21), got {peak_idx}"
        );
    }

    #[test]
    fn silence_decays_cleanly_to_resting_state() {
        let sr = 48_000u32;
        let samples: Vec<f32> = (0..FFT_SIZE)
            .map(|i| 0.4 * ((2.0 * PI * 440.0 * (i as f32)) / (sr as f32)).sin())
            .collect();

        let mut analyzer = SpectrumAnalyzer::new();
        analyzer.push_samples(&samples);
        let active_snap = analyzer.step(sr);
        assert!(active_snap.active);

        let mut last = active_snap;
        for _ in 0..60 {
            analyzer.push_silence(FFT_SIZE);
            last = analyzer.step(sr);
        }

        assert!(!last.active);
        assert!(analyzer.is_resting());
        assert!(last.bands.iter().all(|&b| b == 0.0));
        assert!(last.peaks.iter().all(|&p| p == 0.0));
    }

    #[test]
    fn decode_16bit_stereo_pcm_averages_to_mono() {
        let fmt = AudioSampleFormat {
            sample_rate: 48_000,
            channels: 2,
            bits_per_sample: 16,
            is_float: false,
        };
        let l: i16 = 16_384; // +0.5
        let r: i16 = -8_192; // -0.25
        let mut raw = Vec::new();
        raw.extend_from_slice(&l.to_le_bytes());
        raw.extend_from_slice(&r.to_le_bytes());

        let mut out = Vec::new();
        decode_interleaved_to_mono(&raw, 1, fmt, &mut out);
        assert_eq!(out.len(), 1);
        assert!((out[0] - 0.125).abs() < 1e-4);
    }

    #[test]
    fn parse_wave_format_validates_alignment_and_rejects_bad_headers() {
        let valid_float = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_IEEE_FLOAT_TAG,
            nChannels: 2,
            nSamplesPerSec: 48_000,
            nAvgBytesPerSec: 384_000,
            nBlockAlign: 8,
            wBitsPerSample: 32,
            cbSize: 0,
        };
        // SAFETY: `valid_float` is a live stack-allocated `WAVEFORMATEX`.
        let parsed = unsafe { parse_wave_format(&raw const valid_float) };
        assert_eq!(
            parsed,
            Some(AudioSampleFormat {
                sample_rate: 48_000,
                channels: 2,
                bits_per_sample: 32,
                is_float: true,
            })
        );

        let zero_channels = WAVEFORMATEX {
            nChannels: 0,
            nBlockAlign: 0,
            ..valid_float
        };
        // SAFETY: `zero_channels` is a live stack-allocated `WAVEFORMATEX`.
        assert_eq!(unsafe { parse_wave_format(&raw const zero_channels) }, None);

        let misaligned = WAVEFORMATEX {
            nBlockAlign: 4,
            ..valid_float
        };
        // SAFETY: `misaligned` is a live stack-allocated `WAVEFORMATEX`, and null is allowed by contract.
        assert_eq!(unsafe { parse_wave_format(&raw const misaligned) }, None);
        // SAFETY: Null pointer is explicitly handled by `parse_wave_format`.
        assert_eq!(unsafe { parse_wave_format(std::ptr::null()) }, None);

        let ext = WAVEFORMATEXTENSIBLE {
            Format: WAVEFORMATEX {
                wFormatTag: WAVE_FORMAT_EXTENSIBLE_TAG,
                nChannels: 2,
                nSamplesPerSec: 44_100,
                nAvgBytesPerSec: 264_600,
                nBlockAlign: 6,
                wBitsPerSample: 24,
                cbSize: 22,
            },
            Samples: windows::Win32::Media::Audio::WAVEFORMATEXTENSIBLE_0 {
                wValidBitsPerSample: 24,
            },
            dwChannelMask: 3,
            SubFormat: KSDATAFORMAT_SUBTYPE_PCM,
        };
        let ext_parsed = {
            // SAFETY: `ext` is a full `WAVEFORMATEXTENSIBLE` on the stack with `cbSize == 22`.
            unsafe { parse_wave_format(&raw const ext.Format) }
        };
        assert_eq!(
            ext_parsed,
            Some(AudioSampleFormat {
                sample_rate: 44_100,
                channels: 2,
                bits_per_sample: 24,
                is_float: false,
            })
        );
    }
}
