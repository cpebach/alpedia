//! ルナ・ポートの建物：管制塔（受付と管制室）・ドーム 3 つ
//! （居住・温室・研究）・住居ブロック・通路・ソーラーパネル・電波の皿・止めてある探査車。
//!
//! 大きな殻（ドーム）は 1 m のブロック、中の家具は 0.5 m のブロック（別の構築物）。
//! 受付（触れる物）・発着場の台は景色の箱のまま（port::build）。明かりはライトのブロック（バッテリーで光る）。

use crate::core::paint::mats;
use crate::core::buildkit::{anchored, Kit, Side, Vox};
use crate::mods::amatsu::blocks::{blink, light};
use crate::util::v3::V3;
use crate::util::val::json;

pub const TOWER: (f64, f64) = (-15.0, 2.0);
pub const DOMES: [(f64, f64, f64, &str, &str); 3] = [(14.0, 8.0, 7.0, mats::ALU_TEAL, "hab"), (4.0, 22.0, 9.0, mats::ALU_GREEN, "green"),
                                                     (-14.0, 20.0, 5.5, mats::ALU_PINK, "lab")];
pub const HOUSES: [(f64, f64); 3] = [(20.0, -6.0), (26.0, 2.0), (22.0, 16.0)];
pub const HOUSE_LIGHTS: [V3; 3] = [[1.0, 0.86, 0.55], [0.5, 0.95, 1.0], [1.0, 0.55, 0.8]];
pub const CYAN: V3 = [0.5, 0.95, 1.0];
pub const RED: V3 = [1.0, 0.25, 0.2];
pub const PINK: V3 = [1.0, 0.45, 0.75];
pub const WARM: V3 = [1.0, 0.86, 0.55];
pub const TUBES: [((f64, f64), (f64, f64)); 6] = [((14.0, 1.0), (20.0, -4.0)), ((21.0, 8.0), (26.0, 4.0)), ((18.0, 12.0), (21.0, 14.0)),
                                                  ((8.0, 14.0), (8.5, 10.0)), ((-9.0, 18.0), (-3.0, 18.0)), ((-12.0, 5.0), (-13.0, 15.0))];
pub const ROVERS: [(f64, f64, f64, &str); 2] = [(6.0, -10.0, 30.0, mats::ALU_ORANGE), (-6.0, -11.0, -20.0, mats::ALU_WHITE)];

const DC: V3 = [0.6, 1.0, 0.8];
const CHARGE: f64 = 2.0e7;

fn m(s: &str) -> Side {
    Side::Mat(s.into())
}

/// 管制塔（0.5 m のブロック）：受付の階・筒・管制室・屋根・柱
pub fn tower() -> Result<Vec<Vox>, String> {
    let mut k = Kit::new();
    k.shell(0.0, 0.0, 0.0, 11.0, 7.0, 11.0, mats::ALU_WHITE, m(mats::CLOTH_BLUE), m(mats::ALU_WHITE));
    k.paint(mats::ALU_NAVY, 0.0, 1.0, 0.0, 11.0, 1.0, 11.0, Some(mats::ALU_WHITE));
    k.door(11.0, 1.0, 5.0, 11.0, 4.0, 6.0); // 入口（+X）
    k.windows(11.0, 3.0, 1.0, 11.0, 5.0, 3.0, None);
    k.windows(11.0, 3.0, 8.0, 11.0, 5.0, 10.0, None);
    k.windows(0.0, 4.0, 3.0, 0.0, 5.0, 8.0, None);
    // 受付の階の中
    k.fill(8.0, 1.0, 2.0, 8.0, 2.0, 9.0, "wood"); // 受付の台
    k.console(7, 1, 3, "+x", "出発・到着\nルナ・ポート", mats::ALU_DARK, 0.9, DC)?;
    k.sofa(2, 1, 9, "+z", 4, mats::CLOTH_RED)?;
    k.table(3, 1, 6, 2, 1, "wood");
    k.planter(1, 1, 1, 1, 1, 3);
    k.planter(10, 1, 10, 1, 1, 3);
    k.shelf(1, 1, 3, "+x", 2, 3, "wood", None)?;
    // 筒
    k.shell(3.0, 8.0, 3.0, 8.0, 31.0, 8.0, mats::ALU_WHITE, Side::Skip, Side::Skip);
    for y in (10..31).step_by(4) {
        let y = y as f64;
        k.windows(8.0, y, 5.0, 8.0, y + 1.0, 6.0, None);
        k.windows(3.0, y, 5.0, 3.0, y + 1.0, 6.0, None);
    }
    // 管制室
    k.shell(-1.0, 32.0, -1.0, 12.0, 37.0, 12.0, mats::ALU_DARK, m(mats::ALU_WHITE), m(mats::ALU_WHITE));
    k.windows(-1.0, 33.0, 0.0, 12.0, 35.0, 11.0, None);
    k.fill(-2.0, 38.0, -2.0, 13.0, 38.0, 13.0, mats::ALU_WHITE);
    for (x, z, f) in [(2, 1, "-z"), (5, 1, "-z"), (8, 1, "-z"), (10, 5, "+x"), (1, 8, "-x")] {
        k.console(x, 33, z, f, "", mats::ALU_NAVY, 1.2, DC)?;
    }
    k.desk(4, 33, 6, "+z", mats::ALU_NAVY, 4)?;
    k.chair(5, 33, 8, "-z", mats::CLOTH_BLUE)?;
    k.fill(5.0, 39.0, 5.0, 5.0, 44.0, 5.0, "steel"); // 柱
    // 明かり（電源は受付の隅のバッテリー）
    k.battery(10, 1, 1, CHARGE);
    k.light(5, 45, 5, &blink(RED, 1.0, "塔の上の灯"));
    k.light(11, 5, 5, &light(WARM, "入口の明かり"));
    k.light(11, 5, 6, &light(WARM, "入口の明かり"));
    for z in 1..11 {
        if z != 5 && z != 6 {
            k.light(12, 6, z, &light(PINK, "看板の光"));
        }
    }
    for (x, z) in [(3, 3), (8, 3), (3, 8), (8, 8)] {
        k.light(x, 7, z, &light(WARM, "天井の明かり"));
    }
    k.light(5, 37, 5, &light(WARM, "管制室の明かり"));
    Ok(anchored(&k.voxels(), 3))
}

/// ドームの殻（1 m のブロック）：半径 r、ガラスの帯と天窓、入口（-Z）
pub fn dome(r: f64, mat: &str) -> Vec<Vox> {
    let mut k = Kit::new();
    let rr = r.round() as i64;
    k.dome(0.0, 0.0, 0.0, r, mat, 1.5);
    let band = (rr / 3).max(1);
    for (c, v) in k.v.iter_mut() {
        if c[1] == band || c[1] >= rr - 1 {
            // ガラスの帯と天窓
            *v = ("glass".into(), None);
        }
    }
    let rf = rr as f64;
    k.door(-1.0, 0.0, -rf - 1.0, 1.0, 2.0, -rf + 2.0); // 入口
    k.fill(-2.0, 3.0, -rf, 2.0, 3.0, -rf + 1.0, mat); // 入口のひさし
    anchored(&k.voxels(), 4)
}

/// ドームの中の家具（0.5 m のブロック、床の上）。kind：hab（居住）・green（温室）・lab（研究）
pub fn dome_inside(r: f64, kind: &str) -> Result<Vec<Vox>, String> {
    let mut k = Kit::new();
    let n = (r * 2.0 * 0.62) as i64; // 使える範囲（半分の幅、セル）
    match kind {
        "hab" => {
            for (j, x) in [-n + 1, n - 3].into_iter().enumerate() {
                k.bed(x, 0, -2, "+z", "cloth", "wood")?;
                k.bed(x, 0, 3, "+z", if j > 0 { mats::CLOTH_BLUE } else { "cloth" }, "wood")?;
            }
            k.table(-1, 0, -1, 3, 2, "wood");
            for x in [-1, 1] {
                k.chair(x, 0, 2, "-z", mats::ALU_DARK)?;
            }
            k.sofa(-2, 0, n - 1, "-z", 5, mats::CLOTH_RED)?;
            k.shelf(-n + 1, 0, n - 1, "-z", 3, 4, "wood", None)?;
            k.rug(-3.0, 0.0, -4.0, 3.0, -3.0, Some(mats::CLOTH_BLUE));
        }
        "green" => {
            let mut x = -n + 1;
            while x < n - 1 {
                // 畑の列
                k.planter(x, 0, -n + 3, 2, 2 * n - 6, 2);
                x += 3;
            }
            k.fill(-1.0, 0.0, (-n + 1) as f64, 0.0, 0.0, (n - 2) as f64, "concrete"); // 通路
        }
        _ => {
            k.desk(-n + 1, 0, 0, "+x", mats::ALU_NAVY, 4)?;
            k.console(-n + 2, 0, -2, "+x", "観測", mats::ALU_DARK, 0.6, DC)?;
            k.console(n - 2, 0, -2, "-x", "分析", mats::ALU_DARK, 0.6, DC)?;
            k.shelf(-2, 0, n - 1, "-z", 4, 4, "wood", Some(&["glass", mats::ALU_YELLOW, "glass", mats::ALU_TEAL]))?;
            k.chair(-n + 3, 0, 1, "-x", mats::ALU_DARK)?;
        }
    }
    Ok(anchored(&k.voxels(), 3))
}

/// 住居ブロック（5 m × 4 m、高さ 3 m）
pub fn house(color: V3) -> Result<Vec<Vox>, String> {
    let mut k = Kit::new();
    k.shell(0.0, 0.0, 0.0, 9.0, 5.0, 7.0, mats::ALU_CREAM, m("wood"), Side::Skip);
    k.fill(-1.0, 6.0, -1.0, 10.0, 6.0, 8.0, mats::ALU_DARK);
    k.door(4.0, 1.0, 0.0, 5.0, 4.0, 0.0);
    k.windows(1.0, 3.0, 0.0, 2.0, 4.0, 0.0, None);
    k.windows(7.0, 3.0, 0.0, 8.0, 4.0, 0.0, None);
    k.windows(9.0, 3.0, 3.0, 9.0, 4.0, 5.0, None);
    k.bed(1, 1, 3, "+z", "cloth", "wood")?;
    k.desk(6, 1, 5, "-z", "wood", 3)?;
    k.chair(7, 1, 4, "-z", mats::ALU_DARK)?;
    k.shelf(1, 1, 6, "-z", 2, 3, "wood", None)?;
    k.planter(8, 1, 1, 1, 1, 2);
    k.battery(8, 1, 6, CHARGE);
    for x in [2, 7] {
        k.light(x, 5, 3, &light(color, "天井の明かり"));
    }
    k.light(4, 5, -1, &light(color, "入口の明かり"));
    k.light(5, 5, -1, &light(color, "入口の明かり"));
    Ok(anchored(&k.voxels(), 3))
}

/// 通路（幅 2 m・高さ 2 m の四角い筒。両端は開いている。天井に明かり）。前 = +Z
pub fn tube(length: f64) -> Vec<Vox> {
    let mut k = Kit::new();
    let n = ((length / 0.5).round() as i64).max(2);
    for z in 0..n {
        for x in -2..2 {
            for y in 0..4 {
                if x == -2 || x == 1 || y == 0 || y == 3 {
                    k.put(x, y, z, if y < 3 { mats::ALU_WHITE } else { mats::ALU_CREAM }, None);
                }
            }
        }
        if z % 4 == 2 {
            k.windows(-2.0, 1.0, z as f64, -2.0, 2.0, z as f64, None);
            k.windows(1.0, 1.0, z as f64, 1.0, 2.0, z as f64, None);
        }
        if z % 4 == 0 {
            k.light(-1, 3, z, &light(CYAN, "天井の明かり"));
        }
    }
    k.battery(-2, 0, 0, CHARGE);
    anchored(&k.voxels(), 4)
}

pub fn solar_stand() -> Vec<Vox> {
    let mut k = Kit::new();
    for x in [-2.0, 2.0] {
        k.fill(x, 0.0, 0.0, x, 1.0, 0.0, "steel");
    }
    for x in -3..4 {
        k.put(x, 2, 0, "glass", Some(json!({"def": "solar_panel", "dir": 2, "name": "太陽光パネル"})));
        k.put(x, 2, 1, mats::ALU_NAVY, None);
    }
    anchored(&k.voxels(), 2)
}

/// 電波の皿：柱と、上の皿・赤い灯（柱の下にバッテリー）
pub fn dish() -> Vec<Vox> {
    let mut k = Kit::new();
    k.fill(0.0, 0.0, 0.0, 0.0, 7.0, 0.0, "steel");
    for x in -3i64..4 {
        for z in -3i64..4 {
            let d2 = x * x + z * z;
            if d2 <= 10 {
                k.put(x, 8 + if d2 > 5 { 1 } else { 0 }, z, mats::ALU_WHITE, None);
            }
        }
    }
    k.fill(0.0, 9.0, 0.0, 0.0, 10.0, 0.0, "steel");
    k.battery(0, 1, 0, CHARGE);
    k.light(0, 11, 0, &blink(RED, 1.4, "皿の灯"));
    anchored(&k.voxels(), 1)
}

/// 発着場の灯：バッテリーの台・柱・上にライト
pub fn light_post(color: V3, period: f64, h: i64) -> Vec<Vox> {
    let mut k = Kit::new();
    k.battery(0, 0, 0, CHARGE);
    k.fill(0.0, 1.0, 0.0, 0.0, h as f64, 0.0, "steel");
    k.light(0, h + 1, 0, &blink(color, period, "発着場の灯"));
    anchored(&k.voxels(), 1)
}

/// 止めてある探査車：車体・ガラスの運転席・ゴムの車輪 4 つ。前 = +Z
pub fn rover(color: &str) -> Vec<Vox> {
    let mut k = Kit::new();
    k.fill(-2.0, 1.0, -3.0, 1.0, 2.0, 2.0, color);
    k.fill(-1.0, 3.0, 0.0, 0.0, 3.0, 2.0, "glass");
    k.fill(-2.0, 3.0, -3.0, 1.0, 3.0, -1.0, color);
    for x in [-3.0, 2.0] {
        for z in [-2.0, 1.0] {
            k.fill(x, 0.0, z, x, 1.0, z + 1.0, "rubber");
        }
    }
    k.put(0, 2, 3, mats::ALU_YELLOW, None);
    anchored(&k.voxels(), 2)
}

/// 建物 1 つ：(役, 名前, ボクセル, (x, z, 向き, 高さ), ブロックの大きさ)
pub type Item = (String, &'static str, Vec<Vox>, (f64, f64, f64, f64), f64);

pub fn items() -> Result<Vec<Item>, String> {
    let mut out: Vec<Item> = vec![("tower".into(), "管制塔", tower()?, (TOWER.0, TOWER.1, 0.0, 0.0), 0.5)];
    for (x, z, r, mat, kind) in DOMES {
        out.push((format!("dome_{kind}"), "ドーム", dome(r, mat), (x, z, 0.0, 0.0), 1.0));
        out.push((format!("dome_{kind}_inside"), "ドームの中", dome_inside(r, kind)?, (x, z, 0.0, 0.0), 0.5));
    }
    for (k, (x, z)) in HOUSES.iter().enumerate() {
        out.push((format!("house{k}"), "住居ブロック", house(HOUSE_LIGHTS[k % 3])?, (*x, *z, 0.0, 0.0), 0.5));
    }
    for (k, ((x0, z0), (x1, z1))) in TUBES.iter().enumerate() {
        let l = (x1 - x0).hypot(z1 - z0);
        let yaw = -(x1 - x0).atan2(z1 - z0).to_degrees();
        out.push((format!("tube{k}"), "通路", tube(l), ((x0 + x1) / 2.0, (z0 + z1) / 2.0, yaw, 0.0), 0.5));
    }
    for k in 0..5 {
        out.push((format!("solar{k}"), "ソーラーパネル", solar_stand(), (-26.0, -10.0 + k as f64 * 4.2, 0.0, 0.0), 0.5));
    }
    out.push(("dish".into(), "電波の皿", dish(), (10.0, -16.0, 0.0, 0.0), 0.5));
    let e = 6.0 + 0.9; // 発着場（PAD_HALF）のふちの外
    for (k, (x, z)) in [(-e, -e), (e, -e), (-e, e), (e, e)].iter().enumerate() {
        out.push((format!("padlight{k}"), "発着場の灯", light_post(CYAN, 1.6, 2), (*x, *z, 0.0, 0.0), 0.5));
    }
    for k in 0..6 {
        // 発着場までの誘導灯
        out.push((format!("guide{k}"), "誘導灯", light_post(RED, 0.8, 0), (0.0, -6.0 - 2.0 - k as f64 * 2.5, 0.0, 0.0), 0.5));
    }
    for (k, (x, z, yaw, col)) in ROVERS.iter().enumerate() {
        out.push((format!("rover{k}"), "探査車", rover(col), (*x, *z, *yaw, 0.0), 0.5));
    }
    Ok(out)
}
