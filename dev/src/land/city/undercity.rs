//! A-40：地下都市。地球型の惑星の洞窟の一部は大空洞（平らな床の、横に広い空洞。惑星の deco.caverns）になっていて、
//! そのうち SHARE の割合に、石の家並み・広場・天井を支える塔・街灯の町を作る。
//!
//! - 街（City）の種類は "under"（地表の街ではないので、大都市圏の線路・道路は結ばない）。街のローカル座標は
//!   x・z が床の面、+y が上、+z が入口（洞窟のトンネルが大空洞に出る所）の向き。原点は床の真ん中。
//! - 5 m の区画に分け、真ん中の 3×3 区画を広場（天井まで届く石の塔）にし、広場と入口から通りを延ばして（region/decks.rs）、残りを家にする。
//!   天井が低い縁の区画には建てない。家の階数は天井の高さに合わせる。窓の奥に明かり、通りに街灯。
//! - 家・塔・街灯は崖の町と同じく 5×5 区画ごとに 1 つのブロックの構築物にまとめ、近くに来たときに置く。
//!   通り・広場は箱。広場の角に店（商人）、通りに住民。

use std::collections::{BTreeMap, HashMap};

use crate::core::buildkit::{anchored, Kit, LightOpt, Side, Vox};
use crate::core::planet::Planet;
use crate::land::region::decks::{Deck, Stack, Use};
use crate::util::v3::{self, M3, V3};

use super::cities::{base_name, name_of, GenCtx};
use super::types::*;
use super::util::*;
use super::{blockify, citylife, shopfront};

/// 大空洞のうち地下都市にする割合
pub const SHARE: f64 = 0.6;
/// 1 つの惑星の地下都市の上限
pub const MAX_TOWNS: usize = 10;
/// 区画の大きさ（m）
pub const LOT: i64 = 5;
/// 何区画ごとに 1 つの構築物にするか
pub const CLUSTER: i64 = 5;
const WALLS: [&str; 6] = ["rock", "rock", "concrete", "clay", "hull_cream", "hull_dark"];
const STREET_C: V3 = [0.40, 0.38, 0.35];
const PLAZA_C: V3 = [0.52, 0.48, 0.42];
const LAMP_C: V3 = [1.0, 0.78, 0.45];

/// 行が x, y(=u), z(=toward を床の面に写した向き) の直交フレーム
fn frame_toward(u: V3, toward: V3) -> M3 {
    let u = unit(u);
    let mut z = madd(toward, u, -dot(toward, u));
    if norm(z) < 1e-6 {
        z = madd([1.0, 0.0, 0.0], u, -u[0]);
    }
    let z = unit(z);
    [cross(u, z), u, z]
}

/// 床から天井までの高さ（床の上 (x, z) m。大空洞の楕円体から）
pub fn ceiling(cv: &Cavern, x: f64, z: f64) -> f64 {
    let h = x.hypot(z);
    if h >= cv.a {
        return 0.0;
    }
    cv.fo + cv.b * (1.0 - (h / cv.a).powi(2)).sqrt()
}

/// 惑星の大空洞（惑星ローカル）
pub fn caverns_of(pl: &Planet) -> Vec<Cavern> {
    let Some(e) = pl.earth() else { return vec![] };
    e.deco
        .caverns
        .iter()
        .map(|v| Cavern { c: [v[0], v[1], v[2]], a: v[3], b: v[4], fo: v[5], entry: [v[6], v[7], v[8]], rt: v[9] })
        .collect()
}

/// 惑星 pl の地下都市（City のリスト）
pub fn generate(pl: &Planet, pi: usize, seed: &str, g: &mut GenCtx) -> Vec<City> {
    let cvs = caverns_of(pl);
    if cvs.is_empty() {
        return vec![];
    }
    let mut rng = rng_of(&format!("under|{seed}"));
    let mut out = vec![];
    for (n, cv) in cvs.iter().enumerate() {
        if out.len() >= MAX_TOWNS {
            break;
        }
        if rng.random() >= SHARE {
            continue;
        }
        let mut srng = rng_of(&format!("under|{seed}|{n}"));
        let mut c = City::new(&format!("{}{}-u{}", pl.id, pi, n), "", "under", pi);
        if !build(&mut c, pl, cv, &mut srng) {
            continue;
        }
        let mut name = base_name(&name_of(&mut srng, g.used_names, false)) + "地下街";
        if g.used_names.contains(&name) {
            name += &srng.integers(2, 99).to_string();
        }
        g.used_names.insert(name.clone());
        c.name = name;
        c.region = "frontier".into(); // 洞窟の奥の星鉱石が安い
        c.home = pi;
        out.push(c);
    }
    out
}

struct LotInfo {
    role: &'static str,
    top: f64,
}

/// 5×5 区画ごとのまとまり
#[derive(Default)]
struct Cl {
    houses: Vec<UnderHouse>,
    lamps: Vec<(i64, i64)>,
    tower: Option<i64>,
}

/// 地下都市を組み立てる。区画が少なすぎれば false
pub fn build(city: &mut City, pl: &Planet, cv: &Cavern, rng: &mut crate::util::rng::Rng) -> bool {
    let pc = pl.center;
    let u = unit(cv.c);
    let fr = frame_toward(u, sub(cv.entry, cv.c));
    city.stype = "under".into();
    city.f = Some(fr);
    city.x = madd(add(pc, cv.c), u, -cv.fo); // 床の真ん中
    city.r = v3::transpose(&fr); // ローカル (x, y, z) → 世界
    city.cavern = Some(cv.clone());
    let floor_r = cv.a * (1.0 - (cv.fo / cv.b).powi(2)).max(0.0).sqrt();
    let lf = LOT as f64;
    let n = (floor_r / lf).floor() as i64;
    let mut keys = vec![];
    let mut lots: HashMap<(i64, i64), LotInfo> = HashMap::new();
    for i in -n..=n {
        for j in -n..=n {
            let (x, z) = ((i * LOT) as f64, (j * LOT) as f64);
            let far = (x.abs() + lf / 2.0).hypot(z.abs() + lf / 2.0);
            if far > floor_r * 0.96 {
                continue;
            }
            let top = ceiling(cv, x.abs() + lf / 2.0, z.abs() + lf / 2.0).min(ceiling(cv, x, z));
            if top < 4.5 {
                continue;
            }
            keys.push((i, j));
            lots.insert((i, j), LotInfo { role: "house", top });
        }
    }
    // 通り：ほかの層の町と同じ作り方（広場の四方と入口から、どの家も通りに面するまで延ばす）
    let w = (2 * n + 1) as usize;
    let ix = |i: i64, j: i64| (i + n) as usize * w + (j + n) as usize;
    let mut on = vec![false; w * w];
    keys.iter().for_each(|&(i, j)| on[ix(i, j)] = i.abs() > 1 || j.abs() > 1);
    let mouth = keys.iter().filter(|k| k.0 == 0).map(|k| k.1).max().unwrap_or(0);
    let mut gate = vec![];
    if n >= 2 {
        gate.extend([ix(0, 2), ix(2, 0), ix(-2, 0), ix(0, -2)]);
        gate.push(ix(0, mouth.max(2)));
    }
    let st = Stack { n: [w, w], decks: vec![Deck { level: -1, cost: vec![1.0; w * w], up: f64::INFINITY }], base: vec![0; w * w], gap: 3 };
    let role = st.lay(&on, &gate);
    for (&(i, j), v) in lots.iter_mut() {
        v.role = if !on[ix(i, j)] { "plaza" } else if role[ix(i, j)] == Use::House { "house" } else { "street" };
    }
    let houses: Vec<(i64, i64)> = keys.iter().filter(|k| lots[*k].role == "house").cloned().collect();
    if houses.len() < 6 {
        return false;
    }
    city.blocks = vec![];
    city.links = vec![];
    city.stairs = vec![];
    let eye = v3::eye();
    // 通り・広場（箱。床から少し上）
    for &(i, j) in &keys {
        let v = &lots[&(i, j)];
        if v.role == "house" {
            continue;
        }
        let col = if v.role == "plaza" { PLAZA_C } else { scl(STREET_C, 0.96 + 0.08 * (i + j).rem_euclid(2) as f64) };
        city.add([(i * LOT) as f64, 0.06, (j * LOT) as f64], eye, [lf / 2.0 + 0.02, 0.08, lf / 2.0 + 0.02], col, None, true, -1, "ground");
    }
    // 構築物：5×5 区画ごと。家・街灯・広場の塔
    let mut clusters: BTreeMap<(i64, i64), Cl> = BTreeMap::new();
    let ck = |i: i64, j: i64| (i.div_euclid(CLUSTER), j.div_euclid(CLUSTER));
    for &(i, j) in &houses {
        let v = &lots[&(i, j)];
        let door = [(1, 0), (-1, 0), (0, 1), (0, -1)]
            .into_iter()
            .find(|(di, dj)| lots.get(&(i + di, j + dj)).map_or(false, |l| matches!(l.role, "street" | "plaza")))
            .unwrap_or((0, 1));
        let st_max = ((v.top - 2.0) / 3.0).floor().clamp(1.0, 4.0) as i64;
        let stories = rng.integers(1, st_max + 1);
        let wall = WALLS[rng.integers(0, WALLS.len() as i64) as usize].to_string();
        let seed = rng.integers(0, 1 << 30);
        clusters.entry(ck(i, j)).or_default().houses.push(UnderHouse { i, j, stories, wall, door, seed });
    }
    for &(i, j) in &keys {
        if lots[&(i, j)].role == "street" && (i * 3 + j) % 2 == 0 {
            clusters.entry(ck(i, j)).or_default().lamps.push((i, j));
        }
    }
    let top0 = ceiling(cv, 0.0, 0.0);
    clusters.entry((0, 0)).or_default().tower = Some(top0.floor() as i64 + 1);
    let span = (CLUSTER * LOT) as f64;
    for ((ci, cj), cl) in clusters {
        let ox = ci * CLUSTER * LOT - LOT / 2;
        let oz = cj * CLUSTER * LOT - LOT / 2;
        city.blocks.push(BlockEntry {
            bld: -1,
            kind: BlockKind::Under { houses: cl.houses, lamps: cl.lamps, tower: cl.tower, ox, oz },
            origin: Some([ox as f64 + span / 2.0, 0.0, oz as f64 + span / 2.0]),
            radius: span * 0.75 + 10.0,
        });
    }
    // 広場の角に店、通り・広場に住民
    let wall = WALLS[rng.integers(0, WALLS.len() as i64) as usize];
    let look = shopfront::Look { wall, floor: wall, lintel: "wood", roof: shopfront::Roof::Flat(if wall != "hull_dark" { "hull_dark" } else { "rock" }) };
    let base = [-lf, 0.14, -lf];
    shopfront::put(city, shopfront::shell(&look, 2, 2).voxels(), base, eye, 0, 10.0, "店");
    citylife::signboard(city, base, eye, 1.4, 2.5, 2.6, 0, "trader");
    citylife::furnish_shop(city, rng, base, eye, 3.5, 3.5, 0, "trader", shopfront::CEIL);
    for &(i, j) in keys.iter().step_by(5) {
        if matches!(lots[&(i, j)].role, "street" | "plaza") {
            let wander = rng.uniform(1.5, 3.0);
            citylife::add_npc(city, rng, "citizen", [(i * LOT) as f64 + 1.0, 0.15, (j * LOT) as f64 + 1.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0], -1,
                              wander);
        }
    }
    city.finish();
    city.radius = city.radius.max(blockify::extent(city) + 1.0);
    city.lots = keys.len();
    true
}

fn lamp(name: &str) -> LightOpt {
    LightOpt { color: Some(LAMP_C), name: Some(name.into()), ..Default::default() }
}

/// 家 1 軒（区画の角 x0, z0 のセルから 5×5）
fn house(k: &mut Kit, x0: i64, z0: i64, stories: i64, wall: &str, door: (i64, i64)) {
    let (x1, z1) = (x0 + LOT - 1, z0 + LOT - 1);
    let (fx0, fx1, fz0, fz1) = (x0 as f64, x1 as f64, z0 as f64, z1 as f64);
    let top = 3 * stories;
    let tf = top as f64;
    k.shell(fx0, 0.0, fz0, fx1, tf - 1.0, fz1, wall, Side::Mat(wall.into()), Side::Wall);
    k.fill(fx0, tf, fz0, fx1, tf, fz1, wall);
    k.fill(fx0 + 1.0, tf + 1.0, fz0 + 1.0, fx1 - 1.0, tf + 1.0, fz1 - 1.0, if wall != "hull_dark" { "hull_dark" } else { "rock" });
    for f in 0..stories {
        let y = 1 + 3 * f;
        let yf = y as f64;
        for xx in [fx0 + 1.0, fx1 - 1.0] {
            k.paint("glass", xx, yf, fz0, xx, yf, fz0, None);
            k.paint("glass", xx, yf, fz1, xx, yf, fz1, None);
        }
        let zz = fz0 + 2.0;
        k.paint("glass", fx0, yf, zz, fx0, yf, zz, None);
        k.paint("glass", fx1, yf, zz, fx1, yf, zz, None);
        k.light(x0 + 2, y + 1, z0 + 2, &lamp("家の明かり")); // 窓の奥の明かり（洞窟の中で光る）
    }
    let (dx, dz) = door;
    if dz != 0 {
        let zz = if dz > 0 { fz1 } else { fz0 };
        k.door(fx0 + 2.0, 0.0, zz, fx0 + 2.0, 1.0, zz);
        k.fill(fx0 + 1.0, 2.0, zz, fx0 + 3.0, 2.0, zz, "wood");
    } else {
        let xx = if dx > 0 { fx1 } else { fx0 };
        k.door(xx, 0.0, fz0 + 2.0, xx, 1.0, fz0 + 2.0);
        k.fill(xx, 2.0, fz0 + 1.0, xx, 2.0, fz0 + 3.0, "wood");
    }
}

/// 5×5 区画の家並み → (ボクセル, 原点（街ローカル）, 回転, セルの大きさ, 名前)
pub fn realize(_city: &City, bl: &BlockEntry) -> Option<(Vec<Vox>, V3, M3, f64, String)> {
    let BlockKind::Under { houses, lamps, tower, ox, oz } = &bl.kind else { return None };
    let (ox, oz) = (*ox, *oz);
    let mut k = Kit::new();
    for h in houses {
        house(&mut k, h.i * LOT - LOT / 2 - ox, h.j * LOT - LOT / 2 - oz, h.stories, &h.wall, h.door);
    }
    for &(i, j) in lamps {
        let (x, z) = (i * LOT - ox + 2, j * LOT - oz + 2); // 通りの区画の角寄り（真ん中は通れるように）
        k.fill(x as f64, 0.0, z as f64, x as f64, 2.0, z as f64, "hull_dark");
        k.light(x, 3, z, &lamp("街灯"));
    }
    if let Some(h) = tower.filter(|h| *h != 0) {
        // 広場の真ん中の、天井まで届く石の塔（明かりの輪つき）
        let (cx, cz) = (-ox, -oz);
        k.cylinder(cx as f64, 0.0, cz as f64, 2.2, h, "rock", false);
        for y in (3..h - 1).step_by(4) {
            for (dx, dz) in [(3, 0), (-3, 0), (0, 3), (0, -3)] {
                k.light(cx + dx, y, cz + dz, &lamp("塔の明かり"));
            }
        }
        k.door((cx - 2) as f64, 0.0, (cz + 1) as f64, (cx - 2) as f64, 1.0, (cz + 1) as f64);
    }
    let v = k.voxels();
    if v.is_empty() {
        return None;
    }
    let v = anchored(&v, 3);
    Some((v, [ox as f64, 0.0, oz as f64], v3::eye(), 1.0, "地下の家並み".into()))
}
