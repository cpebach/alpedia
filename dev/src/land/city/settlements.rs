//! A-03：街のほかの集落（村・住宅地・港・工業地帯・畑・鉱山）。地形と気候に合わせて自動で置く。
//!
//! 集落は街（City）の一種（kind "surface"、stype が種類）。建物はブロック（buildkit::Kit で組み立て、blockify が近くに来たら置く）。
//! 畑の畝・道・桟橋は軽い箱（街の箱と同じ。描くのは街の画面側）。村・港・鉱山・工業地帯には商人の店（shopfront::stand。家と同じ作り）。
//!
//! 場所の選び方（惑星の表面の候補地ごとに、高さ・水・傾き・気候・資源を調べる）：
//!   港：海辺（まわり 150 m に海、1 km の輪の 2 割以上が海。小さな湖・池は海ではない。A-48）の低い所／鉱山：山（高い・急）か硫黄の出る所／
//!   畑：平らで温かく、ほどよく湿った所／村：住める所（寒すぎ・乾きすぎでない）／工業地帯：硫黄の出る所か大きな街のそば／住宅地：大きな街のそば

use crate::core::paint::mats;
use std::collections::HashSet;
use std::f64::consts::PI;

use crate::core::buildkit::{anchored, Kit, LightOpt, Side, Vox};
use crate::core::planet::Planet;
use crate::util::rng::Rng;
use crate::util::v3::{M3, V3};

use super::cities::{base_name, fmax, fmin, name_of, region_of, GenCtx};
use super::types::*;
use super::util::*;
use super::shopfront::{self, Roof};
use super::{blockify, cities, cliffside, mine};
use crate::land::region::chronicle::{self, Origin};
use crate::land::megalopolis::transit;
use crate::land::region::potential::At;
use crate::land::region::{life, Region, Role};

/// 種類ごと：(種類, 名前の後ろ, 1 つの惑星での上限)
pub const KINDS: [(&str, &str, usize); 8] = [("village", "村", 60), ("farm", "農場", 24), ("port", "港", 12), ("mine", "鉱山", 14),
    ("industrial", "工業地帯", 10), ("residential", "住宅地", 16), ("hidden", "郷", 10), ("border", "関", 12)];
/// 集落どうしの間（m）
pub const MIN_SEP: f64 = 700.0;
const GROUND: V3 = [0.40, 0.36, 0.30];
const ROAD: V3 = [0.30, 0.30, 0.32];
const CROPS: [V3; 4] = [[0.42, 0.62, 0.22], [0.78, 0.68, 0.30], [0.30, 0.50, 0.20], [0.62, 0.55, 0.25]];
/// 水路
const CANAL: V3 = [0.22, 0.42, 0.55];
/// 空き家に生える草
const MOSS: &str = "plant";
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

/// 村の家の壁と屋根の素材
const HOUSE_WALLS: [&str; 4] = ["clay", "wood", "concrete", mats::ALU_CREAM];
const HOUSE_ROOFS: [&str; 4] = [mats::ALU_RED, "clay", mats::ALU_DARK, mats::ALU_NAVY];

fn house(rng: &mut Rng) -> Built {
    let mut k = Kit::new();
    let (w, d) = (rng.integers(3, 5), rng.integers(3, 5));
    let wall = HOUSE_WALLS[rng.integers(0, 4) as usize];
    let rf = HOUSE_ROOFS[rng.integers(0, 4) as usize];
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
    k.shell(-5.0, 0.0, -7.0, 5.0, 5.0, 7.0, mats::WOOD_RED, Side::Mat("wood".into()), Side::Wall);
    k.door(-2.0, 1.0, 7.0, 2.0, 4.0, 7.0);
    roof(&mut k, -6, 6, 6, -7, 7, mats::ALU_DARK);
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
    k.shell(-8.0, 0.0, -11.0, 8.0, 6.0, 11.0, mats::ALU_DARK, Side::Mat("concrete".into()), Side::Mat("steel".into()));
    k.door(-3.0, 1.0, 11.0, 3.0, 5.0, 11.0);
    k.crates(-6, 1, -9, 4, "wood");
    (k.voxels(), 1.0, "倉庫", 12)
}

/// れんがの倉庫（昔の港）
fn brick(_rng: &mut Rng) -> Built {
    let mut k = Kit::new();
    k.shell(-7.0, 0.0, -5.0, 7.0, 6.0, 5.0, "clay", Side::Mat("concrete".into()), Side::Mat(mats::ALU_DARK.into()));
    for x in (-5..6).step_by(2) {
        k.paint("glass", f(x), 4.0, 5.0, f(x), 4.0, 5.0, None);
        k.paint("glass", f(x), 4.0, -5.0, f(x), 4.0, -5.0, None);
    }
    k.door(-1.0, 1.0, 5.0, 1.0, 3.0, 5.0);
    (k.voxels(), 1.0, "れんがの倉庫", 8)
}

/// 渡し場の跡の碑
fn stone(_rng: &mut Rng) -> Built {
    let mut k = Kit::new();
    k.fill(-1.0, 0.0, -1.0, 1.0, 0.0, 1.0, "concrete");
    k.fill(0.0, 1.0, 0.0, 0.0, 2.0, 0.0, "rock");
    (k.voxels(), 1.0, "渡し場の碑", 1)
}

fn factory(_rng: &mut Rng) -> Built {
    let mut k = Kit::new();
    k.shell(-9.0, 0.0, -7.0, 9.0, 7.0, 7.0, "steel", Side::Mat("concrete".into()), Side::Mat(mats::ALU_DARK.into()));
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
        k.cylinder(x, 0.0, 0.0, 3.0, 6, mats::ALU_WHITE, true);
        k.dome(x, 6.0, 0.0, 3.0, mats::ALU_WHITE, 1.0);
    }
    (k.voxels(), 1.0, "タンク", 8)
}

/// 港のクレーン（柱と腕）
fn crane(_rng: &mut Rng) -> Built {
    let mut k = Kit::new();
    for x in [-2.0, 2.0] {
        for z in [-2.0, 2.0] {
            k.fill(x, 0.0, z, x, 14.0, z, mats::ALU_YELLOW);
        }
    }
    k.fill(-2.0, 14.0, -2.0, 2.0, 15.0, 2.0, mats::ALU_YELLOW);
    k.fill(-1.0, 15.0, -10.0, 1.0, 15.0, 10.0, mats::ALU_YELLOW);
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
    k.cylinder(0.0, 12.0, 0.0, 2.0, 1, mats::ALU_RED, false);
    k.shell(4.0, 0.0, -3.0, 9.0, 4.0, 3.0, "wood", Side::Mat("wood".into()), Side::Mat(mats::ALU_DARK.into()));
    k.door(6.0, 1.0, 3.0, 7.0, 2.0, 3.0);
    k.ellipsoid(-6.0, 0.0, 3.0, 3.0, 2.0, 3.0, "rock", 1.2, true);
    (k.voxels(), 1.0, "立て坑", 10)
}

/// 崖の鉱山町の、小さな立て坑の櫓
fn hoist(_rng: &mut Rng) -> Built {
    let mut k = Kit::new();
    for x in [-2.0, 2.0] {
        for z in [-2.0, 2.0] {
            k.fill(x, 0.0, z, x, 11.0, z, "wood");
        }
    }
    for y in [4.0, 8.0, 11.0] {
        k.fill(-2.0, y, -2.0, 2.0, y, -2.0, "wood");
        k.fill(-2.0, y, 2.0, 2.0, y, 2.0, "wood");
        k.fill(-2.0, y, -2.0, -2.0, y, 2.0, "wood");
        k.fill(2.0, y, -2.0, 2.0, y, 2.0, "wood");
    }
    k.cylinder(0.0, 12.0, 0.0, 2.0, 1, mats::ALU_RED, false);
    k.ellipsoid(5.0, 0.0, 0.0, 2.0, 2.0, 2.0, "rock", 1.2, true);
    (k.voxels(), 1.0, "立て坑の櫓", 5)
}

/// 関所の門（通りは z 方向）と、国境の石垣
fn gate(_rng: &mut Rng) -> Built {
    let mut k = Kit::new();
    k.fill(-8.0, 0.0, -2.0, 8.0, 7.0, 2.0, "rock");
    k.clear(-3.0, 0.0, -2.0, 3.0, 5.0, 2.0);
    k.shell(-8.0, 8.0, -3.0, 8.0, 11.0, 3.0, "wood", Side::Mat("wood".into()), Side::Mat("wood".into()));
    for x in (-6..7).step_by(3) {
        k.paint("glass", f(x), 10.0, 3.0, f(x), 10.0, 3.0, None);
        k.paint("glass", f(x), 10.0, -3.0, f(x), 10.0, -3.0, None);
    }
    roof(&mut k, -10, 10, 12, -4, 4, mats::ALU_DARK);
    for z in [-3, 3] {
        k.light(-4, 5, z, &LightOpt { name: Some("関所の明かり".into()), ..Default::default() });
    }
    (k.voxels(), 1.0, "関所", 9)
}

fn rampart(_rng: &mut Rng) -> Built {
    let mut k = Kit::new();
    k.fill(-7.0, 0.0, -1.0, 7.0, 5.0, 1.0, "rock");
    for x in (-7..8).step_by(3) {
        k.fill(f(x), 6.0, -1.0, f(x), 6.0, -1.0, "rock");
        k.fill(f(x), 6.0, 1.0, f(x), 6.0, 1.0, "rock");
    }
    (k.voxels(), 1.0, "石垣", 7)
}

/// 山の社
fn shrine(_rng: &mut Rng) -> Built {
    let mut k = Kit::new();
    k.fill(-4.0, 0.0, -4.0, 4.0, 1.0, 3.0, "rock");
    k.shell(-3.0, 1.0, -3.0, 3.0, 5.0, 1.0, "wood", Side::Mat("wood".into()), Side::Wall);
    k.door(0.0, 2.0, 1.0, 0.0, 3.0, 1.0);
    roof(&mut k, -5, 5, 6, -3, 2, mats::ALU_DARK);
    for x in [-3.0, 3.0] {
        k.fill(x, 0.0, 8.0, x, 5.0, 8.0, mats::WOOD_RED);
    }
    k.fill(-4.0, 6.0, 8.0, 4.0, 6.0, 8.0, mats::WOOD_RED);
    k.fill(-3.0, 4.0, 8.0, 3.0, 4.0, 8.0, mats::WOOD_RED);
    (k.voxels(), 1.0, "社", 8)
}

fn build_of(kind: &str, rng: &mut Rng) -> Built {
    match kind {
        "hoist" => hoist(rng),
        "gate" => gate(rng),
        "rampart" => rampart(rng),
        "shrine" => shrine(rng),
        "barn" => barn(rng),
        "silo" => silo(rng),
        "apartment" => apartment(rng),
        "warehouse" => warehouse(rng),
        "brick" => brick(rng),
        "stone" => stone(rng),
        "factory" => factory(rng),
        "tanks" => tanks(rng),
        "crane" => crane(rng),
        "headframe" => headframe(rng),
        _ => house(rng),
    }
}

// ---------------------------------------------------------------------------
// 置き方
// ---------------------------------------------------------------------------

type Items = Vec<(&'static str, f64, f64, f64)>;
type Areas = Vec<(f64, f64, f64, f64, &'static str)>;

/// 村の形（docs/都市と交通の生成アルゴリズム.md の 7.3）
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Form {
    /// 地域の計画の無い惑星：円
    Ring,
    /// 街道の両側に 1 列ずつ（z が街道の向き）
    Row,
    /// 谷：等高線に沿う列（z が等高線の向き）。down：下り坂の向き
    Terrace { down: V3 },
    /// 岸に沿う密集（z が海の向き）
    Shore,
    /// 平地の畑の中に散らばる
    Scatter,
}

/// 店の場所 (x, z, 向き)
type Shop = (f64, f64, f64);
/// 坑道の入り口の場所 (x, z)（鉱山）
type Pit = Option<(f64, f64)>;

/// 通りの両側の家（yaw = 0 が +z 向き。-x を向くのは +π/2、+x を向くのは -π/2）
fn face_x(sign: f64) -> f64 {
    -sign * PI / 2.0
}

/// [(建物の種類, x, z, 向き（ラジアン）)] と、畑・道の範囲 [(x, z, 半幅 x, 半幅 z, 種類)] と店の場所。街の中心から m
/// down：谷の村で、+x が下り坂なら 1・上り坂なら -1
fn layout(stype: &str, form: Form, down: f64, mouth: Option<(f64, f64)>, rng: &mut Rng) -> (Items, Areas, Shop, Pit) {
    let mut out: Items = vec![];
    let mut areas: Areas = vec![];
    let mut shop = (-6.0, -30.0, 0.0);
    let mut pit = None;
    match (stype, form) {
        ("village", Form::Row) => {
            // 間口の狭い家が、街道に向いて並ぶ。ところどころ空き地と納屋
            let gap = rng.integers(0, 14);
            for side in [-1.0, 1.0] {
                for k in 0..7 {
                    let i = k + if side > 0.0 { 7 } else { 0 };
                    let z = -39.0 + 13.0 * k as f64;
                    if i == 2 {
                        shop = (side * 9.5, z, face_x(-side));
                    } else if i != gap {
                        out.push(("house", side * rng.uniform(11.0, 12.5), z, face_x(-side)));
                    }
                }
                areas.push((side * 34.0, side * 14.0, 12.0, 26.0, "field"));
            }
            areas.push((0.0, 0.0, 4.0, 46.0, "road"));
        }
        ("village", Form::Terrace { .. }) => {
            // 等高線に沿う 3 段。どの家も下り坂を向き、段の前を細い道が通る
            for (j, x) in [-24.0, 2.0, 28.0].into_iter().enumerate() {
                for k in 0..6 {
                    let z = -34.0 + 13.5 * k as f64 + rng.uniform(-1.0, 1.0);
                    if (j, k) == (1, 1) {
                        shop = (x * down, z, face_x(down));
                    } else if rng.random() < 0.8 {
                        out.push(("house", x * down, z, face_x(down)));
                    }
                }
                areas.push(((x + 11.0) * down, 0.0, 2.0, 42.0, "road"));
            }
            areas.push((-44.0 * down, 0.0, 6.0, 30.0, "field"));
        }
        ("village", Form::Shore) => {
            for (j, z) in [6.0, -8.0, -22.0].into_iter().enumerate() {
                for k in 0..8 {
                    let x = -38.0 + 10.8 * k as f64;
                    if (j, k) == (1, 5) {
                        shop = (x, z, 0.0);
                    } else if rng.random() < 0.82 {
                        out.push(("house", x + rng.uniform(-0.5, 0.5), z, 0.0));
                    }
                }
            }
            areas.push((0.0, 15.0, 44.0, 2.0, "road"));
            areas.push((-20.0, 34.0, 2.0, 14.0, "pier"));
        }
        ("village", Form::Scatter) => {
            // 家ごとに、まわりに自分の畑
            let n = rng.integers(6, 10);
            let mut at: Vec<(f64, f64)> = vec![(-6.0, -30.0)];
            for _ in 0..200 {
                if at.len() as i64 > n {
                    break;
                }
                let (a, q) = (rng.uniform(0.0, 2.0 * PI), rng.uniform(16.0, 72.0));
                let p = (a.cos() * q, a.sin() * q);
                if at.iter().all(|o| (o.0 - p.0).hypot(o.1 - p.1) > 30.0) && p.0.abs() > 12.0 {
                    let side = p.0.signum();
                    out.push(("house", p.0, p.1, face_x(-side)));
                    areas.push((p.0 + side * 16.0, p.1, 8.0, 12.0, "field"));
                    at.push(p);
                }
            }
            areas.push((0.0, 0.0, 3.0, 70.0, "road"));
        }
        ("village", Form::Ring) => {
            let n = rng.integers(5, 10);
            for i in 0..n {
                let a = i as f64 / n as f64 * 2.0 * PI + rng.uniform(-0.2, 0.2);
                let r = rng.uniform(18.0, 40.0);
                out.push(("house", a.cos() * r, a.sin() * r, -a + PI / 2.0));
            }
            areas.push((0.0, 0.0, 4.0, 45.0, "road"));
            areas.push((0.0, 0.0, 45.0, 4.0, "road"));
        }
        ("farm", _) => {
            // 畑は、真ん中の道と、横切る水路で区切る
            out.extend([("barn", 0.0, 0.0, 0.0), ("silo", 14.0, -4.0, 0.0), ("house", -16.0, 4.0, 0.0)]);
            let n = rng.integers(2, 5);
            for k in 0..n {
                let fx = (k % 2) as f64 * 72.0 - 36.0;
                let fz = (k / 2) as f64 * 60.0 + 45.0;
                areas.push((fx, fz, 30.0, 24.0, "field"));
                if k >= 2 || n <= 2 {
                    areas.push((fx, if k >= 2 { 75.0 } else { 73.0 }, 30.0, 2.0, "canal"));
                }
            }
            areas.push((0.0, if n > 2 { 72.0 } else { 44.0 }, 2.0, if n > 2 { 58.0 } else { 30.0 }, "road"));
            if form != Form::Ring {
                out.push(("house", 78.0, 40.0, face_x(-1.0)));
                if n > 2 {
                    out.push(("house", -78.0, 92.0, face_x(1.0)));
                }
            }
        }
        ("port", Form::Shore) => {
            // 海辺の町と港は 1 つ：岸の通りに面して家が 3 列に詰まり、その前が古い船だまり（2 本の細い桟橋・れんがの倉庫）、
            // 横にまっすぐな新しい埠頭（クレーン・タンク）
            for (j, z) in [16.0, 3.0, -10.0].into_iter().enumerate() {
                for k in 0..6 {
                    let x = -78.0 + 10.8 * k as f64;
                    if (j, k) == (0, 5) {
                        shop = (x, z, 0.0);
                    } else if !(j == 2 && k >= 3) && rng.random() < 0.88 {
                        out.push(("house", x + rng.uniform(-0.4, 0.4), z, 0.0));
                    }
                }
            }
            areas.push((-52.0, 25.0, 34.0, 2.0, "road"));
            out.extend([("brick", -36.0, -16.0, 0.0), ("crane", 20.0, 12.0, 0.0), ("tanks", 34.0, -12.0, 0.0), ("warehouse", 18.0, -22.0, 0.0)]);
            areas.push((-40.0, 40.0, 2.0, 12.0, "pier"));
            areas.push((-26.0, 40.0, 2.0, 12.0, "pier"));
            areas.push((18.0, 30.0, 28.0, 6.0, "pier"));
            areas.push((0.0, 0.0, 2.0, 24.0, "road"));
        }
        ("port", _) => {
            out.extend([("warehouse", -20.0, -18.0, 0.0), ("crane", 18.0, 12.0, 0.0), ("house", -30.0, 20.0, 0.3), ("house", -8.0, 28.0, -0.2),
                        ("tanks", 30.0, -20.0, 0.0)]);
            areas.push((0.0, 30.0, 40.0, 6.0, "pier"));
        }
        ("mine", Form::Terrace { .. }) => {
            // 鉱山・山の町・洞窟の口は 1 つ：山側に坑口、その前に櫓と積み場、下の段に坑夫の家が等高線に沿って並ぶ
            let m = mouth.unwrap_or((-34.0 * down, 0.0));
            pit = Some(m);
            out.push(("headframe", -14.0 * down, 22.0, 0.0));
            out.push(("warehouse", -12.0 * down, -26.0, 0.0));
            for (j, x) in [6.0, 22.0, 38.0].into_iter().enumerate() {
                for k in 0..6 {
                    let z = -32.0 + 12.5 * k as f64 + rng.uniform(-0.8, 0.8);
                    if (j, k) == (0, 2) {
                        shop = (x * down, z, face_x(down));
                    } else if rng.random() < 0.85 {
                        out.push(("house", x * down, z, face_x(down)));
                    }
                }
                areas.push(((x + 7.5) * down, 0.0, 2.0, 38.0, "road"));
            }
            areas.push((-10.0 * down, 0.0, 14.0, 4.0, "road"));
        }
        ("mine", _) => {
            out.push(("headframe", 0.0, 0.0, 0.0));
            pit = Some((25.0, -10.0));
            out.extend([("house", -18.0, 12.0, 0.5), ("warehouse", -25.0, -20.0, 0.0)]);
            areas.push((0.0, 0.0, 30.0, 4.0, "road"));
        }
        ("border", _) => {
            // 国境の石垣に門が 1 つ。人と荷はここだけを通るので、門の前に宿・店・倉庫が密集し、離れるほどまばらになる
            out.push(("gate", 0.0, 0.0, 0.0));
            for s in [-1.0, 1.0] {
                out.extend((0..4).map(|k| ("rampart", s * (15.5 + 15.0 * k as f64), 0.0, 0.0)));
                for (j, x) in [11.0, 23.0, 35.0].into_iter().enumerate() {
                    for e in [-1.0, 1.0] {
                        for k in 0..6 {
                            let z = e * (14.0 + 11.0 * k as f64);
                            let p = 1.0 - 0.13 * k as f64 - 0.28 * j as f64;
                            if (j, k) == (0, 0) && s > 0.0 && e > 0.0 {
                                shop = (x, z, face_x(-s));
                            } else if rng.random() < p {
                                out.push(("house", s * x, z, face_x(-s)));
                            }
                        }
                    }
                }
                for e in [-1.0, 1.0] {
                    areas.push((s * 29.0, e * 30.0, 1.5, 24.0, "road"));
                }
            }
            areas.push((0.0, 0.0, 4.0, 74.0, "road"));
        }
        ("hidden", _) => {
            // 秘境の郷：山を背にした社と、少しの家と段々の畑
            out.push(("shrine", -26.0 * down, 0.0, face_x(down)));
            for (j, x) in [-2.0, 18.0].into_iter().enumerate() {
                for k in 0..4 {
                    let z = -24.0 + 15.0 * k as f64 + rng.uniform(-2.0, 2.0);
                    if (j, k) == (0, 3) {
                        shop = (x * down, z, face_x(down));
                    } else if rng.random() < 0.75 {
                        out.push(("house", x * down, z, face_x(down)));
                    }
                }
                areas.push(((x + 10.0) * down, 0.0, 2.0, 30.0, "road"));
            }
            for k in 0..3 {
                areas.push(((40.0 + 9.0 * k as f64) * down, 0.0, 3.0, 24.0, "field"));
            }
            areas.push((-10.0 * down, 0.0, 10.0, 2.0, "road"));
        }
        ("industrial", _) => {
            out.extend([("factory", 0.0, 0.0, 0.0), ("factory", 0.0, 30.0, 0.0), ("warehouse", 35.0, 10.0, 0.0), ("tanks", -32.0, 8.0, 0.0)]);
            areas.push((0.0, -20.0, 50.0, 4.0, "road"));
        }
        ("residential", _) => {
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
    (out, areas, shop, pit)
}

/// 衰えがここを越えた町には人が住まない
pub const DESERTED: f64 = 0.7;
/// 空き家が崩れ始める衰え
const WORN: f64 = 0.35;

/// 衰えた町の建物：屋根と壁が落ち、窓が抜け、床と残った壁に草が付く
pub fn crumble(vox: &mut Vec<Vox>, decay: f64, rng: &mut Rng) {
    if decay < WORN || (decay < DESERTED && rng.random() > (decay - WORN) / (DESERTED - WORN)) {
        return;
    }
    let top = vox.iter().map(|v| v.0[1]).max().unwrap_or(0).max(1) as f64;
    // 建物ごとに崩れた隅を決め、そこから離れるほど残る
    let (sx, sz) = (rng.random() < 0.5, rng.random() < 0.5);
    let (w, d) = vox.iter().fold((1i64, 1i64), |m, v| (m.0.max(v.0[0].abs()), m.1.max(v.0[2].abs())));
    let hit = rng.uniform(0.5, 1.0);
    let old = std::mem::take(vox);
    for mut v in old {
        let [x, y, z] = v.0;
        if v.2.is_some() || (v.1 == "glass" && rng.random() < 0.85) {
            continue; // 扉・明かり・窓
        }
        let (a, b) = ((x as f64 / w as f64) * if sx { 1.0 } else { -1.0 }, (z as f64 / d as f64) * if sz { 1.0 } else { -1.0 });
        let p = (y as f64 / top) * (0.75 + 0.5 * (a + b)) * hit;
        if y > 0 && p > 0.45 + 0.25 * rng.random() {
            continue;
        }
        if rng.random() < if y == 0 { 0.6 } else { 0.22 } {
            v.1 = MOSS.into();
        }
        vox.push(v);
    }
}

fn half_of(kind: &str) -> f64 {
    match kind {
        "barn" => 9.0,
        "warehouse" => 12.0,
        "factory" => 11.0,
        "crane" => 10.0,
        "headframe" => 10.0,
        "gate" | "shrine" => 9.0,
        "rampart" => 7.0,
        "tanks" | "brick" => 8.0,
        "stone" => 1.5,
        _ => 6.0,
    }
}

/// 家のまわり・通り・畑の地面を塗る。塗った所には草木が生えない（通りや家の中から木が出ていた）
fn paint(city: &City, planet: &Planet, d0: V3, fr: &M3, areas: &Areas) {
    const CELL: f64 = 2.0;
    const YARD: V3 = [0.44, 0.40, 0.30];
    let mut rects: Vec<(f64, f64, f64, f64, u8)> = city.blocks.iter().filter_map(|b| match &b.kind {
        BlockKind::Lazy { kind, x, z, .. } => { let h = half_of(kind) + 1.0; Some((*x, *z, h, h, 1)) }
        _ => None,
    }).collect();
    rects.extend(areas.iter().filter(|a| a.4 != "pier").map(|a| (a.0, a.1, a.2, a.3, match a.4 { "road" => 2, "field" => 3, _ => 1 })));
    let half = rects.iter().map(|q| (q.0.abs() + q.2).max(q.1.abs() + q.3)).fold(0.0, f64::max) + CELL;
    let n = (2.0 * half / CELL).ceil() as usize;
    let mut codes = vec![0u8; n * n];
    for q in &rects {
        let to = |v: f64| (((v + half) / CELL).round().max(0.0) as usize).min(n);
        for i in to(q.0 - q.2)..to(q.0 + q.2) {
            for k in to(q.1 - q.3)..to(q.1 + q.3) {
                codes[i * n + k] = q.4;
            }
        }
    }
    let _ = planet.shape_arc().set_pave_grid(&format!("town:{}", city.id), d0, fr[0], fr[2], -half, -half, CELL, n, n, codes, vec![YARD, ROAD, GROUND]);
}

/// 集落を組み立てる：建物（city.blocks）・畑と道と桟橋（箱）・店（村・港・鉱山・工業地帯）。city.x は地表の真ん中
/// face：前（+Z）の向き（港は海・ほかは街道の向き。無ければ乱数）。through：村を通り抜ける街道の向き（z が街道でない形のとき）
#[allow(clippy::too_many_arguments)]
pub fn build(city: &mut City, planet: &Planet, d0: V3, rng: &mut Rng, stype: &str, face: Option<V3>, form: Form, through: Option<V3>, ferry: bool, mouth: Option<(V3, usize)>) {
    let pc = planet.center;
    let f0 = frame(d0, None);
    let ang = rng.uniform(0.0, PI);
    let (ca, sa) = (ang.cos(), ang.sin());
    let fr: M3 = match face {
        Some(a) => frame(d0, Some(a)),
        None => [add(scl(f0[0], ca), scl(f0[2], sa)), f0[1], add(scl(f0[0], -sa), scl(f0[2], ca))],
    };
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

    let down = match form {
        Form::Terrace { down } if dot(down, fr[0]) < 0.0 => -1.0,
        _ => 1.0,
    };
    let local = |q: V3| { let p = sub(scl(q, norm(sub(cx, pc))), sub(cx, pc)); (dot(p, fr[0]), dot(p, fr[2])) };
    let (mut items, mut areas, shop, pit) = layout(stype, form, down, mouth.map(|m| local(m.0)), rng);
    // 坑道の入り口：建物の奥がそのまま洞窟（または掘った坑道）
    let pit = pit.and_then(|m| {
        let (d, out) = (unit(sub(at(m.0, m.1).0, pc)), sub(scl(fr[0], -m.0), scl(fr[2], m.1)));
        match mouth.and_then(|(_, j)| mine::natural(planet, j)) {
            Some(x) => Some(x),
            None => mine_spots(d, out, planet.radius).into_iter().find_map(|q| mine::dug(planet, q, sub(cx, madd(pc, q, gr[0])), 1.0, 0.0, &|_, _, _, _| true)),
        }
    });
    if let Some(m) = &pit {
        let mid = local(unit(madd(m.o, m.f[2], -0.5 * m.len as f64)));
        let r = (m.half as f64).hypot(0.5 * m.len as f64) + 3.0;
        items.retain(|i| (i.1 - mid.0).hypot(i.2 - mid.1) > half_of(i.0) + r);
        let front = local(unit(madd(m.o, m.f[2], 4.0)));
        areas.push((mid.0, mid.1, r - 2.0, r - 2.0, "yard"));
        areas.push((front.0, front.1, 3.0, 3.0, "yard"));
    }
    // 通り抜ける街道 (x, z) の向き。その上の家はやめる
    let through = through.map(|t| { let (x, z) = (dot(t, fr[0]), dot(t, fr[2])); let l = x.hypot(z).max(1e-9); (x / l, z / l) });
    if let Some((x, z)) = through {
        items.retain(|i| (i.1 * z - i.2 * x).abs() > half_of(i.0) + 2.0 || i.1.hypot(i.2) > 60.0);
    }
    if ferry {
        items.push(("stone", 6.0, 6.5, 0.0));
    }
    // 建物：形（ボクセル）は近くに来たときに作る（realize）。ここでは置き場所だけ
    for (kind, x, z, yaw) in items {
        let half = half_of(kind);
        let seed = rng.integers(0, 1 << 30);
        steps_to_door(city, planet, kind, x, z, yaw, seed);
        city.blocks.push(BlockEntry {
            bld: -1,
            kind: BlockKind::Lazy { kind: kind.into(), x, z, yaw, seed },
            origin: Some(add(scl(fr[0], x), scl(fr[2], z))),
            radius: half * 1.5 + 12.0,
        });
    }
    areas.push((shop.0, shop.1, 6.0, 6.0, "yard"));
    paint(city, planet, d0, &fr, &areas);
    if let Some(m) = pit {
        mine::place(city, planet, m);
    }
    // 畑・道・桟橋：4〜6 m の小さな箱を地面に沿って並べる（地面の高さはまとめて調べる）
    let mut tiles: Vec<(f64, f64, f64, &str, V3)> = vec![];
    for (ax, az, hx, hz, kind) in areas.into_iter().filter(|a| a.4 != "yard") {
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
    if let Some((x, z)) = through {
        for k in -11..=11 {
            tiles.push((x * 4.0 * k as f64, z * 4.0 * k as f64, 4.0, "road", ROAD));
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
                if *kind == "canal" {
                    city.add(sub(madd(p, d, 0.03), cx), tf, [tile / 2.0, 0.1, tile / 2.0 * 0.6], CANAL, None, false, -1, "ground");
                } else if *kind == "field" {
                    city.add(sub(madd(p, d, 0.06), cx), tf, [tile / 2.0, 0.12, tile / 2.0 * 0.8], *col, None, false, -1, "ground");
                } else {
                    city.add(sub(madd(p, d, 0.05), cx), tf, [tile / 2.0, 0.08, tile / 2.0], ROAD, None, false, -1, "ground");
                }
            }
        }
    }
    // 店（商人）
    if city.decay < DESERTED && matches!(stype, "village" | "port" | "mine" | "industrial" | "hidden" | "border") {
        let (p, up, wet) = at(shop.0, shop.1);
        if wet <= 0.0 {
            // yaw = 0 が +z。家と同じ向きの決まり
            let (sn, cs) = shop.2.sin_cos();
            let front = sub(scl(fr[2], cs), scl(fr[0], sn));
            let _ = up;
            // 村の家と同じ作り。工業地帯は倉庫と同じ
            let look = if stype == "industrial" {
                shopfront::Look { wall: mats::ALU_DARK, floor: "concrete", lintel: "steel", roof: Roof::Flat("steel") }
            } else {
                let (w, r) = (HOUSE_WALLS[rng.integers(0, 4) as usize], HOUSE_ROOFS[rng.integers(0, 4) as usize]);
                shopfront::Look { wall: w, floor: "wood", lintel: w, roof: Roof::Gable(r) }
            };
            shopfront::stand(city, planet, rng, p, front, &look, (4, 3), 0.0, 0, "trader");
        }
    }
    if city.parts.is_empty() {
        city.add([0.0; 3], crate::util::v3::eye(), [1.0, 0.05, 1.0], GROUND, None, false, -1, "ground");
    }
    blockify::extract(city);
    city.finish();
    city.radius = city.radius.max(blockify::extent(city) + 1.0);
}

/// 扉のある建物の床を、足もとのいちばん高い地面からこれだけ上に（m）。床の板の分は地面に沈める
const FLOOR_UP: f64 = 0.25;

/// 扉：(x の真ん中, 半分の幅, 床の板のセル y, 扉の前の床の縁のセル z)。扉は前（+z）の壁にある
fn door_of(vox: &[Vox]) -> Option<(f64, f64, i64, i64)> {
    let door = |v: &&Vox| v.2.as_ref().is_some_and(|d| d["def"] == "door");
    let y = vox.iter().filter(door).map(|v| v.0[1]).min()?;
    let low: Vec<[i64; 3]> = vox.iter().filter(door).map(|v| v.0).filter(|c| c[1] == y).collect();
    let (a, b) = (low.iter().map(|c| c[0]).min()?, low.iter().map(|c| c[0]).max()?);
    let mut z = low[0][2];
    while vox.iter().any(|v| v.0 == [a, y - 1, z + 1]) {
        z += 1;
    }
    Some(((a + b) as f64 / 2.0, (b - a + 1) as f64 / 2.0, y - 1, z))
}

/// 建物の足もと：(地面の高さ（いちばん高い・低い所。中心から m）, 真ん中の水の深さ, 向き（行が 右・上・前）)
fn footing(city: &City, planet: &Planet, x: f64, z: f64, yaw: f64, half: f64) -> (f64, f64, f64, M3) {
    let fr = city.f.unwrap_or_else(crate::util::v3::eye);
    let mut dirs = vec![];
    for dx in [-half, 0.0, half] {
        for dz in [-half, 0.0, half] {
            dirs.push(unit(sub(add(add(city.x, scl(fr[0], x + dx)), scl(fr[2], z + dz)), planet.center)));
        }
    }
    let (gr, wr) = ground(planet, &dirs);
    let up = dirs[4];
    let tf = frame(up, Some(fr[2]));
    let right = add(scl(tf[0], yaw.cos()), scl(tf[2], yaw.sin()));
    (fmax(&gr), fmin(&gr), wr[4] - gr[4], [right, up, cross(right, up)])
}

/// 扉の前に、床から外の地面までの段を置く
fn steps_to_door(city: &mut City, planet: &Planet, kind: &str, x: f64, z: f64, yaw: f64, seed: i64) {
    let (vox, s, _, half) = build_of(kind, &mut Rng::new(seed));
    let Some((xd, w, y, zd)) = door_of(&vox) else { return };
    let (top, _, wet, f) = footing(city, planet, x, z, yaw, half as f64);
    if wet > 0.3 {
        return;
    }
    let base = madd(sub(madd(planet.center, f[1], top + FLOOR_UP + y as f64 * s), city.x), f[0], xd * s);
    shopfront::front_steps(city, planet, base, f, (zd as f64 + 0.5) * s, w * s, -1);
}

/// 遅れて作る建物：Lazy の中身から (ボクセル, 原点（街ローカル）, 回転（列が軸）, セルの大きさ, 名前)。水の中なら None
pub fn realize(city: &City, bl: &BlockEntry, planet: &Planet) -> Option<(Vec<Vox>, V3, M3, f64, String)> {
    let BlockKind::Lazy { kind, x, z, yaw, seed } = &bl.kind else { return None };
    let (x, z, yaw) = (*x, *z, *yaw);
    let pc = planet.center;
    let mut rng = Rng::new(*seed);
    let (mut vox, s, name, half) = build_of(kind, &mut rng);
    let enter = door_of(&vox).is_some();
    if !matches!(kind.as_str(), "stone" | "rampart") {
        crumble(&mut vox, city.decay, &mut rng);
    }
    let (top, low, wet, [right, up, front]) = footing(city, planet, x, z, yaw, half as f64);
    if wet > 0.3 && kind != "crane" {
        return None; // 水の中には建てない
    }
    let rot: M3 = [[right[0], up[0], front[0]], [right[1], up[1], front[1]], [right[2], up[2], front[2]]];
    // 扉のある建物は床の板の分だけ沈める（外から段差なしで入れる）
    let foot = madd(pc, up, if enter { top + FLOOR_UP - s } else { top });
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

/// 岸の向き：まわりの輪で海のある方の平均（海が無ければ None）
fn sea_dir(pl: &Planet, d: V3) -> Option<V3> {
    let f = frame(d, None);
    let mut dirs = vec![];
    let mut pts = vec![];
    for rr in [60.0, 150.0] {
        for a in ring_angles(16) {
            let t = add(scl(f[0], a.cos()), scl(f[2], a.sin()));
            dirs.push(t);
            pts.push(unit(madd(d, t, rr / pl.radius)));
        }
    }
    let (g, w) = ground(pl, &pts);
    let s = (0..pts.len()).filter(|&k| w[k] > g[k] + 0.2).fold([0.0; 3], |s, k| add(s, dirs[k]));
    if crate::util::v3::norm(s) > 1e-6 { Some(unit(s)) } else { None }
}

/// 地域の計画の集落の 1 つ：(集落の番号, 細かく選び直した場所, 種類の候補（先の物から）)
fn regional(pl: &Planet, rg: &Region, taken: &HashSet<usize>, g: &GenCtx) -> Vec<(usize, V3, Vec<&'static str>)> {
    let mut order: Vec<usize> = rg.ranked();
    order.extend((0..rg.hamlets.len()).filter(|&k| !rg.hamlets[k].role.plain()));
    let mut out = vec![];
    let n_live = order.iter().filter(|&&k| rg.hamlets[k].role.plain() && !taken.contains(&k)).count();
    let mut nth = 0;
    // 集落が 2 つだけの小さな島：港町は 1 つ（もう 1 つは奥の村）
    let lab = rg.field.grid.land_labels();
    let mut isle_port: HashSet<i64> = HashSet::new();
    // 港町は、島へ渡る船の来られる岸だけ（陸に閉じた湖には作らない。X-68）
    let good = transit::voyage_sea(&rg.field.grid);
    let ship = |d: V3| good.iter().any(|x| *x) && sea_dir(pl, d).map_or(false, |o| transit::port_site(pl, &rg.field.grid, &good, d, o));
    for k in order {
        let h = &rg.hamlets[k];
        if taken.contains(&k) || g.in_mega(h.d, pl.radius) {
            continue;
        }
        nth += 1;
        let sp = cities::spots(h.d, pl.radius);
        let ds: Vec<V3> = sp.iter().map(|x| x.0).collect();
        let pr = probe(pl, &ds);
        let sea = if rg.field.by_sea[h.node] { Some(sea_near(pl, &ds, 12)) } else { None };
        let kind = |i: usize| classify(pl, ds[i], pr.h[i], pr.relief[i], pr.wet_mid[i], pr.t[i], pr.m[i], false, sea.as_ref().map(|s| s[i]));
        let cost = |i: usize| pr.relief[i] + 100.0 * pr.wet_mid[i] + 0.02 * sp[i].1;
        let mut ix: Vec<usize> = (0..sp.len()).filter(|&i| pr.wet_mid[i] <= 0.3).collect();
        ix.sort_by(|a, b| cost(*a).total_cmp(&cost(*b)).then(a.cmp(b)));
        // 漁村：岸に港を作れる所があればそこ
        let l = lab[h.node];
        let small = rg.hamlets.iter().filter(|x| lab[x.node] == l).count() <= 2;
        if small && isle_port.contains(&l) {
            if let Some(&i) = ix.first() {
                out.push((k, ds[i], vec!["village"]));
            }
            continue;
        }
        if let Some(&i) = ix.iter().find(|&&i| sea.is_some() && kind(i) == Some("port") && ship(ds[i])) {
            isle_port.insert(l);
            out.push((k, ds[i], vec!["port", "village"]));
            continue;
        }
        let Some(&i) = ix.first() else { continue };
        let kinds: Vec<&'static str> = if h.role == Role::Mine {
            if pr.relief[i] < 45.0 { vec!["mine"] } else { vec![] }
        } else if h.role == Role::Hidden {
            if pr.relief[i] < 40.0 { vec!["hidden"] } else { vec![] }
        } else if h.role == Role::Border {
            if pr.relief[i] < 30.0 { vec!["border"] } else { vec![] }
        } else {
            match kind(i) {
                // 畑に向く土地：人の行き来で育った所（渡し場・谷口の大きいほう）は村、育たなかった所は農場
                Some("farm") if matches!(h.role, Role::Ferry | Role::Foot) && nth * 5 <= n_live * 3 => vec!["village", "farm"],
                Some("farm") => vec!["farm", "village"],
                // 船の来られない岸：漁村
                Some("port") => vec!["village"],
                Some("mine") if pr.relief[i] < 22.0 => vec!["mine", "village"],
                Some(x) => vec![x],
                None if pr.relief[i] < 22.0 && pr.t[i] > -0.05 => vec!["village"],
                None => vec![],
            }
        };
        out.push((k, ds[i], kinds));
    }
    out
}

/// 惑星 pl の集落（City のリスト）。region：地域の計画と、もう街になった集落（あれば、集落はその場所に作る）
pub fn generate(made: &[City], pl: &Planet, pi: usize, seed: &str, g: &mut GenCtx, region: Option<(&Region, &HashSet<usize>)>) -> Vec<City> {
    let mut out = vec![];
    if pl.radius < 3000.0 {
        return out;
    }
    let air = air_pressure(pl) > 0.0;
    let mut count = [0usize; KINDS.len()];
    let limit: Vec<usize> = KINDS.iter().map(|k| if air { k.2 } else if k.0 == "mine" { 4 } else { 0 }).collect();
    // 秘境・関所は地域の計画のある惑星だけ
    let wild = |k: usize| !matches!(KINDS[k].0, "hidden" | "border");
    let host: Vec<&City> = made.iter().filter(|c| c.host == pi && c.kind == "surface").collect();
    let mut placed: Vec<V3> = host.iter().map(|c| unit(sub(c.x, pl.center))).collect();
    let n_host = placed.len();
    let up_s = unit(sub(g.spawn, pl.center));
    let mut rng = rng_of(&format!("settle|{seed}"));
    // 候補地：ほぼ等間隔（フィボナッチ球面）と、大きな街のまわり
    let th0 = rng.uniform(0.0, 2.0 * PI);
    if let Some((rg, taken)) = region {
        for (k, d, kinds) in regional(pl, rg, taken, g) {
            let Some(&st) = kinds.iter().find(|s| count[kind_ix(s)] < limit[kind_ix(s)]) else { continue };
            let face = if st == "port" { sea_dir(pl, d) } else { rg.hamlets[k].along };
            let h = &rg.hamlets[k];
            let mut look = Look { face, origin: Some(Origin::of(h)), decay: life::town_decay(&format!("{seed}|{k}"), h, rg.layers.at[h.node][At::Ore as usize]), ..Look::default() };
            let mut d = d;
            if st == "mine" {
                // 鉱山は、近くの洞窟の口か崖と 1 つの町になる
                // （どちらもあれば半々）
                let mouth = cave_mouth(pl, h.d, &placed);
                let cliff = if mouth.is_none() || rng_of(&format!("mine|{seed}|{k}")).random() < 0.5 { cliffside::seek(pl, d, h.d) } else { None };
                if let Some(site) = cliff {
                    let mut srng = rng_of(&format!("settle|{seed}|{k}"));
                    if let Some(mut c) = cliffside::mine_town(pl, pi, &site, &format!("s{k}"), look.decay, &mut srng, g) {
                        c.origin = look.origin;
                        placed.push(site.d);
                        count[kind_ix(st)] += 1;
                        out.push(c);
                        continue;
                    }
                }
                if let Some((m, j, at)) = mouth {
                    look.mouth = Some((m, j));
                    d = at;
                }
                let w = look.mouth.map(|m| unit(sub(d, m.0))).or_else(|| downhill(pl, d));
                if let Some(w) = w {
                    look = Look { face: Some(cross(d, w)), form: Form::Terrace { down: w }, ..look };
                }
            }
            match (st, h.role) {
                ("port", _) => look = Look { form: Form::Shore, ..look },
                ("village", Role::Fishing) => {
                    if let Some(s) = sea_dir(pl, d) {
                        look = Look { face: Some(s), form: Form::Shore, through: h.along, ..look };
                    }
                }
                ("village", Role::Foot) => {
                    if let Some(w) = downhill(pl, d) {
                        look = Look { face: Some(cross(d, w)), form: Form::Terrace { down: w }, through: h.along, ..look };
                    }
                }
                ("hidden", _) => {
                    let w = downhill(pl, d).unwrap_or(frame(d, None)[0]);
                    look = Look { face: Some(cross(d, w)), form: Form::Terrace { down: w }, ..look };
                }
                ("village", Role::Farm) if h.flow < ROW_FLOW => look.form = Form::Scatter,
                _ => {}
            }
            if look.form == Form::Ring && (st == "farm" || h.along.is_some()) {
                look.form = Form::Row;
            }
            out.push(make(pl, pi, d, st, look, &format!("s{k}"), &mut rng_of(&format!("settle|{seed}|{k}")), g));
            placed.push(d);
            count[kind_ix(st)] += 1;
        }
    }
    let mut cand: Vec<(V3, bool)> = if region.is_some() { vec![] } else { fib_dirs(900, th0).into_iter().map(|d| (d, false)).collect() };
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
        if (0..KINDS.len()).filter(|&k| wild(k)).all(|k| count[k] >= limit[k]) {
            break; // 全部の種類が数に達した（残りの候補の資源を調べない。A-27）
        }
        let (d, near) = cand[oi];
        if g.in_mega(d, pl.radius) {
            continue;
        }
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
        if st == "port" {
            if let Some((rg, _)) = region {
                let good = transit::voyage_sea(&rg.field.grid);
                if !good.iter().any(|x| *x) || !sea_dir(pl, d).map_or(false, |o| transit::port_site(pl, &rg.field.grid, &good, d, o)) {
                    continue; // 島へ渡る船の来られない岸
                }
            }
        }
        // 地域の計画のある惑星では「s番号」は集落の番号なので、街のまわりの集落は「n番号」にする
        let tail = format!("{}{oi}", if region.is_some() { "n" } else { "s" });
        out.push(make(pl, pi, d, st, Look::default(), &tail, &mut rng_of(&format!("settle|{seed}|{tail}")), g));
        placed.push(d);
        count[ki] += 1;
    }
    out
}

/// 村の向き・形・できた理由
struct Look {
    face: Option<V3>,
    form: Form,
    through: Option<V3>,
    origin: Option<Origin>,
    /// 洞窟の口（鉱山の坑口にする）：(向き, 最初のカプセルの番号)
    mouth: Option<(V3, usize)>,
    decay: f64,
}

impl Default for Look {
    fn default() -> Look {
        Look { face: None, form: Form::Ring, through: None, origin: None, mouth: None, decay: 0.0 }
    }
}

/// 坑道の入り口を探す場所：決めた所 d と、そのまわり
fn mine_spots(d: V3, out: V3, r: f64) -> Vec<V3> {
    let f = frame(d, Some(out));
    let mut v = vec![d];
    for q in [6.0, 12.0, 20.0, 30.0] {
        v.extend([(0.0, -1.0), (1.0, 0.0), (-1.0, 0.0), (0.7, -0.7), (-0.7, -0.7)].map(|(x, z)| unit(madd(madd(d, f[0], x * q / r), f[2], z * q / r))));
    }
    v
}

/// 近くの洞窟の口：(口の向き, 最初のカプセルの番号, 町の真ん中にする場所)。口の外、坂を下った平らな所を選ぶ
fn cave_mouth(pl: &Planet, d: V3, placed: &[V3]) -> Option<(V3, usize, V3)> {
    let e = pl.earth()?;
    let far = |a: V3, b: V3| dot(a, b).clamp(-1.0, 1.0).acos() * pl.radius;
    // 洞窟ごとの最初のカプセルが、地表の口
    let mut first = HashSet::new();
    let mut c: Vec<(f64, usize)> = (0..e.cave_a.len()).filter(|&j| first.insert(e.cave_id[j])).map(|j| (far(unit(e.cave_a[j]), d), j)).filter(|x| x.0 < 1800.0).collect();
    c.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    for (_, j) in c {
        let m = unit(e.cave_a[j]);
        let out = sub(e.cave_a[j], e.cave_b[j]);
        let out = madd(out, m, -dot(out, m));
        let gm = ground(pl, &[m]).0[0];
        if norm(out) < 1e-6 || (norm(e.cave_a[j]) - gm).abs() > 12.0 {
            continue; // 地表に開いていない
        }
        let at = unit(madd(m, unit(out), 46.0 / pl.radius));
        let pr = probe(pl, &[at]);
        if pr.wet_mid[0] == 0.0 && pr.relief[0] < 45.0 && placed.iter().all(|q| far(*q, at) > 400.0) {
            if mine::natural(pl, j).is_some() {
                return Some((m, j, at));
            }
        }
    }
    None
}

/// 街道沿いの列の村にする、街道を通る量（これより少ない農村は散らばる）
const ROW_FLOW: f64 = 0.02;

/// 下り坂の向き（地表に沿う単位ベクトル）。ほぼ平らなら None
fn downhill(pl: &Planet, d: V3) -> Option<V3> {
    let f = frame(d, None);
    let t: Vec<V3> = ring_angles(12).into_iter().map(|a| add(scl(f[0], a.cos()), scl(f[2], a.sin()))).collect();
    let pts: Vec<V3> = t.iter().map(|t| unit(madd(d, *t, 60.0 / pl.radius))).collect();
    let (g, _) = ground(pl, &pts);
    let m = g.iter().sum::<f64>() / g.len() as f64;
    let s = (0..t.len()).fold([0.0; 3], |s, k| add(s, scl(t[k], (m - g[k]) / 6.0)));
    if crate::util::v3::norm(s) > 1.5 { Some(unit(s)) } else { None }
}

/// 集落 1 つ（種類 st。tail：id の終わり）
#[allow(clippy::too_many_arguments)]
fn make(pl: &Planet, pi: usize, d: V3, st: &'static str, look: Look, tail: &str, srng: &mut Rng, g: &mut GenCtx) -> City {
    // 村の名前は、できた理由から（〇〇橋・〇〇宿・〇〇浦・〇〇口）
    let end = match look.origin {
        Some(o) if st == "village" => chronicle::suffix(o),
        _ => KINDS[kind_ix(st)].1,
    };
    let mut name = base_name(&name_of(srng, g.used_names, false)) + end;
    while g.used_names.contains(&name) {
        name += &srng.integers(2, 99).to_string();
    }
    g.used_names.insert(name.clone());
    let mut c = City::new(&format!("{}{}-{tail}", pl.id, pi), &name, "surface", pi);
    c.stype = st.into();
    c.origin = look.origin;
    c.decay = look.decay;
    let ferry = st == "village" && look.origin.map_or(false, |o| o.role == Role::Ferry);
    build(&mut c, pl, d, srng, st, look.face, look.form, look.through, ferry, look.mouth);
    c.region = region_of(&c, pl);
    c.home = pi;
    c
}
