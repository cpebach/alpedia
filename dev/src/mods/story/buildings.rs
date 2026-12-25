//! ブロックの建物（ガイアの観測基地・発射台）と、宇宙の艦隊。
//!
//! 連盟は箱っぽく無骨、帝国は潜水艦・飛行船のような流線型。どれも `buildkit::Kit` で組み立てて、アンカーで固定する
//! （物理計算なし・吹き飛ばない）。建物の明かり（窓・扉の光）・触れる物（端末など）は景色の箱のまま（sites::build_terra）。

use crate::core::paint::mats;
use std::collections::HashSet;

use crate::core::buildkit::{anchor_center, anchored, Kit, LightOpt, Side, Vox};
use crate::core::construct::Cell;
use crate::util::v3::V3;

use super::sites::Deco;

/// 明かりの色（ライト）
pub const WARM: V3 = [1.0, 0.82, 0.45];
pub const LAMP: V3 = [0.95, 0.75, 0.35];
pub const RED: V3 = [1.0, 0.2, 0.15];
pub const CYAN: V3 = [0.25, 0.95, 1.0];
pub const LIME: V3 = [0.6, 1.0, 0.3];

const BAT: f64 = 2.0e7;

fn light(c: V3, group: Option<&str>, blink: f64) -> LightOpt {
    LightOpt { color: Some(c), group: group.map(String::from), blink, ..Default::default() }
}

// ---------------------------------------------------------------------------
// ガイア：観測基地
// ---------------------------------------------------------------------------
/// 本館（前 = -Z の面に扉と窓）
pub const MAIN_HALL: (f64, f64) = (10.0, 52.0);

/// 本館：18×14 ブロック・高さ 9（4.5 m）。中は事務室
pub fn main_hall() -> Vec<Vox> {
    let mut k = Kit::new();
    let (w, d, h) = (18i64, 14i64, 9i64);
    let (wf, df, hf) = (w as f64, d as f64, h as f64);
    k.shell(0.0, 0.0, 0.0, wf - 1.0, hf - 1.0, df - 1.0, mats::ALU_WHITE, Side::Mat(mats::CLOTH_BLUE.into()), Side::Skip);
    k.paint(mats::ALU_NAVY, 0.0, 1.0, 0.0, wf - 1.0, 1.0, df - 1.0, Some(mats::ALU_WHITE)); // 下の帯
    k.fill(-1.0, hf, -1.0, wf, hf, df, mats::ALU_DARK); // 屋根（張り出し）
    k.door(8.0, 1.0, 0.0, 9.0, 4.0, 0.0); // 扉（1 m × 2 m）
    for wx in [0.0, 5.0, 10.0, 14.0] {
        k.windows(wx, 5.0, 0.0, wx + 2.0, 6.0, 0.0, None);
    }
    for wz in [3.0, 8.0] {
        k.windows(0.0, 5.0, wz, 0.0, 6.0, wz + 2.0, None);
        k.windows(wf - 1.0, 5.0, wz, wf - 1.0, 6.0, wz + 2.0, None);
    }
    // 中：机と端末（4 つ）・椅子・棚・ソファ・植木・受付の台
    for (i, x) in [2i64, 6, 11, 14].iter().enumerate() {
        let _ = k.desk(*x, 1, 6, "-z", "wood", 2);
        let _ = k.console(*x, 2, 7, "-z", ["観測ログ", "気象", "通信", "電源"][i], mats::ALU_DARK, 0.8, [0.6, 1.0, 0.8]);
        let _ = k.chair(*x, 1, 5, "-z", mats::ALU_DARK);
    }
    let _ = k.shelf(1, 1, d - 2, "-z", 5, 4, "wood", None);
    let _ = k.shelf(12, 1, d - 2, "-z", 5, 4, "wood", None);
    let _ = k.sofa(7, 1, d - 3, "-z", 4, mats::CLOTH_RED);
    k.planter(1, 1, 1, 1, 1, 3);
    k.planter(w - 2, 1, 1, 1, 1, 3);
    k.fill(7.0, 1.0, 2.0, 10.0, 2.0, 2.0, "wood"); // 受付の台
    // 明かり（ライト。基地の電源が入ると点く）
    for x in [3, 8, 13] {
        for z in [4, 9] {
            k.light(x, h - 1, z, &light(WARM, Some("base"), 0.0));
        }
    }
    for x in [8, 9] {
        k.light(x, 5, 0, &light(LAMP, Some("base"), 0.0));
    }
    for y in h + 1..h + 9 {
        k.put(13, y, 10, "steel", None);
    }
    k.light(13, h + 9, 10, &light(RED, Some("base"), 1.2));
    k.battery(w - 2, 1, d - 3, BAT);
    anchored(&k.voxels(), 3)
}

pub const POWER_SHED: (f64, f64) = (-11.0, 53.0);

/// 電源設備の小屋：柱 4 本と屋根（8 m × 5 m、高さ 3.5 m）
pub fn power_shed() -> Vec<Vox> {
    let mut k = Kit::new();
    for x in [0.0, 15.0] {
        for z in [0.0, 9.0] {
            k.fill(x, 0.0, z, x, 6.0, z, "steel");
        }
    }
    k.fill(-1.0, 7.0, -1.0, 16.0, 7.0, 10.0, mats::ALU_DARK);
    k.fill(0.0, 6.0, 0.0, 15.0, 6.0, 0.0, "steel"); // はり
    k.fill(0.0, 6.0, 9.0, 15.0, 6.0, 9.0, "steel");
    anchored(&k.voxels(), 9)
}

pub const WORKSHOP: (f64, f64) = (-12.5, 65.5);

/// 試験台の作業小屋：柱 4 本と屋根（12 m × 7 m、高さ 5.6 m）、奥に道具の棚と作業台
pub fn workshop() -> Vec<Vox> {
    let mut k = Kit::new();
    for x in [0.0, 23.0] {
        for z in [0.0, 13.0] {
            k.fill(x, 0.0, z, x, 10.0, z, "steel");
        }
    }
    k.fill(-1.0, 11.0, -1.0, 24.0, 11.0, 14.0, mats::ALU_NAVY);
    for z in [0.0, 13.0] {
        k.fill(0.0, 10.0, z, 23.0, 10.0, z, "steel");
    }
    for x in (3..22).step_by(4) {
        // はりの下の明かり
        k.light(x, 9, 0, &light(WARM, Some("base"), 0.0));
        k.put(x, 10, 0, "steel", None);
    }
    k.battery(1, 0, 0, BAT);
    let _ = k.shelf(1, 0, 12, "-z", 4, 4, "wood", Some(&[mats::ALU_RED, "steel", mats::ALU_YELLOW, "wood"]));
    let _ = k.desk(19, 0, 12, "-z", "steel", 3);
    k.crates(17, 0, 1, 4, "wood");
    anchored(&k.voxels(), 4)
}

pub const HANGAR: (f64, f64) = (-13.0, 86.0);

/// 格納庫：左右と奥の壁・屋根（前 = +Z は開いている）
pub fn hangar() -> Vec<Vox> {
    let mut k = Kit::new();
    for x in [-9.0, 8.0] {
        k.fill(x, 0.0, -12.0, x, 9.0, 11.0, mats::ALU_CREAM);
        k.windows(x, 6.0, -8.0, x, 7.0, -4.0, None);
        k.windows(x, 6.0, 2.0, x, 7.0, 6.0, None);
    }
    k.fill(-9.0, 0.0, -12.0, 8.0, 9.0, -12.0, mats::ALU_CREAM);
    k.fill(-10.0, 10.0, -13.0, 9.0, 10.0, 12.0, mats::ALU_DARK);
    k.paint(mats::ALU_YELLOW, -9.0, 0.0, -12.0, 8.0, 1.0, 11.0, Some(mats::ALU_CREAM)); // 下の帯
    let _ = k.shelf(-8, 0, -11, "+z", 5, 5, "wood", Some(&[mats::ALU_RED, "steel", mats::ALU_YELLOW, "rubber"]));
    let _ = k.shelf(3, 0, -11, "+z", 5, 5, "wood", Some(&["steel", mats::ALU_BLUE, "wood", "rubber"]));
    let _ = k.desk(-8, 0, -4, "+x", "steel", 4);
    k.fill(6.0, 0.0, -6.0, 7.0, 1.0, -5.0, mats::ALU_RED); // ドラム缶
    k.crates(5, 0, 4, 5, "wood");
    for x in (-8..9).step_by(4) {
        k.light(x, 9, 11, &light(LAMP, Some("base"), 0.0)); // 入口の上の明かり
    }
    for z in [-8, -2, 4] {
        k.light(-1, 9, z, &light(WARM, Some("base"), 0.0)); // 天井の明かり
    }
    k.battery(7, 0, -11, BAT);
    anchored(&k.voxels(), 4)
}

/// 搬入クレーンの倉庫（3 m × 4 m、高さ 3 m）：扉と棚・木箱
pub fn crane_warehouse() -> Vec<Vox> {
    let mut k = Kit::new();
    k.shell(0.0, 0.0, 0.0, 5.0, 5.0, 7.0, mats::ALU_ORANGE, Side::Mat("concrete".into()), Side::Mat(mats::ALU_DARK.into()));
    k.door(2.0, 1.0, 0.0, 3.0, 3.0, 0.0);
    k.light(2, 4, 0, &light(WARM, Some("base"), 0.0)); // 扉の上の明かり
    k.light(3, 4, 0, &light(WARM, Some("base"), 0.0));
    k.battery(4, 1, 6, BAT);
    let _ = k.shelf(1, 1, 6, "-z", 4, 3, "wood", Some(&["wood", mats::ALU_BLUE, "wood"]));
    k.crates(1, 1, 1, 3, "wood");
    anchored(&k.voxels(), 2)
}

/// 工場の屋根（7 m × 9 m、高さ 3.6 m）と柱 4 本
pub fn factory_roof() -> Vec<Vox> {
    let mut k = Kit::new();
    for x in [0.0, 13.0] {
        for z in [0.0, 17.0] {
            k.fill(x, 0.0, z, x, 6.0, z, "steel");
        }
    }
    k.fill(-1.0, 7.0, -1.0, 14.0, 7.0, 18.0, mats::ALU_DARK);
    k.fill(0.0, 6.0, 0.0, 0.0, 6.0, 17.0, "steel");
    k.fill(13.0, 6.0, 0.0, 13.0, 6.0, 17.0, "steel");
    anchored(&k.voxels(), 13)
}

pub const RADIO_TOWER: (f64, f64) = (20.0, 80.0);

/// 電波塔（高さ 20 m）：四隅の柱と 5 m ごとの床、上に柱
pub fn radio_tower() -> Vec<Vox> {
    let mut k = Kit::new();
    for x in [-2.0, 2.0] {
        for z in [-2.0, 2.0] {
            k.fill(x, 0.0, z, x, 39.0, z, "steel");
        }
    }
    for y in [9, 19, 29, 39] {
        for x in -2..3 {
            for z in -2..3 {
                if x == -2 || x == 2 || z == -2 || z == 2 {
                    k.put(x, y, z, if y == 39 { mats::ALU_RED } else { "steel" }, None);
                }
            }
        }
        for x in [-1, 0, 1] {
            // 筋かい
            k.put(x, y - 4, -2, "steel", None);
            k.put(x, y - 4, 2, "steel", None);
        }
    }
    k.fill(0.0, 40.0, 0.0, 0.0, 47.0, 0.0, "steel");
    k.light(0, 48, 0, &light(RED, None, 1.0)); // 上の赤い灯
    k.battery(0, 1, 0, BAT);
    anchored(&k.voxels(), 4)
}

/// 発射台の整備塔：発射台の真ん中から +X へ
pub const SERVICE_TOWER_OFF: f64 = 3.4;

/// 発射台の整備塔（赤、高さ 8 m）：四隅の柱と 2 m ごとの床
pub fn service_tower() -> Vec<Vox> {
    let mut k = Kit::new();
    for x in [0.0, 3.0] {
        for z in [0.0, 3.0] {
            k.fill(x, 0.0, z, x, 16.0, z, mats::ALU_RED);
        }
    }
    for y in [4, 8, 12, 16] {
        for x in 0..4 {
            for z in 0..4 {
                if x == 0 || x == 3 || z == 0 || z == 3 || y == 16 {
                    k.put(x, y, z, mats::ALU_RED, None);
                }
            }
        }
    }
    anchored(&k.voxels(), 3)
}

/// ガイアの建物：[(役, 名前, ボクセル, 地図の場所 (x, z, 向き, 高さ), 地面に刺す)]
pub fn terra_buildings(launch: (f64, f64)) -> Vec<Deco> {
    let (lx, lz) = launch;
    let mut out: Vec<Deco> = vec![
        ("bld_main".into(), "観測基地の本館".into(), main_hall(), (MAIN_HALL.0, MAIN_HALL.1, 0.0, 0.0), false),
        ("bld_power_shed".into(), "電源設備の小屋".into(), power_shed(), (POWER_SHED.0, POWER_SHED.1, 0.0, 0.0), false),
        ("bld_workshop".into(), "試験台の作業小屋".into(), workshop(), (WORKSHOP.0, WORKSHOP.1, 0.0, 0.0), false),
        ("bld_hangar".into(), "格納庫".into(), hangar(), (HANGAR.0, HANGAR.1, 0.0, 0.0), false),
        ("bld_warehouse".into(), "倉庫".into(), crane_warehouse(), (20.0 + 6.5, 56.0 + 2.0, 0.0, 0.0), false),
        ("bld_factory_roof".into(), "工場の屋根".into(), factory_roof(), (-31.0, 69.0, 0.0, 0.0), false),
        ("bld_radio_tower".into(), "電波塔".into(), radio_tower(), (RADIO_TOWER.0, RADIO_TOWER.1, 0.0, 0.0), false),
        ("bld_service_tower".into(), "発射台の整備塔".into(), service_tower(), (lx + SERVICE_TOWER_OFF, lz, 0.0, 0.3), false),
        ("bld_drone_pad".into(), "ドローン発着場のふち".into(), drone_pad_frame(), (12.0, 72.0, 0.0, 0.0), false),
    ];
    let pi = std::f64::consts::PI;
    for k in 0..4 {
        let a = pi / 4.0 + k as f64 * pi / 2.0;
        out.push((format!("bld_pad_light{k}"), "発射台の灯".into(), pad_light_post(RED, 1.2, None), (lx + a.cos() * 4.0, lz + a.sin() * 4.0, 0.0, 0.3), false));
    }
    out
}

// ---------------------------------------------------------------------------
// 宇宙：艦隊（2 m のブロック。遠くに浮かぶ張りぼての代わり）
// ---------------------------------------------------------------------------
pub const FLEET_BLOCK: f64 = 2.0;

/// 連盟の艦（箱っぽく無骨）。前 = +Z。セルは 2 m
pub fn union_ship(length: i64, width: i64, flagship: bool) -> Vec<Vox> {
    let mut k = Kit::new();
    let (l, hw) = (length as f64, (width / 2) as f64);
    let l3 = (length / 3) as f64;
    let l2 = (length / 2) as f64;
    k.fill(-hw, 0.0, 0.0, hw, 3.0, l - 1.0, mats::ALU_WHITE); // 胴
    k.fill(-hw - 1.0, 1.0, 3.0, hw + 1.0, 2.0, l - 5.0, mats::ALU_NAVY); // 横の装甲の段
    k.fill(-hw + 1.0, 4.0, 2.0, hw - 1.0, 4.0, l - 6.0, mats::ALU_WHITE); // 上の段
    k.fill(-hw + 1.0, -1.0, 4.0, hw - 1.0, -1.0, l - 8.0, "steel"); // 下の段
    k.fill(-1.0, 5.0, l3, 1.0, if flagship { 8.0 } else { 7.0 }, l3 + 3.0, mats::ALU_WHITE); // 艦橋の塔
    let ty = if flagship { 8.0 } else { 7.0 };
    k.fill(-1.0, ty, l3, 1.0, ty, l3 + 3.0, mats::ALU_NAVY);
    k.fill(-2.0, 6.0, l3 + 1.0, 2.0, 6.0, l3 + 2.0, "glass"); // 艦橋の窓
    for z in [l - 6.0, l - 10.0, 6.0] {
        // 砲塔
        k.fill(-1.0, 5.0, z, 1.0, 5.0, z + 1.0, "steel");
        k.fill(0.0, 5.0, z + 2.0, 0.0, 5.0, z + 4.0, mats::ALU_DARK);
    }
    k.fill(-hw, 0.0, -3.0, hw, 3.0, -1.0, mats::ALU_DARK); // 推進の箱と、推進の光
    let hwi = width / 2;
    for x in (-hwi + 1..hwi).step_by(2) {
        k.light(x, 1, -4, &light(CYAN, None, 0.0));
        k.light(x, 2, -4, &light(CYAN, None, 0.0));
    }
    k.battery(0, 1, 2, BAT);
    k.fill(-hw, 0.0, l - 1.0, hw, 2.0, l + 1.0, mats::ALU_WHITE); // 角ばった艦首
    k.paint(mats::ALU_NAVY, -hw, 3.0, l - 1.0, hw, 3.0, l + 1.0, None);
    if flagship {
        k.fill(-hw - 3.0, 1.0, l2, -hw - 1.0, 2.0, l2 + 8.0, mats::ALU_WHITE); // 左右の格納庫
        k.fill(hw + 1.0, 1.0, l2, hw + 3.0, 2.0, l2 + 8.0, mats::ALU_WHITE);
        k.fill(-hw - 3.0, 3.0, l2, -hw - 3.0, 3.0, l2 + 8.0, mats::ALU_GOLD);
        k.fill(hw + 3.0, 3.0, l2, hw + 3.0, 3.0, l2 + 8.0, mats::ALU_GOLD);
    }
    anchor_center(&k.voxels())
}

/// 0 へ向けて切り捨て
fn pint(x: f64) -> i64 {
    x.trunc() as i64
}

/// 帝国の艦（流線型）：だ円体の胴・司令塔・十字の尾びれ・赤い帯。airship なら胴の下にゴンドラ。前 = +Z。セルは 2 m
pub fn empire_ship(length: i64, radius: f64, airship: bool) -> Vec<Vox> {
    let mut k = Kit::new();
    let c = length as f64 / 2.0;
    k.ellipsoid(0.0, 0.0, 0.0, radius, radius * 0.9, c, mats::ALU_BLACK, 1.2, false);
    let mut z = pint(-c);
    while z < pint(c) + 1 {
        // 赤い帯
        let ring: Vec<(i64, i64)> = k.v.iter().filter(|(cell, (_, d))| cell[2] == z && d.is_none()).map(|(cell, _)| (cell[0], cell[1])).collect();
        for (x, y) in ring {
            k.put(x, y, z, mats::ALU_RED, None);
        }
        z += 7;
    }
    // 司令塔（潜水艦）とその窓
    let r9 = pint(radius * 0.9) as f64;
    let c2 = pint(c * 0.2) as f64;
    k.fill(-1.0, r9, c2, 1.0, r9 + 3.0, c2 + 5.0, mats::ALU_BLACK);
    k.fill(-1.0, r9 + 2.0, c2 + 5.0, 1.0, r9 + 2.0, c2 + 5.0, "glass");
    // 十字の尾びれ（後ろ = -Z）
    let z0 = pint(-c) + 1;
    let top = pint(radius * 0.5) + 4;
    for y in 1..=top {
        let n = ((top - y).div_euclid(2) + 2).max(1);
        let za = (z0 + y.div_euclid(2)) as f64;
        let zb = za + n as f64;
        let yf = y as f64;
        k.fill(0.0, yf, za, 0.0, yf, zb, mats::ALU_RED);
        k.fill(0.0, -yf, za, 0.0, -yf, zb, mats::ALU_RED);
        k.fill(yf, 0.0, za, yf, 0.0, zb, mats::ALU_BLACK);
        k.fill(-yf, 0.0, za, -yf, 0.0, zb, mats::ALU_BLACK);
    }
    // 横びれ（前の方）
    let c4 = pint(c * 0.4) as f64;
    for x in pint(radius)..pint(radius) + 3 {
        let xf = x as f64;
        k.fill(xf, 0.0, c4, xf, 0.0, c4 + 2.0, mats::ALU_BLACK);
        k.fill(-xf, 0.0, c4, -xf, 0.0, c4 + 2.0, mats::ALU_BLACK);
    }
    if airship {
        // ゴンドラ
        let gy = (-pint(radius * 0.9) - 2) as f64;
        k.fill(-2.0, gy, -4.0, 2.0, gy + 1.0, 6.0, mats::ALU_BLACK);
        k.fill(-2.0, gy + 1.0, -3.0, 2.0, gy + 1.0, 5.0, "glass");
        k.fill(-1.0, gy + 2.0, -1.0, 1.0, gy + 2.0, 2.0, mats::ALU_RED);
    }
    for x in [-1, 0, 1] {
        // 推進口の光
        for y in [-1, 0, 1] {
            k.light(x, y, pint(-c) - 1, &light(RED, None, 0.0));
        }
    }
    k.battery(0, 0, 0, BAT);
    anchor_center(&k.voxels())
}

/// 迎撃艦（space::interceptor_voxels）の見た目を豪華に：甲板の下の船体・推進の箱・装甲の段・艦橋の中の家具
pub fn union_interceptor_extra() -> Vec<Vox> {
    let mut k = Kit::new();
    k.fill(1.0, -1.0, 1.0, 10.0, -1.0, 22.0, mats::ALU_WHITE); // 甲板の下の船体（3 段）
    k.fill(2.0, -2.0, 2.0, 9.0, -2.0, 21.0, mats::ALU_NAVY);
    k.fill(3.0, -3.0, 4.0, 8.0, -3.0, 19.0, "steel");
    k.fill(-1.0, -1.0, 4.0, -1.0, 0.0, 18.0, mats::ALU_NAVY); // 横の装甲の段
    k.fill(12.0, -1.0, 4.0, 12.0, 0.0, 18.0, mats::ALU_NAVY);
    for x in [2.0, 3.0, 8.0, 9.0] {
        k.fill(x, -2.0, -2.0, x, -1.0, -1.0, mats::ALU_DARK); // 推進の箱（後ろ）
    }
    k.fill(4.0, 0.0, 24.0, 7.0, 0.0, 25.0, mats::ALU_WHITE); // 角ばった艦首
    k.fill(5.0, -1.0, 24.0, 6.0, -1.0, 26.0, mats::ALU_NAVY);
    // 艦橋の中：両端に操作盤
    let _ = k.console(4, 1, 20, "-z", "航法", mats::ALU_DARK, 0.6, [0.6, 1.0, 0.8]);
    let _ = k.console(7, 1, 20, "-z", "通信", mats::ALU_DARK, 0.6, [0.6, 1.0, 0.8]);
    k.voxels()
}

/// v に extra を足す（v に無いセルだけ）
pub fn with_extra(v: Vec<Vox>, extra: Vec<Vox>) -> Vec<Vox> {
    let have: HashSet<Cell> = v.iter().map(|x| x.0).collect();
    let mut out = v;
    out.extend(extra.into_iter().filter(|x| !have.contains(&x.0)));
    out
}

/// 発射台・発着場の灯：バッテリーの台の上にライト 1 つ
pub fn pad_light_post(color: V3, blink: f64, group: Option<&str>) -> Vec<Vox> {
    let mut k = Kit::new();
    k.battery(0, 0, 0, BAT);
    k.light(0, 1, 0, &light(color, group, blink));
    anchored(&k.voxels(), 1)
}

/// ドローン発着場のふち（4 m 角）と四隅の明かり（基地の電源が入ると点く）
pub fn drone_pad_frame() -> Vec<Vox> {
    let mut k = Kit::new();
    for i in 0..8 {
        for j in [0, 7] {
            k.put(i, 0, j, mats::ALU_DARK, None);
            k.put(j, 0, i, mats::ALU_DARK, None);
        }
    }
    for (x, z) in [(0, 0), (7, 0), (0, 7), (7, 7)] {
        k.light(x, 0, z, &light(LIME, Some("base"), 0.0));
    }
    k.battery(3, 0, 0, BAT);
    anchored(&k.voxels(), 2)
}
