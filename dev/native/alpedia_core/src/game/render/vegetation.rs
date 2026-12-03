//! 描画：草・木（A-02）。立体のモデルではなく、絵（sauce/textures/plants.png）を貼った板を十字に 2 枚組み合わせる。
//!
//! 置き場所は惑星ローカルの決まった格子（キューブの面ごとに、角度で等間隔）の中の乱数（格子の番号から作るので、いつも同じ所）。
//! 気候（気温・湿り気）で種類と数を決める（A-36：密林は背の高い木がぎっしり、砂漠はサボテン・枯れ木・アカシアがまばら、
//! 暖かい海辺はヤシ）。水の中・浜・掘った穴の中には生えない。
//! 草はプレイヤーのまわり GRASS_R m、木は TREE_R m。プレイヤーが動いたら作り直す（草は 6 m、木は 25 m ごと）。
//! 作り直しは別のスレッドで（高速移動で止まらないように）。できるまでは前のメッシュを描く。

use super::*;

/// 絵の並び（4 列 × 2 段）と大きさ（幅, 高さ m）
const SPRITES: [(f64, f64); 16] = [
    (0.9, 0.55),   // 0 草
    (0.8, 0.5),    // 1 花のある草
    (6.5, 9.0),    // 2 広葉樹
    (4.2, 10.0),   // 3 針葉樹
    (5.5, 9.5),    // 4 ヤシ
    (1.6, 3.2),    // 5 サボテン
    (1.8, 1.4),    // 6 枯れた低木
    (4.2, 9.5),    // 7 雪の針葉樹
    (4.0, 9.0),    // 8 シラカバ
    (9.0, 14.0),   // 9 熱帯の大木
    (1.6, 1.3),    // 10 シダ・低木
    (1.2, 2.0),    // 11 アシ（水辺）
    (5.0, 6.5),    // 12 岩の上の松
    (6.0, 8.5),    // 13 紅葉したカエデ
    (8.0, 7.0),    // 14 アカシア
    (1.0, 0.7),    // 15 砂丘の草
];
/// 絵の並び：4 列 × 4 段
const ATLAS_COLS: f64 = 4.0;
const ATLAS_ROWS: f64 = 4.0;
const GRASS_R: f64 = 70.0;
const GRASS_CELL: f64 = 4.0;
const TREE_R: f64 = 450.0;
const TREE_CELL: f64 = 16.0;

/// なめらかな段（a → b で 0 → 1）
fn ss(a: f64, b: f64, x: f64) -> f64 {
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
fn face_dir(f: usize, al: f64, be: f64) -> [f64; 3] {
    let (major, neg) = (f / 2, f % 2 == 1);
    let mut d = [0.0; 3];
    d[major] = if neg { -1.0 } else { 1.0 };
    d[(major + 1) % 3] = al.tan();
    d[(major + 2) % 3] = be.tan();
    let n = dot(d, d).sqrt();
    [d[0] / n, d[1] / n, d[2] / n]
}

/// 候補：(向き, 絵の番号, 大きさの倍率, 板の向き)
type Cand = ([f64; 3], usize, f64, f64);

type Mesh = (Vec<f32>, Vec<i64>);

/// 作るのに要る物（Python から先に集めておく。スレッドでは Python を使わない）
#[derive(Clone)]
struct Ctx {
    r: f64,
    shape: std::sync::Arc<crate::planet::Shape>,
    craters: Vec<[f64; 4]>,
    sea: f64,
    sun: [f64; 3],
    amb: f64,
}

#[derive(Default)]
pub struct Veg {
    grass_at: Option<[f64; 3]>,
    tree_at: Option<[f64; 3]>,
    version: i64,
    /// 作っている途中の層（草, 木）
    jobs: [Option<std::thread::JoinHandle<Mesh>>; 2],
    /// 作っている途中に惑星が変わった（終わったらもう一度作る）
    stale: [bool; 2],
}

impl Veg {
    /// 層（草か木）の候補の向き。cam は惑星ローカルのカメラ、r は惑星の半径
    fn cands(cam: [f64; 3], r: f64, range: f64, cell: f64, layer: u32) -> Vec<([f64; 3], f64, f64, f64)> {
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
                    let (h1, h2, h3, h4) = (rnd(i, j, f as i64, layer * 4), rnd(i, j, f as i64, layer * 4 + 1),
                                            rnd(i, j, f as i64, layer * 4 + 2), rnd(i, j, f as i64, layer * 4 + 3));
                    let (al, be) = ((i as f64 + h1) * step, (j as f64 + h2) * step);
                    if al.abs() > lim || be.abs() > lim {
                        continue;
                    }
                    let d = face_dir(f, al, be);
                    let q = [d[0] - cd[0], d[1] - cd[1], d[2] - cd[2]];
                    if dot(q, q).sqrt() * r > range {
                        continue;
                    }
                    out.push((d, h3, h4, rnd(i, j, f as i64, layer * 4 + 99)));
                }
            }
        }
        out
    }

    /// 気候 (t, m) と高さから、生える物（絵の番号と、生える確率）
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

    /// 1 つの層のメッシュ（頂点 (N,12)・三角形）
    fn ctx(planet: &B<'_>) -> R<Ctx> {
        let py = planet.py();
        let r: f64 = f64of(&planet.getattr("radius")?)?;
        let nat = planet.call_method0("_nat")?;
        let ps = nat.downcast::<crate::PlanetShape>()?.get();
        let sea: f64 = if planet.getattr("has_water")?.is_truthy()? { planet.getattr("sea").and_then(|x| x.extract()).unwrap_or(0.0) } else { -1e9 };
        let (shape, craters) = (ps.shape.clone(), ps.craters.read().unwrap().clone());
        let cx = Ctx { r, shape, craters, sea, sun: sun(py)?, amb: ambient(py)? };
        Ok(cx)
    }

    fn layer(cx: &Ctx, cam: [f64; 3], grass: bool) -> Mesh {
        let r = cx.r;
        let (range, cell, lay) = if grass { (GRASS_R, GRASS_CELL, 1) } else { (TREE_R, TREE_CELL, 2) };
        let cs = Self::cands(cam, r, range, cell, lay);
        if cs.is_empty() {
            return (vec![], vec![]);
        }
        // 地面・水・気候・掘った穴は Rust の地形から直接（Python を通さず、まとめて並列に。A-02：重さの対策）
        let shape = cx.shape.clone();
        let craters = &cx.craters;
        let sea = cx.sea;
        let dirs: Vec<[f64; 3]> = cs.iter().map(|c| c.0).collect();
        let samp: Vec<([f64; 2], (f64, f64), f64, f64, i64, f64)> = {
            use rayon::prelude::*;
            dirs.par_chunks(64).flat_map_iter(|ch| {
                let tv = shape.tile_values(ch);
                ch.iter().zip(tv).map(|(d, v)| {
                    let h = v[0] - r;
                    let cl = match &shape.earth { Some(e) => shape.climate(e, *d, h), None => (0.5, 0.5) };
                    // 掘った穴の中（地表のすぐ上の点が地中）
                    let sd = if craters.is_empty() { 1.0 } else {
                        let rr = v[0] + 0.3;
                        shape.sdf_with([d[0] * rr, d[1] * rr, d[2] * rr], v[0], &craters)     // タイルを作らない（X-15）
                    };
                    let fp = shape.feature_paint(*d, h, 0.0);
                    // 舗装した所（MOD の街・道）にも生やさない
                    let pv = shape.pave(*d).1;
                    let vr = shape.volcano_paint(*d)[1];                // 火山の黒い岩（A-13）
                    (v, cl, sd, if pv > 0.05 { 1.0 } else { fp.bare.max(vr) }, fp.tree, fp.lush)
                }).collect::<Vec<_>>()
            }).collect()
        };
        let sr: Vec<f64> = samp.iter().map(|s| s.0[0]).collect();
        let wr: Vec<f64> = samp.iter().map(|s| s.0[1]).collect();
        let h: Vec<f64> = sr.iter().map(|x| x - r).collect();
        let clim: Vec<f64> = samp.iter().flat_map(|s| [s.1 .0, s.1 .1]).collect();
        let sdf: Vec<f64> = samp.iter().map(|s| s.2).collect();
        let (s_, amb) = (cx.sun, cx.amb);
        let mut v: Vec<f32> = vec![];
        let mut t: Vec<i64> = vec![];
        for (i, c) in cs.iter().enumerate() {
            let (d, h3, h4, rot) = *c;
            if wr[i] > sr[i] - 0.05 || h[i] < sea + 1.2 || sdf[i] < -0.1 {
                continue;
            }
            let (tt, mm) = (clim[2 * i], clim[2 * i + 1]);
            let var = (rot * 7.31).fract();
            // 地形の名所：草木を生やさない所・生やす木の種類
            let (bare, hint) = (samp[i].3, samp[i].4);
            if bare > 0.0 && (rot * 13.7).fract() < bare {
                continue;
            }
            let (mut sp, mut p) = match Self::pick(tt, mm, grass, var) { Some(x) => x, None => continue };
            if !grass {
                // 暖かい海辺（海から 8 m の高さまで）はヤシ
                let arid = ss(0.45, 0.75, tt) * ss(0.5, 0.2, mm);
                if tt > 0.55 && arid < 0.6 && h[i] < sea + 8.0 && var < 0.6 {
                    sp = 4;
                    p = p.max(0.22);
                }
                if hint >= 0 && var < 0.7 {
                    sp = hint as usize;
                }
                // 名所の木の多さ（テプイのふもとの密林など）
                p *= 1.0 + samp[i].5;
            }
            if h3 > p {
                continue;
            }
            let (w0, h0) = SPRITES[sp];
            // 大きさ：密林の大木は高くそろう
            let k = if sp == 9 { 0.95 + 0.5 * h4 } else { 0.7 + 0.6 * h4 };
            let (w, hh) = (w0 * k, h0 * k);
            // 板の向き：上 = d、横 = 接線（乱数で回す）
            let (t1, t2) = {
                let a = if d[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
                let x = cross(a, d);
                let xn = dot(x, x).sqrt();
                let x = [x[0] / xn, x[1] / xn, x[2] / xn];
                (x, cross(d, x))
            };
            let ang = rot * std::f64::consts::PI;
            let (ca, sa) = (ang.cos(), ang.sin());
            let e1 = [t1[0] * ca + t2[0] * sa, t1[1] * ca + t2[1] * sa, t1[2] * ca + t2[2] * sa];
            let e2 = [t2[0] * ca - t1[0] * sa, t2[1] * ca - t1[1] * sa, t2[2] * ca - t1[2] * sa];
            let base = [d[0] * (sr[i] - 0.15), d[1] * (sr[i] - 0.15), d[2] * (sr[i] - 0.15)];
            // 色：気候で少し変える（乾いた所は黄色っぽく）、上からの光で明るさ
            let dry = ss(0.6, 0.15, mm);
            let tint = [1.0 + 0.15 * dry, 1.0, 1.0 - 0.35 * dry];
            let sh = shade_rs(s_, amb, d, [tint[0] * 0.95, tint[1] * 0.95, tint[2] * 0.95]);
            // 絵の段：画像の上の段が v の大きい方（v = 1 が画像の上）
            let (cw, ch) = (1.0 / ATLAS_COLS, 1.0 / ATLAS_ROWS);
            let (u0, vb) = ((sp as f64 % ATLAS_COLS) * cw, 1.0 - ((sp as f64 / ATLAS_COLS).floor() + 1.0) * ch);
            for e in [e1, e2] {
                let b = (v.len() / 12) as i64;
                let corners = [(-0.5, 0.0, u0, vb), (0.5, 0.0, u0 + cw, vb), (0.5, 1.0, u0 + cw, vb + ch), (-0.5, 1.0, u0, vb + ch)];
                for (sx, sy, u, vv) in corners {
                    let p = [base[0] + e[0] * sx * w + d[0] * sy * hh, base[1] + e[1] * sx * w + d[1] * sy * hh, base[2] + e[2] * sx * w + d[2] * sy * hh];
                    // 法線の長さ − 1 ＝ 風で揺れる割合（上の頂点だけ揺れる。シェーダーが使う）
                    let k = 1.0 + sy;
                    v.extend_from_slice(&[p[0] as f32, p[1] as f32, p[2] as f32, (d[0] * k) as f32, (d[1] * k) as f32, (d[2] * k) as f32,
                                          sh[0] as f32, sh[1] as f32, sh[2] as f32, 1.0, u as f32, vv as f32]);
                }
                t.extend_from_slice(&[b, b + 1, b + 2, b, b + 2, b + 3]);
            }
        }
        (v, t)
    }

    #[allow(clippy::type_complexity)]
    /// 毎フレーム：作り直す層があれば別のスレッドで作り始め、できた層を (草, 木) で返す（変わらない層は None）
    pub fn update(&mut self, planet: &B<'_>, cam: [f64; 3]) -> R<(Option<Mesh>, Option<Mesh>)> {
        let r: f64 = f64of(&planet.getattr("radius")?)?;
        let alt = dot(cam, cam).sqrt() - r;
        let ver: i64 = planet.getattr("version")?.extract()?;
        let changed = ver != self.version;
        self.version = ver;
        let far = |a: &Option<[f64; 3]>, lim: f64| match a {
            None => true,
            Some(p) => { let q = [cam[0] - p[0], cam[1] - p[1], cam[2] - p[2]]; dot(q, q).sqrt() > lim }
        };
        if alt > TREE_R + 200.0 {
            // 高い所：何も描かない（作っている途中の物は捨てる）
            self.jobs = [None, None];
            if self.tree_at.is_some() || self.grass_at.is_some() {
                self.tree_at = None;
                self.grass_at = None;
                return Ok((Some((vec![], vec![])), Some((vec![], vec![]))));
            }
            return Ok((None, None));
        }
        let mut pt = std::time::Instant::now();
        let mut out: [Option<Mesh>; 2] = [None, None];
        let mut cx: Option<Ctx> = None;
        for i in 0..2 {
            let grass = i == 0;
            // 終わった仕事を受け取る
            if self.jobs[i].as_ref().map(|h| h.is_finished()).unwrap_or(false) {
                if let Ok(m) = self.jobs[i].take().unwrap().join() {
                    out[i] = Some(m);
                }
                if self.stale[i] {
                    // 作っている途中に惑星が変わった：もう一度作る
                    self.stale[i] = false;
                    if grass { self.grass_at = None } else { self.tree_at = None }
                }
            }
            if changed && self.jobs[i].is_some() {
                self.stale[i] = true;
            }
            let (at, lim) = if grass { (&self.grass_at, 6.0) } else { (&self.tree_at, 25.0) };
            if !(changed || far(at, lim)) || self.jobs[i].is_some() {
                continue;
            }
            if grass { self.grass_at = Some(cam) } else { self.tree_at = Some(cam) }
            if grass && alt >= GRASS_R {
                out[i] = Some((vec![], vec![]));
                continue;
            }
            if cx.is_none() {
                cx = Some(Self::ctx(planet)?);
            }
            let c = cx.clone().unwrap();
            self.jobs[i] = Some(std::thread::spawn(move || Self::layer(&c, cam, grass)));
        }
        super::rprof(3, &mut pt);
        let [g, tr] = out;
        Ok((g, tr))
    }
}
