//! Read-only Intel IGCL 1.0 ABI. The vendor loader is optional.
use std::ptr::null_mut;
use windows_sys::Win32::{
    Foundation::FreeLibrary,
    System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
};
#[repr(C)]
#[derive(Default)]
struct Init {
    size: u32,
    version: u8,
    app_version: u32,
    flags: u32,
    supported: u32,
    id: [u32; 4],
}
#[repr(C)]
#[derive(Default)]
struct Properties {
    size: u32,
    version: u8,
    address_size: u32,
    address_version: u8,
    domain: u32,
    bus: u32,
    device: u32,
    function: u32,
    speed_size: u32,
    speed_version: u8,
    generation: i32,
    lanes: i32,
    bandwidth: i64,
    supported: u8,
    enabled: u8,
}
#[repr(C)]
#[derive(Default)]
struct Frequency {
    size: u32,
    version: u8,
    voltage: f64,
    request: f64,
    tdp: f64,
    efficient: f64,
    actual: f64,
    reasons: u32,
}
fn reasons(flags: u32) -> String {
    if flags == 0 {
        return "kısıtlama yok".into();
    }
    let mut names = Vec::new();
    for (i, label) in [
        "sürekli güç",
        "anlık güç",
        "akım",
        "ısıl sınır",
        "güç kaynağı",
        "yazılım aralığı",
        "donanım aralığı",
    ]
    .iter()
    .enumerate()
    {
        if flags & (1 << i) != 0 {
            names.push(label.to_string())
        }
    }
    if flags >= 128 {
        names.push(format!("diğer 0x{:X}", flags & !127))
    }
    names.join(", ")
}

type Handle = *mut std::ffi::c_void;
type Enumerate = unsafe extern "C" fn(Handle, *mut u32, *mut Handle) -> i32;
unsafe fn handles(enumerate: Enumerate, handle: Handle) -> Vec<Handle> {
    let mut count = 0;
    // SAFETY: count is both capacity on entry and number written on return.
    unsafe {
        if enumerate(handle, &mut count, null_mut()) != 0 || !(1..=64).contains(&count) {
            return vec![];
        }
        let mut items = vec![null_mut(); count as usize];
        if enumerate(handle, &mut count, items.as_mut_ptr()) != 0 {
            return vec![];
        }
        items.truncate(count as usize);
        items.retain(|x| !x.is_null());
        items
    }
}

pub(crate) fn read(thermal: bool) -> Option<String> {
    type Open = unsafe extern "C" fn(*mut Init, *mut Handle) -> i32;
    type Close = unsafe extern "C" fn(Handle) -> i32;
    type Pci = unsafe extern "C" fn(Handle, *mut Properties) -> i32;
    type Clock = unsafe extern "C" fn(Handle, *mut Frequency) -> i32;
    if !cfg!(target_pointer_width = "64") {
        return None;
    }
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = LOCK.lock().ok()?;
    // SAFETY: resolve all needed entry points before opening an IGCL session.
    // The session is closed synchronously before the loader is released.
    unsafe {
        let dll = LoadLibraryExW(
            windows_sys::w!("ControlLib.dll"),
            null_mut(),
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        );
        if dll.is_null() {
            return None;
        }
        let query = || {
            let open: Open = std::mem::transmute(GetProcAddress(dll, c"ctlInit".as_ptr().cast())?);
            let close: Close =
                std::mem::transmute(GetProcAddress(dll, c"ctlClose".as_ptr().cast())?);
            let devices: Enumerate =
                std::mem::transmute(GetProcAddress(dll, c"ctlEnumerateDevices".as_ptr().cast())?);
            let pci: Pci =
                std::mem::transmute(GetProcAddress(dll, c"ctlPciGetProperties".as_ptr().cast())?);
            let domains: Enumerate = std::mem::transmute(GetProcAddress(
                dll,
                c"ctlEnumFrequencyDomains".as_ptr().cast(),
            )?);
            let clock: Clock = std::mem::transmute(GetProcAddress(
                dll,
                c"ctlFrequencyGetState".as_ptr().cast(),
            )?);
            let mut init = Init {
                size: size_of::<Init>() as u32,
                app_version: 1 << 16,
                flags: 1,
                ..Default::default()
            };
            let mut session = null_mut();
            if open(&mut init, &mut session) != 0 || session.is_null() {
                return None;
            }
            let mut rows = Vec::new();
            for (n, device) in handles(devices, session).into_iter().enumerate() {
                if thermal {
                    for (i, domain) in handles(domains, device).into_iter().enumerate() {
                        let mut state = Frequency {
                            size: size_of::<Frequency>() as u32,
                            ..Default::default()
                        };
                        if clock(domain, &mut state) != 0 {
                            continue;
                        }
                        let freq = if state.actual >= 0. {
                            format!("{:.0} MHz", state.actual)
                        } else {
                            "—".into()
                        };
                        rows.push(format!(
                            "Intel GPU {} • Alan {} • {freq} • {}",
                            n + 1,
                            i + 1,
                            reasons(state.reasons)
                        ));
                    }
                } else {
                    let mut props = Properties {
                        size: size_of::<Properties>() as u32,
                        supported: 255,
                        enabled: 255,
                        ..Default::default()
                    };
                    if pci(device, &mut props) != 0 {
                        continue;
                    }
                    let state = match (props.supported, props.enabled) {
                        (1, 1) => "Etkin",
                        (1, 0) => "Destekleniyor, kapalı",
                        (0, 0) => "Desteklenmiyor",
                        _ => "Bilinmiyor",
                    };
                    rows.push(format!(
                        "Intel PCI {:02X}:{:02X}.{} • Resizable BAR • {state}",
                        props.bus, props.device, props.function
                    ));
                }
            }
            close(session);
            (!rows.is_empty()).then(|| rows.join("\n"))
        };
        let result = query();
        FreeLibrary(dll);
        result
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn igcl_abi() {
        assert_eq!(size_of::<Init>(), 36);
        assert_eq!(size_of::<Properties>(), 64);
        assert_eq!(size_of::<Frequency>(), 56);
        assert_eq!(reasons(137), "sürekli güç, ısıl sınır, diğer 0x80");
    }
}
