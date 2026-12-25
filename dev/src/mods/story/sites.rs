//! ストーリーの舞台：地図の座標、景色の箱（建物・崖・街）、構築物（ボクセル）の置き場所。
//!
//! - 地図の座標 (x, z) [m]：ガイアは北極（ワールドの +Y）が原点で、+X が右、+Z が前（奥）。
//!   月ルナは発着場が原点で、+Z が「月の北」（ワールドの +Y の方）。
//! - 景色の箱は惑星の地形（掘った跡は含まない）から毎回同じ形に作る（セーブには入らない）。
//! - 構築物は最初に読み込んだときに 1 回だけ作る（StoryAddon::build_world）。そのあとはふつうの構築物としてセーブされる。

use crate::core::paint::mats;
use serde_json::json;

use crate::core::buildkit::{anchor_dev, anchored, Vox};
use crate::core::construct::Cell;
use crate::core::planet::Planet;
use crate::core::scenery::{BoxOpt, Map, Scenery, CONC, CYAN, DARK, LIME, METAL, OFF, ORANGE, ROCK, ROCK2, ROCK3, WARM, WHITE};
use crate::util::rng::Rng;
use crate::util::v3::{self, V3};
use crate::util::Val;

use super::programs::ship_valve_name;

/// ボクセル 1 つ
pub fn vx(c: Cell, m: &str, d: Option<Val>) -> Vox {
    (c, m.to_string(), d)
}

/// 機器の値
pub fn dev(def: &str, dir: i64, name: Option<&str>, state: Option<Val>) -> Option<Val> {
    let mut d = json!({"def": def, "dir": dir});
    if let Some(n) = name {
        d["name"] = json!(n);
    }
    if let Some(s) = state {
        d["state"] = s;
    }
    Some(d)
}

/// ガイアの地図
pub fn terra_map(planet: &Planet, index: usize, craters: Vec<[f64; 4]>) -> Map {
    Map::new(planet, index, [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], craters)
}

// ---------------------------------------------------------------------------
// ガイア：ポッドの不時着地点 → 尾根の谷 → 観測基地 → ルミナス号の墜落地点
// ---------------------------------------------------------------------------
/// 尾根（谷）の奥行き
pub const Z_RIDGE: (f64, f64) = (20.0, 38.0);
/// 谷の半分の幅
pub const NOTCH: f64 = 3.5;
/// 谷の出口の段差
pub const Z_LEDGE: f64 = 37.0;
/// 観測基地の中心
pub const OUTPOST: f64 = 70.0;
/// ルミナス号の墜落地点
pub const SHIP: (f64, f64) = (2.0, 150.0);
/// エピローグ：旅立ちのロケットの発射台
pub const LAUNCH: (f64, f64) = (26.0, 176.0);
/// みんなが集まる所（発射台の手前）
pub const LPLAZA: (f64, f64) = (14.0, 168.0);

/// 構築物の置き場所（地図の x, z, 向き（度）, 地面からの高さ）
pub fn place(role: &str) -> (f64, f64, f64, f64) {
    match role {
        "pod" => (1.4, 1.0, 20.0, 0.3),
        "beacon" => (3.5, 10.0, 180.0, 0.05),
        "rock1" => (-2.4, 28.0, 0.0, 0.05),
        "rock2" => (-0.3, 27.4, 0.0, 0.05),
        "rock3" => (1.6, 28.4, 0.0, 0.05),
        "power" => (-11.0, 52.0, 0.0, 0.05),
        "model" => (-16.0, 64.0, 0.0, 0.05),
        "task" => (-9.0, 64.0, 0.0, 0.05),
        "console" => (8.0, 66.0, 0.0, 0.05),
        "drone" => (12.0, 72.0, 0.0, 0.05),
        "gate" => (-16.6, 93.5, 0.0, 0.05),
        "bike" => (-13.0, 85.0, 0.0, 0.05),
        "ship" => (SHIP.0, SHIP.1, 0.0, 0.05),
        "sign_base" => (4.0, 47.0, 180.0, 0.05),
        "crane" => (20.0, 56.0, 0.0, 0.05),
        "factory" => (-31.0, 69.0, 90.0, 0.05),
        _ => (0.0, 0.0, 0.0, 0.05),
    }
}

/// 月の発着場の半分の幅（場所の MOD「lunaport」と同じ）
pub const PAD_HALF: f64 = 6.0;
/// 搬入クレーン（第3章）
pub const CRANE: (f64, f64) = (20.0, 56.0);
/// 工場（第6章）
pub const FACTORY: (f64, f64) = (-31.0, 69.0);
pub const QUARRY_ORE: (f64, f64) = (-42.0, 60.0);
pub const QUARRY_SULFUR: (f64, f64) = (-42.0, 79.0);
pub const QUARRY_R: f64 = 6.5;
/// ドローンでくぐる輪（x, z, 高さ）
pub const RING: (f64, f64, f64) = (16.0, 76.0, 15.0);
pub const RING_R: f64 = 2.4;

/// 不時着の跡（球の形に地面を削る）：(惑星の中心から見た x, y, z, 半径) のリスト
pub fn terra_craters(m: &Map) -> Vec<[f64; 4]> {
    let mut out = vec![];
    let center = m.center();
    let mut cr = |x: f64, z: f64, depth: f64, r: f64| {
        let (p, up) = m.ground(x, z, 0.0);
        let c = v3::sub(v3::madd(p, up, r - depth), center);
        out.push([c[0], c[1], c[2], r]);
    };
    cr(2.1, 1.7, 1.1, 4.0); // ポッド
    for (k, z) in [-6.0, -11.0, -15.0].iter().enumerate() {
        let k = k as f64;
        cr(0.3 - k * 0.2, *z, 0.6 - k * 0.15, 2.2); // ポッドが滑った跡
    }
    cr(SHIP.0, SHIP.1, 1.6, 16.0); // ルミナス号（広く浅いくぼ地）
    for k in 0..6 {
        let k = k as f64;
        cr(SHIP.0 - 0.5 - k * 0.6, SHIP.1 - 9.0 - k * 4.5, 1.2 - k * 0.15, 3.6); // 船が滑った跡（溝）
    }
    out
}

fn o() -> BoxOpt {
    BoxOpt::default()
}

fn col(c: V3) -> BoxOpt {
    BoxOpt { color: Some(c), ..o() }
}

fn bx(s: &mut Scenery, x: f64, z: f64, w: f64, h: f64, d: f64, o: BoxOpt) {
    if let Err(e) = s.add_box(x, z, w, h, d, &o) {
        log::warn!(target: "story", "景色の箱を作れません: {e}");
    }
}

/// ガイアの景色の箱（index：ガイアの惑星の番号）
pub fn build_terra(planet: &Planet, index: usize) -> Scenery {
    let m0 = terra_map(planet, index, vec![]);
    let m = terra_map(planet, index, terra_craters(&m0));
    let mut s = Scenery::new("terra", Some(m));
    let mut rng = Rng::new(11);
    let pi = std::f64::consts::PI;
    // --- ポッドの不時着地点 ---
    bx(&mut s, -3.5, 4.5, 3.2, 0.12, 2.4, BoxOpt { yaw: 25.0, color: Some(ORANGE), ground: true, sink: 0.05, ..o() }); // パラシュート
    bx(&mut s, -2.2, 6.0, 2.0, 0.1, 1.6, BoxOpt { yaw: -10.0, color: Some(WHITE), ground: true, sink: 0.05, ..o() });
    for _ in 0..5 {
        // 岩
        let a = rng.uniform(0.0, 2.0 * pi);
        let r = rng.uniform(7.0, 12.0);
        let sz = rng.uniform(0.8, 1.6);
        let yaw = rng.uniform(0.0, 90.0);
        let pitch = rng.uniform(-8.0, 8.0);
        bx(&mut s, a.cos() * r, a.sin() * r * 0.6 - 2.0, sz, sz * 0.8, sz * 1.1, BoxOpt { yaw, color: Some(ROCK3), pitch, ..o() });
    }
    // --- 尾根（左右に長く続く岩の壁）と、真ん中の谷 ---
    let (z0, z1) = Z_RIDGE;
    let (zc, dz) = ((z0 + z1) / 2.0, z1 - z0);
    for side in [-1.0f64, 1.0] {
        let mut x = NOTCH + 1.6;
        let mut k = 0usize;
        while x < 75.0 {
            let w = if k > 0 { rng.uniform(6.0, 9.0) } else { 3.2 };
            let h = if k > 0 { rng.uniform(7.0, 11.0) } else { 8.5 };
            let cx = side * (x + w / 2.0);
            let c = [ROCK, ROCK2, ROCK3][k % 3];
            let kk = if k > 0 { 1.0 } else { 0.0 };
            let a1 = rng.uniform(-1.5, 1.5) * kk;
            let a2 = rng.uniform(-2.0, 3.0) * kk;
            let a3 = rng.uniform(-6.0, 6.0) * kk;
            bx(&mut s, cx, zc + a1, w + 0.6, h, dz + a2, BoxOpt { yaw: a3, color: Some(c), ..o() });
            if k > 0 {
                // 上の段（でこぼこに）
                let b1 = rng.uniform(-1.0, 1.0);
                let b2 = rng.uniform(-3.0, 3.0);
                let b3 = rng.uniform(2.0, 4.0);
                let b4 = rng.uniform(-20.0, 20.0);
                bx(&mut s, cx + b1, zc + b2, w * 0.6, b3, dz * 0.5, BoxOpt { y0: h - 0.3, yaw: b4, color: Some(ROCK2), ..o() });
            }
            x += w;
            k += 1;
        }
        // 谷の内側の壁（でこぼこ）：np.arange(z0 + 1, z1, 3.0)
        let mut z = z0 + 1.0;
        while z < z1 {
            let h = rng.uniform(5.5, 7.5);
            let yaw = rng.uniform(-8.0, 8.0);
            bx(&mut s, side * (NOTCH + 0.6), z, 1.2, h, 3.2, BoxOpt { yaw, color: Some(ROCK3), ..o() });
            z += 3.0;
        }
    }
    // 谷の出口の段差（ジェットパックで越える）
    bx(&mut s, 0.0, Z_LEDGE, NOTCH * 2.0 + 0.6, 3.2, 1.6, col(ROCK2));
    bx(&mut s, 0.0, Z_LEDGE + 1.6, NOTCH * 2.0 + 0.6, 3.2, 1.6, col(ROCK));
    let _ = s.point("ledge", 0.0, Z_LEDGE + 0.8, 3.4);
    let _ = s.point("rocks", 0.0, 28.0, 1.0);
    // --- 観測基地 ---
    for (x, z, w, d) in [(0.0, 48.5, 3.0, 9.0), (0.0, 60.0, 3.0, 14.0), (0.0, 79.0, 3.0, 24.0), (-8.0, 62.0, 13.0, 2.4),
                         (8.0, 62.0, 13.0, 2.4), (-7.0, 92.0, 14.0, 3.0), (0.0, 118.0, 2.6, 30.0)] {
        bx(&mut s, x, z, w, 0.18, d, BoxOpt { color: Some(CONC), sink: 0.25, ..o() }); // 道
    }
    // 本館はブロック（buildings::main_hall）。看板の光
    bx(&mut s, 10.0, 48.42, 6.0, 0.6, 0.1, BoxOpt { y0: 3.6, color: Some(OFF), glow: Some(CYAN), group: Some("base".into()), ..o() });
    // ドローン発着場
    bx(&mut s, 12.0, 72.0, 4.0, 0.15, 4.0, BoxOpt { color: Some(DARK), sink: 0.2, ..o() });
    // ドローンでくぐる輪
    let (rx, rz, ry) = RING;
    for k in 0..24 {
        let a = 2.0 * pi * k as f64 / 24.0;
        bx(&mut s, rx + a.cos() * RING_R, rz + a.sin() * RING_R, 0.7, 0.3, 0.3,
           BoxOpt { y0: ry, yaw: -a.to_degrees() + 90.0, color: Some(OFF), glow: Some(CYAN), collide: false, blink: json!(2.0), ground: true, ..o() });
    }
    let _ = s.point("ring", rx, rz, ry + 0.1);
    // 格納庫の床
    bx(&mut s, -13.0, 86.0, 8.0, 0.1, 11.0, BoxOpt { color: Some([0.40, 0.42, 0.45]), sink: 0.2, ..o() });
    let _ = s.point("ring_view", 12.0, 66.0, 1.6);
    // 本館の古い端末（第2章：ミカガの声がする）と、壁の「N」の印（N 財団の旧施設）
    bx(&mut s, 13.6, 48.18, 1.2, 1.4, 0.5,
       BoxOpt { color: Some([0.25, 0.3, 0.28]), glow: Some([0.35, 1.0, 0.45]), group: Some("base".into()), tag: Some("terminal".into()), ..o() });
    let _ = s.point("terminal", 13.6, 47.0, 1.0);
    for (dx, dy) in [(0.0, 0.0), (0.0, 0.6), (0.0, 1.2), (0.0, 1.8), (0.35, 1.5), (0.7, 1.0), (1.05, 0.5), (1.4, 0.0), (1.4, 0.6),
                     (1.4, 1.2), (1.4, 1.8)] {
        bx(&mut s, 14.6 - dx, 55.55, 0.3, 0.6, 0.06, BoxOpt { y0: 1.4 + dy, color: Some([0.3, 0.3, 0.32]), ..o() });
    }
    // 搬入クレーンの置き場（第3章）：荷台
    let (cx, cz) = CRANE;
    bx(&mut s, cx, cz, 9.0, 0.18, 9.0, BoxOpt { color: Some(CONC), sink: 0.25, ..o() });
    bx(&mut s, cx - 3.0, cz + 5.0, 3.0, 0.9, 2.0, col([0.30, 0.42, 0.58])); // 荷台
    bx(&mut s, cx - 3.0, cz + 5.0, 3.2, 0.12, 2.2,
       BoxOpt { y0: 0.9, color: Some(OFF), glow: Some(CYAN), group: Some("base".into()), collide: false, ..o() });
    let _ = s.point("crane", cx, cz - 4.0, 1.0);
    // 工場（第6章）の写真と、採掘場の露頭
    let (fx, fz) = FACTORY;
    bx(&mut s, fx + 3.7, fz, 0.15, 1.2, 1.6,
       BoxOpt { y0: 1.2, color: Some([0.3, 0.32, 0.3]), glow: Some([0.95, 0.85, 0.6]), tag: Some("photo".into()), ..o() });
    let _ = s.point("photo", fx + 4.6, fz, 1.0);
    bx(&mut s, -10.0 - 9.0, 69.0, 18.0, 0.16, 2.6, BoxOpt { color: Some(CONC), sink: 0.25, ..o() }); // 工場への道
    for ((qx, qz), c, tag) in [(QUARRY_ORE, [0.42, 0.40, 0.40], "quarry_ore"), (QUARRY_SULFUR, [0.86, 0.78, 0.2], "quarry_sulfur")] {
        for k in 0..7 {
            let a = 2.0 * pi * k as f64 / 7.0 + rng.uniform(-0.3, 0.3);
            let r = QUARRY_R + rng.uniform(0.0, 1.5);
            let sz = rng.uniform(1.0, 2.2);
            let yaw = rng.uniform(0.0, 90.0);
            let pitch = rng.uniform(-10.0, 10.0);
            bx(&mut s, qx + a.cos() * r, qz + a.sin() * r, sz, sz * 0.8, sz * 1.2, BoxOpt { yaw, color: Some(c), pitch, ..o() });
        }
        let _ = s.point(tag, qx, qz, 0.5);
    }
    // --- エピローグ：発射台と、みんなが集まる広場 ---
    let (lx, lz) = LAUNCH;
    bx(&mut s, lx, lz, 9.0, 0.3, 9.0, BoxOpt { color: Some(CONC), sink: 0.3, ..o() }); // 発射台
    let gx = lx + 3.4;
    bx(&mut s, gx - 1.15, lz, 0.5, 0.12, 0.6, BoxOpt { y0: 5.4, color: Some(METAL), ..o() }); // 乗り口への橋
    bx(&mut s, gx, lz - 1.25, 1.0, 1.3, 0.12, BoxOpt { y0: 0.4, color: Some(DARK), glow: Some(LIME), tag: Some("rocket".into()), ..o() });
    let _ = s.point("rocket", gx, lz - 1.6, 1.0);
    let (px, pz) = LPLAZA;
    bx(&mut s, px, pz, 12.0, 0.16, 9.0, BoxOpt { color: Some([0.55, 0.52, 0.46]), sink: 0.25, ..o() }); // 広場
    let _ = s.point("lplaza", px, pz, 1.0);
    s.finish();
    s
}

// ---------------------------------------------------------------------------
// アンカー
// ---------------------------------------------------------------------------
const N6: [Cell; 6] = [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]];

/// 岩の台（倒れないための重し）を外して 1 段下げたもの。アンカーで固定するので台はいらない
pub fn without_base(v: Vec<Vox>) -> Vec<Vox> {
    v.into_iter()
        .filter(|(c, m, d)| !(c[1] == 0 && m == "rock" && d.is_none()))
        .map(|(c, m, d)| ([c[0], c[1] - 1, c[2]], m, d))
        .collect()
}

// ---------------------------------------------------------------------------
// まわりの飾り（ブロック。アンカーで地面に固定）
// ---------------------------------------------------------------------------
pub const LAMPS: [(f64, f64); 9] = [(2.2, 50.0), (-2.2, 58.0), (2.2, 66.0), (-2.2, 74.0), (2.2, 82.0), (-2.2, 90.0), (1.8, 104.0),
                                    (-1.8, 118.0), (1.8, 132.0)];
/// 街灯の柱の高さ（ブロック）
pub const LAMP_H: i64 = 7;

/// 街灯：柱（いちばん下はバッテリー）と、上のライト（基地の電源が入ると点く）
pub fn lamp_voxels() -> Vec<Vox> {
    let mut v = vec![vx([0, 0, 0], "steel", dev("battery", 2, Some("バッテリー"), Some(json!({"charge": 2.0e7}))))];
    for y in 1..LAMP_H {
        v.push(vx([0, y, 0], "steel", None));
    }
    v.push(vx([0, LAMP_H, 0], "glass", dev("light", 2, Some("街灯"), Some(json!({"enabled": true, "color": WARM.to_vec(), "group": "base"})))));
    v
}

/// ソーラーパネルの台：柱 2 本と、太陽光パネル 3 枚
pub fn solar_stand_voxels() -> Vec<Vox> {
    let mut v = vec![];
    for x in [-1, 1] {
        for y in [0, 1] {
            v.push(vx([x, y, 0], "steel", None));
        }
    }
    for x in [-1, 0, 1] {
        v.push(vx([x, 2, 0], "glass", dev("solar_panel", 2, Some("太陽光パネル"), None)));
    }
    for x in [-1, 0, 1] {
        v.push(vx([x, 2, 1], mats::GLASS_NAVY, None));
    }
    v
}

/// 旗：柱と、上の布（w×2）
pub fn flag_voxels(cloth: &str, h: i64, w: i64) -> Vec<Vox> {
    let mut v: Vec<Vox> = (0..h).map(|y| vx([0, y, 0], "steel", None)).collect();
    for x in 1..=w {
        for y in [h - 2, h - 1] {
            v.push(vx([x, y, 0], cloth, None));
        }
    }
    v
}

/// 立て札：柱 3 段と板 3×2
pub fn signpost_voxels(board: &str) -> Vec<Vox> {
    let mut v: Vec<Vox> = (0..3).map(|y| vx([0, y, 0], "steel", None)).collect();
    for x in [-1, 0, 1] {
        for y in [3, 4] {
            v.push(vx([x, y, 0], board, None));
        }
    }
    v
}

/// ルミナス号の破片（地面に刺さったまま）。下の 1 つがアンカー
pub fn debris_voxels(seed: i64) -> Vec<Vox> {
    let mut rng = Rng::new(seed);
    let mat = [mats::ALU_RED, mats::ALU_WHITE, mats::ALU_DARK][(seed % 3) as usize];
    let mut v = vec![vx([0, 0, 0], mat, None)];
    let n = rng.integers(1, 4);
    for _ in 0..n {
        let c = v.last().map(|x| x.0).unwrap_or([0, 0, 0]);
        let nn = N6[[0usize, 1, 2, 4, 5][rng.choice(5)]];
        let nb = [c[0] + nn[0], (c[1] + nn[1]).max(0), c[2] + nn[2]];
        if v.iter().all(|x| x.0 != nb) {
            v.push(vx(nb, mat, None));
        }
    }
    v.push(vx([0, -1, 0], "steel", Some(anchor_dev())));
    v
}

pub fn fence_voxels(w: i64, h: i64) -> Vec<Vox> {
    let mut v = vec![];
    for x in 0..w {
        for y in 0..h {
            v.push(vx([x, y, 0], if (x + y) % 2 == 0 { mats::WOOD_RED } else { mats::WOOD_WHITE }, None));
        }
    }
    v
}

/// 木箱の山（2×2×2 を n 個）
pub fn crates_voxels(n: usize) -> Vec<Vox> {
    let mut v = vec![];
    for (ox, oy, oz) in [(0, 0, 0), (2, 0, 0), (1, 2, 0), (0, 0, 2)].into_iter().take(n) {
        for x in [0, 1] {
            for y in [0, 1] {
                for z in [0, 1] {
                    v.push(vx([ox + x, oy + y, oz + z], "wood", None));
                }
            }
        }
    }
    v
}

/// ドラム缶（赤・青、2 段）
pub fn barrels_voxels() -> Vec<Vox> {
    let mut v = vec![];
    for x in [0, 1] {
        for z in [0, 1] {
            for y in [0, 1] {
                v.push(vx([x, y, z], if (x + z) % 2 == 1 { mats::ALU_RED } else { mats::ALU_BLUE }, None));
            }
        }
    }
    v
}

/// 広場の机と荷物
pub fn desk_voxels() -> Vec<Vox> {
    let mut v = vec![];
    for x in 0..4 {
        for z in [0, 1] {
            v.push(vx([x, 1, z], "wood", None));
        }
    }
    for x in [0, 3] {
        for z in [0, 1] {
            v.push(vx([x, 0, z], "wood", None));
        }
    }
    v.push(vx([1, 2, 0], mats::ALU_ORANGE, None));
    v.push(vx([2, 2, 1], mats::ALU_BLUE, None));
    v
}

/// まわりの飾り・建物の 1 つ：(役, 名前, ボクセル, 地図の場所 (x, z, 向き, 高さ), 地面に刺す)
pub type Deco = (String, String, Vec<Vox>, (f64, f64, f64, f64), bool);

/// まわりの飾り（地面に刺す物（破片）は持ち上げずに置く）
pub fn decorations() -> Vec<Deco> {
    let mut out: Vec<Deco> = vec![];
    for (k, (x, z)) in LAMPS.iter().enumerate() {
        out.push((format!("deco_lamp{k}"), "街灯".into(), anchored(&lamp_voxels(), 2), (*x, *z, 0.0, 0.0), false));
    }
    for k in 0..4 {
        out.push((format!("deco_solar{k}"), "ソーラーパネル".into(), anchored(&solar_stand_voxels(), 1), (-22.0, 48.0 + k as f64 * 4.0, 0.0, 0.0), false));
    }
    let (sx, sz) = SHIP;
    out.push(("deco_flag_ship".into(), "目印の旗".into(), anchored(&flag_voxels(mats::ALU_ORANGE, 4, 2), 2), (sx + 7.5, sz - 3.0, 0.0, 0.0), false));
    let mut rng = Rng::new(31);
    for k in 0..9 {
        let a = rng.uniform(-1.2, 1.2) + if k % 3 == 0 { std::f64::consts::PI } else { 0.0 };
        let r = rng.uniform(5.5, 11.0);
        let yaw = rng.uniform(0.0, 180.0);
        out.push((format!("deco_debris{k}"), "ルミナス号の破片".into(), debris_voxels(k), (sx + a.sin() * r, sz + a.cos() * r, yaw, -0.2), true));
    }
    for ((qx, qz), board, tag) in [(QUARRY_ORE, "rock", "ore"), (QUARRY_SULFUR, mats::ALU_YELLOW, "sulfur")] {
        out.push((format!("deco_sign_{tag}"), "採掘場の立て札".into(), anchored(&signpost_voxels(board), 2), (qx, qz - QUARRY_R - 2.0, 0.0, 0.0), false));
    }
    let (px, pz) = LPLAZA;
    for (k, cloth) in [mats::ALU_ORANGE, mats::ALU_BLUE, mats::ALU_PINK, mats::ALU_GREEN, mats::ALU_YELLOW].iter().enumerate() {
        out.push((format!("deco_flag{k}"), "広場の旗".into(), anchored(&flag_voxels(cloth, 6, 2), 2), (px - 5.0 + k as f64 * 2.5, pz + 5.2, 0.0, 0.0), false));
    }
    out.push(("deco_desk".into(), "机と荷物".into(), anchored(&desk_voxels(), 2), (px - 4.5, pz - 2.5, 0.0, 0.0), false));
    out.push(("deco_fence".into(), "格納庫の柵".into(), anchored(&fence_voxels(4, 4), 1), (-10.0, 94.75, 0.0, 0.0), false));
    let (fx, fz) = FACTORY;
    out.push(("deco_crates_factory".into(), "木箱".into(), anchored(&crates_voxels(3), 2), (fx - 5.5, fz + 6.0, 20.0, 0.0), false));
    out.push(("deco_barrels_factory".into(), "ドラム缶".into(), anchored(&barrels_voxels(), 1), (fx + 5.0, fz - 6.0, 0.0, 0.0), false));
    let (cx, cz) = CRANE;
    out.push(("deco_crates_crane".into(), "木箱".into(), anchored(&crates_voxels(4), 2), (cx + 6.5, cz - 4.0, -15.0, 0.0), false));
    out
}

// ---------------------------------------------------------------------------
// 構築物（ボクセル）
// ---------------------------------------------------------------------------
/// 墜落でなくなった推進機（ルミナス号。5×5、前 = +Z、右 = +X、上 = +Y）
pub const SHIP_THRUSTERS: [Cell; 4] = [[0, 0, 0], [4, 0, 0], [0, 0, 4], [4, 0, 4]];
pub const SHIP_THRUSTERS_OK: [Cell; 4] = [[2, 0, 0], [0, 0, 2], [4, 0, 2], [2, 0, 4]];
/// 墜落でなくなった外壁
pub const SHIP_HOLES: [Cell; 6] = [[0, 3, 2], [4, 3, 1], [1, 2, 0], [4, 2, 3], [3, 3, 0], [-1, 1, 2]];
pub const SHIP_EMPTY_TANKS: [Cell; 3] = [[1, 1, 1], [3, 1, 2], [2, 1, 3]];
pub const SHIP_SEAT: Cell = [2, 2, 2];
pub const SHIP_NAVI: Cell = [2, 2, 3];
/// 燃料の輪（下の段の配管）から給油口までの配管
pub const FUEL_PIPE: Cell = [4, 2, 1];
/// 給油口（+X 向き）
pub const FUEL_PORT: Cell = [5, 2, 1];
/// 給油車から給油口までの配管（プレイヤーが置く。光る枠）
pub const HOSE: [Cell; 2] = [[6, 2, 1], [7, 2, 1]];
pub const CART_PUMP: Cell = [9, 2, 1];

pub fn ship_valves() -> Vec<Cell> {
    SHIP_THRUSTERS.iter().chain(SHIP_THRUSTERS_OK.iter()).map(|c| [c[0], 1, c[2]]).collect()
}

/// 船のタンク（給油車のは数えない）
pub fn ship_tank_cells() -> Vec<Cell> {
    let mut v = vec![];
    for x in [1, 2, 3] {
        for z in [1, 2, 3] {
            v.push([x, 1, z]);
        }
    }
    v
}

/// ブースターの留め具のセルと向き（出力の面の先がブースター）
pub fn booster_clamp_at(side: &str) -> (Cell, i64) {
    if side == "前" {
        ([2, 2, 5], 4)
    } else {
        ([2, 2, -1], 5)
    }
}
pub const BOOSTER_SIDES: [&str; 2] = ["前", "後"];
/// ブースターのタンク 1 つの燃料（kg）
pub const BOOSTER_FUEL: f64 = 45.0;

/// ブースター side（"前"・"後"）のボクセル：つなぎの 1 ブロックと、3 列（推進機・バルブ・タンク）
pub fn booster_cells(side: &str) -> Vec<Vox> {
    let ([cx, cy, cz], _) = booster_clamp_at(side);
    let s = if side == "前" { 1 } else { -1 };
    let (zc, zb) = (cz + s, cz + 2 * s);
    let mut v = vec![vx([cx, cy, zc], mats::ALU_ORANGE, None)];
    for (k, x) in [1, 3].iter().enumerate() {
        v.push(vx([*x, 0, zb], "steel", dev("thruster", 2, Some(&format!("ブースター{side}の推進機")), None)));
        v.push(vx([*x, 1, zb], "steel", dev("valve", 2, Some(&format!("バルブ ブースター{side}{}", k + 1)), Some(json!({"open": 0.0, "set": 1.0})))));
        v.push(vx([*x, 2, zb], "steel", dev("tank", 2, Some(&format!("ブースター{side}のタンク")), Some(json!({"contents": {"fuel": BOOSTER_FUEL}})))));
    }
    for y in 0..3 {
        v.push(vx([2, y, zb], if y != 1 { mats::ALU_ORANGE } else { mats::ALU_WHITE }, None));
    }
    for x in [1, 2, 3] {
        v.push(vx([x, 3, zb], mats::ALU_RED, None));
    }
    v
}

pub fn booster_clamp(side: &str) -> Vox {
    let (c, d) = booster_clamp_at(side);
    vx(c, "steel", dev("actuator", d, Some(&format!("ブースターの留め具 {side}")), Some(json!({"preset": {"action": "none"}}))))
}

pub fn fuel_port_dev() -> Option<Val> {
    dev("actuator", 0, Some("給油口"), Some(json!({"preset": {"action": "attach", "amount": 0.0, "speed": 0.5}})))
}

/// ルミナス号（broken：墜落した形、boosters：前後のブースターつき）
pub fn ship_voxels(broken: bool, boosters: bool) -> Vec<Vox> {
    let mut v: Vec<Vox> = vec![];
    let valves = ship_valves();
    for x in 0..5 {
        for z in 0..5 {
            let c = [x, 0, z];
            if SHIP_THRUSTERS.contains(&c) || SHIP_THRUSTERS_OK.contains(&c) {
                v.push(vx(c, "steel", dev("thruster", 2, Some("推進機"), None)));
            } else {
                v.push(vx(c, "steel", None)); // 底板（配管ではない：推進機はバルブだけを通す）
            }
            let inner = (1..=3).contains(&x) && (1..=3).contains(&z);
            if inner {
                let st = if broken && SHIP_EMPTY_TANKS.contains(&[x, 1, z]) { json!({}) } else { json!({"contents": {"fuel": 800.0}}) };
                v.push(vx([x, 1, z], "steel", dev("tank", 2, Some("燃料タンク"), Some(st))));
            } else if valves.contains(&[x, 1, z]) {
                v.push(vx([x, 1, z], "steel", dev("valve", 2, Some(ship_valve_name(x, z)), Some(json!({"open": 0.0, "set": 1.0})))));
            } else {
                v.push(vx([x, 1, z], "steel", dev("pipe", 2, None, None)));
            }
        }
    }
    let deck = |x: i64, z: i64| -> Option<Val> {
        match (x, z) {
            (2, 2) => dev("seat", 4, Some("操縦席"), None),
            (4, 1) => dev("pipe", 2, Some("給油管"), None),
            (2, 3) => dev("computer", 5, Some("航法コンピューター"),
                          Some(if broken { json!({"script": ""}) } else { json!({"script": "moon.py", "blocks": "moon.blocks.json"}) })),
            (1, 1) => dev("battery", 2, Some("バッテリー"), None),
            (3, 1) => dev("antenna", 2, Some("アンテナ"), None),
            _ => None,
        }
    };
    for x in 0..5 {
        for z in 0..5 {
            let d = deck(x, z);
            let m = if d.is_some() { "steel" } else if z == 0 || z == 4 { mats::ALU_RED } else { mats::ALU_WHITE };
            v.push(vx([x, 2, z], m, d));
        }
    }
    v.push(vx(FUEL_PORT, "steel", fuel_port_dev()));
    // 風よけ（前はガラス）と、後ろ・横の囲い
    for x in [1, 2, 3] {
        v.push(vx([x, 3, 4], "glass", None));
    }
    v.push(vx([0, 3, 4], mats::ALU_RED, None));
    v.push(vx([4, 3, 4], mats::ALU_RED, None));
    for x in [0, 4] {
        for z in [1, 2, 3] {
            v.push(vx([x, 3, z], mats::ALU_WHITE, None));
        }
    }
    for x in [1, 2, 3] {
        v.push(vx([x, 3, 0], mats::ALU_WHITE, None));
    }
    v.push(vx([2, 4, 0], mats::ALU_RED, None));
    // 操縦室の屋根（前と上はガラス、縁は金）
    for x in [0, 4] {
        for z in [1, 2, 3] {
            v.push(vx([x, 4, z], mats::ALU_WHITE, None));
        }
    }
    for x in [1, 3] {
        v.push(vx([x, 4, 0], mats::ALU_WHITE, None));
    }
    for x in [1, 2, 3] {
        v.push(vx([x, 4, 4], "glass", None));
    }
    for x in [1, 2, 3] {
        for z in [1, 2, 3] {
            v.push(vx([x, 5, z], "glass", None));
        }
    }
    for x in [0, 4] {
        for z in [1, 2, 3] {
            v.push(vx([x, 5, z], mats::ALU_GOLD, None));
        }
    }
    let gold: [Cell; 5] = [[0, 3, 4], [4, 3, 4], [2, 4, 0], [-1, 0, 2], [5, 0, 2]];
    for e in v.iter_mut() {
        if gold.contains(&e.0) && e.2.is_none() {
            e.1 = mats::ALU_GOLD.into();
        }
    }
    if boosters {
        // 多段式：前後のブースター（直す所ではない。最初から燃料入り）
        for side in BOOSTER_SIDES {
            v.push(booster_clamp(side));
            v.extend(booster_cells(side));
        }
    }
    // ひれ
    v.extend([vx([-1, 0, 2], mats::ALU_RED, None), vx([5, 0, 2], mats::ALU_RED, None), vx([2, 0, -1], mats::ALU_RED, None),
              vx([2, 0, 5], mats::ALU_RED, None), vx([-1, 1, 2], mats::ALU_WHITE, None), vx([5, 1, 2], mats::ALU_WHITE, None)]);
    if broken {
        v.retain(|e| !SHIP_HOLES.contains(&e.0) && !SHIP_THRUSTERS.contains(&e.0));
    }
    v
}

/// 給油車（船と同じ格子で作る）。legs：脚の (x, z) → いちばん下の段 y
pub fn cart_voxels(legs: &[((i64, i64), i64)]) -> Vec<Vox> {
    let mut v = vec![vx([8, 2, 1], "steel", dev("pipe", 2, Some("給油車の配管"), None)),
                     vx(CART_PUMP, "steel", dev("fuel_pump", 1, Some("燃料ポンプ"), Some(json!({"enabled": false}))))];
    for cell in [[10, 2, 0], [10, 2, 1], [10, 2, 2], [10, 3, 1]] {
        v.push(vx(cell, "steel", dev("tank", 2, Some("給油車のタンク"), Some(json!({"contents": {"fuel": 800.0}})))));
    }
    for x in 8..12 {
        for z in 0..3 {
            v.push(vx([x, 1, z], mats::ALU_ORANGE, None));
        }
    }
    for z in [0, 2] {
        v.push(vx([11, 2, z], mats::ALU_ORANGE, None));
    }
    for z in [0, 2] {
        v.push(vx([8, 2, z], mats::ALU_ORANGE, None));
    }
    for ((x, z), y0) in legs {
        let lo = (*y0).min(0);
        for y in lo..1 {
            v.push(vx([*x, y, *z], if y == lo { "rubber" } else { "steel" }, None));
        }
    }
    v
}

pub const CART_LEGS: [(i64, i64); 4] = [(8, 0), (11, 0), (8, 2), (11, 2)];

/// 旅立ちのロケット（エピローグ）
pub const ROCKET_SEAT: Cell = [1, 10, 1];
/// 胴の底の真ん中（打ち上げの軌道の基準）
pub const ROCKET_PIVOT: V3 = [1.5, 0.0, 1.5];
pub const BOOSTER_ACTS: [Cell; 2] = [[-1, 3, 1], [3, 3, 1]];

pub fn rocket_voxels() -> Vec<Vox> {
    let mut v = vec![];
    for x in 0..3 {
        for z in 0..3 {
            let edge = (x == 1) != (z == 1);
            let center = x == 1 && z == 1;
            if edge || center {
                v.push(vx([x, 0, z], "steel", dev("thruster", 2, Some("主エンジン"), None)));
            } else {
                v.push(vx([x, 0, z], "steel", None));
            }
            for y in [1, 2, 3] {
                v.push(vx([x, y, z], "steel", dev("tank", 2, Some("燃料タンク"), Some(json!({"contents": {"fuel": 800.0}})))));
            }
            for y in 4..10 {
                v.push(vx([x, y, z], if y == 6 { mats::ALU_RED } else { mats::ALU_WHITE }, None));
            }
            for y in [10, 11] {
                if [x, y, z] == ROCKET_SEAT {
                    v.push(vx(ROCKET_SEAT, "steel", dev("seat", 4, Some("ロケットの操縦席"), None)));
                } else if center {
                    continue; // 頭の上はあけておく
                } else if edge {
                    v.push(vx([x, y, z], "glass", None)); // 窓
                } else {
                    v.push(vx([x, y, z], mats::ALU_WHITE, None));
                }
            }
            v.push(vx([x, 12, z], mats::ALU_WHITE, None));
        }
    }
    v.push(vx([1, 13, 1], mats::ALU_RED, None));
    for (a, bxx, d) in [(BOOSTER_ACTS[0], -2, 1), (BOOSTER_ACTS[1], 4, 0)] {
        v.push(vx(a, "steel", dev("actuator", d, Some("ブースターの分離"), None)));
        v.push(vx([bxx, 0, 1], "steel", dev("thruster", 2, Some("ブースター"), None)));
        for y in 1..7 {
            v.push(vx([bxx, y, 1], mats::ALU_WHITE, None));
        }
        v.push(vx([bxx, 7, 1], mats::ALU_RED, None));
    }
    v
}

/// 脱出ポッド（3×3×3 の角を落とした形、オレンジと白、窓、記録の表示）
pub fn pod_voxels() -> Vec<Vox> {
    let mut v = vec![];
    for x in 0..3i64 {
        for y in 0..3i64 {
            for z in 0..3i64 {
                if [x, y, z].iter().filter(|c| **c == 0 || **c == 2).count() == 3 {
                    continue; // 角を落として丸く
                }
                let mut mat = if y == 1 { mats::ALU_ORANGE } else { mats::ALU_WHITE };
                if (x, y, z) == (1, 1, 2) {
                    mat = "glass";
                }
                if (x, y, z) == (1, 2, 0) {
                    continue;
                }
                v.push(vx([x, y, z], mat, None));
            }
        }
    }
    v.push(vx([1, 2, 0], "steel", dev("computer", 5, Some("ポッドの記録"), Some(json!({"display": {
        "text": "脱出ポッド 3号\n記録：ルミナス号から緊急分離\n着地：惑星ガイア", "face": 5, "width": 1.8,
        "color": [1.0, 0.8, 0.5], "background": [0.12, 0.05, 0.02, 0.92]}})))));
    v
}

pub const BEACON_SCRIPT: &str = r#""""救難ビーコン：起動すると救難信号を送り、ランプを点滅させる。"""


def tick(api):
    on = int(api.time * 2) % 2 == 0
    api.display("救難ビーコン\n" + ("● 送信中 SOS" if on else "○ 送信中 SOS"), width=1.4,
                color=(1.0, 0.35, 0.3) if on else (0.6, 0.25, 0.2), background=(0.08, 0.02, 0.02))
"#;

pub const POWER_SCRIPT: &str = r#""""観測基地の電源の状態表示

発電用の推進機2つが背中合わせ（反対向き）なので、燃えても推力は打ち消し合い、電気だけが残る。
バルブの開き具合で燃料の量（＝発電の量）が変わる。閉じると火が消える。
"""


def tick(api):
    p = api.power
    valves = api.devices("valve")
    lit = sum(1 for t in api.devices("thruster") if t.lit)
    fuel = sum(t.contents.get("fuel", 0) for t in api.devices("tank"))
    o = valves[0].open if valves else 0
    v = f"開 {o:.0%}" if o > 0 else "閉"
    api.display(f"観測基地 電源\nバルブ {v}　推進機 {lit}/2 燃焼中\n発電 {p['production'] / 1000:.1f} kW\n燃料 {fuel:.0f} kg",
                width=1.7, color=(1.0, 0.9, 0.5))
"#;

pub fn beacon_voxels() -> Vec<Vox> {
    let mut v = vec![];
    for x in 0..3 {
        for z in 0..3 {
            v.push(vx([x, 0, z], "rock", None));
        }
    }
    for y in [1, 2] {
        v.push(vx([1, y, 1], "steel", None));
    }
    v.push(vx([1, 3, 1], "steel", dev("battery", 2, Some("バッテリー"), None)));
    v.push(vx([1, 4, 1], "steel", dev("computer", 4, Some("救難ビーコン"), Some(json!({"script": "beacon.py", "display": {
        "text": "救難ビーコン\n（E で起動）", "face": 4, "width": 1.4, "color": [1, 0.8, 0.6], "background": [0.08, 0.02, 0.02, 0.9]}})))));
    v.push(vx([1, 5, 1], "aluminum", dev("antenna", 2, Some("アンテナ"), None)));
    v.push(vx([1, 6, 1], mats::ALU_RED, None));
    v
}

pub fn rock_voxels(seed: i64, w: i64, h: i64, d: i64) -> Vec<Vox> {
    let mut rng = Rng::new(seed);
    let mut v = vec![];
    for x in 0..w {
        for y in 0..h {
            for z in 0..d {
                let cx = (x as f64 - (w - 1) as f64 / 2.0) / w as f64;
                let cy = y as f64 / h as f64;
                let cz = (z as f64 - (d - 1) as f64 / 2.0) / d as f64;
                if cx * cx * 2.0 + cy * cy + cz * cz * 2.0 > 0.95 + rng.uniform(-0.15, 0.1) {
                    continue;
                }
                v.push(vx([x, y, z], "rock", None));
            }
        }
    }
    v
}

/// 観測基地の電源：タンク → バルブ（閉。E で 15% 開く）→ 配管 → 背中合わせの推進機 2 つ（発電用）＋バッテリー＋表示
pub fn power_voxels() -> Vec<Vox> {
    let mut v = vec![];
    for x in -1..7 {
        for z in -2..3 {
            v.push(vx([x, 0, z], "rock", None));
        }
    }
    let fuel = || Some(json!({"contents": {"fuel": 800.0}}));
    v.extend([
        vx([0, 1, 0], "steel", dev("tank", 2, Some("燃料タンク"), fuel())),
        vx([0, 2, 0], "steel", dev("tank", 2, Some("燃料タンク"), fuel())),
        vx([1, 1, 0], "steel", dev("valve", 0, Some("バルブ"), Some(json!({"open": 0.0, "set": 0.15})))),
        vx([2, 1, 0], "steel", dev("pipe", 0, None, None)),
        vx([3, 1, 0], "steel", dev("pipe", 0, None, None)),
        vx([3, 1, 1], "steel", dev("jet", 4, Some("発電用の推進機"), None)),
        vx([3, 1, -1], "steel", dev("jet", 5, Some("発電用の推進機"), None)),
        vx([5, 1, 0], "steel", dev("battery", 2, Some("基地のバッテリー"), Some(json!({"charge": 4.0e5})))),
        vx([5, 2, 0], "steel", dev("computer", 5, Some("電源の表示"), Some(json!({"script": "power.py", "running": true})))),
    ]);
    v
}

/// 格納庫の遮断機：台・柱・バッテリー・モーター（出力は +Z の面）、その先の横棒（+X へ）
pub fn gate_voxels() -> Vec<Vox> {
    let mut v = vec![];
    for x in -1..2 {
        for z in -1..2 {
            v.push(vx([x, 0, z], "rock", None));
        }
    }
    for y in [1, 2] {
        v.push(vx([0, y, 0], "steel", None));
    }
    v.push(vx([0, 3, 0], "steel", dev("battery", 2, Some("バッテリー"), None)));
    v.push(vx([0, 3, 1], "steel", dev("actuator", 4, Some("遮断機のモーター"), Some(json!({"preset": {"action": "rotate", "amount": 90.0, "speed": 40.0}})))));
    v.push(vx([0, 3, 2], mats::WOOD_RED, None));
    for x in 1..10 {
        v.push(vx([x, 3, 2], if (x / 2) % 2 == 0 { mats::WOOD_RED } else { mats::WOOD_WHITE }, None));
    }
    v
}

/// ホバーバイク（前 = +Z）。四隅が推進機で、その真上にバルブ
pub fn bike_voxels() -> Vec<Vox> {
    let mut v = vec![];
    let corners = [(0, 0), (2, 0), (0, 4), (2, 4)];
    for x in 0..3 {
        for z in 0..5 {
            if corners.contains(&(x, z)) {
                v.push(vx([x, 0, z], "steel", dev("jet", 2, Some("推進機"), None))); // 空気を吸うジェット（A-01）
            } else {
                v.push(vx([x, 0, z], mats::ALU_BLUE, None));
            }
        }
    }
    let name = |x, z| match (x, z) {
        (0, 0) => "後左",
        (2, 0) => "後右",
        (0, 4) => "前左",
        _ => "前右",
    };
    for (x, z) in corners {
        v.push(vx([x, 1, z], "steel", dev("valve", 2, Some(&format!("バルブ {}", name(x, z))), Some(json!({"open": 0.0})))));
    }
    let fuel = || Some(json!({"contents": {"fuel": 800.0}}));
    v.extend([
        vx([1, 1, 0], "steel", dev("pipe", 2, None, None)),
        vx([1, 1, 1], "steel", dev("tank", 2, Some("燃料タンク"), fuel())),
        vx([1, 1, 2], "steel", dev("seat", 4, Some("バイクの座席"), None)),
        vx([1, 1, 3], "steel", dev("tank", 2, Some("燃料タンク"), fuel())),
        vx([1, 1, 4], "steel", dev("pipe", 2, None, None)),
        vx([1, 2, 0], "steel", dev("battery", 2, Some("バッテリー"), None)),
        vx([1, 2, 4], "steel", dev("computer", 5, Some("バイクの制御"), Some(json!({"script": "bike.py", "blocks": "bike.blocks.json", "running": true})))),
        vx([1, 2, 3], "glass", None),
    ]);
    v
}

pub const SIGN_BG: [f64; 4] = [0.05, 0.07, 0.12, 0.93];

/// 看板：岩の台・柱・表示つきのコンピューター
pub fn sign_voxels(text: &str, width: f64, height: i64, color: V3, bg: [f64; 4]) -> Vec<Vox> {
    let mut v = vec![];
    for x in -1..2 {
        for z in -1..2 {
            v.push(vx([x, 0, z], "rock", None));
        }
    }
    for y in 1..=height {
        v.push(vx([0, y, 0], "steel", None));
    }
    v.push(vx([0, height + 1, 0], "steel", dev("computer", 5, Some("看板"),
        Some(json!({"display": {"text": text, "face": 5, "width": width, "color": color.to_vec(), "background": bg.to_vec()}})))));
    v
}

// ---------------------------------------------------------------------------
// 第3章：搬入クレーン
// ---------------------------------------------------------------------------
/// クレーンの先の荷物（風で落ちる）
pub const CRANE_CRATE: [Cell; 4] = [[4, 4, 1], [4, 4, 2], [5, 4, 1], [5, 4, 2]];

/// 台（7×7）・扉（モーターで回る板）・旋回クレーン・コンピューター。前 = +Z
pub fn crane_voxels() -> Vec<Vox> {
    let mut v = vec![];
    for x in -1..9i64 {
        for z in -2..5i64 {
            v.push(vx([x, 0, z], if (x + z).rem_euclid(2) == 1 { "steel" } else { "rock" }, None));
        }
    }
    v.extend([
        vx([0, 1, 3], "steel", dev("battery", 2, Some("バッテリー"), None)),
        vx([0, 1, 4], "steel", dev("battery", 2, Some("バッテリー"), None)),
        vx([-1, 1, 4], "glass", dev("solar_panel", 2, Some("太陽光パネル"), None)),
        vx([0, 2, 4], "steel", dev("computer", 5, Some("搬入の制御"), Some(json!({"script": "crane.py", "blocks": "crane.blocks.json"})))),
    ]);
    // 旋回クレーン：モーター（出力は上）→ 柱 → 腕（+X へ）→ 荷物
    v.push(vx([1, 1, 1], "steel", dev("actuator", 2, Some("クレーンの旋回"), Some(json!({"rot_speed": 45.0})))));
    for y in [2, 3, 4] {
        v.push(vx([1, y, 1], mats::ALU_ORANGE, None));
    }
    for x in 1..6 {
        v.push(vx([x, 5, 1], if x % 2 == 1 { mats::ALU_ORANGE } else { mats::WOOD_WHITE }, None));
    }
    v.push(vx([5, 4, 1], "steel", None));
    for c in CRANE_CRATE {
        if c != [5, 4, 1] {
            v.push(vx(c, "wood", None));
        }
    }
    // 扉：モーター（出力は上）→ 板（+Z へ 3 ブロック・高さ 3）
    v.push(vx([7, 1, -2], "steel", dev("actuator", 2, Some("扉のモーター"), Some(json!({"rot_speed": 60.0})))));
    for y in [2, 3, 4] {
        for z in [-2, -1, 0] {
            v.push(vx([7, y, z], if y == 2 { mats::ALU_RED } else { mats::ALU_WHITE }, None));
        }
    }
    v
}

// ---------------------------------------------------------------------------
// 第6章：工場
// ---------------------------------------------------------------------------
/// キンギのドローンが切る配管
pub const FACTORY_CUT: Cell = [6, 1, 2];

pub fn factory_voxels() -> Vec<Vox> {
    let mut v = vec![];
    for x in -1..10i64 {
        for z in -1..5i64 {
            v.push(vx([x, 0, z], if (x + z).rem_euclid(3) != 0 { "rock" } else { "steel" }, None));
        }
    }
    v.extend([
        vx([2, 1, 2], "steel", dev("refiner", 4, Some("精錬機"), None)),
        vx([2, 1, 1], "steel", dev("pipe", 2, Some("配管"), None)),
        vx([2, 1, 0], "steel", dev("fabricator", 4, Some("加工機"), None)),
        vx([3, 1, 2], "steel", dev("pipe", 2, Some("配管"), None)),
        vx([4, 1, 2], "steel", dev("valve", 2, Some("燃料のバルブ"), Some(json!({"open": 0.0})))),
        vx([5, 1, 2], "steel", dev("pipe", 2, Some("配管"), None)),
        vx([6, 1, 2], "steel", dev("pipe", 2, Some("配管"), None)),
        vx([7, 1, 2], "steel", dev("pipe", 2, Some("配管"), None)),
        vx([8, 1, 2], "steel", dev("tank", 2, Some("燃料タンク"), Some(json!({"contents": {}})))),
        vx([0, 1, 0], "steel", dev("battery", 2, Some("バッテリー"), None)),
        vx([0, 1, 1], "steel", dev("battery", 2, Some("バッテリー"), None)),
        vx([0, 1, 4], "steel", dev("computer", 4, Some("工場の表示"), Some(json!({"script": "factory.py", "running": true})))),
    ]);
    for x in [2, 3, 4, 5, 6] {
        v.push(vx([x, 1, 4], "glass", dev("solar_panel", 2, Some("太陽光パネル"), None)));
    }
    v
}

pub const FACTORY_SCRIPT: &str = r#""""工場の状態の表示（精錬機・加工機の中身、燃料タンク）。"""


def tick(api):
    st = {}
    for d in api.devices("processor"):
        st[d.name] = d.state.get("store", {})
    tank = sum(t.contents.get("fuel", 0) for t in api.devices("tank"))
    r = st.get("精錬機", {})
    f = st.get("加工機", {})
    names = {"ore": "鉄鉱石", "sulfur": "硫黄鉱石", "iron": "鉄", "silica": "ケイ砂", "fuel": "燃料", "parts": "機械部品"}
    def fmt(s):
        return "、".join(f"{names.get(k, k)} {v:.0f}" for k, v in s.items() if v >= 0.5) or "空"
    api.display(f"工場\n精錬機：{fmt(r)}\n加工機：{fmt(f)}\n燃料タンク：{tank:.0f}", width=2.4,
                color=(1.0, 0.92, 0.6))
"#;

/// キンギの偵察ドローン（黒と赤。シナリオが動かす：物理では動かない）
pub fn kdrone_voxels() -> Vec<Vox> {
    let mut v = vec![];
    for x in -1..2 {
        for z in -1..2 {
            v.push(vx([x, 0, z], "steel", None));
        }
    }
    v[4] = vx([0, 0, 0], "steel", dev("battery", 2, Some("バッテリー"), None));
    v.push(vx([0, 1, 0], mats::ALU_RED, None));
    v.push(vx([0, 0, 2], "glass", None));
    for (dx, dz) in [(1, 1), (-1, 1), (1, -1), (-1, -1)] {
        v.push(vx([dx * 2, 0, dz * 2], "steel", None));
    }
    v
}
