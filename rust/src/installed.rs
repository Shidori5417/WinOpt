//! Installed programs are independent of the optional WinGet catalogue.
//! Never execute the uninstall command found in the registry.
use super::{Result, error, winget};
use crate::{
    debloat,
    installed_report::{Inventory, Program, fold, matches},
};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use winreg::{RegKey, enums::*};

#[derive(Debug, Eq, PartialEq, Ord, PartialOrd)]
struct Row {
    name: String,
    kind: &'static str,
    publisher: String,
    version: String,
    scope: &'static str,
    key: String,
    bytes: u64,
    removable: bool,
    store: Option<debloat::Entry>,
}
impl Row {
    fn id(&self) -> String {
        // Include all preview fields, even the package's exact version and
        // architecture, so an upgrade invalidates a pending selection.
        let mut d = Sha256::new();
        for s in [
            self.scope,
            self.kind,
            &self.key,
            &self.name,
            &self.version,
            &self.publisher,
            self.store.as_ref().map_or("", |p| p.full_name.as_str()),
        ] {
            d.update(s.as_bytes());
            d.update([0]);
        }
        d.update(self.bytes.to_le_bytes());
        d.update([self.removable as u8]);
        format!("{:x}", d.finalize())[..24].to_owned()
    }
    fn size(&self) -> String {
        if self.bytes == 0 {
            "—".into()
        } else {
            crate::storage::size(self.bytes)
        }
    }
    fn show(&self) {
        let size = self.size();
        println!(
            "{} • {} • {} • {} • {} • {} • {} • {}",
            self.id(),
            self.name,
            self.kind,
            self.publisher,
            self.version,
            size,
            if self.scope == "user" {
                "Bu hesap"
            } else {
                "Tüm kullanıcılar"
            },
            if self.removable {
                "Kaldırılabilir"
            } else {
                "Korumalı"
            }
        );
    }
    fn matches(&self, other: &Self) -> bool {
        self.scope == other.scope
            && self.key.eq_ignore_ascii_case(&other.key)
            && self.store.is_some() == other.store.is_some()
    }
}
pub(crate) fn protected_store(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "microsoft.desktopappinstaller"
            | "microsoft.windowsstore"
            | "microsoft.storepurchaseapp"
            | "microsoft.sechealthui"
    ) || lower.starts_with("microsoft.windowsappruntime")
}
fn clean(s: String) -> String {
    s.replace(['\n', '\r', '\t', '•'], " ").trim().to_string()
}
fn desktop_row(k: &RegKey, id: String, scope: &'static str) -> Option<Row> {
    let string = |n: &str| k.get_value::<String, _>(n).map(clean).unwrap_or_default();
    let one = |n: &str| k.get_value::<u32, _>(n).ok() == Some(1);
    let name = string("DisplayName");
    if name.is_empty()
        || one("SystemComponent")
        || k.get_raw_value("ParentKeyName").is_ok()
        || matches!(
            string("ReleaseType").as_str(),
            "Update" | "Security Update" | "Hotfix"
        )
    {
        return None;
    }
    let msi = one("WindowsInstaller");
    let removable = !one("NoRemove")
        && (msi || !string("UninstallString").is_empty())
        && !id.starts_with('-')
        && !id.is_empty()
        && !id.chars().any(char::is_control);
    Some(Row {
        name,
        kind: if msi { "MSI" } else { "Win32" },
        scope,
        publisher: string("Publisher"),
        version: string("DisplayVersion"),
        bytes: u64::from(k.get_value::<u32, _>("EstimatedSize").unwrap_or(0)) * 1024,
        key: id,
        removable,
        store: None,
    })
}
fn rows(
    store_required: bool,
    warnings: &mut Vec<String>,
    labels: Option<&mut debloat::Labels>,
) -> Result<BTreeSet<Row>> {
    let mut rows = BTreeSet::new();
    for (root, scope) in [(HKEY_CURRENT_USER, "user"), (HKEY_LOCAL_MACHINE, "machine")] {
        for view in [KEY_WOW64_32KEY, KEY_WOW64_64KEY] {
            let base = RegKey::predef(root);
            let uninstall = match base.open_subkey_with_flags(
                r"Software\Microsoft\Windows\CurrentVersion\Uninstall",
                KEY_READ | view,
            ) {
                Ok(k) => k,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => return Err(e.to_string()),
            };
            for id in uninstall.enum_keys() {
                let id = id.map_err(|e| e.to_string())?;
                let k = match uninstall.open_subkey_with_flags(&id, KEY_READ | view) {
                    Ok(k) => k,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                    Err(e) if !store_required => {
                        warnings.push(format!("Atlanan uygulama • {e}"));
                        continue;
                    }
                    Err(e) => return Err(e.to_string()),
                };
                if let Some(row) = desktop_row(&k, id, scope) {
                    rows.insert(row);
                }
            }
        }
    }
    let store = match debloat::scan_labels(labels) {
        Ok(s) => s,
        Err(e) if !store_required => {
            warnings.push(format!("Store uygulamaları okunamadı • {e}"));
            Vec::new()
        }
        Err(e) => return Err(e),
    };
    for item in store {
        let name = item.family.split('_').next().unwrap_or_default();
        let removable = item.removable && !name.is_empty() && !protected_store(name);
        rows.insert(Row {
            name: name.into(),
            kind: "Store",
            scope: "user",
            publisher: "AppX".into(),
            version: item.version.clone(),
            key: item.family.clone(),
            bytes: 0,
            removable,
            store: Some(item),
        });
    }
    Ok(rows)
}
fn remove(id: &str, confirmed: bool) -> Result<()> {
    if id.len() != 24 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Listeden bir uygulama kimliği seçin.".into());
    }
    let current = rows(true, &mut Vec::new(), None)?;
    let item = current
        .iter()
        .find(|r| r.id() == id)
        .ok_or("Uygulama değişti. Yeniden tarayın.")?;
    item.show();
    println!("Paket anahtarı • {}", item.key);
    if !item.removable || current.iter().filter(|r| r.matches(item)).count() != 1 {
        return Err("Kayıt korumalı veya belirsiz.".into());
    }
    if !confirmed {
        println!("Uygulama kaldırılacak. Verileri silinebilir. Geri alma desteklenmez.");
        return Ok(());
    }
    if let Some(store) = &item.store {
        debloat::remove_installed(store)?;
    } else {
        let result = winget(&[
            "uninstall",
            "--product-code",
            &item.key,
            "--exact",
            "--scope",
            item.scope,
            "--interactive",
        ])?;
        if !result.status.success() {
            return Err(error(&result));
        }
    }
    if rows(true, &mut Vec::new(), None)?
        .iter()
        .any(|r| r.matches(item))
    {
        return Err("Kaldırma doğrulanamadı. Uygulama hâlâ listede.".into());
    }
    println!("Kaldırıldı • {}", item.name);
    Ok(())
}
pub(super) fn run(args: &[String]) -> Result<()> {
    if let [cmd, id, flag] = args
        && cmd == "remove-installed"
        && matches!(flag.as_str(), "--yes" | "--dry-run")
    {
        return remove(id, flag == "--yes");
    }
    if args.first().is_none_or(|x| x != "installed") {
        return Err("remove-installed KİMLİK --dry-run|--yes".into());
    }
    let mut json = false;
    let mut it = args[1..].iter();
    let (mut search, mut kind, mut size) = (String::new(), String::new(), false);
    while let Some(flag) = it.next() {
        match flag.as_str() {
            "--search" => search = fold(it.next().ok_or("Arama metni gerekli.")?),
            "--kind" => {
                kind = it.next().ok_or("Tür gerekli.")?.to_ascii_lowercase();
                if !matches!(kind.as_str(), "win32" | "msi" | "store") {
                    return Err("MSI, Win32 veya Store seçin.".into());
                }
            }
            "--size" => size = true,
            "--json" if !json => json = true,
            _ => return Err(format!("Bilinmeyen seçenek: {flag}")),
        }
    }
    let mut warnings = Vec::new();
    let mut labels = debloat::Labels::default();
    let all = rows(false, &mut warnings, json.then_some(&mut labels))?;
    let mut counts = std::collections::HashMap::new();
    let identity = |r: &Row| (r.scope, r.key.to_ascii_lowercase(), r.store.is_some());
    for row in &all {
        *counts.entry(identity(row)).or_insert(0usize) += 1;
    }
    let mut items: Vec<_> = all
        .into_iter()
        .filter(|r| {
            (kind.is_empty() || r.kind.eq_ignore_ascii_case(&kind))
                && (json || matches(&r.name, &r.publisher, &search))
        })
        .collect();
    if size {
        items.sort_by_key(|r| std::cmp::Reverse(r.bytes));
    } else {
        items.sort_by_cached_key(|r| fold(&r.name))
    }
    if json {
        let mut items: Vec<_> = items
            .into_iter()
            .map(|r| {
                let (name, publisher) = r
                    .store
                    .as_ref()
                    .and_then(|item| labels.remove(&item.full_name))
                    .unwrap_or_default();
                let fallback = |v: String, original: String| {
                    let v = clean(v);
                    if v.is_empty() || v.to_ascii_lowercase().starts_with("ms-resource:") {
                        original
                    } else {
                        v
                    }
                };
                let removable = r.removable && counts[&identity(&r)] == 1;
                Program {
                    id: r.id(),
                    size: r.size(),
                    kind: r.kind.into(),
                    scope: r.scope.into(),
                    name: fallback(name, r.name),
                    publisher: fallback(publisher, r.publisher),
                    version: r.version,
                    key: r.key,
                    bytes: r.bytes,
                    removable,
                }
            })
            .collect();
        items.retain(|r| matches(&r.name, &r.publisher, &search) || fold(&r.key).contains(&search));
        if !size {
            items.sort_by_cached_key(|r| fold(&r.name));
        }
        println!(
            "{}",
            serde_json::to_string(&Inventory { items, warnings }).map_err(|e| e.to_string())?
        );
        return Ok(());
    }
    for warning in warnings {
        eprintln!("{warning}");
    }
    for row in &items {
        row.show()
    }
    println!("{} uygulama", items.len());
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn store_protections_are_case_insensitive() {
        for s in [
            "microsoft.sechealthui",
            "Microsoft.WindowsAppRuntime.1.8",
            "Microsoft.WindowsStore",
            "Microsoft.StorePurchaseApp",
            "Microsoft.DesktopAppInstaller",
        ] {
            assert!(protected_store(s))
        }
        assert!(!protected_store("Microsoft.BingWeather"));
    }
    #[test]
    fn removal_ids_bind_scope_and_version() {
        let mut r = Row {
            name: "test".into(),
            kind: "MSI",
            publisher: "abc".into(),
            version: "1.0".into(),
            scope: "user",
            key: "key".into(),
            bytes: 500,
            removable: true,
            store: None,
        };
        let id = r.id();
        r.version = "2.0".into();
        assert_ne!(r.id(), id);
        r.version = "1.0".into();
        r.scope = "machine";
        assert_ne!(r.id(), id);
        assert!(remove("bogus", true).is_err());
    }
}
