//! サイバーパンクの街：惑星の地表と軌道上に、一定間隔でランダムに生成する。
//!
//! - 街は箱（ビル・連絡通路・看板など）の集まり。ボクセルの構築物ではないので軽い。
//! - 惑星の seed から毎回同じ場所・同じ形に作るので、セーブには「壊れた建物」と「軌道上の街の位置・速度」だけを保存する。
//! - 当たり判定：構築物・プレイヤーは建物にぶつかり、上に乗れる。
//! - 損傷：一定以上の速さでぶつかった建物は壊れた見た目（低く・暗く・ネオンが消える）になり、さらに強い衝撃で消える。
//! - 軌道上の街（ステーション）は街全体を1つの剛体として軌道を計算する。構築物で押したり、
//!   ステーションに直接置いた構築物の推進機を噴かしたりすると軌道が変わり、落とすこともできる。
//!   地面に落ちると、ぶつかった所の建物が壊れ、止まった所で「墜落した街」になる。

use std::collections::{HashMap, HashSet};

use crate::core::planet::Planet;
use crate::core::world::World;
use crate::util::rng::Rng;
use crate::util::v3::{self, M3, V3};
use crate::util::Val;

use super::types::*;
use super::util::*;
use super::{blockify, citylife};

pub const NEON: [V3; 6] = [[1.0, 0.18, 0.75], [0.1, 0.95, 1.0], [1.0, 0.82, 0.15], [0.62, 0.3, 1.0], [0.3, 1.0, 0.5], [1.0, 0.35, 0.2]];
pub const SYL: [&str; 20] = ["カブキ", "シンジュク", "アキバ", "ミナト", "クロガネ", "ヨミ", "ネオン", "ハガネ", "シグマ", "ゼロ", "クーロン", "アマツ",
    "シノノメ", "ラスト", "オボロ", "ヒカリ", "ムラサキ", "テツ", "コード", "ノヴァ"];
pub const PRE: [&str; 5] = ["ネオ", "メガ", "ハイパー", "ニュー", "サイバー"];

/// 1つの惑星の地表の街の数の上限（大きな惑星でも。A-01）
pub const MAX_SURF: usize = 40;

pub const PAVE: V3 = [0.34, 0.35, 0.4];
pub const PIER: V3 = [0.3, 0.33, 0.42];
pub const STEP: V3 = [0.46, 0.47, 0.52];
/// 区画の縁の、階段のための帯の幅 (m)
pub const STRIP: f64 = 2.4;
/// 階段1段の高さの上限 (m)
pub const RISE: f64 = 0.22;
pub const MAX_STAIR: f64 = 8.5;
pub const MAX_OUT_STAIR: f64 = 16.0;
pub const STEP_UP: f64 = 0.55;
pub const PIER_DEPTH: f64 = 20.0;

/// 街のよさ（小さいほどよい。A-35）。wet：water_near(d, (半径+120, 半径+350)) の 1 行
pub fn site_score(pl: &Planet, d: V3, radius: f64, wet: &[f64]) -> f64 {
    let f = frame(d, None);
    let mut pts = vec![d];
    for a in ring_angles(8) {
        pts.push(unit(madd(d, add(scl(f[0], a.cos()), scl(f[2], a.sin())), radius * 0.9 / pl.radius)));
    }
    let (r, wr) = ground(pl, &pts);
    let h = r[0] - pl.radius;
    let coast = if wet[0] > 0.0 {
        1.0
    } else if wet[1] > 0.0 {
        0.6
    } else {
        0.0
    };
    let land: Vec<f64> = (0..r.len()).filter(|&i| r[i] > wr[i]).map(|i| r[i]).collect();
    let rel = if land.is_empty() { 0.0 } else { fmax(&land) - fmin(&land) };
    -60.0 * coast + 0.12 * h.max(0.0) - 0.9 * rel.min(50.0) * coast
}

pub fn fmax(v: &[f64]) -> f64 {
    v.iter().copied().fold(f64::NEG_INFINITY, f64::max)
}
pub fn fmin(v: &[f64]) -> f64 {
    v.iter().copied().fold(f64::INFINITY, f64::min)
}

// ---------------------------------------------------------------------------
// 街の形
// ---------------------------------------------------------------------------

/// 1棟のビル：本体＋ネオンの帯＋屋上の看板・アンテナ。base は足元（街ローカル）、fr は行が軸
#[allow(clippy::too_many_arguments)]
pub fn tower(city: &mut City, rng: &mut Rng, base: V3, fr: M3, w: f64, d: f64, h: f64, b: i64) {
    let up = fr[1];
    let u = rng.uniform(0.0, 0.08);
    let body = add([0.08, 0.09, 0.13], scl([1.0, 1.0, 1.4], u));
    let neon = NEON[rng.integers(0, 6) as usize];
    city.add(madd(base, up, h / 2.0), fr, [w / 2.0, h / 2.0, d / 2.0], body, None, true, b, "body");
    let step = [3.0, 4.0, 5.0][rng.choice(3)];
    let mut y = step;
    while y < h - 1.0 {
        if rng.random() < 0.7 {
            city.add(madd(base, up, y), fr, [w / 2.0 + 0.06, 0.12, d / 2.0 + 0.06], scl(neon, 0.9), Some(neon), false, b, "neon");
        }
        y += step;
    }
    if rng.random() < 0.6 {
        let side = scl(fr[0], w / 2.0 + 0.05);
        city.add(add(madd(base, up, h / 2.0), side), fr, [0.1, h * 0.45, 0.25], neon, Some(neon), false, b, "neon");
    }
    if rng.random() < 0.55 {
        let sw = w.min(d) * rng.uniform(0.5, 0.9);
        let sh = rng.uniform(1.5, 4.0);
        let c2 = NEON[rng.integers(0, 6) as usize];
        city.add(madd(madd(base, up, h + sh / 2.0 + 0.3), fr[2], d / 2.0 - 0.2), fr, [sw / 2.0, sh / 2.0, 0.15], c2, Some(c2), false, b,
                 "sign");
    }
    if h > 25.0 && rng.random() < 0.6 {
        let ah = rng.uniform(4.0, 12.0);
        city.add(madd(base, up, h + ah / 2.0), fr, [0.15, ah / 2.0, 0.15], [0.5, 0.5, 0.55], None, false, b, "decor");
        city.add(madd(base, up, h + ah), fr, [0.3, 0.3, 0.3], [1.0, 0.15, 0.15], Some([1.0, 0.15, 0.15]), false, b, "decor");
    }
}

/// 区画の縁の帯に、縁に沿って上る階段を置く
#[allow(clippy::too_many_arguments)]
fn stairs_along(city: &mut City, base_c: V3, fr: &M3, e: V3, nrm: V3, lo_r: f64, hi_r: f64, run: f64, bottom_r: f64, pc: V3) {
    let dh = hi_r - lo_r;
    let n = ((dh / RISE).ceil() as i64).max(1);
    let depth = run / n as f64;
    let up = fr[1];
    let rise = dh / n as f64;
    let start = -run / 2.0;
    let sfr = [e, up, nrm];
    city.stairs.push(Stair { kind: "along".into(), start: madd(base_c, e, start), e, lo: lo_r, hi: hi_r, run });
    for k in 0..n {
        let top = lo_r + (k + 1) as f64 * rise;
        let s = start + (k as f64 + 0.5) * depth;
        let center_dir = madd(base_c, e, s);
        let cd = unit(sub(center_dir, pc));
        let mid = (top + bottom_r) / 2.0;
        let c = madd(sub(madd(pc, cd, mid), city.x), nrm, 0.15);
        city.add(c, sfr, [depth / 2.0 + 0.01, (top - bottom_r) / 2.0, STRIP / 2.0 + 0.15], STEP, None, true, -1, "stair");
    }
    let land = 1.6;
    let center_dir = madd(base_c, e, run / 2.0 + land / 2.0);
    let cd = unit(sub(center_dir, pc));
    let c = madd(sub(madd(pc, cd, (hi_r + bottom_r) / 2.0), city.x), nrm, 0.15);
    city.add(c, sfr, [land / 2.0, (hi_r - bottom_r) / 2.0, STRIP / 2.0 + 0.15], STEP, None, true, -1, "stair");
}

struct Cell {
    key: (i64, i64),
    c: V3,
    d: V3,
    fr: M3,
    top: f64,
    bot: f64,
    pier: bool,
    dist: f64,
}

/// 地表の街。区画ごとに舗装した台（段々畑のように高さをそろえる）を作り、その上にビルを立てる
/// along：街の区画の向きをそろえる街道の向き（無ければ乱数）
pub fn build_surface_city(city: &mut City, planet: &Planet, center_dir: V3, rng: &mut Rng, radius: f64, scale: f64, along: Option<V3>) {
    let pc = planet.center;
    let f0 = frame(center_dir, None);
    let ang = rng.uniform(0.0, std::f64::consts::PI);
    let ff = match along {
        Some(a) => frame(center_dir, Some(a)),
        None => [add(scl(f0[0], ang.cos()), scl(f0[2], ang.sin())), f0[1], add(scl(f0[0], -ang.sin()), scl(f0[2], ang.cos()))],
    };
    let r0 = ground(planet, &[center_dir]).0[0];
    city.x = add(pc, scl(center_dir, r0));
    city.r = v3::eye();
    city.links.clear();
    city.stairs.clear();
    let block = 15.0 * scale;
    let half = block / 2.0;
    let n = ((radius + half) / block).floor() as i64 + 1;
    let mut keys: Vec<((i64, i64), f64)> = vec![];
    for i in -n..=n {
        for j in -n..=n {
            let dist = (i as f64 * block).hypot(j as f64 * block);
            if dist > radius + half * 0.5 {
                continue;
            }
            keys.push(((i, j), dist));
        }
    }
    let grid = [-0.5, -0.25, 0.0, 0.25, 0.5];
    let offs: Vec<(f64, f64)> = grid.iter().flat_map(|a| grid.iter().map(move |b| (a * block, b * block))).collect();
    let ns = offs.len();
    let cell_c = |i: i64, j: i64| add(madd(city.x, ff[0], i as f64 * block), scl(ff[2], j as f64 * block));
    let mut p = vec![];
    for ((i, j), _) in &keys {
        let c = cell_c(*i, *j);
        for (a, b) in &offs {
            p.push(add(madd(c, ff[0], *a), scl(ff[2], *b)));
        }
    }
    let dirs: Vec<V3> = p.iter().map(|q| unit(sub(*q, pc))).collect();
    let (gr, wr) = ground(planet, &dirs);
    let has_water = planet.has_water();
    let mut cells: Vec<Cell> = vec![];
    for (k, ((i, j), dist)) in keys.iter().enumerate() {
        let g = &gr[k * ns..(k + 1) * ns];
        let w_ = &wr[k * ns..(k + 1) * ns];
        let wet: Vec<bool> = (0..ns).map(|q| has_water && w_[q] > g[q]).collect();
        let all_wet = wet.iter().all(|x| *x);
        let wmax = (0..ns).map(|q| w_[q] - g[q]).fold(f64::NEG_INFINITY, f64::max);
        if all_wet && wmax > PIER_DEPTH {
            continue;
        }
        let (gmax, gmin) = (fmax(g), fmin(g));
        let mut top = gmax + 0.08 * (gmax - gmin);
        let mut pier = false;
        if wet.iter().any(|x| *x) {
            let ww = (0..ns).filter(|&q| wet[q]).map(|q| w_[q]).fold(f64::NEG_INFINITY, f64::max);
            top = top.max(ww + 1.2);
            pier = wet.iter().filter(|x| **x).count() as f64 / ns as f64 > 0.5;
        }
        top = ((top + 0.15) / 0.25).ceil() * 0.25;
        let c = cell_c(*i, *j);
        let d = unit(sub(c, pc));
        cells.push(Cell { key: (*i, *j), c, d, fr: frame(d, Some(ff[2])), top, bot: gmin - 0.8, pier, dist: *dist });
    }
    let at: HashMap<(i64, i64), usize> = cells.iter().enumerate().map(|(k, c)| (c.key, k)).collect();
    for ce in &cells {
        let h = ce.top - ce.bot;
        let mid = (ce.top + ce.bot) / 2.0;
        city.add(sub(madd(pc, ce.d, mid), city.x), ce.fr, [half + 0.15, h / 2.0, half + 0.15], if ce.pier { PIER } else { PAVE }, None, true,
                 -1, "ground");
    }
    let edge_light = |city: &mut City, ce: &Cell, out: V3| {
        let fr = ce.fr;
        let side = cross(fr[1], out);
        let ctr = madd(ce.c, out, half - 0.1);
        let cd = unit(sub(ctr, pc));
        let top2 = (ce.top * 100.0).round() / 100.0;
        let h = mix_hash(&[top2.to_bits(), ce.key.0 as u64, ce.key.1 as u64]);
        let nc = NEON[(h % 6) as usize];
        city.add(sub(madd(pc, cd, ce.top + 0.03), city.x), [side, fr[1], out], [half, 0.04, 0.08], nc, Some(nc), false, -1, "neon");
    };
    let run = block - 2.0 * STRIP - 0.4;
    for ci in 0..cells.len() {
        let (i, j) = cells[ci].key;
        for (di, dj) in [(1, 0), (0, 1)] {
            let Some(&ni) = at.get(&(i + di, j + dj)) else { continue };
            let (lo, hi) = if cells[ci].top < cells[ni].top { (ci, ni) } else { (ni, ci) };
            let dh = cells[hi].top - cells[lo].top;
            if dh > 1.0 {
                let out = unit(sub(cells[lo].c, cells[hi].c));
                edge_light(city, &cells[hi], out);
            }
            if dh <= STEP_UP || dh > MAX_STAIR || (run / (dh / RISE).ceil().max(1.0)) < 0.28 {
                continue;
            }
            let nrm = unit(sub(cells[hi].c, cells[lo].c));
            let mut e = unit(cross(cells[lo].fr[1], nrm));
            let base_c = madd(cells[lo].c, nrm, half - STRIP / 2.0);
            if rng.random() < 0.5 {
                e = scl(e, -1.0);
            }
            let (lt, ht) = (cells[lo].top, cells[hi].top);
            let lfr = cells[lo].fr;
            stairs_along(city, base_c, &lfr, e, nrm, lt, ht, run, lt - 0.4, pc);
            city.links.push(((i, j), Some((i + di, j + dj)), "stairs".into()));
        }
    }
    // 街の外の地面へ下りる階段
    let mut outs: Vec<(usize, V3, V3)> = vec![];
    for (ci, ce) in cells.iter().enumerate() {
        let (i, j) = ce.key;
        for (di, dj) in [(1i64, 0i64), (-1, 0), (0, 1), (0, -1)] {
            if !at.contains_key(&(i + di, j + dj)) {
                let out = add(scl(ff[0], di as f64), scl(ff[2], dj as f64));
                outs.push((ci, out, madd(ce.c, out, half)));
            }
        }
    }
    let depth = 0.36;
    let kmax = (MAX_OUT_STAIR / RISE).ceil() as usize;
    let mut g2: Vec<f64> = vec![];
    if !outs.is_empty() {
        let ks: Vec<f64> = (0..kmax).map(|k| (k as f64 + 0.5) * depth).collect();
        let mut p2 = vec![];
        for (_, o, e) in &outs {
            for k in &ks {
                p2.push(madd(*e, *o, *k));
            }
        }
        let d2: Vec<V3> = p2.iter().map(|q| unit(sub(*q, pc))).collect();
        let (gg, ww) = ground(planet, &d2);
        g2 = gg;
        if has_water {
            for q in 0..g2.len() {
                if ww[q] > g2[q] {
                    g2[q] = ww[q] - 0.6;
                }
            }
        }
    }
    for (n_, (ci, out, edge)) in outs.iter().enumerate() {
        let g_line = &g2[n_ * kmax..(n_ + 1) * kmax];
        let ce = &cells[*ci];
        let dh0 = ce.top - g_line[0];
        if dh0 > 1.0 {
            edge_light(city, ce, *out);
        }
        if dh0 <= STEP_UP {
            city.links.push((ce.key, None, "out".into()));
            continue;
        }
        let mut steps = vec![];
        let mut top = ce.top;
        let mut reached = false;
        for (k, g) in g_line.iter().enumerate() {
            top -= RISE;
            if top <= g + 0.05 {
                reached = true;
                break;
            }
            steps.push((k, top));
        }
        if !reached || steps.is_empty() {
            continue;
        }
        let sfr = [cross(ce.fr[1], *out), ce.fr[1], *out];
        city.stairs.push(Stair { kind: "out".into(), start: *edge, e: *out, lo: g_line[steps.len()], hi: ce.top, run: steps.len() as f64 * depth });
        city.links.push((ce.key, None, "out".into()));
        for (k, top) in steps {
            let pos = madd(*edge, *out, (k as f64 + 0.5) * depth);
            let pd = unit(sub(pos, pc));
            let bot = g_line[k].min(ce.bot) - 1.0;
            city.add(sub(madd(pc, pd, (top + bot) / 2.0), city.x), sfr, [1.5, (top - bot) / 2.0, depth / 2.0 + 0.01], STEP, None, true, -1,
                     "stair");
        }
    }
    city.cells = cells.iter().map(|c| (c.key, c.top, c.pier)).collect();
    // ビル
    let mut b: i64 = 0;
    let mut tops: Vec<(i64, V3, M3, f64)> = vec![];
    let maxw = 2.0 * (half - STRIP - 0.2);
    let mut specials: Vec<&str> =
        if scale < 0.9 { vec!["trader"] } else if radius > 55.0 { vec!["trader", "estate", "housing", "housing"] } else { vec!["trader", "estate", "housing"] };
    let mut order: Vec<usize> = (0..cells.len()).collect();
    order.sort_by(|a, b| cells[*a].dist.partial_cmp(&cells[*b].dist).unwrap_or(std::cmp::Ordering::Equal));
    for ci in order {
        let ce = &cells[ci];
        let dist = ce.dist;
        let fr = ce.fr;
        if !specials.is_empty() && dist <= radius * 0.8 && dist > 0.0 {
            let role = specials.remove(0);
            let mut to_c = scl(sub(ce.c, city.x), -1.0);
            to_c = madd(to_c, fr[1], -dot(to_c, fr[1]));
            let cand = [dot(to_c, fr[2]), dot(to_c, fr[0]), -dot(to_c, fr[2]), -dot(to_c, fr[0])];
            // 扉は街の真ん中の側。となりの区画が高くて、扉の前に階段が来る側は避ける（X-74）
            let open = |q: usize| {
                let (di, dj) = [(0, 1), (1, 0), (0, -1), (-1, 0)][q];
                at.get(&(ce.key.0 + di, ce.key.1 + dj)).is_none_or(|&n| cells[n].top - ce.top <= STEP_UP)
            };
            let k_ = (0..4).rev().max_by(|a, b| open(*a).cmp(&open(*b)).then(cand[*a].total_cmp(&cand[*b]))).unwrap_or(0);
            let fz = [fr[2], fr[0], scl(fr[2], -1.0), scl(fr[0], -1.0)][k_];
            let fx = cross(fr[1], fz);
            let bfr = [fx, fr[1], fz];
            let base = sub(madd(pc, ce.d, ce.top - 0.03), city.x);
            let (w_, d_) = (maxw, maxw);
            let top = if role == "housing" {
                citylife::build_housing(city, rng, base, bfr, w_, d_, b)
            } else {
                citylife::build_shop(city, rng, base, bfr, w_, d_, b, role, true).unwrap_or(base)
            };
            let t = 1.0 - dist / radius;
            let h = (4.0 + 35.0 * t.powf(1.6) * rng.uniform(0.3, 1.0)) * scale;
            if h > 6.0 {
                tower(city, rng, top, bfr, w_ * 0.9, d_ * 0.9, h, b);
            }
            b += 1;
            continue;
        }
        if dist > radius * 0.95 || rng.random() < 0.15 {
            if rng.random() < 0.45 && scale >= 0.9 {
                let base = sub(madd(pc, ce.d, ce.top), city.x);
                let wander = rng.uniform(2.0, 4.0);
                citylife::add_npc(city, rng, "citizen", base, fr[2], fr[1], -1, wander);
            }
            if rng.random() < 0.6 {
                let u1 = rng.uniform(-half + 1.0, half - 1.0);
                let u2 = rng.uniform(-half + 1.0, half - 1.0);
                let lp = add(madd(ce.c, fr[0], u1), scl(fr[2], u2));
                let ld = unit(sub(lp, pc));
                let base = sub(madd(pc, ld, ce.top), city.x);
                let nc = NEON[rng.integers(0, 6) as usize];
                city.add(madd(base, fr[1], 2.5), fr, [0.08, 2.5, 0.08], [0.35, 0.35, 0.4], None, false, -1, "decor");
                city.add(madd(base, fr[1], 5.1), fr, [0.25, 0.12, 0.25], nc, Some(nc), false, -1, "decor");
            }
            continue;
        }
        let w_ = (rng.uniform(5.0, 11.0) * scale).min(maxw);
        let d_ = (rng.uniform(5.0, 11.0) * scale).min(maxw);
        let t = 1.0 - dist / radius;
        let u1 = rng.uniform(0.4, 1.0);
        let u2 = rng.uniform(0.0, 8.0);
        let mut h = (6.0 + 55.0 * t.powf(1.6) * u1 + u2) * scale;
        if ce.pier {
            h *= 0.6;
        }
        let base = sub(madd(pc, ce.d, ce.top - 0.05), city.x);
        tower(city, rng, base, fr, w_, d_, h, b);
        tops.push((b, base, fr, h));
        b += 1;
        if rng.random() < 0.4 {
            let k = rng.integers(0, 2) as usize;
            let sgn = if rng.random() < 0.5 { 1.0 } else { -1.0 };
            let side = scl(fr[[0, 2][k]], sgn);
            let sx = dot(side, fr[0]);
            let along = if sx != 0.0 && sx.abs() > 0.5 { fr[2] } else { fr[0] };
            let u = rng.uniform(-half + 2.0, half - 2.0);
            let wp = add(madd(ce.c, side, half - STRIP * 0.5), scl(along, u));
            let wd = unit(sub(wp, pc));
            let wander = rng.uniform(1.0, 2.0);
            citylife::add_npc(city, rng, "citizen", sub(madd(pc, wd, ce.top), city.x), along, fr[1], -1, wander);
        }
    }
    // 高いビルどうしを結ぶ連絡通路
    for k in 0..tops.len() {
        for m in k + 1..tops.len() {
            let (b1, p1, f1, h1) = tops[k];
            let (_, p2, f2, h2) = tops[m];
            let l_ = norm(sub(p2, p1));
            if l_ > block * 1.6 || h1.min(h2) < (18.0 * scale).max(15.0) || rng.random() > 0.35 {
                continue;
            }
            let y = rng.uniform(10.0, h1.min(h2) - 4.0);
            let a = madd(p1, f1[1], y);
            let c2 = madd(p2, f2[1], y);
            let mid = scl(add(a, c2), 0.5);
            let ax = unit(sub(c2, a));
            let fr = frame(f1[1], Some(ax));
            let fr = [fr[0], fr[1], ax];
            let nc = NEON[rng.integers(0, 6) as usize];
            let ln = norm(sub(c2, a)) / 2.0;
            city.add(mid, fr, [0.9, 0.35, ln], [0.15, 0.15, 0.2], None, true, b1, "walk");
            city.add(madd(mid, fr[1], 0.4), fr, [0.95, 0.05, ln], nc, Some(nc), false, b1, "neon");
        }
    }
    blockify::extract(city);
    city.finish();
    city.radius = city.radius.max(blockify::extent(city) + 1.0);
}

/// 軌道上の街（ステーション）：台座の上下にビル、まわりにネオンの輪と太陽電池の翼
pub fn build_station(city: &mut City, rng: &mut Rng, scale: f64) {
    let i3 = v3::eye();
    let s = 18.0 * scale;
    let deck = [0.12, 0.13, 0.18];
    city.core = Some(0);
    city.add([0.0; 3], i3, [s, 1.5, s], deck, None, true, 0, "body");
    city.add([0.0, 1.6, 0.0], i3, [s + 0.1, 0.1, s + 0.1], NEON[1], Some(NEON[1]), false, 0, "neon");
    let mut b: i64 = 1;
    let specials = [((0i64, -1i64), "trader"), ((-1, 0), "estate"), ((1, 0), "housing")];
    for ((i, j), role) in specials {
        let p = [i as f64 * s * 0.36, 1.5, j as f64 * s * 0.36];
        let hy = (i as f64).hypot(j as f64).max(1e-9);
        let mut fz = [-(i as f64) / hy, -0.0 / hy, -(j as f64) / hy];
        if norm(fz) <= 0.0 {
            fz = [0.0, 0.0, 1.0];
        }
        let bfr = [cross([0.0, 1.0, 0.0], fz), [0.0, 1.0, 0.0], fz];
        let wd = 8.0 * scale + 1.0;
        let top = if role == "housing" {
            citylife::build_housing(city, rng, p, bfr, wd, (wd * 0.75).max(5.5), b)
        } else {
            citylife::build_shop(city, rng, p, bfr, (wd * 0.8).max(6.0), (wd * 0.8).max(6.0), b, role, true).unwrap_or(p)
        };
        let h = (10.0 + 20.0 * rng.random()) * scale;
        tower(city, rng, top, bfr, wd * 0.7, wd * 0.6, h, b);
        b += 1;
    }
    for _ in 0..3 {
        let a = rng.uniform(0.0, 2.0 * std::f64::consts::PI);
        let wander = rng.uniform(1.5, 2.5);
        citylife::add_npc(city, rng, "citizen", [a.cos() * 3.0, 1.5, a.sin() * 3.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0], 0, wander);
    }
    for i in -2i64..3 {
        for j in -2i64..3 {
            if rng.random() < 0.25 || specials.iter().any(|(k, _)| *k == (i, j)) || (i, j) == (0, 0) {
                continue;
            }
            let u = [rng.uniform(-1.5, 1.5), rng.uniform(-1.5, 1.5), rng.uniform(-1.5, 1.5)];
            let p = [i as f64 * s * 0.36 + u[0] * 1.0, 0.0 + u[1] * 0.0, j as f64 * s * 0.36 + u[2] * 1.0];
            let w_ = rng.uniform(4.0, 8.0) * scale;
            let d_ = rng.uniform(4.0, 8.0) * scale;
            let t = 1.0 - (i as f64).hypot(j as f64) / 3.0;
            let h = (8.0 + 40.0 * t * rng.uniform(0.5, 1.0)) * scale;
            tower(city, rng, add(p, [0.0, 1.5, 0.0]), i3, w_, d_, h, b);
            b += 1;
            if rng.random() < 0.5 {
                let fd = [[1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, -1.0]];
                tower(city, rng, sub(p, [0.0, 1.5, 0.0]), fd, w_ * 0.8, d_ * 0.8, h * 0.5, b);
                b += 1;
            }
        }
    }
    for sgn in [-1.0, 1.0] {
        city.add([sgn * (s + 14.0 * scale), 0.0, 0.0], i3, [12.0 * scale, 0.2, 5.0 * scale], [0.12, 0.2, 0.45], None, true, b, "body");
        city.add([sgn * (s + 1.5), 0.0, 0.0], i3, [1.5, 0.6, 0.6], [0.4, 0.4, 0.45], None, true, b, "body");
        b += 1;
    }
    city.finish();
}

pub fn build_outpost(city: &mut City, planet: &Planet, center_dir: V3, rng: &mut Rng) {
    build_surface_city(city, planet, center_dir, rng, 16.0, 0.75, None);
}

// ---------------------------------------------------------------------------
// 街の一覧
// ---------------------------------------------------------------------------

/// 当たり判定の箱（街の番号・中心・軸・半分の大きさ・部品の番号）
pub struct CityBoxes {
    pub city: usize,
    pub c: Vec<V3>,
    pub a: Vec<M3>,
    pub e: Vec<V3>,
    pub idx: Vec<usize>,
}

/// 視線の当たり
#[derive(Clone, Debug)]
pub enum CityHit {
    Part { city: usize, part: usize },
    Npc { city: usize, npc: usize },
}

#[derive(Default)]
pub struct CityManager {
    pub cities: Vec<City>,
    /// 街の id → cities の番号
    pub by_id: HashMap<String, usize>,
    /// 街を作るワールドか（読み込み前は false）
    pub enabled: bool,
    split_key: Option<usize>,
    static_: Vec<usize>,
    dynamic: Vec<usize>,
}

/// 生成のときに使う、ほかの物（settlements・cliffside・undercity に渡す）
pub struct GenCtx<'a> {
    pub planets: &'a [Planet],
    pub spawn: V3,
    pub used_names: &'a mut HashSet<String>,
    /// 大都市圏が大都市を作る所（向き, 半径 m）。町を作らない
    pub mega: &'a [(V3, f64)],
}

impl GenCtx<'_> {
    /// 大都市の中・すぐそばか
    pub fn in_mega(&self, d: V3, r: f64) -> bool {
        self.mega.iter().any(|(q, rr)| dot(*q, d) > ((rr + 370.0) / r).cos())
    }
}

pub const SURFACE_ALT: f64 = 60.0;

impl CityManager {
    /// 街なし（読み込み前・設定で OFF）
    pub fn none() -> CityManager {
        CityManager::default()
    }

    pub fn new(world: &World) -> CityManager {
        let mut m = CityManager { enabled: true, ..Default::default() };
        m.generate(world);
        if let Some(st) = world.settings.get("city_state").and_then(|v| v.as_object()) {
            for c in m.cities.iter_mut() {
                if let Some(d) = st.get(&c.id) {
                    c.load_state(d);
                }
            }
        }
        m.reindex();
        m.dig(world);
        log::info!(target: "cities", "街 {}（地表 {}・軌道 {}）", m.cities.len(), m.cities.iter().filter(|c| c.kind == "surface").count(),
                   m.cities.iter().filter(|c| c.kind != "surface").count());
        m
    }

    /// 惑星 pi の街の、地面のくり抜き（坑道など。惑星ローカル）
    pub fn bores(&self, pi: usize) -> Vec<(V3, V3, f64)> {
        self.cities.iter().filter(|c| c.host == pi && c.kind == "surface").flat_map(|c| c.bores.iter().copied()).collect()
    }

    /// 惑星 pi の鉱山の鉱脈（坑道のまわり。坑道の無い鉱山は立て坑の下。惑星ローカル。X-82）
    fn lodes(&self, pi: usize, center: V3) -> Vec<crate::core::planet::Lode> {
        let mut out = vec![];
        for c in self.cities.iter().filter(|c| c.host == pi && c.kind == "surface" && c.stype == "mine") {
            let ore = super::citylife::mine_ore(c).to_string();
            out.extend(c.bores.iter().map(|b| (b.0, b.1, b.2, ore.clone())));
            if c.bores.is_empty() {
                let a = sub(c.x, center);
                out.push((a, madd(a, unit(a), -25.0), 6.0, ore));
            }
        }
        out
    }

    /// 街のくり抜きを惑星に入れる（大都市圏は、線路のトンネルと合わせて入れ直す）
    fn dig(&self, world: &World) {
        for (pi, pl) in world.planets.iter().enumerate() {
            let v = self.bores(pi);
            *pl.lodes.write().unwrap() = self.lodes(pi, pl.center);
            if !v.is_empty() {
                let col = |f: fn(&(V3, V3, f64)) -> V3| v.iter().map(f).collect::<Vec<V3>>();
                let _ = pl.set_bores(&col(|x| x.0), &col(|x| x.1), &v.iter().map(|x| x.2).collect::<Vec<f64>>());
            }
        }
    }

    pub fn reindex(&mut self) {
        self.by_id = self.cities.iter().enumerate().map(|(k, c)| (c.id.clone(), k)).collect();
        self.split_key = None;
    }

    pub fn get(&self, id: &str) -> Option<&City> {
        self.by_id.get(id).map(|&k| &self.cities[k])
    }
    pub fn get_mut(&mut self, id: &str) -> Option<&mut City> {
        match self.by_id.get(id) {
            Some(&k) => Some(&mut self.cities[k]),
            None => None,
        }
    }

    /// 惑星ごとの種（元の seed のタプル）を "|" でつないだもの
    pub fn seed_key(pl: &Planet) -> String {
        let c0 = pl.center0;
        format!("{}|{}|{}|{}|{}", pl.id, pl.seed, round_i(pl.radius), round_i(c0[0]), round_i(c0[2]))
    }

    fn generate(&mut self, w: &World) {
        let spawn = w.default_spawn();
        let mut used: HashSet<String> = HashSet::new();
        let gs = crate::util::ValExt::f(&w.settings, "gravity_scale", 1.0);
        for (pi, pl) in w.planets.iter().enumerate() {
            if pl.star {
                continue; // 太陽に街は作らない
            }
            let seed = Self::seed_key(pl);
            let mut rng = rng_of(&format!("cities|{seed}"));
            let (mut spacing, rad, n_orbit): (Option<f64>, Option<(f64, f64)>, usize) = if pl.radius >= 3000.0 {
                (Some(520.0), Some((40.0, 70.0)), 3)
            } else if pl.radius >= 1000.0 {
                (Some(300.0), Some((25.0, 40.0)), 1)
            } else {
                (None, None, 0)
            };
            if let Some(sp) = spacing {
                let air = air_pressure(pl) > 0.0;
                let cnt = if air { MAX_SURF } else { MAX_SURF / 4 } as f64;
                spacing = Some(sp.max((4.0 * std::f64::consts::PI * pl.radius * pl.radius / cnt).sqrt()));
            }
            let n_surf = match spacing {
                None => 1,
                Some(sp) => (round_i(4.0 * std::f64::consts::PI * pl.radius * pl.radius / (sp * sp)) as usize).max(2),
            };
            let th0 = rng.uniform(0.0, 2.0 * std::f64::consts::PI);
            let dirs = fib_dirs(n_surf, th0);
            let region = crate::land::region::of(pl);
            // 大都市圏は最初の惑星にだけ大都市を作る
            let mega: Vec<(V3, f64)> = match &region {
                Some(rg) if pi == 0 && w.mega.is_some() => {
                    use crate::land::megalopolis::plan as P;
                    P::choose_sites(pl, &P::Seed::of(pl), &[], Some(rg)).iter().map(|s| (s.d, s.r)).collect()
                }
                _ => vec![],
            };
            let mut taken: HashSet<usize> = HashSet::new();
            if let Some(rg) = &region {
                let mut g = GenCtx { planets: &w.planets, spawn, used_names: &mut used, mega: &mega };
                self.cities.extend(regional_cities(pl, pi, &seed, rg, &mut g, &mut taken));
            }
            let mut placed: Vec<V3> = vec![];
            let sp0 = spacing.unwrap_or(0.0);
            for (si, d0) in dirs.iter().enumerate().take(if region.is_some() { 0 } else { dirs.len() }) {
                let mut srng = rng_of(&format!("city|{seed}|{si}"));
                let r_city = match rad {
                    None => 14.0,
                    Some((a, b)) => srng.uniform(a, b),
                };
                let min_sep = sp0 * 0.62;
                let mut cands = vec![*d0];
                let f = frame(*d0, None);
                for _ in 0..14 {
                    let a = srng.uniform(0.0, 2.0 * std::f64::consts::PI);
                    let off = srng.uniform(0.1, 0.42) * sp0 / pl.radius;
                    let d = madd(*d0, add(scl(f[0], a.cos()), scl(f[2], a.sin())), off);
                    cands.push(unit(d));
                }
                let good: Vec<V3> = cands
                    .into_iter()
                    .filter(|d| {
                        !placed.iter().any(|q| dot(*d, *q).clamp(-1.0, 1.0).acos() * pl.radius < min_sep) && site_ok(pl, *d, spawn, r_city)
                    })
                    .collect();
                let found = if !good.is_empty() && rad.is_some() && pl.has_water() {
                    let wet = water_near(pl, &good, &[r_city + 120.0, r_city + 350.0], 12);
                    let mut best = 0;
                    let mut bs = f64::INFINITY;
                    for (k, d) in good.iter().enumerate() {
                        let s = site_score(pl, *d, r_city, &wet[k]) + srng.uniform(0.0, 8.0);
                        if s < bs {
                            bs = s;
                            best = k;
                        }
                    }
                    Some(good[best])
                } else {
                    good.first().copied()
                };
                let Some(found) = found else { continue };
                placed.push(found);
                let name = name_of(&mut rng, &mut used, rad.is_none());
                let mut c = City::new(&format!("{}{}-t{}", pl.id, pi, si), &name, "surface", pi);
                if rad.is_none() {
                    build_outpost(&mut c, pl, found, &mut srng);
                } else {
                    build_surface_city(&mut c, pl, found, &mut srng, r_city, 1.0, None);
                }
                c.region = region_of(&c, pl);
                c.home = pi;
                self.cities.push(c);
            }
            // 街のほかの集落・崖の町・地下都市
            {
                let mut g = GenCtx { planets: &w.planets, spawn, used_names: &mut used, mega: &mega };
                let s = super::settlements::generate(&self.cities, pl, pi, &seed, &mut g, region.as_deref().map(|r| (r, &taken)));
                self.cities.extend(s);
                let s = super::cliffside::generate(&self.cities, pl, pi, &seed, &mut g);
                self.cities.extend(s);
                let s = super::undercity::generate(pl, pi, &seed, &mut g);
                self.cities.extend(s);
                if let Some(rg) = region.as_deref() {
                    let s = super::stacked::generate(&self.cities, pl, pi, &seed, rg, &mut g);
                    self.cities.extend(s);
                }
            }
            for oi in 0..n_orbit {
                let mut orng = rng_of(&format!("station|{seed}|{oi}"));
                let nm = format!("軌道都市{}", name_of(&mut orng, &mut used, false));
                let mut c = City::new(&format!("{}{}-o{}", pl.id, pi, oi), &nm, "orbit", pi);
                build_station(&mut c, &mut orng, if pl.radius >= 3000.0 { 1.0 } else { 0.6 });
                c.region = "orbit".into();
                let alt = if pl.radius >= 3000.0 { pl.radius * orng.uniform(0.65, 0.9) } else { pl.radius * orng.uniform(0.6, 0.9) };
                let rr = pl.bound + alt;
                let n = unit([orng.standard_normal(), orng.standard_normal(), orng.standard_normal()]);
                let pos_dir = frame(n, None)[0];
                c.x = madd(pl.center, pos_dir, rr);
                let vdir = cross(n, pos_dir);
                c.v = scl(vdir, (pl.gm * gs / rr).sqrt());
                c.r = v3::transpose(&frame(pos_dir, Some(vdir)));
                c.w = scl(n, norm(c.v) / rr);
                c.home = pi;
                self.cities.push(c);
            }
        }
    }

    /// ほかの所で作った街を加える（大都市圏の街など。A-10）。保存されていた状態も戻す。番号を返す
    pub fn add_city(&mut self, mut c: City, settings: &crate::util::Dict) -> usize {
        if let Some(&k) = self.by_id.get(&c.id) {
            return k;
        }
        if let Some(st) = settings.get("city_state").and_then(|s| s.get(&c.id)) {
            if crate::util::val::truthy(st) {
                c.load_state(st);
            }
        }
        self.cities.push(c);
        let k = self.cities.len() - 1;
        self.by_id.insert(self.cities[k].id.clone(), k);
        self.split_key = None;
        k
    }

    /// 読み込んだ時点で構築物と重なっている建物は、最初から無かったことにする。地面と重なる街は作らない
    pub fn clear_overlaps(&mut self, world: &World) {
        let mut n = 0;
        let mut drop: HashSet<String> = HashSet::new();
        for c in world.constructs.values() {
            if c.cells.is_empty() || c.id.starts_with("blk-") {
                continue;
            }
            let p = c.voxel_centers();
            if p.is_empty() {
                continue;
            }
            let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
            for q in &p {
                for a in 0..3 {
                    lo[a] = lo[a].min(q[a]);
                    hi[a] = hi[a].max(q[a]);
                }
            }
            let pf: Vec<f64> = p.iter().flatten().copied().collect();
            for bx in self.boxes_for_p(&world.planets, lo, hi, 1.0) {
                if self.cities[bx.city].is_moving() {
                    continue;
                }
                let cf: Vec<f64> = bx.c.iter().flatten().copied().collect();
                let af: Vec<f64> = bx.a.iter().flat_map(|m| m.iter().flatten().copied().collect::<Vec<_>>()).collect();
                let ef: Vec<f64> = bx.e.iter().flatten().copied().collect();
                let Ok((d, _, k)) = crate::phys::kern_api::box_sdf(&pf, &cf, &af, &ef) else { continue };
                let mut hit_parts: Vec<usize> = (0..d.len()).filter(|&i| d[i] < c.size).map(|i| bx.idx[k[i] as usize]).collect();
                hit_parts.sort();
                hit_parts.dedup();
                let city = &mut self.cities[bx.city];
                if hit_parts.iter().any(|&p| city.bldv[p] < 0) {
                    drop.insert(city.id.clone());
                    continue;
                }
                for part in hit_parts {
                    let b = city.bldv[part] as usize;
                    if city.state()[b] < 2 {
                        city.state_mut()[b] = 2;
                        city.version += 1;
                        n += 1;
                    }
                }
            }
        }
        if n > 0 {
            log::info!(target: "cities", "構築物と重なっていた建物 {n} 棟を取り除きました");
        }
        if !drop.is_empty() {
            self.cities.retain(|c| !drop.contains(&c.id));
            self.reindex();
            log::info!(target: "cities", "構築物と重なるので作らなかった街: {}", drop.len());
        }
    }

    pub fn to_state(&self) -> Val {
        let mut out = crate::util::Dict::new();
        for c in &self.cities {
            let d = c.to_state();
            let has_b = d.get("b").and_then(|b| b.as_object()).map_or(false, |b| !b.is_empty());
            if has_b || d.get("x").is_some() {
                out.insert(c.id.clone(), d);
            }
        }
        Val::Object(out)
    }

    fn split(&mut self, planets: &[Planet]) {
        if self.split_key == Some(self.cities.len()) {
            return;
        }
        self.static_.clear();
        self.dynamic.clear();
        for (k, c) in self.cities.iter().enumerate() {
            let orbiting = planets.get(c.host).map_or(false, |p| p.orbiting());
            if c.kind != "orbit" && !orbiting {
                self.static_.push(k);
            } else {
                self.dynamic.push(k);
            }
        }
        self.split_key = Some(self.cities.len());
    }

    /// p から margin 以内にかかる、残っている街
    pub fn near(&mut self, planets: &[Planet], p: V3, margin: f64) -> Vec<usize> {
        self.split(planets);
        let mut out = vec![];
        for &k in self.static_.iter().chain(self.dynamic.iter()) {
            let c = &self.cities[k];
            if norm(sub(c.x, p)) < c.radius + margin && c.alive() > 0 {
                out.push(k);
            }
        }
        out
    }

    /// いちばん近い（残っていて滅びていない）街
    pub fn nearest(&self, p: V3, cands: Option<&[usize]>) -> (Option<usize>, f64) {
        let all: Vec<usize> = (0..self.cities.len()).collect();
        let list = cands.unwrap_or(&all);
        let (mut best, mut bd) = (None, 1e300);
        for &k in list {
            let c = &self.cities[k];
            if c.alive() == 0 || c.fallen {
                continue;
            }
            let d = norm(sub(c.x, p));
            if d < bd {
                best = Some(k);
                bd = d;
            }
        }
        (best, bd)
    }

    /// 地表近くにいるなら、その惑星
    pub fn surface_planet(&self, world: &World, p: V3) -> Option<usize> {
        let pi = world.nearest_planet(p)?;
        let pl = &world.planets[pi];
        let alt = pl.sdf(&[p])[0];
        if alt < SURFACE_ALT.max(pl.radius * 0.15) {
            Some(pi)
        } else {
            None
        }
    }

    /// 街 c が惑星 pi の地表にあるか
    pub fn on_planet(&self, world: &World, c: &City, pi: usize) -> bool {
        match c.kind.as_str() {
            "orbit" => false,
            "surface" => c.host == pi,
            _ => world.nearest_planet(c.x) == Some(pi),
        }
    }

    /// 目印を出す街：(街, 距離, 地表優先か)
    pub fn marker_target(&self, world: &World, p: V3) -> (Option<usize>, f64, bool) {
        if let Some(pi) = self.surface_planet(world, p) {
            let cands: Vec<usize> = (0..self.cities.len()).filter(|&k| self.on_planet(world, &self.cities[k], pi)).collect();
            let (c, d) = self.nearest(p, Some(&cands));
            if c.is_some() {
                return (c, d, true);
            }
        }
        let (c, d) = self.nearest(p, None);
        (c, d, false)
    }

    /// 視線：(当たり, t, 点, 法線)
    pub fn raycast(&mut self, planets: &[Planet], t_now: f64, o: V3, d: V3, max_t: f64) -> Option<(CityHit, f64, V3)> {
        let mut best: Option<(CityHit, f64, V3)> = None;
        for k in self.near(planets, o, max_t) {
            let wb = self.cities[k].world_boxes();
            if !wb.c.is_empty() {
                if let Some((t, i, n)) = crate::phys::geomq::ray_boxes(o, d, &wb.c, &wb.a, &wb.e, max_t) {
                    if best.as_ref().map_or(true, |b| t < b.1) {
                        best = Some((CityHit::Part { city: k, part: wb.idx[i as usize] }, t, n));
                    }
                }
            }
            let c = &self.cities[k];
            if !c.npcs.is_empty() {
                let live: Vec<usize> = (0..c.npcs.len()).filter(|&n| citylife::npc_alive(c, &c.npcs[n])).collect();
                if !live.is_empty() {
                    let (mut cn, mut an, mut en) = (vec![], vec![], vec![]);
                    for &n in &live {
                        let (bc, ba, be) = citylife::npc_box(c, &c.npcs[n], t_now);
                        cn.push(bc);
                        an.push(ba);
                        en.push(be);
                    }
                    let lim = best.as_ref().map_or(max_t, |b| b.1);
                    if let Some((t, i, n)) = crate::phys::geomq::ray_boxes(o, d, &cn, &an, &en, lim) {
                        best = Some((CityHit::Npc { city: k, npc: live[i as usize] }, t, n));
                    }
                }
            }
        }
        best
    }

    /// AABB (lo, hi) の近くの街の当たり判定用の箱
    pub fn boxes_for_p(&mut self, planets: &[Planet], lo: V3, hi: V3, margin: f64) -> Vec<CityBoxes> {
        let ctr = scl(add(lo, hi), 0.5);
        let ext = norm(sub(hi, lo)) / 2.0;
        let mut out = vec![];
        for k in self.near(planets, ctr, ext + margin) {
            let wb = self.cities[k].world_boxes();
            let mut cb = CityBoxes { city: k, c: vec![], a: vec![], e: vec![], idx: vec![] };
            for i in 0..wb.c.len() {
                let rb = norm(wb.e[i]);
                let c = wb.c[i];
                if (0..3).all(|a| c[a] + rb + margin > lo[a] && c[a] - rb - margin < hi[a]) {
                    cb.c.push(c);
                    cb.a.push(wb.a[i]);
                    cb.e.push(wb.e[i]);
                    cb.idx.push(wb.idx[i]);
                }
            }
            if !cb.c.is_empty() {
                out.push(cb);
            }
        }
        out
    }

    /// 球を建物の外へ押し出す：[(押し出し, 法線, 街の番号)]
    pub fn push_sphere(&mut self, planets: &[Planet], center: V3, r: f64) -> Vec<(V3, V3, usize)> {
        let mut out = vec![];
        for bx in self.boxes_for_p(planets, sub(center, [r; 3]), add(center, [r; 3]), 1.0) {
            let cf: Vec<f64> = bx.c.iter().flatten().copied().collect();
            let af: Vec<f64> = bx.a.iter().flat_map(|m| m.iter().flatten().copied().collect::<Vec<_>>()).collect();
            let ef: Vec<f64> = bx.e.iter().flatten().copied().collect();
            if let Ok((d, n, _)) = crate::phys::kern_api::box_sdf(&center, &cf, &af, &ef) {
                if d[0] < r {
                    out.push((scl(n[0], r - d[0]), n[0], bx.city));
                }
            }
        }
        out
    }

    /// 軌道上の街の運動。anchored_mass：街 id → くっついた構築物の質量の合計
    pub fn step(&mut self, world: &mut World, dt: f64, anchored_mass: &HashMap<String, f64>) {
        self.split(&world.planets);
        let dynamic = self.dynamic.clone();
        for k in dynamic {
            let host = self.cities[k].host;
            let (orbiting, hc, soi) = match world.planets.get(host) {
                Some(p) => (p.orbiting(), p.center, p.soi),
                None => (false, [0.0; 3], 0.0),
            };
            let c = &mut self.cities[k];
            if orbiting {
                if let Some(prev) = c.hc {
                    if c.kind == "surface" || norm(sub(c.x, hc)) < soi {
                        c.x = add(c.x, sub(hc, prev));
                    }
                }
                c.hc = Some(hc);
            }
            if c.kind != "orbit" {
                c.force = [0.0; 3];
                c.torque = [0.0; 3];
                c.impulse = [0.0; 3];
                c.ang_impulse = [0.0; 3];
                continue;
            }
            let m = c.mass + anchored_mass.get(&c.id).copied().unwrap_or(0.0);
            let rir = v3::mm(&v3::mm(&c.r, &c.inertia), &v3::transpose(&c.r));
            let iinv = v3::inv(&rir).unwrap_or(v3::eye());
            let g = world.gravity(c.x);
            c.v = add(add(c.v, scl(c.impulse, 1.0 / m)), scl(add(g, scl(c.force, 1.0 / m)), dt));
            c.w = add(c.w, v3::mv(&iinv, add(c.ang_impulse, scl(c.torque, dt))));
            c.x = add(c.x, scl(c.v, dt));
            let wn = norm(c.w);
            if wn > 1e-12 {
                c.r = v3::mm(&rot(c.w, wn * dt), &c.r);
                c.r = orthonormalize(&c.r);
            }
            c.force = [0.0; 3];
            c.torque = [0.0; 3];
            c.impulse = [0.0; 3];
            c.ang_impulse = [0.0; 3];
            self.ground_hit(world, k);
        }
    }

    /// ステーションが地面に落ちた：ぶつかった建物が壊れ、止まったら墜落した街になる
    fn ground_hit(&mut self, world: &mut World, k: usize) {
        for pi in 0..world.planets.len() {
            let pl = &world.planets[pi];
            let c = &mut self.cities[k];
            let dist = norm(sub(c.x, pl.center));
            if dist > pl.bound + c.radius {
                continue;
            }
            let rg = ground(pl, &[scl(sub(c.x, pl.center), 1.0 / dist.max(1e-9))]).0[0];
            if dist - c.radius > rg + pl.amp.max(50.0) {
                continue;
            }
            let wb = c.world_boxes();
            let mut pts = vec![];
            let mut own = vec![];
            for sx in [-1.0, 1.0] {
                for sy in [-1.0, 1.0] {
                    for sz in [-1.0, 1.0] {
                        for b in 0..wb.c.len() {
                            let e = wb.e[b];
                            let a = wb.a[b];
                            let mut p = wb.c[b];
                            p = madd(p, a[0], e[0] * sx);
                            p = madd(p, a[1], e[1] * sy);
                            p = madd(p, a[2], e[2] * sz);
                            pts.push(p);
                            own.push(wb.idx[b]);
                        }
                    }
                }
            }
            let (d, n) = pl.sdf_grad(&pts, 0.05);
            if !d.iter().any(|x| *x < 0.0) {
                continue;
            }
            let mut kk = 0;
            for i in 1..d.len() {
                if d[i] < d[kk] {
                    kk = i;
                }
            }
            let nrm = n[kk];
            let vn = dot(c.v, nrm);
            let speed = (-vn).max(0.5 * norm(c.v));
            let mut parts: Vec<usize> = (0..d.len()).filter(|&i| d[i] < 0.0).map(|i| own[i]).collect();
            parts.sort();
            parts.dedup();
            for part in parts {
                c.hit(part, speed + 3.0);
            }
            c.x = madd(c.x, nrm, -d[kk]);
            if vn < 0.0 {
                c.v = madd(c.v, nrm, -vn);
            }
            c.v = scl(c.v, 0.85);
            c.w = scl(c.w, 0.85);
            if norm(c.v) < 0.5 {
                c.kind = "wreck".into();
                c.v = [0.0; 3];
                c.w = [0.0; 3];
                let msg = format!("{} が {} に墜落しました", c.name, pl.name);
                self.split_key = None;
                world.message(&msg);
            }
        }
    }
}

/// 回転行列を直交に戻す
pub fn orthonormalize(r: &M3) -> M3 {
    let m = nalgebra::Matrix3::new(r[0][0], r[0][1], r[0][2], r[1][0], r[1][1], r[1][2], r[2][0], r[2][1], r[2][2]);
    let svd = m.svd(true, true);
    let (Some(u), Some(vt)) = (svd.u, svd.v_t) else { return *r };
    let q = u * vt;
    [[q[(0, 0)], q[(0, 1)], q[(0, 2)]], [q[(1, 0)], q[(1, 1)], q[(1, 2)]], [q[(2, 0)], q[(2, 1)], q[(2, 2)]]]
}

/// 街の名前（元の CityManager._name）
pub fn name_of(rng: &mut Rng, used: &mut HashSet<String>, outpost: bool) -> String {
    let mut n = String::new();
    for _ in 0..50 {
        n = String::new();
        if rng.random() < 0.6 {
            n += PRE[rng.integers(0, 5) as usize];
            n += "・";
        }
        n += SYL[rng.integers(0, 20) as usize];
        if outpost {
            n += "前哨基地";
        } else if rng.random() < 0.4 {
            n += &format!("{}区", rng.integers(2, 99));
        }
        if !used.contains(&n) {
            used.insert(n.clone());
            return n;
        }
    }
    n
}

/// 名前の最後の部分から数字と「区」を除いた物（集落・崖の町・地下都市の名前の元）
pub fn base_name(n: &str) -> String {
    let last = n.rsplit('・').next().unwrap_or(n);
    last.trim_end_matches(|c: char| c.is_ascii_digit() || c == '区').to_string()
}

/// 地域：辺境（月・小惑星）／海辺（桟橋がある）／火山／平地
pub fn region_of(c: &City, pl: &Planet) -> String {
    if pl.radius < 3000.0 || air_pressure(pl) <= 0.0 {
        return "frontier".into();
    }
    if c.cells.iter().any(|x| x.2) {
        return "coast".into();
    }
    let h = norm(sub(c.x, pl.center)) - pl.radius;
    let tops: Vec<f64> = if c.cells.is_empty() { vec![0.0] } else { c.cells.iter().map(|x| x.1).collect() };
    let relief = fmax(&tops) - fmin(&tops);
    let up = unit(sub(c.x, pl.center));
    if pl.resource_at(madd(c.x, up, 0.1)) == "sulfur" || h > (pl.amp * 0.3).max(3.0) || relief > 8.0 {
        return "volcano".into();
    }
    "plain".into()
}

/// 地域の計画の、町の id に書いてある集落の番号（「…-t12」「…-s12」）
pub fn hamlet_of(id: &str) -> Option<usize> {
    let tail = id.rsplit('-').next()?;
    tail.strip_prefix('t').or_else(|| tail.strip_prefix('s'))?.parse().ok()
}

/// 中心と、まわり 150 m・300 m の輪の 8 方向（場所を細かく選び直す候補）と、中心からの距離
pub fn spots(d: V3, r: f64) -> Vec<(V3, f64)> {
    let f = frame(d, None);
    let mut out = vec![(d, 0.0)];
    for rr in [150.0, 300.0] {
        for a in ring_angles(8) {
            out.push((unit(madd(d, add(scl(f[0], a.cos()), scl(f[2], a.sin())), rr / r)), rr));
        }
    }
    out
}

/// 地域の計画の街の数
pub const REGION_CITIES: usize = 34;
/// 街どうしの間（集落どうしの間の何倍か）
pub const CITY_SEP: f64 = 1.5;

/// よく育った集落を街にする（大きい順。大きい集落ほど大きな街）。街にした集落と、大都市にのみ込まれた集落を taken に入れる
fn regional_cities(pl: &Planet, pi: usize, seed: &str, rg: &crate::land::region::Region, g: &mut GenCtx, taken: &mut HashSet<usize>) -> Vec<City> {
    let mut out = vec![];
    for (k, h) in rg.hamlets.iter().enumerate() {
        if g.in_mega(h.d, pl.radius) {
            taken.insert(k);
        }
    }
    let order = rg.ranked();
    let top = order.first().map_or(1.0, |&k| rg.hamlets[k].size);
    for k in order {
        if out.len() >= REGION_CITIES {
            break;
        }
        if taken.contains(&k) {
            continue;
        }
        let h = &rg.hamlets[k];
        // 街は、まわりの村の中心になる所（すぐそばにもっと大きい街があれば、村のまま）
        if out.iter().any(|c: &City| dot(unit(sub(c.x, pl.center)), h.d) > (CITY_SEP * rg.sep(k) / pl.radius).cos()) {
            continue;
        }
        let mut srng = rng_of(&format!("city|{seed}|{k}"));
        let r_city = 40.0 + 30.0 * (h.size / top).sqrt();
        let good: Vec<(V3, f64)> = spots(h.d, pl.radius).into_iter().filter(|(d, _)| !g.in_mega(*d, pl.radius) && site_ok(pl, *d, g.spawn, r_city)).collect();
        let ds: Vec<V3> = good.iter().map(|x| x.0).collect();
        let wet = water_near(pl, &ds, &[r_city + 120.0, r_city + 350.0], 12);
        let Some((_, d)) = good.iter().enumerate().map(|(i, (d, off))| (site_score(pl, *d, r_city, &wet[i]) + 0.05 * off, *d))
            .min_by(|a, b| a.0.total_cmp(&b.0)) else { continue };
        taken.insert(k);
        // 名前の終わりは、できた理由から（〇〇橋・〇〇宿・〇〇浦・〇〇口）
        let o = crate::land::region::chronicle::Origin::of(h);
        let first = name_of(&mut srng, g.used_names, false);
        let mut name = first.trim_end_matches(|c: char| c.is_ascii_digit() || c == '区').to_string() + crate::land::region::chronicle::suffix(o);
        while g.used_names.contains(&name) {
            name += &srng.integers(2, 99).to_string();
        }
        g.used_names.insert(name.clone());
        let mut c = City::new(&format!("{}{}-t{}", pl.id, pi, k), &name, "surface", pi);
        c.origin = Some(o);
        build_surface_city(&mut c, pl, d, &mut srng, r_city, 1.0, h.along);
        c.region = region_of(&c, pl);
        c.home = pi;
        out.push(c);
    }
    out
}

/// 街を作れる場所か（元の CityManager._site_ok）
pub fn site_ok(pl: &Planet, d: V3, spawn: V3, radius: f64) -> bool {
    let up_s = sub(spawn, pl.center);
    if norm(up_s) < pl.radius * 3.0 {
        let ang = dot(d, unit(up_s)).clamp(-1.0, 1.0).acos() * pl.radius;
        if ang < radius + 140.0 {
            return false;
        }
    }
    let f = frame(d, None);
    let mut pts = vec![d];
    for (rr, nn) in [(0.45, 8), (0.9, 12)] {
        for a in ring_angles(nn) {
            pts.push(madd(d, add(scl(f[0], a.cos()), scl(f[2], a.sin())), radius * rr / pl.radius));
        }
    }
    let pts: Vec<V3> = pts.into_iter().map(unit).collect();
    let (r, wr) = ground(pl, &pts);
    let hw = pl.has_water();
    let land: Vec<bool> = (0..r.len()).map(|i| if hw { r[i] > wr[i] } else { true }).collect();
    let nland = land.iter().filter(|x| **x).count();
    if (nland as f64) / (land.len() as f64) < 0.45 {
        return false;
    }
    if hw {
        let mx = (0..r.len()).filter(|&i| !land[i]).map(|i| wr[i] - r[i]).fold(0.0, f64::max);
        if mx > PIER_DEPTH * 1.5 {
            return false;
        }
    }
    let rl: Vec<f64> = (0..r.len()).filter(|&i| land[i]).map(|i| r[i]).collect();
    let steep_ok = if nland < land.len() { 1.05 } else { 0.75 };
    if fmax(&rl) - fmin(&rl) > 18f64.max(radius * steep_ok) {
        return false;
    }
    true
}
