//! ワールドが要る機器のテスト。
//! 扉（E・スクリプトで開け閉め・気密・通り抜け・内側の面）、ベッドとエレベーター、レールと車輪、アクチュエーター、サバイバル。

use std::collections::HashSet;

use alpedia::core::construct::{DevIn, VoxelIn};
use alpedia::core::hooks::Hit;
use alpedia::core::rail::{RailAddon, Track};
use alpedia::core::world::World;
use alpedia::util::v3::{self, V3};
use alpedia::util::{Dict, Val, ValExt};
use serde_json::json;

const DT: f64 = 1.0 / 60.0;

fn cfg() -> Val {
    alpedia::util::config::defaults()
}

/// 一時フォルダにワールドを作って読み込む
fn world(tag: &str, settings: Val) -> World {
    let d = std::env::temp_dir().join(format!("alpedia_dev_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("scripts")).unwrap();
    let mut s = alpedia::core::world::default_settings();
    s.insert("name".into(), json!("t"));
    s.insert("format".into(), json!(3));
    s.insert("planets".into(), json!([{"def": "earth", "position": [0, 0, 0], "craters": []}]));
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

/// 地面の上 extra m の点と上向き
fn ground(w: &World, extra: f64) -> (V3, V3) {
    let pl = &w.planets[0];
    let up = [0.0, 1.0, 0.0];
    let r = pl.surface_radius(&[up])[0];
    (v3::madd(pl.center, up, r + extra), up)
}

/// origin（格子の原点）に回さずに置く（Construct.from_voxels + add_construct）
fn put_at(w: &mut World, voxels: &[VoxelIn], origin: V3, name: &str) -> String {
    let c = alpedia::core::world::edit::make_construct(w, voxels, origin, &v3::eye(), 0.5, name, None);
    w.add_construct(c)
}

/// 地面の上 extra m にブロックを置く
fn put(w: &mut World, voxels: &[VoxelIn], extra: f64) -> String {
    let (p, _) = ground(w, extra);
    put_at(w, voxels, p, "test")
}

fn run_for(w: &mut World, seconds: f64) {
    for _ in 0..(seconds / DT) as usize {
        w.step(DT, [0.0; 3], false, [0.0; 3]);
    }
}

fn script(w: &World, name: &str, code: &str) {
    std::fs::write(w.dir.join("scripts").join(name), code).unwrap();
}

fn v(cell: [i64; 3], mat: &str) -> VoxelIn {
    VoxelIn::new(cell, mat)
}

fn vd(cell: [i64; 3], mat: &str, def: &str, dir: i64) -> VoxelIn {
    VoxelIn::with_dev(cell, mat, DevIn::new(def, dir))
}

/// 名前・状態つきの機器
fn vdx(cell: [i64; 3], mat: &str, def: &str, dir: i64, name: Option<&str>, state: Option<Val>) -> VoxelIn {
    let state = state.map(|s| match s {
        Val::Object(o) => o,
        _ => Dict::new(),
    });
    VoxelIn::with_dev(cell, mat, DevIn { def: def.into(), dir: Some(dir), name: name.map(|n| n.to_string()), state })
}

/// ボクセルを触る当たり（{"kind": "voxel", "construct": c, "index": i, "face": f}）
fn vhit(cid: &str, index: usize, face: usize) -> Hit {
    Hit { kind: "voxel".into(), construct: Some(cid.to_string()), index, face, ..Default::default() }
}

fn dev_f(w: &World, cid: &str, i: usize, key: &str) -> f64 {
    w.constructs[cid].devs[i].as_ref().unwrap().state.f(key, f64::NAN)
}

/// 機器の種類で最初の番号
fn dev_index(w: &World, cid: &str, def: &str) -> usize {
    w.constructs[cid].devs.iter().position(|d| d.as_ref().map_or(false, |d| d.def == def)).unwrap()
}

/// 気密の空洞の数（devices.rebuild_networks(c).cavities）
fn cavities(w: &mut World, cid: &str) -> usize {
    let c = w.constructs.get_mut(cid).unwrap();
    alpedia::core::devices::dev_rebuild_networks(c);
    c.devc.net.as_ref().unwrap().cavities.len()
}

// =========================================================================== 扉

/// n×n×n の中が空いた箱。door_cells は扉（+Z 向き）にするセル
fn hollow_box(n: i64, mat: &str, door_cells: &[[i64; 3]]) -> Vec<VoxelIn> {
    let mut out = vec![];
    for x in 0..n {
        for y in 0..n {
            for z in 0..n {
                if 0 < x && x < n - 1 && 0 < y && y < n - 1 && 0 < z && z < n - 1 {
                    continue;
                }
                if door_cells.contains(&[x, y, z]) {
                    out.push(vd([x, y, z], "steel", "door", 4));
                } else {
                    out.push(v([x, y, z], mat));
                }
            }
        }
    }
    out
}

/// 扉が 2 つ（となりどうし）ある箱を置く：(構築物, 扉の番号)
fn door_box(w: &mut World, n: i64) -> (String, Vec<usize>) {
    let doors = [[n / 2, 1, n - 1], [n / 2, 2, n - 1]];
    let cid = put(w, &hollow_box(n, "steel", &doors), 3.0);
    let c = &w.constructs[&cid];
    let ds = doors.iter().map(|d| c.index[d]).collect();
    (cid, ds)
}

#[test]
fn door_e_opens_connected_doors_and_breaks_the_seal() {
    let mut w = world("door_e", json!({}));
    let (cid, ds) = door_box(&mut w, 6);
    run_for(&mut w, 0.1);
    assert_eq!(cavities(&mut w, &cid), 1, "閉じた箱の中は気密");
    let ver = w.constructs[&cid].version;
    w.interact(Some(&vhit(&cid, ds[0], 4)));
    assert!(ds.iter().all(|&i| dev_f(&w, &cid, i, "open") == 1.0), "となりの扉も一緒に開く");
    assert_eq!(w.constructs[&cid].version, ver, "扉の開け閉めでは version は変わらない（手を加えたことにしない）");
    let pts: HashSet<usize> = w.constructs[&cid].phys.topo.points.iter().copied().collect();
    assert!(!ds.iter().any(|i| pts.contains(i)), "開いた扉は形から外れる（通れる・見えない）");
    run_for(&mut w, 0.1);
    assert_eq!(cavities(&mut w, &cid), 0, "扉が開くと気密でなくなる");
    // 開いた扉は E で閉められる（視線はボクセルの箱で当たる）
    let p = w.constructs[&cid].voxel_center(ds[0]);
    let hit = w.raycast(v3::add(p, [0.0, 0.0, 3.0]), [0.0, 0.0, -1.0], 6.0);
    assert_eq!(hit.as_ref().map(|h| (h.kind.as_str(), h.index)), Some(("voxel", ds[0])));
    w.interact(hit.as_ref());
    run_for(&mut w, 0.1);
    assert_eq!(cavities(&mut w, &cid), 1);
}

#[test]
fn door_script_opens_door() {
    let mut w = world("door_script", json!({}));
    script(&w, "d.py", "def tick(api):\n    for d in api.devices('door'):\n        d.open = 1\n");
    let n = 6;
    let mut vox = hollow_box(n, "steel", &[[3, 1, n - 1], [3, 2, n - 1]]);
    vox.push(vd([0, -1, 0], "steel", "battery", 2));
    vox.push(vdx([1, -1, 0], "steel", "computer", 2, None, Some(json!({"script": "d.py", "running": true}))));
    let cid = put(&mut w, &vox, 3.5);
    run_for(&mut w, 0.3);
    let doors: Vec<f64> = w.constructs[&cid].devs.iter().flatten().filter(|d| d.def == "door").map(|d| d.state.f("open", f64::NAN)).collect();
    let ci = dev_index(&w, &cid, "computer");
    let err = w.constructs[&cid].devs[ci].as_ref().unwrap().state.get("error").cloned();
    assert!(!doors.is_empty() && doors.iter().all(|&o| o == 1.0), "スクリプトで扉が開く {doors:?}（コンピューターのエラー {err:?}）");
    assert_eq!(cavities(&mut w, &cid), 0);
}

#[test]
fn door_walk_through_open_door() {
    // A-24：開いた扉は通り抜けられる（人の当たり判定に入らない）。閉じた扉はぶつかる
    let mut w = world("door_walk", json!({}));
    let (cid, ds) = door_box(&mut w, 6);
    run_for(&mut w, 0.1);
    let ctr = w.constructs[&cid].voxel_centers()[ds[0]];
    let hits = |w: &mut World| w.voxel_contacts(ctr, 0.2).into_iter().filter(|h| h.0 == cid).count();
    assert!(hits(&mut w) > 0, "閉じた扉にはぶつかる");
    w.interact(Some(&vhit(&cid, ds[0], 4)));
    assert_eq!(hits(&mut w), 0, "開いた扉は通れる");
    assert!(w.raycast(v3::add(ctr, [0.0, 0.0, 3.0]), [0.0, 0.0, -1.0], 8.0).is_some(), "開いた扉も狙える（E で閉める）");
}

#[test]
fn door_inner_faces_are_marked() {
    // 閉じた空洞の方を向いた面は inner（遠くからは描かない）。扉を開けると無くなる
    let mut w = world("door_inner", json!({}));
    let (cid, ds) = door_box(&mut w, 6);
    let m = alpedia::core::shape::build_mesh(&w.constructs[&cid], true).unwrap();
    assert!(m.inner.iter().any(|&x| x) && !m.inner.iter().all(|&x| x));
    let c = w.constructs.get_mut(&cid).unwrap();
    c.devs[ds[0]].as_mut().unwrap().state.insert("open".into(), json!(1.0));
    c.refresh_shape();
    let m2 = alpedia::core::shape::build_mesh(c, true).unwrap();
    assert!(!m2.inner.iter().any(|&x| x), "開いた箱は全部描く");
}

// =========================================================================== ベッド・エレベーター

/// 下の床（y=0）と 20 m 上の床（y=40）。どちらにもエレベーター（+z 向き）、下の床にベッド・別の名前のエレベーター
fn tower_lift() -> Vec<VoxelIn> {
    let mut out = vec![];
    for y in [0, 40] {
        for x in 0..6 {
            for z in 0..6 {
                out.push(v([x, y, z], "steel"));
            }
        }
    }
    out.push(vd([0, -1, 0], "steel", "anchor", 2));
    out.push(vdx([2, 1, 2], "steel", "elevator", 4, Some("E1"), None));
    out.push(vdx([2, 41, 2], "steel", "elevator", 4, Some("E1"), None));
    out.push(vdx([5, 1, 0], "steel", "elevator", 4, Some("ほか"), None));
    out.push(vd([4, 1, 4], "wood", "bed", 2));
    out.push(vd([4, 1, 5], "wood", "bed", 2));
    out
}

/// セルのブロックを E で触って、出たメッセージをつなげて返す
fn press_e(w: &mut World, cid: &str, cell: [i64; 3]) -> String {
    w.msgs.clear();
    let i = w.constructs[cid].index[&cell];
    w.interact(Some(&vhit(cid, i, 4)));
    w.msgs.iter().map(|m| m.1.clone()).collect::<Vec<_>>().join(" ")
}

fn player_key(w: &World) -> String {
    let n = &w.players[0].name;
    if n.is_empty() { "player".into() } else { n.clone() }
}

#[test]
fn elevator_goes_to_same_name() {
    let mut w = world("lift", json!({}));
    let cid = put(&mut w, &tower_lift(), 1.0);
    let up = [0.0, 1.0, 0.0];
    let (lo, hi) = {
        let c = &w.constructs[&cid];
        (c.voxel_center(c.index[&[2, 1, 2]]), c.voxel_center(c.index[&[2, 41, 2]]))
    };
    let msg = press_e(&mut w, &cid, [2, 1, 2]);
    assert!(msg.contains("上へ"), "{msg}");
    let p = w.players[0].pos;
    let want = -0.25 + w.players[0].radius() + 0.05;
    assert!((v3::dot(v3::sub(p, hi), up) - want).abs() <= 0.05, "上の床の上に立つ");
    assert!(v3::dot(v3::sub(p, hi), [0.0, 0.0, 1.0]) > 0.4, "エレベーターの向きの前に出る");
    let msg = press_e(&mut w, &cid, [2, 41, 2]);
    assert!(msg.contains("下へ"), "{msg}");
    assert!(v3::dot(v3::sub(w.players[0].pos, lo), up) < 1.0);
    // 同じ名前が無い
    let msg = press_e(&mut w, &cid, [5, 1, 0]);
    assert!(msg.contains("同じ名前のエレベーターがありません"), "{msg}");
}

#[test]
fn bed_sets_respawn() {
    let mut w = world("bed", json!({}));
    let cid = put(&mut w, &tower_lift(), 1.0);
    let msg = press_e(&mut w, &cid, [4, 1, 4]);
    assert!(msg.contains("リスポーン"), "{msg}");
    let key = player_key(&w);
    assert_eq!(w.settings["beds"][&key]["cell"], json!([4, 1, 4]));
    w.players[0].pos = v3::add(w.players[0].pos, [300.0, 0.0, 0.0]);
    w.respawn(None);
    let bed = {
        let c = &w.constructs[&cid];
        c.voxel_center(c.index[&[4, 1, 4]])
    };
    assert!(v3::dist(w.players[0].pos, bed) < 1.5, "ベッドの上に戻る");
    // 保存して読み直しても覚えている
    let w2 = reload(&mut w);
    assert!(w2.settings.contains_key("beds"));
    // 構築物が無い（遠くの街など）ときは、ほかの決め方で戻る
    w.constructs.shift_remove(&cid);
    w.respawn(None);
    assert!(v3::dist(w.players[0].pos, bed) > 3.0);
    assert!(w.settings["beds"].get(&key).is_some(), "構築物が無いだけなら覚えたまま");
}

// =========================================================================== レールと車輪

fn rail_line(n0: i64, n1: i64) -> Vec<VoxelIn> {
    let mut out: Vec<VoxelIn> = (n0..n1).map(|i| vd([i, 0, 0], "steel", "rail", 0)).collect();
    out.push(vd([0, -1, 0], "steel", "anchor", 2));
    out
}

/// 車輪 2 つ・操縦席（+x 向き）・バッテリーの小さな台車
fn cart() -> Vec<VoxelIn> {
    vec![vd([0, 0, 0], "steel", "wheel", 4), v([1, 0, 0], "steel"), v([2, 0, 0], "steel"), vd([3, 0, 0], "steel", "wheel", 4),
         vd([1, 1, 0], "steel", "seat", 0), vd([2, 1, 0], "steel", "battery", 2)]
}

/// 線路と台車：(ワールド, 線路, 台車)
fn setup_track(tag: &str, n1: i64) -> (World, String, String) {
    let mut w = world(tag, json!({}));
    let (p, up) = ground(&w, 0.6);
    let tr = put_at(&mut w, &rail_line(-4, n1), p, "線路");
    let c = put_at(&mut w, &cart(), v3::madd(p, up, 0.5), "台車");
    (w, tr, c)
}

fn riding(w: &World, cid: &str) -> bool {
    w.addon::<RailAddon>("rail").unwrap().riding.contains_key(cid)
}

/// 操縦席に座る
fn sit(w: &mut World, cid: &str) {
    let seat = dev_index(w, cid, "seat");
    let cell = w.constructs[cid].cells[seat];
    w.players[0].seated = Some((cid.to_string(), cell));
}

fn keys(w: &mut World, k: &[&str]) {
    w.input_keys = k.iter().map(|s| s.to_string()).collect();
}

#[test]
fn rail_track_from_rail_blocks() {
    let (mut w, tr, c) = setup_track("rail_track", 60);
    run_for(&mut w, 0.6);
    let ra = w.addon::<RailAddon>("rail").unwrap();
    let pre = format!("v:{tr}:");
    let mine: Vec<f64> = ra.vox.iter().filter(|(k, _)| k.starts_with(&pre)).map(|(_, t)| t.length).collect();
    assert_eq!(mine.len(), 1);
    assert!((mine[0] - 64.0 * 0.5).abs() <= 0.6, "長さ {}", mine[0]);
    assert!(ra.riding.contains_key(&c), "車輪の下に線路があれば乗る");
}

#[test]
fn rail_drive_with_keys_and_stop_at_the_end() {
    let (mut w, _tr, c) = setup_track("rail_drive", 40);
    run_for(&mut w, 0.6);
    assert!(riding(&w, &c));
    let x0 = w.constructs[&c].center_of_mass();
    sit(&mut w, &c);
    keys(&mut w, &["w"]);
    let bat = dev_index(&w, &c, "battery");
    let ch0 = dev_f(&w, &c, bat, "charge");
    run_for(&mut w, 2.0);
    let x1 = w.constructs[&c].center_of_mass();
    assert!(x1[0] - x0[0] > 2.0, "W で前（操縦席の向き）へ走る {}", x1[0] - x0[0]);
    assert!(dev_f(&w, &c, bat, "charge") < ch0, "電気を使う");
    run_for(&mut w, 8.0);
    {
        let ra = w.addon::<RailAddon>("rail").unwrap();
        let st = ra.riding[&c].clone();
        let len = ra.track(&st.key).unwrap().length;
        // 端の車止めで止まる（記録は後ろの車輪の位置。前の車輪が端にある）
        assert!(st.s > len - 2.5, "端まで走る {} / {len}", st.s);
        assert!(st.s <= len + 0.3, "端から落ちない {} / {len}", st.s);
        assert!(st.v.abs() < 0.1, "止まる {}", st.v);
    }
    // 離すと止まっている（ブレーキ）
    keys(&mut w, &["s"]);
    run_for(&mut w, 1.0);
    keys(&mut w, &[]);
    run_for(&mut w, 3.0);
    let x2 = w.constructs[&c].center_of_mass();
    run_for(&mut w, 1.0);
    assert!(v3::dist(w.constructs[&c].center_of_mass(), x2) < 0.05);
}

/// 左右のレール（真ん中から 0.75 m）を足す。lift：高さのずれ
fn add_rails(w: &mut World, key: &str, tr: &Track, lift: f64) {
    for (side, off) in [("l", -0.75), ("r", 0.75)] {
        let q = tr.s.iter().map(|&s| { let (r, x, _) = tr.frame([0.0; 3], s); v3::add(x, v3::mv(&r, [off, lift, 0.0])) }).collect();
        w.addon::<RailAddon>("rail").unwrap().add_track(&format!("{key}{side}"), 0, q, None, "").unwrap();
    }
}

/// 3 両の編成を tr の 40 m の所に置き、速さ v で終わりの近くまで走らせる → (進んだ所, 車輪の浮き, 横のずれ)
fn run_train(w: &mut World, tr: &Track, v: f64, vox: &[alpedia::core::buildkit::Vox]) -> (f64, f64, f64) {
    use alpedia::land::megalopolis::build;
    let pc = w.planets[0].center;
    let (rm, xm, _) = tr.frame(pc, 40.0);
    let org = v3::add(xm, v3::mv(&rm, build::car_origin_local(1)));
    let mut c = alpedia::core::buildkit::construct_from_voxels(&w.registry, vox, org, &rm, build::CAR_S, "電車", Some("mt-t")).unwrap();
    c.no_contact = true;
    // 電池は空から：走る電気は屋根の太陽光パネルだけ（X-96）
    for d in c.devs.iter_mut().flatten().filter(|d| d.def == "battery") {
        d.state.insert("charge".into(), json!(0.0));
    }
    let cid = w.add_construct(c);
    let (mut use_max, mut make) = (0.0f64, 0.0f64);
    let eye = v3::add(xm, [0.0, 30.0, 0.0]);
    let (mut lift, mut side, mut end) = (0.0f64, 0.0f64, 0.0f64);
    for n in 0..(40.0 / DT) as usize {
        let t = w.time;
        let s = tr.nearest(pc, w.constructs[&cid].center_of_mass()).0;
        end = end.max(s);
        if s > tr.length - 45.0 {
            break;
        }
        let (_, _, tv) = tr.frame(pc, s);
        w.addon::<RailAddon>("rail").unwrap().cruise(&cid, tv, v, t);
        let p = w.player_mut();
        p.flying = true;
        p.pos = eye;
        p.vel = [0.0; 3];
        w.step(DT, [0.0; 3], false, [0.0; 3]);
        if n < 60 {
            continue; // 置いてから落ち着くまで
        }
        let c = &w.constructs[&cid];
        (use_max, make) = (use_max.max(c.status.demand), c.status.production);
        for (i, _) in c.devs.iter().enumerate().filter(|d| d.1.as_ref().map_or(false, |d| d.def == "wheel")) {
            let (_, up, sd) = tr.nearest(pc, alpedia::core::devices::vox_center(c, i));
            lift = lift.max(up - 0.5); // 車輪の半径 0.5 m
            side = side.max((sd - 0.75).abs()); // 車輪は真ん中から 0.75 m
        }
    }
    println!("編成：{end:.0} / {:.0} m まで・浮き {lift:.2} m・横 {side:.2} m", tr.length);
    let stored = w.constructs[&cid].status.stored;
    println!("電気：発電 {:.0} kW・使う量は最大 {:.0} kW・終わりの電池 {:.1} MJ", make / 1e3, use_max / 1e3, stored / 1e6);
    assert!(make == 0.0 || (make > use_max && stored > 0.0), "屋根の発電で足りる {make} {use_max} {stored}");
    (end, lift, side)
}

/// 太陽光パネルは昼だけ発電し、夜は 0（X-98）。地面に固定したパネルと電池だけの物でも、昼は電池が増える
#[test]
fn solar_panels_make_no_power_at_night() {
    let mut w = world("solar_night", json!({}));
    let cid = put(&mut w, &[vd([0, 0, 0], "glass", "solar_panel", 2), vd([1, 0, 0], "glass", "solar_panel", 2),
                            vdx([2, 0, 0], "steel", "battery", 2, None, Some(json!({"charge": 0.0}))), vd([3, 0, 0], "steel", "anchor", 2)], 0.3);
    let d = v3::unit(v3::sub(w.constructs[&cid].center_of_mass(), w.planets[0].center));
    let (rise, len, day) = w.day_of(0, d).expect("昼と夜がある");
    let mut at = |t: f64| {
        w.time = t;
        w.step(DT, [0.0; 3], false, [0.0; 3]);
        let a = w.constructs[&cid].status.stored;
        run_for(&mut w, 2.0);
        let c = &w.constructs[&cid];
        (c.status.production, c.status.stored - a)
    };
    let (noon, up) = at(rise + 0.5 * len + day);
    let (dark, still) = at(rise + 0.5 * (len + day) + day);
    let (again, _) = at(rise + 0.5 * len + 2.0 * day);
    println!("昼 {noon:.0} W（2 秒で {up:.0} J）・夜 {dark:.0} W（{still:.0} J）・次の昼 {again:.0} W");
    assert!((noon - 3000.0).abs() < 1.0 && (again - 3000.0).abs() < 1.0, "昼は 1 枚 1.5 kW");
    assert!(up > 4000.0, "昼は電池が増える {up}");
    assert!(dark == 0.0 && still.abs() < 1.0, "夜は発電しない {dark} {still}");
}

/// 電車の電気は屋根の太陽光パネルから来る：パネルを外して電池が空なら走らない（X-96）
#[test]
fn rail_train_needs_its_solar_roof() {
    use alpedia::land::megalopolis::build;
    let mut w = world("rail_solar", json!({"full_rigid": true}));
    let (p, _) = ground(&w, 60.0);
    let r0 = p[1] - w.planets[0].center[1];
    let pts = (0..=20).map(|k| v3::scl(v3::unit([k as f64 * 15.0, r0, 0.0]), r0)).collect();
    let tr = Track::new("mid", 0, pts, None, "").unwrap();
    add_rails(&mut w, "own", &tr, 0.0);
    let mut vox = build::train(alpedia::core::paint::mats::ALU_RED, 3);
    for v in vox.iter_mut().filter(|v| v.2.as_ref().map_or(false, |d| d["def"] == "solar_panel")) {
        v.2 = None;
    }
    let (end, _, _) = run_train(&mut w, &tr, 12.0, &vox);
    assert!(end < 60.0, "電気が無いのに走る {end}");
}

/// 3 両の編成が、坂の変わり目（山・谷）と曲線を続けて通っても、車輪が線路から外れない（X-60）。
/// 連結器が左右にしか曲がらないと、編成が 1 本の棒になって車輪が浮く。浮いた車輪に横の案内が無いと、曲線で外れる
#[test]
fn rail_train_follows_crests_sags_and_curves() {
    let mut w = world("rail_train", json!({"full_rigid": true}));
    let (p, _) = ground(&w, 60.0);
    let r0 = p[1] - w.planets[0].center[1];
    // 線路：12 m おき。始まりの 96 m は平らでまっすぐ、その先は 48 m ごとに坂が変わり、途中から半径 130 m で曲がる
    let grades = [0.0, 0.0, -0.08, 0.0, 0.08, -0.08, 0.06, -0.06, 0.0, 0.0];
    let (mut x, mut z, mut h, mut yaw) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    let mut pts: Vec<V3> = vec![];
    for g in grades {
        for _ in 0..4 {
            pts.push(v3::scl(v3::unit([x, r0, z]), r0 + h));
            if pts.len() > 14 {
                yaw += 12.0 / 130.0;
            }
            x += 12.0 * yaw.cos();
            z += 12.0 * yaw.sin();
            h += 12.0 * g;
        }
    }
    let tr = Track::new("mid", 0, pts, None, "").unwrap();
    add_rails(&mut w, "own", &tr, 0.0);
    // 普通の電車と、個室・売店・展望デッキのある長距離列車（X-69）
    use alpedia::land::megalopolis::build;
    for vox in [build::train(alpedia::core::paint::mats::ALU_RED, 3), build::long_train(alpedia::core::paint::mats::ALU_RED)] {
        let (end, lift, side) = run_train(&mut w, &tr, 14.0, &vox);
        w.constructs.shift_remove("mt-t");
        run_for(&mut w, 1.5); // 同じ ID で次の編成を置いても、前の編成の車輪の記録を使わない
        assert!(end > tr.length - 50.0, "終わりの近くまで走る {end}");
        // 坂が 16% 折れる所を 14 m/s で通ると、弾道で 0.25 m まで跳ねる。横の案内が効く高さ（RAIL_HOLD_UP）までに収まればよい
        assert!(lift < 0.3, "車輪が大きく浮かない {lift:.2}");
        assert!(side < 0.3, "車輪が横へ外れない {side:.2}");
    }
}

/// 別の線路と平面で交わっても、その線路へ乗り移らない（X-60）。交わる線のレールが 5 cm 高いと、近い方として選ばれて外れた
#[test]
fn rail_train_keeps_its_track_at_level_crossings() {
    let mut w = world("rail_cross", json!({"full_rigid": true}));
    let (p, _) = ground(&w, 60.0);
    let r0 = p[1] - w.planets[0].center[1];
    let line = |at: f64, deg: f64, a: f64, b: f64| -> Track {
        let (c, s) = (deg.to_radians().cos(), deg.to_radians().sin());
        let pts = (0..=20).map(|k| a + (b - a) * k as f64 / 20.0).map(|d| v3::scl(v3::unit([at + d * c, r0, d * s]), r0)).collect();
        Track::new("mid", 0, pts, None, "").unwrap()
    };
    let tr = line(0.0, 0.0, 0.0, 300.0);
    add_rails(&mut w, "own", &tr, 0.0);
    add_rails(&mut w, "a", &line(110.0, 13.0, -60.0, 60.0), 0.05);
    add_rails(&mut w, "b", &line(190.0, 33.0, -60.0, 60.0), 0.05);
    let (end, _, side) = run_train(&mut w, &tr, 12.0, &alpedia::land::megalopolis::build::train(alpedia::core::paint::mats::ALU_RED, 3));
    assert!(end > tr.length - 50.0, "終わりの近くまで走る {end}");
    assert!(side < 0.3, "交わる線へ乗り移らない {side:.2}");
}

#[test]
fn rail_wheel_e_detaches() {
    let (mut w, _tr, c) = setup_track("rail_detach", 60);
    run_for(&mut w, 0.6);
    let i = dev_index(&w, &c, "wheel");
    w.interact(Some(&vhit(&c, i, 2)));
    assert!(!riding(&w, &c));
    run_for(&mut w, 1.0);
    assert!(!riding(&w, &c), "降ろした車輪はひとりでに乗らない");
    w.interact(Some(&vhit(&c, i, 2)));
    run_for(&mut w, 1.0);
    assert!(riding(&w, &c));
}

/// ローターの先に車輪が 4 つの車（+x 向きの操縦席。A-53）。tq はローターのトルク（-1 は上限なし・0 は自由に回る）
fn rotor_car(tq: f64) -> Vec<VoxelIn> {
    let mut out: Vec<VoxelIn> = (0..4).map(|x| v([x, 1, 0], "steel")).collect();
    for x in [1, 2] {
        for z in [-1, 1] {
            out.push(v([x, 1, z], "steel"));
        }
    }
    let st = || Some(json!({"torque": tq}));
    for x in [0, 3] {
        out.push(vdx([x, 1, 1], "steel", "actuator", 4, None, st()));
        out.push(vd([x, 1, 2], "steel", "wheel", 4));
        out.push(vdx([x, 1, -1], "steel", "actuator", 5, None, st()));
        out.push(vd([x, 1, -2], "steel", "wheel", 4));
    }
    out.push(vd([1, 2, 0], "steel", "seat", 0));
    out.push(vd([2, 2, 0], "steel", "battery", 2));
    out
}

/// 車を置いて 1 秒落ち着かせる
fn car(tag: &str, tq: f64) -> (World, String) {
    let mut w = world(tag, json!({}));
    let (p, up) = ground(&w, 1.0);
    let cid = put_at(&mut w, &rotor_car(tq), v3::madd(p, up, 0.5), "車");
    let c = &w.constructs[&cid];
    let mean = v3::scl(c.pos.iter().fold([0.0; 3], |a, b| v3::add(a, *b)), 1.0 / c.pos.len() as f64);
    w.players[0].pos = v3::add(mean, [5.0, 0.0, 0.0]);
    run_for(&mut w, 1.0);
    (w, cid)
}

#[test]
fn rotor_wheels_drive() {
    let (mut w, cid) = car("wheel_drive", -1.0);
    {
        let c = &w.constructs[&cid];
        let wheels = alpedia::core::devices::dev_ids(c, "wheel");
        assert_eq!(wheels.len(), 4);
        // ra._wheels(c) の「ローターの先の車輪」は c.rotors の b に車輪があること
        assert!(wheels.iter().all(|i| c.rotors.iter().any(|r| r.b == *i)), "ローターの先の車輪");
    }
    let x0 = w.constructs[&cid].center_of_mass();
    sit(&mut w, &cid);
    keys(&mut w, &["w"]);
    run_for(&mut w, 3.0);
    let x1 = w.constructs[&cid].center_of_mass();
    assert!(x1[0] - x0[0] > 1.0, "W でローターが回り、前（操縦席の向き）へ走る {}", x1[0] - x0[0]);
    assert!((x1[2] - x0[2]).abs() < 0.5, "まっすぐ {}", x1[2] - x0[2]);
    keys(&mut w, &[]);
    run_for(&mut w, 2.0);
    let x2 = w.constructs[&cid].center_of_mass();
    run_for(&mut w, 1.0);
    assert!(v3::dist(w.constructs[&cid].center_of_mass(), x2) < 0.1, "離すとローターが止まり、車も止まる");
}

#[test]
fn torque_zero_rolls_free() {
    let mut out = vec![];
    for (tag, tq) in [("wheel_free0", 0.0), ("wheel_free1", -1.0)] {
        let (mut w, cid) = car(tag, tq);
        let c = w.constructs.get_mut(&cid).unwrap();
        c.wake(true);
        for vv in c.vel.iter_mut() {
            vv[0] += 2.0;
        }
        let x0 = c.center_of_mass();
        run_for(&mut w, 1.0);
        out.push(w.constructs[&cid].center_of_mass()[0] - x0[0]);
    }
    assert!(out[0] > 1.0, "トルク 0 の車輪は自由に転がる {}", out[0]);
    assert!(out[1] < 0.6, "止まったローターの車輪は転がらない {}", out[1]);
}

// =========================================================================== アクチュエーター

/// 地面にめり込ませたアンカーの塔と、その上の腕
fn arm_tower(w: &mut World) -> String {
    let (p, _) = ground(w, 0.0);
    let mut vox = vec![vd([0, -1, 0], "steel", "anchor", 2)];
    vox.extend((0..4).map(|y| v([0, y, 0], "steel")));
    vox.push(vdx([0, 4, 0], "steel", "actuator", 0, Some("肩"), None));
    vox.push(vd([0, 0, 1], "steel", "battery", 2));
    vox.extend([1, 2, 3].map(|x| v([x, 4, 0], "steel")));
    vox.push(v([1, 5, 0], "steel"));
    vox.push(v([1, 6, 0], "steel"));
    let cid = put_at(w, &vox, v3::sub(p, [0.25, 0.0, 0.25]), "塔");
    let c0 = w.constructs[&cid].voxel_center(0);
    assert!(w.planets[0].sdf(&[c0])[0] < 0.0, "アンカーは地面の中");
    cid
}

#[test]
fn attach_aligns_the_free_side() {
    // 固定された構築物と固定されていない構築物をアクチュエーターで結合：固定されていない側が合わせられる。
    let mut w = world("act_attach", json!({"full_rigid": true}));
    let tid = arm_tower(&mut w);
    let p0 = w.constructs[&tid].pos.clone();
    let tip = {
        let c = &w.constructs[&tid];
        c.voxel_center(c.index[&[3, 4, 0]])
    };
    let vox = vec![vdx([0, 0, 0], "steel", "actuator", 1, Some("手"), None), v([1, 0, 0], "steel")];
    let fid = put_at(&mut w, &vox, v3::sub(v3::add(tip, [0.55, 0.04, 0.03]), [0.25; 3]), "自由");
    let i = w.constructs[&fid].index[&[0, 0, 0]];
    assert_eq!(alpedia::core::actuator::act_cmd_attach(&mut w, &fid, i), "結合しました");
    let m = &w.constructs[&fid];
    assert!(m.anchored() && m.is_static());
    let tower: Vec<usize> = m.cells.iter().filter(|x| **x != [0, 0, 0] && **x != [1, 0, 0]).map(|x| m.index[x]).collect();
    let moved = tower.iter().flat_map(|&k| m.pos[8 * k..8 * k + 8].iter()).zip(p0.iter())
        .map(|(a, b)| (0..3).map(|q| (a[q] - b[q]).abs()).fold(0.0, f64::max)).fold(0.0, f64::max);
    assert!(moved < 1e-6, "固定されている側は動かない {moved}");
    let hand = m.voxel_center(m.index[&[0, 0, 0]]);
    assert!(v3::dist(hand, v3::add(tip, [0.5, 0.0, 0.0])) < 1e-6, "格子の位置に合わせる");
}

#[test]
fn rotor_and_piston() {
    // ローターは回すだけ、ピストンは押し出し・引き込みだけ。分離・結合はどちらも。古いアクチュエーターの読み替え。
    use alpedia::core::actuator as act;
    use alpedia::script::control::Port;
    let mut w = world("act_rotor_piston", json!({}));
    let cid = put(&mut w, &[vd([0, 0, 0], "steel", "battery", 2), vdx([1, 0, 0], "steel", "actuator", 2, Some("rot"), None),
                            v([1, 1, 0], "steel"), vdx([2, 0, 0], "steel", "piston", 2, Some("pis"), None), v([2, 1, 0], "steel")], 3.0);
    let p = Port::new(&cid);
    let (ri, pi) = {
        let c = &w.constructs[&cid];
        (c.index[&[1, 0, 0]], c.index[&[2, 0, 0]])
    };
    {
        let c = &w.constructs[&cid];
        assert_eq!((act::motion(c.devs[ri].as_ref(), Some(&c.reg)), act::motion(c.devs[pi].as_ref(), Some(&c.reg))), ("rotor", "piston"));
    }
    assert_eq!(w.registry.device("actuator").unwrap()["name"], "ローター");
    p.act_rotate(&mut w, ri as i64, 90.0, None, false).unwrap();
    assert!(p.act_extend(&mut w, ri as i64, 1.0, None, false).is_err());
    assert!(p.act_rotate(&mut w, pi as i64, 90.0, None, false).is_err());
    p.act_extend(&mut w, pi as i64, 1.0, None, false).unwrap();
    assert_eq!(dev_f(&w, &cid, pi, "ext_target"), 1.0);
    assert_eq!(w.constructs[&cid].devs[pi].as_ref().unwrap().state["preset"]["action"], "extend", "ピストンの既定の動作は押し出し");
    let set = |w: &mut World, k: &str, val: Val| {
        w.constructs.get_mut(&cid).unwrap().devs[ri].as_mut().unwrap().state.insert(k.into(), val);
    };
    set(&mut w, "preset", json!({"action": "extend", "amount": 1.0, "speed": 0.5})); // できない動作の設定
    let m = act::act_execute_preset(&mut w, &cid, ri);
    assert!(m.contains("回転"), "ローターの既定（回転）にする {m}");
    set(&mut w, "preset", json!({"action": "none", "amount": 0.0, "speed": 90.0}));
    set(&mut w, "angle_target", json!(0.0));
    let m = act::act_execute_preset(&mut w, &cid, ri);
    assert!(m.contains("なし"), "動作「なし」は動かさない {m}");
    assert_eq!(dev_f(&w, &cid, ri, "angle_target"), 0.0);
    assert!(p.act_detach(&mut w, pi as i64).unwrap());
    assert!(p.act_detach(&mut w, ri as i64).unwrap());
}

#[test]
fn actuator_rotates() {
    let mut w = world("act_rotates", json!({}));
    script(&w, "a.py", "def tick(api):\n    a = api.device('arm')\n    if not api.memory.get('sent'):\n        a.rotate_to(90, speed=180)\n        api.memory['sent'] = True\n");
    let cid = put(&mut w, &[vd([0, 0, 0], "steel", "battery", 2),
                            vdx([1, 0, 0], "steel", "computer", 2, None, Some(json!({"script": "a.py", "running": true}))),
                            vdx([2, 0, 0], "steel", "actuator", 2, Some("arm"), None), v([2, 1, 0], "steel"), v([3, 1, 0], "steel")], 3.0);
    run_for(&mut w, 2.0);
    let i = dev_index(&w, &cid, "actuator");
    let a = dev_f(&w, &cid, i, "angle");
    assert!((a - 90.0).abs() < 5e-4, "90° 回る {a}");
    assert_eq!(w.constructs.len(), 1);
}

// =========================================================================== サバイバル

#[test]
fn survival_is_a_mode() {
    // サバイバルは本体の遊び方（world.json の mode）。MOD なしで資源のルールと目標が入る
    let mut w = world("survival", json!({"mode": "survival"}));
    assert!(!w.creative());
    let names: Vec<String> = w.addons.iter().map(|a| a.borrow().name().to_string()).collect();
    assert_eq!(names, ["survival", "rail"], "レールは本体の機能");
    assert_eq!(w.addons[0].borrow().mod_id(), "", "MOD ではない");
    assert!(w.players[0].inventory.get("iron").copied().unwrap_or(0.0) > 0.0, "最初の所持品");
    w.save();
    let w2 = reload(&mut w);
    assert!(!w2.creative());
    let s = alpedia::util::val::read_json(&w.dir.join("world.json")).unwrap();
    assert_eq!(s["mode"], "survival");
    assert!(world("survival_none", json!({})).creative(), "mode が無ければクリエイティブ");
}
