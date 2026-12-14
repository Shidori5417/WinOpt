//! Elevation carries a selection only. The new window must audit and ask again.
use crate::panels::State;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;

pub const FLAG: &str = "--resume-catalog";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Selection {
    catalog: String,
    ids: BTreeSet<String>,
    game: Option<String>,
}
const LIMIT: usize = 24000;
pub fn encode(cat: &Value, state: &State) -> Option<String> {
    let data = Selection {
        catalog: cat["id"].as_str()?.into(),
        ids: state.selected.clone(),
        game: state.game_exe.clone(),
    };
    let token = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&data).ok()?);
    (token.len() <= LIMIT).then_some(token)
}

pub fn restore(token: &str, cats: &mut [Option<Value>], states: &mut [State]) -> Option<usize> {
    if token.len() > LIMIT {
        return None;
    }
    let data: Selection = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(token).ok()?).ok()?;
    let page = (2..=7).find(|&i| {
        cats.get(i)
            .and_then(Option::as_ref)
            .is_some_and(|c| c["id"] == data.catalog)
    })?;
    let cat = cats[page].as_ref()?;
    let mut items = cat["tweaks"].as_array()?.clone();
    if let Some(path) = &data.game {
        let file = std::path::Path::new(path);
        if page != 4
            || path.contains('\0')
            || file
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir))
            || !file.is_absolute()
            || !matches!(file.components().next(),Some(std::path::Component::Prefix(p)) if matches!(p.kind(),std::path::Prefix::Disk(_)))
            || !file
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("exe"))
        {
            return None;
        }
        items.extend(crate::tweak_report::gpu_cards(path));
    }
    let mut groups = BTreeSet::new();
    for id in &data.ids {
        let item = items.iter().find(|t| t["id"] == *id)?;
        if let Some(group) = item["exclusiveGroup"].as_str()
            && !groups.insert(group)
        {
            return None;
        }
    }
    let state = states.get_mut(page)?;
    if data.game.is_some() {
        state.select_game(cats[page].as_mut()?, data.game);
    }
    state.selected = data.ids;
    state.scan_due = true;
    Some(page)
}

pub struct Choice {
    pub page: usize,
    pub restricted: Vec<String>,
    pub local: Vec<String>,
}
impl Choice {
    pub fn from_selection(page: usize, cat: &Value, state: &State) -> Result<Self, String> {
        let rows = state.audit.as_ref().ok_or("Önce ayarları tarayın.")?;
        let mut choice = Self {
            page,
            restricted: vec![],
            local: vec![],
        };
        let items = cat["tweaks"].as_array().ok_or("Katalog okunamadı.")?;
        if state.selected.len() > 1
            && items.iter().any(|item| {
                item["id"]
                    .as_str()
                    .is_some_and(|id| state.selected.contains(id))
                    && item["actions"]
                        .as_array()
                        .is_some_and(|a| a.iter().any(|v| v["type"] == "powerPlan"))
            })
        {
            return Err("Güç planını diğer ayarlardan ayrı uygulayın.".into());
        }
        for id in &state.selected {
            let row = rows
                .get(id)
                .filter(|r| r.available())
                .ok_or("Seçim değişti. Yeniden tarayın.")?;
            if !row.pending() {
                continue;
            }
            if row.admin {
                let name = items
                    .iter()
                    .find(|t| t["id"] == *id)
                    .and_then(|t| t["title"].as_str())
                    .unwrap_or(id);
                choice.restricted.push(name.to_owned());
            } else {
                choice.local.push(id.clone());
            }
        }
        if choice.restricted.is_empty() && choice.local.is_empty() {
            return Err("Seçilen ayarlar zaten uygulanmış.".into());
        }
        Ok(choice)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{pages::PAGES, panels::catalog, tweak_report::Row};
    fn fresh() -> (Vec<Option<Value>>, Vec<State>) {
        (
            (0..8).map(catalog).collect(),
            (0..8).map(State::new).collect(),
        )
    }
    #[test]
    fn resume_only_carries_selection() {
        let (mut cats, mut states) = fresh();
        let mut original = State::new(4);
        original.game_exe = Some(r"C:\Oyunlar\Çığ ve Göl.EXE".into());
        original.selected.insert("gaming.gpu.2".into());
        original.skip_point = true;
        original.restart = true;
        let token = encode(cats[4].as_ref().unwrap(), &original).unwrap();
        assert!(!token.contains(' '));
        assert_eq!(restore(&token, &mut cats, &mut states), Some(4));
        let s = &states[4];
        assert_eq!(s.selected, original.selected);
        assert_eq!(s.game_exe, original.game_exe);
        assert!(s.scan_due && s.audit.is_none() && !s.skip_point && !s.restart);
        assert!(Choice::from_selection(4, cats[4].as_ref().unwrap(), s).is_err());
    }
    #[test]
    fn bad_handoff_cannot_modify_catalog_or_state() {
        let (mut cats, mut states) = fresh();
        let before = cats.clone();
        for value in [
            serde_json::json!({"catalog":"gaming","ids":["gaming.mode.on"],"yes":true}),
            serde_json::json!({"catalog":"gaming","ids":["--yes"]}),
            serde_json::json!({"catalog":"gaming","ids":["gaming.gpu.2"]}),
            serde_json::json!({"catalog":"gaming","ids":["gaming.gpu.2","gaming.gpu.1"],"game":r"C:\game.exe"}),
            serde_json::json!({"catalog":"gaming","ids":[],"game":r"\\server\share\game.exe"}),
            serde_json::json!({"catalog":"gaming","ids":[],"game":r"C:\bin\..\game.exe"}),
            serde_json::json!({"catalog":"gizlilik","ids":[],"game":r"C:\game.exe"}),
        ] {
            let token = URL_SAFE_NO_PAD.encode(value.to_string());
            assert_eq!(restore(&token, &mut cats, &mut states), None);
        }
        assert_eq!(
            restore(&"a".repeat(LIMIT + 1), &mut cats, &mut states),
            None
        );
        assert_eq!(cats, before);
        assert!(
            states
                .iter()
                .all(|s| s.selected.is_empty() && s.game_exe.is_none())
        );
    }
    #[test]
    fn local_preview_preserves_original_selection() {
        let cat = catalog(6).unwrap();
        let mut state = State::new(6);
        let mut rows = crate::tweak_report::Audit::new();
        let items = cat["tweaks"].as_array().unwrap();
        for (n, item) in items.iter().take(3).enumerate() {
            let id = item["id"].as_str().unwrap().to_string();
            state.selected.insert(id.clone());
            rows.insert(
                id,
                Row {
                    admin: n != 0,
                    total: 2,
                    applied: n,
                    error: None,
                },
            );
        }
        state.audit = Some(rows);
        let choice = Choice::from_selection(6, &cat, &state).unwrap();
        assert_eq!(choice.restricted.len(), 1);
        let args = state
            .command_with_ids(6, PAGES[6].actions[3].1, choice.local)
            .unwrap();
        assert_eq!(
            args[args.iter().position(|v| v == "--only").unwrap() + 1],
            items[0]["id"]
        );
        assert_eq!(state.selected.len(), 3);
    }
}
