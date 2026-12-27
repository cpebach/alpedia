//! 大都市圏（megalopolis）のテスト。
//!
//! - 計画：大きな街 2 つ・工業地帯、場所はみな線路でつながる。線路のそばに建物は無い。毎回同じ
//! - 線路の区間・電車のブロック（レールのブロック・ローターの先の車輪・トルク 0 のヒンジ）
//! - 線路は地形に合わせて曲がる。地面にめり込まない。掘った所は通れる
//! - 舗装（区画はコンクリート・道はアスファルト・線路の横の道路）
//! - 時刻表・行き来の予定
//! - 近くの建物・線路をブロックで置き、電車が走る。保存しない・離れると片付く
//! - 街 MOD と一緒に：店・部屋・仕事場が建物の中に点在する

use std::collections::HashSet;

use alpedia::core::world::{self, World};
use alpedia::land::megalopolis::{build, pave, plan as P, trains, transit, MegaSystem};
use alpedia::land::megalopolis::system::{self as A};
use alpedia::land::megalopolis::np;
use alpedia::land::region::streets::Zone;
use alpedia::util::v3::{self, V3};
use alpedia::util::Val;
use serde_json::json;

const DT: f64 = 1.0 / 60.0;

fn cfg() -> Val {
    alpedia::util::config::defaults()
}

/// アース（月・小惑星なし）のワールドに、大都市圏（と街）を入れて読み込む
fn mega_world(tag: &str, survival: bool) -> World {
    let d = std::env::temp_dir().join(format!("alpedia_mega_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("scripts")).unwrap();
    let mut s = world::default_settings();
    s.insert("name".into(), json!("t"));
    s.insert("format".into(), json!(3));
    s.insert("full_rigid".into(), json!(true));
    if survival {
        s.insert("mode".into(), json!("survival"));
    }
    s.insert("planets".into(), Val::Array(world::default_bodies("earth", false, false)));
    alpedia::util::val::write_json(&d.join("world.json"), &Val::Object(s)).unwrap();
    World::load_dir("t", d, cfg(), None).unwrap_or_else(|e| panic!("読み込めない: {:?}", e.errors))
}

/// 大都市圏だけ（町の無い）のワールド
fn lone_world(tag: &str) -> World {
    let d = std::env::temp_dir().join(format!("alpedia_mega_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("scripts")).unwrap();
    let mut s = world::default_settings();
    s.insert("name".into(), json!("t"));
    s.insert("format".into(), json!(3));
    s.insert("full_rigid".into(), json!(true));
    // 分岐器のしくみだけを見るので、海も川も無いなだらかな地形にする
    let mut b = world::default_bodies("earth", false, false);
    b[0]["override"] = json!({"terrain": "plain", "rivers": 0.0, "noise_amp": 60, "noise_freq": 2.5, "seed": 1, "landmarks": [], "ponds": 0, "caves": 0});
    s.insert("planets".into(), Val::Array(b));
    alpedia::util::val::write_json(&d.join("world.json"), &Val::Object(s)).unwrap();
    let m = std::rc::Rc::new(std::cell::RefCell::new(MegaSystem::new()));
    let mut w = World::load_dir("t", d, cfg(), Some(vec![m.clone()])).unwrap_or_else(|e| panic!("読み込めない: {:?}", e.errors));
    w.mega = Some(m);
    w
}

fn mega(w: &World) -> std::cell::RefMut<'_, MegaSystem> {
    w.mega_mut().expect("大都市圏")
}

fn acos(x: f64) -> f64 {
    x.clamp(-1.0, 1.0).acos()
}

#[test]
fn plan_sites_lines_and_buildings() {
    let w = mega_world("plan", false);
    let m = mega(&w);
    let plan = m.plan().expect("計画");
    for s in &plan.sites {
        println!("{} {} {} {:?} R={} blocks={}", s.id, s.kind, s.name, s.d, s.r, s.town.as_ref().map_or(0, |t| t.blocks.len()));
    }
    println!("buildings {}", plan.buildings.len());
    for ln in &plan.lines {
        let sts: Vec<(String, f64)> = ln.stations.iter().map(|s| (s.node.clone(), (s.s * 10.0).round() / 10.0)).collect();
        println!("{} {} {} {} {} {:?} via={} sw={:?}", ln.id, ln.name, ln.a, ln.b, ln.p.len(), sts, ln.via, ln.switchback);
    }
    println!("ports {} ferries {} access {}", plan.ports.len(), plan.ferries.len(), plan.access.len());
    let kinds: Vec<&str> = plan.sites.iter().map(|s| s.kind).collect();
    for k in ["tokyo", "newyork", "industrial"] {
        assert!(kinds.contains(&k), "{k} がある");
    }
    assert!(plan.buildings.len() > 1000, "建物 {}", plan.buildings.len());
    assert!(plan.lines.len() >= 2, "線 {}", plan.lines.len());
    // 場所は（途中の町を通って）みなつながっている
    let mut conn: HashSet<String> = [plan.sites[0].id.clone()].into();
    for _ in 0..plan.lines.len() {
        for ln in &plan.lines {
            if ln.nodes.iter().any(|n| conn.contains(n)) {
                conn.extend(ln.nodes.iter().cloned());
            }
        }
    }
    // 線路が途中で分かれていても、高速道路でつながる
    for _ in 0..plan.highways.len() {
        for h in &plan.highways {
            let (a, b) = (plan.sites[h.2].id.clone(), plan.sites[h.3].id.clone());
            if conn.contains(&a) || conn.contains(&b) {
                conn.extend([a, b]);
            }
        }
    }
    for s in &plan.sites {
        assert!(plan.lines.iter().any(|l| l.stations.iter().any(|x| x.node == s.id)), "{} に駅がある", s.name);
    }
    let all: HashSet<String> = plan.sites.iter().map(|s| s.id.clone()).collect();
    assert!(all.is_subset(&conn), "場所はみなつながっている");
    assert_eq!(m.route_tracks.len(), plan.lines.len());
    // 線路のそばに建物は無い・高い塔がある
    let r = w.planets[0].radius;
    let lp: Vec<V3> = plan.lines.iter().flat_map(|ln| np::units(&ln.p)).collect();
    let near = plan.buildings.iter().filter(|b| b.houses.is_empty() && b.style != "stone").map(|b| lp.iter().map(|q| acos(v3::dot(b.dir, *q))).fold(f64::INFINITY, f64::min) * r).fold(f64::INFINITY, f64::min);
    assert!(near > P::CLEAR, "線路のそばに建物は無い（{near}）");
    let top = plan.buildings.iter().map(|b| b.h).fold(0.0, f64::max);
    assert!(top > 150.0, "高い塔（{top}）");
    // 同じ惑星なら毎回同じ
    let ids: Vec<String> = plan.buildings.iter().take(50).map(|b| b.id.clone()).collect();
    let seed = P::Seed::of(&w.planets[0]);
    let towns: Vec<P::Town> = w.city().unwrap().cities.cities.iter().filter(|c| c.host == 0 && c.kind == "surface" && !c.id.contains("-metro-"))
        .map(|c| P::Town { id: c.id.clone(), name: c.name.clone(), x: c.x, radius: c.radius, stype: c.stype.clone(), f: c.f }).collect();
    let again = P::generate(&w.planets[0], &seed, &[], &towns);
    let ids2: Vec<String> = again.buildings.iter().take(50).map(|b| b.id.clone()).collect();
    assert_eq!(ids, ids2);
    assert_eq!(again.lines.len(), plan.lines.len());
}

#[test]
fn segment_and_train_blocks() {
    let v = build::segment(10, 0.0, "rock", "ground", (false, false), None, build::Lay::Double);
    let rails = v.iter().filter(|x| x.2.as_ref().and_then(|d| d.get("def")).and_then(|d| d.as_str()) == Some("rail")).count();
    assert_eq!(rails, 4 * 10);
    assert!(!v.iter().any(|x| x.1 == "wood"), "枕木は作らない");
    let v = build::segment(12, 0.0, "rock", "shelf", (false, false), Some((1, 4.0, 3.0)), build::Lay::Double);
    assert!(v.iter().any(|x| x.0[1] < -2 && x.0[0] > build::SEG_W / 2), "谷側（右）の下に支え");
    assert!(v.iter().any(|x| x.0[1] > 3 && x.0[0] == 0), "山側（左）に擁壁");
    let v = build::train(alpedia::core::paint::mats::ALU_RED, 3);
    let def = |x: &([i64; 3], String, Option<Val>)| x.2.as_ref().and_then(|d| d.get("def")).and_then(|d| d.as_str()).map(String::from);
    let hinges: Vec<_> = v.iter().filter(|x| def(x).as_deref() == Some("hinge")).collect();
    // 車両の間ごとに、左右と上下の 2 つ
    assert_eq!(hinges.len(), 2 * 2);
    assert!(hinges.iter().all(|h| h.2.as_ref().unwrap()["state"]["torque"].as_f64() == Some(0.0)));
    let wheels: Vec<_> = v.iter().filter(|x| def(x).as_deref() == Some("wheel")).collect();
    assert_eq!(wheels.len(), 3 * 2 * build::AXLE_Z.len());
    let at: std::collections::HashMap<[i64; 3], &([i64; 3], String, Option<Val>)> = v.iter().map(|x| (x.0, x)).collect();
    for wv in wheels {
        let [x, y, z] = wv.0;
        let d = wv.2.as_ref().unwrap()["dir"].as_i64().unwrap();
        let nb = at.get(&[x + if d == 1 { 1 } else { -1 }, y, z]);
        assert!(nb.map_or(false, |n| def(n).as_deref() == Some("actuator")), "車輪の横にローター");
        assert!(!at.contains_key(&[x, y + 1, z]), "車輪は車体とつながらない");
    }
}

#[test]
fn lines_follow_terrain_and_paving() {
    let w = mega_world("terrain", false);
    let m = mega(&w);
    let plan = m.plan().unwrap();
    let pl = &w.planets[0];
    let mut bends: Vec<f64> = vec![];
    let mut carved: Vec<V3> = vec![];
    for ln in &plan.lines {
        let r: Vec<f64> = ln.p.iter().map(|p| v3::norm(*p)).collect();
        let g = &ln.ground;
        assert_eq!(ln.kinds.len(), ln.p.len() - 1);
        let mut fixed = vec![false; r.len()];
        for kk in [&ln.span, &ln.ledge] {
            if kk.len() == r.len() {
                for i in 0..r.len() {
                    fixed[i] |= kk[i];
                }
            }
        }
        let st = transit::steep_mask(&ln.side);
        for (i, k) in ln.kinds.iter().enumerate() {
            if st[i] && !fixed[i] && st[i + 1] && !fixed[i + 1] && *k != transit::BRIDGE && *k != transit::SHARED {
                // 横に傾いた所は張り出した線路。地面から大きく離れる所は、山の中ならトンネル・谷の上なら高架
                let all = [g[i], g[i + 1], ln.side[i][0], ln.side[i][1], ln.side[i + 1][0], ln.side[i + 1][1]];
                let (lo, hi) = (all.iter().cloned().fold(f64::MAX, f64::min), all.iter().cloned().fold(f64::MIN, f64::max));
                let rr = r[i].min(r[i + 1]);
                let want = if (r[i] - g[i]).abs().max((r[i + 1] - g[i + 1]).abs()) <= transit::SHELF_DEV { transit::SHELF }
                    else if lo - rr > transit::TUNNEL_COVER { transit::TUNNEL }
                    else if rr - build::RAIL_TOP - hi > transit::VIADUCT_CLEAR { transit::VIADUCT }
                    else { transit::SHELF };
                assert_eq!(*k, want, "横に傾いた所の線路（{} の {i}）", ln.id);
            }
            if *k == transit::GROUND || *k == transit::VIADUCT {
                assert!(g[i].max(g[i + 1]) <= r[i].min(r[i + 1]) + transit::CUT_ABOVE + 0.05, "地面にめり込まない（{} の {i}）", ln.id);
            }
            if *k == transit::CUT || *k == transit::TUNNEL {
                carved.push(v3::add(v3::add(pl.center, ln.p[i]), v3::scl(ln.u[i], 1.8)));
            }
        }
        let mut bd = np::bends_deg(&ln.p);
        for &c in &ln.switchback {
            for b in bd.iter_mut().take(c + 1).skip(c.saturating_sub(2)) {
                *b = 0.0;
            }
        }
        // 崖に沿って下る線（via）の曲がりは、崖の形で決まる（電車はゆっくり走る）
        if !ln.via {
            bends.extend(bd);
        }
    }
    let mx = bends.iter().cloned().fold(0.0, f64::max);
    assert!(mx < transit::MERGE_BEND + 0.5, "急なカーブが無い（{mx}）");
    assert!(mx > 0.3, "地形に合わせて曲がる");
    if !carved.is_empty() {
        assert!(pl.sdf(&carved).iter().all(|d| *d > 0.0), "切り通し・トンネルは掘ってあって通れる");
    }
    // 舗装：区画はコンクリート・道はアスファルト・街の外は塗らない
    let shape = pl.shape();
    let t = plan.sites.iter().find(|s| s.kind == "tokyo").unwrap();
    let lp: Vec<V3> = plan.lines.iter().flat_map(|ln| np::units(&ln.p)).collect();
    let outs: Vec<(f64, f64)> = (0..16).map(|k| {
        let a = k as f64 * std::f64::consts::TAU / 16.0;
        (a.cos() * (t.r + 600.0), a.sin() * (t.r + 600.0))
    }).collect();
    let dist_l = |q: V3| lp.iter().map(|p| acos(v3::dot(*p, q))).fold(f64::INFINITY, f64::min);
    // 線路から離れた中層の敷地（建物の真ん中）と、面した通りの真ん中
    let town = t.town.as_ref().unwrap();
    let away = |q: [f64; 2]| dist_l(P::along(t.d, &t.f, q[0], q[1], pl.radius)) * pl.radius > 40.0 && !town.relief.wet(q);
    let (lot, mid) = town.lots.iter().filter(|l| l.zone == Zone::Mid).filter_map(|l| {
        let f = l.foot?;
        let p = &town.streets[l.street as usize].p;
        Some(([f.0, f.1], p[p.len() / 2]))
    }).find(|(a, b)| away(*a) && away(*b)).expect("線路から離れた敷地");
    let (ox, oz) = *outs.iter().max_by(|a, b| {
        dist_l(P::along(t.d, &t.f, a.0, a.1, pl.radius)).partial_cmp(&dist_l(P::along(t.d, &t.f, b.0, b.1, pl.radius))).unwrap()
    }).unwrap();
    let dirs = [P::along(t.d, &t.f, lot[0], lot[1], pl.radius), P::along(t.d, &t.f, mid[0], mid[1], pl.radius), P::along(t.d, &t.f, ox, oz, pl.radius)];
    let pv = shape.pave_at(&dirs);
    assert!(pv[0][0] > 0.4, "区画はコンクリート {:?}", pv[0]);
    assert!(pv[1][0] < 0.25, "道はアスファルト {:?}", pv[1]);
    assert_eq!(pv[2][3], 0.0, "街の外は塗らない");
    assert!(pv[0][3] > 0.99 && pv[1][3] > 0.99);
    // ニューヨーク型の大きな公園の真ん中（線路・昔の小道から離れた街区）
    let ny = plan.sites.iter().find(|s| s.kind == "newyork").unwrap();
    let nt = ny.town.as_ref().unwrap();
    let park = nt.blocks.iter().filter(|b| b.zone == alpedia::land::region::streets::Zone::Park && b.poly.area() > 5000.0).map(|b| b.poly.center())
        .find(|c| nt.streets.iter().all(|s| alpedia::land::region::streets::line_dist(*c, &s.p) > 25.0) && dist_l(P::along(ny.d, &ny.f, c[0], c[1], pl.radius)) > 40.0);
    if let Some(c) = park {
        assert_eq!(shape.pave_at(&[P::along(ny.d, &ny.f, c[0], c[1], pl.radius)])[0][3], 0.0, "公園は草地のまま");
    }
    // 街から離れた街道の真ん中と、そこから 40 m 横（ほかの道・線路が近くに無い所）
    let far = |q: V3| plan.sites.iter().map(|s| acos(v3::dot(s.d, q)) * pl.radius - s.r).fold(f64::INFINITY, f64::min);
    let road = plan.roads.iter().filter(|x| x.id.starts_with('R')).flat_map(|x| (2..x.d.len().saturating_sub(2)).filter(|&i| x.dry[i - 2..=i + 2].iter().all(|y| *y)).map(|i| x.d[i]))
        .find(|q| far(*q) > 150.0 && dist_l(*q) * pl.radius > 100.0).expect("街から離れた街道");
    assert!(shape.pave_at(&[road])[0][3] > 0.99, "街道は舗装してある");
    // 地表の色にも出る
    let q = [dirs[1], road];
    let rr = pl.surface_radius(&q);
    let col = pl.surface_color(&q, &rr, &q);
    for c in &col {
        let e = (0..3).map(|k| (c[k] - pave::ASPHALT[0][k]).abs()).fold(0.0, f64::max);
        assert!(e < 0.06, "地表の色 {c:?}");
    }
}

#[test]
fn timeline_and_schedule() {
    let tl = trains::Timeline::new(vec![70.0, 3000.0, 8000.0], &[], &[]);
    let ts: Vec<f64> = (0..tl.period as usize).map(|k| k as f64).collect();
    let ss: Vec<f64> = ts.iter().map(|t| tl.state(*t).s).collect();
    let mn = ss.iter().cloned().fold(f64::INFINITY, f64::min);
    let mx = ss.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    assert!((mn - 70.0).abs() < 1e-6 && (mx - 8000.0).abs() < 1e-6);
    let stopped: HashSet<usize> = ts.iter().filter_map(|t| tl.state(*t).at).collect();
    assert_eq!(stopped, [0, 1, 2].into(), "どの駅にも止まる");
    let jump = ss.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f64::max);
    assert!(jump < trains::VMAX + 0.5, "なめらかに動く");
    let (w0, _) = tl.next_arrivals(1, 1, 0.0)[0];
    assert_eq!(tl.state(w0 + 0.5).at, Some(1), "言った時間に来る");
    assert_eq!(tl.state(w0 + 0.5).dir, 1);
    // 行き来の予定（フェリー）
    let ln = 4000.0;
    let sv: Vec<(f64, f64)> = (0..2400).map(|k| A::schedule(ln, k as f64 * 0.5, 0.0, A::VMAX, A::ACC, A::DWELL, A::STOP)).collect();
    assert!(sv.iter().all(|x| x.0 >= A::STOP - 1e-6 && x.0 <= ln - A::STOP + 1e-6));
    assert!(sv.iter().all(|x| x.1.abs() <= A::VMAX + 1e-6));
    assert!(sv.windows(2).all(|w| (w[1].0 - w[0].0).abs() < A::VMAX * 0.5 + 0.1), "なめらかに動く");
    assert!(sv.iter().filter(|x| x.0 == A::STOP).count() as i64 >= (A::DWELL / 0.5) as i64 - 1, "駅で止まる");
    assert!(sv.iter().any(|x| (x.0 - (ln - A::STOP)).abs() < 1e-6), "向こうの駅まで行く");
}

fn hold(w: &mut World, p: V3, sec: f64) {
    for _ in 0..(sec / DT) as usize {
        let pl = w.player_mut();
        pl.pos = p;
        pl.vel = [0.0; 3];
        w.step(DT, [0.0; 3], false, [0.0; 3]);
    }
}

#[test]
fn streaming_and_trains() {
    let mut w = mega_world("stream", false);
    let (pc, r) = (w.planets[0].center, w.planets[0].radius);
    let (site_id, site_d, site_f0) = {
        let m = mega(&w);
        let s = m.plan().unwrap().sites.iter().find(|s| s.kind == "tokyo").unwrap();
        (s.id.clone(), s.d, s.f[0])
    };
    w.player_mut().flying = true;
    let above = v3::add(pc, v3::scl(site_d, r + 80.0));
    hold(&mut w, above, 6.0);
    let pre = format!("mb-{site_id}-");
    let mine: Vec<String> = w.constructs.keys().filter(|k| k.starts_with(&pre)).cloned().collect();
    assert!(mine.len() > 10, "近くの建物をブロックで置く（{}）", mine.len());
    assert!(mine.iter().all(|c| w.constructs[c].anchored()), "アンカーで固定");
    // 電車：線路の端の駅のそばで待つと、車両が来て動く
    let (rm, x, _) = {
        let m = mega(&w);
        m.route_tracks[0].tr0.frame(pc, 200.0)
    };
    let up = [rm[0][1], rm[1][1], rm[2][1]];
    let wait = v3::add(x, v3::scl(up, 30.0));
    // 夜は車両基地で休んでいる（X-100）ので、電車がここを走る昼の時刻の少し前へ
    let t = {
        let m = mega(&w);
        let k = m.trains.iter().position(|t| t.0 == 0).unwrap();
        println!("始め：{:?}", m.state(k, w.time));
        (0..).map(|j| w.time + 40.0 + j as f64).take_while(|t| *t < w.time + 2.0 * m.tls[k].period)
            .find(|t| { let s = m.state(k, *t); s.yard.is_none() && s.v.abs() > 4.0 && (s.s - 200.0).abs() < 100.0 }).expect("電車が通る時刻")
    };
    w.time = t - 30.0;
    // 時刻表で電車が近くに来るまで待つ（長くても 2 分）
    let mut waited = 0.0;
    while waited < 120.0 && !w.constructs.keys().any(|k| k.starts_with("mt-")) {
        hold(&mut w, wait, 2.0);
        waited += 2.0;
    }
    assert!(w.constructs.keys().any(|k| k.starts_with("ms-")), "線路の区間");
    assert!(w.constructs.keys().any(|k| k.starts_with("mt-")), "近くの電車は車両を作る");
    let mut moving = false;
    for _ in 0..16 {
        let here: Vec<(String, V3)> = w.constructs.iter().filter(|(k, _)| k.starts_with("mt-")).map(|(k, c)| (k.clone(), c.center_of_mass())).collect();
        hold(&mut w, wait, 4.0);
        if here.iter().any(|(c, p0)| w.constructs.get(c).map_or(false, |c| v3::dist(c.center_of_mass(), *p0) > 20.0)) {
            moving = true;
            break;
        }
    }
    assert!(moving, "電車が走る");
    // 走っている電車のブロックを消しても落ちない（X-92）。空の電池は、屋根の太陽光パネルの分だけ増える（X-96）
    let cid = w.constructs.keys().find(|k| k.starts_with("mt-")).cloned().expect("電車");
    let c = &w.constructs[&cid];
    let index = (0..c.n()).find(|&i| c.devs[i].is_none()).unwrap();
    let hit = alpedia::core::hooks::Hit { kind: "voxel".into(), construct: Some(cid.clone()), index, ..Default::default() };
    assert!(w.remove(Some(&hit)));
    for d in w.constructs.get_mut(&cid).unwrap().devs.iter_mut().flatten().filter(|d| d.def == "battery") {
        d.state.insert("charge".into(), json!(0.0));
    }
    hold(&mut w, wait, 0.5);
    let st = &w.constructs[&cid].status;
    assert!(st.production > st.demand, "屋根の発電で足りる {} {}", st.production, st.demand);
    let made = st.production * 0.5;
    let bats: Vec<f64> = w.constructs[&cid].devs.iter().flatten().filter(|d| d.def == "battery").map(|d| d.state["charge"].as_f64().unwrap()).collect();
    let sum: f64 = bats.iter().sum();
    assert!(sum > 0.0 && sum < made * 1.05, "発電した分だけ増える {bats:?} {made}");
    // 保存：置いたまま手を加えていない建物・線路と電車は保存しない
    w.save();
    let saved = alpedia::util::val::read_json(&w.dir.join("constructs.json")).unwrap();
    let ids: Vec<String> = saved.as_array().unwrap().iter().filter_map(|c| c["id"].as_str().map(String::from)).collect();
    assert!(!ids.iter().any(|c| ["mb-", "ms-", "mst-", "mt-"].iter().any(|p| c.starts_with(p))), "保存しない {ids:?}");
    // 離れると片付く
    hold(&mut w, v3::add(above, v3::scl(site_f0, 4000.0)), 3.0);
    let left = w.constructs.keys().filter(|k| k.starts_with(&pre)).count();
    assert!(left < mine.len(), "離れると片付く（{left} / {}）", mine.len());
}

#[test]
fn districts_with_city_mod() {
    let mut w = mega_world("life", true);
    w.step(DT, [0.0; 3], false, [0.0; 3]);
    let ca = w.city_mut().unwrap();
    let mc: Vec<&alpedia::land::city::City> = ca.cities.cities.iter().filter(|c| c.id.contains("-metro-")).collect();
    let n_metro = mc.iter().filter(|c| c.stype == "metro").count();
    let n_works = mc.iter().filter(|c| c.stype == "works").count();
    assert_eq!(n_metro, 2, "大きな街 2 つの暮らし");
    assert!(n_works >= 1, "工業地帯の暮らし");
    let m = mega(&w);
    let plan = m.plan().unwrap();
    let mm = mc.iter().find(|c| c.stype == "metro").unwrap();
    let roles: HashSet<&str> = mm.npcs.iter().map(|n| n.role.as_str()).collect();
    for r in ["dept", "estate", "trader", "citizen"] {
        assert!(roles.contains(r), "{r} がいる（{roles:?}）");
    }
    assert!(mm.npcs.iter().any(|n| n.gossip), "情報通がいる");
    let wk = mc.iter().find(|c| c.stype == "works").unwrap();
    let wr: HashSet<&str> = wk.npcs.iter().map(|n| n.role.as_str()).collect();
    assert!(wr.contains("foreman") && wr.contains("worker"), "工場の仕事場 {wr:?}");
    let by: std::collections::HashMap<&str, &P::Building> = plan.buildings.iter().map(|b| (b.id.as_str(), b)).collect();
    let depts: Vec<_> = mm.npcs.iter().filter(|n| n.role == "dept").collect();
    assert_eq!(depts.len(), 2, "百貨店 2 つ");
    for n in mm.npcs.iter().filter(|n| matches!(n.role.as_str(), "dept" | "estate" | "trader")) {
        let Some(inside) = n.inside.as_deref() else {
            // 建物の中でないのは、駅の地下街の店の主人だけ
            let q = v3::sub(v3::add(mm.x, n.pos), w.planets[0].center);
            let deep = v3::norm(q) - P::ground1(&w.planets[0], v3::unit(q)).0;
            assert!(n.role == "trader" && deep < -2.0 && !plan.malls.is_empty(), "建物か地下街の中（{} {deep:.1}）", n.role);
            continue;
        };
        let b = by[inside];
        assert!(matches!(b.style, "office" | "tower" | "apartment" | "mixed" | "dept" | "store"), "既にある建物の中");
    }
    let (a, b2) = (by[depts[0].inside.as_deref().unwrap()], by[depts[1].inside.as_deref().unwrap()]);
    assert!((a.x - b2.x).hypot(a.z - b2.z) > 200.0, "都心と郊外に点在");
    let views = mm.homes.iter().filter(|h| h.grade == "view").count();
    assert!(views >= 2, "高層階の部屋");
    assert!(mm.homes.iter().all(|h| h.inside.as_deref().map_or(false, |i| by.contains_key(i))));
    // 街・村への線と、道を歩く人
    assert!(plan.lines.iter().any(|ln| ln.town), "街・村への線");
    assert!(plan.lines.iter().filter(|ln| ln.town).any(|ln| ln.a.starts_with("t:") || ln.b.starts_with("t:")));
    let metro: Vec<_> = ca.cities.cities.iter().filter(|c| c.stype == "metro").collect();
    let walkers = metro.iter().flat_map(|c| c.npcs.iter()).filter(|n| n.role == "citizen").count();
    let shops = metro.iter().flat_map(|c| c.npcs.iter()).filter(|n| matches!(n.role.as_str(), "trader" | "estate" | "dept")).count();
    assert!(walkers > 30, "道を歩く人 {walkers}");
    assert!(walkers > 2 * shops);
}

#[test]
fn routes_signs_and_stations() {
    let w = mega_world("signs", true);
    let m = mega(&w);
    let lines = &m.plan().unwrap().lines;
    assert!(lines.iter().any(|ln| ln.stations.len() >= 3), "何駅も通る路線");
    let li = (0..lines.len()).max_by_key(|&i| lines[i].stations.len()).unwrap();
    let k = m.trains.iter().position(|(lk, _)| *lk == li).unwrap();
    let texts: Vec<String> = (0..55).map(|j| m.car_text(&w, k, j as f64 * 37.0)).collect();
    assert!(texts.iter().any(|t| t.starts_with("次は ")), "走っている間は次の駅");
    assert!(texts.iter().all(|t| t.contains("行き")));
    let st = m.station_text(li, 1, 1, 0.0);
    assert!(st.contains(&lines[li].stations.last().unwrap().name), "{st}");
    assert!(st.contains('後') || st.contains("まもなく"), "{st}");
    // 乗り換え
    let mut node_lines: std::collections::HashMap<&str, HashSet<usize>> = Default::default();
    for (i, ln) in lines.iter().enumerate() {
        for s in &ln.stations {
            node_lines.entry(s.node.as_str()).or_default().insert(i);
        }
    }
    let hub = lines.iter().enumerate().flat_map(|(i, ln)| ln.stations.iter().enumerate().map(move |(j, s)| (i, j, s.node.as_str())))
        .find(|(_, _, n)| node_lines[n].len() > 1);
    if let Some((i, j, _)) = hub {
        assert!(!m.transfers(i, j).is_empty());
        assert!(m.station_text(i, j, 1, 0.0).contains("乗り換え"));
    }
    // 駅は地上：ホームの上は空いている。階段の下は地面、道は階段の端から（A-45）
    let pl = &w.planets[0];
    let plan = m.plan().unwrap();
    for ln in lines {
        let s = np::cumlen(&ln.p);
        for st in &ln.stations {
            if st.alias {
                continue;
            }
            let (p, _t, u, r) = transit::frame_at(&ln.p, &ln.u, &s, st.s);
            for x in [-6.0, 6.0] {
                let q = v3::add(v3::add(v3::add(pl.center, p), v3::scl(r, x)), v3::scl(u, 2.0));
                assert!(pl.sdf(&[q])[0] > 0.0, "ホームの上は空いている（{}）", st.name);
            }
            for (side, run, _legs) in &st.down {
                let foot = v3::add(v3::add(p, v3::scl(r, side * (transit::STAIR_X + run))), v3::scl(u, 1.0 - transit::STAIR_RISE * run));
                assert!(pl.sdf(&[v3::add(v3::add(pl.center, foot), v3::scl(u, 0.3))])[0] < 1.0, "階段の下は地面");
                if let Some(a) = plan.access.iter().find(|a| a.node == st.node && a.line == ln.id) {
                    let gap = acos(v3::dot(a.p[0], v3::unit(foot))) * pl.radius;
                    assert!(gap < 3.0, "道は階段の端から（{gap}）");
                }
            }
        }
    }
    // 都心の駅は駅ビル。両端は電車が通れる
    let sts: Vec<bool> = m.objs.iter().filter_map(|o| if let A::ObjKind::Station { shape, .. } = o.kind { Some(shape.enclosed) } else { None }).collect();
    assert!(sts.iter().any(|b| *b) && !sts.iter().all(|b| *b));
    let shp = |enclosed: bool| build::StationShape { enclosed, near: false, len: build::STATION_LEN, ledge: 0 };
    let (plain, big) = (build::station(shp(false)), build::station(shp(true)));
    assert!(big.len() > plain.len() + 3000);
    assert!(big.iter().map(|v| v.0[1]).max().unwrap() >= 10 + build::STATION_TOWER.1);
    let cells: HashSet<[i64; 3]> = big.iter().map(|v| v.0).collect();
    for z in [0, build::STATION_LEN - 1] {
        assert!(!(-3..4).any(|x| (1..5).any(|y| cells.contains(&[x, y, z]))), "両端は電車が通れる");
    }
}

#[test]
fn ports_and_ferry() {
    let d = std::env::temp_dir().join(format!("alpedia_mega_ferry_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("scripts")).unwrap();
    let mut s = world::default_settings();
    s.insert("name".into(), json!("t"));
    s.insert("format".into(), json!(3));
    s.insert("planets".into(), Val::Array(world::default_bodies("earth", false, false)));
    alpedia::util::val::write_json(&d.join("world.json"), &Val::Object(s)).unwrap();
    let mut w = World::load_dir("t", d, cfg(), None).unwrap();
    let pc = w.planets[0].center;
    let (x, up) = {
        let m = mega(&w);
        let plan = m.plan().unwrap();
        let conts: HashSet<i64> = plan.ports.iter().map(|p| p.cont).collect();
        println!("buildings {}", plan.buildings.len());
        for ln in &plan.lines {
            let sts: Vec<String> = ln.stations.iter().map(|s| format!("('{}', {:.1})", s.node, s.s)).collect();
            println!("  {} {} {} {} {} [{}] {:?}", ln.id, ln.name, ln.a, ln.b, ln.p.len(), sts.join(", "), ln.switchback);
        }
        let ps: Vec<String> = plan.ports.iter().map(|p| format!("('{}', '{}')", p.id, p.name)).collect();
        println!("ports [{}]", ps.join(", "));
        let fs: Vec<String> = plan.ferries.iter().map(|f| format!("('{}', '{}', {})", f.id, f.name, f.p.len())).collect();
        println!("ferries [{}]", fs.join(", "));
        println!("access {}", plan.access.len());
        assert!(conts.len() >= 2, "大陸ごとに港");
        assert!(!plan.ferries.is_empty(), "大陸どうしをフェリーで結ぶ");
        let fr = &plan.ferries[0];
        let (g, wv) = P::ground(&w.planets[0], &np::units(&fr.p[5..fr.p.len() - 5]));
        assert!(g.iter().zip(&wv).all(|(g, w)| w - g > 1.0), "航路は海の上");
        let tt = (0..3000).map(|k| k as f64 * 2.0).find(|t| m.ferry_s(0, *t).1 == 0.0).unwrap();
        let (s, _) = m.ferry_s(0, tt);
        assert!((s - (1.0 + build::FERRY_LEN / 2.0)).abs() < 0.01, "船尾が桟橋の先に着く");
        // X-68：どの港にも、別の陸のまとまりへ渡る便がある
        for p in &plan.ports {
            let to = plan.ferries.iter().filter_map(|f| if f.a == p.id { Some(&f.b) } else if f.b == p.id { Some(&f.a) } else { None });
            let to: Vec<i64> = to.map(|id| plan.ports.iter().find(|q| &q.id == id).unwrap().cont).collect();
            assert!(!to.is_empty() && to.iter().all(|c| *c != p.cont), "{} の行き先 {to:?}", p.name);
        }
        // 同じ航路の船はすれ違ってもぶつからない・船の速度は動きと合う
        for t in (0..400).map(|k| k as f64 * 11.0) {
            let at: Vec<_> = (0..m.ships.len()).map(|n| m.ferry_pose(pc, n, t)).collect();
            for a in 0..at.len() {
                for b in a + 1..at.len() {
                    if m.ships[a].0 == m.ships[b].0 {
                        // 横に並んだとき（前後のずれが船の長さより小さい）の、横の間
                        let d = v3::mv(&v3::transpose(&at[a].0), v3::sub(at[b].1, at[a].1));
                        assert!(d[2].abs() > build::FERRY_LEN || d[0].abs() > build::FERRY_N.0 as f64, "船 {a} と {b} がぶつかる {t} {d:?}");
                    }
                }
                let x1 = m.ferry_pose(pc, a, t + 0.5).1;
                assert!(v3::dist(x1, v3::madd(at[a].1, at[a].2, 0.5)) < 0.6, "船 {a} {t} の速度");
            }
        }
        println!("船 {}（航路 {}）", m.ships.len(), m.ferries.len());
        let (r, x, _, _) = m.ferry_pose(pc, 0, w.time);
        (x, [r[0][1], r[1][1], r[2][1]])
    };
    w.player_mut().flying = true;
    hold(&mut w, v3::add(x, v3::scl(up, 30.0)), 1.0);
    assert!(w.constructs.contains_key("mf-0-0"), "近くのフェリーは船を作る");
    // 桟橋の掲示板（X-65）：言った時間に船が着き、出る。どの港にも行き先が出る
    {
        let m = mega(&w);
        let plan = m.plan().unwrap();
        for k in 0..m.ferries.len() {
            let len = m.ferries[k].1.length;
            for end in [false, true] {
                let stop = |t: f64| (0..m.ships.len()).filter(|n| m.ships[*n].0 == k).any(|n| { let (s, v) = m.ferry_s(n, t); v == 0.0 && (s > len / 2.0) == end });
                for t in [0.0, 123.0, 777.0, 4321.0] {
                    let (come, go) = m.next_ship(k, end, t);
                    assert!(stop(t + come + 0.5) && stop(t + go - 0.5) && !stop(t + go + 0.5), "便 {k} {end} {t} {come} {go}");
                    assert!(come == 0.0 || !stop(t + come - 0.5), "便 {k} {end} {t} {come}");
                }
            }
        }
        for n in 0..m.ships.len() {
            println!("{}", m.ship_text(n, w.time).replace('\n', "　"));
        }
        for (k, p) in plan.ports.iter().enumerate() {
            let s = m.port_text(k, w.time);
            println!("{s}");
            let to = plan.ferries.iter().filter(|f| f.a == p.id || f.b == p.id).count();
            assert!(s.contains(&p.name) && s.matches("行き").count() == to && to > 0, "{s}");
        }
    }
}

/// 画面の確かめ用（手で流す）：saves/mega_view のプレイヤーを、大都市圏の駅のホームの横へ置く
#[test]
#[ignore]
fn place_viewer_at_station() {
    let cfg = alpedia::util::config::defaults();
    let w = World::load("mega_view", cfg).unwrap_or_else(|e| panic!("{:?}", e.errors));
    let a = w.mega().expect("大都市圏");
    let plan = a.plan.as_ref().expect("計画");
    let pi = a.planet.unwrap();
    let pl = &w.planets[pi];
    let ln = plan.lines.iter().find(|l| !l.stations.is_empty() && l.p.len() > 10).expect("線");
    let s = np::cumlen(&ln.p);
    let st = &ln.stations[0];
    let k = s.iter().position(|x| *x >= st.s).unwrap_or(0).min(ln.p.len() - 2);
    let p = v3::add(pl.center, ln.p[k]);
    let up = v3::unit(ln.p[k]);
    let t = v3::unit(v3::sub(ln.p[k + 1], ln.p[k]));
    let side = v3::unit(v3::cross(up, t));
    // 線路の横 30 m・上 25 m から、線路の先を見る
    let eye = v3::add(v3::add(p, v3::scl(side, 30.0)), v3::scl(up, 25.0));
    let look = v3::unit(v3::sub(v3::add(p, v3::scl(t, 120.0)), eye));
    let pj = serde_json::json!({"position": eye, "velocity": [0.0, 0.0, 0.0], "jetpack": true, "look_fwd": look});
    std::fs::write(w.dir.join("player.json"), serde_json::to_string(&pj).unwrap()).unwrap();
    eprintln!("VIEW line {} station {} eye {eye:?} look {look:?}", ln.id, st.name);
}

/// A-57：複線の終点は分岐器で 1 本の線に入って折り返す。電車は横へずれず（作り直さず）、分岐器が切り替わる
#[test]
fn terminal_switch_turns_trains() {
    // 町があると大都市どうしの線も町を通る単線になるので、町の無いワールドで複線を作る
    let mut w = lone_world("switch");
    let pc = w.planets[0].center;
    let (li, line_id, s_heel, t_dw, tr0_pts) = {
        let m = mega(&w);
        let plan = m.plan().unwrap();
        let li = plan.lines.iter().position(|l| !l.single && l.sw[0].is_some()).expect("分岐器のある複線");
        let ln = &plan.lines[li];
        assert!(plan.lines.iter().filter(|l| l.single).all(|l| l.sw == [None, None]), "単線に分岐器はない");
        for l in plan.lines.iter().filter(|l| !l.single) {
            let s = np::cumlen(&l.p);
            assert!(l.sw.iter().flatten().all(|i| s[i + 2] - s[*i] < 34.0), "{} の分岐器が長すぎる", l.name);
        }
        let rt = &m.route_tracks[li];
        let s = np::cumlen(&ln.p);
        let off = m.trains.iter().find(|t| t.0 == li).unwrap().1;
        // その電車が始まりの終点に止まる時刻
        let mut t = w.time;
        while rt.tl.state(t + off).at != Some(0) {
            t += 1.0;
            assert!(t < w.time + rt.tl.period + 10.0);
        }
        (li, ln.id.clone(), s[ln.sw[0].unwrap()], t, rt.tr0.clone())
    };
    // 止まる 45 秒前から、駅の真上で見る
    w.time = t_dw - 45.0;
    let (rm, x, _) = tr0_pts.frame(pc, s_heel);
    let up = [rm[0][1], rm[1][1], rm[2][1]];
    w.player_mut().flying = true;
    let eye = v3::add(x, v3::scl(up, 40.0));
    let sw_id = format!("msw-{line_id}-0");
    let (mut angs, mut seen, mut far) = (vec![], std::collections::HashMap::<String, usize>::new(), 0usize);
    let mut ticks = 0usize;
    let mut gaps = 0usize;
    let mut lift = 0.0f64;
    while w.time < t_dw + DWELL_T + 50.0 {
        hold(&mut w, eye, 1.0);
        ticks += 1;
        if let Some(c) = w.constructs.get(&sw_id) {
            let tr = &mega(&w).route_tracks[li].tr1;
            for (vi, _) in c.devs.iter().enumerate().filter(|x| x.1.as_ref().map_or(false, |d| d.def == "rail")) {
                let x = v3::scl((0..8).fold([0.0; 3], |a, j| v3::add(a, c.pos[vi * 8 + j])), 0.125);
                // レールのブロックの真ん中は、レールの上面の 0.25 m 下
                lift = lift.max((tr.nearest(pc, x).1 + 0.25).abs());
            }
            let a = c.devs.iter().flatten().find(|d| d.def == "hinge").and_then(|d| d.state.get("angle_target").and_then(|v| v.as_f64()));
            if let Some(a) = a {
                if angs.last().map_or(true, |b: &f64| (a - b).abs() > 0.1) {
                    angs.push(a);
                }
            }
        }
        let m = mega(&w);
        for (k, c) in w.constructs.iter().filter(|(k, _)| k.starts_with(&format!("mt-{li}-"))) {
            *seen.entry(k.clone()).or_default() += 1;
            let rt = &m.route_tracks[li];
            // 本線か、車両基地の待避線（X-100）の上
            let x = c.center_of_mass();
            let side = [&rt.tr0, &rt.tr1].into_iter().chain(rt.yards.iter().map(|y| &y.tr)).map(|t| t.nearest(pc, x).2).fold(f64::MAX, f64::min);
            if side > 3.0 {
                far += 1;
                let tn: usize = k.rsplit('-').next().unwrap().parse().unwrap();
                let at = m.car_poses(&w, tn, w.time).0[1].1;
                println!("線路から離れた {k}：着いてから {:.0} 秒 {side:.2} m・目から {:.0} m・時刻表の所から {:.0} m・{:?}", w.time - t_dw, v3::dist(x, eye), v3::dist(x, at), m.state(tn, w.time));
            }
        }
        if !w.constructs.keys().any(|k| k.starts_with(&format!("mt-{li}-"))) {
            // 駅に止まる前後（着く 20 秒前〜出て 20 秒）に消えたら、作り直している
            if (w.time - t_dw) > -20.0 && (w.time - t_dw) < DWELL_T + 20.0 {
                gaps += 1;
            }
        }
    }
    assert!(w.constructs.contains_key(&sw_id) || !angs.is_empty(), "終点の前に分岐器を置く");
    // 振れるレールは、地面に押し上げられず、ほかの線路と同じ高さにある
    assert!(lift < 0.06, "分岐器のレールが持ち上がらない（{lift:.2} m）");
    println!("分岐器の角度 {angs:?} 電車 {seen:?} 線路から離れた回数 {far}");
    assert!(angs.len() >= 2, "着く線・出発の線へ切り替わる {angs:?}");
    assert!(gaps == 0, "電車は折り返しのあいだ作り直さない（消えた回数 {gaps}）{seen:?} / {ticks}");
    // 終点に着く直前に急に近づいても（置いたばかりの分岐器は、まっすぐから振れる途中）、車輪は線路から外れない
    let per = mega(&w).route_tracks[li].tl.period;
    for before in [14.0, 13.0, 12.0, 11.0, 10.0, 8.0] {
        hold(&mut w, v3::add(x, v3::scl(up, 5000.0)), 2.0);
        assert!(!w.constructs.contains_key(&sw_id), "遠く離れると分岐器を片付ける");
        let t0 = t_dw + per * ((w.time + 60.0 - t_dw) / per).ceil() - before;
        w.time = t0;
        let (mut n, mut worst) = (0, 0.0f64);
        while w.time < t0 + 8.0 {
            hold(&mut w, eye, 0.1);
            let rt = &mega(&w).route_tracks[li];
            for (_, c) in w.constructs.iter().filter(|(k, _)| k.starts_with(&format!("mt-{li}-"))) {
                for (vi, _) in c.devs.iter().enumerate().filter(|x| x.1.as_ref().map_or(false, |d| d.def == "wheel")) {
                    let x = v3::scl((0..8).fold([0.0; 3], |a, j| v3::add(a, c.pos[vi * 8 + j])), 0.125);
                    worst = worst.max(rt.tr0.nearest(pc, x).2.min(rt.tr1.nearest(pc, x).2));
                    n += 1;
                }
            }
        }
        println!("着く {before} 秒前から：車輪の横のずれ {worst:.2} m（{n}）");
        assert!(n > 0 && worst < 1.25, "着く {before} 秒前に現れた電車の車輪が線路から外れない（{worst:.2} m、{n}）");
    }
    assert!(far == 0, "電車は線路から外れない（{far}）");
}

const DWELL_T: f64 = alpedia::land::megalopolis::system::DWELL;

/// 長距離列車（X-69）が、本物の線路の急な曲線・坂でも外れずに走る
#[test]
fn long_trains_stay_on_the_rails() {
    let mut w = mega_world("long", false);
    let pc = w.planets[0].center;
    let long: Vec<usize> = {
        let m = mega(&w);
        (0..m.route_tracks.len()).filter(|&li| m.is_long(li)).collect()
    };
    println!("長距離列車の路線 {}", long.len());
    assert!(!long.is_empty());
    w.player_mut().flying = true;
    for li in long.into_iter().take(6) {
        // 走っている時刻：いちばん速い区間の 15 秒前から
        let (name, tl_len, t0) = {
            let m = mega(&w);
            let off = m.trains.iter().find(|t| t.0 == li).unwrap().1;
            let tl = &m.route_tracks[li].tl;
            let t = (0..).map(|k| w.time + 5.0 + k as f64 * 5.0).take_while(|t| *t < w.time + 2.0 * tl.period)
                // 本線の上（車両基地への出入りは tests/depots.rs で見る）
                .find(|t| (0..40).all(|k| { let st = tl.state(t + off + k as f64); st.v.abs() > 4.0 && st.yard.is_none() })).expect("走っている時刻");
            (m.plan().unwrap().lines[li].name.clone(), m.route_tracks[li].len, t)
        };
        w.time = t0;
        let at = |w: &World| {
            let m = mega(w);
            let k = m.trains.iter().position(|t| t.0 == li).unwrap();
            let s = m.route_tracks[li].tl.state(w.time + m.trains[k].1).s;
            let (r, x, _) = m.route_tracks[li].tr0.frame(pc, s);
            v3::add(x, v3::scl([r[0][1], r[1][1], r[2][1]], 30.0))
        };
        let (mut side, mut lift, mut run, mut last) = (0.0f64, 0.0f64, 0.0f64, None);
        for n in 0..(35.0 / DT) as usize {
            let p = at(&w);
            let pl = w.player_mut();
            pl.pos = p;
            pl.vel = [0.0; 3];
            w.step(DT, [0.0; 3], false, [0.0; 3]);
            let Some((_, c)) = w.constructs.iter().find(|(k, _)| k.starts_with(&format!("mt-{li}-"))) else { continue };
            if n % 30 != 0 {
                continue;
            }
            let here = c.center_of_mass();
            if let Some(q) = last {
                run += v3::dist(here, q);
            }
            last = Some(here);
            let m = mega(&w);
            for (i, _) in c.devs.iter().enumerate().filter(|d| d.1.as_ref().map_or(false, |d| d.def == "wheel")) {
                let v = alpedia::core::devices::vox_center(c, i);
                let (_, up, sd) = [&m.route_tracks[li].tr0, &m.route_tracks[li].tr1].into_iter().map(|t| t.nearest(pc, v)).min_by(|a, b| a.2.abs().total_cmp(&b.2.abs())).unwrap();
                lift = lift.max((up - 0.5).abs());
                side = side.max((sd.abs() - 0.75).abs());
            }
        }
        println!("{name} {tl_len:.0} m：{run:.0} m 走って 上下 {lift:.2} 横 {side:.2}");
        assert!(run > 60.0 && lift < 1.0 && side < 0.6, "{name} が外れる：{run:.0} {lift:.2} {side:.2}");
    }
}
