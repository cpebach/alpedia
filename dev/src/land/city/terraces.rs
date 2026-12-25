//! X-66：崖の町の通りと階段。どの段も歩いて上り下りできる高さにする。
//!
//! 坂を下る列（COLUMN 区画ごと）は、区画の境目の高さを上下の区画で共有するので、段がずれない。
//! 1 区画（5 m）の高低差がふつうの階段で上れないほど大きければ、区画の中で向きを変えながら上る折り返し階段にする。

use std::collections::HashMap;

use super::cliffside::{Grown, Lot, LOT};

/// 1 段の高さと、ふつうの階段でつなぐ高低差（区画の半分 2.5 m あたり）
const RISER: f64 = 0.3;
const STRAIGHT: f64 = 1.8;
/// 折り返し階段：1 折りの高さ・踊り場の奥行き・板の厚さ
const FLIGHT: f64 = 2.1;
const LANDING: f64 = 1.0;
const SLAB: f64 = 0.35;
/// 歩いて越えられる段差（プレイヤーの STEP_UPS の上限 0.72 m より低く）
pub const WALK: f64 = 0.6;
/// 高低差がこれより大きい区画は、段の並びでは上れない（m）
pub const STEEP: f64 = 4.5;
/// 何区画ごとに坂を下る列を通すか
const COLUMN: i64 = 7;

/// 坂を下る列か
pub fn column(i: i64) -> bool {
    i.rem_euclid(COLUMN) == 3
}

/// 板 1 枚：区画の真ん中からの範囲（m）と、上・下の面の高さ（町の真ん中の地面から）
#[derive(Clone, Copy, Debug)]
pub struct Slab {
    pub x: (f64, f64),
    pub z: (f64, f64),
    pub top: f64,
    pub bot: f64,
    /// 上を歩く板か（壁は false）
    pub walk: bool,
}

/// 区画 1 つの通り
#[derive(Clone, Debug, Default)]
pub struct Path {
    pub slabs: Vec<Slab>,
    /// 折り返し階段なら、くり抜く高さの範囲
    pub cut: Option<(f64, f64)>,
}

impl Path {
    /// 区画の中の点の、歩ける面の高さ（高い順ではない）
    pub fn tops(&self, x: f64, z: f64) -> impl Iterator<Item = f64> + '_ {
        self.slabs.iter().filter(move |s| s.walk && s.x.0 <= x && x <= s.x.1 && s.z.0 <= z && z <= s.z.1).map(|s| s.top)
    }
    /// となりの区画（向き d）との境目の真ん中の、扉を付けられる面：(高さ, 扉の前 1 m のうち低い所・高い所)。頭の上 2 m が空いている物だけ
    pub fn thresholds(&self, d: (i64, i64)) -> Vec<(f64, f64, f64)> {
        let stand = |q: f64, t: f64| -> Vec<f64> {
            let q = LOT / 2.0 - q;
            let (x, z) = if d.0 != 0 { (d.0 as f64 * q, t) } else { (t, d.1 as f64 * q) };
            let over = |s: &&Slab| s.x.0 <= x && x <= s.x.1 && s.z.0 <= z && z <= s.z.1;
            self.tops(x, z).filter(|y| !self.slabs.iter().filter(over).any(|s| s.bot < y + 2.0 && s.top > y + 0.05)).collect()
        };
        // 扉の幅（1 m）のどこからも、区画の内側へ 1 m 歩ける所だけ
        let around: Vec<Vec<f64>> = [(0.2, -0.35), (0.2, 0.35), (0.35, 0.0), (0.55, 0.0), (0.9, 0.0)].map(|(q, t)| stand(q, t)).into();
        stand(0.2, 0.0).into_iter().filter_map(|y| {
            let mut r = (y, y, y);
            for v in &around {
                let h = *v.iter().filter(|h| (*h - y).abs() <= WALK).min_by(|a, b| (*a - y).abs().total_cmp(&(*b - y).abs()))?;
                r = (y, r.1.min(h), r.2.max(h));
            }
            Some(r)
        }).collect()
    }
    /// となりの区画（向き d）との境目の、内側へ 0.25 m の所の面の高さ
    pub fn edge(&self, d: (i64, i64), t: f64) -> Vec<f64> {
        let q = LOT / 2.0 - 0.25;
        let (x, z) = if d.0 != 0 { (d.0 as f64 * q, t) } else { (t, d.1 as f64 * q) };
        self.tops(x, z).collect()
    }
}

fn rows(v: &Lot, k: usize) -> f64 {
    (0..3).map(|a| v.s[a][k]).fold(f64::MIN, f64::max)
}

/// 坂を下る列の区画：境目 z = -2.5 の高さから z = +2.5 の高さまで
fn stair(v: &Lot) -> Path {
    let (e0, e2) = (rows(v, 0), rows(v, 2));
    let h = LOT / 2.0;
    let mid = rows(v, 1);
    let monotone = mid <= e0.max(e2) + 0.3;
    let mid = if monotone { mid.max((e0 + e2) / 2.0 - STRAIGHT) } else { mid };
    if (mid - e0).abs() <= STRAIGHT && (e2 - mid).abs() <= STRAIGHT {
        let mut slabs = vec![];
        for (a, b, z0) in [(e0, mid, -h), (mid, e2, 0.0)] {
            let n = ((b - a).abs() / RISER).ceil().max(1.0) as i64;
            for k in 0..n {
                let (q, w) = (k as f64 / n as f64, h / n as f64);
                let top = a + (b - a) * (k as f64 + 0.5) / n as f64;
                slabs.push(Slab { x: (-h, h), z: (z0 + q * h, z0 + q * h + w), top, bot: (v.lo - 0.6).max(top - 1.6), walk: true });
            }
        }
        return Path { slabs, cut: None };
    }
    if (e2 - e0).abs() <= 2.0 * STRAIGHT {
        // 途中だけ盛り上がった所：地面を削って、まっすぐな階段
        let n = ((e2 - e0).abs() / RISER).ceil().max(1.0) as i64;
        let slabs = (0..n).map(|k| {
            let w = LOT / n as f64;
            let top = e0 + (e2 - e0) * (k as f64 + 0.5) / n as f64;
            Slab { x: (-h, h), z: (-h + k as f64 * w, -h + (k + 1) as f64 * w), top, bot: top - 1.6, walk: true }
        }).collect();
        return Path { slabs, cut: Some((e0.min(e2) + 1.4, mid.max(e0).max(e2))) };
    }
    switchback(e0.min(e2), e0.max(e2), if e0 > e2 { 1.0 } else { -1.0 })
}

/// x と z を入れ替えた区画・通り（坂が x の向きの所に、stair をそのまま使う）
fn turn(v: &Lot) -> Lot {
    Lot { gx: v.gz, gz: v.gx, s: [0, 1, 2].map(|a| [0, 1, 2].map(|b| v.s[b][a])), ..v.clone() }
}
fn turned(mut p: Path) -> Path {
    p.slabs.iter_mut().for_each(|s| std::mem::swap(&mut s.x, &mut s.z));
    p
}

/// 高さ lo から hi までの折り返し階段。g：低い側が +z なら 1、-z なら -1
pub fn switchback(lo: f64, hi: f64, g: f64) -> Path {
    let h = LOT / 2.0;
    // 低い側の縁からの奥行き v0..v1 → z の範囲
    let zz = |v0: f64, v1: f64| { let (a, b) = (g * (h - v0), g * (h - v1)); (a.min(b), a.max(b)) };
    // 折りの数は偶数：上り始めと上り終わりが同じ側になり、上下の区画の折り返し階段がつながる
    let mut m = 2 * ((hi - lo) / (2.0 * FLIGHT)).ceil().max(1.0) as i64;
    if m > 2 && (hi - lo) / (m as f64) < 1.25 {
        m -= 2; // 頭がつかえる
    }
    let rise = (hi - lo) / m as f64;
    let run = h - LANDING;
    let mut s = vec![];
    let mut add = |x: (f64, f64), z: (f64, f64), top: f64, bot: f64, walk: bool| s.push(Slab { x, z, top, bot, walk });
    for k in 0..=m {
        let y = lo + k as f64 * rise;
        let left = k % 2 == 0;
        let x = if left { (-h, -run) } else { (run, h) };
        add(x, zz(0.0, LOT), y, y - if k == 0 { 1.2 } else { SLAB }, true);
        if k == m {
            break;
        }
        // 谷側と山側の列を交互に
        let outer = k % 2 == 0;
        let z = if outer { zz(0.0, h - 0.1) } else { zz(h + 0.1, LOT) };
        let n = (rise / RISER).ceil().max(2.0) as i64 - 1;
        let w = 2.0 * run / n as f64;
        for q in 0..n {
            let top = y + rise * (q + 1) as f64 / (n + 1) as f64;
            let a = -run + q as f64 * w;
            let x = if left { (a, a + w) } else { (-a - w, -a) };
            add(x, z, top, top - SLAB, true);
        }
    }
    add((-run, run), zz(h - 0.1, h + 0.1), hi, lo - 0.6, false); // 真ん中の壁
    Path { slabs: s, cut: Some((lo + 1.4, hi)) }
}

/// 通り・広場の区画：坂に沿った段
fn street(v: &Lot) -> Path {
    let dh = v.hi - v.lo;
    let n = (dh / 0.45).ceil().clamp(1.0, 16.0) as i64;
    // 段は区画の坂を上る向きに並べる（上る側の縁がいちばん高い段。A-39）
    let along_x = v.gx.abs() > v.gz.abs();
    let up = if (if along_x { v.gx } else { v.gz }) >= 0.0 { 1.0 } else { -1.0 };
    let (h, w) = (LOT / 2.0, LOT / n as f64);
    let slabs = (0..n).map(|s| {
        let top = v.hi - dh * s as f64 / n as f64;
        let u = up * (h - (s as f64 + 0.5) * w);
        let r = (u - w / 2.0, u + w / 2.0);
        let bot = (v.lo - 0.6).max(top - dh / n as f64 - 1.2); // 段の板（崖の面で縁まで埋めると白い刃のようになる）
        Slab { x: if along_x { r } else { (-h, h) }, z: if along_x { (-h, h) } else { r }, top, bot, walk: true }
    }).collect();
    Path { slabs, cut: None }
}

/// となり合う区画 a・b（b は a の向き d）を 0.25 m の升目で歩く：いちばん広くつながった所が、狭い方の区画の歩ける面の何割か
fn meet(a: &Path, b: &Path, d: (i64, i64)) -> f64 {
    const N: usize = 20;
    let (nx, nz) = if d.0 != 0 { (2 * N, N) } else { (N, 2 * N) };
    let first = d.0 + d.1 > 0; // a が小さい側か
    let mut at: Vec<Vec<(f64, f64, bool)>> = vec![vec![]; nx * nz];
    for (p, second) in [(a, !first), (b, first)] {
        let o = if second { LOT } else { 0.0 };
        let (ox, oz) = if d.0 != 0 { (o, 0.0) } else { (0.0, o) };
        let r = |v: (f64, f64), o: f64, n: usize| (((v.0 + LOT / 2.0 + o) * 4.0 - 0.5).ceil().max(0.0) as usize, (((v.1 + LOT / 2.0 + o) * 4.0 - 0.5).floor() + 1.0).clamp(0.0, n as f64) as usize);
        for s in &p.slabs {
            let ((x0, x1), (z0, z1)) = (r(s.x, ox, nx), r(s.z, oz, nz));
            for x in x0..x1 {
                for z in z0..z1 {
                    at[x * nz + z].push((s.bot, s.top, s.walk));
                }
            }
        }
    }
    let of_b = |i: usize| (if d.0 != 0 { i / nz >= N } else { i % nz >= N }) == first;
    let mut node = vec![0; nx * nz + 1];
    let mut y = vec![];
    let mut cell = vec![];
    for (i, v) in at.iter().enumerate() {
        for t in v.iter().filter(|s| s.2 && !v.iter().any(|q| q.0 < s.1 + 1.9 && q.1 > s.1 + 0.05)) {
            y.push(t.1);
            cell.push(i);
        }
        node[i + 1] = y.len();
    }
    let all = [false, true].map(|q| cell.iter().filter(|i| of_b(**i) == q).count().max(1));
    let mut seen = vec![false; y.len()];
    let mut best = 0.0f64;
    for k in 0..y.len() {
        if seen[k] {
            continue;
        }
        seen[k] = true;
        let mut go = vec![k];
        let mut n = [0, 0];
        while let Some(p) = go.pop() {
            let i = cell[p];
            n[of_b(i) as usize] += 1;
            let (x, z) = (i / nz, i % nz);
            for (ok, j) in [(x > 0, i.wrapping_sub(nz)), (x + 1 < nx, i + nz), (z > 0, i.wrapping_sub(1)), (z + 1 < nz, i + 1)] {
                if ok {
                    for q in node[j]..node[j + 1] {
                        if !seen[q] && (y[q] - y[p]).abs() <= WALK {
                            seen[q] = true;
                            go.push(q);
                        }
                    }
                }
            }
        }
        best = best.max((n[0] as f64 / all[0] as f64).min(n[1] as f64 / all[1] as f64));
    }
    best
}

/// となりどうしがつながったとみなす割合
const MET: f64 = 0.6;

/// 低い側の区画の、境目に沿った上り段（幅 1.2 m）の案。上り口に、もとの面を 0・0.7 m 残す物の両方
fn joints(low: &Path, high: &Path, d: (i64, i64)) -> Vec<Vec<Slab>> {
    const W: f64 = 0.42;
    let h = LOT / 2.0;
    let side = |t0: f64, t1: f64| {
        let q = if d.0 + d.1 > 0 { (h - 1.2, h) } else { (-h, -h + 1.2) };
        let t = (t0.min(t1), t0.max(t1));
        if d.0 != 0 { (q, t) } else { (t, q) }
    };
    // 低い側の面 y0 から、向き s へ上る
    let climb = |s: f64, lead: f64, y0: f64| -> Option<Vec<Slab>> {
        let mut out = vec![];
        let mut y = y0;
        for k in 0..11 {
            let t = -s * (h - lead) + s * W * k as f64;
            let m = t + s * W / 2.0;
            if m.abs() > h {
                return None;
            }
            // 目指すのは、すぐ上にある高い側の面
            let up = high.edge((-d.0, -d.1), m).into_iter().filter(|u| *u >= y - WALK).fold(f64::MAX, f64::min);
            if up == f64::MAX {
                return None;
            }
            y = low.edge(d, m).into_iter().filter(|l| *l <= y + 0.5).fold((y + 0.4).min(up.max(y)), f64::max);
            let done = up - y <= 0.4;
            let (x, z) = side(t, if done { s * (s * t + 0.9).min(h) } else { t + s * W });
            out.push(Slab { x, z, top: y, bot: y - if out.is_empty() { 1.2 } else { 0.5 }, walk: true });
            if done {
                return Some(out);
            }
        }
        None
    };
    let mut v = vec![];
    for s in [1.0, -1.0] {
        for lead in [0.0, 0.7] {
            v.extend(low.edge(d, -s * (h - 0.5)).into_iter().filter_map(|y| climb(s, lead, y)));
        }
    }
    v
}

/// 通り・階段・広場の区画ぜんぶ
pub fn lay(grown: &Grown, role: &HashMap<(i64, i64), &'static str>) -> HashMap<(i64, i64), Path> {
    let on = |k: &(i64, i64)| role.get(k).is_some_and(|r| *r != "house");
    let mut out: HashMap<(i64, i64), Path> = grown.keys.iter().filter(|k| on(k)).map(|k| {
        let v = &grown.map[k];
        let p = if role[k] == "yard" {
            street(v)
        } else if column(k.0) || (v.hi - v.lo > STEEP && v.gz.abs() >= v.gx.abs()) {
            stair(v)
        } else if v.hi - v.lo > STEEP {
            turned(stair(&turn(v)))
        } else {
            street(v)
        };
        (*k, p)
    }).collect();
    // 急な区画の折り返しの向きは、となりの通りと多くつながる方にする
    let links = |out: &HashMap<(i64, i64), Path>, k: (i64, i64), p: &Path| {
        [(1, 0), (0, 1), (-1, 0), (0, -1)].into_iter().filter(|d| out.get(&(k.0 + d.0, k.1 + d.1)).is_some_and(|b| meet(p, b, *d) >= MET)).count()
    };
    for k in grown.keys.iter().filter(|k| on(k) && role[k] != "yard" && !column(k.0) && grown.map[k].hi - grown.map[k].lo > STEEP) {
        let v = &grown.map[k];
        for p in [stair(v), turned(stair(&turn(v)))] {
            if links(&out, *k, &p) > links(&out, *k, &out[k]) {
                out.insert(*k, p);
            }
        }
    }
    // 歩いて行き来できないとなりどうしに、段を足す。案を 1 つずつ歩いて確かめ、いちばんよくつながる物にする
    const NB: [(i64, i64); 4] = [(1, 0), (0, 1), (-1, 0), (0, -1)];
    for k in grown.keys.iter().filter(|k| on(k)) {
        for d in [(1, 0), (0, 1)] {
            let q = (k.0 + d.0, k.1 + d.1);
            let (Some(a), Some(b)) = (out.get(k), out.get(&q)) else { continue };
            let now = meet(a, b, d);
            if now >= MET {
                continue;
            }
            let with = |p: &Path, v: Vec<Slab>| { let mut p = p.clone(); p.slabs.extend(v); p };
            let mut c: Vec<(f64, (i64, i64), Path)> = vec![];
            c.extend(joints(a, b, d).into_iter().map(|v| { let p = with(a, v); (meet(&p, b, d), *k, p) }));
            c.extend(joints(b, a, (-d.0, -d.1)).into_iter().map(|v| { let p = with(b, v); (meet(a, &p, d), q, p) }));
            c.retain(|x| x.0 > now + 0.1);
            c.sort_by(|x, y| y.0.total_cmp(&x.0));
            // ほかのとなりとの行き来をふさぐ案は使わない
            let hit = c.into_iter().find(|(_, at, p)| {
                NB.iter().all(|e| {
                    let n = (at.0 + e.0, at.1 + e.1);
                    n == *k || n == q || out.get(&n).is_none_or(|o| meet(&out[at], o, *e) < MET || meet(p, o, *e) >= MET)
                })
            });
            if let Some((_, at, p)) = hit {
                out.insert(at, p);
            }
        }
    }
    out
}

/// となりの区画（向き d）から歩いて行けるか
pub fn joined(a: &Path, b: &Path, d: (i64, i64)) -> bool {
    meet(a, b, d) >= MET
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 折り返し階段は、どの高さでも、低い縁から高い縁まで WALK より低い段だけで上れて、頭がつかえない
    #[test]
    fn switchbacks_climb_from_edge_to_edge() {
        for dh in [3.7, 5.0, 8.3, 14.0, 30.0] {
            for g in [1.0, -1.0] {
                let p = switchback(2.0, 2.0 + dh, g);
                // 0.25 m の升目を歩く（壁と、頭の上 1.9 m の板は通れない）
                let c = |i: i64| -2.375 + 0.25 * i as f64;
                let free = |x: f64, z: f64, y: f64| !p.slabs.iter().any(|s| s.x.0 < x && x < s.x.1 && s.z.0 < z && z < s.z.1 && s.bot < y + 1.9 && s.top > y + 0.05);
                let mut seen = std::collections::HashSet::new();
                let mut go: Vec<(i64, i64, i64)> = vec![];
                let key = |y: f64| (y * 1000.0).round() as i64;
                let zlow = if g > 0.0 { 19 } else { 0 };
                for i in 0..20 {
                    for y in p.tops(c(i), c(zlow)) {
                        if (y - 2.0).abs() < WALK && free(c(i), c(zlow), y) {
                            go.push((i, zlow, key(y)));
                        }
                    }
                }
                let mut top = f64::MIN;
                while let Some((i, j, y)) = go.pop() {
                    if !seen.insert((i, j, y)) {
                        continue;
                    }
                    let y = y as f64 / 1000.0;
                    if j == 19 - zlow {
                        top = top.max(y);
                    }
                    for (a, b) in [(i + 1, j), (i - 1, j), (i, j + 1), (i, j - 1)] {
                        if !(0..20).contains(&a) || !(0..20).contains(&b) {
                            continue;
                        }
                        for t in p.tops(c(a), c(b)) {
                            if (t - y).abs() <= 0.45 && free(c(a), c(b), t) {
                                go.push((a, b, key(t)));
                            }
                        }
                    }
                }
                assert!((top - 2.0 - dh).abs() < 0.01, "高低差 {dh}（向き {g}）で {top} まで");
            }
        }
    }
}
