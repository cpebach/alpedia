//! 乗り物が壁に当たったとき（X-78）：止まる・跳ね返ることはあっても、当たる前より速く飛んで行かない。
//! 壁は 3 種類：アンカーで固定した構築物・拡張の箱（街の建物）・惑星の地面。

use std::cell::RefCell;
use std::rc::Rc;

use alpedia::core::buildkit::{self, Kit, SpawnOpt};
use alpedia::core::hooks::{Addon, Collider};
use alpedia::core::objio;
use alpedia::core::planet::Planet;
use alpedia::core::world::World;
use alpedia::util::{paths, v3, Val};
use serde_json::json;

const DT: f64 = 1.0 / 60.0;

struct Walls;
impl Addon for Walls {
    fn name(&self) -> &str {
        "walls"
    }
    alpedia::addon_any!();
    fn colliders(&mut self, _: &World, _lo: v3::V3, _hi: v3::V3, _m: f64) -> Vec<Collider> {
        // 建物の壁：厚さ 0.5 m の箱を並べる（X = 0〜0.5）
        let mut out = vec![];
        for y in 0..10 {
            for z in -10..10 {
                out.push(Collider { owner: alpedia::core::hooks::Owner::default(), c: [0.25, 1000.0 + 2.0 * y as f64 + 1.0, 2.0 * z as f64 + 1.0], a: v3::eye(), e: [0.25, 1.0, 1.0], part: 0 });
            }
        }
        out
    }
}

fn world(tag: &str, full: bool) -> World {
    let d = std::env::temp_dir().join(format!("alpedia_crash_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("scripts")).unwrap();
    let mut w = World::new("t", d, alpedia::util::config::defaults());
    w.registry = std::sync::Arc::new(alpedia::core::registry::Registry::load(&[]));
    w.settings.insert("full_rigid".into(), json!(full));
    let p = json!({"id": "s", "name": "s", "terrain": "sphere", "radius": 1000.0, "surface_gravity": 9.81, "noise_amp": 0.0, "noise_freq": 0.01,
                   "seed": 0, "atmosphere_pressure": 101.3, "dig_resource": "ore"});
    w.planets = vec![Planet::make(&p, [0.0; 3], &Val::Null).unwrap()];
    w.players[0].pos = [-60.0, 1040.0, 0.0];
    w
}

/// ぶつけて、(当たる前の速さ, 当たったあとのいちばん速い頂点, 2 秒後の位置)
fn crash(bp: &str, wall: &str, full: bool, speed: f64, off: f64, dir: [f64; 3]) -> (f64, f64, v3::V3) {
    let tag = format!("{bp}_{wall}_{full}_{speed}_{off}_{}", dir[1]);
    let mut w = world(&tag, full);
    let data = objio::import_construct(&w.registry, &paths::sauce().join("blueprints").join(format!("{bp}.alp.json")), None, None, None, 200000).unwrap();
    match wall {
        "block" => {
            let mut k = Kit::new();
            k.fill(0.0, 0.0, -16.0, 0.0, 30.0, 16.0, "steel");
            for z in -16..=16 {
                k.put(0, -1, z, "steel", Some(buildkit::anchor_dev()));
            }
            buildkit::spawn(&mut w, &k.voxels(), [0.0, 1000.0, 0.0], &v3::eye(), &SpawnOpt { size: 0.5, name: Some("壁"), ..Default::default() }).unwrap();
        }
        "box" => w.addons.push(Rc::new(RefCell::new(Walls))),
        _ => {}
    }
    let n = data.voxels.len();
    let id = w.place_import(data, Some([-30.0, 1012.0, off]), None).unwrap();
    let c = w.constructs.get_mut(&id).unwrap();
    assert_eq!(c.n(), n);
    // 壁の手前へ寄せる
    let hi = c.pos.iter().map(|p| p[0]).fold(f64::MIN, f64::max);
    let lo_y = c.pos.iter().map(|p| p[1]).fold(f64::MAX, f64::min);
    let d = if wall == "ground" { [0.0, 1000.0 + 3.0 - lo_y, 0.0] } else { [-hi - 2.0, 1004.0 - lo_y, 0.0] };
    let v = v3::scl(v3::unit(dir), speed);
    for p in c.pos.iter_mut() {
        *p = v3::add(*p, d);
    }
    for x in c.vel.iter_mut() {
        *x = v;
    }
    c.wake(false);
    c.enter_rigid();
    let mut top = 0.0f64;
    let mut at = [0.0; 3];
    for _ in 0..120 {
        w.step(DT, [0.0; 3], false, [0.0; 3]);
        for (_, c) in w.constructs.iter().filter(|(_, c)| c.name != "壁") {
            let m: f64 = c.mass.iter().sum();
            let mut cv = [0.0; 3];
            for (q, v) in c.vel.iter().enumerate() {
                cv = v3::madd(cv, *v, c.mass[q] / m);
            }
            if v3::norm(cv) > top {
                top = v3::norm(cv);
            }
        }
    }
    if let Some(c) = w.constructs.get(&id) {
        at = c.pos[0];
    }
    (speed, top, at)
}

#[test]
fn hitting_a_wall_never_throws_the_vehicle_away() {
    use rayon::prelude::*;
    let mut cases = vec![];
    for bp in ["hover_bike", "fuel_cart", "starter_rocket"] {
        for wall in ["block", "box", "ground"] {
            for full in [true, false] {
                for sp in [15.0, 60.0] {
                    cases.push((bp, wall, full, sp));
                }
            }
        }
    }
    let r: Vec<_> = cases.par_iter().map(|&(b, w, full, sp)| {
        let d = if w == "ground" { [1.0, -1.0, 0.0] } else { [1.0, 0.0, 0.3] };
        let (_, top, at) = crash(b, w, full, sp, 0.3, d);
        println!("{b:15} {w:7} 剛体={full:5} {sp:4} m/s → いちばん速い物 {top:6.1} m/s  {at:.1?}");
        // 剛体：当たる前より速くならない（落ちる分だけ）。ブロックごと：小さな破片だけは少し速く飛んでよい
        let ok = if full { top < sp + 4.0 } else { top < sp + 45.0 };
        let through = full && w != "ground" && at[0] > 1.5;
        (format!("{b} {w} {full} {sp}: {top:.1} {at:.1?}"), ok && !through)
    }).collect();
    let bad: Vec<_> = r.iter().filter(|x| !x.1).collect();
    assert!(bad.is_empty(), "壁に当たって吹き飛ぶ・通り抜ける: {bad:#?}");
}
