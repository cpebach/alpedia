//! 惑星の地形。
//!
//! 地表の高さはキューブマップ状のタイルにキャッシュし、双線形補間で引く。
//! 池・洞窟の配置（乱数で作る部分）は呼ぶ側が作って渡す（作るのは読み込み時の1回だけなので。shape_api::EarthParams）。

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, RwLock};

use rayon::prelude::*;

/// これより多い点はまとめて並列に計算する（地球型は 1 点が重い。X-15）
const PAR_MIN: usize = 64;

const M1: u32 = 374761393;
const M2: u32 = 668265263;
const M3: u32 = 2246822519;
const M4: u32 = 1274126177;

/// 値ノイズ（0..1）。planet.value_noise と同じ。
#[inline]
pub fn value_noise(p: [f64; 3], seed: i64) -> f64 {
    let fl = [p[0].floor(), p[1].floor(), p[2].floor()];
    let f = [p[0] - fl[0], p[1] - fl[1], p[2] - fl[2]];
    let u = [f[0] * f[0] * (3.0 - 2.0 * f[0]), f[1] * f[1] * (3.0 - 2.0 * f[1]), f[2] * f[2] * (3.0 - 2.0 * f[2])];
    let i = [(fl[0] as i64) as u32, (fl[1] as i64) as u32, (fl[2] as i64) as u32];
    let s = ((seed as i128 * 1442695041) & 0xFFFF_FFFF) as u32;
    let hx = [i[0].wrapping_mul(M1), i[0].wrapping_add(1).wrapping_mul(M1)];
    let hy = [i[1].wrapping_mul(M2), i[1].wrapping_add(1).wrapping_mul(M2)];
    let hz = [i[2].wrapping_mul(M3).wrapping_add(s), i[2].wrapping_add(1).wrapping_mul(M3).wrapping_add(s)];
    let wx = [1.0 - u[0], u[0]];
    let wy = [1.0 - u[1], u[1]];
    let wz = [1.0 - u[2], u[2]];
    let mut out = 0.0;
    for dx in 0..2 {
        for dy in 0..2 {
            let hxy = hx[dx].wrapping_add(hy[dy]);
            let wxy = wx[dx] * wy[dy];
            for dz in 0..2 {
                let mut h = hxy.wrapping_add(hz[dz]);
                h = (h ^ (h >> 13)).wrapping_mul(M4);
                h ^= h >> 16;
                out += wxy * wz[dz] * ((h & 0xFFFF) as f64 * (1.0 / 65535.0));
            }
        }
    }
    out
}

#[inline]
pub fn fbm(p: [f64; 3], seed: i64, octaves: i64) -> f64 {
    let (mut total, mut amp, mut freq, mut norm) = (0.0, 1.0, 1.0, 0.0);
    for o in 0..octaves {
        total += amp * value_noise([p[0] * freq, p[1] * freq, p[2] * freq], seed + o * 31);
        norm += amp;
        amp *= 0.5;
        freq *= 2.0;
    }
    total / norm
}

#[inline]
fn smoothstep(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// features.rs から使う
pub fn fbm_pub(p: [f64; 3], seed: i64, octaves: i64) -> f64 {
    fbm(p, seed, octaves)
}
pub fn ridged_pub(p: [f64; 3], seed: i64, octaves: i64) -> f64 {
    ridged(p, seed, octaves)
}

#[inline]
fn ridged(p: [f64; 3], seed: i64, octaves: i64) -> f64 {
    let n = (fbm(p, seed, octaves) - 0.5) / 0.12;
    (1.0 - n.abs() * 0.6).clamp(0.0, 1.0).powi(2)
}

#[inline]
fn affine(d: [f64; 3], k: f64, c: f64) -> [f64; 3] {
    [d[0] * k + c, d[1] * k + c, d[2] * k + c]
}

#[inline]
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// 地球型の地形の値（池・洞窟の配置を含む）。
pub struct Earth {
    pub sea: f64,
    pub mountain_h: f64,
    pub hill_h: f64,
    pub flat_r: f64,
    pub spawn_h: f64,
    pub ponds_dir: Vec<[f64; 3]>,
    pub ponds_rad: Vec<f64>,
    pub ponds_depth: Vec<f64>,
    pub ponds_level: Vec<f64>,
    pub cave_a: Vec<[f64; 3]>,
    pub cave_b: Vec<[f64; 3]>,
    pub cave_ra: Vec<f64>,
    pub cave_rb: Vec<f64>,
    pub cell: f64,
    pub cave_index: HashMap<i64, (usize, usize)>,
    pub cave_cap: Vec<usize>,
    /// 出現地点のそばの山脈（シナリオ用）：出現地点からの距離と幅（m）。幅 0 なら無し
    pub range_dist: f64,
    pub range_w: f64,
    /// その山脈の高さ（m。0 なら mountain_h）
    pub range_h: f64,
    /// 地形の名所（features.rs。置き場所は core::landmarks が決める）
    pub features: Vec<crate::phys::features::Feature>,
    /// 川（0 で無し、1 がふつう。川の幅の倍率）
    pub rivers: f64,
    /// 起伏（A-33。0 で無し、1 がふつう）：陸の丘陵・丘・谷と、山の多さ
    pub relief: f64,
}

/// 気候の軸（北極の向き）。出現地点（+Y）が温帯になるように傾けてある
/// 川の幅（ノイズの値の幅。だいたい 40 m）
const RIVER_W: f64 = 0.0065;

const POLE: [f64; 3] = [0.6265, 0.7770, 0.0610];

/// 段々（台地）：x を steps 段に分け、段の間を急にする
#[inline]
fn terrace(x: f64, steps: f64) -> f64 {
    let y = x * steps;
    let f = y.floor();
    let r = y - f;
    (f + smoothstep(0.35, 0.65, r)) / steps
}

/// 火山（A-13）：向き d を中心に、半径 r m・高さ h m の円すいの山。頂上に半径 cr m・深さ cd m の火口
#[derive(Clone, Debug)]
pub struct Volcano {
    pub d: [f64; 3],
    pub r: f64,
    pub h: f64,
    pub cr: f64,
    pub cd: f64,
    /// この cos より d から離れた向きは調べない
    cmin: f64,
}

/// 決まった乱数（seed から毎回同じ）
struct Mix(u64);
impl Mix {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }
}

pub struct Shape {
    pub radius: f64,
    pub amp: f64,
    pub freq: f64,
    pub seed: i64,
    pub earth: Option<Earth>,
    n: usize,
    tiles: RwLock<(HashMap<(usize, i64, i64), Arc<Vec<[f64; 2]>>>, VecDeque<(usize, i64, i64)>)>,
    /// 舗装（MOD の街・道。pave.rs）
    pub paving: RwLock<crate::phys::pave::PaveSet>,
    /// 火山（A-13。惑星の定義の "volcanoes" から、最初に一度だけ作る）
    pub volcanoes: std::sync::OnceLock<Vec<Volcano>>,
    /// 形ごとの番号（スレッドごとのタイルの覚えの鍵。A-23）
    uid: u64,
    /// くり抜き（線路のトンネル・切り通しなど。どの惑星でも。A-24）。差し替えるたびに版を上げる
    bores: RwLock<Arc<Bores>>,
    bores_n: std::sync::atomic::AtomicUsize,
    bores_ver: std::sync::atomic::AtomicU64,
    /// 洞窟の飾り（A-40：大空洞・鍾乳石・地底湖）。地球型の惑星を作ったときに一度だけ入れる
    pub cave_deco: std::sync::OnceLock<CaveDeco>,
}

/// 洞窟の飾り（A-40）。
/// - 大空洞（halls）：平らな床の、横に広い楕円体のくり抜き [中心 3, 横の半径, 縦の半径, 床の深さ（中心から下へ）]
/// - 鍾乳石（drips）：くり抜きの中に残す岩の円錐（つらら石・石筍・石柱・星鉱石の結晶）[端 a 3, 端 b 3, a の半径, b の半径]
/// - 地底湖（lakes）：[中心 3, 半径, 水面の半径（惑星の中心から）]。その球の中で水面より低い所が水（掘削跡の水と同じ式）
#[derive(Default)]
pub struct CaveDeco {
    pub halls: Vec<[f64; 6]>,
    pub drips: Vec<[f64; 8]>,
    pub lakes: Vec<[f64; 5]>,
    hidx: HashMap<(i64, i64, i64), Vec<u32>>,
    didx: HashMap<(i64, i64, i64), Vec<u32>>,
}
const DECO_CELL: f64 = 8.0;

fn deco_index(lo: [f64; 3], hi: [f64; 3], k: usize, idx: &mut HashMap<(i64, i64, i64), Vec<u32>>) {
    let c = |x: f64| (x / DECO_CELL).floor() as i64;
    for x in c(lo[0])..=c(hi[0]) {
        for y in c(lo[1])..=c(hi[1]) {
            for z in c(lo[2])..=c(hi[2]) {
                idx.entry((x, y, z)).or_default().push(k as u32);
            }
        }
    }
}

impl CaveDeco {
    pub fn new(halls: Vec<[f64; 6]>, drips: Vec<[f64; 8]>, lakes: Vec<[f64; 5]>) -> Self {
        let mut s = CaveDeco { halls, drips, lakes, ..Default::default() };
        for (k, h) in s.halls.iter().enumerate() {
            let m = h[3].max(h[4]) + MARGIN_DECO;
            deco_index([h[0] - m, h[1] - m, h[2] - m], [h[0] + m, h[1] + m, h[2] + m], k, &mut s.hidx);
        }
        for (k, d) in s.drips.iter().enumerate() {
            let m = d[6].max(d[7]) + MARGIN_DECO;
            let lo = [d[0].min(d[3]) - m, d[1].min(d[4]) - m, d[2].min(d[5]) - m];
            let hi = [d[0].max(d[3]) + m, d[1].max(d[4]) + m, d[2].max(d[5]) + m];
            deco_index(lo, hi, k, &mut s.didx);
        }
        s
    }
    fn key(q: [f64; 3]) -> (i64, i64, i64) {
        ((q[0] / DECO_CELL).floor() as i64, (q[1] / DECO_CELL).floor() as i64, (q[2] / DECO_CELL).floor() as i64)
    }
    /// 大空洞までの距離（中が負）と外向き
    pub fn hall_dist(h: &[f64; 6], q: [f64; 3]) -> (f64, [f64; 3]) {
        let c = [h[0], h[1], h[2]];
        let cl = dot(c, c).sqrt().max(1e-9);
        let u = [c[0] / cl, c[1] / cl, c[2] / cl];
        let v = [q[0] - c[0], q[1] - c[1], q[2] - c[2]];
        let y = dot(v, u);
        let hv = [v[0] - u[0] * y, v[1] - u[1] * y, v[2] - u[2] * y];
        let hl = dot(hv, hv).sqrt();
        let (a, b) = (h[3], h[4]);
        let k0 = ((hl / a).powi(2) + (y / b).powi(2)).sqrt();
        let k1 = ((hl / (a * a)).powi(2) + (y / (b * b)).powi(2)).sqrt().max(1e-12);
        let de = k0 * (k0 - 1.0) / k1;
        let df = -h[5] - y;          // 床（中心から h[5] 下の平らな面）より下は岩
        if df > de {
            return (df, [-u[0], -u[1], -u[2]]);
        }
        let g = [hv[0] / (a * a) + u[0] * y / (b * b), hv[1] / (a * a) + u[1] * y / (b * b), hv[2] / (a * a) + u[2] * y / (b * b)];
        let gl = dot(g, g).sqrt();
        if gl < 1e-12 {
            return (de, u);
        }
        (de, [g[0] / gl, g[1] / gl, g[2] / gl])
    }
    /// 岩の円錐までの距離（中が負）と外向き
    pub fn drip_dist(d: &[f64; 8], q: [f64; 3]) -> (f64, [f64; 3]) {
        let (a, b) = ([d[0], d[1], d[2]], [d[3], d[4], d[5]]);
        let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let t = (dot([q[0] - a[0], q[1] - a[1], q[2] - a[2]], ab) / dot(ab, ab).max(1e-12)).clamp(0.0, 1.0);
        let c = [a[0] + ab[0] * t, a[1] + ab[1] * t, a[2] + ab[2] * t];
        let v = [q[0] - c[0], q[1] - c[1], q[2] - c[2]];
        let l = dot(v, v).sqrt();
        let li = l.max(1e-9);
        (l - (d[6] + (d[7] - d[6]) * t), [v[0] / li, v[1] / li, v[2] / li])
    }
    /// 洞窟のくり抜きの距離 best に、大空洞を足し、鍾乳石の岩を残す
    pub fn apply(&self, q: [f64; 3], mut best: (f64, [f64; 3])) -> (f64, [f64; 3]) {
        let key = Self::key(q);
        if let Some(ks) = self.hidx.get(&key) {
            for &k in ks {
                let h = Self::hall_dist(&self.halls[k as usize], q);
                if h.0 < best.0 {
                    best = h;
                }
            }
        }
        if best.0 < MARGIN_DECO {
            if let Some(ks) = self.didx.get(&key) {
                for &k in ks {
                    let (s, g) = Self::drip_dist(&self.drips[k as usize], q);
                    if -s > best.0 {
                        best = (-s, [-g[0], -g[1], -g[2]]);
                    }
                }
            }
        }
        best
    }
    /// 地底湖の水深（水の外は -1e9）
    pub fn lake_depth(&self, q: [f64; 3]) -> f64 {
        if self.lakes.is_empty() {
            return -1e9;
        }
        flood_depth(&self.lakes, q)
    }
}
const MARGIN_DECO: f64 = 3.0;

/// 掘削跡の中の水深（球の中で、水面より下なら 水面 − 半径。無ければ -1e9）。q は惑星ローカル。
/// floods は [x, y, z, 半径, 水面の半径] の並び（水の満ちた掘削跡・地底湖）
pub fn flood_depth(floods: &[[f64; 5]], q: [f64; 3]) -> f64 {
    let r = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2]).sqrt();
    let mut best = -1e9f64;
    for f in floods {
        let d = [q[0] - f[0], q[1] - f[1], q[2] - f[2]];
        if d[0] * d[0] + d[1] * d[1] + d[2] * d[2] < f[3] * f[3] && r < f[4] {
            best = best.max(f[4] - r);
        }
    }
    best
}

/// くり抜きのカプセル（両端 a・b、半径 r）と、空間の格子（BORE_CELL m の升目 → カプセルの番号）
#[derive(Default)]
pub struct Bores {
    pub a: Vec<[f64; 3]>,
    pub b: Vec<[f64; 3]>,
    pub r: Vec<f64>,
    index: HashMap<(i64, i64, i64), Vec<u32>>,
}
const BORE_CELL: f64 = 24.0;

impl Bores {
    fn new(caps: Vec<([f64; 3], [f64; 3], f64)>) -> Self {
        let mut s = Bores::default();
        for (k, (a, b, r)) in caps.into_iter().enumerate() {
            let lo = [a[0].min(b[0]) - r, a[1].min(b[1]) - r, a[2].min(b[2]) - r];
            let hi = [a[0].max(b[0]) + r, a[1].max(b[1]) + r, a[2].max(b[2]) + r];
            let c = |x: f64| (x / BORE_CELL).floor() as i64;
            for x in c(lo[0])..=c(hi[0]) {
                for y in c(lo[1])..=c(hi[1]) {
                    for z in c(lo[2])..=c(hi[2]) {
                        s.index.entry((x, y, z)).or_default().push(k as u32);
                    }
                }
            }
            s.a.push(a);
            s.b.push(b);
            s.r.push(r);
        }
        s
    }
    /// 点から一番近いくり抜きの面までの距離（中が負）と、外向き
    fn dist(&self, q: [f64; 3]) -> (f64, [f64; 3]) {
        let mut best = (1e9, [0.0; 3]);
        let key = ((q[0] / BORE_CELL).floor() as i64, (q[1] / BORE_CELL).floor() as i64, (q[2] / BORE_CELL).floor() as i64);
        if let Some(ks) = self.index.get(&key) {
            for &k in ks {
                let k = k as usize;
                let (a, b) = (self.a[k], self.b[k]);
                let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                let t = (dot([q[0] - a[0], q[1] - a[1], q[2] - a[2]], ab) / dot(ab, ab).max(1e-12)).clamp(0.0, 1.0);
                let c = [a[0] + ab[0] * t, a[1] + ab[1] * t, a[2] + ab[2] * t];
                let v = [q[0] - c[0], q[1] - c[1], q[2] - c[2]];
                let l = dot(v, v).sqrt();
                let d = l - self.r[k];
                if d < best.0 {
                    let li = l.max(1e-9);
                    best = (d, [v[0] / li, v[1] / li, v[2] / li]);
                }
            }
        }
        best
    }
}

thread_local! {
    /// スレッドごとの、くり抜きの覚え（形の番号, 版, 中身）。共有の鍵を毎回取らない（A-23 と同じ考え）
    static BORES_TL: std::cell::RefCell<Vec<(u64, u64, Arc<Bores>)>> = const { std::cell::RefCell::new(Vec::new()) };
}

static SHAPE_UID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// スレッドごとの、最近使ったタイル（全部のスレッドが共有の表を読むと、読み出しのロックと参照の数の取り合いになる。A-23）
struct TileMemo {
    items: Vec<(u64, (usize, i64, i64), Arc<Vec<[f64; 2]>>)>,
    next: usize,
}
const TILE_MEMO: usize = 32;
thread_local! {
    static TILES_TL: std::cell::RefCell<TileMemo> = const { std::cell::RefCell::new(TileMemo { items: Vec::new(), next: 0 }) };
}

pub const TILE: usize = 32;
const RES: f64 = 0.25;
const MAX_TILES: usize = 4000;

impl Shape {
    pub fn new(radius: f64, amp: f64, freq: f64, seed: i64, earth: Option<Earth>) -> Self {
        let n = ((std::f64::consts::PI / 2.0 * radius / RES / TILE as f64).ceil() as usize) * TILE;
        Shape { radius, amp, freq, seed, earth, n, tiles: RwLock::new((HashMap::new(), VecDeque::new())),
                paving: RwLock::new(crate::phys::pave::PaveSet::default()), volcanoes: std::sync::OnceLock::new(),
                uid: SHAPE_UID.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
                bores: RwLock::new(Arc::new(Bores::default())), bores_n: std::sync::atomic::AtomicUsize::new(0),
                bores_ver: std::sync::atomic::AtomicU64::new(0), cave_deco: std::sync::OnceLock::new() }
    }

    /// 地底湖の水深（惑星ローカル。水の外は -1e9。A-40）。
    /// くり抜き（線路のトンネル・地下駅）の中は水の外：湖の球に駅が重なると、駅の中まで水になっていた（A-47）
    pub fn lake_depth(&self, q: [f64; 3]) -> f64 {
        let d = match self.cave_deco.get() {
            Some(d) => d.lake_depth(q),
            None => -1e9,
        };
        if d > -1e8 && self.in_bore(q) {
            return -1e9;
        }
        d
    }
    /// 惑星ローカルの点がくり抜きの中か
    pub fn in_bore(&self, q: [f64; 3]) -> bool {
        self.has_bores() && self.bores_now().dist(q).0 < 0.0
    }

    fn ang(&self, d: [f64; 3], r: [f64; 3]) -> f64 {
        dot(d, r).clamp(-1.0, 1.0).acos() * self.radius
    }

    fn vols(&self) -> &[Volcano] {
        self.volcanoes.get().map(|v| v.as_slice()).unwrap_or(&[])
    }

    /// 同じ惑星のほかの作りかけの地形 o と同じ火山にする（まだ作っていなければ）
    pub fn copy_volcanoes(&self, o: &Shape) {
        if let Some(v) = o.volcanoes.get() {
            let _ = self.volcanoes.set(v.clone());
        }
    }

    /// 火山を n 個作る（まだ作っていなければ）。陸の上（地球型）・出現地点から離れた所・火山どうしも離す（名所は、火山を避けて後から置く）。
    /// r・h：半径と高さの範囲（m）、crater・depth：火口の半径（半径に対する割合）と深さ（高さに対する割合）。作った数を返す
    pub fn make_volcanoes(&self, n: usize, r: (f64, f64), h: (f64, f64), crater: f64, depth: f64) -> usize {
        if let Some(v) = self.volcanoes.get() {
            return v.len();
        }
        let mut rng = Mix((self.seed as u64).wrapping_mul(0x2545_F491_4F6C_DD1D) ^ 0x7015_CA40);
        let mut out: Vec<Volcano> = Vec::new();
        let tries = n.saturating_mul(120);
        for i in 0..tries {
            if out.len() >= n {
                break;
            }
            let rr = r.0 + (r.1 - r.0) * rng.next();
            let d = if out.is_empty() && i < tries / 3 {
                // 1 つめは出現地点から見える所（裾まで 4.5〜9 km）
                let dist = rr + 4500.0 + 4500.0 * rng.next();
                let a = rng.next() * std::f64::consts::TAU;
                let (sa, ca) = ((dist / self.radius).sin(), (dist / self.radius).cos());
                [sa * a.cos(), ca, sa * a.sin()]
            } else {
                let z = rng.next() * 2.0 - 1.0;
                let a = rng.next() * std::f64::consts::TAU;
                let s = (1.0 - z * z).max(0.0).sqrt();
                [s * a.cos(), z, s * a.sin()]
            };
            let hh = h.0 + (h.1 - h.0) * rng.next();
            if self.ang(d, [0.0, 1.0, 0.0]) < rr + 4000.0 {
                continue;                                         // 出現地点のそば
            }
            if out.iter().any(|v| self.ang(d, v.d) < (v.r + rr) * 1.3) {
                continue;
            }
            if let Some(e) = &self.earth {
                // 陸の上（まわりも）
                let probe = [d, self.step(d, rr * 0.7, 0.0), self.step(d, -rr * 0.7, 0.0), self.step(d, 0.0, rr * 0.7),
                             self.step(d, 0.0, -rr * 0.7)];
                let tv = self.tile_values(&probe);
                if tv.iter().any(|v| v[0] - self.radius < e.sea + 2.0 || v[1] > v[0]) {
                    continue;
                }
            }
            let cmin = ((rr + 50.0) / self.radius).min(3.0).cos();
            out.push(Volcano { d, r: rr, h: hh, cr: rr * crater, cd: hh * depth, cmin });
        }
        let k = out.len();
        let _ = self.volcanoes.set(out);
        k
    }

    /// 向き d から、地表に沿って (a, b) m 動いた向き（a, b は d に垂直な 2 つの軸の向き）
    fn step(&self, d: [f64; 3], a: f64, b: f64) -> [f64; 3] {
        let rf = if d[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
        let mut t1 = cross(d, rf);
        let l = dot(t1, t1).sqrt().max(1e-12);
        t1 = [t1[0] / l, t1[1] / l, t1[2] / l];
        let t2 = cross(d, t1);
        let q = [d[0] * self.radius + t1[0] * a + t2[0] * b, d[1] * self.radius + t1[1] * a + t2[1] * b,
                 d[2] * self.radius + t1[2] * a + t2[2] * b];
        let l = dot(q, q).sqrt();
        [q[0] / l, q[1] / l, q[2] / l]
    }

    /// 火山の高さを足した高さ h と、火山の重み（0〜1。裾で 0）
    pub fn volcano_h(&self, d: [f64; 3], h: f64) -> (f64, f64) {
        let mut add = 0.0f64;
        let mut w = 0.0f64;
        for v in self.vols() {
            let c = dot(d, v.d);
            if c < v.cmin {
                continue;
            }
            let dist = c.clamp(-1.0, 1.0).acos() * self.radius;
            if dist >= v.r {
                continue;
            }
            let t = dist / v.r;
            let tc = v.cr / v.r;
            let rim = v.h * (1.0 - tc).powf(1.6);
            let cone = if t >= tc {
                v.h * (1.0 - t).powf(1.6)
            } else {
                let u = t / tc;
                rim - v.cd * (1.0 - u * u)                        // 火口（お椀の形）
            };
            add = add.max(cone);
            w = w.max(1.0 - smoothstep(0.55, 1.0, t));
        }
        (h + add, w)
    }

    /// 火山の地面のようす：(硫黄の出やすさ（火口とそのまわり 1）, 黒い岩（上の方 1）, 火口の底の溶岩 1)
    pub fn volcano_paint(&self, d: [f64; 3]) -> [f64; 3] {
        let mut out = [0.0f64; 3];
        for v in self.vols() {
            let c = dot(d, v.d);
            if c < v.cmin {
                continue;
            }
            let dist = c.clamp(-1.0, 1.0).acos() * self.radius;
            if dist >= v.r {
                continue;
            }
            out[0] = out[0].max(1.0 - smoothstep(v.cr * 0.9, v.cr * 1.8, dist));
            out[1] = out[1].max(1.0 - smoothstep(0.3, 0.75, dist / v.r));
            out[2] = out[2].max(1.0 - smoothstep(0.22, 0.42, dist / v.cr.max(1.0)));
        }
        out
    }

    /// 火山の一覧（向き・半径・高さ・火口の半径）
    pub fn volcano_list(&self) -> Vec<([f64; 3], f64, f64, f64)> {
        self.vols().iter().map(|v| (v.d, v.r, v.h, v.cr)).collect()
    }

    /// 地球型でない惑星の地表の半径（ノイズ＋火山）
    #[inline]
    fn plain_r(&self, d: [f64; 3]) -> f64 {
        let n = fbm(affine(d, self.freq, 100.0), self.seed, 3);
        let h = (n - 0.5) * 2.0 * self.amp;
        self.radius + self.volcano_h(d, h).0
    }

    /// 方向 d を、波長 w（m）のノイズの座標に（地形の大きさを惑星の大きさによらず m で決める。A-02）
    #[inline]
    fn pm(&self, d: [f64; 3], w: f64, off: f64) -> [f64; 3] {
        affine(d, self.radius / w, off)
    }

    /// 気候：(気温, 湿り気)。気温は赤道で 1・極で約 -0.15、高い所ほど低い（mountain_h の 0.9 倍の高さで 1 下がる）。湿り気 0〜1
    pub fn climate(&self, e: &Earth, d: [f64; 3], h: f64) -> (f64, f64) {
        let sd = self.seed;
        let lat = dot(d, POLE).abs().clamp(0.0, 1.0).asin() / std::f64::consts::FRAC_PI_2;
        let tn = fbm(self.pm(d, 9000.0, 61.0), sd + 11, 3) - 0.5;
        let lapse = (e.mountain_h * 0.9).max(50.0);
        let temp = 1.0 - 1.15 * lat.powf(1.3) + tn * 0.45 - (h - e.sea).max(0.0) / lapse;
        let mn = fbm(self.pm(d, 12000.0, 17.0), sd + 12, 4);
        let mut moist = ((mn - 0.5) * 2.4 + 0.5).clamp(0.0, 1.0);
        // 出現地点のまわり（6 km）は草原・森になるように湿らせる
        let e_sp = (-(self.ang(d, [0.0, 1.0, 0.0]) / 6000.0).powi(2)).exp();
        moist = moist * (1.0 - e_sp) + moist.max(0.55) * e_sp;
        let mut temp = temp;
        for f in &e.features {
            if let Some((ft, fm, w)) = f.climate(d, self.radius) {
                // 名所の気候（高さで下がる分は 2 割だけ残す。全部残すと峡谷の台地（450 m）やテプイの上が寒くなり、
                // 乾いた峡谷に針葉樹が生えていた。A-36）
                let lapse_part = -(h - e.sea).max(0.0) / lapse * 0.2;
                temp = temp * (1.0 - w) + (ft + lapse_part) * w;
                moist = moist * (1.0 - w) + fm * w;
            }
        }
        (temp, moist)
    }

    /// 滝：[上 xyz, 下 xyz, 幅]（惑星ローカル。名所の流れの段から）
    pub fn waterfalls(&self) -> Vec<[f64; 7]> {
        match &self.earth {
            Some(e) => e.features.iter().flat_map(|f| f.streams.iter()).flat_map(|s| s.falls(self.radius)).collect(),
            None => vec![],
        }
    }

    /// 川の線からの遠さ（川の線のノイズの値の大きさ。川の上で 0、川の無い惑星では 1）
    fn off_river(&self, e: &Earth, d: [f64; 3]) -> f64 {
        if e.rivers > 0.0 { self.river_side(d).abs() } else { 1.0 }
    }

    /// 舗装の (色, 重み)。重み 0 は舗装していない所
    pub fn pave(&self, d: [f64; 3]) -> ([f64; 3], f64) {
        self.pave_blur(d, 0.0)
    }
    /// blur：点の間隔（m）。細い道を粗いメッシュでぎざぎざにしない
    pub fn pave_blur(&self, d: [f64; 3], blur: f64) -> ([f64; 3], f64) {
        let p = self.paving.read().unwrap();
        if p.is_empty() {
            return ([0.0; 3], 0.0);
        }
        p.paint(d, self.radius, blur)
    }
    /// 舗装の (色, 重み) をまとめて（読むときの鍵は 1 回・並列。A-27）
    pub fn pave_many(&self, d: &[[f64; 3]], blur: &[f64]) -> Vec<([f64; 3], f64)> {
        use rayon::prelude::*;
        let p = self.paving.read().unwrap();
        if p.is_empty() {
            return vec![([0.0; 3], 0.0); d.len()];
        }
        let r = self.radius;
        d.par_iter().enumerate().map(|(i, q)| p.paint(*q, r, blur.get(i).copied().unwrap_or(0.0))).collect()
    }

    /// 名所の地表の色・草木（いちばん強いもの）
    pub fn feature_paint(&self, d: [f64; 3], h: f64, slope: f64) -> crate::phys::features::Paint {
        let mut best = crate::phys::features::Paint { tree: -1, ..Default::default() };
        if let Some(e) = &self.earth {
            // 川の線は、名所の中の点でだけ調べる（重いので）
            let mut a = None;
            for f in &e.features {
                if f.local(d, self.radius).is_none() {
                    continue;
                }
                let a = *a.get_or_insert_with(|| self.off_river(e, d));
                let p = f.paint(d, self.radius, h, slope, a);
                let lush = if p.lush.abs() > best.lush.abs() { p.lush } else { best.lush };
                if p.w > best.w || (p.w == best.w && p.bare > best.bare) {
                    let tree = if p.tree >= 0 { p.tree } else { best.tree };
                    best = crate::phys::features::Paint { tree, lush, bare: p.bare.max(best.bare), ..p };
                } else {
                    best.bare = best.bare.max(p.bare);
                    best.lush = lush;
                    if best.tree < 0 {
                        best.tree = p.tree;
                    }
                }
            }
        }
        best
    }

    /// 乾いた暑い土地の度合い（砂漠 1・サバンナ 0.5 くらい）
    #[inline]
    fn aridity(t: f64, m: f64) -> f64 {
        smoothstep(0.45, 0.75, t) * smoothstep(0.5, 0.2, m)
    }

    /// 池を除いた地表の高さ（地球型）。A-02：大陸・丘・山脈・台地（メサ）・砂丘。大きさは m で決める
    pub fn height0(&self, e: &Earth, d: [f64; 3]) -> f64 {
        self.height_full(e, d).0
    }

    /// 川の線のどちら側か：川は、ゆがめたノイズのこの値が 0 になる線に沿う。2 点で符号が違えば、間を川の線が通る
    /// （その所に水があるとは限らない。海の近く・高い山には川を作らない）
    pub fn river_side(&self, d: [f64; 3]) -> f64 {
        let sd = self.seed;
        let q = self.pm(d, 9000.0, 31.0);
        let wp = [fbm(self.pm(d, 2600.0, 57.0), sd + 41, 3) - 0.5, fbm(self.pm(d, 2600.0, 77.0), sd + 42, 3) - 0.5,
                  fbm(self.pm(d, 2600.0, 97.0), sd + 43, 3) - 0.5];
        fbm([q[0] + wp[0] * 1.6, q[1] + wp[1] * 1.6, q[2] + wp[2] * 1.6], sd + 40, 2) - 0.5
    }

    /// 川：曲がりくねった線（ゆがめたノイズの等高線）に沿って、地形を削って水を入れる。(削る深さ, 川の水面) 。
    /// 水面は削る前の地面の 1 m 下なので、川は土地の低い方へ下っていく。海の近く・高い山には作らない
    fn river(&self, e: &Earth, d: [f64; 3], h: f64) -> (f64, f64) {
        if e.rivers <= 0.0 {
            return (0.0, -1e9);
        }
        let mask = smoothstep(e.sea + 0.5, e.sea + 4.0, h) * smoothstep(800.0, 450.0, h);
        if mask <= 0.0 {
            return (0.0, -1e9);
        }
        let fw = self.volcano_h(d, 0.0).1;
        let mask = mask * (1.0 - fw);
        if mask <= 0.0 {
            return (0.0, -1e9);
        }
        let a = self.river_side(d).abs();
        let width = RIVER_W * e.rivers;
        if a > width * 3.0 {
            return (0.0, -1e9);
        }
        let ch = 1.0 - smoothstep(0.0, width, a);
        let bank = 1.0 - smoothstep(width, width * 3.0, a);
        let carve = mask * (ch * 4.5 + bank * 1.8);
        let water = if ch > 0.15 && mask > 0.5 { h - 1.0 } else { -1e9 };
        (carve, water)
    }

    /// 起伏（A-33。Space Engineers の惑星のような、どこも平らでない陸）：h に足した高さ。
    /// - 丘陵（波長 2.6 km、ふつう 70 m 持ち上げ・低い所 20 m・高い所 200 m 近く）：土地全体のうねり
    /// - 丘（波長 800 m、±25 m）
    /// - 谷（波長 4.5 km のノイズの等高線に沿った幅 300 m ほどの U 字、深さ 80 m）
    /// 海岸から離れるほど強く（海岸はなだらかなまま）、谷は海面 + 3 m より下にはしない（内陸に海ができない）
    fn relief_h(&self, e: &Earth, d: [f64; 3], cont: f64, h: f64) -> f64 {
        let sd = self.seed;
        let inland = smoothstep(0.15, 1.0, cont) * e.relief;
        if inland <= 0.0 {
            return h;
        }
        let n = |w: f64, off: f64, s: i64, oct: i64| (fbm(self.pm(d, w, off), sd + s, oct) - 0.5) / 0.1;
        // 丘陵はほぼ持ち上げるだけ（低い所 20 m ほど・ふつう 70 m・高い所 200 m 近く。下げると海面で切れて平らな所ばかりになる）
        let x = n(2600.0, 61.0, 51, 4) * 1.4 + 0.8;
        let roll = 60.0 * (if x > 20.0 { x } else { x.exp().ln_1p() });
        let mid = n(800.0, 67.0, 52, 3) * 25.0;
        let lo = h.min(e.sea + 3.0);
        let up = h + (roll + mid) * inland;
        // 谷：深さはその場所の高さ（海面 + 3 m から）を超えない（なめらかに浅くなる）
        let vn = (fbm(self.pm(d, 4500.0, 71.0), sd + 53, 3) - 0.5).abs();
        let valley = (1.0 - smoothstep(0.0, 0.022, vn)).powf(1.3) * 80.0 * inland;
        let room = (up - lo).max(0.0);
        let cut = if valley > 0.0 { valley * room / (room + valley) } else { 0.0 };
        (up - cut).max(lo)
    }

    /// 海岸の地形（A-36。起伏のある惑星だけ）：h に足した高さ。海岸線を波長 9 km の地域に分けて、
    /// - 断崖の海岸（約 2 割）：海岸線のすぐ内側が 25〜70 m の台地になり、海へ崖で落ちる（ところどころ入り江の浜で切れる）
    /// - 海に迫る山（約 2 割。日本の海岸のように）：海岸線から 70 m ほどの細い平地のすぐ後ろが、高さ 120〜500 m の尾根の山になる
    /// - ほかはなだらかな浜のまま
    /// cont は大陸のノイズ（0 が海岸線、陸で正。1 が内陸へ 2 km ほど）
    fn coast_h(&self, e: &Earth, d: [f64; 3], cont: f64, h: f64) -> f64 {
        if e.relief <= 0.0 || !(-0.05..2.0).contains(&cont) {
            return h;
        }
        let sd = self.seed;
        let k = e.relief.min(1.5);
        let z = fbm(self.pm(d, 9000.0, 83.0), sd + 60, 3);
        let cliffy = smoothstep(0.53, 0.6, z) * k;
        let cmtn = smoothstep(0.47, 0.4, z) * k;
        if cliffy <= 0.0 && cmtn <= 0.0 {
            return h;
        }
        // 海岸線を細かく入り組ませる（崖の線・山すその線がまっすぐにならないように）
        let cc = cont + (fbm(self.pm(d, 350.0, 87.0), sd + 61, 3) - 0.5) * 0.12;
        let mut h = h;
        if cliffy > 0.0 {
            let ch = 25.0 + 45.0 * smoothstep(0.35, 0.65, fbm(self.pm(d, 2200.0, 89.0), sd + 62, 2));
            let cove = smoothstep(0.6, 0.66, fbm(self.pm(d, 1200.0, 91.0), sd + 63, 2));
            let lift = ch * smoothstep(0.0, 0.014, cc) * (1.0 - cove) * (1.0 - smoothstep(0.6, 1.6, cont));
            // 崖の下の海は少し深い
            let deep = if cont < 0.0 { 5.0 * smoothstep(0.0, -0.03, cc) * (1.0 - cove) } else { 0.0 };
            h += (lift - deep) * cliffy;
        }
        if cmtn > 0.0 && cc > 0.0 {
            let ridge = ridged(self.pm(d, 2400.0, 93.0), sd + 64, 4);
            let rough = ridged(self.pm(d, 600.0, 95.0), sd + 65, 2);
            let rise = smoothstep(0.03, 0.35, cc) * (1.0 - smoothstep(1.2, 2.0, cont));
            let mh = (120.0 + 380.0 * ridge) * (0.7 + 0.3 * rough);
            h += mh * rise * cmtn;
        }
        h
    }

    /// 地表の高さと、川・名所の湖の水面（無ければ -1e9）
    pub fn height_full(&self, e: &Earth, d: [f64; 3]) -> (f64, f64) {
        let sd = self.seed;
        // 大陸（波長 30 km）。出現地点（+Y）のまわり 3 km は陸
        let mut cont = (fbm(self.pm(d, 30000.0, 11.0), sd, 5) - 0.5) / 0.09;
        let a_sp = self.ang(d, [0.0, 1.0, 0.0]);
        let e_sp = (-(a_sp / 8000.0).powi(2)).exp();
        cont = cont * (1.0 - e_sp) + (cont.max(1.2) + 0.3) * e_sp;
        let base = if cont > 0.0 { (cont * 18.0).min(45.0) } else { (cont * 90.0).max(-400.0) };
        let land = smoothstep(-0.05, 0.4, cont);
        let (tt, mm) = self.climate(e, d, base);
        let arid = Self::aridity(tt, mm);
        // 丘（波長 700 m と 180 m）。湿った森・草原はなだらか、乾いた所は起伏が大きい
        let hills = ((fbm(self.pm(d, 700.0, 5.0), sd + 1, 4) - 0.5) * 2.5 + (fbm(self.pm(d, 180.0, 13.0), sd + 8, 2) - 0.5) * 0.6)
            * e.hill_h * (0.6 + 0.8 * arid);
        // 山脈（尾根の波長 7 km、山の帯 18 km）
        let ridge = ridged(self.pm(d, 7000.0, 3.0), sd + 2, 5);
        let rough = ridged(self.pm(d, 1500.0, 7.0), sd + 4, 3) * 0.6 + ridged(self.pm(d, 400.0, 1.0), sd + 5, 2) * 0.4;
        // 起伏があると山の帯が広い（ふもとの丘陵も山になる）
        let (m0, m1) = (0.5 - 0.07 * e.relief.min(1.5), 0.66 - 0.05 * e.relief.min(1.5));
        let mask = smoothstep(m0, m1, fbm(self.pm(d, 18000.0, 40.0), sd + 3, 3)) * smoothstep(0.2, 1.2, cont);
        let shape = (ridge * 0.55 + 0.45) * (0.65 + 0.35 * rough);
        let mut mtn_h = mask * shape * e.mountain_h * 1.1;
        if e.range_w > 0.0 {
            let mdir = [0.0, (e.range_dist / self.radius).cos(), -(e.range_dist / self.radius).sin()];
            let rh = if e.range_h > 0.0 { e.range_h } else { e.mountain_h };
            mtn_h = mtn_h.max((-(self.ang(d, mdir) / e.range_w).powi(2)).exp() * shape * rh * 1.1);
        }
        // 台地（メサ）：乾いた土地で段々の台（高さ 90 m まで）
        let mesa_n = smoothstep(0.52, 0.72, fbm(self.pm(d, 2500.0, 23.0), sd + 6, 3));
        let mesa = terrace(mesa_n, 3.0) * 90.0 * arid * land;
        // 砂丘（砂漠だけ。波長 140 m、高さ 8 m）
        let dune = ridged(self.pm(d, 140.0, 9.0), sd + 7, 2) * 8.0 * smoothstep(0.5, 0.9, arid) * land;
        let mut h = base + hills + mtn_h + mesa + dune;
        if e.relief > 0.0 {
            h = self.relief_h(e, d, cont, h);
            h = self.coast_h(e, d, cont, h);
        }
        let mut fw = -1e9f64;
        let mut a = None;
        for f in &e.features {
            if f.local(d, self.radius).is_some() {
                let a = *a.get_or_insert_with(|| self.off_river(e, d));
                let (h2, w2) = f.height(d, self.radius, h, a);
                h = h2;
                fw = fw.max(w2);
            }
        }
        let h = self.volcano_h(d, h).0;
        let w = 1.0 - smoothstep(e.flat_r, e.flat_r * 1.9, a_sp);
        let (carve, rw) = self.river(e, d, h);
        let mut h = h - carve * (1.0 - w);
        let mut rw = rw.max(fw);
        for s in e.features.iter().flat_map(|f| f.streams.iter()) {
            if let Some((h2, w2)) = s.apply(d, self.radius, h, rw) {
                h = h2;
                rw = w2;
            }
        }
        let rw = if w > 0.01 { -1e9 } else { rw };
        (h * (1.0 - w) + (e.spawn_h + hills * 0.15) * w, rw)
    }

    /// dirs の高さ h を池で削り、水面の高さ（無い所は -inf）を返す（まとめて：近い池だけ調べる）
    fn apply_ponds(&self, e: &Earth, dirs: &[[f64; 3]], h: &mut [f64]) -> Vec<f64> {
        let mut water = vec![f64::NEG_INFINITY; dirs.len()];
        if e.ponds_dir.is_empty() || dirs.is_empty() {
            return water;
        }
        let mut mean = [0.0; 3];
        for d in dirs {
            for a in 0..3 {
                mean[a] += d[a];
            }
        }
        for a in 0..3 {
            mean[a] /= dirs.len() as f64;
        }
        let ml = dot(mean, mean).sqrt().max(1e-9);
        for a in 0..3 {
            mean[a] /= ml;
        }
        let spread = dirs.iter().map(|&d| self.ang(d, mean)).fold(f64::NEG_INFINITY, f64::max);
        for k in 0..e.ponds_dir.len() {
            if self.ang(e.ponds_dir[k], mean) >= spread + e.ponds_rad[k] * 2.0 {
                continue;
            }
            let lv = e.ponds_level[k];
            for (i, &d) in dirs.iter().enumerate() {
                let t = self.ang(d, e.ponds_dir[k]) / e.ponds_rad[k];
                if t >= 2.0 {
                    continue;
                }
                let bowl = if t < 1.0 {
                    lv - e.ponds_depth[k] * (1.0 - t * t)
                } else {
                    lv + (t - 1.0) * e.ponds_rad[k] * 0.8
                };
                h[i] = h[i].min(bowl);
                if t < 1.15 {
                    water[i] = water[i].max(lv);
                }
            }
        }
        water
    }

    /// タイルに保存する値：地表半径・水面半径
    pub fn tile_values(&self, dirs: &[[f64; 3]]) -> Vec<[f64; 2]> {
        match &self.earth {
            None => dirs.iter().map(|&d| [self.plain_r(d), 0.0]).collect(),
            Some(e) => {
                let hf: Vec<(f64, f64)> = if dirs.len() >= PAR_MIN {
                    dirs.par_iter().map(|&d| self.height_full(e, d)).collect()
                } else {
                    dirs.iter().map(|&d| self.height_full(e, d)).collect()
                };
                let mut h: Vec<f64> = hf.iter().map(|x| x.0).collect();
                let water = self.apply_ponds(e, dirs, &mut h);
                let water: Vec<f64> = water.iter().zip(hf.iter()).map(|(w, x)| w.max(x.1)).collect();
                h.iter()
                    .zip(water.iter())
                    .map(|(&hh, &w0)| {
                        let w = w0.max(e.sea);
                        let mut wr = if w > hh { self.radius + w } else { 0.0 };
                        if wr == 0.0 {
                            wr = self.radius + w.min(hh - 0.05);
                        }
                        [self.radius + hh, wr]
                    })
                    .collect()
            }
        }
    }

    /// 地表半径（ノイズを直接計算）
    pub fn surface_radius_exact(&self, dirs: &[[f64; 3]]) -> Vec<f64> {
        match &self.earth {
            None => dirs.iter().map(|&d| self.plain_r(d)).collect(),
            Some(e) => {
                let mut h: Vec<f64> = if dirs.len() >= PAR_MIN {
                    dirs.par_iter().map(|&d| self.height0(e, d)).collect()
                } else {
                    dirs.iter().map(|&d| self.height0(e, d)).collect()
                };
                self.apply_ponds(e, dirs, &mut h);
                h.iter().map(|&x| self.radius + x).collect()
            }
        }
    }

    fn make_tile(&self, face: usize, tx: i64, ty: i64) -> Vec<[f64; 2]> {
        let (n, t) = (self.n as f64, TILE as i64);
        let major = face / 2;
        let neg = face % 2 == 1;
        let mut dirs = Vec::with_capacity((TILE + 1) * (TILE + 1));
        for i in 0..=t {
            for j in 0..=t {
                let gx = (tx * t + i) as f64 / n * 2.0 - 1.0;
                let gy = (ty * t + j) as f64 / n * 2.0 - 1.0;
                let mut d = [0.0; 3];
                d[major] = if neg { -1.0 } else { 1.0 };
                d[(major + 1) % 3] = gx;
                d[(major + 2) % 3] = gy;
                let l = dot(d, d).sqrt();
                dirs.push([d[0] / l, d[1] / l, d[2] / l]);
            }
        }
        self.tile_values(&dirs)
    }

    fn tile(&self, key: (usize, i64, i64)) -> Arc<Vec<[f64; 2]>> {
        if let Some(t) = self.tiles.read().unwrap().0.get(&key) {
            return t.clone();
        }
        // 作るのは鍵の外で（作っている間、ほかのスレッドの読み出しを止めないように。X-15）
        let t = Arc::new(self.make_tile(key.0, key.1, key.2));
        let mut g = self.tiles.write().unwrap();
        if let Some(t0) = g.0.get(&key) {
            return t0.clone();
        }
        g.0.insert(key, t.clone());
        g.1.push_back(key);
        if g.0.len() > MAX_TILES {
            if let Some(old) = g.1.pop_front() {
                g.0.remove(&old);
            }
        }
        t
    }

    /// 点ごとの (面, タイル, タイルの中の位置, 端数)
    fn tile_pos(&self, d: [f64; 3]) -> ((usize, i64, i64), usize, usize, f64, f64) {
        let n = self.n as f64;
        let ab = [d[0].abs(), d[1].abs(), d[2].abs()];
        let mut major = 0;
        if ab[1] > ab[major] {
            major = 1;
        }
        if ab[2] > ab[major] {
            major = 2;
        }
        let face = major * 2 + usize::from(d[major] < 0.0);
        let (a1, a2) = ((major + 1) % 3, (major + 2) % 3);
        let m = ab[major];
        let gx = ((d[a1] / m + 1.0) * 0.5 * n).clamp(0.0, n - 1e-6);
        let gy = ((d[a2] / m + 1.0) * 0.5 * n).clamp(0.0, n - 1e-6);
        let (ix, iy) = (gx.floor() as i64, gy.floor() as i64);
        let t = TILE as i64;
        let (tx, ty) = (ix.div_euclid(t), iy.div_euclid(t));
        ((face, tx, ty), (ix - tx * t) as usize, (iy - ty * t) as usize, gx - ix as f64, gy - iy as f64)
    }

    /// sample と同じ値。ただしタイルがまだ無い点はタイルを作らずに直接計算する（色など、見た目だけに使う。
    /// 地球型ではタイル 1 枚に 10 ms 以上かかるので、新しい場所でまとめてタイルを作ると止まる。X-15）
    pub fn sample_quick(&self, dirs: &[[f64; 3]]) -> Vec<[f64; 2]> {
        let mut out = vec![[0.0; 2]; dirs.len()];
        let mut miss = vec![];
        {
            let g = self.tiles.read().unwrap();
            let w = TILE + 1;
            for (i, &d) in dirs.iter().enumerate() {
                let (key, lx, ly, fx, fy) = self.tile_pos(d);
                match g.0.get(&key) {
                    Some(tile) => {
                        let at = |a: usize, b: usize| tile[a * w + b];
                        let (v00, v10, v01, v11) = (at(lx, ly), at(lx + 1, ly), at(lx, ly + 1), at(lx + 1, ly + 1));
                        for c in 0..2 {
                            out[i][c] = v00[c] * (1.0 - fx) * (1.0 - fy) + v10[c] * fx * (1.0 - fy) + v01[c] * (1.0 - fx) * fy
                                + v11[c] * fx * fy;
                        }
                    }
                    None => miss.push(i),
                }
            }
        }
        if !miss.is_empty() {
            let md: Vec<[f64; 3]> = miss.iter().map(|&i| dirs[i]).collect();
            for (k, v) in miss.iter().zip(self.tile_values(&md)) {
                out[*k] = v;
            }
        }
        out
    }

    /// タイルにキャッシュした値（地表半径・水面半径）を双線形補間
    pub fn sample(&self, d: [f64; 3]) -> [f64; 2] {
        let n = self.n as f64;
        let ab = [d[0].abs(), d[1].abs(), d[2].abs()];
        let mut major = 0;
        if ab[1] > ab[major] {
            major = 1;
        }
        if ab[2] > ab[major] {
            major = 2;
        }
        let face = major * 2 + usize::from(d[major] < 0.0);
        let (a1, a2) = ((major + 1) % 3, (major + 2) % 3);
        let m = ab[major];
        let u = d[a1] / m;
        let v = d[a2] / m;
        let gx = ((u + 1.0) * 0.5 * n).clamp(0.0, n - 1e-6);
        let gy = ((v + 1.0) * 0.5 * n).clamp(0.0, n - 1e-6);
        let (ix, iy) = (gx.floor() as i64, gy.floor() as i64);
        let (fx, fy) = (gx - ix as f64, gy - iy as f64);
        let t = TILE as i64;
        let (tx, ty) = (ix.div_euclid(t), iy.div_euclid(t));
        let (lx, ly) = ((ix - tx * t) as usize, (iy - ty * t) as usize);
        let key = (face, tx, ty);
        let w = TILE + 1;
        let interp = |tile: &[[f64; 2]]| {
            let at = |a: usize, b: usize| tile[a * w + b];
            let (v00, v10, v01, v11) = (at(lx, ly), at(lx + 1, ly), at(lx, ly + 1), at(lx + 1, ly + 1));
            let mut out = [0.0; 2];
            for c in 0..2 {
                out[c] = v00[c] * (1.0 - fx) * (1.0 - fy) + v10[c] * fx * (1.0 - fy) + v01[c] * (1.0 - fx) * fy
                    + v11[c] * fx * fy;
            }
            out
        };
        // まずこのスレッドの覚えから（共有の表に触らない）
        let hit = TILES_TL.with(|m| {
            let m = m.borrow();
            m.items.iter().find(|x| x.0 == self.uid && x.1 == key).map(|x| interp(&x.2))
        });
        if let Some(v) = hit {
            return v;
        }
        let tile = self.tile(key);
        let v = interp(&tile);
        TILES_TL.with(|m| {
            let mut m = m.borrow_mut();
            if m.items.len() < TILE_MEMO {
                m.items.push((self.uid, key, tile));
            } else {
                let i = m.next;
                m.items[i] = (self.uid, key, tile);
                m.next = (i + 1) % TILE_MEMO;
            }
        });
        v
    }

    /// くり抜き（線路のトンネルなど）を差し替える（惑星ローカルのカプセル (a, b, 半径)。A-24）
    pub fn set_bores(&self, caps: Vec<([f64; 3], [f64; 3], f64)>) {
        let n = caps.len();
        let b = Arc::new(Bores::new(caps));
        *self.bores.write().unwrap() = b;
        self.bores_n.store(n, std::sync::atomic::Ordering::Release);
        self.bores_ver.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
    }
    pub fn has_bores(&self) -> bool {
        self.bores_n.load(std::sync::atomic::Ordering::Acquire) > 0
    }
    fn bores_now(&self) -> Arc<Bores> {
        let ver = self.bores_ver.load(std::sync::atomic::Ordering::Acquire);
        let hit = BORES_TL.with(|m| m.borrow().iter().find(|x| x.0 == self.uid && x.1 == ver).map(|x| x.2.clone()));
        if let Some(b) = hit {
            return b;
        }
        let b = self.bores.read().unwrap().clone();
        BORES_TL.with(|m| {
            let mut m = m.borrow_mut();
            m.retain(|x| x.0 != self.uid);
            if m.len() >= 8 {
                m.remove(0);
            }
            m.push((self.uid, ver, b.clone()));
        });
        b
    }
    /// 点から radius 以内のくり抜き (a, b, 半径)（描画で、細かく作る所を決める）
    pub fn bore_caps(&self, c: [f64; 3], radius: f64) -> Vec<([f64; 3], [f64; 3], f64)> {
        if !self.has_bores() {
            return vec![];
        }
        let b = self.bores_now();
        let cl = |x: f64| (x / BORE_CELL).floor() as i64;
        let mut ks: Vec<u32> = vec![];
        for x in cl(c[0] - radius)..=cl(c[0] + radius) {
            for y in cl(c[1] - radius)..=cl(c[1] + radius) {
                for z in cl(c[2] - radius)..=cl(c[2] + radius) {
                    if let Some(v) = b.index.get(&(x, y, z)) {
                        ks.extend(v.iter().copied());
                    }
                }
            }
        }
        ks.sort_unstable();
        ks.dedup();
        ks.into_iter().map(|k| (b.a[k as usize], b.b[k as usize], b.r[k as usize])).collect()
    }

    /// 洞窟・くり抜きまでの距離と、その向き（惑星ローカル座標）。無ければ (1e9, 0)。
    pub fn cave_dist(&self, q: [f64; 3]) -> (f64, [f64; 3]) {
        let mut best = self.earth_cave_dist(q);
        if self.has_bores() {
            let b = self.bores_now().dist(q);
            if b.0 < best.0 {
                best = b;
            }
        }
        best
    }

    fn earth_cave_dist(&self, q: [f64; 3]) -> (f64, [f64; 3]) {
        let mut best = (1e9, [0.0; 3]);
        let e = match &self.earth {
            Some(e) => e,
            None => return best,
        };
        let g = [(q[0] / e.cell).floor() as i64, (q[1] / e.cell).floor() as i64, (q[2] / e.cell).floor() as i64];
        let key = ((g[0] + 4096) * 8192 + (g[1] + 4096)) * 8192 + (g[2] + 4096);
        if let Some(&(st, en)) = e.cave_index.get(&key) {
            for &k in &e.cave_cap[st..en] {
                let (a, b) = (e.cave_a[k], e.cave_b[k]);
                let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                let t = (dot([q[0] - a[0], q[1] - a[1], q[2] - a[2]], ab) / dot(ab, ab).max(1e-12)).clamp(0.0, 1.0);
                let c = [a[0] + ab[0] * t, a[1] + ab[1] * t, a[2] + ab[2] * t];
                let v = [q[0] - c[0], q[1] - c[1], q[2] - c[2]];
                let l = dot(v, v).sqrt();
                let d = l - (e.cave_ra[k] + (e.cave_rb[k] - e.cave_ra[k]) * t);
                if d < best.0 {
                    let li = l.max(1e-9);
                    best = (d, [v[0] / li, v[1] / li, v[2] / li]);
                }
            }
        }
        if let Some(dc) = self.cave_deco.get() {
            best = dc.apply(q, best);
        }
        best
    }

    /// 符号付き距離（負＝地中）。q は惑星ローカル座標。
    pub fn sdf(&self, q: [f64; 3], craters: &[[f64; 4]]) -> f64 {
        let r = dot(q, q).sqrt();
        let ri = r.max(1e-9);
        let d0 = [q[0] / ri, q[1] / ri, q[2] / ri];
        self.sdf_with(q, self.sample(d0)[0], craters)
    }

    /// sdf と同じ。ただし地表の半径 surf はわかっている（タイルを作らない。X-15）
    pub fn sdf_with(&self, q: [f64; 3], surf: f64, craters: &[[f64; 4]]) -> f64 {
        let r = dot(q, q).sqrt();
        let mut d = r - surf;
        if !craters.is_empty() {
            let mut m = f64::INFINITY;
            for c in craters {
                let v = [q[0] - c[0], q[1] - c[1], q[2] - c[2]];
                m = m.min(dot(v, v).sqrt() - c[3]);
            }
            d = d.max(-m);
        }
        if self.earth.is_some() || self.has_bores() {
            d = d.max(-self.cave_dist(q).0);
        }
        d
    }

    /// 距離と勾配（法線）。planet.sdf_grad と同じ。
    pub fn sdf_grad(&self, q: [f64; 3], craters: &[[f64; 4]], eps: f64) -> (f64, [f64; 3]) {
        let r = dot(q, q).sqrt();
        let ri = r.max(1e-9);
        let dirs = [q[0] / ri, q[1] / ri, q[2] / ri];
        let rf = if dirs[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
        let mut t1 = cross(dirs, rf);
        let l1 = dot(t1, t1).sqrt();
        for a in 0..3 {
            t1[a] /= l1;
        }
        let t2 = cross(dirs, t1);
        let ang = eps / self.radius.max(1.0);
        let mut d1 = [dirs[0] + t1[0] * ang, dirs[1] + t1[1] * ang, dirs[2] + t1[2] * ang];
        let mut d2 = [dirs[0] + t2[0] * ang, dirs[1] + t2[1] * ang, dirs[2] + t2[2] * ang];
        let (la, lb) = (dot(d1, d1).sqrt(), dot(d2, d2).sqrt());
        for a in 0..3 {
            d1[a] /= la;
            d2[a] /= lb;
        }
        let (r0, r1, r2) = (self.sample(dirs)[0], self.sample(d1)[0], self.sample(d2)[0]);
        let mut d = r - r0;
        let mut g = [0.0; 3];
        for a in 0..3 {
            g[a] = dirs[a] - t1[a] * ((r1 - r0) / eps) - t2[a] * ((r2 - r0) / eps);
        }
        if !craters.is_empty() {
            let mut bk = 0;
            let mut bd = f64::INFINITY;
            for (k, c) in craters.iter().enumerate() {
                let v = [q[0] - c[0], q[1] - c[1], q[2] - c[2]];
                let dist = dot(v, v).sqrt() - c[3];
                if dist < bd {
                    bd = dist;
                    bk = k;
                }
            }
            let cd = -bd;
            if cd > d {
                let c = craters[bk];
                let v = [q[0] - c[0], q[1] - c[1], q[2] - c[2]];
                let vl = dot(v, v).sqrt().max(1e-9);
                d = cd;
                g = [-v[0] / vl, -v[1] / vl, -v[2] / vl];
            }
        }
        if self.earth.is_some() || self.has_bores() {
            let (c, cg) = self.cave_dist(q);
            if -c > d {
                d = -c;
                g = [-cg[0], -cg[1], -cg[2]];
            }
        }
        let gl = dot(g, g).sqrt().max(1e-9);
        (d, [g[0] / gl, g[1] / gl, g[2] / gl])
    }
}

#[inline]
pub fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
