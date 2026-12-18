//! 本体に組み込んだ MOD のプログラム（街・物語・軌道都市など）。
//!
//! `mods/<id>/mod.json` の id ごとに、その MOD のワールドの拡張（`crate::core::hooks::Addon`）を作る。
//! 中身はあとで足す（MOD の .py を写した物）。今はどの MOD もプログラムを持たない。

use crate::core::hooks::AddonRef;

/// 読み込んだ MOD（loaded_mods の順）のワールドの拡張を作る。作れない MOD があればエラーの一覧
pub fn world_addons(mods: &[String]) -> Result<Vec<AddonRef>, Vec<String>> {
    let _ = mods;
    Ok(vec![])
}
