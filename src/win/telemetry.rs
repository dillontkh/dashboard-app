//! CPU, RAM, and GPU telemetry collection via Windows PDH counters and `GlobalMemoryStatusEx`.

use crate::types::TelemetrySnapshot;
use std::collections::HashMap;
use std::fmt;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Performance::{
    PDH_FMT_COUNTERVALUE, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY,
    PDH_MORE_DATA, PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData,
    PdhGetFormattedCounterArrayW, PdhGetFormattedCounterValue, PdhOpenQueryW,
};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::core::{PCWSTR, w};

/// Retry interval (in telemetry poll ticks) before re-creating a failed/unavailable PDH GPU query.
const PDH_REINIT_INTERVAL_SAMPLES: u32 = 12;
const PDH_MORE_DATA_RETRIES: usize = 3;

struct SendPdhHandles {
    query: PDH_HQUERY,
    gpu_counter: PDH_HCOUNTER,
    cpu_counter: Option<PDH_HCOUNTER>,
}

// SAFETY: Windows PDH handles are not thread-affine; all mutation occurs under `&mut self`
// exclusively by the single owner (`TelemetryCollector`), which lives behind a Mutex in the app.
unsafe impl Send for SendPdhHandles {}

struct PdhGpuQuery(SendPdhHandles);

impl PdhGpuQuery {
    fn new() -> Option<Self> {
        // SAFETY: Output handles are initialized on success and freed via `PdhCloseQuery` on
        // early failure or `Drop`. `w!(...)` produces a static NUL-terminated UTF-16 string.
        unsafe {
            let mut query = PDH_HQUERY::default();
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut query) != ERROR_SUCCESS.0 {
                return None;
            }

            let mut gpu_counter = PDH_HCOUNTER::default();
            let status = PdhAddEnglishCounterW(
                query,
                w!("\\GPU Engine(*)\\Utilization Percentage"),
                0,
                &mut gpu_counter,
            );
            if status != ERROR_SUCCESS.0 {
                let _ = PdhCloseQuery(query);
                return None;
            }

            // CPU% from the same PDH query (verified against Get-Counter on
            // this machine); optional so a missing counter only zeroes CPU.
            let mut cpu_counter = PDH_HCOUNTER::default();
            let cpu_counter = if PdhAddEnglishCounterW(
                query,
                w!("\\Processor(_Total)\\% Processor Time"),
                0,
                &mut cpu_counter,
            ) == ERROR_SUCCESS.0
            {
                Some(cpu_counter)
            } else {
                None
            };

            // Prime the counters with an initial collection so the first sample has delta data.
            let _ = PdhCollectQueryData(query);

            Some(Self(SendPdhHandles {
                query,
                gpu_counter,
                cpu_counter,
            }))
        }
    }

    /// Reads the CPU counter formatted by the collect in [`Self::sample`].
    fn sample_cpu(&self) -> Option<f32> {
        let counter = self.0.cpu_counter?;
        // SAFETY: `counter` is a live counter on `self.0.query`; `value` is
        // a valid out-pointer for the formatted result.
        unsafe {
            let mut value = PDH_FMT_COUNTERVALUE::default();
            if PdhGetFormattedCounterValue(counter, PDH_FMT_DOUBLE, None, &mut value)
                != ERROR_SUCCESS.0
                || value.CStatus != ERROR_SUCCESS.0
            {
                return None;
            }
            Some(value.Anonymous.doubleValue as f32)
        }
    }

    /// Collects one PDH sample, returning `(gpu_percent, cpu_percent)`.
    fn sample(&mut self) -> (Option<f32>, Option<f32>) {
        let query = self.0.query;
        let counter = self.0.gpu_counter;

        // SAFETY: `query` and `counter` remain open until `Drop` closes `query`; `&mut self`
        // prevents concurrent collection or counter-array reads on this query.
        unsafe {
            if PdhCollectQueryData(query) != ERROR_SUCCESS.0 {
                return (None, None);
            }

            let mut buffer_size: u32 = 0;
            let mut item_count: u32 = 0;
            let mut buffer: Vec<PDH_FMT_COUNTERVALUE_ITEM_W> = Vec::new();
            let elem_size = std::mem::size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>();

            for attempt in 0..PDH_MORE_DATA_RETRIES {
                if attempt == 0 {
                    let first_status = PdhGetFormattedCounterArrayW(
                        counter,
                        PDH_FMT_DOUBLE,
                        &mut buffer_size,
                        &mut item_count,
                        None,
                    );
                    if first_status == ERROR_SUCCESS.0 && item_count == 0 {
                        return (Some(0.0), self.sample_cpu());
                    }
                    if first_status != PDH_MORE_DATA {
                        return (None, self.sample_cpu());
                    }
                    if buffer_size == 0 {
                        return (Some(0.0), self.sample_cpu());
                    }
                }

                let cap = (buffer_size as usize).div_ceil(elem_size).max(1);
                if buffer.len() < cap {
                    buffer.resize(cap, PDH_FMT_COUNTERVALUE_ITEM_W::default());
                }

                let status = PdhGetFormattedCounterArrayW(
                    counter,
                    PDH_FMT_DOUBLE,
                    &mut buffer_size,
                    &mut item_count,
                    Some(buffer.as_mut_ptr()),
                );
                if status == ERROR_SUCCESS.0 {
                    let items = &buffer[..(item_count as usize).min(buffer.len())];
                    let mut owned_names = Vec::with_capacity(items.len());
                    let mut values = Vec::with_capacity(items.len());

                    for item in items {
                        let name = if item.szName.is_null() {
                            String::new()
                        } else {
                            item.szName.to_string().unwrap_or_default()
                        };
                        let val = item.FmtValue.Anonymous.doubleValue;
                        owned_names.push(name);
                        values.push(val);
                    }

                    let pairs: Vec<(&str, f64)> = owned_names
                        .iter()
                        .map(String::as_str)
                        .zip(values.iter().copied())
                        .collect();

                    return (
                        Some(aggregate_gpu_engine_samples(&pairs)),
                        self.sample_cpu(),
                    );
                }
                if status != PDH_MORE_DATA {
                    return (None, self.sample_cpu());
                }
            }

            (None, self.sample_cpu())
        }
    }
}

impl Drop for PdhGpuQuery {
    fn drop(&mut self) {
        // SAFETY: `self.0.query` was returned by `PdhOpenQueryW` and is closed at most once here.
        unsafe {
            if !self.0.query.0.is_null() {
                let _ = PdhCloseQuery(self.0.query);
            }
        }
    }
}

fn compute_ram_percent(total_phys: u64, avail_phys: u64) -> Option<f32> {
    if total_phys == 0 {
        return None;
    }
    let used = total_phys.saturating_sub(avail_phys);
    Some(((used as f64 / total_phys as f64) * 100.0).clamp(0.0, 100.0) as f32)
}

fn sample_ram_percent() -> Option<f32> {
    let mut status = MEMORYSTATUSEX {
        dwLength: u32::try_from(std::mem::size_of::<MEMORYSTATUSEX>())
            .expect("MEMORYSTATUSEX size fits in u32"),
        ..Default::default()
    };
    // SAFETY: `status` is properly initialized with `dwLength` set to its byte size,
    // and `&mut status` is a valid, aligned, writable pointer for the duration of the call.
    let status_result = unsafe { GlobalMemoryStatusEx(&mut status) };
    status_result
        .ok()
        .and_then(|()| compute_ram_percent(status.ullTotalPhys, status.ullAvailPhys))
}

/// Collects CPU, RAM, and GPU utilization via Windows PDH counters and `GlobalMemoryStatusEx`.
pub struct TelemetryCollector {
    pdh: Option<PdhGpuQuery>,
    /// Samples since PDH init last failed; drives lazy re-init so a
    /// transient failure at startup does not disable GPU stats forever.
    pdh_retry_counter: u32,
}

impl TelemetryCollector {
    pub fn new() -> Self {
        Self {
            pdh: PdhGpuQuery::new(),
            pdh_retry_counter: 0,
        }
    }

    pub fn sample(&mut self) -> TelemetrySnapshot {
        // If PDH failed at startup or went stale (e.g. driver reset), retry periodically
        // instead of reporting GPU unavailable forever.
        if self.pdh.is_none() {
            self.pdh_retry_counter += 1;
            if self.pdh_retry_counter >= PDH_REINIT_INTERVAL_SAMPLES {
                self.pdh_retry_counter = 0;
                self.pdh = PdhGpuQuery::new();
            }
        }
        let clean_cpu = |cpu: Option<f32>| match cpu {
            Some(cpu) if cpu.is_finite() => cpu.clamp(0.0, 100.0),
            _ => 0.0,
        };

        let (gpu_percent, gpu_available, cpu_percent) = match &mut self.pdh {
            Some(pdh) => {
                let (gpu, cpu) = pdh.sample();
                let cpu_percent = clean_cpu(cpu);
                match gpu {
                    Some(gpu) => (gpu, true, cpu_percent),
                    None => {
                        self.pdh = None;
                        (0.0, false, cpu_percent)
                    }
                }
            }
            None => (0.0, false, 0.0),
        };

        let ram_percent = sample_ram_percent()
            .filter(|v| v.is_finite())
            .map_or(0.0, |v| v.clamp(0.0, 100.0));

        TelemetrySnapshot {
            cpu_percent,
            ram_percent,
            gpu_percent,
            gpu_available,
        }
    }
}

impl Default for TelemetryCollector {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for TelemetryCollector {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TelemetryCollector")
            .field("pdh_active", &self.pdh.is_some())
            .field("pdh_retry_counter", &self.pdh_retry_counter)
            .finish_non_exhaustive()
    }
}

fn parse_adapter_and_engine(instance_name: &str) -> (&str, &str) {
    let (prefix, eng_type) = match instance_name.rsplit_once("_engtype_") {
        Some((p, e)) => (p, e),
        None => ("", instance_name),
    };

    let adapter_key = if let Some(luid_idx) = prefix.find("luid_") {
        let from_luid = &prefix[luid_idx..];
        match from_luid.find("_eng_") {
            Some(eng_idx) => &from_luid[..eng_idx],
            None => from_luid,
        }
    } else {
        ""
    };

    (adapter_key, eng_type)
}

/// Aggregates PDH `\GPU Engine(*)\Utilization Percentage` instance samples into a single 0..=100% GPU load.
/// Sums utilization across processes per `(adapter_luid_phys, engine_type)` and returns the maximum across engine types.
pub fn aggregate_gpu_engine_samples(samples: &[(&str, f64)]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }

    let mut totals: HashMap<(&str, &str), f64> = HashMap::new();
    for &(name, value) in samples {
        let clean_val = if value.is_finite() && value > 0.0 {
            value
        } else {
            0.0
        };
        let key = parse_adapter_and_engine(name);
        *totals.entry(key).or_insert(0.0) += clean_val;
    }

    let max_val = totals.into_values().fold(0.0_f64, f64::max);
    (max_val.clamp(0.0, 100.0)) as f32
}

#[cfg(test)]
mod tests {
    use super::{
        PdhGpuQuery, aggregate_gpu_engine_samples, compute_ram_percent, parse_adapter_and_engine,
        sample_ram_percent,
    };

    #[test]
    fn empty_samples_returns_zero() {
        assert_eq!(aggregate_gpu_engine_samples(&[]), 0.0);
    }

    #[test]
    fn sums_same_luid_and_engine_type_and_takes_max() {
        let samples = [
            (
                "pid_100_luid_0x00000000_0x00012345_phys_0_eng_0_engtype_3D",
                22.5,
            ),
            (
                "pid_200_luid_0x00000000_0x00012345_phys_0_eng_0_engtype_3D",
                35.5,
            ),
            (
                "pid_100_luid_0x00000000_0x00012345_phys_0_eng_1_engtype_Copy",
                12.0,
            ),
            (
                "pid_300_luid_0x00000000_0x00012345_phys_0_eng_2_engtype_VideoDecode",
                40.0,
            ),
        ];
        assert!((aggregate_gpu_engine_samples(&samples) - 58.0).abs() < 1e-4);
    }

    #[test]
    fn separates_different_adapters() {
        let samples = [
            ("pid_1_luid_0x00000000_0x0001_phys_0_eng_0_engtype_3D", 45.0),
            ("pid_2_luid_0x00000000_0x0002_phys_0_eng_0_engtype_3D", 70.0),
        ];
        assert!((aggregate_gpu_engine_samples(&samples) - 70.0).abs() < 1e-4);
    }

    #[test]
    fn clamps_and_ignores_non_finite_or_negative_values() {
        let samples = [
            ("pid_1_luid_0x0_0x1_phys_0_eng_0_engtype_3D", 85.0),
            ("pid_2_luid_0x0_0x1_phys_0_eng_0_engtype_3D", 40.0),
            ("pid_3_luid_0x0_0x1_phys_0_eng_1_engtype_Copy", f64::NAN),
            ("pid_4_luid_0x0_0x1_phys_0_eng_1_engtype_Copy", -5.0),
        ];
        assert_eq!(aggregate_gpu_engine_samples(&samples), 100.0);
    }

    #[test]
    fn pdh_cpu_counter_samples_within_range() {
        // Live PDH check (same counter path `Get-Counter` exposes): the
        // primed query must yield a finite CPU% in 0..=100 after a recollect.
        let mut query = PdhGpuQuery::new().expect("PDH query should open");
        // PDH timer counters intermittently report invalid data on a given
        // collect; the collector likewise just zeroes that tick and the next
        // sample (one interval later) succeeds.
        let mut cpu = None;
        for _ in 0..5 {
            std::thread::sleep(std::time::Duration::from_millis(120));
            cpu = query.sample().1;
            if cpu.is_some() {
                break;
            }
        }
        let cpu = cpu.expect("CPU counter should sample within 5 collects");
        assert!(cpu.is_finite() && (0.0..=100.0).contains(&cpu));
    }

    #[test]
    fn parse_adapter_and_engine_handles_edge_formats() {
        assert_eq!(parse_adapter_and_engine("no_markers"), ("", "no_markers"));
        assert_eq!(
            parse_adapter_and_engine("pid_1_luid_0x0_0x2_phys_0_engtype_3D"),
            ("luid_0x0_0x2_phys_0", "3D")
        );
        assert_eq!(
            parse_adapter_and_engine("pid_1_eng_0_engtype_Copy"),
            ("", "Copy")
        );
    }

    #[test]
    fn compute_ram_percent_handles_edge_cases() {
        assert_eq!(compute_ram_percent(0, 0), None);
        assert_eq!(compute_ram_percent(16_000, 16_000), Some(0.0));
        assert_eq!(compute_ram_percent(16_000, 0), Some(100.0));
        assert_eq!(compute_ram_percent(16_000, 20_000), Some(0.0));
        let pct = compute_ram_percent(16_000, 4_000).expect("typical ratio");
        assert!((pct - 75.0).abs() < 1e-4);
    }

    #[test]
    fn global_memory_status_samples_within_range() {
        let pct = sample_ram_percent().expect("GlobalMemoryStatusEx should succeed");
        assert!(pct.is_finite() && (0.0..=100.0).contains(&pct));
    }
}
