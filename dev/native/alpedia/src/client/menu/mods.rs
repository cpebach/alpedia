//! MOD の情報（mods/<ID>/mod.json）：一覧・依存の解決・名前・ワールドの形を決める MOD。
//!
//! 要る：`crate::core::modmeta` の read・list_all・resolve・dependents・name_of・world_preset（担当：スクリプト）。
//! それができるまでの仮の実装（前の game/modmeta.rs と同じ動き）。できたら、ここの関数はそちらを呼ぶだけにする。

use crate::util::val::read_json;
use crate::util::{paths, Val, ValExt};

const TYPES: [&str; 2] = ["addon", "scenario"];

/// mod.json の中身（無い・読めない MOD は最低限の項目だけ）。"id"・"name"・"description"・"requires"・"exists"・"type" は必ずある
pub fn read(mod_id: &str) -> Val {
    let dp = paths::mods().join(mod_id);
    let mut meta = serde_json::json!({"id": mod_id, "name": mod_id, "description": "", "requires": [], "builtin": false});
    let mj = dp.join("mod.json");
    if mj.exists() {
        match read_json(&mj) {
            Ok(Val::Object(raw)) => {
                for (k, v) in raw {
                    meta[k] = v;
                }
            }
            Ok(_) => {}
            Err(e) => meta["error"] = Val::from(format!("mod.json が読めません: {e}")),
        }
    }
    meta["id"] = Val::from(mod_id); // フォルダの名前が ID
    let reqs: Vec<Val> = meta.list("requires").iter().filter_map(|x| x.as_str()).filter(|s| *s != mod_id).map(Val::from).collect();
    meta["requires"] = Val::Array(reqs);
    meta["exists"] = Val::from(dp.is_dir());
    if !TYPES.contains(&meta.s("type", "")) {
        meta["type"] = Val::from("addon");
    }
    meta
}

/// mods/ にある MOD の情報（kind="addon" / "scenario" でその種類だけ）。本体に入っている MOD を先に
pub fn list_all(kind: Option<&str>) -> Vec<Val> {
    let Ok(rd) = std::fs::read_dir(paths::mods()) else { return vec![] };
    let mut names: Vec<String> = rd.flatten().filter(|e| e.path().is_dir()).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    names.sort_by_key(|n| n.to_lowercase());
    let mut metas: Vec<(bool, String, String, Val)> = vec![];
    for n in names {
        if n.starts_with('.') || n.starts_with('_') {
            continue;
        }
        let m = read(&n);
        if kind.map_or(true, |k| m.s("type", "") == k) {
            let cat = match m.get("category") {
                Some(Val::String(s)) => s.clone(),
                Some(Val::Null) | None => String::new(),
                Some(v) => v.to_string(),
            };
            metas.push((!m.b("builtin", false), cat, n, m));
        }
    }
    metas.sort_by(|a, b| (a.0, &a.1, &a.2).cmp(&(b.0, &b.1, &b.2)));
    metas.into_iter().map(|x| x.3).collect()
}

/// 選んだ MOD に、依存する MOD を足して読み込む順に並べる（依存する方が先）。
/// 戻り値：(並べた MOD, 足した MOD, 見つからない MOD の [(MOD, 必要とした MOD)])
pub fn resolve(enabled: &[String]) -> (Vec<String>, Vec<String>, Vec<(String, String)>) {
    let mut chosen: Vec<String> = vec![];
    for e in enabled {
        if !chosen.contains(e) {
            chosen.push(e.clone());
        }
    }
    struct St {
        order: Vec<String>,
        added: Vec<String>,
        missing: Vec<(String, String)>,
        visiting: Vec<String>,
    }
    fn visit(st: &mut St, mid: &str, parent: Option<&str>, chosen: &[String]) {
        if st.order.iter().any(|x| x == mid) {
            return;
        }
        let meta = read(mid);
        if !meta.b("exists", false) {
            match parent {
                Some(p) => st.missing.push((mid.to_string(), p.to_string())),
                None => st.order.push(mid.to_string()), // 選ばれているが無い：読み込みのときにエラーにする
            }
            return;
        }
        if st.visiting.iter().any(|x| x == mid) {
            return; // 循環：そのまま並べる
        }
        st.visiting.push(mid.to_string());
        for r in meta.list("requires").iter().filter_map(|x| x.as_str()) {
            visit(st, r, Some(mid), chosen);
        }
        // "after"：一緒に選ばれていれば先に読み込む MOD（足しはしない）
        for a in meta.list("after").iter().filter_map(|x| x.as_str()) {
            if chosen.iter().any(|x| x == a) {
                visit(st, a, None, chosen);
            }
        }
        st.visiting.retain(|x| x != mid);
        if !st.order.iter().any(|x| x == mid) {
            st.order.push(mid.to_string());
            if !chosen.iter().any(|x| x == mid) {
                st.added.push(mid.to_string());
            }
        }
    }
    let mut st = St { order: vec![], added: vec![], missing: vec![], visiting: vec![] };
    for m in &chosen {
        visit(&mut st, m, None, &chosen);
    }
    (st.order, st.added, st.missing)
}

/// selected の中で mod_id を（間接的にでも）必要とする MOD
pub fn dependents(mod_id: &str, selected: &[String]) -> Vec<String> {
    selected.iter().filter(|m| m.as_str() != mod_id && resolve(&[(*m).clone()]).0.iter().any(|x| x == mod_id)).cloned().collect()
}

/// MOD の表示名
pub fn name_of(mod_id: &str) -> String {
    read(mod_id).s("name", mod_id).to_string()
}

/// 選んだ MOD のうち、ワールドの形を決めるもの（最初の 1 つ）：(MOD の ID, world の設定)
pub fn world_preset(mods: &[String]) -> Option<(String, Val)> {
    mods.iter().find_map(|m| {
        let meta = read(m);
        meta.get("world").filter(|w| w.is_object()).map(|w| (m.clone(), w.clone()))
    })
}
