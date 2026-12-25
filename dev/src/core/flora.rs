//! 草・木の生える所（A-02・X-82）。描画（vegetation.rs）と、木を切る操作が同じ物を使う。担当：ワールド。
//!
//! 置き場所は惑星ローカルの決まった格子（キューブの面ごとに、角度で等間隔）の中の乱数（格子の番号から作るので、いつも同じ所）。
//! 気候（気温・湿り気）で種類と数を決める（A-36）。水の中・浜・掘った穴の中・舗装の上・切った木の所には生えない。

use std::sync::Arc;

use crate::core::planet::Planet;
use crate::phys::planet::Shape;
use crate::util::v3::{self, cross, dot, V3};

/// 種類：(幅 m, 高さ m, 名前, 切ると採れる物)。番号は絵（sauce/textures/plants.png）の並び
pub const SPECIES: [(f64, f64, &str, &[(&str, f64)]); 16] = [
    (0.9, 0.55, "草", &[]),
    (0.8, 0.5, "花のある草", &[]),
    (6.5, 9.0, "広葉樹", &[("wood", 20.0), ("latex", 4.0), ("plant", 4.0)]),
    (4.2, 10.0, "針葉樹", &[("wood", 25.0), ("plant", 3.0)]),
    (5.5, 9.5, "ヤシ", &[("wood", 10.0), ("plant", 10.0)]),
    (1.6, 3.2, "サボテン", &[("plant", 8.0), ("water", 10.0)]),
    (1.8, 1.4, "枯れた低木", &[("wood", 4.0)]),
    (4.2, 9.5, "雪の針葉樹", &[("wood", 20.0), ("plant", 2.0)]),
    (4.0, 9.0, "シラカバ", &[("wood", 18.0), ("plant", 3.0)]),
    (9.0, 14.0, "熱帯の大木", &[("wood", 40.0), ("latex", 16.0), ("plant", 6.0)]),
    (1.6, 1.3, "低木", &[("plant", 8.0)]),
    (1.2, 2.0, "アシ", &[("plant", 6.0)]),
    (5.0, 6.5, "松", &[("wood", 14.0), ("plant", 2.0)]),
    (6.0, 8.5, "カエデ", &[("wood", 20.0), ("latex", 4.0), ("plant", 4.0)]),
    (8.0, 7.0, "アカシア", &[("wood", 12.0), ("latex", 4.0), ("plant", 3.0)]),
    (1.0, 0.7, "砂丘の草", &[]),
];
/// 草・木の格子の間隔（m）
pub const GRASS_CELL: f64 = 4.0;
pub const TREE_CELL: f64 = 16.0;

/// なめらかな段（a → b で 0 → 1）
pub fn ss(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn hash(a: i64, b: i64, c: i64, k: u32) -> u32 {
    let mut h = (a as u32).wrapping_mul(0x9E37_79B1) ^ (b as u32).wrapping_mul(0x85EB_CA77) ^ (c as u32).wrapping_mul(0xC2B2_AE3D)
        ^ k.wrapping_mul(0x27D4_EB2F);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^ (h >> 15)
}
fn rnd(a: i64, b: i64, c: i64, k: u32) -> f64 {
    hash(a, b, c, k) as f64 / u32::MAX as f64
}

/// 面 f の角度 (α, β) の向き
fn face_dir(f: usize, al: f64, be: f64) -> V3 {
    let (major, neg) = (f / 2, f % 2 == 1);
    let mut d = [0.0; 3];
    d[major] = if neg { -1.0 } else { 1.0 };
    d[(major + 1) % 3] = al.tan();
    d[(major + 2) % 3] = be.tan();
    let n = dot(d, d).sqrt();
    [d[0] / n, d[1] / n, d[2] / n]
}

/// 生えている 1 本（1 株）
#[derive(Clone, Copy, Debug)]
pub struct Plant {
    /// 惑星の中心からの向き・地表の半径
    pub dir: V3,
    pub r: f64,
    /// 種類（[`SPECIES`]）・大きさの倍率・板の向き（0〜1）・湿り気
    pub sp: usize,
    pub k: f64,
    pub rot: f64,
    pub wet: f64,
}

impl Plant {
    /// 根もと（惑星ローカル）
    pub fn base(&self) -> V3 {
        v3::scl(self.dir, self.r)
    }
    /// (幅, 高さ)
    pub fn size(&self) -> (f64, f64) {
        (SPECIES[self.sp].0 * self.k, SPECIES[self.sp].1 * self.k)
    }
}

/// 作るのに要る物（別のスレッドへ渡せる）
#[derive(Clone)]
pub struct Flora {
    r: f64,
    shape: Arc<Shape>,
    craters: Vec<[f64; 4]>,
    felled: Vec<V3>,
    sea: f64,
}

type Cand = (V3, f64, f64, f64);

/// 層（草か木）の候補の向き。cam は惑星ローカルの点、r は惑星の半径
fn cands(cam: V3, r: f64, range: f64, cell: f64, layer: u32) -> Vec<Cand> {
    let cn = dot(cam, cam).sqrt().max(1e-9);
    let cd = [cam[0] / cn, cam[1] / cn, cam[2] / cn];
    let step = cell / r;
    let span = (range / cell).ceil() as i64 + 1;
    let lim = std::f64::consts::FRAC_PI_4;
    let mut out = vec![];
    for f in 0..6usize {
        let (major, neg) = (f / 2, f % 2 == 1);
        let s = if neg { -1.0 } else { 1.0 };
        let x0 = cd[major] * s;
        if x0 < 0.05 {
            continue;
        }
        let pa = (cd[(major + 1) % 3] / x0).atan();
        let pb = (cd[(major + 2) % 3] / x0).atan();
        let (ia, ib) = ((pa / step).floor() as i64, (pb / step).floor() as i64);
        for i in ia - span..=ia + span {
            for j in ib - span..=ib + span {
                let h = |k: u32| rnd(i, j, f as i64, layer * 4 + k);
                let (al, be) = ((i as f64 + h(0)) * step, (j as f64 + h(1)) * step);
                if al.abs() > lim || be.abs() > lim {
                    continue;
                }
                let d = face_dir(f, al, be);
                let q = [d[0] - cd[0], d[1] - cd[1], d[2] - cd[2]];
                if dot(q, q).sqrt() * r > range {
                    continue;
                }
                out.push((d, h(2), h(3), h(99)));
            }
        }
    }
    out
}

/// 気候 (t, m) と高さから、生える物（種類と、生える確率）
/// var（0〜1）：同じ気候の中で種類を混ぜるための乱数
fn pick(t: f64, m: f64, grass: bool, var: f64) -> Option<(usize, f64)> {
    let arid = ss(0.45, 0.75, t) * ss(0.5, 0.2, m);
    if t < -0.15 {
        return None;
    }
    if grass {
        if arid > 0.6 {
            return if t > 0.45 { Some((15, 0.12)) } else { None };          // 砂丘の草（まばら）
        }
        if t < 0.05 {
            return None;
        }
        let p = (0.25 + 0.75 * m) * (1.0 - arid) * ss(0.05, 0.25, t);
        if arid > 0.3 {
            return Some((15, p));                                         // 乾いた草原：枯れ色の草
        }
        return Some((if m > 0.45 && t > 0.3 && var < 0.35 { 1 } else { 0 }, p));
    }
    if t < 0.05 {
        return Some((7, 0.25 * m));                                       // 雪の針葉樹（まばら）
    }
    if arid > 0.6 {
        // 砂漠：サボテン・枯れた低木・ねじれたアカシア（砂丘の真ん中のように湿り気がほとんど無い所はごくまばら）
        let sp = if var < 0.35 { 5 } else if var < 0.65 { 6 } else if var < 0.85 { 14 } else { 5 };
        return Some((sp, if m < 0.06 { 0.025 } else { 0.12 }));
    }
    if t < 0.35 {                                                         // 寒い：針葉樹とシラカバ
        return Some((if m > 0.4 && var < 0.3 { 8 } else { 3 }, 0.15 + 0.6 * m));
    }
    if t > 0.7 && m > 0.6 {                                               // 暑くて湿った：密林（背の高い木がぎっしり）
        let sp = if var < 0.55 { 9 } else if var < 0.72 { 2 } else if var < 0.86 { 4 } else { 10 };
        return Some((sp, 0.45 + 0.45 * m));
    }
    if arid > 0.3 {                                                       // サバンナ：アカシア・低木（暑い所はサボテンも）
        let sp = if var < 0.55 { 14 } else if var < 0.85 || t < 0.65 { 6 } else { 5 };
        return Some((sp, 0.09));
    }
    // 温かい：森（湿り気で増える）。広葉樹・シラカバ・カエデ・針葉樹・シダ
    let sp = if t < 0.5 && m > 0.5 && var < 0.3 { 3 } else if var < 0.55 { 2 } else if var < 0.7 { 8 }
             else if var < 0.85 && t < 0.6 { 13 } else if m > 0.6 { 10 } else { 2 };
    Some((sp, (m - 0.2).max(0.0) * 0.7))
}

impl Flora {
    pub fn new(planet: &Planet) -> Flora {
        let sea = if planet.has_water() { planet.earth().map(|e| e.sea).unwrap_or(0.0) } else { -1e9 };
        Flora { r: planet.radius, shape: planet.shape_arc().shape.clone(), craters: planet.craters.clone(), felled: planet.felled.clone(), sea }
    }

    /// 点 cam（惑星ローカル）から range m 以内に生えている物。grass：草（false なら木）
    pub fn plants(&self, cam: V3, range: f64, grass: bool) -> Vec<Plant> {
        use rayon::prelude::*;
        let r = self.r;
        let (cell, lay) = if grass { (GRASS_CELL, 1) } else { (TREE_CELL, 2) };
        let cs = cands(cam, r, range, cell, lay);
        cs.par_chunks(64).flat_map_iter(|ch| {
            let dirs: Vec<V3> = ch.iter().map(|c| c.0).collect();
            let tv = self.shape.tile_values(&dirs);
            ch.iter().zip(tv).filter_map(|(c, v)| self.one(*c, [v[0], v[1]], grass)).collect::<Vec<_>>()
        }).collect()
    }

    fn one(&self, (d, h3, h4, rot): Cand, v: [f64; 2], grass: bool) -> Option<Plant> {
        let (shape, sea) = (&self.shape, self.sea);
        let h = v[0] - self.r;
        if v[1] > v[0] - 0.05 || h < sea + 1.2 {
            return None;
        }
        let (tt, mm) = match &shape.earth { Some(e) => shape.climate(e, d, h), None => (0.5, 0.5) };
        // 掘った穴の中（地表のすぐ上の点が地中）
        if !self.craters.is_empty() {
            let rr = v[0] + 0.3;
            if shape.sdf_with([d[0] * rr, d[1] * rr, d[2] * rr], v[0], &self.craters) < -0.1 {     // タイルを作らない（X-15）
                return None;
            }
        }
        let var = (rot * 7.31).fract();
        // 地形の名所：草木を生やさない所・生やす木の種類。舗装した所（街・道）・火山の黒い岩（A-13）にも生やさない
        let fp = shape.feature_paint(d, h, 0.0);
        let bare = if shape.pave(d).1 > 0.05 { 1.0 } else { fp.bare.max(shape.volcano_paint(d)[1]) };
        if bare > 0.0 && (rot * 13.7).fract() < bare {
            return None;
        }
        let (mut sp, mut p) = pick(tt, mm, grass, var)?;
        if !grass {
            // 暖かい海辺（海から 8 m の高さまで）はヤシ
            let arid = ss(0.45, 0.75, tt) * ss(0.5, 0.2, mm);
            if tt > 0.55 && arid < 0.6 && h < sea + 8.0 && var < 0.6 {
                sp = 4;
                p = p.max(0.22);
            }
            if fp.tree >= 0 && var < 0.7 {
                sp = fp.tree as usize;
            }
            // 名所の木の多さ（テプイのふもとの密林など）
            p *= 1.0 + fp.lush;
        }
        if h3 > p {
            return None;
        }
        let pl = Plant { dir: d, r: v[0], sp, k: if sp == 9 { 0.95 + 0.5 * h4 } else { 0.7 + 0.6 * h4 }, rot, wet: mm };
        // 切った木
        if !grass && self.felled.iter().any(|f| v3::dist(*f, pl.base()) < 1.0) {
            return None;
        }
        Some(pl)
    }

    /// 視線（惑星ローカル。o から単位の向き d へ max m）が当たる、いちばん手前の木：(距離, 木)
    pub fn ray(&self, o: V3, d: V3, max: f64) -> Option<(f64, Plant)> {
        let mut best: Option<(f64, Plant)> = None;
        for p in self.plants(o, max + 4.0, false) {
            let (w, h) = p.size();
            // 幹（低木は株の全体）を、立った円柱と見る
            let (rad, top) = if h < 4.5 { (w * 0.35, h) } else { ((w * 0.07).max(0.35), h * 0.6) };
            let up = p.dir;
            let m = v3::sub(o, p.base());
            let (du, mu) = (dot(d, up), dot(m, up));
            let (dp, mp) = (v3::madd(d, up, -du), v3::madd(m, up, -mu));
            let (a, b, c) = (dot(dp, dp), dot(mp, dp), dot(mp, mp) - rad * rad);
            let t = if c <= 0.0 {
                0.0
            } else {
                let disc = b * b - a * c;
                if a < 1e-9 || disc < 0.0 {
                    continue;
                }
                (-b - disc.sqrt()) / a
            };
            let y = mu + du * t;
            if t >= 0.0 && t <= max && y > -0.5 && y < top && best.as_ref().map_or(true, |x| t < x.0) {
                best = Some((t, p));
            }
        }
        best
    }
}

/// 草の茂った所か（掘ると草も採れる）。気温・湿り気
pub fn grassy(t: f64, m: f64) -> bool {
    pick(t, m, true, 0.5).is_some_and(|(sp, p)| sp != 15 && p > 0.3)
}

/// 板の横の向き（乱数で回す）：(向き, 直角の向き)
pub fn board_axes(d: V3, rot: f64) -> (V3, V3) {
    let a = if d[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
    let x = v3::unit(cross(a, d));
    let y = cross(d, x);
    let (sa, ca) = (rot * std::f64::consts::PI).sin_cos();
    (std::array::from_fn(|i| x[i] * ca + y[i] * sa), std::array::from_fn(|i| y[i] * ca - x[i] * sa))
}
