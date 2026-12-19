//! 宇宙の舞台（第11章〜終章）：軌道都市アマツ（場所の MOD「amatsu」）のまわりの艦隊と、乗り物・作業台（元の space.py）。
//!
//! 場所は amatsu の甲板の座標（`Deck::point(x, z, y)`：甲板の真ん中が原点、+Z が円筒の軸、+X が右、y は甲板の上の高さ）
//! と、そこからの向き（`Deck::r` の列が 右・上・前）で決める。

use std::collections::{BTreeSet, HashSet};

use serde_json::json;

use crate::core::buildkit::Vox;
use crate::core::construct::{link_key, Cell, LinkKey, DIRS};
use crate::util::v3::{self, M3, V3};
use crate::util::{Val, ValExt};

use super::sites::{dev, vx};

/// 甲板の座標 → ワールド（元の amatsu の city.Deck）
#[derive(Clone, Debug)]
pub struct Deck {
    pub c: V3,
    /// 列が 右・上・前
    pub r: M3,
    /// 甲板の上の面の真ん中
    pub top: V3,
}

impl Deck {
    /// 列 k（0 右・1 上・2 前）
    pub fn col(&self, k: usize) -> V3 {
        [self.r[0][k], self.r[1][k], self.r[2][k]]
    }
    pub fn point(&self, x: f64, z: f64, y: f64) -> V3 {
        v3::add(self.top, v3::add(v3::add(v3::scl(self.col(0), x), v3::scl(self.col(1), y)), v3::scl(self.col(2), z)))
    }
    /// 甲板に立てた向き（yaw は左回り度）
    pub fn frame(&self, yaw: f64) -> M3 {
        let a = yaw.to_radians();
        let up = self.col(1);
        let f = v3::sub(v3::scl(self.col(2), a.cos()), v3::scl(self.col(0), a.sin()));
        crate::core::scenery::cols([v3::cross(up, f), up, f])
    }
    /// アマツの MOD が渡す値 {"c": [..], "R": [[..]], "top": [..]} から
    pub fn from_val(v: &Val) -> Option<Deck> {
        let c = v.v3("c")?;
        let rv = v.get("R")?.as_array()?;
        let mut r = [[0.0; 3]; 3];
        for (i, row) in rv.iter().enumerate().take(3) {
            r[i] = crate::util::val::as_v3(row)?;
        }
        let top = v.v3("top").unwrap_or_else(|| v3::madd(c, [r[0][1], r[1][1], r[2][1]], RADIUS + 2.0));
        Some(Deck { c, r, top })
    }
}

/// アマツの円筒の半径（amatsu の city.py と同じ。top が渡されないときだけ使う）
pub const RADIUS: f64 = 40.0;

/// 迎撃艦：甲板の真ん中から軸の後ろへ
pub const FLEET_BACK: f64 = -330.0;
/// 　　　　甲板から上へ
pub const FLEET_UP: f64 = 70.0;
/// 帝国艦隊：さらに後ろ
pub const EMPIRE_BACK: f64 = -1100.0;
/// (右, 上)
pub const EMPIRE_SHIPS: [(f64, f64); 5] = [(-260.0, 60.0), (-120.0, 110.0), (0.0, 40.0), (140.0, 130.0), (280.0, 70.0)];
pub const UNION_SHIPS: [(f64, f64, f64); 4] = [(-90.0, -20.0, 40.0), (100.0, 10.0, -30.0), (-160.0, 30.0, -120.0), (180.0, -10.0, -110.0)];

/// トワのロボットが降りる所（甲板の x, z）
pub const ROBOT_START: (f64, f64) = (0.0, -55.0);
/// 第12章の始め：ツバメを立てる迎撃艦の甲板のマス（砲塔の間）
pub const ROBOT_ON_SHIP: Cell = [6, 1, 8];
/// アマツの上の甲板（amatsu の city.py と同じ）
pub const DECK_W: f64 = 64.0;
pub const DECK_L: f64 = 200.0;
/// キンギのロボット
pub const KROBOT_START: (f64, f64) = (0.0, 45.0);
/// 再加速の作業台
pub const UNIT_AT: (f64, f64) = (18.0, -10.0);

pub fn fleet_origin(d: &Deck) -> V3 {
    d.point(0.0, FLEET_BACK, FLEET_UP)
}

/// 帝国艦隊の艦の位置（ミサイルが出てくる所）
pub fn empire_points(d: &Deck) -> Vec<V3> {
    let o = fleet_origin(d);
    EMPIRE_SHIPS
        .iter()
        .enumerate()
        .map(|(k, (x, y))| {
            let p = v3::madd(o, d.col(2), EMPIRE_BACK + 40.0 * k as f64);
            v3::madd(v3::madd(p, d.col(0), *x), d.col(1), *y)
        })
        .collect()
}

// ---------------------------------------------------------------------------
// 迎撃艦（第11章）
// ---------------------------------------------------------------------------
pub const INTERCEPTOR_PC: Cell = [5, 2, 17];
/// 迎撃艦を宇宙に固定するアンカー（艦橋の床。下に地面がないので艦の中に）
pub const SHIP_ANCHORS: [Cell; 2] = [[5, 0, 20], [6, 0, 20]];

/// 前 = +Z（帝国艦隊の方）。甲板は y=0 の上
pub fn interceptor_voxels() -> Vec<Vox> {
    let mut v = vec![];
    for x in 0..12 {
        for z in 0..24 {
            let edge = x == 0 || x == 11 || z == 0 || z == 23;
            v.push(vx([x, 0, z], if edge { "hull_blue" } else { "hull_white" }, None));
        }
    }
    for x in 3..9 {
        // 艦橋
        for z in 18..23 {
            for y in 1..5 {
                let shell = x == 3 || x == 8 || z == 18 || z == 22 || y == 4;
                if !shell || [x, y, z] == INTERCEPTOR_PC {
                    continue;
                }
                let window = (y == 2 || y == 3) && ((z == 18 && (4..=7).contains(&x)) || ((x == 3 || x == 8) && (19..=21).contains(&z)));
                let mat = if window { "glass" } else if y == 1 { "hull_blue" } else { "hull_white" };
                v.push(vx([x, y, z], mat, None));
            }
        }
    }
    v.push(vx(INTERCEPTOR_PC, "steel", dev("computer", 5, Some("迎撃の制御"), Some(json!({"script": "intercept.py", "blocks": "intercept.blocks.json"})))));
    for (k, x) in [4, 5, 6, 7].iter().enumerate() {
        v.push(vx([*x, 1, 21], "steel", dev("battery", 2, Some(&format!("バッテリー{}", k + 1)), None)));
    }
    for x in [4, 7] {
        for z in [19, 21] {
            v.push(vx([x, 5, z], "glass", dev("solar_panel", 2, Some("太陽光パネル"), None)));
        }
    }
    v.push(vx([5, 5, 20], "aluminum", dev("radar", 2, Some("レーダー"), None)));
    v.push(vx([6, 5, 20], "aluminum", dev("antenna", 2, Some("アンテナ"), None)));
    for (k, (x, z)) in [(1, 4), (10, 4), (1, 13), (10, 13)].iter().enumerate() {
        v.push(vx([*x, 1, *z], "steel", dev("turret", 4, Some(&format!("砲塔{}", k + 1)), None)));
    }
    for x in [2, 9] {
        v.push(vx([x, 1, 0], "steel", dev("thruster", 5, Some("主推進機"), None))); // 後ろの推進機（飾り）
    }
    v
}

// ---------------------------------------------------------------------------
// ロボット（第12章）
// ---------------------------------------------------------------------------
pub const ROBOT_VALVES: [&str; 4] = ["バルブ 後左", "バルブ 後右", "バルブ 前左", "バルブ 前右"];
/// コックピットの扉のアクチュエーター（-X 向き。出力の先が扉の上の段）
pub const HATCH_ACT: Cell = [3, 6, 3];
pub const HATCH_OPEN: f64 = 0.0;
pub const HATCH_CLOSED: f64 = -90.0;

/// コックピットの扉（開いた形）：胴の上の段 (x,6,3) から前へ (x,6,4)・(x,6,5)
pub fn hatch_cells() -> HashSet<Cell> {
    let mut s = HashSet::new();
    for x in 0..3 {
        for z in [3, 4, 5] {
            s.insert([x, 6, z]);
        }
    }
    s
}

/// ロボットの結合：となりどうしを全部つなぎ、扉は胴とつながず、アクチュエーターの出力面でだけつなぐ
pub fn robot_links(v: &[Vox]) -> BTreeSet<LinkKey> {
    let cells: HashSet<Cell> = v.iter().map(|x| x.0).collect();
    let hatch: HashSet<Cell> = hatch_cells().intersection(&cells).copied().collect();
    let mut out = BTreeSet::new();
    for cell in &cells {
        for d in [0usize, 2, 4] {
            let nb = [cell[0] + DIRS[d][0], cell[1] + DIRS[d][1], cell[2] + DIRS[d][2]];
            if cells.contains(&nb) && (hatch.contains(cell) == hatch.contains(&nb)) {
                out.insert(link_key(*cell, nb));
            }
        }
    }
    if !hatch.is_empty() && cells.contains(&HATCH_ACT) {
        out.insert(link_key(HATCH_ACT, [HATCH_ACT[0] - 1, HATCH_ACT[1], HATCH_ACT[2]]));
    }
    out
}

/// ブロックの人型。前 = +Z、右 = +X。pilot：トワの乗る物（胴の中に操縦席と扉）。running：制御を最初から動かすか
pub fn robot_voxels(body: &str, trim: &str, pilot: bool, running: bool) -> Vec<Vox> {
    let mut v = vec![];
    let corners = [((0, 0), "後左"), ((2, 0), "後右"), ((0, 4), "前左"), ((2, 4), "前右")];
    for x in 0..3 {
        for z in 0..5 {
            if corners.iter().any(|c| c.0 == (x, z)) {
                v.push(vx([x, 0, z], "steel", dev("small_jet", 2, Some("推進機"), None)));
            } else {
                v.push(vx([x, 0, z], trim, None));
            }
        }
    }
    for ((x, z), nm) in corners {
        v.push(vx([x, 1, z], "steel", dev("valve", 2, Some(&format!("バルブ {nm}")), Some(json!({"open": 0.0})))));
    }
    let fuel = || Some(json!({"contents": {"fuel": 800.0}}));
    v.extend([vx([1, 1, 0], "steel", dev("pipe", 2, None, None)), vx([1, 1, 4], "steel", dev("pipe", 2, None, None)),
              vx([1, 1, 1], "steel", dev("tank", 2, Some("燃料タンク"), fuel())),
              vx([1, 1, 3], "steel", dev("tank", 2, Some("燃料タンク"), fuel())), vx([1, 1, 2], body, None)]);
    for x in [0, 2] {
        // 脚
        for z in [1, 2, 3] {
            v.push(vx([x, 1, z], body, None));
        }
        for y in [2, 3] {
            v.push(vx([x, y, 2], trim, None));
        }
    }
    v.push(vx([1, 3, 2], body, None));
    for x in 0..3 {
        // 胴（中に操縦席）
        for y in 4..7 {
            for z in 1..4 {
                if [x, y, z] == [1, 4, 2] || (pilot && z == 3) {
                    continue;
                }
                let mut mat = body;
                if [x, y, z] == [1, 5, 3] {
                    mat = "glass";
                } else if [x, y, z] == [1, 5, 1] {
                    v.push(vx([x, y, z], "steel", dev("battery", 2, Some("バッテリー"), None)));
                    continue;
                } else if [x, y, z] == [1, 6, 1] {
                    v.push(vx([x, y, z], "steel", dev("computer", 5, Some("ロボットの制御"),
                        Some(json!({"script": "robot.py", "blocks": "robot.blocks.json", "running": running})))));
                    continue;
                } else if y == 4 {
                    mat = trim;
                }
                v.push(vx([x, y, z], mat, None));
            }
        }
    }
    if pilot {
        v.push(vx([1, 4, 2], "steel", dev("seat", 4, Some("ロボットの操縦席"), None)));
        for x in 0..3 {
            v.push(vx([x, 6, 3], body, None));
            v.push(vx([x, 6, 4], if x == 1 { "glass" } else { body }, None));
            v.push(vx([x, 6, 5], trim, None));
        }
        v.push(vx([3, 6, 2], body, None)); // 扉のアクチュエーターの台
        v.push(vx(HATCH_ACT, "steel", dev("actuator", 1, Some("コックピット"),
            Some(json!({"rot_speed": 120.0, "preset": {"action": "rotate", "amount": HATCH_CLOSED, "speed": 120.0}})))));
    } else {
        v.push(vx([1, 4, 2], body, None));
    }
    v.push(vx([1, 7, 2], "glass", None));
    v.push(vx([1, 7, 3], if pilot { "hull_red" } else { "hull_orange" }, None)); // 頭と目
    // 腕：肩のアクチュエーター（出力は外向き）→ 3 ブロック下へ
    for (side, x0, d) in [("左", -1, 1), ("右", 3, 0)] {
        v.push(vx([x0, 5, 2], "steel", dev("actuator", d, Some(&format!("{side}腕")), Some(json!({"rot_speed": 90.0})))));
        let xo = if side == "左" { x0 - 1 } else { x0 + 1 };
        for y in [5, 4, 3] {
            v.push(vx([xo, y, 2], if y != 3 { body } else { trim }, None));
        }
    }
    v
}

/// キンギのロボット（黒と赤。肩にミサイル発射機）。シナリオが動かす
pub fn krobot_voxels() -> Vec<Vox> {
    let mut v: Vec<Vox> = robot_voxels("steel", "hull_red", false, false)
        .into_iter()
        .filter(|x| x.2.as_ref().map_or(true, |d| d.s("def", "") != "computer"))
        .collect();
    for x in [-1, 3] {
        for z in [1, 2] {
            v.push(vx([x, 7, z], "steel", dev("missile_launcher", 2, Some("ミサイル発射機"), None)));
        }
    }
    v
}

// ---------------------------------------------------------------------------
// 再加速の作業台（終章）
// ---------------------------------------------------------------------------
pub const UNIT_SLOTS: [Cell; 4] = [[1, 2, 1], [6, 2, 1], [1, 2, 6], [6, 2, 6]];
/// 最初はばらばら（そろえるのが課題）
pub const UNIT_VALVE_OPEN: [f64; 4] = [0.9, 0.35, 0.7, 0.5];
pub const UNIT_PC: Cell = [3, 1, 0];
pub const UNIT_SIGN: Cell = [5, 1, 0];

/// 作業台の管制室（甲板の x, z）。キンギとドナチはこの中
pub const BOOTH_AT: (f64, f64) = (9.0, -3.0);
pub const BOOTH_KINGI: Cell = [2, 1, 2];
pub const BOOTH_DONACHI: Cell = [5, 1, 3];

/// ガラス張りの管制室（中 6×4×4 ブロック）
pub fn booth_voxels() -> Vec<Vox> {
    let mut v = vec![];
    for x in 0..8 {
        for z in 0..6 {
            v.push(vx([x, 0, z], "hull_white", None));
            v.push(vx([x, 5, z], if (2..=5).contains(&x) && (2..=3).contains(&z) { "glass" } else { "hull_white" }, None));
            if x == 0 || x == 7 || z == 0 || z == 5 {
                for y in 1..5 {
                    let corner = (x == 0 || x == 7) && (z == 0 || z == 5);
                    let mat = if y == 1 || corner { "hull_blue" } else if y == 2 || y == 3 { "glass" } else { "hull_white" };
                    v.push(vx([x, y, z], mat, None));
                }
            }
        }
    }
    v.push(vx([6, 1, 4], "steel", dev("battery", 2, Some("バッテリー"), None)));
    v
}

pub fn unit_voxels() -> Vec<Vox> {
    let mut v = vec![];
    for x in 0..8 {
        for z in 0..8 {
            v.push(vx([x, 0, z], if (x + z) % 2 == 1 { "steel" } else { "hull_white" }, None));
        }
    }
    let names = ["左後", "右後", "左前", "右前"];
    for (k, [x, _, z]) in UNIT_SLOTS.iter().enumerate() {
        v.push(vx([*x, 1, *z], "steel", dev("valve", 2, Some(&format!("バルブ {}", names[k])), Some(json!({"open": UNIT_VALVE_OPEN[k]})))));
        let tx = if *x < 4 { x + 1 } else { x - 1 };
        v.push(vx([tx, 1, *z], "steel", dev("tank", 2, Some(&format!("燃料タンク {}", names[k])), Some(json!({"contents": {"fuel": 800.0}})))));
    }
    v.push(vx(UNIT_PC, "steel", dev("computer", 5, Some("再加速の航法"), Some(json!({"script": "reaccel.py", "blocks": "reaccel.blocks.json"})))));
    v.push(vx([4, 1, 0], "steel", dev("battery", 2, Some("バッテリー"), None)));
    v.push(vx([4, 1, 1], "steel", dev("battery", 2, Some("バッテリー"), None)));
    v.push(vx(UNIT_SIGN, "steel", dev("computer", 5, Some("看板"), None)));
    v.push(vx([3, 1, 3], "aluminum", dev("antenna", 2, Some("アンテナ"), None)));
    v
}
