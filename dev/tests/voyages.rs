//! 船旅と長距離列車（X-68・X-69）：どの港からも別の島へ船が出る・船と列車の個室・売店・展望デッキへ歩いて行ける。

use std::collections::HashSet;

use alpedia::core::construct::Construct;
use alpedia::core::world::{self, World};
use alpedia::land::megalopolis::system as A;
use alpedia::land::megalopolis::{build, plan as P, trains, transit};
use alpedia::land::{city::CitySystem, region};
use alpedia::util::{v3, Val};
use alpedia::util::v3::V3;
use serde_json::json;

const DT: f64 = 1.0 / 60.0;

fn dir(tag: &str, settings: Val) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("alpedia_voy_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("scripts")).unwrap();
    let mut s = world::default_settings();
    s.insert("name".into(), json!("t"));
    s.insert("format".into(), json!(3));
    s.extend(settings.as_object().unwrap().clone());
    alpedia::util::val::write_json(&d.join("world.json"), &Val::Object(s)).unwrap();
    d
}

/// どの港にも、別の陸のまとまり（島・大陸）へ渡る便がある
fn ports_of(seed: i64) {
    // 0：種を決めないふつうのアース
    let val = if seed == 0 { Val::Null } else { json!(seed) };
    let d = dir(&seed.to_string(), json!({"seed": val, "planets": world::default_bodies("earth", false, false)}));
    let c = std::rc::Rc::new(std::cell::RefCell::new(CitySystem::new()));
    let mut w = World::load_dir("t", d, alpedia::util::config::defaults(), Some(vec![c.clone()])).unwrap_or_else(|e| panic!("{:?}", e.errors));
    w.city = Some(c);
    let pl = &w.planets[0];
    let towns: Vec<P::Town> = w.city().unwrap().cities.cities.iter().filter(|c| c.host == 0 && c.kind == "surface")
        .map(|c| P::Town { id: c.id.clone(), name: c.name.clone(), x: c.x, radius: c.radius, stype: c.stype.clone(), f: c.f }).collect();
    let avoid: Vec<_> = towns.iter().map(|t| (v3::unit(v3::sub(t.x, pl.center)), t.radius)).collect();
    let rg = region::of(pl).unwrap();
    let grid = &rg.field.grid;
    let sites = P::choose_sites(pl, &P::Seed::of(pl), &avoid, Some(&rg));
    let mut ports = transit::ports(pl, grid, &transit::nodes_of(pl, &sites, &towns), &towns);
    let all: Vec<String> = ports.iter().map(|p| p.name.clone()).collect();
    let t0 = std::time::Instant::now();
    let fs = transit::voyages(pl, grid, &mut ports);
    let plan_t = t0.elapsed();
    let gone: Vec<&String> = all.iter().filter(|n| !ports.iter().any(|p| &p.name == *n)).collect();
    println!("[{seed}] 港 {}（港町 {}）航路 {} やめた港 {gone:?}", ports.len(), towns.iter().filter(|t| t.stype == "port").count(), fs.len());
    assert!(ports.len() >= 6 && gone.is_empty(), "[{seed}] 船の来ない港 {gone:?}");
    let (lab, land) = (grid.land_labels(), grid.land_mask());
    let port = |id: &str| ports.iter().find(|p| p.id == id).unwrap();
    for p in &ports {
        assert!(fs.iter().any(|f| f.a == p.id || f.b == p.id), "[{seed}] {} に便が無い", p.name);
    }
    let names: HashSet<&String> = ports.iter().map(|p| &p.name).collect();
    assert_eq!(names.len(), ports.len(), "[{seed}] 港の名前が重なる");
    let mut berths: HashSet<(String, [i64; 3])> = HashSet::new();
    let mut worst = 0.0f64;
    for f in &fs {
        let (a, b) = (port(&f.a), port(&f.b));
        let isle = |p: &transit::Port| lab[grid.nearest(p.d, Some(&land))];
        assert!(a.cont != b.cont && isle(a) != isle(b), "[{seed}] {} は同じ島どうし", f.name);
        let len: f64 = f.p.windows(2).map(|q| v3::dist(q[0], q[1])).sum();
        assert!(len > 2.0 * A::SHIP_STOP + 200.0, "[{seed}] {} が短い {len:.0}", f.name);
        // 着く所は航路ごとに別で、桟橋の先から始まる
        for (p, e) in [(a, f.p[0]), (b, f.p[f.p.len() - 1])] {
            assert!(berths.insert((p.id.clone(), e.map(|x| x.round() as i64))), "[{seed}] {} の着く所が重なる", p.name);
            let far = v3::dist(e, v3::scl(v3::unit(e), v3::norm(e)).map(|x| x)) + v3::dist(v3::unit(e), p.d) * pl.radius;
            assert!(far < transit::PIER_LEN + 4.0 * transit::BERTH, "[{seed}] {} の着く所が遠い {far:.0}", p.name);
        }
        // 船は急に向きを変えない：船首と船尾を結ぶ向きの、7 m（0.5 秒）ごとの変わり方
        let tr = alpedia::core::rail::Track::new("f", 0, f.p.clone(), None, "").unwrap();
        let half = build::FERRY_LEN / 2.0;
        let head = |s: f64| v3::unit(v3::sub(tr.at(s + half).0, tr.at(s - half).0));
        let (mut turn, mut at) = (0.0f64, 0.0);
        let mut s = half + 1.0;
        while s < tr.length - half - 8.0 {
            let a = v3::dot(head(s), head(s + 7.0)).clamp(-1.0, 1.0).acos();
            if a > turn {
                (turn, at) = (a, s);
            }
            s += 3.5;
        }
        println!("[{seed}] {} {len:.0} m 曲がり {:.1} 度 / 7 m（{at:.0} m）", f.name, turn.to_degrees());
        worst = worst.max(turn);
        // 5 m おきに、船の幅のどこも浅瀬・陸に乗り上げない
        for q in f.p.windows(2) {
            let n = (v3::dist(q[0], q[1]) / 5.0).ceil() as usize;
            let up = v3::unit(q[0]);
            let side = v3::unit(v3::cross(up, v3::sub(q[1], q[0])));
            let at: Vec<V3> = (0..n).flat_map(|k| {
                let m = v3::add(q[0], v3::scl(v3::sub(q[1], q[0]), k as f64 / n as f64));
                [-7.0, 0.0, 7.0].map(|x| v3::unit(v3::madd(m, side, x)))
            }).collect();
            let (g, wv) = P::ground(pl, &at);
            let min = g.iter().zip(&wv).map(|(g, w)| w - g).fold(f64::MAX, f64::min);
            assert!(min > 1.0, "[{seed}] {} の深さ {min:.1} m", f.name);
        }
    }
    assert!(worst < 0.14, "[{seed}] 急に曲がる航路 {:.1} 度", worst.to_degrees());
    // 時刻表どおりに動く船：速度が動きと合い（甲板の人が置いていかれない）、同じ航路の船どうしがぶつからない
    let mut m = A::MegaSystem::new();
    m.set_ferries(0, &fs);
    m.plan = Some(P::Plan { ports: ports.clone(), ferries: fs.clone(), ..Default::default() });
    let mut jerk = 0.0f64;
    for t in (0..2500).map(|k| k as f64 * 3.0) {
        let at: Vec<_> = (0..m.ships.len()).map(|n| m.ferry_pose(pl.center, n, t)).collect();
        for a in 0..at.len() {
            for b in (a + 1..at.len()).filter(|b| m.ships[a].0 == m.ships[*b].0) {
                let d = v3::mv(&v3::transpose(&at[a].0), v3::sub(at[b].1, at[a].1));
                assert!(d[2].abs() > build::FERRY_LEN || d[0].abs() > build::FERRY_N.0 as f64, "[{seed}] 船 {a} と {b} がぶつかる {t} {d:?}");
            }
            let e = v3::dist(m.ferry_pose(pl.center, a, t + 0.5).1, v3::madd(at[a].1, at[a].2, 0.5));
            jerk = jerk.max(e);
        }
    }
    println!("[{seed}] 計画 {plan_t:.1?} 船 {} 隻 0.5 秒で速度からずれる {jerk:.2} m", m.ships.len());
    assert!(jerk < 0.6, "[{seed}] 船が急に動く {jerk:.2}");
}

#[test]
fn every_port_sails_plain() {
    ports_of(0);
}

#[test]
fn every_port_sails_3() {
    ports_of(3);
}

#[test]
fn every_port_sails_7() {
    ports_of(7);
}

#[test]
fn every_port_sails_99() {
    ports_of(99);
}

#[test]
fn every_port_sails_12345() {
    ports_of(12345);
}

// =========================================================================== 船と列車の中

fn small(tag: &str, set: Val) -> World {
    let mut s = json!({"planets": [{"def": "earth", "position": [0, 0, 0], "craters": []}], "full_rigid": true});
    s.as_object_mut().unwrap().extend(set.as_object().unwrap().clone());
    let holder = std::rc::Rc::new(std::cell::RefCell::new(Holder::default()));
    World::load_dir("t", dir(tag, s), alpedia::util::config::defaults(), Some(vec![holder])).unwrap()
}

/// 船と同じ動かし方で構築物を動かす：settings["turn"]（曲がる半径 m）が 0 なら止めておく。速さ 12 m/s
#[derive(Default)]
struct Holder {
    at: std::collections::HashMap<String, (V3, f64)>,
}

impl alpedia::core::hooks::Addon for Holder {
    fn settings_keys(&self) -> &[&'static str] {
        &["turn"]
    }

    fn name(&self) -> &str {
        "holder"
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }

    fn before_physics(&mut self, world: &mut World, _dt: f64) -> HashSet<String> {
        let (t, turn) = (world.time, world.settings.get("turn").and_then(|v| v.as_f64()).unwrap_or(0.0));
        world.constructs.iter_mut().map(|(id, c)| {
            let (x0, t0) = *self.at.entry(id.clone()).or_insert_with(|| (c.center_of_mass(), t));
            if turn == 0.0 {
                c.move_with_frame(v3::eye(), x0, [0.0; 3], [0.0; 3]);
            } else {
                let w = 12.0 / turn;
                let a = w * (t - t0);
                let x = v3::add(x0, [turn * (1.0 - a.cos()), 0.0, turn * a.sin()]);
                c.move_with_frame(v3::rot_axis([0.0, 1.0, 0.0], a), x, [12.0 * a.sin(), 0.0, 12.0 * a.cos()], [0.0, w, 0.0]);
            }
            id.clone()
        }).collect()
    }
}

/// 空中に止めて置く
fn hang(w: &mut World, vox: &[alpedia::core::buildkit::Vox], size: f64, cid: &str) {
    let r = w.planets[0].surface_radius(&[[0.0, 1.0, 0.0]])[0];
    let org = v3::add(w.planets[0].center, [0.0, r + 600.0, 0.0]);
    let c: Construct = alpedia::core::buildkit::construct_from_voxels(&w.registry, vox, org, &v3::eye(), size, cid, Some(cid)).unwrap();
    w.add_construct(c);
}

/// セル（小数）の床の上に立つ点
fn stand(w: &World, cid: &str, size: f64, c: [f64; 3]) -> V3 {
    let k = &w.constructs[cid];
    let o = v3::sub(k.voxel_center(0), v3::scl(k.cells[0].map(|x| x as f64 + 0.5), size));
    v3::add(o, [c[0] * size, c[1] * size + w.players[0].radius() + 0.05, c[2] * size])
}

/// 1 点目に置き、残りの点へ順に歩く（跳ばない）。点はセル（y：床の上の面）
fn walk(w: &mut World, cid: &str, size: f64, path: &[[f64; 3]]) {
    let p = stand(w, cid, size, path[0]);
    w.player_mut().pos = p;
    w.player_mut().vel = [0.0; 3];
    for q in &path[1..] {
        let to = stand(w, cid, size, *q);
        let mut ok = false;
        for _ in 0..(30.0 / DT) as usize {
            let d = v3::sub(to, w.player().pos);
            if d[0].hypot(d[2]) < 0.25 && d[1].abs() < 0.5 {
                ok = true;
                break;
            }
            if d[1] > 6.0 {
                break; // 落ちた
            }
            let h = d[0].hypot(d[2]).max(1e-6);
            w.step(DT, [d[0] / h, 0.0, d[2] / h], false, [0.0; 3]);
        }
        let d = v3::sub(to, w.player().pos);
        assert!(ok, "{cid}：{q:?} へ歩いて行けない（残り {:.2} {:.2} {:.2} m）", d[0], d[1], d[2]);
    }
}

fn open_doors(w: &mut World, cid: &str) -> usize {
    let c = w.constructs.get_mut(cid).unwrap();
    let ds: Vec<usize> = (0..c.n()).filter(|&i| c.dev_type(i) == Some("door")).collect();
    for i in &ds {
        alpedia::core::devices::door_set(c, *i, true);
    }
    ds.len()
}

fn names(v: &[alpedia::core::buildkit::Vox], def: &str) -> Vec<String> {
    v.iter().filter_map(|x| x.2.as_ref()).filter(|d| d["def"] == def).map(|d| d["name"].as_str().unwrap_or("").to_string()).collect()
}

#[test]
fn ferry_rooms_shop_and_deck_can_be_walked() {
    let v = build::ferry();
    assert_eq!(names(&v, "bed").len(), 8, "個室ごとにベッド");
    assert_eq!(names(&v, "computer").iter().filter(|n| *n == build::KIOSK).count(), 1);
    assert_eq!(v.iter().map(|x| x.0).collect::<HashSet<_>>().len(), v.len(), "同じセルに 2 つ置かない");
    let mut w = small("ferry", json!({}));
    hang(&mut w, &v, build::PORT_S, "mf-0-0");
    open_doors(&mut w, "mf-0-0");
    let (dk, up) = (build::FERRY_DECKS.0 as f64 + 1.0, build::FERRY_DECKS.1 as f64 + 1.0);
    let nz = build::FERRY_N.2 as f64;
    // 船尾から廊下を通って船首へ。両端は開いている
    walk(&mut w, "mf-0-0", 1.0, &[[7.0, dk, 0.5], [7.0, dk, 24.0], [7.0, dk, nz - 0.6]]);
    // 売店のカウンターの前
    walk(&mut w, "mf-0-0", 1.0, &[[7.0, dk, 6.0], [7.0, dk, 12.0], [6.6, dk, 12.5]]);
    // どの個室にも入れて、また出られる
    for z in build::FERRY_ROOMS {
        for (x, inn) in [(3.5, 1.0), (10.5, 1.0)] {
            let z = z as f64 + 1.5;
            walk(&mut w, "mf-0-0", 1.0, &[[7.0, dk, 6.0 + 3.0 * inn], [7.0, dk, z], [x, dk, z], [x, dk, z + 1.0], [x, dk, z], [7.0, dk, z]]);
        }
    }
    // 階段で展望デッキへ上り、反対の階段で下りる
    walk(&mut w, "mf-0-0", 1.0, &[[11.0, dk, 2.5], [11.0, up, 9.0], [9.0, up, 12.0], [9.0, up, 24.0], [11.4, up, 31.0], [11.4, up, 37.0], [11.0, up, 38.0], [11.0, dk, 44.0]]);
    // 手すりが展望デッキを囲む
    walk(&mut w, "mf-0-0", 1.0, &[[5.0, up, 20.0], [2.6, up, 21.5]]);
    for _ in 0..180 {
        w.step(DT, [-1.0, 0.0, 0.0], false, [0.0; 3]);
    }
    let p = w.player().pos;
    let rail = stand(&w, "mf-0-0", 1.0, [2.0, up, 21.0]);
    assert!(p[0] > rail[0] - 0.05 && p[1] > rail[1] - 0.4, "手すりを抜けて落ちる");
}

/// 曲がりながら進む船の甲板に立っている人は、船と一緒に動く（滑らない）
#[test]
fn standing_on_a_turning_ferry() {
    let mut w = small("turn", json!({"turn": 300.0}));
    hang(&mut w, &build::ferry(), build::PORT_S, "mf-0-0");
    // 船尾の近くの甲板のセル（真ん中から遠いほど、曲がる分の速さが効く）
    let i = w.constructs["mf-0-0"].index[&[7, 2, 4]];
    let rel = |w: &World| v3::sub(w.player().pos, w.constructs["mf-0-0"].voxel_center(i));
    w.step(DT, [0.0; 3], false, [0.0; 3]);
    let p = v3::add(w.constructs["mf-0-0"].voxel_center(i), [0.0, 0.5 + w.players[0].radius() + 0.02, 0.0]);
    w.player_mut().pos = p;
    w.player_mut().vel = [0.0, 0.0, 12.0];
    for _ in 0..60 {
        w.step(DT, [0.0; 3], false, [0.0; 3]);
    }
    let a = v3::norm(rel(&w));
    let p0 = w.player().pos;
    let r0 = rel(&w);
    for _ in 0..600 {
        w.step(DT, [0.0; 3], false, [0.0; 3]);
    }
    let r1 = rel(&w);
    let go = v3::dist(w.player().pos, p0);
    // 船の向きが 10 秒で 0.4 rad 変わる分は、同じ回転を戻して比べる
    let back = v3::mv(&v3::rot_axis([0.0, 1.0, 0.0], -0.4), r1);
    println!("10 秒で {go:.0} m 進み、甲板の上のずれ {:.2} m（立つ所 {a:.2} m）", v3::dist(back, r0));
    assert!(go > 100.0, "船と一緒に進む {go:.0}");
    assert!(v3::dist(back, r0) < 0.6, "甲板の上で滑る {:.2}", v3::dist(back, r0));
}

#[test]
fn long_train_can_be_walked_through() {
    let v = build::long_train(alpedia::core::paint::mats::ALU_RED);
    assert_eq!(names(&v, "bed").len(), 3);
    assert_eq!(names(&v, "computer").iter().filter(|n| *n == build::KIOSK).count(), 1);
    assert_eq!(v.iter().map(|x| x.0).collect::<HashSet<_>>().len(), v.len(), "同じセルに 2 つ置かない");
    // 車輪・連結器・電池は普通の電車と同じ
    let old = build::train(alpedia::core::paint::mats::ALU_RED, 3);
    let key = |v: &[alpedia::core::buildkit::Vox], def: &str| {
        let mut k: Vec<([i64; 3], i64)> = v.iter().filter(|x| x.2.as_ref().map_or(false, |d| d["def"] == def)).map(|x| (x.0, x.2.as_ref().unwrap()["dir"].as_i64().unwrap())).collect();
        k.sort();
        k
    };
    for d in ["wheel", "actuator", "hinge", "battery"] {
        assert_eq!(key(&v, d), key(&old, d), "{d}");
    }
    let mut w = small("train", json!({}));
    hang(&mut w, &v, build::CAR_S, "mt-0-0");
    open_doors(&mut w, "mt-0-0");
    let st = build::CAR_STRIDE as f64;
    // 展望デッキの端から、売店の前を通って、先頭の個室の扉まで
    walk(&mut w, "mt-0-0", 0.5, &[[3.0, 2.0, 1.6], [3.0, 2.0, 30.0], [3.0, 2.0, st + 14.5], [3.0, 2.0, st + 34.0], [3.0, 2.0, 2.0 * st + 5.0]]);
    // 個室：1 は後ろの乗り口の側から、2 と 3 は前の乗り口の側から
    let r = build::CAR_ROOMS;
    walk(&mut w, "mt-0-0", 0.5, &[[3.0, 2.0, 2.0 * st + 8.0], [3.0, 2.0, 2.0 * st + r[0].0 as f64 + 4.0]]);
    walk(&mut w, "mt-0-0", 0.5, &[[3.0, 2.0, 2.0 * st + 29.0], [3.0, 2.0, 2.0 * st + r[1].1 as f64 - 3.0]]);
    walk(&mut w, "mt-0-0", 0.5, &[[3.0, 2.0, 2.0 * st + 29.0], [3.0, 2.0, 2.0 * st + r[2].0 as f64 + 3.0]]);
}

#[test]
fn kiosk_sells_on_board_only() {
    use alpedia::core::hooks::Addon;
    use alpedia::land::city::citylife;
    let mut w = small("kiosk", json!({"creative": false, "mode": "survival"}));
    hang(&mut w, &build::ferry(), build::PORT_S, "mf-0-0");
    assert!(!w.creative());
    let mut m = A::MegaSystem::new();
    let mut buy = |w: &mut World, cid: &str, res: &str, n: f64| m.call(w, "kiosk.buy", &[json!(cid), json!(res), json!(n)]).unwrap().as_str().unwrap().to_string();
    let i = A::MegaSystem::kiosk_in(&w, "mf-0-0").unwrap();
    let at = v3::add(w.constructs["mf-0-0"].voxel_center(i), [1.5, 0.0, 0.0]);
    citylife::add_credits(&mut w, 100.0);
    let c0 = citylife::credits(&w);
    w.player_mut().pos = v3::add(at, [0.0, 40.0, 0.0]);
    assert!(buy(&mut w, "mf-0-0", "fuel", 10.0).contains("離れ"));
    w.player_mut().pos = at;
    let have = w.player().inventory.get("fuel").copied().unwrap_or(0.0);
    let s = buy(&mut w, "mf-0-0", "fuel", 10.0);
    assert!(s.contains("買いました"), "{s}");
    let price = A::MegaSystem::kiosk_prices().into_iter().find(|p| p.0 == "fuel").unwrap().1;
    assert!((w.player().inventory["fuel"] - have - 10.0).abs() < 1e-9);
    assert!((c0 - citylife::credits(&w) - price * 10.0).abs() < 0.02);
    assert!(buy(&mut w, "mf-0-0", "credits", 1.0).contains("扱って"));
    assert!(buy(&mut w, "mf-0-0", "fuel", -5.0).contains("足りません"), "負の数は買えない");
    assert!(buy(&mut w, "mf-0-0", "electronics", 1e9).contains("買いました"), "買える分だけ買う");
    assert!(citylife::credits(&w) >= 0.0);
}

#[test]
fn which_lines_are_long_distance() {
    use alpedia::land::megalopolis::tier;
    assert!(trains::is_long(20000.0, tier::TRUNK.no) && !trains::is_long(5000.0, tier::TRUNK.no) && !trains::is_long(20000.0, tier::NARROW.no));
}
