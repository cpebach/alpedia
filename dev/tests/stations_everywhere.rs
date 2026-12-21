//! A-57：どの町にも駅がある（崖の上・島・離れた陸地の町も）
use std::cell::RefCell;
use std::rc::Rc;
use alpedia::core::hooks::AddonRef;
use alpedia::core::world::{self, World};
use alpedia::mods::city::CityAddon;
use alpedia::mods::megalopolis::MegaAddon;
use alpedia::util::Val;
use serde_json::json;

fn load(tag: &str, planet: &str, seed: Option<i64>) -> World {
    let d = std::env::temp_dir().join(format!("alpedia_diag_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("scripts")).unwrap();
    let mut s = world::default_settings();
    s.insert("name".into(), json!("t"));
    s.insert("format".into(), json!(3));
    if let Some(v) = seed { s.insert("seed".into(), json!(v)); }
    s.insert("planets".into(), Val::Array(world::default_bodies(planet, false, false)));
    alpedia::util::val::write_json(&d.join("world.json"), &Val::Object(s)).unwrap();
    if planet == "earth" {
        alpedia::util::val::write_json(&d.join("mods.json"), &json!({"enabled": ["earth"]})).unwrap();
    }
    let addons: Vec<AddonRef> = vec![Rc::new(RefCell::new(CityAddon::new())), Rc::new(RefCell::new(MegaAddon::new()))];
    World::load_dir("t", d, alpedia::util::config::defaults(), Some(addons)).unwrap_or_else(|e| panic!("{:?}", e.errors))
}

fn report(tag: &str, w: &World) -> usize {
    let m = w.addon_ref::<MegaAddon>("megalopolis").unwrap();
    let plan = m.plan().unwrap();
    let served: std::collections::HashSet<String> = plan.lines.iter().flat_map(|l| l.stations.iter().map(|s| s.node.clone())).collect();
    let ca = w.addon_ref::<CityAddon>("city").unwrap();
    let pc = w.planets[0].center;
    let mut miss = 0;
    for c in &ca.cities.cities {
        if c.host != 0 || c.kind != "surface" || c.id.contains("-metro-") { continue; }
        let id = format!("t:{}", c.id);
        if !served.contains(&id) {
            miss += 1;
            let d = alpedia::util::v3::unit(alpedia::util::v3::sub(c.x, pc));
            let near = plan.lines.iter().flat_map(|l| l.p.iter()).map(|p| alpedia::util::v3::dist(alpedia::util::v3::unit(*p), d) * w.planets[0].radius).fold(1e9, f64::min);
            let h = alpedia::mods::megalopolis::plan::ground1(&w.planets[0], d);
            println!("[{tag}] 駅なし {} ({}) r {:.0} 地面 {:.0} 水 {:.0} 一番近い線 {:.0} m", c.name, c.stype, c.radius, h.0 - w.planets[0].radius, h.1 - w.planets[0].radius, near);
        }
    }
    let n = ca.cities.cities.iter().filter(|c| c.host == 0 && c.kind == "surface" && !c.id.contains("-metro-")).count();
    println!("[{tag}] 町 {n} 駅なし {miss} 線 {}", plan.lines.len());
    miss
}

#[test]
fn every_town_has_station() {
    for (tag, pl, sd) in [("earth", "earth", Some(12345)), ("terra", "terra", None)] {
        let w = load(tag, pl, sd);
        if tag == "earth" {
            let m = w.addon_ref::<MegaAddon>("megalopolis").unwrap();
            for l in &m.plan().unwrap().lines {
                if l.stations.iter().any(|s| s.name.contains("ネオン農場")) {
                    let mut k: std::collections::BTreeMap<&str, usize> = Default::default();
                    for x in &l.kinds { *k.entry(x).or_default() += 1; }
                    println!("[{tag}] {} 単線 {} 長さ {} 点 {:?} 駅 {:?}", l.name, l.single, l.p.len(), k, l.stations.iter().map(|s| &s.name).collect::<Vec<_>>());
                }
            }
        }
        assert_eq!(report(tag, &w), 0, "{tag}：駅の無い町がある");
        // A-58：島の港の駅には線路が来ていて、その港からフェリーでほかの大陸へ渡れる
        let m = w.addon_ref::<MegaAddon>("megalopolis").unwrap();
        let plan = m.plan().unwrap();
        let harbors: Vec<String> = plan.lines.iter().flat_map(|l| l.stations.iter()).filter_map(|s| s.node.strip_prefix("harbor:").map(String::from)).collect();
        for h in &harbors {
            let ferry = plan.ferries.iter().find(|f| &f.a == h || &f.b == h);
            let line = plan.lines.iter().find(|l| l.stations.iter().any(|s| s.node == format!("harbor:{h}"))).unwrap();
            println!("[{tag}] 島の港 {h}：線 {}（駅 {:?}） フェリー {:?}", line.name, line.stations.iter().map(|s| &s.name).collect::<Vec<_>>(), ferry.map(|f| &f.name));
            assert!(ferry.is_some(), "{tag}：島の港 {h} からフェリーが出る");
        }
        if tag == "earth" {
            assert!(!harbors.is_empty(), "アースには島の港の駅がある");
        }
    }
}
