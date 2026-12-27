//! 大都市圏の計画：場所・街区と建物・線路（複線）・駅。惑星と seed から毎回同じ結果になる（セーブには入れない）。
//!
//! 座標：惑星ローカル（惑星の中心が原点）。場所（site）は中心の向き d と、地表に沿った座標の軸 F（行が 横・上・前）。
//! 建物は場所の座標 (x, z) m に置き、建てるとき（build.rs）にその点の上向きと地面の高さを調べる。

use crate::core::planet::Planet;
use crate::util::rng::Rng;
use crate::util::val::Name;
use crate::util::v3::{M3, V3};

use super::np::{self, acos_c, add, cross, dot, madd, scl, unit};
use super::transit;
use crate::land::region::cross::{Rails, STATION_ZONE};
use crate::land::region::chronicle::{self, Origin};
use crate::land::region::life::State;
use crate::land::region::potential::{blend, site_mix};
use crate::land::region::streets::{self, Zone};
use crate::land::region::trunk;
use crate::land::region::zoning::{width, Kind, Land, Use};
use crate::land::region::{self, road, Region, Road, Role};

pub const NEAR_SPAWN: f64 = 1500.0;
pub const SEP: f64 = 1500.0;
pub const DIST: (f64, f64) = (2500.0, 12000.0);
pub const STEP: f64 = 24.0;
pub const TRACK_GAP: f64 = 2.0;
pub const CLEAR: f64 = 22.0;
pub const GRADE: f64 = 0.035;
pub const STATION_OFF: f64 = 45.0;
/// 東京型の街の真ん中から駅まで（m）
pub const TOKYO_STA: f64 = 360.0;
pub const ORDER: [&str; 4] = ["tokyo", "newyork", "industrial", "industrial"];

pub fn kind_r(kind: &str) -> f64 {
    match kind {
        "tokyo" => 1100.0,
        "newyork" => 1300.0,
        _ => 620.0,
    }
}

pub fn names(kind: &str) -> &'static [&'static str] {
    match kind {
        "tokyo" => &["東都", "新京", "大江市"],
        "newyork" => &["摩天楼市", "ハーバーシティ", "グランドアイル"],
        _ => &["臨海工業地帯", "北部コンビナート", "東部製鉄所", "南部工業団地"],
    }
}

/// 工場へ物が入って来る所
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Link {
    Quay,
    Rail,
    Road,
}

/// 工場（工業地帯の街区 1 つ）
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Plant {
    /// 敷地の番号（Town::lots）
    pub lot: usize,
    #[serde(deserialize_with = "crate::util::val::name")]
    pub kind: Name,
    pub link: Link,
    /// 門の前の通りから、国道（旧道）・港の道までの通りの番号。引き込み線の工場は門の前の通りだけ
    pub via: Vec<u32>,
    /// 物の入って来る所：岸・線路のそばの荷役場・国道の上の点
    pub end: streets::P2,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Site {
    pub id: String,
    #[serde(deserialize_with = "crate::util::val::name")]
    pub kind: Name,
    pub name: String,
    pub d: V3,
    pub f: M3,
    pub r: f64,
    /// 通り・街区・敷地
    pub town: Option<streets::Town>,
    pub plants: Vec<Plant>,
    /// 港の道の、岸の点
    pub dock: Option<streets::P2>,
    /// この場所の元になった集落
    pub origin: Option<Origin>,
}

impl Site {
    /// 向き yaw の建物の表の向き
    pub fn front(&self, yaw: f64) -> V3 {
        add(scl(self.f[0], yaw.sin()), scl(self.f[2], yaw.cos()))
    }
}

/// まとめた戸建て・町家の 1 軒。マス（streets::HOUSE_S）で、角の位置・大きさ・床の高さ・土台の底
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct House {
    pub x: i64,
    pub z: i64,
    pub nx: i64,
    pub nz: i64,
    pub y: i64,
    pub low: i64,
    /// 壁の高さ
    pub ny: i64,
    /// 表の向き（0：前・1：右・2：後ろ・3：左）
    pub face: u8,
    pub old: bool,
    pub seed: i64,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Building {
    pub id: String,
    pub site: String,
    pub x: f64,
    pub z: f64,
    pub w: f64,
    pub d: f64,
    pub h: f64,
    #[serde(deserialize_with = "crate::util::val::name")]
    pub style: Name,
    pub seed: i64,
    pub dir: V3,
    pub g: f64,
    /// 場所の座標での向き（rad。0 が +z を向く）
    pub yaw: f64,
    /// 様式 houses：まとめた家
    pub houses: Vec<House>,
    /// 建った年代（0：とても古い 〜 3：新しい）
    pub era: u8,
    /// 衰え 0..1（settlements::crumble）
    pub decay: f64,
    /// 様式 stone：碑の文
    pub text: String,
}

impl Building {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(site: &str, id: String, x: f64, z: f64, w: f64, d: f64, h: f64, style: &'static str, yaw: f64, seed: i64, era: u8) -> Building {
        Building { id: format!("mb-{site}-{id}"), site: site.into(), x, z, w, d, h, style, seed, dir: [0.0; 3], g: 0.0, yaw, houses: vec![], era, decay: 0.0, text: String::new() }
    }
}

/// 街（線路と道路で結ぶ。A-24）
#[derive(Clone, Debug)]
pub struct Town {
    pub id: String,
    pub name: String,
    pub x: V3,
    pub radius: f64,
    pub stype: String,
    pub f: Option<M3>,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Plan {
    pub sites: Vec<Site>,
    pub buildings: Vec<Building>,
    pub lines: Vec<transit::Line>,
    pub ports: Vec<transit::Port>,
    pub ferries: Vec<transit::Ferry>,
    pub access: Vec<transit::Access>,
    /// 街道（地域の計画。町が無ければ空）
    pub roads: Vec<Road>,
    /// 高速道路 (道の番号, 名前, 両端の場所の番号)
    pub highways: Vec<(usize, String, usize, usize)>,
    /// 駅の地下街
    pub malls: Vec<super::under::Mall>,
    /// 車両基地（X-100）
    pub yards: Vec<super::yard::Yard>,
}

/// 種（"|" でつないだ文字列の sha256 の先頭 8 バイト）からの乱数（plan.rng と同じ）
pub fn rng(keys: &[String]) -> Rng {
    crate::land::city::util::rng_of(&keys.join("|"))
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
        Seed { id: pl.id.clone(), seed: pl.seed, radius: crate::land::city::util::round_i(pl.radius) }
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
    crate::land::city::util::ground(pl, dirs)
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
pub fn probe(pl: &Planet, dirs: &[V3], rk: f64) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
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

/// 地域の計画の集落から選ぶ候補：(向き, 出現地点からの距離, 育った大きさ 0〜1, 鉱山が 9 km 以内か)
fn hamlet_cands(pl: &Planet, rg: &Region) -> Vec<(V3, f64, f64, bool)> {
    let rr = pl.radius;
    let top = rg.hamlets.iter().map(|h| h.size).fold(1e-9, f64::max);
    let mut out = vec![];
    for k in rg.ranked() {
        let h = &rg.hamlets[k];
        let mine = rg.hamlets.iter().any(|m| m.role == Role::Mine && angdist(m.d, h.d, rr) < 9000.0);
        let f = frame(h.d, None);
        let mut put = |x: f64, z: f64| {
            let d = along(h.d, &f, x, z, rr);
            let s = angdist(d, [0.0, 1.0, 0.0], rr);
            if s >= DIST.0 && s <= DIST.1 + 2000.0 {
                out.push((d, s, h.size / top, mine));
            }
        };
        put(0.0, 0.0);
        for a in np::linspace_open(0.0, 2.0 * std::f64::consts::PI, 8) {
            put(a.cos() * 450.0, a.sin() * 450.0);
        }
    }
    out
}

/// 場所 [{id, kind, name, d, F, R}]。avoid：[(向き, 半径 m)]（ほかの街など）。
/// region：地域の計画があれば、よく育った集落（東京）・湾のそばの町（ニューヨーク）・岸と鉱山に近い所（工業地帯）に作る。
/// 街（city）はこの場所を空けて町を作るので、そのときは avoid を見ない
pub fn choose_sites(pl: &Planet, seed: &Seed, avoid: &[(V3, f64)], region: Option<&Region>) -> Vec<Site> {
    let mut keys = vec!["mega-sites".to_string()];
    keys.extend(seed.keys());
    let mut r = rng(&keys);
    let spawn = [0.0, 1.0, 0.0];
    let fs = frame(spawn, None);
    let rr = pl.radius;
    let n = 420;
    let hc = region.map_or(vec![], |rg| hamlet_cands(pl, rg));
    let avoid = if region.is_some() { &[] } else { avoid };
    let u: Vec<f64> = (0..n).map(|_| r.uniform(0.0, 1.0)).collect();
    let mut dist: Vec<f64> = u.iter().map(|u| (u * (DIST.1 * DIST.1 - DIST.0 * DIST.0) + DIST.0 * DIST.0).sqrt()).collect();
    let angs: Vec<f64> = (0..n).map(|_| r.uniform(0.0, 2.0 * std::f64::consts::PI)).collect();
    let mut cand: Vec<V3> = (0..n)
        .map(|i| {
            let t = add(scl(fs[0], angs[i].cos()), scl(fs[2], angs[i].sin()));
            unit(add(scl(spawn, (dist[i] / rr).cos()), scl(t, (dist[i] / rr).sin())))
        })
        .collect();
    // 乱数の候補は、集落の候補に合う所が無いときに使う
    cand.extend(hc.iter().map(|x| x.0));
    dist.extend(hc.iter().map(|x| x.1));
    let n0 = n;
    let n = cand.len();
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
        let mut idx: Vec<usize> = (0..n).filter(|&i| ok[i]).collect();
        if idx.iter().any(|&i| i >= n0) {
            idx.retain(|&i| i >= n0);
        }
        let cs: Vec<V3> = idx.iter().map(|&i| cand[i]).collect();
        let co = if idx.is_empty() { vec![] } else { coast(pl, &cs, rk) };
        let mix = site_mix(kind, idx.iter().any(|&i| i >= n0), out.iter().all(|s| s.kind != "industrial"));
        let mut best: Option<(f64, usize)> = None;
        for (k, &i) in idx.iter().enumerate() {
            let (size, mine) = if i >= n0 { (hc[i - n0].2, hc[i - n0].3) } else { (0.0, false) };
            let city = out.iter().map(|s| angdist(cand[i], s.d, rr)).fold(20000.0, f64::min);
            // 場の並びは potential::Lot の順
            let score = blend(&[rel[i], wet[i], size, co[k], mine as u8 as f64, dist[i], city], &mix);
            if best.map_or(true, |b| score < b.0) {
                best = Some((score, i));
            }
        }
        let Some((_, i)) = best else { continue };
        let d = cand[i];
        let yaw = r.uniform(0.0, std::f64::consts::PI);
        let f0 = frame(d, None);
        let f = [add(scl(f0[0], yaw.cos()), scl(f0[2], yaw.sin())), f0[1], add(scl(f0[0], -yaw.sin()), scl(f0[2], yaw.cos()))];
        let f = if kind == "newyork" { along_land(pl, d, f) } else { f };
        let nm = names(kind);
        let k = used.entry(kind).or_insert(0);
        let name = nm[*k % nm.len()].to_string();
        *k += 1;
        out.push(Site { id: format!("m{}", out.len()), kind, name, d, f, r: rk, town: None, plants: vec![], dock: None, origin: None });
    }
    out
}

/// 細長い街の向き：いちばん多く陸に乗るように f を回す
fn along_land(pl: &Planet, d: V3, f: M3) -> M3 {
    let turn = |k: usize| {
        let (s, c) = (k as f64 * std::f64::consts::PI / 24.0).sin_cos();
        [add(scl(f[0], c), scl(f[2], s)), f[1], add(scl(f[0], -s), scl(f[2], c))]
    };
    let [lh, wh] = streets::NY_HALF;
    (0..24).map(turn).map(|f| {
        let q: Vec<V3> = (-10..=10).flat_map(|i| (-2..=2).map(move |j| (i as f64 / 10.0 * lh, j as f64 / 2.0 * wh))).map(|(x, z)| along(d, &f, x, z, pl.radius)).collect();
        let (g, w) = ground(pl, &q);
        ((0..q.len()).filter(|&i| w[i] > g[i]).count(), f)
    }).min_by_key(|x| x.0).unwrap().1
}

// ---------------------------------------------------------------------------
// 建物の並び
// ---------------------------------------------------------------------------

/// 旧道が地面の高さのホームを横切るなら、ホームの端の外で線路を渡るように、交わる所のまわりだけ線路に沿ってずらす。
/// halts：(駅の場所, 線路の向き)。道の両端は動かさない
fn dodge(p: Vec<streets::P2>, halts: &[(streets::P2, streets::P2)]) -> Vec<streets::P2> {
    let mut p = streets::resample(&p, road::STEP);
    for (q, t) in halts {
        let loc = |v: &streets::P2| { let d = [v[0] - q[0], v[1] - q[1]]; (d[0] * t[0] + d[1] * t[1], d[0] * t[1] - d[1] * t[0]) };
        // 線路をまたぐ所のうち、駅にいちばん近い点
        let hit = p.windows(2).enumerate().filter_map(|(i, w)| {
            let (a, b) = (loc(&w[0]), loc(&w[1]));
            let k = a.1 / (a.1 - b.1);
            (a.1 * b.1 <= 0.0 && a.1 != b.1).then_some((i, a.0 + (b.0 - a.0) * k))
        }).min_by(|a, b| a.1.abs().total_cmp(&b.1.abs()));
        let Some((i, a)) = hit.filter(|h| h.1.abs() < STATION_ZONE + 10.0) else { continue };
        let by = (STATION_ZONE + 14.0).copysign(a) - a;
        let fall = 30.0 + 2.5 * by.abs();
        let (n, before) = (p.len(), p.clone());
        for (k, v) in p.iter_mut().enumerate() {
            let x = (1.0 - ((k as f64 - i as f64).abs() * road::STEP - 25.0).max(0.0) / fall).clamp(0.0, 1.0);
            let end = (k.min(n - 1 - k) as f64 * road::STEP / 60.0).min(1.0);
            let w = by * x * x * (3.0 - 2.0 * x) * end;
            *v = [v[0] + t[0] * w, v[1] + t[1] * w];
        }
        for _ in 0..12 {
            let q = p.clone();
            for k in 1..n - 1 {
                p[k] = [(q[k - 1][0] + 2.0 * q[k][0] + q[k + 1][0]) / 4.0, (q[k - 1][1] + 2.0 * q[k][1] + q[k + 1][1]) / 4.0];
            }
        }
        p = streets::resample(&p, road::STEP);
        // 30 m の間に 80 度より曲がる（折り返す）なら、ずらさない
        let turn = |a: &streets::P2, b: &streets::P2, c: &streets::P2| {
            let (u, v) = ([b[0] - a[0], b[1] - a[1]], [c[0] - b[0], c[1] - b[1]]);
            (u[0] * v[0] + u[1] * v[1]) / (u[0].hypot(u[1]) * v[0].hypot(v[1])).max(1e-9)
        };
        if p.windows(7).any(|w| turn(&w[0], &w[3], &w[6]) < 80f64.to_radians().cos()) {
            p = before;
        }
    }
    p
}

/// 街道と駅から、通り・街区・敷地を作り（region::streets）、敷地ごとに建物を置く。
/// 街の中の街道は、橋の付いた道として roads にも足す
#[allow(clippy::too_many_arguments)]
fn city(pl: &Planet, seed: &Seed, site: &mut Site, old: &[&road::Inner], lines: &[transit::Line], out: &mut Vec<Building>,
        roads: &mut Vec<Road>) {
    let rr = pl.radius;
    let kind = match site.kind {
        "tokyo" => Kind::Tokyo,
        "newyork" => Kind::NewYork,
        _ => Kind::Works,
    };
    let mut keys = vec!["mega-layout".to_string()];
    keys.extend(seed.keys());
    keys.push(site.id.clone());
    let mut r = rng(&keys);
    let (sd, sf) = (site.d, site.f);
    // 向き → 場所の座標（along の逆）
    let flat = |q: V3| -> streets::P2 { let k = rr / dot(q, sd).max(1e-6); [k * dot(q, sf[0]), k * dot(q, sf[2])] };
    // 駅
    let (mut stations, mut all_sta): (Vec<streets::P2>, Vec<streets::P2>) = (vec![], vec![]);
    for ln in lines {
        for st in ln.stations.iter().filter(|s| s.node == site.id && !s.alias) {
            let c = np::cumlen(&ln.p);
            let q = ln.p[(0..c.len()).min_by(|a, b| (c[*a] - st.s).abs().total_cmp(&(c[*b] - st.s).abs())).unwrap_or(0)];
            let q = flat(unit(q));
            if all_sta.iter().all(|s| streets::dist(*s, q) > 200.0) && q[0].hypot(q[1]) < 0.95 * site.r {
                all_sta.push(q);
            }
            let l = q[0].hypot(q[1]);
            if l > 0.2 * site.r && l < 0.9 * site.r && stations.iter().all(|s| streets::dist(*s, q) > 200.0) {
                stations.push(q);
            }
        }
    }
    let relief = streets::Relief::new(site.r + 20.0, |p| {
        let d: Vec<V3> = p.iter().map(|q| along(sd, &sf, q[0], q[1], rr)).collect();
        let (g, w) = ground(pl, &d);
        (0..d.len()).map(|i| (g[i] - rr, w[i] > g[i] + 0.2)).collect()
    });
    // 街の中の線路
    let rail: Vec<Vec<streets::P2>> = lines.iter().flat_map(|l| {
        let mut runs: Vec<Vec<streets::P2>> = vec![vec![]];
        for (k, p) in l.p.iter().enumerate() {
            let kind = l.kinds.get(k).copied().unwrap_or(transit::GROUND);
            if angdist(sd, unit(*p), rr) < site.r + 60.0 && kind != transit::TUNNEL {
                runs.last_mut().unwrap().push(flat(unit(*p)));
            } else if !runs.last().unwrap().is_empty() {
                runs.push(vec![]);
            }
        }
        runs
    }).filter(|p| p.len() > 1).collect();
    // 地面の高さの駅
    let halts: Vec<(streets::P2, streets::P2)> = lines.iter().flat_map(|l| {
        let c = np::cumlen(&l.p);
        l.stations.iter().filter_map(|st| {
            let i = np::ss_right(&c, st.s).clamp(1, c.len() - 1) - 1;
            if angdist(sd, unit(l.p[i]), rr) > site.r || [transit::VIADUCT, transit::TUNNEL, transit::BRIDGE].contains(&l.kinds[i]) {
                return None;
            }
            let (a, b) = (flat(unit(l.p[i])), flat(unit(l.p[i + 1])));
            let k = streets::dist(a, b).max(1e-9);
            let f = (st.s - c[i]) / (c[i + 1] - c[i]).max(1e-9);
            Some(([a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f], [(b[0] - a[0]) / k, (b[1] - a[1]) / k]))
        }).collect::<Vec<_>>()
    }).collect();
    // 城壁・衰えの有無。いちばん大きい街は、縁の区画が廃れるだけで、街ごとは衰えない
    let mut fate = rng(&[vec!["mega-fate".to_string()], seed.keys(), vec![site.id.clone()]].concat());
    let inp = streets::Input { kind, rails: if kind == Kind::Works { rail.clone() } else { vec![] }, r: site.r, old: old.iter().map(|x| dodge(x.d.iter().map(|q| flat(*q)).collect(), &halts)).collect(), stations, relief,
        walled: kind == Kind::Tokyo && fate.random() < 0.5, faded: fate.random() < match kind { Kind::Works => 0.4, Kind::NewYork => 0.2, _ => 0.0 } };
    let mut town = streets::build(&inp, &mut r);
    let mut land = Land::new(kind, &town, &all_sta, rail.iter().flatten().copied().collect());
    // 街の中の街道
    let rails = Rails::new(lines, rr);
    let flow = old.iter().map(|x| x.flow).fold(0.0, f64::max);
    for (k, s) in town.streets.iter().filter(|s| s.rank == streets::OLD).enumerate() {
        let mut d: Vec<V3> = streets::resample(&s.p, road::STEP).iter().map(|q| along(sd, &sf, q[0], q[1], rr)).collect();
        if kind == Kind::NewYork {
            // 海に突き出た街：両端の、水に入った所は道にしない
            let (g, w) = ground(pl, &d);
            let dry = |i: &usize| w[*i] <= g[*i];
            if let (Some(i), Some(j)) = ((0..d.len()).find(dry), (0..d.len()).rev().find(dry)) {
                d = d[i..=j].to_vec();
            }
        }
        roads.push(road::finish(pl, &rails, format!("C{}-{k}", site.id), d, streets::HALF[streets::OLD as usize], flow));
    }
    // ニューヨーク型：街の外から来る街道を、いちばん近い通りにつなぐ
    if kind == Kind::NewYork {
        let ends: Vec<streets::P2> = roads.iter().filter(|x| x.id.starts_with('R')).flat_map(|x| [x.d[0], x.d[x.d.len() - 1]]).filter(|q| angdist(*q, sd, rr) < site.r + 300.0).map(flat).collect();
        for (k, q) in ends.into_iter().enumerate() {
            let to = town.streets.iter().map(|s| streets::nearest(q, &s.p)).min_by(|a, b| streets::dist(*a, q).total_cmp(&streets::dist(*b, q))).unwrap();
            let l = streets::dist(to, q);
            let path = streets::resample(&[q, to], road::STEP);
            // 海を渡る所はつながない
            if l > 6.0 && l < 420.0 && !path.iter().any(|q| town.relief.wet(*q)) {
                let d = path.iter().map(|q| along(sd, &sf, q[0], q[1], rr)).collect();
                roads.push(road::finish(pl, &rails, format!("C{}-x{k}", site.id), d, streets::HALF[streets::OLD as usize], flow));
            }
        }
    }
    // 線路の点ごとの (場所, 線路の真ん中から建物の壁まで空ける m)：駅のそばは広く、切り通しは掘った斜面の分も
    let mut lp: Vec<(streets::P2, f64)> = vec![];
    for l in lines {
        let c = np::cumlen(&l.p);
        for (k, p) in l.p.iter().enumerate().filter(|(_, p)| angdist(sd, unit(**p), rr) < site.r + 100.0) {
            let sta = l.stations.iter().any(|s| (s.s - c[k]).abs() < 110.0);
            let cut = (l.ground[k] - np::norm(*p)).clamp(0.0, 14.0);
            lp.push((flat(unit(*p)), if sta { 30.0 } else { 13.0 + cut }));
        }
    }
    let by_rail = |x: f64, z: f64, w: f64, d: f64, yaw: f64| -> bool {
        // 線路の点は STEP おきなので、間の点の分だけ広く取る
        let (sn, cs) = yaw.sin_cos();
        lp.iter().any(|(q, m)| {
            let (dx, dz) = (q[0] - x, q[1] - z);
            let (u, v) = (dx * cs - dz * sn, dx * sn + dz * cs);
            let wall = (u.abs() - w / 2.0).max(0.0).hypot((v.abs() - d / 2.0).max(0.0));
            wall < m.hypot(STEP / 2.0) || dx.hypot(dz) < CLEAR + STEP / 2.0
        })
    };
    let corners = |x: f64, z: f64, w: f64, d: f64, yaw: f64| -> Vec<V3> {
        let (s, c) = yaw.sin_cos();
        let mut v = vec![along(sd, &sf, x, z, rr)];
        for (a, b) in [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)] {
            v.push(along(sd, &sf, x + c * a * w + s * b * d, z - s * a * w + c * b * d, rr));
        }
        v
    };
    let feet: Vec<(usize, (f64, f64, f64, f64))> = town.lots.iter().enumerate().filter(|x| x.1.zone != Zone::Works).filter_map(|(i, l)| l.foot.map(|f| (i, f))).collect();
    let pts: Vec<V3> = feet.iter().flat_map(|(i, f)| corners(f.0, f.1, f.2, f.3, town.lots[*i].yaw)).collect();
    let (g, w) = ground(pl, &pts);
    // 格子ごとの (軒の番号, 種, 格子の中の場所)
    let mut rows: std::collections::BTreeMap<usize, Vec<(usize, i64, f64, f64)>> = Default::default();
    let mut id = 0;
    for (k, (i, f)) in feet.iter().enumerate() {
        let l = &town.lots[*i].clone();
        let (gs, ws) = (&g[k * 5..k * 5 + 5], &w[k * 5..k * 5 + 5]);
        let sdn = r.integers(0, 1 << 30);
        let (a, b, c) = (r.random(), r.random(), r.random());
        // 水の中・川べり・急な坂・線路のそばは空き地
        let fall = gs.iter().cloned().fold(f64::MIN, f64::max) - gs.iter().cloned().fold(f64::MAX, f64::min);
        if (0..5).any(|q| ws[q] > gs[q] + 0.1) || fall > 0.35 * f.2.hypot(f.3) {
            continue;
        }
        if by_rail(f.0, f.1, f.2, f.3, l.yaw) {
            continue;
        }
        // 残された寺社・史跡
        if l.life.hold >= 0.9 && f.2 >= 7.0 && f.3 >= 8.0 {
            let (w, d) = ((f.2.min(15.0) as i64 - 1) / 2 * 2 + 1, (f.3.min(17.0) as i64 - 1) / 2 * 2 + 1);
            out.push(Building::new(&site.id, id.to_string(), f.0, f.1, w as f64, d as f64, 8.0, "shrine", l.yaw, sdn, 0));
            town.lots[*i].usage = Use::Shrine;
            id += 1;
            continue;
        }
        let ruin = l.life.state == State::Ruin;
        if ruin && a < 0.35 {
            town.lots[*i].usage = Use::Ruin; // 取り壊された跡
            continue;
        }
        // 街の外れの安い土地には、畑が残る
        if l.zone == Zone::House && kind == Kind::Tokyo && a < 0.22 && land.price(&town, [f.0, f.1], town.streets[l.street as usize].rank) < 0.42 {
            town.lots[*i].usage = Use::Field;
            continue;
        }
        if let Some(gr) = l.grid {
            let (o, yaw) = town.grids[gr];
            let (dx, dz) = (f.0 - o[0], f.1 - o[1]);
            let (u, v) = (dx * yaw.cos() - dz * yaw.sin(), dx * yaw.sin() + dz * yaw.cos());
            rows.entry(gr).or_default().push((k, sdn, u, v));
            town.lots[*i].usage = if ruin { Use::Ruin } else { Use::Home };
            continue;
        }
        let sp = land.pick(&town, l, *f, [a, b, c, r.random()]);
        let (mut x, mut z, mut w, mut d) = (f.0, f.1, f.2, f.3);
        let mut style = sp.usage.style();
        let (sn, cs) = l.yaw.sin_cos();
        // 表から v m 下げる
        let mut back = |v: f64| {
            x -= sn * v;
            z -= cs * v;
        };
        match sp.usage {
            Use::Tower => {
                w = w.min(44.0);
                d = d.min(44.0);
                if kind == Kind::NewYork && sp.era <= 1 {
                    style = "deco";
                }
            }
            // 手前は駐車場
            Use::Store => {
                let e = (0.52 * d).max(12.0);
                back((d - e) / 2.0 - 0.5);
                d = e;
            }
            Use::Gas => {
                w = w.min(18.0);
                d = d.min(15.0);
            }
            Use::Slab => {
                let e = d.min(13.0);
                back((d - e) / 2.0 - 0.5);
                d = e;
            }
            Use::Workshop => {
                w = w.min(26.0);
                d = d.min(22.0);
            }
            _ => {}
        }
        // マスにちょうど合う大きさに（奇数なら真ん中もずれない）
        let s = super::build::cell_size(style, sp.h);
        let fit = |x: f64| (((x / s + 1e-6).floor() as i64 - 1) / 2 * 2 + 1).max(3) as f64 * s;
        let (w, d) = (fit(w), fit(d));
        // 大きさが決まってから、道幅の決まりをもう一度
        let top = if sp.usage == Use::Tower { sp.h } else { sp.h.min(land.limit(&town, l, (x, z, w, d))) };
        let h = (top / s + 1e-6).floor().max(3.0) * s;
        // 建て替わった敷地は新しく、昔のままの敷地は古い
        let era = match l.life.state {
            State::Rebuilt => sp.era.max(2),
            State::Grown => sp.era.max(1 + (l.life.at as u8 >= 8) as u8),
            _ => sp.era,
        };
        let mut x_ = Building::new(&site.id, id.to_string(), x, z, w, d, h, style, l.yaw, sdn, era);
        if ruin {
            x_.decay = 0.75 + 0.25 * b;
        }
        out.push(x_);
        town.lots[*i].usage = if ruin && sp.usage != Use::Tower { Use::Ruin } else { sp.usage };
        id += 1;
    }
    // 戸建て・町家：同じ格子の近い物を 1 つに
    let mut sets: Vec<(usize, Vec<(usize, i64, f64, f64)>)> = vec![];
    for (gr, v) in rows {
        // 大きな街区は、同じ幅の四角に区切る
        let part = |f: fn(&(usize, i64, f64, f64)) -> f64| -> (f64, f64, i64) {
            let (a, b) = v.iter().map(f).fold((f64::MAX, f64::MIN), |m, x| (m.0.min(x), m.1.max(x)));
            let n = ((b - a) / HOUSES).ceil().max(1.0);
            (a, ((b - a) / n).max(1.0), n as i64 - 1)
        };
        let (pu, pv) = (part(|x| x.2), part(|x| x.3));
        let mut m: std::collections::BTreeMap<(i64, i64, bool), Vec<(usize, i64, f64, f64)>> = Default::default();
        for x in &v {
            let at = |p: (f64, f64, i64), y: f64| (((y - p.0) / p.1) as i64).min(p.2);
            m.entry((at(pu, x.2), at(pv, x.3), town.lots[feet[x.0].0].usage == Use::Ruin)).or_default().push(*x);
        }
        sets.extend(m.into_values().map(|x| (gr, x)));
    }
    for (n, (gr, v)) in sets.into_iter().enumerate() {
        let (o, yaw) = town.grids[gr];
        let s = streets::HOUSE_S;
        // 真ん中を、格子の目に合わせる
        let mid = |f: fn(&(usize, i64, f64, f64)) -> f64| (v.iter().map(f).sum::<f64>() / v.len() as f64 / s).round() * s;
        let (ou, ov) = (mid(|x| x.2), mid(|x| x.3));
        let (x, z) = (o[0] + yaw.cos() * ou + yaw.sin() * ov, o[1] - yaw.sin() * ou + yaw.cos() * ov);
        let up = along(sd, &sf, x, z, rr);
        let g0 = ground1(pl, up).0;
        let mut houses = vec![];
        let v0 = v[0].0;
        for (k, sdn, ..) in v {
            let (i, f) = &feet[k];
            let l = &town.lots[*i];
            let (dx, dz) = (f.0 - x, f.1 - z);
            let (u, v) = (dx * yaw.cos() - dz * yaw.sin(), dx * yaw.sin() + dz * yaw.cos());
            let face = ((l.yaw - yaw) / std::f64::consts::FRAC_PI_2).round().rem_euclid(4.0) as u8;
            let (w, d) = if face % 2 == 0 { (f.2, f.3) } else { (f.3, f.2) };
            // まとめた物の足もとの平らな面からの高さ
            let h: Vec<f64> = (0..5).map(|q| dot(scl(pts[k * 5 + q], g[k * 5 + q]), up) - g0).collect();
            let core = l.zone == Zone::Core;
            houses.push(House { x: ((u - w / 2.0) / s).round() as i64, z: ((v - d / 2.0) / s).round() as i64, nx: (w / s).round() as i64, nz: (d / s).round() as i64,
                                y: (h.iter().cloned().fold(f64::MIN, f64::max) / s).round() as i64, low: (h.iter().cloned().fold(f64::MAX, f64::min) / s).floor() as i64,
                                ny: if core && sdn % 5 == 0 { 6 } else if sdn % 7 == 1 { 2 } else { 4 }, face, old: core, seed: sdn });
        }
        let mut b = Building::new(&site.id, format!("h{n}"), x, z, HOUSES, HOUSES, 9.0, "houses", yaw, houses[0].seed, if houses[0].old { 0 } else { 2 });
        b.houses = houses;
        if town.lots[feet[v0].0].usage == Use::Ruin {
            b.decay = 0.85;
        }
        out.push(b);
    }
    // 城壁：輪の通りの外側に沿って。通り（門）・線路・水の所は空ける
    if let Some(wl) = &town.wall {
        let ring = streets::resample(&wl.ring, 11.0);
        // 壁 1 枚：(真ん中, 向き, 櫓か, 地面の高さ)。続く番号なら隣どうし
        let mut wall: Vec<(usize, streets::P2, f64, bool, f64)> = vec![];
        for (n, w) in ring.windows(2).enumerate() {
            let l = streets::dist(w[0], w[1]).max(1e-6);
            let (dx, dz) = ((w[1][0] - w[0][0]) / l, (w[1][1] - w[0][1]) / l);
            let m = [(w[0][0] + w[1][0]) / 2.0, (w[0][1] + w[1][1]) / 2.0];
            let s = if m[0] * dz - m[1] * dx > 0.0 { 1.0 } else { -1.0 };
            let (nx, nz) = (s * dz, -s * dx); // 外向き
            let c = [m[0] + nx * streets::WALL_AT, m[1] + nz * streets::WALL_AT];
            let yaw = nx.atan2(nz);
            // 大通り・旧道が壁を抜ける所（門）。細い通りは壁で行き止まりにする
            let gap = town.streets.iter().any(|st| st.rank <= streets::AVENUE && streets::line_dist(c, &st.p) < streets::HALF[st.rank as usize] + 7.0);
            let near = wl.gates.iter().map(|g| streets::dist(*g, c)).fold(f64::INFINITY, f64::min);
            let q = corners(c[0], c[1], 13.0, 4.0, yaw);
            let (g, w) = ground(pl, &q);
            if gap || by_rail(c[0], c[1], 13.0, 4.0, yaw) || (0..q.len()).any(|k| w[k] > g[k] + 0.1) {
                continue;
            }
            let tower = near < 24.0;
            wall.push((n, c, yaw, tower, g.iter().sum::<f64>() / g.len() as f64));
        }
        // 置く物の数を減らすため、平らで、ほぼまっすぐな所は 2 枚を 1 つにまとめる
        let (mut i, mut n) = (0, 0);
        while i < wall.len() {
            let (k, c, yaw, tower, h) = wall[i];
            let two = wall.get(i + 1).filter(|b| {
                let t = (b.2 - yaw + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
                b.0 == k + 1 && !tower && !b.3 && t.abs() < 0.12 && (b.4 - h).abs() < 1.0
            });
            let (c, w, yaw) = match two {
                Some(b) => {
                    let (dx, dz) = (b.1[0] - c[0], b.1[1] - c[1]);
                    // 2 枚の真ん中を結ぶ線に沿わせ、外向きはそのまま
                    let a = (-dz).atan2(dx);
                    let a = if (a - yaw).cos() < 0.0 { a + std::f64::consts::PI } else { a };
                    ([(c[0] + b.1[0]) / 2.0, (c[1] + b.1[1]) / 2.0], 22.0, a)
                }
                None => (c, 11.0, yaw),
            };
            i += 1 + two.is_some() as usize;
            out.push(Building::new(&site.id, format!("w{n}"), c[0], c[1], w, if tower { 5.0 } else { 3.0 }, if tower { 13.0 } else { 9.0 }, "wall", yaw, n, 0));
            n += 1;
        }
    }
    let me = Yard { pl, site: site.clone(), town: &town, by_rail: &by_rail };
    let dock = harbor(&me, &mut r, &rails, out, roads);
    if kind == Kind::Works {
        site.plants = plants(&me, &mut r, dock, &rail, out);
        let used: Vec<usize> = site.plants.iter().map(|p| p.lot).collect();
        for (k, l) in town.lots.iter_mut().enumerate().filter(|x| x.1.zone == Zone::Works) {
            l.usage = if used.contains(&k) { Use::Plant } else { Use::Vacant };
        }
    }
    site.dock = dock;
    site.town = Some(town);
}

/// 戸建て・町家をまとめる四角の大きさ（m。1 軒の真ん中どうし）
pub const HOUSES: f64 = 56.0;

/// 港と工場を置くときに使う物
struct Yard<'a> {
    pl: &'a Planet,
    site: Site,
    town: &'a streets::Town,
    by_rail: &'a dyn Fn(f64, f64, f64, f64, f64) -> bool,
}

impl Yard<'_> {
    fn dir(&self, q: streets::P2) -> V3 {
        along(self.site.d, &self.site.f, q[0], q[1], self.pl.radius)
    }
    /// 点ごとの水の深さ（m。陸は負）
    fn depth(&self, q: &[streets::P2]) -> Vec<f64> {
        let d: Vec<V3> = q.iter().map(|q| self.dir(*q)).collect();
        let (g, w) = ground(self.pl, &d);
        (0..d.len()).map(|i| w[i] - g[i]).collect()
    }
    /// 四角の中に置けるか：水の中・急な坂・線路のそば・ほかの建物の上でない
    fn free(&self, b: &Building, out: &[Building]) -> bool {
        let (sn, cs) = b.yaw.sin_cos();
        let q: Vec<streets::P2> = [(0.0, 0.0), (-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)].iter()
            .map(|(u, v)| [b.x + cs * u * b.w + sn * v * b.d, b.z - sn * u * b.w + cs * v * b.d]).collect();
        let d: Vec<V3> = q.iter().map(|q| self.dir(*q)).collect();
        let (g, w) = ground(self.pl, &d);
        let fall = g.iter().cloned().fold(f64::MIN, f64::max) - g.iter().cloned().fold(f64::MAX, f64::min);
        (0..5).all(|i| w[i] <= g[i] + 0.1) && fall < (0.25 * b.w.hypot(b.d)).min(14.0) && !(self.by_rail)(b.x, b.z, b.w, b.d, b.yaw)
            && out.iter().filter(|o| o.site == b.site).all(|o| !overlap(b, o, 1.0))
    }
}

/// 2 つの建物の足もとが m m より近いか（向きの違う四角どうし）
pub fn overlap(a: &Building, b: &Building, m: f64) -> bool {
    let (dx, dz) = (b.x - a.x, b.z - a.z);
    if dx.hypot(dz) > 0.5 * (a.w.hypot(a.d) + b.w.hypot(b.d)) + m {
        return false;
    }
    let ax = |o: &Building| { let (s, c) = o.yaw.sin_cos(); [([c, -s], o.w / 2.0), ([s, c], o.d / 2.0)] };
    let (p, q) = (ax(a), ax(b));
    p.iter().chain(&q).all(|(n, _)| {
        let r = |v: &[([f64; 2], f64); 2]| v.iter().map(|(e, h)| h * (e[0] * n[0] + e[1] * n[1]).abs()).sum::<f64>();
        (dx * n[0] + dz * n[1]).abs() < r(&p) + r(&q) + m
    })
}

/// 港：街の縁の通りから岸までの港の道・岸壁・裏の倉庫。古い岸壁は街の側、クレーンのある埠頭は外の側。岸が遠ければ作らない
fn harbor(me: &Yard, r: &mut Rng, rails: &Rails, out: &mut Vec<Building>, roads: &mut Vec<Road>) -> Option<streets::P2> {
    let (site, town) = (&me.site, me.town);
    let id = site.id.clone();
    const N: usize = 48;
    let (r0, step) = (0.55 * site.r, 12.0);
    let m = ((site.r + 700.0 - r0) / step) as usize;
    let at = |k: usize, s: f64| { let a = k as f64 * std::f64::consts::TAU / N as f64; [a.cos() * s, a.sin() * s] };
    let pts: Vec<streets::P2> = (0..N).flat_map(|k| (0..m).map(move |i| (k, i))).map(|(k, i)| at(k, r0 + i as f64 * step)).collect();
    let dep = me.depth(&pts);
    // 向きごとに、先が 100 m 以上ずっと水で、深くなる岸
    let mut best: Option<(f64, streets::P2, streets::P2)> = None;
    for k in 0..N {
        let h = &dep[k * m..(k + 1) * m];
        let Some(i) = (1..m.saturating_sub(9)).find(|&i| h[i - 1] <= 0.0 && h[i..i + 9].iter().all(|x| *x > 0.3) && h[i + 3..i + 9].iter().any(|x| *x > 2.0)) else { continue };
        let q = at(k, r0 + (i as f64 - 0.5) * step);
        let near = town.streets.iter().map(|s| streets::nearest(q, &s.p)).min_by(|a, b| streets::dist(*a, q).total_cmp(&streets::dist(*b, q)))?;
        let l = streets::dist(near, q);
        // 名所（石柱の林など）の中には作らない。柱が岸壁を貫く
        let ring: Vec<V3> = (0..17).map(|j| { let (a, s) = (j as f64 * std::f64::consts::TAU / 8.0, if j == 16 { 0.0 } else if j < 8 { 60.0 } else { 130.0 }); me.dir([q[0] + a.cos() * s, q[1] + a.sin() * s]) }).collect();
        if me.depth(&[near])[0] > 0.0 || transit::landmark_mask(me.pl, &ring).iter().any(|x| *x) {
            continue;
        }
        if best.map_or(true, |b| l < b.0) {
            best = Some((l, q, near));
        }
    }
    let (l, mut q, near) = best.filter(|b| b.0 < 760.0)?;
    // 沖の向き：まわりの水のある方の平均
    let ring: Vec<streets::P2> = (0..32).map(|k| { let a = k as f64 * std::f64::consts::TAU / 32.0; [q[0] + 70.0 * a.cos(), q[1] + 70.0 * a.sin()] }).collect();
    let wet = me.depth(&ring);
    let mut n = (0..32).filter(|&k| wet[k] > 0.2).fold([0.0, 0.0], |s, k| [s[0] + ring[k][0] - q[0], s[1] + ring[k][1] - q[1]]);
    let nl = n[0].hypot(n[1]);
    if nl < 1.0 {
        return None;
    }
    n = [n[0] / nl, n[1] / nl];
    // 岸の線をちょうど
    let line: Vec<streets::P2> = (-20..=20).map(|k| [q[0] + n[0] * k as f64, q[1] + n[1] * k as f64]).collect();
    if let Some(k) = me.depth(&line).iter().position(|x| *x > 0.0) {
        // 水ぎわの 2 m 手前（道の先が水に入らない）
        q = line[k.saturating_sub(2)];
    }
    let t = [n[1], -n[0]];
    let yaw = n[0].atan2(n[1]);
    let (qw, qd) = super::forms::QUAY;
    let mut docks: Vec<Building> = vec![];
    let span = if site.kind == "industrial" { 3 } else { 2 };
    let old = if r.random() < 0.5 { -1 } else { 1 };
    for j in -span..=span {
        let c = |v: f64, u: f64| [q[0] + t[0] * (j as f64 * (qw + 1.0) + u) + n[0] * v, q[1] + t[1] * (j as f64 * (qw + 1.0) + u) + n[1] * v];
        let d = me.depth(&[c(qd - 4.0, 0.0), c(qd - 4.0, -qw / 2.0), c(qd - 4.0, qw / 2.0), c(qd / 2.0, 0.0)]);
        if d.iter().any(|x| *x < 0.3 || *x > 34.0) {
            continue;
        }
        let p = c(qd / 2.0 - 4.0, 0.0);
        let era = if site.kind != "industrial" && j * old > 0 { 0 } else { 2 };
        docks.push(Building::new(&id, format!("q{}", j + span), p[0], p[1], qw, qd, 2.0, "quay", yaw, 2 * r.integers(0, 1 << 20) + (j & 1), era));
    }
    if docks.is_empty() {
        return None;
    }
    if l > 8.0 {
        let path = streets::resample(&[near, q], road::STEP);
        // 道の上の建物をやめる
        out.retain(|b| b.site != id || streets::line_dist([b.x, b.z], &path) > 0.5 * b.w.min(b.d) + 7.0 + if b.houses.is_empty() { 0.0 } else { 6.0 });
        let d = path.iter().map(|q| me.dir(*q)).collect();
        roads.push(road::finish(me.pl, rails, format!("C{id}-dock"), d, streets::HALF[streets::STREET as usize], 0.0));
    }
    // 裏の倉庫：古い岸壁の後ろはれんが
    let path = [near, q];
    for j in -span..=span {
        for row in 0..2 {
            let (w, d) = (r.uniform(26.0, 36.0), r.uniform(14.0, 20.0));
            let (u, v) = (j as f64 * (qw + 1.0) + if j == 0 { 26.0 } else { 0.0 }, -22.0 - row as f64 * 30.0);
            let p = [q[0] + t[0] * u + n[0] * v, q[1] + t[1] * u + n[1] * v];
            let era = if site.kind != "industrial" && j * old > 0 { 0 } else { 2 };
            let b = Building::new(&id, format!("w{}", (j + span) * 2 + row), p[0], p[1], odd(w), odd(d), if era == 0 { 8.0 } else { 10.0 }, "warehouse", yaw, r.integers(0, 1 << 30), era);
            let road = streets::line_dist(p, &path) > 6.0 + 0.5 * w.hypot(d) && town.streets.iter().all(|s| streets::line_dist(p, &s.p) > 9.0 + 0.5 * w.hypot(d))
                && roads.iter().filter(|x| x.id.starts_with('R')).all(|x| x.d.iter().all(|e| angdist(*e, me.dir(p), me.pl.radius) > 14.0 + 0.5 * w));
            if road && me.free(&b, out) {
                out.push(b);
            }
        }
    }
    out.extend(docks);
    Some(q)
}

/// 2 m のマスの奇数個にそろえた長さ
fn odd(x: f64) -> f64 {
    ((((x / 2.0).floor() as i64 - 1) / 2 * 2 + 1).max(3) * 2) as f64
}

/// 工場：街区ごとに、物の流れの順（原料 → 主工場 → 倉庫 → 正門）に奥から表へ並べる
fn plants(me: &Yard, r: &mut Rng, dock: Option<streets::P2>, rail: &[Vec<streets::P2>], out: &mut Vec<Building>) -> Vec<Plant> {
    let town = me.town;
    let id = me.site.id.clone();
    // 国道（旧道）までと、港の道までの通り
    let road = town.ways(|k| town.streets[k].rank == streets::OLD);
    let pier = dock.map(|q| (0..town.streets.len()).min_by(|a, b| streets::line_dist(q, &town.streets[*a].p).total_cmp(&streets::line_dist(q, &town.streets[*b].p))).unwrap());
    let sea = pier.map(|p| town.ways(|k| k == p));
    let mut made = vec![];
    let mut nb = 0;
    for (k, l) in town.lots.iter().enumerate().filter(|x| x.1.zone == Zone::Works) {
        let Some(f) = l.foot else { continue };
        let (sn, cs) = l.yaw.sin_cos();
        let at = |u: f64, v: f64| [f.0 + cs * u + sn * v, f.1 - sn * u + cs * v];
        let c = l.poly.center();
        // 線路ぎわなら引き込み線の荷役場
        let mut link = Link::Road;
        let mut end = c;
        let mut via = road[l.street as usize].clone();
        let side = (0..l.poly.n()).filter(|&i| l.poly.e[i] == streets::NONE).map(|i| l.poly.edge(i))
            .filter(|(a, b)| { let m = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]; rail.iter().any(|x| streets::line_dist(m, x) < streets::RAIL_SIDE + 3.0) })
            .flat_map(|(a, b)| { let n = (streets::dist(a, b) / 12.0).ceil() as usize; (0..=n).map(move |i| { let t = i as f64 / n.max(1) as f64; [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t] }) })
            .collect::<Vec<streets::P2>>();
        let mut side = side;
        side.sort_by(|a, b| streets::dist(*a, c).total_cmp(&streets::dist(*b, c)));
        for q in side {
            let (p, d) = rail.iter().flat_map(|x| x.windows(2)).map(|w| (streets::nearest(q, w), [w[1][0] - w[0][0], w[1][1] - w[0][1]]))
                .min_by(|a, b| streets::dist(a.0, q).total_cmp(&streets::dist(b.0, q))).unwrap();
            let n = [q[0] - p[0], q[1] - p[1]];
            let e = n[0].hypot(n[1]).max(1e-6);
            let m = [p[0] + n[0] / e * 23.5, p[1] + n[1] / e * 23.5];
            let b = Building::new(&id, format!("s{nb}"), m[0], m[1], 9.0, 41.0, 8.0, "siding", d[0].atan2(d[1]), r.integers(0, 1 << 30), 1);
            // 端まで敷地の中で、通りにかからない所
            let (bs, bc) = b.yaw.sin_cos();
            let within = [-1.0, -0.5, 0.0, 0.5, 1.0].iter().flat_map(|v| [-1.0, 1.0].map(|u| [m[0] + bc * u * 5.0 + bs * v * 21.0, m[1] - bs * u * 5.0 + bc * v * 21.0])).all(|g| {
                l.poly.contains(g) && town.streets.iter().all(|s| streets::line_dist(g, &s.p) > width(s.rank) / 2.0)
            });
            if within && siding_ok(me, &b, out) {
                (link, end) = (Link::Rail, m);
                via = Some(vec![l.street]);
                out.push(b);
                nb += 1;
                break;
            }
        }
        if let (Link::Road, Some(q), Some(v)) = (link, dock, sea.as_ref().and_then(|s| s[l.street as usize].clone())) {
            // 港の側の工場は船で
            if c[0] * q[0] + c[1] * q[1] > 0.1 * c[0].hypot(c[1]) * q[0].hypot(q[1]) {
                (link, end, via) = (Link::Quay, q, Some(v));
            }
        }
        let Some(via) = via else { continue };
        if link == Link::Road {
            let s = &town.streets[*via.last().unwrap() as usize].p;
            end = streets::nearest(c, s);
        }
        let kind = match link {
            Link::Quay => "combinat",
            Link::Rail if f.2 > 60.0 && f.3 > 60.0 => "steel",
            _ => "estate",
        };
        // 奥から表への列：(奥行き, 残す順, 列の種類)
        let mut rows: Vec<(f64, u8, u8)> = match kind {
            "combinat" => vec![(26.0, 2, 0), (4.0, 4, 1), (30.0, 0, 2), (18.0, 3, 3), (12.0, 1, 4)],
            "steel" => vec![(16.0, 2, 5), (18.0, 3, 6), (28.0, 0, 2), (18.0, 4, 3), (12.0, 1, 4)],
            _ => vec![(26.0, 0, 2), (20.0, 2, 2), (18.0, 3, 3), (12.0, 1, 4)],
        };
        const LANE: f64 = 6.0;
        let need = |v: &[(f64, u8, u8)]| v.iter().map(|x| x.0 + LANE).sum::<f64>() - LANE;
        while rows.len() > 1 && need(&rows) > f.3 {
            let k = (0..rows.len()).max_by_key(|&k| rows[k].1).unwrap();
            rows.remove(k);
        }
        // 余った奥行きは主工場と原料置き場に
        let spare = (f.3 - need(&rows)).clamp(-14.0, 30.0) / rows.iter().filter(|x| x.2 == 2).count() as f64;
        let mut v = -f.3 / 2.0;
        let mut mine: Vec<Building> = vec![];
        let era = if r.random() < 0.4 { 1 } else { 2 };
        let put = |r: &mut Rng, u: f64, v: f64, w: f64, d: f64, h: f64, style: &'static str, mine: &mut Vec<Building>| -> bool {
            let q = at(u, v);
            let b = Building::new(&id, format!("p{k}-{}", mine.len()), q[0], q[1], w, d, h, style, l.yaw, r.integers(0, 1 << 30), era);
            // ブロックに丸めた大きさで、通りにはみ出さない
            let (s, nx, _, nz) = super::build::dims(&b);
            let (hw, hd) = (nx as f64 * s / 2.0, nz as f64 * s / 2.0);
            let clear = (0..=16).flat_map(|i| { let t = i as f64 / 8.0 - 1.0; [(t * hw, -hd), (t * hw, hd), (-hw, t * hd), (hw, t * hd)] })
                .map(|(x, z)| at(u + x, v + z)).all(|g| town.streets.iter().all(|s| streets::line_dist(g, &s.p) > streets::HALF[s.rank as usize] - 0.5));
            let ok = clear && me.free(&b, out) && mine.iter().all(|o| !overlap(&b, o, 1.0));
            if ok {
                mine.push(b);
            }
            ok
        };
        let mut hall = false;
        for (d0, _, what) in rows {
            let d = if what == 2 { d0 + spare } else { d0 };
            let m = v + d / 2.0;
            v += d + LANE;
            match what {
                0 => {
                    let n = (f.2 / 28.0).floor().max(1.0) as i64;
                    for i in 0..n {
                        let rad = r.uniform(8.0, (0.42 * f.2 / n as f64).clamp(8.5, 12.5)).round();
                        let h = r.uniform(9.0, 18.0).round();
                        put(r, (i as f64 + 0.5 - n as f64 / 2.0) * f.2 / n as f64, m, 2.0 * rad, 2.0 * rad, h, "tank", &mut mine);
                    }
                }
                1 => { put(r, 0.0, m, ((f.2 / 2.0).floor() * 2.0 - 1.0).min(71.0), 3.0, 6.0, "pipes", &mut mine); }
                2 => {
                    // 長い建物。だめなら半分ずつ
                    let h = 2.0 * r.integers(6, 10) as f64;
                    let w = f.2.min(100.0);
                    let stack = kind != "estate" && f.2 > 60.0;
                    let w = if stack { w.min(f.2 - 16.0) } else { w };
                    let u0 = if stack { -(f.2 - w) / 2.0 } else { 0.0 };
                    if put(r, u0, m, odd(w), odd(d), h, "factory", &mut mine) {
                        hall = true;
                    } else {
                        for s in [-1.0, 1.0] {
                            hall |= put(r, u0 + s * w / 4.0, m, odd(w / 2.0 - 4.0), odd(d), h, "factory", &mut mine);
                        }
                    }
                    if stack {
                        let u = f.2 / 2.0 - 6.0;
                        let h = r.uniform(50.0, 78.0).round();
                        if kind == "steel" {
                            put(r, u - 1.0, m, 13.0, 13.0, 34.0, "furnace", &mut mine);
                        } else {
                            put(r, u, m, 9.0, 9.0, h, "chimney", &mut mine);
                        }
                    }
                }
                3 => {
                    let n = (f.2 / 46.0).floor().max(1.0);
                    for i in 0..n as i64 {
                        put(r, (i as f64 + 0.5 - n / 2.0) * f.2 / n, m, odd(f.2 / n - 6.0), odd(d), 10.0, "warehouse", &mut mine);
                    }
                }
                4 => { put(r, 0.25 * f.2, m, odd((0.4 * f.2).min(26.0)), odd(d), 10.0, "office", &mut mine); }
                5 => { put(r, 0.0, m, ((f.2 / 2.0).floor() * 2.0 - 1.0).min(75.0), 15.0, 7.0, "heap", &mut mine); }
                _ => {
                    for s in [-0.25, 0.25] {
                        put(r, s * f.2, m, odd(0.4 * f.2), odd(d), 12.0, "warehouse", &mut mine);
                    }
                }
            }
        }
        if hall {
            out.extend(mine);
            made.push(Plant { lot: k, kind, link, via, end });
        }
    }
    made
}

/// 荷役場を置けるか（線路のそばに置くので、線路からの間は見ない）
fn siding_ok(me: &Yard, b: &Building, out: &[Building]) -> bool {
    let far = Yard { pl: me.pl, site: me.site.clone(), town: me.town, by_rail: &|_, _, _, _, _| false };
    far.free(b, out)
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

/// 計画を作る。towns：街（線路と道路で結ぶ。A-24）
pub fn generate(pl: &Planet, seed: &Seed, avoid: &[(V3, f64)], towns: &[Town]) -> Plan {
    let rr = pl.radius;
    let rg = region::of(pl);
    let mut sites = choose_sites(pl, seed, avoid, rg.as_deref());
    let mut buildings = vec![];
    // 交通網：線路・港・フェリー（A-24）
    let own;
    let grid = match &rg {
        Some(r) => &r.field.grid,
        None => {
            own = transit::Grid::new(pl);
            &own
        }
    };
    let mut nodes = transit::nodes_of(pl, &sites, towns);
    let mut port_list = if has_water(pl) { transit::ports(pl, grid, &nodes, towns) } else { vec![] };
    let ferry_list = transit::voyages(pl, grid, &mut port_list);
    // 島（大都市の無い陸地）の港は、線路の駅にもする：島の町から港まで線路で行き、フェリーでほかの大陸へ渡れる（A-58）
    nodes.extend(transit::island_port_nodes(pl, grid, &nodes, &port_list));
    let mut tr = super::network::Transit::new(pl);
    let mut lines = tr.network(grid, &nodes, seed, rg.as_deref());
    let access = transit::access_roads(pl, grid, &nodes, &mut lines);
    let (mut roads, inner) = rg.as_deref().map_or((vec![], vec![]), |r| old_roads(pl, r, &sites, towns, &lines));
    for i in 0..sites.len() {
        let old: Vec<&road::Inner> = inner.iter().filter(|x| x.0 == i).map(|x| &x.1).collect();
        city(pl, seed, &mut sites[i], &old, &lines, &mut buildings, &mut roads);
    }
    // 幹線道路：大きい街のバイパスと、場所どうしを結ぶ高速道路
    let mut highways = vec![];
    if let Some(rg) = &rg {
        for s in sites.iter_mut() {
            let near = rg.hamlets.iter().min_by(|a, b| angdist(a.d, s.d, rr).total_cmp(&angdist(b.d, s.d, rr)));
            s.origin = near.filter(|h| angdist(h.d, s.d, rr) < s.r).map(Origin::of);
        }
        // 町と、大都市の岸壁
        let mut avoid: Vec<trunk::Avoid> = towns.iter().map(|t| (unit(np::sub(t.x, pl.center)), town_edge(t))).collect();
        avoid.extend(sites.iter().filter_map(|s| s.dock.map(|q| (along(s.d, &s.f, q[0], q[1], rr), 150.0))));
        let rails = Rails::new(&lines, rr);
        let flow = roads.iter().map(|x| x.flow).fold(0.0, f64::max);
        for s in sites.iter().filter(|s| s.kind == "tokyo") {
            let Some(t) = &s.town else { continue };
            let ends: Vec<V3> = t.streets.iter().filter(|x| x.rank == streets::OLD).flat_map(|x| [x.p[0], x.p[x.p.len() - 1]])
                .filter(|q| q[0].hypot(q[1]) > 0.8 * s.r).map(|q| along(s.d, &s.f, q[0], q[1], rr)).collect();
            if let Some(b) = trunk::bypass(pl, &rails, s, &ends, &roads, &avoid, flow) {
                roads.push(b);
            }
        }
        for (x, i, j) in trunk::highways(pl, rg, &sites, &roads, &access, &lines, &avoid) {
            highways.push((roads.len(), format!("{}・{}高速道路", sites[i].name, sites[j].name), i, j));
            roads.push(x);
        }
        // 幹線の上に掛かる建物をやめる
        let cells: std::collections::HashSet<[i32; 3]> = roads.iter().filter(|x| x.id.starts_with(['B', 'H'])).flat_map(|x| &x.d).map(|q| cell_of(*q, rr)).collect();
        buildings.retain(|b: &Building| {
            let s = sites.iter().find(|s| s.id == b.site).unwrap();
            let q = along(s.d, &s.f, b.x, b.z, rr);
            let k = cell_of(q, rr);
            let maybe = (-1..=1).any(|x| (-1..=1).any(|y| (-1..=1).any(|z| cells.contains(&[k[0] + x, k[1] + y, k[2] + z]))));
            !maybe || roads.iter().filter(|x| x.id.starts_with(['B', 'H'])).all(|x| x.d.iter().all(|e| angdist(*e, q, rr) > x.half + 2.0 + 0.5 * b.w.hypot(b.d)))
        });
        for s in sites.iter() {
            stones(pl, s, &roads, towns, &mut buildings);
        }
    }
    // 建物の向き・地面
    if !buildings.is_empty() {
        let by = |id: &str| sites.iter().find(|s| s.id == id).expect("site");
        let bd: Vec<V3> = buildings.iter().map(|b| { let s = by(&b.site); along(s.d, &s.f, b.x, b.z, rr) }).collect();
        let (g, w) = ground(pl, &bd);
        let mut keep: Vec<bool> = (0..bd.len()).map(|i| buildings[i].style == "quay" || w[i] <= g[i] + 0.3).collect();
        // 名所（石柱の林・岩の塔など）の中：柱が建物を貫かないように区画を縮める（無理なら空ける。A-29）
        let inside = transit::landmark_mask(pl, &bd);
        for i in 0..buildings.len() {
            if inside[i] && keep[i] {
                if !buildings[i].houses.is_empty() || super::forms::solid(buildings[i].style) {
                    keep[i] = false;
                    continue;
                }
                match fit_between_spikes(pl, by(&buildings[i].site), &buildings[i], bd[i]) {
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
                b.g = if b.style == "quay" { w[i] + super::forms::QUAY_TOP } else { g[i] };
                out.push(b);
            }
        }
        buildings = out;
    }
    for s in sites.iter_mut() {
        relink(s, &buildings);
    }
    let malls = super::under::generate(pl, &sites, &lines, &buildings, &roads, seed);
    let mut plan = Plan { sites, buildings, lines, ports: port_list, ferries: ferry_list, access, roads, highways, malls, yards: vec![] };
    let t0 = std::time::Instant::now();
    plan.yards = super::yard::choose(pl, &plan, towns);
    log::info!(target: "megalopolis", "車両基地 {} か所：{:.1} 秒", plan.yards.len(), t0.elapsed().as_secs_f64());
    plan
}

/// 荷役場・岸壁が、高速道路や名所に掛かって無くなった工場は、国道から物を運ぶ
fn relink(s: &mut Site, buildings: &[Building]) {
    let Some(town) = &s.town else { return };
    let has = |style: &str, q: streets::P2, far: f64| buildings.iter().any(|b| b.site == s.id && b.style == style && streets::dist([b.x, b.z], q) < far);
    let lost: Vec<usize> = (0..s.plants.len()).filter(|&k| match s.plants[k].link {
        Link::Rail => !has("siding", s.plants[k].end, 1.0),
        Link::Quay => !has("quay", s.plants[k].end, 140.0),
        Link::Road => false,
    }).collect();
    if lost.is_empty() {
        return;
    }
    let road = town.ways(|k| town.streets[k].rank == streets::OLD);
    let mut gone = vec![];
    for k in lost {
        let l = &town.lots[s.plants[k].lot];
        match &road[l.street as usize] {
            Some(via) => {
                let end = streets::nearest(l.poly.center(), &town.streets[*via.last().unwrap() as usize].p);
                let p = &mut s.plants[k];
                (p.kind, p.link, p.via, p.end) = ("estate", Link::Road, via.clone(), end);
            }
            None => gone.push(k),
        }
    }
    for k in gone.into_iter().rev() {
        s.plants.remove(k);
    }
}

/// 場所を 60 m のマスに
fn cell_of(q: V3, r: f64) -> [i32; 3] {
    q.map(|x| (x * r / 60.0).floor() as i32)
}

/// 碑：旧道の入口と真ん中に「旧〇〇街道」、旧道の橋のたもとに渡し場の跡
fn stones(pl: &Planet, s: &Site, roads: &[Road], towns: &[Town], out: &mut Vec<Building>) {
    let Some(t) = &s.town else { return };
    let rr = pl.radius;
    let side = streets::HALF[streets::OLD as usize] + 0.75;
    let mut n = 0;
    let mut put = |q: streets::P2, d: streets::P2, text: String| {
        // 歩道の車道側の縁。通りを向く。ほかの通りの上には置かない
        for v in [side, -side] {
            let p = [q[0] - d[1] * v, q[1] + d[0] * v];
            let clear = t.streets.iter().all(|x| streets::line_dist(p, &x.p) > streets::HALF[x.rank as usize] + 0.7);
            if clear && !t.relief.wet(p) {
                let yaw = (d[1] * v).atan2(-d[0] * v);
                let mut b = Building::new(&s.id, format!("k{n}"), p[0], p[1], 1.5, 1.5, 2.5, "stone", yaw, 0, 0);
                b.text = text;
                out.push(b);
                n += 1;
                return;
            }
        }
    };
    let dir_at = |p: &[streets::P2], i: usize| {
        let (a, b) = (p[i.saturating_sub(1)], p[(i + 1).min(p.len() - 1)]);
        let l = streets::dist(a, b).max(1e-6);
        [(b[0] - a[0]) / l, (b[1] - a[1]) / l]
    };
    for x in t.streets.iter().filter(|x| x.rank == streets::OLD) {
        let p = streets::resample(&x.p, 10.0);
        if p.len() < 24 {
            continue;
        }
        // 縁の先にある、いちばん近い町の名前を街道の名前に
        let name = |e: usize| -> Option<String> {
            let q = p[e];
            let l = q[0].hypot(q[1]);
            if l < 0.7 * s.r {
                return None;
            }
            let to = along(s.d, &s.f, q[0] / l * (s.r + 1500.0), q[1] / l * (s.r + 1500.0), rr);
            towns.iter().map(|t| (angdist(unit(np::sub(t.x, pl.center)), to, rr), t)).filter(|x| x.0 < 6000.0).min_by(|a, b| a.0.total_cmp(&b.0)).map(|x| chronicle::stem(&x.1.name))
        };
        let last = p.len() - 1;
        let (a, b) = (name(0), name(last));
        for (i, nm) in [(8, a.clone()), (last / 2 + 3, b.clone().or(a.clone())), (last - 8, b)] {
            if let Some(nm) = nm {
                put(p[i], dir_at(&p, i), format!("旧{nm}街道"));
            }
        }
    }
    // 旧道の橋
    let pre = format!("C{}-", s.id);
    for x in roads.iter().filter(|x| x.id.starts_with(&pre) && !x.id.contains("dock")) {
        for b in x.bridges.iter().filter(|b| b.from >= 3 && b.len() > 14.0).take(2) {
            let f = |i: usize| { let k = rr / np::dot(x.d[i], s.d); [k * np::dot(x.d[i], s.f[0]), k * np::dot(x.d[i], s.f[2])] };
            let (q, o) = (f(b.from - 2), f(b.from - 3));
            let l = streets::dist(o, q).max(1e-6);
            put(q, [(q[0] - o[0]) / l, (q[1] - o[1]) / l], "渡し場の跡\n橋がかかる前は\nここから舟で渡った".into());
        }
    }
}

/// 町の縁：街道をここまで引く（中心から m）
pub fn town_edge(t: &Town) -> f64 {
    match t.stype.as_str() {
        // 村・港・工業地帯は中の道が 40 m ほどまである。農場・鉱山は建物の手前まで
        "village" => 44.0,
        "port" | "industrial" => 46.0,
        "farm" | "mine" => 34.0,
        "border" => 78.0,
        "hidden" => 36.0,
        _ => t.radius + 3.0,
    }
}

/// 街道（地域の計画）：町と大都市をつなぐ。町が無ければ作らない
fn old_roads(pl: &Planet, rg: &Region, sites: &[Site], towns: &[Town], lines: &[transit::Line]) -> (Vec<Road>, Vec<(usize, road::Inner)>) {
    let mut ends: Vec<(usize, V3, f64)> = towns.iter().filter_map(|t| {
        let k = crate::land::city::cities::hamlet_of(&t.id)?;
        (k < rg.hamlets.len()).then(|| (k, unit(np::sub(t.x, pl.center)), town_edge(t)))
    }).collect();
    if ends.is_empty() {
        return (vec![], vec![]);
    }
    let mut cut = vec![];
    let mut of = vec![];
    for (i, s) in sites.iter().enumerate() {
        // 大都市の場所になった集落（いちばん近い物）
        let k = (0..rg.hamlets.len()).min_by(|a, b| angdist(rg.hamlets[*a].d, s.d, pl.radius).total_cmp(&angdist(rg.hamlets[*b].d, s.d, pl.radius)));
        if let Some(k) = k.filter(|&k| angdist(rg.hamlets[k].d, s.d, pl.radius) < s.r) {
            ends.retain(|e| e.0 != k);
            ends.push((k, s.d, 0.0));
        }
        if s.kind == "newyork" {
            // 細長い街：円を並べて覆う
            for x in np::linspace(-streets::NY_HALF[0] + 300.0, streets::NY_HALF[0] - 300.0, 7) {
                cut.push((along(s.d, &s.f, x, 0.0, pl.radius), 400.0));
            }
        } else {
            cut.push((s.d, s.r));
        }
        of.resize(cut.len(), i);
    }
    let (roads, inner) = rg.roads(pl, &ends, &cut, lines);
    (roads, inner.into_iter().map(|x| (of[x.cut], x)).collect())
}

pub const SPIKE: f64 = 4.0;
pub const FIT_SCALES: [f64; 4] = [1.0, 0.8, 0.62, 0.48];
pub const MIN_SIDE: f64 = 8.0;

/// 名所の中の建物：足もと（7×7 点）の地面の高低差が SPIKE より小さくなるまで区画を縮める
pub fn fit_between_spikes(pl: &Planet, site: &Site, b: &Building, d: V3) -> Option<(f64, f64)> {
    let rr = pl.radius;
    let f = frame(d, Some(site.front(b.yaw)));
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
