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
            if v3::dist(q, a0) < 30.0 && *r != 1.75 {
                assert!(!solid(q) && !solid(v3::madd(q, v3::unit(q), -0.9)), "{}：坑道に建物の壁がある（{:.1} m）", c.name, v3::dist(q, a0));
            }
            n += 1;
        }
    }
    let nat = pl.earth().map_or(false, |_| {
        let b = c.bores[c.bores.len().min(2) - 1].1;
        pl.earth().unwrap().cave_a.iter().any(|q| v3::dist(*q, b) < 0.01)
    });
    format!("{} {} くり抜き {}（{n} 点）", c.name, if nat { "天然の洞窟" } else if c.style.is_empty() { "掘った坑道" } else { "崖の坑道" }, c.bores.len())
}

fn look(seed: i64) {
    let w = world_of(seed);
    let m = CityManager::new(&w);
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
