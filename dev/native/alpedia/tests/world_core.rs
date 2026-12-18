//! dev/tests/test_core.py・test_scale.py・test_door.py のワールドの部分を写したテスト。
//! ワールドを読み込む（定義・惑星の地形・構築物）ので、ほかの担当がそろうまで #[ignore]。

use alpedia::core::world::World;
use alpedia::util::{Val, ValExt};
use serde_json::json;

const DT: f64 = 1.0 / 60.0;

fn cfg() -> Val {
    alpedia::util::config::defaults()
}

/// 一時フォルダにワールドを作って読み込む（test_core.py の CoreCase.world）
fn world(tag: &str, settings: Val) -> World {
    let d = std::env::temp_dir().join(format!("alpedia_core_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("scripts")).unwrap();
    let mut s = alpedia::core::world::default_settings();
    s.insert("name".into(), json!("t"));
    s.insert("format".into(), json!(3));
    s.insert("planets".into(), json!([{"def": "terra", "position": [0, 0, 0], "craters": []}]));
    s.insert("full_rigid".into(), json!(false));
    if let Val::Object(o) = settings {
        for (k, v) in o {
            s.insert(k, v);
        }
    }
    alpedia::util::val::write_json(&d.join("world.json"), &Val::Object(s)).unwrap();
    World::load_dir("t", d, cfg(), Some(vec![])).expect("読み込める")
}

fn reload(w: &mut World) -> World {
    w.save();
    World::load_dir("t", w.dir.clone(), cfg(), Some(vec![])).unwrap()
}

/// 地面の上 extra m にブロックを置く（test_core.py の put）
fn put(w: &mut World, voxels: Vec<alpedia::core::world::needs::Vox>, extra: f64) -> String {
    use alpedia::core::world::needs::{ConstructNeeds, PlanetNeeds};
    let pl = &w.planets[0];
    let r = pl.surface_radius(&[[0.0, 1.0, 0.0]])[0];
    let c = alpedia::core::construct::Construct::from_voxels(w.registry.clone(), &voxels, [3.0, r + extra, 0.0],
        &alpedia::util::v3::eye(), 0.5, "test", None);
    w.add_construct(c)
}

fn run_for(w: &mut World, seconds: f64) {
    for _ in 0..(seconds / DT) as usize {
        w.step(DT, [0.0; 3], false, [0.0; 3]);
    }
}

#[test]
#[ignore = "要る：Registry::load・Planet::make・Construct（ワールドの読み込みと物理）"]
fn block_falls_and_rests() {
    use alpedia::core::world::needs::ConstructNeeds;
    let mut w = world("fall", json!({}));
    let id = put(&mut w, vec![([0, 0, 0], "steel".into(), None)], 3.0);
    let y0 = w.constructs[&id].center_of_mass()[1];
    run_for(&mut w, 3.0);
    let c = &w.constructs[&id];
    assert!(c.center_of_mass()[1] < y0 - 2.0, "落ちる");
    assert!(alpedia::util::v3::norm(c.velocity()) < 0.2, "止まる");
}

#[test]
#[ignore = "要る：Registry::load・Planet::make・Construct::to_save/from_save"]
fn save_roundtrip() {
    let mut w = world("save", json!({}));
    let id = put(&mut w, vec![([0, 0, 0], "steel".into(), None), ([1, 0, 0], "glass".into(), None)], 0.6);
    w.players[0].inventory.insert("iron".into(), 3.0);
    w.time = 5.0;
    let w2 = reload(&mut w);
    assert_eq!(w2.constructs[&id].n(), 2);
    assert_eq!(w2.constructs[&id].mats, vec!["steel".to_string(), "glass".to_string()]);
    assert_eq!(w2.players[0].inventory["iron"], 3.0);
    assert!((w2.time - 5.0).abs() < 1e-9);
}

#[test]
#[ignore = "要る：Registry::load・Planet::make・Construct（far の間止まる）"]
fn far_constructs_stop_and_resume() {
    use alpedia::core::world::needs::ConstructNeeds;
    let mut w = world("far", json!({}));
    let mut c = w.cfg.clone();
    c["physics"]["process_distance"] = json!(50.0);
    w.cfg = c;
    let id = put(&mut w, vec![([0, 0, 0], "steel".into(), None)], 3.0);
    w.players[0].pos = [0.0, -100000.0, 0.0];
    let y0 = w.constructs[&id].center_of_mass()[1];
    run_for(&mut w, 1.0);
    assert!((w.constructs[&id].center_of_mass()[1] - y0).abs() < 1e-6, "遠いと止まる");
    w.players[0].pos = w.constructs[&id].center_of_mass();
    run_for(&mut w, 1.0);
    assert!(w.constructs[&id].center_of_mass()[1] < y0 - 0.5, "近づくと動く");
}

#[test]
#[ignore = "要る：Registry::load・Planet::make（地形の dig・surface_radius_exact）・Construct::from_voxels"]
fn thin_roof_caves_in() {
    use alpedia::core::world::needs::PlanetNeeds;
    let mut w = world("cave", json!({}));
    let r = w.planets[0].surface_radius_exact(&[[0.0, 1.0, 0.0]])[0];
    let n0 = w.constructs.len();
    w.cave_in(0, [0.0, r - 2.0, 0.0], 1.2);
    assert!(w.constructs.len() > n0, "崩れた土が落ちる");
    assert!(w.msgs.iter().any(|m| m.1.contains("崩れた")));
}

#[test]
#[ignore = "要る：Registry::load・Planet::make・Construct（座る・ホットバー・推進機）"]
fn seat_bar_thrusters_and_stage() {
    let mut w = world("seat", json!({}));
    let seat = alpedia::core::construct::Device { def: "seat".into(), dir: 4, name: String::new(), state: Default::default() };
    let thr = |d: usize| alpedia::core::construct::Device { def: "thruster".into(), dir: d, name: String::new(), state: Default::default() };
    let id = put(&mut w, vec![([0, 0, 0], "steel".into(), Some(seat)), ([0, -1, 0], "steel".into(), Some(thr(2))),
                              ([1, 0, 0], "steel".into(), Some(thr(0)))], 0.6);
    w.players[0].seated = Some((id.clone(), [0, 0, 0]));
    let items = w.seat_bar_items(None);
    assert_eq!(items[0]["kind"], "group");
    assert!(items[0]["label"].as_str().unwrap().contains("推進機すべて"));
    assert!(w.seat_bar_set(0, items[0].clone(), None));
    assert!(w.seat_bar_use(0, None));
    assert_eq!(w.seat_bar_state(&items[0], None).as_deref(), Some("ON"));
    assert!(w.seat_bar_use(0, None));
    assert_eq!(w.seat_bar_state(&items[0], None).as_deref(), Some("OFF"));
    w.key_pressed("q", None);
    assert!(w.msgs.back().unwrap().1.contains("動作が設定されていません"));
}

#[test]
#[ignore = "要る：Registry::load・Planet::make・bedlift::bed_point（リスポーン）"]
fn respawn_goes_to_default_spawn() {
    let mut w = world("respawn", json!({}));
    w.players[0].pos = [1e5, 0.0, 0.0];
    w.players[0].jetpack = true;
    w.respawn(None);
    let s = w.default_spawn();
    assert_eq!(w.players[0].pos, s);
    assert!(!w.players[0].jetpack);
    assert!(w.msgs.back().unwrap().1.starts_with("リスポーンしました"));
}

#[test]
#[ignore = "要る：Registry::load・Planet::make・Construct（置く・消す）"]
fn place_and_remove_blocks() {
    use alpedia::core::hooks::Item;
    let mut w = world("place", json!({}));
    let p = w.players[0].pos;
    let hit = w.raycast(p, [0.0, -1.0, 0.0], 1000.0).unwrap();
    assert!(w.place(Some(&hit), &Item::Material("steel".into()), 2, [0.0, 0.0, 1.0]));
    assert_eq!(w.constructs.len(), 1);
    let id = w.constructs.keys().next().unwrap().clone();
    let c = &w.constructs[&id];
    let o = alpedia::core::world::needs::mean8(&c.pos[0..8]);
    let hit = w.raycast(alpedia::util::v3::add(o, [0.0, 3.0, 0.0]), [0.0, -1.0, 0.0], 10.0).unwrap();
    assert_eq!(hit.kind, "voxel");
    assert!(w.place(Some(&hit), &Item::Material("steel".into()), 2, [0.0, 0.0, 1.0]));
    assert_eq!(w.constructs[&id].n(), 2);
    let hit = w.raycast(alpedia::util::v3::add(o, [0.0, 3.0, 0.0]), [0.0, -1.0, 0.0], 10.0).unwrap();
    assert!(w.remove(Some(&hit)));
    assert_eq!(w.constructs[&id].n(), 1);
}

#[test]
#[ignore = "要る：Registry::load・Planet::make（月・小惑星の公転を読み込む）"]
fn moon_orbit_survives_reload() {
    let mut w = world("orbit", json!({"planets": alpedia::core::world::default_bodies("terra", true, false)}));
    assert!(w.planets[1].orbit.is_some());
    run_for(&mut w, 1.0);
    let c = w.planets[1].center;
    let w2 = reload(&mut w);
    assert!(alpedia::util::v3::dist(w2.planets[1].center, c) < 1e-6, "時刻だけで位置が決まる");
    let s = alpedia::util::val::read_json(&w.dir.join("world.json")).unwrap();
    assert!(s["planets"][1]["orbit"].is_object());
    assert_eq!(s.f("time", 0.0), w.time);
}
