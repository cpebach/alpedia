//! 惑星（地形・水・洞窟・公転）。地形の距離場そのものは `crate::phys`（PlanetShape）。担当：惑星。
//!
//! 前の main/planet.py の Planet と main/terrain_earth.py の EarthPlanet を 1 つにした物。
//! - 球の惑星（terrain = "sphere"）：球に起伏をつけた地形。鉱床・火山の色。
//! - 地球型（terrain = "earth"）：山・丘・海・池（水たまり）・洞窟のある地形。池・洞窟は seed から決まる
//!   （種から作る乱数 `util::rng::Rng` で作るので、同じ種なら同じ地形になる）。
//! すべて seed から決まるので、保存するのは掘削跡だけでよい。

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use crate::phys::body::PlanetCtx;
use crate::phys::features::{Feature, Kind};
use crate::phys::planet::flood_depth;
use crate::phys::shape_api::{EarthParams, PlanetParams, PlanetShape, SDF_EPS};
use crate::util::rng::Rng;
use crate::util::v3::{self, V3};
use crate::util::val::{as_f64, as_i64, as_v3, num, truthy, v3_val};
use crate::util::{Val, ValExt};

/// 出現地点の向き（+Y）
pub const SPAWN_DIR: V3 = [0.0, 1.0, 0.0];
/// タイルの大きさ（前の Planet.TILE・RES）
pub const TILE: i64 = 32;
pub const RES: f64 = 0.25;
/// 洞窟の格子の升目（m）と、カプセルのまわりの余白
pub const CELL: f64 = 8.0;
pub const MARGIN: f64 = 3.0;

/// 公転（円軌道）。
///
/// **天動説ではない**：ワールドの座標は「アースといっしょに動く、向きの変わらない座標」で、アースを原点に置いて
/// いるだけ。運動は相対的なので、アースから見た太陽の動き（アースの公転を裏返した物）は円になる。月もアースの
/// まわりを回るので円。だから `around` をアースにした円軌道でよいのは **月と太陽だけ**。
/// **ほかの惑星を足すときは、必ず太陽を `around` にする**。アースから見た動きは「太陽の円＋その惑星の円」の和
/// （トロコイド）になる。`World::orbit_tick` が親の位置に足していくので、特別な計算は要らない。
///
/// 親（planets の番号）のまわりを、axis を軸に右回りに角速度 omega で回る。t0 のとき親から rel0 の所
#[derive(Clone, Copy, Debug)]
pub struct Orbit {
    /// 親の惑星の番号
    pub parent: usize,
    pub axis: V3,
    pub omega: f64,
    pub t0: f64,
    pub rel0: V3,
    /// 1 周の秒数の指定（太陽。無ければ重力と距離から決まる）
    pub period: Option<f64>,
}

impl Orbit {
    /// 時刻 t の (親からの位置, 親に対する速度, 親に対する加速度)
    pub fn at(&self, t: f64) -> (V3, V3, V3) {
        let th = self.omega * (t - self.t0);
        let (s, c) = th.sin_cos();
        let k = self.axis;
        let v = self.rel0;
        let kxv = v3::cross(k, v);
        let kd = v3::dot(k, v);
        let mut r = [0.0; 3];
        for a in 0..3 {
            r[a] = v[a] * c + kxv[a] * s + k[a] * kd * (1.0 - c);
        }
        let w = v3::scl(k, self.omega);
        let vel = v3::cross(w, r);
        let o2 = self.omega * self.omega;
        (r, vel, v3::scl(r, -o2))
    }
}

/// 惑星
pub struct Planet {
    /// 定義（registry の planets に override を重ねた物）
    pub defn: Val,
    /// world.json の override
    pub defn_override: Val,
    pub id: String,
    pub name: String,
    pub center: V3,
    pub center0: V3,
    pub radius: f64,
    /// 重力定数×質量（= 表面重力 × 半径²）。恒星は 0（理由は `World::orbit_tick`）
    pub gm: f64,
    /// 恒星（太陽）：光を出す。光の当たる面が昼になる（core/world/sun.rs）
    pub star: bool,
    /// 恒星の重力定数×質量（まわりの惑星の公転の速さを決めるのにだけ使う。周期と距離から決まる）
    pub star_gm: f64,
    pub amp: f64,
    pub freq: f64,
    pub seed: i64,
    /// 掘った跡（惑星ローカルの [x, y, z, 半径]）
    pub craters: Vec<[f64; 4]>,
    /// 切った木の根もと（惑星ローカル。X-82）
    pub felled: Vec<V3>,
    /// 鉱山の坑道のまわりの鉱脈（惑星ローカルのカプセル (a, b, 半径, 資源)）
    pub lodes: std::sync::RwLock<Vec<Lode>>,
    pub version: u64,
    /// 地形がここより内側（中心からの距離）
    pub bound: f64,
    pub lipschitz: f64,
    pub orbit: Option<Orbit>,
    /// 公転の速度・加速度
    pub ovel: V3,
    pub oacc: V3,
    /// 影響圏の半径（公転しない天体は 0）
    pub soi: f64,
    /// 地形の計算（中身は担当が決める）
    pub terrain: PlanetTerrain,
}

/// 地形の計算の覚え（担当：惑星）
pub struct PlanetTerrain {
    /// Rust の地形（距離場・タイル・火山・洞窟の飾り・舗装）
    shape: Arc<PlanetShape>,
    /// 地球型の値（球の惑星は None）
    pub earth: Option<Box<EarthData>>,
    /// 地形に渡した掘削跡の数（違えば渡し直す）
    ncr: AtomicUsize,
    /// 掘削跡ごとの、満ちる水面（目標）と今の水面の半径（-inf は水なし）
    flood_target: Vec<f64>,
    flood_now: Vec<f64>,
    /// 目標を計算したときの掘削跡の数（-1 = まだ）
    flood_ncr: i64,
    flood_acc: f64,
}

/// 地球型の地形の値（池・洞窟まで）
#[derive(Clone, Debug, Default)]
pub struct EarthData {
    pub sea: f64,
    pub mountain_h: f64,
    pub hill_h: f64,
    pub flat_r: f64,
    pub spawn_h: f64,
    pub n_caves: i64,
    pub n_ponds: i64,
    /// 池：(中心の向き, 半径, 深さ, 水面の高さ)
    pub ponds: Vec<(V3, f64, f64, f64)>,
    /// 洞窟のカプセル（両端・両端の半径・どの洞窟か）
    pub cave_a: Vec<V3>,
    pub cave_b: Vec<V3>,
    pub cave_ra: Vec<f64>,
    pub cave_rb: Vec<f64>,
    pub cave_id: Vec<i64>,
    /// 洞窟の格子（升目の鍵・ccap の範囲・洞窟の番号）
    pub ck: Vec<i64>,
    pub cstart: Vec<i64>,
    pub cend: Vec<i64>,
    pub ccap: Vec<i64>,
    /// 出現地点のそばの山脈（定義の spawn_range = [距離, 幅, 高さ] m。無ければ 0）
    pub range_dist: f64,
    pub range_w: f64,
    pub range_h: f64,
    /// 地形の名所（種から置き場所が決まる。core::landmarks）
    pub features: Vec<Feature>,
    /// 川（定義の "rivers"。0 で無し）
    pub rivers: f64,
    /// 起伏（定義の "relief"。0 で無し。A-33）
    pub relief: f64,
    /// 洞窟の飾り（A-40）
    pub deco: Deco,
}

/// 洞窟の飾り（A-40）：洞窟ごとの種類（0 ふつう・1 鍾乳洞・2 大空洞）と、大空洞・鍾乳石・地底湖・星鉱石のかたまり
#[derive(Default, Clone, Debug)]
pub struct Deco {
    /// 鍾乳洞・大空洞にする洞窟の割合（定義の "dripstone_caves"・"cavern_caves"）
    pub drip_share: f64,
    pub cavern_share: f64,
    pub kind: Vec<i64>,
    /// 大空洞のくり抜き [中心 3, 横の半径, 縦の半径, 床の深さ]
    pub halls: Vec<[f64; 6]>,
    /// 岩の円錐 [端 a 3, 端 b 3, 半径 a, 半径 b]
    pub drips: Vec<[f64; 8]>,
    /// 地底湖 [中心 3, 半径, 水面の半径]
    pub lakes: Vec<[f64; 5]>,
    /// 星鉱石のかたまり（洞窟のいちばん奥）[中心 3, 半径]
    pub ores: Vec<[f64; 4]>,
    /// 鍾乳洞の範囲（壁を石灰岩の色に）[中心 3, 半径]
    pub lime: Vec<[f64; 4]>,
    /// 大空洞（地下都市の場所）[中心 3, 横の半径, 縦の半径, 床の深さ, 入口（トンネルの終わり）3, トンネルの半径]
    pub caverns: Vec<[f64; 10]>,
}

// ---------------------------------------------------------------- 小さな道具

/// なめらかな段（a→b で 0→1）
pub fn smoothstep(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
use smoothstep as ss;

/// 値ノイズ（0..1）
pub fn value_noise(p: V3, seed: i64) -> f64 {
    crate::phys::planet::value_noise(p, seed)
}
/// 値ノイズを octaves 段重ねたもの（0..1）
pub fn fbm(p: V3, seed: i64, octaves: i64) -> f64 {
    if octaves <= 0 {
        value_noise(p, seed)
    } else {
        crate::phys::planet::fbm(p, seed, octaves)
    }
}

fn unit(v: V3) -> V3 {
    let l = v3::norm(v);
    [v[0] / l, v[1] / l, v[2] / l]
}

/// 単位ベクトル d に垂直な 2 つの向き（地表の接平面の軸）
pub fn tangent_frame(d: V3) -> (V3, V3) {
    let rf = if d[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
    let t1 = unit(v3::cross(d, rf));
    let t2 = v3::cross(d, t1);
    (t1, t2)
}

/// 球面にほぼ均等に並べた n 個の向き（フィボナッチ球。seed で少し回す）
pub fn fib_sphere(n: usize, seed: f64) -> Vec<V3> {
    let g = std::f64::consts::PI * (1.0 + 5f64.powf(0.5));
    (0..n)
        .map(|i| {
            let k = i as f64 + 0.5;
            let phi = (1.0 - 2.0 * k / n as f64).acos();
            let th = g * k + seed * 0.37;
            [th.cos() * phi.sin(), phi.cos(), th.sin() * phi.sin()]
        })
        .collect()
}

/// 点とカプセル（端の半径 ra→rb）の (距離, 最近点, 最近点から p への差, その長さ)
pub fn seg_dist(p: V3, a: V3, b: V3, ra: f64, rb: f64) -> (f64, V3, V3, f64) {
    let ab = v3::sub(b, a);
    let t = (v3::dot(v3::sub(p, a), ab) / v3::dot(ab, ab).max(1e-12)).clamp(0.0, 1.0);
    let c = v3::madd(a, ab, t);
    let v = v3::sub(p, c);
    let l = v3::norm(v);
    (l - (ra + (rb - ra) * t), c, v, l)
}

/// 洞窟の格子の升目の鍵
pub fn key3(g: [i64; 3]) -> i64 {
    let g = [g[0] + 4096, g[1] + 4096, g[2] + 4096];
    (g[0] * 8192 + g[1]) * 8192 + g[2]
}

/// 出現地点から地表に沿って (x, z) m 離れた方向（近い所の近似）
pub fn dir_at(radius: f64, ox: f64, oz: f64) -> V3 {
    unit([ox, radius, oz])
}

fn ang(dirs: &[V3], rf: V3, radius: f64) -> Vec<f64> {
    dirs.iter().map(|d| v3::dot(*d, rf).clamp(-1.0, 1.0).acos() * radius).collect()
}

/// 惑星の定義の火山のいちばん高い高さ（外側の球を広げる分。火山が無ければ 0）
fn volcano_top(d: &Val) -> f64 {
    let Some(v) = d.get("volcanoes").filter(|v| !v.is_null()) else { return 0.0 };
    if v.i("count", 0) <= 0 {
        return 0.0;
    }
    match v.get("height").and_then(|h| h.as_array()) {
        None => 300.0,
        Some(h) => h.iter().filter_map(as_f64).fold(0.0, f64::max),
    }
}

/// 定義の [最小, 最大]（1 つだけなら両方同じ）
fn pair(v: &Val, k: &str, dflt: (f64, f64)) -> (f64, f64) {
    match v.get(k).and_then(|x| x.as_array()) {
        Some(a) if !a.is_empty() => {
            let x0 = as_f64(&a[0]).unwrap_or(dflt.0);
            (x0, a.get(1).and_then(as_f64).unwrap_or(x0))
        }
        _ => dflt,
    }
}

fn need_f(d: &Val, k: &str) -> Result<f64, String> {
    d.get(k).and_then(as_f64).ok_or_else(|| format!("惑星の定義に {k} がありません"))
}

/// 洞窟の飾りの乱数（小さな乱数。splitmix64）
struct Sm(u64);
impl Sm {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn f(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn u(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.f()
    }
    fn n(&mut self, a: i64, b: i64) -> i64 {
        a + (self.f() * (b - a + 1) as f64) as i64
    }
}

fn add3(a: V3, b: V3, s: f64) -> V3 {
    v3::madd(a, b, s)
}

/// m から dir の向きに、カプセルの列（segs）のくり抜きの外へ出るまでの距離
fn void_extent(m: V3, dir: V3, segs: &[(V3, V3, f64, f64)]) -> f64 {
    let mut t = 0.0;
    while t < 9.0 {
        let q = add3(m, dir, t);
        if !segs.iter().any(|s| seg_dist(q, s.0, s.1, s.2, s.3).0 < 0.0) {
            return t;
        }
        t += 0.12;
    }
    t
}

/// 天井から下がるつらら石・床から伸びる石筍・天井と床をつなぐ石柱（m：くり抜きの中の点、hu・hd：天井・床までの距離）
fn push_drip(dc: &mut Deco, sm: &mut Sm, m: V3, u: V3, hu: f64, hd: f64, what: i32) {
    match what {
        0 => {
            let l = sm.u(1.2, 2.5).min((hu + hd - 2.2).max(0.6)).min(hu + hd - 0.3);
            let a = add3(m, u, hu + 0.45);
            let b = add3(m, u, hu - l);
            dc.drips.push([a[0], a[1], a[2], b[0], b[1], b[2], sm.u(0.6, 0.9), 0.06]);
        }
        1 => {
            let l = sm.u(0.9, 1.9).min(hu + hd - 0.6);
            let a = add3(m, u, -(hd + 0.45));
            let b = add3(m, u, -(hd - l));
            dc.drips.push([a[0], a[1], a[2], b[0], b[1], b[2], sm.u(0.6, 0.9), 0.1]);
        }
        _ => {
            let a = add3(m, u, -(hd + 0.45));
            let c = add3(m, u, hu + 0.45);
            let mid = add3(m, u, (hu - hd) * 0.5 + sm.u(-0.3, 0.3));
            let (rw, rn) = (sm.u(0.75, 1.0), sm.u(0.4, 0.55));
            dc.drips.push([a[0], a[1], a[2], mid[0], mid[1], mid[2], rw, rn]);
            dc.drips.push([mid[0], mid[1], mid[2], c[0], c[1], c[2], rn, rw * 0.9]);
        }
    }
}

/// 球の並び（[中心 3, 半径]）のうち、点の箱 lo..hi に触れる物
fn spheres_in(list: &[[f64; 4]], lo: V3, hi: V3, pad: f64) -> Vec<[f64; 4]> {
    list.iter().filter(|s| (0..3).all(|k| s[k] + s[3] + pad >= lo[k] && s[k] - s[3] - pad <= hi[k])).copied().collect()
}
/// 星鉱石のかたまりの中ほど 1、縁で 0（A-40：洞窟のいちばん奥にだけある）
fn ore_w(ores: &[[f64; 4]], q: V3) -> f64 {
    ores.iter().map(|o| 1.0 - ss(o[3] - 1.5, o[3], v3::norm(v3::sub(q, [o[0], o[1], o[2]])))).fold(0.0, f64::max)
}

// ---------------------------------------------------------------- 地球型の生成

impl EarthData {
    /// 地形（PlanetShape）に渡す値。empty：池・洞窟の無い地形（池・洞窟を作る間の高さに使う）
    pub fn params(&self, empty: bool) -> EarthParams {
        let e = self;
        let pick = |v: &Vec<f64>| if empty { vec![] } else { v.clone() };
        let pi = |v: &Vec<i64>| if empty { vec![] } else { v.clone() };
        EarthParams {
            sea: e.sea,
            mountain_h: e.mountain_h,
            hill_h: e.hill_h,
            flat_r: e.flat_r,
            spawn_h: e.spawn_h,
            ponds_dir: if empty { vec![] } else { e.ponds.iter().map(|p| p.0).collect() },
            ponds_rad: if empty { vec![] } else { e.ponds.iter().map(|p| p.1).collect() },
            ponds_depth: if empty { vec![] } else { e.ponds.iter().map(|p| p.2).collect() },
            ponds_level: if empty { vec![] } else { e.ponds.iter().map(|p| p.3).collect() },
            cave_a: if empty { vec![] } else { e.cave_a.clone() },
            cave_b: if empty { vec![] } else { e.cave_b.clone() },
            cave_ra: pick(&e.cave_ra),
            cave_rb: pick(&e.cave_rb),
            cell: CELL,
            ck: pi(&e.ck),
            cstart: pi(&e.cstart),
            cend: pi(&e.cend),
            ccap: pi(&e.ccap),
            range_dist: e.range_dist,
            range_w: e.range_w,
            range_h: e.range_h,
            features: e.features.clone(),
            rivers: e.rivers,
            relief: e.relief,
        }
    }

    /// 洞窟の格子を作り直す
    pub fn index_caves(&mut self) {
        let mut keys = vec![];
        let mut caps = vec![];
        for k in 0..self.cave_a.len() {
            let m = self.cave_ra[k].max(self.cave_rb[k]) + MARGIN;
            let (a, b) = (self.cave_a[k], self.cave_b[k]);
            let i0: Vec<i64> = (0..3).map(|j| ((a[j].min(b[j]) - m) / CELL).floor() as i64).collect();
            let i1: Vec<i64> = (0..3).map(|j| ((a[j].max(b[j]) + m) / CELL).floor() as i64).collect();
            for x in i0[0]..=i1[0] {
                for y in i0[1]..=i1[1] {
                    for z in i0[2]..=i1[2] {
                        keys.push(key3([x, y, z]));
                        caps.push(k as i64);
                    }
                }
            }
        }
        let mut o: Vec<usize> = (0..keys.len()).collect();
        o.sort_by_key(|&i| keys[i]);
        let ks: Vec<i64> = o.iter().map(|&i| keys[i]).collect();
        self.ccap = o.iter().map(|&i| caps[i]).collect();
        self.ck.clear();
        self.cstart.clear();
        for (i, &kk) in ks.iter().enumerate() {
            if i == 0 || ks[i - 1] != kk {
                self.ck.push(kk);
                self.cstart.push(i as i64);
            }
        }
        self.cend = if self.cstart.is_empty() { vec![] } else { self.cstart[1..].to_vec() };
        if !self.cstart.is_empty() {
            self.cend.push(ks.len() as i64);
        }
    }

    /// 池を作る（bare：池・洞窟の無い地形）
    fn make_ponds(&mut self, bare: &PlanetShape, radius: f64, seed: i64) -> Result<(), String> {
        let mut rs = Rng::new(seed.wrapping_mul(7919).wrapping_add(13));
        let cand = fib_sphere(9000, seed as f64);
        let h = bare.height0(&cand)?;
        let a_sp = ang(&cand, SPAWN_DIR, radius);
        let mut ok: Vec<V3> = (0..cand.len())
            .filter(|&i| h[i] > self.sea + 1.5 && h[i] < self.mountain_h * 0.6 && a_sp[i] > self.flat_r * 2.2)
            .map(|i| cand[i])
            .collect();
        rs.shuffle(&mut ok);
        ok.truncate((self.n_ponds * 3).max(0) as usize);
        let mut p: Vec<(V3, f64, f64)> = vec![(dir_at(radius, -20.0, 16.0), 6.5, 1.6)]; // 出現地点のそばの池
        for c in ok {
            let r1 = rs.uniform(4.0, 12.0);
            let r2 = rs.uniform(1.0, 3.0);
            p.push((c, r1, r2));
        }
        let step = 2.0 * std::f64::consts::PI / 12.0;
        for (c, rad, depth) in p {
            let (t1, t2) = tangent_frame(c);
            let mut ring = vec![];
            for f in [1.0, 1.4, 1.9] {
                let s = rad * f / radius;
                for i in 0..12 {
                    let a = i as f64 * step;
                    let (ca, sa) = (a.cos(), a.sin());
                    let off = [(ca * t1[0] + sa * t2[0]) * s, (ca * t1[1] + sa * t2[1]) * s, (ca * t1[2] + sa * t2[2]) * s];
                    ring.push(unit(v3::add(c, off)));
                }
            }
            let hr = bare.height0(&ring)?;
            let mn = hr.iter().copied().fold(f64::INFINITY, f64::min);
            let mx = hr.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            let level = mn - 0.35;
            if !self.ponds.is_empty() && mx - mn > 2.2 {
                continue; // 斜面すぎる所には作らない（出現地点のそばは必ず作る）
            }
            self.ponds.push((c, rad, depth, level));
            if self.ponds.len() as i64 > self.n_ponds {
                break;
            }
        }
        Ok(())
    }

    /// 洞窟（芋虫のように地中を進むカプセルの列）と、その飾りを作る
    fn make_caves(&mut self, bare: &PlanetShape, radius: f64, seed: i64) -> Result<(), String> {
        let e = self;
        let mut rs = Rng::new(seed.wrapping_mul(104729).wrapping_add(7));
        let cand = fib_sphere(4000, (seed + 1) as f64);
        let h = bare.height0(&cand)?;
        let a_sp = ang(&cand, SPAWN_DIR, radius);
        let mut ok: Vec<V3> = (0..cand.len()).filter(|&i| h[i] > e.sea + 2.0 && a_sp[i] > e.flat_r * 1.6).map(|i| cand[i]).collect();
        rs.shuffle(&mut ok);
        let mut starts = vec![dir_at(radius, 30.0, -48.0)]; // 出現地点のそばの洞窟
        starts.extend(ok.into_iter().take(e.n_caves.max(0) as usize));
        let k = starts.len();
        // 洞窟の種類（A-40）：0 ふつう・1 鍾乳洞・2 大空洞（出現地点のそばの洞窟はふつう）
        let mut sm = Sm((seed as u64).wrapping_mul(0x2545_F491_4F6C_DD1D) ^ 0xA40);
        let (dsh, csh) = (e.deco.drip_share, e.deco.cavern_share);
        let mut kind: Vec<i64> = (0..k)
            .map(|i| {
                let r = sm.f();
                if i == 0 {
                    0
                } else if r < csh {
                    2
                } else if r < csh + dsh {
                    1
                } else {
                    0
                }
            })
            .collect();
        let tau = 2.0 * std::f64::consts::PI;
        let mut yaw: Vec<f64> = (0..k).map(|_| rs.uniform(0.0, tau)).collect();
        yaw[0] = (-1.0f64).atan2(0.3); // 出現地点から離れる向き
        let mut steps: Vec<i64> = (0..k).map(|_| rs.integers(18, 42)).collect();
        steps[0] = 34;
        let mut depth_goal: Vec<f64> = (0..k).map(|_| rs.uniform(7.0, 16.0)).collect();
        depth_goal[0] = 9.0;
        let mut rad: Vec<f64> = (0..k).map(|_| rs.uniform(1.8, 2.6)).collect();
        rad[0] = 2.3;
        for i in 0..k {
            match kind[i] {
                2 => {
                    // 大空洞：深く（地下都市が入るように、地表から 25 m 以上）
                    steps[i] = sm.n(46, 60);
                    depth_goal[i] = sm.u(27.0, 33.0);
                    rad[i] = sm.u(2.2, 2.7);
                }
                1 => {
                    // 鍾乳洞：太め（鍾乳石が下がっても通れる）
                    depth_goal[i] = sm.u(10.0, 18.0);
                    rad[i] = sm.u(2.6, 3.1);
                }
                _ => {}
            }
        }
        let base0 = e.cave_a.len();
        let mut last_dir: Vec<V3> = vec![[0.0, 0.0, 0.0]; k];
        let h0 = bare.height0(&starts)?;
        let mut pos: Vec<V3> = starts.iter().zip(&h0).map(|(s, h)| v3::scl(*s, radius + h + 0.6)).collect();
        let mut r_prev = rad.clone();
        let mut alive = vec![true; k];
        let smax = steps.iter().copied().max().unwrap_or(0);
        for s in 0..smax {
            for i in 0..k {
                alive[i] &= s < steps[i];
            }
            if !alive.iter().any(|x| *x) {
                break;
            }
            let up: Vec<V3> = pos.iter().map(|p| unit(*p)).collect();
            let tf: Vec<(V3, V3)> = up.iter().map(|u| tangent_frame(*u)).collect();
            let dy: Vec<f64> = (0..k).map(|_| rs.normal(0.0, 0.35)).collect();
            for i in 0..k {
                yaw[i] += dy[i];
            }
            let hs: Vec<f64> = bare.height0(&up)?.into_iter().map(|h| radius + h).collect();
            let rn: Vec<f64> = (0..k).map(|_| rs.normal(0.0, 0.12)).collect();
            let mut new = pos.clone();
            let mut r_new = vec![0.0; k];
            for i in 0..k {
                let depth = hs[i] - v3::norm(pos[i]);
                let mut pitch = if s < 4 { -0.55 } else { ((depth - depth_goal[i]) * 0.06).clamp(-0.5, 0.3) };
                if s >= 4 && depth < r_prev[i] + 2.5 {
                    pitch = -0.45;
                }
                let (t1, t2) = tf[i];
                let (cy, sy) = (yaw[i].cos(), yaw[i].sin());
                let fwd = [cy * t1[0] + sy * t2[0], cy * t1[1] + sy * t2[1], cy * t1[2] + sy * t2[2]];
                let (cp, sp) = (pitch.cos(), pitch.sin());
                let dv = [fwd[0] * cp + up[i][0] * sp, fwd[1] * cp + up[i][1] * sp, fwd[2] * cp + up[i][2] * sp];
                let (rlo, rhi) = if kind[i] == 1 { (2.4, 3.6) } else { (1.5, 3.4) };
                r_new[i] = (r_prev[i] * rn[i].exp()).clamp(rlo, rhi);
                let st = 2.2 + r_new[i] * 0.3;
                new[i] = v3::madd(pos[i], dv, st);
            }
            for i in 0..k {
                if alive[i] {
                    e.cave_a.push(pos[i]);
                    e.cave_b.push(new[i]);
                    e.cave_ra.push(r_prev[i]);
                    e.cave_rb.push(r_new[i]);
                    e.cave_id.push(i as i64);
                }
            }
            for i in 0..k {
                if alive[i] {
                    last_dir[i] = v3::sub(new[i], pos[i]);
                    pos[i] = new[i];
                    r_prev[i] = r_new[i];
                }
            }
        }
        // 洞窟ごとのカプセル
        let mut by_cave: Vec<Vec<usize>> = vec![vec![]; k];
        for j in base0..e.cave_a.len() {
            by_cave[e.cave_id[j] as usize].push(j);
        }
        // 大空洞（A-40）：トンネルの終わりの先に、平らな床の横に広い空洞。上に岩が 6 m 以上残る大きさにする（無理ならふつうの広間）
        for i in 0..k {
            if kind[i] != 2 {
                continue;
            }
            let p = pos[i];
            let u = unit(p);
            let fh = v3::sub(last_dir[i], v3::scl(u, v3::dot(last_dir[i], u)));
            let fwd = if v3::norm(fh) > 1e-6 { unit(fh) } else { tangent_frame(u).0 };
            let rt = r_prev[i];
            let mut done = false;
            for sc in [1.0, 0.8, 0.62] {
                let (a, b) = (sm.u(19.0, 25.0) * sc, sm.u(8.5, 10.5) * sc);
                let fo = b * 0.5;
                let cr = v3::norm(p) - rt + 0.3 + fo;
                let cdir = unit(add3(p, fwd, a * 0.6));
                let c = v3::scl(cdir, cr);
                let (t1, t2) = tangent_frame(cdir);
                let mut ring = vec![cdir];
                for m in 0..10 {
                    let an = m as f64 * std::f64::consts::TAU / 10.0;
                    let o = v3::add(v3::scl(t1, an.cos()), v3::scl(t2, an.sin()));
                    ring.push(unit(add3(c, o, a * 1.15)));
                }
                let hh = bare.height0(&ring)?;
                if hh.iter().all(|h| radius + h - (cr + b) > 6.0) {
                    e.deco.halls.push([c[0], c[1], c[2], a, b, fo]);
                    e.deco.caverns.push([c[0], c[1], c[2], a, b, fo, p[0], p[1], p[2], rt]);
                    // 星鉱石：入口と反対側の奥の壁（床から 1.5 m）
                    let y = -fo + 1.5;
                    let hl = a * (1.0 - (y / b).powi(2)).max(0.0).sqrt();
                    let oc = add3(add3(c, fwd, hl), cdir, y);
                    e.deco.ores.push([oc[0], oc[1], oc[2], 7.0]);
                    done = true;
                    break;
                }
            }
            if !done {
                kind[i] = 0;
            }
        }
        // 終点は広間に（行き止まりのいちばん奥。星鉱石の結晶がかたまっている。A-40）
        for i in 0..k {
            if kind[i] == 2 {
                continue;
            }
            let p = pos[i];
            let u = unit(p);
            let rr = if kind[i] == 1 { sm.u(5.2, 6.6) } else { sm.u(3.4, 4.8) };
            e.cave_a.push(p);
            e.cave_b.push([p[0] + 0.01, p[1] + 0.01, p[2] + 0.01]);
            e.cave_ra.push(rr);
            e.cave_rb.push(rr);
            e.cave_id.push(i as i64);
            let back = if v3::norm(last_dir[i]) > 1e-9 { unit(v3::neg(last_dir[i])) } else { [0.0; 3] };
            // 星鉱石は入ってきた口と反対側の、いちばん奥の壁にかたまる
            let deep = add3(p, back, -rr * 0.55);
            e.deco.ores.push([deep[0], deep[1], deep[2], rr * 0.85 + 1.0]);
            let (t1, t2) = tangent_frame(u);
            let lake = kind[i] == 1 && sm.f() < 0.8;
            // 星鉱石の結晶：広間の壁から内へ突き出す（入ってきたトンネルの口と、湖の中は避ける）
            let nc = sm.n(8, 12);
            let mut tries = 0;
            let mut made = 0;
            while made < nc && tries < 60 {
                tries += 1;
                let y = sm.u(if lake { -0.1 } else { -0.4 }, 0.95);
                let an = sm.u(0.0, std::f64::consts::TAU);
                let hr = (1.0 - y * y).max(0.0).sqrt();
                let d = [
                    t1[0] * hr * an.cos() + t2[0] * hr * an.sin() + u[0] * y,
                    t1[1] * hr * an.cos() + t2[1] * hr * an.sin() + u[1] * y,
                    t1[2] * hr * an.cos() + t2[2] * hr * an.sin() + u[2] * y,
                ];
                if v3::dot(d, back) > -0.25 {
                    continue; // 奥の側だけ
                }
                let l = sm.u(1.0, 1.9);
                let a = add3(p, d, rr + 0.6);
                let b = add3(p, d, rr - l);
                e.deco.drips.push([a[0], a[1], a[2], b[0], b[1], b[2], sm.u(0.42, 0.62), 0.05]);
                made += 1;
            }
            if kind[i] != 1 {
                continue;
            }
            // 鍾乳洞の広間：地底湖・つらら石・湖から伸びる石筍・石柱
            if lake {
                e.deco.lakes.push([p[0], p[1], p[2], rr + 0.6, v3::norm(p) - rr * 0.45]);
            }
            let off = |sm: &mut Sm, lo: f64, hi: f64| -> (V3, f64) {
                let x = sm.u(lo, hi) * rr;
                let an = sm.u(0.0, std::f64::consts::TAU);
                (v3::add(v3::scl(t1, x * an.cos()), v3::scl(t2, x * an.sin())), x)
            };
            for _ in 0..sm.n(9, 14) {
                let (o, x) = off(&mut sm, 0.0, 0.82);
                let h = (rr * rr - x * x).sqrt();
                let a = add3(add3(p, o, 1.0), u, h + 0.5);
                let b = add3(add3(p, o, 1.0), u, h - sm.u(1.3, (h * 0.75).clamp(1.4, 3.4)));
                e.deco.drips.push([a[0], a[1], a[2], b[0], b[1], b[2], sm.u(0.5, 0.85), 0.06]);
            }
            for _ in 0..sm.n(4, 7) {
                let (o, x) = off(&mut sm, 0.3, 0.85);
                let h = (rr * rr - x * x).sqrt();
                let a = add3(add3(p, o, 1.0), u, -(h + 0.5));
                let b = add3(add3(p, o, 1.0), u, -(h - sm.u(1.4, 2.8)));
                e.deco.drips.push([a[0], a[1], a[2], b[0], b[1], b[2], sm.u(0.6, 0.95), 0.12]);
            }
            for _ in 0..sm.n(1, 3) {
                let (o, x) = off(&mut sm, 0.45, 0.8);
                let h = (rr * rr - x * x).sqrt();
                let m = add3(p, o, 1.0);
                push_drip(&mut e.deco, &mut sm, m, u, h, h, 2);
            }
        }
        // 鍾乳洞のトンネル：カプセルごとに、つらら石・石筍・ときどき石柱
        for i in 0..k {
            if kind[i] != 1 {
                continue;
            }
            let js = &by_cave[i];
            for (n, &j) in js.iter().enumerate() {
                let (a, b, ra, rb) = (e.cave_a[j], e.cave_b[j], e.cave_ra[j], e.cave_rb[j]);
                let mid = add3(a, v3::sub(b, a), 0.5);
                e.deco.lime.push([mid[0], mid[1], mid[2], v3::norm(v3::sub(b, a)) * 0.5 + ra.max(rb) + 2.0]);
                if n < 5 {
                    continue; // 入口の近くは明るいふつうの洞窟
                }
                let lo = n.saturating_sub(3);
                let hi = (n + 4).min(js.len());
                let segs: Vec<(V3, V3, f64, f64)> = js[lo..hi].iter().map(|&q| (e.cave_a[q], e.cave_b[q], e.cave_ra[q], e.cave_rb[q])).collect();
                let sd = v3::sub(b, a);
                if v3::norm(sd) < 1e-6 {
                    continue;
                }
                for _ in 0..3 {
                    let r = sm.f();
                    let what = if r < 0.55 { 0 } else if r < 0.88 { 1 } else { 2 };
                    let t = sm.u(0.15, 0.85);
                    let m = add3(a, sd, t);
                    let rj = ra + (rb - ra) * t;
                    let u = unit(m);
                    let side = unit(v3::cross(u, sd));
                    let x = sm.u(-0.6, 0.6) * rj;
                    if (what == 1 && x.abs() < 0.3 * rj) || (what == 2 && (x.abs() < 0.4 * rj || rj < 2.6)) {
                        continue; // 真ん中は通れるように空けておく
                    }
                    let mm = add3(m, side, x);
                    let (hu, hd) = (void_extent(mm, u, &segs), void_extent(mm, v3::neg(u), &segs));
                    if hu + hd < 2.6 {
                        continue;
                    }
                    push_drip(&mut e.deco, &mut sm, mm, u, hu, hd, what);
                }
            }
        }
        e.deco.kind = kind;
        e.index_caves();
        Ok(())
    }

    /// 高さ（m）と傾き（0=平ら〜1=垂直）と気候 (気温, 湿り気) から地表の色（A-02：気候で変わる）
    pub fn palette(&self, h: &[f64], slope: &[f64], water_h: Option<&[f64]>, clim: &[[f64; 2]]) -> Vec<V3> {
        // 気温（寒い・温かい・暑い）× 湿り気（乾いた・ふつう・湿った）の色
        const TAB: [[V3; 3]; 3] = [
            [[0.56, 0.55, 0.47], [0.33, 0.42, 0.30], [0.25, 0.36, 0.27]], // 寒い：ツンドラ・針葉樹林・湿った針葉樹林
            [[0.56, 0.56, 0.33], [0.36, 0.55, 0.26], [0.22, 0.42, 0.19]], // 温かい：草原（乾）・草原・森
            [[0.84, 0.73, 0.49], [0.64, 0.60, 0.32], [0.19, 0.40, 0.15]], // 暑い：砂漠・サバンナ・密林
        ];
        let sand = [0.80, 0.74, 0.52];
        let rock = [0.47, 0.44, 0.41];
        let rock_red = [0.66, 0.42, 0.30];
        let snow = [0.93, 0.94, 0.96];
        let mud = [0.42, 0.36, 0.27];
        let mix = |col: V3, other: V3, t: f64| -> V3 {
            [col[0] * (1.0 - t) + other[0] * t, col[1] * (1.0 - t) + other[1] * t, col[2] * (1.0 - t) + other[2] * t]
        };
        (0..h.len())
            .map(|i| {
                let (hh, sl) = (h[i], slope[i]);
                let [tt, mm] = clim.get(i).copied().unwrap_or([0.5, 0.5]);
                // 3×3 の表を気温・湿り気で補間（気温の中心 0.1 / 0.5 / 0.88、湿り気 0.2 / 0.5 / 0.8）
                let ti = if tt < 0.5 { ((tt - 0.1) / 0.4).clamp(0.0, 0.999) } else { (1.0 + (tt - 0.5) / 0.38).clamp(1.0, 1.999) };
                let mi = ((mm - 0.2) / 0.3).clamp(0.0, 1.999);
                let (t0, m0) = (ti.floor() as usize, mi.floor() as usize);
                let (ft, fm) = (ti - t0 as f64, mi - m0 as f64);
                let a = mix(TAB[t0][m0], TAB[t0][m0 + 1], fm);
                let b = mix(TAB[t0 + 1][m0], TAB[t0 + 1][m0 + 1], fm);
                let mut col = mix(a, b, ft);
                col = mix(col, sand, ss(1.6, 0.6, hh - self.sea));
                // 崖：乾いた暑い所は赤い岩
                let dry = ss(0.45, 0.75, tt) * ss(0.5, 0.2, mm);
                col = mix(col, mix(rock, rock_red, dry), ss(0.45, 0.65, sl));
                // 雪：寒い所（高い山の上も気温が下がる）
                let sn = ss(0.05, -0.1, tt) * (1.0 - ss(0.55, 0.75, sl));
                col = mix(col, snow, sn);
                if let Some(w) = water_h {
                    col = mix(col, mud, ss(-0.2, 0.4, w[i] - hh));
                }
                col
            })
            .collect()
    }
}

// ---------------------------------------------------------------- Planet

/// 遠景の海の色
pub const SEA_FAR: V3 = [0.16, 0.33, 0.55];

/// 鉱脈（惑星ローカルのカプセル (a, b, 半径, 資源)）
pub type Lode = (V3, V3, f64, String);
/// 坑道の壁から何 m まで鉱脈か
pub const LODE_DEPTH: f64 = 5.0;

/// 点から鉱脈のカプセルの面までの距離
fn capsule(q: V3, l: &Lode) -> f64 {
    let (ab, aq) = (v3::sub(l.1, l.0), v3::sub(q, l.0));
    let t = (v3::dot(aq, ab) / v3::dot(ab, ab).max(1e-12)).clamp(0.0, 1.0);
    v3::norm(v3::madd(aq, ab, -t)) - l.2
}

impl Planet {
    /// 定義の "terrain" に応じた惑星を作る（sphere = 球体、earth = 山・洞窟・水のある地球型）。
    /// pdef：registry の定義、overrides：world.json の override（無ければ null）
    pub fn make(pdef: &Val, position: V3, overrides: &Val) -> Result<Planet, String> {
        let mut m = pdef.as_object().cloned().ok_or("惑星の定義が辞書ではありません")?;
        if let Some(o) = overrides.as_object() {
            for (k, v) in o {
                m.insert(k.clone(), v.clone());
            }
        }
        let d = Val::Object(m);
        let earth = d.s("terrain", "sphere") == "earth";
        let id = match d.get("id") {
            Some(Val::String(s)) => s.clone(),
            Some(v) if !v.is_null() => v.to_string(),
            _ => return Err("惑星の定義に id がありません".into()),
        };
        let radius = need_f(&d, "radius")?;
        let mut amp = need_f(&d, "noise_amp")?;
        let freq = need_f(&d, "noise_freq")?;
        let d_star = d.b("star", false);
        let gm = if d_star { 0.0 } else { need_f(&d, "surface_gravity")? * radius.powf(2.0) };
        let seed = d.get("seed").and_then(as_i64).ok_or("惑星の定義に seed がありません")?;
        let lipschitz = d.get("lipschitz").and_then(as_f64).unwrap_or(if earth { 0.45 } else { 0.8 });
        let vol_top = volcano_top(&d);
        let mut bound = radius + amp * 1.5 + 2.0 + vol_top;
        let name = d.s("name", &id).to_string();
        let mut ed: Option<Box<EarthData>> = None;
        // 火山（A-13）：惑星の定義の "volcanoes" = {"count", "radius": [最小, 最大], "height": [最小, 最大], "crater", "depth"}。
        // 地形のうちでいちばん先に決め、名所・池・洞窟はその後（火山が名所や川の上に重ならないように）
        let volcanoes = |s: &PlanetShape| {
            if let Some(vd) = d.get("volcanoes").filter(|v| !v.is_null()) {
                let n = vd.i("count", 0);
                if n > 0 {
                    s.make_volcanoes(n as usize, pair(vd, "radius", (800.0, 1500.0)), pair(vd, "height", (150.0, 300.0)), vd.f("crater", 0.16),
                                     vd.f("depth", 0.22));
                }
            }
        };
        let shape = if earth {
            let mut e = EarthData {
                sea: d.f("sea_level", 0.0),
                mountain_h: d.f("mountain_height", 45.0),
                hill_h: d.f("hill_height", 4.0),
                flat_r: d.f("spawn_flat_radius", 38.0),
                spawn_h: d.f("spawn_height", 3.0),
                n_caves: d.i("caves", 220),
                n_ponds: d.i("ponds", 260),
                rivers: d.f("rivers", 0.0),
                relief: d.f("relief", 0.0),
                deco: Deco { drip_share: d.f("dripstone_caves", 0.25), cavern_share: d.f("cavern_caves", 0.06), ..Default::default() },
                ..Default::default()
            };
            let sr: Vec<f64> = d.list("spawn_range").iter().filter_map(as_f64).collect();
            if sr.len() >= 2 {
                e.range_dist = sr[0];
                e.range_w = sr[1];
            }
            if sr.len() >= 3 {
                e.range_h = sr[2];
            }
            let bare = PlanetShape::new(radius, e.mountain_h, freq, seed, position, Some(e.params(true)))?;
            volcanoes(&bare);
            // 地形の名所：定義の "landmarks" を、種ごとに合う所へ置く（core::landmarks）
            let marks = d.list("landmarks");
            if !marks.is_empty() {
                e.features = crate::core::landmarks::place(&bare, &e, marks, radius, seed)?;
                // 滝のある沢は、名所を置いた後の地形に通す
                let with = PlanetShape::new(radius, e.mountain_h, freq, seed, position, Some(e.params(true)))?;
                with.copy_volcanoes(&bare);
                for f in e.features.iter_mut().filter(|f| f.kind == Kind::Tepui) {
                    f.streams = crate::core::landmarks::tepui_streams(&with, f, e.sea, radius);
                }
            }
            let feat_top = e.features.iter().map(|f| f.height + 60.0).fold(0.0, f64::max);
            // 山・丘のほかに、台地（90 m）・砂丘（8 m）・陸の土台（45 m）の分
            bound = radius + e.mountain_h * 1.4 + e.hill_h * 2.0 + 160.0 + feat_top + vol_top;
            amp = e.mountain_h;
            // 池・洞窟を作る間の高さは、それらの無い地形で計算する
            let ground = PlanetShape::new(radius, amp, freq, seed, position, Some(e.params(true)))?;
            ground.copy_volcanoes(&bare);
            e.make_ponds(&ground, radius, seed)?;
            e.make_caves(&ground, radius, seed)?;
            let s = PlanetShape::new(radius, amp, freq, seed, position, Some(e.params(false)))?;
            s.copy_volcanoes(&bare);
            s.set_cave_deco(e.deco.halls.clone(), e.deco.drips.clone(), e.deco.lakes.clone());
            ed = Some(Box::new(e));
            s
        } else {
            let s = PlanetShape::new(radius, amp, freq, seed, position, None)?;
            volcanoes(&s);
            s
        };
        Ok(Planet {
            defn: d,
            defn_override: overrides.clone(),
            id,
            name,
            center: position,
            center0: position,
            radius,
            gm,
            amp,
            freq,
            seed,
            craters: Vec::new(),
            felled: Vec::new(),
            lodes: Default::default(),
            version: 0,
            bound,
            lipschitz,
            star: d_star,
            star_gm: 0.0,
            orbit: None,
            ovel: [0.0; 3],
            oacc: [0.0; 3],
            soi: 0.0,
            terrain: PlanetTerrain {
                shape: Arc::new(shape),
                earth: ed,
                ncr: AtomicUsize::new(usize::MAX),
                flood_target: Vec::new(),
                flood_now: Vec::new(),
                flood_ncr: -1,
                flood_acc: 0.0,
            },
        })
    }

    /// 地球型か
    pub fn is_earth(&self) -> bool {
        self.terrain.earth.is_some()
    }
    /// 地球型の値
    pub fn earth(&self) -> Option<&EarthData> {
        self.terrain.earth.as_deref()
    }
    /// 地形の名所
    pub fn landmarks(&self) -> &[Feature] {
        self.earth().map_or(&[], |e| &e.features)
    }
    /// 水（海・池）があるか
    pub fn has_water(&self) -> bool {
        self.is_earth()
    }
    /// 洞窟・くり抜きがあるか
    pub fn has_caves(&self) -> bool {
        self.is_earth() || self.terrain.shape.has_bores()
    }

    /// Rust の地形。中心・掘削跡が変わっていたら渡し直す
    pub fn shape(&self) -> &PlanetShape {
        let s = &*self.terrain.shape;
        if s.center() != self.center {
            s.set_center(self.center);
        }
        if self.terrain.ncr.load(Ordering::Relaxed) != self.craters.len() {
            s.set_craters(&self.craters);
            self.terrain.ncr.store(self.craters.len(), Ordering::Relaxed);
        }
        s
    }
    /// 地形を共有する（別のスレッド・地図から使う）
    pub fn shape_arc(&self) -> Arc<PlanetShape> {
        self.shape();
        self.terrain.shape.clone()
    }
    /// 掘削跡を入れ替えた（数が同じでも渡し直す）
    pub fn craters_changed(&mut self) {
        self.terrain.ncr.store(usize::MAX, Ordering::Relaxed);
        self.version += 1;
    }
    /// 中心を c に動かす（公転）
    pub fn move_center(&mut self, c: V3) {
        self.center = c;
        self.terrain.shape.set_center(c);
    }

    /// 地表の空気の密度（気圧に比例。101.3 kPa で 1.225 kg/m³）
    pub fn air_density(&self) -> f64 {
        let kpa = self.defn.get("atmosphere_pressure").and_then(as_f64).unwrap_or(101.3);
        1.225 * (kpa / 101.3).max(0.0)
    }
    /// 物理に渡すこのティックの値（大気の 1/e の高さは空の色と同じ：半径の 1/4、30 m 以上）
    pub fn params(&self) -> PlanetParams {
        PlanetParams {
            bound: self.bound,
            lipschitz: self.lipschitz,
            gm: self.gm,
            radius: self.radius,
            has_water: self.has_water(),
            air: self.air_density(),
            air_h: (self.radius * 0.25).max(30.0),
            soi: self.soi,
            acc: self.oacc,
        }
    }
    /// 物理に渡す惑星（PlanetCtx）
    pub fn ctx(&self) -> PlanetCtx {
        self.shape().ctx(&self.params())
    }

    /// 掘った穴の水：掘削跡が増えたら、どこまで水が満ちるかを計算し直し、今の水面を毎秒 1 m ずつ上げる。
    /// 読み込んだときの穴は、はじめから満ちた状態。水面が変わったら（0.25 秒ごとに）version を上げて描き直させる
    pub fn update_water(&mut self, dt: f64) -> bool {
        if !self.has_water() {
            return false;
        }
        let n = self.craters.len() as i64;
        let mut changed = false;
        if self.terrain.flood_ncr != n {
            let tg = self.shape().flood_targets();
            let t = &mut self.terrain;
            let first = t.flood_ncr < 0 && t.flood_now.is_empty();
            let old = t.flood_now.clone();
            t.flood_now = (0..tg.len())
                .map(|i| {
                    if !tg[i].is_finite() {
                        f64::NEG_INFINITY
                    } else if first {
                        tg[i]
                    } else if i < old.len() && old[i].is_finite() {
                        old[i].min(tg[i])
                    } else {
                        // 新しく水が来た穴：底から満ちる
                        let c = &self.craters[i];
                        ((c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt() - c[3]).min(tg[i])
                    }
                })
                .collect();
            t.flood_target = tg;
            t.flood_ncr = n;
            changed = true;
        }
        {
            let t = &mut self.terrain;
            for i in 0..t.flood_now.len().min(t.flood_target.len()) {
                if t.flood_now[i].is_finite() && t.flood_now[i] < t.flood_target[i] {
                    t.flood_now[i] = (t.flood_now[i] + dt).min(t.flood_target[i]);
                    changed = true;
                }
            }
        }
        if !changed {
            return false;
        }
        let fl = self.floods_now();
        self.shape().set_floods(&fl);
        let t = &mut self.terrain;
        t.flood_acc += dt;
        let filling = t.flood_now.iter().zip(t.flood_target.iter()).any(|(a, b)| a.is_finite() && a < b);
        if t.flood_acc >= 0.25 || !filling {
            t.flood_acc = 0.0;
            self.version += 1;
        }
        true
    }
    /// 水の満ちた掘削跡 [[x, y, z, 半径, 水面の半径]]（惑星ローカル。描画・水深に使う）
    pub fn floods_now(&self) -> Vec<[f64; 5]> {
        self.craters
            .iter()
            .zip(self.terrain.flood_now.iter())
            .filter(|(_, l)| l.is_finite())
            .map(|(c, l)| [c[0], c[1], c[2], c[3], *l])
            .collect()
    }

    fn dirs_of(&self, p: &[V3]) -> (Vec<V3>, Vec<f64>) {
        let c = self.center;
        let mut d = Vec::with_capacity(p.len());
        let mut r = Vec::with_capacity(p.len());
        for q in p {
            let v = v3::sub(*q, c);
            let l = v3::norm(v);
            let m = l.max(1e-9);
            d.push(v3::scl(v, 1.0 / m));
            r.push(l);
        }
        (d, r)
    }

    /// 単位方向の地表半径（ノイズを直接計算）
    pub fn surface_radius_exact(&self, dirs: &[V3]) -> Vec<f64> {
        self.shape().surface_radius_exact(dirs)
    }
    /// タイルにキャッシュした値 [地表半径, 水面半径] を補間
    pub fn sample(&self, dirs: &[V3]) -> Vec<[f64; 2]> {
        self.shape().sample(dirs)
    }
    pub fn surface_radius(&self, dirs: &[V3]) -> Vec<f64> {
        self.sample(dirs).iter().map(|x| x[0]).collect()
    }
    /// 水面の半径
    pub fn water_radius(&self, dirs: &[V3]) -> Vec<f64> {
        self.sample(dirs).iter().map(|x| x[1]).collect()
    }
    /// タイルに保存する値（補間しない値）
    pub fn tile_values(&self, dirs: &[V3]) -> Vec<[f64; 2]> {
        self.shape().tile_values(dirs)
    }
    /// 地球型：池を除いた地表の高さ（半径からの m。球の惑星は exact の高さ）
    pub fn height0(&self, dirs: &[V3]) -> Vec<f64> {
        match self.shape().height0(dirs) {
            Ok(h) => h,
            Err(_) => self.surface_radius_exact(dirs).into_iter().map(|r| r - self.radius).collect(),
        }
    }
    /// 出現地点から地表に沿って (x, z) m 離れた方向
    pub fn dir_at(&self, ox: f64, oz: f64) -> V3 {
        dir_at(self.radius, ox, oz)
    }

    /// 鉱床の重み：[(定義, 重み)]
    pub fn deposit_weights(&self, dirs: &[V3], h: &[f64]) -> Vec<(&Val, Vec<f64>)> {
        let mut out = vec![];
        let mut vp: Option<Vec<[f64; 3]>> = None;
        for (k, dep) in self.defn.list("deposits").iter().enumerate() {
            let th = dep.f("threshold", 0.6);
            let fr = dep.f("freq", 40.0);
            let add_k = 13.0 * k as f64;
            let ds = dep.i("seed", 50 + k as i64);
            let n: Vec<f64> = dirs
                .iter()
                .map(|d| fbm([d[0] * fr + 17.0 + add_k, d[1] * fr + 17.0 + add_k, d[2] * fr + 17.0 + add_k], self.seed + ds, 3))
                .collect();
            let mut w: Vec<f64> = n.iter().map(|x| ss(th, th + 0.035, *x)).collect();
            if let Some(mh) = dep.get("min_height").and_then(as_f64) {
                for (wi, hi) in w.iter_mut().zip(h) {
                    *wi *= ss(mh - 2.0, mh + 2.0, *hi);
                }
            }
            // 火口とそのまわりにも（ノイズのしきい値を下げて、まだらに。A-13）
            if dep.b("near_volcano", false) {
                let vp = vp.get_or_insert_with(|| self.volcano_paint(dirs));
                let vth = dep.f("volcano_threshold", 0.5);
                for (q, wi) in w.iter_mut().enumerate() {
                    *wi = wi.max(ss(vth, vth + 0.05, n[q]) * vp[q][0]);
                }
            }
            out.push((dep, w));
        }
        out
    }
    /// 火山の地面 [(硫黄の出やすさ, 黒い岩, 溶岩)]（火山の無い惑星は 0）
    pub fn volcano_paint(&self, dirs: &[V3]) -> Vec<[f64; 3]> {
        let s = self.shape();
        if s.volcanoes().is_empty() {
            return vec![[0.0; 3]; dirs.len()];
        }
        s.volcano_paint(dirs)
    }
    /// 火山の色と鉱床の色を混ぜる
    pub fn deposit_tint(&self, dirs: &[V3], h: &[f64], mut col: Vec<V3>) -> Vec<V3> {
        // 火山の黒い岩と、火口の底の溶岩（赤く光る）
        let vp = self.volcano_paint(dirs);
        const BASALT: V3 = [0.2, 0.18, 0.18];
        const LAVA: V3 = [0.95, 0.35, 0.08];
        for (cl, p) in col.iter_mut().zip(&vp) {
            let (rk, lv) = (p[1] * 0.85, p[2]);
            for a in 0..3 {
                cl[a] = cl[a] * (1.0 - rk) + BASALT[a] * rk;
                cl[a] = cl[a] * (1.0 - lv) + LAVA[a] * lv;
            }
        }
        for (dep, w) in self.deposit_weights(dirs, h) {
            if let Some(c) = dep.v3("color") {
                let st = dep.f("strength", 0.85);
                for (q, cl) in col.iter_mut().enumerate() {
                    let wq = w[q] * st;
                    for a in 0..3 {
                        cl[a] = cl[a] * (1.0 - wq) + c[a] * wq;
                    }
                }
            }
        }
        col
    }
    fn base_col(&self, n: usize) -> Vec<V3> {
        vec![self.defn.v3("color").unwrap_or([0.45, 0.55, 0.35]); n]
    }
    /// 舗装（MOD の街・道）の色を混ぜる。coarse：遠景（点がメッシュの格子に並ぶ）。となりの点との間隔だけ細い道をぼかす
    pub fn pave_tint(&self, d: &[V3], mut col: Vec<V3>, coarse: bool) -> Vec<V3> {
        let s = self.shape();
        if s.shape.paving.read().map_or(true, |p| p.is_empty()) {
            return col;
        }
        let rad = s.shape.radius;
        let gap = |i: usize, j: usize| -> f64 { v3::dist(d[i], d[j]) * rad };
        let n = d.len();
        let blurs: Vec<f64> = (0..n)
            .map(|i| {
                if coarse && n > 1 {
                    let a = if i > 0 { gap(i, i - 1) } else { f64::INFINITY };
                    let b = if i + 1 < n { gap(i, i + 1) } else { f64::INFINITY };
                    a.min(b)
                } else {
                    0.0
                }
            })
            .collect();
        let pv = s.shape.pave_many(d, &blurs); // 鍵は 1 回・並列（A-27）
        for ((rgb, w), c) in pv.into_iter().zip(col.iter_mut()) {
            if w > 0.0 {
                for k in 0..3 {
                    c[k] = c[k] * (1.0 - w) + rgb[k] * w;
                }
            }
        }
        col
    }
    /// 地形の名所の色を混ぜる。戻り値：(色, 名所の水面（無ければ -1e9）)
    fn feature_tint(&self, d: &[V3], h: &[f64], slope: &[f64], mut col: Vec<V3>, river: Option<&[f64]>) -> (Vec<V3>, Vec<f64>) {
        let n = h.len();
        let Some(e) = self.earth() else { return (col, vec![-1e9; n]) };
        if e.features.is_empty() && e.rivers <= 0.0 {
            return (col, vec![-1e9; n]);
        }
        let Ok(v) = self.shape().features_at(d, h, slope, river) else { return (col, vec![-1e9; n]) };
        let mut water = vec![-1e9; n];
        for i in 0..n {
            let f = &v[i];
            let w = f[3].clamp(0.0, 1.0);
            for k in 0..3 {
                col[i][k] = col[i][k] * (1.0 - w) + f[k] * w;
            }
            water[i] = f[6];
        }
        (col, water)
    }
    /// 地表の点の気候 [気温, 湿り気]
    pub fn clim(&self, d: &[V3], h: &[f64]) -> Vec<[f64; 2]> {
        self.shape().climate(d, h).unwrap_or_else(|_| vec![[0.5, 0.5]; d.len()])
    }

    /// 遠景用：半径と色
    pub fn far_samples(&self, d: &[V3]) -> (Vec<f64>, Vec<V3>) {
        let Some(e) = self.earth() else {
            let r = self.surface_radius_exact(d);
            let h: Vec<f64> = r.iter().map(|x| x - self.radius).collect();
            let col = self.deposit_tint(d, &h, self.base_col(d.len()));
            return (r, self.pave_tint(d, col, true));
        };
        let rad = self.radius;
        // 遠景では池は省略（海だけ）。高さと川の水面を 1 回で（A-29）
        let hr = self.shape().height_rw(d).unwrap_or_else(|_| vec![[0.0, -1e9]; d.len()]);
        let h: Vec<f64> = hr.iter().map(|c| c[0]).collect();
        let rw: Vec<f64> = hr.iter().map(|c| c[1]).collect();
        // 傾きは近くの高さとの差から
        let ee = 3.0 / rad;
        let d2: Vec<V3> = d.iter().map(|x| unit(v3::madd(*x, tangent_frame(*x).0, ee))).collect();
        let h2 = self.height0(&d2);
        let slope: Vec<f64> = h2.iter().zip(&h).map(|(a, b)| ((a - b).abs() / 3.0).clamp(0.0, 1.0)).collect();
        let cl = self.clim(d, &h);
        let col = e.palette(&h, &slope, None, &cl);
        let col = self.deposit_tint(d, &h, col);
        let (col, fwater) = self.feature_tint(d, &h, &slope, col, Some(&rw));
        let mut col = self.pave_tint(d, col, true);
        let mut r = vec![0.0; d.len()];
        for i in 0..d.len() {
            // 海と、名所の湖（入り江・石灰棚・段々の湖・峡谷の川）
            let lvl = e.sea.max(fwater[i]);
            let wet = lvl > h[i];
            if wet {
                col[i] = if fwater[i] > e.sea { [0.25, 0.55, 0.62] } else { SEA_FAR };
            }
            r[i] = rad + if wet { lvl } else { h[i] };
        }
        (r, col)
    }

    /// 近景の地表の色（頂点ごと）。dirs：単位方向、r：地表の半径、normals：法線
    pub fn surface_color(&self, d: &[V3], r: &[f64], normals: &[V3]) -> Vec<V3> {
        let rad = self.radius;
        let h: Vec<f64> = r.iter().map(|x| x - rad).collect();
        let Some(e) = self.earth() else {
            let col = self.deposit_tint(d, &h, self.base_col(d.len()));
            return self.pave_tint(d, col, false);
        };
        let slope: Vec<f64> =
            d.iter().zip(normals).map(|(d, n)| ((1.0 - v3::dot(*n, *d).clamp(0.0, 1.0)) * 3.3).clamp(0.0, 1.0)).collect();
        // 水面：タイルを作らずに（新しい場所でタイルを大量に作ると止まる。X-15）
        let w: Vec<f64> = self.shape().sample_quick(d).iter().map(|s| s[1] - rad).collect();
        let cl = self.clim(d, &h);
        let col = e.palette(&h, &slope, Some(&w), &cl);
        // 鉱石の色の後に名所の色（名所の地面が勝つように）
        let col = self.deposit_tint(d, &h, col);
        let col = self.feature_tint(d, &h, &slope, col, None).0;
        self.pave_tint(d, col, false)
    }

    /// 高さと傾きから地表の色（気候はふつう）
    pub fn palette(&self, h: &[f64], slope: &[f64], water_h: Option<&[f64]>) -> Vec<V3> {
        match self.earth() {
            Some(e) => e.palette(h, slope, water_h, &[]),
            None => self.base_col(h.len()),
        }
    }

    fn cave_res(&self) -> Option<&str> {
        self.defn.get("cave_resource").filter(|v| truthy(v)).and_then(|v| v.as_str())
    }

    /// 点 q（惑星ローカル）のまわりの鉱脈の資源（坑道の壁から LODE_DEPTH m まで）
    fn lode_at(&self, q: V3) -> Option<String> {
        self.lodes.read().ok()?.iter().find(|l| capsule(q, l) < LODE_DEPTH).map(|l| l.3.clone())
    }

    /// 地球型：鉱床でない地面の資源。深さ・気候・高さで決まる（浜と砂漠は砂、草地は土、その下は粘土と石灰岩まじりの石）
    fn plain_res(&self, d: V3, h: f64, depth: f64) -> &'static str {
        let Some(e) = self.earth() else { return "stone" };
        let [t, m] = self.clim(&[d], &[h])[0];
        let arid = ss(0.45, 0.75, t) * ss(0.5, 0.2, m);
        let sandy = h < e.sea + 1.6 || arid > 0.6;
        // 傾きの急な所・高い山は、表面から岩
        let slope = {
            let d2 = unit(v3::madd(d, tangent_frame(d).0, 3.0 / self.radius));
            ((self.height0(&[d2])[0] - self.height0(&[d])[0]).abs() / 3.0).min(1.0)
        };
        if slope > 0.6 || t < -0.05 {
            return "stone";
        }
        match depth {
            x if sandy && x < 3.0 => "silica",
            x if x < 0.7 => "soil",
            x if x < 2.2 && m > 0.3 => "clay",
            _ => "stone",
        }
    }

    /// 掘ると草も採れる所か（草の茂った地表だけ）
    pub fn grass_at(&self, world_point: V3) -> bool {
        let q = v3::sub(world_point, self.center);
        let r = v3::norm(q).max(1e-9);
        let d = v3::scl(q, 1.0 / r);
        let s = self.sample(&[d])[0];
        let h = s[0] - self.radius;
        if !self.is_earth() || self.radius + h - r > 0.3 || s[1] > s[0] || self.shape().shape.pave(d).1 > 0.05 {
            return false;
        }
        let [t, m] = self.clim(&[d], &[h])[0];
        crate::core::flora::grassy(t, m) && self.plain_res(d, h, 0.0) == "soil"
    }

    /// その場所を掘ったときに出る資源の ID
    pub fn resource_at(&self, world_point: V3) -> String {
        let q = v3::sub(world_point, self.center);
        if let (Some(res), Some(e)) = (self.cave_res(), self.earth()) {
            let lim = self.defn.f("cave_resource_dist", 3.0);
            if ore_w(&e.deco.ores, q) > 0.3 && self.shape().cave_dist(&[q]).0[0] < lim {
                return res.to_string();
            }
        }
        if let Some(res) = self.lode_at(q) {
            return res;
        }
        let r = v3::norm(q).max(1e-9);
        let d = v3::scl(q, 1.0 / r);
        let h = self.sample(&[d])[0][0] - self.radius;
        for (dep, w) in self.deposit_weights(&[d], &[h]) {
            if w[0] > 0.5 {
                if let Some(s) = dep.get("resource").and_then(|v| v.as_str()) {
                    return s.to_string();
                }
            }
        }
        match self.defn.s("dig_resource", "ore") {
            "ground" => self.plain_res(d, h, self.radius + h - r).to_string(),
            res => res.to_string(),
        }
    }

    /// 鉱山の坑道の壁に、鉱脈の色をまだらに見せる
    fn lode_tint(&self, pts: &[V3], mut col: Vec<V3>) -> Vec<V3> {
        let Ok(lodes) = self.lodes.read() else { return col };
        if lodes.is_empty() || pts.is_empty() {
            return col;
        }
        let near: Vec<&Lode> = lodes.iter().filter(|l| capsule(pts[0], l) < LODE_DEPTH + 60.0).collect();
        let color = |res: &str| -> Option<V3> {
            if self.cave_res() == Some(res) {
                return self.defn.v3("cave_resource_color");
            }
            self.defn.list("deposits").iter().find(|d| d.s("resource", "") == res).and_then(|d| d.v3("color"))
        };
        for l in near {
            let Some(c) = color(&l.3) else { continue };
            for (p, o) in pts.iter().zip(col.iter_mut()) {
                if capsule(*p, l) < LODE_DEPTH {
                    let n = fbm([p[0] * 0.7 + 9.0, p[1] * 0.7 + 9.0, p[2] * 0.7 + 9.0], self.seed + 78, 2);
                    *o = v3::lerp(*o, c, ss(0.42, 0.56, n) * 0.85);
                }
            }
        }
        col
    }

    /// 地中（掘った穴・洞窟の壁）の色を鉱床に合わせて変える（洞窟の壁のまわりに鉱石の粒をまだらに見せる）
    pub fn underground_tint(&self, pts: &[V3], col: Vec<V3>) -> Vec<V3> {
        let col = self.lode_tint(pts, col);
        let (Some(_), Some(e), Some(c)) = (self.cave_res(), self.earth(), self.defn.v3("cave_resource_color")) else { return col };
        if pts.is_empty() {
            return col;
        }
        let d = self.shape().cave_dist(pts).0;
        let lim = self.defn.f("cave_resource_dist", 3.0);
        let nz: Vec<f64> = pts.iter().map(|p| fbm([p[0] * 1.1 + 5.0, p[1] * 1.1 + 5.0, p[2] * 1.1 + 5.0], self.seed + 77, 2)).collect();
        // 点の箱に触れる星鉱石のかたまり・鍾乳洞だけ調べる
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for p in pts {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        let ores = spheres_in(&e.deco.ores, lo, hi, 0.5);
        let lime = spheres_in(&e.deco.lime, lo, hi, 0.5);
        let limestone = [0.74, 0.69, 0.58];
        (0..pts.len())
            .map(|i| {
                let mut o = col[i];
                // 鍾乳洞の壁は明るい石灰岩の色
                if !lime.is_empty() {
                    let lw = lime.iter().map(|s| 1.0 - ss(s[3] - 2.0, s[3], v3::norm(v3::sub(pts[i], [s[0], s[1], s[2]])))).fold(0.0, f64::max);
                    let lw = lw * (1.0 - ss(lim - 0.5, lim + 1.0, d[i])) * 0.8;
                    o = v3::lerp(o, limestone, lw);
                }
                if ores.is_empty() {
                    return o;
                }
                // 星鉱石：洞窟のいちばん奥にだけ、びっしりと
                let near = (1.0 - ss(lim - 0.5, lim, d[i])) * ore_w(&ores, pts[i]);
                let spots = ss(0.45, 0.55, nz[i]);
                let w = near * (0.55 + 0.4 * spots);
                v3::lerp(o, c, w)
            })
            .collect()
    }

    /// 洞窟（くり抜き）までの (距離, 向き)（惑星ローカル座標）
    pub fn cave_dist(&self, q: &[V3]) -> (Vec<f64>, Vec<V3>) {
        self.shape().cave_dist(q)
    }
    /// center_local の周り radius 以内にあるカプセルの番号
    pub fn caves_near(&self, c: V3, radius: f64) -> Vec<usize> {
        let Some(e) = self.earth() else { return vec![] };
        (0..e.cave_a.len()).filter(|&k| seg_dist(c, e.cave_a[k], e.cave_b[k], e.cave_ra[k], e.cave_rb[k]).0 < radius).collect()
    }
    /// 惑星ローカルの点から radius 以内の大空洞の箱 [(lo, hi)]（洞窟の描画で、細かく作る所）
    pub fn deco_boxes(&self, c: V3, radius: f64) -> Vec<(V3, V3)> {
        let Some(e) = self.earth() else { return vec![] };
        e.deco
            .halls
            .iter()
            .filter(|h| v3::dist([h[0], h[1], h[2]], c) < radius + h[3] + 2.0)
            .map(|h| {
                let m = h[3].max(h[4]) + 1.5;
                ([h[0] - m, h[1] - m, h[2] - m], [h[0] + m, h[1] + m, h[2] + m])
            })
            .collect()
    }
    /// くり抜き（線路のトンネルなど）を差し替える（惑星ローカル。A-24）
    pub fn set_bores(&self, a: &[V3], b: &[V3], r: &[f64]) -> Result<(), String> {
        self.shape().set_bores(a, b, r)
    }
    /// 惑星ローカルの点から radius 以内のくり抜き [(a, b, 半径)]
    pub fn bore_caps(&self, c: V3, radius: f64) -> Vec<(V3, V3, f64)> {
        self.shape().bore_caps(c, radius)
    }
    /// 惑星ローカルの点がくり抜きの中か
    pub fn in_bores(&self, q: &[V3]) -> Vec<bool> {
        self.shape().in_bores(q)
    }

    /// 世界座標の点の水深（水面からの深さ。水の外は負）
    pub fn water_depth(&self, p: &[V3]) -> Vec<f64> {
        let (d, r) = self.dirs_of(p);
        let s = self.sample(&d);
        // 湖底より 1 m 以上下の地中は水の外（湖の下を通るトンネル・地下駅が水の中になっていた。A-47）
        let mut v: Vec<f64> = s.iter().zip(&r).map(|(s, r)| if s[1] > s[0] && *r > s[0] - 1.0 { s[1] - r } else { -1e9 }).collect();
        let fl = self.floods_now();
        if !fl.is_empty() {
            for (k, (dd, rr)) in d.iter().zip(&r).enumerate() {
                v[k] = v[k].max(flood_depth(&fl, v3::scl(*dd, *rr)));
            }
        }
        // 地底湖（A-40）。くり抜き（線路のトンネル・地下駅）の中は数えない（A-47）
        if let Some(e) = self.earth().filter(|e| !e.deco.lakes.is_empty()) {
            let mut wet: Vec<(usize, f64, V3)> = vec![];
            for (k, (dd, rr)) in d.iter().zip(&r).enumerate() {
                let q = v3::scl(*dd, *rr);
                let w = flood_depth(&e.deco.lakes, q);
                if w > v[k] {
                    wet.push((k, w, q));
                }
            }
            if !wet.is_empty() {
                let qs: Vec<V3> = wet.iter().map(|x| x.2).collect();
                for ((k, w, _), b) in wet.into_iter().zip(self.in_bores(&qs)) {
                    if !b {
                        v[k] = w;
                    }
                }
            }
        }
        v
    }

    /// 世界座標 → 符号付き距離（負=地中）
    pub fn sdf(&self, p: &[V3]) -> Vec<f64> {
        self.shape().sdf(p)
    }
    /// (地形の距離, 掘削跡込みの地形の距離, 洞窟の距離 or None)。描画用
    pub fn sdf_parts(&self, p: &[V3]) -> (Vec<f64>, Vec<f64>, Option<Vec<f64>>) {
        let c = self.center;
        let (d, r) = self.dirs_of(p);
        let s = self.sample(&d);
        let h: Vec<f64> = r.iter().zip(&s).map(|(r, s)| r - s[0]).collect();
        let mut dd = h.clone();
        if !self.craters.is_empty() {
            for (q, pp) in p.iter().enumerate() {
                let ql = v3::sub(*pp, c);
                let mut m = f64::INFINITY;
                for k in &self.craters {
                    m = m.min(v3::dist(ql, [k[0], k[1], k[2]]) - k[3]);
                }
                dd[q] = h[q].max(-m);
            }
        }
        let cv = if self.has_caves() {
            let ql: Vec<V3> = p.iter().map(|x| v3::sub(*x, c)).collect();
            Some(self.cave_dist(&ql).0)
        } else {
            None
        };
        (h, dd, cv)
    }
    /// 距離と勾配（法線）を同時に求める
    pub fn sdf_grad(&self, p: &[V3], eps: f64) -> (Vec<f64>, Vec<V3>) {
        self.shape().sdf_grad(p, eps)
    }
    pub fn normal(&self, p: &[V3]) -> Vec<V3> {
        self.sdf_grad(p, SDF_EPS).1
    }
    /// 点の上の向き（中心から外向き）
    pub fn up(&self, p: V3) -> V3 {
        let v = v3::sub(p, self.center);
        v3::scl(v, 1.0 / v3::norm(v).max(1e-9))
    }
    /// 重力加速度（中心の近くは半径の半分で頭打ち）
    pub fn gravity(&self, p: &[V3]) -> Vec<V3> {
        let c = self.center;
        p.iter()
            .map(|x| {
                let q = v3::sub(c, *x);
                let r2 = v3::dot(q, q).max((self.radius * 0.5).powf(2.0));
                v3::scl(q, self.gm / (r2 * r2.sqrt()))
            })
            .collect()
    }
    /// 掘る（掘削跡を足す）
    pub fn dig(&mut self, world_point: V3, radius: f64) {
        let l = v3::sub(world_point, self.center);
        self.craters.push([l[0], l[1], l[2], radius]);
        self.version += 1;
    }
    /// 球面行進で地表との交点 (t, 点) か None
    pub fn raycast(&self, origin: V3, direction: V3, max_dist: f64) -> Option<(f64, V3)> {
        self.shape().raycast(origin, direction, max_dist, self.lipschitz)
    }
    /// 水面との交点（目が水中にあるときは None）
    pub fn water_raycast(&self, origin: V3, direction: V3, max_dist: f64) -> Option<(f64, V3)> {
        if !self.has_water() {
            return None;
        }
        self.shape().water_raycast(origin, direction, max_dist)
    }

    /// world.json の planets に書く値
    pub fn to_save(&self) -> Val {
        let mut d = crate::util::Dict::new();
        d.insert("def".into(), self.defn.get("id").cloned().unwrap_or(Val::String(self.id.clone())));
        d.insert("position".into(), v3_val(self.center0));
        d.insert("craters".into(), Val::Array(self.craters.iter().map(|c| Val::Array(c.iter().map(|x| num(*x)).collect())).collect()));
        d.insert("felled".into(), Val::Array(self.felled.iter().map(|p| v3_val(*p)).collect()));
        match &self.orbit {
            Some(o) => {
                let mut od = crate::util::Dict::new();
                od.insert("around".into(), Val::from(o.parent));
                od.insert("axis".into(), v3_val(o.axis));
                od.insert("t0".into(), num(o.t0));
                if let Some(p) = o.period {
                    od.insert("period".into(), num(p));
                }
                d.insert("orbit".into(), Val::Object(od));
            }
            None => {
                d.insert("orbit".into(), Val::Bool(false));
            }
        }
        if !self.defn_override.is_null() {
            d.insert("override".into(), self.defn_override.clone());
        }
        Val::Object(d)
    }
    /// world.json の値から掘削跡を読む（[[x, y, z, 半径]]）
    pub fn load_craters(&mut self, v: &Val) {
        self.craters = v
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|c| {
                        let c = c.as_array()?;
                        if c.len() < 4 {
                            return None;
                        }
                        Some([as_f64(&c[0])?, as_f64(&c[1])?, as_f64(&c[2])?, as_f64(&c[3])?])
                    })
                    .collect()
            })
            .unwrap_or_default();
        self.craters_changed();
    }
    /// 切った木を読む（[[x, y, z]]）
    pub fn load_felled(&mut self, v: &Val) {
        self.felled = v.as_array().map(|a| a.iter().filter_map(crate::util::val::as_v3).collect()).unwrap_or_default();
    }
    /// 公転の速度（公転しなければ 0）
    pub fn orbit_vel(&self) -> V3 {
        self.ovel
    }
    /// 公転しているか
    pub fn orbiting(&self) -> bool {
        self.orbit.is_some()
    }
    /// 定義の位置（world.json の position）を読む
    pub fn position_of(pd: &Val) -> V3 {
        pd.get("position").and_then(as_v3).unwrap_or([0.0; 3])
    }
}
