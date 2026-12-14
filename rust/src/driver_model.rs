//! Wire format and selection identity for the two driver views.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
#[derive(Debug, Clone, Deserialize, Serialize, Eq, PartialEq, Ord, PartialOrd)]
pub struct Driver {
    pub name: String,
    pub category: String,
    pub provider: String,
    pub version: String,
    pub inf: String,
    pub signed: Option<bool>,
    pub date: String,
}
pub fn inf(s: &str) -> bool {
    let s = s.to_ascii_lowercase();
    s.strip_prefix("oem")
        .and_then(|v| v.strip_suffix(".inf"))
        .is_some_and(|digits| {
            !digits.is_empty()
                && digits.bytes().all(|c| c.is_ascii_digit())
                && digits.parse::<u32>().is_ok()
        })
}
impl Driver {
    pub fn fingerprint(&self) -> String {
        let bytes = serde_json::to_vec(self).expect("string driver fields are serializable");
        format!("{:x}", Sha256::digest(bytes))
    }
}
#[derive(Debug, Deserialize, Serialize)]
pub struct Update {
    pub key: String,
    pub title: String,
    pub allowed: bool,
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selection_identifies_the_original_device() {
        let mut d = Driver {
            name: "Aygıt".into(),
            category: "Net".into(),
            provider: "Üretici".into(),
            version: "2".into(),
            inf: "oem7.inf".into(),
            signed: None,
            date: "".into(),
        };
        let key = d.fingerprint();
        d.version = "3".into();
        assert_ne!(key, d.fingerprint());
        d.version = "2".into();
        d.signed = Some(false);
        assert_ne!(key, d.fingerprint());
        assert!(inf(&d.inf));
        assert!(!inf("oem1.inf.exe"));
    }
}
