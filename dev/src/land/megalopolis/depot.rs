//! 車両基地の建物（X-100）：待避線の外側の敷地に、街の建物と同じくブロックで作る。
//!
//! 敷地の座標（m）：x は本線から離れる向き（0 が待避線の真ん中）、y は上（0 が待避線の道床の底）、z は線路に沿う向き（0 が止まる所の真ん中）。
//! 段（tier）は敷地の広さで決まる：0 は待避線の車庫だけ、1 は留置線・検修庫・事務所、2 はさらに転車台と扇形庫。

use indexmap::IndexMap;
use serde_json::json;

use crate::core::buildkit::{self, Vox};
use crate::core::paint::mats;
use crate::util::v3::V3;
use crate::util::Val;

use super::build::{self, CAR_N};

/// 敷地の上面の高さと、段ごとの x の範囲・z の半分（m）
pub const TOP: f64 = 0.5;
pub const X: [(f64, f64); 3] = [(5.5, 5.5), (5.5, 37.5), (37.5, 91.5)];
pub const Z: f64 = 38.0;
/// 転車台の真ん中の x・半径と、扇形庫の内側・外側の半径（m）
const TABLE_X: f64 = 54.0;
const TABLE_R: f64 = 9.5;
const FAN: (f64, f64) = (20.0, 36.0);
/// 扇形庫の部屋の数と、1 部屋の角度の半分（度）
const STALLS: i64 = 8;
const STALL_HALF: f64 = 7.5;

const WALL: &str = "aluminum#a9aaa4";
const WALL_DARK: &str = "aluminum#94958f";
const ROOF_GREY: &str = "aluminum#7f827f";
const ROOF_GREEN: &str = "aluminum#5f9a62";
const SKYLIGHT: &str = "glass#9fd0dc";
const BASE: &str = "concrete#8d8a84";
const BALLAST: &str = "concrete#6d655c";
const TIE: &str = "wood#4a3a2c";
const RUST: &str = "steel#7a5a48";

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// 敷地の板（1 m のセル。幅・奥行き、ふちの下の壁の深さ m）
    Slab { nx: i64, nz: i64, deep: f64 },
    /// 地面の線路（長さ m）
    Track(f64),
    /// 止まっている車両（色）
    Car(&'static str),
    /// 検修庫（半分ずつ：手前の入口の側か）
    Workshop { front: bool },
    Office,
    Hut,
    /// 架線の門（またぐ幅 m）
    Gantry(f64),
    /// コンテナ・自動車（色）
    Box(&'static str),
    Auto(&'static str),
    Table,
    /// 扇形庫の 1 部屋（はしの壁：左・右）
    Stall(bool, bool),
}

/// 建物 1 つ：置く所（敷地の座標。セル (0, 0, 0) の隅）・上のまわりの向き（度）・セルの大きさ
#[derive(Clone, Debug)]
pub struct Part {
    pub kind: Kind,
    pub at: V3,
    pub yaw: f64,
    pub s: f64,
}

/// 向き yaw（度）の部品の、横・前の軸（敷地の座標の (x, z)）
pub fn axes(yaw: f64) -> ([f64; 2], [f64; 2]) {
    let (s, c) = yaw.to_radians().sin_cos();
    ([c, -s], [s, c])
}

/// 段 tier の建物。deep(x, z)：その所の、敷地の上面から地面までの深さ（m）
pub fn parts(tier: u8, deep: &dyn Fn(f64, f64) -> f64) -> Vec<Part> {
    let mut out = vec![];
    let mut put = |kind: Kind, x: f64, y: f64, z: f64, yaw: f64, s: f64| out.push(Part { kind, at: [x, y, z], yaw, s });
    // 敷地
    for t in 1..=tier as usize {
        let (x0, x1) = X[t];
        let (nx, nz) = (((x1 - x0) / 18.0).round().max(1.0), 4.0);
        let (wx, wz) = (((x1 - x0) / nx).round(), 2.0 * Z / nz);
        for i in 0..nx as i64 {
            for k in 0..nz as i64 {
                let (x, z) = (x0 + i as f64 * wx, k as f64 * wz - Z);
                let d = (0..=4).flat_map(|a| (0..=4).map(move |b| (a, b)))
                    .map(|(a, b)| deep(x + wx * a as f64 / 4.0, z + wz * b as f64 / 4.0)).fold(0.0, f64::max);
                put(Kind::Slab { nx: wx as i64, nz: wz as i64, deep: d }, x, TOP - 1.0, z, 0.0, 1.0);
            }
        }
    }
    if tier >= 1 {
        // 留置線 2 本（x = 9.5・14.5）と、止まっている車両
        for x in [9.5, 14.5] {
            put(Kind::Track(74.0), x - 1.5, TOP, -37.0, 0.0, 0.5);
        }
        for (x, z, c) in [(9.5, -30.0, mats::ALU_RED), (9.5, -10.0, mats::ALU_RED), (14.5, -22.0, mats::ALU_BLUE), (14.5, 14.0, "aluminum#8b8f94")] {
            put(Kind::Car(c), x - 1.5, TOP + 1.0, z, 0.0, 0.5);
        }
        for z in [-36.0, 0.0, 35.0] {
            put(Kind::Gantry(11.0), 6.5, TOP, z, 0.0, 0.5);
        }
        // 検修庫：入口は -z の側。中の線路 2 本は外まで伸びる
        put(Kind::Workshop { front: true }, 19.0, TOP, -2.0, 0.0, 0.5);
        put(Kind::Workshop { front: false }, 19.0, TOP, 17.0, 0.0, 0.5);
        for x in [23.25, 31.75] {
            put(Kind::Track(44.0), x - 1.5, TOP, -9.0, 0.0, 0.5);
        }
        put(Kind::Car(mats::ALU_RED), 21.75, TOP + 1.0, -7.0, 0.0, 0.5);
        put(Kind::Office, 20.0, TOP, -33.0, 0.0, 0.5);
        put(Kind::Hut, 32.0, TOP, -19.0, 0.0, 0.5);
        for (k, c) in ["steel#b5352c", "steel#2f5fa8"].into_iter().enumerate() {
            put(Kind::Box(c), 31.5, TOP, -14.5 - 2.6 * k as f64 + 0.1, 0.0, 0.5);
        }
        for (k, c) in ["aluminum#e8eaec", "aluminum#30343a", "aluminum#e8eaec"].into_iter().enumerate() {
            put(Kind::Auto(c), 31.0 + 2.2 * k as f64, TOP, -30.0, 0.0, 0.5);
        }
    }
    if tier >= 2 {
        put(Kind::Table, TABLE_X, TOP, 0.0, 35.0, 0.5);
        for k in 0..STALLS {
            // 0 度が +z、90 度が +x（外側）
            let yaw = 90.0 + (k as f64 - (STALLS - 1) as f64 / 2.0) * 2.0 * STALL_HALF;
            put(Kind::Stall(k == 0, k == STALLS - 1), TABLE_X, TOP, 0.0, yaw, 0.5);
            let (r, f) = axes(yaw);
            let a = TABLE_R + 0.5;
            put(Kind::Track(FAN.0 - a), TABLE_X + f[0] * a - r[0] * 1.5, TOP, f[1] * a - r[1] * 1.5, yaw, 0.5);
        }
        // 転車台から検修庫の側へ出る線路と、外に止まっている機関車
        for yaw in [255.0, 270.0, 285.0] {
            let (r, f) = axes(yaw);
            let a = TABLE_R + 0.5;
            put(Kind::Track(7.0), TABLE_X + f[0] * a - r[0] * 1.5, TOP, f[1] * a - r[1] * 1.5, yaw, 0.5);
        }
        let (r, f) = axes(22.5);
        put(Kind::Track(24.0), TABLE_X + f[0] * 10.0 - r[0] * 1.5, TOP, f[1] * 10.0 - r[1] * 1.5, 22.5, 0.5);
        put(Kind::Car(mats::ALU_BLUE), TABLE_X + f[0] * 12.5 - r[0] * 1.5, TOP + 1.0, f[1] * 12.5 - r[1] * 1.5, 22.5, 0.5);
    }
    out
}

/// 遠くから見た箱：(真ん中・横の半分・高さの半分・奥行きの半分・向き・色)
pub fn boxes(k: &Kind) -> Option<(V3, V3, V3)> {
    let b = |x: (f64, f64), y: (f64, f64), z: (f64, f64), c: V3| Some(([(x.0 + x.1) / 2.0, (y.0 + y.1) / 2.0, (z.0 + z.1) / 2.0], [(x.1 - x.0) / 2.0, (y.1 - y.0) / 2.0, (z.1 - z.0) / 2.0], c));
    match k {
        Kind::Slab { nx, nz, deep } => b((0.0, *nx as f64), (-deep, 1.0), (0.0, *nz as f64), [0.42, 0.39, 0.36]),
        Kind::Car(_) => b((0.0, 3.0), (0.0, 4.5), (0.0, 19.0), [0.62, 0.3, 0.28]),
        Kind::Workshop { .. } => b((0.0, 17.0), (0.0, 10.0), (0.0, 19.0), [0.55, 0.56, 0.54]),
        Kind::Office => b((0.0, 9.0), (0.0, 8.0), (0.0, 14.0), [0.62, 0.72, 0.6]),
        Kind::Stall(..) => b((-3.6, 3.6), (0.0, 7.5), (FAN.0, FAN.1), [0.58, 0.58, 0.56]),
        _ => None,
    }
}

type Map = IndexMap<[i64; 3], (String, Option<Val>)>;

fn set(v: &mut Map, c: [i64; 3], m: &str) {
    v.insert(c, (m.to_string(), None));
}

fn lamp(v: &mut Map, c: [i64; 3]) {
    v.insert(c, ("glass".into(), Some(json!({"def": "light", "dir": 3, "name": "基地の明かり", "state": {"enabled": true}}))));
}

fn battery(v: &mut Map, c: [i64; 3]) {
    v.insert(c, ("steel".into(), Some(json!({"def": "battery", "dir": 2, "name": "基地のバッテリー", "state": {"charge": 1.0e7}}))));
}

/// 線路：枕木（3 セル = 1.5 m おき）の上にレール 2 本。x = 0..6 の真ん中が線路の真ん中
fn track(v: &mut Map, x0: i64, z0: i64, n: i64) {
    for z in z0..z0 + n {
        if (z - z0) % 3 == 0 {
            for x in 0..6 {
                set(v, [x0 + x, 0, z], TIE);
            }
        }
        for x in [1, 4] {
            set(v, [x0 + x, if (z - z0) % 3 == 0 { 1 } else { 0 }, z], RUST);
            set(v, [x0 + x, 1, z], RUST);
        }
    }
}

/// 切妻の屋根：幅 w セル・軒の高さ y0。x 2 セルで 1 段上がる。明かり取りの帯つき。gable：妻の壁を作る z
fn roof(v: &mut Map, w: i64, y0: i64, z: (i64, i64), mat: &str, light: bool, gable: &[i64], wall: &str) {
    for x in -1..=w {
        let h = y0 + x.min(w - 1 - x).max(0) / 2;
        for k in z.0..z.1 {
            let q = x.min(w - 1 - x);
            // 斜面の途中に、棟と平行の明かり取り
            let m = if light && (q == w / 3 || q == w / 3 + 1) && (k - z.0) % 10 != 0 { SKYLIGHT } else { mat };
            set(v, [x, h, k], m);
            // 段の継ぎ目（面でつなぐ）
            if q > 0 && q % 2 == 0 {
                set(v, [x, h - 1, k], mat);
            }
        }
        if x >= 0 && x < w {
            for &k in gable {
                for y in y0..h {
                    set(v, [x, y, k], wall);
                }
            }
        }
    }
}

fn workshop(front: bool) -> Map {
    // 17 m × 19 m（半分）・軒 7 m。入口は線路ごとに幅 5 m・高さ 6 m
    let (w, h, n) = (34, 14, 38);
    let mut v = Map::new();
    let door = |x: i64| (4..14).contains(&x) || (21..31).contains(&x);
    let zw = if front { 0 } else { n - 1 };
    for z in 0..n {
        for x in [0, w - 1] {
            for y in 0..h {
                let m = if y < 2 { BASE } else if (8..11).contains(&y) && z % 6 > 0 { "glass" } else if z % 2 == 0 { WALL } else { WALL_DARK };
                set(&mut v, [x, y, z], m);
            }
        }
        // 柱と梁
        if z % 12 == 6 {
            for x in 1..w - 1 {
                set(&mut v, [x, h, z], "steel");
            }
            for y in 0..h {
                set(&mut v, [17, y, z], "steel");
            }
        }
    }
    for x in 0..w {
        for y in 0..h {
            if front && door(x) && y < 12 {
                continue;
            }
            let m = if y < 2 { BASE } else if !front && (8..11).contains(&y) && x % 6 > 0 { "glass" } else if x % 2 == 0 { WALL } else { WALL_DARK };
            set(&mut v, [x, y, zw], m);
        }
        if front && door(x) {
            set(&mut v, [x, 12, 0], mats::ALU_YELLOW);
        }
    }
    roof(&mut v, w, h, if front { (-1, n) } else { (0, n + 1) }, ROOF_GREY, true, &[zw], WALL);
    // 作業台と道具の棚
    for z in (4..n - 4).step_by(8) {
        for k in 0..4 {
            set(&mut v, [1, 1, z + k], "wood");
            set(&mut v, [w - 2, 3, z + k], mats::ALU_BLUE);
        }
        set(&mut v, [w - 2, 2, z], "steel");
    }
    battery(&mut v, [1, 0, n / 2]);
    for x in [9, 25] {
        lamp(&mut v, [x, h - 1, 18]);
        set(&mut v, [x, h, 18], "steel");
    }
    v
}

fn office() -> Map {
    // 2 階建て 9 m × 14 m、緑の屋根
    let (w, h, n) = (18, 13, 28);
    let mut v = Map::new();
    let wall = "concrete#e6e4da";
    for x in 0..w {
        for z in 0..n {
            set(&mut v, [x, 6, z], "concrete");
            let side = x == 0 || x == w - 1 || z == 0 || z == n - 1;
            if !side {
                continue;
            }
            let u = if x == 0 || x == w - 1 { z } else { x };
            for y in 0..h {
                // 入口は基地の側（-x）
                if x == 0 && (12..15).contains(&z) && y < 5 {
                    continue;
                }
                let win = ((2..5).contains(&y) || (8..11).contains(&y)) && u % 4 > 0 && u > 1;
                set(&mut v, [x, y, z], if win { "glass" } else { wall });
            }
        }
    }
    for z in 11..16 {
        for x in -2..0 {
            set(&mut v, [x, 5, z], ROOF_GREEN);
        }
    }
    // 机と、2 階へ上がる階段
    for z in [4, 8, 20] {
        for x in 1..5 {
            set(&mut v, [x, 1, z], "wood");
        }
        set(&mut v, [4, 0, z], "steel");
    }
    for k in 0..6 {
        for x in 14..17 {
            set(&mut v, [x, k, 24 - 2 * k], "wood");
            set(&mut v, [x, k, 23 - 2 * k], "wood");
        }
        for x in 14..17 {
            for z in [24 - 2 * k, 23 - 2 * k] {
                if k > 0 {
                    v.shift_remove(&[x, 6, z]);
                }
            }
        }
    }
    roof(&mut v, w, h, (-1, n + 1), ROOF_GREEN, false, &[0, n - 1], wall);
    battery(&mut v, [1, 0, 1]);
    lamp(&mut v, [8, 5, 14]);
    lamp(&mut v, [8, h - 1, 14]);
    for x in 1..w - 1 {
        set(&mut v, [x, h, 14], "steel");
    }
    v
}

fn stall(left: bool, right: bool) -> Map {
    // 前（+z）が外。横は中心からの角度で広がる
    let s = 0.5;
    let (z0, z1) = ((FAN.0 / s) as i64, (FAN.1 / s) as i64);
    let half = |z: i64| (((z as f64 + 0.5) * STALL_HALF.to_radians().tan()).round() as i64).max(1);
    let mut v = Map::new();
    track(&mut v, -3, z0, z1 - z0 - 1);
    // 屋根は外へ行くほど高い。前の 5 m は低いひさし（写真の扇形庫のように 2 段）
    let step = z0 + 10;
    let top = |z: i64| if z < step { 11 + (z - z0) / 5 } else { 14 + (z - step) / 11 };
    for z in z0..z1 {
        let w = half(z);
        for x in -w..w {
            let m = if z >= step && (z - step) % 8 == 5 && x > 1 - w && x < w - 2 { SKYLIGHT } else { ROOF_GREY };
            set(&mut v, [x, top(z), z], m);
            if z > z0 && z != step && top(z) > top(z - 1) {
                set(&mut v, [x, top(z) - 1, z], ROOF_GREY);
            }
            if z == step {
                // 段の間の高窓
                for y in top(z - 1)..top(z) {
                    set(&mut v, [x, y, z], if x == -w { "steel" } else { "glass" });
                }
            }
            if z == z1 - 1 {
                for y in 0..top(z) {
                    let win = (6..10).contains(&y) && (x + w) % 5 > 0;
                    set(&mut v, [x, y, z], if y < 2 { BASE } else if win { "glass" } else { "concrete#cfccc4" });
                }
            }
        }
        for (on, x) in [(left, -w), (right, w - 1)] {
            if on {
                for y in 0..top(z) {
                    let win = (6..10).contains(&y) && z % 6 > 0;
                    set(&mut v, [x, y, z], if y < 2 { BASE } else if win { "glass" } else { "concrete#cfccc4" });
                }
            }
        }
    }
    // 部屋の間の柱
    for z in [z0, step] {
        for y in 0..top(z) {
            set(&mut v, [-half(z), y, z], "concrete");
            if right {
                set(&mut v, [half(z) - 1, y, z], "concrete");
            }
        }
    }
    battery(&mut v, [half(z1 - 3) - 2, 0, z1 - 2]);
    lamp(&mut v, [0, top(step + 8) - 1, step + 8]);
    v
}

fn table() -> Map {
    let mut v = Map::new();
    let r = (TABLE_R / 0.5) as i64;
    // 縁の輪と、輪の上のレール
    for x in -r - 1..=r {
        for z in -r - 1..=r {
            let d = (x as f64 + 0.5).hypot(z as f64 + 0.5) * 0.5;
            if d > TABLE_R - 0.5 && d <= TABLE_R + 0.1 {
                set(&mut v, [x, 0, z], "concrete#b9b5ab");
            } else if d > TABLE_R - 1.4 && d <= TABLE_R - 0.5 {
                set(&mut v, [x, 0, z], RUST);
            } else if d <= 1.0 {
                set(&mut v, [x, 0, z], "concrete#b9b5ab");
            }
        }
    }
    // 橋：床・レール・手すり・運転室
    for z in -r + 1..r - 1 {
        for x in -4..4 {
            set(&mut v, [x, 1, z], if x == -4 || x == 3 { mats::ALU_TEAL } else { TIE });
        }
        for x in [-2, 1] {
            set(&mut v, [x, 2, z], RUST);
        }
        for x in [-4, 3] {
            if z.rem_euclid(4) == 0 {
                set(&mut v, [x, 2, z], mats::ALU_WHITE);
                set(&mut v, [x, 3, z], mats::ALU_WHITE);
            }
            set(&mut v, [x, 4, z], mats::ALU_WHITE);
        }
    }
    for y in 1..7 {
        for x in 4..7 {
            for z in 0..4 {
                let side = x == 6 || z == 0 || z == 3;
                if y == 1 || y == 6 || side {
                    set(&mut v, [x, y, z], if y == 6 { mats::ALU_DARK } else if (3..5).contains(&y) { "glass" } else { mats::ALU_YELLOW });
                }
            }
        }
    }
    v
}

/// 建物のブロック（固定するアンカーつき）
pub fn voxels(k: &Kind) -> Vec<Vox> {
    let mut v = Map::new();
    match k {
        Kind::Slab { nx, nz, deep } => {
            let n = deep.ceil() as i64;
            for x in 0..*nx {
                for z in 0..*nz {
                    set(&mut v, [x, 0, z], if (x * 7 + z * 13) % 11 == 0 { "concrete#77706a" } else { BALLAST });
                    if x == 0 || z == 0 || x == nx - 1 || z == nz - 1 {
                        for y in 1..=n {
                            set(&mut v, [x, -y, z], BASE);
                        }
                    }
                }
            }
        }
        Kind::Track(len) => track(&mut v, 0, 0, (len / 0.5) as i64),
        Kind::Car(c) => {
            for (cell, m, d) in build::car(c, true, true) {
                let def = d.as_ref().and_then(|d| d["def"].as_str()).unwrap_or("");
                // 機器は付けない（走らない）。屋根は灰色の板、案内の画面の所は窓
                let m = match def {
                    "solar_panel" => "aluminum#9a9d9f",
                    "computer" => "glass",
                    "" => m.as_str(),
                    _ => "steel",
                };
                set(&mut v, cell, m);
            }
            // 床下の機器の箱
            for z in 10..CAR_N.2 - 10 {
                for x in 1..CAR_N.0 - 1 {
                    set(&mut v, [x, 0, z], "steel#3a3c40");
                }
            }
        }
        Kind::Workshop { front } => v = workshop(*front),
        Kind::Office => v = office(),
        Kind::Hut => {
            for x in 0..8 {
                for z in 0..8 {
                    for y in 0..6 {
                        let side = x == 0 || x == 7 || z == 0 || z == 7;
                        if side && !(x == 0 && (3..5).contains(&z) && y < 5) {
                            set(&mut v, [x, y, z], if (2..4).contains(&y) && (x + z) % 7 > 1 { "glass" } else { "concrete#e6e4da" });
                        }
                    }
                }
            }
            roof(&mut v, 8, 6, (-1, 9), mats::ALU_DARK, false, &[0, 7], "concrete#e6e4da");
        }
        Kind::Gantry(w) => {
            let n = (w / 0.5) as i64;
            for y in 0..15 {
                for x in [0, n - 1] {
                    set(&mut v, [x, y, 0], "steel#8d9094");
                }
            }
            for x in 0..n {
                set(&mut v, [x, 14, 0], "steel#8d9094");
                if x % 4 < 2 {
                    set(&mut v, [x, 13, 0], "steel#8d9094");
                }
            }
        }
        Kind::Box(c) => {
            for x in 0..12 {
                for y in 0..5 {
                    for z in 0..5 {
                        if x == 0 || x == 11 || y == 0 || y == 4 || z == 0 || z == 4 {
                            set(&mut v, [x, y, z], c);
                        }
                    }
                }
            }
        }
        Kind::Auto(c) => {
            for x in 0..4 {
                for z in 0..8 {
                    set(&mut v, [x, 1, z], c);
                    if (2..7).contains(&z) {
                        set(&mut v, [x, 2, z], if z == 2 || z == 6 || x == 0 || x == 3 { "glass#2b3640" } else { "cloth" });
                        set(&mut v, [x, 3, z], c);
                    }
                }
                if x == 0 || x == 3 {
                    for z in [1, 6] {
                        set(&mut v, [x, 0, z], "rubber");
                    }
                }
            }
        }
        Kind::Table => v = table(),
        Kind::Stall(a, b) => v = stall(*a, *b),
    }
    let vox: Vec<Vox> = v.into_iter().map(|(c, (m, d))| (c, m, d)).collect();
    // いちばん下の段の隅と、まばらな何か所かで固定する
    let low = vox.iter().map(|x| x.0[1]).min().unwrap_or(0);
    let feet: Vec<[i64; 3]> = vox.iter().filter(|x| x.0[1] == low && x.2.is_none()).map(|x| x.0).collect();
    let step = (feet.len() / 6).max(1);
    let cells: Vec<[i64; 3]> = feet.iter().step_by(step).copied().collect();
    buildkit::anchored_inside(&vox, &cells)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_are_one_piece_and_stay_on_the_lot() {
        let list = parts(2, &|_, _| 2.0);
        assert!(list.iter().any(|p| p.kind == Kind::Table) && parts(0, &|_, _| 0.0).is_empty());
        for p in &list {
            let v = voxels(&p.kind);
            let cells: std::collections::HashSet<[i64; 3]> = v.iter().map(|x| x.0).collect();
            assert_eq!(cells.len(), v.len());
            assert!(v.iter().any(|x| x.2.as_ref().map_or(false, |d| d["def"] == "anchor")), "{:?} を固定する", p.kind);
            let mut seen = std::collections::HashSet::from([v[0].0]);
            let mut todo = vec![v[0].0];
            while let Some(c) = todo.pop() {
                for (a, d) in [(0, 1), (0, -1), (1, 1), (1, -1), (2, 1), (2, -1)] {
                    let mut q = c;
                    q[a] += d;
                    if cells.contains(&q) && seen.insert(q) {
                        todo.push(q);
                    }
                }
            }
            assert_eq!(seen.len(), v.len(), "{:?} はひとつながり（離れた所は落ちる）", p.kind);
            assert!(v.len() < 9000, "{:?} が重すぎる", p.kind);
            let (r, f) = axes(p.yaw);
            let x1 = if list.len() > 40 { X[2].1 } else { X[1].1 };
            for c in &cells {
                let (a, b) = ((c[0] as f64 + 0.5) * p.s, (c[2] as f64 + 0.5) * p.s);
                let (x, z) = (p.at[0] + r[0] * a + f[0] * b, p.at[2] + r[1] * a + f[1] * b);
                assert!(x > X[1].0 - 0.01 && x < x1 + 0.01 && z.abs() < Z + 0.01, "{:?} が敷地からはみ出す {x} {z}", p.kind);
            }
        }
    }
}
