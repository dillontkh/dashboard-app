use crate::types::TelemetrySnapshot;
use std::collections::HashMap;
use sysinfo::System;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Performance::{
    PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA,
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhOpenQueryW,
};
use windows::core::{PCWSTR, w};

struct PdhGpuQuery {
    query: isize,
    counter: isize,
}

impl PdhGpuQuery {
    fn new() -> Option<Self> {
        unsafe {
            let mut query = PDH_HQUERY::default();
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut query) != ERROR_SUCCESS.0 {
                return None;
            }

            let mut counter = PDH_HCOUNTER::default();
            let status = PdhAddEnglishCounterW(
                query,
                w!("\\GPU Engine(*)\\Utilization Percentage"),
                0,
                &mut counter,
            );
            if status != ERROR_SUCCESS.0 {
                let _ = PdhCloseQuery(query);
                return None;
            }

            // Prime the counter with an initial collection so the first sample has delta data.
            let _ = PdhCollectQueryData(query);

            Some(Self {
                query: query.0 as isize,
                counter: counter.0 as isize,
            })
        }
    }

    fn sample(&self) -> Option<f32> {
        unsafe {
            // SAFETY (both casts): `self.query`/`self.counter` hold the raw
            // handles returned by `PdhOpenQueryW`/`PdhAddEnglishCounterW` in
            // `new`, stored as `isize` because the PDH handle types are raw
            // pointers. They stay valid until `Drop` closes the query, and
            // the owning collector is only ever sampled under a Mutex.
            let query = PDH_HQUERY(self.query as *mut core::ffi::c_void);
            let counter = PDH_HCOUNTER(self.counter as *mut core::ffi::c_void);

            if PdhCollectQueryData(query) != ERROR_SUCCESS.0 {
                return None;
            }

            let mut buffer_size: u32 = 0;
            let mut item_count: u32 = 0;
            let first_status = PdhGetFormattedCounterArrayW(
                counter,
                PDH_FMT_DOUBLE,
                &mut buffer_size,
                &mut item_count,
                None,
            );

            if first_status == ERROR_SUCCESS.0 && item_count == 0 {
                return Some(0.0);
            }
            if first_status != PDH_MORE_DATA {
                return None;
            }
            if buffer_size == 0 {
                return Some(0.0);
            }

            let elem_size = std::mem::size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            let cap = (buffer_size as usize).div_ceil(elem_size).max(1);
            let mut buffer = vec![PDH_FMT_COUNTERVALUE_ITEM_W::default(); cap];

            let status = PdhGetFormattedCounterArrayW(
                counter,
                PDH_FMT_DOUBLE,
                &mut buffer_size,
                &mut item_count,
                Some(buffer.as_mut_ptr()),
            );
            if status != ERROR_SUCCESS.0 {
                return None;
            }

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
                .map(|s| s.as_str())
                .zip(values.iter().copied())
                .collect();

            Some(aggregate_gpu_engine_samples(&pairs))
        }
    }
}

impl Drop for PdhGpuQuery {
    fn drop(&mut self) {
        unsafe {
            let query = PDH_HQUERY(self.query as *mut core::ffi::c_void);
            if !query.0.is_null() {
                let _ = PdhCloseQuery(query);
            }
        }
    }
}

/// Collects CPU utilization via `sysinfo` and GPU utilization via Windows PDH.
pub struct TelemetryCollector {
    system: System,
    pdh: Option<PdhGpuQuery>,
    /// Samples since PDH init last failed; drives lazy re-init so a
    /// transient failure at startup does not disable GPU stats forever.
    pdh_retry_counter: u32,
}

impl TelemetryCollector {
    pub fn new() -> Self {
        let mut system = System::new();
        system.refresh_cpu_usage();
        let pdh = PdhGpuQuery::new();
        Self {
            system,
            pdh,
            pdh_retry_counter: 0,
        }
    }

    pub fn sample(&mut self) -> TelemetrySnapshot {
        // If PDH failed at startup (counter unavailable yet), retry every
        // dozen samples instead of reporting GPU unavailable forever.
        if self.pdh.is_none() {
            self.pdh_retry_counter += 1;
            if self.pdh_retry_counter >= 12 {
                self.pdh_retry_counter = 0;
                self.pdh = PdhGpuQuery::new();
            }
        }
        self.system.refresh_cpu_usage();
        let cpu_percent = self.system.global_cpu_usage();
        let cpu_percent = if cpu_percent.is_finite() {
            cpu_percent.clamp(0.0, 100.0)
        } else {
            0.0
        };

        let (gpu_percent, gpu_available) = match &self.pdh {
            Some(pdh) => match pdh.sample() {
                Some(gpu) => (gpu, true),
                None => (0.0, false),
            },
            None => (0.0, false),
        };

        TelemetrySnapshot {
            cpu_percent,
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
    use super::aggregate_gpu_engine_samples;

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
}
