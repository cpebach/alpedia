//! MOD の情報（mods/<MOD名>/mod.json）と、MOD どうしの依存関係。担当：スクリプト。
//!
//! mod.json の項目：
//!     id / name / version / description
//!     builtin     本体に入っている MOD（一覧で先に並べる）
//!     requires    一緒に読み込む必要がある MOD の ID のリスト（無ければ読み込みのときに足す）
//!     after       一緒に選ばれていれば先に読み込む MOD（足しはしない）
//!     world       この MOD を選んで「新しいワールド」を作ると、ワールドをこの形で作る（シナリオなど）
//!     category    一覧の分け方（省略可）
//!     type        "scenario"（シナリオ）・"addon"（要素を足す MOD。省略時）・"assets"（素材の置き場）
//!
//! MOD のプログラムは本体に入っている（`crate::mods` が id で引く）。ここは mod.json だけを読む。
//! 設定ファイルの読み書きは `crate::util::config`。

use std::path::{Path, PathBuf};

use crate::util::val::read_json;
use crate::util::{paths, Dict, Val, ValExt};

pub const TYPES: [&str; 3] = ["addon", "scenario", "assets"];

/// MOD（定義・プログラム・テクスチャ）や、ワールドが使っている MOD の中身に問題があり、ワールドを始められない
#[derive(Clone, Debug, PartialEq)]
pub struct ModLoadError {
    pub errors: Vec<String>,
}

impl std::fmt::Display for ModLoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "MOD の読み込みでエラーがあります:\n{}", self.errors.join("\n"))
    }
}

impl std::error::Error for ModLoadError {}

fn root(mods_dir: Option<&Path>) -> PathBuf {
    match mods_dir {
        Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
        _ => paths::mods(),
    }
}

/// mod.json の中身（無い・読めない MOD は最低限の項目だけ）。id・name・description・requires・builtin・exists・type は必ずある
pub fn read(mod_id: &str, mods_dir: Option<&Path>) -> Dict {
    let dp = root(mods_dir).join(mod_id);
    let mut meta = Dict::new();
    meta.insert("id".into(), Val::from(mod_id));
    meta.insert("name".into(), Val::from(mod_id));
    meta.insert("description".into(), Val::from(""));
    meta.insert("requires".into(), Val::Array(vec![]));
    meta.insert("builtin".into(), Val::Bool(false));
    let mj = dp.join("mod.json");
    if mj.exists() {
        match read_json(&mj) {
            Ok(Val::Object(raw)) => {
                for (k, v) in raw {
                    meta.insert(k, v);
                }
            }
            Ok(_) => {}
            Err(e) => {
                meta.insert("error".into(), Val::from(format!("mod.json が読めません: {e}")));
            }
        }
    }
    meta.insert("id".into(), Val::from(mod_id)); // フォルダの名前が ID
    let reqs: Vec<Val> = meta.list("requires").iter().filter_map(|x| x.as_str()).filter(|s| *s != mod_id).map(Val::from).collect();
    meta.insert("requires".into(), Val::Array(reqs));
    meta.insert("exists".into(), Val::Bool(dp.is_dir()));
    let ok = meta.get("type").and_then(|t| t.as_str()).map_or(false, |t| TYPES.contains(&t));
    if !ok {
        meta.insert("type".into(), Val::from("addon"));
    }
    meta
}

/// mods/ にある MOD の情報のリスト（kind="addon" / "scenario" でその種類だけ）。本体に入っている MOD を先に
pub fn list_all(mods_dir: Option<&Path>, kind: Option<&str>) -> Vec<Dict> {
    let rp = root(mods_dir);
    let mut names: Vec<String> = std::fs::read_dir(&rp)
        .map(|it| it.filter_map(|e| e.ok()).filter(|e| e.path().is_dir()).map(|e| e.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    #[cfg(windows)]
    names.sort_by_key(|n| n.to_lowercase());
    #[cfg(not(windows))]
    names.sort();
    let mut metas: Vec<(bool, String, String, Dict)> = Vec::new();
    for n in names {
        if n.starts_with('.') || n.starts_with('_') {
            continue;
        }
        let m = read(&n, Some(&rp));
        if kind.map_or(true, |k| m.s("type", "") == k) {
            let builtin = m.b("builtin", false);
            let cat = m.get("category").map(crate::script::pyfmt::py_str).unwrap_or_default();
            metas.push((!builtin, cat, n, m));
        }
    }
    metas.sort_by(|a, b| (a.0, &a.1, &a.2).cmp(&(b.0, &b.1, &b.2)));
    metas.into_iter().map(|x| x.3).collect()
}

pub fn is_scenario(mod_id: &str, mods_dir: Option<&Path>) -> bool {
    read(mod_id, mods_dir).s("type", "") == "scenario"
}

/// 依存を足した並び
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Resolved {
    /// 読み込む順（依存する方が先）
    pub order: Vec<String>,
    /// 足した MOD
    pub added: Vec<String>,
    /// 見つからない MOD：(MOD, 必要とした MOD)
    pub missing: Vec<(String, String)>,
}

/// 選んだ MOD に、依存する MOD を足して読み込む順に並べる（依存する方が先）
pub fn resolve(enabled: &[String], mods_dir: Option<&Path>) -> Resolved {
    let mut chosen: Vec<String> = Vec::new();
    for e in enabled {
        if !chosen.contains(e) {
            chosen.push(e.clone());
        }
    }
    struct St {
        r: Resolved,
        visiting: Vec<String>,
    }
    fn visit(st: &mut St, mid: &str, parent: Option<&str>, chosen: &[String], md: Option<&Path>) {
        if st.r.order.iter().any(|x| x == mid) {
            return;
        }
        let meta = read(mid, md);
        if !meta.b("exists", false) {
            match parent {
                Some(p) => st.r.missing.push((mid.to_string(), p.to_string())),
                None => st.r.order.push(mid.to_string()), // 選ばれているが無い：読み込みのときにエラーにする
            }
            return;
        }
        if st.visiting.iter().any(|x| x == mid) {
            return; // 循環：そのまま並べる
        }
        st.visiting.push(mid.to_string());
        for r in meta.list("requires").iter().filter_map(|x| x.as_str()) {
            visit(st, r, Some(mid), chosen, md);
        }
        // "after"：一緒に選ばれていれば先に読み込む MOD（足しはしない。A-27）
        for a in meta.list("after").iter().filter_map(|x| x.as_str()) {
            if chosen.iter().any(|x| x == a) {
                visit(st, a, None, chosen, md);
            }
        }
        st.visiting.retain(|x| x != mid);
        if !st.r.order.iter().any(|x| x == mid) {
            st.r.order.push(mid.to_string());
            if !chosen.iter().any(|x| x == mid) {
                st.r.added.push(mid.to_string());
            }
        }
    }
    let mut st = St { r: Resolved::default(), visiting: Vec::new() };
    for m in &chosen {
        visit(&mut st, m, None, &chosen, mods_dir);
    }
    st.r
}

/// selected の中で mod_id を（間接的にでも）必要とする MOD
pub fn dependents(mod_id: &str, selected: &[String], mods_dir: Option<&Path>) -> Vec<String> {
    selected.iter()
        .filter(|m| *m != mod_id && resolve(&[(*m).clone()], mods_dir).order.iter().any(|x| x == mod_id))
        .cloned().collect()
}

/// MOD の表示名
pub fn name_of(mod_id: &str, mods_dir: Option<&Path>) -> String {
    let m = read(mod_id, mods_dir);
    m.get("name").map(crate::script::pyfmt::py_str).unwrap_or_else(|| mod_id.to_string())
}

/// 選んだ MOD のうち、ワールドの形を決めるもの（最初の1つ）：(MOD の ID, world の設定)
pub fn world_preset(mods: &[String], mods_dir: Option<&Path>) -> Option<(String, Dict)> {
    for m in mods {
        if let Some(Val::Object(w)) = read(m, mods_dir).get("world") {
            return Some((m.clone(), w.clone()));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("alpedia_modmeta_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    fn put(d: &Path, id: &str, json: &str) {
        std::fs::create_dir_all(d.join(id)).unwrap();
        std::fs::write(d.join(id).join("mod.json"), json).unwrap();
    }

    #[test]
    fn read_and_resolve() {
        let d = tmp("resolve");
        put(&d, "a", r#"{"name": "A", "requires": ["b", "a", "gone"]}"#);
        put(&d, "b", r#"{"type": "scenario", "builtin": true, "world": {"main": "gaia"}}"#);
        put(&d, "c", r#"{"after": ["a"]}"#);
        std::fs::create_dir_all(d.join("m9")).unwrap();
        put(&d, "bad", "{not json");
        let a = read("a", Some(&d));
        assert_eq!(a["requires"], serde_json::json!(["b", "gone"]));
        assert_eq!(a["type"], "addon");
        assert_eq!(read("m9", Some(&d))["type"], "addon", "type が無ければ addon");
        assert!(read("bad", Some(&d)).get("error").is_some());
        assert!(is_scenario("b", Some(&d)));
        let r = resolve(&["c".into(), "a".into()], Some(&d));
        assert_eq!(r.order, vec!["b", "a", "c"]);
        assert_eq!(r.added, vec!["b"]);
        assert_eq!(r.missing, vec![("gone".to_string(), "a".to_string())]);
        assert_eq!(dependents("b", &["a".into(), "c".into()], Some(&d)), vec!["a"]);
        assert_eq!(name_of("a", Some(&d)), "A");
        assert_eq!(world_preset(&["a".into(), "b".into()], Some(&d)).unwrap().0, "b");
        let sc: Vec<String> = list_all(Some(&d), Some("scenario")).iter().map(|m| m.s("id", "").to_string()).collect();
        assert_eq!(sc, vec!["b"]);
        let all: Vec<String> = list_all(Some(&d), None).iter().map(|m| m.s("id", "").to_string()).collect();
        assert_eq!(all[0], "b", "本体に入っている MOD が先");
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(ModLoadError { errors: vec!["x".into()] }.to_string(), "MOD の読み込みでエラーがあります:\nx");
    }
}
