//! 向きと高さを持つ経路探索（Hybrid A*。X-54）。
//!
//! 状態は (場所, 進む向き, レールの高さ)。1 歩ごとに、規格（tier）で許された角までハンドルを切り、坂の上限の中で
//! 「地面に合わせる・平らに進む・行き先の高さへ向かう」のどれかを選ぶ。費用は potential の重み付きの和で、レールが地面より
//! ずっと下ならトンネル、上なら高架・橋として数える。だから、急に曲がれない幹線は山を突き抜けるほうが安くなり、
//! トンネルの高い軽便鉄道は等高線に沿ってうねりながら登る。

use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::f64::consts::TAU;

use crate::core::planet::Planet;
use crate::land::region::potential::{blend, On, ON};
use crate::util::v3::V3;

use super::np::{acos_c, add, cross, dot, norm, scl, sub, unit};
use super::plan as P;
use super::tier::Tier;
use super::transit::{MAX_DEPTH, TUNNEL_COVER, VIADUCT_CLEAR, VIADUCT_MAX};

/// 地面の格子の点の数の上限と、いちばん細かい間隔（m）
const CELLS: f64 = 32000.0;
const CELL: f64 = 30.0;
/// 駅の前後のまっすぐ（m）
const RUN: f64 = 150.0;
/// これより近い所どうしは調べない（m）
const NEAR: f64 = 700.0;
/// 調べる状態の数の上限
const LIMIT: usize = 220_000;
/// 見込みの倍率（大きいほど速く雑）
const GREED: f64 = 1.25;
/// 1 歩の中で地面を見る数
const LOOK: usize = 5;
/// レールの、地面の上の高さ（m）・水面の上の高さ（m）
const ON_LAND: f64 = 0.6;
const ON_WATER: f64 = 6.0;

/// 端：場所と、駅の向き（決まっていなければ None）
#[derive(Clone, Copy, Debug)]
pub struct Pose {
    pub d: V3,
    pub t: Option<V3>,
}

/// 平らに広げた地面
struct Land {
    r: f64,
    m: V3,
    e: [V3; 2],
    lo: [f64; 2],
    n: [usize; 2],
    sp: f64,
    h: Vec<f64>,
    wet: Vec<bool>,
    town: Vec<bool>,
}

impl Land {
    fn new(pl: &Planet, a: V3, b: V3, room: f64, avoid: &[(V3, f64)]) -> Land {
        let r = pl.radius;
        let m = unit(add(a, b));
        let e = sub(b, a);
        let e1 = unit(sub(e, scl(m, dot(e, m))));
        let e2 = cross(m, e1);
        let l = acos_c(dot(a, b)) * r;
        let (uu, ww) = (l / 2.0 + 0.5 * room + 700.0, (0.35 * l).max(1500.0) + 0.5 * room);
        let sp = CELL.max((4.0 * uu * ww / CELLS).sqrt());
        let n = [(2.0 * uu / sp).ceil() as usize + 1, (2.0 * ww / sp).ceil() as usize + 1];
        let mut x = Land { r, m, e: [e1, e2], lo: [-uu, -ww], n, sp, h: vec![], wet: vec![], town: vec![] };
        let d: Vec<V3> = (0..n[0] * n[1]).map(|k| x.dir([x.lo[0] + (k / n[1]) as f64 * sp, x.lo[1] + (k % n[1]) as f64 * sp])).collect();
        let (g, w) = P::ground(pl, &d);
        x.wet = (0..d.len()).map(|k| w[k] > g[k] + 0.2).collect();
        // レールの置き場所の高さ：陸は地面、水の上は水面の少し上
        x.h = (0..d.len()).map(|k| if x.wet[k] { w[k] - r + ON_WATER } else { g[k] - r + ON_LAND }).collect();
        let c: Vec<(V3, f64)> = avoid.iter().filter(|q| acos_c(dot(q.0, m)) * r < uu + ww + q.1).map(|q| (q.0, (q.1 / r).cos())).collect();
        x.town = d.iter().map(|q| c.iter().any(|(t, k)| dot(*t, *q) > *k)).collect();
        x
    }

    /// 平らな座標 → 向き（中心からの距離と方角を保つ）
    fn dir(&self, p: [f64; 2]) -> V3 {
        let l = p[0].hypot(p[1]);
        if l < 1e-9 {
            return self.m;
        }
        let t = add(scl(self.e[0], p[0] / l), scl(self.e[1], p[1] / l));
        add(scl(self.m, (l / self.r).cos()), scl(t, (l / self.r).sin()))
    }

    fn flat(&self, d: V3) -> [f64; 2] {
        let (x, y) = (dot(d, self.e[0]), dot(d, self.e[1]));
        let l = x.hypot(y);
        if l < 1e-12 {
            return [0.0, 0.0];
        }
        let a = acos_c(dot(d, self.m)) * self.r;
        [x / l * a, y / l * a]
    }

    /// 点 d での向き t の、平らな座標での方角
    fn heading(&self, d: V3, t: V3) -> f64 {
        let (a, b) = (self.flat(d), self.flat(unit(add(scl(d, self.r), scl(unit(t), 20.0)))));
        (b[1] - a[1]).atan2(b[0] - a[0])
    }

    /// (高さ, 水の上か, 町の中か, 坂の上り ÷ 長さ)。外なら None
    fn at(&self, p: [f64; 2]) -> Option<(f64, bool, bool)> {
        let (u, v) = ((p[0] - self.lo[0]) / self.sp, (p[1] - self.lo[1]) / self.sp);
        if u < 0.0 || v < 0.0 || u >= (self.n[0] - 1) as f64 || v >= (self.n[1] - 1) as f64 {
            return None;
        }
        let (i, j) = (u as usize, v as usize);
        let (a, b) = (u - i as f64, v - j as f64);
        let k = i * self.n[1] + j;
        let h = &self.h;
        let z = (h[k] * (1.0 - b) + h[k + 1] * b) * (1.0 - a) + (h[k + self.n[1]] * (1.0 - b) + h[k + self.n[1] + 1] * b) * a;
        let q = u.round() as usize * self.n[1] + v.round() as usize;
        Some((z, self.wet[q], self.town[q]))
    }

    fn cell(&self, p: [f64; 2]) -> usize {
        let f = |k: usize| (((p[k] - self.lo[k]) / self.sp).round().max(0.0) as usize).min(self.n[k] - 1);
        f(0) * self.n[1] + f(1)
    }

    /// 行き先 t からの、向きを考えない費用の見込み（坂が急なら、遠回りかトンネルの安いほう）
    fn guide(&self, t: [f64; 2], tier: &Tier) -> Vec<f64> {
        let mut c = vec![f64::INFINITY; self.h.len()];
        let mut heap = BinaryHeap::new();
        let s = self.cell(t);
        c[s] = 0.0;
        heap.push(Reverse((0u64, s as u32)));
        let w = |k: On| tier.w[k as usize];
        while let Some(Reverse((q, i))) = heap.pop() {
            let i = i as usize;
            if q > (c[i] * 100.0) as u64 {
                continue;
            }
            let (a, b) = ((i / self.n[1]) as i64, (i % self.n[1]) as i64);
            for (da, db) in [(1i64, 0i64), (0, 1), (-1, 0), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)] {
                let (x, y) = (a + da, b + db);
                if x < 0 || y < 0 || x >= self.n[0] as i64 || y >= self.n[1] as i64 {
                    continue;
                }
                let j = x as usize * self.n[1] + y as usize;
                let l = self.sp * ((da * da + db * db) as f64).sqrt();
                let dz = (self.h[i] - self.h[j]).abs();
                let mut k = (dz / l / tier.grade).clamp(1.0, 1.0 + w(On::Tunnel));
                if self.wet[j] {
                    k += w(On::Bridge) + w(On::Wet);
                }
                if self.town[j] {
                    k += w(On::Town);
                }
                let v = c[i] + l * k + w(On::Climb) * dz.min(tier.grade * l * k) * 0.6;
                if v < c[j] {
                    c[j] = v;
                    heap.push(Reverse(((v * 100.0) as u64, j as u32)));
                }
            }
        }
        c
    }
}

#[derive(Clone, Copy)]
struct Spot {
    p: [f64; 2],
    a: f64,
    z: f64,
    g: f64,
    from: u32,
    /// 前の点からの曲がり（1/m）
    k: f64,
}

/// 点 p・方角 a から、曲がり k で s m 進んだ所
fn arc(p: [f64; 2], a: f64, k: f64, s: f64) -> ([f64; 2], f64) {
    if k.abs() < 1e-9 {
        return ([p[0] + s * a.cos(), p[1] + s * a.sin()], a);
    }
    let b = a + k * s;
    ([p[0] + (b.sin() - a.sin()) / k, p[1] - (b.cos() - a.cos()) / k], b)
}

/// p から曲がり k で長さ l、レールが z0 → z1 になる 1 歩の費用。通れなければ None
fn toll(land: &Land, tier: &Tier, p: [f64; 2], a: f64, k: f64, l: f64, z0: f64, z1: f64, looks: usize) -> Option<f64> {
    pay(tier, k, l, z0, z1, looks, |i| land.at(arc(p, a, k, l * (i as f64 + 0.5) / looks as f64).0))
}

/// 1 歩の費用。at(i)：道を looks 個に分けた i 番目の真ん中の (地面の高さ, 水の上か, 町の中か)
fn pay(tier: &Tier, k: f64, l: f64, z0: f64, z1: f64, looks: usize, at: impl Fn(usize) -> Option<(f64, bool, bool)>) -> Option<f64> {
    let mut x = [0.0; ON];
    let ds = l / looks as f64;
    for i in 0..looks {
        let f = (i as f64 + 0.5) / looks as f64;
        let (h, wet, town) = at(i)?;
        let o = z0 + (z1 - z0) * f - h;
        if o > VIADUCT_MAX || -o > MAX_DEPTH {
            return None;
        }
        x[On::Len as usize] += ds;
        if wet {
            // 水の下のトンネルは作らない
            if o < -2.0 {
                return None;
            }
            x[On::Bridge as usize] += ds;
        } else if o < -TUNNEL_COVER {
            x[On::Tunnel as usize] += ds;
        } else if o > VIADUCT_CLEAR {
            x[On::Bridge as usize] += ds * (0.6 + 0.02 * o);
        } else {
            x[On::Cut as usize] += ds * (o.abs() / TUNNEL_COVER);
        }
        if town {
            x[On::Town as usize] += ds;
        }
    }
    x[On::Climb as usize] = (z1 - z0).abs();
    x[On::Turn as usize] = (k * l).abs();
    Some(blend(&x, &tier.w))
}

/// ダビンズの道（円弧・直線・円弧）：(曲がりの組, 区間の長さ)。半径 r の、いちばん短い物
fn dubins(p: [f64; 2], a: f64, q: [f64; 2], b: f64, r: f64) -> Option<[(f64, f64); 3]> {
    let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
    let d = dx.hypot(dy) / r;
    let th = dy.atan2(dx);
    let m = |x: f64| x.rem_euclid(TAU);
    let (al, be) = (m(a - th), m(b - th));
    let (sa, ca) = al.sin_cos();
    let (sb, cb) = be.sin_cos();
    let cab = (al - be).cos();
    let mut best: Option<(f64, [(f64, f64); 3])> = None;
    let mut put = |t: f64, s: f64, u: f64, k: [f64; 2]| {
        let l = t + s + u;
        if best.as_ref().map_or(true, |b| l < b.0) {
            best = Some((l, [(k[0] / r, t * r), (0.0, s * r), (k[1] / r, u * r)]));
        }
    };
    let v = 2.0 + d * d - 2.0 * cab + 2.0 * d * (sa - sb);
    if v >= 0.0 {
        let t = (cb - ca).atan2(d + sa - sb);
        put(m(t - al), v.sqrt(), m(be - t), [1.0, 1.0]);
    }
    let v = 2.0 + d * d - 2.0 * cab + 2.0 * d * (sb - sa);
    if v >= 0.0 {
        let t = (ca - cb).atan2(d - sa + sb);
        put(m(al - t), v.sqrt(), m(t - be), [-1.0, -1.0]);
    }
    let v = d * d - 2.0 + 2.0 * cab + 2.0 * d * (sa + sb);
    if v >= 0.0 {
        let s = v.sqrt();
        let t = (-ca - cb).atan2(d + sa + sb) - (-2.0f64).atan2(s);
        put(m(t - al), s, m(t - be), [1.0, -1.0]);
    }
    let v = d * d - 2.0 + 2.0 * cab - 2.0 * d * (sa + sb);
    if v >= 0.0 {
        let s = v.sqrt();
        let t = (ca + cb).atan2(d - sa - sb) - 2.0f64.atan2(s);
        put(m(al - t), s, m(be - t), [-1.0, 1.0]);
    }
    best.map(|b| b.1)
}

/// a → b の、規格 tier の決まりを守るいちばん安い道（向きの並び。およそ tier.pitch m おき）。見つからなければ None
pub fn path(pl: &Planet, a: Pose, b: Pose, tier: &Tier, avoid: &[(V3, f64)]) -> Option<Vec<V3>> {
    let l = acos_c(dot(a.d, b.d)) * pl.radius;
    if l < NEAR {
        return None;
    }
    let (g, _) = P::ground(pl, &[a.d, b.d]);
    // 高さの差が大きいほど、うねって登る場所が要る
    let need = (g[0] - g[1]).abs() / tier.grade;
    let land = Land::new(pl, a.d, b.d, (need - l).max(0.0), avoid);
    let rad = tier.step / tier.turn.to_radians();
    let (pa, pb) = (land.flat(a.d), land.flat(b.d));
    let (za, zb) = (land.at(pa)?.0, land.at(pb)?.0);
    let guide = land.guide(pb, tier);
    let est = |p: [f64; 2]| GREED * guide[land.cell(p)];
    let bins = (720.0 / tier.turn).clamp(24.0, 48.0) as usize;
    let cw = 0.5 * tier.step;
    let (nx, ny) = (((land.n[0] as f64 * land.sp) / cw) as usize + 2, ((land.n[1] as f64 * land.sp) / cw) as usize + 2);
    // 同じます・同じ向き・同じ高さ（地面の下・そば・上）の状態は 1 つだけ残す
    let key = |s: &Spot, h: f64| {
        let o = s.z - h;
        let z = if o < -40.0 { 0 } else if o < -TUNNEL_COVER { 1 } else if o < VIADUCT_CLEAR { 2 } else { 3 };
        let ix = ((s.p[0] - land.lo[0]) / cw) as usize;
        let iy = ((s.p[1] - land.lo[1]) / cw) as usize;
        let ia = ((s.a.rem_euclid(TAU) / TAU * bins as f64) as usize).min(bins - 1);
        ((ix * ny + iy) * bins + ia) * 4 + z
    };
    let mut seen = vec![false; nx * ny * bins * 4];
    let mut spots: Vec<Spot> = vec![];
    let mut heap: BinaryHeap<Reverse<(u64, u32)>> = BinaryHeap::new();
    let ik = |x: f64| (x * 100.0) as u64;
    // 始まり：駅のまっすぐの先から。向きが決まっていなければ、どの向きにも出る
    let heads: Vec<f64> = match a.t {
        Some(t) => vec![land.heading(a.d, t)],
        None => (0..24).map(|k| k as f64 / 24.0 * TAU).collect(),
    };
    for h in heads {
        let (p, _) = arc(pa, h, 0.0, RUN);
        let Some(c) = toll(&land, tier, pa, h, 0.0, RUN, za, za, LOOK) else { continue };
        spots.push(Spot { p, a: h, z: za, g: c, from: u32::MAX, k: 0.0 });
        heap.push(Reverse((ik(c + est(p)), spots.len() as u32 - 1)));
    }
    let goal = b.t.map(|t| land.heading(b.d, t));
    // 終わりの駅へ円弧と直線で着く道：(費用, 出る点, 道の区間, 着く向き)
    let mut fin: Option<(f64, u32, [(f64, f64); 3], f64)> = None;
    let up = tier.grade * tier.step;
    // 1 歩の動き：(曲がり, 着く所, 向きの変わり, 途中の点)。原点から +x へ向いた物で、使うときに回す
    let moves = [0.0, 0.5, -0.5, 1.0, -1.0].map(|m| {
        let k = m / rad;
        let (p, a) = arc([0.0; 2], 0.0, k, tier.step);
        (k, p, a, std::array::from_fn::<_, LOOK, _>(|i| arc([0.0; 2], 0.0, k, tier.step * (i as f64 + 0.5) / LOOK as f64).0))
    });
    let mut n = 0;
    while let Some(Reverse((f, si))) = heap.pop() {
        if fin.as_ref().map_or(false, |x| ik(x.0) <= f) {
            break;
        }
        let s = spots[si as usize];
        let Some((h, _, _)) = land.at(s.p) else { continue };
        let q = key(&s, h);
        if std::mem::replace(&mut seen[q], true) {
            continue;
        }
        n += 1;
        if n > LIMIT {
            break;
        }
        let far = (s.p[0] - pb[0]).hypot(s.p[1] - pb[1]);
        if far < 5.0 * rad + 2.0 * tier.step + RUN && (n % 3 == 0 || far < 2.0 * rad + RUN) {
            let face = (pb[1] - s.p[1]).atan2(pb[0] - s.p[0]);
            let ends: Vec<f64> = goal.map_or_else(|| [0.0, 0.6, -0.6, 1.3, -1.3].iter().map(|x| face + x).collect(), |g| vec![g]);
            for e in ends {
                let (q, _) = arc(pb, e, 0.0, -RUN);
                let Some(w) = dubins(s.p, s.a, q, e, rad * 1.02) else { continue };
                let len: f64 = w.iter().map(|x| x.1).sum();
                // 長さだけで、もう見つけた道より高い物は調べない
                if fin.as_ref().map_or(false, |x| s.g + len >= x.0) || len > 3.0 * far + 4.0 * rad || (zb - s.z).abs() > tier.grade * len {
                    continue;
                }
                let (mut p, mut a, mut z, mut c) = (s.p, s.a, s.z, s.g);
                let mut ok = true;
                for (k, l) in w {
                    if l < 0.5 {
                        continue;
                    }
                    let z1 = z + (zb - s.z) * l / len;
                    match toll(&land, tier, p, a, k, l, z, z1, (l / 28.0).ceil() as usize) {
                        Some(x) => c += x,
                        None => { ok = false; break }
                    }
                    (p, a) = arc(p, a, k, l);
                    z = z1;
                }
                if !ok || fin.as_ref().map_or(false, |x| x.0 <= c) {
                    continue;
                }
                let Some(x) = toll(&land, tier, q, e, 0.0, RUN, zb, zb, LOOK) else { continue };
                if fin.as_ref().map_or(true, |y| c + x < y.0) {
                    fin = Some((c + x, si, w, e));
                }
            }
        }
        let (sin, cos) = s.a.sin_cos();
        let turn = |q: [f64; 2]| [s.p[0] + cos * q[0] - sin * q[1], s.p[1] + sin * q[0] + cos * q[1]];
        for (k, end, da, mids) in &moves {
            let (k, p, a) = (*k, turn(*end), s.a + da);
            let Some((h, _, _)) = land.at(p) else { continue };
            // 高さの候補はどれも同じ所を通るので、地面を見るのは 1 回だけ
            let mut under = [None; LOOK];
            let mut look = false;
            let zs = [(h - s.z).clamp(-up, up), 0.0, (zb - s.z).clamp(-up, up)];
            for (i, dz) in zs.iter().enumerate() {
                if zs[..i].iter().any(|x| (x - dz).abs() < 0.12 * up) {
                    continue;
                }
                let z = s.z + dz;
                let mut x = Spot { p, a, z, g: 0.0, from: si, k };
                if seen[key(&x, h)] {
                    continue;
                }
                if !std::mem::replace(&mut look, true) {
                    under = mids.map(|q| land.at(turn(q)));
                }
                let Some(c) = pay(tier, k, tier.step, s.z, z, LOOK, |i| under[i]) else { continue };
                // ハンドルの切り返しは少し高くする（うねうねした線にしない）
                x.g = s.g + c + tier.w[On::Turn as usize] * 0.3 * (k - s.k).abs() * rad;
                spots.push(x);
                heap.push(Reverse((ik(x.g + est(p)), spots.len() as u32 - 1)));
            }
        }
    }
    let (_, last, w, e) = fin?;
    let mut chain = vec![last];
    while spots[*chain.last().unwrap() as usize].from != u32::MAX {
        chain.push(spots[*chain.last().unwrap() as usize].from);
    }
    chain.reverse();
    // 円弧を点の並びにする
    let mut out = vec![pa];
    let draw = |p: [f64; 2], a: f64, k: f64, l: f64, out: &mut Vec<[f64; 2]>| {
        let n = (l / (0.5 * tier.pitch)).ceil().max(1.0) as usize;
        out.extend((1..=n).map(|i| arc(p, a, k, l * i as f64 / n as f64).0));
    };
    let s0 = spots[chain[0] as usize];
    draw(pa, s0.a, 0.0, RUN, &mut out);
    for x in chain.windows(2) {
        let (s, t) = (spots[x[0] as usize], spots[x[1] as usize]);
        draw(s.p, s.a, t.k, tier.step, &mut out);
    }
    let s = spots[last as usize];
    let (mut p, mut a_) = (s.p, s.a);
    for (k, l) in w {
        if l > 0.5 {
            draw(p, a_, k, l, &mut out);
            (p, a_) = arc(p, a_, k, l);
        }
    }
    draw(arc(pb, e, 0.0, -RUN).0, e, 0.0, RUN, &mut out);
    let mut d: Vec<V3> = out.into_iter().map(|p| land.dir(p)).collect();
    d.dedup_by(|x, y| norm(sub(*x, *y)) * pl.radius < 0.5);
    d[0] = a.d;
    *d.last_mut()? = b.d;
    Some(d)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    /// ダビンズの道は、どの組でも行き先にぴったり着く
    #[test]
    fn dubins_reaches_goal() {
        for i in 0..400 {
            let f = |k: f64| ((i as f64 * k).sin() * 43758.5453).fract();
            let (a, q, b) = (f(1.3) * PI, [f(2.1) * 900.0, f(3.7) * 900.0], f(5.9) * PI);
            let w = dubins([0.0, 0.0], a, q, b, 100.0).expect("道がある");
            let (mut p, mut h) = ([0.0, 0.0], a);
            for (k, l) in w {
                (p, h) = arc(p, h, k, l);
            }
            assert!((p[0] - q[0]).hypot(p[1] - q[1]) < 1e-6, "{i} {p:?} {q:?}");
            assert!((h - b).cos() > 1.0 - 1e-9, "{i} 向き");
        }
    }
}
