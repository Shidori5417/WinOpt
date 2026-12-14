pub fn system_tool(name: &str) -> Result<std::process::Command, String> {
    use std::os::windows::process::CommandExt;
    use windows_sys::Win32::System::{
        SystemInformation::GetSystemDirectoryW, Threading::CREATE_NO_WINDOW,
    };
    if name.is_empty() || name.contains(['/', '\\', ':']) || !name.ends_with(".exe") {
        return Err("Geçersiz program adı.".into());
    }
    let mut dir = [0u16; 512];
    // SAFETY: the buffer holds dir.len() UTF-16 units. Check the returned size before slicing.
    let n = unsafe { GetSystemDirectoryW(dir.as_mut_ptr(), dir.len() as u32) } as usize;
    if n == 0 || n >= dir.len() {
        return Err("Windows sistem klasörü bulunamadı.".into());
    }
    let path = std::path::PathBuf::from(String::from_utf16_lossy(&dir[..n])).join(name);
    let mut command = std::process::Command::new(path);
    command.creation_flags(CREATE_NO_WINDOW);
    Ok(command)
}
pub fn console_text(bytes: &[u8]) -> String {
    use windows_sys::Win32::Globalization::{CP_OEMCP, MultiByteToWideChar};
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.into();
    }
    let mut buf = vec![0u16; bytes.len()];
    // SAFETY: both buffers live throughout conversion and have the indicated lengths.
    let n = unsafe {
        MultiByteToWideChar(
            CP_OEMCP,
            0,
            bytes.as_ptr(),
            bytes.len() as i32,
            buf.as_mut_ptr(),
            buf.len() as i32,
        )
    };
    String::from_utf16_lossy(&buf[..n as usize])
}
