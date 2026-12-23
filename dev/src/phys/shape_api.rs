//! 惑星の地形（PlanetShape）：planet.rs の形に、中心（公転で動く）・掘削跡・水の満ちた掘削跡をまとめたもの。
//!
//! 中身は RwLock で守ってあるので、`Arc<PlanetShape>` にして別のスレッドから同時に使える（Send + Sync）。
//! 方向・点の並びは `[f64; 3]` の行で受け取り、行ごとの値を返す。数が多いときは並列に計算する。

use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use rayon::prelude::*;

use crate::phys::body::PlanetCtx;
use crate::phys::features;
use crate::phys::pave;
use crate::phys::planet::{self, flood_depth, CaveDeco};

/// make_volcanoes の火口の割合（半径に対する火口の半径）のふつうの値
pub const VOLCANO_CRATER: f64 = 0.16;
/// make_volcanoes の火口の深さの割合（高さに対する深さ）のふつうの値
pub const VOLCANO_DEPTH: f64 = 0.22;
/// sdf_grad の差分の幅のふつうの値（m）
pub const SDF_EPS: f64 = 0.05;

/// 地球型の惑星の値。
/// 池・洞窟の配置は読み込み時に作って渡す。range_*・rivers・relief・features は無ければ 0・空（Default）
#[derive(Clone, Debug, Default)]
pub struct EarthParams {
    /// 海面の高さ（m。地表の半径からの差）
    pub sea: f64,
    pub mountain_h: f64,
    pub hill_h: f64,
    /// 出現地点のまわりの平らな所の半径（m）
    pub flat_r: f64,
    /// 出現地点の高さ（m）
    pub spawn_h: f64,
    /// 池：中心の向き・半径・深さ・水面
    pub ponds_dir: Vec<[f64; 3]>,
    pub ponds_rad: Vec<f64>,
    pub ponds_depth: Vec<f64>,
    pub ponds_level: Vec<f64>,
    /// 洞窟のカプセル：両端 a・b と、それぞれの半径
    pub cave_a: Vec<[f64; 3]>,
    pub cave_b: Vec<[f64; 3]>,
    pub cave_ra: Vec<f64>,
    pub cave_rb: Vec<f64>,
    /// 洞窟の格子の升目の大きさ（m）
    pub cell: f64,
    /// 洞窟の格子：升目の鍵 ck・ccap の中の範囲 cstart..cend（同じ長さ）、ccap：洞窟の番号の並び
    pub ck: Vec<i64>,
    pub cstart: Vec<i64>,
    pub cend: Vec<i64>,
    pub ccap: Vec<i64>,
    /// 出現地点のそばの山脈：出現地点からの距離・幅・高さ（m。幅 0 なら無し、高さ 0 なら mountain_h）
    pub range_dist: f64,
    pub range_w: f64,
    pub range_h: f64,
    /// 地形の名所（features_from_rows で平らな並びからも作れる）
    pub features: Vec<features::Feature>,
    /// 川（0 で無し、1 がふつう。川の幅の倍率）
    pub rivers: f64,
    /// 起伏（0 で無し、1 がふつう）
    pub relief: f64,
}

/// 地形の名所を平らな並びから作る：kinds（種類の番号 (N,)）と vals（(N, 12)：中心・e1・e2・半径・高さ・乱数の種）
pub fn features_from_rows(kinds: &[i64], vals: &[f64]) -> Result<Vec<features::Feature>, String> {
    if vals.len() != kinds.len() * 12 {
        return Err("feat の大きさが合いません".into());
    }
    let mut out = Vec::with_capacity(kinds.len());
    for (i, &kk) in kinds.iter().enumerate() {
        let v = &vals[i * 12..i * 12 + 12];
        let kind = features::Kind::from_index(kk).ok_or_else(|| format!("名所の種類 {kk} がありません"))?;
        out.push(features::Feature { kind, dir: [v[0], v[1], v[2]], e1: [v[3], v[4], v[5]], e2: [v[6], v[7], v[8]],
                                     radius: v[9], height: v[10], seed: v[11] as i64 });
    }
    Ok(out)
}

impl EarthParams {
    fn into_earth(self) -> Result<planet::Earth, String> {
        let n = self.ck.len();
        if self.cstart.len() != n || self.cend.len() != n {
            return Err("洞窟の格子（ck・cstart・cend）の数が違います".into());
        }
        let ncap = self.cave_ra.len();
        if self.cave_a.len() != ncap || self.cave_b.len() != ncap || self.cave_rb.len() != ncap {
            return Err("洞窟のカプセルの数が違います".into());
        }
        let np = self.ponds_dir.len();
        if self.ponds_rad.len() != np || self.ponds_depth.len() != np || self.ponds_level.len() != np {
            return Err("池の数が違います".into());
        }
        if self.ccap.iter().any(|&x| x < 0 || x as usize >= ncap) {
            return Err("洞窟の番号が範囲外です".into());
        }
        let cap: Vec<usize> = self.ccap.iter().map(|&x| x as usize).collect();
        let mut index = HashMap::with_capacity(n);
        for i in 0..n {
            let (s, e) = (self.cstart[i], self.cend[i]);
            if s < 0 || e < s || e as usize > cap.len() {
                return Err("洞窟の格子の範囲が ccap の外です".into());
            }
            index.insert(self.ck[i], (s as usize, e as usize));
        }
        Ok(planet::Earth {
            sea: self.sea,
            mountain_h: self.mountain_h,
            hill_h: self.hill_h,
            flat_r: self.flat_r,
            spawn_h: self.spawn_h,
            ponds_dir: self.ponds_dir,
            ponds_rad: self.ponds_rad,
            ponds_depth: self.ponds_depth,
            ponds_level: self.ponds_level,
            cave_a: self.cave_a,
            cave_b: self.cave_b,
            cave_ra: self.cave_ra,
            cave_rb: self.cave_rb,
            cell: self.cell,
            cave_index: index,
            cave_cap: cap,
            range_dist: self.range_dist,
            range_w: self.range_w,
            range_h: self.range_h,
            features: self.features,
            rivers: self.rivers,
            relief: self.relief,
        })
    }
}

/// 惑星のこのティックの値（PlanetShape::ctx で PlanetCtx にする）。Default は大気なし・公転なし
#[derive(Clone, Copy, Debug)]
pub struct PlanetParams {
    /// 地形の外枠の半径（これより遠い点は地面を調べない）
    pub bound: f64,
    /// 距離場の傾きの上限の逆数（球面行進の歩幅の倍率）
    pub lipschitz: f64,
    /// 重力定数 × 質量
    pub gm: f64,
    pub radius: f64,
    pub has_water: bool,
    /// 地表の空気の密度（kg/m³。0 で大気なし）と、密度が 1/e になる高さ（m）
    pub air: f64,
    pub air_h: f64,
    /// 公転：影響圏の半径（0 で公転なし）と、惑星の加速度
    pub soi: f64,
    pub acc: [f64; 3],
}

impl Default for PlanetParams {
    fn default() -> Self {
        PlanetParams { bound: 0.0, lipschitz: 1.0, gm: 0.0, radius: 0.0, has_water: false, air: 0.0, air_h: 1.0, soi: 0.0, acc: [0.0; 3] }
    }
}

/// 惑星の地形
pub struct PlanetShape {
    pub shape: Arc<planet::Shape>,
    /// 中心（公転で動く。L-08）
    center: RwLock<[f64; 3]>,
    /// 掘削跡（惑星ローカルの [x, y, z, 半径]）
    craters: RwLock<Vec<[f64; 4]>>,
    /// 水の満ちた掘削跡（惑星ローカルの [x, y, z, 半径, 水面の半径]）
    floods: RwLock<Vec<[f64; 5]>>,
}

/// 点の数が多いときだけ並列にする
fn map_points<T: Send, F: Fn([f64; 3]) -> T + Sync + Send>(pts: &[[f64; 3]], f: F) -> Vec<T> {
    if pts.len() >= 512 {
        pts.par_iter().map(|&c| f(c)).collect()
    } else {
        pts.iter().map(|&c| f(c)).collect()
    }
}

#[inline]
fn sub3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

impl PlanetShape {
    /// radius・amp・freq・seed：球の地形の値。earth：地球型のときの値（None なら球に起伏をつけただけ）
    pub fn new(radius: f64, amp: f64, freq: f64, seed: i64, center: [f64; 3], earth: Option<EarthParams>) -> Result<Self, String> {
        let e = match earth {
            None => None,
            Some(p) => Some(p.into_earth()?),
        };
        Ok(PlanetShape {
            shape: Arc::new(planet::Shape::new(radius, amp, freq, seed, e)),
            center: RwLock::new(center),
            craters: RwLock::new(Vec::new()),
            floods: RwLock::new(Vec::new()),
        })
    }

    /// 物理に渡す、このティックの惑星の値（中心・掘削跡・水の満ちた掘削跡を写す）
    pub fn ctx(&self, p: &PlanetParams) -> PlanetCtx {
        PlanetCtx {
            shape: self.shape.clone(),
            center: self.center(),
            craters: self.craters(),
            floods: self.floods(),
            bound: p.bound,
            lipschitz: p.lipschitz,
            gm: p.gm,
            radius: p.radius,
            has_water: p.has_water,
            air: p.air,
            air_h: p.air_h,
            soi: p.soi,
            acc: p.acc,
        }
    }

    fn put_pave(&self, key: String, p: pave::Pave) {
        self.shape.paving.write().unwrap().edit(|v| {
            v.retain(|(k, _)| *k != key);
            v.push((key, p));
        });
    }

    /// 中心
    pub fn center(&self) -> [f64; 3] {
        *self.center.read().unwrap()
    }
    /// 中心を動かす（公転）
    pub fn set_center(&self, center: [f64; 3]) {
        *self.center.write().unwrap() = center;
    }
    /// 掘削跡（惑星ローカルの [x, y, z, 半径]）の写し
    pub fn craters(&self) -> Vec<[f64; 4]> {
        self.craters.read().unwrap().clone()
    }
    /// 掘削跡を入れ替える
    pub fn set_craters(&self, craters: &[[f64; 4]]) {
        *self.craters.write().unwrap() = craters.to_vec();
    }
    /// 水の満ちた掘削跡の写し
    pub fn floods(&self) -> Vec<[f64; 5]> {
        self.floods.read().unwrap().clone()
    }
    /// 水の満ちた掘削跡を入れ替える（[x, y, z, 半径, 水面の半径] の並び）
    pub fn set_floods(&self, floods: &[[f64; 5]]) {
        *self.floods.write().unwrap() = floods.to_vec();
    }

    /// 掘削跡ごとの、満ちる水面の半径（水が来ない穴は -inf）。海・池の水面に触れている穴から、
    /// 重なっている穴へ、底が水面より低い限り広がる（水の無い惑星では全部 -inf）
    pub fn flood_targets(&self) -> Vec<f64> {
        let cr = self.craters();
        let n = cr.len();
        if self.shape.earth.is_none() || n == 0 {
            return vec![f64::NEG_INFINITY; n];
        }
        let mut lvl = vec![f64::NEG_INFINITY; n];
        for (i, c) in cr.iter().enumerate() {
            let rc = (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt().max(1e-9);
            let u = [c[0] / rc, c[1] / rc, c[2] / rc];
            let rf = if u[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
            let mut t1 = [u[1] * rf[2] - u[2] * rf[1], u[2] * rf[0] - u[0] * rf[2], u[0] * rf[1] - u[1] * rf[0]];
            let l1 = (t1[0] * t1[0] + t1[1] * t1[1] + t1[2] * t1[2]).sqrt();
            t1 = [t1[0] / l1, t1[1] / l1, t1[2] / l1];
            let t2 = [u[1] * t1[2] - u[2] * t1[1], u[2] * t1[0] - u[0] * t1[2], u[0] * t1[1] - u[1] * t1[0]];
            // 穴の縁から 0.75 m 以内に海・池の水があれば、しみ出して満ちる（内側の輪と外側の輪で調べる）
            let mut dirs = vec![u];
            for a in [(c[3] * 0.6) / rc, (c[3] + 0.75) / rc] {
                for k in 0..12 {
                    let th = k as f64 * std::f64::consts::TAU / 12.0;
                    let v = [u[0] + (t1[0] * th.cos() + t2[0] * th.sin()) * a, u[1] + (t1[1] * th.cos() + t2[1] * th.sin()) * a,
                             u[2] + (t1[2] * th.cos() + t2[2] * th.sin()) * a];
                    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
                    dirs.push([v[0] / l, v[1] / l, v[2] / l]);
                }
            }
            for d in dirs {
                let s = self.shape.sample(d);
                if s[1] > s[0] {
                    lvl[i] = lvl[i].max(s[1]);
                }
            }
        }
        // 重なっている穴へ広げる（底が水面より低い穴だけを通って）
        let bottom: Vec<f64> = cr.iter().map(|c| (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt() - c[3]).collect();
        let mut queue: Vec<usize> = (0..n).filter(|&i| lvl[i] > bottom[i]).collect();
        while let Some(i) = queue.pop() {
            for j in 0..n {
                if j == i || lvl[j] >= lvl[i] || bottom[j] >= lvl[i] {
                    continue;
                }
                let d = [cr[i][0] - cr[j][0], cr[i][1] - cr[j][1], cr[i][2] - cr[j][2]];
                if (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() < (cr[i][3] + cr[j][3]) * 0.98 {
                    lvl[j] = lvl[i];
                    queue.push(j);
                }
            }
        }
        (0..n).map(|i| if lvl[i] > bottom[i] { lvl[i] } else { f64::NEG_INFINITY }).collect()
    }

    /// 単位方向 → タイルから引いた [地表半径, 水面半径]
    pub fn sample(&self, dirs: &[[f64; 3]]) -> Vec<[f64; 2]> {
        map_points(dirs, |p| self.shape.sample(p))
    }

    /// 火山を作る（A-13。まだ作っていなければ。作ったあとの数を返す）。r・h：半径・高さの範囲（m）、
    /// crater・depth：火口の割合（ふつうは VOLCANO_CRATER・VOLCANO_DEPTH）
    pub fn make_volcanoes(&self, n: usize, r: (f64, f64), h: (f64, f64), crater: f64, depth: f64) -> usize {
        self.shape.make_volcanoes(n, r, h, crater, depth)
    }

    /// 火山の一覧 [(向き, 半径, 高さ, 火口の半径)]
    pub fn volcanoes(&self) -> Vec<([f64; 3], f64, f64, f64)> {
        self.shape.volcano_list()
    }

    /// 単位方向 → 火山の地面 [硫黄の出やすさ, 黒い岩, 火口の底の溶岩]
    pub fn volcano_paint(&self, dirs: &[[f64; 3]]) -> Vec<[f64; 3]> {
        dirs.iter().map(|q| self.shape.volcano_paint(*q)).collect()
    }

    /// sample と同じ値。ただしタイルが無い所はタイルを作らずに直接計算する（見た目用。X-15）
    pub fn sample_quick(&self, dirs: &[[f64; 3]]) -> Vec<[f64; 2]> {
        self.shape.sample_quick(dirs)
    }

    /// 単位方向 → タイルに入れる値そのもの [地表半径, 水面半径]（補間しない）
    pub fn tile_values(&self, dirs: &[[f64; 3]]) -> Vec<[f64; 2]> {
        self.shape.tile_values(dirs)
    }

    /// 単位方向 → 補間しない地表の半径
    pub fn surface_radius_exact(&self, dirs: &[[f64; 3]]) -> Vec<f64> {
        self.shape.surface_radius_exact(dirs)
    }

    /// 地球型：池を除いた高さと川の水面 [高さ, 川の水面]（遠景で高さと川を 1 回で。A-29）
    pub fn height_rw(&self, dirs: &[[f64; 3]]) -> Result<Vec<[f64; 2]>, String> {
        let e = self.shape.earth.as_ref().ok_or("地球型ではありません")?;
        Ok(dirs.par_iter().map(|&d| {
            let (h, w) = self.shape.height_full(e, d);
            [h, w]
        }).collect())
    }

    /// 川の線のどちら側か（符号が変わる所が川の線）。川の無い惑星では空
    pub fn river_side(&self, dirs: &[[f64; 3]]) -> Vec<f64> {
        match self.shape.earth.as_ref() {
            Some(e) if e.rivers > 0.0 => dirs.par_iter().map(|&d| self.shape.river_side(d)).collect(),
            _ => vec![],
        }
    }

    /// 地球型：池を除いた高さ
    pub fn height0(&self, dirs: &[[f64; 3]]) -> Result<Vec<f64>, String> {
        let e = self.shape.earth.as_ref().ok_or("地球型ではありません")?;
        Ok(map_points(dirs, |p| self.shape.height0(e, p)))
    }

    /// 舗装の面を置く（同じ key は入れ替え）。d・e1・e2：中心の向きと地表の軸、(x0, z0)：マス目の角（m）、
    /// codes：nx×nz の u8（x が外側の並び。0 は塗らない、k は pal の k-1 番の色）
    #[allow(clippy::too_many_arguments)]
    pub fn set_pave_grid(&self, key: &str, d: [f64; 3], e1: [f64; 3], e2: [f64; 3], x0: f64, z0: f64, cell: f64, nx: usize, nz: usize,
                         codes: Vec<u8>, pal: Vec<[f64; 3]>) -> Result<(), String> {
        if codes.len() != nx * nz || !(cell > 0.0) {
            return Err("set_pave_grid: マスの数が違います".into());
        }
        let g = pave::Grid::new(d, e1, e2, x0, z0, cell, nx, nz, codes, pal, self.shape.radius);
        self.put_pave(key.to_string(), pave::Pave::Grid(g));
        Ok(())
    }

    /// 舗装の帯を置く：pts は地表に沿った折れ線の向き（単位ベクトル）、half：幅の半分 m、edge：ぼかす幅 m
    pub fn set_pave_strip(&self, key: &str, pts: &[[f64; 3]], half: f64, edge: f64, rgb: [f64; 3]) -> Result<(), String> {
        if pts.len() < 2 {
            return Err("set_pave_strip: 点が足りません".into());
        }
        let s = pave::Strip::new(pts.to_vec(), half, edge, rgb, self.shape.radius);
        self.put_pave(key.to_string(), pave::Pave::Strip(s));
        Ok(())
    }

    /// 舗装を外す（key が prefix で始まる物すべて）
    pub fn clear_pave(&self, prefix: &str) {
        self.shape.paving.write().unwrap().edit(|v| v.retain(|(k, _)| !k.starts_with(prefix)));
    }

    /// 舗装 [r, g, b, 重み]（重み 0 は舗装していない）
    pub fn pave_at(&self, dirs: &[[f64; 3]]) -> Vec<[f64; 4]> {
        self.shape.pave_many(dirs, &[]).into_iter().map(|(c, w)| [c[0], c[1], c[2], w]).collect()
    }

    /// 滝 [上の点 xyz, 下の点 xyz（惑星ローカル）, 幅]
    pub fn waterfalls(&self) -> Vec<[f64; 7]> {
        self.shape.waterfalls().clone()
    }

    /// 地形の名所 [r, g, b, 色の重み, 草木を生やさない度合い, 木の種類（-1 は気候のまま）, 名所の水面（m、無ければ -1e9）, 名所の中か(1/0)]。
    /// h・slope：地表の高さと傾き（dirs と同じ数）。river：川の水面（height_rw の 2 列目）。渡せば高さを計算し直さない（A-29）
    pub fn features_at(&self, dirs: &[[f64; 3]], h: &[f64], slope: &[f64], river: Option<&[f64]>) -> Result<Vec<[f64; 8]>, String> {
        let n = dirs.len();
        if h.len() != n || slope.len() != n || river.is_some_and(|r| r.len() != n) {
            return Err("features_at: 数が違います".into());
        }
        let Some(e) = &self.shape.earth else {
            return Ok(vec![[0.0, 0.0, 0.0, 0.0, 0.0, -1.0, -1e9, 0.0]; n]);
        };
        // 点ごとに重い（名所・川の高さ）ので並列に（X-15）
        Ok((0..n).into_par_iter().map(|i| {
            let dd = dirs[i];
            let p = self.shape.feature_paint(dd, h[i], slope[i]);
            let inside = e.features.iter().any(|f| f.local(dd, self.shape.radius).is_some());
            let rw = match river { Some(r) => r[i], None => self.shape.height_full(e, dd).1 };
            [p.rgb[0], p.rgb[1], p.rgb[2], p.w, p.bare, p.tree as f64, self.shape.feature_water(e, dd).max(rw), if inside { 1.0 } else { 0.0 }]
        }).collect())
    }

    /// 地球型：気候 [気温, 湿り気]。h は地表の高さ（dirs と同じ数。A-02）
    pub fn climate(&self, dirs: &[[f64; 3]], h: &[f64]) -> Result<Vec<[f64; 2]>, String> {
        let e = self.shape.earth.as_ref().ok_or("地球型ではありません")?;
        if h.len() != dirs.len() {
            return Err("climate: dirs と h の数が違います".into());
        }
        Ok((0..dirs.len()).into_par_iter().map(|i| {
            let (a, b) = self.shape.climate(e, dirs[i], h[i]);
            [a, b]
        }).collect())
    }

    /// 世界座標 → 符号付き距離（負＝地中）
    pub fn sdf(&self, p: &[[f64; 3]]) -> Vec<f64> {
        let cr = self.craters();
        let c = self.center();
        map_points(p, |q| self.shape.sdf(sub3(q, c), &cr))
    }

    /// 世界座標 → (距離, 勾配)。eps：差分の幅（ふつうは SDF_EPS）
    pub fn sdf_grad(&self, p: &[[f64; 3]], eps: f64) -> (Vec<f64>, Vec<[f64; 3]>) {
        let cr = self.craters();
        let c = self.center();
        map_points(p, |q| self.shape.sdf_grad(sub3(q, c), &cr, eps)).into_iter().unzip()
    }

    /// 構築物の頂点と地面の接触（construct._collide_planet と同じ）。pos・prev・vel・cores は頂点ごとの xyz の平らな並び。
    /// cores：各頂点の芯の最近点（内部の頂点は NaN）、r：ボクセルの半分。up と rs があれば、地面から高い頂点は調べない。
    /// apply なら pos を押し戻して摩擦をかける。戻り値 (速くぶつかりそうか, 当たった頂点, めり込み, 法線)
    #[allow(clippy::too_many_arguments, clippy::type_complexity)]
    pub fn collide(
        &self, pos: &mut [f64], prev: &[f64], vel: &[f64], cores: &[f64], fric: &[f64], r: f64, bound: f64, lipschitz: f64,
        up: Option<[f64; 3]>, rs: f64, rigid: bool, impact_speed: f64, soft: f64, apply: bool,
    ) -> Result<(bool, Vec<usize>, Vec<f64>, Vec<[f64; 3]>), String> {
        let p = pos;
        let (pv, vl, k, fr) = (prev, vel, cores, fric);
        let nv = p.len() / 3;
        if pv.len() < 3 * nv || vl.len() < 3 * nv || k.len() < 3 * nv || fr.len() < nv {
            return Err("collide: 配列の大きさが合いません".into());
        }
        let cr = self.craters();
        let c = self.center();
        let lim2 = (bound + r) * (bound + r);
        let lip = lipschitz.max(0.2);
        // 調べる頂点（地面に近いものだけ）
        let near: Vec<usize> = (0..nv)
            .filter(|&i| {
                let rel = [k[3 * i] - c[0], k[3 * i + 1] - c[1], k[3 * i + 2] - c[2]];
                let r2 = rel[0] * rel[0] + rel[1] * rel[1] + rel[2] * rel[2];
                if !(r2 < lim2) {
                    return false; // NaN（内部の頂点）もここで外れる
                }
                match up {
                    None => true,
                    Some(u) => {
                        let rad = r2.sqrt();
                        let along = rel[0] * u[0] + rel[1] * u[1] + rel[2] * u[2];
                        let lat = (rad * rad - along * along).max(0.0).sqrt();
                        (rad - rs) < r + 0.5 + lat / lip
                    }
                }
            })
            .collect();
        let eval = |&i: &usize| {
            let q = [k[3 * i] - c[0], k[3 * i + 1] - c[1], k[3 * i + 2] - c[2]];
            let (d, g) = self.shape.sdf_grad(q, &cr, SDF_EPS);
            (i, d - r, g)
        };
        let hits: Vec<(usize, f64, [f64; 3])> =
            if near.len() >= 256 { near.par_iter().map(eval).collect() } else { near.iter().map(eval).collect() };
        let mut want_soft = false;
        if rigid {
            for &(i, d, g) in &hits {
                let vn = -(vl[3 * i] * g[0] + vl[3 * i + 1] * g[1] + vl[3 * i + 2] * g[2]);
                if vn > impact_speed && d < vn * 0.12 + 0.05 {
                    want_soft = true;
                }
            }
        }
        let hit: Vec<(usize, f64, [f64; 3])> = hits.into_iter().filter(|h| h.1 < 0.0).collect();
        if apply {
            for &(i, d, n) in &hit {
                for a in 0..3 {
                    p[3 * i + a] -= n[a] * (d * soft);
                }
                let disp = [p[3 * i] - pv[3 * i], p[3 * i + 1] - pv[3 * i + 1], p[3 * i + 2] - pv[3 * i + 2]];
                let dn = disp[0] * n[0] + disp[1] * n[1] + disp[2] * n[2];
                let f = fr[i].clamp(0.0, 1.0);
                for a in 0..3 {
                    p[3 * i + a] -= (disp[a] - n[a] * dn) * f;
                }
            }
        }
        let idx = hit.iter().map(|h| h.0).collect();
        let dep = hit.iter().map(|h| -h.1).collect();
        let nrm = hit.iter().map(|h| h.2).collect();
        Ok((want_soft, idx, dep, nrm))
    }

    /// くり抜き（線路のトンネルなど）を差し替える：両端 a・b・半径 r（惑星ローカル。A-24）
    pub fn set_bores(&self, a: &[[f64; 3]], b: &[[f64; 3]], r: &[f64]) -> Result<(), String> {
        if a.len() != b.len() || a.len() != r.len() {
            return Err("set_bores: 配列の大きさが合いません".into());
        }
        let caps = (0..r.len()).map(|k| (a[k], b[k], r[k])).collect();
        self.shape.set_bores(caps);
        Ok(())
    }
    /// くり抜きがあるか
    pub fn has_bores(&self) -> bool {
        self.shape.has_bores()
    }
    /// 惑星ローカルの点 c から radius 以内のくり抜き [(a, b, 半径)]
    pub fn bore_caps(&self, c: [f64; 3], radius: f64) -> Vec<([f64; 3], [f64; 3], f64)> {
        self.shape.bore_caps(c, radius)
    }
    /// 惑星ローカルの点がくり抜き（線路のトンネル・地下駅）の中か（A-47）
    pub fn in_bores(&self, q: &[[f64; 3]]) -> Vec<bool> {
        q.iter().map(|&x| self.shape.in_bore(x)).collect()
    }

    /// 洞窟の飾りを入れる（A-40。大空洞・鍾乳石・地底湖。CaveDeco を見る）。2 回目からは何もしない（false を返す）
    pub fn set_cave_deco(&self, halls: Vec<[f64; 6]>, drips: Vec<[f64; 8]>, lakes: Vec<[f64; 5]>) -> bool {
        self.shape.cave_deco.set(CaveDeco::new(halls, drips, lakes)).is_ok()
    }
    /// 惑星ローカルの点の、地底湖の水深（水の外は -1e9）
    pub fn cave_lake_depth(&self, q: &[[f64; 3]]) -> Vec<f64> {
        q.iter().map(|&x| self.shape.lake_depth(x)).collect()
    }

    /// 惑星ローカル座標 → (洞窟までの距離, 向き)
    pub fn cave_dist(&self, q: &[[f64; 3]]) -> (Vec<f64>, Vec<[f64; 3]>) {
        map_points(q, |x| self.shape.cave_dist(x)).into_iter().unzip()
    }

    /// 世界座標の点の水深（水面からの深さ。水の外は -1e9）
    pub fn water_depth_at(&self, p: [f64; 3]) -> f64 {
        let q = sub3(p, self.center());
        let r = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2]).sqrt();
        let ri = r.max(1e-9);
        let s = self.shape.sample([q[0] / ri, q[1] / ri, q[2] / ri]);
        // 湖底より 1 m 以上下の地中は水の外（湖の下を通るトンネル・地下駅が水の中になっていた。A-47）
        let base = if s[1] > s[0] && r > s[0] - 1.0 { s[1] - r } else { -1e9 };
        // 地底湖も水（物理の PlanetCtx::water_depth と同じにする。A-40）
        let base = base.max(self.shape.lake_depth(q));
        base.max(flood_depth(&self.floods.read().unwrap(), q))
    }

    /// 球面行進で地表との交点 (t, 点) か None（planet.raycast）
    pub fn raycast(&self, origin: [f64; 3], dir: [f64; 3], max_dist: f64, lipschitz: f64) -> Option<(f64, [f64; 3])> {
        let cr = self.craters();
        let c = self.center();
        let mut t = 0.0;
        for _ in 0..160 {
            let p = [origin[0] + dir[0] * t, origin[1] + dir[1] * t, origin[2] + dir[2] * t];
            let d = self.shape.sdf(sub3(p, c), &cr);
            if d < 0.01 {
                return Some((t, p));
            }
            t += (d * lipschitz).max(0.02);
            if t > max_dist {
                break;
            }
        }
        None
    }

    /// 水面との交点 (t, 点) か None（目が水中にあるときも None。planet.water_raycast）
    pub fn water_raycast(&self, origin: [f64; 3], dir: [f64; 3], max_dist: f64) -> Option<(f64, [f64; 3])> {
        let at = |t: f64| [origin[0] + dir[0] * t, origin[1] + dir[1] * t, origin[2] + dir[2] * t];
        let n = (((max_dist + 1e-9) / 0.12).ceil() as i64).max(0) as usize;
        if n == 0 || self.water_depth_at(at(0.0)) > 0.0 {
            return None;
        }
        let k = (1..n).find(|&k| self.water_depth_at(at(k as f64 * 0.12)) > 0.0)?;
        let (mut a, mut b) = ((k - 1) as f64 * 0.12, k as f64 * 0.12);
        for _ in 0..8 {
            let m = (a + b) * 0.5;
            if self.water_depth_at(at(m)) > 0.0 {
                b = m;
            } else {
                a = m;
            }
        }
        Some((b, at(b)))
    }
}
