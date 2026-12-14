use serde::{Deserialize, Serialize};
#[derive(Serialize, Deserialize, Debug)]
pub struct Update {
    pub available: bool,
    pub tag: String,
    pub size: u64,
    pub digest: String,
    pub rollback: bool,
    pub prepared: bool,
    pub message: String,
}
pub fn version(s: &str) -> Option<[u32; 3]> {
    let mut parts = s.split('.');
    let mut value = [0; 3];
    for num in &mut value {
        let part = parts.next()?;
        *num = part.parse().ok()?;
        if part != num.to_string() {
            return None;
        }
    }
    parts.next().is_none().then_some(value)
}
pub fn previous_at(dir: &std::path::Path, local: &str) -> Option<String> {
    use std::io::Read;
    use std::os::windows::fs::MetadataExt;
    let path = dir.join("previous-version");
    let m = std::fs::symlink_metadata(&path).ok()?;
    if !m.is_file() || m.file_attributes() & 0x400 != 0 || m.len() > 40 {
        return None;
    }
    let mut tag = String::new();
    std::fs::File::open(path)
        .ok()?
        .take(41)
        .read_to_string(&mut tag)
        .ok()?;
    let previous = version(tag.trim())?;
    (previous < version(local)?).then(|| tag.trim().to_string())
}
pub fn previous() -> Option<String> {
    previous_at(
        std::env::current_exe().ok()?.parent()?,
        env!("CARGO_PKG_VERSION"),
    )
}
