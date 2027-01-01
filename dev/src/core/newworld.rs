//! 新しいワールドを作る（空のワールド・MOD が形を決めるワールド）と、チュートリアルの舞台の中身。担当：スクリプト。
//!
//! シナリオ（物語のチュートリアル）は「シナリオモード」の MOD（mods/story）として遊ぶ。
//! 新しいワールドを作るときにその MOD を選ぶと、MOD の mod.json の "world" の形（惑星・ワールドの設定）で作り、
//! 最初に読み込んだときに MOD が舞台（構築物・スクリプト）を作る。舞台で使う装置（棒の姿勢制御・ドローン）の
//! ボクセルとブロックプログラムはここ（看板・スクリプトの文は `content`）。

use std::path::PathBuf;

use serde_json::json;

use crate::core::content::SCRIPT_README;
use crate::core::modmeta;
use crate::core::objio::Voxel;
use crate::core::world::World;
use crate::script::blocks;
use crate::util::v3;
use crate::util::val::{merge, read_json};
use crate::util::{paths, Dict, Val};

pub const STORY_MOD: &str = "story";
/// 初めて起動したときに作るシナリオのワールドの名前
pub const SCENARIO_WORLD: &str = "scenario";

fn dumps(v: &Val) -> String {
    let mut buf = Vec::new();
    let mut ser = serde_json::Serializer::with_formatter(&mut buf, serde_json::ser::PrettyFormatter::with_indent(b" "));
    let _ = serde::Serialize::serialize(v, &mut ser);
    String::from_utf8(buf).unwrap_or_default()
}

fn write(p: &std::path::Path, s: &str) -> Result<(), String> {
    std::fs::write(p, s).map_err(|e| format!("{}: {e}", p.display()))
}

/// world.json の中身を作る（ファイルには書かない）。mods は依存を足した後の物
pub fn world_settings(name: &str, mods: &[String], settings_patch: Option<&Dict>, planet: &str) -> Dict {
    let ds = crate::core::world::default_settings();
    let mut s = ds.clone();
    s.insert("name".into(), Val::from(name));
    s.insert("format".into(), Val::from(crate::core::savefmt::FORMAT));
    s.insert("planets".into(), Val::Array(crate::core::world::default_bodies(planet, true, true)));
    let mut patch = settings_patch.cloned().unwrap_or_default();
    if let Some((pre_id, preset)) = modmeta::world_preset(mods, None) {
        log::info!(target: "newworld", "MOD '{pre_id}' のワールドの形で作ります");
        match preset.get("planets") {
            Some(Val::Array(pp)) => {
                s.insert("planets".into(), Val::Array(pp.clone()));
            }
            _ => {
                let main = preset.get("main").and_then(|m| m.as_str()).unwrap_or("earth");
                let moon = preset.get("moon").map_or(true, crate::util::val::truthy);
                let ast = preset.get("asteroids").map_or(true, crate::util::val::truthy);
                let mut b = Val::Array(crate::core::world::default_bodies(main, moon, ast));
                if let Some(mo @ Val::Object(_)) = preset.get("main_override") {
                    if let Some(Val::Object(first)) = b.get_mut(0) {
                        first.insert("override".into(), mo.clone());
                    }
                }
                s.insert("planets".into(), b);
            }
        }
        for k in ["voxel_size", "gravity_scale"] {
            patch.remove(k); // 舞台はこの大きさで作ってある
        }
        if preset.get("fixed_terrain").map_or(false, crate::util::val::truthy) {
            patch.remove("seed"); // 舞台はこの地形に合わせて作ってある
        }
        let cl = patch.remove("cleanup");
        let pset = preset.get("settings").and_then(|x| x.as_object()).cloned().unwrap_or_default();
        let pset_cl = pset.get("cleanup").map_or(false, crate::util::val::truthy);
        if pset.contains_key("towns") {
            patch.remove("towns"); // 街の有無も舞台が決める
        }
        for (k, v) in pset {
            s.insert(k, v);
        }
        if let (Some(Val::Object(cl)), false) = (cl.filter(crate::util::val::truthy), pset_cl) {
            let c = crate::util::val::obj_mut(&mut s, "cleanup");
            for (k, v) in cl {
                c.insert(k, v);
            }
        }
    } else if let Some(cl) = patch.remove("cleanup") {
        if let Val::Object(cl) = cl {
            let c = crate::util::val::obj_mut(&mut s, "cleanup");
            for (k, v) in cl {
                c.insert(k, v);
            }
        }
    }
    for (k, v) in patch {
        s.insert(k, v);
    }
    // 自動削除の設定は既定値に重ねる（足りない項目を埋める）
    let base_cl = ds.get("cleanup").cloned().unwrap_or_else(|| json!({}));
    let cur_cl = s.get("cleanup").cloned().unwrap_or_else(|| json!({}));
    s.insert("cleanup".into(), merge(&base_cl, &cur_cl));
    s
}

/// 入力されたシード値を数にする（マイクラと同じく、空なら毎回違う数・数ならその数・文字ならその文字から決まる数）
pub fn parse_seed(text: &str) -> i64 {
    let t = text.trim();
    if t.is_empty() {
        let ns = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
        return (crate::util::rng::mix_hash(&[ns, std::process::id() as u64]) >> 1) as i64;
    }
    if let Ok(v) = t.parse::<i64>() {
        return v;
    }
    let words: Vec<u64> = t.bytes().map(|b| b as u64).collect();
    (crate::util::rng::mix_hash(&words) >> 1) as i64
}

/// ワールドのシード値と惑星の定義の seed から、その惑星の地形の seed を決める
pub fn planet_seed(world_seed: i64, def_seed: i64) -> i64 {
    (crate::util::rng::mix_hash(&[world_seed as u64, def_seed as u64]) % 1_000_000_000) as i64
}

/// ワールドを作る。mods：選んだ MOD（依存する MOD はここで足す）。
/// 選んだ MOD に "world"（ワールドの形）を持つものがあれば、その形で作る（惑星の選択は使わない）
pub fn create_world(name: &str, mods: &[String], settings_patch: Option<&Dict>, planet: &str) -> Result<PathBuf, String> {
    if !paths::valid_world_name(name) {
        return Err(format!("ワールド名が不正です: '{name}'（半角英数字と _ -）"));
    }
    let wdir = paths::world_dir(name);
    if wdir.exists() {
        return Err(format!("ワールド「{name}」は既にあります"));
    }
    let r = modmeta::resolve(mods, None);
    if !r.missing.is_empty() {
        log::warn!(target: "newworld", "依存する MOD が見つかりません: {:?}", r.missing);
    }
    let s = world_settings(name, &r.order, settings_patch, planet);
    for sub in ["scripts", "exports", "imports"] {
        std::fs::create_dir_all(wdir.join(sub)).map_err(|e| e.to_string())?;
    }
    write(&wdir.join("world.json"), &dumps(&Val::Object(s)))?;
    write(&wdir.join("constructs.json"), "[]")?;
    write(&wdir.join("spawn.json"), "{}")?;
    write(&wdir.join("mods.json"), &dumps(&json!({"enabled": r.order})))?;
    write(&wdir.join("scripts").join("README.txt"), SCRIPT_README)?;
    log::info!(target: "newworld", "ワールド作成: {name}（MOD {:?}）", r.order);
    Ok(wdir)
}

/// シナリオモードのワールドを作る（テスト・初回起動用）
pub fn create_tutorial(name: Option<&str>) -> Result<PathBuf, String> {
    create_world(name.unwrap_or(SCENARIO_WORLD), &[STORY_MOD.to_string()], None, "earth")
}

/// MOD の無い空のワールドを作る
pub fn create_empty_world(name: &str) -> Result<PathBuf, String> {
    create_world(name, &[], None, "earth")
}

/// world.json の中の、物語の進み具合と、どの巻か
pub fn story_state(s: &Val) -> Option<(&'static crate::mods::story::flow::Book, &Val)> {
    crate::mods::story::flow::BOOKS.iter().find_map(|b| s.get(b.id).filter(|v| v.is_object()).map(|v| (*b, v)))
}

/// シナリオ（物語）のワールドか
pub fn is_story_world(name: &str) -> bool {
    read_json(&paths::world_dir(name).join("world.json")).map_or(false, |s| story_state(&s).is_some())
}

/// ワールドが無ければ作る（"tutorial"・シナリオの名前ならシナリオ、ほかは空のワールド。new なら必ず空）
pub fn prepare_world(name: &str, new: bool) -> Result<(), String> {
    if paths::world_dir(name).exists() {
        return Ok(());
    }
    if (name == "tutorial" || name == SCENARIO_WORLD) && !new {
        create_tutorial(Some(name))?;
    } else {
        create_empty_world(name)?;
    }
    Ok(())
}

impl World {
    /// scripts/README.txt を今の版の説明に合わせる（古いワールドに古い説明が残らないように）
    pub fn refresh_script_readme(&self) {
        let p = self.dir.join("scripts").join("README.txt");
        if !p.parent().map_or(false, |d| d.is_dir()) {
            return;
        }
        if std::fs::read_to_string(&p).map_or(true, |t| t != SCRIPT_README) {
            if let Err(e) = std::fs::write(&p, SCRIPT_README) {
                log::warn!(target: "world", "README.txt を更新できません: {e}");
            }
        }
    }

    /// 新しく始めたクリエイティブ：出現地点のそばに見本の「はじめのロケット」を置く
    pub fn place_starter_sample(&mut self) {
        let bp = paths::sauce().join("blueprints").join("starter_rocket.alp.json");
        if !bp.exists() {
            return;
        }
        let r: Result<(), String> = (|| {
            let data = crate::core::objio::import_construct(&self.registry, &bp, None, None, None, 200000)?;
            let ppos = self.player().pos;
            let pl = self.nearest_planet(ppos);
            let up = pl.map_or([0.0, 1.0, 0.0], |k| self.planets[k].up(ppos));
            let mut side = v3::cross(up, [0.0, 0.0, 1.0]);
            if v3::norm(side) < 1e-6 {
                side = v3::cross(up, [1.0, 0.0, 0.0]);
            }
            let side = v3::unit(side);
            let mut pos = [ppos[0] + side[0] * 4.0, ppos[1] + side[1] * 4.0, ppos[2] + side[2] * 4.0 + 3.0];
            if let Some(k) = pl {
                let d = self.planets[k].sdf(&[pos])[0];
                for a in 0..3 {
                    pos[a] = pos[a] - up[a] * d + up[a] * 0.3;
                }
            }
            if self.place_import(data, Some(pos), None).is_some() {
                self.message("見本の「はじめのロケット」を置きました。ジェットパック（F）で先端の操縦席へ上がって座り、1 で打ち上げ。軌道までの手順は F8 の設計図の説明に");
            }
            Ok(())
        })();
        if let Err(e) = r {
            log::error!(target: "world", "見本のロケットを置けません: {e}");
        }
    }
}


// ---------------------------------------------------------------- 棒の姿勢制御（揺れる台の上の棒）

fn dev(def: &str, dir: i64, name: Option<&str>, state: Option<Val>) -> Val {
    let mut o = Dict::new();
    o.insert("def".into(), Val::from(def));
    o.insert("dir".into(), Val::from(dir));
    if let Some(n) = name {
        o.insert("name".into(), Val::from(n));
    }
    if let Some(s) = state {
        o.insert("state".into(), s);
    }
    Val::Object(o)
}

fn devval(prop: &str) -> Val {
    json!({"type": "devval", "dev": "姿勢モーター", "prop": prop})
}

fn stmt(kind: &str) -> Val {
    blocks::new_stmt(kind).unwrap_or_else(|_| json!({"type": kind}))
}

fn display_stmt(prefix: &str) -> Val {
    let mut s = stmt("display");
    s["text"] = json!({"type": "join", "a": {"type": "text", "v": prefix}, "b": {"type": "func", "fn": "四捨五入", "a": devval("出力の向き")}});
    s["width"] = json!({"type": "num", "v": 1.3});
    s
}

fn start_with_target() -> Val {
    let mut st = stmt("on_start");
    let mut a = stmt("set_var");
    a["var"] = json!("目標");
    a["value"] = json!({"type": "num", "v": 0});
    st["body"].as_array_mut().unwrap().push(a);
    st
}

/// 課題：棒の向きを表示するだけ
pub fn rod_starter_program() -> Val {
    let mut p = blocks::new_program();
    let mut tk = stmt("on_tick");
    tk["body"].as_array_mut().unwrap().push(display_stmt("課題  棒の向き "));
    p["scripts"] = json!([start_with_target(), tk]);
    p
}

/// お手本：誤差のぶんだけ姿勢モーターを回す
pub fn rod_solution_program() -> Val {
    let mut p = blocks::new_program();
    let mut tk = stmt("on_tick");
    let mut e = stmt("set_var");
    e["var"] = json!("誤差");
    e["value"] = json!({"type": "op", "op": "-", "a": {"type": "var", "name": "目標"}, "b": devval("出力の向き")});
    let mut r = stmt("act_rotate_to");
    r["dev"] = json!("姿勢モーター");
    r["angle"] = json!({"type": "op", "op": "+", "a": devval("角度"), "b": {"type": "var", "name": "誤差"}});
    r["speed"] = json!({"type": "num", "v": 180});
    tk["body"] = json!([e, r, display_stmt("お手本  棒の向き ")]);
    p["scripts"] = json!([start_with_target(), tk]);
    p
}

/// 課題装置のボクセル（揺らし役・制御用コンピューター・操縦席・揺れる台・姿勢モーターと棒）
pub fn rod_apparatus(ctrl_name: &str, blocks_file: &str, script_file: &str) -> Vec<Voxel> {
    let mut v = Vec::new();
    for x in 0..5 {
        for z in 0..3 {
            v.push(Voxel::new([x, 0, z], "rock", None));
        }
    }
    v.push(Voxel::new([2, 1, 0], "steel", Some(dev("battery", 2, None, None))));
    v.push(Voxel::new([2, 2, 0], "steel", Some(dev("actuator", 4, Some("揺らしモーター"), None))));
    v.push(Voxel::new([0, 1, 0], "steel", Some(dev("computer", 5, Some("揺らし役"), Some(json!({"script": "sway.py", "running": true}))))));
    v.push(Voxel::new([4, 1, 0], "steel", Some(dev("computer", 5, Some(ctrl_name),
        Some(json!({"script": script_file, "blocks": blocks_file, "running": true}))))));
    v.push(Voxel::new([4, 1, 2], "steel", Some(dev("seat", 2, Some("操縦席"), None))));
    // 揺れる台（揺らしモーターの出力）
    for x in [1, 2, 3] {
        v.push(Voxel::new([x, 2, 1], "aluminum", None));
    }
    // 姿勢モーター（台の上、出力は +Z）と棒
    v.push(Voxel::new([2, 3, 1], "steel", Some(dev("actuator", 4, Some("姿勢モーター"),
        Some(json!({"preset": {"action": "rotate", "amount": 15.0, "speed": 45.0}}))))));
    for y in 3..8 {
        v.push(Voxel::new([2, y, 2], "wood", None)); // 軽い木の棒（速く振っても折れにくい）
    }
    v.push(Voxel::new([2, 8, 2], "rubber", None));
    v
}

// ---------------------------------------------------------------- 無線とドローン

/// 3×3×3 のドローン。下の段の四隅が推進機、その真上にバルブ、真ん中の段の十字に燃料タンク・バッテリー・コンピューター、上にアンテナ
pub fn drone_voxels() -> Vec<Voxel> {
    let mut v = Vec::new();
    let corners = [((0, 0), "後左"), ((2, 0), "後右"), ((0, 2), "前左"), ((2, 2), "前右")]; // 前 = +Z、右 = +X
    for x in 0..3 {
        for z in 0..3 {
            if let Some((_, nm)) = corners.iter().find(|c| c.0 == (x, z)) {
                v.push(Voxel::new([x, 0, z], "steel", Some(dev("thruster", 2, Some(&format!("推進機 {nm}")), None))));
                v.push(Voxel::new([x, 1, z], "steel", Some(dev("valve", 2, Some(&format!("バルブ {nm}")), Some(json!({"open": 0.0}))))));
            } else {
                v.push(Voxel::new([x, 0, z], "aluminum", None));
            }
        }
    }
    let fuel = || Some(json!({"contents": {"fuel": 800.0}}));
    let mid = [
        ((1, 1), dev("tank", 2, Some("燃料タンク"), fuel())),
        ((1, 0), dev("tank", 2, Some("燃料タンク"), fuel())),
        ((1, 2), dev("tank", 2, Some("燃料タンク"), fuel())),
        ((0, 1), dev("battery", 2, None, None)),
        ((2, 1), dev("computer", 0, Some("ドローン制御"), Some(json!({"script": "drone.py", "running": true})))),
    ];
    for ((x, z), d) in mid {
        v.push(Voxel::new([x, 1, z], "steel", Some(d)));
    }
    v.push(Voxel::new([1, 2, 1], "aluminum", Some(dev("antenna", 2, Some("アンテナ"), None))));
    v
}

/// 操縦台：岩の台の上に操縦席（前 = +Z）、正面の台の上にコンピューターの画面、横にアンテナとバッテリー
pub fn drone_remote_voxels() -> Vec<Voxel> {
    let mut v = Vec::new();
    for x in 0..3 {
        for z in 0..3 {
            v.push(Voxel::new([x, 0, z], "rock", None));
        }
    }
    v.push(Voxel::new([1, 1, 0], "steel", Some(dev("seat", 4, Some("操縦席"), None))));
    v.push(Voxel::new([1, 1, 2], "aluminum", None)); // 画面の台
    v.push(Voxel::new([1, 2, 2], "steel", Some(dev("computer", 5, Some("送信機"), Some(json!({"script": "drone_remote.py", "running": true}))))));
    v.push(Voxel::new([0, 1, 2], "steel", Some(dev("battery", 2, None, None))));
    v.push(Voxel::new([2, 1, 2], "aluminum", Some(dev("antenna", 2, Some("アンテナ"), None))));
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tutorial_contents() {
        assert_eq!(drone_voxels().len(), 9 + 4 + 5 + 1);
        assert_eq!(drone_remote_voxels().len(), 9 + 5);
        let rod = rod_apparatus("課題", "kadai.blocks.json", "kadai.py");
        assert!(rod.iter().any(|v| v.dev.as_ref().map_or(false, |d| d["name"] == "姿勢モーター")));
        let r = crate::core::world::edit::rot_for([0.0, 2.0, 0.0]);
        assert!((r[1][1] - 1.0).abs() < 1e-12);
        // お手本のプログラムは Python にできて、姿勢モーターを回す
        let py = blocks::to_python(&rod_solution_program(), "otehon.blocks.json").unwrap();
        assert!(py.contains("for d in _devs(api, '姿勢モーター', 'actuator'):"));
        assert!(py.contains("d.rotate_to((_val(api, '姿勢モーター', 'angle') + v.get('誤差', 0)), speed=180)"));
        let st = blocks::to_python(&rod_starter_program(), "kadai.blocks.json").unwrap();
        assert!(st.contains("api.display(str((_txt('課題  棒の向き ') + _txt(_round(_val(api, '姿勢モーター', 'output_angle'))))), width=1.3)"));
    }
}
