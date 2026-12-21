//! 大都市圏の計画：場所・街区と建物・線路（複線）・駅。惑星と seed から毎回同じ結果になる（セーブには入れない）。
//!
//! 座標：惑星ローカル（惑星の中心が原点）。場所（site）は中心の向き d と、地表に沿った座標の軸 F（行が 横・上・前）。
//! 建物は場所の座標 (x, z) m に置き、建てるとき（build.rs）にその点の上向きと地面の高さを調べる。

use crate::core::planet::Planet;
use crate::util::rng::Rng;
use crate::util::v3::{M3, V3};

use super::np::{self, acos_c, add, cross, dot, madd, scl, unit};
use super::transit;

pub const NEAR_SPAWN: f64 = 1500.0;
pub const SEP: f64 = 1500.0;
pub const DIST: (f64, f64) = (2500.0, 12000.0);
pub const STEP: f64 = 24.0;
pub const TRACK_GAP: f64 = 2.0;
pub const CLEAR: f64 = 22.0;
pub const GRADE: f64 = 0.035;
pub const STATION_OFF: f64 = 45.0;
pub const ORDER: [&str; 4] = ["tokyo", "newyork", "industrial", "industrial"];

pub fn kind_r(kind: &str) -> f64 {
    match kind {
        "tokyo" => 1100.0,
        "newyork" => 1300.0,
        _ => 620.0,
    }
}
pub const NY_HALF: (f64, f64) = (1300.0, 360.0);

pub fn names(kind: &str) -> &'static [&'static str] {
    match kind {
        "tokyo" => &["東都", "新京", "大江市"],
        "newyork" => &["摩天楼市", "ハーバーシティ", "グランドアイル"],
        _ => &["臨海工業地帯", "北部コンビナート", "東部製鉄所", "南部工業団地"],
    }
}

fn coast_bonus(kind: &str) -> f64 {
    match kind {
        "tokyo" => 50.0,
        "newyork" => 70.0,
        _ => 90.0,
    }
}

/// 区画 (x, z, 幅, 奥行き, 種類, まわりの道の幅 (x, z))：舗装（pave.rs）に使う
#[derive(Clone, Debug)]
pub struct Block {
    pub x: f64,
    pub z: f64,
    pub w: f64,
    pub d: f64,
    pub kind: &'static str,
    pub street: (f64, f64),
}

#[derive(Clone, Debug)]
pub struct Site {
    pub id: String,
    pub kind: &'static str,
    pub name: String,
    pub d: V3,
    pub f: M3,
    pub r: f64,
    pub blocks: Vec<Block>,
}

#[derive(Clone, Debug)]
pub struct Building {
    pub id: String,
    pub site: String,
    pub x: f64,
    pub z: f64,
    pub w: f64,
    pub d: f64,
    pub h: f64,
    pub style: &'static str,
    pub seed: i64,
    pub dir: V3,
    pub g: f64,
}

/// 街 MOD の街（線路と道路で結ぶ。A-24）
#[derive(Clone, Debug)]
pub struct Town {
    pub id: String,
    pub name: String,
    pub x: V3,
    pub radius: f64,
    pub stype: String,
    pub f: Option<M3>,
}

#[derive(Clone, Debug, Default)]
pub struct Plan {
    pub sites: Vec<Site>,
    pub buildings: Vec<Building>,
    pub lines: Vec<transit::Line>,
    pub ports: Vec<transit::Port>,
    pub ferries: Vec<transit::Ferry>,
    pub access: Vec<transit::Access>,
}

/// 種（"|" でつないだ文字列の sha256 の先頭 8 バイト）からの乱数（plan.rng と同じ）
pub fn rng(keys: &[String]) -> Rng {
    crate::mods::city::util::rng_of(&keys.join("|"))
}

/// 種の組（惑星の id・seed・半径を丸めた物）
#[derive(Clone, Debug, PartialEq)]
pub struct Seed {
    pub id: String,
    pub seed: i64,
    pub radius: i64,
}

impl Seed {
    pub fn of(pl: &Planet) -> Seed {
        Seed { id: pl.id.clone(), seed: pl.seed, radius: crate::mods::city::util::round_i(pl.radius) }
    }
    pub fn keys(&self) -> Vec<String> {
        vec![self.id.clone(), self.seed.to_string(), self.radius.to_string()]
    }
}

/// up を y 軸にした直交フレーム（行が x, y, z 軸）
pub fn frame(up: V3, refv: Option<V3>) -> M3 {
    let up = unit(up);
    let mut r = refv.unwrap_or([0.0, 0.0, 1.0]);
    if dot(up, r).abs() > 0.95 {
        r = [1.0, 0.0, 0.0];
    }
    let z = unit(madd(r, up, -dot(r, up)));
    let x = cross(up, z);
    [x, up, z]
}

/// (地表の半径, 水面の半径)
pub fn ground(pl: &Planet, dirs: &[V3]) -> (Vec<f64>, Vec<f64>) {
    crate::mods::city::util::ground(pl, dirs)
}

pub fn ground1(pl: &Planet, d: V3) -> (f64, f64) {
    let v = pl.tile_values(&[d]);
    (v[0][0], v[0][1])
}

/// 場所（中心の向き d・軸 F）の (x, z) m の向き
pub fn along(d: V3, f: &M3, x: f64, z: f64, r: f64) -> V3 {
    unit(add(add(scl(d, r), scl(f[0], x)), scl(f[2], z)))
}

pub fn angdist(a: V3, b: V3, r: f64) -> f64 {
    acos_c(dot(a, b)) * r
}

pub fn has_water(pl: &Planet) -> bool {
    pl.has_water()
}

// ---------------------------------------------------------------------------
// 場所
// ---------------------------------------------------------------------------

/// 候補地ごとの (起伏 m, 水の割合, 真ん中の高さ m)
fn probe(pl: &Planet, dirs: &[V3], rk: f64) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
    let mut pts = Vec::with_capacity(dirs.len() * 25);
    let a12 = np::linspace_open(0.0, 2.0 * std::f64::consts::PI, 12);
    for &d in dirs {
        let f = frame(d, None);
        pts.push(d);
        for rr in [0.35, 0.75] {
            for &a in &a12 {
                pts.push(along(d, &f, a.cos() * rk * rr, a.sin() * rk * rr, pl.radius));
            }
        }
    }
    let (g, w) = ground(pl, &pts);
    let wet_on = has_water(pl);
    let (mut rel, mut wet, mut h) = (vec![], vec![], vec![]);
    for i in 0..dirs.len() {
        let gs = &g[i * 25..i * 25 + 25];
        let ws = &w[i * 25..i * 25 + 25];
        let mx = gs.iter().cloned().fold(f64::MIN, f64::max);
        let mn = gs.iter().cloned().fold(f64::MAX, f64::min);
        rel.push(mx - mn);
        let n = if wet_on { (0..25).filter(|&k| ws[k] > gs[k] + 0.2).count() } else { 0 };
        wet.push(n as f64 / 25.0);
        h.push(gs[0] - pl.radius);
    }
    (rel, wet, h)
}

/// 候補地ごとに、縁の外（半径 Rk+150・Rk+400 m の輪）に水がある度合い（0〜1）
fn coast(pl: &Planet, dirs: &[V3], rk: f64) -> Vec<f64> {
    if !has_water(pl) {
        return vec![0.0; dirs.len()];
    }
    let a16 = np::linspace_open(0.0, 2.0 * std::f64::consts::PI, 16);
    let mut pts = vec![];
    for &d in dirs {
        let f = frame(d, None);
        for rr in [rk + 150.0, rk + 400.0] {
            for &a in &a16 {
                pts.push(along(d, &f, a.cos() * rr, a.sin() * rr, pl.radius));
            }
        }
    }
    let (g, w) = ground(pl, &pts);
    (0..dirs.len())
        .map(|i| {
            let m = |ring: usize| (0..16).filter(|&k| { let j = i * 32 + ring * 16 + k; w[j] > g[j] + 0.2 }).count() as f64 / 16.0;
            let (w0, w1) = (m(0), m(1));
            (if w0 > 0.0 { 0.4 } else { 0.0 } + w0 * 1.6 + w1 * 0.8).min(1.0)
        })
        .collect()
}

/// [{id, kind, name, d, F, R}]。avoid：[(向き, 半径 m)]（ほかの MOD の街など）
pub fn choose_sites(pl: &Planet, seed: &Seed, avoid: &[(V3, f64)]) -> Vec<Site> {
    let mut keys = vec!["mega-sites".to_string()];
    keys.extend(seed.keys());
    let mut r = rng(&keys);
    let spawn = [0.0, 1.0, 0.0];
    let fs = frame(spawn, None);
    let rr = pl.radius;
    let n = 420;
    let u: Vec<f64> = (0..n).map(|_| r.uniform(0.0, 1.0)).collect();
    let dist: Vec<f64> = u.iter().map(|u| (u * (DIST.1 * DIST.1 - DIST.0 * DIST.0) + DIST.0 * DIST.0).sqrt()).collect();
    let angs: Vec<f64> = (0..n).map(|_| r.uniform(0.0, 2.0 * std::f64::consts::PI)).collect();
    let cand: Vec<V3> = (0..n)
        .map(|i| {
            let t = add(scl(fs[0], angs[i].cos()), scl(fs[2], angs[i].sin()));
            unit(add(scl(spawn, (dist[i] / rr).cos()), scl(t, (dist[i] / rr).sin())))
        })
        .collect();
    let (rel, wet, h) = probe(pl, &cand, 900.0);
    let mut used: std::collections::HashMap<&str, usize> = Default::default();
    let mut out: Vec<Site> = vec![];
    for kind in ORDER {
        let rk = kind_r(kind);
        let mut ok: Vec<bool> = (0..n).map(|i| wet[i] <= 0.12 && h[i] >= 3.0 && h[i] <= 380.0 && rel[i] <= 90.0).collect();
        for i in 0..n {
            if ok[i] && acos_c(dot(cand[i], spawn)) * rr < rk + NEAR_SPAWN {
                ok[i] = false;
            }
            for s in &out {
                if ok[i] && acos_c(dot(cand[i], s.d)) * rr < rk + s.r + SEP {
                    ok[i] = false;
                }
            }
            for (ad, ar) in avoid {
                if ok[i] && acos_c(dot(cand[i], *ad)) * rr < rk + ar + 300.0 {
                    ok[i] = false;
                }
            }
        }
        let idx: Vec<usize> = (0..n).filter(|&i| ok[i]).collect();
        let cs: Vec<V3> = idx.iter().map(|&i| cand[i]).collect();
        let co = if idx.is_empty() { vec![] } else { coast(pl, &cs, rk) };
        let mut best: Option<(f64, usize)> = None;
        for (k, &i) in idx.iter().enumerate() {
            let score = rel[i] + 300.0 * wet[i] + 0.004 * dist[i] - coast_bonus(kind) * co[k];
            if best.map_or(true, |b| score < b.0) {
                best = Some((score, i));
            }
        }
        let Some((_, i)) = best else { continue };
        let d = cand[i];
        let yaw = r.uniform(0.0, std::f64::consts::PI);
        let f0 = frame(d, None);
        let f = [add(scl(f0[0], yaw.cos()), scl(f0[2], yaw.sin())), f0[1], add(scl(f0[0], -yaw.sin()), scl(f0[2], yaw.cos()))];
        let nm = names(kind);
        let k = used.entry(kind).or_insert(0);
        let name = nm[*k % nm.len()].to_string();
        *k += 1;
        out.push(Site { id: format!("m{}", out.len()), kind, name, d, f, r: rk, blocks: vec![] });
    }
    out
}

// ---------------------------------------------------------------------------
// 建物の並び（場所の座標 x, z m・幅 w・奥行き d・高さ h・様式）
// ---------------------------------------------------------------------------
struct Lay {
    x: f64,
    z: f64,
    w: f64,
    d: f64,
    h: f64,
    style: &'static str,
}

fn tokyo(r: &mut Rng, rk: f64, blocks: &mut Vec<Block>) -> Vec<Lay> {
    let mut out = vec![];
    let (pitch, street) = (70.0, 14.0);
    let mut centers = vec![(0.0, 0.0, 1.0)];
    for _ in 0..2 {
        let a = r.uniform(0.0, 2.0 * std::f64::consts::PI);
        let rr = r.uniform(0.35, 0.65) * rk;
        let k = r.uniform(0.6, 0.85);
        centers.push((a.cos() * rr, a.sin() * rr, k));
    }
    let n = (rk / pitch) as i64 + 1;
    let blk = pitch - street;
    for i in -n..=n {
        for j in -n..=n {
            let (bx, bz) = (i as f64 * pitch, j as f64 * pitch);
            let dc = bx.hypot(bz);
            if dc > rk - 40.0 {
                continue;
            }
            if r.random() < 0.04 {
                blocks.push(Block { x: bx, z: bz, w: blk, d: blk, kind: "park", street: (street, street) });
                continue;
            }
            blocks.push(Block { x: bx, z: bz, w: blk, d: blk, kind: "lot", street: (street, street) });
            let m = r.random();
            let lots: Vec<(f64, f64, f64, f64)> = if m < 0.3 {
                vec![(bx, bz, blk, blk)]
            } else if m < 0.7 {
                vec![(bx - blk / 4.0, bz, blk / 2.0, blk), (bx + blk / 4.0, bz, blk / 2.0, blk)]
            } else {
                let mut v = vec![];
                for sx in [-1.0, 1.0] {
                    for sz in [-1.0, 1.0] {
                        v.push((bx + sx * blk / 4.0, bz + sz * blk / 4.0, blk / 2.0, blk / 2.0));
                    }
                }
                v
            };
            for (x, z, lw, ld) in lots {
                let mut w = lw - r.uniform(3.0, 7.0);
                let mut d = ld - r.uniform(3.0, 7.0);
                let mut h = 9.0 + 34.0 * r.random().powi(2);
                for &(cx, cz, k) in &centers {
                    let f = (-((x - cx).hypot(z - cz) / (240.0 * k)).powi(2)).exp();
                    h = h.max((70.0 + 190.0 * k) * f * r.uniform(0.45, 1.05));
                }
                h *= 0.55 + 0.45 * (1.0 - dc / rk);
                let style = if h > 70.0 {
                    w = w.min(44.0);
                    d = d.min(44.0);
                    "tower"
                } else if r.random() < 0.5 {
                    "office"
                } else {
                    "apartment"
                };
                out.push(Lay { x, z, w: w.max(8.0), d: d.max(8.0), h: h.max(8.0), style });
            }
        }
    }
    out
}

fn newyork(r: &mut Rng, _rk: f64, blocks: &mut Vec<Block>) -> Vec<Lay> {
    let mut out = vec![];
    let (lh, wh) = NY_HALF;
    let (px, pz) = (80.0, 280.0);
    let (bx_, bz_) = (60.0, 250.0);
    let clusters = [(-0.72 * lh, 1.0), (0.08 * lh, 0.9)];
    let park = (0.3 * lh, 0.68 * lh, 0.55 * wh);
    let i0 = (-lh / px) as i64;
    let i1 = (lh / px) as i64;
    let j0 = (-wh / pz) as i64 - 1;
    let j1 = (wh / pz) as i64 + 1;
    for i in i0..=i1 {
        for j in j0..=j1 {
            let (cx, cz) = (i as f64 * px, j as f64 * pz);
            if cx.abs() > lh - 40.0 || cz.abs() > wh {
                continue;
            }
            let (zlo, zhi) = ((cz - bz_ / 2.0).max(-wh), (cz + bz_ / 2.0).min(wh));
            let blk = (cx, (zlo + zhi) / 2.0, bx_, zhi - zlo);
            if park.0 < cx && cx < park.1 && cz.abs() < park.2 {
                blocks.push(Block { x: blk.0, z: blk.1, w: blk.2, d: blk.3, kind: "park", street: (20.0, 30.0) });
                continue;
            }
            blocks.push(Block { x: blk.0, z: blk.1, w: blk.2, d: blk.3, kind: "lot", street: (20.0, 30.0) });
            let mut z0 = cz - bz_ / 2.0;
            while z0 < cz + bz_ / 2.0 - 20.0 {
                let lz = r.uniform(38.0, 62.0).min(cz + bz_ / 2.0 - z0);
                for sx in [-1.0, 1.0] {
                    let x = cx + sx * bx_ / 4.0;
                    let z = z0 + lz / 2.0;
                    if z.abs() > wh - 10.0 {
                        continue;
                    }
                    let w = bx_ / 2.0 - r.uniform(1.5, 4.0);
                    let d = lz - r.uniform(2.0, 5.0);
                    let mut h = 20.0 + 45.0 * r.random().powf(1.5);
                    for &(ccx, k) in &clusters {
                        let f = (-((x - ccx) / (260.0 * k)).powi(2)).exp();
                        h = h.max((110.0 + 270.0 * k) * f * r.uniform(0.4, 1.0));
                    }
                    let style = if h > 80.0 { "tower" } else if r.random() < 0.7 { "office" } else { "apartment" };
                    out.push(Lay { x, z, w: w.max(10.0), d: d.max(10.0), h, style });
                }
                z0 += lz;
            }
        }
    }
    out
}

fn industrial(r: &mut Rng, rk: f64, blocks: &mut Vec<Block>) -> Vec<Lay> {
    let mut out = vec![];
    let (px, pz) = (120.0, 90.0);
    let n = (rk / px) as i64 + 1;
    for i in -n..=n {
        for j in (-n - 1)..=(n + 1) {
            let (x, z) = (i as f64 * px, j as f64 * pz);
            if x.hypot(z) > rk - 50.0 {
                continue;
            }
            blocks.push(Block { x, z, w: px - 12.0, d: pz - 12.0, kind: "yard", street: (12.0, 12.0) });
            let m = r.random();
            if m < 0.35 {
                let w = r.uniform(60.0, 90.0);
                let d = r.uniform(40.0, 60.0);
                let h = r.uniform(12.0, 20.0);
                out.push(Lay { x, z, w, d, h, style: "factory" });
            } else if m < 0.6 {
                let w = r.uniform(50.0, 80.0);
                let d = r.uniform(30.0, 45.0);
                let h = r.uniform(9.0, 13.0);
                out.push(Lay { x, z, w, d, h, style: "warehouse" });
            } else if m < 0.85 {
                for sx in [-1.0, 1.0] {
                    for sz in [-1.0, 1.0] {
                        if r.random() < 0.8 {
                            let rad = r.uniform(8.0, 13.0);
                            let h = r.uniform(10.0, 18.0);
                            out.push(Lay { x: x + sx * 24.0, z: z + sz * 20.0, w: 2.0 * rad, d: 2.0 * rad, h, style: "tank" });
                        }
                    }
                }
            } else {
                let h = r.uniform(60.0, 120.0);
                out.push(Lay { x, z, w: 9.0, d: 9.0, h, style: "chimney" });
                out.push(Lay { x: x + 30.0, z, w: 40.0, d: 30.0, h: 16.0, style: "factory" });
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// 線路
// ---------------------------------------------------------------------------

/// 真ん中の点 P の左右 side m の線路
/// 点ごとに横へずらす量を変えた offset_track
pub fn offset_track_w(p: &[V3], u: &[V3], side: &[f64]) -> Vec<V3> {
    let t = np::gradient3(p);
    (0..p.len())
        .map(|i| {
            let tt = unit(t[i]);
            let right = unit(cross(u[i], tt));
            madd(p[i], right, side[i])
        })
        .collect()
}

pub fn offset_track(p: &[V3], u: &[V3], side: f64) -> Vec<V3> {
    let t = np::gradient3(p);
    (0..p.len())
        .map(|i| {
            let tt = unit(t[i]);
            let right = unit(cross(u[i], tt));
            madd(p[i], right, side)
        })
        .collect()
}

/// 計画を作る。towns：街 MOD の街（線路と道路で結ぶ。A-24）
pub fn generate(pl: &Planet, seed: &Seed, avoid: &[(V3, f64)], towns: &[Town]) -> Plan {
    let rr = pl.radius;
    let mut sites = choose_sites(pl, seed, avoid);
    let mut buildings = vec![];
    for s in sites.iter_mut() {
        let mut keys = vec!["mega-layout".to_string()];
        keys.extend(seed.keys());
        keys.push(s.id.clone());
        let mut r = rng(&keys);
        let mut blocks = vec![];
        let lay = match s.kind {
            "tokyo" => tokyo(&mut r, s.r, &mut blocks),
            "newyork" => newyork(&mut r, s.r, &mut blocks),
            _ => industrial(&mut r, s.r, &mut blocks),
        };
        s.blocks = blocks;
        for (k, b) in lay.into_iter().enumerate() {
            let sd = r.integers(0, 1 << 30);
            buildings.push(Building { id: format!("mb-{}-{k}", s.id), site: s.id.clone(), x: b.x, z: b.z, w: b.w, d: b.d, h: b.h, style: b.style,
                                      seed: sd, dir: [0.0; 3], g: 0.0 });
        }
    }
    // 交通網：線路・港・フェリー（A-24）
    let grid = transit::Grid::new(pl);
    let mut nodes = transit::nodes_of(pl, &sites, towns);
    let port_list = if has_water(pl) { transit::ports(pl, &grid, &nodes, towns) } else { vec![] };
    // 島（大都市の無い陸地）の港は、線路の駅にもする：島の町から港まで線路で行き、フェリーでほかの大陸へ渡れる（A-58）
    nodes.extend(transit::island_port_nodes(pl, &grid, &nodes, &port_list));
    let mut tr = super::network::Transit::new(pl);
    let mut lines = tr.network(&grid, &nodes, seed);
    let access = transit::access_roads(pl, &grid, &nodes, &mut lines);
    let ferry_list = transit::ferries(pl, &grid, &port_list);
    // 建物の向き・地面
    if !buildings.is_empty() {
        let by = |id: &str| sites.iter().find(|s| s.id == id).expect("site");
        let bd: Vec<V3> = buildings.iter().map(|b| { let s = by(&b.site); along(s.d, &s.f, b.x, b.z, rr) }).collect();
        let (g, w) = ground(pl, &bd);
        let mut keep: Vec<bool> = (0..bd.len()).map(|i| w[i] <= g[i] + 0.3).collect();
        if !lines.is_empty() {
            let lp: Vec<V3> = lines.iter().flat_map(|ln| ln.p.iter().map(|p| unit(*p))).collect();
            for (i, b) in buildings.iter().enumerate() {
                let half = 0.5 * b.w.hypot(b.d);
                let mut mx = -1.0f64;
                for q in &lp {
                    mx = mx.max(dot(bd[i], *q).clamp(-1.0, 1.0));
                }
                let near = mx.acos() * rr;
                keep[i] = keep[i] && near > half + CLEAR + STEP / 2.0;
            }
        }
        // 名所（石柱の林・岩の塔など）の中：柱が建物を貫かないように区画を縮める（無理なら空ける。A-29）
        let inside = transit::landmark_mask(pl, &bd);
        for i in 0..buildings.len() {
            if inside[i] && keep[i] {
                let s = by(&buildings[i].site).clone();
                match fit_between_spikes(pl, &s, &buildings[i], bd[i]) {
                    None => keep[i] = false,
                    Some((w_, d_)) => {
                        buildings[i].w = w_;
                        buildings[i].d = d_;
                    }
                }
            }
        }
        let mut out = vec![];
        for (i, mut b) in buildings.into_iter().enumerate() {
            if keep[i] {
                b.dir = bd[i];
                b.g = g[i];
                out.push(b);
            }
        }
        buildings = out;
    }
    Plan { sites, buildings, lines, ports: port_list, ferries: ferry_list, access }
}

pub const SPIKE: f64 = 4.0;
pub const FIT_SCALES: [f64; 4] = [1.0, 0.8, 0.62, 0.48];
pub const MIN_SIDE: f64 = 8.0;

/// 名所の中の建物：足もと（7×7 点）の地面の高低差が SPIKE より小さくなるまで区画を縮める
pub fn fit_between_spikes(pl: &Planet, site: &Site, b: &Building, d: V3) -> Option<(f64, f64)> {
    let rr = pl.radius;
    let f = frame(d, Some(site.f[2]));
    let t = np::linspace(-0.5, 0.5, 7);
    for k in FIT_SCALES {
        let (w, dd) = (b.w * k, b.d * k);
        if w.min(dd) < MIN_SIDE {
            return None;
        }
        // np.meshgrid(t·w, t·dd)：X[i][j] = t[j]·w、Z[i][j] = t[i]·dd
        let mut pts = vec![];
        for i in 0..7 {
            for j in 0..7 {
                pts.push(unit(add(add(scl(d, rr), scl(f[0], t[j] * w)), scl(f[2], t[i] * dd))));
            }
        }
        let (g, _) = ground(pl, &pts);
        let mx = g.iter().cloned().fold(f64::MIN, f64::max);
        let mn = g.iter().cloned().fold(f64::MAX, f64::min);
        if mx - mn < SPIKE {
            return Some((w, dd));
        }
    }
    None
}
