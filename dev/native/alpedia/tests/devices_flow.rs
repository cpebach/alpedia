//! 機器のテスト（dev/tests/test_core.py の TestFuelAndFlow・TestRadio・light、test_door.py の気密を写した物）。
//! ワールドの物理は使わず、構築物を直接作って機器の 1 ティック（dev_update）と E の操作を呼ぶ。

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, OnceLock};

use alpedia::core::construct::{link_key, Cell, Construct, Device, Mode, PowerStatus, CORNER_BITS, DIRS};
use alpedia::core::devices::{self, dev_update, interact_construct};
use alpedia::core::registry::Registry;
use alpedia::core::{actuator, devstate, radio, rail};
use alpedia::util::{Dict, Val};
use serde_json::json;

const DT: f64 = 1.0 / 60.0;

fn reg() -> Arc<Registry> {
    static R: OnceLock<Arc<Registry>> = OnceLock::new();
    R.get_or_init(|| Arc::new(Registry::load(&[]))).clone()
}

/// 構築物を作る（となりどうしは結合。原点に置く）
fn mk(vox: Vec<(Cell, &str, Option<Val>)>) -> Construct {
    let reg = reg();
    let size = 0.5;
    let n = vox.len();
    let mut c = Construct {
        id: "c".into(),
        name: "test".into(),
        size,
        cells: vec![],
        mats: vec![],
        devs: vec![],
        links: BTreeSet::new(),
        extras: BTreeMap::new(),
        pos: vec![],
        rest: vec![],
        storage: Dict::new(),
        cavity_air: HashMap::new(),
        anchor_to: None,
        soft_ok: false,
        reg: reg.clone(),
        vel: vec![[0.0; 3]; 8 * n],
        act_scale: vec![[1.0; 3]; n],
        far_time: 0.0,
        version: 1,
        powered: false,
        status: PowerStatus::default(),
        index: HashMap::new(),
        mode: Mode::Soft,
        no_contact: false,
        ext_colliders: vec![],
        ext_events: vec![],
        asleep: false,
        sleep_t: 0.0,
        frame: -2,
        force: vec![[0.0; 3]; 8 * n],
        mass: vec![],
        inv_mass: vec![],
        rotors: vec![],
        dirty: true,
        notes: vec![],
        settle: 0.0,
        stage_req: false,
        door_ver: 0,
        slow_dt: 0.0,
        phys: Default::default(),
        devc: Default::default(),
    };
    for (k, (cell, mat, dev)) in vox.into_iter().enumerate() {
        c.cells.push(cell);
        c.mats.push(mat.to_string());
        c.index.insert(cell, k);
        let dev = dev.map(|d| {
            let def = d["def"].as_str().unwrap().to_string();
            let dd = reg.device(&def).cloned().unwrap_or(Val::Null);
            let t = dd["type"].as_str().unwrap_or("").to_string();
            let st = devstate::normalize_val(&t, devices::params_of(&dd), d.get("state").unwrap_or(&Val::Null), "");
            Device { name: dd["name"].as_str().unwrap_or(&def).to_string(), def, dir: d["dir"].as_u64().unwrap_or(2) as usize, state: st }
        });
        c.devs.push(dev);
        let dens = reg.material(mat).density;
        let mut rest = [[0.0; 3]; 8];
        for (q, b) in CORNER_BITS.iter().enumerate() {
            let p = [(cell[0] as f64 + b[0]) * size, (cell[1] as f64 + b[1]) * size, (cell[2] as f64 + b[2]) * size];
            c.pos.push(p);
            rest[q] = [(b[0] - 0.5) * size, (b[1] - 0.5) * size, (b[2] - 0.5) * size];
            c.mass.push(dens * size.powi(3) / 8.0);
            c.inv_mass.push(8.0 / (dens * size.powi(3)));
        }
        c.rest.push(rest);
    }
    for a in c.cells.clone() {
        for d in DIRS {
            let b = [a[0] + d[0], a[1] + d[1], a[2] + d[2]];
            if c.index.contains_key(&b) {
                c.links.insert(link_key(a, b));
            }
        }
    }
    c
}

fn dev(def: &str, dir: usize, st: Val) -> Option<Val> {
    Some(json!({"def": def, "dir": dir, "state": st}))
}

fn run(c: &mut Construct, secs: f64) {
    for _ in 0..(secs / DT).round() as usize {
        dev_update(c, DT, 1.0);
    }
}

fn idx(c: &Construct, def: &str, k: usize) -> usize {
    (0..c.devs.len()).filter(|&i| c.devs[i].as_ref().map_or(false, |d| d.def == def)).nth(k).unwrap()
}

fn st<'a>(c: &'a Construct, def: &str, k: usize) -> &'a Dict {
    &c.devs[idx(c, def, k)].as_ref().unwrap().state
}

fn f(d: &Dict, k: &str) -> f64 {
    d.get(k).and_then(|v| v.as_f64()).unwrap_or(0.0)
}

fn b(d: &Dict, k: &str) -> bool {
    d.get(k).map_or(false, alpedia::util::val::truthy)
}

fn tank() -> Option<Val> {
    dev("tank", 2, json!({"contents": {"fuel": 600.0}}))
}

#[test]
fn direct_tank_burns_full_and_cannot_stop() {
    let mut c = mk(vec![([0, 0, 0], "steel", dev("battery", 2, json!({}))), ([1, 0, 0], "steel", tank()),
                        ([2, 0, 0], "steel", dev("pipe", 2, json!({}))), ([3, 0, 0], "steel", dev("thruster", 2, json!({})))]);
    run(&mut c, 0.3);
    assert!(!b(st(&c, "thruster", 0), "lit"), "点火するまでは燃えない");
    let charge0 = f(st(&c, "battery", 0), "charge");
    let t = idx(&c, "thruster", 0);
    assert_eq!(interact_construct(&mut c, t), None);
    run(&mut c, 0.5);
    assert!(b(st(&c, "thruster", 0), "lit"));
    assert!((f(st(&c, "thruster", 0), "firing") - 1.0).abs() < 1e-3, "バルブなし：全開");
    assert!(c.notes.iter().any(|n| n.contains("点火しました")));
    assert!(interact_construct(&mut c, t).unwrap().contains("燃焼中"), "E でも消せない");
    run(&mut c, 0.2);
    assert!(b(st(&c, "thruster", 0), "lit"));
    assert!(f(st(&c, "battery", 0), "charge") > charge0 - 20000.0 + 1.0, "点火で使い、燃焼で発電");
    assert!(c.status.production > 15000.0);
    let fuel = f(st(&c, "tank", 0).get("contents").unwrap().as_object().unwrap(), "fuel");
    assert!(fuel < 600.0 - 6.0 * 0.6);
    // 推力がかかっている（向き 2 = +Y の軸に沿って）
    let tot = c.force.iter().fold([0.0; 3], |a, v| alpedia::util::v3::add(a, *v));
    assert!(tot[0].abs() < 1e-6 && tot[2].abs() < 1e-6, "推力 {tot:?}");
    assert!(tot[1].abs() > 1000.0, "推力 {tot:?}");
}

#[test]
fn valve_sets_thrust_and_closing_puts_it_out() {
    let mut c = mk(vec![([0, 0, 0], "steel", dev("battery", 2, json!({}))), ([1, 0, 0], "steel", tank()),
                        ([2, 0, 0], "steel", dev("valve", 2, json!({"open": 0.4}))), ([3, 0, 0], "steel", dev("thruster", 2, json!({})))]);
    let t = idx(&c, "thruster", 0);
    let v = idx(&c, "valve", 0);
    interact_construct(&mut c, t);
    run(&mut c, 0.3);
    assert!((f(st(&c, "thruster", 0), "firing") - 0.4).abs() < 1e-3);
    c.devs[v].as_mut().unwrap().state.insert("open".into(), json!(0.8));
    run(&mut c, 0.1);
    assert!((f(st(&c, "thruster", 0), "firing") - 0.8).abs() < 1e-3);
    assert_eq!(interact_construct(&mut c, v).unwrap(), "バルブ: 閉".replace("バルブ", &c.devs[v].as_ref().unwrap().name));
    run(&mut c, 0.1);
    assert!(!b(st(&c, "thruster", 0), "lit"), "閉じる → 消える");
    interact_construct(&mut c, v);
    run(&mut c, 0.1);
    assert!(!b(st(&c, "thruster", 0), "lit"), "開け直しても、点火し直すまで燃えない");
    assert!((f(st(&c, "valve", 0), "open") - 0.8).abs() < 1e-9);
}

#[test]
fn one_valve_is_shared_and_back_to_back_makes_only_power() {
    let mut c = mk(vec![([-1, 1, 0], "steel", dev("battery", 2, json!({}))), ([0, 1, 0], "steel", tank()),
                        ([1, 1, 0], "steel", dev("valve", 2, json!({"open": 0.5}))), ([2, 1, 0], "steel", dev("pipe", 2, json!({}))),
                        ([2, 1, 1], "steel", dev("thruster", 4, json!({}))), ([2, 1, -1], "steel", dev("thruster", 5, json!({})))]);
    run(&mut c, 0.5);
    for k in 0..2 {
        let t = idx(&c, "thruster", k);
        interact_construct(&mut c, t);
    }
    run(&mut c, 2.0);
    for k in 0..2 {
        assert!((f(st(&c, "thruster", k), "firing") - 0.25).abs() < 1e-3);
    }
    assert!((c.status.production - 10000.0).abs() < 1.0);
    let fz: f64 = c.force.iter().map(|v| v[2]).sum();
    assert!(fz.abs() < 1e-6, "向かい合わせの推進機は打ち消し合う");
}

#[test]
fn ignition_needs_power() {
    let mut c = mk(vec![([1, 0, 0], "steel", tank()), ([3, 0, 0], "steel", dev("thruster", 2, json!({}))),
                        ([2, 0, 0], "steel", dev("pipe", 2, json!({})))]);
    let t = idx(&c, "thruster", 0);
    interact_construct(&mut c, t);
    run(&mut c, 0.2);
    assert!(!b(st(&c, "thruster", 0), "lit"));
    assert!(st(&c, "thruster", 0)["error"].as_str().unwrap().contains("電気"));
}

fn plant(open_tank: f64, open_thr: f64) -> Construct {
    mk(vec![
        ([0, 0, 0], "steel", dev("refiner", 2, json!({"store": {"water": 200.0}}))),
        ([-1, 0, 0], "steel", dev("valve", 2, json!({"open": open_tank}))),
        ([-2, 0, 0], "steel", dev("tank", 2, json!({}))),
        ([1, 0, 0], "steel", dev("valve", 2, json!({"open": open_thr}))),
        ([2, 0, 0], "steel", dev("thruster", 3, json!({}))),
        ([0, 1, 0], "steel", dev("battery", 2, json!({"charge": 2.0e7}))),
    ])
}

#[test]
fn refiner_fuel_goes_through_open_valves() {
    for (open_tank, open_thr) in [(1.0, 0.0), (0.0, 1.0), (1.0, 1.0), (0.0, 0.0)] {
        let mut c = plant(open_tank, open_thr);
        run(&mut c, 5.0);
        let store = |c: &Construct| f(st(c, "refiner", 0).get("store").unwrap().as_object().unwrap(), "fuel");
        let before = store(&c);
        let t = idx(&c, "thruster", 0);
        c.devs[t].as_mut().unwrap().state.insert("ignite".into(), json!(true));
        run(&mut c, 0.5);
        let tankf = st(&c, "tank", 0).get("contents").and_then(|v| v.as_object()).map_or(0.0, |o| f(o, "fuel"));
        let made = store(&c);
        if open_tank > 0.0 && open_thr == 0.0 {
            assert!(tankf > 0.0);
            assert!(made < 1e-6, "できた燃料はタンクへ流れた");
        } else {
            assert_eq!(tankf, 0.0, "{open_tank} {open_thr}");
        }
        if open_tank == 0.0 && open_thr == 0.0 {
            assert!(made > 0.0);
        }
        if open_thr > 0.0 && open_tank == 0.0 {
            assert!(before > 0.0);
            assert!(made < before, "推進機が精錬機の燃料を燃やしている");
        }
    }
}

#[test]
fn iron_moves_to_fabricator_only_when_connected() {
    let cases: Vec<(&str, Vec<(Cell, &str, Option<Val>)>)> = vec![
        ("adjacent", vec![([1, 0, 0], "steel", dev("fabricator", 2, json!({})))]),
        ("pipe", vec![([1, 0, 0], "steel", dev("pipe", 2, json!({}))), ([2, 0, 0], "steel", dev("fabricator", 2, json!({})))]),
        ("valve_closed", vec![([1, 0, 0], "steel", dev("valve", 2, json!({"open": 0.0}))), ([2, 0, 0], "steel", dev("fabricator", 2, json!({})))]),
        ("apart", vec![([1, 0, 0], "steel", None), ([2, 0, 0], "steel", dev("fabricator", 2, json!({})))]),
    ];
    for (name, rest) in cases {
        let mut v = vec![([0, 0, 0], "steel", dev("refiner", 2, json!({"store": {"ore": 60.0}}))),
                         ([0, 1, 0], "steel", dev("battery", 2, json!({"charge": 2.0e7})))];
        v.extend(rest);
        let mut c = mk(v);
        run(&mut c, 9.0);
        let fab = f(st(&c, "fabricator", 0)["store"].as_object().unwrap(), "parts");
        let iron = f(st(&c, "refiner", 0)["store"].as_object().unwrap(), "iron");
        if name == "adjacent" || name == "pipe" {
            assert!(fab > 0.0, "{name}");
        } else {
            assert_eq!(fab, 0.0, "{name}");
            assert!(iron > 0.0, "{name}");
        }
        assert!(devices::dev_storage_total(&c).get("iron").copied().unwrap_or(0.0) >= 0.0);
    }
}

#[test]
fn light_needs_power() {
    let mut lit = mk(vec![([0, 0, 0], "steel", dev("battery", 2, json!({"charge": 1.0e6}))),
                          ([1, 0, 0], "glass", dev("light", 2, json!({"enabled": true, "group": "g"})))]);
    let mut dark = mk(vec![([0, 0, 0], "glass", dev("light", 2, json!({"enabled": true})))]);
    run(&mut lit, 0.3);
    run(&mut dark, 0.3);
    assert!(b(st(&lit, "light", 0), "active"), "バッテリーがあれば光る");
    assert!(!b(st(&dark, "light", 0), "active"), "電気が無ければ光らない");
    assert!(f(st(&lit, "battery", 0), "charge") < 1.0e6, "電気を使う");
    let l = idx(&lit, "light", 0);
    assert!(interact_construct(&mut lit, l).unwrap().ends_with("OFF"));
    run(&mut lit, 0.1);
    assert!(!b(st(&lit, "light", 0), "active"), "消すと光らない");
    let c0 = f(st(&lit, "battery", 0), "charge");
    run(&mut lit, 0.3);
    assert!((f(st(&lit, "battery", 0), "charge") - c0).abs() < 1e-6);
}

/// n×n×n の中が空いた箱（door_cells は扉）
fn hollow_box(n: i64, doors: &[Cell]) -> Vec<(Cell, &'static str, Option<Val>)> {
    let mut v = vec![];
    for x in 0..n {
        for y in 0..n {
            for z in 0..n {
                if 0 < x && x < n - 1 && 0 < y && y < n - 1 && 0 < z && z < n - 1 {
                    continue;
                }
                let d = if doors.contains(&[x, y, z]) { dev("door", 4, json!({})) } else { None };
                v.push(([x, y, z], "steel", d));
            }
        }
    }
    v
}

#[test]
fn door_opens_connected_doors_and_breaks_the_seal() {
    let n = 6;
    let doors = [[n / 2, 1, n - 1], [n / 2, 2, n - 1]];
    let mut c = mk(hollow_box(n, &doors));
    let ds: Vec<usize> = doors.iter().map(|d| c.index[d]).collect();
    devices::dev_rebuild_networks(&mut c);
    assert_eq!(c.devc.net.as_ref().unwrap().cavities.len(), 1, "閉じた箱の中は気密");
    let ver = c.version;
    let msg = interact_construct(&mut c, ds[0]).unwrap();
    assert!(msg.contains("開けました") && msg.contains("扉 2 個"), "{msg}");
    assert!(ds.iter().all(|&i| f(&c.devs[i].as_ref().unwrap().state, "open") == 1.0), "となりの扉も一緒に開く");
    assert_eq!(c.version, ver, "扉の開け閉めでは version は変わらない");
    assert!(c.dirty);
    run(&mut c, DT);
    assert_eq!(c.devc.net.as_ref().unwrap().cavities.len(), 0, "扉が開くと気密でなくなる");
    interact_construct(&mut c, ds[1]);
    run(&mut c, DT);
    assert_eq!(devices::dev_cavity_report(&mut c).len(), 1);
}

#[test]
fn air_vent_fills_the_cavity() {
    let n = 4;
    let mut v = hollow_box(n, &[]);
    // 壁の 1 つを通気口に、その外にタンク（空気）とバッテリー
    let k = v.iter().position(|x| x.0 == [1, 1, 0]).unwrap();
    v[k].2 = dev("air_vent", 2, json!({}));
    v.push(([1, 1, -1], "steel", dev("tank", 2, json!({"contents": {"air": 100.0}}))));
    v.push(([0, 0, -1], "steel", dev("battery", 2, json!({"charge": 1.0e7}))));
    let mut c = mk(v);
    run(&mut c, 2.0);
    let rep = devices::dev_cavity_report(&mut c);
    assert_eq!(rep.len(), 1);
    assert!(rep[0].2 > 50.0, "空気が入った {}", rep[0].2);
    assert!(b(st(&c, "air_vent", 0), "cavity"));
}

#[test]
fn piston_extends_with_power() {
    let mut c = mk(vec![([0, 0, 0], "steel", dev("battery", 2, json!({"charge": 1.0e7}))),
                        ([1, 0, 0], "steel", dev("piston", 0, json!({}))), ([2, 0, 0], "steel", None)]);
    let p = idx(&c, "piston", 0);
    assert!(actuator::act_check_action(&c, p, "rotate").is_err());
    assert!(actuator::is_attached(&c, p));
    actuator::act_cmd_extend(&mut c, p, Some(5.0), None, false);
    assert_eq!(f(st(&c, "piston", 0), "ext_target"), 1.0, "最大 1 ブロック");
    run(&mut c, 1.0);
    let e = f(st(&c, "piston", 0), "ext");
    assert!((e - 0.5).abs() < 0.02, "0.5 ブロック/秒 {e}");
    assert!((c.act_scale[p][0] - (1.0 + e)).abs() < 1e-9);
    assert!(b(st(&c, "piston", 0), "attached"));
    run(&mut c, 1.5);
    assert!((f(st(&c, "piston", 0), "ext") - 1.0).abs() < 1e-9);
    actuator::act_cmd_retract(&mut c, p, 1.0, None);
    assert_eq!(f(st(&c, "piston", 0), "ext_target"), 0.0);
}

#[test]
fn hinge_is_clamped() {
    let mut c = mk(vec![([0, 0, 0], "steel", dev("hinge", 2, json!({}))), ([0, 1, 0], "steel", None)]);
    actuator::act_cmd_rotate(&mut c, 0, 200.0, Some(10000.0), false);
    assert_eq!(f(st(&c, "hinge", 0), "angle_target"), 90.0);
    assert_eq!(f(st(&c, "hinge", 0), "rot_speed"), 3600.0);
    assert_eq!(actuator::act_output_angle(&c, 0, None), 0.0);
    assert_eq!(actuator::measure_twist(&c, 0).map(|x| x.abs() < 1e-9), Some(true));
}

#[test]
fn anchored_actuator_is_locked() {
    let mut c = mk(vec![([0, 0, 0], "steel", dev("anchor", 2, json!({}))), ([1, 0, 0], "steel", dev("battery", 2, json!({"charge": 1.0e7}))),
                        ([2, 0, 0], "steel", dev("actuator", 0, json!({}))), ([3, 0, 0], "steel", dev("anchor", 2, json!({})))]);
    let a = idx(&c, "actuator", 0);
    actuator::act_cmd_rotate(&mut c, a, 90.0, None, false);
    run(&mut c, 0.2);
    assert!(st(&c, "actuator", 0).get("error").and_then(|v| v.as_str()).unwrap_or("").contains("アンカー"), "{:?} {:?}", st(&c, "actuator", 0), c.status);
    assert_eq!(f(st(&c, "actuator", 0), "angle"), 0.0);
}

#[test]
fn radio_send_receive_and_range() {
    let station = |dz: f64, id: &str| {
        let mut c = mk(vec![([0, 0, 0], "steel", dev("battery", 2, json!({}))), ([2, 0, 0], "aluminum", dev("antenna", 2, json!({})))]);
        c.id = id.into();
        c.name = id.into();
        for p in c.pos.iter_mut() {
            p[2] += dz;
        }
        run(&mut c, DT);
        c
    };
    let tx = station(0.0, "tx");
    let rx = station(8.0, "rx");
    let far = station(5000.0, "far");
    let mut bus = radio::RadioBus::new();
    bus.send(&tx, 1.0, "ch", &json!({"t": 1.0})).unwrap();
    let mut mem = Dict::new();
    let got = bus.receive(&rx, 1.1, &mut mem, "ch").unwrap();
    assert_eq!(got.len(), 1);
    assert!((got[0]["distance"].as_f64().unwrap() - 8.0).abs() < 1.0);
    assert_eq!(got[0]["from"], "tx");
    assert!(bus.receive(&rx, 1.2, &mut mem, "ch").unwrap().is_empty(), "1 回だけ受け取る");
    assert_eq!(bus.latest(&rx, 1.2, "ch", Val::Null, 1.0).unwrap()["t"], 1.0);
    assert!(bus.receive(&far, 1.1, &mut Dict::new(), "ch").unwrap().is_empty(), "遠すぎる");
    assert!(bus.receive(&tx, 1.1, &mut Dict::new(), "ch").unwrap().is_empty(), "自分の声は聞こえない");
    assert!(bus.receive(&rx, 5.0, &mut Dict::new(), "ch").unwrap().is_empty(), "古い物は消える");
    let none = mk(vec![([0, 0, 0], "steel", dev("battery", 2, json!({})))]);
    assert!(bus.send(&none, 1.0, "ch", &json!(1)).unwrap_err().contains("アンテナ"));
    assert!(bus.send(&tx, 1.0, "ch", &json!("x".repeat(5000))).is_err());
}

#[test]
fn rail_blocks_make_one_track() {
    let mut v = vec![];
    for x in 0..5 {
        v.push(([x, 0, 0], "steel", dev("rail", 0, json!({}))));
    }
    // 曲がり角（+Z へ）
    v.push(([4, 0, 1], "steel", dev("rail", 4, json!({}))));
    let c = mk(v);
    let ids = devices::dev_ids(&c, "rail");
    let tr = rail::tracks_from_voxels(&c, [0.0, -1000.0, 0.0], &ids);
    assert_eq!(tr.len(), 1, "つながったレールは 1 本");
    assert_eq!(tr[0].len(), 6 + 2);
    let single = mk(vec![([0, 0, 0], "steel", dev("rail", 0, json!({})))]);
    let tr = rail::tracks_from_voxels(&single, [0.0, -1000.0, 0.0], &[0]);
    assert_eq!(tr.len(), 1);
    assert!((alpedia::util::v3::dist(tr[0][0], tr[0][1]) - 0.5).abs() < 1e-9);
}

#[test]
fn interact_messages() {
    let mut c = mk(vec![([0, 0, 0], "steel", dev("battery", 2, json!({"charge": 2.5e6}))), ([1, 0, 0], "steel", dev("crank", 2, json!({}))),
                        ([2, 0, 0], "steel", dev("computer", 2, json!({"script": "a.py"}))), ([3, 0, 0], "steel", dev("air_vent", 2, json!({}))),
                        ([4, 0, 0], "steel", dev("tank", 2, json!({"contents": {"fuel": 12.4}})))]);
    let name = |c: &Construct, i: usize| c.devs[i].as_ref().unwrap().name.clone();
    assert_eq!(interact_construct(&mut c, 0).unwrap(), format!("{}: 2.50 MJ", name(&c, 0)));
    assert_eq!(interact_construct(&mut c, 1).unwrap(), format!("{}: 5.0 kJ 発電", name(&c, 1)));
    assert_eq!(interact_construct(&mut c, 2).unwrap(), format!("{}: 起動（a.py）", name(&c, 2)));
    assert_eq!(interact_construct(&mut c, 3).unwrap(), format!("{}: モード drain", name(&c, 3)));
    assert_eq!(interact_construct(&mut c, 4).unwrap(), format!("{}: fuel 12kg", name(&c, 4)));
    run(&mut c, DT);
    assert!(f(&c.devs[0].as_ref().unwrap().state, "charge") > 2.5e6, "手回しの分が入る");
}
