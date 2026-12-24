//! 街道の形：格子の上の道を、まわりの地面に合わせて細かく引き直し、水を渡る所を橋にする。

use std::collections::{HashMap, HashSet};

use rayon::prelude::*;

use crate::core::planet::Planet;
use crate::land::megalopolis::np::{dot, lerp, norm, scl, sub, unit};
use crate::land::megalopolis::plan as P;
use crate::land::megalopolis::transit;
use crate::util::v3::V3;

use super::cross::{Crossing, Rails};
use super::history::{pruned, shift, side_of, Region};

/// 引き直すときの、道に沿った間隔と、横の間隔（m）・片側の列の数
const ROW: f64 = 50.0;
const COL: f64 = 45.0;
const COLS: i64 = 6;
/// 1 つ進む間に横へ動ける列の数
const SHIFT: i64 = 2;
const SLOPE: f64 = 0.08;
/// 川の線をまたぐ費用・水の中の点の費用（m）
const CROSS: f64 = 250.0;
const WET: f64 = 600.0;
/// 道の点の間隔（m）
pub const STEP: f64 = 10.0;
/// 橋の長さの上限（m）。これより長い水の上には道を作らない
pub const BRIDGE_MAX: f64 = 620.0;
/// 橋の床が水面よりこれだけ高い（m）
pub const CLEAR: f64 = 1.2;
/// 道の半分の幅（m）：大きい街道・ふつうの街道
pub const HALF: (f64, f64) = (4.0, 2.5);
/// 大きい街道にする通る量
pub const MAIN_FLOW: f64 = 0.25;

/// 橋の床の区切りの長さの目安（m）と、岸から床へ上がる坂
pub const PIECE: f64 = 12.0;
pub const RAMP: f64 = 0.12;

/// 橋：床の上面の点の並び（惑星ローカル。岸から岸へまっすぐ）と、点ごとの床から地面（川底）までの高さ、道の点の番号の範囲
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Bridge {
    pub p: Vec<V3>,
    pub drop: Vec<f64>,
    pub from: usize,
    pub to: usize,
}

fn bridge(pl: &Planet, a: (V3, f64), b: (V3, f64), top: f64, from: usize, to: usize) -> Bridge {
    let len = norm(sub(scl(a.0, a.1), scl(b.0, b.1)));
    let n = (len / PIECE).ceil().max(2.0) as usize;
    let d: Vec<V3> = (0..=n).map(|k| unit(lerp(a.0, b.0, k as f64 / n as f64))).collect();
    let (g, w) = P::ground(pl, &d);
    let h: Vec<f64> = (0..=n).map(|k| {
        let t = k as f64 / n as f64;
        let line = a.1 + (b.1 - a.1) * t;
        let h = line.max(top.min(a.1 + RAMP * len * t).min(b.1 + RAMP * len * (1.0 - t)));
        // 岸のすぐ先が水の所は、坂が急になっても床を水の上に出す
        if w[k] > g[k] + 0.1 { h.max(w[k] + 0.5 * CLEAR) } else { h }
    }).collect();
    Bridge { p: (0..=n).map(|k| scl(d[k], h[k])).collect(), drop: (0..=n).map(|k| h[k] - g[k]).collect(), from, to }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Road {
    pub id: String,
    /// 地面に沿った向きの並び
    pub d: Vec<V3>,
    pub half: f64,
    pub flow: f64,
    pub bridges: Vec<Bridge>,
    /// 点ごとに、塗れる（水の上でない・橋でない）
    pub dry: Vec<bool>,
    /// 踏切
    pub cross: Vec<Crossing>,
}

/// 大都市の円（cut の番号）の中を通る街道
#[derive(Clone, Debug)]
pub struct Inner {
    pub cut: usize,
    pub d: Vec<V3>,
    pub flow: f64,
}

/// 細かく引き直す：道に沿った横の列のどこを通るかを、端から順に決める（動的計画法）。両端は真ん中の列
pub(super) fn refine(pl: &Planet, path: &[V3], r: f64, rails: &Rails) -> Vec<V3> {
    let mid = transit::smooth_path(path, r, ROW, 6);
    let n = mid.len();
    if n < 4 {
        return mid;
    }
    let w = (2 * COLS + 1) as usize;
    let mut pts = Vec::with_capacity(n * w);
    for i in 0..n {
        let t = unit(sub(mid[(i + 1).min(n - 1)], mid[i.saturating_sub(1)]));
        let s = side_of(mid[i], t);
        for c in -COLS..=COLS {
            pts.push(shift(mid[i], s, c as f64 * COL, t, 0.0, r));
        }
    }
    let (g, wl) = P::ground(pl, &pts);
    let rv = pl.shape().river_side(&pts);
    let mut cost = vec![f64::INFINITY; n * w];
    let mut prev = vec![0usize; n * w];
    // 線路のそばでは、線路に重ならず、駅を避けて、直角に近く渡る
    let by: Vec<f64> = pts.iter().map(|q| rails.near_cost(*q, &rails.around(*q))).collect();
    let reach = (COLS as f64 * COL + ROW) / r;
    let segs: Vec<Vec<(u32, u32)>> = (0..n).map(|i| {
        let mut v: Vec<(u32, u32)> = (0..w).step_by(2).flat_map(|c| rails.around(pts[i * w + c])).collect();
        v.sort_unstable();
        v.dedup();
        v.retain(|x| norm(sub(rails.lines[x.0 as usize].u[x.1 as usize], mid[i])) < reach + 60.0 / r);
        v
    }).collect();
    cost[COLS as usize] = 0.0;
    for i in 1..n {
        for c in 0..w {
            if i == n - 1 && c != COLS as usize {
                continue;
            }
            let k = i * w + c;
            for c0 in c.saturating_sub(SHIFT as usize)..=(c + SHIFT as usize).min(w - 1) {
                let q = (i - 1) * w + c0;
                if !cost[q].is_finite() {
                    continue;
                }
                let l = norm(sub(pts[k], pts[q])) * r;
                let sl = (g[k] - g[q]).abs() / l.max(1.0);
                let mut x = l * (1.0 + (sl / SLOPE).powi(2));
                if wl[k] > g[k] + 0.2 {
                    x += WET;
                } else if !rv.is_empty() && (rv[k] < 0.0) != (rv[q] < 0.0) {
                    x += CROSS;
                }
                x += by[k];
                if cost[q] + x < cost[k] && !segs[i].is_empty() {
                    x += rails.pass_cost(pts[q], pts[k], &segs[i]);
                }
                if cost[q] + x < cost[k] {
                    cost[k] = cost[q] + x;
                    prev[k] = q;
                }
            }
        }
    }
    let mut k = (n - 1) * w + COLS as usize;
    if !cost[k].is_finite() {
        return mid;
    }
    let mut out = vec![pts[k]];
    for _ in 1..n {
        k = prev[k];
        out.push(pts[k]);
    }
    out.reverse();
    out
}

/// 水を渡る所を橋にする。長すぎる水の上は道を切る
fn bridges(pl: &Planet, d: &[V3]) -> (Vec<Bridge>, Vec<bool>) {
    let (g, w) = P::ground(pl, d);
    let n = d.len();
    let wet: Vec<bool> = (0..n).map(|i| w[i] > g[i] + 0.05).collect();
    let mut dry: Vec<bool> = wet.iter().map(|x| !x).collect();
    let mut out: Vec<Bridge> = vec![];
    let mut i = 0;
    while i < n {
        if !wet[i] {
            i += 1;
            continue;
        }
        let mut j = i;
        // すぐ先にまた水がある所は、1 つの橋で渡る
        while j + 1 < n && (j + 1..(j + 4).min(n)).any(|q| wet[q]) {
            j += 1;
        }
        let top = (i..=j).filter(|&q| wet[q]).map(|q| w[q]).fold(f64::MIN, f64::max) + CLEAR;
        // 岸：地面が床の高さ近くになる所まで（両側 4 点まで）
        let (mut a, mut b) = (i.saturating_sub(1), (j + 1).min(n - 1));
        for _ in 0..4 {
            if a > 0 && g[a] < top - 0.5 && !wet[a - 1] { a -= 1 }
            if b + 1 < n && g[b] < top - 0.5 && !wet[b + 1] { b += 1 }
        }
        let span = |a: usize| norm(sub(scl(d[a], g[a]), scl(d[b], g[b])));
        // すぐ前の橋と重なるなら、1 つの長い橋にする
        let mut top = top;
        if let Some(p) = out.last().filter(|p| p.to > a && span(p.from) <= BRIDGE_MAX) {
            a = p.from;
            top = (p.from..=j).filter(|&q| wet[q]).map(|q| w[q]).fold(top - CLEAR, f64::max) + CLEAR;
            out.pop();
        }
        let len = span(a);
        let free = out.last().map_or(true, |p| p.to <= a);
        for q in i..=j {
            dry[q] = false;
        }
        if i > 0 && j + 1 < n && len <= BRIDGE_MAX && free {
            for q in a + 1..b {
                dry[q] = false;
            }
            out.push(bridge(pl, (d[a], g[a]), (d[b], g[b]), top, a, b));
        }
        i = j + 1;
    }
    (out, dry)
}

pub fn build(rg: &Region, pl: &Planet, ends: &[(usize, V3, f64)], cut: &[(V3, f64)], lines: &[transit::Line]) -> (Vec<Road>, Vec<Inner>) {
    let rails = Rails::new(lines, rg.radius());
    let f = &rg.field;
    let r = rg.radius();
    // 町の点は、格子の点の代わりに町の本当の場所へ
    let town: HashMap<usize, (V3, f64)> = ends.iter().map(|&(h, d, rr)| (rg.hamlets[h].node, (d, rr))).collect();
    let keep: HashSet<usize> = town.keys().copied().collect();
    let on = pruned(rg, &keep);
    let deg: Vec<usize> = f.adj.iter().map(|a| a.iter().filter(|x| on[x.1 as usize]).count()).collect();
    let stop = |i: usize| deg[i] != 2 || keep.contains(&i);
    // 分かれ道・町から次の分かれ道・町までを 1 本に
    let mut used = vec![false; on.len()];
    let mut chains: Vec<(Vec<usize>, f64)> = vec![];
    for i in (0..deg.len()).filter(|&i| deg[i] > 0 && stop(i)) {
        for &(j0, e0) in &f.adj[i] {
            if !on[e0 as usize] || used[e0 as usize] {
                continue;
            }
            let (mut c, mut e, mut j) = (vec![i], e0 as usize, j0 as usize);
            let mut fl: f64 = 0.0;
            loop {
                used[e] = true;
                fl = fl.max(rg.flow[e]);
                c.push(j);
                if stop(j) {
                    break;
                }
                let Some(&(q, x)) = f.adj[j].iter().find(|x| on[x.1 as usize] && !used[x.1 as usize]) else { break };
                e = x as usize;
                j = q as usize;
            }
            chains.push((c, fl));
        }
    }
    let at = |i: usize| town.get(&i).map_or(f.grid.d[i], |x| x.0);
    let made: Vec<(Vec<Road>, Vec<Inner>)> = chains.par_iter().map(|(c, fl)| {
        let path: Vec<V3> = c.iter().map(|&i| at(i)).collect();
        let fine = refine(pl, &path, r, &rails);
        let d = transit::smooth_path(&fine, r, STEP, 4);
        // 町の縁・大都市の縁まで
        let mut lim: Vec<(V3, f64)> = [c[0], c[c.len() - 1]].iter().filter_map(|i| town.get(i).copied()).collect();
        lim.extend(cut.iter().copied());
        let inside = |q: V3| lim.iter().any(|(t, rr)| *rr > 0.0 && dot(*t, q) > (rr / r).cos());
        // 縁の内側を除いた続きごとに 1 本
        let mut ins = vec![];
        for (k, (t, rr)) in cut.iter().enumerate() {
            let on = |q: V3| dot(*t, q) > (rr / r).cos();
            let mut q = 0;
            while q < d.len() {
                let e = q + d[q..].iter().take_while(|x| on(**x)).count();
                if e > q {
                    // 外の道とつながるように、縁の外の 1 点まで
                    ins.push(Inner { cut: k, d: d[q.saturating_sub(1)..(e + 1).min(d.len())].to_vec(), flow: *fl });
                }
                q = e + 1;
            }
        }
        let (mut out, mut s) = (vec![], 0usize);
        for q in 0..=d.len() {
            if q == d.len() || inside(d[q]) {
                if q - s > 2 {
                    let half = if *fl >= MAIN_FLOW { HALF.0 } else { HALF.1 };
                    out.push(finish(pl, &rails, String::new(), d[s..q].to_vec(), half, *fl));
                }
                s = q + 1;
            }
        }
        (out, ins)
    }).collect();
    let (mut out, mut inner) = (vec![], vec![]);
    for (a, b) in made {
        out.extend(a);
        inner.extend(b);
    }
    for (k, x) in out.iter_mut().enumerate() {
        x.id = format!("R{k}");
    }
    (out, inner)
}

/// 点の並びに、橋と踏切を付けて道にする
pub fn finish(pl: &Planet, rails: &Rails, id: String, d: Vec<V3>, half: f64, flow: f64) -> Road {
    let (bridges, dry) = bridges(pl, &d);
    let mut x = Road { id, d, half, flow, bridges, dry, cross: vec![] };
    rails.build(pl, &mut x);
    x
}

impl Bridge {
    pub fn len(&self) -> f64 {
        norm(sub(self.p[self.p.len() - 1], self.p[0]))
    }
}
