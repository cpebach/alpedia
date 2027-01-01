//! ストーリー vol.2 の舞台：月の地図と景色の箱、構築物（ボクセル）の形と置き場所、ガイアの高軌道の建造中のアマツ。
//!
//! - 月の座標 (x, z) [m]：廃港の着陸場が原点。+Z が「月の北」（ワールドの +Y の方）、+X が東。
//!   vol.1 のルナ・ポートとは別の場所（MOD「lunaport」は使わない）。
//! - 人がさわる艦・がれきは 1 m のブロック、建物と機械は 0.5 m のブロック。
//! - 外してよい留め具・がれきだけが赤い（`*_CLAMPS`・`HATCH`）。同じ艦のほかの所に赤は使わない。

use std::f64::consts::PI;

use serde_json::json;

use crate::core::buildkit::{anchored, anchored_inside, Kit, LightOpt, Vox};
use crate::core::construct::Cell;
use crate::core::paint::mats;
use crate::core::planet::Planet;
use crate::core::scenery::{cols, unit, BoxOpt, Map, Scenery, CYAN, DARK, GREEN, METAL, MOON_G, OFF, REDL, WARM};
use crate::mods::amatsu::city;
use crate::mods::story::sites::{dev, vx};
use crate::util::rng::Rng;
use crate::util::v3::{self, M3, V3};

/// 廃港の向き：ガイアの真下の点から、月の北へこの角度（ガイアが南の空に見える）
const TILT: f64 = 40.0;

/// 月の地図（基準の時刻の中心で向きを決める。公転しても場所が変わらない）
pub fn luna_map(luna: &Planet, index: usize, terra_center0: V3) -> Map {
    let u0 = unit(v3::sub(terra_center0, luna.center0));
    let n = unit(v3::madd([0.0, 1.0, 0.0], u0, -u0[1]));
    let a = TILT.to_radians();
    Map::new(luna, index, v3::add(v3::scl(u0, a.cos()), v3::scl(n, a.sin())), [0.0, 1.0, 0.0], vec![])
}

// ---------------------------------------------------------------------------
// 場所（地図の x, z）
// ---------------------------------------------------------------------------
pub const ICE: (f64, f64) = (-74.0, 84.0);
pub const ICE_R: f64 = 9.0;
pub const PLAZA: (f64, f64) = (0.0, 132.0);
pub const PODIUM: (f64, f64) = (0.0, 142.0);
pub const WRECK: (f64, f64) = (168.0, 96.0);

/// 構築物の置き場所（地図の x, z, 向き（度）, 地面からの高さ）
pub fn place(role: &str) -> (f64, f64, f64, f64) {
    match role {
        "shuttle" => (-9.0, 2.0, 30.0, 0.05),
        "radio" => (7.0, 9.0, 180.0, 0.05),
        "shed" => (18.0, 6.0, 0.0, 0.05),
        "scrap" => (4.0, 62.0, 90.0, 0.05),
        "bike" => (20.0, 82.0, -90.0, 0.05),
        "power" => (-62.0, 54.0, 0.0, 0.05),
        "wreck" => (WRECK.0, WRECK.1, 90.0, 0.05),
        "flagship" => (58.0, 26.0, 0.0, 0.05),
        "battery" => (26.0, 128.0, 0.0, 0.05),
        "rebel" => (-62.0, 146.0, 0.0, 0.05),
        _ => (0.0, 0.0, 0.0, 0.05),
    }
}

/// 章の始めに立つ所（月の地図の x, z）と、向く先
pub fn spot(cid: &str) -> ((f64, f64), (f64, f64)) {
    match cid {
        "wake" => ((-3.0, -7.0), (0.0, 10.0)),
        "scrap" => ((-1.0, 42.0), (0.0, 62.0)),
        "water" => ((-46.0, 46.0), (-58.0, 51.0)),
        "rescue" => ((14.0, 74.0), (18.5, 81.0)),
        "council" => ((0.0, 116.0), (0.0, 140.0)),
        "fleet" => ((46.0, 22.0), (54.0, 31.0)),
        "revolt" => ((20.0, 120.0), (24.5, 126.0)),
        "breaker" => ((-48.0, 138.0), (-56.0, 148.0)),
        "parting" => ((7.0, -4.0), (16.0, 4.0)),
        _ => ((0.0, 118.0), (0.0, 142.0)),
    }
}

/// 人物の立ち位置（月。key, x, z, 向く先, ポーズ）
pub type Stand = (&'static str, f64, f64, (f64, f64), Option<&'static str>);

pub fn stands(cid: &str) -> Vec<Stand> {
    match cid {
        "wake" => vec![("omiku", -1.5, 0.5, (-3.0, -7.0), None)],
        "scrap" => vec![("kingi", -4.0, 54.0, (-1.0, 42.0), Some("smoke"))],
        "water" => vec![("nekosa", -54.0, 50.0, (-46.0, 46.0), Some("think")), ("kingi", -46.0, 54.0, (-54.0, 50.0), Some("smoke"))],
        "rescue" => vec![("kingi", 16.0, 79.0, (14.0, 74.0), Some("point"))],
        "council" => vec![("nekosa", 4.0, 122.0, (0.0, 116.0), None), ("kingi", -8.0, 122.0, (0.0, 132.0), Some("smoke")),
                          ("sirotsu", 9.0, 126.0, (0.0, 120.0), Some("crossed"))],
        "fleet" => vec![("kingi", 48.0, 30.0, (48.0, 24.0), Some("smoke")), ("sirotsu", 50.0, 34.0, (48.0, 24.0), Some("cheer")),
                        ("nekosa", 50.0, 20.0, (48.0, 24.0), Some("think"))],
        "revolt" => vec![("sirotsu", 23.0, 123.0, (20.0, 120.0), Some("point")), ("nekosa", 30.0, 122.0, (20.0, 120.0), Some("think"))],
        "breaker" => vec![("kingi", -50.0, 142.0, (-48.0, 138.0), Some("smoke")), ("sirotsu", -46.0, 144.0, (-62.0, 150.0), Some("think"))],
        "parting" => vec![("omiku", -1.5, 0.5, (7.0, -4.0), None)],
        "founding" => vec![("kingi", -6.0, 124.0, (0.0, 118.0), Some("smoke")), ("nekosa", 0.0, 126.0, (0.0, 118.0), None),
                           ("sirotsu", 6.0, 124.0, (0.0, 118.0), Some("salute"))],
        _ => vec![],
    }
}

// ---------------------------------------------------------------------------
// 景色の箱（月）
// ---------------------------------------------------------------------------
fn c(color: V3) -> BoxOpt {
    BoxOpt { color: Some(color), ..Default::default() }
}
fn glow(g: V3, tag: Option<&str>) -> BoxOpt {
    BoxOpt { color: Some(OFF), glow: Some(g), collide: false, tag: tag.map(String::from), ..Default::default() }
}

/// 触れる端末：台と、光る画面（どちらを見ても tag）。目印の点も置く
fn terminal(s: &mut Scenery, tag: &str, x: f64, z: f64, yaw: f64, g: V3) -> Result<(), String> {
    s.add_box(x, z, 0.9, 1.0, 0.6, &BoxOpt { color: Some(DARK), yaw, tag: Some(tag.into()), ..Default::default() })?;
    s.add_box(x, z, 0.8, 0.6, 0.12, &BoxOpt { y0: 1.02, yaw, pitch: -12.0, ..glow(g, Some(tag)) })?;
    s.point(tag, x, z, 1.1)?;
    Ok(())
}

/// 月の景色
pub fn build_luna(m: &Map) -> Result<Scenery, String> {
    let mut s = Scenery::new("story2", Some(m.clone()));
    let mut rng = Rng::new(202);
    // 廃港：ひび割れた着陸場（低い板）と、消えかけた線
    for i in -2i64..3 {
        for j in -2i64..3 {
            if (i * 3 + j).rem_euclid(7) == 4 {
                continue; // はがれた所
            }
            s.add_box(i as f64 * 3.0, j as f64 * 3.0 - 4.0, 2.9, 0.12, 2.9, &c([0.34, 0.35, 0.38]))?;
        }
    }
    s.add_box(0.0, -11.2, 12.0, 0.16, 0.25, &glow([0.5, 0.42, 0.12], None))?;
    // 保管庫の記録の端末
    for (k, x) in [15.5, 18.0, 20.5].iter().enumerate() {
        terminal(&mut s, &format!("record{}", k + 1), *x, 8.2, 180.0, [0.45, 0.6, 1.0])?;
    }
    // 氷の採掘場：青白い岩（掘るのは真ん中の地面）
    for k in 0..12 {
        let a = 2.0 * PI * k as f64 / 12.0 + rng.uniform(-0.15, 0.15);
        let sz = rng.uniform(0.9, 2.2);
        let o = BoxOpt { yaw: rng.uniform(0.0, 90.0), pitch: rng.uniform(-16.0, 16.0), ..c([0.66, 0.82, 0.92]) };
        s.add_box(ICE.0 + a.cos() * ICE_R, ICE.1 + a.sin() * ICE_R, sz, sz * 1.3, sz, &o)?;
    }
    s.point("ice", ICE.0, ICE.1, 0.6)?;
    // 溶解炉
    s.add_box(-60.0, 72.0, 2.6, 2.2, 2.6, &BoxOpt { color: Some([0.55, 0.3, 0.2]), tag: Some("melter".into()), ..Default::default() })?;
    s.add_box(-60.0, 70.66, 1.4, 0.8, 0.1, &BoxOpt { y0: 0.6, group: Some("city".into()), ..glow([1.0, 0.5, 0.15], Some("melter")) })?;
    s.add_box(-60.0, 72.0, 0.7, 2.4, 0.7, &BoxOpt { y0: 2.1, ..c(METAL) })?;
    s.point("melter", -60.0, 70.4, 1.1)?;
    // 議場：欠けた柱の輪・代表の端末・誰も座らない椅子 3 つ・演壇
    for k in 0..14 {
        let a = 2.0 * PI * k as f64 / 14.0;
        let (x, z) = (PLAZA.0 + a.sin() * 20.0, PLAZA.1 + 4.0 + a.cos() * 20.0);
        if (z < 120.0 && x.abs() < 9.0) || k == 4 {
            continue; // 入口と、砲台の方
        }
        let h = [7.0, 7.0, 3.2, 7.0, 5.0][k % 5];
        s.add_box(x, z, 1.2, h, 1.2, &c([0.60, 0.60, 0.64]))?;
        if h > 6.0 {
            s.add_box(x, z, 1.7, 0.4, 1.7, &BoxOpt { y0: h, ..c([0.66, 0.66, 0.70]) })?;
        }
    }
    for (tag, x, z, yaw, g) in [("rain", -6.5, 131.0, 150.0, [0.35, 0.6, 1.0]), ("storm", 0.0, 133.5, 180.0, REDL), ("sunny", 6.5, 131.0, 210.0, WARM)] {
        terminal(&mut s, tag, x, z, yaw, g)?;
        s.add_box(x, z + 1.6, 0.8, 0.5, 0.8, &c([0.35, 0.2, 0.2]))?;
        s.add_box(x, z + 2.0, 0.8, 1.3, 0.15, &c([0.35, 0.2, 0.2]))?;
    }
    s.add_box(PODIUM.0, PODIUM.1 + 1.5, 8.0, 0.35, 5.0, &c([0.16, 0.16, 0.19]))?;
    s.add_box(PODIUM.0, PODIUM.1, 1.4, 1.1, 0.7, &BoxOpt { y0: 0.3, tag: Some("podium".into()), ..c([0.12, 0.12, 0.14]) })?;
    s.add_box(PODIUM.0, PODIUM.1 - 0.37, 0.7, 0.5, 0.05, &BoxOpt { y0: 0.75, ..glow([0.9, 0.12, 0.1], Some("podium")) })?;
    s.point("podium", PODIUM.0, PODIUM.1, 1.2)?;
    // 反乱旗艦の前：艦長と話す艦外電話
    let (rx, rz, ..) = place("rebel");
    terminal(&mut s, "captain", rx + 6.0, rz + 20.0, 180.0, [1.0, 0.55, 0.2])?;
    // まわりの岩と、遠くの廃墟の都（負けて消えた都市）
    for _ in 0..46 {
        let (x, z) = (rng.uniform(-150.0, 210.0), rng.uniform(-60.0, 230.0));
        if in_use(x, z) {
            continue;
        }
        let sz = rng.uniform(0.8, 3.4);
        let (yaw, pitch) = (rng.uniform(0.0, 90.0), rng.uniform(-14.0, 14.0));
        s.add_box(x, z, sz, sz * 0.7, sz * 1.2, &BoxOpt { yaw, pitch, ..c(MOON_G) })?;
    }
    for k in 0..26 {
        let a = PI * (0.15 + 0.7 * k as f64 / 25.0);
        let r = rng.uniform(290.0, 350.0);
        let (w, h) = (rng.uniform(6.0, 14.0), rng.uniform(8.0, 46.0));
        let (x, z) = (a.cos() * r, 80.0 + a.sin() * r);
        s.add_box(x, z, w, h, w, &BoxOpt { yaw: rng.uniform(0.0, 45.0), roll: rng.uniform(-5.0, 5.0), ..c([0.24, 0.24, 0.28]) })?;
        if k % 5 == 0 {
            // 明かりの残っている窓
            s.add_box(x, z - w * 0.5 - 0.2, 1.4, 1.0, 0.2, &BoxOpt { y0: h * 0.6, ground: true, ..glow(WARM, None) })?;
        }
    }
    s.finish();
    Ok(s)
}

/// 人や物を置く所の近くか（岩を置かない）
fn in_use(x: f64, z: f64) -> bool {
    let near = |px: f64, pz: f64, r: f64| (x - px).hypot(z - pz) < r;
    near(4.0, 0.0, 30.0) || near(4.0, 62.0, 34.0) || near(-60.0, 62.0, 36.0) || near(PLAZA.0, PLAZA.1, 40.0) || near(58.0, 38.0, 32.0)
        || near(-62.0, 156.0, 34.0) || near(WRECK.0, WRECK.1, 20.0)
        || (x > 10.0 && x < WRECK.0 && (z - 88.0).abs() < 14.0) // 運搬車の道
}

// ---------------------------------------------------------------------------
// 構築物
// ---------------------------------------------------------------------------
fn lamp(color: V3, group: Option<&str>) -> LightOpt {
    LightOpt { color: Some(color), group: group.map(String::from), ..Default::default() }
}
const BAT: f64 = 1.0e9;

/// オミクの着陸船（白と紺。飾り）
pub fn shuttle() -> Vec<Vox> {
    let mut k = Kit::new();
    k.fill(0.0, 2.0, 0.0, 6.0, 5.0, 13.0, mats::ALU_WHITE);
    k.fill(1.0, 6.0, 1.0, 5.0, 6.0, 10.0, mats::ALU_WHITE);
    k.fill(1.0, 2.0, 14.0, 5.0, 4.0, 15.0, mats::ALU_WHITE);
    k.fill(1.0, 5.0, 12.0, 5.0, 5.0, 14.0, "glass");
    k.paint(mats::ALU_NAVY, 0.0, 3.0, 0.0, 6.0, 3.0, 13.0, None);
    k.fill(-3.0, 3.0, 1.0, -1.0, 3.0, 5.0, mats::ALU_NAVY);
    k.fill(7.0, 3.0, 1.0, 9.0, 3.0, 5.0, mats::ALU_NAVY);
    for (x, z) in [(1, 2), (5, 2), (1, 11), (5, 11)] {
        k.fill(x as f64, 0.0, z as f64, x as f64, 1.0, z as f64, "steel");
    }
    for x in [1, 3, 5] {
        k.put(x, 3, -1, "steel", dev("fusion_thruster", 5, Some("着陸船の推進機"), None));
    }
    k.battery(3, 2, 6, BAT);
    k.light(3, 1, 6, &lamp([0.7, 0.85, 1.0], None));
    k.voxels()
}

/// 廃港の通信機：塔とアンテナ、足もとにコンピューター
pub fn radio() -> Vec<Vox> {
    let mut k = Kit::new();
    k.fill(0.0, 0.0, 0.0, 4.0, 0.0, 4.0, "concrete");
    for y in 1..16 {
        for (x, z) in [(1, 1), (3, 1), (1, 3), (3, 3)] {
            if y < 12 {
                k.put(x, y, z, "steel", None);
            }
        }
        if y % 4 == 0 && y < 13 {
            k.fill(1.0, y as f64, 1.0, 3.0, y as f64, 3.0, "steel");
        }
        if y >= 12 {
            k.put(2, y, 2, "steel", None);
        }
    }
    k.fill(0.0, 13.0, 2.0, 4.0, 13.0, 2.0, mats::ALU_WHITE);
    k.put(2, 16, 2, "aluminum", dev("antenna", 2, Some("アンテナ"), None));
    k.battery(2, 1, 2, BAT);
    k.put(2, 2, 2, "steel", None);
    k.put(2, 1, 4, "steel", None);
    k.put(2, 2, 4, "steel", dev("computer", 4, Some("廃港の通信機"), Some(json!({"script": "radio2.py", "display": {
        "text": "廃港の通信機\n（E で起動）", "face": 4, "width": 1.6, "color": [0.7, 0.9, 1.0], "background": [0.03, 0.05, 0.1, 0.92]}}))));
    anchored(&k.voxels(), 2)
}

pub const RADIO_SCRIPT: &str = r#""""廃港の通信機：起動すると、月の三つの都の電波を順番に拾って映す。"""

VOICES = ["雨の都  水を返せ", "嵐の都  先に撃ったのはそちらだ", "晴れの都  両方に弾を売ります"]


def tick(api):
    k = int(api.time / 2.0) % len(VOICES)
    api.display("受信中 ● 3 局\n" + VOICES[k], width=1.9, color=(0.7, 0.95, 1.0), background=(0.03, 0.05, 0.1))
"#;

/// 保管庫：床の無い、柱と屋根と奥の壁だけの倉庫（中に荷箱）
pub fn shed() -> Vec<Vox> {
    let mut k = Kit::new();
    for x in [0.0, 9.0, 18.0] {
        for z in [0.0, 12.0] {
            k.fill(x, 0.0, z, x, 7.0, z, "steel");
        }
    }
    k.fill(0.0, 0.0, 12.0, 18.0, 7.0, 12.0, mats::ALU_DARK);
    k.fill(-1.0, 8.0, -1.0, 19.0, 8.0, 13.0, mats::ALU_DARK);
    k.paint(mats::ALU_NAVY, -1.0, 8.0, -1.0, 19.0, 8.0, -1.0, None);
    for x in [3, 9, 15] {
        k.light(x, 7, 6, &lamp([0.6, 0.75, 1.0], None));
    }
    k.battery(9, 7, 7, BAT);
    anchored(&k.voxels(), 3)
}

// --- 第1章：解体場の廃船（1 m） ----------------------------------------------
/// 赤い留め具（胴の前と後ろをつなぐ）
pub const SCRAP_CLAMPS: [Cell; 6] = [[-2, 1, 9], [-2, 2, 9], [-2, 3, 9], [2, 1, 9], [2, 2, 9], [2, 3, 9]];

/// 前（+Z 側）は人が暮らしていた区画（アンカーで固定）、後ろは機関部。つながりは赤い留め具だけ
pub fn scrap() -> Vec<Vox> {
    let mut k = Kit::new();
    k.shell(-2.0, 0.0, 10.0, 2.0, 4.0, 19.0, mats::ALU_WHITE, crate::core::buildkit::Side::Wall, crate::core::buildkit::Side::Wall);
    k.windows(-2.0, 2.0, 12.0, -2.0, 2.0, 17.0, None);
    k.windows(2.0, 2.0, 12.0, 2.0, 2.0, 17.0, None);
    k.fill(-1.0, 1.0, 20.0, 1.0, 3.0, 21.0, mats::ALU_WHITE);
    k.fill(0.0, 2.0, 22.0, 0.0, 2.0, 22.0, "glass");
    k.shell(-2.0, 0.0, 1.0, 2.0, 4.0, 8.0, "steel", crate::core::buildkit::Side::Wall, crate::core::buildkit::Side::Wall);
    k.fill(-3.0, 1.0, 2.0, -3.0, 1.0, 6.0, mats::ALU_DARK);
    k.fill(3.0, 1.0, 2.0, 3.0, 1.0, 6.0, mats::ALU_DARK);
    for x in [-1, 1] {
        for y in [1, 3] {
            k.put(x, y, 0, "steel", dev("fusion_thruster", 5, Some("止まった推進機"), None));
        }
    }
    let inside: Vec<Cell> = (-1..2).flat_map(|x| [11, 14, 17].map(|z| [x, 0, z])).collect();
    with_clamps(anchored_inside(&k.voxels(), &inside), &SCRAP_CLAMPS)
}

fn with_clamps(mut v: Vec<Vox>, cells: &[Cell]) -> Vec<Vox> {
    v.extend(cells.iter().map(|x| vx(*x, mats::ALU_RED, None)));
    v
}

// --- 第2章：静かの都 ---------------------------------------------------------
/// 発電所：vol.1 の観測基地と同じ組み方（背中合わせの推進機）。月には空気が無いので核融合推進機
pub fn power() -> Vec<Vox> {
    let mut v = crate::mods::story::sites::power_voxels();
    for x in v.iter_mut() {
        let Some(d) = x.2.as_mut() else { continue };
        match d["def"].as_str() {
            Some("jet") => d["def"] = json!("fusion_thruster"),
            Some("battery") => d["name"] = json!("都のバッテリー"),
            Some("computer") => d["state"]["script"] = json!("power2.py"),
            _ => {}
        }
    }
    anchored(&v, 2)
}

/// 都の家（明かりは「city」：発電所が動くと点く）
pub fn dome(r: i64, seed: i64) -> Vec<Vox> {
    let mut k = Kit::new();
    k.cylinder(0.0, 0.0, 0.0, r as f64, 3, if seed % 2 == 0 { mats::ALU_CREAM } else { mats::ALU_WHITE }, true);
    k.dome(0.0, 3.0, 0.0, r as f64, if seed % 3 == 0 { "glass" } else { mats::ALU_TEAL }, 1.0);
    k.clear(-1.0, 0.0, -r as f64 - 1.0, 1.0, 3.0, -r as f64 + 2.0);
    for (x, z) in [(0, r - 2), (r - 2, 0), (2 - r, 0)] {
        k.light(x, 2, z, &lamp(WARM, Some("city")));
        k.put(x, 1, z, "steel", None);
        k.put(x, 0, z, "steel", None);
    }
    k.battery(0, 0, r - 2, BAT);
    anchored(&k.voxels(), 2)
}

// --- 第3章：墜落した艦（1 m） -------------------------------------------------
/// 扉（2×2）をふさぐ赤いがれき
pub const HATCH: [Cell; 4] = [[0, 1, 0], [1, 1, 0], [0, 2, 0], [1, 2, 0]];
/// シロツのいるマス
pub const WRECK_INSIDE: Cell = [0, 1, 3];

/// 扉は -Z の面
pub fn wreck() -> Vec<Vox> {
    use crate::core::buildkit::Side;
    let mut k = Kit::new();
    k.shell(-3.0, 0.0, 0.0, 4.0, 4.0, 7.0, mats::ALU_BLUE, Side::Mat("steel".into()), Side::Wall);
    k.windows(-3.0, 2.0, 2.0, -3.0, 2.0, 5.0, None);
    k.windows(4.0, 2.0, 2.0, 4.0, 2.0, 5.0, None);
    k.fill(-2.0, 0.0, 8.0, 3.0, 3.0, 12.0, mats::ALU_DARK); // 折れた機関部
    k.fill(-1.0, 1.0, 13.0, 1.0, 2.0, 14.0, "steel");
    k.fill(5.0, 1.0, 2.0, 7.0, 1.0, 5.0, mats::ALU_NAVY); // 残った翼
    k.light(0, 3, 5, &lamp([1.0, 0.45, 0.3], None));
    k.battery(3, 1, 6, BAT);
    for h in HATCH {
        k.v.remove(&h);
    }
    let inside: Vec<Cell> = [-2, 0, 2].iter().flat_map(|x| [1, 4, 6].map(|z| [*x, 0, z])).collect();
    with_clamps(anchored_inside(&k.voxels(), &inside), &HATCH)
}

// --- 第5章：旗艦（1 m） --------------------------------------------------------
/// 胴の穴（右舷と左舷。地面から手が届く高さ）
pub const FLAG_HOLES: [Cell; 6] = [[-4, 2, 6], [-4, 2, 7], [-4, 3, 16], [-4, 2, 17], [-4, 3, 7], [-4, 2, 16]];
/// 推進モジュールを付ける所（艦尾）
pub const FLAG_MODULES: [Cell; 4] = [[-2, 2, -1], [2, 2, -1], [-2, 4, -1], [2, 4, -1]];
pub const FLAG_PC: Cell = [-5, 2, 11];

/// 旗艦（黒。前 = +Z）。whole：穴と推進モジュールを埋めた形
pub fn flagship(whole: bool) -> Vec<Vox> {
    use crate::core::buildkit::Side;
    let mut k = Kit::new();
    let blk = mats::ALU_BLACK;
    k.shell(-4.0, 1.0, 0.0, 4.0, 5.0, 22.0, blk, Side::Wall, Side::Wall);
    for (i, z) in (23..29).enumerate() {
        // とがった艦首
        let w = 3.0 - (i / 2) as f64;
        k.fill(-w, 2.0, z as f64, w, 4.0, z as f64, blk);
    }
    k.fill(-2.0, 6.0, 6.0, 2.0, 7.0, 13.0, blk); // 司令塔
    k.fill(-2.0, 7.0, 13.0, 2.0, 7.0, 13.0, "glass");
    k.fill(0.0, 8.0, 5.0, 0.0, 10.0, 7.0, blk); // 尾びれ
    k.paint(mats::ALU_GOLD, -4.0, 5.0, 0.0, 4.0, 5.0, 0.0, None);
    for z in [4.0, 12.0, 20.0] {
        for x in [-3.0, 3.0] {
            k.fill(x, 0.0, z, x, 0.0, z + 1.0, "steel"); // 台
        }
    }
    // つぎはぎ：消えた都市の艦の外板
    for (m, z) in [(mats::ALU_BLUE, 3.0), (mats::ALU_TEAL, 9.0), (mats::ALU_CREAM, 19.0)] {
        k.paint(m, -4.0, 3.0, z, -4.0, 4.0, z + 1.0, None);
        k.paint(m, 4.0, 2.0, z, 4.0, 3.0, z + 1.0, None);
    }
    for z in [2, 21] {
        k.light(0, 6, z, &lamp(REDL, None));
    }
    k.battery(0, 2, 12, BAT);
    for x in [-4, 4] {
        for z in [1, 21] {
            k.light(x, 6, z, &lamp([1.0, 0.75, 0.4], None));
        }
    }
    let [px, py, pz] = FLAG_PC;
    k.put(px, 1, pz, "steel", None);
    k.put(px, py, pz, "steel", dev("computer", 1, Some("旗艦の航法"), Some(json!({"script": "flag2.py", "display": {
        "text": "旗艦の航法\n（E で起動）", "face": 1, "width": 1.8, "color": [1.0, 0.5, 0.4], "background": [0.08, 0.02, 0.02, 0.92]}}))));
    for h in FLAG_HOLES {
        if whole {
            k.put(h[0], h[1], h[2], blk, None);
        } else {
            k.v.remove(&h);
        }
    }
    if whole {
        for h in FLAG_MODULES {
            k.put(h[0], h[1], h[2], "steel", dev("rocket_module", 5, Some("推進モジュール"), None));
        }
    }
    let inside: Vec<Cell> = [-3, 0, 3].iter().flat_map(|x| [2, 8, 14, 20].map(|z| [*x, 1, z])).collect();
    anchored_inside(&k.voxels(), &inside)
}

pub const FLAG_SCRIPT: &str = r#""""旗艦の航法：起動すると、艦の状態を映す。"""


def tick(api):
    n = sum(1 for d in api.devices("rocket_module"))
    api.display(f"黒鉄艦隊 旗艦\n推進モジュール {n}/4\n全艦 応答あり", width=1.9, color=(1.0, 0.55, 0.45), background=(0.08, 0.02, 0.02))
"#;

// --- 第6章：砲台 --------------------------------------------------------------
pub const BATTERY_PC: Cell = [6, 2, 1];

pub fn battery() -> Vec<Vox> {
    let mut k = Kit::new();
    k.fill(0.0, 0.0, 0.0, 12.0, 0.0, 12.0, "concrete");
    k.fill(4.0, 1.0, 5.0, 8.0, 2.0, 8.0, mats::ALU_DARK);
    let [x, y, z] = BATTERY_PC;
    k.put(x, 1, z, "steel", None);
    k.put(x, y, z, "steel", dev("computer", 5, Some("迎撃の制御"), Some(json!({"script": "intercept.py", "blocks": "intercept.blocks.json"}))));
    for (i, (x, z)) in [(1, 3), (11, 3), (1, 11), (11, 11)].iter().enumerate() {
        k.put(*x, 1, *z, "steel", None);
        k.put(*x, 2, *z, "steel", dev("turret", 2, Some(&format!("砲塔{}", i + 1)), None));
    }
    for (i, x) in [4, 5, 7, 8].iter().enumerate() {
        k.put(*x, 3, 6, "steel", dev("battery", 2, Some(&format!("バッテリー{}", i + 1)), Some(json!({"charge": BAT}))));
    }
    k.put(6, 3, 7, "aluminum", dev("radar", 2, Some("レーダー"), None));
    k.put(6, 3, 5, "aluminum", dev("antenna", 2, Some("アンテナ"), None));
    anchored(&k.voxels(), 2)
}

// --- 第7章：反乱旗艦（1 m） -----------------------------------------------------
/// 赤い留め具：機関部と砲塔の間（z=7）・砲塔と艦橋の間（z=15）
pub const REBEL_CLAMPS: [Cell; 8] = [[-3, 1, 7], [3, 1, 7], [-3, 3, 7], [3, 3, 7], [-3, 1, 15], [3, 1, 15], [-3, 3, 15], [3, 3, 15]];

/// 前 = +Z（艦橋。アンカーで固定）。クリーム色と紺、オレンジの帯（赤は留め具だけ）
pub fn rebel() -> Vec<Vox> {
    use crate::core::buildkit::Side;
    let mut k = Kit::new();
    let body = mats::ALU_NAVY;
    for (z0, z1) in [(0.0, 6.0), (8.0, 14.0), (16.0, 24.0)] {
        k.shell(-3.0, 0.0, z0, 3.0, 4.0, z1, body, Side::Wall, Side::Wall);
        k.paint(mats::ALU_CREAM, -3.0, 4.0, z0, 3.0, 4.0, z1, None);
        k.paint(mats::ALU_ORANGE, -3.0, 2.0, z0 + 2.0, -3.0, 2.0, z1 - 2.0, None);
        k.paint(mats::ALU_ORANGE, 3.0, 2.0, z0 + 2.0, 3.0, 2.0, z1 - 2.0, None);
    }
    for x in [-2, 0, 2] {
        k.put(x, 2, -1, "steel", dev("fusion_thruster", 5, Some("反乱艦の推進機"), None));
    }
    for z in [9.0, 12.0] {
        k.fill(-1.0, 5.0, z, 1.0, 5.0, z + 1.0, mats::ALU_DARK); // 砲塔（飾り）
        k.fill(0.0, 5.0, z + 2.0, 0.0, 5.0, z + 2.0, "steel");
    }
    k.fill(-2.0, 2.0, 25.0, 2.0, 3.0, 25.0, "glass"); // 艦橋の窓
    k.fill(-2.0, 1.0, 25.0, 2.0, 1.0, 25.0, body);
    k.fill(-1.0, 5.0, 18.0, 1.0, 6.0, 21.0, body);
    k.battery(0, 1, 20, BAT);
    k.light(0, 3, 20, &lamp(WARM, None));
    k.light(0, 7, 19, &lamp([1.0, 0.6, 0.2], None));
    let inside: Vec<Cell> = [-2, 0, 2].iter().flat_map(|x| [17, 20, 23].map(|z| [*x, 0, z])).collect();
    with_clamps(anchored_inside(&k.voxels(), &inside), &REBEL_CLAMPS)
}

/// 帝国の旗（建国のあと）：柱と、黒地に赤の幕
pub fn banner() -> Vec<Vox> {
    let mut k = Kit::new();
    k.fill(0.0, 0.0, 0.0, 0.0, 15.0, 0.0, "steel");
    k.fill(1.0, 6.0, 0.0, 5.0, 14.0, 0.0, mats::ALU_BLACK);
    k.fill(1.0, 9.0, 0.0, 5.0, 11.0, 0.0, mats::ALU_RED);
    k.fill(3.0, 7.0, 0.0, 3.0, 13.0, 0.0, mats::ALU_RED);
    anchored(&k.voxels(), 1)
}

/// まわりの飾り（役, 名前, 形, 場所）
pub fn decorations() -> Vec<(String, &'static str, Vec<Vox>, (f64, f64, f64, f64))> {
    use crate::mods::story::sites;
    let mut out = vec![];
    let mut add = |role: String, name: &'static str, v: Vec<Vox>, p: (f64, f64, f64, f64)| out.push((role, name, v, p));
    for (k, (x, z, r)) in [(-76.0, 48.0, 8), (-88.0, 62.0, 10), (-74.0, 66.0, 7), (-62.0, 38.0, 7), (-90.0, 42.0, 6)].iter().enumerate() {
        add(format!("dome{k}"), "静かの都の家", dome(*r, k as i64), (*x, *z, 90.0 * (k % 4) as f64, 0.05));
    }
    for (k, (x, z)) in [(-12.0, 64.0), (-8.0, 72.0), (16.0, 52.0)].iter().enumerate() {
        add(format!("crates{k}"), "解体した部品", anchored(&sites::crates_voxels(4), 2), (*x, *z, 25.0 * k as f64, 0.05));
    }
    add("crane".into(), "解体場のクレーン", crane(), (20.0, 64.0, 0.0, 0.05));
    for (k, (x, z)) in [(13.0, 2.0), (-9.0, 84.0), (52.0, 20.0), (44.0, 44.0), (-52.0, 62.0)].iter().enumerate() {
        add(format!("lamp{k}"), "作業灯", lamp_post(if k == 4 { Some("city") } else { None }), (*x, *z, 0.0, 0.05));
    }
    out
}

/// 解体場のクレーン（飾り。黄色い腕）
fn crane() -> Vec<Vox> {
    let mut k = Kit::new();
    k.fill(0.0, 0.0, 0.0, 4.0, 0.0, 4.0, "concrete");
    k.fill(2.0, 1.0, 2.0, 2.0, 18.0, 2.0, mats::ALU_YELLOW);
    k.fill(-20.0, 19.0, 2.0, 6.0, 19.0, 2.0, mats::ALU_YELLOW);
    k.fill(5.0, 17.0, 1.0, 6.0, 18.0, 3.0, "steel");
    k.fill(-19.0, 14.0, 2.0, -19.0, 18.0, 2.0, "steel");
    k.fill(-20.0, 13.0, 1.0, -18.0, 13.0, 3.0, mats::ALU_DARK);
    anchored(&k.voxels(), 2)
}

fn lamp_post(group: Option<&str>) -> Vec<Vox> {
    let mut k = Kit::new();
    k.battery(0, 0, 0, BAT);
    k.fill(0.0, 1.0, 0.0, 0.0, 6.0, 0.0, "steel");
    k.light(0, 7, 0, &lamp([1.0, 0.85, 0.6], group));
    anchored(&k.voxels(), 1)
}

// ---------------------------------------------------------------------------
// 終章：ガイアの高軌道。旗艦の甲板と、建造中のアマツ
// ---------------------------------------------------------------------------
/// 旗艦の甲板の向きと場所（原点は甲板の上の面の真ん中。+Z の先にアマツ）
#[derive(Clone, Debug)]
pub struct Bridge {
    pub r: M3,
    pub top: V3,
}

impl Bridge {
    /// 完成したアマツ（vol.1）と同じ場所の、軸の後ろの下（前を見ると、骨組みが目の高さより上に全部見える）
    pub fn new(center: V3, radius: f64) -> Bridge {
        let (c, r) = city::frame(center, radius);
        let f = [r[0][2], r[1][2], r[2][2]];
        let up = [r[0][1], r[1][1], r[2][1]];
        let right = [r[0][0], r[1][0], r[2][0]];
        Bridge { r, top: v3::madd(v3::madd(v3::madd(c, f, -300.0), up, -52.0), right, 50.0) }
    }
    pub fn col(&self, k: usize) -> V3 {
        [self.r[0][k], self.r[1][k], self.r[2][k]]
    }
    pub fn point(&self, x: f64, z: f64, y: f64) -> V3 {
        v3::madd(v3::madd(v3::madd(self.top, self.col(0), x), self.col(1), y), self.col(2), z)
    }
}

/// 甲板のマス (x, 0, z) の真ん中が、原点から (x, z) × 0.5 m になる（pivot）
pub const DECK_PIVOT: V3 = [0.5, 1.0, 0.5];

/// 旗艦の甲板（0.5 m。前 = +Z）：手すり・艦橋・望遠鏡の台
pub fn bridge() -> Vec<Vox> {
    use crate::core::buildkit::Side;
    let mut k = Kit::new();
    k.fill(-14.0, 0.0, -30.0, 14.0, 0.0, 30.0, mats::ALU_BLACK);
    for z in [-20.0, 0.0, 20.0] {
        k.paint(mats::ALU_RED, -14.0, 0.0, z, 14.0, 0.0, z, None);
    }
    k.fill(-12.0, -3.0, -34.0, 12.0, -1.0, 26.0, mats::ALU_BLACK);
    k.fill(-8.0, -5.0, -30.0, 8.0, -4.0, 18.0, mats::ALU_DARK);
    for x in [-14.0, 14.0] {
        k.fill(x, 1.0, -30.0, x, 1.0, 30.0, "steel");
        k.fill(x, 2.0, -30.0, x, 2.0, 30.0, mats::ALU_DARK);
    }
    k.fill(-14.0, 1.0, 30.0, 14.0, 1.0, 30.0, "steel");
    k.shell(-9.0, 0.0, -29.0, 9.0, 8.0, -18.0, mats::ALU_BLACK, Side::Wall, Side::Wall);
    k.windows(-8.0, 3.0, -18.0, 8.0, 5.0, -18.0, None);
    k.fill(-3.0, 9.0, -27.0, 3.0, 13.0, -22.0, mats::ALU_BLACK);
    k.paint(mats::ALU_RED, -9.0, 8.0, -18.0, 9.0, 8.0, -18.0, None);
    for x in [-13, 13] {
        for z in [-14, 4, 22] {
            k.light(x, 1, z, &lamp(if z == 4 { REDL } else { [1.0, 0.8, 0.55] }, None));
        }
    }
    k.battery(0, -2, 0, BAT);
    for x in [-8, 0, 8] {
        k.put(x, -2, -35, "steel", dev("fusion_thruster", 5, Some("旗艦の推進機"), None));
    }
    let inside: Vec<Cell> = [-10, 0, 10].iter().flat_map(|x| [-24, -8, 8, 22].map(|z| [*x, -2, z])).collect();
    anchored_inside(&k.voxels(), &inside)
}

/// 終章の人物（甲板の x, z・向く先・ポーズ）
pub const DECK_CREW: [(&str, f64, f64, (f64, f64), Option<&str>); 3] = [("kingi", -4.5, 4.0, (0.0, 30.0), Some("smoke")),
    ("sirotsu", 4.0, 8.0, (1.0, 30.0), Some("point")), ("nekosa", 3.5, 0.0, (0.0, -6.0), Some("think"))];
pub const DECK_SCOPE: (f64, f64) = (0.0, 13.2);
pub const DECK_DESK: (f64, f64) = (-3.0, -5.5);

/// 高軌道の景色：甲板の上の望遠鏡と机、建造中のアマツ（骨組み・はりかけの外板・クレーン・溶接の火花）
pub fn build_space(center: V3, radius: f64) -> (Scenery, Bridge) {
    let b = Bridge::new(center, radius);
    let mut s = Scenery::new("story2", None);
    let o = |color: V3| BoxOpt { color: Some(color), ..Default::default() };
    let tagged = |color: V3, t: &str| BoxOpt { color: Some(color), tag: Some(t.into()), ..Default::default() };
    // 望遠鏡
    let (x, z) = DECK_SCOPE;
    s.raw(b.point(x, z, 0.5), &b.r, [0.12, 0.5, 0.12], &tagged(METAL, "scope"));
    s.raw(b.point(x, z + 0.1, 1.15), &b.r, [0.16, 0.16, 0.55], &tagged([0.72, 0.55, 0.25], "scope"));
    s.raw(b.point(x, z - 1.0, 0.15), &b.r, [0.5, 0.15, 0.35], &o([0.35, 0.2, 0.2])); // 踏み台
    s.point_raw("scope", b.point(x, z, 1.2));
    // 命令書の机
    let (x, z) = DECK_DESK;
    s.raw(b.point(x, z, 0.42), &b.r, [0.9, 0.42, 0.45], &tagged([0.25, 0.13, 0.1], "order"));
    s.raw(b.point(x, z, 0.86), &b.r, [0.25, 0.015, 0.18], &BoxOpt { glow: Some([0.9, 0.88, 0.8]), collide: false, ..tagged(OFF, "order") });
    s.point_raw("order", b.point(x, z, 1.0));
    // 建造中のアマツ（大きさ・向きは vol.1 の完成形と同じ）
    let (c, r) = city::frame(center, radius);
    let ax = |k: usize| [r[0][k], r[1][k], r[2][k]];
    let (rx, up, fw) = (ax(0), ax(1), ax(2));
    let bone = BoxOpt { color: Some([0.58, 0.60, 0.64]), collide: false, ..Default::default() };
    let plate = BoxOpt { color: Some([0.86, 0.87, 0.89]), collide: false, ..Default::default() };
    let lit = |g: V3, blink: f64| BoxOpt { color: Some(OFF), glow: Some(g), collide: false, blink: json!(blink), ..Default::default() };
    let n = city::SIDES;
    let w = 2.0 * city::RADIUS * (PI / n as f64).tan() + 0.4;
    let mut rng = Rng::new(80);
    for k in 0..n {
        let a = 2.0 * PI * k as f64 / n as f64;
        let nn = v3::add(v3::scl(up, a.cos()), v3::scl(rx, a.sin()));
        let rk = cols([v3::cross(fw, nn), nn, fw]);
        // 輪（9 本）
        for j in 0..9 {
            let p = v3::madd(v3::madd(c, nn, city::RADIUS), fw, (j as f64 - 4.0) * 30.0);
            s.raw(p, &rk, [w / 2.0, 0.9, 0.9], &bone);
        }
        // 縦の骨（先へ行くほど途中まで）
        let len = if k % 2 == 0 { city::LENGTH } else { city::LENGTH * rng.uniform(0.45, 0.8) };
        let edge = v3::madd(v3::madd(c, nn, city::RADIUS / (PI / n as f64).cos() * 0.995), fw, (len - city::LENGTH) / 2.0);
        s.raw(edge, &rk, [0.7, 0.7, len / 2.0], &bone);
        // はり終えた外板：手前（-Z）の方と下半分に多い
        for j in 0..8 {
            let done = 0.85 - 0.11 * j as f64 + 0.25 * (-a.cos()).max(0.0);
            if rng.uniform(0.0, 1.0) > done {
                continue;
            }
            let p = v3::madd(v3::madd(c, nn, city::RADIUS + 0.4), fw, (j as f64 - 3.5) * 30.0);
            s.raw(p, &rk, [w / 2.0 - 0.3, 0.5, 14.3], &plate);
            if rng.uniform(0.0, 1.0) < 0.3 {
                s.raw(v3::madd(p, nn, 0.56), &rk, [w * 0.28, 0.05, 4.0], &lit(WARM, 0.0));
            }
        }
        // 溶接の火花（点滅はゆっくり）
        if k % 2 == 1 {
            let p = v3::madd(v3::madd(c, nn, city::RADIUS + 1.2), fw, rng.uniform(-40.0, 118.0));
            s.raw(p, &rk, [0.7, 0.7, 0.7], &lit([0.75, 0.9, 1.0], rng.uniform(0.9, 1.8)));
        }
    }
    // 推進ブロック：手前の端の輪だけ付いている（動かせる都市）
    for k in 0..8 {
        let a = 2.0 * PI * k as f64 / 8.0 + PI / 8.0;
        let nn = v3::add(v3::scl(up, a.cos()), v3::scl(rx, a.sin()));
        let p = v3::madd(v3::madd(c, nn, city::RADIUS + 3.0), fw, -city::LENGTH / 2.0 + 6.0);
        s.raw(p, &r, [2.5, 2.5, 6.0], &BoxOpt { collide: false, ..o(DARK) });
        if k % 3 == 0 {
            s.raw(v3::madd(p, fw, -6.3), &r, [1.6, 1.6, 0.3], &lit(CYAN, 0.0));
        }
    }
    // 組み立てクレーン（外側から腕をのばす）
    for (a, zz) in [(0.7f64, 60.0), (2.9, 10.0), (4.6, 90.0)] {
        let nn = v3::add(v3::scl(up, a.cos()), v3::scl(rx, a.sin()));
        let t = v3::cross(fw, nn);
        let rk = cols([t, nn, fw]);
        let base = v3::madd(v3::madd(c, nn, city::RADIUS + 14.0), fw, zz);
        let yl = BoxOpt { color: Some([0.95, 0.72, 0.15]), collide: false, ..Default::default() };
        s.raw(base, &rk, [0.9, 13.0, 0.9], &yl);
        s.raw(v3::madd(v3::madd(base, nn, 13.0), fw, 12.0), &rk, [0.7, 0.7, 20.0], &yl);
        s.raw(v3::madd(v3::madd(base, nn, 13.0), fw, 31.0), &rk, [1.0, 1.0, 1.0], &lit(REDL, 1.4));
    }
    // 資材と作業艇の灯
    for _ in 0..16 {
        let (x, y, zz) = (rng.uniform(-110.0, 110.0), rng.uniform(-70.0, 90.0), rng.uniform(-90.0, 150.0));
        if (x * x + y * y).sqrt() < 52.0 {
            continue;
        }
        let p = v3::madd(v3::madd(v3::madd(c, rx, x), up, y), fw, zz);
        s.raw(p, &r, [2.2, 1.2, 3.4], &bone);
        s.raw(v3::madd(p, fw, -3.6), &r, [0.5, 0.5, 0.2], &lit(if x > 0.0 { GREEN } else { REDL }, 1.6));
    }
    s.point_raw("amatsu", c);
    s.finish();
    (s, b)
}
