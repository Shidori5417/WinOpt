//! Windows Update Agent. Searches are read-only unless a specific revision was confirmed.
use windows::{
    Win32::System::{
        Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
        UpdateAgent::*,
    },
    core::{BSTR, Result as ComResult},
};
type Result<T = ()> = std::result::Result<T, String>;
struct Offer<T> {
    key: String,
    title: String,
    allowed: bool,
    update: T,
}
fn select<T>(offers: &[Offer<T>], key: &str) -> Result<usize> {
    let mut matches = offers
        .iter()
        .enumerate()
        .filter(|(_, item)| item.key.eq_ignore_ascii_case(key));
    let changed = "Teklif değişti. Sürücüleri yeniden tarayın.";
    let (index, item) = matches.next().ok_or(changed)?;
    if matches.next().is_some() {
        return Err(changed.into());
    }
    if !item.allowed {
        return Err("Lisans veya etkileşim için Windows Update ekranını kullanın.".into());
    }
    Ok(index)
}
fn verify(overall: OperationResultCode, individual: OperationResultCode, hr: i32) -> Result {
    if overall != orcSucceeded || individual != orcSucceeded || hr < 0 {
        return Err(format!(
            "Güncelleme doğrulanamadı • 0x{hr:08X} • işlem {} • sürücü {}",
            overall.0, individual.0
        ));
    }
    Ok(())
}
fn com<T>(r: ComResult<T>) -> Result<T> {
    r.map_err(|e| format!("Windows Update • {e}"))
}
fn search(session: &IUpdateSession, online: bool) -> Result<Vec<Offer<IUpdate>>> {
    // SAFETY: objects belong to the current initialized COM apartment. Indices
    // are checked against the collection and search criteria are constant.
    unsafe {
        let searcher = com(session.CreateUpdateSearcher())?;
        com(searcher.SetOnline(online.into()))?;
        let result = com(searcher.Search(&BSTR::from(
            "IsInstalled=0 and IsHidden=0 and Type='Driver'",
        )))?;
        if com(result.ResultCode())? != orcSucceeded {
            return Err("Windows Update tüm sonuçları döndürmedi.".into());
        }
        let list = com(result.Updates())?;
        let mut offers = Vec::new();
        for i in 0..com(list.Count())? {
            let update = com(list.get_Item(i))?;
            if com(update.Type())? != utDriver {
                continue;
            }
            let id = com(update.Identity())?;
            let key = format!("{}:{}", com(id.UpdateID())?, com(id.RevisionNumber())?);
            if !super::revision(&key) {
                return Err("Geçersiz Windows Update kimliği.".into());
            }
            let allowed = com(update.EulaAccepted())?.as_bool()
                && !com(com(update.InstallationBehavior())?.CanRequestUserInput())?.as_bool();
            let title = com(update.Title())?.to_string().replace(['\r', '\n'], " ");
            offers.push(Offer {
                key,
                title,
                allowed,
                update,
            });
        }
        Ok(offers)
    }
}
fn install(session: &IUpdateSession, offer: &Offer<IUpdate>) -> Result {
    // SAFETY: select() has matched a single authorized revision in this fresh
    // search. Keep the collection alive for both synchronous operations.
    unsafe {
        let list: IUpdateCollection = com(CoCreateInstance(
            &UpdateCollection,
            None,
            CLSCTX_INPROC_SERVER,
        ))?;
        com(list.Add(&offer.update))?;
        let installer = com(session.CreateUpdateInstaller())?;
        com(installer.SetUpdates(&list))?;
        if com(installer.IsBusy())?.as_bool()
            || com(installer.RebootRequiredBeforeInstallation())?.as_bool()
        {
            return Err("Windows Update meşgul veya yeniden başlatma bekliyor.".into());
        }
        if !com(offer.update.IsDownloaded())?.as_bool() {
            let downloader = com(session.CreateUpdateDownloader())?;
            com(downloader.SetUpdates(&list))?;
            let result = com(downloader.Download())?;
            let item = com(result.GetUpdateResult(0))?;
            verify(
                com(result.ResultCode())?,
                com(item.ResultCode())?,
                com(item.HResult())?,
            )?;
        }
        let result = com(installer.Install())?;
        let item = com(result.GetUpdateResult(0))?;
        verify(
            com(result.ResultCode())?,
            com(item.ResultCode())?,
            com(item.HResult())?,
        )?;
        let note = if com(result.RebootRequired())?.as_bool() {
            " • Yeniden başlatma gerekiyor."
        } else {
            ""
        };
        println!("{} kuruldu.{note}", offer.title);
    }
    Ok(())
}
pub(super) fn run(online: bool, key: Option<&str>, json: bool) -> Result {
    let _guard = crate::wmi::Apartment::enter()?;
    // SAFETY: activation is local, and the apartment outlives session and offers.
    let session: IUpdateSession =
        com(unsafe { CoCreateInstance(&UpdateSession, None, CLSCTX_INPROC_SERVER) })?;
    let offers = search(&session, online)?;
    if let Some(id) = key {
        if !online {
            return Err("Kurulum için güncel tarama gerekli.".into());
        }
        let selected = select(&offers, id)?;
        return install(&session, &offers[selected]);
    }
    if json {
        let records = offers
            .into_iter()
            .map(|o| crate::driver_model::Update {
                key: o.key,
                title: o.title,
                allowed: o.allowed,
            })
            .collect::<Vec<_>>();
        println!(
            "{}",
            serde_json::to_string(&records).map_err(|e| e.to_string())?
        );
        return Ok(());
    }
    if offers.is_empty() {
        println!("Sürücü teklifi bulunamadı.")
    }
    for offer in offers {
        let state = if offer.allowed {
            "Kurulabilir"
        } else {
            "Windows Update üzerinden inceleyin"
        };
        println!("{}  •  {state}  •  {}", offer.key, offer.title);
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn driver_selection_is_unique_current_and_authorized() {
        let item = |allowed| Offer {
            key: "ABC:4".into(),
            title: String::new(),
            allowed,
            update: (),
        };
        assert_eq!(select(&[item(true)], "abc:4").unwrap(), 0);
        assert!(select(&[item(false)], "ABC:4").is_err());
        assert!(select(&[item(true)], "ABC:3").is_err());
        assert!(select(&[item(true), item(true)], "ABC:4").is_err());
    }
    #[test]
    fn partial_success_is_not_success() {
        assert!(verify(orcSucceeded, orcSucceeded, 0).is_ok());
        assert!(verify(orcSucceededWithErrors, orcSucceeded, 0).is_err());
        assert!(verify(orcSucceeded, orcFailed, 0).is_err());
        assert!(verify(orcSucceeded, orcSucceeded, -1).is_err());
    }
}
