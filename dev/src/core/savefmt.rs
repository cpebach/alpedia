//! セーブデータの決まった形（保存形式）。担当：ワールド。
//!
//! saves/<ワールド名>/ の各ファイルに入れてよい項目と型をここで決める。読み込み時に check_* で調べ、
//! 形が違う所はログに出す（読める所は読む）。機器の状態の中身は devstate.rs で決める。
//! 形式を変えたら FORMAT を上げる（前の形式のセーブの読み替えはしない。後方互換は持たない）。

use crate::util::Val;

/// 3: クリエイティブ／サバイバル・街の ON/OFF を world.json ではなく MOD（mods.json）で決める
pub const FORMAT: i64 = 3;

#[derive(Clone, Copy, PartialEq)]
enum T {
    Int,
    Num,
    Str,
    Bool,
    Dict,
    List,
    ListOrNone,
    /// dict か false（惑星の公転）
    DictOrFalse,
}

impl T {
    fn ok(self, v: &Val) -> bool {
        let is_int = v.as_i64().is_some() || v.as_u64().is_some();
        match self {
            T::Int => is_int,
            T::Num => v.is_number(),
            T::Str => v.is_string(),
            T::Bool => v.is_boolean(),
            T::Dict => v.is_object(),
            T::List => v.is_array(),
            T::ListOrNone => v.is_array() || v.is_null(),
            T::DictOrFalse => v.is_object() || *v == Val::Bool(false),
        }
    }
}

const WORLD: &[(&str, T)] = &[
    ("format", T::Int), ("name", T::Str), ("voxel_size", T::Num), ("gravity_scale", T::Num), ("cleanup", T::Dict),
    ("player", T::Str), ("summary", T::Dict), ("planets", T::List), ("time", T::Num), ("full_rigid", T::Bool), ("tutorial", T::Bool),
    ("starter_sample", T::Bool), ("mode", T::Str),
    // 地形・街を決めるシード値（無ければ惑星の定義の seed のまま）
    ("seed", T::Int),
    // 街・村・大都市・線路・道路を作るか（crate::land）
    ("towns", T::Bool),
    // buildkit.ensure が MOD ごとに作った建物の ID（C-05）
    ("blocks", T::Dict),
    // マップ：訪れた場所の id → 初めて訪れた時刻（A-27）
    ("visited", T::Dict),
    // 休んだベッド：遊ぶ人の名前 → {c: 構築物の ID, cell}（A-31）
    ("beds", T::Dict),
];
const CLEANUP: &[(&str, T)] = &[("enabled", T::Bool), ("distance", T::Num), ("seconds", T::Num), ("max_vertices", T::Int),
                                ("check_interval", T::Num)];
const PLANET: &[(&str, T)] = &[("def", T::Str), ("position", T::List), ("craters", T::List), ("felled", T::List), ("override", T::Dict),
                               ("orbit", T::DictOrFalse)];
const CONSTRUCT_REQUIRED: &[(&str, T)] = &[("id", T::Str), ("name", T::Str), ("voxel_size", T::Num), ("voxels", T::List)];
const CONSTRUCT_OPTIONAL: &[(&str, T)] = &[("links", T::List), ("extras", T::List), ("storage", T::Dict), ("cavity_air", T::List),
                                           ("vertices", T::List), ("rest", T::List), ("anchor", T::Str), ("soft_ok", T::Bool)];
const DEVICE: &[(&str, T)] = &[("def", T::Str), ("dir", T::Int), ("name", T::Str), ("state", T::Dict)];
const SPAWN: &[(&str, T)] = &[("position", T::List), ("rotation", T::List), ("velocity", T::List), ("angular_velocity", T::List)];
const PLAYER: &[(&str, T)] = &[("position", T::List), ("velocity", T::List), ("inventory", T::Dict), ("seated", T::ListOrNone),
                               ("jetpack", T::Bool), ("def", T::Str), ("starter_given", T::Bool), ("credits_given", T::Bool),
                               ("hotbar", T::ListOrNone), ("look", T::List), ("pitch", T::Num)];

fn type_name(v: &Val) -> &'static str {
    match v {
        Val::Null => "NoneType",
        Val::Bool(_) => "bool",
        Val::Number(n) if n.is_f64() => "float",
        Val::Number(_) => "int",
        Val::String(_) => "str",
        Val::Array(_) => "list",
        Val::Object(_) => "dict",
    }
}

fn keys(d: &Val, spec: &[(&str, T)], wh: &str, required: &[&str], extra: &[String]) -> Vec<String> {
    let Some(d) = d.as_object() else {
        return vec![format!("{wh}: 辞書ではありません")];
    };
    let mut bad = vec![];
    for k in required {
        if !d.contains_key(*k) {
            bad.push(format!("{wh}: '{k}' がありません"));
        }
    }
    for (k, v) in d {
        let Some(&(_, t)) = spec.iter().find(|(n, _)| n == k) else {
            if !extra.iter().any(|e| e == k) {
                bad.push(format!("{wh}: 知らない項目 '{k}'"));
            }
            continue;
        };
        if !t.ok(v) {
            bad.push(format!("{wh}: '{k}' の型が違います（{}）", type_name(v)));
        }
    }
    bad
}

/// world.json を調べる（extra_keys：MOD の settings_keys）
pub fn check_world(s: &Val, extra_keys: &[String]) -> Vec<String> {
    let mut bad = keys(s, WORLD, "world.json", &["planets"], extra_keys);
    if let Some(c) = s.get("cleanup").filter(|c| c.is_object()) {
        bad.extend(keys(c, CLEANUP, "world.json cleanup", &[], &[]));
    }
    if let Some(Val::Array(pl)) = s.get("planets") {
        for (i, p) in pl.iter().enumerate() {
            bad.extend(keys(p, PLANET, &format!("world.json planets[{i}]"), &["def"], &[]));
        }
    }
    bad
}

/// constructs.json の 1 つを調べる
pub fn check_construct(d: &Val) -> Vec<String> {
    let id = d.get("id").map(|v| v.as_str().map(|s| s.to_string()).unwrap_or_else(|| v.to_string())).unwrap_or_else(|| "?".into());
    let wh = format!("構築物 {id}");
    let spec: Vec<(&str, T)> = CONSTRUCT_REQUIRED.iter().chain(CONSTRUCT_OPTIONAL.iter()).copied().collect();
    let req: Vec<&str> = CONSTRUCT_REQUIRED.iter().map(|x| x.0).collect();
    let mut bad = keys(d, &spec, &wh, &req, &[]);
    let Some(Val::Array(vox)) = d.get("voxels") else { return bad };
    let dreq: Vec<&str> = DEVICE.iter().map(|x| x.0).collect();
    for (j, v) in vox.iter().enumerate() {
        let ok = match v.as_array() {
            Some(l) if l.len() == 5 => (0..3).all(|k| T::Int.ok(&l[k])) && l[3].is_string(),
            _ => false,
        };
        if !ok {
            bad.push(format!("{wh} voxels[{j}]: [x, y, z, 素材, 機器] の形ではありません"));
            continue;
        }
        let dev = &v.as_array().unwrap()[4];
        if !dev.is_null() {
            bad.extend(keys(dev, DEVICE, &format!("{wh} voxels[{j}] 機器"), &dreq, &[]));
        }
    }
    bad
}

/// spawn.json を調べる
pub fn check_spawn(sp: &Val) -> Vec<String> {
    let mut bad = vec![];
    if let Some(o) = sp.as_object() {
        for (cid, d) in o {
            bad.extend(keys(d, SPAWN, &format!("spawn.json {cid}"), &[], &[]));
        }
    }
    bad
}

/// player.json を調べる
pub fn check_player(d: &Val) -> Vec<String> {
    keys(d, PLAYER, "player.json", &[], &[])
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn world_checks() {
        assert!(check_world(&json!({"planets": [{"def": "terra", "position": [0, 0, 0]}], "time": 1.5}), &[]).is_empty());
        let bad = check_world(&json!({"time": "x", "zzz": 1}), &[]);
        assert_eq!(bad.len(), 3, "{bad:?}");
        assert!(check_world(&json!({"planets": [], "city": {}}), &["city".to_string()]).is_empty());
        assert_eq!(check_world(&json!({"planets": [{"def": "a", "orbit": true}]}), &[]).len(), 1);
        assert!(check_world(&json!({"planets": [{"def": "a", "orbit": false}]}), &[]).is_empty());
        // bool は数ではない
        assert_eq!(check_world(&json!({"planets": [], "time": true}), &[]).len(), 1);
    }
    #[test]
    fn construct_checks() {
        let ok = json!({"id": "a", "name": "n", "voxel_size": 0.5, "voxels": [[0, 0, 0, "steel", null],
                        [1, 0, 0, "steel", {"def": "seat", "dir": 4, "name": "", "state": {}}]]});
        assert!(check_construct(&ok).is_empty());
        let bad = json!({"id": "a", "name": "n", "voxel_size": 0.5, "voxels": [[0, 0, "steel", null], [0, 0, 0, "s", {"def": 1}]]});
        assert_eq!(check_construct(&bad).len(), 5, "{:?}", check_construct(&bad));
        assert!(check_player(&json!({"position": [0, 0, 0], "seated": null, "hotbar": null})).is_empty());
        assert_eq!(check_spawn(&json!({"a": {"position": [0, 0, 0], "foo": 1}})).len(), 1);
    }
}
