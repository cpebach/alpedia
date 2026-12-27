//! 大都市圏の舗装：街の道（アスファルト）・建物の区画（コンクリート）・場所どうしを結ぶ道路（線路の横）。
//!
//! 地表の色を塗り替えるだけ（地形の形は変えない）。塗った所には草木が生えない。計画から毎回同じに作るので、セーブには入れない。

use crate::core::planet::Planet;
use crate::land::region::streets;
use crate::land::region::zoning::Use;
use crate::util::v3::V3;

use super::np::{self, norm};
use super::plan::{self as P, Plan, Seed, Site};
use super::transit;

pub const ROAD_SIDE: f64 = 15.0;
pub const ROAD_HALF: f64 = 5.5;
pub const ROAD_EDGE: f64 = 2.0;
pub const ACCESS_HALF: f64 = 2.5;
pub const ROAD_UNDER: f64 = 6.0;
pub const TRACK_HALF: f64 = 6.5;
pub const TRACK_C: [f64; 3] = [0.33, 0.31, 0.28];
pub const ASPHALT: [[f64; 3]; 3] = [[0.19, 0.19, 0.205], [0.215, 0.215, 0.23], [0.17, 0.17, 0.185]];
pub const CONCRETE: [[f64; 3]; 2] = [[0.50, 0.50, 0.49], [0.46, 0.46, 0.45]];
pub const YARD: [[f64; 3]; 2] = [[0.43, 0.42, 0.39], [0.39, 0.38, 0.355]];

fn pal() -> Vec<[f64; 3]> {
    ASPHALT.iter().chain(CONCRETE.iter()).chain(YARD.iter()).chain([WALK].iter()).chain(EARTH.iter()).chain(GARDEN.iter()).chain(FIELD.iter()).cloned().collect()
}

/// 歩道・町家の間の土・戸建ての庭
pub const WALK: [f64; 3] = [0.58, 0.57, 0.55];
pub const EARTH: [[f64; 3]; 2] = [[0.45, 0.39, 0.31], [0.42, 0.365, 0.29]];
pub const GARDEN: [[f64; 3]; 2] = [[0.36, 0.42, 0.24], [0.40, 0.41, 0.28]];
/// 街の中に残った畑：土のうねと作物
pub const FIELD: [[f64; 3]; 2] = [[0.38, 0.29, 0.20], [0.33, 0.44, 0.18]];

/// 通りと街区の舗装（1 m のマス）：車道・歩道・敷地。公園と水の中は塗らない
fn town_grid(site: &Site, t: &streets::Town, seed: &Seed) -> (f64, f64, usize, usize, Vec<u8>) {
    let n = (2.0 * site.r) as usize + 8;
    let x0 = -(n as f64) / 2.0;
    let mut keys = vec!["mega-pave".to_string()];
    keys.extend(seed.keys());
    keys.push(site.id.clone());
    let mut r = P::rng(&keys);
    let pn = n / 8 + 1;
    let var: Vec<u8> = (0..pn * pn).map(|_| r.integers(0, 6) as u8).collect();
    let mut codes = vec![0u8; n * n];
    let first = |k: usize| 1 + k as u8;
    let (a, l) = (ASPHALT.len(), CONCRETE.len());
    let own = a + l + YARD.len();
    for b in &t.blocks {
        let v = &b.poly.v;
        let lo = |k: usize| ((v.iter().map(|q| q[k]).fold(f64::MAX, f64::min) - x0).floor().max(0.0)) as usize;
        let hi = |k: usize| ((v.iter().map(|q| q[k]).fold(f64::MIN, f64::max) - x0).ceil().max(0.0) as usize).min(n);
        let edges: Vec<(streets::P2, streets::P2, f64, f64)> = (0..v.len()).filter(|&i| b.poly.e[i] != streets::NONE).map(|i| {
            let k = t.streets[b.poly.e[i] as usize].rank as usize;
            (v[i], v[(i + 1) % v.len()], streets::HALF[k], streets::HALF[k] + streets::WALK[k])
        }).collect();
        for i in lo(0)..hi(0) {
            for k in lo(1)..hi(1) {
                let q = [x0 + i as f64 + 0.5, x0 + k as f64 + 0.5];
                if !b.poly.contains(q) || t.relief.wet(q) {
                    continue;
                }
                let (mut road, mut walk) = (false, false);
                for (p0, p1, h, w) in &edges {
                    let d = streets::seg_dist(q, *p0, *p1);
                    road |= d < *h;
                    walk |= d < *w;
                }
                let x = var[(i / 8) * pn + k / 8] as usize;
                codes[i * n + k] = if road {
                    first(x % a)
                } else if walk {
                    first(own)
                } else {
                    match b.zone {
                        streets::Zone::Park => 0,
                        streets::Zone::Core => first(own + 1 + x % 2),
                        streets::Zone::House => first(own + 3 + x % 2),
                        streets::Zone::Works => first(a + l + x % 2),
                        _ => first(a + x % l),
                    }
                };
            }
        }
    }
    // 敷地の使い方で変わる所：駐車場・給油所はアスファルト、畑はうね
    for lot in t.lots.iter().filter(|l| matches!(l.usage, Use::Store | Use::Gas | Use::Field | Use::Workshop | Use::Shrine | Use::Ruin)) {
        let v = &lot.poly.v;
        let lo = |k: usize| ((v.iter().map(|q| q[k]).fold(f64::MAX, f64::min) - x0).floor().max(0.0)) as usize;
        let hi = |k: usize| ((v.iter().map(|q| q[k]).fold(f64::MIN, f64::max) - x0).ceil().max(0.0) as usize).min(n);
        let (sn, cs) = lot.yaw.sin_cos();
        for i in lo(0)..hi(0) {
            for k in lo(1)..hi(1) {
                let c = codes[i * n + k];
                // 車道・歩道・公園・水の中はそのまま
                if c == 0 || c <= a as u8 || c == first(own) {
                    continue;
                }
                let q = [x0 + i as f64 + 0.5, x0 + k as f64 + 0.5];
                if !lot.poly.contains(q) {
                    continue;
                }
                let x = var[(i / 8) * pn + k / 8] as usize;
                codes[i * n + k] = match lot.usage {
                    // 木立と、草の生えた更地
                    Use::Shrine | Use::Ruin => 0,
                    Use::Field => first(own + 5 + ((q[0] * cs - q[1] * sn).floor() as i64).rem_euclid(2) as usize),
                    Use::Workshop => first(a + l + x % 2),
                    _ => first(x % a),
                };
            }
        }
    }
    (x0, x0, n, n, codes)
}

/// 惑星の地形に舗装を置く（前の物は外す）
pub fn apply(pl: &mut Planet, mplan: &Plan, seed: &Seed) -> bool {
    let shape = pl.shape();
    shape.clear_pave("mega:");
    for s in &mplan.sites {
        let Some(t) = &s.town else { continue };
        let (x0, z0, nx, nz, codes) = town_grid(s, t, seed);
        let _ = shape.set_pave_grid(&format!("mega:site:{}", s.id), s.d, s.f[0], s.f[2], x0, z0, 1.0, nx, nz, codes, pal());
    }
    // 街道（地域の計画）。水の上・橋の所は塗らない。あとから塗る線路のほうが上になる
    for rd in &mplan.roads {
        let mut run: Vec<V3> = vec![];
        let mut part = 0;
        for i in 0..=rd.d.len() {
            if i < rd.d.len() && rd.dry[i] {
                run.push(rd.d[i]);
                continue;
            }
            if run.len() >= 2 {
                let _ = shape.set_pave_strip(&format!("mega:old:{}:{part}", rd.id), &run, rd.half, ROAD_EDGE, ASPHALT[1]);
                part += 1;
            }
            run.clear();
        }
    }
    // 線路の横の道路（街道が無いとき＝町が無いときだけ）：地上の所ごとに（トンネル・橋・高い高架の下は塗らない。A-24・A-27）
    for ln in mplan.lines.iter().filter(|_| mplan.roads.iter().all(|r| !r.id.starts_with('R'))) {
        let pr: Vec<V3> = np::units(&P::offset_track(&ln.p, &ln.u, ROAD_SIDE));
        let ks = &ln.kinds;
        let n = ln.p.len();
        let hi: Vec<bool> = (0..n).map(|i| norm(ln.p[i]) - ln.ground[i] > ROAD_UNDER).collect();
        let stop = |i: usize, k: &str, extra: bool| -> bool {
            k == transit::TUNNEL || k == transit::BRIDGE || k == "end" || extra || (k == transit::VIADUCT && (hi[i] || hi[(i + 1).min(n - 1)]))
        };
        // 道路
        let mut part = 0;
        let mut run: Vec<usize> = vec![];
        for i in 0..=ks.len() {
            let k = if i < ks.len() { ks[i] } else { "end" };
            if stop(i, k, k == transit::SHARED) {
                if run.len() >= 2 {
                    let pts = &pr[run[0]..(run[run.len() - 1] + 2).min(pr.len())];
                    let _ = shape.set_pave_strip(&format!("mega:road:{}:{part}", ln.id), pts, ROAD_HALF, ROAD_EDGE, ASPHALT[0]);
                    part += 1;
                }
                run.clear();
            } else {
                run.push(i);
            }
        }
    }
    // 線路の帯（A-50）：線路の上・すぐ横に草木が生えないように
    for ln in &mplan.lines {
        let p: Vec<V3> = np::units(&ln.p);
        let ks = &ln.kinds;
        let n = ln.p.len();
        let hi: Vec<bool> = (0..n).map(|i| norm(ln.p[i]) - ln.ground[i] > ROAD_UNDER).collect();
        let mut part = 0;
        let mut run: Vec<usize> = vec![];
        for i in 0..=ks.len() {
            let k = if i < ks.len() { ks[i] } else { "end" };
            if k == transit::TUNNEL || k == transit::BRIDGE || k == "end" || (k == transit::VIADUCT && (hi[i] || hi[(i + 1).min(n - 1)])) {
                if !run.is_empty() {
                    let pts = &p[run[0]..(run[run.len() - 1] + 2).min(p.len())];
                    let _ = shape.set_pave_strip(&format!("mega:track:{}:{part}", ln.id), pts, TRACK_HALF, 1.5, TRACK_C);
                    part += 1;
                }
                run.clear();
            } else {
                run.push(i);
            }
        }
    }
    // 車両基地の待避線と車庫（X-100）
    for y in &mplan.yards {
        let q = y.path(&mplan.lines[y.line]);
        let pts = np::units(&P::offset_track(&q.p, &q.u, y.side * 1.5));
        let _ = shape.set_pave_strip(&format!("mega:yard:{}", y.id), &pts, TRACK_HALF, 1.5, TRACK_C);
        // 敷地の下と、そのまわり
        if y.tier > 0 {
            use super::depot;
            let (o, x, _, z) = y.lot(&mplan.lines[y.line]);
            let (x0, x1) = (depot::X[1].0, depot::X[y.tier as usize].1);
            let c = np::madd(o, x, (x0 + x1) / 2.0);
            let pts: Vec<V3> = (-4..=4).map(|k| np::unit(np::madd(c, z, k as f64 / 4.0 * (depot::Z + 1.0)))).collect();
            let _ = shape.set_pave_strip(&format!("mega:lot:{}", y.id), &pts, (x1 - x0) / 2.0 + 1.0, 1.5, TRACK_C);
        }
    }
    // 駅から町の縁までの道（A-39）。水の上は塗らない
    for (k, ac) in mplan.access.iter().enumerate() {
        let d = &ac.p;
        if d.len() < 2 {
            continue;
        }
        let (g, w) = P::ground(pl, d);
        let mut dry: Vec<bool> = (0..d.len()).map(|i| w[i] <= g[i] + 0.2).collect();
        dry.push(false);
        let mut part = 0;
        let mut run: Vec<usize> = vec![];
        for (i, ok) in dry.iter().enumerate() {
            if *ok {
                run.push(i);
            } else {
                if run.len() >= 2 {
                    let pts = &d[run[0]..=run[run.len() - 1]];
                    let _ = shape.set_pave_strip(&format!("mega:access:{k}:{part}"), pts, ACCESS_HALF, ROAD_EDGE, ASPHALT[1]);
                    part += 1;
                }
                run.clear();
            }
        }
    }
    pl.version += 1; // 草木・地表を描き直させる
    true
}
