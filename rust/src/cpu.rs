//! Optional package thermometer for Intel Alder Lake and Raptor Lake CPUs.
//! No arbitrary register interface, driver setup or elevation. The installed
//! library and the official, separately distributed module must both match.
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Read,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    ptr::null_mut,
};
use windows_sys::Win32::{
    Foundation::{FreeLibrary, HANDLE, HMODULE},
    System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
};

const LIB_HASH: &str = "d71f62627d66983bb9f5b1c269f27bcd8c1b8a46e794377a6330f84c198f4443";
const MODULE_HASH: &str = "f3ab69f0a2686813de2f47efcda6271e176c4ee50fab5f107254f7d6a4e77361";

fn checked_file(path: &Path, hash: &str) -> Option<(fs::File, Vec<u8>)> {
    use std::os::windows::fs::OpenOptionsExt;
    // Retain a read-only share until the verified DLL is mapped.
    let file = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(path)
        .ok()?;
    if file.metadata().ok()?.len() > 128 * 1024 {
        return None;
    }
    let mut data = Vec::new();
    (&file).read_to_end(&mut data).ok()?;
    (format!("{:x}", Sha256::digest(&data)) == hash).then_some((file, data))
}

fn module_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let file = Path::new("licenses").join("PawnIO").join("IntelMSR.bin");
    let packaged = dir.join(&file);
    if packaged.is_file() {
        return Some(packaged);
    }
    // cargo run places the executable under target/{debug,release}.
    let target = dir.parent()?;
    if target.file_name()? != "target" {
        return None;
    }
    Some(target.parent()?.join(file))
}

#[cfg(target_arch = "x86_64")]
fn supported() -> bool {
    use std::arch::x86_64::__cpuid;
    let cpu = __cpuid(0);
    if cpu.eax < 6 || [cpu.ebx, cpu.edx, cpu.ecx] != [0x756e6547, 0x49656e69, 0x6c65746e] {
        return false;
    }
    let features = __cpuid(1);
    supports_package(features.eax, features.edx, __cpuid(6).eax)
}

#[cfg(any(target_arch = "x86_64", test))]
fn supports_package(signature: u32, features: u32, thermal: u32) -> bool {
    // CPUID.01H:EDX.MSR and CPUID.06H:EAX.PTM are both required.
    // Ignore stepping, but match the entire extended family and model.
    features & (1 << 5) != 0
        && thermal & (1 << 6) != 0
        && matches!(
            signature & 0x0fff_0ff0,
            0x0009_0670 | 0x0009_06a0 | 0x000b_0670 | 0x000b_06a0 | 0x000b_06f0
        )
}
#[cfg(not(target_arch = "x86_64"))]
fn supported() -> bool {
    false
}

fn package_celsius(target: u64, status: u64) -> Option<f64> {
    if status & (1 << 31) == 0 {
        return None;
    }
    let tj_max = ((target >> 16) & 0xff) as i32;
    let t = tj_max - ((status >> 16) & 0x7f) as i32;
    ((60..=125).contains(&tj_max) && (-20..=150).contains(&t)).then_some(t as f64)
}

type Open = unsafe extern "system" fn(*mut HANDLE) -> i32;
type Load = unsafe extern "system" fn(HANDLE, *const u8, usize) -> i32;
type Execute = unsafe extern "system" fn(
    HANDLE,
    *const u8,
    *const u64,
    usize,
    *mut u64,
    usize,
    *mut usize,
) -> i32;
type Close = unsafe extern "system" fn(HANDLE) -> i32;
struct Library(HMODULE);
impl Drop for Library {
    fn drop(&mut self) {
        unsafe {
            FreeLibrary(self.0);
        }
    }
}
struct Session(HANDLE, Close);
impl Drop for Session {
    fn drop(&mut self) {
        unsafe {
            (self.1)(self.0);
        }
    }
}

pub(super) const ACCESS_DENIED: &str = "PawnIO erişimi reddedildi. WinOpt’u yönetici olarak açın.";

pub(super) fn temperature() -> Result<f64, &'static str> {
    if !supported() {
        return Err("Bu işlemci için uyumlu bir WMI sensörü gerekiyor.");
    }
    use winreg::{
        RegKey,
        enums::{HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY},
    };
    let base: String = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey_with_flags(
            r"SOFTWARE\Microsoft\Windows\CurrentVersion",
            KEY_READ | KEY_WOW64_64KEY,
        )
        .map_err(|_| "PawnIO kurulum yolu bulunamadı.")?
        .get_value("ProgramFilesDir")
        .map_err(|_| "PawnIO kurulum yolu bulunamadı.")?;
    let path = PathBuf::from(base).join("PawnIO").join("PawnIOLib.dll");
    if !path.is_absolute() {
        return Err("PawnIO kurulum yolu bulunamadı.");
    }
    let (_guard, _) = checked_file(&path, LIB_HASH)
        .ok_or("PawnIO 2.2.0 kitaplığı bulunamadı veya doğrulanamadı.")?;
    let (_, module) = checked_file(
        &module_path().ok_or("Intel modülü bulunamadı.")?,
        MODULE_HASH,
    )
    .ok_or("WinOpt paketindeki Intel modülü doğrulanamadı.")?;
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: signatures follow PawnIOLib.h 2.2.0. Resolve all symbols before
    // opening a session, keep buffers alive across each synchronous call and
    // drop the session before unloading the DLL on every exit path.
    unsafe {
        let handle = LoadLibraryExW(wide.as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        if handle.is_null() {
            return Err("PawnIO kitaplığı yüklenemedi.");
        }
        let lib = Library(handle);
        let open: Open = std::mem::transmute(
            GetProcAddress(lib.0, c"pawnio_open".as_ptr().cast())
                .ok_or("PawnIO kitaplığı yüklenemedi.")?,
        );
        let load: Load = std::mem::transmute(
            GetProcAddress(lib.0, c"pawnio_load".as_ptr().cast())
                .ok_or("PawnIO kitaplığı yüklenemedi.")?,
        );
        let execute: Execute = std::mem::transmute(
            GetProcAddress(lib.0, c"pawnio_execute".as_ptr().cast())
                .ok_or("PawnIO kitaplığı yüklenemedi.")?,
        );
        let close: Close = std::mem::transmute(
            GetProcAddress(lib.0, c"pawnio_close".as_ptr().cast())
                .ok_or("PawnIO kitaplığı yüklenemedi.")?,
        );
        let mut io = null_mut();
        let status = open(&mut io);
        if status == 0x80070005u32 as i32 {
            return Err(ACCESS_DENIED);
        }
        if status < 0 || io.is_null() {
            return Err("PawnIO sürücüsü açılamadı. Hizmeti ve erişim iznini kontrol edin.");
        }
        let session = Session(io, close);
        if load(session.0, module.as_ptr(), module.len()) < 0 {
            return Err("PawnIO, Intel sensör modülünü yükleyemedi.");
        }
        // IA32_TEMPERATURE_TARGET, IA32_PACKAGE_THERM_STATUS. No user input.
        let mut readings = [0u64; 2];
        for (input, out) in [0x1a2u64, 0x1b1u64].iter().zip(&mut readings) {
            let mut count = 0;
            if execute(
                session.0,
                c"ioctl_read_msr".as_ptr().cast(),
                input,
                1,
                out,
                1,
                &mut count,
            ) < 0
                || count != 1
            {
                return Err("İşlemcinin sıcaklık sayacı okunamadı.");
            }
        }
        package_celsius(readings[0], readings[1]).ok_or("İşlemci geçerli bir sıcaklık bildirmedi.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn family_and_thermal_capabilities_are_required() {
        for signature in [0x90672, 0x906af, 0xb0671, 0xb06a2, 0xb06f5] {
            assert!(supports_package(signature, 32, 64));
            assert!(!supports_package(signature, 0, 64));
            assert!(!supports_package(signature, 32, 1));
            assert!(!supports_package(signature | (1 << 20), 32, 64));
        }
        assert!(!supports_package(0x906e0, 32, 64));
    }
    #[test]
    fn package_temperature_rejects_invalid_status() {
        assert_eq!(
            package_celsius(100 << 16, (1 << 31) | (51 << 16)),
            Some(49.)
        );
        assert_eq!(package_celsius(100 << 16, 51 << 16), None);
        assert_eq!(package_celsius(0, 1 << 31), None);
    }
    #[test]
    fn official_module_hash_is_pinned() {
        assert_eq!(
            format!(
                "{:x}",
                Sha256::digest(include_bytes!("../licenses/PawnIO/IntelMSR.bin"))
            ),
            MODULE_HASH
        );
    }
}
