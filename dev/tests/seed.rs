//! A-57：ワールドのシード値（マイクラのように、空ならランダム・数や文字なら決まった地形と町）
use std::cell::RefCell;
use std::rc::Rc;

use alpedia::core::hooks::AddonRef;
use alpedia::core::newworld::{parse_seed, planet_seed};
use alpedia::core::world::{self, World};
use alpedia::mods::megalopolis::MegaAddon;
use alpedia::util::Val;
use serde_json::json;

fn load(tag: &str, seed: Option<i64>) -> World {
    let d = std::env::temp_dir().join(format!("alpedia_seed_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("scripts")).unwrap();
    let mut s = world::default_settings();
    s.insert("name".into(), json!("t"));
    s.insert("format".into(), json!(3));
    if let Some(v) = seed {
        s.insert("seed".into(), json!(v));
    }
    s.insert("planets".into(), Val::Array(world::default_bodies("terra", false, false)));
    alpedia::util::val::write_json(&d.join("world.json"), &Val::Object(s)).unwrap();
    let addons: Vec<AddonRef> = vec![Rc::new(RefCell::new(MegaAddon::new()))];
    World::load_dir("t", d, alpedia::util::config::defaults(), Some(addons)).unwrap_or_else(|e| panic!("{:?}", e.errors))
}

/// 地形と町の目印：いくつかの向きの地面の高さと、大都市の場所
fn sign(w: &World) -> (Vec<i64>, Vec<i64>) {
    let pl = &w.planets[0];
    let dirs: Vec<[f64; 3]> = (0..8).map(|k| {
        let a = k as f64 * 0.7;
        alpedia::util::v3::unit([a.cos(), 0.3 * (k as f64 - 3.5), a.sin()])
    }).collect();
    let h: Vec<i64> = dirs.iter().map(|d| (alpedia::mods::megalopolis::plan::ground1(pl, *d).0 * 10.0).round() as i64).collect();
    let m = w.addon_ref::<MegaAddon>("megalopolis").unwrap();
    let sites: Vec<i64> = m.plan().unwrap().sites.iter().map(|s| (s.d[0] * 1e4).round() as i64).collect();
    (h, sites)
}

#[test]
fn parse_and_mix() {
    assert_eq!(parse_seed("12345"), 12345);
    assert_eq!(parse_seed(" -7 "), -7);
    assert_eq!(parse_seed("alpedia"), parse_seed("alpedia"), "文字は同じ数になる");
    assert_ne!(parse_seed("alpedia"), parse_seed("alpedib"));
    assert!(parse_seed("") >= 0);
    assert_ne!(planet_seed(1, 42), planet_seed(2, 42), "ワールドのシード値で惑星の地形が変わる");
    assert_ne!(planet_seed(1, 42), planet_seed(1, 43), "惑星ごとに違う");
}

#[test]
fn seed_changes_terrain_and_towns() {
    let a = sign(&load("a", Some(1)));
    let a2 = sign(&load("a2", Some(1)));
    let b = sign(&load("b", Some(2)));
    let none = sign(&load("none", None));
    assert_eq!(a, a2, "同じシード値なら同じ地形と町");
    assert_ne!(a.0, b.0, "シード値が違えば地形が違う");
    assert_ne!(a.1, b.1, "シード値が違えば町の場所が違う");
    assert_ne!(a.0, none.0, "シード値の無い前のワールドは、元の地形のまま");
}
