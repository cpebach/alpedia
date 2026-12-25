//! 層を重ねた町（X-55）：多層の街（九龍城砦のような）・水上の町・海上リグ。どれも region/decks.rs の同じグラフで育て、
//! 違いは型（Style）の数字だけ：層の数・縦の辺の費用・地面か水面か。
//!
//! - 層の高さは FLOOR m おき。坂や崖では、区画ごとにいちばん下の層が違う（段々に重なる）。上の層は下の層の上に建つ
//! - 家は 5 m の区画ごと。通り・階段の区画には家を建てず、手すりを付ける。階段は 1 区画の中を回って上る
//! - 水の上では、いちばん下の層を杭で支える

use crate::core::paint::mats;
use std::rc::Rc;

use crate::core::buildkit::{anchored, Kit, LightOpt, Vox};
use crate::core::planet::Planet;
use crate::land::region::decks::{Deck, Stack, Town, Use};
use crate::land::region::potential::blend;
use crate::land::region::{potential, Region};
use crate::util::rng::Rng;
use crate::util::v3::{self, M3, V3};

use super::cities::{base_name, name_of, region_of, GenCtx};
use super::citylife;
use super::settlements::sea_near;
use super::types::*;
use super::util::*;

/// 区画の大きさ・層の間の高さ（セル = m）
pub const LOT: i64 = 5;
pub const FLOOR: i64 = 4;
const CLUSTER: usize = 5;
/// 多層の街・水上の町・リグの数の上限
const SLUMS: usize = 3;
const WATERS: usize = 2;

/// 型：違いはこの数字だけ
pub struct Style {
    pub stype: &'static str,
    /// 名前の終わり
    pub end: &'static str,
    /// 1 辺の区画の数・層の数・建てる区画の数
    pub n: usize,
    pub levels: usize,
    pub lots: usize,
    /// 1 つ上の層への縦の辺の費用
    pub up: f64,
    /// 区画の費用の重み：(1, 真ん中からの区画の数, 地面とのすき間 m, 水の深さ m, 乱数)
    pub w: [f64; 5],
    /// 水の上に作るか。作るなら水面からいちばん下の床までの高さ（m）
    pub water: Option<f64>,
    pub walls: &'static [&'static str],
    pub slab: &'static str,
    pub post: &'static str,
}

/// 地面がとても狭く、縦が安い：上へ積み重なる
pub const SLUM: Style = Style { stype: "slum", end: "城砦", n: 15, levels: 6, lots: 430, up: 0.5, w: [0.6, 0.25, 0.3, 0.0, 0.8], water: None,
    walls: &["concrete", "clay", mats::ALU_DARK, "steel", "concrete", mats::ALU_NAVY, "wood", mats::WOOD_RED], slab: "concrete", post: "concrete" };
/// 水の上の杭が安い：横に広がる
pub const WATER: Style = Style { stype: "water", end: "水上街", n: 19, levels: 2, lots: 190, up: 5.0, w: [0.8, 0.05, 0.0, 0.1, 1.6], water: Some(1.4),
    walls: &["wood", "wood", mats::ALU_CREAM, "clay", mats::ALU_BLUE, mats::WOOD_WHITE], slab: "wood", post: "wood" };
/// 油田の上：深さは見ない
pub const RIG: Style = Style { stype: "rig", end: "油田", n: 9, levels: 3, lots: 130, up: 0.8, w: [1.0, 0.1, 0.0, 0.0, 0.2], water: Some(9.0),
    walls: &[mats::ALU_YELLOW, "steel", mats::ALU_WHITE, mats::WOOD_RED, "steel"], slab: "steel", post: mats::ALU_YELLOW };

/// 作る物の設計（街の BlockEntry が共有する）
#[derive(Clone, Debug)]
pub struct Plan {
    pub town: Town,
    /// 区画の地面の高さ（いちばん下の層の床から m）
    pub ground: Vec<f64>,
    /// 区画ごとの、いちばん下の層
    pub base: Vec<usize>,
    pub stype: &'static str,
    walls: &'static [&'static str],
    slab: &'static str,
    post: &'static str,
    /// 店にした (層, 区画)
    shop: Option<(usize, usize)>,
    seed: i64,
}

const NB: [(i64, i64); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

fn walk(u: Use) -> bool {
    matches!(u, Use::Street | Use::Stair)
}

impl Plan {
    fn ij(&self, c: usize) -> (i64, i64) {
        ((c / self.town.n[1]) as i64, (c % self.town.n[1]) as i64)
    }
    /// 区画 c の、通りに面した側
    fn front(&self, k: usize, c: usize) -> Option<(i64, i64)> {
        let (i, j) = self.ij(c);
        NB.into_iter().find(|d| self.town.at(k, i + d.0, j + d.1) == Use::Street).or(NB.into_iter().find(|d| walk(self.town.at(k, i + d.0, j + d.1))))
    }
    /// 家の扉の向き：通りに面した側（階段の区画は段でふさがるので扉を付けない）
    fn door(&self, k: usize, c: usize) -> Option<(i64, i64)> {
        let (i, j) = self.ij(c);
        NB.into_iter().find(|d| self.town.at(k, i + d.0, j + d.1) == Use::Street)
    }
    /// 区画の真ん中（街ローカルの面の座標）
    fn mid(&self, c: usize) -> (f64, f64) {
        let (i, j) = self.ij(c);
        ((i as f64 - self.town.n[0] as f64 / 2.0 + 0.5) * LOT as f64, (j as f64 - self.town.n[1] as f64 / 2.0 + 0.5) * LOT as f64)
    }
    /// 上り口のある階段か（下の層から来る階段の区画には床を張らない）
    fn well(&self, k: usize, c: usize) -> bool {
        k > 0 && self.town.stairs.iter().any(|s| *s == (k - 1, c))
    }
}

/// 階段 1 つの段：(x, z, 高さ, 半分の幅 x, 半分の幅 z)。区画の内側を、入口の側 a から出口の側 b まで回って上る
pub fn flight(a: (i64, i64), b: (i64, i64)) -> Vec<(f64, f64, f64, f64, f64)> {
    let ang = |d: (i64, i64)| match d {
        (1, 0) => 0,
        (0, 1) => 1,
        (-1, 0) => 2,
        _ => 3,
    };
    // 四角い輪（1 辺 4 m）を左回りに。隣の側へは 3/4 周、同じ側へは 1 周
    let turn = match (ang(b) - ang(a) as i32).rem_euclid(4) {
        0 => 4,
        1 => -3,
        t => t,
    };
    let n = 4 * turn.abs();
    let ring = |q: f64| -> (f64, f64) {
        // q：1/4 周で 1。0 は +x の側の真ん中
        let q = q.rem_euclid(4.0);
        let (s, t) = (q.round() as i64 % 4, (q - q.round()) * 4.0);
        match s {
            0 => (2.0, t),
            1 => (-t, 2.0),
            2 => (-2.0, -t),
            _ => (t, -2.0),
        }
    };
    let steps = n * 2;
    (0..=steps).map(|k| {
        let f = k as f64 / steps as f64;
        let (x, z) = ring(ang(a) as f64 + turn as f64 * f);
        (x, z, FLOOR as f64 * f, 0.5, 0.5)
    }).collect()
}

/// 町 1 つを組み立てる。育った区画が少なすぎれば false
pub fn build(city: &mut City, pl: &Planet, d0: V3, face: Option<V3>, st: &Style, rng: &mut Rng) -> bool {
    let pc = pl.center;
    let fr: M3 = frame(d0, face);
    let n = st.n;
    let m = n * n;
    let mid = |c: usize| (((c / n) as f64 - n as f64 / 2.0 + 0.5) * LOT as f64, ((c % n) as f64 - n as f64 / 2.0 + 0.5) * LOT as f64);
    let (r0, w0) = ground(pl, &[d0]);
    // 区画ごとの地面：真ん中と四隅
    let mut dirs = vec![];
    for c in 0..m {
        let (x, z) = mid(c);
        for (a, b) in [(0.0, 0.0), (2.4, 2.4), (2.4, -2.4), (-2.4, 2.4), (-2.4, -2.4)] {
            dirs.push(unit(add(add(scl(d0, r0[0]), scl(fr[0], x + a)), scl(fr[2], z + b))));
        }
    }
    let (gr, wr) = ground(pl, &dirs);
    // 街の面からの高さ（面は平らなので、球の丸みの分を足す）
    let plane = match st.water {
        Some(h) => w0[0] + h,
        None => {
            let mut g: Vec<f64> = (0..m).filter(|&c| { let (x, z) = mid(c); x.hypot(z) < 14.0 }).map(|c| gr[c * 5]).collect();
            g.sort_by(f64::total_cmp);
            g[g.len() / 2] + 0.2
        }
    };
    let at = |k: usize, r: f64| r * dot(dirs[k], d0) - plane;
    let (mut top, mut low, mut wet) = (vec![0.0; m], vec![0.0; m], vec![0.0; m]);
    for c in 0..m {
        let g: Vec<f64> = (0..5).map(|k| at(c * 5 + k, gr[c * 5 + k])).collect();
        top[c] = g.iter().copied().fold(f64::MIN, f64::max);
        low[c] = g.iter().copied().fold(f64::MAX, f64::min);
        wet[c] = (0..5).map(|k| wr[c * 5 + k] - gr[c * 5 + k]).fold(f64::MIN, f64::max);
    }
    let fl = FLOOR as f64;
    // いちばん下の層：床（層の下の板の上）が地面より上になる、最初の層
    let base: Vec<usize> = (0..m).map(|c| {
        let ok = if st.water.is_some() { wet[c] > 0.5 && top[c] < -0.5 } else { wet[c] < 0.0 && low[c] > -9.0 };
        let k = ((top[c] - 0.6) / fl).ceil().max(0.0) as usize;
        if ok && k < st.levels { k } else { usize::MAX }
    }).collect();
    let noise: Vec<f64> = (0..m).map(|_| rng.random()).collect();
    let decks: Vec<Deck> = (0..st.levels).map(|k| Deck {
        level: k as i32,
        up: st.up,
        cost: (0..m).map(|c| {
            if base[c] == usize::MAX || k < base[c] {
                return f64::INFINITY;
            }
            let (x, z) = mid(c);
            let gap = if k == base[c] { (k as f64 * fl - low[c]).max(0.0) } else { 0.0 };
            blend(&[1.0, x.hypot(z) / LOT as f64, gap, wet[c].max(0.0), noise[c]], &st.w)
        }).collect(),
    }).collect();
    let c0 = (n / 2) * n + n / 2;
    if base[c0] == usize::MAX {
        return false;
    }
    let town = Stack { n: [n, n], decks, base: base.clone(), gap: 3 }.build(&[(base[c0], c0)], st.lots);
    let houses: usize = (0..st.levels).map(|k| town.count(k, Use::House)).sum();
    if houses * 5 < st.lots {
        return false;
    }
    let mut p = Plan { town, ground: low, base, stype: st.stype, walls: st.walls, slab: st.slab, post: st.post, shop: None, seed: rng.integers(0, 1 << 30) };
    city.stype = st.stype.into();
    city.style = st.stype.into();
    city.x = madd(pc, d0, plane);
    city.r = v3::eye();
    city.f = Some(fr);
    city.blocks = vec![];
    city.links = vec![];
    city.stairs = vec![];
    let pos = |x: f64, y: f64, z: f64| add(add(scl(fr[0], x), scl(fr[1], y)), scl(fr[2], z));
    // 店：始まりの区画にいちばん近い、下の層の家
    let near = |c: &usize| { let (x, z) = mid(*c); (x.hypot(z) * 100.0) as i64 };
    let k0 = p.base[c0];
    if let Some(c) = (0..m).filter(|&c| p.town.role[k0][c] == Use::House && p.door(k0, c).is_some()).min_by_key(near) {
        if let Some(f) = p.front(k0, c) {
            let (x, z) = mid(c);
            let zf = add(scl(fr[0], f.0 as f64), scl(fr[2], f.1 as f64));
            let bfr = [cross(fr[1], zf), fr[1], zf];
            // 建物はほかの家と同じ（realize の house）。ここでは看板と中身だけ
            let base = pos(x, k0 as f64 * fl + 0.02, z);
            citylife::signboard(city, base, bfr, 1.4, LOT as f64 / 2.0, 2.5, 0, "trader");
            citylife::furnish_shop(city, rng, base, bfr, LOT as f64 - 1.5, LOT as f64 - 1.5, 0, "trader", fl - 1.0);
            p.shop = Some((k0, c));
        }
    }
    // 階段（箱）と、住民
    let step_c = if st.post == "wood" { [0.42, 0.30, 0.18] } else { [0.45, 0.45, 0.47] };
    for &(k, c) in &p.town.stairs {
        let (Some(a), Some(b)) = (p.front(k, c), p.front(k + 1, c)) else { continue };
        let (x, z) = mid(c);
        for (sx, sz, h, ex, ez) in flight(a, b) {
            city.add(pos(x + sx, k as f64 * fl + h - 0.15, z + sz), fr, [ex, 0.15, ez], step_c, None, true, -1, "ground");
        }
    }
    let mut q = 0;
    for k in 0..st.levels {
        for c in 0..m {
            if p.town.role[k][c] == Use::Street {
                q += 1;
                if q % 9 == 1 {
                    let (x, z) = mid(c);
                    citylife::add_npc(city, rng, "citizen", pos(x, k as f64 * fl + 0.05, z), fr[0], fr[1], -1, 1.2);
                }
            }
        }
    }
    let p = Rc::new(p);
    let nc = n.div_ceil(CLUSTER);
    let span = (CLUSTER as i64 * LOT) as f64;
    for ci in 0..nc {
        for cj in 0..nc {
            let any = (0..m).any(|c| c / n / CLUSTER == ci && c % n / CLUSTER == cj && p.town.role.iter().any(|r| r[c] != Use::Void));
            if any {
                let half = n as f64 * LOT as f64 / 2.0;
                city.blocks.push(BlockEntry {
                    bld: -1,
                    kind: BlockKind::Stack { town: p.clone(), ci, cj },
                    origin: Some(pos(ci as f64 * span - half + span / 2.0, 0.0, cj as f64 * span - half + span / 2.0)),
                    radius: span * 0.75 + st.levels as f64 * fl,
                });
            }
        }
    }
    super::blockify::extract(city);
    city.finish();
    city.radius = city.radius.max(super::blockify::extent(city) + 1.0);
    city.lots = p.town.role.iter().map(|r| r.iter().filter(|u| **u != Use::Void).count()).sum();
    true
}

/// 5×5 区画の、全部の層 → (ボクセル, 原点, 回転（列が軸）, セルの大きさ, 名前)。街の行列 r は単位行列で、向きは街の f（行が軸）
pub fn realize(city: &City, p: &Plan, ci: usize, cj: usize) -> Option<(Vec<Vox>, V3, M3, f64, String)> {
    let n = p.town.n;
    let mut k = Kit::new();
    let mut rng = Rng::new(p.seed + (ci * 100 + cj) as i64);
    for i in ci * CLUSTER..((ci + 1) * CLUSTER).min(n[0]) {
        for j in cj * CLUSTER..((cj + 1) * CLUSTER).min(n[1]) {
            let c = i * n[1] + j;
            let (x0, z0) = (((i - ci * CLUSTER) as i64) * LOT, ((j - cj * CLUSTER) as i64) * LOT);
            for l in 0..p.town.role.len() {
                let u = p.town.role[l][c];
                if u != Use::Void {
                    lot(&mut k, p, l, c, (x0, z0), &mut rng);
                }
            }
        }
    }
    let v = k.voxels();
    if v.is_empty() {
        return None;
    }
    let half = [n[0] as f64 * LOT as f64 / 2.0, n[1] as f64 * LOT as f64 / 2.0];
    let span = (CLUSTER as i64 * LOT) as f64;
    let rot = v3::transpose(&city.f?);
    let org = v3::mv(&rot, [ci as f64 * span - half[0], -1.0, cj as f64 * span - half[1]]);
    Some((anchored(&v, 3), org, rot, 1.0, "層の町".into()))
}

/// 1 つの層の 1 区画。床の板はセル y = 0（上の面が層の床）
fn lot(k: &mut Kit, p: &Plan, l: usize, c: usize, (x0, z0): (i64, i64), rng: &mut Rng) {
    let y0 = l as i64 * FLOOR;
    let e = LOT - 1;
    let u = p.town.role[l][c];
    let (i, j) = p.ij(c);
    let fill = |k: &mut Kit, a: [i64; 3], b: [i64; 3], m: &str| {
        k.fill(a[0] as f64, a[1] as f64, a[2] as f64, b[0] as f64, b[1] as f64, b[2] as f64, m);
    };
    // 床（下から階段が上がってくる区画は吹き抜け）
    if !p.well(l, c) {
        fill(k, [x0, y0, z0], [x0 + e, y0, z0 + e], p.slab);
    }
    // 杭・柱：いちばん下の層から地面まで
    if l == p.base[c] {
        let lo = (p.ground[c] - 1.0).floor() as i64;
        if lo < y0 {
            for (a, b) in [(0, 0), (e, 0), (0, e), (e, e)] {
                if p.stype != "rig" || (i + j) % 2 == 0 {
                    fill(k, [x0 + a, lo, z0 + b], [x0 + a, y0 - 1, z0 + b], p.post);
                }
            }
        }
    }
    let top = l + 1 >= p.town.role.len() || p.town.role[l + 1][c] == Use::Void;
    match u {
        Use::House => {
            house(k, p, p.door(l, c), (x0, y0, z0), p.shop == Some((l, c)), rng);
            if top {
                fill(k, [x0, y0 + FLOOR, z0], [x0 + e, y0 + FLOOR, z0 + e], if p.stype == "water" { "clay" } else { p.slab });
                roof(k, p, (x0, y0 + FLOOR + 1, z0), c, rng);
            }
        }
        _ => {
            // 上の層を支える柱と、何も無い側の手すり
            if !top && !p.well(l + 1, c) {
                for (a, b) in [(0, 0), (e, 0), (0, e), (e, e)] {
                    fill(k, [x0 + a, y0 + 1, z0 + b], [x0 + a, y0 + FLOOR - 1, z0 + b], p.post);
                }
            }
            for d in NB.into_iter().filter(|_| u != Use::Stair) {
                let near_ground = (l as i64 * FLOOR) as f64 - near(p, i + d.0, j + d.1) < 1.2;
                if p.town.at(l, i + d.0, j + d.1) != Use::Void || near_ground {
                    continue;
                }
                let (a, b) = match d {
                    (1, 0) => ([e, 0], [e, e]),
                    (-1, 0) => ([0, 0], [0, e]),
                    (0, 1) => ([0, e], [e, e]),
                    _ => ([0, 0], [e, 0]),
                };
                fill(k, [x0 + a[0], y0 + 1, z0 + a[1]], [x0 + b[0], y0 + 1, z0 + b[1]], if p.post == "wood" { "wood" } else { "steel" });
            }
            if u == Use::Street && (i + 2 * j) % 5 == 0 {
                k.light(x0, y0 + 3, z0, &LightOpt { color: Some([1.0, 0.75, 0.42]), name: Some("通りの明かり".into()), ..Default::default() });
            }
        }
    }
}

/// となりの区画の地面の高さ（格子の外はとても低いとみなす）
fn near(p: &Plan, i: i64, j: i64) -> f64 {
    if i < 0 || j < 0 || i >= p.town.n[0] as i64 || j >= p.town.n[1] as i64 { -1e9 } else { p.ground[i as usize * p.town.n[1] + j as usize] }
}

fn house(k: &mut Kit, p: &Plan, front: Option<(i64, i64)>, (x0, y0, z0): (i64, i64, i64), shop: bool, rng: &mut Rng) {
    let e = LOT - 1;
    let wall = p.walls[rng.integers(0, p.walls.len() as i64) as usize];
    let (f0, f1) = ((x0 as f64, z0 as f64), ((x0 + e) as f64, (z0 + e) as f64));
    let (lo, hi) = ((y0 + 1) as f64, (y0 + FLOOR - 1) as f64);
    k.fill(f0.0, lo, f0.1, f1.0, hi, f0.1, wall);
    k.fill(f0.0, lo, f1.1, f1.0, hi, f1.1, wall);
    k.fill(f0.0, lo, f0.1, f0.0, hi, f1.1, wall);
    k.fill(f1.0, lo, f0.1, f1.0, hi, f1.1, wall);
    let y = (y0 + 2) as f64;
    for d in NB {
        // 側ごとの真ん中の線
        let g = |t: i64| match d {
            (1, 0) => ((x0 + e) as f64, (z0 + t) as f64),
            (-1, 0) => (x0 as f64, (z0 + t) as f64),
            (0, 1) => ((x0 + t) as f64, (z0 + e) as f64),
            _ => ((x0 + t) as f64, z0 as f64),
        };
        if Some(d) == front {
            // 店の扉は真ん中（両側が窓）
            let (x, z) = g(if shop { 2 } else { 1 });
            k.door(x, lo, z, x, lo + 1.0, z);
            for t in if shop { &[1, 3][..] } else { &[3][..] } {
                let (x, z) = g(*t);
                k.paint("glass", x, y, z, x, y, z, None);
            }
        } else {
            let (x, z) = g(2);
            k.paint("glass", x, y, z, x, y, z, None);
        }
    }
    if rng.random() < 0.4 {
        k.light(x0 + 2, y0 + 3, z0 + 2, &LightOpt { color: Some([1.0, 0.8, 0.5]), name: Some("家の明かり".into()), ..Default::default() });
    }
}

/// いちばん上の屋根の上の物
fn roof(k: &mut Kit, p: &Plan, (x0, y, z0): (i64, i64, i64), c: usize, rng: &mut Rng) {
    let (i, j) = p.ij(c);
    let (x, z) = ((x0 + 2) as f64, (z0 + 2) as f64);
    match p.stype {
        "slum" => match rng.integers(0, 6) {
            0 => { k.cylinder(x, y as f64, z, 1.2, 2, mats::ALU_BLUE, false); } // 水のタンク
            1 => { k.fill(x, y as f64, z, x, (y + 3) as f64, z, "steel"); } // アンテナ
            2 => { k.fill(x - 1.0, y as f64, z - 1.0, x + 1.0, y as f64, z + 1.0, "wood"); }
            _ => {}
        },
        "rig" => {
            let mid = p.town.n[0] as i64 / 2;
            if (i - mid).abs() + (j - mid).abs() == 1 {
                // 掘削のやぐら
                for (a, b) in [(-2, -2), (2, -2), (-2, 2), (2, 2)] {
                    k.fill(x + a as f64, y as f64, z + b as f64, x + a as f64, (y + 15) as f64, z + b as f64, mats::ALU_YELLOW);
                }
                for q in [4, 9, 15] {
                    k.fill(x - 2.0, (y + q) as f64, z - 2.0, x + 2.0, (y + q) as f64, z - 2.0, "steel");
                    k.fill(x - 2.0, (y + q) as f64, z + 2.0, x + 2.0, (y + q) as f64, z + 2.0, "steel");
                    k.fill(x - 2.0, (y + q) as f64, z - 2.0, x - 2.0, (y + q) as f64, z + 2.0, "steel");
                    k.fill(x + 2.0, (y + q) as f64, z - 2.0, x + 2.0, (y + q) as f64, z + 2.0, "steel");
                }
            } else if rng.random() < 0.35 {
                k.cylinder(x, y as f64, z, 2.0, 4, mats::ALU_WHITE, true);
            }
        }
        _ => {}
    }
}

/// 惑星 pl の、層を重ねた町
pub fn generate(cities: &[City], pl: &Planet, pi: usize, seed: &str, rg: &Region, g: &mut GenCtx) -> Vec<City> {
    let mut out: Vec<City> = vec![];
    if pl.radius < 3000.0 || air_pressure(pl) <= 0.0 {
        return out;
    }
    let r = pl.radius;
    let spawn = unit(sub(g.spawn, pl.center));
    let mut taken: Vec<(V3, f64)> = cities.iter().filter(|c| c.host == pi && c.kind != "orbit").map(|c| (unit(sub(c.x, pl.center)), c.radius)).collect();
    let free = |taken: &[(V3, f64)], d: V3, own: f64| {
        dot(d, spawn) < (400.0 / r).cos() && taken.iter().all(|t| dot(t.0, d) < ((t.1 + own) / r).cos())
    };
    let put = |out: &mut Vec<City>, g: &mut GenCtx, d: V3, face: Option<V3>, st: &Style, tail: String, kind: &str| -> bool {
        let mut rng = rng_of(&format!("stack|{seed}|{tail}"));
        let mut c = City::new(&format!("{}{}-{tail}", pl.id, pi), "", kind, pi);
        if !build(&mut c, pl, d, face, st, &mut rng) {
            return false;
        }
        let mut name = base_name(&name_of(&mut rng, g.used_names, false)) + st.end;
        while g.used_names.contains(&name) {
            name += &rng.integers(2, 99).to_string();
        }
        g.used_names.insert(name.clone());
        c.name = name;
        c.region = region_of(&c, pl);
        c.home = pi;
        out.push(c);
        true
    };
    let ring = |d: V3, m: f64, k: usize| -> Vec<V3> {
        let f = frame(d, None);
        ring_angles(k).into_iter().map(|a| unit(madd(d, add(scl(f[0], a.cos()), scl(f[2], a.sin())), m / r))).collect()
    };
    // 多層の街：大都市のすぐ外の、土地の狭い所
    for (n, (d, rr)) in g.mega.to_vec().into_iter().enumerate().take(SLUMS) {
        let mut cand: Vec<V3> = [450.0, 600.0, 800.0].iter().flat_map(|m| ring(d, rr + m, 24)).collect();
        let key = |d: V3| rg.field.relief[rg.field.grid.nearest(d, None)];
        cand.sort_by(|a, b| key(*a).total_cmp(&key(*b)));
        for q in cand {
            if g.in_mega(q, r) || !free(&taken, q, 160.0) {
                continue;
            }
            let (gr, wr) = ground(pl, &ring(q, 30.0, 8));
            let (a, b) = (super::cities::fmax(&gr), super::cities::fmin(&gr));
            if a - b < 14.0 && (0..8).all(|k| wr[k] < gr[k]) && put(&mut out, g, q, None, &SLUM, format!("q{n}"), "surface") {
                taken.push((q, 60.0));
                break;
            }
        }
    }
    // 海上リグ：油田の山
    for (n, &i) in rg.layers.oil.iter().enumerate() {
        let d = rg.field.grid.d[i];
        if rg.layers.suit(i, &potential::RIG) > 0.0 && free(&taken, d, 200.0) && put(&mut out, g, d, None, &RIG, format!("r{n}"), "deck") {
            taken.push((d, 40.0));
        }
    }
    // 水上の町：港の沖の浅い所
    let mut made = 0;
    for c in cities.iter().filter(|c| c.host == pi && c.stype == "port") {
        if made >= WATERS {
            break;
        }
        let d = unit(sub(c.x, pl.center));
        let cand: Vec<V3> = [130.0, 180.0, 240.0].iter().flat_map(|m| ring(d, *m, 24)).collect();
        let q = cand.into_iter().find(|&q| {
            let mut p = ring(q, 40.0, 8);
            p.push(q);
            let (gr, wr) = ground(pl, &p);
            (0..9).filter(|&k| wr[k] - gr[k] > 1.0 && wr[k] - gr[k] < 14.0).count() >= 8 && wr[8] - gr[8] > 1.5 && sea_near(pl, &[q], 12)[0][2] > 0.2 && free(&taken, q, 70.0)
        });
        if let Some(q) = q {
            let face = unit(madd(sub(d, q), q, -dot(sub(d, q), q)));
            if put(&mut out, g, q, Some(face), &WATER, format!("w{made}"), "deck") {
                taken.push((q, 50.0));
                made += 1;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 階段は、どの入口・出口の組でも、1 段ずつ少し上って出口の側に着く
    #[test]
    fn flights_climb_evenly() {
        for a in NB {
            for b in NB {
                let f = flight(a, b);
                let (s, e) = (f[0], f[f.len() - 1]);
                assert!((s.0 - 2.0 * a.0 as f64).abs() < 0.1 && (s.1 - 2.0 * a.1 as f64).abs() < 0.1, "{a:?} {s:?}");
                assert!((e.0 - 2.0 * b.0 as f64).abs() < 0.1 && (e.1 - 2.0 * b.1 as f64).abs() < 0.1, "{b:?} {e:?}");
                assert!((e.2 - FLOOR as f64).abs() < 1e-9);
                for w in f.windows(2) {
                    assert!(w[1].2 - w[0].2 <= 0.36 && (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1) < 0.8, "{a:?} {b:?} {w:?}");
                }
            }
        }
    }
}
