use std::{
    fs,
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::MetadataExt,
    },
    path::{Path, PathBuf},
};
use windows_sys::Win32::Storage::FileSystem::*;
pub(crate) fn fixed(root: &Path) -> bool {
    let drive: Vec<_> = root.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: drive is NUL-terminated and remains live throughout the call.
    unsafe { GetDriveTypeW(drive.as_ptr()) == 3 } // DRIVE_FIXED
}
pub(crate) fn safe_dir(path: &Path) -> bool {
    path.ancestors().all(|p| {
        fs::symlink_metadata(p).is_ok_and(|m| {
            m.is_dir()
                && m.file_attributes() & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_OFFLINE)
                    == 0
        })
    })
}
pub(crate) fn local_path(path: &Path) -> Result<PathBuf, String> {
    let path = std::path::absolute(path).map_err(|e| e.to_string())?;
    if !matches!(path.components().next(), Some(std::path::Component::Prefix(p)) if matches!(p.kind(),std::path::Prefix::Disk(_)))
        || !fixed(path.ancestors().last().unwrap())
        || !safe_dir(&path)
    {
        return Err(
            "Yerel bir sabit sürücüden erişilebilir, bağlantı olmayan bir klasör seçin.".into(),
        );
    }
    Ok(path)
}
pub(crate) fn local_data() -> Result<PathBuf, String> {
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHGetFolderPathW(
            hwnd: *mut std::ffi::c_void,
            csidl: i32,
            token: *mut std::ffi::c_void,
            flags: u32,
            path: *mut u16,
        ) -> i32;
    }
    let mut path = [0u16; 260];
    // SAFETY: SHGetFolderPathW requires a MAX_PATH buffer. CSIDL_LOCAL_APPDATA
    // selects this account and neither creates folders nor changes settings.
    let hr = unsafe {
        SHGetFolderPathW(
            std::ptr::null_mut(),
            0x1c,
            std::ptr::null_mut(),
            0,
            path.as_mut_ptr(),
        )
    };
    let n = path.iter().position(|&c| c == 0).unwrap_or(0);
    if hr != 0 || n == 0 {
        return Err("Yerel kullanıcı klasörü bulunamadı.".into());
    }
    let p = PathBuf::from(std::ffi::OsString::from_wide(&path[..n]));
    if !p.is_absolute() {
        return Err("Yerel kullanıcı klasörü geçersiz.".into());
    }
    local_path(&p)
}
