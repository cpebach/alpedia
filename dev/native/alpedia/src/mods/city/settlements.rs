//! A-03：街のほかの集落（村・住宅地・港・工業地帯・畑・鉱山）。地形と気候に合わせて自動で置く（元の settlements.py）。
//!
//! 集落は街（City）の一種（kind "surface"、stype が種類）。建物はブロック（buildkit::Kit で組み立て、blockify が近くに来たら置く）。
//! 畑の畝・道・桟橋は軽い箱（街の箱と同じ。描くのは街の画面側）。村・港・鉱山・工業地帯には商人の店（citylife::build_shop）。
//!
//! 場所の選び方（惑星の表面の候補地ごとに、高さ・水・傾き・気候・資源を調べる）：
//!   港：海辺（まわり 150 m に海、1 km の輪の 2 割以上が海。小さな湖・池は海ではない。A-48）の低い所／鉱山：山（高い・急）か硫黄の出る所／
//!   畑：平らで温かく、ほどよく湿った所／村：住める所（寒すぎ・乾きすぎでない）／工業地帯：硫黄の出る所か大きな街のそば／住宅地：大きな街のそば

use std::f64::consts::PI;

use crate::core::buildkit::{anchored, Kit, LightOpt, Side, Vox};
use crate::core::planet::Planet;
use crate::util::nprand::Rng;
use crate::util::v3::{M3, V3};

use super::cities::{base_name, fmax, fmin, name_of, region_of, GenCtx};
use super::types::*;
use super::util::*;
use super::{blockify, citylife};

/// 種類ごと：(種類, 名前の後ろ, 1 つの惑星での上限)
pub const KINDS: [(&str, &str, usize); 6] = [("village", "村", 30), ("farm", "農場", 24), ("port", "港", 12), ("mine", "鉱山", 14),
    ("industrial", "工業地帯", 10), ("residential", "住宅地", 16)];
/// 集落どうしの間（m）
pub const MIN_SEP: f64 = 700.0;
const GROUND: V3 = [0.40, 0.36, 0.30];
const ROAD: V3 = [0.30, 0.30, 0.32];
const CROPS: [V3; 4] = [[0.42, 0.62, 0.22], [0.78, 0.68, 0.30], [0.30, 0.50, 0.20], [0.62, 0.55, 0.25]];
const PIER_C: V3 = [0.45, 0.38, 0.30];

fn kind_ix(k: &str) -> usize {
    KINDS.iter().position(|x| x.0 == k).unwrap_or(0)
}

// ---------------------------------------------------------------------------
// 建物（Kit。セル 1 m、+Y が上、+Z が前。足もとの真ん中が (0, 0, 0)）
// ---------------------------------------------------------------------------

/// 切妻の屋根（x 方向に下がる）
pub fn roof(k: &mut Kit, x0: i64, x1: i64, y: i64, z0: i64, z1: i64, mat: &str) {
    let mut i = 0;
    while x0 + i <= x1 - i {
        k.fill((x0 + i) as f64, (y + i) as f64, (z0 - 1) as f64, (x1 - i) as f64, (y + i) as f64, (z1 + 1) as f64, mat);
        i += 1;
    }
}

fn f(x: i64) -> f64 {
    x as f64
}

/// 建物：(ボクセル, セルの大きさ, 名前, 足もとの半分の大きさ)
type Built = (Vec<Vox>, f64, &'static str, i64);

fn house(rng: &mut Rng) -> Built {
    let mut k = Kit::new();
    let (w, d) = (rng.integers(3, 5), rng.integers(3, 5));
    let wall = ["clay", "wood", "concrete", "hull_cream"][rng.integers(0, 4) as usize];
    let rf = ["hull_red", "clay", "hull_dark", "hull_navy"][rng.integers(0, 4) as usize];
    k.shell(f(-w), 0.0, f(-d), f(w), 3.0, f(d), wall, Side::Mat("wood".into()), Side::Wall);
    k.door(0.0, 1.0, f(d), 0.0, 2.0, f(d));
    for x in [-w + 1, w - 1] {
        k.paint("glass", f(x), 2.0, f(d), f(x), 2.0, f(d), None);
        k.paint("glass", f(x), 2.0, f(-d), f(x), 2.0, f(-d), None);
    }
    roof(&mut k, -w - 1, w + 1, 4, -d, d, rf);
    k.light(0, 3, 0, &LightOpt { name: Some("家の明かり".into()), ..Default::default() });
    (k.voxels(), 1.0, "家", w.max(d) + 2)
}

fn barn(_rng: &mut Rng) -> Built {
    let mut k = Kit::new();
    k.shell(-5.0, 0.0, -7.0, 5.0, 5.0, 7.0, "bar_red", Side::Mat("wood".into()), Side::Wall);
    k.door(-2.0, 1.0, 7.0, 2.0, 4.0, 7.0);
    roof(&mut k, -6, 6, 6, -7, 7, "hull_dark");
    (k.voxels(), 1.0, "納屋", 9)
}

fn silo(_rng: &mut Rng) -> Built {
    let mut k = Kit::new();
    k.cylinder(0.0, 0.0, 0.0, 2.0, 10, "aluminum", true);
    k.dome(0.0, 10.0, 0.0, 2.0, "aluminum", 1.0);
    (k.voxels(), 1.0, "サイロ", 3)
}

fn apartment(rng: &mut Rng) -> Built {
    let mut k = Kit::new();
    let (w, d, fl) = (rng.integers(4, 7), rng.integers(3, 5), rng.integers(3, 7));
    let h = fl * 3;
    k.shell(f(-w), 0.0, f(-d), f(w), f(h), f(d), "concrete", Side::Mat("concrete".into()), Side::Mat("concrete".into()));
    for y in (2..h).step_by(3) {
        for x in (-w + 1..w).step_by(2) {
            k.paint("glass", f(x), f(y), f(d), f(x), f(y), f(d), None);
            k.paint("glass", f(x), f(y), f(-d), f(x), f(y), f(-d), None);
        }
    }
    k.door(0.0, 1.0, f(d), 0.0, 2.0, f(d));
    (k.voxels(), 1.0, "集合住宅", w.max(d) + 1)
}

fn warehouse(_rng: &mut Rng) -> Built {
    let mut k = Kit::new();
    k.shell(-8.0, 0.0, -11.0, 8.0, 6.0, 11.0, "hull_dark", Side::Mat("concrete".into()), Side::Mat("steel".into()));
    k.door(-3.0, 1.0, 11.0, 3.0, 5.0, 11.0);
    k.crates(-6, 1, -9, 4, "wood");
    (k.voxels(), 1.0, "倉庫", 12)
}

fn factory(_rng: &mut Rng) -> Built {
    let mut k = Kit::new();
    k.shell(-9.0, 0.0, -7.0, 9.0, 7.0, 7.0, "steel", Side::Mat("concrete".into()), Side::Mat("hull_dark".into()));
    for x in (-8..9).step_by(3) {
        k.paint("glass", f(x), 5.0, 7.0, f(x), 5.0, 7.0, None);
    }
    k.cylinder(6.0, 8.0, -4.0, 1.0, 14, "concrete", true); // 煙突
    k.cylinder(-6.0, 8.0, -4.0, 1.0, 10, "concrete", true);
    (k.voxels(), 1.0, "工場", 11)
}

fn tanks(_rng: &mut Rng) -> Built {
    let mut k = Kit::new();
    for x in [-4.0, 4.0] {
        k.cylinder(x, 0.0, 0.0, 3.0, 6, "hull_white", true);
        k.dome(x, 6.0, 0.0, 3.0, "hull_white", 1.0);
    }
    (k.voxels(), 1.0, "タンク", 8)
}

/// 港のクレーン（柱と腕）
fn crane(_rng: &mut Rng) -> Built {
    let mut k = Kit::new();
    for x in [-2.0, 2.0] {
        for z in [-2.0, 2.0] {
            k.fill(x, 0.0, z, x, 14.0, z, "hull_yellow");
        }
    }
    k.fill(-2.0, 14.0, -2.0, 2.0, 15.0, 2.0, "hull_yellow");
    k.fill(-1.0, 15.0, -10.0, 1.0, 15.0, 10.0, "hull_yellow");
    k.fill(0.0, 9.0, 9.0, 0.0, 14.0, 9.0, "steel");
    (k.voxels(), 1.0, "クレーン", 10)
}

/// 鉱山の立て坑の櫓と小屋・鉱石の山
fn headframe(_rng: &mut Rng) -> Built {
    let mut k = Kit::new();
    for x in [-2.0, 2.0] {
        for z in [-2.0, 2.0] {
            k.fill(x, 0.0, z, x, 12.0, z, "steel");
        }
    }
    for y in [4.0, 8.0, 12.0] {
        k.fill(-2.0, y, -2.0, 2.0, y, -2.0, "steel");
        k.fill(-2.0, y, 2.0, 2.0, y, 2.0, "steel");
    }
    k.cylinder(0.0, 12.0, 0.0, 2.0, 1, "hull_red", false);
    k.shell(4.0, 0.0, -3.0, 9.0, 4.0, 3.0, "wood", Side::Mat("wood".into()), Side::Mat("hull_dark".into()));
    k.door(6.0, 1.0, 3.0, 7.0, 2.0, 3.0);
    k.ellipsoid(-6.0, 0.0, 3.0, 3.0, 2.0, 3.0, "rock", 1.2, true);
    (k.voxels(), 1.0, "立て坑", 10)
}

/// 山肌のトンネルの入り口（岩のアーチ）
fn mine_entrance(_rng: &mut Rng) -> Built {
    let mut k = Kit::new();
    k.fill(-3.0, 0.0, 0.0, 3.0, 5.0, 2.0, "rock");
    k.clear(-1.0, 0.0, 0.0, 1.0, 3.0, 2.0);
    k.fill(-1.0, 0.0, 3.0, 1.0, 0.0, 8.0, "steel"); // 線路
    k.crates(2, 0, 5, 3, "wood");
    (k.voxels(), 1.0, "坑道の入り口", 6)
}

fn build_of(kind: &str, rng: &mut Rng) -> Built {
    match kind {
        "barn" => barn(rng),
        "silo" => silo(rng),
        "apartment" => apartment(rng),
        "warehouse" => warehouse(rng),
        "factory" => factory(rng),
        "tanks" => tanks(rng),
        "crane" => crane(rng),
        "headframe" => headframe(rng),
        "mine_entrance" => mine_entrance(rng),
        _ => house(rng),
    }
}

// ---------------------------------------------------------------------------
// 置き方
// ---------------------------------------------------------------------------

type Items = Vec<(&'static str, f64, f64, f64)>;
type Areas = Vec<(f64, f64, f64, f64, &'static str)>;

/// [(建物の種類, x, z, 向き（ラジアン）)] と、畑・道の範囲 [(x, z, 半幅 x, 半幅 z, 種類)]。街の中心から m
fn layout(stype: &str, rng: &mut Rng) -> (Items, Areas) {
    let mut out: Items = vec![];
    let mut areas: Areas = vec![];
    match stype {
        "village" => {
            let n = rng.integers(5, 10);
            for i in 0..n {
                let a = i as f64 / n as f64 * 2.0 * PI + rng.uniform(-0.2, 0.2);
                let r = rng.uniform(18.0, 40.0);
                out.push(("house", a.cos() * r, a.sin() * r, -a + PI / 2.0));
            }
            areas.push((0.0, 0.0, 4.0, 45.0, "road"));
            areas.push((0.0, 0.0, 45.0, 4.0, "road"));
        }
        "farm" => {
            out.extend([("barn", 0.0, 0.0, 0.0), ("silo", 14.0, -4.0, 0.0), ("house", -16.0, 4.0, 0.0)]);
            for k in 0..rng.integers(2, 5) {
                let fx = (k % 2) as f64 * 70.0 - 35.0 + rng.uniform(-5.0, 5.0);
                let fz = (k / 2) as f64 * 60.0 + 45.0;
                areas.push((fx, fz, 30.0, 25.0, "field"));
            }
        }
        "port" => {
            out.extend([("warehouse", -20.0, -18.0, 0.0), ("crane", 18.0, 12.0, 0.0), ("house", -30.0, 20.0, 0.3), ("house", -8.0, 28.0, -0.2),
                        ("tanks", 30.0, -20.0, 0.0)]);
            areas.push((0.0, 30.0, 40.0, 6.0, "pier"));
        }
        "mine" => {
            out.push(("headframe", 0.0, 0.0, 0.0));
            let yaw = rng.uniform(0.0, 6.28);
            out.extend([("mine_entrance", 25.0, -10.0, yaw), ("house", -18.0, 12.0, 0.5), ("warehouse", -25.0, -20.0, 0.0)]);
            areas.push((0.0, 0.0, 30.0, 4.0, "road"));
        }
        "industrial" => {
            out.extend([("factory", 0.0, 0.0, 0.0), ("factory", 0.0, 30.0, 0.0), ("warehouse", 35.0, 10.0, 0.0), ("tanks", -32.0, 8.0, 0.0)]);
            areas.push((0.0, -20.0, 50.0, 4.0, "road"));
        }
        "residential" => {
            for i in -1..2 {
                for j in -1..2 {
                    if (i, j) != (0, 0) || rng.random() < 0.5 {
                        let kind = if rng.random() < 0.6 { "apartment" } else { "house" };
                        let x = i as f64 * 26.0 + rng.uniform(-3.0, 3.0);
                        let z = j as f64 * 26.0 + rng.uniform(-3.0, 3.0);
                        out.push((kind, x, z, 0.0));
                    }
                }
            }
            areas.push((0.0, 13.0, 40.0, 3.0, "road"));
            areas.push((0.0, -13.0, 40.0, 3.0, "road"));
        }
        _ => {}
    }
    (out, areas)
}

fn half_of(kind: &str) -> f64 {
    match kind {
        "barn" => 9.0,
        "warehouse" => 12.0,
        "factory" => 11.0,
        "crane" => 10.0,
        "headframe" => 10.0,
        "tanks" => 8.0,
        _ => 6.0,
    }
}

/// 集落を組み立てる：建物（city.blocks）・畑と道と桟橋（箱）・店（村・港・鉱山・工業地帯）。city.x は地表の真ん中
pub fn build(city: &mut City, planet: &Planet, d0: V3, rng: &mut Rng, stype: &str) {
    let pc = planet.center;
    let f0 = frame(d0, None);
    let ang = rng.uniform(0.0, PI);
    let (ca, sa) = (ang.cos(), ang.sin());
    let fr: M3 = [add(scl(f0[0], ca), scl(f0[2], sa)), f0[1], add(scl(f0[0], -sa), scl(f0[2], ca))];
    let (gr, _) = ground(planet, &[d0]);
    city.x = madd(pc, d0, gr[0]);
    city.r = crate::util::v3::eye();
    city.f = Some(fr);
    city.blocks = vec![];
    city.links = vec![];
    city.stairs = vec![];
    let cx = city.x;
    let at = |x: f64, z: f64| -> (V3, V3, f64) {
        let p = add(add(cx, scl(fr[0], x)), scl(fr[2], z));
        let d = unit(sub(p, pc));
        let (r, w) = ground(planet, &[d]);
        (madd(pc, d, r[0]), d, w[0] - r[0])
    };

    let (items, areas) = layout(stype, rng);
    // 建物：形（ボクセル）は近くに来たときに作る（realize）。ここでは置き場所だけ
    for (kind, x, z, yaw) in items {
        let half = half_of(kind);
        let seed = rng.integers(0, 1 << 30);
        city.blocks.push(BlockEntry {
            bld: -1,
            kind: BlockKind::Lazy { kind: kind.into(), x, z, yaw, seed },
            origin: Some(add(scl(fr[0], x), scl(fr[2], z))),
            radius: half * 1.5 + 12.0,
        });
    }
    // 畑・道・桟橋：4〜6 m の小さな箱を地面に沿って並べる（地面の高さはまとめて調べる）
    let mut tiles: Vec<(f64, f64, f64, &str, V3)> = vec![];
    for (ax, az, hx, hz, kind) in areas {
        let tile = if kind == "field" { 6.0 } else { 4.0 };
        let nx = ((hx * 2.0 / tile).floor() as i64).max(1);
        let nz = ((hz * 2.0 / tile).floor() as i64).max(1);
        let col0 = CROPS[rng.integers(0, CROPS.len() as i64) as usize];
        for i in 0..nx {
            for j in 0..nz {
                let k = 0.9 + 0.2 * ((i + j) % 2) as f64;
                tiles.push((ax - hx + (i as f64 + 0.5) * tile, az - hz + (j as f64 + 0.5) * tile, tile, kind, scl(col0, k)));
            }
        }
    }
    if !tiles.is_empty() {
        let dirs: Vec<V3> = tiles.iter().map(|t| unit(sub(add(add(cx, scl(fr[0], t.0)), scl(fr[2], t.1)), pc))).collect();
        let (gr, wr) = ground(planet, &dirs);
        for (k, (_, _, tile, kind, col)) in tiles.iter().enumerate() {
            let d = dirs[k];
            let p = madd(pc, d, gr[k]);
            let wet = wr[k] - gr[k];
            let tf = frame(d, Some(fr[2]));
            if *kind == "pier" {
                if wet > 0.0 {
                    city.add(sub(madd(p, d, wet + 0.6), cx), tf, [tile / 2.0, 0.25, tile / 2.0], PIER_C, None, true, -1, "walk");
                }
            } else if wet <= 0.0 {
                if *kind == "field" {
                    city.add(sub(madd(p, d, 0.06), cx), tf, [tile / 2.0, 0.12, tile / 2.0 * 0.8], *col, None, false, -1, "ground");
                } else {
                    city.add(sub(madd(p, d, 0.05), cx), tf, [tile / 2.0, 0.08, tile / 2.0], ROAD, None, false, -1, "ground");
                }
            }
        }
    }
    // 店（商人）
    if matches!(stype, "village" | "port" | "mine" | "industrial") {
        let (p, up, wet) = at(-6.0, -30.0);
        if wet <= 0.0 {
            let tf = frame(up, Some(fr[2]));
            citylife::build_shop(city, rng, sub(p, cx), tf, 7.0, 6.0, 0, "trader", true);
        }
    }
    if city.parts.is_empty() {
        city.add([0.0; 3], crate::util::v3::eye(), [1.0, 0.05, 1.0], GROUND, None, false, -1, "ground");
    }
    blockify::extract(city);
    city.finish();
    city.radius = city.radius.max(blockify::extent(city) + 1.0);
}

/// 遅れて作る建物：Lazy の中身から (ボクセル, 原点（街ローカル）, 回転（列が軸）, セルの大きさ, 名前)。水の中なら None
pub fn realize(city: &City, bl: &BlockEntry, planet: &Planet) -> Option<(Vec<Vox>, V3, M3, f64, String)> {
    let BlockKind::Lazy { kind, x, z, yaw, seed } = &bl.kind else { return None };
    let (x, z, yaw) = (*x, *z, *yaw);
    let pc = planet.center;
    let fr = city.f.unwrap_or_else(crate::util::v3::eye);
    let mut rng = Rng::new(*seed);
    let (vox, s, name, half) = build_of(kind, &mut rng);
    let half = half as f64;
    let mut offs = vec![];
    for dx in [-half, 0.0, half] {
        for dz in [-half, 0.0, half] {
            offs.push((dx, dz));
        }
    }
    let dirs: Vec<V3> = offs.iter().map(|(dx, dz)| unit(sub(add(add(city.x, scl(fr[0], x + dx)), scl(fr[2], z + dz)), pc))).collect();
    let (gr, wr) = ground(planet, &dirs);
    let k0 = 4;
    if wr[k0] - gr[k0] > 0.3 && kind != "crane" {
        return None; // 水の中には建てない
    }
    let up = dirs[k0];
    let (top, low) = (fmax(&gr), fmin(&gr));
    let tf = frame(up, Some(fr[2]));
    let (c, sn) = (yaw.cos(), yaw.sin());
    let right = add(scl(tf[0], c), scl(tf[2], sn));
    let front = cross(right, up);
    let rot: M3 = [[right[0], up[0], front[0]], [right[1], up[1], front[1]], [right[2], up[2], front[2]]];
    let foot = madd(pc, up, top);
    // 土台：足もとの範囲の下を坂の低い所まで埋める（コンクリート）
    let depth = ((top - low) / s).ceil() as i64 + 1;
    let x0 = vox.iter().map(|v| v.0[0]).min().unwrap_or(0);
    let x1 = vox.iter().map(|v| v.0[0]).max().unwrap_or(0);
    let z0 = vox.iter().map(|v| v.0[2]).min().unwrap_or(0);
    let z1 = vox.iter().map(|v| v.0[2]).max().unwrap_or(0);
    let mut all: Vec<Vox> = vec![];
    for i in x0..=x1 {
        for k in z0..=z1 {
            for j in 1..=depth {
                all.push(([i, -j, k], "concrete".into(), None));
            }
        }
    }
    all.extend(vox);
    let v = anchored(&all, 3);
    let org = madd(madd(foot, right, -0.5 * s), front, -0.5 * s);
    Some((v, sub(org, city.x), rot, s, name.to_string()))
}

// ---------------------------------------------------------------------------
// 場所を選ぶ
// ---------------------------------------------------------------------------

/// 候補地ごとの調べ（高さ・起伏・真ん中が水・気温・湿り気）
struct Probe {
    h: Vec<f64>,
    relief: Vec<f64>,
    wet_mid: Vec<f64>,
    t: Vec<f64>,
    m: Vec<f64>,
}

fn probe(pl: &Planet, dirs: &[V3]) -> Probe {
    let n = dirs.len();
    let angs = ring_angles(8);
    let mut pts = Vec::with_capacity(n * 17);
    for d in dirs {
        let f = frame(*d, None);
        pts.push(*d);
        for a in &angs {
            for rr in [60.0, 150.0] {
                pts.push(unit(madd(*d, add(scl(f[0], a.cos()), scl(f[2], a.sin())), rr / pl.radius)));
            }
        }
    }
    let (r, w) = ground(pl, &pts);
    let water = pl.has_water();
    let near_ix: Vec<usize> = std::iter::once(0).chain((1..17).step_by(2)).collect(); // 真ん中と 60 m の輪
    let mut out = Probe { h: vec![], relief: vec![], wet_mid: vec![], t: vec![], m: vec![] };
    for i in 0..n {
        let b = i * 17;
        out.h.push(r[b] - pl.radius);
        let near: Vec<f64> = near_ix.iter().map(|k| r[b + k]).collect();
        out.relief.push(fmax(&near) - fmin(&near));
        let wm = near_ix.iter().filter(|k| water && w[b + **k] > r[b + **k]).count() as f64 / near_ix.len() as f64;
        out.wet_mid.push(wm);
    }
    let cl = pl.clim(dirs, &out.h);
    out.t = cl.iter().map(|c| c[0]).collect();
    out.m = cl.iter().map(|c| c[1]).collect();
    out
}

/// 海かどうか調べる輪（m）
pub const SEA_RINGS: [f64; 3] = [60.0, 150.0, 1000.0];
/// 1 km の輪のうち海の割合がこれ以上なら大きな海
pub const SEA_WIDE: f64 = 0.2;

/// 向き dirs のそれぞれについて、SEA_RINGS の輪に海がある割合。
/// 海は水面が海面（sea_level）の高さの水。湖・池は海面より高いので入らない（A-48）
pub fn sea_near(pl: &Planet, dirs: &[V3], n: usize) -> Vec<[f64; 3]> {
    if !pl.has_water() || dirs.is_empty() {
        return vec![[0.0; 3]; dirs.len()];
    }
    let sea_r = pl.radius + defn_f(pl, "sea_level", 0.0);
    let a = ring_angles(n);
    let mut pts = Vec::with_capacity(dirs.len() * 3 * n);
    for d in dirs {
        let f = frame(*d, None);
        for rr in SEA_RINGS {
            for t in &a {
                pts.push(unit(madd(*d, add(scl(f[0], t.cos()), scl(f[2], t.sin())), rr / pl.radius)));
            }
        }
    }
    let (r, w) = ground(pl, &pts);
    let mut out = vec![];
    for i in 0..dirs.len() {
        let mut row = [0.0; 3];
        for (j, slot) in row.iter_mut().enumerate() {
            let b = (i * 3 + j) * n;
            let c = (b..b + n).filter(|k| w[*k] > r[*k] + 0.2 && (w[*k] - sea_r).abs() < 1.0).count();
            *slot = c as f64 / n as f64;
        }
        out.push(row);
    }
    out
}

/// 候補地の種類（無理なら None）
#[allow(clippy::too_many_arguments)]
pub fn classify(pl: &Planet, d: V3, h: f64, relief: f64, wet_mid: f64, t: f64, m: f64, near_city: bool, sea: Option<[f64; 3]>) -> Option<&'static str> {
    if wet_mid > 0.3 || t < -0.05 {
        return None; // 水の上・雪と氷
    }
    if air_pressure(pl) <= 0.0 {
        return if relief < 25.0 { Some("mine") } else { None }; // 空気の無い月・小惑星：鉱山だけ
    }
    // 港は大きな海の岸だけ（小さな湖・池のそばにはできない。A-48）
    if let Some(s) = sea {
        if (s[0] > 0.0 || s[1] > 0.0) && s[2] >= SEA_WIDE && h < 20.0 && relief < 12.0 {
            return Some("port");
        }
    }
    let res = pl.resource_at(madd(pl.center, d, pl.radius + h - 0.5));
    if relief > 22.0 || h > 350.0 || res == "sulfur" {
        if near_city && res == "sulfur" && relief < 22.0 {
            return Some("industrial");
        }
        return if relief < 45.0 { Some("mine") } else { None };
    }
    if near_city {
        return if relief < 10.0 { Some("residential") } else { None };
    }
    let arid = 0.45 < t && m < 0.25;
    if relief < 6.0 && 0.3 < t && t < 0.85 && 0.3 < m && m < 0.8 {
        return Some("farm");
    }
    if relief < 14.0 && !arid {
        return Some("village");
    }
    None
}

/// 惑星 pl の集落（City のリスト）
pub fn generate(cities: &[City], pl: &Planet, pi: usize, seed: &str, g: &mut GenCtx) -> Vec<City> {
    let mut out = vec![];
    if pl.radius < 3000.0 {
        return out;
    }
    let air = air_pressure(pl) > 0.0;
    let mut count = [0usize; 6];
    let limit: Vec<usize> = KINDS.iter().map(|k| if air { k.2 } else if k.0 == "mine" { 4 } else { 0 }).collect();
    let host: Vec<&City> = cities.iter().filter(|c| c.host == pi && c.kind == "surface").collect();
    let mut placed: Vec<V3> = host.iter().map(|c| unit(sub(c.x, pl.center))).collect();
    let n_host = placed.len();
    let up_s = unit(sub(g.spawn, pl.center));
    let mut rng = rng_of(&format!("settle|{seed}"));
    // 候補地：ほぼ等間隔（フィボナッチ球面）と、大きな街のまわり
    let th0 = rng.uniform(0.0, 2.0 * PI);
    let mut cand: Vec<(V3, bool)> = fib_dirs(900, th0).into_iter().map(|d| (d, false)).collect();
    for c in &host {
        let dc = unit(sub(c.x, pl.center));
        let f = frame(dc, None);
        for a in ring_angles(5) {
            let rr = (c.radius + 260.0) / pl.radius;
            cand.push((unit(madd(dc, add(scl(f[0], a.cos()), scl(f[2], a.sin())), rr)), true));
        }
    }
    let dirs: Vec<V3> = cand.iter().map(|c| c.0).collect();
    let pr = probe(pl, &dirs);
    let sea = sea_near(pl, &dirs, 12);
    // 調べる順：水（海・湖・川）が 450 m 以内にある平らな候補を先に（村・畑・港・住宅地は水のそばにできる。A-35）。
    // 起伏の大きい所（鉱山になる）と残りは乱数の順（鉱山は山の中のまま）
    let wn = water_near(pl, &dirs, &[300.0, 450.0], 8);
    let keys: Vec<f64> = (0..cand.len())
        .map(|i| {
            let near_w = fmax(&wn[i]) > 0.0 && pr.relief[i] <= 22.0;
            rng.random() - if near_w { 0.8 } else { 0.0 }
        })
        .collect();
    let mut order: Vec<usize> = (0..cand.len()).collect();
    order.sort_by(|a, b| keys[*a].partial_cmp(&keys[*b]).unwrap_or(std::cmp::Ordering::Equal));
    let maxdot = |qs: &[V3], d: V3| qs.iter().map(|q| dot(*q, d)).fold(f64::NEG_INFINITY, f64::max);
    for oi in order {
        if (0..6).all(|k| count[k] >= limit[k]) {
            break; // 全部の種類が数に達した（残りの候補の資源を調べない。A-27）
        }
        let (d, near) = cand[oi];
        if dot(d, up_s).clamp(-1.0, 1.0).acos() * pl.radius < 400.0 {
            continue; // 出現地点のそばには作らない
        }
        let sep = MIN_SEP * if near { 0.45 } else { 1.0 };
        if placed.len() > n_host && maxdot(&placed[n_host..], d) > (sep / pl.radius).cos() {
            continue;
        }
        if !near && n_host > 0 && maxdot(&placed[..n_host], d) > (500.0 / pl.radius).cos() {
            continue;
        }
        let Some(st) = classify(pl, d, pr.h[oi], pr.relief[oi], pr.wet_mid[oi], pr.t[oi], pr.m[oi], near, Some(sea[oi])) else { continue };
        let ki = kind_ix(st);
        if count[ki] >= limit[ki] {
            continue;
        }
        let mut srng = rng_of(&format!("settle|{seed}|{oi}"));
        let mut name = base_name(&name_of(&mut srng, g.used_names, false)) + KINDS[ki].1;
        if g.used_names.contains(&name) {
            name += &srng.integers(2, 99).to_string();
        }
        g.used_names.insert(name.clone());
        let mut c = City::new(&format!("{}{}-s{}", pl.id, pi, oi), &name, "surface", pi);
        c.stype = st.into();
        build(&mut c, pl, d, &mut srng, st);
        c.region = region_of(&c, pl);
        c.home = pi;
        out.push(c);
        placed.push(d);
        count[ki] += 1;
    }
    out
}
