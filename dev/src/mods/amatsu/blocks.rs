//! 軌道都市アマツの甲板の上の建物：機関室・倉庫・詰め所。
//!
//! 甲板・円筒・港の塔は大きいので景色の箱のまま（city::build）。屋根の明かり・甲板の縁の明かり・非常灯（赤。まとまり
//! alert）はライトのブロック（バッテリーで光る）。

use crate::core::paint::mats;
use crate::core::buildkit::{anchored, Kit, LightOpt, Side, Vox};
use crate::util::v3::V3;

pub const HUTS: [(f64, f64, &str); 5] = [(-22.0, -70.0, "engine"), (22.0, -40.0, "store"), (-18.0, 30.0, "guard"), (20.0, 75.0, "engine"),
                                         (-24.0, 80.0, "store")];
pub const WARM: V3 = [1.0, 0.86, 0.55];
pub const CYAN: V3 = [0.5, 0.95, 1.0];
pub const RED: V3 = [1.0, 0.25, 0.2];
/// 甲板の縁（DECK_W / 2 - 0.6）
pub const RAIL_X: f64 = 31.4;
/// 縁の 1 本の長さ m（甲板 200 m を 5 本で）
pub const RAIL_LEN: f64 = 40.0;
pub const RAIL_ZS: [f64; 5] = [-80.0, -40.0, 0.0, 40.0, 80.0];

pub(crate) fn light(color: V3, name: &str) -> LightOpt {
    LightOpt { color: Some(color), name: Some(name.into()), ..Default::default() }
}

pub(crate) fn blink(color: V3, period: f64, name: &str) -> LightOpt {
    LightOpt { color: Some(color), blink: period, name: Some(name.into()), ..Default::default() }
}

/// 6 m × 10 m・高さ 4 m（0.5 m のブロック）。入口は +Z と -Z、横に窓。中は kind ごとの物
pub fn hut(kind: &str) -> Result<Vec<Vox>, String> {
    let mut k = Kit::new();
    k.shell(0.0, 0.0, 0.0, 11.0, 7.0, 19.0, mats::ALU_WHITE, Side::Skip, Side::Mat(mats::ALU_DARK.into()));
    k.paint(mats::ALU_NAVY, 0.0, 0.0, 0.0, 11.0, 1.0, 19.0, Some(mats::ALU_WHITE));
    for z0 in [0.0, 19.0] {
        k.door(4.0, 0.0, z0, 7.0, 4.0, z0);
    }
    for z in [4.0, 9.0, 14.0] {
        k.windows(0.0, 4.0, z, 0.0, 5.0, z + 2.0, None);
        k.windows(11.0, 4.0, z, 11.0, 5.0, z + 2.0, None);
    }
    let dc = [0.6, 1.0, 0.8];
    match kind {
        "engine" => {
            // 機関室：大きなタンクと配管・操作盤
            for z in [3, 9, 14] {
                k.cylinder(3.0, 0.0, z as f64, 1.6, 6, mats::ALU_TEAL, false);
                k.fill(5.0, 3.0, z as f64, 9.0, 3.0, z as f64, "steel");
            }
            k.console(9, 0, 6, "-x", "主機\n出力 98%", mats::ALU_DARK, 0.8, dc)?;
        }
        "store" => {
            // 倉庫：棚と木箱
            for z in [3, 8, 13] {
                k.shelf(1, 0, z, "+x", 1, 5, "wood", None)?;
                k.shelf(10, 0, z, "-x", 1, 5, "wood", None)?;
            }
            k.crates(4, 0, 4, 5, "wood");
            k.crates(6, 0, 12, 4, "wood");
        }
        _ => {
            // 詰め所：机・椅子・ベッド・画面
            k.desk(2, 0, 3, "+z", "wood", 3)?;
            k.chair(3, 0, 2, "+z", mats::ALU_DARK)?;
            k.console(8, 0, 3, "+z", "甲板の監視", mats::ALU_DARK, 0.9, dc)?;
            k.bed(1, 0, 13, "+z", "cloth", "wood")?;
            k.bed(9, 0, 13, "+z", "cloth", "wood")?;
            k.table(4, 0, 9, 3, 2, "wood");
        }
    }
    k.battery(10, 0, 1, 2.0e7);
    for x in [4, 7] {
        // 屋根の明かり
        for z in [6, 13] {
            k.light(x, 8, z, &light(WARM, "屋根の明かり"));
        }
    }
    Ok(anchored(&k.voxels(), 3))
}

/// 甲板の縁石（0.5 m のブロック、長さ RAIL_LEN、前 = +Z）：10 m ごとに水色の点滅灯、12 m ごとに非常灯
/// （赤。まとまり alert。ふだんは消えている）
pub fn rail() -> Vec<Vox> {
    let mut k = Kit::new();
    let n = (RAIL_LEN / 0.5).round() as i64;
    k.fill(0.0, 0.0, 0.0, 0.0, 0.0, (n - 1) as f64, mats::ALU_DARK);
    k.battery(0, 0, n / 2, 2.0e7);
    for z in (10..n).step_by(20) {
        k.light(0, 1, z, &blink(CYAN, 2.4, "縁の明かり"));
    }
    for z in (4..n).step_by(24) {
        k.light(0, 1, z, &LightOpt { color: Some(RED), group: Some("alert".into()), off: true, name: Some("非常灯".into()), ..Default::default() });
    }
    anchored(&k.voxels(), 4)
}
