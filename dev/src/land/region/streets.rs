//! 街の中の通り・街区・敷地（docs/都市と交通の生成アルゴリズム.md の 6 章）。座標は場所の中の (x, z) m。
//!
//! 街全体の多角形を、時代の順に通りで切り分けていく。新しい通りは先にある通りに当たった所で終わるので、
//! 旧道は端から端まで残り、三角の街区・T 字路・五差路はひとりでにできる。
//! 通りの向きは、街道・等高線・ゆらぎ・駅前の格子の向きを足し合わせた場（テンソル場）で決める。

use rayon::prelude::*;

use crate::util::rng::Rng;

use super::life::{self, Life, Shock};
use super::zoning::{Kind, Use};

pub type P2 = [f64; 2];

/// 通りの格：旧街道・大通り・街路・路地
pub const OLD: u8 = 0;
pub const AVENUE: u8 = 1;
pub const STREET: u8 = 2;
pub const ALLEY: u8 = 3;
/// 通りの無い縁
pub const NONE: u32 = u32::MAX;

/// 格ごとの、通りの半分の幅と歩道の幅（m）
pub const HALF: [f64; 4] = [4.5, 8.0, 4.0, 2.2];
pub const WALK: [f64; 4] = [1.5, 3.0, 1.2, 0.4];
/// となりの敷地との境から建物まで（m）：ビル・戸建てや町家
const GAP: (f64, f64) = (0.5, 0.2);
/// 戸建て・町家のマス（m）。街区ごとに 1 つの構築物にまとめるので、同じ格子にそろえる
pub const HOUSE_S: f64 = 1.5;
/// 同じ格子にそろえる向きの差（rad）
const TURN: f64 = 0.16;
/// 地面を調べる間隔（m）
const RELIEF: f64 = 10.0;
/// 旧市街の芯の半径（街の半径に対する比）
pub const CORE: f64 = 0.24;
/// 敷地が通りに面する長さの最短（m）
pub const FRONT_MIN: f64 = 4.0;
/// 駅から駅前の通りまで（m）
const SQUARE: f64 = 48.0;
/// 場に沿って線を伸ばす刻み（m）
const TRACE: f64 = 8.0;
/// 場を覚えておく格子の間隔（m）
const TENSOR: f64 = 16.0;

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Street {
    pub p: Vec<P2>,
    pub rank: u8,
}

/// 土地の使い方：旧市街・都心（駅前）・中層・戸建て・公園や寺社
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Zone {
    Core,
    Center,
    Mid,
    House,
    Park,
    /// 工場の区画（1 つの街区が 1 つの工場）
    Works,
}

/// 多角形。e[i] は辺 v[i] → v[i + 1] の通りの番号（NONE は通りでない）
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Poly {
    pub v: Vec<P2>,
    pub e: Vec<u32>,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Quarter {
    pub poly: Poly,
    pub zone: Zone,
}

/// 敷地。建物の足もと (x, z, 幅, 奥行き) と向き yaw（0 が +z、表の向きは (sin, cos)）
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Lot {
    pub block: usize,
    pub poly: Poly,
    pub zone: Zone,
    /// 面した通りのうち、いちばん格の高い物
    pub street: u32,
    pub yaw: f64,
    pub foot: Option<(f64, f64, f64, f64)>,
    /// 使い方（zoning）
    pub usage: Use,
    /// 戸建て・町家：そろえた格子の番号（Town::grids）
    pub grid: Option<usize>,
    /// 活性度・保存耐性・状態
    pub life: Life,
}

/// 進入禁止のマスク：城壁の輪。門の所だけ通りが通る
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Wall {
    /// 閉じた輪（初めの点 = 終わりの点）
    pub ring: Vec<P2>,
    pub gates: Vec<P2>,
    /// 輪の通りの番号
    pub street: usize,
}

/// 通りの向きの場（テンソル場）の元。どの街も、これの足し合わせ 1 つで決まる
#[derive(Clone, Debug)]
pub enum Source {
    /// 旧街道に沿う（通りの番号）
    Along(usize),
    /// 等高線に沿う
    Contour,
    /// 川・岸に沿う
    Bank,
    /// 駅前の格子：駅から芯へ向かう通りに合わせる
    Station(P2),
    /// 点のまわりの放射と輪 (真ん中, 強さ)
    Radial(P2, f64),
    /// 格子（向き rad）
    Grid(f64),
    Noise,
}

/// 前からある道を消して、計画の場で上書きした区域
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Plan {
    pub poly: Poly,
    pub kind: PlanKind,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum PlanKind {
    /// 計画都市・復興の格子（向き）
    Grid(f64),
    /// 学園都市・田園都市の放射と輪（真ん中）
    Radial(P2),
}

/// 街の中の地面の高さと水（RELIEF m おき）
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Relief {
    half: f64,
    n: usize,
    h: Vec<f64>,
    wet: Vec<bool>,
}

impl Relief {
    /// f：点の並び → (高さ, 水の中か) の並び
    pub fn new(half: f64, f: impl FnOnce(&[P2]) -> Vec<(f64, bool)>) -> Relief {
        let n = (2.0 * half / RELIEF).ceil() as usize + 1;
        let p: Vec<P2> = (0..n * n).map(|k| [(k / n) as f64 * RELIEF - half, (k % n) as f64 * RELIEF - half]).collect();
        let v = f(&p);
        Relief { half, n, h: v.iter().map(|x| x.0).collect(), wet: v.iter().map(|x| x.1).collect() }
    }
    fn at(&self, p: P2) -> (usize, usize, f64, f64) {
        let m = (self.n - 2) as f64;
        let (x, z) = (((p[0] + self.half) / RELIEF).clamp(0.0, m + 0.999), ((p[1] + self.half) / RELIEF).clamp(0.0, m + 0.999));
        (x as usize, z as usize, x.fract(), z.fract())
    }
    pub fn height(&self, p: P2) -> f64 {
        let (i, k, u, v) = self.at(p);
        let h = |i: usize, k: usize| self.h[i * self.n + k];
        (h(i, k) * (1.0 - u) + h(i + 1, k) * u) * (1.0 - v) + (h(i, k + 1) * (1.0 - u) + h(i + 1, k + 1) * u) * v
    }
    pub fn wet(&self, p: P2) -> bool {
        let (i, k, u, v) = self.at(p);
        self.wet[(i + (u >= 0.5) as usize) * self.n + k + (v >= 0.5) as usize]
    }
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Town {
    pub streets: Vec<Street>,
    pub blocks: Vec<Quarter>,
    pub lots: Vec<Lot>,
    /// 戸建て・町家をそろえた格子 (原点, 向き)
    pub grids: Vec<(P2, f64)>,
    pub relief: Relief,
    /// 都心の (x, z, 大きさ)
    pub centers: Vec<(f64, f64, f64)>,
    pub wall: Option<Wall>,
    pub plans: Vec<Plan>,
    pub shocks: Vec<Shock>,
}

/// 街を作るもと
pub struct Input {
    pub kind: Kind,
    /// 工業地帯：街の中の線路（区画を線路で分ける）
    pub rails: Vec<Vec<P2>>,
    pub r: f64,
    /// 街の中を通る街道（多い順でなくてよい）
    pub old: Vec<Vec<P2>>,
    pub stations: Vec<P2>,
    pub relief: Relief,
    /// 城壁のある街か
    pub walled: bool,
    /// 衰えた街か（町外れから廃墟になる）
    pub faded: bool,
}

fn sub(a: P2, b: P2) -> P2 {
    [a[0] - b[0], a[1] - b[1]]
}
fn add(a: P2, b: P2, k: f64) -> P2 {
    [a[0] + b[0] * k, a[1] + b[1] * k]
}
fn dot(a: P2, b: P2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn crs(a: P2, b: P2) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
pub fn dist(a: P2, b: P2) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
fn unit(a: P2) -> P2 {
    let l = a[0].hypot(a[1]).max(1e-12);
    [a[0] / l, a[1] / l]
}

/// 点 p から線分 a-b までの距離
pub fn seg_dist(p: P2, a: P2, b: P2) -> f64 {
    let d = sub(b, a);
    let t = (dot(sub(p, a), d) / dot(d, d).max(1e-12)).clamp(0.0, 1.0);
    dist(p, add(a, d, t))
}

pub fn line_dist(p: P2, l: &[P2]) -> f64 {
    l.windows(2).map(|w| seg_dist(p, w[0], w[1])).fold(f64::INFINITY, f64::min)
}

impl Town {
    /// 通りどうしがつながっているか（どちらかの端が、もう一方の上にある）
    pub fn joined(&self, a: usize, b: usize) -> bool {
        let (p, q) = (&self.streets[a].p, &self.streets[b].p);
        let on = |p: &[P2], q: &[P2]| [p[0], p[p.len() - 1]].iter().any(|e| line_dist(*e, q) < 6.5);
        on(p, q) || on(q, p)
    }
    /// 通り from から、条件に合う通りまでの、いちばん少ない曲がり方の道（通りの番号の並び）。from ごとの全部の道を 1 度に調べる
    pub fn ways(&self, goal: impl Fn(usize) -> bool) -> Vec<Option<Vec<u32>>> {
        let n = self.streets.len();
        let near: Vec<Vec<usize>> = (0..n).map(|a| (0..n).filter(|&b| a != b && self.joined(a, b)).collect()).collect();
        let mut out: Vec<Option<Vec<u32>>> = (0..n).map(|k| goal(k).then(|| vec![k as u32])).collect();
        let mut todo: std::collections::VecDeque<usize> = (0..n).filter(|&k| out[k].is_some()).collect();
        while let Some(k) = todo.pop_front() {
            for &j in &near[k] {
                if out[j].is_none() {
                    let mut v = vec![j as u32];
                    v.extend(out[k].as_ref().unwrap());
                    out[j] = Some(v);
                    todo.push_back(j);
                }
            }
        }
        out
    }
}

impl Poly {
    pub fn n(&self) -> usize {
        self.v.len()
    }
    pub fn edge(&self, i: usize) -> (P2, P2) {
        (self.v[i], self.v[(i + 1) % self.v.len()])
    }
    pub fn area(&self) -> f64 {
        0.5 * (0..self.n()).map(|i| { let (a, b) = self.edge(i); crs(a, b) }).sum::<f64>().abs()
    }
    pub fn contains(&self, p: P2) -> bool {
        let mut c = false;
        for i in 0..self.n() {
            let (a, b) = self.edge(i);
            if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
                c = !c;
            }
        }
        c
    }
    pub fn center(&self) -> P2 {
        let (mut x, mut z, mut s) = (0.0, 0.0, 0.0);
        let o = self.v[0];
        for i in 0..self.n() {
            let (a, b) = self.edge(i);
            let (a, b) = (sub(a, o), sub(b, o));
            let k = crs(a, b);
            x += (a[0] + b[0]) * k;
            z += (a[1] + b[1]) * k;
            s += k;
        }
        if s.abs() < 1e-9 {
            return o;
        }
        [o[0] + x / (3.0 * s), o[1] + z / (3.0 * s)]
    }
    /// いちばん小さい外接長方形：(長い辺の向き, 長さ, 幅, 真ん中)
    pub fn obb(&self) -> (P2, f64, f64, P2) {
        let mut best = (f64::INFINITY, [1.0, 0.0], 0.0, 0.0, self.v[0]);
        for i in 0..self.n() {
            let (a, b) = self.edge(i);
            if dist(a, b) < 0.5 {
                continue;
            }
            let u = unit(sub(b, a));
            let w = [-u[1], u[0]];
            let (mut a0, mut a1, mut b0, mut b1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
            for q in &self.v {
                let (x, y) = (dot(*q, u), dot(*q, w));
                a0 = a0.min(x);
                a1 = a1.max(x);
                b0 = b0.min(y);
                b1 = b1.max(y);
            }
            let (l, m) = (a1 - a0, b1 - b0);
            // 同じ広さなら先の辺（番号で決める）
            if l * m < best.0 - 1e-6 {
                let c = [u[0] * (a0 + a1) / 2.0 + w[0] * (b0 + b1) / 2.0, u[1] * (a0 + a1) / 2.0 + w[1] * (b0 + b1) / 2.0];
                best = if l >= m { (l * m, u, l, m, c) } else { (l * m, w, m, l, c) };
            }
        }
        (best.1, best.2, best.3, best.4)
    }
    /// 通りに面した長さ（m）
    pub fn front(&self) -> f64 {
        (0..self.n()).filter(|&i| self.e[i] != NONE).map(|i| { let (a, b) = self.edge(i); dist(a, b) }).sum()
    }

    /// 線 path が多角形の中を通る所：(始まりの辺, 点, 途中の点, 終わりの辺, 点)
    fn pieces(&self, path: &[P2]) -> Vec<Piece> {
        let mut hits: Vec<(f64, usize, P2)> = vec![];
        for k in 0..path.len() - 1 {
            let (p, q) = (path[k], path[k + 1]);
            let d = sub(q, p);
            for i in 0..self.n() {
                let (a, b) = self.edge(i);
                let f = sub(b, a);
                // どちら側かの符号だけで決める（角にちょうど重なっても、数え落としや二重が無い）
                // 線の上に乗った角はいつも同じ側に数えるので、線と重なる辺とは交わらない
                let on = -0.01 * d[0].hypot(d[1]);
                let across = (crs(d, sub(a, p)) >= on) != (crs(d, sub(b, p)) >= on) && (crs(f, sub(p, a)) >= 0.0) != (crs(f, sub(q, a)) >= 0.0);
                let den = crs(d, f);
                if across && den != 0.0 {
                    let c = add(a, f, (crs(sub(a, p), d) / den).clamp(0.0, 1.0));
                    let t = (dot(sub(c, p), d) / dot(d, d)).clamp(0.0, 1.0 - 1e-9);
                    hits.push((k as f64 + t, i, c));
                }
            }
        }
        // 線の端が、辺を越えずに触れるだけで終わる所（先の道の折れた角に着く通りなど）は、いちばん近い辺につなぐ
        for (t, q) in [(0.0, path[0]), (path.len() as f64 - 1.0 - 1e-9, path[path.len() - 1])] {
            // すぐそばで辺を越えているなら、そこで足りている
            if hits.iter().any(|h| dist(h.2, q) > 30.0) && hits.iter().all(|h| dist(h.2, q) > 12.0) && self.contains(q) {
                let (i, a, b) = (0..self.n()).map(|i| { let (a, b) = self.edge(i); (i, a, b) })
                    .min_by(|x, y| seg_dist(q, x.1, x.2).total_cmp(&seg_dist(q, y.1, y.2))).unwrap();
                if seg_dist(q, a, b) < 6.0 {
                    hits.push((t, i, nearest(q, &[a, b])));
                }
            }
        }
        hits.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let at = |t: f64| { let k = (t as usize).min(path.len() - 2); add(path[k], sub(path[k + 1], path[k]), t - k as f64) };
        let mut out = vec![];
        for w in hits.windows(2) {
            let (a, b) = (&w[0], &w[1]);
            if dist(a.2, b.2) < 1.0 || !self.contains(at(0.5 * (a.0 + b.0))) {
                continue;
            }
            let mid: Vec<P2> = (a.0.floor() as usize + 1..=b.0.floor() as usize).map(|k| path[k]).filter(|q| dist(*q, a.2) > 0.5 && dist(*q, b.2) > 0.5)
                .filter(|q| (dist(*q, a.2) > 20.0 && dist(*q, b.2) > 20.0) || (0..self.n()).all(|i| { let (a, b) = self.edge(i); seg_dist(*q, a, b) > 0.3 })).collect();
            out.push(Piece { i: a.1, a: a.2, mid, j: b.1, b: b.2 });
        }
        out
    }

    /// 線 c で 2 つに分ける
    fn split(&self, c: &Piece, id: u32) -> (Poly, Poly) {
        let n = self.n();
        let side = |i: usize, a: P2, j: usize, b: P2, mid: &mut dyn Iterator<Item = P2>| -> Poly {
            // a から辺の順に b まで行き、線を通って戻る
            let near = i == j && dist(self.v[i], a) <= dist(self.v[i], b);
            let m = if near { 0 } else { (j + n - i - 1) % n + 1 };
            let mut q = Poly { v: vec![a], e: vec![self.e[i]] };
            for k in 1..=m {
                let w = (i + k) % n;
                q.v.push(self.v[w]);
                q.e.push(self.e[w]);
            }
            q.v.push(b);
            q.e.push(id);
            for p in mid {
                q.v.push(p);
                q.e.push(id);
            }
            q.clean()
        };
        (side(c.i, c.a, c.j, c.b, &mut c.mid.iter().rev().copied()), side(c.j, c.b, c.i, c.a, &mut c.mid.iter().copied()))
    }

    /// 短すぎる辺を除く
    fn clean(mut self) -> Poly {
        let mut i = 0;
        while i < self.v.len() && self.v.len() > 3 {
            let (a, b) = self.edge(i);
            if dist(a, b) < 0.05 {
                self.v.remove(i);
                self.e.remove(i);
            } else {
                i += 1;
            }
        }
        self
    }
}

struct Piece {
    i: usize,
    a: P2,
    mid: Vec<P2>,
    j: usize,
    b: P2,
}

impl Piece {
    fn path(&self) -> Vec<P2> {
        let mut p = vec![self.a];
        p.extend(&self.mid);
        p.push(self.b);
        p
    }
}

/// 街を切り分けていく途中
struct Maker<'a> {
    inp: &'a Input,
    streets: Vec<Street>,
    /// ゆらぎの波：(向き x, z, ずれ)
    waves: Vec<(f64, f64, f64)>,
    /// 場の元。plans の区域の中では、その計画だけを使う
    fields: Vec<Source>,
    /// fields の和 (Σ w cos 4θ, Σ w sin 4θ) を TENSOR m おきに取った物
    tensor: Vec<P2>,
    plans: Vec<Plan>,
    wall: Option<Wall>,
    shocks: Vec<Shock>,
}

impl Maker<'_> {
    /// 線 path が通る所で poly を分ける。分けた片方の幅が min m より狭くなる所は分けない
    fn cut(&mut self, poly: Poly, path: &[P2], rank: u8, id: Option<u32>, min: f64) -> Vec<Poly> {
        let mut done = vec![];
        let mut todo = vec![poly];
        // 1 つの多角形を何度も通るとき：分けるたびに残りを調べ直す（分けた所は辺の上なので、もう中を通らない）
        let mut left = 40;
        while let Some(p) = todo.pop() {
            let mut hit = None;
            if left > 0 {
                for c in p.pieces(path) {
                    // 今分けた線の上をなぞっているだけの所を除く
                    let q = c.path();
                    let m = q[q.len() / 2];
                    let m = if q.len() == 2 { [(q[0][0] + q[1][0]) / 2.0, (q[0][1] + q[1][1]) / 2.0] } else { m };
                    if (0..p.n()).any(|i| { let (a, b) = p.edge(i); seg_dist(m, a, b) < 0.5 }) {
                        continue;
                    }
                    let n = id.unwrap_or(self.streets.len() as u32);
                    let (a, b) = p.split(&c, n);
                    if a.n() < 3 || b.n() < 3 || (min > 0.0 && (a.obb().2 < min || b.obb().2 < min)) {
                        continue;
                    }
                    hit = Some((a, b, q));
                    break;
                }
            }
            match hit {
                Some((a, b, q)) => {
                    left -= 1;
                    if id.is_none() {
                        self.streets.push(Street { p: q, rank });
                    }
                    todo.push(b);
                    todo.push(a);
                }
                None => done.push(p),
            }
        }
        done
    }

    fn noise(&self, p: P2) -> f64 {
        self.waves.iter().map(|w| (p[0] * w.0 + p[1] * w.1 + w.2).sin()).sum::<f64>() / self.waves.len() as f64
    }

    /// 地面の傾き（上る向き × 傾き）
    fn slope(&self, p: P2) -> P2 {
        let h = |x: f64, z: f64| self.inp.relief.height([p[0] + x, p[1] + z]);
        [(h(20.0, 0.0) - h(-20.0, 0.0)) / 40.0, (h(0.0, 20.0) - h(0.0, -20.0)) / 40.0]
    }

    fn side(&self) -> usize {
        (2.0 * self.inp.relief.half / TENSOR).ceil() as usize + 2
    }

    /// 場の元 fields を決め、和を格子に取っておく
    fn set_fields(&mut self, fields: Vec<Source>) {
        self.fields = fields;
        let (h, n) = (self.inp.relief.half, self.side());
        self.tensor = (0..n * n).into_par_iter().map(|q| {
            let p = [(q / n) as f64 * TENSOR - h, (q % n) as f64 * TENSOR - h];
            self.fields.iter().filter_map(|s| self.pull(s, p)).fold([0.0, 0.0], |t, (th, w)| add(t, [(4.0 * th).cos(), (4.0 * th).sin()], w))
        }).collect();
    }

    /// 場の元 1 つの、点 p での (向き rad, 強さ)
    fn pull(&self, s: &Source, p: P2) -> Option<(f64, f64)> {
        Some(match s {
            Source::Along(k) => {
                let (mut best, mut th) = (f64::INFINITY, 0.0);
                for w in self.streets[*k].p.windows(2) {
                    let d = seg_dist(p, w[0], w[1]);
                    if d < best {
                        best = d;
                        th = (w[1][1] - w[0][1]).atan2(w[1][0] - w[0][0]);
                    }
                }
                (th, 1.6 * (-(best / 160.0).powi(2)).exp())
            }
            Source::Contour => {
                let g = self.slope(p);
                let sl = g[0].hypot(g[1]);
                if sl <= 0.05 {
                    return None;
                }
                (g[0].atan2(-g[1]), (sl / 0.08).min(2.5))
            }
            Source::Bank => {
                // 水のある方（近いほど強い）。岸はそれと直角
                let mut g = [0.0, 0.0];
                for (d, w) in [(40.0, 1.0), (90.0, 0.5), (150.0, 0.25)] {
                    for k in 0..12 {
                        let a = k as f64 * std::f64::consts::TAU / 12.0;
                        if self.inp.relief.wet([p[0] + d * a.cos(), p[1] + d * a.sin()]) {
                            g = [g[0] + w * a.cos(), g[1] + w * a.sin()];
                        }
                    }
                }
                let l = g[0].hypot(g[1]);
                if l < 0.3 {
                    return None;
                }
                (g[0].atan2(-g[1]), (0.6 * l).min(1.8))
            }
            Source::Station(q) => ((-q[1]).atan2(-q[0]), 1.2 * (-(dist(p, *q) / 420.0).powi(2)).exp()),
            Source::Radial(c, w) => ((p[1] - c[1]).atan2(p[0] - c[0]), *w),
            Source::Grid(th) => (*th, 1.0),
            Source::Noise => (1.2 * self.noise(p), 0.3),
        })
    }

    /// 通りの向きの場（rad）。もう 1 つの向きはこれと直角。計画の区域の中では、その格子・放射だけになる
    fn field(&self, p: P2) -> f64 {
        let mut t = [0.0, 0.0];
        let mut put = |s: &Source| {
            if let Some((th, w)) = self.pull(s, p) {
                t[0] += w * (4.0 * th).cos();
                t[1] += w * (4.0 * th).sin();
            }
        };
        match self.plans.iter().find(|x| x.poly.contains(p)).map(|x| x.kind) {
            Some(PlanKind::Grid(th)) => put(&Source::Grid(th)),
            Some(PlanKind::Radial(c)) => put(&Source::Radial(c, 1.0)),
            None if !self.tensor.is_empty() => {
                let (h, n) = (self.inp.relief.half, self.side());
                let f = |x: f64| ((x + h) / TENSOR).clamp(0.0, (n - 2) as f64 + 0.999);
                let (x, z) = (f(p[0]), f(p[1]));
                let (i, k, u, v) = (x as usize, z as usize, x.fract(), z.fract());
                for (i, k, w) in [(i, k, (1.0 - u) * (1.0 - v)), (i + 1, k, u * (1.0 - v)), (i, k + 1, (1.0 - u) * v), (i + 1, k + 1, u * v)] {
                    t = add(t, self.tensor[i * n + k], w);
                }
            }
            None => self.fields.iter().for_each(put),
        }
        t[1].atan2(t[0]) / 4.0
    }

    /// 点 p から、向き want に近い場の向きに沿って、多角形の外へ出るまで伸ばす
    fn trace(&self, poly: &Poly, p: P2, want: P2, straight: bool) -> Vec<P2> {
        let dir = |q: P2, near: P2| -> P2 {
            let th = self.field(q);
            let c = [th.cos(), th.sin()];
            [c, [-c[1], c[0]], [-c[0], -c[1]], [c[1], -c[0]]].into_iter().max_by(|a, b| dot(*a, near).total_cmp(&dot(*b, near))).unwrap()
        };
        let d0 = if straight { want } else { dir(p, want) };
        let mut out = vec![];
        for s in [-1.0, 1.0] {
            let mut d = [d0[0] * s, d0[1] * s];
            let mut q = p;
            let mut half = vec![];
            for _ in 0..400 {
                q = add(q, d, TRACE);
                half.push(q);
                if !poly.contains(q) {
                    break;
                }
                if !straight {
                    // 急には曲がらない
                    let n = unit(add(d, dir(q, d), 0.35));
                    // 斜面を回り込んで渦を巻かないように、初めの向きから 55 度まで
                    if dot(n, [d0[0] * s, d0[1] * s]) > 0.57 {
                        d = n;
                    }
                }
            }
            if s < 0.0 {
                half.reverse();
                out = half;
                out.push(p);
            } else {
                out.extend(half);
            }
        }
        out
    }
}

impl Maker<'_> {
    /// 城壁の中か
    fn inside(&self, p: P2) -> bool {
        self.wall.as_ref().map_or(false, |w| w.inside(p))
    }

    /// 城壁：芯を囲む輪（起伏と水を少し避ける）の通りで区切り、輪の外側に壁を立てる。先にある通りだけが門で通り抜ける
    fn enclose(&mut self, r: &mut Rng, polys: Vec<Poly>, rad: f64) -> Vec<Poly> {
        let n = 72;
        let a0 = r.uniform(0.0, std::f64::consts::TAU);
        let mut ring: Vec<P2> = (0..n).map(|k| {
            let a = a0 + k as f64 * std::f64::consts::TAU / n as f64;
            let l = rad * (1.0 + 0.09 * self.noise([a.cos() * rad, a.sin() * rad]) + 0.04 * (4.0 * (a - a0)).cos());
            [a.cos() * l, a.sin() * l]
        }).collect();
        ring.push(ring[0]);
        let gates: Vec<P2> = self.streets.iter().flat_map(|s| {
            let p = resample(&s.p, 2.0);
            let side = Poly { v: ring[..n].to_vec(), e: vec![] };
            p.windows(2).filter(|w| side.contains(w[0]) != side.contains(w[1])).map(|w| w[0]).collect::<Vec<_>>()
        }).collect();
        if gates.is_empty() {
            return polys;
        }
        // 輪の始まりを門に合わせて、どの区画も端から端まで切れるようにする
        let s = (0..n).min_by(|a, b| dist(ring[*a], gates[0]).total_cmp(&dist(ring[*b], gates[0]))).unwrap();
        let mut path: Vec<P2> = (0..=n + 6).map(|k| ring[(s + n - 3 + k) % n]).collect();
        path.dedup();
        let id = self.streets.len() as u32;
        self.streets.push(Street { p: (0..=n).map(|k| ring[(s + k) % n]).collect(), rank: STREET });
        self.wall = Some(Wall { ring, gates, street: id as usize });
        polys.into_iter().flat_map(|p| self.cut(p, &path, STREET, Some(id), 0.0)).collect()
    }

    /// 計画の区域：災害・戦災の跡（格子と防火帯）と、町外れの学園都市・計画都市（放射か格子）。
    /// 区域のまわりを大通りで切り出し、中はその場だけで道を引く
    fn redraw(&mut self, r: &mut Rng, polys: Vec<Poly>, rk: f64) -> Vec<Poly> {
        let mut want: Vec<(P2, f64, bool)> = self.shocks.iter().map(|s| (s.at, s.r, false)).collect();
        if r.random() < 0.75 {
            // 芯から離れ、旧街道からも離れた広い所
            let c = (0..60).map(|_| { let (a, d) = (r.uniform(0.0, std::f64::consts::TAU), r.uniform(0.5, 0.68) * rk); [a.cos() * d, a.sin() * d] })
                .max_by(|a, b| {
                    let f = |p: P2| self.streets.iter().map(|s| line_dist(p, &s.p)).fold(300.0, f64::min) - 900.0 * self.slope(p)[0].hypot(self.slope(p)[1]);
                    f(*a).total_cmp(&f(*b))
                }).unwrap();
            want.push((c, r.uniform(200.0, 260.0), r.random() < 0.6));
        }
        let mut polys = polys;
        for (c, h, radial) in want {
            // 区域の入る多角形
            let Some(k) = polys.iter().position(|p| p.contains(c)) else { continue };
            if self.plans.iter().any(|x| x.poly.contains(c)) || self.inside(c) {
                continue;
            }
            let p = polys.remove(k);
            let th = self.field(c);
            let (u, v) = ([th.cos(), th.sin()], [-th.sin(), th.cos()]);
            // 4 本の大通り（防火帯）で切り出す。外へは延ばしすぎない
            let mut part = p;
            let mut rest = vec![];
            for (n, d) in [(u, v), (v, u), ([-u[0], -u[1]], v), ([-v[0], -v[1]], u)] {
                let o = add(c, n, h);
                let path = [add(o, d, -3.0 * rk), add(o, d, 3.0 * rk)];
                let mut q = self.cut(part, &path, AVENUE, None, 40.0);
                // 真ん中 c を持つ側だけが残る
                let i = q.iter().position(|x| x.contains(c)).unwrap_or(0);
                part = q.swap_remove(i);
                rest.extend(q);
            }
            polys.extend(rest);
            if part.area() < 30_000.0 {
                polys.push(part);
                continue;
            }
            if !radial {
                self.plans.push(Plan { poly: part.clone(), kind: PlanKind::Grid(th) });
                polys.push(part);
                continue;
            }
            // 放射と輪：真ん中の広場から 6 本の道、それを横切る輪
            self.plans.push(Plan { poly: part.clone(), kind: PlanKind::Radial(c) });
            let mut q = vec![part];
            for k in 0..3 {
                let a = th + k as f64 * std::f64::consts::PI / 3.0;
                let d = [a.cos(), a.sin()];
                q = q.into_iter().flat_map(|x| self.cut(x, &[add(c, d, -2.0 * rk), add(c, d, 2.0 * rk)], STREET, None, 0.0)).collect();
            }
            for l in [0.22, 0.5, 0.78, 1.06] {
                let ring: Vec<P2> = (0..=66).map(|k| { let a = th + (k as f64 - 3.0) * std::f64::consts::TAU / 60.0; [c[0] + l * h * a.cos(), c[1] + l * h * a.sin()] }).collect();
                q = q.into_iter().flat_map(|x| self.cut(x, &ring, STREET, None, 0.0)).collect();
            }
            polys.extend(q);
        }
        polys
    }
}

/// 輪の通りの真ん中から城壁の真ん中まで・壁の厚みの半分と空き（m）
pub const WALL_AT: f64 = 8.0;
const WALL: f64 = 3.0;

impl Wall {
    pub fn inside(&self, p: P2) -> bool {
        Poly { v: self.ring[..self.ring.len() - 1].to_vec(), e: vec![] }.contains(p)
    }
}

/// 敷地の一生（region/life.rs）：場所の力（駅・芯に近く、広い通りに面するほど強い）で活性度が動き、
/// 建て替わる敷地は隣とまとまって高い地区になる。両側が栄えた路地は広がる。耐性の高い敷地はそのまま残る
fn evolve(mk: &mut Maker, r: &mut Rng, blocks: &[Quarter], lots: &mut Vec<Lot>, centers: &[(f64, f64, f64)]) {
    let rk = mk.inp.r;
    let works = mk.inp.kind == Kind::Works;
    let mids: Vec<P2> = lots.iter().map(|l| l.poly.center()).collect();
    // 町外れの力が尽きる向き（衰えた街）
    let far = r.uniform(0.0, std::f64::consts::TAU);
    let force: Vec<f64> = lots.iter().zip(&mids).map(|(l, c)| {
        let sta = centers.iter().map(|k| k.2 * (-(k.0 - c[0]).hypot(k.1 - c[1]) / 330.0).exp()).fold(0.0, f64::max);
        let core = 0.45 * (-c[0].hypot(c[1]) / (0.35 * rk)).exp();
        let rank = [0.22, 0.24, 0.1, 0.0][mk.streets[l.street as usize].rank as usize];
        (0.2 + 0.6 * sta + core + rank).min(1.0)
    }).collect();
    for (l, c) in lots.iter_mut().zip(&mids) {
        let g = mk.slope(*c);
        // 寺社・史跡は旧市街に多い。岩の出た急な所も建て替えにくい。木の家は弱い
        let old = l.zone == Zone::Core;
        let hold = if r.random() < if old { 0.035 } else { 0.006 } { 0.95 } else if g[0].hypot(g[1]) > 0.22 { 0.8 } else { r.uniform(0.1, 0.5) };
        l.life = Life::new(if old { 0.4 } else { 0.25 }, hold);
    }
    // 街区ごとの敷地の番号
    let mut own: Vec<Vec<usize>> = vec![vec![]; blocks.len()];
    lots.iter().enumerate().for_each(|(i, l)| own[l.block].push(i));
    for t in 0..life::STEPS {
        let mean: Vec<f64> = own.iter().map(|v| v.iter().map(|&i| lots[i].life.act).sum::<f64>() / v.len().max(1) as f64).collect();
        for (i, l) in lots.iter_mut().enumerate().filter(|x| x.1.zone != Zone::Works) {
            let c = mids[i];
            // 資源の尽きた街：外れから人が減る
            let edge = (c[0] * far.cos() + c[1] * far.sin()) / rk;
            let gone = mk.inp.faded && t >= 7 && edge > 0.25 - 0.06 * (t - 7) as f64;
            l.life.step(if gone { 0.0 } else { force[i] }, mean[l.block], t);
            if mk.shocks.iter().any(|s| s.t == t && dist(s.at, c) < s.r) {
                l.life.shock(t);
            }
        }
    }
    if works {
        return;
    }
    // 建て替え：同じ街区の、どちらも建て替わる隣どうしの敷地をまとめる。耐性の高い敷地は相手にならない
    let grows = |l: &Lot| l.life.built > 0 && l.life.hold < life::KEEP && matches!(l.zone, Zone::Core | Zone::House | Zone::Mid);
    let mut gone = vec![false; lots.len()];
    for v in &own {
        for &i in v {
            if gone[i] || !grows(&lots[i]) {
                continue;
            }
            let most = if lots[i].zone == Zone::Mid { 3200.0 } else { 1500.0 };
            for &j in v {
                if j == i || gone[j] || !grows(&lots[j]) || lots[i].poly.area() + lots[j].poly.area() > most {
                    continue;
                }
                let Some(p) = union(&lots[i].poly, &lots[j].poly) else { continue };
                // 細長い・えぐれた形にはしない
                let (_, a, b, _) = p.obb();
                if p.area() < 0.72 * a * b || a > 3.2 * b {
                    continue;
                }
                let Some((street, yaw)) = facing(&mk.streets, &p) else { continue };
                let life = Life { built: lots[i].life.built.max(lots[j].life.built), ..lots[i].life };
                (lots[i].poly, lots[i].street, lots[i].yaw, lots[i].life) = (p, street, yaw, life);
                gone[j] = true;
            }
        }
    }
    let mut k = 0;
    lots.retain(|_| { k += 1; !gone[k - 1] });
    for l in lots.iter_mut().filter(|l| l.life.built > 0 && l.life.hold < life::KEEP) {
        let (_, a, b, _) = l.poly.obb();
        l.zone = match l.zone {
            Zone::Core | Zone::House if l.poly.area() > 420.0 && b > 16.0 => Zone::Mid,
            Zone::Mid if l.life.built >= 2 && l.life.act > 0.72 && l.poly.area() > 1300.0 && a.min(b) > 26.0 => Zone::Center,
            z => z,
        };
    }
    // 道を広げる：両側の敷地がみな栄え、残す物の無い路地
    for (k, s) in mk.streets.iter_mut().enumerate().filter(|x| x.1.rank == ALLEY) {
        let side: Vec<&Lot> = lots.iter().filter(|l| l.street == k as u32).collect();
        if side.len() >= 3 && side.iter().all(|l| l.life.hold < life::KEEP) && side.iter().map(|l| l.life.act).sum::<f64>() / side.len() as f64 > life::BUILD {
            s.rank = STREET;
        }
    }
}

/// 辺を共有する 2 つの多角形を 1 つに。共有していなければ None
fn union(a: &Poly, b: &Poly) -> Option<Poly> {
    let same = |p: P2, q: P2| dist(p, q) < 0.05;
    let (n, m) = (a.n(), b.n());
    for i in 0..n {
        for j in 0..m {
            // 通りでない辺で、片方の端がそろい、同じ直線の上にある
            if a.e[i] != NONE || b.e[j] != NONE {
                continue;
            }
            let ((p0, p1), (q0, q1)) = (a.edge(i), b.edge(j));
            if !same(p0, q1) || !same(p1, q0) {
                continue;
            }
            let mut out = Poly::default();
            for k in 1..=n {
                let x = (i + k) % n;
                if k < n {
                    out.v.push(a.v[x]);
                    out.e.push(a.e[x]);
                }
            }
            // a の p1 … p0 の手前まで入ったので、p0 から先は b の q1 → … → q0 の手前
            out.v.push(a.v[i]);
            out.e.push(b.e[(j + 1) % m]);
            for k in 2..m {
                let x = (j + k) % m;
                out.v.push(b.v[x]);
                out.e.push(b.e[x]);
            }
            return (out.n() >= 3 && (out.area() - a.area() - b.area()).abs() < 1.0).then_some(out);
        }
    }
    None
}

/// 折れ線の点を、だいたい step m おきに取り直す
pub fn resample(p: &[P2], step: f64) -> Vec<P2> {
    let len: f64 = p.windows(2).map(|w| dist(w[0], w[1])).sum();
    let n = (len / step).ceil().max(1.0) as usize;
    let mut out = vec![p[0]];
    let (mut s, mut k) = (0.0, 1);
    for w in p.windows(2) {
        let l = dist(w[0], w[1]);
        while k < n && k as f64 * len / n as f64 <= s + l {
            out.push(add(w[0], unit(sub(w[1], w[0])), k as f64 * len / n as f64 - s));
            k += 1;
        }
        s += l;
    }
    out.push(p[p.len() - 1]);
    out
}

/// 折れ線を両端で d m まっすぐ延ばす
fn stretch(p: &[P2], d: f64) -> Vec<P2> {
    let n = p.len();
    let mut q = p.to_vec();
    q[0] = add(p[0], unit(sub(p[0], p[1])), d);
    q[n - 1] = add(p[n - 1], unit(sub(p[n - 1], p[n - 2])), d);
    q
}

/// 線 p が線 q と初めて交わる所までの部分
fn until(p: &[P2], q: &[Street]) -> Option<Vec<P2>> {
    let mut out = vec![p[0]];
    for w in p.windows(2) {
        let d = sub(w[1], w[0]);
        let mut best = f64::INFINITY;
        for s in q {
            for v in s.p.windows(2) {
                let f = sub(v[1], v[0]);
                let den = crs(d, f);
                if den.abs() < 1e-9 {
                    continue;
                }
                let t = crs(sub(v[0], w[0]), f) / den;
                let u = crs(sub(v[0], w[0]), d) / den;
                if (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u) {
                    best = best.min(t);
                }
            }
        }
        if best.is_finite() {
            out.push(add(w[0], d, best));
            return Some(out);
        }
        out.push(w[1]);
    }
    None
}

pub fn nearest(p: P2, l: &[P2]) -> P2 {
    l.windows(2).map(|w| {
        let d = sub(w[1], w[0]);
        add(w[0], d, (dot(sub(p, w[0]), d) / dot(d, d).max(1e-12)).clamp(0.0, 1.0))
    }).min_by(|a, b| dist(*a, p).total_cmp(&dist(*b, p))).unwrap()
}

/// 街道の切れ端を網につなぎ、街の端から端までの 1 本と、そこへ T 字で入る道の順に並べる
fn network(r: &mut Rng, rk: f64, old: &[Vec<P2>]) -> Vec<Vec<P2>> {
    let len = |p: &[P2]| p.windows(2).map(|w| dist(w[0], w[1])).sum::<f64>();
    let mut at: Vec<P2> = vec![];
    let mut node = |q: P2| -> usize {
        match at.iter().position(|p| dist(*p, q) < 30.0) {
            Some(k) => k,
            None => {
                at.push(q);
                at.len() - 1
            }
        }
    };
    // 枝 (端, 端, 点)
    let mut es: Vec<(usize, usize, Vec<P2>)> = old.iter().filter(|p| p.len() >= 2).map(|p| (node(p[0]), node(p[p.len() - 1]), p.clone())).collect();
    es.retain(|e| e.0 != e.1);
    if es.is_empty() {
        return default_roads(r, rk);
    }
    let edge = |k: usize| at[k][0].hypot(at[k][1]) > 0.9 * rk;
    let mut seen = vec![false; at.len()];
    let mut out: Vec<Vec<P2>> = vec![];
    while !es.is_empty() {
        // 同じ点を 2 度通らない道をみな調べる：(値打ち, 終わりの点, 枝と向き)
        let mut best: (f64, usize, Vec<(usize, bool)>) = (f64::MIN, 0, vec![]);
        let mut stack: Vec<(usize, Vec<usize>, Vec<(usize, bool)>, f64)> = (0..at.len()).map(|k| (k, vec![k], vec![], 0.0)).collect();
        let mut left = 20_000;
        while let Some((k, vis, path, l)) = stack.pop() {
            left -= 1;
            if left == 0 {
                break;
            }
            if !path.is_empty() {
                let end = |k: usize| if edge(k) { 2 } else if seen[k] { 1 } else { 0 };
                let (a, b) = (end(vis[0]), end(k));
                // 端から端 → 端から先の道 → そのほか
                let v = l + if a == 2 && b > 0 { 1e6 } else if a > 0 && b > 0 { 5e5 } else if a > 0 { 1e5 } else { 0.0 };
                if v > best.0 {
                    best = (v, k, path.clone());
                }
                if seen[k] {
                    continue;
                }
            }
            for (i, e) in es.iter().enumerate() {
                let to = if e.0 == k { e.1 } else if e.1 == k { e.0 } else { continue };
                if !vis.contains(&to) {
                    let (mut v, mut p) = (vis.clone(), path.clone());
                    v.push(to);
                    p.push((i, e.0 == k));
                    stack.push((to, v, p, l + len(&e.2)));
                }
            }
        }
        let (_, end, path) = best;
        let mut line: Vec<P2> = vec![];
        for (i, fwd) in &path {
            let mut p = es[*i].2.clone();
            if !fwd {
                p.reverse();
            }
            if let Some(q) = line.last() {
                if dist(*q, p[0]) < 1.0 {
                    p.remove(0);
                }
            }
            line.extend(p);
            seen[es[*i].0] = true;
            seen[es[*i].1] = true;
        }
        let mut gone: Vec<usize> = path.iter().map(|x| x.0).collect();
        gone.sort_unstable();
        for i in gone.into_iter().rev() {
            es.remove(i);
        }
        if out.is_empty() && !edge(end) {
            // 街で行き止まりの街道しか無い：そのまま先の端まで続ける
            let e = line[line.len() - 1];
            let d = unit(sub(e, *line.iter().rev().find(|q| dist(**q, e) > 120.0).unwrap_or(&line[0])));
            let a = d[1].atan2(d[0]) + r.uniform(-0.3, 0.3);
            let mut s = 10.0;
            while line[line.len() - 1][0].hypot(line[line.len() - 1][1]) < rk && s < 3.0 * rk {
                line.push(add(e, [a.cos(), a.sin()], s));
                s += 10.0;
            }
        }
        out.push(line);
    }
    out
}

/// 折り返している所（似た向きから来た 2 本の街道が芯で出会うと、先まで行って戻る形になる）の先を切り、手前でなめらかにつなぐ
fn untangle(p: &[P2]) -> Vec<P2> {
    const CLOSE: f64 = 35.0;
    const SPAN: usize = 3;
    let mut p = p.to_vec();
    for t in 0..4 {
        if t == 0 && p.windows(2 * SPAN + 1).all(|w| dot(unit(sub(w[SPAN], w[0])), unit(sub(w[2 * SPAN], w[SPAN]))) >= 0.17) {
            break;
        }
        p = resample(&p, 10.0);
        let n = p.len();
        // 前後 30 m の向きの差（余弦）がいちばん小さい所
        let bend = |i: usize| dot(unit(sub(p[i], p[i - SPAN])), unit(sub(p[i + SPAN], p[i])));
        let Some(i) = (SPAN..n.saturating_sub(SPAN)).min_by(|a, b| bend(*a).total_cmp(&bend(*b))).filter(|i| bend(*i) < 0.17) else { break };
        let (mut a, mut b) = (i, i);
        // 行きと帰りが並んで走る間は切る
        while a > SPAN && b + SPAN + 1 < n && (i - a < 2 || dist(p[a], p[b]) < CLOSE) {
            a -= 1;
            b += 1;
        }
        let mut q: Vec<P2> = p[..=a].to_vec();
        q.extend_from_slice(&p[b..]);
        q = resample(&q, 10.0);
        let (lo, hi) = (a.saturating_sub(8).max(1), (a + 12).min(q.len().saturating_sub(1)));
        for _ in 0..25 {
            let o = q.clone();
            for k in lo..hi {
                q[k] = [(o[k - 1][0] + 2.0 * o[k][0] + o[k + 1][0]) / 4.0, (o[k - 1][1] + 2.0 * o[k][1] + o[k + 1][1]) / 4.0];
            }
        }
        p = resample(&q, 10.0);
    }
    p
}

/// 道 p のうち、先の道 st から離れて走る所だけを、両端を先の道につないで返す
fn join(p: &[P2], st: &[Street], rk: f64) -> Vec<Vec<P2>> {
    const NEAR: f64 = 30.0;
    if st.is_empty() {
        return vec![p.to_vec()];
    }
    let to = |q: P2| st.iter().map(|s| nearest(q, &s.p)).min_by(|a, b| dist(*a, q).total_cmp(&dist(*b, q))).unwrap();
    let mut out: Vec<Vec<P2>> = vec![];
    let mut cur: Vec<P2> = vec![];
    // 街の中で切れている端は、いちばん近い先の道まで延ばす
    let loose = |q: P2| q[0].hypot(q[1]) < 0.9 * rk && dist(to(q), q) > NEAR;
    if loose(p[0]) {
        cur.push(to(p[0]));
    }
    for q in p {
        let n = to(*q);
        if dist(n, *q) > NEAR {
            cur.push(*q);
        } else {
            if !cur.is_empty() {
                cur.push(n);
                out.push(std::mem::take(&mut cur));
            }
            cur.push(n);
            // 次の離れた点の手前の、つなぎ目だけを残す
            if cur.len() > 1 {
                cur.remove(0);
            }
        }
    }
    if loose(p[p.len() - 1]) {
        cur.push(to(p[p.len() - 1]));
    }
    if cur.len() > 1 {
        out.push(cur);
    }
    out
}

/// 街道が無い街（街を作らないワールド・地域の計画が無い惑星）の旧道：芯を通る、ゆるく曲がった道
fn default_roads(r: &mut Rng, rk: f64) -> Vec<Vec<P2>> {
    let a0 = r.uniform(0.0, std::f64::consts::TAU);
    let arms = [a0, a0 + std::f64::consts::PI + r.uniform(-0.5, 0.5), a0 + 1.6 + r.uniform(-0.4, 0.4)];
    let arm = |r: &mut Rng, a: f64| -> Vec<P2> {
        let (k, f) = (r.uniform(30.0, 80.0), r.uniform(0.004, 0.007));
        (0..=(rk / 10.0) as usize).map(|i| {
            let s = i as f64 * 10.0;
            let y = k * (s * f).sin() * (s / 200.0).min(1.0);
            [a.cos() * s - a.sin() * y, a.sin() * s + a.cos() * y]
        }).collect()
    };
    let mut first = arm(r, arms[0]);
    first.reverse();
    let b = arm(r, arms[1]);
    first.extend_from_slice(&b[1..]);
    vec![first, arm(r, arms[2])]
}

pub fn build(inp: &Input, r: &mut Rng) -> Town {
    let rk = inp.r;
    let waves = (0..5).map(|_| {
        let (a, l) = (r.uniform(0.0, std::f64::consts::TAU), r.uniform(300.0, 700.0));
        (a.cos() * std::f64::consts::TAU / l, a.sin() * std::f64::consts::TAU / l, r.uniform(0.0, std::f64::consts::TAU))
    }).collect();
    let mut mk = Maker { inp, streets: vec![], waves, fields: vec![], tensor: vec![], plans: vec![], wall: None, shocks: vec![] };
    if inp.kind == Kind::NewYork {
        let (blocks, centers) = manhattan(&mut mk, r);
        return finish(mk, r, blocks, centers);
    }
    let works = inp.kind == Kind::Works;
    let len = |p: &[P2]| p.windows(2).map(|w| dist(w[0], w[1])).sum::<f64>();
    for p in network(r, rk, &inp.old) {
        let p = untangle(&p);
        // 先の道のそばまで来たら、そこへつなぐ
        for p in join(&p, &mk.streets, rk) {
            if len(&p) > 30.0 {
                // 先の道まで延ばした所の、点の飛びを埋める
                let p = if p.windows(2).any(|w| dist(w[0], w[1]) > 30.0) { resample(&p, 10.0) } else { p };
                mk.streets.push(Street { p, rank: OLD });
            }
        }
    }
    // 駅前：線路に沿った通りと、そこから芯へ向かう駅前通り。どちらも先の道に当たったらそこで終わる
    for q in &inp.stations {
        let u = unit([-q[0], -q[1]]);
        let o = add(*q, u, SQUARE);
        if mk.streets.iter().any(|s| line_dist(o, &s.p) < 35.0) {
            continue; // 街道のすぐ横の駅
        }
        let ray = |d: P2, l: f64| -> Vec<P2> {
            let p: Vec<P2> = (0..=(l / 10.0) as usize).map(|k| add(o, d, 10.0 * k as f64)).collect();
            until(&p, &mk.streets).unwrap_or(p)
        };
        let v = [-u[1], u[0]];
        let mut side = ray(v, 2.2 * rk);
        side.reverse();
        side.extend(&ray([-v[0], -v[1]], 2.2 * rk)[1..]);
        side.retain(|p| p[0].hypot(p[1]) < rk + 15.0);
        let main = ray(u, dist(o, [0.0, 0.0]) + 15.0);
        mk.streets.push(Street { p: side, rank: AVENUE });
        if len(&main) > 40.0 {
            mk.streets.push(Street { p: main, rank: AVENUE });
        }
    }
    // 場：旧街道・等高線・岸・駅前の格子と、芯のまわりの放射、ゆらぎの和
    let mut fields: Vec<Source> = (0..mk.streets.len()).filter(|&k| mk.streets[k].rank == OLD).map(Source::Along).collect();
    fields.extend([Source::Contour, Source::Bank]);
    fields.extend(inp.stations.iter().map(|q| Source::Station(*q)));
    fields.extend([Source::Radial([0.0, 0.0], 0.35), Source::Noise]);
    mk.set_fields(fields);
    // 街の縁：街道と駅の向きへ長く伸びる
    let ways: Vec<f64> = mk.streets.iter().flat_map(|s| [s.p[0], s.p[s.p.len() - 1]]).chain(inp.stations.iter().copied()).filter(|q| q[0].hypot(q[1]) > 0.8 * rk).map(|q| q[1].atan2(q[0])).collect();
    let m = 96;
    let outline = Poly {
        v: (0..m).map(|k| {
            let a = k as f64 * std::f64::consts::TAU / m as f64;
            let arm = ways.iter().map(|w| ((a - w).cos().max(0.0)).powi(12)).fold(0.0, f64::max);
            let x = 0.86 + 0.12 * arm + 0.05 * mk.noise([a.cos() * rk, a.sin() * rk]);
            let l = (x * rk).min(rk - 8.0);
            [a.cos() * l, a.sin() * l]
        }).collect(),
        e: vec![NONE; m],
    };
    // 都心：駅のまわり（鉄道が来てから、旧市街の外に新しくできた街）
    let mut centers: Vec<(f64, f64, f64)> = vec![];
    match inp.stations.first() {
        Some(q) => centers.push((q[0] * 1.2, q[1] * 1.2, 1.0)),
        None => {
            let a = r.uniform(0.0, std::f64::consts::TAU);
            centers.push((a.cos() * 0.42 * rk, a.sin() * 0.42 * rk, 1.0));
        }
    }
    for q in inp.stations.iter().take(3) {
        let c = (q[0] * 1.2, q[1] * 1.2, r.uniform(0.55, 0.75));
        if centers.iter().all(|k| (k.0 - c.0).hypot(k.1 - c.1) > 300.0) {
            centers.push(c);
        }
    }
    // 旧道と駅前通りで分ける
    let mut polys = vec![outline];
    for k in 0..mk.streets.len() {
        let p = stretch(&mk.streets[k].p, 4.0);
        let rank = mk.streets[k].rank;
        polys = polys.into_iter().flat_map(|q| mk.cut(q, &p, rank, Some(k as u32), 0.0)).collect();
    }
    if !works {
        mk.shocks = life::shocks(r, rk);
        if inp.walled {
            polys = mk.enclose(r, polys, 0.3 * rk);
        }
        polys = mk.redraw(r, polys, rk);
    }
    // 大通り：場に沿って、長い辺を横切るように二つに分けていく
    let mut supers = vec![];
    let mut todo = polys;
    while let Some(p) = todo.pop() {
        let (u, l, w, _) = p.obb();
        let (big, long) = if works { (40_000.0, 220.0) } else { (75_000.0, 260.0) };
        if p.area() < big || l < long {
            supers.push(p);
            continue;
        }
        let c = seed_in(&p, u, l * r.uniform(-0.06, 0.06));
        let mut ok = false;
        for (want, straight) in [([-u[1], u[0]], false), ([-u[1], u[0]], true)] {
            let path = mk.trace(&p, c, want, straight);
            let n0 = mk.streets.len();
            let q = mk.cut(p.clone(), &path, AVENUE, None, 60f64.min(0.4 * w));
            if q.len() > 1 {
                todo.extend(q);
                ok = true;
                break;
            }
            mk.streets.truncate(n0);
        }
        if !ok {
            supers.push(p);
        }
    }
    supers.sort_by(|a, b| { let (a, b) = (a.center(), b.center()); a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])) });
    let mut blocks = vec![];
    if works {
        supers = factories(&mut mk, supers, &mut blocks);
        centers.clear();
    }
    // 街路と路地
    for p in supers {
        let c = p.center();
        let near = centers.iter().map(|k| (k.0 - c[0]).hypot(k.1 - c[1]) / k.2).fold(f64::INFINITY, f64::min);
        let planned = mk.plans.iter().find(|x| x.poly.contains(c)).map(|x| x.kind);
        let zone = if let Some(k) = planned {
            // 計画の区域：放射の町は戸建てが主、格子は中層
            if matches!(k, PlanKind::Radial(_)) && r.random() < 0.7 { Zone::House } else { Zone::Mid }
        } else if works {
            // 社宅と、門前の商店
            if blocks.iter().any(|b: &Quarter| b.zone == Zone::Mid) { Zone::House } else { Zone::Mid }
        } else if c[0].hypot(c[1]) < CORE * rk || p.v.iter().any(|q| q[0].hypot(q[1]) < 0.05 * rk) {
            // 災害・戦災のあと、格子で建て直された所
            if mk.shocks.iter().any(|x| dist(x.at, c) < x.r) { Zone::Mid } else { Zone::Core }
        } else if !works && near < 260.0 {
            Zone::Center
        } else if r.random() < 0.55 {
            Zone::House
        } else {
            Zone::Mid
        };
        let mut qs = vec![p];
        if zone == Zone::Core {
            // 城壁の中は、もっと細かく割る（高密度）
            qs = if mk.inside(c) { old_quarter_of(&mut mk, r, qs, (1300.0, 2400.0)) } else { old_quarter(&mut mk, r, qs) };
        } else {
            let (pu, pv) = match zone {
                Zone::Center => (84.0, 104.0),
                Zone::Mid => (76.0, 112.0),
                _ => (42.0, 96.0),
            };
            let th = mk.field(c);
            let u = [th.cos(), th.sin()];
            // 長い街区を、大きな区画の長い辺に合わせる
            let (o, ..) = qs[0].obb();
            let u = if dot(u, o).abs() >= std::f64::consts::FRAC_1_SQRT_2 { u } else { [-u[1], u[0]] };
            for (d, pitch, rank) in [(u, pu, STREET), ([-u[1], u[0]], pv, STREET)] {
                // d に平行な線を、横に pitch おきに
                let w = [-d[1], d[0]];
                let vs: Vec<f64> = qs.iter().flat_map(|q| q.v.iter().map(|v| dot(*v, w))).collect();
                let (lo, hi) = (vs.iter().cloned().fold(f64::MAX, f64::min), vs.iter().cloned().fold(f64::MIN, f64::max));
                let n = ((hi - lo) / pitch).round().max(1.0) as i64;
                let step = (hi - lo) / n as f64;
                for k in 1..n {
                    let x = lo + step * k as f64;
                    let m = [w[0] * x, w[1] * x];
                    let path = [add(m, d, -2.0 * rk), add(m, d, 2.0 * rk)];
                    qs = qs.into_iter().flat_map(|q| mk.cut(q, &path, rank, None, 0.45 * pitch)).collect();
                }
            }
        }
        for q in qs {
            blocks.push(Quarter { poly: q, zone });
        }
    }
    finish(mk, r, blocks, centers)
}

/// 街区から公園を選び、敷地に分ける
fn finish(mut mk: Maker, r: &mut Rng, mut blocks: Vec<Quarter>, centers: Vec<(f64, f64, f64)>) -> Town {
    let inp = mk.inp;
    // 公園と、芯の寺社
    let n_core = blocks.iter().filter(|b| b.zone == Zone::Core).count();
    for b in blocks.iter_mut() {
        let k = if b.zone == Zone::Core { 2.0 / n_core.max(1) as f64 } else { 0.035 };
        if b.zone != Zone::Works && r.random() < k {
            b.zone = Zone::Park;
        }
    }
    let (mut lots, mut grids) = (vec![], vec![]);
    for (k, b) in blocks.iter().enumerate() {
        if b.zone == Zone::Works {
            if let Some((street, yaw)) = facing(&mk.streets, &b.poly).filter(|_| b.poly.front() >= 20.0) {
                let foot = footprint(&mk.streets, &b.poly, &b.poly, b.zone, yaw, 2.0, None);
                lots.push(Lot { block: k, poly: b.poly.clone(), zone: b.zone, street, yaw, foot, usage: Use::Plant, grid: None, life: Life::new(0.6, 0.4) });
            }
            continue;
        }
        if b.zone != Zone::Park {
            let dense = if mk.inside(b.poly.center()) { 0.72 } else { 1.0 };
            subdivide(&mk.streets, r, k, b, dense, &mut lots);
        }
    }
    evolve(&mut mk, r, &blocks, &mut lots, &centers);
    // 足もと：建て替わった後の敷地と通りの幅で決める
    // 街区ごとに別々なので、並べて計算する
    let mut parts: Vec<&mut [Lot]> = lots.chunk_by_mut(|a, b| a.block == b.block).collect();
    let made: Vec<Vec<(P2, f64)>> = parts.par_iter_mut().map(|own| {
        let b = &blocks[own[0].block];
        let mut grids = vec![];
        for l in own.iter_mut().filter(|l| !matches!(l.zone, Zone::Core | Zone::House | Zone::Works)) {
            l.foot = footprint(&mk.streets, &b.poly, &l.poly, l.zone, l.yaw, 1.0, None);
        }
        // 戸建て・町家は、街区の中で格子にそろえる
        own.sort_by_key(|l| !matches!(l.zone, Zone::Core | Zone::House));
        let m = own.iter().filter(|l| matches!(l.zone, Zone::Core | Zone::House)).count();
        align(&mk.streets, &b.poly, b.poly.center(), &mut own[..m], &mut grids);
        grids
    }).collect();
    for (own, g) in parts.into_iter().zip(made) {
        own.iter_mut().for_each(|l| l.grid = l.grid.map(|k| k + grids.len()));
        grids.extend(g);
    }
    if let Some(w) = &mk.wall {
        // 城壁の上には建てない
        for l in lots.iter_mut() {
            let (sn, cs) = l.yaw.sin_cos();
            let hit = |f: (f64, f64, f64, f64)| (-4..=4).flat_map(|i| (-4..=4).map(move |j| (i, j))).any(|(i, j)| {
                let (a, b) = (i as f64 / 8.0 * f.2, j as f64 / 8.0 * f.3);
                let q = [f.0 + cs * a + sn * b, f.1 - sn * a + cs * b];
                line_dist(q, &w.ring) < WALL_AT + WALL && !w.inside(q)
            });
            if l.foot.map_or(false, |f| dist([f.0, f.1], [0.0, 0.0]) < 0.5 * inp.r && hit(f)) {
                l.foot = None;
            }
        }
    }
    clear(&mk.streets, &mut lots);
    Town { streets: mk.streets, blocks, lots, grids, relief: inp.relief.clone(), centers, wall: mk.wall, plans: mk.plans, shocks: mk.shocks }
}

/// 工業地帯：大きな区画を線路で分けて工場の街区にし、いちばん外れの、旧道に面した 2 つを社宅の町に残す
fn factories(mk: &mut Maker, supers: Vec<Poly>, blocks: &mut Vec<Quarter>) -> Vec<Poly> {
    let old = |p: &Poly| (0..p.n()).any(|i| p.e[i] != NONE && mk.streets[p.e[i] as usize].rank == OLD);
    let far = |p: &Poly| { let c = p.center(); c[0].hypot(c[1]) };
    let clear = |p: &Poly| { let c = p.center(); mk.inp.rails.iter().all(|l| line_dist(c, l) > 90.0) };
    let mut ix: Vec<usize> = (0..supers.len()).collect();
    ix.sort_by(|a, b| (old(&supers[*b]), clear(&supers[*b])).cmp(&(old(&supers[*a]), clear(&supers[*a]))).then(far(&supers[*b]).total_cmp(&far(&supers[*a]))));
    let home: Vec<usize> = ix.into_iter().take(if supers.len() > 6 { 2 } else { 1 }).collect();
    let mut rest = vec![];
    let rails = mk.inp.rails.clone();
    for (k, p) in supers.into_iter().enumerate() {
        if home.contains(&k) {
            rest.push(p);
            continue;
        }
        let mut qs = vec![p];
        for l in rails.iter().filter(|l| l.len() > 1) {
            for s in [-RAIL_SIDE, RAIL_SIDE] {
                let path = beside(l, s);
                qs = qs.into_iter().flat_map(|q| mk.cut(q, &path, STREET, Some(NONE), 0.0)).collect();
            }
        }
        for q in qs {
            let c = q.center();
            let on = rails.iter().any(|l| l.len() > 1 && line_dist(c, l) < RAIL_SIDE - 1.0);
            let small = q.obb().2 < 40.0 || q.front() < 20.0;
            blocks.push(Quarter { poly: q, zone: if on || small { Zone::Park } else { Zone::Works } });
        }
    }
    rest
}

/// 線路の真ん中から、工場の敷地の境まで（m）
pub const RAIL_SIDE: f64 = 17.0;

/// 折れ線の横 s m の線
fn beside(l: &[P2], s: f64) -> Vec<P2> {
    (0..l.len()).map(|i| {
        let d = unit(sub(l[(i + 1).min(l.len() - 1)], l[i.saturating_sub(1)]));
        add(l[i], [-d[1], d[0]], s)
    }).collect()
}

/// ニューヨーク型の街の、長い向き・短い向きの半分（m）
pub const NY_HALF: P2 = [1240.0, 350.0];

/// ニューヨーク型：海に突き出た端の、不ぞろいな古い町 → 計画した大きな格子。昔の小道が 1 本だけ、格子を斜めに横切って残る
fn manhattan(mk: &mut Maker, r: &mut Rng) -> (Vec<Quarter>, Vec<(f64, f64, f64)>) {
    let wh = NY_HALF[1];
    // 陸の続く所まで：横に切って半分より多く水なら、そこで終わる
    let end = |s: f64| {
        let mut x = 0.0;
        while x < NY_HALF[0] {
            let wet = (-6..=6).filter(|k| mk.inp.relief.wet([s * (x + 20.0), *k as f64 / 6.0 * 0.95 * wh])).count();
            if wet > 5 && x > 500.0 {
                break;
            }
            x += 20.0;
        }
        s * x
    };
    let (xa, xb) = (end(-1.0), end(1.0));
    let (cx, lh) = ((xa + xb) / 2.0, (xb - xa) / 2.0);
    // 小道：先住の人の道のように、ゆるく曲がる
    let (k, f) = (r.uniform(12.0, 26.0), r.uniform(0.004, 0.006));
    let side = if r.random() < 0.5 { 1.0 } else { -1.0 };
    let way: Vec<P2> = (0..=260).map(|i| {
        let x = -lh - 20.0 + i as f64 * (2.0 * lh + 40.0) / 260.0;
        [cx + x, side * (-0.5 * wh + wh * (x + lh) / (2.0 * lh) + k * (x * f).sin())]
    }).collect();
    let n = 120;
    let outline = Poly {
        v: (0..n).map(|k| {
            // 角の丸い長方形（超楕円）
            let a = (k as f64 + 0.5) * std::f64::consts::TAU / n as f64;
            let e = |x: f64| x.signum() * x.abs().powf(0.28);
            let m = 1.0 - 0.03 * (0.5 + 0.5 * mk.noise([a.cos() * lh, a.sin() * lh]));
            [cx + e(a.cos()) * lh * m, e(a.sin()) * wh * m]
        }).collect(),
        e: vec![NONE; n],
    };
    let ends = |p: Vec<P2>| -> Vec<P2> { p.into_iter().filter(|q| (q[0] - cx).abs() < lh + 15.0).collect() };
    mk.streets.push(Street { p: ends(way.clone()), rank: OLD });
    let mut polys = mk.cut(outline, &way, OLD, Some(0), 0.0);
    // 縁の中に収める
    let inside: Vec<P2> = way.iter().copied().filter(|q| polys.iter().any(|p| (0..p.n()).any(|i| { let (a, b) = p.edge(i); p.e[i] == 0 && seg_dist(*q, a, b) < 1.0 }))).collect();
    if inside.len() > 10 {
        mk.streets[0].p = inside;
    }
    let tip = cx - 0.68 * lh;
    let line = |x: f64| vec![[x, -3.0 * wh], [x, 3.0 * wh]];
    polys = polys.into_iter().flat_map(|p| mk.cut(p, &line(tip), AVENUE, None, 0.0)).collect();
    let (low, mut grid): (Vec<Poly>, Vec<Poly>) = polys.into_iter().partition(|p| p.center()[0] < tip);
    let low = old_quarter_of(mk, r, low, (5200.0, 9000.0));
    for z in [-0.5 * wh, 0.0, 0.5 * wh] {
        grid = grid.into_iter().flat_map(|p| mk.cut(p, &[[cx - 3.0 * lh, z], [cx + 3.0 * lh, z]], AVENUE, None, 36.0)).collect();
    }
    let m = ((xb - tip) / 80.0).round();
    for k in 1..m as i64 {
        let x = tip + k as f64 * (xb - tip) / m;
        let rank = if k % 5 == 0 { AVENUE } else { STREET };
        grid = grid.into_iter().flat_map(|p| mk.cut(p, &line(x), rank, None, 26.0)).collect();
    }
    let centers = vec![(cx - 0.8 * lh, 0.0, 1.0), (cx + 0.05 * lh, 0.0, 0.95)];
    let park = |c: P2| c[0] - cx > 0.34 * lh && c[0] - cx < 0.72 * lh && c[1].abs() < 0.5 * wh;
    let mut blocks = vec![];
    for (q, tip) in low.into_iter().map(|q| (q, true)).chain(grid.into_iter().map(|q| (q, false))) {
        let c = q.center();
        let near = centers.iter().map(|k| ((k.0 - c[0]) * 0.8).hypot(k.1 - c[1]) / k.2).fold(f64::INFINITY, f64::min);
        let zone = if !tip && park(c) { Zone::Park } else if tip || near < 340.0 { Zone::Center } else { Zone::Mid };
        blocks.push(Quarter { poly: q, zone });
    }
    (blocks, centers)
}

/// 多角形の中の、長い辺の向きに真ん中から off m ずれた点
fn seed_in(p: &Poly, u: P2, off: f64) -> P2 {
    let c = p.center();
    let q = add(c, u, off);
    if p.contains(q) {
        return q;
    }
    if p.contains(c) {
        return c;
    }
    // 曲がった形：真ん中を通る横の線の、いちばん長く中を通る所
    let w = [-u[1], u[0]];
    let path = [add(c, w, -5000.0), add(c, w, 5000.0)];
    p.pieces(&path).iter().max_by(|a, b| dist(a.a, a.b).total_cmp(&dist(b.a, b.b))).map_or(c, |k| [(k.a[0] + k.b[0]) / 2.0, (k.a[1] + k.b[1]) / 2.0])
}

/// 旧市街：路地で不ぞろいに分ける。路地は先にある道に T 字で当たって止まる
fn old_quarter(mk: &mut Maker, r: &mut Rng, qs: Vec<Poly>) -> Vec<Poly> {
    old_quarter_of(mk, r, qs, (2400.0, 4200.0))
}

fn old_quarter_of(mk: &mut Maker, r: &mut Rng, qs: Vec<Poly>, size: (f64, f64)) -> Vec<Poly> {
    let mut out = vec![];
    let mut todo = qs;
    while let Some(p) = todo.pop() {
        let (u, l, w, _) = p.obb();
        let big = r.uniform(size.0, size.1);
        if p.area() < big || l < 45.0 {
            out.push(p);
            continue;
        }
        let c = seed_in(&p, u, l * r.uniform(-0.12, 0.12));
        // 長い辺を横切る向きから少し傾ける
        let a = r.uniform(-0.18, 0.18);
        let v = [-u[1], u[0]];
        let want = unit([v[0] * a.cos() - v[1] * a.sin(), v[0] * a.sin() + v[1] * a.cos()]);
        let rank = if p.area() > 12_000.0 { STREET } else { ALLEY };
        let path = mk.trace(&p, c, want, r.random() < 0.5);
        let q = mk.cut(p.clone(), &path, rank, None, 18f64.min(0.5 * w));
        if q.len() > 1 { todo.extend(q) } else { out.push(p) }
    }
    out
}

/// 街区を敷地に分ける。どの敷地も通りに面する割り方だけを選ぶ
fn subdivide(streets: &[Street], r: &mut Rng, block: usize, b: &Quarter, dense: f64, out: &mut Vec<Lot>) {
    let rank = |e: u32| if e == NONE { 9 } else { streets[e as usize].rank };
    // 旧街道に面した街区：街道の側を、奥行き 26 m ほどの短冊にする
    let mut todo: Vec<(Poly, bool)> = vec![];
    let mut rest = b.poly.clone();
    if b.zone == Zone::Core || b.zone == Zone::Mid || b.zone == Zone::House {
        if let Some((a, c)) = chord(&rest, |e| rank(e) == OLD).filter(|(a, c)| dist(*a, *c) > 20.0) {
            let d = unit(sub(c, a));
            let m = b.poly.center();
            let mut n = [-d[1], d[0]];
            if dot(sub(m, a), n) < 0.0 {
                n = [-n[0], -n[1]];
            }
            let depth = HALF[OLD as usize] + WALK[OLD as usize] + r.uniform(20.0, 26.0);
            let o = add(a, n, depth);
            if let Some((x, y)) = halve(&rest, o, d) {
                // 街道の側・残りの側
                let (x, y) = if dot(sub(x.center(), a), n) < dot(sub(y.center(), a), n) { (x, y) } else { (y, x) };
                if y.front() > 12.0 && y.obb().2 > 12.0 && x.front() > 12.0 {
                    todo.push((x, true));
                    rest = y;
                }
            } else if b.zone == Zone::Core {
                todo.push((std::mem::take(&mut rest), true));
            }
        }
    }
    if !rest.v.is_empty() {
        todo.push((rest, false));
    }
    while let Some((p, strip)) = todo.pop() {
        // 通りの幅も入れた広さの目標・間口と奥行きの最短
        let (target, min): (f64, f64) = match (strip, b.zone) {
            (true, Zone::Core) => (r.uniform(230.0, 360.0), 8.0),
            (true, _) => (r.uniform(280.0, 460.0), 9.0),
            (_, Zone::Core) => (r.uniform(170.0, 320.0), 9.0),
            (_, Zone::Center) => (r.uniform(1500.0, 3600.0), 24.0),
            (_, Zone::Mid) => (r.uniform(750.0, 1900.0), 18.0),
            _ => (r.uniform(230.0, 330.0), 10.0),
        };
        let target = target * dense;
        let area = p.area();
        let mut cut = None;
        if area > 1.45 * target {
            let (u, l, w, c) = p.obb();
            let v = [-u[1], u[0]];
            // 短冊は、街道に直角な線だけで切る
            let du = if strip { chord(&p, |e| rank(e) == OLD).map_or(u, |(a, c)| unit(sub(c, a))) } else { u };
            let tries = [(du, 0.0), (du, 0.12), (du, -0.12), (du, 0.24), (du, -0.24), (v, 0.0), (v, 0.15), (v, -0.15)];
            let jit = r.uniform(-0.05, 0.05);
            for (axis, off) in tries.into_iter().take(if strip { 5 } else { 8 }) {
                let long = if axis == v { w } else { l };
                let o = add(c, axis, long * (off + jit));
                if let Some((x, y)) = halve(&p, o, [-axis[1], axis[0]]) {
                    let ok = |q: &Poly| q.front() >= min.min(FRONT_MIN + 4.0).max(FRONT_MIN) && q.obb().2 >= min && q.area() > 0.3 * target;
                    if ok(&x) && ok(&y) {
                        cut = Some((x, y));
                        break;
                    }
                }
            }
        }
        match cut {
            Some((x, y)) => {
                todo.push((y, strip));
                todo.push((x, strip));
            }
            None => {
                if p.front() < FRONT_MIN {
                    continue;
                }
                let Some((street, yaw)) = facing(streets, &p) else { continue };
                out.push(Lot { block, poly: p, zone: b.zone, street, yaw, foot: None, usage: Use::Vacant, grid: None, life: Life::default() });
            }
        }
    }
}

/// 条件に合う辺の、いちばん離れた 2 点
fn chord(p: &Poly, f: impl Fn(u32) -> bool) -> Option<(P2, P2)> {
    let q: Vec<P2> = (0..p.n()).filter(|&i| f(p.e[i])).flat_map(|i| { let (a, b) = p.edge(i); [a, b] }).collect();
    let mut best: Option<(f64, P2, P2)> = None;
    for i in 0..q.len() {
        for j in i + 1..q.len() {
            let d = dist(q[i], q[j]);
            if best.map_or(true, |b| d > b.0 + 1e-9) {
                best = Some((d, q[i], q[j]));
            }
        }
    }
    best.map(|b| (b.1, b.2))
}

/// 点 o を通る向き d の直線で 2 つに分ける（いちばん長く中を通る所で）
fn halve(p: &Poly, o: P2, d: P2) -> Option<(Poly, Poly)> {
    let path = [add(o, d, -3000.0), add(o, d, 3000.0)];
    let c = p.pieces(&path);
    let c = c.iter().max_by(|a, b| dist(a.a, a.b).total_cmp(&dist(b.a, b.b)))?;
    let (x, y) = p.split(c, NONE);
    (x.n() >= 3 && y.n() >= 3 && x.area() > 1.0 && y.area() > 1.0).then_some((x, y))
}

/// 面した通りのうち、格がいちばん高い（同じなら長く面した）物と、そちらを向く角度
fn facing(streets: &[Street], p: &Poly) -> Option<(u32, f64)> {
    let mut sides: Vec<(u32, f64)> = vec![];
    for i in 0..p.n() {
        if p.e[i] != NONE {
            let (a, b) = p.edge(i);
            match sides.iter_mut().find(|s| s.0 == p.e[i]) {
                Some(s) => s.1 += dist(a, b),
                None => sides.push((p.e[i], dist(a, b))),
            }
        }
    }
    let most = sides.iter().map(|s| s.1).fold(0.0, f64::max);
    let id = sides.iter().filter(|s| s.1 > 5.0 || s.1 >= most)
        .min_by(|a, b| streets[a.0 as usize].rank.cmp(&streets[b.0 as usize].rank).then(b.1.total_cmp(&a.1)).then(a.0.cmp(&b.0)))?.0;
    // 折れた通りは、いちばん長い辺の向き
    let (a, b) = (0..p.n()).filter(|&i| p.e[i] == id).map(|i| p.edge(i)).max_by(|x, y| dist(x.0, x.1).total_cmp(&dist(y.0, y.1)))?;
    let (a, b) = chord(p, |e| e == id).filter(|c| dist(c.0, c.1) < 60.0 || dist(a, b) < 10.0).unwrap_or((a, b));
    let d = unit(sub(b, a));
    let mut n = [-d[1], d[0]];
    let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
    if dot(sub(p.center(), mid), n) > 0.0 {
        n = [-n[0], -n[1]];
    }
    Some((id, n[0].atan2(n[1])))
}

/// 斜めにかすめる通りなど、街区の外の広い通りにはみ出す建物をやめる
fn clear(streets: &[Street], lots: &mut [Lot]) {
    const CELL: f64 = 40.0;
    let key = |q: P2| ((q[0] / CELL).floor() as i64, (q[1] / CELL).floor() as i64);
    let mut on: std::collections::HashMap<(i64, i64), Vec<(P2, P2, f64)>> = Default::default();
    for s in streets {
        let p = resample(&s.p, 5.0);
        for w in p.windows(2).skip(2).take(p.len().saturating_sub(5)) {
            on.entry(key(w[0])).or_default().push((w[0], w[1], HALF[s.rank as usize]));
        }
    }
    lots.par_iter_mut().for_each(|l| {
        let Some(f) = l.foot else { return };
        let (s, c) = l.yaw.sin_cos();
        let bad = (0..=20).flat_map(|i| (0..=20).map(move |j| (i, j))).filter(|(i, j)| i % 20 == 0 || j % 20 == 0).any(|(i, j)| {
            let (a, b) = ((i as f64 / 20.0 - 0.5) * f.2, (j as f64 / 20.0 - 0.5) * f.3);
            let q = [f.0 + c * a + s * b, f.1 - s * a + c * b];
            let k = key(q);
            (k.0 - 1..=k.0 + 1).any(|x| (k.1 - 1..=k.1 + 1).any(|y| on.get(&(x, y)).into_iter().flatten().any(|(a, b, h)| seg_dist(q, *a, *b) < h - 0.5)))
        });
        if bad {
            l.foot = None;
        }
    });
}

/// 街区の戸建て・町家の向きを、直角にそろう組ごとに 1 つの格子に合わせる
fn align(streets: &[Street], block: &Poly, c: P2, lots: &mut [Lot], grids: &mut Vec<(P2, f64)>) {
    use std::f64::consts::FRAC_PI_2;
    // a から見た b の向きの、直角の倍数を除いた差
    let turn = |a: f64, b: f64| { let d = (b - a) / FRAC_PI_2; (d - d.round()) * FRAC_PI_2 };
    let mut free: Vec<usize> = (0..lots.len()).collect();
    while !free.is_empty() {
        let near = |a: usize| free.iter().filter(|&&b| turn(lots[a].yaw, lots[b].yaw).abs() < TURN).count();
        let mut a = free[0];
        for &k in &free[1..] {
            if near(k) > near(a) {
                a = k;
            }
        }
        let a0 = lots[a].yaw;
        let (mine, rest): (Vec<usize>, Vec<usize>) = free.iter().partition(|&&b| turn(a0, lots[b].yaw).abs() < TURN);
        let yaw = a0 + mine.iter().map(|&b| turn(a0, lots[b].yaw)).sum::<f64>() / mine.len() as f64;
        for b in mine {
            let k = ((lots[b].yaw - yaw) / FRAC_PI_2).round();
            let y = yaw + k * FRAC_PI_2;
            let f = footprint(streets, block, &lots[b].poly, lots[b].zone, y, HOUSE_S, Some(c));
            lots[b].yaw = y;
            lots[b].foot = f;
            lots[b].grid = Some(grids.len());
        }
        grids.push((c, yaw));
        free = rest;
    }
}

/// 敷地に入る、通りを向いたいちばん大きい四角 (x, z, 幅, 奥行き)。s：マス（m）、org：マスをそろえる原点
fn footprint(streets: &[Street], block: &Poly, p: &Poly, zone: Zone, yaw: f64, s: f64, org: Option<P2>) -> Option<(f64, f64, f64, f64)> {
    let front = [yaw.sin(), yaw.cos()];
    let right = [yaw.cos(), -yaw.sin()];
    let us: Vec<f64> = p.v.iter().map(|q| dot(*q, right)).collect();
    let vs: Vec<f64> = p.v.iter().map(|q| dot(*q, front)).collect();
    let (u0, u1) = (us.iter().cloned().fold(f64::MAX, f64::min), us.iter().cloned().fold(f64::MIN, f64::max));
    let (v0, v1) = (vs.iter().cloned().fold(f64::MAX, f64::min), vs.iter().cloned().fold(f64::MIN, f64::max));
    let (u0, v1) = match org {
        Some(o) => {
            let (a, b) = (dot(o, right), dot(o, front));
            (a + ((u0 - a) / s).floor() * s, b + ((v1 - b) / s).ceil() * s)
        }
        None => (u0, v1),
    };
    let (nu, nv) = (((u1 - u0) / s).ceil() as usize, ((v1 - v0) / s).ceil() as usize);
    if nu < 3 || nv < 3 {
        return None;
    }
    // 自分の敷地の境と、街区のまわりの通り（細い隣の敷地ごしの通りも避ける）
    let edges: Vec<(P2, P2, f64)> = (0..p.n()).map(|i| (p, i)).chain((0..block.n()).filter(|&i| block.e[i] != NONE).map(|i| (block, i))).map(|(p, i)| {
        let (a, b) = p.edge(i);
        let c = if p.e[i] == NONE { if org.is_some() { GAP.1 } else { GAP.0 } } else { let k = streets[p.e[i] as usize].rank as usize; HALF[k] + WALK[k] };
        // マスの真ん中から、辺に向いた端までを足す
        let n = unit([a[1] - b[1], b[0] - a[0]]);
        (a, b, c + 0.5 * s * (dot(n, right).abs() + dot(n, front).abs()))
    }).collect();
    // k = 0 が通りの側
    let mut ok = vec![false; nu * nv];
    for i in 0..nu {
        for k in 0..nv {
            let u = u0 + (i as f64 + 0.5) * s;
            let q = add([right[0] * u, right[1] * u], front, v1 - (k as f64 + 0.5) * s);
            ok[i * nv + k] = p.contains(q) && edges.iter().all(|(a, b, c)| seg_dist(q, *a, *b) >= *c);
        }
    }
    let k0 = (0..nv).find(|&k| (0..nu).filter(|&i| ok[i * nv + k]).count() >= 3)?;
    let (wmax, dmax, back) = match zone {
        Zone::Core => (7, 12, 2),
        Zone::House => (7, 6, 3),
        Zone::Center => (56, 50, 8),
        Zone::Works => (110, 100, 6),
        _ => (44, 30, 8),
    };
    let mut best = (0usize, 0, 0, 0, 0);
    for t in k0..(k0 + back).min(nv) {
        let run: Vec<usize> = (0..nu).map(|i| (t..nv).take_while(|&k| ok[i * nv + k]).count().min(dmax)).collect();
        for i in 0..nu {
            let mut d = usize::MAX;
            for j in i..nu.min(i + wmax) {
                d = d.min(run[j]);
                if d < 3 {
                    break;
                }
                let a = (j - i + 1) * d;
                if a > best.0 {
                    best = (a, i, j + 1, t, d);
                }
            }
        }
    }
    let (a, i, j, k, d) = best;
    if a == 0 {
        return None;
    }
    let (w, d) = ((j - i) as f64 * s, d as f64 * s);
    if w < 4.4 || d < 4.4 || (org.is_none() && w.min(d) < 7.0) {
        return None;
    }
    let (u, v) = (u0 + i as f64 * s + w / 2.0, v1 - k as f64 * s - d / 2.0);
    Some((right[0] * u + front[0] * v, right[1] * u + front[1] * v, w, d))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(l: f64) -> Poly {
        Poly { v: vec![[0.0, 0.0], [l, 0.0], [l, l], [0.0, l]], e: vec![NONE; 4] }
    }

    #[test]
    fn split_keeps_area() {
        let p = square(100.0);
        let path = [[-10.0, 30.0], [40.0, 35.0], [60.0, 60.0], [120.0, 70.0]];
        let c = p.pieces(&path);
        assert_eq!(c.len(), 1);
        let (a, b) = p.split(&c[0], 7);
        assert!((a.area() + b.area() - 10_000.0).abs() < 1e-6);
        assert_eq!(a.e.iter().filter(|e| **e == 7).count(), 3);
        // 同じ辺から入って出る線
        let path = [[20.0, -10.0], [30.0, 20.0], [60.0, 20.0], [70.0, -10.0]];
        let c = p.pieces(&path);
        for q in [path.to_vec(), path.iter().rev().copied().collect()] {
            let c = p.pieces(&q);
            let (a, b) = p.split(&c[0], 7);
            assert!((a.area() + b.area() - 10_000.0).abs() < 1e-6, "{} {}", a.area(), b.area());
            assert!(a.area().min(b.area()) < 1000.0);
        }
        assert_eq!(c.len(), 1);
    }

    #[test]
    fn towns_of_many_seeds() {
        let mut events = [0usize; 3];
        for seed in 0..60i64 {
            let mut r = Rng::new(1000 + seed);
            // 平らな所・波打つ所、駅 0〜3
            let (hill, l) = (r.uniform(0.0, 16.0), r.uniform(150.0, 500.0));
            let hill = if seed % 3 == 0 { 0.0 } else { hill };
            let stations: Vec<P2> = (0..seed % 4).map(|k| { let (a, d) = (r.uniform(0.0, 2.0) + 2.0 * k as f64, r.uniform(300.0, 700.0)); [a.cos() * d, a.sin() * d] }).collect();
            let relief = Relief::new(1120.0, |p| p.iter().map(|q| (hill * ((q[0] / l).sin() + (q[1] / l).cos()), false)).collect());
            let t = build(&Input { kind: Kind::Tokyo, rails: vec![], r: 1100.0, old: vec![], stations, relief, walled: seed % 2 == 0, faded: seed % 5 == 0 }, &mut Rng::new(seed));
            assert!(t.blocks.len() > 200 && t.lots.len() > 1500, "種 {seed}：街区 {} 敷地 {}", t.blocks.len(), t.lots.len());
            // 災害に遭った所は建て直され、遭わない街は無い。衰えた街には廃れた区画がある
            let of = |s: life::State| t.lots.iter().filter(|l| l.life.state == s).count();
            events[0] += t.shocks.len();
            events[1] += of(life::State::Rebuilt);
            events[2] += of(life::State::Ruin);
            assert!(!t.shocks.is_empty() && (seed % 5 != 0 || of(life::State::Ruin) > 50), "種 {seed}：廃れた区画 {}", of(life::State::Ruin));
            // 街区を足すと、縁の中の広さになる（重なりも抜けも無い）
            let sum: f64 = t.blocks.iter().map(|b| b.poly.area()).sum();
            assert!(sum > 0.7 * 3.8e6 && sum < 3.8e6, "種 {seed}：広さ {sum}");
            assert!(t.lots.iter().all(|l| l.poly.front() >= FRONT_MIN), "種 {seed}：どの敷地も通りに面する");
            // 辺に付いた番号の通りが、本当にそこを通っている
            for p in t.blocks.iter().map(|b| &b.poly).chain(t.lots.iter().map(|l| &l.poly)) {
                for i in (0..p.n()).filter(|&i| p.e[i] != NONE) {
                    let (a, b) = p.edge(i);
                    let d = line_dist([(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0], &t.streets[p.e[i] as usize].p);
                    assert!(d < 6.5, "種 {seed}：辺 {a:.1?} {b:.1?} と通り {} が {d:.1} m 離れている", p.e[i]);
                }
            }
        }
        println!("災害 {}・建て直した敷地 {}・廃れた敷地 {}", events[0], events[1], events[2]);
        assert!(events[1] > 60, "災害の跡が建て直される {}", events[1]);
    }
}
