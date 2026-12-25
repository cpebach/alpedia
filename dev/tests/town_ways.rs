//! 町の中を歩けるか（X-63〜X-66）：崖の町の階段・坑道の入り口・店の作り・桟橋の掲示板。

use std::collections::{HashMap, HashSet};

use alpedia::core::planet::Planet;
use alpedia::core::world::{self, World};
use alpedia::land::city::blockify::plan;
use alpedia::land::city::cities::CityManager;
use alpedia::land::city::mine;
use alpedia::land::city::types::{BlockKind, City};
use alpedia::land::city::util::ground;
use alpedia::util::{v3, val, Val};
use serde_json::json;

fn world_of(seed: i64) -> World {
    let d = std::env::temp_dir().join(format!("alpedia_ways_{seed}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("scripts")).unwrap();
    let mut s = world::default_settings();
    s.insert("name".into(), json!("t"));
    s.insert("format".into(), json!(3));
    s.insert("planets".into(), Val::Array(world::default_bodies("earth", true, false)));
    s.insert("seed".into(), json!(seed));
    val::write_json(&d.join("world.json"), &Val::Object(s)).unwrap();
    World::load_dir("t", d, alpedia::util::config::defaults(), Some(vec![])).unwrap_or_else(|e| panic!("読み込めない: {:?}", e.errors))
}

/// 崖の町の通りの箱を 0.25 m の升目で歩く：(歩けた升の割合, 上り下りした高さ, 地面に埋まった升の割合)
fn walk(c: &City, pl: &Planet) -> (f64, f64, f64) {
    const G: f64 = 0.25;
    let f = c.f.unwrap();
    // 町の面の座標の箱
    let bx: Vec<[f64; 6]> = c.parts.iter().filter(|p| p.kind == "ground" && p.collide).map(|p| {
        let q = [v3::dot(p.c, f[0]), v3::dot(p.c, f[1]), v3::dot(p.c, f[2])];
        [q[0] - p.e[0], q[0] + p.e[0], q[1] - p.e[1], q[1] + p.e[1], q[2] - p.e[2], q[2] + p.e[2]]
    }).collect();
    let mut at: HashMap<(i64, i64), Vec<(f64, f64)>> = HashMap::new();
    for b in &bx {
        for i in (b[0] / G - 0.5).ceil() as i64..=(b[1] / G - 0.5).floor() as i64 {
            for k in (b[4] / G - 0.5).ceil() as i64..=(b[5] / G - 0.5).floor() as i64 {
                at.entry((i, k)).or_default().push((b[2], b[3]));
            }
        }
    }
    // 頭の上 1.9 m が空いている面だけ立てる
    let stand: HashMap<(i64, i64), Vec<f64>> = at.iter().map(|(k, v)| {
        (*k, v.iter().map(|s| s.1).filter(|y| !v.iter().any(|s| s.0 < y + 1.9 && s.1 > y + 0.05)).collect())
    }).collect();
    let mut seen: HashSet<(i64, i64, usize)> = HashSet::new();
    let mut go: Vec<(i64, i64, usize)> = vec![];
    let near = stand.iter().filter(|x| !x.1.is_empty()).map(|x| *x.0).min_by_key(|k| (k.0 - 10).pow(2) + (k.1 - 10).pow(2)).unwrap();
    go.push((near.0, near.1, 0));
    let (mut lo, mut hi) = (f64::MAX, f64::MIN);
    while let Some(p) = go.pop() {
        if !seen.insert(p) {
            continue;
        }
        let y = stand[&(p.0, p.1)][p.2];
        (lo, hi) = (lo.min(y), hi.max(y));
        for d in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            if let Some(v) = stand.get(&(p.0 + d.0, p.1 + d.1)) {
                go.extend(v.iter().enumerate().filter(|(_, t)| (**t - y).abs() <= 0.7).map(|(n, _)| (p.0 + d.0, p.1 + d.1, n)));
            }
        }
    }
    // 地面が通りの上に出ていない（歩けた面の 1 m 上は空いている）
    let up: Vec<_> = seen.iter().map(|p| {
        let (x, z) = ((p.0 as f64 + 0.5) * G, (p.1 as f64 + 0.5) * G);
        v3::madd(v3::madd(v3::madd(c.x, f[0], x), f[1], stand[&(p.0, p.1)][p.2] + 1.0), f[2], z)
    }).collect();
    let buried = pl.sdf(&up).iter().filter(|d| **d < 0.0).count() as f64 / up.len() as f64;
    let all: usize = stand.values().map(|v| v.len()).sum();
    (seen.len() as f64 / all as f64, hi - lo, buried)
}

/// 坑道の入り口：建物の床から広間・洞窟まで空いていて、建物の外に穴が無い
fn check_mine(w: &World, c: &City) -> String {
    let pl = &w.planets[c.host];
    let pc = pl.center;
    let sdf = |q: v3::V3| pl.sdf(&[v3::add(pc, q)])[0];
    let vox: Vec<_> = plan(c, pl).into_iter().filter(|p| p.name.contains("坑道の入り口") || p.name.contains("家並み")).collect();
    let solid = |q: v3::V3| {
        let p = v3::add(pc, q);
        vox.iter().any(|it| {
            let l = v3::mv(&v3::transpose(&it.rot), v3::sub(p, it.origin));
            let cell = [0, 1, 2].map(|a| (l[a] / it.size).floor() as i64);
            it.vox.iter().any(|v| v.0 == cell)
        })
    };
    let a0 = c.bores[0].0;
    let mut n = 0;
    for (a, b, r) in &c.bores {
        let l = v3::dist(*a, *b);
        for k in 0..=(l / 1.0).ceil() as i64 {
            let q = v3::madd(*a, v3::sub(*b, *a), k as f64 / (l / 1.0).ceil().max(1.0));
            assert!(sdf(q) > 1.2, "{}：坑道がふさがっている {:.2}", c.name, sdf(q));
            if v3::dist(q, a0) < 30.0 && *r != 1.75 && *r != alpedia::land::city::cliffside::ROOM_R {
                assert!(!solid(q) && !solid(v3::madd(q, v3::unit(q), -0.9)), "{}：坑道に建物の壁がある（{:.1} m）", c.name, v3::dist(q, a0));
            }
            n += 1;
        }
    }
    let nat = pl.earth().map_or(false, |_| {
        let b = c.bores[c.bores.len().min(2) - 1].1;
        pl.earth().unwrap().cave_a.iter().any(|q| v3::dist(*q, b) < 0.01)
    });
    // 坑道の壁の奥を掘ると、その山の鉱石が出る（X-82）
    let ore = alpedia::land::city::citylife::mine_ore(c);
    let (a, b, r) = c.bores[c.bores.len() / 2];
    let mid = v3::scl(v3::add(a, b), 0.5);
    assert_eq!(pl.resource_at(v3::add(pl.center, v3::madd(mid, v3::unit(mid), -(r + 1.5)))), ore, "{} の鉱石", c.name);
    format!("{} {} くり抜き {}（{n} 点）", c.name, if nat { "天然の洞窟" } else if c.style.is_empty() { "掘った坑道" } else { "崖の坑道" }, c.bores.len())
}

/// 扉のある建物に歩いて入れるか（X-74）：どの扉も、すぐ外とすぐ内に、扉の下の面と同じくらいの高さの立てる所がある。
/// (扉の数, 入れない扉 (町, 建物, 外か内か, 段差, 場所))
fn doors(w: &World, m: &CityManager) -> (usize, Vec<(String, String, &'static str, f64, v3::V3)>) {
    let (mut n, mut bad) = (0, vec![]);
    for c in m.cities.iter().filter(|c| !c.blocks.is_empty() && c.decay < 0.3) {
        let pl = &w.planets[c.host];
        let items = plan(c, pl);
        let occ: Vec<(HashSet<[i64; 3]>, f64)> = items.iter().map(|it| {
            let r = it.vox.iter().map(|v| (0..3).map(|a| (v.0[a] as f64 + 0.5) * it.size).map(|x| x * x).sum::<f64>().sqrt()).fold(0.0, f64::max);
            // 扉は開けて通るので、ふさがない
            (it.vox.iter().filter(|v| !v.2.as_ref().is_some_and(|d| d["def"] == "door")).map(|v| v.0).collect(), r + 2.0)
        }).collect();
        for (k, it) in items.iter().enumerate() {
            let ds: HashSet<[i64; 3]> = it.vox.iter().filter(|v| v.2.as_ref().is_some_and(|d| d["def"] == "door")).map(|v| v.0).collect();
            for d in ds.iter().filter(|d| !ds.contains(&[d[0], d[1] - 1, d[2]])) {
                n += 1;
                let wall = |x: i64, z: i64| occ[k].0.contains(&[d[0] + x, d[1], d[2] + z]) || ds.contains(&[d[0] + x, d[1], d[2] + z]);
                let ax = if wall(1, 0) || wall(-1, 0) { 2 } else { 0 };
                let col = |a: usize| [it.rot[0][a], it.rot[1][a], it.rot[2][a]];
                let at = v3::add(it.origin, v3::mv(&it.rot, [0, 1, 2].map(|a| (d[a] as f64 + if a == 1 { 0.0 } else { 0.5 }) * it.size)));
                // 中は、扉のある壁から建物の真ん中へ向かう側
                let mid: f64 = it.vox.iter().map(|v| v.0[ax] as f64).sum::<f64>() / it.vox.len() as f64;
                let many = it.name.contains("家並み") || it.name.contains("層の町");
                for s in [-1.0, 1.0] {
                    let q = v3::madd(at, col(ax), s * (it.size / 2.0 + 0.45));
                    let pts: Vec<v3::V3> = (0..44).map(|i| v3::madd(q, col(1), -1.6 + 0.1 * i as f64)).collect();
                    let mut hit: Vec<bool> = pl.sdf(&pts).iter().map(|x| *x < 0.0).collect();
                    for (j, jt) in items.iter().enumerate() {
                        if v3::dist(jt.origin, q) < occ[j].1 {
                            for (h, p) in hit.iter_mut().zip(&pts) {
                                let l = v3::mv(&v3::transpose(&jt.rot), v3::sub(*p, jt.origin));
                                *h |= occ[j].0.contains(&[0, 1, 2].map(|a| (l[a] / jt.size).floor() as i64));
                            }
                        }
                    }
                    for p in c.parts.iter().filter(|p| p.collide && v3::dist(c.to_world(p.c), q) < v3::norm(p.e) + 3.5) {
                        for (h, x) in hit.iter_mut().zip(&pts) {
                            let l = v3::sub(v3::mv(&v3::transpose(&c.r), v3::sub(*x, c.x)), p.c);
                            *h |= (0..3).all(|a| v3::dot(l, p.a[a]).abs() <= p.e[a]);
                        }
                    }
                    // 立てる面：下が埋まっていて、上 1.7 m が空いている
                    let gap = (1..27).filter(|i| hit[i - 1] && (0..17).all(|j| !hit[i + j])).map(|i| -1.65 + 0.1 * i as f64).min_by(|a, b| a.abs().total_cmp(&b.abs())).unwrap_or(9.0);
                    if gap.abs() > 0.7 {
                        let side = if many { "どちらか" } else if (s > 0.0) == (mid > d[ax] as f64) { "内" } else { "外" };
                        bad.push((c.name.clone(), it.name.clone(), side, gap, q));
                    }
                }
            }
        }
    }
    (n, bad)
}

fn look(seed: i64) {
    let w = world_of(seed);
    let m = CityManager::new(&w);
    let (n, shut) = doors(&w, &m);
    let mut by: HashMap<(String, &str), (usize, f64, String)> = HashMap::new();
    for b in &shut {
        let e = by.entry((b.1.clone(), b.2)).or_insert((0, b.3, b.0.clone()));
        e.0 += 1;
    }
    eprintln!("[{seed}] 扉 {n} 入れない {} {by:?}", shut.len());
    assert!(n > 2000 && shut.len() * 500 < n, "[{seed}] 入れない扉がある {shut:?}");
    let mut bad = vec![];
    for c in m.cities.iter().filter(|c| !c.style.is_empty() && c.kind == "surface" && matches!(c.style.as_str(), "santorini" | "cuenca")) {
        let (share, climb, buried) = walk(c, &w.planets[c.host]);
        eprintln!("[{seed}] {} {} 区画 {} 歩ける所 {:.0}% 高低差 {climb:.0} m 埋まり {:.1}% 箱 {}", c.name, c.style, c.lots, share * 100.0, buried * 100.0, c.parts.len());
        if share < 0.9 || buried > 0.05 {
            bad.push(format!("{} {share:.2} 埋まり {buried:.2}", c.name));
        }
    }
    assert!(bad.is_empty(), "歩いて行けない通りがある {bad:?}");
    let mines: Vec<&City> = m.cities.iter().filter(|c| c.stype == "mine").collect();
    // どの鉱山にも坑道の入り口があり、建物の奥がそのまま洞窟か掘った坑道
    for c in &mines {
        assert!(mine::has(c), "{}（{}・惑星 {}）に坑道の入り口が無い", c.name, c.style, c.host);
        eprintln!("[{seed}] {}", check_mine(&w, c));
    }
    assert!(mines.len() >= 5);
    // 店：町の家と同じ 1 m のブロックで、箱から作る 0.5 m の壁は無い
    for c in m.cities.iter().filter(|c| c.npcs.iter().any(|n| n.role == "trader") && !c.stype.is_empty()) {
        let old = c.blocks.iter().any(|b| matches!(&b.kind, BlockKind::Boxes { kind, .. } if kind == "wall"));
        assert!(!old, "{}（{}）の店が町の家と違う作り", c.name, c.stype);
        // 店員は床の上に立っている（床が地面より下でない）
        let n = c.npcs.iter().find(|n| n.role == "trader").unwrap();
        if c.kind == "surface" {
            let pl = &w.planets[c.host];
            let q = v3::sub(c.to_world(n.pos), pl.center);
            let (g, _) = ground(pl, &[v3::unit(q)]);
            assert!(v3::norm(q) > g[0] - 0.05, "{} の店員が地面の中 {:.2}", c.name, v3::norm(q) - g[0]);
        }
    }
    let _ = std::fs::remove_dir_all(&w.dir);
}

#[test]
fn seed_3() {
    look(3);
}

#[test]
fn seed_7() {
    look(7);
}
