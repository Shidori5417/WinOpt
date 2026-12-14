//! AppX deployment for the current account only. Never deprovision an image.
use super::{Entry, match_family};
use windows::{
    ApplicationModel::{Package, PackageSignatureKind},
    Management::Deployment::{PackageManager, PackageTypes},
    Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
    core::{HSTRING, Result as WinResult},
};
use windows_sys::Win32::{
    Foundation::{FreeLibrary, HMODULE},
    System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
};
struct Runtime;
impl Runtime {
    fn enter() -> Result<Self, String> {
        // SAFETY: the CLI owns this thread, and each successful call is balanced by Drop.
        unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.map_err(|e| e.to_string())?;
        Ok(Self)
    }
}
impl Drop for Runtime {
    fn drop(&mut self) {
        // SAFETY: all WinRT objects have already left scope.
        unsafe { RoUninitialize() }
    }
}
// This optional system export is also used by AppxPackage.NonRemovable.
// Never infer uninstall eligibility from signature or registry flags alone.
struct Blocklist(HMODULE);
impl Blocklist {
    fn open() -> Self {
        // SAFETY: restrict this private Windows export to the system directory.
        Self(unsafe {
            LoadLibraryExW(
                windows_sys::w!("appxalluserstore.dll"),
                std::ptr::null_mut(),
                LOAD_LIBRARY_SEARCH_SYSTEM32,
            )
        })
    }
    fn allows(&self, family: &str) -> bool {
        if self.0.is_null() || family.is_empty() || family.contains('\0') {
            return false;
        }
        let wide: Vec<u16> = family.encode_utf16().chain([0]).collect();
        let mut blocked = 1i32;
        // SAFETY: Appx's Unicode Winapi signature is HRESULT(PCWSTR, BOOL*).
        // Both arguments and the loaded module remain alive through this call.
        unsafe {
            let Some(ptr) = GetProcAddress(
                self.0,
                c"IsPackageFamilyInUninstallBlocklist".as_ptr().cast(),
            ) else {
                return false;
            };
            let check: unsafe extern "system" fn(*const u16, *mut i32) -> i32 =
                std::mem::transmute(ptr);
            check(wide.as_ptr(), &mut blocked) == 0 && blocked == 0
        }
    }
}
impl Drop for Blocklist {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: balances exactly one successful LoadLibraryExW.
            unsafe {
                FreeLibrary(self.0);
            }
        }
    }
}
fn eligible(p: &Package) -> WinResult<bool> {
    if p.SignatureKind()? != PackageSignatureKind::Store
        || p.IsFramework()?
        || p.IsResourcePackage()?
        || p.IsDevelopmentMode()?
    {
        return Ok(false);
    }
    let status = p.Status()?;
    Ok(!status.IsPartiallyStaged()? && status.VerifyIsOK()?)
}
pub(crate) type Labels = std::collections::HashMap<String, (String, String)>;
fn inventory(manager: &PackageManager) -> WinResult<Vec<Entry>> {
    read_inventory(manager, None)
}
fn read_inventory(
    manager: &PackageManager,
    mut labels: Option<&mut Labels>,
) -> WinResult<Vec<Entry>> {
    let list = manager
        .FindPackagesByUserSecurityIdWithPackageTypes(&HSTRING::new(), PackageTypes::Main)?;
    let policy = Blocklist::open();
    let iter = list.First()?;
    let mut entries = Vec::new();
    while iter.HasCurrent()? {
        let p = iter.Current()?;
        let id = p.Id()?;
        let family = id.FamilyName()?.to_string();
        let full_name = id.FullName()?.to_string();
        let v = id.Version()?;
        let version = format!("{}.{}.{}.{}", v.Major, v.Minor, v.Build, v.Revision);
        let removable = eligible(&p).unwrap_or(false) && policy.allows(&family);
        if let Some(names) = labels.as_deref_mut() {
            let display = p.DisplayName().unwrap_or_default().to_string();
            let publisher = p.PublisherDisplayName().unwrap_or_default().to_string();
            names.insert(full_name.clone(), (display, publisher));
        }
        entries.push(Entry {
            family,
            full_name,
            version,
            removable,
        });
        iter.MoveNext()?;
    }
    Ok(entries)
}
pub(crate) fn scan() -> Result<Vec<Entry>, String> {
    scan_labels(None)
}
pub(crate) fn scan_labels(labels: Option<&mut Labels>) -> Result<Vec<Entry>, String> {
    let _runtime = Runtime::enter()?;
    PackageManager::new()
        .and_then(|m| read_inventory(&m, labels))
        .map_err(|e| format!("Paket listesi okunamadı. {e}"))
}
fn confirmed(entries: &[Entry], expected: &Entry) -> bool {
    let (current, allowed) = match_family(entries, &expected.family);
    allowed && current == Some(expected) && !expected.full_name.is_empty()
}
pub(super) fn remove(expected: &Entry) -> Result<(), String> {
    let _runtime = Runtime::enter()?;
    let manager = PackageManager::new().map_err(|e| e.to_string())?;
    let entries = inventory(&manager).map_err(|e| e.to_string())?;
    if !confirmed(&entries, expected) {
        return Err("Paket değişti veya korumalı.".into());
    }
    let result = manager
        .RemovePackageAsync(&HSTRING::from(&expected.full_name))
        .and_then(|op| op.join())
        .map_err(|e| format!("Paket kaldırılamadı. {e}"))?;
    result
        .ExtendedErrorCode()
        .and_then(|hr| hr.ok())
        .map_err(|e| format!("Paket kaldırılamadı. {e}"))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn requires_one_unchanged_unprotected_package() {
        let expected = Entry {
            family: "Demo_123".into(),
            full_name: "Demo_1.0.0.0_x64__123".into(),
            version: "1.0.0.0".into(),
            removable: true,
        };
        let one = std::slice::from_ref(&expected);
        assert!(confirmed(one, &expected));
        assert!(!confirmed(&[], &expected));
        assert!(!confirmed(&[expected.clone(), expected.clone()], &expected));
        for changed in [
            Entry {
                removable: false,
                ..expected.clone()
            },
            Entry {
                full_name: "Demo_1.0.0.0_arm64__123".into(),
                ..expected.clone()
            },
            Entry {
                version: "2.0.0.0".into(),
                ..expected.clone()
            },
            Entry {
                family: "Demo_456".into(),
                ..expected.clone()
            },
        ] {
            assert!(!confirmed(&[changed], &expected));
        }
        assert!(!Blocklist(std::ptr::null_mut()).allows(&expected.family));
    }
    #[test]
    #[ignore = "Requires Windows Appx and a stable current-user inventory"]
    fn compare_appx_policy() {
        let exe = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap())
            .join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
        let result = std::process::Command::new(exe)
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                include_str!("../tests/Reference-Appx.ps1"),
            ])
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let mut reference: Vec<Entry> = serde_json::from_str(
            String::from_utf8_lossy(&result.stdout).trim_start_matches('\u{feff}'),
        )
        .unwrap();
        let mut native = scan().unwrap();
        native.sort();
        reference.sort();
        assert!(!reference.is_empty());
        assert_eq!(native.len(), reference.len());
        for (i, (a, b)) in native.iter().zip(&reference).enumerate() {
            assert_eq!(a.family, b.family, "family #{i}");
            assert_eq!(a.full_name, b.full_name);
            assert_eq!(a.version, b.version);
            assert_eq!(a.removable, b.removable, "policy for {}", b.family);
        }
        println!(
            "Appx • {} paket • {} kaldırılabilir",
            native.len(),
            native.iter().filter(|e| e.removable).count()
        );
    }
}
