//! Session refresh after verified changes. Never called from audit or preview.
use windows_sys::Win32::UI::{
    Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify},
    WindowsAndMessaging::*,
};
use winreg::{RegKey, enums::HKEY_CURRENT_USER};

pub fn notify() {
    // Static strings remain valid even for a slow recipient. Bound each wait.
    for area in [
        windows_sys::w!("ImmersiveColorSet"),
        windows_sys::w!("TraySettings"),
        windows_sys::w!("Policy"),
        windows_sys::w!("Environment"),
        std::ptr::null(),
    ] {
        unsafe {
            SendMessageTimeoutW(
                HWND_BROADCAST,
                WM_SETTINGCHANGE,
                0,
                area as isize,
                SMTO_ABORTIFHUNG,
                500,
                std::ptr::null_mut(),
            );
        }
    }
    unsafe {
        SHChangeNotify(
            SHCNE_ASSOCCHANGED as i32,
            SHCNF_IDLIST,
            std::ptr::null(),
            std::ptr::null(),
        );
    }
}

fn parameters(mut read: impl FnMut(&str) -> Option<String>) -> Result<[i32; 3], String> {
    let mut values = [0; 3];
    for (index, key) in ["MouseThreshold1", "MouseThreshold2", "MouseSpeed"]
        .iter()
        .enumerate()
    {
        values[index] = read(key)
            .and_then(|s| s.trim().parse::<i32>().ok())
            .filter(|v| *v >= 0 && (index != 2 || *v <= 2))
            .ok_or_else(|| format!("{key} okunamadı veya geçersiz."))?;
    }
    Ok(values)
}

pub fn mouse() -> Result<(), String> {
    let key = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Control Panel\Mouse")
        .map_err(|e| e.to_string())?;
    let mut values = parameters(|name| key.get_value(name).ok())?;
    // SPI_SETMOUSE consumes three signed integers synchronously. Registry
    // persistence is owned by the journal, so omit SPIF_UPDATEINIFILE.
    if unsafe {
        SystemParametersInfoW(SPI_SETMOUSE, 0, values.as_mut_ptr().cast(), SPIF_SENDCHANGE)
    } == 0
    {
        return Err(std::io::Error::last_os_error().to_string());
    }
    Ok(())
}

#[test]
fn mouse_refresh_never_guesses_missing_values() {
    let values = parameters(|key| {
        Some(
            match key {
                "MouseThreshold1" => "6",
                "MouseThreshold2" => "10",
                "MouseSpeed" => "1",
                _ => unreachable!(),
            }
            .into(),
        )
    })
    .unwrap();
    assert_eq!(values, [6, 10, 1]);
    assert_eq!(parameters(|_| Some("0".into())).unwrap(), [0, 0, 0]);
    for bad in [None, Some("-1"), Some("3"), Some("x")] {
        assert!(
            parameters(|key| if key == "MouseSpeed" {
                bad.map(str::to_owned)
            } else {
                Some("6".into())
            })
            .is_err()
        );
    }
}
