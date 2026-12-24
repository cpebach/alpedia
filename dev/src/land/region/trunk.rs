//! 幹線道路（docs/都市と交通の生成アルゴリズム.md の 5.4）：大きい町の縁を回るバイパスと、大都市どうしを結ぶ高速道路。

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

use crate::core::planet::Planet;
use crate::land::megalopolis::np::{self, norm, scl, sub};
use crate::land::megalopolis::plan as P;
use crate::land::megalopolis::transit;
use crate::util::v3::V3;

use super::cross::{Rails, OVER};
use super::road::{self, Bridge, Road, CLEAR, STEP};
use super::Region;

/// バイパスと高速道路の半分の幅（m）
pub const BYPASS_HALF: f64 = 5.0;
pub const HIGHWAY_HALF: f64 = 6.5;
/// 高速道路の勾配の上限
pub const GRADE: f64 = 0.05;
/// 高速道路が下の道をまたぐ高さ（m）
pub const OVER_ROAD: f64 = 5.5;
/// 高速道路の端（ふつうの道とつながる所）から、またがずに同じ高さで交わってよい長さ（m）
pub const RAMP_END: f64 = 150.0;
/// 高速道路が続けて渡れる水の長さ（m）
const SEA_MAX: f64 = 900.0;
/// 路面が地面からこれより高い所を高架にする（m）。低い所は地面を塗る
pub const DECK: f64 = 0.15;
/// 橋脚の間（区切りの数）
const PIER: usize = 4;
/// 高架 1 つの区切りの数
const SPAN: usize = 12;

/// 町を避ける円
pub type Avoid = (V3, f64);

fn far(a: V3, b: V3, r: f64) -> f64 {
    norm(sub(a, b)) * r
}

/// 円 (c, s.r) のまわりを、ends の 2 点の間で回る道。ends：旧道が街の縁を出る点。roads：外の街道（つなぐ相手）
pub fn bypass(pl: &Planet, rails: &Rails, site: &P::Site, ends: &[V3], roads: &[Road], avoid: &[Avoid], flow: f64) -> Option<Road> {
    let r = pl.radius;
    let tau = std::f64::consts::TAU;
    let polar = |q: V3| {
        let k = r / np::dot(q, site.d);
        let (x, z) = (k * np::dot(q, site.f[0]), k * np::dot(q, site.f[2]));
        (z.atan2(x), x.hypot(z))
    };
    let at = |a: f64, s: f64| P::along(site.d, &site.f, a.cos() * s, a.sin() * s, r);
    // 縁の外の街道の、街から少し離れた点。無ければ旧道の端
    let mut near: Vec<(f64, f64, V3)> = ends.iter().map(|e| {
        let a = polar(*e).0;
        roads.iter().filter(|x| x.id.starts_with('R')).flat_map(|x| &x.d)
            .map(|q| (polar(*q), *q)).filter(|(p, q)| np::dot(*q, site.d) > 0.0 && (site.r + 45.0..site.r + 260.0).contains(&p.1) && (p.1 * wrap(p.0 - a)).abs() < 220.0)
            .min_by(|x, y| x.0 .1.total_cmp(&y.0 .1)).map_or_else(|| { let p = polar(*e); (p.0, p.1, *e) }, |(p, q)| (p.0, p.1, q))
    }).collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    near.dedup_by(|a, b| (a.0 - b.0).abs() < 0.15);
    // いちばん離れた 2 つ
    let mut pair: Option<(f64, usize, usize)> = None;
    for i in 0..near.len() {
        for j in i + 1..near.len() {
            let w = wrap(near[i].0 - near[j].0).abs();
            if pair.map_or(true, |p| w > p.0) {
                pair = Some((w, i, j));
            }
        }
    }
    let (_, i, j) = pair.filter(|p| p.0 > 0.8)?;
    let (a, b) = (near[i], near[j]);
    let mut best: Option<(f64, Road)> = None;
    for dir in [1.0, -1.0] {
        let sweep = (dir * (b.0 - a.0)).rem_euclid(tau);
        const K: usize = 14;
        let n = (sweep * (site.r + 100.0) / 30.0).ceil().max(4.0) as usize;
        let rad = |k: usize| site.r + 40.0 + 20.0 * k as f64;
        let pts: Vec<V3> = (0..=n).flat_map(|i| (0..K).map(move |k| (i, k))).map(|(i, k)| at(a.0 + dir * sweep * i as f64 / n as f64, rad(k))).collect();
        let (g, w) = P::ground(pl, &pts);
        let cost: Vec<f64> = (0..pts.len()).map(|i| {
            let near = rails.near_cost(pts[i], &rails.around(pts[i]));
            near + if w[i] > g[i] { 500.0 } else { 0.0 } + avoid.iter().filter(|x| far(x.0, pts[i], r) < x.1 + 20.0).count() as f64 * 6000.0
        }).collect();
        let mut c = vec![f64::INFINITY; pts.len()];
        let mut from = vec![0usize; pts.len()];
        let start = |p: (f64, f64, V3), k: usize| (p.1 - rad(k)).abs();
        for k in 0..K {
            c[k] = 2.0 * start(a, k) + cost[k];
        }
        for i in 1..=n {
            for k in 0..K {
                for q in k.saturating_sub(1)..=(k + 1).min(K - 1) {
                    let (u, v) = ((i - 1) * K + q, i * K + k);
                    let l = far(pts[u], pts[v], r).max(1.0);
                    let x = c[u] + l * (1.0 + ((g[u] - g[v]).abs() / l / 0.06).powi(2)) + cost[v] + rails.pass_cost(pts[u], pts[v], &rails.around(pts[u]));
                    if x < c[v] {
                        c[v] = x;
                        from[v] = u;
                    }
                }
            }
        }
        let mut v = (0..K).map(|k| (c[n * K + k] + 2.0 * start(b, k), n * K + k)).min_by(|x, y| x.0.total_cmp(&y.0)).unwrap().1;
        let total = c[v];
        let mut path = vec![b.2];
        while v >= K {
            path.push(pts[v]);
            v = from[v];
        }
        path.push(a.2);
        path.reverse();
        let d = transit::smooth_path(&path, r, STEP, 3);
        let x = road::finish(pl, rails, format!("B{}", site.id), d, BYPASS_HALF, flow);
        // 渡れない水があれば、その向きは使わない
        let whole = (0..x.d.len()).all(|i| x.dry[i] || x.bridges.iter().any(|b| b.from <= i && i <= b.to));
        if whole && best.as_ref().map_or(true, |b| total < b.0) {
            best = Some((total, x));
        }
    }
    best.map(|b| b.1)
}

fn wrap(a: f64) -> f64 {
    let t = std::f64::consts::TAU;
    (a + t / 2.0).rem_euclid(t) - t / 2.0
}

/// 高速道路の端の候補：街の外の道（バイパス・街道）の、線路から離れた乾いた点
fn gates(pl: &Planet, site: &P::Site, roads: &[Road], lines: &[transit::Line], avoid: &[Avoid]) -> Vec<V3> {
    let r = pl.radius;
    let own = format!("B{}", site.id);
    let by: Vec<&Road> = roads.iter().filter(|x| x.id == own).collect();
    let src: Vec<&Road> = if by.is_empty() { roads.iter().filter(|x| x.id.starts_with('R')).collect() } else { by };
    let all: Vec<V3> = src.iter().flat_map(|x| (4..x.d.len().saturating_sub(4)).step_by(6).filter(|&i| x.dry[i]).map(|i| x.d[i])).filter(|q| {
        let l = far(*q, site.d, r);
        l > site.r + 30.0 && l < site.r + 1200.0
    }).collect();
    all.into_iter().filter(|q| {
        avoid.iter().all(|x| far(x.0, *q, r) > x.1 + 120.0) && lines.iter().all(|l| l.u.iter().step_by(4).all(|u| far(*u, *q, r) > 190.0))
    }).collect()
}

/// 高速道路：大都市・工業地帯を、短い順に木の形で結ぶ
pub fn highways(pl: &Planet, rg: &Region, sites: &[P::Site], roads: &[Road], access: &[transit::Access], lines: &[transit::Line], avoid: &[Avoid]) -> Vec<(Road, usize, usize)> {
    let r = pl.radius;
    let rails = Rails::new(lines, r);
    let open: Vec<Vec<V3>> = sites.iter().map(|s| gates(pl, s, roads, lines, avoid)).collect();
    let mut pairs: Vec<(f64, usize, usize)> = vec![];
    for i in 0..sites.len() {
        for j in i + 1..sites.len() {
            pairs.push((far(sites[i].d, sites[j].d, r), i, j));
        }
    }
    pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
    // 下の道の点を場所から探す
    let key = |q: V3| q.map(|x| (x * r / 30.0).floor() as i32);
    let mut under: HashMap<[i32; 3], Vec<V3>> = HashMap::new();
    for q in roads.iter().flat_map(|x| x.d.iter().copied()).chain(access.iter().flat_map(|x| np::units(&x.p))) {
        under.entry(key(q)).or_default().push(q);
    }
    let mut group: Vec<usize> = (0..sites.len()).collect();
    let mut out: Vec<(Road, usize, usize)> = vec![];
    for (_, i, j) in pairs {
        if group[i] == group[j] {
            continue;
        }
        let pick = |v: &[V3], to: V3| v.iter().copied().min_by(|a, b| far(*a, to, r).total_cmp(&far(*b, to, r)));
        let (Some(a), Some(b)) = (pick(&open[i], sites[j].d), pick(&open[j], sites[i].d)) else { continue };
        let Some(path) = route(rg, pl, sites, (i, a), (j, b), avoid) else { continue };
        let fine = road::refine(pl, &path, r, &rails);
        let d = transit::smooth_path(&fine, r, STEP, 14);
        let Some(x) = raise(pl, &rails, &under, &key, format!("H{}", out.len()), d) else { continue };
        let (gi, gj) = (group[i], group[j]);
        for g in group.iter_mut().filter(|g| **g == gj) {
            *g = gi;
        }
        out.push((x, i, j));
    }
    out
}

/// 格子の上の、坂がゆるく、町・大都市を避ける道
fn route(rg: &Region, pl: &Planet, sites: &[P::Site], a: (usize, V3), b: (usize, V3), avoid: &[Avoid]) -> Option<Vec<V3>> {
    let f = &rg.field;
    let r = pl.radius;
    let land: Vec<bool> = f.grid.water.iter().map(|w| !w).collect();
    let (s, t) = (f.grid.nearest(a.1, Some(&land)), f.grid.nearest(b.1, Some(&land)));
    let busy: Vec<bool> = f.grid.d.iter().map(|q| {
        avoid.iter().any(|x| far(x.0, *q, r) < x.1 + 260.0) || sites.iter().any(|x| far(x.d, *q, r) < x.r + 150.0)
    }).collect();
    let mut cost = vec![f64::INFINITY; f.grid.d.len()];
    let mut from = vec![usize::MAX; cost.len()];
    let mut heap = BinaryHeap::new();
    cost[s] = 0.0;
    heap.push(Reverse((0u64, s)));
    while let Some(Reverse((c, i))) = heap.pop() {
        if i == t {
            break;
        }
        if f64::from_bits(c) > cost[i] {
            continue;
        }
        for &(j, e) in &f.adj[i] {
            let (j, e) = (j as usize, e as usize);
            if f.grid.water[j] {
                continue;
            }
            let sl = (f.grid.h[i] - f.grid.h[j]).abs() / f.len[e];
            let k = if f.landmark[j] { 8.0 } else if busy[j] { 6.0 } else { 1.0 };
            let x = cost[i] + (f.len[e] * (1.0 + (sl / GRADE).powi(2)) + 3.0 * f.rough[e]) * k + if f.cross[e] { 300.0 } else { 0.0 } + if f.inlet[e] { 5000.0 } else { 0.0 };
            if x < cost[j] {
                cost[j] = x;
                from[j] = i;
                heap.push(Reverse((x.to_bits(), j)));
            }
        }
    }
    if !cost[t].is_finite() {
        return None;
    }
    let mut v = vec![b.1];
    let mut i = t;
    while i != usize::MAX {
        v.push(f.grid.d[i]);
        i = from[i];
    }
    v.push(a.1);
    v.reverse();
    v.dedup_by(|x, y| far(*x, *y, r) < 60.0);
    if v.len() < 2 {
        return None;
    }
    let n = v.len();
    v[n - 1] = b.1;
    Some(v)
}

/// 坂を GRADE までにそろえ、線路・道・水をまたぐ。地面より高い所は高架
fn raise(pl: &Planet, rails: &Rails, under: &HashMap<[i32; 3], Vec<V3>>, key: &dyn Fn(V3) -> [i32; 3], id: String, d: Vec<V3>) -> Option<Road> {
    let r = pl.radius;
    let n = d.len();
    let (g, w) = P::ground(pl, &d);
    let s = np::cumarc(&d, r);
    let total = s[n - 1];
    if total < 600.0 {
        return None;
    }
    let wet: Vec<bool> = (0..n).map(|i| w[i] > g[i] + 0.05).collect();
    let mut run = 0.0;
    for i in 1..n {
        run = if wet[i] { run + s[i] - s[i - 1] } else { 0.0 };
        if run > SEA_MAX {
            return None;
        }
    }
    let end = |i: usize| s[i].min(total - s[i]);
    let mut low: Vec<f64> = (0..n).map(|i| if wet[i] { w[i] + CLEAR + 1.0 } else { g[i] }).collect();
    let mut open = vec![false; n]; // 橋脚を立てない所
    // 下の道
    for i in 0..n {
        let k = key(d[i]);
        let mut m = f64::INFINITY;
        for x in -1..=1 {
            for y in -1..=1 {
                for z in -1..=1 {
                    for q in under.get(&[k[0] + x, k[1] + y, k[2] + z]).into_iter().flatten() {
                        m = m.min(far(*q, d[i], r));
                    }
                }
            }
        }
        if m < 14.0 && end(i) > RAMP_END {
            low[i] = low[i].max(g[i] + OVER_ROAD);
            open[i] = true;
        }
    }
    // 線路
    for h in rails.hits(&d) {
        let ln = &rails.lines[h.line];
        let top = norm(np::lerp(ln.p[h.j], ln.p[h.j + 1], 0.5));
        let c = s[h.i];
        let e = (if ln.single { 5.0 } else { 8.0 }) / h.sin.max(0.25) + STEP;
        if rails.clear(h.line, h.j) && (ln.kinds[h.j] == transit::TUNNEL || low[h.i] + OVER_ROAD < top - 1.0) {
            continue; // 地面の下の線路の上・高い高架の下
        }
        for i in 0..n {
            if (s[i] - c).abs() < e {
                low[i] = low[i].max(top + OVER);
                open[i] = true;
            }
        }
    }
    // 坂：端の近くだけは少し急でもよい
    let slope = |i: usize| if end(i) < RAMP_END { 1.6 * GRADE } else { GRADE };
    let lift = |h: &mut Vec<f64>| {
        for i in 1..n {
            h[i] = h[i].max(h[i - 1] - slope(i) * (s[i] - s[i - 1]));
        }
        for i in (0..n - 1).rev() {
            h[i] = h[i].max(h[i + 1] - slope(i) * (s[i + 1] - s[i]));
        }
    };
    let mut h = low.clone();
    lift(&mut h);
    // 折れ目をならす（下げはしない）
    let soft: Vec<f64> = (0..n).map(|i| {
        let (a, b) = (i.saturating_sub(4), (i + 4).min(n - 1));
        let k = (i - a).min(b - i);
        h[i - k..=i + k].iter().sum::<f64>() / (2 * k + 1) as f64
    }).collect();
    h = soft.iter().zip(&low).map(|(a, b)| a.max(*b)).collect();
    lift(&mut h);
    // 端が地面から離れるなら、つなげない
    if h[0] > g[0] + 0.6 || h[n - 1] > g[n - 1] + 0.6 || h.iter().zip(&g).any(|(h, g)| h - g > 90.0) {
        return None;
    }
    (h[0], h[n - 1]) = (g[0], g[n - 1]);
    let mut dry = vec![true; n];
    let mut out = vec![];
    let up: Vec<bool> = (0..n).map(|i| h[i] - g[i] > DECK || wet[i]).collect();
    let mut i = 0;
    while i < n {
        if !up[i] {
            i += 1;
            continue;
        }
        let a = i.saturating_sub(1);
        while i < n && up[i] {
            dry[i] = false;
            i += 1;
        }
        let b = i.min(n - 1);
        let mut q = a;
        while q < b {
            let e = if b - q <= SPAN + 3 { b } else { q + SPAN };
            let p = (q..=e).map(|k| scl(d[k], if up[k] { h[k] } else { g[k] })).collect();
            let drop = (q..=e).map(|k| if k % PIER == 0 && !open[k] { (h[k] - g[k]).max(0.0) } else { 0.0 }).collect();
            out.push(Bridge { p, drop, from: q, to: e });
            q = e;
        }
    }
    Some(Road { id, d, half: HIGHWAY_HALF, flow: 1.0, bridges: out, dry, cross: vec![] })
}

/// 高速道路の、点ごとの路面の高さ（中心から m）
pub fn deck(pl: &Planet, x: &Road) -> Vec<f64> {
    let (g, _) = P::ground(pl, &x.d);
    let mut h = g;
    for b in &x.bridges {
        for (k, p) in b.p.iter().enumerate() {
            h[b.from + k] = norm(*p);
        }
    }
    h
}

/// まわりに円 avoid がある所を通る点の数
pub fn touches(x: &Road, avoid: &[Avoid], r: f64) -> usize {
    x.d.iter().filter(|q| avoid.iter().any(|a| far(a.0, **q, r) < a.1)).count()
}
