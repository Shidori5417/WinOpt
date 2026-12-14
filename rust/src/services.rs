//! Read-only service inventory. Changes still go through the optional service allowlist.
use std::{collections::BTreeMap, ptr};
use windows_sys::Win32::{
    Foundation::{ERROR_MORE_DATA, GetLastError},
    System::Services::*,
};
use winreg::{RegKey, enums::HKEY_LOCAL_MACHINE};

struct ScHandle(SC_HANDLE);
impl Drop for ScHandle {
    fn drop(&mut self) {
        // SAFETY: only constructed for valid owned service handles.
        unsafe {
            CloseServiceHandle(self.0);
        }
    }
}

struct Service {
    name: String,
    display: String,
    state: u32,
}
type Inventory = BTreeMap<String, Service>;

fn field(buf: &[u64], value: *const u16) -> Result<String, String> {
    let offset = (value as usize)
        .checked_sub(buf.as_ptr() as usize)
        .filter(|n| n % 2 == 0 && *n < size_of_val(buf))
        .ok_or("Geçersiz hizmet adı konumu.")?;
    // SAFETY: fully initialized, aligned storage. Use the original allocation's
    // provenance and bound the UTF-16 search to the returned page.
    let units = unsafe {
        std::slice::from_raw_parts(
            buf.as_ptr().cast::<u16>().add(offset / 2),
            (size_of_val(buf) - offset) / 2,
        )
    };
    let end = units
        .iter()
        .position(|u| *u == 0)
        .ok_or("Eksik hizmet adı.")?;
    Ok(String::from_utf16_lossy(&units[..end]))
}

pub(crate) fn snapshot(name: &str) -> Result<serde_json::Value, String> {
    if name.is_empty() || name.contains(['\0', '\\', '/']) {
        return Err("Geçersiz servis adı.".into());
    }
    let wide: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
    let key = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(format!(r"SYSTEM\CurrentControlSet\Services\{name}"))
        .map_err(|e| e.to_string())?;
    let mode = match key
        .get_value::<u32, _>("Start")
        .map_err(|e| e.to_string())?
    {
        2 => match key.get_value::<u32, _>("DelayedAutostart") {
            Ok(1) => "automaticDelayed",
            Ok(_) => "automatic",
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => "automatic",
            Err(e) => return Err(e.to_string()),
        },
        3 => "manual",
        4 => "disabled",
        _ => return Err("Desteklenmeyen servis".into()),
    };
    // SAFETY: service and manager handles are scoped and request no write access.
    unsafe {
        let mgr = OpenSCManagerW(ptr::null(), ptr::null(), SC_MANAGER_CONNECT);
        if mgr.is_null() {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let mgr = ScHandle(mgr);
        let service = OpenServiceW(mgr.0, wide.as_ptr(), SERVICE_QUERY_STATUS);
        if service.is_null() {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let service = ScHandle(service);
        let mut status = SERVICE_STATUS::default();
        if QueryServiceStatus(service.0, &mut status) == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        Ok(serde_json::json!({"startup":mode,"running":status.dwCurrentState==SERVICE_RUNNING}))
    }
}
fn enumerate() -> Result<Inventory, String> {
    // SAFETY: null machine/database selects the local SCM. No change permissions.
    let handle = unsafe { OpenSCManagerW(ptr::null(), ptr::null(), SC_MANAGER_ENUMERATE_SERVICE) };
    if handle.is_null() {
        return Err(format!(
            "Hizmet listesine erişilemedi. {}",
            std::io::Error::last_os_error()
        ));
    }
    let manager = ScHandle(handle);
    let mut result = Inventory::new();
    let mut buf = vec![0u64; 32768];
    let mut resume = 0;
    for _ in 0..64 {
        let (mut needed, mut count) = (0, 0);
        let previous = resume;
        // SAFETY: SCM accepts up to 256 KiB per call. Copy strings before reusing the page.
        let ok = unsafe {
            EnumServicesStatusExW(
                manager.0,
                SC_ENUM_PROCESS_INFO,
                SERVICE_WIN32,
                SERVICE_STATE_ALL,
                buf.as_mut_ptr().cast(),
                size_of_val(buf.as_slice()) as u32,
                &mut needed,
                &mut count,
                &mut resume,
                ptr::null(),
            )
        };
        if ok == 0 {
            let status = unsafe { GetLastError() };
            if status != ERROR_MORE_DATA || resume == previous {
                return Err(format!("Hizmet listesi okunamadı ({status})."));
            }
        }
        if count as usize > size_of_val(buf.as_slice()) / size_of::<ENUM_SERVICE_STATUS_PROCESSW>()
        {
            return Err("Hizmet tablosu eksik.".into());
        }
        // SAFETY: initialized records at the aligned start of this page, checked above.
        let rows = unsafe {
            std::slice::from_raw_parts(
                buf.as_ptr().cast::<ENUM_SERVICE_STATUS_PROCESSW>(),
                count as usize,
            )
        };
        for row in rows {
            let name = field(&buf, row.lpServiceName)?;
            let display = if row.lpDisplayName.is_null() {
                name.clone()
            } else {
                field(&buf, row.lpDisplayName)?
            };
            result.insert(
                name.to_lowercase(),
                Service {
                    name,
                    display,
                    state: row.ServiceStatusProcess.dwCurrentState,
                },
            );
        }
        if ok != 0 {
            return Ok(result);
        }
    }
    Err("Hizmet listesi sürekli değişiyor.".into())
}
fn status(state: u32) -> &'static str {
    match state {
        SERVICE_STOPPED => "Durduruldu",
        SERVICE_RUNNING => "Çalışıyor",
        SERVICE_PAUSED => "Duraklatıldı",
        SERVICE_START_PENDING => "Başlatılıyor",
        SERVICE_STOP_PENDING => "Durduruluyor",
        SERVICE_PAUSE_PENDING => "Duraklatılıyor",
        SERVICE_CONTINUE_PENDING => "Sürdürülüyor",
        _ => "Bilinmiyor",
    }
}
fn startup(key: &RegKey) -> &'static str {
    match key.get_value::<u32, _>("Start") {
        Ok(2) if key.get_value::<u32, _>("DelayedAutoStart").ok() == Some(1) => {
            "Otomatik (gecikmeli)"
        }
        Ok(2) => "Otomatik",
        Ok(3) => "Elle",
        Ok(4) => "Devre dışı",
        _ => "Bilinmiyor",
    }
}
fn dependents(manager: &ScHandle, name: &str) -> Result<Vec<String>, String> {
    let wide: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
    // SAFETY: the local manager is alive and the service name is NUL-terminated.
    let raw = unsafe { OpenServiceW(manager.0, wide.as_ptr(), SERVICE_ENUMERATE_DEPENDENTS) };
    if raw.is_null() {
        return Err("Erişim yok".into());
    }
    let handle = ScHandle(raw);
    let mut page = vec![0u64; 256];
    for _ in 0..3 {
        let (mut needed, mut count) = (0, 0);
        // SAFETY: the buffer remains allocated and aligned through string extraction.
        let ok = unsafe {
            EnumDependentServicesW(
                handle.0,
                SERVICE_STATE_ALL,
                page.as_mut_ptr().cast(),
                size_of_val(page.as_slice()) as u32,
                &mut needed,
                &mut count,
            )
        };
        if ok == 0 {
            if unsafe { GetLastError() } == ERROR_MORE_DATA && needed > 0 && needed <= 64 * 1024 {
                page.resize((needed as usize).div_ceil(8), 0);
                continue;
            }
            break;
        }
        if count as usize > size_of_val(page.as_slice()) / size_of::<ENUM_SERVICE_STATUSW>() {
            break;
        }
        // SAFETY: the record count fits in the returned page.
        let rows = unsafe {
            std::slice::from_raw_parts(page.as_ptr().cast::<ENUM_SERVICE_STATUSW>(), count as usize)
        };
        let mut names = rows
            .iter()
            .map(|s| field(&page, s.lpServiceName))
            .collect::<Result<Vec<_>, _>>()?;
        names.sort();
        return Ok(names);
    }
    Err("Okunamadı".into())
}
fn names(mut list: Vec<String>) -> String {
    list.retain(|s| !s.is_empty());
    list.sort();
    if list.is_empty() {
        "Yok".into()
    } else {
        list.join(", ")
    }
}
use crate::startup_report::Record;
pub(crate) fn report() -> Result<Vec<Record>, String> {
    let mut rows = read(&[], true)?;
    rows.sort_by_cached_key(|r| (!r.editable, r.title.to_lowercase()));
    Ok(rows)
}
pub(super) fn list(only: &[&str], details: bool) -> Result<(), String> {
    for row in read(only, details)? {
        println!(
            "{}  •  {}  •  {} / {}",
            row.name, row.title, row.status, row.mode
        );
        if details {
            println!("    {}", row.note);
            println!(
                "    Gereken servisler   {}\n    Bu servise bağlı olanlar   {}",
                row.required, row.dependents
            );
            if !row.command.is_empty() {
                println!("    Komut   {}", row.command);
            }
        }
    }
    Ok(())
}
fn read(only: &[&str], details: bool) -> Result<Vec<Record>, String> {
    let mut result = Vec::new();
    let rows = enumerate()?;
    let root = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(r"SYSTEM\CurrentControlSet\Services")
        .map_err(|e| e.to_string())?;
    let filters: Vec<_> = only
        .iter()
        .filter(|s| !s.is_empty())
        .map(|s| s.to_lowercase())
        .collect();
    let manager = if details {
        // SAFETY: only request read access to the local service manager.
        let h = unsafe { OpenSCManagerW(ptr::null(), ptr::null(), SC_MANAGER_CONNECT) };
        if h.is_null() { None } else { Some(ScHandle(h)) }
    } else {
        None
    };
    for (id, s) in &rows {
        if !filters.is_empty() && !filters.contains(id) {
            continue;
        }
        let key = root.open_subkey(&s.name).ok();
        let start = key.as_ref().map_or("Bilinmiyor", startup);
        let optional = crate::startup::optional(&s.name).ok();
        let mut row = Record {
            name: s.name.clone(),
            title: s.display.clone(),
            status: status(s.state).into(),
            mode: start.into(),
            group: if optional.is_some() {
                "İsteğe bağlı"
            } else {
                "Diğer servisler"
            }
            .into(),
            editable: optional.is_some() && start != "Bilinmiyor",
            ..Default::default()
        };
        if details {
            let note = optional
                .filter(|_| start != "Bilinmiyor")
                .map_or("Yalnızca görüntüleme", |(_, note)| note);
            row.note = note.into();
            let required = key
                .as_ref()
                .and_then(|k| match k.get_value::<Vec<String>, _>("DependOnService") {
                    Ok(values) => Some(names(values)),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some("Yok".into()),
                    _ => None,
                })
                .unwrap_or_else(|| "Okunamadı".into());
            let users = manager
                .as_ref()
                .and_then(|m| dependents(m, &s.name).ok())
                .map(names)
                .unwrap_or_else(|| "Okunamadı".into());
            row.required = required;
            row.dependents = users;
            if let Some(key) = key
                && let Ok(path) = key.get_value::<String, _>("ImagePath")
            {
                row.command = path;
            }
        }
        result.push(row);
    }
    Ok(result)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strings_are_bounded_to_each_page() {
        let buf = [0x0000006900670041u64, u64::MAX];
        let start = buf.as_ptr().cast::<u16>();
        assert_eq!(field(&buf, start).unwrap(), "Agi");
        assert!(field(&buf, ptr::null()).is_err());
        assert!(field(&buf, start.wrapping_add(4)).is_err());
        assert!(field(&buf, start.wrapping_add(8)).is_err());
    }
    #[test]
    fn reads_current_machine_without_write_access() {
        let rows = enumerate().unwrap();
        assert!(rows.contains_key("rpcss"));
        assert!(rows.values().all(|r| !r.name.is_empty()));
    }
}
