//! 太陽（X-97）：天体としての動き・昼夜・ほかの惑星を足したときの軌道（アースから見るとトロコイド）。

use alpedia::core::planet::Planet;
use alpedia::core::world::World;
use alpedia::util::v3::{self, V3};
use alpedia::util::{Val, ValExt};
use serde_json::json;

const DT: f64 = 1.0 / 60.0;

fn dir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("alpedia_sun_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn load(d: std::path::PathBuf) -> World {
    World::load_dir("t", d, alpedia::util::config::defaults(), Some(vec![])).expect("読み込める")
}

fn world(tag: &str, bodies: Vec<Val>) -> World {
    let d = dir(tag);
    let mut s = alpedia::core::world::default_settings();
    s.insert("name".into(), json!("t"));
    s.insert("format".into(), json!(3));
    s.insert("towns".into(), json!(false));
    s.insert("planets".into(), Val::Array(bodies));
    alpedia::util::val::write_json(&d.join("world.json"), &Val::Object(s)).unwrap();
    load(d)
}

fn at(w: &mut World, t: f64) {
    w.time = t;
    w.orbit_tick(false);
}

fn body(id: &str, c: V3, r: f64, g: f64, star: bool) -> Planet {
    let d = json!({"id": id, "name": id, "terrain": "sphere", "radius": r, "surface_gravity": g, "noise_amp": 0.0, "noise_freq": 1.0,
                   "seed": 0, "atmosphere_pressure": 0.0, "star": star});
    Planet::make(&d, c, &Val::Null).unwrap()
}

/// 太陽は自動で 1 つだけ足され、原点のアースのまわりを円で回って見える。保存して読み直しても同じ
#[test]
fn sun_is_added_once_and_moves_in_a_circle() {
    let mut w = world("circle", alpedia::core::world::default_bodies("earth", true, false));
    let i = w.sun_index().expect("太陽がある");
    let o = w.planets[i].orbit.expect("公転して見える");
    assert_eq!(w.planets[o.parent].id, "earth");
    let period = o.period.unwrap();
    for k in 0..24 {
        at(&mut w, period * k as f64 / 24.0);
        assert_eq!(w.planets[0].center, [0.0; 3], "アースは座標の原点に置いたまま");
        let r = v3::norm(w.planets[i].center);
        assert!((r - alpedia::core::world::SUN_DIST).abs() < 1.0, "{r}");
    }
    let c0 = w.planets[i].center;
    at(&mut w, period * 23.0 / 24.0 + period);
    assert!(v3::dist(c0, w.planets[i].center) < 1.0, "1 周で元の所");
    w.save();
    let w2 = load(w.dir.clone());
    assert_eq!(w2.planets.iter().filter(|p| p.star).count(), 1, "読み直しても 1 つ");
    assert!(v3::dist(w2.planets[i].center, w.planets[i].center) < 1e-3);
    // 参加者へ送る中身でも 1 つ
    let s = w.snapshot(false);
    let pl = s.iter().find(|x| x.0 == "world.json").unwrap().1.list("planets").to_vec();
    assert_eq!(pl.iter().filter(|p| p.s("def", "") == "sun").count(), 1);
}

/// 太陽に向いた面は昼、裏側は夜。出現地点にも昼と夜が来る。月も太陽の側が昼
#[test]
fn lit_side_is_day() {
    let mut w = world("day", alpedia::core::world::default_bodies("earth", true, false));
    assert!(w.daylight([0.0, 20100.0, 0.0]) > 0.99, "始めは昼");
    let i = w.sun_index().unwrap();
    let period = w.planets[i].orbit.unwrap().period.unwrap();
    let (mut day, mut night) = (0, 0);
    let spawn = w.default_spawn();
    for k in 0..60 {
        at(&mut w, period * k as f64 / 60.0);
        for p in 0..2 {
            let (c, r) = (w.planets[p].center, w.planets[p].radius + 60.0);
            let s = w.sun_dir(c).unwrap();
            let far = v3::madd(c, s, -r);
            assert!(w.daylight(far) < 0.01, "裏側は夜");
        }
        let near = v3::scl(w.sun_dir([0.0; 3]).unwrap(), 20060.0);
        let ang = v3::dot(w.sun_dir(near).unwrap(), v3::unit(v3::sub(w.planets[1].center, near))).acos();
        if ang > 0.4 {
            assert!(w.daylight(near) > 0.99, "太陽の真下は昼（日食のときを除く）");
        }
        let d = w.daylight(spawn);
        day += (d > 0.95) as i32;
        night += (d < 0.05) as i32;
    }
    assert!(day >= 20 && night >= 20, "出現地点の昼 {day} 分・夜 {night} 分");
}

/// 太陽は重力・影響圏・狙う先に入らない（地面での重さも、月の公転も変わらない）
#[test]
fn sun_does_not_pull() {
    let mut w = world("pull", alpedia::core::world::default_bodies("earth", true, false));
    let i = w.sun_index().unwrap();
    let ps = [[0.0, 20000.0, 0.0], [30000.0, 0.0, 0.0], [0.0, 0.0, 66000.0]];
    let g: Vec<V3> = ps.iter().map(|p| w.gravity(*p)).collect();
    let near: Vec<_> = ps.iter().map(|p| w.nearest_planet(*p)).collect();
    assert!((v3::norm(g[0]) - 9.81).abs() < 0.05);
    assert_eq!(w.planets[i].soi, 0.0);
    w.planets.truncate(i);
    assert_eq!(g, ps.iter().map(|p| w.gravity(*p)).collect::<Vec<_>>());
    assert_eq!(near, ps.iter().map(|p| w.nearest_planet(*p)).collect::<Vec<_>>());
}

/// ほかの惑星は太陽を親にする：太陽から見ると円、アースから見るとトロコイド（近づいたときに逆行する）
#[test]
fn planet_around_sun_is_a_trochoid_from_earth() {
    let mut w = World::new("t", dir("troch"), alpedia::util::config::defaults());
    let sun = alpedia::core::world::sun();
    let sp = sun.v3("position").unwrap();
    let r2 = 1.6 * alpedia::core::world::SUN_DIST;
    w.planets = vec![body("earth", [0.0; 3], 20000.0, 9.81, false), body("sun", sp, 80000.0, 0.0, true),
                     body("mars", v3::add(sp, v3::scl(v3::unit(sp), -r2)), 9000.0, 3.7, false)];
    w.setup_orbits(&[json!({}), sun, json!({"orbit": {"around": "sun"}})]);
    let (os, om) = (w.planets[1].orbit.unwrap(), w.planets[2].orbit.expect("太陽のまわりを回る"));
    assert_eq!(om.parent, 1);
    // ケプラーの第 3 法則（周期² ∝ 距離³）
    assert!(((os.omega / om.omega).powi(2) - 1.6f64.powi(3)).abs() < 0.01, "{}", os.omega / om.omega);
    assert!(v3::dot(os.axis, om.axis) > 0.999, "アースと同じ面を回る");
    let (mut lo, mut hi, mut fwd, mut back) = (f64::MAX, 0.0f64, 0, 0);
    let mut prev: Option<V3> = None;
    for k in 0..2000 {
        at(&mut w, k as f64 * 10.0);
        let (s, m) = (w.planets[1].center, w.planets[2].center);
        assert!((v3::dist(s, m) - r2).abs() < 1.0, "太陽から見ると円");
        let d = v3::norm(m);
        lo = lo.min(d);
        hi = hi.max(d);
        let u = v3::unit(m);
        if let Some(p) = prev {
            if v3::dot(v3::cross(p, u), os.axis) > 0.0 { fwd += 1 } else { back += 1 }
        }
        prev = Some(u);
    }
    let d0 = alpedia::core::world::SUN_DIST;
    assert!((lo / d0 - 0.6).abs() < 0.02 && (hi / d0 - 2.6).abs() < 0.02, "アースからの距離は変わる {lo} {hi}");
    assert!(back > 50 && fwd > back, "順行と逆行 {fwd} {back}");
    // その惑星の近くの重力は、その惑星の重力だけ（太陽への落下は座標の加速と打ち消し合う）
    let m = w.planets[2].center;
    let g = w.gravity(v3::add(m, [0.0, 9000.0, 0.0]));
    assert!((g[1] + 3.7).abs() < 0.01 && g[0].abs() < 0.01, "{g:?}");
    // 影響圏の中の人は、その惑星と一緒に動く
    let mut p = w.make_player("default", None);
    p.pos = v3::add(m, [0.0, 9001.0, 0.0]);
    p.flying = true;
    w.players = vec![p];
    for _ in 0..60 {
        w.step(DT, [0.0; 3], false, [0.0; 3]);
    }
    assert!(v3::dist(w.players[0].pos, w.planets[2].center) < 9100.0);
}
