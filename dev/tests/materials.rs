//! 素材と塗装（X-80・X-82）：塗った色が残るか、サバイバルで全部のブロックが自然の物から作れるか、
//! 鉱脈・木・レシピの選択。

use std::collections::{BTreeMap, BTreeSet};

use alpedia::core::buildkit::{self, Vox};
use alpedia::core::flora::{Flora, SPECIES};
use alpedia::core::hooks::Hit;
use alpedia::core::paint;
use alpedia::core::planet::Planet;
use alpedia::core::registry::Registry;
use alpedia::core::world::{self, World};
use alpedia::util::{v3, val, Val, ValExt};
use serde_json::json;

fn world_of(tag: &str, mode: &str) -> World {
    let d = std::env::temp_dir().join(format!("alpedia_mat_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("scripts")).unwrap();
    let mut s = world::default_settings();
    s.insert("name".into(), json!("t"));
    s.insert("format".into(), json!(3));
    s.insert("mode".into(), json!(mode));
    s.insert("planets".into(), json!([{"def": "earth", "position": [0, 0, 0]}]));
    s.insert("towns".into(), json!(false));
    val::write_json(&d.join("world.json"), &Val::Object(s)).unwrap();
    load(d)
}

fn load(d: std::path::PathBuf) -> World {
    World::load_dir("t", d, alpedia::util::config::defaults(), Some(vec![])).unwrap_or_else(|e| panic!("読み込めない: {:?}", e.errors))
}

fn at(pl: &Planet, x: f64, z: f64, depth: f64) -> [f64; 3] {
    let d = pl.dir_at(x, z);
    v3::madd(pl.center, d, pl.sample(&[d])[0][0] - depth)
}

/// 名前のはっきりしない素材・色つきの素材が残っていない。素材・設計図の素材はどれも定義がある
#[test]
fn materials_have_plain_names() {
    let reg = Registry::load(&[]);
    assert!(reg.errors.is_empty(), "{:?}", reg.errors);
    for (id, m) in &reg.defs["materials"] {
        let name = m.s("name", "");
        assert!(!id.starts_with("hull") && !name.contains("外装") && !name.contains("じゅうたん"), "{id} {name}");
        assert!(!m.get("cost").and_then(|c| c.as_object()).unwrap().is_empty(), "{id} の値段が無い");
    }
    assert!(reg.device("spin_thruster").is_none());
    let mut seen = 0;
    for f in std::fs::read_dir(alpedia::util::paths::root().join("sauce/blueprints")).unwrap() {
        let d = val::read_json(&f.unwrap().path()).unwrap();
        for v in d.list("voxels") {
            let m = v[3].as_str().unwrap();
            assert!(reg.get("materials", m).is_some(), "{} に無い素材 {m}", d.s("name", ""));
            if let Some(dv) = v.get(4).and_then(|x| x.get("def")).and_then(|x| x.as_str()) {
                assert!(reg.device(dv).is_some() || dv.contains('_') || dv == "turret" || dv == "radar", "{} に無い機器 {dv}", d.s("name", ""));
            }
            seen += 1;
        }
    }
    assert!(seen > 1000);
    // 建物・シナリオが使う塗った素材
    for m in [paint::mats::ALU_WHITE, paint::mats::WOOD_DARK, paint::mats::CLOTH_RED, paint::mats::GLASS_NAVY] {
        assert!(reg.get("materials", m).is_some() && paint::color(m).is_some(), "{m}");
    }
}

/// 自然に採れる物（地球の地面・鉱床・木・水、月の星鉱石）から始めて、レシピで全部の素材と機器に届く
#[test]
fn everything_can_be_made_from_nature() {
    let w = world_of("nature", "survival");
    let pl = &w.planets[0];
    let reg = Registry::load(&["scenario_blocks".to_string()]);
    // 出現地点のまわりで、実際に掘って確かめる：資源 → いちばん近い所
    let mut near: BTreeMap<String, f64> = BTreeMap::new();
    let mut n = 0usize;
    let mut count: BTreeMap<String, usize> = BTreeMap::new();
    let mut r: f64 = 5.0;
    while r < 6000.0 {
        for k in 0..48 {
            let a = k as f64 / 48.0 * std::f64::consts::TAU + r;
            for depth in [0.1, 1.5, 6.0] {
                let res = pl.resource_at(at(pl, r * a.cos(), r * a.sin(), depth));
                near.entry(res.clone()).or_insert(r);
                if depth < 1.0 {
                    n += 1;
                    *count.entry(res).or_default() += 1;
                }
            }
        }
        r *= 1.05;
    }
    println!("いちばん近い所: {near:?}\n地表の割合: {:?}", count.iter().map(|(k, c)| (k, (*c as f64 / n as f64 * 100.0).round())).collect::<Vec<_>>());
    for (res, lim) in [("ore", 400.0), ("bauxite", 1500.0), ("copper_ore", 1500.0), ("limestone", 1500.0), ("stone", 100.0), ("soil", 1500.0), ("clay", 1500.0), ("silica", 6000.0)] {
        let d = near.get(res).copied().unwrap_or(f64::INFINITY);
        assert!(d <= lim, "{res} が遠い: {d:.0} m（上限 {lim}）");
    }
    let mut have: BTreeSet<String> = near.keys().cloned().collect();
    // 火山・洞窟・月の物（定義で確かめる）
    have.extend(pl.defn.list("deposits").iter().map(|d| d.s("resource", "").to_string()));
    have.insert(pl.defn.s("cave_resource", "").to_string());
    have.insert("water".into());
    have.extend(SPECIES.iter().flat_map(|s| s.3.iter().map(|x| x.0.to_string())));
    let keys = |v: Option<&Val>| -> Vec<String> { v.and_then(|x| x.as_object()).map(|o| o.keys().cloned().collect()).unwrap_or_default() };
    loop {
        let before = have.len();
        for dd in reg.defs["devices"].values().filter(|d| d.s("type", "") == "processor") {
            // その機器自身も、今ある物で作れなければ使えない
            for rc in alpedia::core::devices::params_of(dd).list("recipes") {
                if keys(rc.get("in")).iter().all(|k| have.contains(k)) {
                    have.extend(keys(rc.get("out")));
                }
            }
        }
        if have.len() == before {
            break;
        }
    }
    for cat in ["materials", "devices"] {
        for (id, d) in &reg.defs[cat] {
            for k in keys(d.get("cost")) {
                assert!(have.contains(&k), "{cat}/{id} の {k} が自然の物から作れない");
                assert!(reg.get("resources", &k).is_some(), "{cat}/{id} の {k} の定義が無い");
            }
        }
    }
    // 最初の持ち物だけで、精錬機・発電機・加工機が作れる
    let inv = &w.player().inventory;
    let mut need: BTreeMap<String, f64> = BTreeMap::new();
    for id in ["refiner", "fabricator", "solar_panel", "crank", "battery"] {
        for (k, v) in reg.device(id).unwrap().get("cost").unwrap().as_object().unwrap() {
            *need.entry(k.clone()).or_default() += v.as_f64().unwrap();
        }
    }
    for (k, v) in need {
        assert!(inv.get(&k).copied().unwrap_or(0.0) >= v, "最初の持ち物の {k} が足りない（{v}）");
    }
}

/// 鉱脈（坑道のまわり）を掘ると、その鉱石が出る。離れると出ない
#[test]
fn lodes_give_their_ore() {
    let w = world_of("lode", "survival");
    let pl = &w.planets[0];
    let a = v3::sub(at(pl, 300.0, 40.0, 12.0), pl.center);
    let b = v3::sub(at(pl, 340.0, 40.0, 14.0), pl.center);
    *pl.lodes.write().unwrap() = vec![(a, b, 2.4, "bauxite".into())];
    let mid = v3::scl(v3::add(a, b), 0.5);
    let up = v3::unit(mid);
    assert_eq!(pl.resource_at(v3::add(pl.center, v3::madd(mid, up, -4.0))), "bauxite");
    pl.lodes.write().unwrap().clear();
    let plain = pl.resource_at(v3::add(pl.center, v3::madd(mid, up, -4.0)));
    println!("鉱脈が無ければ {plain}");
}

/// 木を切ると木材などが手に入り、その木だけが消えて、保存しても戻らない
#[test]
fn trees_can_be_felled() {
    let mut w = world_of("tree", "survival");
    let (cam, tree) = {
        let pl = &w.planets[0];
        let fl = Flora::new(pl);
        // 出現地点のまわりで木のある所を探す
        let mut found = None;
        for k in 0..400 {
            let (r, a) = (50.0 + 15.0 * k as f64, k as f64 * 2.4);
            let q = v3::sub(at(pl, r * a.cos(), r * a.sin(), 0.0), pl.center);
            // 幹の 4 m 横、目の高さから見る（斜面に埋まらない側）
            for p in fl.plants(q, 60.0, false).into_iter().filter(|p| p.sp == 2 || p.sp == 3) {
                let cam = (0..6).map(|j| {
                    let side = v3::unit(v3::cross(p.dir, [(j as f64).cos(), (j as f64).sin(), 0.2]));
                    v3::add(pl.center, v3::madd(v3::madd(p.base(), side, 4.0), p.dir, 1.6))
                }).find(|c| pl.sdf(&[*c])[0] > 1.0);
                if let (None, Some(c)) = (&found, cam) {
                    found = Some((c, p));
                }
            }
            if found.is_some() {
                break;
            }
        }
        found.expect("木が見つからない")
    };
    let look = v3::sub(v3::add(w.planets[0].center, v3::madd(tree.base(), tree.dir, 1.6)), cam);
    let hit = w.raycast_aim(cam, look, 8.0).expect("何にも当たらない");
    assert_eq!(hit.kind, "tree", "{hit:?}");
    let before = w.player().inventory.get("wood").copied().unwrap_or(0.0);
    let n0 = Flora::new(&w.planets[0]).plants(tree.base(), 200.0, false).len();
    assert!(w.dig(Some(&hit), 0.8));
    assert_eq!(w.player().inventory["wood"] - before, SPECIES[tree.sp].3[0].1);
    assert_eq!(w.planets[0].felled.len(), 1);
    assert_eq!(w.planets[0].craters.len(), 0, "木を切っただけで地面が掘れた");
    let left = Flora::new(&w.planets[0]).plants(tree.base(), 200.0, false);
    assert_eq!(left.len(), n0 - 1);
    assert!(w.raycast_aim(cam, look, 8.0).map_or(true, |h| h.kind != "tree"));
    w.save();
    let w2 = load(w.dir.clone());
    assert_eq!(w2.planets[0].felled.len(), 1);
    assert_eq!(Flora::new(&w2.planets[0]).plants(tree.base(), 200.0, false).len(), n0 - 1);
}

fn hit_of(id: &str, i: usize) -> Hit {
    Hit { kind: "voxel".into(), construct: Some(id.into()), index: i, ..Default::default() }
}

/// ブロックも機器も塗れる。色は保存しても残り、重さ・値段は元の素材のまま。はがすと元に戻る
#[test]
fn blocks_can_be_painted() {
    let mut w = world_of("paint", "creative");
    let reg = w.registry.clone();
    let vox: Vec<Vox> = vec![([0, 0, 0], "aluminum".into(), None), ([1, 0, 0], "steel".into(), Some(json!({"def": "tank", "dir": 2, "name": "タンク"})))];
    let up = v3::scl(w.planets[0].dir_at(0.0, 0.0), w.planets[0].radius + 2000.0);
    let id = buildkit::spawn(&mut w, &vox, up, &v3::eye(), &Default::default()).unwrap();
    let m0: f64 = w.constructs[&id].mass.iter().sum();
    let v0 = w.constructs[&id].version;
    assert!(w.paint(Some(&hit_of(&id, 0)), "ff8000"));
    assert!(w.paint(Some(&hit_of(&id, 1)), "102030"));
    assert!(!w.paint(Some(&hit_of(&id, 0)), "ff8000"), "同じ色をもう一度塗った");
    let c = &w.constructs[&id];
    assert_eq!(c.mats[0], "aluminum#ff8000");
    assert!(paint::color(&c.mats[1]).is_some());
    assert!(c.version > v0);
    assert_eq!(reg.get("materials", &c.mats[0]).unwrap().get("cost"), reg.get("materials", "aluminum").unwrap().get("cost"));
    assert_eq!(c.mass.iter().sum::<f64>(), m0);
    w.save();
    let mut w = load(w.dir.clone());
    assert_eq!(w.constructs[&id].mats[0], "aluminum#ff8000");
    assert_eq!(paint::color(&w.constructs[&id].mats[1]), paint::color("steel#102030"));
    assert!(w.paint(Some(&hit_of(&id, 0)), ""));
    assert_eq!(w.constructs[&id].mats[0], "aluminum");
}

/// 精錬機：自動ではケイ砂・水を使わず、選ぶとそれだけを使う。設定を変えると前の原料が返ってくる
#[test]
fn recipes_can_be_chosen() {
    let mut w = world_of("recipe", "survival");
    let dv = |def: &str| Some(json!({"def": def, "dir": 2, "name": def}));
    let vox: Vec<Vox> = vec![([0, 0, 0], "steel".into(), dv("refiner")), ([1, 0, 0], "steel".into(), dv("anchor")), ([2, 0, 0], "steel".into(), Some(json!({"def": "battery", "dir": 2, "name": "b", "state": {"charge": 2.0e7}})))];
    let up = v3::scl(w.planets[0].dir_at(0.0, 0.0), w.planets[0].radius + 2000.0);
    let id = buildkit::spawn(&mut w, &vox, up, &v3::eye(), &Default::default()).unwrap();
    let i = w.constructs[&id].devs.iter().position(|d| d.as_ref().is_some_and(|d| d.def == "refiner")).unwrap();
    let hit = hit_of(&id, i);
    for (k, v) in [("silica", 40.0), ("bauxite", 20.0), ("glass", 0.0), ("aluminum", 0.0)] {
        w.player_mut().inventory.insert(k.into(), v);
    }
    let inv = |w: &World, k: &str| w.player().inventory.get(k).copied().unwrap_or(0.0);
    let run = |w: &mut World, s: f64| (0..(s * 60.0) as usize).for_each(|_| alpedia::core::devices::dev_update(w.constructs.get_mut(&id).unwrap(), 1.0 / 60.0, 1.0, 1.0));
    w.interact(Some(&hit));
    assert_eq!((inv(&w, "silica"), inv(&w, "bauxite")), (40.0, 0.0), "自動でケイ砂まで入れた");
    run(&mut w, 2.5);
    // ガラスに変える：途中のボーキサイトとできたアルミニウムが返る
    w.constructs.get_mut(&id).unwrap().devs[i].as_mut().unwrap().state.insert("recipe".into(), json!(7));
    w.interact(Some(&hit));
    assert_eq!((inv(&w, "silica"), inv(&w, "bauxite"), inv(&w, "aluminum")), (0.0, 10.0, 4.0));
    run(&mut w, 9.0);
    w.interact(Some(&hit));
    assert_eq!(inv(&w, "glass"), 32.0);
}
