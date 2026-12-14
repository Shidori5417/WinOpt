use windows_sys::Win32::{
    Foundation::FreeLibrary,
    System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
};

// D3DKMT declarations from d3dkmthk.h. LUID is two 32-bit fields, not a u64.
#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Adapter {
    handle: u32,
    luid: [u32; 2],
    sources: u32,
    precise_regions: u32,
}
#[repr(C)]
struct Enumeration {
    count: u32,
    adapters: *mut Adapter,
}
#[repr(C)]
struct Query {
    handle: u32,
    kind: u32,
    data: *mut Performance,
    size: u32,
}
#[repr(C)]
#[derive(Default)]
struct Performance {
    physical_adapter: u32,
    frequency: u64,
    max_frequency: u64,
    max_overclock: u64,
    memory_bandwidth: u64,
    pcie_bandwidth: u64,
    fan_rpm: u32,
    power: u32,
    temperature: u32,
    power_override: u8,
}

fn celsius(tenths: u32) -> Option<f64> {
    (1..=1500).contains(&tenths).then_some(tenths as f64 / 10.0)
}

pub(crate) fn driver_temperature() -> Option<f64> {
    type Enumerate = unsafe extern "system" fn(*mut Enumeration) -> i32;
    type Read = unsafe extern "system" fn(*mut Query) -> i32;
    type Close = unsafe extern "system" fn(*const u32) -> i32;
    if !cfg!(target_pointer_width = "64") {
        return None;
    }
    // SAFETY: resolve all three entry points before opening any handle. The
    // buffers outlive the synchronous calls and each opened handle is closed
    // before releasing the library, including adapters with no telemetry.
    unsafe {
        let dll = LoadLibraryExW(
            windows_sys::w!("gdi32.dll"),
            std::ptr::null_mut(),
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        );
        if dll.is_null() {
            return None;
        }
        let read = || {
            let enumerate: Enumerate =
                std::mem::transmute(GetProcAddress(dll, c"D3DKMTEnumAdapters2".as_ptr().cast())?);
            let query: Read = std::mem::transmute(GetProcAddress(
                dll,
                c"D3DKMTQueryAdapterInfo".as_ptr().cast(),
            )?);
            let close: Close =
                std::mem::transmute(GetProcAddress(dll, c"D3DKMTCloseAdapter".as_ptr().cast())?);
            let mut adapters = [Adapter::default(); 16];
            let mut list = Enumeration {
                count: adapters.len() as u32,
                adapters: adapters.as_mut_ptr(),
            };
            if enumerate(&mut list) != 0 {
                return None;
            }
            let mut highest = None;
            for adapter in adapters.iter().take(list.count as usize) {
                let mut perf = Performance::default();
                let mut request = Query {
                    handle: adapter.handle,
                    kind: 62,
                    data: &mut perf,
                    size: size_of::<Performance>() as u32,
                };
                let status = query(&mut request);
                close(&adapter.handle);
                if status == 0
                    && let Some(t) = celsius(perf.temperature)
                {
                    highest = Some(f64::max(highest.unwrap_or(t), t));
                }
            }
            highest
        };
        let result = read();
        FreeLibrary(dll);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn driver_layout_and_limits() {
        assert_eq!(size_of::<Adapter>(), 20);
        assert_eq!(std::mem::offset_of!(Performance, temperature), 56);
        assert_eq!(size_of::<Performance>(), 64);
        assert_eq!(celsius(0), None);
        assert_eq!(celsius(471), Some(47.1));
        assert_eq!(celsius(1501), None);
    }
}
