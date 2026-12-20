//! MOD の情報（mods/<ID>/mod.json）：メニューが使う形にした `crate::core::modmeta` の入口。

use crate::core::modmeta;
use crate::util::Val;

/// mod.json の中身（`modmeta::read`）
pub fn read(mod_id: &str) -> Val {
    Val::Object(modmeta::read(mod_id, None))
}

/// mods/ にある MOD の情報（kind="addon" / "scenario" でその種類だけ）。本体に入っている MOD を先に
pub fn list_all(kind: Option<&str>) -> Vec<Val> {
    modmeta::list_all(None, kind).into_iter().map(Val::Object).collect()
}

/// 選んだ MOD に依存する MOD を足して並べる。(並べた MOD, 足した MOD, 見つからない MOD の [(MOD, 必要とした MOD)])
pub fn resolve(enabled: &[String]) -> (Vec<String>, Vec<String>, Vec<(String, String)>) {
    let r = modmeta::resolve(enabled, None);
    (r.order, r.added, r.missing)
}

/// selected の中で mod_id を（間接的にでも）必要とする MOD
pub fn dependents(mod_id: &str, selected: &[String]) -> Vec<String> {
    modmeta::dependents(mod_id, selected, None)
}

/// MOD の表示名
pub fn name_of(mod_id: &str) -> String {
    modmeta::name_of(mod_id, None)
}

/// 選んだ MOD のうち、ワールドの形を決めるもの（最初の 1 つ）：(MOD の ID, world の設定)
pub fn world_preset(mods: &[String]) -> Option<(String, Val)> {
    modmeta::world_preset(mods, None).map(|(id, w)| (id, Val::Object(w)))
}
