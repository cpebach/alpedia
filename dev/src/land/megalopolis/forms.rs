//! 用途ごとの建物の形：百貨店・店・団地・町工場・給油所・古い摩天楼・工場の設備・岸壁・碑。
//! セルは足もとの真ん中が (0, 0, 0)（x：横、y：上、z：前）。

use crate::core::paint::mats;
use indexmap::IndexMap;
use serde_json::json;

use crate::core::buildkit::{Kit, Vox};
use crate::land::city::util::round_i;
use crate::util::rng::Rng;

use super::plan::Building;

/// 1 m のマスで作る様式（ほかは 2 m）
pub fn fine(style: &str) -> bool {
    matches!(style, "gas" | "heap" | "furnace" | "pipes" | "siding" | "quay" | "shrine" | "wall")
}

/// 中に部屋のある箱ではない物（人の暮らしには使わない）
pub fn solid(style: &str) -> bool {
    fine(style) || matches!(style, "tank" | "chimney" | "stone")
}

/// 岸壁の床の、水面からの高さ（m）
pub const QUAY_TOP: f64 = 1.6;
/// 岸壁 1 つの長さと奥行き（m）
pub const QUAY: (f64, f64) = (41.0, 21.0);
/// 岸壁の杭の間（m）
pub const PILE: i64 = 8;

const BOXES: [&str; 5] = [mats::ALU_RED, mats::ALU_BLUE, mats::ALU_ORANGE, mats::ALU_GREEN, mats::ALU_WHITE];
const AWNING: [&str; 5] = [mats::ALU_RED, mats::ALU_GREEN, mats::ALU_NAVY, mats::ALU_ORANGE, mats::ALU_YELLOW];

type Cells = IndexMap<[i64; 3], String>;

fn plain(v: Cells) -> Vec<Vox> {
    v.into_iter().map(|(c, m)| (c, m, None)).collect()
}

/// 特別な形の様式。ふつうの箱の建物なら None
pub fn special(b: &Building) -> Option<(Vec<Vox>, f64, &'static str)> {
    let mut r = Rng::new(b.seed);
    let one = |x: f64| 3.max(round_i(x)) as i64;
    Some(match b.style {
        "gas" => (gas(one(b.w), one(b.d), &mut r), 1.0, "給油所"),
        "heap" => (heap(one(b.w), one(b.d), &mut r), 1.0, "原料の山"),
        "furnace" => (furnace(one(b.w), round_i(b.h) as i64), 1.0, "高炉"),
        "pipes" => (pipes(one(b.w), one(b.d)), 1.0, "配管"),
        "siding" => (siding(one(b.d), &mut r), 1.0, "貨物の荷役場"),
        "quay" => (quay(one(b.w), one(b.d), b.seed, b.era), 1.0, if b.era == 0 { "古い岸壁" } else { "埠頭" }),
        "shrine" => (shrine(one(b.w), one(b.d)), 1.0, "社"),
        "wall" => (rampart(one(b.w), one(b.d), round_i(b.h) as i64), 1.0, if b.h > 10.0 { "城門の櫓" } else { "城壁" }),
        "stone" => (stone(&b.text), 0.5, "碑"),
        "deco" => (deco(b, &mut r), 2.0, "摩天楼"),
        _ => return None,
    })
}

/// 給油所：床・屋根・4 本の柱・給油機・奥の小屋
fn gas(w: i64, d: i64, r: &mut Rng) -> Vec<Vox> {
    let mut k = Kit::new();
    let (a, c) = ((w / 2 - 1) as f64, (d / 2 - 1) as f64);
    let col = AWNING[r.integers(0, 5) as usize];
    k.fill(-a, 0.0, -c, a, 0.0, c, "concrete");
    let zr = -c + 4.0;
    k.fill(-a, 6.0, zr, a, 6.0, c, mats::ALU_WHITE);
    for z in [zr, c] {
        k.fill(-a, 6.0, z, a, 6.0, z, col);
    }
    for x in [-a + 1.0, a - 1.0] {
        for z in [zr + 1.0, c - 1.0] {
            k.fill(x, 1.0, z, x, 5.0, z, "steel");
        }
    }
    for x in [-2.0, 2.0] {
        k.fill(x, 1.0, 1.0, x, 2.0, 2.0, col);
    }
    k.fill(-a, 1.0, -c, a, 3.0, -c + 2.0, mats::ALU_WHITE);
    k.fill(-a + 1.0, 2.0, -c + 2.0, a - 1.0, 2.0, -c + 2.0, "glass");
    k.fill(-a, 4.0, -c, a, 4.0, -c + 2.0, col);
    k.voxels()
}

/// 鉱石・石炭の山
fn heap(w: i64, d: i64, r: &mut Rng) -> Vec<Vox> {
    let mut v = Cells::new();
    let (a, c) = (w / 2, d / 2);
    let n = (w / 14).max(1);
    let mats: Vec<&str> = (0..n).map(|_| ["rock", "soil", "clay"][r.integers(0, 3) as usize]).collect();
    for x in -a..=a {
        for z in -c..=c {
            let k = ((x + a) * n / (2 * a + 1)).clamp(0, n - 1);
            v.insert([x, 0, z], mats[k as usize].into());
            // 円すいの山が並ぶ
            let xc = -a as f64 + (k as f64 + 0.5) * (2 * a + 1) as f64 / n as f64;
            let rad = (a as f64 / n as f64).min(c as f64);
            let h = (0.7 * (rad - (x as f64 - xc).hypot(z as f64))).floor() as i64;
            for y in 1..=h {
                // 中は空（ブロックを減らす）
                if y >= h - 1 {
                    v.insert([x, y, z], mats[k as usize].into());
                }
            }
        }
    }
    plain(v)
}

/// 高炉：塔・まわりの足場・斜めのコンベヤー
fn furnace(w: i64, h: i64) -> Vec<Vox> {
    let mut k = Kit::new();
    let rad = ((w / 2 - 2) as f64).max(2.0);
    k.cylinder(0.0, 0.0, 0.0, rad, h * 2 / 3, "clay", true);
    k.cylinder(0.0, (h * 2 / 3) as f64, 0.0, (rad - 1.0).max(1.0), h - h * 2 / 3, "steel", true);
    let e = rad + 1.0;
    for x in [-e, e] {
        for z in [-e, e] {
            k.fill(x, 0.0, z, x, h as f64, z, "steel");
        }
    }
    let mut y = 6.0;
    while y <= h as f64 {
        for s in [-e, e] {
            k.fill(-e, y, s, e, y, s, "steel");
            k.fill(s, y, -e, s, y, e, "steel");
        }
        y += 6.0;
    }
    k.voxels()
}

/// 配管の棚：柱の上に 3 本の管
fn pipes(w: i64, _d: i64) -> Vec<Vox> {
    let mut k = Kit::new();
    let a = (w / 2) as f64;
    for (z, m) in [(-1.0, "aluminum"), (0.0, mats::ALU_YELLOW), (1.0, mats::ALU_WHITE)] {
        k.fill(-a, 5.0, z, a, 5.0, z, m);
    }
    let mut x = -a;
    while x <= a {
        for z in [-1.0, 1.0] {
            k.fill(x, 0.0, z, x, 4.0, z, "steel");
        }
        k.fill(x, 4.0, 0.0, x, 4.0, 0.0, "steel");
        k.fill(x, 0.0, 0.0, x, 0.0, 0.0, "concrete");
        x += 8.0;
    }
    k.voxels()
}

/// 線路ぎわの荷役場：ホーム・屋根・止まっている貨車（長さ n m。z が線路の向き）
fn siding(n: i64, r: &mut Rng) -> Vec<Vox> {
    let mut k = Kit::new();
    let c = (n / 2) as f64;
    k.fill(-4.0, 0.0, -c, 4.0, 0.0, c, "rock");
    for x in [-3.0, -1.0] {
        k.fill(x, 1.0, -c, x, 1.0, c, "steel");
    }
    k.fill(2.0, 1.0, -c, 4.0, 1.0, c, "concrete");
    // 貨車
    let mut z = -c + 1.0;
    while z + 11.0 <= c {
        k.fill(-3.0, 2.0, z, -1.0, 2.0, z + 9.0, mats::ALU_BLACK);
        let m = BOXES[r.integers(0, 5) as usize];
        k.fill(-3.0, 3.0, z, -1.0, 4.0, z + 9.0, m);
        z += 12.0;
    }
    // 屋根
    for z in [-c + 2.0, 0.0, c - 2.0] {
        k.fill(4.0, 2.0, z, 4.0, 6.0, z, "steel");
    }
    k.fill(0.0, 7.0, -c + 1.0, 4.0, 7.0, c - 1.0, mats::ALU_DARK);
    k.voxels()
}

/// 岸壁：床・係船柱と、クレーン・積んだコンテナ（古い岸壁は木箱と小さなクレーン）。杭は置くときに足す
fn quay(w: i64, d: i64, seed: i64, era: u8) -> Vec<Vox> {
    let mut r = Rng::new(seed);
    let mut k = Kit::new();
    let (a, c) = ((w / 2) as f64, (d / 2) as f64);
    k.fill(-a, 0.0, -c, a, 0.0, c, if era == 0 { "clay" } else { "concrete" });
    k.fill(-a, 1.0, c, a, 1.0, c, mats::ALU_YELLOW);
    let mut x = -a + 4.0;
    while x < a {
        k.fill(x, 1.0, c - 1.0, x, 1.0, c - 1.0, mats::ALU_BLACK);
        x += 8.0;
    }
    if era == 0 {
        for x in [-14, -5, 9] {
            k.crates(x, 1, r.integers(-6, 0), 4, "wood");
        }
        k.fill(0.0, 1.0, c - 4.0, 0.0, 7.0, c - 4.0, "steel");
        k.fill(0.0, 7.0, c - 4.0, 0.0, 7.0, c + 4.0, "steel");
        return k.voxels();
    }
    if seed % 2 == 0 {
        // 門の形のクレーン
        for x in [-6.0, 6.0] {
            for z in [-3.0, c - 2.0] {
                k.fill(x, 1.0, z, x, 20.0, z, mats::ALU_ORANGE);
            }
            k.fill(x, 20.0, -3.0, x, 20.0, c - 2.0, mats::ALU_ORANGE);
        }
        k.fill(-6.0, 20.0, 0.0, 6.0, 20.0, 1.0, mats::ALU_ORANGE);
        k.fill(-1.0, 21.0, -8.0, 1.0, 21.0, c + 18.0, mats::ALU_ORANGE);
        k.fill(0.0, 14.0, c + 8.0, 0.0, 20.0, c + 8.0, "steel");
        k.fill(-1.0, 21.0, 0.0, 1.0, 26.0, 0.0, mats::ALU_ORANGE);
    }
    // コンテナ（6 × 2 × 2 m）
    let mut z = -c + 1.0;
    while z < if seed % 2 == 0 { -5.0 } else { 2.0 } {
        let mut x = -a + 2.0;
        while x + 5.0 < a {
            for j in 0..r.integers(0, 4) {
                k.fill(x, 1.0 + 2.0 * j as f64, z, x + 5.0, 2.0 + 2.0 * j as f64, z + 1.0, BOXES[r.integers(0, 5) as usize]);
            }
            x += 7.0;
        }
        z += 3.0;
    }
    k.voxels()
}

/// 町が変わっても残った社：石の台・木の堂・反った屋根・鳥居と木立
fn shrine(w: i64, d: i64) -> Vec<Vox> {
    let mut k = Kit::new();
    let (a, c) = ((w / 2) as f64, (d / 2) as f64);
    k.fill(-a, 0.0, -c, a, 0.0, c, "rock");
    let (p, q) = ((a - 2.0).clamp(2.0, 4.0), (0.45 * c).clamp(2.0, 4.0));
    let z = -c + q + 1.0;
    k.shell(-p, 1.0, z - q, p, 4.0, z + q, "wood", crate::core::buildkit::Side::Mat("wood".into()), crate::core::buildkit::Side::Wall);
    k.clear(-1.0, 2.0, z + q, 1.0, 3.0, z + q);
    crate::land::city::settlements::roof(&mut k, (-p - 1.0) as i64, (p + 1.0) as i64, 5, (z - q) as i64, (z + q) as i64, mats::ALU_DARK);
    for x in [-2.0, 2.0] {
        k.fill(x, 1.0, c - 1.0, x, 5.0, c - 1.0, mats::WOOD_RED);
    }
    k.fill(-3.0, 6.0, c - 1.0, 3.0, 6.0, c - 1.0, mats::WOOD_RED);
    for (x, z) in [(-a, -c), (a, -c), (-a, c), (a, c)] {
        k.fill(x, 1.0, z, x, 4.0, z, "wood");
        k.ellipsoid(x, 6.0, z, 1.5, 2.0, 1.5, "plant", 2.0, true);
    }
    k.voxels()
}

/// 城壁の 1 切れ（幅 w は壁に沿う向き。表 +z が外）
fn rampart(w: i64, d: i64, h: i64) -> Vec<Vox> {
    let mut k = Kit::new();
    let (a, c) = (w / 2, d / 2);
    k.fill(-a as f64, 0.0, -c as f64, a as f64, (h - 2) as f64, c as f64, "rock");
    for x in (-a..=a).filter(|x| x.rem_euclid(3) != 1) {
        k.fill(x as f64, (h - 1) as f64, c as f64, x as f64, h as f64, c as f64, "rock");
    }
    if h > 10 {
        crate::land::city::settlements::roof(&mut k, -a - 1, a + 1, h + 1, -c, c, mats::ALU_DARK);
    }
    k.voxels()
}

/// 碑：2 段の台と石の柱（マス 0.5 m）
fn stone(text: &str) -> Vec<Vox> {
    let mut v = Cells::new();
    for x in -1..=1 {
        for z in -1..=1 {
            v.insert([x, 0, z], "concrete".into());
        }
    }
    for y in 1..5 {
        v.insert([0, y, 0], "rock".into());
    }
    let mut v = plain(v);
    v.push(([0, 2, 1], "rock".into(), Some(json!({"def": "computer", "dir": 4, "name": "碑文", "state": {"display": {"text": text, "face": 4, "width": 1.3, "color": [0.92, 0.92, 0.88], "background": [0.10, 0.10, 0.10]}}}))));
    v
}

/// 古い摩天楼：上へ行くほど細くなる 3 段と尖塔。床は 5 階ごと
fn deco(b: &Building, r: &mut Rng) -> Vec<Vox> {
    let s = 2.0;
    let half = |x: f64| (round_i(x / s) as i64 / 2).max(1);
    let ny = 8.max(round_i(b.h / s)) as i64;
    let wall = ["clay", "concrete", mats::ALU_CREAM][r.integers(0, 3) as usize];
    let trim = if wall == "clay" { mats::ALU_CREAM } else { "concrete" };
    let mut v = Cells::new();
    let mut y0 = 0;
    let steps = [(1.0, 0.42), (0.76, 0.74), (0.5, 1.0)];
    for (k, (m, top)) in steps.iter().enumerate() {
        let (a, c) = (half(b.w * m).max(2), half(b.d * m).max(2));
        let y1 = (ny as f64 * top) as i64;
        for y in y0..=y1 {
            for x in -a..=a {
                for z in -c..=c {
                    let (sx, sz) = (x.abs() == a, z.abs() == c);
                    let flat = y == 0 || y == y1 || y % 10 == 0;
                    if !sx && !sz {
                        if flat {
                            v.insert([x, y, z], "concrete".into());
                        }
                        continue;
                    }
                    let col = (sx && sz) || (sz && x % 2 == 0) || (sx && z % 2 == 0);
                    let m = if y == y1 || y == 0 { trim } else if col || y % 2 == 0 { wall } else { "glass" };
                    v.insert([x, y, z], m.into());
                }
            }
        }
        y0 = y1;
        if k == 2 {
            for y in y1..y1 + 6 {
                v.insert([0, y, 0], if y < y1 + 3 { mats::ALU_GOLD } else { "steel" }.into());
            }
        }
    }
    // 入口
    let front = half(b.d);
    let mut out = plain(v);
    for q in out.iter_mut() {
        if q.0[2] == front && q.0[0].abs() <= 1 && q.0[1] == 1 {
            q.1 = "steel".into();
            q.2 = Some(json!({"def": "door", "dir": 4}));
        }
    }
    out
}

/// 箱の建物（2 m のマス）の壁の 1 マス
pub struct Wall {
    pub x: i64,
    pub z: i64,
    pub y: i64,
    pub ny: i64,
    /// 横の面・前後の面・表の面
    pub sx: bool,
    pub sz: bool,
    pub front: bool,
}

/// 様式と年代 → (壁, 屋根, 看板の色, 名前)
pub fn skin(style: &str, era: u8, r: &mut Rng) -> Option<(&'static str, &'static str, &'static str, &'static str)> {
    let e = era.min(3) as usize;
    let pick = |v: &[&'static str], r: &mut Rng| v[r.integers(0, v.len() as i64) as usize];
    let walls: [&[&'static str]; 4] = match style {
        "office" => [&["clay"], &["concrete", mats::ALU_CREAM, "clay"], &["aluminum", mats::ALU_WHITE, "concrete"], &[mats::ALU_NAVY, "aluminum", mats::ALU_DARK]],
        "apartment" | "mixed" | "slab" => [&["clay", "wood"], &["concrete", mats::ALU_CREAM], &[mats::ALU_CREAM, "clay", mats::ALU_WHITE], &[mats::ALU_WHITE, "aluminum", mats::ALU_DARK]],
        "dept" => [&[mats::ALU_CREAM], &[mats::ALU_CREAM, "concrete"], &[mats::ALU_WHITE, "aluminum"], &[mats::ALU_WHITE]],
        "store" => [&[mats::ALU_WHITE], &[mats::ALU_WHITE], &[mats::ALU_WHITE, mats::ALU_CREAM], &["aluminum", mats::ALU_DARK]],
        "workshop" => [&["wood"], &["steel", "wood"], &["aluminum", "steel"], &["aluminum"]],
        _ => return None,
    };
    let wall = pick(walls[e], r);
    let sign = pick(&AWNING, r);
    let roof = match style {
        "store" => mats::ALU_WHITE,
        "workshop" => mats::ALU_DARK,
        _ => if e == 0 { mats::ALU_DARK } else { "concrete" },
    };
    let name = match style {
        "office" => "ビル",
        "mixed" => "店の付いたビル",
        "slab" => "団地",
        "dept" => "百貨店",
        "store" => "大きな店",
        "workshop" => "町工場",
        _ => "集合住宅",
    };
    Some((wall, roof, sign, name))
}

/// 壁のマス c の素材
pub fn wall(style: &str, era: u8, c: &Wall, skin: (&'static str, &'static str, &'static str, &'static str)) -> &'static str {
    let (wall, _, sign, _) = skin;
    if c.sx && c.sz {
        return wall;
    }
    let k = if c.sz { c.x } else { c.z };
    let band = c.y % 2 == 1 && c.y < c.ny - 1;
    match style {
        "office" => match era {
            0 => if band && k % 2 == 0 { "glass" } else { wall },
            1 | 2 => if band { "glass" } else { wall },
            _ => if k % 4 == 0 || c.y % 4 == 0 { wall } else { "glass" },
        },
        "mixed" => {
            if c.front && c.y == 1 { "glass" } else if c.front && c.y == 2 { sign } else if band && k % 2 == 0 { "glass" } else { wall }
        }
        // ベランダの並ぶ表と、小さな窓の裏
        "slab" => if c.sz && c.front { if band { "glass" } else { wall } } else if c.sz && band && k % 3 == 0 { "glass" } else { wall },
        "dept" => {
            if c.y == 1 { "glass" } else if c.y == 2 || c.y == c.ny - 2 { sign } else if c.front && k.abs() <= 1 { "glass" } else { wall }
        }
        "store" => if c.front && c.y == 1 { "glass" } else if c.front { sign } else { wall },
        "workshop" => if c.y == c.ny - 2 && k % 2 == 0 { "glass" } else { wall },
        _ => if band && k % 2 == 0 { "glass" } else { wall },
    }
}

/// 屋根の上の物：のこぎり屋根・階段室・水槽・看板の塔
pub fn top(style: &str, era: u8, x: (i64, i64), z: (i64, i64), ny: i64, sign: &str) -> Vec<Vox> {
    let mut v: Vec<Vox> = vec![];
    let mut put = |x: i64, y: i64, z: i64, m: &str| v.push(([x, y, z], m.into(), None));
    match style {
        "workshop" => {
            // のこぎり屋根：3 マスごとに、立った面が窓
            for q in z.0..=z.1 {
                if (q - z.0) % 3 != 2 {
                    for i in x.0..=x.1 {
                        put(i, ny, q, if (q - z.0) % 3 == 0 { "glass" } else { mats::ALU_DARK });
                    }
                }
            }
        }
        "slab" => {
            let mut i = x.0 + 2;
            while i <= x.1 - 1 {
                for q in [0, 1] {
                    put(i, ny, q, "concrete");
                }
                i += 6;
            }
        }
        "dept" => {
            for y in 0..3 {
                for i in -2..=2 {
                    put(i, ny + y, z.1 - 1, if y == 2 { mats::ALU_GOLD } else { sign });
                }
            }
        }
        "office" | "mixed" | "apartment" if era <= 1 && x.1 - x.0 >= 4 && z.1 - z.0 >= 4 => {
            for i in [x.0 + 1, x.0 + 2] {
                put(i, ny, z.0 + 1, "aluminum");
                put(i, ny, z.0 + 2, "aluminum");
            }
        }
        _ => {}
    }
    v
}

/// 遠くから見た色
pub fn color(style: &str, era: u8) -> [f64; 3] {
    match (style, era) {
        ("tower", _) => [0.42, 0.52, 0.62],
        ("deco", _) => [0.66, 0.58, 0.48],
        ("office", 0) | ("mixed", 0) | ("apartment", 0) => [0.62, 0.42, 0.33],
        ("office", 3) => [0.45, 0.53, 0.60],
        ("office", _) => [0.66, 0.66, 0.66],
        ("dept", _) => [0.86, 0.82, 0.74],
        ("store", _) => [0.84, 0.84, 0.84],
        ("gas", _) => [0.85, 0.80, 0.78],
        ("workshop", _) => [0.50, 0.50, 0.50],
        ("slab", _) => [0.78, 0.77, 0.73],
        ("apartment", 3) | ("mixed", 3) => [0.80, 0.80, 0.80],
        ("apartment", _) | ("mixed", _) => [0.78, 0.74, 0.66],
        ("factory", _) => [0.58, 0.58, 0.6],
        ("warehouse", 0) => [0.55, 0.36, 0.28],
        ("warehouse", _) => [0.42, 0.45, 0.52],
        ("tank", _) => [0.88, 0.88, 0.88],
        ("chimney", _) => [0.72, 0.7, 0.68],
        ("heap", _) => [0.36, 0.30, 0.26],
        ("furnace", _) => [0.48, 0.36, 0.30],
        ("pipes", _) => [0.62, 0.62, 0.58],
        ("quay", _) => [0.62, 0.61, 0.58],
        _ => [0.6, 0.6, 0.6],
    }
}

pub fn windowed(style: &str) -> bool {
    matches!(style, "tower" | "office" | "apartment" | "deco" | "mixed" | "slab" | "dept")
}
