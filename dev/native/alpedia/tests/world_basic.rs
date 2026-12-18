//! ワールドのテスト（ほかの担当が無くても動く所）：1 ティック・プレイヤー・重力・公転・保存・マップ・拡張の呼び出し。
//! 惑星は、なめらかな球（地形の計算が無い間の仮の計算）で作る。

use std::cell::RefCell;
use std::rc::Rc;

use alpedia::core::hooks::{Addon, AddonRef, MapPlace};
use alpedia::core::planet::{Planet, PlanetTerrain};
use alpedia::core::player::Player;
use alpedia::core::registry::Registry;
use alpedia::core::world::{self, World};
use alpedia::util::v3;
use alpedia::util::{Val, ValExt};
use serde_json::json;

const DT: f64 = 1.0 / 60.0;

fn cfg() -> Val {
    alpedia::util::config::defaults()
}

fn tmpdir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("alpedia_world_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("scripts")).unwrap();
    d
}

/// 半径 r・表面重力 g の球の惑星
fn sphere(id: &str, center: [f64; 3], r: f64, g: f64) -> Planet {
    Planet {
        defn: json!({"id": id, "name": id, "radius": r, "surface_gravity": g, "atmosphere_pressure": 101.3, "dig_resource": "ore"}),
        defn_override: Val::Null,
        id: id.into(),
        name: id.into(),
        center,
        center0: center,
        radius: r,
        gm: g * r * r,
        amp: 0.0,
        freq: 0.0,
        seed: 0,
        craters: vec![],
        version: 0,
        bound: r + 2.0,
        lipschitz: 1.0,
        orbit: None,
        ovel: [0.0; 3],
        oacc: [0.0; 3],
        soi: 0.0,
        terrain: PlanetTerrain::default(),
    }
}

fn world_with(planets: Vec<Planet>, tag: &str) -> World {
    let mut w = World::new("t", tmpdir(tag), cfg());
    w.planets = planets;
    w
}

#[test]
fn empty_world_steps() {
    let mut w = world_with(vec![], "empty");
    for _ in 0..30 {
        w.step(DT, [0.0; 3], false, [0.0; 3]);
    }
    assert!((w.time - 0.5).abs() < 1e-9);
    assert_eq!(w.player().pos, [0.0; 3]); // 重力が無い
    assert!(w.creative());
}

#[test]
fn messages_keep_eight() {
    let mut w = world_with(vec![], "msgs");
    for k in 0..12 {
        w.message(&format!("m{k}"));
    }
    assert_eq!(w.msgs.len(), 8);
    assert_eq!(w.msgs.back().unwrap().1, "m11");
    // 参加者の操作の間は、その人へ
    w.players.push(Player::new(json!({"id": "default"}), [0.0; 3]));
    w.as_player(1, |w| w.message("あなたへ"));
    assert_eq!(w.players[1].msgs, vec!["あなたへ".to_string()]);
    assert_eq!(w.msgs.len(), 8);
}

#[test]
fn player_falls_and_lands_on_planet() {
    let mut w = world_with(vec![sphere("terra", [0.0; 3], 500.0, 9.81)], "land");
    w.players[0].pos = [0.0, 505.0, 0.0];
    for _ in 0..240 {
        w.step(DT, [0.0; 3], false, [0.0; 3]);
    }
    let p = w.player();
    assert!(p.on_ground, "地面に立つ");
    assert!((v3::norm(p.pos) - 500.0 - p.radius()).abs() < 0.05, "{:?}", p.pos);
    // 歩く
    let x0 = p.pos[0];
    for _ in 0..60 {
        w.step(DT, [1.0, 0.0, 0.0], false, [0.0; 3]);
    }
    let p = w.player();
    assert!(p.pos[0] - x0 > 3.0, "1 秒で 3 m 以上歩く: {}", p.pos[0] - x0);
    // 跳ぶ
    w.step(DT, [0.0; 3], true, [0.0; 3]);
    assert!(v3::dot(w.player().vel, [0.0, 1.0, 0.0]) > 3.0);
}

#[test]
fn jetpack_flies_up() {
    let mut w = world_with(vec![sphere("terra", [0.0; 3], 500.0, 9.81)], "jet");
    w.players[0].pos = [0.0, 500.36, 0.0];
    w.players[0].jetpack = true;
    for _ in 0..60 {
        w.step(DT, [0.0; 3], false, [0.0, 1.0, 0.0]);
    }
    assert!(w.player().flying);
    assert!(w.player().pos[1] > 501.0, "{:?}", w.player().pos);
}

#[test]
fn gravity_nearest_and_air() {
    let w = world_with(vec![sphere("terra", [0.0; 3], 500.0, 9.81), sphere("luna", [0.0, 0.0, 60000.0], 300.0, 1.6)], "grav");
    let g = w.gravity([0.0, 500.0, 0.0]);
    assert!((g[1] + 9.81).abs() < 0.01, "{g:?}");
    assert_eq!(w.nearest_planet([0.0, 0.0, 59000.0]), Some(1));
    assert_eq!(w.nearest_planet([0.0, 600.0, 0.0]), Some(0));
    assert!((w.air_at([0.0, 500.0, 0.0]) - 1.0).abs() < 1e-3);
    assert!(w.air_at([0.0, 500.0 + 125.0, 0.0]) < 0.4);
    let o = w.orbit_info([0.0, 600.0, 0.0], [((9.81 * 500.0 * 500.0) / 600.0f64).sqrt(), 0.0, 0.0]).unwrap();
    assert!(o.eccentricity < 1e-6, "{o:?}");
    assert!((o.apoapsis - 100.0).abs() < 1e-3);
}

#[test]
fn moon_orbits_and_carries_player() {
    let mut w = world_with(vec![sphere("terra", [0.0; 3], 500.0, 9.81), sphere("luna", [0.0, 0.0, 60000.0], 300.0, 1.6)], "orbit");
    let entries = vec![json!({"def": "terra"}), json!({"def": "luna"})];
    w.setup_orbits(&entries);
    let o = w.planets[1].orbit.clone().expect("月は公転する");
    assert_eq!(o.parent, 0);
    assert!(w.planets[1].soi > 400.0);
    // 月の上に立つ人は月と一緒に動く
    w.players[0].pos = [0.0, 300.4, 60000.0];
    let c0 = w.planets[1].center;
    for _ in 0..120 {
        w.step(DT, [0.0; 3], false, [0.0; 3]);
    }
    let c1 = w.planets[1].center;
    assert!(v3::dist(c0, c1) > 0.01, "月が動く");
    assert!((v3::dist(c1, [0.0; 3]) - 60000.0).abs() < 1e-6, "円軌道");
    let rel = v3::sub(w.player().pos, c1);
    assert!((v3::norm(rel) - 300.0 - 0.35).abs() < 0.05, "月の上に立ったまま: {}", v3::norm(rel));
    assert_eq!(w.players[0].frame, 1);
    // 軌道マップ
    let m = w.orbit_map(None, 64);
    assert_eq!(m["bodies"].as_array().unwrap().len(), 2);
    assert_eq!(m["craft"]["frame"], 1);
    assert_eq!(m["bodies"][1]["parent"], 0);
}

#[test]
fn default_spawn_is_high_above_pole() {
    let w = world_with(vec![sphere("terra", [10.0, 0.0, 0.0], 500.0, 9.81)], "spawn");
    let s = w.default_spawn();
    assert_eq!(s, [10.0, 500.0 + world::players::SPAWN_AIR, 0.0]);
}

#[test]
fn snapshot_and_save() {
    let mut w = world_with(vec![sphere("terra", [0.0; 3], 500.0, 9.81)], "save");
    w.time = 12.5;
    w.players[0].pos = [1.0, 2.0, 3.0];
    w.players[0].inventory.insert("iron".into(), 5.0);
    w.save();
    let s = alpedia::util::val::read_json(&w.dir.join("world.json")).unwrap();
    assert_eq!(s.f("time", 0.0), 12.5);
    assert_eq!(s.i("format", 0), alpedia::core::savefmt::FORMAT);
    assert_eq!(s["summary"]["constructs"], 0);
    assert_eq!(s["planets"][0]["def"], "terra");
    assert!(alpedia::core::savefmt::check_world(&s, &[]).is_empty(), "{:?}", alpedia::core::savefmt::check_world(&s, &[]));
    let pj = alpedia::util::val::read_json(&w.dir.join("player.json")).unwrap();
    assert!(alpedia::core::savefmt::check_player(&pj).is_empty());
    let mut p = Player::new(json!({"id": "default"}), [0.0; 3]);
    p.load_save(&pj);
    assert_eq!(p.pos, [1.0, 2.0, 3.0]);
    assert_eq!(p.inventory["iron"], 5.0);
    assert_eq!(w.msgs.back().unwrap().1, "保存しました");
}

#[test]
fn player_save_roundtrip() {
    use alpedia::core::hooks::Item;
    let mut p = Player::new(json!({"id": "astro", "height": 1.8, "radius": 0.35}), [1.0, 2.0, 3.0]);
    p.vel = [0.5, 0.0, 0.0];
    p.seated = Some(("c1".into(), [1, 2, -3]));
    p.jetpack = true;
    p.starter_given = true;
    p.hotbar = Some(vec![Some(Item::Material("steel".into())), None, Some(Item::Device("seat".into()))]);
    let d = p.to_save();
    assert_eq!(d["def"], "astro");
    assert_eq!(d["seated"], json!(["c1", [1, 2, -3]]));
    let mut q = Player::new(json!({"id": "astro"}), [0.0; 3]);
    q.load_save(&d);
    assert_eq!(q.pos, p.pos);
    assert_eq!(q.vel, p.vel);
    assert_eq!(q.seated, p.seated);
    assert_eq!(q.hotbar, p.hotbar);
    assert!(q.jetpack && q.starter_given && !q.credits_given);
    let e = p.eye();
    assert!((e[1] - (2.0 + 1.8 - 0.35 - 0.15)).abs() < 1e-9);
}

#[test]
fn missing_references_lists_mods_gone() {
    let mut reg = Registry::default();
    reg.defs.entry("planets".into()).or_default().insert("terra".into(), json!({}));
    reg.defs.entry("materials".into()).or_default().insert("steel".into(), json!({}));
    let mut s = world::default_settings();
    s.insert("planets".into(), json!([{"def": "terra"}, {"def": "mars"}]));
    let cons = vec![json!({"id": "a", "name": "家", "voxels": [[0, 0, 0, "steel", null], [1, 0, 0, "gold", {"def": "warp"}]]})];
    let m = world::missing_references(&reg, &s, &cons);
    assert_eq!(m.len(), 3, "{m:?}");
    assert!(m[0].contains("mars"));
    assert!(m[1].contains("gold"));
    assert!(m[2].contains("warp"));
}

#[test]
fn default_bodies_and_settings() {
    let b = world::default_bodies("gaia", true, true);
    assert_eq!(b.len(), 5);
    assert_eq!(b[0]["def"], "gaia");
    assert_eq!(b[1]["def"], "luna");
    assert_eq!(b[3]["override"]["radius"], 300);
    let s = world::default_settings();
    assert_eq!(s.f("voxel_size", 0.0), 0.5);
    assert!(s.b("full_rigid", false));
    assert_eq!(s["cleanup"]["max_vertices"], 400);
}

// ---------------------------------------------------------------- 拡張

#[derive(Default)]
struct Town {
    calls: Vec<String>,
    dug: Vec<String>,
}

impl Addon for Town {
    fn name(&self) -> &str {
        "town"
    }
    alpedia::addon_any!();
    fn map_places(&mut self, _w: &World) -> Vec<MapPlace> {
        vec![MapPlace { id: "t1".into(), name: "港町".into(), kind: "town".into(), planet: usize::MAX, pos: [0.0, 500.0, 0.0], radius: 0.0 }]
    }
    fn call(&mut self, _w: &mut World, path: &str, args: &[Val]) -> Option<Val> {
        self.calls.push(path.into());
        (path == "buy").then(|| json!(args.len()))
    }
    fn on_dig(&mut self, _w: &mut World, _hit: &alpedia::core::hooks::Hit, resource: &str) {
        self.dug.push(resource.into());
    }
    fn jetpack(&mut self, _w: &mut World, _p: usize, _dt: f64, _d: [f64; 3]) -> Option<(bool, [f64; 3])> {
        Some((false, [0.0; 3])) // 燃料切れ
    }
}

fn town() -> AddonRef {
    Rc::new(RefCell::new(Town::default()))
}

#[test]
fn map_visits_places() {
    let mut w = world_with(vec![sphere("terra", [0.0; 3], 500.0, 9.81)], "map");
    w.addons.push(town());
    w.players[0].pos = [0.0, 600.0, 0.0];
    let places = w.map_places();
    assert_eq!(places[0].planet, 0);
    assert_eq!(places[0].radius, 150.0);
    w.visit_tick(1.0);
    assert!(w.is_visited("t1"));
    assert!(w.msgs.iter().any(|m| m.1.contains("港町")));
}

#[test]
fn call_addon_and_hooks() {
    let mut w = world_with(vec![sphere("terra", [0.0; 3], 500.0, 9.81)], "call");
    w.addons.push(town());
    assert_eq!(w.call_addon("town", "buy", &[json!(1), json!(2)]), Some(json!(2)));
    assert_eq!(w.call_addon("nobody", "buy", &[]), None);
    assert_eq!(w.run_addon_call(0, "town", "_secret", &[]), None);
    assert_eq!(w.addon_ref::<Town>("town").unwrap().calls, vec!["buy".to_string()]);
    // 掘る：資源は MOD が受け取る
    let hit = w.raycast([0.0, 510.0, 0.0], [0.0, -1.0, 0.0], 20.0).expect("地面に当たる");
    assert_eq!(hit.kind, "terrain");
    assert!((hit.t - 10.0).abs() < 1e-6);
    assert!(w.dig(Some(&hit), 0.8));
    assert_eq!(w.planets[0].craters.len(), 1);
    assert_eq!(w.addon_ref::<Town>("town").unwrap().dug, vec!["ore".to_string()]);
    // ジェットパックは MOD が止める
    w.players[0].jetpack = true;
    assert!(!w.jetpack(0, DT, [0.0, 1.0, 0.0]).0);
}

#[test]
fn far_ids_empty_without_constructs() {
    let mut w = world_with(vec![], "far");
    assert!(w.far_ids().is_empty());
    assert!(w.constructs_near([0.0; 3], 10.0).is_empty());
    assert!(w.seat_bar(None).is_none());
    assert!(w.seat_bar_items(None).is_empty());
}
