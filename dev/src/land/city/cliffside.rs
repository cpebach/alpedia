//! A-38：崖の町（サントリーニ・クエンカのような）。崖の縁を探し、地形に沿って町を育て、等高線の通りと坂を下る階段の路地に
//! 小さな家を並べる。
//!
//! 1. 縁を探す（find_sites）：惑星の表面の候補地のうち、すぐ横（160 m）で地面が大きく落ちる高い側。細かく調べ直して、
//!    片側が 30 m 以上落ち、自分の所はそこそこ平らな点を選ぶ。落ちた先が水なら海の崖の町（サントリーニ型：白い家が崖を流れ落ちる）、
//!    海でなければ谷・峡谷の縁の町（クエンカ型：崖っぷちに背の高い家が並び、谷へ張り出す）。名所の中には作らないが、峡谷の名所の縁は選ぶ。
//! 2. 育てる（grow）：縁の点から 5 m の区画を 1 つずつ足す（一番安い区画から。ダイクストラ法）。サントリーニ型は下りが安く崖の面にも建てる、
//!    どちらも崖っぷちの区画を安くする。水の上・縁から高すぎる／低すぎる所は足さない。円ではなく、崖や谷に沿って這う形になる。
//!    3 回育てて、実物の特徴の点（scenic）がいちばん高い配置を使う（MIN_SCENIC に届かなければ作らない）。
//! 3. 並べる（layout）：標高の帯（8〜10 m ごと）の下の縁の区画を等高線の通り、坂を下る向きに 7 区画ごとの列を階段の路地、
//!    縁の点のまわりを広場にし、残りの区画に家（壁の殻・平らな屋根・窓・扉。教会は青い丸屋根）。家の下は坂の低い所まで土台で埋める。
//!    家は 5×5 区画ごとにまとめて 1 つのブロックの構築物にし、近くに来たときに作る（realize）。通り・階段・広場は箱。

use crate::core::paint::mats;
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::f64::consts::PI;

use crate::core::buildkit::{anchored, Kit, LightOpt, Side, Vox};
use crate::core::planet::Planet;
use crate::land::region::{self, decks, potential};
use crate::util::rng::Rng;
use crate::util::v3::{M3, V3};

use super::cities::{base_name, name_of, region_of, GenCtx};
use super::types::*;
use super::util::*;
use super::shopfront::{self, Roof};
use super::terraces::{self, Path};
use super::{blockify, citylife, mine};

/// 1 つの惑星の崖の町の上限
pub const MAX_TOWNS: usize = 12;
/// 崖の町どうしの間（m）
pub const MIN_SEP: f64 = 1500.0;
/// ほかの街・集落・出現地点からこれより離す（m）
pub const AVOID: f64 = 600.0;
/// 区画の大きさ（m）
pub const LOT: f64 = 5.0;
/// 地面を調べる間隔（m）
const SAMP: f64 = 2.5;
/// 育てる範囲の半幅（m）
pub const HALF: f64 = 150.0;
/// 何区画ごとに 1 つの構築物にするか
pub const CLUSTER: i64 = 5;
/// 縁に崖の町を作ってよい名所（峡谷）
const GORGE_KINDS: [&str; 1] = ["canyon"];
/// 1 つの峡谷の縁の崖の町の数
const GORGE_TOWNS: usize = 2;
/// 1 つの縁で育ててみる配置の数（いちばん点の高いものを使う）
const TRIES: usize = 3;
/// これより点の低い配置しかできない縁には作らない
pub const MIN_SCENIC: f64 = 50.0;

/// 型ごとの決まり
struct Style {
    /// 縁から下・上へどこまで育てるか（m）
    down: f64,
    up: f64,
    /// 区画の数
    lots: (i64, i64),
    /// 標高の帯
    band: f64,
    /// 家の階数
    stories: (i64, i64),
    /// 壁の色
    walls: &'static [&'static str],
    max_slope: f64,
    k_down: f64,
    k_up: f64,
    k_edge: f64,
    k_side: f64,
}

const SANTORINI_WALLS: [&str; 10] = [mats::ALU_WHITE, mats::ALU_WHITE, mats::ALU_WHITE, mats::ALU_WHITE, mats::ALU_WHITE, mats::ALU_WHITE, mats::ALU_WHITE, mats::ALU_WHITE,
    mats::ALU_CREAM, mats::WOOD_WHITE];
const CUENCA_WALLS: [&str; 7] = [mats::ALU_CREAM, mats::ALU_WHITE, mats::ALU_YELLOW, mats::ALU_BLUE, "clay", mats::ALU_CREAM, mats::ALU_PINK];

fn style_of(s: &str) -> Style {
    if s == "santorini" {
        Style { down: 60.0, up: 14.0, lots: (150, 230), band: 8.0, stories: (1, 2), walls: &SANTORINI_WALLS, max_slope: 6.0, k_down: 0.0, k_up: 0.6,
                k_edge: 0.2, k_side: 1.0 }
    } else {
        Style { down: 14.0, up: 22.0, lots: (100, 160), band: 10.0, stories: (2, 4), walls: &CUENCA_WALLS, max_slope: 1.5, k_down: 0.1, k_up: 0.3,
                k_edge: 0.35, k_side: 1.0 }
    }
}

fn path_c(style: &str) -> V3 {
    if style == "santorini" { [0.86, 0.84, 0.80] } else { [0.58, 0.53, 0.46] }
}

/// 向き d のまわり rr m の n 点
fn ring(d: V3, r: f64, rr: f64, n: usize) -> Vec<V3> {
    let refv = if d[2].abs() < 0.95 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
    let e1 = unit(cross(d, refv));
    let e2 = cross(d, e1);
    ring_angles(n).into_iter().map(|a| unit(madd(d, add(scl(e1, a.cos()), scl(e2, a.sin())), rr / r))).collect()
}

fn sea_of(pl: &Planet) -> f64 {
    defn_f(pl, "sea_level", 0.0)
}

/// 崖の縁の候補
#[derive(Clone, Debug)]
pub struct Site {
    pub d: V3,
    pub out: V3,
    pub style: &'static str,
    pub drop: f64,
    pub score: f64,
    /// 鉱山の町にするか
    pub mine: bool,
}

/// 大きい順の番号（同じ値は元の順）
fn order_desc(v: &[f64], idx: &[usize]) -> Vec<usize> {
    let mut o = idx.to_vec();
    o.sort_by(|a, b| v[*b].partial_cmp(&v[*a]).unwrap_or(Ordering::Equal));
    o
}

fn far_from(avoid: &[V3], d: V3, r: f64) -> bool {
    avoid.is_empty() || avoid.iter().map(|a| dot(*a, d)).fold(f64::NEG_INFINITY, f64::max) < (AVOID / r).cos()
}

/// 崖の縁の候補（よい順。間は MIN_SEP 以上）
pub fn find_sites(pl: &Planet, avoid: &[V3], rng: &mut Rng) -> Vec<Site> {
    let r = pl.radius;
    let sea = sea_of(pl);
    let n = (40000.0f64).min(4.0 * PI * r * r / (480.0 * 480.0)) as usize;
    let th0 = rng.uniform(0.0, 2.0 * PI);
    let dall = fib_dirs(n, th0);
    let (gr, gw) = ground(pl, &dall);
    let mut d1 = vec![];
    let mut h1 = vec![];
    for (i, d) in dall.iter().enumerate() {
        let h = gr[i] - r;
        if gr[i] > gw[i] + 0.05 && h > sea + 10.0 && h < 700.0 && far_from(avoid, *d, r) {
            d1.push(*d);
            h1.push(h);
        }
    }
    if d1.is_empty() {
        return vec![];
    }
    // 160 m のまわり 8 点の一番低い所までの落差。先に 4 点だけ調べ、少しでも落ちる候補だけ残りの 4 点を調べる（読み込みを軽く）
    let rings: Vec<Vec<V3>> = d1.iter().map(|d| ring(*d, r, 160.0, 8)).collect();
    let mut drop = vec![0.0; d1.len()];
    let mut wet_ring = vec![false; d1.len()];
    let rings = &rings;
    let look = |sel: &[usize], start: usize, drop: &mut Vec<f64>, wet: &mut Vec<bool>, first: bool| {
        let pts: Vec<V3> = sel.iter().flat_map(|i| (start..8).step_by(2).map(move |k| rings[*i][k])).collect();
        let (rr, ww) = ground(pl, &pts);
        for (n_, i) in sel.iter().enumerate() {
            let b = n_ * 4;
            let lo = (b..b + 4).map(|k| rr[k] - r).fold(f64::INFINITY, f64::min);
            let dd = h1[*i] - lo;
            drop[*i] = if first { dd } else { drop[*i].max(dd) };
            wet[*i] |= (b..b + 4).any(|k| ww[k] > rr[k] + 0.05 && ww[k] - r < sea + 2.0); // 落ちた先が海
        }
    };
    let all: Vec<usize> = (0..d1.len()).collect();
    look(&all, 0, &mut drop, &mut wet_ring, true);
    let more: Vec<usize> = (0..d1.len()).filter(|i| drop[*i] > 18.0).collect();
    if !more.is_empty() {
        look(&more, 1, &mut drop, &mut wet_ring, false);
    }
    // 落ちた先が水の候補（海の崖）と、そうでない候補（谷の縁）を別々に、落差の大きい順に調べる
    // （まとめると高い山ばかりが先に来て、海の崖（25〜70 m）まで届かなかった）
    let mut out = gorge_sites(pl, sea, avoid);
    let mut taken: Vec<V3> = vec![];
    let sep = (MIN_SEP / r).cos();
    for (wet_side, min_drop) in [(true, 25.0), (false, 35.0)] {
        let cand: Vec<usize> = (0..d1.len()).filter(|i| wet_ring[*i] == wet_side && drop[*i] > min_drop).collect();
        let idx: Vec<usize> = order_desc(&drop, &cand).into_iter().take(250).collect();
        let style = if wet_side { "santorini" } else { "cuenca" };
        let mut found = out.iter().filter(|q| q.style == style).count();
        for i in idx {
            let d0 = d1[i];
            if taken.iter().any(|q| dot(d0, *q) > sep) {
                continue;
            }
            let s = refine(pl, d0, sea, wet_side, false);
            taken.push(d0);
            let Some(s) = s else { continue };
            if out.iter().any(|q| dot(s.d, q.d) > sep) {
                continue;
            }
            out.push(s);
            found += 1;
            if found >= MAX_TOWNS * 3 / 4 {
                break;
            }
        }
    }
    out.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(Ordering::Equal));
    out
}

/// 峡谷の名所の縁のクエンカ型の候補（A-38：ふつうの谷の縁は山の肩ばかりで、峡谷の上に張り付く町にならない）
fn gorge_sites(pl: &Planet, sea: f64, avoid: &[V3]) -> Vec<Site> {
    let r = pl.radius;
    let mut out: Vec<Site> = vec![];
    let sep = (MIN_SEP / r).cos();
    for f in pl.landmarks() {
        if !GORGE_KINDS.contains(&f.kind.name()) {
            continue;
        }
        let c = f.dir;
        let fr = frame(c, None);
        let rad = f.radius;
        let g: Vec<f64> = (0..41).map(|k| -rad + 2.0 * rad * k as f64 / 40.0).collect();
        let mut dirs = vec![];
        for a in &g {
            for b in &g {
                if a * a + b * b < (0.95 * rad).powi(2) {
                    dirs.push(unit(add(add(scl(c, r), scl(fr[0], *a)), scl(fr[2], *b))));
                }
            }
        }
        let (gr, gw) = ground(pl, &dirs);
        let mut d = vec![];
        let mut h = vec![];
        for (i, dd) in dirs.iter().enumerate() {
            if gr[i] > gw[i] + 0.05 && far_from(avoid, *dd, r) {
                d.push(*dd);
                h.push(gr[i] - r);
            }
        }
        if d.is_empty() {
            continue;
        }
        let pts: Vec<V3> = d.iter().flat_map(|x| ring(*x, r, 160.0, 8)).collect();
        let (rr, _) = ground(pl, &pts);
        let drop: Vec<f64> = (0..d.len()).map(|i| h[i] - (i * 8..i * 8 + 8).map(|k| rr[k] - r).fold(f64::INFINITY, f64::min)).collect();
        let all: Vec<usize> = (0..d.len()).collect();
        let mut found = 0;
        for i in order_desc(&drop, &all).into_iter().take(120) {
            if drop[i] < 40.0 || found >= GORGE_TOWNS {
                break;
            }
            if out.iter().any(|q| dot(d[i], q.d) > sep) {
                continue;
            }
            let Some(mut s) = refine(pl, d[i], sea, false, true) else { continue };
            if out.iter().any(|q| dot(s.d, q.d) > sep) {
                continue;
            }
            s.score += 100.0; // 峡谷の縁を先に
            out.push(s);
            found += 1;
        }
    }
    out
}

/// 候補 d0 のまわり（9×9 点、30 m おき）で、いちばんよい縁の点
fn refine(pl: &Planet, d0: V3, sea: f64, want_wet: bool, allow_inside: bool) -> Option<Site> {
    let r = pl.radius;
    let fr = frame(d0, None);
    let mut c = vec![];
    for a in -4..5 {
        for b in -4..5 {
            c.push(unit(add(add(scl(d0, r), scl(fr[0], a as f64 * 30.0)), scl(fr[2], b as f64 * 30.0))));
        }
    }
    let m = c.len();
    let p120: Vec<Vec<V3>> = c.iter().map(|x| ring(*x, r, 120.0, 8)).collect();
    let mut allp = c.clone();
    allp.extend(p120.iter().flatten());
    allp.extend(c.iter().flat_map(|x| ring(*x, r, 60.0, 8)));
    allp.extend(c.iter().flat_map(|x| ring(*x, r, 12.0, 4)));
    let (gr, gw) = ground(pl, &allp);
    let h0: Vec<f64> = (0..m).map(|i| gr[i] - r).collect();
    let w0: Vec<f64> = (0..m).map(|i| gw[i] - r).collect();
    let o120 = m;
    let o60 = m + m * 8;
    let o12 = m + m * 16;
    let mut best: Option<(usize, f64)> = None;
    let mut drops = vec![0.0; m];
    let mut sea120 = vec![[false; 8]; m];
    for i in 0..m {
        let h120: Vec<f64> = (0..8).map(|k| gr[o120 + i * 8 + k] - r).collect();
        let w120: Vec<f64> = (0..8).map(|k| gw[o120 + i * 8 + k] - r).collect();
        let h60 = (0..8).map(|k| gr[o60 + i * 8 + k] - r).fold(f64::INFINITY, f64::min);
        let h12: Vec<f64> = (0..4).map(|k| gr[o12 + i * 4 + k] - r).collect();
        let drop = h0[i] - h120.iter().cloned().fold(f64::INFINITY, f64::min).min(h60);
        let flat = h12.iter().cloned().fold(f64::NEG_INFINITY, f64::max).max(h0[i]) - h12.iter().cloned().fold(f64::INFINITY, f64::min).min(h0[i]);
        for k in 0..8 {
            sea120[i][k] = w120[k] > h120[k] + 0.05 && w120[k] < sea + 2.0; // 海（湖・川の水面は海より高い）
        }
        let wet_any = sea120[i].iter().any(|x| *x);
        drops[i] = drop;
        let ok = h0[i] > sea + 12.0 && h0[i] > w0[i] + 0.05 && drop >= 30.0 && flat <= 6.0 && wet_any == want_wet;
        if ok {
            let score = drop.min(150.0) - 5.0 * flat;
            if best.map_or(true, |(_, s)| score > s) {
                best = Some((i, score));
            }
        }
    }
    let (b, score) = best?;
    let d = c[b];
    let inside = pl.shape().features_at(&[d], &[h0[b]], &[0.0], None).ok().and_then(|v| v.first().map(|x| x[7])).unwrap_or(0.0);
    if inside > 0.0 && !allow_inside {
        return None; // 名所の中には作らない
    }
    // 外向き：海の崖なら海のほう（水の点の中でいちばん低い点）、谷の縁なら谷底のほう
    let mut j = 0;
    let mut bh = f64::INFINITY;
    for k in 0..8 {
        let h = gr[o120 + b * 8 + k] - r;
        let hb = if want_wet && !sea120[b][k] { 1e9 } else { h };
        if hb < bh {
            bh = hb;
            j = k;
        }
    }
    let mut out = sub(p120[b][j], d);
    out = madd(out, d, -dot(out, d));
    Some(Site { d, out: unit(out), style: if want_wet { "santorini" } else { "cuenca" }, drop: drops[b], score, mine: false })
}

/// 鉱山の集落のそばの、町を作れる崖（崖の鉱山町にする）
pub fn seek(pl: &Planet, a: V3, b: V3) -> Option<Site> {
    let sea = sea_of(pl);
    let f = frame(a, None);
    let around = ring_angles(6).into_iter().map(|t| unit(madd(a, add(scl(f[0], t.cos()), scl(f[2], t.sin())), 350.0 / pl.radius)));
    [a, b].into_iter().chain(around).filter_map(|d| refine(pl, d, sea, false, false)).max_by(|x, y| x.score.total_cmp(&y.score)).map(|s| Site { mine: true, ..s })
}

/// 崖の鉱山町。作れなければ None
pub fn mine_town(pl: &Planet, pi: usize, site: &Site, tail: &str, decay: f64, rng: &mut Rng, g: &mut GenCtx) -> Option<City> {
    if g.in_mega(site.d, pl.radius) {
        return None;
    }
    let mut c = City::new(&format!("{}{}-{tail}", pl.id, pi), "", "surface", pi);
    c.decay = decay;
    // 坑道の入り口を作れない崖には、鉱山の町を作らない（ふつうの鉱山にする）
    if !build(&mut c, pl, site, rng) || !mine::has(&c) {
        return None;
    }
    let mut name = base_name(&name_of(rng, g.used_names, false)) + "鉱山";
    while g.used_names.contains(&name) {
        name += &rng.integers(2, 99).to_string();
    }
    g.used_names.insert(name.clone());
    c.name = name;
    c.stype = "mine".into();
    c.region = region_of(&c, pl);
    c.home = pi;
    Some(c)
}

/// 育てた区画 1 つ（高さは町の真ん中の地面から m）
#[derive(Clone, Debug)]
pub struct Lot {
    pub h: f64,
    pub hi: f64,
    pub lo: f64,
    pub edge: bool,
    pub gx: f64,
    pub gz: f64,
    /// 2.5 m おきの地面の高さ [x][z]
    pub s: [[f64; 3]; 3],
}

/// 育てた区画（足した順）
#[derive(Default)]
pub struct Grown {
    pub keys: Vec<(i64, i64)>,
    pub map: HashMap<(i64, i64), Lot>,
}

impl Grown {
    fn len(&self) -> usize {
        self.keys.len()
    }
    fn has(&self, k: (i64, i64)) -> bool {
        self.map.contains_key(&k)
    }
}

/// 町を育てる：(向き（行が軸）, 真ん中の地面の半径, 区画の数, 区画)
fn grow(pl: &Planet, site: &Site, rng: &mut Rng) -> (M3, f64, i64, Grown) {
    let r = pl.radius;
    let st = style_of(site.style);
    let d = site.d;
    let up = d;
    let z = site.out;
    let x = cross(up, z);
    let fr: M3 = [x, up, z];
    let nx = ((2.0 * HALF) / SAMP).floor() as usize + 1;
    let xs: Vec<f64> = (0..nx).map(|k| -HALF + k as f64 * SAMP).collect();
    let mut dirs = Vec::with_capacity(nx * nx);
    for a in &xs {
        for b in &xs {
            dirs.push(unit(add(add(scl(d, r), scl(fr[0], *a)), scl(fr[2], *b))));
        }
    }
    let (gr, gw) = ground(pl, &dirs);
    let r0 = ground(pl, &[d]).0[0];
    let hh = |i: usize, j: usize| gr[i * nx + j] - r0;
    let ww = |i: usize, j: usize| gw[i * nx + j] > gr[i * nx + j] + 0.05;
    let nl = (nx - 1) / 2;
    let mut hi = vec![vec![-1e9; nl]; nl];
    let mut lo = vec![vec![1e9; nl]; nl];
    let mut wet = vec![vec![false; nl]; nl];
    let mut hc = vec![vec![0.0; nl]; nl];
    let mut gx = vec![vec![0.0; nl]; nl];
    let mut gz = vec![vec![0.0; nl]; nl];
    for i in 0..nl {
        for j in 0..nl {
            for a in 0..3 {
                for b in 0..3 {
                    let v = hh(a + 2 * i, b + 2 * j);
                    hi[i][j] = f64::max(hi[i][j], v);
                    lo[i][j] = f64::min(lo[i][j], v);
                    wet[i][j] |= ww(a + 2 * i, b + 2 * j);
                }
            }
            hc[i][j] = hh(1 + 2 * i, 1 + 2 * j);
            // 区画の坂の向き（区画の中の +x・+z へ上る高さ m）：階段の向きに使う
            let (i0, i2, j0, j2) = (2 * i, 2 * i + 2, 2 * j, 2 * j + 2);
            gx[i][j] = (hh(i2, j0) + hh(i2, j2) - hh(i0, j0) - hh(i0, j2)) / 2.0;
            gz[i][j] = (hh(i0, j2) + hh(i2, j2) - hh(i0, j0) - hh(i2, j0)) / 2.0;
        }
    }
    let c0 = (nl / 2) as i64;
    let mut noise = vec![vec![0.0; nl]; nl];
    for row in noise.iter_mut() {
        for v in row.iter_mut() {
            *v = rng.uniform(0.0, 1.0);
        }
    }
    // 崖っぷち：外向き（+J）3 区画以内に 8 m 以上低い所がある
    let mut edge = vec![vec![false; nl]; nl];
    for k in 1..4 {
        for i in 0..nl {
            for j in 0..nl {
                let sh = if j + k < nl { lo[i][j + k] } else { 1e9 };
                edge[i][j] |= hc[i][j] - sh > 8.0;
            }
        }
    }
    let target = rng.integers(st.lots.0, st.lots.1) as usize;
    let nli = nl as i64;
    let g = decks::grow(nl * nl, &[c0 as usize * nl + c0 as usize], target, |n, near| {
        let (i, j) = ((n / nl) as i64, (n % nl) as i64);
        for (di, dj) in NB4 {
            let (a, b) = (i + di, j + dj);
            if !(0 <= a && a < nli && 0 <= b && b < nli) {
                continue;
            }
            let (au, bu) = (a as usize, b as usize);
            if wet[au][bu] || (hi[au][bu] - lo[au][bu]) / LOT > st.max_slope || hc[au][bu] < -st.down || hc[au][bu] > st.up {
                continue;
            }
            let dh = hc[au][bu] - hc[i as usize][j as usize];
            let mut c = 1.0 + st.k_up * dh.max(0.0) + st.k_down * (-dh).max(0.0) + 0.8 * noise[au][bu];
            if di != 0 {
                c *= st.k_side; // 縁に沿う向き（x）
            }
            if edge[au][bu] {
                c *= st.k_edge;
            }
            near.push((au * nl + bu, c));
        }
    });
    let mut grown = Grown::default();
    for x in g {
        let (iu, ju) = (x.node / nl, x.node % nl);
        let k = (iu as i64, ju as i64);
        grown.keys.push(k);
        grown.map.insert(k, Lot { h: hc[iu][ju], hi: hi[iu][ju], lo: lo[iu][ju], edge: edge[iu][ju], gx: gx[iu][ju], gz: gz[iu][ju],
                               s: [0, 1, 2].map(|a| [0, 1, 2].map(|b| hh(a + 2 * iu, b + 2 * ju))) });
    }
    (fr, r0, nli, grown)
}

const NB4: [(i64, i64); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

/// 櫓を置く 3×3 区画の真ん中：平らで、広場から離れ、崖っぷちでない所
fn yard_of(grown: &Grown, role: &HashMap<(i64, i64), &'static str>) -> Option<(i64, i64)> {
    let near = |i: i64, j: i64| (-1..=1).flat_map(move |a| (-1..=1).map(move |b| (i + a, j + b)));
    grown.keys.iter().copied().filter(|&(i, j)| near(i, j).all(|q| grown.has(q) && role[&q] != "plaza")).map(|(i, j)| {
        let (a, b) = near(i, j).fold((f64::MIN, f64::MAX), |m, q| (m.0.max(grown.map[&q].hi), m.1.min(grown.map[&q].lo)));
        (a - b, (i, j))
    }).filter(|x| x.0 < 7.0).min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1))).map(|x| x.1)
}

/// 崖の鉱山町の坑道の入り口：町の縁の通りから、町の外の山へ入る所。広場に近い物から試す
fn pit_of(pl: &Planet, city: &City, fr: M3, r0: f64, grown: &Grown, role: &mut HashMap<(i64, i64), &'static str>) -> Option<mine::Mouth> {
    let way = |role: &HashMap<(i64, i64), &'static str>, k: (i64, i64)| matches!(role.get(&k), Some(&("street" | "stair" | "plaza")));
    let c0 = grown.keys[0];
    let mut cand: Vec<(i64, (i64, i64), (i64, i64))> = vec![];
    for &k in &grown.keys {
        let house = role[&k] == "house";
        if !way(role, k) && !(house && NB4.iter().any(|d| way(role, (k.0 + d.0, k.1 + d.1)))) || grown.map[&k].hi - grown.map[&k].lo > terraces::STEEP {
            continue;
        }
        for d in NB4 {
            if !grown.has((k.0 + d.0, k.1 + d.1)) {
                cand.push(((k.0 - c0.0).abs() + (k.1 - c0.1).abs() + if house { 8 } else { 0 }, k, d));
            }
        }
    }
    cand.sort();
    let lot = |p: V3| {
        let q = sub(add(pl.center, p), city.x);
        (((dot(q, fr[0]) + HALF) / LOT).floor() as i64, ((dot(q, fr[2]) + HALF) / LOT).floor() as i64)
    };
    for (_, k, d) in cand.into_iter().take(160) {
        let (x, z) = mid(k.0, k.1);
        let inw = add(scl(fr[0], d.0 as f64), scl(fr[2], d.1 as f64));
        let p = unit(sub(add(add(add(city.x, scl(fr[0], x)), scl(fr[2], z)), scl(inw, LOT / 2.0 + 1.0)), pl.center));
        let v = &grown.map[&k];
        let edge = (0..3).map(|t| match d { (1, 0) => v.s[2][t], (-1, 0) => v.s[0][t], (0, 1) => v.s[t][2], _ => v.s[t][0] }).fold(f64::MIN, f64::max);
        let clear = |o: V3, f: &M3, half: i64, len: i64| (0..=len + 1).all(|a| (-half - 1..=half + 1).all(|b| !grown.has(lot(madd(madd(o, f[2], -a as f64), f[0], b as f64)))));
        if let Some(m) = mine::dug(pl, p, scl(inw, -1.0), 0.7, r0 + edge, &clear) {
            if role[&k] == "house" {
                role.insert(k, "street");
            }
            return Some(m);
        }
    }
    None
}

/// 海の崖の町の船着き場：いちばん低い列から海へ向かって、水に入った所に桟橋を出す
fn harbor(city: &mut City, pl: &Planet, fr: M3, grown: &Grown) {
    let Some((i, _)) = grown.keys.iter().copied().min_by(|a, b| grown.map[a].h.total_cmp(&grown.map[b].h).then(a.cmp(b))) else { return };
    let j = grown.keys.iter().filter(|k| k.0 == i).map(|k| k.1).max().unwrap_or(0);
    let (x, z0) = ((i as f64 + 0.5) * LOT - HALF, (j as f64 + 1.0) * LOT - HALF);
    let d: Vec<V3> = (0..70).map(|k| unit(sub(add(add(city.x, scl(fr[0], x)), scl(fr[2], z0 + 4.0 * k as f64)), pl.center))).collect();
    let (g, w) = ground(pl, &d);
    let Some(s) = (0..d.len()).find(|&k| w[k] > g[k] + 0.6) else { return };
    let tile = |city: &mut City, q: V3, r: f64| {
        let c = sub(madd(pl.center, q, r + 0.5), city.x);
        city.add(c, frame(q, Some(fr[2])), [2.0, 0.25, 2.0], [0.45, 0.38, 0.30], None, true, -1, "walk");
    };
    for k in s..(s + 9).min(d.len()) {
        if w[k] > g[k] {
            tile(city, d[k], w[k]);
        }
    }
    let e = (s + 7).min(d.len() - 1);
    for a in [-3.0, -2.0, -1.0, 1.0, 2.0, 3.0] {
        let q = unit(madd(d[e], fr[0], a * 4.0 / pl.radius));
        let (g, w) = ground(pl, &[q]);
        if w[0] > g[0] {
            tile(city, q, w[0]);
        }
    }
}

/// 配置の点数 0〜100（A-38）。実物の特徴にどれだけ近いか：サントリーニ型は家が崖の上下に広がり（35 m）、半分が縁より下、
/// クエンカ型は 3 分の 1 が崖っぷち。どちらも崖に沿って這う形（外周が長い）で、家が詰まっているほど高い
pub fn scenic(style: &str, grown: &Grown, role: &HashMap<(i64, i64), &'static str>) -> f64 {
    let hs: Vec<&Lot> = grown.keys.iter().filter(|k| role.get(k) == Some(&"house")).map(|k| &grown.map[k]).collect();
    if hs.len() < 10 {
        return 0.0;
    }
    let base: Vec<f64> = hs.iter().map(|v| v.hi).collect();
    let spread = percentile(&base, 90.0) - percentile(&base, 10.0);
    let per = grown.keys.iter().map(|(i, j)| NB4.iter().filter(|(di, dj)| !grown.has((i + di, j + dj))).count()).sum::<usize>() as f64;
    let n = grown.len() as f64;
    let s_o = ((per / (4.0 * n.sqrt()) - 1.0) / 0.8).clamp(0.0, 1.0);
    let s_d = ((hs.len() as f64 / n - 0.4) / 0.3).clamp(0.0, 1.0);
    let (s_v, s_e) = if style == "santorini" {
        let below = base.iter().filter(|b| **b < -6.0).count() as f64 / base.len() as f64;
        ((spread / 35.0).min(1.0), (below / 0.5).min(1.0))
    } else {
        let e = hs.iter().filter(|v| v.edge).count() as f64 / hs.len() as f64;
        ((spread / 12.0).min(1.0), (e / 0.35).min(1.0))
    };
    100.0 * (0.35 * s_v + 0.3 * s_e + 0.15 * s_o + 0.2 * s_d)
}

/// 区画ごとの役：plaza・street・stair・house
fn layout(style: &str, grown: &Grown, nl: i64) -> HashMap<(i64, i64), &'static str> {
    let st = style_of(style);
    let c0 = nl / 2;
    let band: HashMap<(i64, i64), i64> = grown.keys.iter().map(|k| (*k, ((grown.map[k].h + 1000.0) / st.band).floor() as i64)).collect();
    let mut role = HashMap::new();
    for &(i, j) in &grown.keys {
        let v = &grown.map[&(i, j)];
        if (i - c0).abs() <= 1 && (j - c0).abs() <= 1 {
            role.insert((i, j), "plaza");
            continue;
        }
        let slope = (v.hi - v.lo) / LOT;
        let lower = NB4.iter().map(|(di, dj)| (i + di, j + dj)).filter(|q| grown.has(*q)).any(|q| band[&q] < band[&(i, j)]);
        let r = if slope > 1.0 {
            if terraces::column(i) { "stair" } else { "house" } // 崖の面：段々の家と、ところどころ下る階段
        } else if lower && (i * 7 + j) % 3 != 0 {
            "street" // 等高線の通り（帯の下の縁）
        } else if terraces::column(i) {
            if slope > 0.2 { "stair" } else { "street" } // 坂を下る階段の路地（列の途中で途切れない）
        } else if slope <= 0.2 && (j - c0).rem_euclid(5) == 0 {
            "street" // 平らな所：縁に沿う通り
        } else {
            "house"
        };
        role.insert((i, j), r);
    }
    link(grown, &mut role, c0);
    role
}

/// 家に囲まれて離れた通りを、広場につながる通りまで（急でない区画を通って）つなぐ。つなげなければ家にする
fn link(grown: &Grown, role: &mut HashMap<(i64, i64), &'static str>, c0: i64) {
    let mut main: HashSet<(i64, i64)> = HashSet::new();
    let spread = |from: (i64, i64), role: &HashMap<(i64, i64), &'static str>, into: &mut HashSet<(i64, i64)>| {
        let mut go = vec![from];
        while let Some(k) = go.pop() {
            if role.get(&k).is_some_and(|r| *r != "house") && into.insert(k) {
                go.extend(NB4.iter().map(|d| (k.0 + d.0, k.1 + d.1)));
            }
        }
    };
    spread((c0, c0), role, &mut main);
    for &k in &grown.keys {
        if role[&k] == "house" || main.contains(&k) {
            continue;
        }
        // 幅優先でいちばん近いつながった通りまで。急でない区画だけで行けなければ、急な区画も（折り返し階段になる）
        let mut from: HashMap<(i64, i64), (i64, i64)> = HashMap::new();
        let hit = [terraces::STEEP, f64::INFINITY].into_iter().find_map(|steep| {
            from = HashMap::from([(k, k)]);
            let mut q = std::collections::VecDeque::from([k]);
            while let Some(a) = q.pop_front() {
                if main.contains(&a) {
                    return Some(a);
                }
                for d in NB4 {
                    let b = (a.0 + d.0, a.1 + d.1);
                    let Some(v) = grown.map.get(&b) else { continue };
                    if from.contains_key(&b) || (role[&b] == "house" && v.hi - v.lo > steep) {
                        continue;
                    }
                    from.insert(b, a);
                    q.push_back(b);
                }
            }
            None
        });
        match hit {
            Some(mut a) => {
                while a != k {
                    a = from[&a];
                    if role[&a] == "house" {
                        role.insert(a, "street");
                    }
                }
                spread(k, role, &mut main);
            }
            None => {
                let mut part = HashSet::new();
                spread(k, role, &mut part);
                if part.len() < 4 {
                    part.into_iter().for_each(|a| { role.insert(a, "house"); });
                }
            }
        }
    }
}

/// 通り・階段・広場の箱。折り返し階段の所は、地面をくり抜く
fn paths(city: &mut City, pl: &Planet, fr: M3, r0: f64, grown: &Grown, role: &HashMap<(i64, i64), &'static str>, style: &str) -> HashMap<(i64, i64), Path> {
    let col = path_c(style);
    let pc = pl.center;
    let out = terraces::lay(grown, role);
    let dir = |x: f64, z: f64| unit(sub(add(add(city.x, scl(fr[0], x)), scl(fr[2], z)), pc));
    let (mut boxes, mut bores) = (vec![], vec![]);
    for &(i, j) in &grown.keys {
        let Some(p) = out.get(&(i, j)) else { continue };
        let (lx, lz) = mid(i, j);
        let c = scl(col, if role[&(i, j)] != "stair" { 1.0 } else { 0.94 });
        for s in &p.slabs {
            let d = dir(lx + (s.x.0 + s.x.1) / 2.0, lz + (s.z.0 + s.z.1) / 2.0);
            let pad = if s.walk { 0.03 } else { 0.0 };
            let e = [(s.x.1 - s.x.0) / 2.0 + pad, (s.top - s.bot) / 2.0, (s.z.1 - s.z.0) / 2.0 + pad];
            boxes.push((sub(madd(pc, d, r0 + (s.top + s.bot) / 2.0), city.x), e, c));
        }
        if let Some((a, b)) = p.cut {
            for (x, z) in [(1.25, 1.25), (1.25, -1.25), (-1.25, 1.25), (-1.25, -1.25)] {
                let d = dir(lx + x, lz + z);
                bores.push((scl(d, r0 + a), scl(d, r0 + b.max(a + 0.1)), 1.75));
            }
        } else {
            // 地面が通りの上に出ている所を削る
            const Q: [f64; 3] = [-1.7, 0.0, 1.7];
            let q: Vec<(f64, f64)> = Q.iter().flat_map(|x| Q.iter().map(move |z| (*x, *z))).collect();
            let ds: Vec<V3> = q.iter().map(|(x, z)| dir(lx + x, lz + z)).collect();
            for (((x, z), d), g) in q.iter().zip(&ds).zip(ground(pl, &ds).0) {
                let top = p.tops(*x, *z).fold(f64::MIN, f64::max);
                if g - r0 > top + 0.4 {
                    bores.push((scl(*d, r0 + top + 1.5), scl(*d, g.max(r0 + top + 1.6)), 1.75));
                }
            }
        }
    }
    for (c, e, col) in boxes {
        city.add(c, fr, e, col, None, true, -1, "ground");
    }
    city.bores.extend(bores);
    out
}

/// 区画の真ん中（街ローカルの面の座標）
fn mid(i: i64, j: i64) -> (f64, f64) {
    ((i as f64 + 0.5) * LOT - HALF, (j as f64 + 0.5) * LOT - HALF)
}

/// 坑道 1 本：入り口の区画 (i, j) の床 base から、坂を上る向き dir へ。(幹の折れ線)。岩が薄い・となりの家の土台に当たるなら None
fn tunnel(pl: &Planet, city: &City, fr: M3, r0: f64, grown: &Grown, (i, j): (i64, i64), base: f64, dir: (f64, f64)) -> Option<Vec<V3>> {
    let (x0, z0) = mid(i, j);
    let at = |s: f64, y: f64| {
        let q = unit(sub(add(add(city.x, scl(fr[0], x0 + dir.0 * s)), scl(fr[2], z0 + dir.1 * s)), pl.center));
        scl(q, r0 + y)
    };
    let y = |s: f64| base + ADIT_AXIS - 0.35 * (s - ADIT_IN).max(0.0);
    let ss: Vec<f64> = (0..=24).map(|k| ADIT_IN + k as f64).collect();
    let q: Vec<V3> = ss.iter().map(|s| at(*s, y(*s))).collect();
    let (g, w) = ground(pl, &q.iter().map(|q| unit(*q)).collect::<Vec<_>>());
    for (k, s) in ss.iter().enumerate() {
        let need = if *s < 5.0 { 0.0 } else if *s < 18.0 { ADIT_R + 1.5 } else { 5.5 };
        if w[k] > g[k] || g[k] - norm(q[k]) < need {
            return None;
        }
        let c = |d: f64, o: f64| ((o + d * s + HALF) / LOT).floor() as i64;
        for side in [-1.0, 1.0] {
            let k = (c(dir.0, x0 - dir.1 * side * ADIT_R), c(dir.1, z0 + dir.0 * side * ADIT_R));
            if k != (i, j) && grown.map.get(&k).is_some_and(|v| v.lo - 2.0 < y(*s) + ADIT_R) {
                return None;
            }
        }
    }
    Some(vec![at(0.0, base + ADIT_AXIS), q[0], q[18]])
}

/// 崖の坑道：半径・床から軸までの高さ・平らな所の長さ（入り口の岩を抜けるまで）
const ADIT_R: f64 = 1.9;
const ADIT_AXIS: f64 = 1.6;
const ADIT_IN: f64 = 3.8;

/// 崖の面の坑道の入り口：岩の塊に、通りへ開いた穴と木の枠。奥はそのまま山の中の坑道（dir）へ続く
fn adit_voxels(k: &mut Kit, ox: i64, oz: i64, base: i64, low: i64, door: (i64, i64), dir: (f64, f64)) {
    let e = LOT as i64 - 1;
    k.fill(ox as f64, low as f64, oz as f64, (ox + e) as f64, (base + 5) as f64, (oz + e) as f64, "rock");
    let (cx, cz) = (ox + 2, oz + 2);
    // 坑道の通る所
    for x in ox..=ox + e {
        for z in oz..=oz + e {
            let (a, b) = ((x - cx) as f64, (z - cz) as f64);
            let s = (a * dir.0 + b * dir.1).max(0.0);
            let side = (a - s * dir.0).hypot(b - s * dir.1);
            for y in base..=base + 3 {
                if side.hypot(y as f64 + 0.5 - base as f64 - ADIT_AXIS) < ADIT_R {
                    k.clear(x as f64, y as f64, z as f64, x as f64, y as f64, z as f64);
                }
            }
        }
    }
    // 通りから真ん中まで（幅 3 m）
    for d in 0..=2 {
        for s in -1..=1i64 {
            let (x, z) = if door.0 != 0 { (if door.0 > 0 { ox + e - d } else { ox + d }, cz + s) } else { (cx + s, if door.1 > 0 { oz + e - d } else { oz + d }) };
            k.clear(x as f64, base as f64, z as f64, x as f64, (base + 2) as f64, z as f64);
            if d == 0 {
                k.fill(x as f64, (base + 3) as f64, z as f64, x as f64, (base + 3) as f64, z as f64, "wood");
            }
        }
        if d == 0 {
            for s in [-2, 2] {
                let (x, z) = if door.0 != 0 { (if door.0 > 0 { ox + e } else { ox }, cz + s) } else { (cx + s, if door.1 > 0 { oz + e } else { oz }) };
                k.fill(x as f64, base as f64, z as f64, x as f64, (base + 3) as f64, z as f64, "wood");
            }
        }
    }
    k.light(cx, base + 4, cz, &LightOpt { color: Some([1.0, 0.8, 0.5]), name: Some("坑道の明かり".into()), ..Default::default() });
}

/// 家 1 軒（Kit のセル）。ox, oz：区画の角（クラスターの原点から）、base：床の高さ、low：土台の下
#[allow(clippy::too_many_arguments)]
fn house_voxels(k: &mut Kit, ox: i64, oz: i64, base: i64, low: i64, stories: i64, wall: &str, rng: &mut Rng, style: &str, door: Option<(i64, i64)>,
                balcony: bool, church: bool) {
    let s = LOT as i64;
    let (x0, x1, z0, z1) = (ox as f64, (ox + s - 1) as f64, oz as f64, (oz + s - 1) as f64);
    let bf = base as f64;
    if low < base {
        k.fill(x0, low as f64, z0, x1, bf - 1.0, z1, wall); // 土台（坂の低い所まで）
    }
    let top = (base + 3 * stories) as f64;
    // 床の板は扉の下（扉と同じ高さに置くと、床が扉の下半分をふさぐ）
    k.shell(x0, bf - 1.0, z0, x1, top - 1.0, z1, wall, Side::Mat(wall.into()), Side::Wall);
    k.clear(x0 + 1.0, bf, z0 + 1.0, x1 - 1.0, top - 2.0, z1 - 1.0);
    let roof = if style == "santorini" { wall } else { "clay" };
    k.fill(x0, top, z0, x1, top, z1, roof);
    if style == "cuenca" {
        k.fill(x0 + 1.0, top + 1.0, z0 + 1.0, x1 - 1.0, top + 1.0, z1 - 1.0, roof);
    }
    // 窓（階ごと）と扉
    let accent = if style == "santorini" { mats::ALU_BLUE } else { "wood" };
    for f in 0..stories {
        let y = (base + 1 + 3 * f) as f64;
        for xx in [x0 + 1.0, x1 - 1.0] {
            k.paint("glass", xx, y, z0, xx, y, z0, None);
            k.paint("glass", xx, y, z1, xx, y, z1, None);
        }
    }
    let (dx, dz) = door.unwrap_or((0, 0));
    if dz != 0 {
        let zz = if dz > 0 { z1 } else { z0 };
        k.door(x0 + 2.0, bf, zz, x0 + 2.0, bf + 1.0, zz);
        k.fill(x0 + 1.0, bf + 2.0, zz, x0 + 3.0, bf + 2.0, zz, accent);
    } else if dx != 0 {
        let xx = if dx > 0 { x1 } else { x0 };
        k.door(xx, bf, z0 + 2.0, xx, bf + 1.0, z0 + 2.0);
        k.fill(xx, bf + 2.0, z0 + 1.0, xx, bf + 2.0, z0 + 3.0, accent);
    }
    if balcony {
        // 谷へ張り出すバルコニー（クエンカの宙づりの家）：上の階の外向き（+z）に木の床と手すり
        let y = top - 3.0;
        k.fill(x0, y, z1 + 1.0, x1, y, z1 + 1.0, "wood");
        k.fill(x0, y + 1.0, z1 + 1.0, x0, y + 1.0, z1 + 1.0, "wood");
        k.fill(x1, y + 1.0, z1 + 1.0, x1, y + 1.0, z1 + 1.0, "wood");
    }
    if church {
        let (cx, cz) = (x0 + 2.0, z0 + 2.0);
        k.dome(cx, top + 1.0, cz, 2.0, mats::ALU_BLUE, 1.0);
        k.fill(cx, top + 4.0, cz, cx, top + 5.0, cz, mats::ALU_WHITE);
    }
    if rng.random() < 0.3 {
        k.light(ox + 2, base + 2, oz + 2, &LightOpt { name: Some("家の明かり".into()), ..Default::default() });
    }
}

/// 扉の下の面と、その前の通りの段差の上限（歩いて越えられる）
const DOOR_STEP: f64 = 0.62;
/// 家の中を削る半径（内のり 3 × 3 m の角まで。壁 1 m の中に収まる）
pub const ROOM_R: f64 = 2.12;

/// 場の良さ 1 あたりの、落差に換算した点（m）
const SUIT: f64 = 12.0;

/// 惑星 pl の崖の町（City のリスト）
pub fn generate(cities: &[City], pl: &Planet, pi: usize, seed: &str, g: &mut GenCtx) -> Vec<City> {
    if pl.radius < 3000.0 || air_pressure(pl) <= 0.0 {
        return vec![];
    }
    let pc = pl.center;
    let mut avoid: Vec<V3> = cities.iter().filter(|c| c.host == pi && c.kind == "surface").map(|c| unit(sub(c.x, pc))).collect();
    let up_s = sub(g.spawn, pc);
    if norm(up_s) > 1e-6 {
        avoid.push(unit(up_s));
    }
    let mut rng = rng_of(&format!("cliff|{seed}"));
    let mut sites = find_sites(pl, &avoid, &mut rng);
    // 崖の形の良さ（落差）に、ほかの町と同じ場の重み付きの和（水・孤立・鉱床）を足して並べ直す
    if let Some(rg) = region::of(pl) {
        for s in sites.iter_mut() {
            s.score += SUIT * potential::suit_at(&rg.field, &rg.layers, s.d, &potential::CLIFF);
        }
        sites.sort_by(|a, b| b.score.total_cmp(&a.score));
    }
    // 海の崖と谷の縁を交互に（どちらかが無ければある方から）
    let mut sea_s: std::collections::VecDeque<Site> = sites.iter().filter(|s| s.style == "santorini").cloned().collect();
    let mut gorge: std::collections::VecDeque<Site> = sites.iter().filter(|s| s.style == "cuenca").cloned().collect();
    let mut order = vec![];
    while !sea_s.is_empty() || !gorge.is_empty() {
        if let Some(s) = sea_s.pop_front() {
            order.push(s);
        }
        if let Some(s) = gorge.pop_front() {
            order.push(s);
        }
    }
    let mut out = vec![];
    for (n, site) in order.iter().enumerate() {
        if out.len() >= MAX_TOWNS {
            break;
        }
        if g.in_mega(site.d, pl.radius) {
            continue;
        }
        let mut srng = rng_of(&format!("cliff|{seed}|{n}"));
        let mut c = City::new(&format!("{}{}-c{}", pl.id, pi, n), "", "surface", pi);
        if !build(&mut c, pl, site, &mut srng) {
            continue;
        }
        let base = base_name(&name_of(&mut srng, g.used_names, false));
        let mut name = base + if site.style == "santorini" { "白浜" } else { "崖町" };
        if g.used_names.contains(&name) {
            name += &srng.integers(2, 99).to_string();
        }
        g.used_names.insert(name.clone());
        c.name = name;
        c.region = if site.style == "santorini" { "coast".into() } else { region_of(&c, pl) };
        c.home = pi;
        out.push(c);
    }
    out
}

/// 崖の町を組み立てる。区画が少なすぎれば false
pub fn build(city: &mut City, pl: &Planet, site: &Site, rng: &mut Rng) -> bool {
    // いくつか育てて、いちばん実物らしい配置を使う。どれも低ければ作らない
    let mut best: Option<(f64, M3, f64, i64, Grown, HashMap<(i64, i64), &'static str>)> = None;
    for _ in 0..TRIES {
        let (fr, r0, nl, grown) = grow(pl, site, rng);
        if grown.len() < 40 {
            continue;
        }
        let role = layout(site.style, &grown, nl);
        let sc = scenic(site.style, &grown, &role);
        if best.as_ref().map_or(true, |b| sc > b.0) {
            best = Some((sc, fr, r0, nl, grown, role));
        }
    }
    let Some((sc, fr, r0, nl, grown, role)) = best else { return false };
    if sc < MIN_SCENIC {
        return false;
    }
    let mut role = role;
    // 鉱山の町：上の平らな所を櫓の置き場に空ける
    let yard = if site.mine { yard_of(&grown, &role) } else { None };
    if let Some((i, j)) = yard {
        for a in -1..=1 {
            for b in -1..=1 {
                role.insert((i + a, j + b), "yard");
            }
        }
        link(&grown, &mut role, nl / 2);
    }
    city.scenic = sc;
    let style = site.style;
    let st = style_of(style);
    city.stype = "cliff".into();
    city.style = style.into();
    let pc = pl.center;
    city.x = madd(pc, site.d, r0);
    city.r = crate::util::v3::eye();
    city.f = Some(fr);
    city.blocks = vec![];
    city.links = vec![];
    city.stairs = vec![];
    let pit = if site.mine { pit_of(pl, city, fr, r0, &grown, &mut role) } else { None };
    let ways = paths(city, pl, fr, r0, &grown, &role, style);
    // 店の区画（広場の隅）。店の建物でふさがるので、こちらを向く扉は付けない
    let shop_at = (nl / 2 - 1, nl / 2 - 1);
    // 家：5×5 区画ごとにまとめる
    let houses: Vec<(i64, i64)> = grown.keys.iter().filter(|k| role[k] == "house").cloned().collect();
    let n_church = (houses.len() / 60).max(1);
    let church_at: HashSet<usize> =
        if houses.is_empty() { HashSet::new() } else { choice_noreplace(rng, houses.len(), n_church.min(houses.len())).into_iter().collect() };
    let mut clusters: BTreeMap<(i64, i64), Vec<CliffHouse>> = BTreeMap::new();
    let mut galleries: Vec<(V3, V3)> = vec![];
    // 崖の面の、通りに面した区画の 1 割ほどは坑道の入り口（鉱山の町）
    let adit_max = if site.mine { (houses.len() / 25).max(2) } else { 0 };
    let mut halls: Vec<V3> = vec![];
    let mut bores_at_doors = vec![];
    for (hn, &(i, j)) in houses.iter().enumerate() {
        let v = &grown.map[&(i, j)];
        let nb: Vec<((i64, i64), Option<&str>)> = NB4.iter().map(|&(di, dj)| ((di, dj), role.get(&(i + di, j + dj)).copied())).collect();
        // 扉の前の通りの高さ（折り返し階段なら踊り場のどれか）のうち、y にいちばん近いもの
        let level = |d: (i64, i64), y: f64| {
            let p = ways.get(&(i + d.0, j + d.1))?;
            // 床は 1 m 刻み。扉の前との段差が WALK までの所だけ
            p.thresholds((-d.0, -d.1)).into_iter().map(|(_, a, b)| (((a + b) / 2.0).round(), a, b)).filter(|(h, a, b)| h - a <= DOOR_STEP && b - h <= DOOR_STEP)
                .map(|x| x.0).filter(|h| *h > v.lo - 2.0 && *h < v.hi + 3.0).min_by(|a, b| (a - y).abs().total_cmp(&(b - y).abs()))
        };
        // 崖の面：低い側に建て、背中は崖に埋める（段々に重なる。土台の柱にしない）。ほかは区画のいちばん高い所
        let want = if v.hi - v.lo > LOT { v.lo + 1.5 } else { v.hi + 0.1 };
        // 扉は通り・階段・広場に面した側。床は扉の前の通りの高さに合わせる（合わせないと入れない）
        let face = nb.iter().filter(|x| matches!(x.1, Some("street" | "stair" | "plaza")) && (i + x.0 .0, j + x.0 .1) != shop_at).filter_map(|x| Some((x.0, level(x.0, want)?)))
            .min_by(|a, b| (a.1 - want).abs().total_cmp(&(b.1 - want).abs()));
        let mut door = face.map(|x| x.0);
        let mut base = face.map_or(want.ceil(), |x| x.1.round()) as i64;
        let mut stories = rng.integers(st.stories.0, st.stories.1 + 1);
        if style == "cuenca" && v.edge {
            stories += 1;
        }
        if v.hi - v.lo > LOT {
            stories = stories.max(4.min(((v.hi - base as f64) / 3.0).ceil() as i64)); // 区画の上の縁まで届く（家の列の間に崖が見えない）
        }
        // 坑道：通りから入り、山の中の広間まで続く。続けられない所には作らない
        let l = v.gx.hypot(v.gz).max(1e-9);
        let dir = (v.gx / l, v.gz / l);
        let mut adit = None;
        if halls.len() < adit_max && v.hi - v.lo > 0.8 * LOT {
            for (d, _) in &nb {
                let Some(h) = level(*d, v.lo + 1.0) else { continue };
                if d.0 as f64 * dir.0 + d.1 as f64 * dir.1 > 0.5 {
                    continue; // 山側から入る形
                }
                let Some(t) = tunnel(pl, city, fr, r0, &grown, (i, j), h.round(), dir) else { continue };
                let end = t[2];
                if halls.iter().any(|q| norm(sub(*q, end)) < 9.0) {
                    continue;
                }
                (door, base, adit) = (Some(*d), h.round() as i64, Some(dir));
                let up = unit(end);
                city.bores.extend(t.windows(2).map(|w| (w[0], w[1], ADIT_R)));
                city.bores.push((madd(end, up, 1.2), madd(end, up, 1.3), 3.6));
                // 近い広間どうしをつなぐ
                if let Some(q) = halls.iter().min_by(|a, b| norm(sub(**a, end)).total_cmp(&norm(sub(**b, end)))) {
                    let run = norm(sub(*q, end));
                    if run < 90.0 && (norm(*q) - norm(end)).abs() < 0.45 * run && mine::covered(pl, end, *q, ADIT_R) {
                        city.bores.push((end, *q, ADIT_R));
                        galleries.push((end, *q));
                    }
                }
                galleries.push((t[1], end));
                halls.push(end);
                break;
            }
        }
        // 家の中と扉の前に出る地面を削る
        let (x, z) = mid(i, j);
        let at = |x: f64, z: f64| unit(sub(add(add(city.x, scl(fr[0], x)), scl(fr[2], z)), pc));
        if let (None, Some((dx, dz))) = (adit, door) {
            let (dx, dz) = (dx as f64, dz as f64);
            let q: Vec<V3> = [(2.8, -0.6), (2.8, 0.6), (3.6, -0.6), (3.6, 0.6)].iter().map(|(a, t)| at(x + dx * a + dz * t, z + dz * a + dx * t)).collect();
            if ground(pl, &q).0.iter().any(|g| g - r0 > base as f64 + 0.3) {
                let d = at(x + dx * 3.1, z + dz * 3.1);
                bores_at_doors.push((scl(d, r0 + base as f64 + 1.8), scl(d, r0 + base as f64 + 2.0), 1.75));
            }
        }
        if adit.is_none() && door.is_some() && v.hi > base as f64 {
            let d = at(x, z);
            let a = base as f64 + 0.9;
            let b = v.hi.min((base + 3 * stories) as f64 - 1.5).max(a + 0.1);
            city.bores.push((scl(d, r0 + a), scl(d, r0 + b), ROOM_R));
        }
        let lo_ = (v.lo.floor() as i64 - 1).min(base - 2);
        let balcony = adit.is_none() && style == "cuenca" && v.edge && nb[2].1.is_none();
        let wall = st.walls[rng.integers(0, st.walls.len() as i64) as usize].to_string();
        let seed = rng.integers(0, 1 << 30);
        clusters.entry((i.div_euclid(CLUSTER), j.div_euclid(CLUSTER))).or_default().push(CliffHouse {
            i,
            j,
            base,
            lo: lo_,
            stories,
            wall,
            door,
            balcony,
            church: adit.is_none() && !site.mine && church_at.contains(&hn),
            adit,
            seed,
        });
    }
    city.bores.extend(bores_at_doors);
    for (a, b) in galleries {
        mine::frames(city, pl, &mine::along(&[a, b], 5.0, 8.0));
    }
    let cl = CLUSTER as f64 * LOT;
    for ((ci, cj), hs) in clusters {
        let ox = ci as f64 * cl - HALF;
        let oz = cj as f64 * cl - HALF;
        let y0 = hs.iter().map(|h| h.lo).min().unwrap_or(0);
        city.blocks.push(BlockEntry {
            bld: -1,
            kind: BlockKind::Cliff { houses: hs, ox, oz, y0, style: style.into() },
            origin: Some(add(scl(fr[0], ox + cl / 2.0), scl(fr[2], oz + cl / 2.0))),
            radius: cl * 0.75 + 10.0,
        });
    }
    if let Some(m) = pit {
        mine::place(city, pl, m);
    }
    if let Some((i, j)) = yard {
        let (x, z) = ((i as f64 + 0.5) * LOT - HALF, (j as f64 + 0.5) * LOT - HALF);
        city.blocks.push(BlockEntry { bld: -1, kind: BlockKind::Lazy { kind: "hoist".into(), x, z, yaw: 0.0, seed: 1 },
                                      origin: Some(add(scl(fr[0], x), scl(fr[2], z))), radius: 24.0 });
    }
    if style == "santorini" {
        harbor(city, pl, fr, &grown);
    }
    // 広場に店と住民
    let k0 = shop_at;
    let (x, z) = mid(k0.0, k0.1);
    let wall = st.walls[rng.integers(0, st.walls.len() as i64) as usize];
    // 町の家と同じ作り：白い壁に平らな屋根と青い横木、または瓦の屋根
    let look = if style == "santorini" {
        shopfront::Look { wall, floor: wall, lintel: mats::ALU_BLUE, roof: Roof::Flat(wall) }
    } else {
        shopfront::Look { wall, floor: "wood", lintel: "wood", roof: Roof::Tier("clay") }
    };
    let low = r0 + ways.get(&k0).map_or(0.0, |p| p.slabs.iter().map(|s| s.top).fold(0.0, f64::max)) + 0.02;
    shopfront::stand(city, pl, rng, add(add(city.x, scl(fr[0], x)), scl(fr[2], z)), fr[2], &look, (2, 2), low, 0, "trader");
    for &(i, j) in grown.keys.iter().step_by(9) {
        if matches!(role[&(i, j)], "street" | "plaza") {
            let v = &grown.map[&(i, j)];
            let q = add(add(city.x, scl(fr[0], (i as f64 + 0.5) * LOT - HALF)), scl(fr[2], (j as f64 + 0.5) * LOT - HALF));
            let dq = unit(sub(q, pc));
            let wander = rng.uniform(1.5, 3.0);
            let pos = sub(madd(pc, dq, r0 + v.hi), city.x);
            citylife::add_npc(city, rng, "citizen", pos, fr[0], dq, -1, wander);
        }
    }
    blockify::extract(city);
    city.finish();
    city.radius = city.radius.max(blockify::extent(city) + 1.0);
    city.lots = grown.len();
    true
}

/// 5×5 区画の家並み → (ボクセル, 原点（街ローカル）, 回転（列が軸）, セルの大きさ, 名前)
pub fn realize(city: &City, bl: &BlockEntry) -> Option<(Vec<Vox>, V3, M3, f64, String)> {
    let BlockKind::Cliff { houses, ox, oz, y0, style } = &bl.kind else { return None };
    let fr = city.f.unwrap_or_else(crate::util::v3::eye);
    let mut k = Kit::new();
    let mut worn = Rng::new(houses.first().map_or(0, |h| h.seed) + 7);
    for h in houses {
        let hx = round_i((h.i as f64 * LOT - HALF) - ox);
        let hz = round_i((h.j as f64 * LOT - HALF) - oz);
        let mut rng = Rng::new(h.seed);
        if let Some(dir) = h.adit {
            adit_voxels(&mut k, hx, hz, h.base - y0, h.lo.min(h.base - 1) - y0, h.door.unwrap_or((0, 1)), dir);
            continue;
        }
        house_voxels(&mut k, hx, hz, h.base - y0, h.lo - y0, h.stories, &h.wall, &mut rng, style, h.door, h.balcony, h.church);
    }
    let mut v = k.voxels();
    super::settlements::crumble(&mut v, city.decay, &mut worn);
    if v.is_empty() {
        return None;
    }
    let v = anchored(&v, 3);
    let rot: M3 = [[fr[0][0], fr[1][0], fr[2][0]], [fr[0][1], fr[1][1], fr[2][1]], [fr[0][2], fr[1][2], fr[2][2]]];
    let org = add(add(scl(fr[0], *ox), scl(fr[1], *y0 as f64)), scl(fr[2], *oz));
    Some((v, org, rot, 1.0, "家並み".into()))
}
