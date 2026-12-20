//! 大都市圏の舗装（元の pave.py）：街の道（アスファルト）・建物の区画（コンクリート）・場所どうしを結ぶ道路（線路の横）。
//!
//! 地表の色を塗り替えるだけ（地形の形は変えない）。塗った所には草木が生えない。計画から毎回同じに作るので、セーブには入れない。

use crate::core::planet::Planet;
use crate::mods::city::util::py_round;
use crate::util::v3::V3;

use super::np::{self, norm};
use super::plan::{self as P, Plan, Seed, Site};
use super::transit;

pub const CELL: f64 = 2.0;
pub const PATCH: usize = 4;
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
    ASPHALT.iter().chain(CONCRETE.iter()).chain(YARD.iter()).cloned().collect()
}

/// 色の番号の始まりと種類の数
fn code(kind: &str) -> (u8, usize) {
    match kind {
        "asphalt" => (1, ASPHALT.len()),
        "lot" => (1 + ASPHALT.len() as u8, CONCRETE.len()),
        _ => (1 + (ASPHALT.len() + CONCRETE.len()) as u8, YARD.len()),
    }
}

/// 場所の舗装のマス目：(x0, z0, nx, nz, codes（i × nz + k）)
pub fn site_grid(site: &Site, seed: &Seed) -> Option<(f64, f64, usize, usize, Vec<u8>)> {
    let bl = &site.blocks;
    if bl.is_empty() {
        return None;
    }
    let lo: Vec<(f64, f64)> = bl.iter().map(|b| (b.x - b.w / 2.0 - b.street.0 / 2.0, b.z - b.d / 2.0 - b.street.1 / 2.0)).collect();
    let hi: Vec<(f64, f64)> = bl.iter().map(|b| (b.x + b.w / 2.0 + b.street.0 / 2.0, b.z + b.d / 2.0 + b.street.1 / 2.0)).collect();
    let lx = lo.iter().map(|x| x.0).fold(f64::MAX, f64::min);
    let lz = lo.iter().map(|x| x.1).fold(f64::MAX, f64::min);
    let x0 = (lx / CELL).floor() * CELL - CELL;
    let z0 = (lz / CELL).floor() * CELL - CELL;
    let hx = hi.iter().map(|x| x.0).fold(f64::MIN, f64::max);
    let hz = hi.iter().map(|x| x.1).fold(f64::MIN, f64::max);
    let nx = ((hx - x0) / CELL).ceil() as usize + 2;
    let nz = ((hz - z0) / CELL).ceil() as usize + 2;
    let mut keys = vec!["mega-pave".to_string()];
    keys.extend(seed.keys());
    keys.push(site.id.clone());
    let mut r = P::rng(&keys);
    let (px, pz) = (nx / PATCH + 1, nz / PATCH + 1);
    // 色むら（PATCH マスごと）：種類ごとに (px, pz) の乱数
    let mut var: Vec<(&str, Vec<u8>)> = vec![];
    for kind in ["asphalt", "lot", "yard"] {
        let (c0, n) = code(kind);
        let rr: Vec<i64> = (0..px * pz).map(|_| r.integers(0, n as i64)).collect();
        let mut v = vec![0u8; nx * nz];
        for i in 0..nx {
            for k in 0..nz {
                v[i * nz + k] = c0 + rr[(i / PATCH) * pz + k / PATCH] as u8;
            }
        }
        var.push((kind, v));
    }
    let vget = |kind: &str| &var.iter().find(|x| x.0 == kind).unwrap().1;
    let rect = |l: (f64, f64), h: (f64, f64)| -> (usize, usize, usize, usize) {
        let i0 = py_round((l.0 - x0) / CELL).max(0) as usize;
        let k0 = py_round((l.1 - z0) / CELL).max(0) as usize;
        let i1 = py_round((h.0 - x0) / CELL).max(0) as usize;
        let k1 = py_round((h.1 - z0) / CELL).max(0) as usize;
        (i0.min(nx), i1.min(nx), k0.min(nz), k1.min(nz))
    };
    let mut codes = vec![0u8; nx * nz];
    let mut road = vec![false; nx * nz];
    for (l, h) in lo.iter().zip(&hi) {
        let (i0, i1, k0, k1) = rect(*l, *h);
        for i in i0..i1 {
            for k in k0..k1 {
                road[i * nz + k] = true;
            }
        }
    }
    let asph = vget("asphalt");
    for j in 0..nx * nz {
        if road[j] {
            codes[j] = asph[j];
        }
    }
    for b in bl {
        let (i0, i1, k0, k1) = rect((b.x - b.w / 2.0, b.z - b.d / 2.0), (b.x + b.w / 2.0, b.z + b.d / 2.0));
        let src = if b.kind == "park" { None } else { Some(vget(b.kind)) };
        for i in i0..i1 {
            for k in k0..k1 {
                codes[i * nz + k] = src.map_or(0, |s| s[i * nz + k]);
            }
        }
    }
    Some((x0, z0, nx, nz, codes))
}

/// 惑星の地形に舗装を置く（前の物は外す）
pub fn apply(pl: &mut Planet, mplan: &Plan, seed: &Seed) -> bool {
    let shape = pl.shape();
    shape.clear_pave("mega:");
    for s in &mplan.sites {
        let Some((x0, z0, nx, nz, codes)) = site_grid(s, seed) else { continue };
        let _ = shape.set_pave_grid(&format!("mega:site:{}", s.id), s.d, s.f[0], s.f[2], x0, z0, CELL, nx, nz, codes, pal());
    }
    // 道路：地上の所ごとに（トンネル・橋・高い高架の下は塗らない。A-24・A-27）
    for ln in &mplan.lines {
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
