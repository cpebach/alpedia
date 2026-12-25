//! 球の惑星・地図・景色の箱・組み立ての道具（core::planet・scenery・buildkit）のテスト。

use alpedia::core::buildkit::{anchor_cells, anchor_center, anchored, axes, grounded, root_cells, Kit, LightOpt, Side};
use alpedia::core::planet::Planet;
use alpedia::core::scenery::{colliders, push_sphere, raycast_hit, BoxOpt, Map, Scenery};
use alpedia::util::v3;
use alpedia::util::{Val, ValExt};

fn planet_def(id: &str) -> Val {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("sauce/base/planets/base.json");
    let v: Val = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    v.as_array().unwrap().iter().find(|d| d.s("id", "") == id).unwrap().clone()
}

#[test]
fn sphere_planet_basics() {
    let ov = serde_json::json!({"name": "小惑星B", "seed": 22, "radius": 300});
    let mut pl = Planet::make(&planet_def("asteroid"), [10.0, -20.0, 5.0], &ov).unwrap();
    assert_eq!(pl.name, "小惑星B");
    assert_eq!(pl.radius, 300.0);
    assert_eq!(pl.seed, 22);
    assert!(!pl.has_water() && !pl.has_caves());
    let up = [0.0, 1.0, 0.0];
    let r = pl.surface_radius(&[up])[0];
    let g = v3::madd(pl.center, up, r);
    // 地表の上下で符号が変わる・掘った穴の中心は地中ではない
    assert!(pl.sdf(&[v3::madd(g, up, 1.0)])[0] > 0.0);
    assert!(pl.sdf(&[v3::madd(g, up, -3.0)])[0] < 0.0);
    let v0 = pl.version;
    pl.dig(v3::madd(g, up, -1.0), 2.0);
    assert_eq!(pl.version, v0 + 1);
    assert!(pl.sdf(&[v3::madd(g, up, -1.0)])[0] >= 2.0 - 1e-6);
    // 視線
    let hit = pl.raycast(v3::madd(g, up, 20.0), [0.0, -1.0, 0.0], 100.0).unwrap();
    assert!(hit.0 > 15.0 && hit.0 < 26.0, "{hit:?}");
    assert!(pl.water_raycast(v3::madd(g, up, 20.0), [0.0, -1.0, 0.0], 100.0).is_none());
    // 重力は中心向き・表面重力くらい
    let gv = pl.gravity(&[g])[0];
    assert!((v3::norm(gv) - 0.35).abs() < 0.05);
    assert!(v3::dot(gv, up) < 0.0);
    assert_eq!(pl.resource_at(g).as_str(), pl.resource_at(g).as_str());
    let sv = pl.to_save();
    assert_eq!(sv["craters"].as_array().unwrap().len(), 1);
    assert_eq!(sv["override"]["seed"], 22);
    // 色
    let col = pl.surface_color(&[up], &[r], &[up]);
    assert_eq!(col.len(), 1);
    let (fr, fc) = pl.far_samples(&[up, [1.0, 0.0, 0.0]]);
    assert_eq!((fr.len(), fc.len()), (2, 2));
    // 物理に渡す値
    let p = pl.params();
    assert_eq!(p.air, 0.0);
    assert_eq!(p.bound, pl.bound);
    let ctx = pl.ctx();
    assert_eq!(ctx.craters.len(), 1);
}

#[test]
fn map_and_scenery_boxes() {
    let pl = Planet::make(&planet_def("luna"), [0.0, 0.0, 0.0], &Val::Null).unwrap();
    let m = Map::new(&pl, 0, [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], vec![]);
    let (g, up) = m.ground(0.0, 0.0, 0.0);
    assert!(v3::dist(up, [0.0, 1.0, 0.0]) < 1e-12);
    assert!((v3::norm(g) - pl.surface_radius(&[up])[0]).abs() < 1e-9);
    let f = m.frame(10.0, 5.0, 90.0);
    assert!(v3::dot(f[0], f[1]).abs() < 1e-12 && v3::dot(f[1], f[2]).abs() < 1e-12);
    let mut sc = Scenery::new("base", Some(m.clone()));
    let k = sc.add_box(0.0, 0.0, 4.0, 3.0, 4.0, &BoxOpt { tag: Some("door".into()), ..Default::default() }).unwrap();
    sc.point("door", 0.0, 3.0, 1.0).unwrap();
    sc.finish();
    assert_eq!(sc.tags["door"], k);
    assert!(sc.radius > 2.0);
    // 箱の上に乗る：上から見下ろす視線は箱に当たる
    let top = v3::madd(sc.parts[0].c, up, sc.parts[0].e[1]);
    let o = v3::madd(top, up, 10.0);
    let h = raycast_hit(std::slice::from_ref(&sc), "scenery", o, v3::neg(up), 50.0).unwrap();
    assert!((h.t - 10.0).abs() < 1e-6, "{}", h.t);
    assert_eq!(h.extra["tag"], "door");
    // 当たり判定の箱と、球の押し出し
    let cols = colliders(std::slice::from_ref(&sc), "test", v3::sub(top, [1.0; 3]), v3::add(top, [1.0; 3]), 0.5);
    assert_eq!(cols.len(), 1);
    assert_eq!(cols[0].owner.id, "base");
    let pushes = push_sphere(&cols, v3::madd(top, up, 0.2), 0.5);
    assert_eq!(pushes.len(), 1);
    assert!((v3::norm(pushes[0].push) - 0.3).abs() < 1e-6);
    assert!(v3::dot(pushes[0].normal, up) > 0.99);
}

#[test]
fn kit_shapes_and_furniture() {
    let mut k = Kit::new();
    k.shell(0.0, 0.0, 0.0, 4.0, 3.0, 4.0, "concrete", Side::Wall, Side::Skip);
    assert_eq!(k.get(2, 0, 2).unwrap().0, "concrete"); // 床
    assert!(k.get(2, 3, 2).is_none()); // 天井なし
    assert!(k.get(2, 1, 2).is_none()); // 中は空き
    assert_eq!(k.get(0, 1, 2).unwrap().0, "concrete");
    k.windows(0.0, 1.0, 1.0, 0.0, 2.0, 3.0, None);
    assert_eq!(k.get(0, 1, 2).unwrap().0, "glass");
    k.door(4.0, 1.0, 2.0, 4.0, 2.0, 2.0);
    let d = k.get(4, 1, 2).unwrap();
    assert_eq!(d.1.as_ref().unwrap()["def"], "door");
    k.console(2, 1, 2, "+z", "こんにちは", alpedia::core::paint::mats::ALU_DARK, 1.2, [0.6, 1.0, 0.8]).unwrap();
    assert_eq!(k.get(2, 2, 2).unwrap().1.as_ref().unwrap()["state"]["display"]["face"], 4);
    k.light(1, 1, 1, &LightOpt { group: Some("lobby".into()), ..Default::default() });
    assert_eq!(k.get(1, 1, 1).unwrap().1.as_ref().unwrap()["state"]["group"], "lobby");
    let v = k.voxels();
    assert!(v.windows(2).all(|w| w[0].0 < w[1].0));
    assert_eq!(axes("+x").unwrap(), ([0, 0, -1], [1, 0, 0]));
    let mut c = Kit::new();
    c.cylinder(0.0, 0.0, 0.0, 2.0, 3, "steel", true);
    assert!(c.get(0, 0, 0).is_none() && c.get(2, 0, 0).is_some());
    c.dome(0.0, 5.0, 0.0, 3.0, "glass", 1.0);
    assert!(c.get(0, 8, 0).is_some());
}

#[test]
fn anchors() {
    let mut k = Kit::new();
    k.fill(0.0, 0.0, 0.0, 4.0, 0.0, 2.0, "steel");
    // 上にアクチュエーター（+Y）とその先の腕
    k.put(2, 1, 1, "steel", Some(serde_json::json!({"def": "actuator", "dir": 2})));
    k.put(2, 2, 1, "steel", None);
    let v = k.voxels();
    let root = root_cells(&v);
    assert!(root.contains(&[0, 0, 0]) && root.contains(&[2, 1, 1]) && !root.contains(&[2, 2, 1]));
    let a = anchor_cells(&v, 2);
    assert!(a.iter().all(|c| c[1] == -1));
    assert!(a.contains(&[0, -1, 0]) && a.contains(&[4, -1, 2]));
    let va = anchored(&v, 2);
    assert_eq!(va.len(), v.len() + a.len());
    let ac = anchor_center(&v);
    assert_eq!(ac.iter().filter(|x| x.2.as_ref().map_or(false, |d| d["def"] == "anchor")).count(), 1);
    // 坂：右ほど地面が低い → 足もとの下を埋めてアンカーを置き直す
    let sdf = |p: &[[f64; 3]]| p.iter().map(|q| q[1] + q[0] * 0.5).collect::<Vec<f64>>();
    let g = grounded(&v, &v3::eye(), [0.0; 3], 0.5, &sdf, None, 2);
    assert!(g.len() > v.len());
    assert!(g.iter().any(|x| x.0[1] < -1 && x.2.as_ref().map_or(false, |d| d["def"] == "anchor")));
}
