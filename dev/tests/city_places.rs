//! 街の MOD の、街のほかの場所。
//!
//! - ガイアに集落（村・畑・港・鉱山・住宅地）ができ、村の近くに行くとブロックの建物（アンカーで固定）が置かれ、遠くへ行くと片付く。
//!   手を加えた建物は残る
//! - 大空洞に地下都市ができ、床は空洞の床（上は空洞）。近くに行くと家並みが置かれる
//! - 崖の町は、できた物があれば家並みのブロックを作れる

use std::collections::HashSet;

use alpedia::core::world::{self, World};
use alpedia::land::city::blockify::{plan, Streamer};
use alpedia::land::city::cities::CityManager;
use alpedia::util::v3;
use alpedia::util::Val;
use serde_json::json;

fn cfg() -> Val {
    alpedia::util::config::defaults()
}

/// ガイア（月あり・小惑星なし）のワールド
fn earth_world(tag: &str) -> World {
    let d = std::env::temp_dir().join(format!("alpedia_city_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("scripts")).unwrap();
    let mut s = world::default_settings();
    s.insert("name".into(), json!("t"));
    s.insert("format".into(), json!(3));
    s.insert("planets".into(), Val::Array(world::default_bodies("earth", true, false)));
    alpedia::util::val::write_json(&d.join("world.json"), &Val::Object(s)).unwrap();
    World::load_dir("t", d, cfg(), Some(vec![])).unwrap_or_else(|e| panic!("読み込めない: {:?}", e.errors))
}

fn blocks_of(w: &World, city_id: &str) -> Vec<String> {
    let pre = format!("blk-{city_id}-");
    w.constructs.keys().filter(|k| k.starts_with(&pre)).cloned().collect()
}

#[test]
fn settlements_of_every_kind_and_block_buildings_near_players() {
    let mut w = earth_world("settle");
    let m = CityManager::new(&w);
    let kinds: HashSet<&str> = m.cities.iter().filter(|c| c.host == 0).map(|c| c.stype.as_str()).collect();
    for k in ["village", "farm", "port", "mine", "residential"] {
        assert!(kinds.contains(k), "集落 {k} がある（{kinds:?}）");
    }
    let v = m.cities.iter().find(|c| c.stype == "village").unwrap().clone();
    let pc = w.planets[0].center;
    let mut st = Streamer::new(&mut w);
    w.player_mut().pos = v3::add(v.x, v3::scl(v3::unit(v3::sub(v.x, pc)), 3.0));
    for _ in 0..10 {
        st.update(&mut w, &m, Some(2.0)); // 1 回に少しずつ置く
    }
    let mine = blocks_of(&w, &v.id);
    assert!(mine.len() > 3, "村の建物 {}", mine.len());
    assert!(mine.iter().all(|cid| w.constructs[cid].anchored()), "アンカーで固定");
    st.update(&mut w, &m, Some(2.0));
    // 遠くへ行くと片付く。手を加えた物は残る
    w.constructs.get_mut(&mine[0]).unwrap().version += 1;
    st.update(&mut w, &m, Some(2.0));
    let p = w.player().pos;
    w.player_mut().pos = v3::add(p, [5000.0, 0.0, 0.0]);
    st.update(&mut w, &m, Some(2.0));
    assert_eq!(blocks_of(&w, &v.id), vec![mine[0].clone()]);
}

#[test]
fn underground_city_in_caverns() {
    let mut w = earth_world("under");
    let m = CityManager::new(&w);
    let us: Vec<_> = m.cities.iter().filter(|c| c.stype == "under").cloned().collect();
    assert!(us.len() >= 3, "地下都市 {}", us.len());
    assert!(us.iter().all(|c| c.kind == "under"));
    let c = &us[0];
    // 街の床は大空洞の床（床の上は空洞）
    let pc = w.planets[0].center;
    let up = v3::unit(v3::sub(c.x, pc));
    let d = w.planets[0].shape().cave_dist(&[v3::add(v3::sub(c.x, pc), up)]).0;
    assert!(d[0] < 0.0, "床の上は空洞（{}）", d[0]);
    let mut st = Streamer::new(&mut w);
    w.player_mut().pos = v3::add(c.x, v3::scl(up, 3.0));
    for _ in 0..12 {
        st.update(&mut w, &m, Some(2.0));
    }
    let mine = blocks_of(&w, &c.id);
    assert!(mine.len() >= 2, "地下の家並み {}", mine.len());
    assert!(mine.iter().all(|cid| w.constructs[cid].anchored()));
}

#[test]
fn cliff_towns_make_house_blocks() {
    let w = earth_world("cliff");
    let m = CityManager::new(&w);
    let cl: Vec<_> = m.cities.iter().filter(|c| c.stype == "cliff").collect();
    eprintln!("崖の町 {}：{:?}", cl.len(), cl.iter().map(|c| (&c.name, c.style.as_str(), c.lots, c.scenic.round())).collect::<Vec<_>>());
    for c in cl {
        assert!(c.scenic >= 50.0 && c.lots >= 40);
        let p = plan(c, &w.planets[c.host]);
        assert!(!p.is_empty(), "{} の家並み", c.name);
        assert!(p.iter().all(|it| !it.vox.is_empty()));
    }
}

/// 同じ種から毎回同じ場所ができ、どの種類の場所もほどよい数だけある（ガイア）
#[test]
fn same_seed_same_places() {
    let count = |tag: &str| {
        let w = earth_world(tag);
        let m = CityManager::new(&w);
        let mut cnt: std::collections::BTreeMap<String, usize> = Default::default();
        for c in &m.cities {
            let k = if c.stype.is_empty() { c.kind.clone() } else { c.stype.clone() };
            *cnt.entry(k).or_default() += 1;
        }
        let names: Vec<String> = m.cities.iter().map(|c| c.name.clone()).collect();
        (cnt, names)
    };
    let (cnt, names) = count("same_a");
    let (cnt2, names2) = count("same_b");
    eprintln!("{cnt:?}");
    assert_eq!(cnt, cnt2);
    assert_eq!(names, names2, "同じ種なら同じ名前・同じ順");
    for k in ["surface", "village", "farm", "mine", "residential", "port", "under", "cliff", "orbit"] {
        assert!(cnt.get(k).copied().unwrap_or(0) > 0, "{k} がある");
    }
    let mut uniq = names.clone();
    uniq.sort();
    uniq.dedup();
    assert_eq!(uniq.len(), names.len(), "名前は重ならない");
}
