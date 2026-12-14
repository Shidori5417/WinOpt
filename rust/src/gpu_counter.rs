//! PDH handles stay on their owning worker. Never queue up missed samples.
use std::{
    collections::HashMap,
    ptr::{null, null_mut},
};
use windows_sys::Win32::System::Performance::*;
pub(crate) struct Counter {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
}
impl Drop for Counter {
    fn drop(&mut self) {
        unsafe {
            PdhCloseQuery(self.query);
        }
    }
}
impl Counter {
    pub(crate) fn open() -> Option<Self> {
        let mut h = null_mut();
        // SAFETY: local live query, no log, fixed English counter translated by PDH.
        unsafe {
            if PdhOpenQueryW(null(), 0, &mut h) != 0 {
                return None;
            }
            let mut out = Self {
                query: h,
                counter: null_mut(),
            };
            if PdhAddEnglishCounterW(
                h,
                windows_sys::w!("\\GPU Engine(*)\\Utilization Percentage"),
                0,
                &mut out.counter,
            ) != 0
            {
                return None;
            }
            PdhCollectQueryData(h);
            Some(out)
        }
    }
    pub(crate) fn read(&mut self) -> Option<f64> {
        // SAFETY: allocate an aligned buffer for the records AND appended names.
        // Accept only successful calls, validate both array length and name offsets.
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return None;
            }
            let (mut bytes, mut count) = (0, 0);
            if PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &mut bytes,
                &mut count,
                null_mut(),
            ) != PDH_MORE_DATA
                || bytes == 0
                || bytes > 16 * 1024 * 1024
            {
                return None;
            }
            let mut buffer = vec![0u64; (bytes as usize).div_ceil(8)];
            let ptr = buffer.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            if PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &mut bytes,
                &mut count,
                ptr,
            ) != 0
            {
                return None;
            }
            let size = buffer.len() * 8;
            if count as usize > size / size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>() {
                return None;
            }
            let records = std::slice::from_raw_parts(ptr, count as usize);
            let mut totals = HashMap::new();
            for r in records {
                if r.FmtValue.CStatus > 1 {
                    continue;
                }
                let val = r.FmtValue.Anonymous.doubleValue;
                if !val.is_finite() || val < 0. {
                    continue;
                }
                let Some(offset) = r.szName.addr().checked_sub(ptr.addr()) else {
                    continue;
                };
                if offset >= size || offset % 2 != 0 {
                    continue;
                }
                let data = std::slice::from_raw_parts(
                    buffer.as_ptr().cast::<u16>().add(offset / 2),
                    ((size - offset) / 2).min(1024),
                );
                let Some(end) = data.iter().position(|n| *n == 0) else {
                    continue;
                };
                let name = String::from_utf16_lossy(&data[..end]).to_ascii_lowercase();
                if let Some((_, key)) = name.split_once("luid_") {
                    *totals.entry(key.to_owned()).or_insert(0.) += val;
                }
            }
            totals.into_values().reduce(f64::max).map(|v| v.min(100.))
        }
    }
}
