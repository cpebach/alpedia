//! 本体に組み込んだ MOD のプログラム（街・物語・軌道都市など。前の mods/<id>/code/*.py）。
//!
//! `mods/<id>/mod.json` の id ごとに、ワールド側の拡張（`crate::core::hooks::Addon`）と
//! 画面側の拡張（`crate::client::addon::ClientAddon`）を作る。MOD のデータ（mod.json・defs・textures・sounds・movies）は
//! 今までどおり `mods/<id>/` に置く。プログラムだけがここ（`src/mods/<id>/`）にある。
//!
//! 新しい MOD のプログラムを足すときは、`src/mods/<id>/mod.rs` を作り、下の [`ENTRIES`] に 1 行足す。

pub mod amatsu;
pub mod city;
pub mod cute_motions;
pub mod earth;
pub mod lunaport;
pub mod megalopolis;
pub mod scenario_blocks;
pub mod scene_view;
pub mod skinmodel;
pub mod soredemo_cast;
pub mod story;

use crate::client::addon::{ClientAddon, ClientCx};
use crate::core::hooks::AddonRef;

/// 組み込みの MOD のプログラム
pub struct ModEntry {
    /// mod.json の id
    pub id: &'static str,
    /// ワールド側の拡張を作る（無ければ None）
    pub world: Option<fn() -> Result<AddonRef, String>>,
    /// 画面側の拡張を作る（無ければ None）
    pub client: Option<fn(&mut ClientCx<'_>) -> Result<Box<dyn ClientAddon>, String>>,
}

/// 組み込みの MOD の一覧（MOD の担当がここに足す）
pub const ENTRIES: &[ModEntry] = &[
    ModEntry { id: "city", world: Some(city::world_addon), client: Some(city::client_addon) },
    ModEntry { id: "story", world: Some(story::world_addon), client: Some(story::client_addon) },
    ModEntry { id: "amatsu", world: Some(amatsu::world_addon), client: Some(amatsu::client_addon) },
    ModEntry { id: "lunaport", world: Some(lunaport::world_addon), client: Some(lunaport::client_addon) },
    ModEntry { id: "scenario_blocks", world: Some(scenario_blocks::world_addon), client: Some(scenario_blocks::client::client_addon) },
    ModEntry { id: "soredemo_cast", world: Some(soredemo_cast::world_addon), client: Some(soredemo_cast::client::client_addon) },
    ModEntry { id: "cute_motions", world: Some(cute_motions::world_addon), client: Some(cute_motions::client_addon) },
    ModEntry { id: "megalopolis", world: Some(megalopolis::world_addon), client: Some(megalopolis::client_addon) },
    ModEntry { id: "earth", world: Some(earth::world_addon), client: None },
    ModEntry { id: "skinmodel(dummy)", world: Some(skinmodel::world_addon), client: Some(skinmodel::client_addon) },
];

fn entry(id: &str) -> Option<&'static ModEntry> {
    ENTRIES.iter().find(|e| e.id == id)
}

/// 読み込んだ MOD（loaded_mods の順）のワールドの拡張を作る。作れない MOD があればエラーの一覧
pub fn world_addons(mods: &[String]) -> Result<Vec<AddonRef>, Vec<String>> {
    let mut out = vec![];
    let mut errs = vec![];
    for m in mods {
        if let Some(f) = entry(m).and_then(|e| e.world) {
            match f() {
                Ok(a) => out.push(a),
                Err(e) => errs.push(format!("{m}: {e}")),
            }
        }
    }
    if errs.is_empty() {
        Ok(out)
    } else {
        Err(errs)
    }
}

/// 読み込んだ MOD の画面側の拡張を作る（作れなかった物はログに出して飛ばす）
pub fn client_addons(mods: &[String], cx: &mut ClientCx<'_>) -> Vec<Box<dyn ClientAddon>> {
    let mut out = vec![];
    for m in mods {
        if let Some(f) = entry(m).and_then(|e| e.client) {
            match f(cx) {
                Ok(a) => out.push(a),
                Err(e) => log::error!(target: "mods", "MOD {m} の画面側を作れません: {e}"),
            }
        }
    }
    out
}
