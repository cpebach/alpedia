//! 地域の計画の場：惑星全体の格子に、傾き・川・海・山のふもとを書き込む。

use crate::core::planet::Planet;
use crate::mods::megalopolis::np::{lerp, unit};
use crate::mods::megalopolis::plan as P;
use crate::mods::megalopolis::transit::{self, Grid};
use crate::util::v3::V3;

/// 川の線を探すとき、辺をいくつに分けるか
const PARTS: usize = 4;
/// 川の線の点を絞る回数（420 m / 4 / 2^7 = 1 m）
const HALVINGS: usize = 7;
/// ふもと：2 つ先までの格子の点に、これより高い所がある（m）
const FOOT_RISE: f64 = 60.0;
/// ふもと：自分のまわりはこれより平ら（m）
const FOOT_FLAT: f64 = 25.0;

pub struct Field {
    pub grid: Grid,
    /// 向きの無い辺（a < b）
    pub ends: Vec<(usize, usize)>,
    pub len: Vec<f64>,
    /// 辺の途中の地面の凹凸（m）
    pub rough: Vec<f64>,
    /// 川を渡る辺
    pub cross: Vec<bool>,
    /// 入り江・湖を渡る辺（両端は陸で、途中に川でない水がある）
    pub inlet: Vec<bool>,
    /// 点ごとの (となりの点, 辺)
    pub adj: Vec<Vec<(u32, u32)>>,
    /// 点ごとの、となりとの高さの差のいちばん大きい物（m）
    pub relief: Vec<f64>,
    pub by_river: Vec<bool>,
    pub by_sea: Vec<bool>,
    pub foot: Vec<bool>,
    /// 地形の名所（石柱の林など）の中
    pub landmark: Vec<bool>,
}

impl Field {
    pub fn new(pl: &Planet) -> Field {
        let grid = Grid::new(pl);
        let n = grid.d.len();
        let (mut ends, mut len, mut rough, mut inlet) = (vec![], vec![], vec![], vec![]);
        let mut adj: Vec<Vec<(u32, u32)>> = vec![vec![]; n];
        for e in 0..grid.nb_a.len() {
            let (a, b) = (grid.nb_a[e], grid.nb_b[e]);
            if a < b {
                let k = ends.len() as u32;
                adj[a].push((b as u32, k));
                adj[b].push((a as u32, k));
                ends.push((a, b));
                len.push(grid.length[e]);
                rough.push(grid.earth[e]);
                inlet.push(grid.wet_mid[e]);
            }
        }
        let cross = river_crossings(pl, &grid, &ends);
        for (e, x) in inlet.iter_mut().enumerate() {
            *x &= !cross[e];
        }
        let sea = crate::mods::city::util::defn_f(pl, "sea_level", 0.0);
        let mut f = Field { relief: vec![0.0; n], by_river: vec![false; n], by_sea: vec![false; n], foot: vec![false; n],
                            landmark: transit::landmark_mask(pl, &grid.d), grid, ends, len, rough, cross, inlet, adj };
        let up1: Vec<f64> = (0..n).map(|i| f.adj[i].iter().map(|&(j, _)| f.grid.h[j as usize]).fold(f.grid.h[i], f64::max)).collect();
        for i in 0..n {
            let mut up2 = up1[i];
            for &(j, e) in &f.adj[i] {
                let j = j as usize;
                up2 = up2.max(up1[j]);
                f.by_river[i] |= f.cross[e as usize];
                if f.grid.water[j] {
                    // 海は水面が海面の高さの水（湖・池は入らない）
                    f.by_sea[i] |= (f.grid.wl[j] - sea).abs() < 1.0;
                } else {
                    f.relief[i] = f.relief[i].max((f.grid.h[j] - f.grid.h[i]).abs());
                }
            }
            f.foot[i] = f.relief[i] < FOOT_FLAT && up2 - f.grid.h[i] > FOOT_RISE;
        }
        f
    }

    pub fn other(&self, e: usize, i: usize) -> usize {
        let (a, b) = self.ends[e];
        if a == i { b } else { a }
    }
}

/// 辺ごとに、川を渡るか。川の線（river_side の符号が変わる所）を絞り、そこに水があるかを 1 点だけ調べる
pub fn river_crossings(pl: &Planet, grid: &Grid, ends: &[(usize, usize)]) -> Vec<bool> {
    let mut out = vec![false; ends.len()];
    let v = pl.shape().river_side(&grid.d);
    if v.is_empty() {
        return out;
    }
    let dry: Vec<usize> = (0..ends.len()).filter(|&k| !grid.water[ends[k].0] && !grid.water[ends[k].1]).collect();
    let mids: Vec<V3> = dry.iter().flat_map(|&k| {
        let (a, b) = ends[k];
        (1..PARTS).map(move |q| unit(lerp(grid.d[a], grid.d[b], q as f64 / PARTS as f64)))
    }).collect();
    let vm = pl.shape().river_side(&mids);
    let (mut lo, mut hi, mut of) = (vec![], vec![], vec![]);
    for (n, &k) in dry.iter().enumerate() {
        let (a, b) = ends[k];
        let m = n * (PARTS - 1);
        let at = |q: usize| if q == 0 { (grid.d[a], v[a]) } else if q == PARTS { (grid.d[b], v[b]) } else { (mids[m + q - 1], vm[m + q - 1]) };
        for q in 0..PARTS {
            let (x, y) = (at(q), at(q + 1));
            if (x.1 < 0.0) != (y.1 < 0.0) {
                let (l, h) = if x.1 < 0.0 { (x.0, y.0) } else { (y.0, x.0) };
                lo.push(l);
                hi.push(h);
                of.push(k);
            }
        }
    }
    for _ in 0..HALVINGS {
        let mid: Vec<V3> = lo.iter().zip(&hi).map(|(a, b)| unit(lerp(*a, *b, 0.5))).collect();
        for (i, s) in pl.shape().river_side(&mid).into_iter().enumerate() {
            if s < 0.0 { lo[i] = mid[i] } else { hi[i] = mid[i] }
        }
    }
    let (g, w) = P::ground(pl, &lo);
    for i in 0..lo.len() {
        if w[i] > g[i] + 0.2 {
            out[of[i]] = true;
        }
    }
    out
}
