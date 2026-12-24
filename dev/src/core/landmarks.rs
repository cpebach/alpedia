//! 地形の名所の置き場所を、惑星の種から決める。
//!
//! 惑星の定義の "landmarks"（[{"kind", "name", "radius", "height"}]）のそれぞれに、地形と気候を見て場所を選ぶ：
//! 砂丘は暑く乾いた平地、石灰岩の塔は暖かく湿った浅い海、六角柱の岩場は海岸、峡谷は乾いた土地を流れる川の上、
//! 雪の山脈はいちばん高い山地、段々の湖は山から下る川、というように、その土地にありそうな形だけを置く。
//! 種が違えば場所も変わる。合わなさと出現地点からの遠さの和がいちばん小さい所を選び、
//! 似合う土地がまったく無い種では、その名所は置かない。
//!
//! 段々の湖は、惑星の川（`Shape::river_side` の線）をたどって、山を下る区間の水面を階段に直した物。上の端も下の端も
//! その川につながるので、湖の上には必ず上流の川がある。テプイの滝は、台地の上の池から沢が縁まで流れて落ち、
//! 滝つぼから低い方へ下って川・海（行き止まりなら池）に着く。

use crate::core::planet::{fib_sphere, tangent_frame, EarthData};
use crate::phys::features::{Feature, Kind, Stream, StreamPt};
use crate::phys::shape_api::PlanetShape;
use crate::util::rng::Rng;
use crate::util::v3::{self, V3};
use crate::util::val::as_f64;
use crate::util::{Val, ValExt};

/// 出現地点から名所の縁までの、いちばん近い距離（m）
const NEAR_SPAWN: f64 = 1800.0;
/// 名所どうしの縁の間（m）
const GAP: f64 = 700.0;
/// 遠い名所ほど選ばれにくくする距離の目安（m）：出現地点から行ける所に多く
const REACH: f64 = 26000.0;
/// これより合わない（[`misfit`]）所しか無い名所は置かない
const UNFIT: f64 = 2.5;
/// 川の線とみなすノイズの値（この 3 倍までが川の岸）
const RIVER: f64 = 0.0065;

/// 置く名所の注文
struct Order {
    kind: Kind,
    name: String,
    radius: f64,
    height: f64,
}

/// 候補の土地のようす
#[derive(Clone, Copy, Debug)]
struct Land {
    d: V3,
    h: f64,
    /// まわり（半径の 0.35・0.7・1.0 倍の輪）の高さの平均・ばらつき・陸の割合・海の深さの平均
    mean: f64,
    rough: f64,
    land: f64,
    depth: f64,
    /// 向かい合う点の高さの差から出した、いちばん急な傾き
    slope: f64,
    temp: f64,
    moist: f64,
    /// 中心の川の近さ（川の上で 0）
    river: f64,
}

fn dist(a: V3, b: V3, r: f64) -> f64 {
    v3::dot(a, b).clamp(-1.0, 1.0).acos() * r
}

/// 向き d から地表に沿って t の向きへ m 動いた向き
fn go(d: V3, t: V3, m: f64, r: f64) -> V3 {
    let a = m / r;
    v3::unit(v3::madd(v3::scl(d, a.cos()), t, a.sin()))
}

struct Survey<'a> {
    /// 名所の無い地形
    bare: &'a PlanetShape,
    r: f64,
    sea: f64,
}

impl Survey<'_> {
    fn h(&self, d: &[V3]) -> Vec<f64> {
        self.bare.height0(d).unwrap_or_else(|_| vec![0.0; d.len()])
    }

    fn river(&self, d: &[V3]) -> Vec<f64> {
        let v = self.bare.river_side(d);
        if v.is_empty() { vec![1.0; d.len()] } else { v.into_iter().map(f64::abs).collect() }
    }

    fn look(&self, d: &[V3], radius: f64) -> Vec<Land> {
        const N: usize = 10;
        let mut pts = Vec::with_capacity(d.len() * (N * 3 + 1));
        for q in d {
            let (t1, t2) = tangent_frame(*q);
            pts.push(*q);
            for f in [0.35, 0.7, 1.0] {
                for k in 0..N {
                    let a = std::f64::consts::TAU * k as f64 / N as f64;
                    pts.push(go(*q, v3::add(v3::scl(t1, a.cos()), v3::scl(t2, a.sin())), radius * f, self.r));
                }
            }
        }
        let h = self.h(&pts);
        let h0: Vec<f64> = h.chunks(N * 3 + 1).map(|c| c[0]).collect();
        let cl = self.bare.climate(d, &h0).unwrap_or_else(|_| vec![[0.5, 0.5]; d.len()]);
        let rv = self.river(d);
        h.chunks(N * 3 + 1).enumerate().map(|(i, c)| {
            let n = c.len() as f64;
            let mean = c.iter().sum::<f64>() / n;
            let rough = (c.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / n).sqrt();
            let wet: Vec<f64> = c.iter().filter(|x| **x < self.sea).map(|x| self.sea - x).collect();
            let slope = (0..N / 2).map(|k| (c[1 + N + k] - c[1 + N + k + N / 2]).abs() / (radius * 1.4)).fold(0.0, f64::max);
            Land { d: d[i], h: c[0], mean, rough, land: 1.0 - wet.len() as f64 / n,
                   depth: if wet.is_empty() { 0.0 } else { wet.iter().sum::<f64>() / wet.len() as f64 }, slope, temp: cl[i][0], moist: cl[i][1], river: rv[i] }
        }).collect()
    }
}

/// 目当ての値 x0 から幅 w だけ離れると 1 減る点
fn off(x: f64, x0: f64, w: f64) -> f64 {
    ((x - x0) / w).powi(2)
}
/// lo〜hi の中なら 0、外れるほど（幅 w で 1）大きい
fn out(x: f64, lo: f64, hi: f64, w: f64) -> f64 {
    ((lo - x).max(x - hi).max(0.0) / w).powi(2)
}

/// 種類 k の名所に土地 l がどれだけ合わないか（0 がぴったり。1 を超えると「その土地らしくない」）。向かない所は None
fn misfit(k: Kind, l: &Land) -> Option<f64> {
    let clim = |t: f64, m: f64| off(l.temp, t, 0.22) + off(l.moist, m, 0.35);
    // 向き不向き（ここは条件をゆるめても変えない）
    let ok = match k {
        Kind::KarstSea => l.land < 0.55 && l.h < 1.0 && l.depth < 90.0,
        Kind::Basalt => l.land > 0.25 && l.land < 0.85 && l.h > -3.0 && l.h < 8.0 && l.river > 0.06,
        Kind::Canyon => l.land > 0.97 && l.river < RIVER && l.h > 4.0 && l.h < 330.0,
        Kind::HighMountains => l.land > 0.9,
        Kind::Monolith => l.land > 0.97 && l.river > 0.075,
        Kind::Travertine => l.land > 0.97 && l.river > 0.06 && l.slope > 0.06 && l.h < 500.0,
        _ => l.land > 0.9,
    };
    if !ok {
        return None;
    }
    Some(match k {
        Kind::Tepui => clim(0.85, 0.85) + out(l.mean, 25.0, 260.0, 120.0) + out(l.rough, 0.0, 35.0, 30.0),
        Kind::Pillars => clim(0.55, 0.85) + out(l.mean, 40.0, 320.0, 120.0) + out(l.rough, 8.0, 55.0, 30.0),
        Kind::Travertine => clim(0.62, 0.35) + out(l.slope, 0.12, 0.3, 0.08) + out(l.h, 20.0, 300.0, 100.0),
        Kind::Basalt => off(l.temp, 0.4, 0.25) + out(l.moist, 0.4, 1.0, 0.3) + out(l.slope, 0.02, 0.16, 0.08),
        Kind::DuneLagoons => off(l.temp, 0.75, 0.22) + out(l.moist, 0.0, 0.35, 0.25) + out(l.h, 3.0, 28.0, 15.0) + out(l.rough, 0.0, 9.0, 8.0),
        Kind::CascadeLakes => return None,
        Kind::StarDunes => off(l.temp, 0.88, 0.2) + out(l.moist, 0.0, 0.12, 0.2) + out(l.rough, 0.0, 35.0, 30.0) + out(l.mean, 0.0, 200.0, 120.0),
        Kind::KarstSea => clim(0.78, 0.8) + out(l.land, 0.04, 0.35, 0.12) + out(l.depth, 4.0, 40.0, 25.0),
        // いちばん高い山地（気候は高さで決まる）
        Kind::HighMountains => out(l.mean, 520.0, 1e9, 220.0) + out(l.temp, -1.0, 0.45, 0.3),
        Kind::Canyon => off(l.temp, 0.78, 0.22) + out(l.moist, 0.0, 0.22, 0.2) + out(l.rough, 0.0, 45.0, 40.0),
        Kind::Monolith => off(l.temp, 0.82, 0.2) + out(l.moist, 0.0, 0.3, 0.2) + out(l.rough, 0.0, 14.0, 12.0) + out(l.mean, 5.0, 220.0, 100.0),
    })
}

/// 惑星の定義の "landmarks" を、種 seed の地形 bare（名所の無い地形）に置く
pub fn place(bare: &PlanetShape, e: &EarthData, defs: &[Val], radius: f64, seed: i64) -> Result<Vec<Feature>, String> {
    let mut orders = vec![];
    for f in defs {
        let kname = f.s("kind", "");
        let kind = Kind::from_name(kname).ok_or_else(|| format!("地形の名所の種類 {kname} がありません"))?;
        orders.push(Order { kind, name: f.s("name", kname).to_string(), radius: f.get("radius").and_then(as_f64).ok_or("地形の名所に radius がありません")?,
                            height: f.f("height", 100.0) });
    }
    if orders.is_empty() {
        return Ok(vec![]);
    }
    let sv = Survey { bare, r: radius, sea: e.sea };
    let mut rng = Rng::new(seed.wrapping_mul(6_700_417).wrapping_add(29));
    let mut cand = fib_sphere(14000, (seed % 997) as f64 + 0.5);
    rng.shuffle(&mut cand);
    let h = sv.h(&cand);
    let clim = bare.climate(&cand, &h)?;
    let spawn = crate::core::planet::SPAWN_DIR;
    let vols = bare.volcanoes();
    let mut out: Vec<Feature> = vec![];
    // 場所を選ぶ余地の少ない物から（川・海岸・高い山）
    let rank = |k: Kind| match k {
        Kind::CascadeLakes => 0,
        Kind::HighMountains => 1,
        Kind::Canyon => 2,
        Kind::Basalt => 3,
        Kind::KarstSea => 4,
        Kind::DuneLagoons => 5,
        Kind::StarDunes => 6,
        _ => 7,
    };
    let mut idx: Vec<usize> = (0..orders.len()).collect();
    idx.sort_by_key(|&i| (rank(orders[i].kind), i));
    for i in idx {
        let o = &orders[i];
        let fseed = 11 + i as i64 + (seed % 100_000) * 40;
        let free = |d: V3, r: f64| dist(d, spawn, radius) > r + NEAR_SPAWN && vols.iter().all(|v| dist(d, v.0, radius) > r + v.1) && out.iter().all(|f| dist(d, f.dir, radius) > r + f.radius + GAP);
        if o.kind == Kind::CascadeLakes {
            match cascade(&sv, &cand, &h, &clim, &free) {
                Some((st, base)) => {
                    let (t1, t2) = tangent_frame(st.c);
                    out.push(Feature { kind: o.kind, name: o.name.clone(), dir: st.c, e1: t1, e2: t2, radius: st.reach + 60.0, height: 0.0, seed: fseed,
                                       base, streams: vec![st] });
                }
                None => log::warn!(target: "planet", "「{}」に合う所がありません", o.name),
            }
            continue;
        }
        // 気候だけで大まかに選んでから、まわりを調べる
        let mut pick: Vec<(f64, V3)> = (0..cand.len()).filter_map(|j| {
            let sea_kind = matches!(o.kind, Kind::KarstSea);
            let coast = matches!(o.kind, Kind::Basalt);
            if (sea_kind && !(-70.0..1.0).contains(&h[j])) || (coast && !(-12.0..14.0).contains(&h[j])) || (!sea_kind && !coast && h[j] < e.sea + 1.0) {
                return None;
            }
            if !free(cand[j], o.radius) {
                return None;
            }
            let (t, m) = (clim[j][0], clim[j][1]);
            let c = match o.kind {
                Kind::Tepui => off(t, 0.85, 0.22) + off(m, 0.85, 0.35),
                Kind::Pillars => off(t, 0.55, 0.22) + off(m, 0.85, 0.35),
                Kind::Travertine => off(t, 0.62, 0.22) + off(m, 0.35, 0.35),
                Kind::Basalt => off(t, 0.4, 0.25),
                Kind::DuneLagoons => off(t, 0.75, 0.22) + out_(m, 0.35, 0.25) + out_(h[j], 28.0, 15.0),
                Kind::StarDunes => off(t, 0.88, 0.2) + out_(m, 0.12, 0.2),
                Kind::KarstSea => off(t, 0.78, 0.22) + off(m, 0.8, 0.35),
                Kind::HighMountains => out_(-h[j], -520.0, 220.0),
                Kind::Canyon => off(t, 0.78, 0.22) + out_(m, 0.22, 0.2) + out_(h[j], 250.0, 60.0),
                Kind::Monolith => off(t, 0.82, 0.2) + out_(m, 0.3, 0.2),
                Kind::CascadeLakes => 0.0,
            };
            Some((c + dist(cand[j], spawn, radius) / REACH, cand[j]))
        }).collect();
        pick.sort_by(|a, b| a.0.total_cmp(&b.0));
        // まず 500 か所。どれも合わなければ、残りも調べる
        let mut best: Option<(f64, f64, Land)> = None;
        for part in [&pick[..pick.len().min(500)], &pick[pick.len().min(500)..pick.len().min(4000)]] {
            if best.as_ref().is_some_and(|b| b.1 < 0.6) {
                break;
            }
            let mut dirs: Vec<V3> = part.iter().map(|x| x.1).collect();
            match o.kind {
                Kind::Canyon => dirs = dirs.iter().filter_map(|d| to_river(&sv, *d, 900.0)).filter(|d| free(*d, o.radius)).collect(),
                Kind::Basalt => dirs = dirs.iter().filter_map(|d| to_shore(&sv, *d)).filter(|d| free(*d, o.radius)).collect(),
                _ => {}
            }
            let mut found: Vec<(f64, f64, Land)> = sv.look(&dirs, o.radius).into_iter()
                .filter_map(|l| misfit(o.kind, &l).filter(|m| *m < UNFIT).map(|m| (m + dist(l.d, spawn, radius) / REACH, m, l)))
                .collect();
            found.sort_by(|a, b| a.0.total_cmp(&b.0));
            // 峡谷は、通り抜ける川の上（輪になって閉じた短い川では、削った川がどこから来たのか分からない）
            let found = found.into_iter().find(|x| o.kind != Kind::Canyon || through(&sv, x.2.d, o.radius));
            best = [best, found].into_iter().flatten().min_by(|a, b| a.0.total_cmp(&b.0));
        }
        let Some((_, m, l)) = best else {
            log::warn!(target: "planet", "「{}」に合う所がありません", o.name);
            continue;
        };
        log::info!(target: "planet", "名所「{}」：出現地点から {:.1} km・標高 {:.0} m・気温 {:.2}・湿り気 {:.2}（合わなさ {m:.2}）", o.name,
                   dist(l.d, spawn, radius) / 1000.0, l.h, l.temp, l.moist);
        let (t1, t2) = tangent_frame(l.d);
        let yaw = rng.uniform(0.0, std::f64::consts::TAU);
        let e1 = v3::add(v3::scl(t1, yaw.cos()), v3::scl(t2, yaw.sin()));
        out.push(Feature { kind: o.kind, name: o.name.clone(), dir: l.d, e1, e2: v3::cross(l.d, e1), radius: o.radius, height: o.height, seed: fseed,
                           base: if o.kind == Kind::DuneLagoons { l.mean.clamp(e.sea + 3.0, e.sea + 30.0) } else { l.mean.max(e.sea + 2.0) }, streams: vec![] });
    }
    // 定義の順に戻す
    out.sort_by_key(|f| orders.iter().position(|o| o.name == f.name).unwrap_or(0));
    Ok(out)
}

fn out_(x: f64, hi: f64, w: f64) -> f64 {
    ((x - hi).max(0.0) / w).powi(2)
}

/// d から lim m 以内の、いちばん近い川の線の上の点
fn to_river(sv: &Survey<'_>, d: V3, lim: f64) -> Option<V3> {
    let mut q = d;
    for _ in 0..14 {
        let (t1, t2) = tangent_frame(q);
        let v = sv.bare.river_side(&[q, go(q, t1, 8.0, sv.r), go(q, t2, 8.0, sv.r)]);
        if v.len() < 3 {
            return None;
        }
        if v[0].abs() < 2e-4 {
            return if dist(q, d, sv.r) < lim { Some(q) } else { None };
        }
        let g = [(v[1] - v[0]) / 8.0, (v[2] - v[0]) / 8.0];
        let g2 = (g[0] * g[0] + g[1] * g[1]).max(1e-12);
        let (mut a, mut b) = (-v[0] * g[0] / g2, -v[0] * g[1] / g2);
        let l = a.hypot(b);
        if l > 200.0 {
            a *= 200.0 / l;
            b *= 200.0 / l;
        }
        let l = a.hypot(b).max(1e-9);
        q = go(q, v3::unit(v3::add(v3::scl(t1, a), v3::scl(t2, b))), l, sv.r);
    }
    None
}

/// d のそばの海岸線の上の点（まわり 1.2 km を探す）
fn to_shore(sv: &Survey<'_>, d: V3) -> Option<V3> {
    let (t1, t2) = tangent_frame(d);
    for k in 0..8 {
        let a = std::f64::consts::TAU * k as f64 / 8.0;
        let t = v3::add(v3::scl(t1, a.cos()), v3::scl(t2, a.sin()));
        let ps: Vec<V3> = (0..25).map(|i| go(d, t, i as f64 * 50.0, sv.r)).collect();
        let h = sv.h(&ps);
        for i in 1..ps.len() {
            if (h[i - 1] < sv.sea) != (h[i] < sv.sea) {
                return Some(if h[i] < sv.sea { ps[i - 1] } else { ps[i] });
            }
        }
    }
    None
}

/// 川の線を q から向き sign（±1）へ、step m ごとに n 点たどる（q は含まない）
fn follow(sv: &Survey<'_>, q: V3, sign: f64, step: f64, n: usize) -> Vec<V3> {
    let mut out = Vec::with_capacity(n);
    let mut p = q;
    for _ in 0..n {
        let (t1, t2) = tangent_frame(p);
        let v = sv.bare.river_side(&[p, go(p, t1, 6.0, sv.r), go(p, t2, 6.0, sv.r)]);
        if v.len() < 3 {
            break;
        }
        let g = [(v[1] - v[0]) / 6.0, (v[2] - v[0]) / 6.0];
        let gl = g[0].hypot(g[1]);
        if gl < 1e-7 {
            break;
        }
        // 等高線に沿って進みながら、線からのずれを直す
        let fix = (-v[0] / gl).clamp(-4.0, 4.0);
        let a = -g[1] / gl * sign * step + g[0] / gl * fix;
        let b = g[0] / gl * sign * step + g[1] / gl * fix;
        p = go(p, v3::unit(v3::add(v3::scl(t1, a), v3::scl(t2, b))), a.hypot(b), sv.r);
        out.push(p);
    }
    out
}

/// q を通る川が、半径 lim m の外まで両側へ続くか
fn through(sv: &Survey<'_>, q: V3, lim: f64) -> bool {
    [1.0, -1.0].iter().all(|&s| {
        let line = follow(sv, q, s, 30.0, (lim * 5.0 / 30.0) as usize);
        let Some(k) = line.iter().position(|p| dist(*p, q, sv.r) > lim * 1.1) else { return false };
        sv.bare.height_rw(&line[..=k]).is_ok_and(|v| v.iter().filter(|x| x[1] < -1e8 && x[0] > sv.sea).count() * 20 < k + 1)
    })
}

/// 段々の湖：山から下る川の区間を選び、水面を階段にする。(流れ, 上の端の標高)
fn cascade(sv: &Survey<'_>, cand: &[V3], h: &[f64], clim: &[[f64; 2]], free: &dyn Fn(V3, f64) -> bool) -> Option<(Stream, f64)> {
    const STEP: f64 = 12.0;
    const SIDE: usize = 110; // 片側にたどる点の数
    let spawn = crate::core::planet::SPAWN_DIR;
    let mut pick: Vec<(f64, V3)> = (0..cand.len())
        .filter(|&j| h[j] > 90.0 && h[j] < 600.0 && free(cand[j], 1200.0))
        .map(|j| (off(clim[j][0], 0.45, 0.3) + out(clim[j][1], 0.5, 1.0, 0.3) + out(h[j], 180.0, 500.0, 80.0) + dist(cand[j], spawn, sv.r) / REACH, cand[j]))
        .collect();
    pick.sort_by(|a, b| a.0.total_cmp(&b.0));
    pick.truncate(700);
    let mut best: Option<(f64, Vec<V3>, Vec<f64>)> = None;
    for (c0, d) in pick {
        if best.as_ref().is_some_and(|b| b.0 <= c0) {
            break; // これより良くはならない
        }
        let Some(q) = to_river(sv, d, 700.0) else { continue };
        // まわり（0.8・1.5 km）に山がそびえる所（山岳地帯の谷）
        let (t1, t2) = tangent_frame(q);
        let ring: Vec<V3> = (0..24).map(|k| {
            let a = std::f64::consts::TAU * k as f64 / 12.0;
            go(q, v3::add(v3::scl(t1, a.cos()), v3::scl(t2, a.sin())), if k < 12 { 800.0 } else { 1500.0 }, sv.r)
        }).collect();
        let peak = sv.h(&ring).into_iter().fold(f64::MIN, f64::max);
        let mut line = follow(sv, q, -1.0, STEP, SIDE);
        line.reverse();
        line.push(q);
        line.extend(follow(sv, q, 1.0, STEP, SIDE));
        let Ok(hr) = sv.bare.height_rw(&line) else { continue };
        // 川の両岸 45 m の、低い方の高さ
        let mut banks = vec![];
        for k in 0..line.len() {
            let t = v3::sub(line[(k + 1).min(line.len() - 1)], line[k.saturating_sub(1)]);
            let s = v3::unit(v3::cross(line[k], t));
            banks.push(go(line[k], s, 45.0, sv.r));
            banks.push(go(line[k], v3::neg(s), 45.0, sv.r));
        }
        let hb = sv.h(&banks);
        for rev in [false, true] {
            let at = |k: usize| if rev { line.len() - 1 - k } else { k };
            let w: Vec<f64> = (0..line.len()).map(|k| hr[at(k)][1]).collect();
            let low: Vec<f64> = (0..line.len()).map(|k| hb[at(k) * 2].min(hb[at(k) * 2 + 1])).collect();
            // たどった範囲（両側 1.3 km）で川が切れない所だけ。上の端は、川が始まる高い山（420 m より上）ならよい
            let first = w.iter().position(|x| *x > -1e8).unwrap_or(w.len());
            if first >= w.len() || (first > 0 && w[first] < 420.0) || w[first..].iter().any(|x| *x < -1e8) || dist(line[0], line[line.len() - 1], sv.r) < 900.0 {
                continue;
            }
            // 上流 300 m も川で、湖の始まりより高い所
            for i in (25..line.len().saturating_sub(45)).step_by(5) {
                if w[i] < 100.0 {
                    continue;
                }
                if w[i - 25..=i].iter().any(|x| *x < -1e8 || *x < w[i] - 1.0) || w[i - 25] < w[i] + 3.0 {
                    continue;
                }
                let mut lvl = w[i];
                let mut dig = 0.0;
                let mut perch = 0.0;
                for j in i + 1..line.len().min(i + 110) {
                    if w[j] < -1e8 {
                        break;
                    }
                    lvl = lvl.min(w[j]);
                    dig += w[j] - lvl;
                    perch += (lvl - low[j]).max(0.0);
                    let n = (j - i) as f64;
                    // 終わりは、階段の水面が川の水面と同じになる所
                    if n < 42.0 || w[j] - lvl > 0.05 {
                        continue;
                    }
                    let drop = w[i] - w[j];
                    if drop < 22.0 {
                        continue;
                    }
                    let score = c0 + out(peak - w[i], 130.0, 1e9, 60.0) + out(w[i], 150.0, 500.0, 60.0) + out(drop, 40.0, 100.0, 25.0) + (dig / n / 7.0).powi(2) + (perch / n / 6.0).powi(2);
                    if best.as_ref().is_none_or(|b| score < b.0) {
                        let path: Vec<V3> = (i..=j).map(|k| line[at(k)]).collect();
                        let mut l = w[i];
                        let lv: Vec<f64> = (i..=j).map(|k| { l = l.min(w[k]); l }).collect();
                        let mid = path[path.len() / 2];
                        if free(mid, n * STEP * 0.5 + 200.0) {
                            best = Some((score, path, lv));
                        }
                    }
                }
            }
        }
    }
    let (score, path, lv) = best?;
    // 110 m ほどの湖に分ける。湖の水面は、その湖の下の端の川の高さ（まわりの地面より高くならない）
    let n = path.len();
    let lakes = ((n as f64 * STEP / 110.0).round() as usize).max(4);
    let mut pts = vec![];
    for (k, d) in path.iter().enumerate() {
        let x = k as f64 / (n - 1) as f64 * lakes as f64;
        let i = (x.floor() as usize).min(lakes - 1);
        let end = (((i + 1) as f64 / lakes as f64 * (n - 1) as f64).round() as usize).min(n - 1);
        // 上の端の 4 点は、もとの川の水面
        let level = if k < 4 { lv[0] } else { lv[end] };
        let bulge = (std::f64::consts::PI * (x - i as f64)).sin().max(0.0).sqrt();
        pts.push(StreamPt { d: *d, level, half: 15.0 + 24.0 * bulge * if k < 4 || k + 4 > n { 0.3 } else { 1.0 } });
    }
    let st = Stream::new(pts, (true, true), sv.r);
    log::info!(target: "planet", "名所「段々の湖」：出現地点から {:.1} km・水面 {:.0} → {:.0} m・湖 {lakes}（合わなさ {score:.2}）", dist(st.c, spawn, sv.r) / 1000.0, lv[0], lv[n - 1]);
    Some((st, lv[0]))
}

/// テプイの滝：台地の上の池 → 縁までの沢 → 滝 → 滝つぼ → 低い方へ下る沢 → 川・海（行き止まりなら池）。
/// shape：名所を置いた後の地形
pub fn tepui_streams(shape: &PlanetShape, f: &Feature, sea: f64, r: f64) -> Vec<Stream> {
    let sv = Survey { bare: shape, r, sea };
    let at = |x: f64, z: f64| v3::unit(v3::madd(v3::madd(f.dir, f.e1, x / r), f.e2, z / r));
    // 崖：台地の上（h0）から 60 m 先が低い所。落差の大きい順に 3 つ（800 m 以上離す）
    let lim = f.radius * 0.7;
    let n = (2.0 * lim / 40.0) as i64;
    let grid: Vec<(f64, f64)> = (0..n * n).map(|k| (-lim + (k / n) as f64 * 40.0, -lim + (k % n) as f64 * 40.0)).collect();
    let g0 = sv.h(&grid.iter().map(|p| at(p.0, p.1)).collect::<Vec<_>>());
    let top = f.base + f.height * 0.8;
    let mut cand: Vec<(f64, f64, f64, f64, f64)> = vec![];
    for (u, w) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
        let idx: Vec<usize> = (0..grid.len()).filter(|&k| g0[k] > top).collect();
        let h1 = sv.h(&idx.iter().map(|&k| at(grid[k].0 + u * 60.0, grid[k].1 + w * 60.0)).collect::<Vec<_>>());
        let back = sv.h(&idx.iter().map(|&k| at(grid[k].0 - u * 200.0, grid[k].1 - w * 200.0)).collect::<Vec<_>>());
        for (m, &k) in idx.iter().enumerate() {
            if g0[k] - h1[m] > f.height * 0.5 && back[m] > top {
                cand.push((g0[k] - h1[m], grid[k].0, grid[k].1, u, w));
            }
        }
    }
    cand.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut out: Vec<Stream> = vec![];
    let mut used: Vec<(f64, f64)> = vec![];
    for (_, x, z, u, w) in cand {
        if out.len() >= 3 {
            break;
        }
        if used.iter().any(|p| (p.0 - x).hypot(p.1 - z) < 800.0) {
            continue;
        }
        // 台地の上：縁から奥へ 200 m。水面は、その間のいちばん低い地面の少し下から、縁へわずかに下る
        let ups: Vec<V3> = (0..=20).map(|k| {
            let s = k as f64 * 10.0;
            let side = 14.0 * (s / 38.0 + x * 0.01).sin() * (s / 80.0).min(1.0);
            at(x - u * s + w * side, z - w * s + u * side)
        }).collect();
        let hu = sv.h(&ups);
        let lip = hu.iter().copied().fold(f64::INFINITY, f64::min) - 0.6;
        // 縁：崖の方へ、地面が落ち始める所
        let e = sv.h(&(0..16).map(|k| at(x + u * 4.0 * k as f64, z + w * 4.0 * k as f64)).collect::<Vec<_>>());
        let ke = (1..16).find(|&k| e[k] < lip - 2.0).unwrap_or(15);
        let mut pts: Vec<StreamPt> = (0..=20).rev().map(|k| StreamPt { d: ups[k], level: lip + k as f64 * 0.02, half: if k > 16 { 26.0 - (k as f64 - 18.0).abs() * 6.0 } else { 5.0 } }).collect();
        // 麓：下がらなくなるまで（100 m まで。それより遠い所は崖ではない）
        let (mut bx, mut bz, mut hb) = (x + u * 4.0 * ke as f64, z + w * 4.0 * ke as f64, e[ke]);
        for _ in 0..12 {
            let hn = sv.h(&[at(bx + u * 8.0, bz + w * 8.0)])[0];
            if hn > hb - 1.5 {
                break;
            }
            bx += u * 8.0;
            bz += w * 8.0;
            hb = hn;
        }
        if lip - hb < f.height * 0.4 {
            continue;
        }
        // 滝つぼから低い方へ：川・海に着くまで（2.4 km まで）。くぼ地で止まったら池
        let mut level = hb - 0.8;
        let pool = at(bx + u * 6.0, bz + w * 6.0);
        pts.push(StreamPt { d: at(x + u * 4.0 * (ke as f64 - 1.0), z + w * 4.0 * (ke as f64 - 1.0)), level, half: 9.0 });
        pts.push(StreamPt { d: pool, level, half: 20.0 });
        let mut p = pool;
        let mut dir = v3::unit(v3::add(v3::scl(f.e1, u), v3::scl(f.e2, w)));
        let mut joined = false;
        for _ in 0..200 {
            let side = v3::unit(v3::cross(p, dir));
            let fw = v3::cross(side, p);
            let ahead: Vec<V3> = (-4..=4).map(|k| {
                let a = k as f64 * 0.3;
                go(p, v3::unit(v3::add(v3::scl(fw, a.cos()), v3::scl(side, a.sin()))), 24.0, r)
            }).collect();
            let hh = sv.h(&ahead);
            let k = (0..9).min_by(|&a, &b| (hh[a] + (a as f64 - 4.0).abs() * 0.12).total_cmp(&(hh[b] + (b as f64 - 4.0).abs() * 0.12))).unwrap();
            if hh[k] > level + 5.0 {
                break; // くぼ地の底
            }
            dir = v3::sub(ahead[k], p);
            p = ahead[k];
            let rw = shape.height_rw(&[p]).map_or(-1e9, |v| v[0][1]);
            if rw > -1e8 || hh[k] < sea + 0.3 {
                let end = rw.max(sea);
                if end <= level + 0.3 {
                    pts.push(StreamPt { d: p, level: end.min(level), half: 7.0 });
                    joined = true;
                }
                break;
            }
            level = level.min(hh[k] - 0.7);
            pts.push(StreamPt { d: p, level, half: 5.0 });
        }
        if !joined {
            if let Some(l) = pts.last_mut() {
                l.half = 22.0;
            }
        }
        used.push((x, z));
        out.push(Stream::new(pts, (false, false), r));
    }
    out
}
