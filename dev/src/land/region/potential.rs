//! 重み付きの合成場（X-53）：場所の良さと移動の費用を、いくつもの場（傾き・水・肥沃さ・鉱脈・油田・聖地・隔離・国境…）の
//! 重み付きの和 1 つで決める。町の種類や道の種類の違いは、重みの表だけで表す。
//!
//! - 点の場（At）：町・鉱山・リグなどを置く良さ
//! - 辺の場（On）：道・線路を通す費用（m で数える）
//! - 地区の場（Lot）：大都市を置く場所の点数（小さいほど良い）

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use rayon::prelude::*;

use crate::core::planet::{value_noise, Planet};
use crate::land::city::util::rng_of;
use crate::land::megalopolis::np::dot;
use crate::util::v3::{scl, V3};

use super::field::Field;

/// 場の値 x と重み w の和。すべての良さ・費用はこの 1 つの関数で決める
pub fn blend<const N: usize>(x: &[f64; N], w: &[f64; N]) -> f64 {
    x.iter().zip(w).map(|(x, w)| x * w).sum()
}

const fn mix<const N: usize>(v: &[(usize, f64)]) -> [f64; N] {
    let mut w = [0.0; N];
    let mut i = 0;
    while i < v.len() {
        w[v[i].0] = v[i].1;
        i += 1;
    }
    w
}

/// 点の場
#[derive(Clone, Copy, Debug)]
#[repr(usize)]
pub enum At {
    One,
    /// 傾き：となりとの高さの差 60 m で 1
    Slope,
    /// 高さ：400 m で 1
    Height,
    River,
    Sea,
    /// 山のふもと
    Foot,
    /// 肥沃さ 0..1（平らで暖かく、水のある所）
    Fertile,
    /// 鉱脈 0..1（岩の出た山の中）
    Ore,
    /// 油田 0..1（点の山）
    Oil,
    /// 聖地 0..1（名所のまわり）
    Holy,
    /// 隔離 0..1（まわりとの標高差・視線の通りにくさ）
    Isolation,
    /// 水の深さ：20 m で 1
    Depth,
    /// 国境の上
    Border,
    /// 国境の関所
    Gate,
    Noise,
}
pub const AT: usize = 15;
pub type AtMix = [f64; AT];

/// ふつうの町：平らで、水と肥えた土地のそば
pub const TOWN: AtMix = mix(&[(At::One as usize, 0.8), (At::Slope as usize, -1.0), (At::Height as usize, -1.0), (At::River as usize, 0.8), (At::Sea as usize, 0.5),
    (At::Foot as usize, 0.6), (At::Fertile as usize, 0.4), (At::Border as usize, -0.4), (At::Noise as usize, 0.3)]);
/// 鉱山の町：鉱脈だけを見る
pub const MINE: AtMix = mix(&[(At::Ore as usize, 1.0), (At::Noise as usize, 0.1)]);
/// 秘境の村：とにかく隔たった所。傾きは少し嫌う
pub const HIDDEN: AtMix = mix(&[(At::Isolation as usize, 2.0), (At::Slope as usize, -0.7), (At::Holy as usize, 0.6), (At::Noise as usize, 0.1)]);
/// 海上リグ：水の深さは見ない。油田の山だけ
pub const RIG: AtMix = mix(&[(At::Oil as usize, 10.0)]);
/// 国境の町：国境は避けるが、関所の前だけはとても良い
pub const BORDER: AtMix = mix(&[(At::Border as usize, -10.0), (At::Gate as usize, 20.0), (At::Slope as usize, -0.5)]);
/// 崖の町：傾きは気にせず、水と眺めだけ
pub const CLIFF: AtMix = mix(&[(At::Sea as usize, 3.0), (At::River as usize, 2.0), (At::Isolation as usize, 0.5), (At::Ore as usize, 1.5)]);

/// 辺の場
#[derive(Clone, Copy, Debug)]
#[repr(usize)]
pub enum On {
    /// 長さ（m）
    Len,
    /// 長さ × (勾配 ÷ 8%)²
    Grade2,
    /// 途中の地面の凹凸（m）
    Rough,
    /// 長さ × 途中の凹凸（m）
    Earth,
    /// 長さ × 標高（m）
    High,
    /// 上り下り（m）
    Climb,
    /// 坂の上限を越えた上り下り（m）
    Over,
    /// 川を渡る（1 回）
    Cross,
    /// 入り江・湖の上（1 回）
    Inlet,
    /// 水の上の長さ（m）
    Wet,
    /// 関所でない所で国境を越える（1 回）
    Border,
    /// 名所の中の長さ（m）
    Landmark,
    /// 町の中の長さ（m）
    Town,
    /// トンネル・橋と高架・切り通しと盛り土の長さ（m）
    Tunnel,
    Bridge,
    Cut,
    /// 曲がった角（rad）
    Turn,
}
pub const ON: usize = 17;
pub type OnMix = [f64; ON];

/// 街道
pub const ROAD: OnMix = mix(&[(On::Len as usize, 1.0), (On::Grade2 as usize, 1.0), (On::Rough as usize, 4.0), (On::Inlet as usize, 4000.0),
    (On::Border as usize, 30000.0), (On::Landmark as usize, 3.0)]);

/// 大都市の場所の点数の元（小さいほど良い）
#[derive(Clone, Copy, Debug)]
#[repr(usize)]
pub enum Lot {
    /// まわりの起伏（m）
    Relief,
    Wet,
    /// 育った集落の大きさ 0..1
    Size,
    Coast,
    Mine,
    /// 出現地点からの距離（m）
    Dist,
    /// いちばん近い大都市までの距離（m）
    City,
}
pub const LOT: usize = 7;
pub type LotMix = [f64; LOT];

/// 大都市の種類ごとの重み。hamlet：育った集落の場所か（でなければ適当に選んだ候補）。first：1 つ目の工業地帯か
pub fn site_mix(kind: &str, hamlet: bool, first: bool) -> LotMix {
    use Lot::*;
    if !hamlet {
        let c = match kind {
            "tokyo" => -50.0,
            "newyork" => -70.0,
            _ => -90.0,
        };
        return mix(&[(Relief as usize, 1.0), (Wet as usize, 300.0), (Dist as usize, 0.004), (Coast as usize, c)]);
    }
    match (kind, first) {
        ("tokyo", _) => mix(&[(Relief as usize, 0.4), (Wet as usize, 150.0), (Size as usize, -250.0)]),
        ("newyork", _) => mix(&[(Relief as usize, 0.6), (Wet as usize, 150.0), (Size as usize, -120.0), (Coast as usize, -120.0)]),
        // 工業地帯：1 つ目は臨海（原料を船で）、2 つ目は鉱山・鉄道のそばの内陸
        (_, true) => mix(&[(Relief as usize, 1.0), (Wet as usize, 300.0), (Size as usize, -40.0), (Coast as usize, -260.0), (Mine as usize, -30.0), (City as usize, 0.004)]),
        _ => mix(&[(Relief as usize, 1.0), (Wet as usize, 300.0), (Size as usize, -40.0), (Coast as usize, -20.0), (Mine as usize, -90.0), (City as usize, 0.004)]),
    }
}

/// 国の数（出発点のある大陸などの広い陸地に、都を散らす）
const REALMS: usize = 5;
/// 都どうしの間の下限（m）
const REALM_GAP: f64 = 9000.0;
/// 国にする陸地の広さの下限（格子の点の数）
const REALM_LAND: usize = 900;
/// 国の無い所
pub const NO_REALM: u8 = u8::MAX;
/// 関所にできる坂の上限
const GATE_SLOPE: f64 = 0.14;
/// 油田の数
const OILS: usize = 4;
/// 隔離を見る範囲（格子の歩数）
const SIGHT: usize = 4;

/// 国境の関所：国 a の側の点・国 b の側の点・辺
#[derive(Clone, Copy, Debug)]
pub struct Gate {
    pub a: usize,
    pub b: usize,
    pub edge: usize,
}

/// 惑星の全体の場
pub struct Layers {
    pub at: Vec<[f64; AT]>,
    pub on: Vec<[f64; ON]>,
    /// 点ごとの国（NO_REALM は無し）
    pub realm: Vec<u8>,
    pub gates: Vec<Gate>,
    /// 油田の山の点
    pub oil: Vec<usize>,
}

impl Layers {
    /// 点 i の、町の種類 w にとっての良さ
    pub fn suit(&self, i: usize, w: &AtMix) -> f64 {
        blend(&self.at[i], w)
    }

    /// 辺 e を通る費用（m）
    pub fn cost(&self, e: usize, w: &OnMix) -> f64 {
        blend(&self.on[e], w)
    }

    pub fn new(pl: &Planet, f: &Field) -> Layers {
        let g = &f.grid;
        let n = g.d.len();
        let mut rng = rng_of(&format!("region|{}|{}|{}", pl.id, pl.seed, pl.radius.round()));
        let noise: Vec<f64> = (0..n).map(|_| rng.random()).collect();
        let clim = pl.clim(&g.d, &g.h);
        let b = |x: bool| x as u8 as f64;
        let wave = |i: usize, size: f64, k: i64| value_noise(scl(g.d[i], pl.radius / size), pl.seed.wrapping_mul(31).wrapping_add(k));
        let iso: Vec<f64> = (0..n).into_par_iter().map(|i| if g.water[i] { 0.0 } else { isolation(f, i) }).collect();
        let holy = holiness(f);
        let mut on: Vec<[f64; ON]> = (0..f.ends.len()).map(|e| {
            let (a, c) = f.ends[e];
            let l = f.len[e];
            let mut x = [0.0; ON];
            x[On::Len as usize] = l;
            x[On::Grade2 as usize] = l * ((g.h[a] - g.h[c]).abs() / l / 0.08).powi(2);
            x[On::Rough as usize] = f.rough[e];
            x[On::Cross as usize] = b(f.cross[e]);
            x[On::Inlet as usize] = b(f.inlet[e]);
            x[On::Landmark as usize] = l * b(f.landmark[a] || f.landmark[c]);
            x
        }).collect();
        let (realm, gates) = realms(pl, f, &on);
        let mut edge = vec![false; n];
        for (e, &(a, c)) in f.ends.iter().enumerate() {
            if realm[a] != realm[c] && realm[a] != NO_REALM && realm[c] != NO_REALM && !g.water[a] && !g.water[c] {
                edge[a] = true;
                edge[c] = true;
                on[e][On::Border as usize] = b(!gates.iter().any(|q| q.edge == e));
            }
        }
        let mut at: Vec<[f64; AT]> = (0..n).map(|i| {
            let rock = band(f.relief[i], 35.0, 60.0, 140.0, 190.0);
            let warm = band(clim[i][0], 0.0, 0.25, 0.85, 1.3);
            let flat = (1.0 - f.relief[i] / 40.0).max(0.0);
            let wet = if f.by_river[i] { 1.0 } else { 0.55 };
            let mut x = [0.0; AT];
            x[At::One as usize] = 1.0;
            x[At::Slope as usize] = f.relief[i] / 60.0;
            x[At::Height as usize] = g.h[i].max(0.0) / 400.0;
            x[At::River as usize] = b(f.by_river[i]);
            x[At::Sea as usize] = b(f.by_sea[i]);
            x[At::Foot as usize] = b(f.foot[i]);
            if !g.water[i] {
                x[At::Fertile as usize] = flat * warm * wet * (0.6 + 0.8 * wave(i, 5200.0, 1)).min(1.0);
                x[At::Ore as usize] = rock * ((wave(i, 3400.0, 2) - 0.35) / 0.4).clamp(0.0, 1.0);
                x[At::Isolation as usize] = iso[i];
            }
            x[At::Holy as usize] = holy[i];
            x[At::Depth as usize] = g.depth[i].max(0.0) / 20.0;
            x[At::Border as usize] = b(edge[i]);
            x[At::Noise as usize] = noise[i];
            x
        }).collect();
        for q in &gates {
            at[q.a][At::Gate as usize] = 1.0;
            at[q.b][At::Gate as usize] = 1.0;
        }
        let oil = oils(pl, f);
        for &i in &oil {
            at[i][At::Oil as usize] = 1.0;
            for &(j, _) in &f.adj[i] {
                at[j as usize][At::Oil as usize] = at[j as usize][At::Oil as usize].max(0.4);
            }
        }
        Layers { at, on, realm, gates, oil }
    }
}

/// a..b で 0→1、c..d で 1→0
fn band(x: f64, a: f64, b: f64, c: f64, d: f64) -> f64 {
    ((x - a) / (b - a)).min((d - x) / (d - c)).clamp(0.0, 1.0)
}

/// 点 i のまわり SIGHT 歩の、標高差と、高い所にふさがれる向きの割合（0..1）
fn isolation(f: &Field, i: usize) -> f64 {
    let g = &f.grid;
    let (mut diff, mut shut) = (0.0, 0.0);
    let k = f.adj[i].len().max(1) as f64;
    for &(j, _) in &f.adj[i] {
        // となりの点 j の向きへまっすぐ進み、途中のいちばん高い所を見る
        let (mut a, mut b) = (i, j as usize);
        let (mut top, mut sum) = (f64::MIN, 0.0f64);
        for s in 1..=SIGHT {
            top = top.max((g.h[b] - g.h[i]) / s as f64);
            sum = sum.max((g.h[b] - g.h[i]).abs());
            let go = |c: usize| {
                let u = [g.d[b][0] - g.d[a][0], g.d[b][1] - g.d[a][1], g.d[b][2] - g.d[a][2]];
                let v = [g.d[c][0] - g.d[b][0], g.d[c][1] - g.d[b][1], g.d[c][2] - g.d[b][2]];
                dot(u, v)
            };
            let Some(&(c, _)) = f.adj[b].iter().max_by(|x, y| go(x.0 as usize).total_cmp(&go(y.0 as usize)).then(y.0.cmp(&x.0))) else { break };
            (a, b) = (b, c as usize);
        }
        diff += (sum / 150.0).min(1.0);
        shut += (top / 40.0).clamp(0.0, 1.0);
    }
    0.5 * diff / k + 0.5 * shut / k
}

/// 名所のまわり（名所の中は 0。町を作らない所なので）
fn holiness(f: &Field) -> Vec<f64> {
    let n = f.grid.d.len();
    let mut out = vec![0.0; n];
    let mut ring: Vec<usize> = (0..n).filter(|&i| f.landmark[i]).collect();
    for k in 1..=4 {
        let mut next = vec![];
        for i in ring {
            for &(j, _) in &f.adj[i] {
                let j = j as usize;
                if !f.landmark[j] && out[j] == 0.0 {
                    out[j] = 1.2 - 0.2 * k as f64;
                    next.push(j);
                }
            }
        }
        ring = next;
    }
    out
}

/// 国と関所：広い陸地に都を散らし、都からの移動の費用が釣り合う所（尾根・川になりやすい）を国境にする。
/// となり合う国の組ごとに、都どうしの往来がいちばん安く通る国境の辺 1 つだけを関所にする
fn realms(pl: &Planet, f: &Field, on: &[[f64; ON]]) -> (Vec<u8>, Vec<Gate>) {
    let g = &f.grid;
    let n = g.d.len();
    let lab = g.land_labels();
    let mut size = std::collections::BTreeMap::<i64, usize>::new();
    for l in &lab {
        *size.entry(*l).or_default() += 1;
    }
    let mut rng = rng_of(&format!("realm|{}|{}|{}", pl.id, pl.seed, pl.radius.round()));
    let ok: Vec<usize> = (0..n).filter(|&i| !g.water[i] && !f.landmark[i] && lab[i] >= 0 && size[&lab[i]] >= REALM_LAND && f.relief[i] < 30.0 && g.h[i] < 300.0).collect();
    let mut caps: Vec<usize> = vec![];
    if !ok.is_empty() {
        // 出現地点のいちばん近くの陸に 1 つ目、あとは今までの都からいちばん遠い候補
        caps.push(*ok.iter().max_by(|a, b| g.d[**a][1].total_cmp(&g.d[**b][1]).then(b.cmp(a))).unwrap());
        let pick: Vec<usize> = (0..600).map(|_| ok[rng.integers(0, ok.len() as i64) as usize]).collect();
        while caps.len() < REALMS {
            let far = |i: usize| caps.iter().map(|&c| dot(g.d[c], g.d[i]).clamp(-1.0, 1.0).acos() * pl.radius).fold(f64::INFINITY, f64::min);
            // 出現地点から遠すぎる国は、町の無い所にできるだけなので、近い方を少し選びやすくする
            let sc = |i: usize| far(i) - 0.25 * g.d[i][1].clamp(-1.0, 1.0).acos() * pl.radius;
            let Some(&i) = pick.iter().filter(|&&i| far(i) > REALM_GAP).max_by(|a, b| sc(**a).total_cmp(&sc(**b)).then(b.cmp(a))) else { break };
            caps.push(i);
        }
    }
    let mut realm = vec![NO_REALM; n];
    let mut cost = vec![f64::INFINITY; n];
    let mut heap = BinaryHeap::new();
    for (k, &c) in caps.iter().enumerate() {
        cost[c] = 0.0;
        realm[c] = k as u8;
        heap.push(Reverse((0u64, c as u32)));
    }
    let river = |e: usize| on[e][On::Cross as usize] * 1800.0;
    let mut done = vec![false; n];
    while let Some(Reverse((_, i))) = heap.pop() {
        let i = i as usize;
        if std::mem::replace(&mut done[i], true) {
            continue;
        }
        for &(j, e) in &f.adj[i] {
            let j = j as usize;
            if g.water[j] || done[j] {
                continue;
            }
            let c = cost[i] + blend(&on[e as usize], &ROAD) + river(e as usize);
            if c < cost[j] {
                cost[j] = c;
                realm[j] = realm[i];
                heap.push(Reverse(((c * 1000.0) as u64, j as u32)));
            }
        }
    }
    let mut best = std::collections::BTreeMap::<(u8, u8), (f64, usize)>::new();
    for (e, &(a, b)) in f.ends.iter().enumerate() {
        let (x, y) = (realm[a], realm[b]);
        if x == y || x == NO_REALM || y == NO_REALM || f.inlet[e] || f.landmark[a] || f.landmark[b] || (g.h[a] - g.h[b]).abs() > GATE_SLOPE * f.len[e] {
            continue;
        }
        let c = cost[a] + cost[b] + blend(&on[e], &ROAD);
        let v = best.entry((x.min(y), x.max(y))).or_insert((f64::INFINITY, 0));
        if c < v.0 {
            *v = (c, e);
        }
    }
    let gates = best.values().map(|&(_, e)| Gate { a: f.ends[e].0, b: f.ends[e].1, edge: e }).collect();
    (realm, gates)
}

/// 油田の山：岸から少し沖の、浅い海
fn oils(pl: &Planet, f: &Field) -> Vec<usize> {
    let g = &f.grid;
    let sea = crate::land::city::util::defn_f(pl, "sea_level", 0.0);
    let mut rng = rng_of(&format!("oil|{}|{}|{}", pl.id, pl.seed, pl.radius.round()));
    let open = |i: usize| f.adj[i].iter().all(|x| g.water[x.0 as usize]);
    let mut c: Vec<(f64, usize)> = (0..g.d.len()).filter(|&i| {
        g.water[i] && (g.wl[i] - sea).abs() < 1.0 && g.depth[i] > 8.0 && g.depth[i] < 45.0 && open(i) && f.adj[i].iter().all(|x| open(x.0 as usize))
    }).map(|i| (rng.random() + g.d[i][1].clamp(-1.0, 1.0).acos() * pl.radius / 20000.0, i)).collect();
    c.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let mut out: Vec<usize> = vec![];
    for (_, i) in c {
        if out.iter().all(|&k| dot(g.d[k], g.d[i]) < (6000.0 / pl.radius).cos()) {
            out.push(i);
            if out.len() >= OILS {
                break;
            }
        }
    }
    out
}

/// 地面の上の点から見た、いちばん近い格子の点での良さ（格子の外の細かい候補を比べるとき）
pub fn suit_at(f: &Field, l: &Layers, d: V3, w: &AtMix) -> f64 {
    l.suit(f.grid.nearest(d, None), w)
}
