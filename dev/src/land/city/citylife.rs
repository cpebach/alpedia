//! 街の暮らし：内装のある建物（店・不動産屋・住宅）、NPC、通貨（クレジット）と取引、家（購入・賃貸・収納箱・ベッド）。
//!
//! - 建物・NPC は街の生成（cities.rs）から呼ばれ、街のローカル座標で作る（街の seed から毎回同じ）。
//! - 取引はサバイバルだけ。値段は街の地域（平地・海辺・火山・軌道・辺境）で変わる。
//! - 保存：world.json の "economy"（家の持ち主・賃貸の期限・収納箱の中身・自宅）。所持金はプレイヤーの所持品 "credits"。
//!   経済の状態は world.settings["economy"] をそのまま読み書きする（元は同じ辞書を持ち続けていた）。

use indexmap::IndexMap;

use crate::core::world::World;
use crate::util::rng::Rng;
use crate::util::v3::{M3, V3};
use crate::util::val::{json, obj_mut};
use crate::util::{Dict, Val, ValExt};

use super::cities::CityManager;
use super::types::*;
use super::util::*;

pub const CURRENCY: &str = "credits";
pub const BASE: [(&str, f64); 24] = [("ore", 1.0), ("sulfur", 1.2), ("rich_ore", 3.0), ("water", 0.2), ("fuel", 0.8), ("iron", 2.4), ("silica", 1.5),
    ("parts", 16.0), ("electronics", 40.0), ("bauxite", 1.1), ("aluminum", 3.2), ("copper_ore", 1.3), ("copper", 3.0), ("limestone", 0.7),
    ("cement", 1.1), ("stone", 0.4), ("soil", 0.3), ("clay", 0.6), ("wood", 1.2), ("plant", 0.5), ("cloth", 2.0), ("latex", 1.5), ("rubber", 3.0), ("glass", 2.2)];
pub const BUY_SPREAD: f64 = 1.10;
pub const SELL_SPREAD: f64 = 0.90;

/// 地域：(id, 名前, 値段の倍率, 部屋の値段, 説明)
pub struct Region {
    pub id: &'static str,
    pub name: &'static str,
    pub mult: &'static [(&'static str, f64)],
    pub home: f64,
    pub note: &'static str,
}

pub const REGIONS: [Region; 7] = [
    Region { id: "plain", name: "平地の街", mult: &[], home: 400.0, note: "どれもふつうの値段" },
    Region { id: "coast", name: "海辺の街", mult: &[("fuel", 0.5), ("water", 0.3), ("sulfur", 1.3)], home: 450.0,
             note: "燃料と水が安い（海の水から作れるので）。硫黄は高め" },
    Region { id: "volcano", name: "火山の街", mult: &[("sulfur", 0.4), ("fuel", 0.85), ("iron", 1.15), ("parts", 1.1)], home: 300.0,
             note: "硫黄がとても安い。鉄と部品は高め" },
    Region { id: "orbit", name: "軌道都市", mult: &[("ore", 0.6), ("sulfur", 0.6), ("rich_ore", 0.6), ("fuel", 3.0), ("water", 3.0), ("parts", 1.3),
             ("iron", 0.7), ("silica", 0.7)], home: 900.0, note: "鉱石は安いが、燃料と水がとても高い" },
    Region { id: "frontier", name: "辺境の基地", mult: &[("rich_ore", 0.6), ("fuel", 1.8), ("water", 2.0), ("parts", 1.2), ("ore", 0.9), ("iron", 0.9)],
             home: 350.0, note: "星鉱石が安い。燃料と水が高い" },
    Region { id: "metro", name: "大都市", mult: &[("electronics", 0.9), ("parts", 0.95), ("fuel", 1.2), ("water", 1.3), ("ore", 0.9)], home: 800.0,
             note: "電子部品が手に入りやすい。燃料と水は高め。部屋は高い" },
    Region { id: "works", name: "工業地帯", mult: &[("iron", 0.85), ("parts", 0.8), ("electronics", 0.8), ("ore", 1.15), ("sulfur", 1.15),
             ("rich_ore", 1.1)], home: 350.0, note: "鉄・部品・電子部品が安い。鉱石は高く売れる" },
];

pub fn role_name(role: &str) -> &'static str {
    match role {
        "trader" => "商人",
        "estate" => "不動産屋",
        "citizen" => "住民",
        "dept" => "百貨店の店員",
        "foreman" => "班長",
        "worker" => "作業員",
        _ => "住民",
    }
}

pub const FIRST: [&str; 16] = ["カイ", "ユナ", "レン", "ミオ", "ジン", "サラ", "トウマ", "リコ", "ノア", "エマ", "ケン", "アヤ", "ルカ", "ハル", "ニナ", "ゼン"];
pub const LAST: [&str; 10] = ["-07", "・K", "・ゼロ", "・ネオ", "-X", "・ブルー", "・V", "-22", "・シン", ""];
pub const STARTER_CREDITS: f64 = 200.0;

/// 小数 2 桁に丸める
pub fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

pub fn region_info(city: &City) -> &'static Region {
    REGIONS.iter().find(|r| r.id == city.region).unwrap_or(&REGIONS[0])
}

/// 鉱山で採れる鉱石（街ごとに決まっている。火山のそばは硫黄、月・小惑星・辺境は星鉱石。X-82）
pub fn mine_ore(city: &City) -> &'static str {
    match city.region.as_str() {
        "volcano" => "sulfur",
        "frontier" | "orbit" => "rich_ore",
        _ => ["ore", "bauxite", "copper_ore", "limestone"][rng_of(&format!("ore|{}", city.id)).integers(0, 4) as usize],
    }
}

/// 鉱石の名前（住民の話・地図で使う）
pub fn ore_name(ore: &str) -> &'static str {
    match ore {
        "sulfur" => "硫黄鉱石",
        "rich_ore" => "星鉱石",
        "bauxite" => "ボーキサイト",
        "copper_ore" => "銅鉱石",
        "limestone" => "石灰石",
        _ => "鉄鉱石",
    }
}

fn mult_of(r: &Region, res: &str) -> f64 {
    r.mult.iter().find(|(k, _)| *k == res).map_or(1.0, |x| x.1)
}

/// {資源: (買値, 売値)}（1単位あたり）。街ごとに少しだけばらつく（毎回同じ）
pub fn prices(city: &mut City) -> IndexMap<String, (f64, f64)> {
    if let Some(p) = &city.prices_cache {
        return p.clone();
    }
    let out = prices_of(city);
    city.prices_cache = Some(out.clone());
    out
}

/// prices の覚えを使わない版
pub fn prices_of(city: &City) -> IndexMap<String, (f64, f64)> {
    let mut rng = rng_of(&format!("prices|{}", city.id));
    let reg = region_info(city);
    let mut out = IndexMap::new();
    for (res, v) in BASE {
        let base = v * mult_of(reg, res) * rng.uniform(0.93, 1.07);
        out.insert(res.to_string(), (round2(base * BUY_SPREAD), round2(base * SELL_SPREAD)));
    }
    out
}

/// 部屋の格：(値段の倍率, 説明)
pub fn grade(g: &str) -> (f64, &'static str) {
    match g {
        "station" => (2.2, "駅近"),
        "view" => (7.0, "高層階・眺望"),
        _ => (1.0, ""),
    }
}

pub fn home_price(city: &City, home: &Home) -> f64 {
    let mut rng = rng_of(&format!("home|{}", home.id));
    let mult = grade(&home.grade).0;
    (round_i(region_info(city).home * mult * rng.uniform(0.8, 1.2) / 10.0) * 10) as f64
}

pub const RENT_SECONDS: f64 = 3600.0;
pub const RENT_RATE: f64 = 0.1;

pub fn rent_price(city: &City, home: &Home) -> f64 {
    round_i(home_price(city, home) * RENT_RATE) as f64
}

// ---------------------------------------------------------------------------
// 内装のある建物
// ---------------------------------------------------------------------------
pub const WALL: V3 = [0.3, 0.31, 0.37];
pub const FURN: V3 = [0.42, 0.4, 0.45];
pub const WOOD: V3 = [0.45, 0.32, 0.22];
pub const H_IN: f64 = 3.4;
pub const T: f64 = 0.25;
pub const DOOR_W: f64 = 1.6;
pub const DOOR_H: f64 = 2.6;

/// 部屋のベッド（ベッドのブロック。data の home：買う・借りると使える）
pub fn bed_dev(hid: &str) -> Val {
    json!({"def": "bed", "name": "ベッド", "state": {"data": {"home": hid}}})
}

pub fn sign(role: &str) -> V3 {
    match role {
        "trader" => [1.0, 0.7, 0.15],
        "estate" => [0.3, 1.0, 0.5],
        "home" => [0.1, 0.95, 1.0],
        "dept" => [1.0, 0.3, 0.7],
        "factory" => [1.0, 0.55, 0.1],
        _ => [1.0, 1.0, 1.0],
    }
}

fn at(base: V3, fr: &M3, x: f64, u: f64, z: f64) -> V3 {
    add(add(madd(base, fr[1], u), scl(fr[0], x)), scl(fr[2], z))
}

/// 中が空いた箱（壁・天井）。doors：前（+z）の壁の扉の位置。partitions：仕切り壁の x 座標。屋根の上を返す
#[allow(clippy::too_many_arguments)]
pub fn walls(city: &mut City, base: V3, fr: M3, w: f64, d: f64, b: i64, doors: &[f64], partitions: &[f64], kind: &str) -> V3 {
    let [x, u, z] = fr;
    let ht = H_IN + 0.3;
    let (hw, hd) = (w / 2.0, d / 2.0);
    city.add(sub(madd(base, u, ht / 2.0), scl(z, hd - T / 2.0)), fr, [hw, ht / 2.0, T / 2.0], WALL, None, true, b, kind);
    for s in [-1.0, 1.0] {
        city.add(add(madd(base, u, ht / 2.0), scl(x, s * (hw - T / 2.0))), fr, [T / 2.0, ht / 2.0, hd - T], WALL, None, true, b, kind);
    }
    for px in partitions {
        city.add(add(madd(base, u, ht / 2.0), scl(x, *px)), fr, [T / 2.0, ht / 2.0, hd - T], WALL, None, true, b, kind);
    }
    let mut xs = doors.to_vec();
    xs.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let mut edges = vec![-hw];
    for dx in &xs {
        edges.push(dx - DOOR_W / 2.0);
        edges.push(dx + DOOR_W / 2.0);
    }
    edges.push(hw);
    for k in (0..edges.len()).step_by(2) {
        let (a, c) = (edges[k], edges[k + 1]);
        if c - a > 0.05 {
            city.add(add(add(madd(base, u, ht / 2.0), scl(x, (a + c) / 2.0)), scl(z, hd - T / 2.0)), fr, [(c - a) / 2.0, ht / 2.0, T / 2.0], WALL,
                     None, true, b, kind);
        }
    }
    for dx in &xs {
        city.add(add(add(madd(base, u, DOOR_H + (ht - DOOR_H) / 2.0), scl(x, *dx)), scl(z, hd - T / 2.0)), fr,
                 [DOOR_W / 2.0, (ht - DOOR_H) / 2.0, T / 2.0], WALL, None, true, b, kind);
        if city.kind == "surface" {
            city.add(add(add(madd(base, u, DOOR_H / 2.0), scl(x, *dx)), scl(z, hd - T / 2.0)), fr, [DOOR_W / 2.0, DOOR_H / 2.0, T / 2.0],
                     [0.45, 0.36, 0.27], None, false, b, "door");
        }
    }
    city.add(madd(base, u, ht + 0.15), fr, [hw, 0.15, hd], WALL, None, true, b, "wall");
    madd(base, u, ht + 0.3)
}

pub fn light(city: &mut City, base: V3, fr: M3, x: f64, z: f64, b: i64, col: V3) {
    city.add(at(base, &fr, x, H_IN - 0.05, z), fr, [0.6, 0.03, 0.3], col, Some(col), false, b, "neon");
}

pub const LIGHT_COL: V3 = [0.9, 0.95, 1.0];

/// 店（商人）・不動産屋：中にカウンターと NPC。walls=false：既にある建物の中に置く。屋根の上（壁を作ったとき）を返す
#[allow(clippy::too_many_arguments)]
pub fn build_shop(city: &mut City, rng: &mut Rng, base: V3, fr: M3, w: f64, d: f64, b: i64, role: &str, with_walls: bool) -> Option<V3> {
    let top = with_walls.then(|| {
        let top = walls(city, base, fr, w, d, b, &[0.0], &[], "wall");
        signboard(city, base, fr, (w / 2.0 - 0.3).min(2.2), d / 2.0, DOOR_H + 0.55, b, role);
        top
    });
    furnish_shop(city, rng, base, fr, w, d, b, role, H_IN);
    top
}

/// 店の看板（扉の上の光る板）と、扉の前の光る敷物。front：真ん中から壁の外の面まで、h：看板の真ん中の高さ
#[allow(clippy::too_many_arguments)]
pub fn signboard(city: &mut City, base: V3, fr: M3, half: f64, front: f64, h: f64, b: i64, role: &str) {
    let [_, u, z] = fr;
    let sc = sign(role);
    city.add(madd(madd(base, u, h), z, front + 0.08), fr, [half, 0.3, 0.06], sc, Some(sc), false, b, "sign");
    city.add(madd(madd(base, u, 0.02), z, front + 0.6), fr, [DOOR_W / 2.0, 0.02, 0.5], scl(sc, 0.6), Some(scl(sc, 0.6)), false, b, "neon");
}

/// 店の中：カウンター・棚・明かり・店員。w, d：壁の外の面までの大きさ（壁の厚さは T）、ceil：天井の高さ
#[allow(clippy::too_many_arguments)]
pub fn furnish_shop(city: &mut City, rng: &mut Rng, base: V3, fr: M3, w: f64, d: f64, b: i64, role: &str, ceil: f64) {
    let [x, u, z] = fr;
    let hd = d / 2.0;
    let sc = sign(role);
    let cz = -hd + 1.7;
    city.add(madd(madd(base, u, 0.55), z, cz), fr, [w / 2.0 - T - 0.6, 0.55, 0.3], if role == "estate" { WOOD } else { FURN }, None, true, b,
             "furn");
    for s in [-1.0, 1.0] {
        city.add(madd(madd(base, u, 1.3), x, s * (w / 2.0 - T - 0.25)), fr, [0.22, 1.0, hd - 1.2], scl(FURN, 0.8), None, true, b, "furn");
        for yy in [0.8, 1.5, 2.2] {
            city.add(madd(madd(base, u, yy), x, s * (w / 2.0 - T - 0.48)), fr, [0.03, 0.02, hd - 1.3], scl(sc, 0.8), Some(scl(sc, 0.8)), false, b,
                     "neon");
        }
    }
    city.add(madd(base, u, ceil - 0.05), fr, [0.6, 0.03, 0.3], LIGHT_COL, Some(LIGHT_COL), false, b, "neon");
    add_npc(city, rng, role, madd(base, z, cz - 0.9), z, u, b, 0.0);
}

/// 住宅（何部屋か横に並ぶ）。部屋ごとに扉・ベッド・収納箱・明かり。屋根の上を返す
pub fn build_housing(city: &mut City, rng: &mut Rng, base: V3, fr: M3, w: f64, d: f64, b: i64) -> V3 {
    let _ = rng;
    let [x, u, z] = fr;
    let n = if w >= 8.5 { 3 } else { 2 };
    let rw = w / n as f64;
    let xs: Vec<f64> = (0..n).map(|k| -w / 2.0 + rw * (k as f64 + 0.5)).collect();
    let parts: Vec<f64> = (1..n).map(|k| -w / 2.0 + rw * k as f64).collect();
    let top = walls(city, base, fr, w, d, b, &xs, &parts, "wall");
    let hd = d / 2.0;
    for cx in xs {
        let hid = format!("{}-h{}", city.id, city.homes.len());
        let bed = city.add(add(add(madd(base, u, 0.25), scl(x, cx - rw / 2.0 + T + 0.55)), scl(z, -hd + T + 1.05)), fr, [0.5, 0.25, 1.0],
                           [0.3, 0.35, 0.7], None, true, b, "furn");
        city.parts[bed].dev = Some(bed_dev(&hid));
        let chest = city.add(add(add(madd(base, u, 0.4), scl(x, cx + rw / 2.0 - T - 0.45)), scl(z, -hd + T + 0.35)), fr, [0.4, 0.4, 0.3], WOOD,
                             None, true, b, "furn");
        city.parts[chest].tag = Some(Tag::Chest(hid.clone()));
        light(city, base, fr, cx, 0.0, b, [1.0, 0.85, 0.6]);
        let sc = sign("home");
        city.add(add(add(madd(base, u, DOOR_H + 0.25), scl(x, cx)), scl(z, hd + 0.07)), fr, [0.35, 0.12, 0.05], sc, Some(sc), false, b, "sign");
        let name = format!("{} {}号室", city.name, city.homes.len() + 1);
        city.homes.push(Home { id: hid, name, bld: b, door: add(add(base, scl(x, cx)), scl(z, hd + 1.2)), grade: "normal".into(), inside: None });
    }
    top
}

// ---------------------------------------------------------------------------
// NPC
// ---------------------------------------------------------------------------
pub fn talk_lines(set: &str) -> &'static [&'static str] {
    match set {
        "trader" => &["いらっしゃい。{note}。", "ここは{region}だからね。{note}。", "鉱石を精錬して持ってくれば、高く買い取るよ。"],
        "estate" => &["{city}の部屋、空いてるよ。買ってもいいし、1時間だけ借りてもいい。", "部屋には収納箱とベッドが付いてる。"],
        "dept" => &["いらっしゃいませ。百貨店はいい品をそろえております。", "ときどき大きな値下げをしております。町の噂に耳を澄ましてみては？",
                    "お値段は少々張りますが、どの品もすぐにお渡しできます。"],
        "metro" => &["駅の近くの部屋は高いけど、電車ですぐどこへでも行けるよ。", "いちばん高いビルの上の階に住めるらしいよ。眺めは最高だろうね。",
                     "百貨店はあちこちのビルに入ってるよ。郊外にもあるんだ。",
                     "大都市の不動産屋では、工場や鉱山、農場も買えるんだって。持っていると勝手に稼いでくれる。",
                     "工業地帯の工場で働けば、すぐにお金がもらえるよ。", "{region}だからね。{note}。"],
        "foreman" => &["今日も現場は忙しいよ。", "仕事が欲しければサバイバルで来な。"],
        "worker" => &["置き場の番号を間違えると、班長にしかられるよ。", "プレス機は赤、溶接機は青、検査装置は黄色だ。",
                      "急いで運ぶと、班長がおまけをくれるよ。", "工場の持ち主になれば、黙っていても部品が届くらしい。"],
        _ => &["軌道都市じゃ燃料がとても高く売れるらしいよ。", "火山の街は硫黄が安いんだって。", "海辺の街なら燃料が安く買えるよ。",
               "月や小惑星の基地は星鉱石が安いらしい。", "このあたりは{region}。{note}。", "部屋を持ってると、荷物を預けておけるよ。",
               "ベッドで休むと、そこが自宅になる。M キーで自宅の目印が出せるよ。", "ネオンの線は段差の目印だよ。気をつけて。"],
    }
}

/// NPC を足す（wander は呼ぶ前に乱数から決める。元の引数の評価の順と同じ）
#[allow(clippy::too_many_arguments)]
pub fn add_npc(city: &mut City, rng: &mut Rng, role: &str, pos: V3, face: V3, up: V3, b: i64, wander: f64) -> usize {
    let nid = format!("{}-n{}", city.id, city.npcs.len());
    let name = format!("{}{}", FIRST[rng.integers(0, 16) as usize], LAST[rng.integers(0, 10) as usize]);
    let col = [0.2 + rng.uniform(0.0, 0.25), 0.22 + rng.uniform(0.0, 0.25), 0.28 + rng.uniform(0.0, 0.25)];
    let visor = [[1.0, 0.2, 0.75], [0.1, 0.95, 1.0], [1.0, 0.8, 0.15], [0.3, 1.0, 0.5]][rng.integers(0, 4) as usize];
    let phase = rng.uniform(0.0, 2.0 * std::f64::consts::PI);
    let speed = rng.uniform(0.25, 0.45);
    let talk = rng.integers(0, 100);
    city.npcs.push(Npc {
        id: nid,
        name,
        role: role.into(),
        pos,
        face,
        up,
        bld: b,
        color: col,
        visor,
        wander,
        phase,
        speed,
        talk,
        talk_set: role.into(),
        gossip: false,
        inside: None,
    });
    city.npcs.len() - 1
}

/// NPC の世界座標の足元・前向き・上向き（住民はゆっくり円を描いて歩く）
pub fn npc_pose(city: &City, npc: &Npc, t: f64) -> (V3, V3, V3) {
    let (mut p, mut f, up) = (npc.pos, npc.face, npc.up);
    if npc.wander > 0.0 {
        let side = cross(up, f);
        let a = npc.phase + t * npc.speed / npc.wander;
        p = add(p, scl(add(scl(f, a.cos()), scl(side, a.sin())), npc.wander));
        f = add(scl(f, -a.sin()), scl(side, a.cos()));
    }
    let r = &city.r;
    (city.to_world(p), crate::util::v3::mv(r, f), crate::util::v3::mv(r, up))
}

pub fn npc_alive(city: &City, npc: &Npc) -> bool {
    if city.fallen {
        return false;
    }
    npc.bld < 0 || city.state().get(npc.bld as usize).map_or(true, |s| *s < 2)
}

pub const NPC_HALF: V3 = [0.3, 0.9, 0.22];

/// 当たり判定・視線用の箱（中心・軸・半分の大きさ）
pub fn npc_box(city: &City, npc: &Npc, t: f64) -> (V3, M3, V3) {
    let (p, f, up) = npc_pose(city, npc, t);
    let side = cross(up, f);
    (madd(p, up, NPC_HALF[1]), [side, up, f], NPC_HALF)
}

/// 話す言葉。tip：情報通のうわさ（metro::tip の結果）
pub fn talk_line(city: &City, npc: &mut Npc, tip: Option<Option<String>>) -> String {
    let info = region_info(city);
    if city.stype == "mine" && npc.talk % 2 == 0 {
        npc.talk += 1;
        return format!("この山では{}が採れるんだ。坑道の壁を掘ってみな。", ore_name(mine_ore(city)));
    }
    if npc.gossip {
        if let Some(tip) = tip {
            if let Some(t) = tip {
                return t;
            }
            if npc.talk % 2 == 0 {
                npc.talk += 1;
                return "最近は百貨店の大きな値下げの話は聞かないね。またあとで聞いてみて。".into();
            }
        }
    }
    let set = if npc.talk_set.is_empty() { npc.role.as_str() } else { npc.talk_set.as_str() };
    let lines = talk_lines(set);
    let k = npc.talk.rem_euclid(lines.len() as i64) as usize;
    npc.talk += 1;
    lines[k].replace("{note}", info.note).replace("{region}", info.name).replace("{city}", &city.name)
}

// ---------------------------------------------------------------------------
// 経済（取引・家）。状態は world.settings["economy"]
// ---------------------------------------------------------------------------

/// world.settings["economy"]（無ければ作る）
pub fn eco_state(world: &mut World) -> &mut Dict {
    let st = obj_mut(&mut world.settings, "economy");
    obj_mut(st, "homes");
    obj_mut(st, "storage");
    st
}

pub fn credits(world: &World) -> f64 {
    world.player().inventory.get(CURRENCY).copied().unwrap_or(0.0)
}

pub fn add_credits(world: &mut World, v: f64) {
    let inv = &mut world.player_mut().inventory;
    let cur = inv.get(CURRENCY).copied().unwrap_or(0.0);
    inv.insert(CURRENCY.into(), round2(cur + v));
}

fn inv_add(world: &mut World, res: &str, v: f64) {
    let inv = &mut world.player_mut().inventory;
    let cur = inv.get(res).copied().unwrap_or(0.0);
    inv.insert(res.into(), cur + v);
}

/// 取引を政治に記録する（元は world.politics を探していて、いつも記録されていなかった。ここでは記録する）
pub fn politics_trade(world: &mut World, cm: &CityManager, ci: usize, value: f64) {
    super::politics::record_trade(world, cm, &cm.cities[ci], value);
}

/// 店から買う
pub fn buy(world: &mut World, cm: &mut CityManager, ci: usize, res: &str, amount: f64) -> String {
    if world.creative() {
        return "クリエイティブでは取引はありません".into();
    }
    let Some(&(buyp, _)) = prices(&mut cm.cities[ci]).get(res) else { return "その品物は扱っていません".into() };
    let amount = amount.min(if buyp > 0.0 { credits(world) / buyp } else { 0.0 }).floor();
    if amount <= 0.0 {
        return "クレジットが足りません".into();
    }
    let cost = round2(buyp * amount);
    add_credits(world, -cost);
    politics_trade(world, cm, ci, cost);
    inv_add(world, res, amount);
    format!("{} {:.0} を {:.1} クレジットで買いました", world.registry.res_name(res), amount, cost)
}

pub fn sell(world: &mut World, cm: &mut CityManager, ci: usize, res: &str, amount: f64) -> String {
    if world.creative() {
        return "クリエイティブでは取引はありません".into();
    }
    let Some(&(_, sellp)) = prices(&mut cm.cities[ci]).get(res) else { return "その品物は扱っていません".into() };
    let have = world.player().inventory.get(res).copied().unwrap_or(0.0);
    let amount = amount.min(have).floor();
    if amount <= 0.0 {
        return format!("{} を持っていません", world.registry.res_name(res));
    }
    inv_add(world, res, -amount);
    let gain = round2(sellp * amount);
    add_credits(world, gain);
    politics_trade(world, cm, ci, gain);
    format!("{} {:.0} を {:.1} クレジットで売りました", world.registry.res_name(res), amount, gain)
}

/// 都市が滅びた：その都市の部屋は持ち主なしに。収納箱の中身は不動産屋が預かる
pub fn city_fallen(world: &mut World, city: &City) {
    let mut lost = vec![];
    {
        let st = eco_state(world);
        for h in &city.homes {
            let boxv = st.get_mut("storage").and_then(|s| s.as_object_mut()).and_then(|s| s.shift_remove(&h.id));
            if let Some(Val::Object(bx)) = boxv {
                let esc = obj_mut(st, "escrow");
                for (k, v) in bx {
                    let cur = esc.f(&k, 0.0);
                    esc.insert(k, Val::from(cur + crate::util::val::as_f64(&v).unwrap_or(0.0)));
                }
            }
            let had = st.get_mut("homes").and_then(|s| s.as_object_mut()).and_then(|s| s.shift_remove(&h.id));
            if had.as_ref().map_or(false, crate::util::val::truthy) {
                lost.push(h.name.clone());
            }
            if st.get("home").and_then(|v| v.as_str()) == Some(h.id.as_str()) {
                st.insert("home".into(), Val::Null);
            }
        }
    }
    if !lost.is_empty() {
        world.message(&format!("部屋を失いました：{}（収納箱の中身は不動産屋が預かっています）", lost.join("、")));
    }
}

pub fn claim_escrow(world: &mut World) -> String {
    let esc: Dict = eco_state(world).get("escrow").and_then(|v| v.as_object()).cloned().unwrap_or_default();
    if esc.is_empty() {
        return "預かり品はありません".into();
    }
    let mut amounts: IndexMap<String, f64> = IndexMap::new();
    for (k, v) in &esc {
        let x = crate::util::val::as_f64(v).unwrap_or(0.0);
        inv_add(world, k, x);
        amounts.insert(k.clone(), x);
    }
    let txt = world.registry.res_text(amounts.iter(), "、");
    eco_state(world).insert("escrow".into(), json!({}));
    format!("預かり品を受け取りました：{txt}")
}

/// world.settings["economy"] を読む（無ければ None）
pub fn eco_ro(world: &World) -> Option<&Dict> {
    world.settings.get("economy").and_then(|v| v.as_object())
}

/// None（空き）/ "own" / "rent"（期限内）/ "expired"
pub fn home_status(world: &World, hid: &str) -> Option<&'static str> {
    let h = eco_ro(world)?.get("homes").and_then(|h| h.get(hid))?;
    if !crate::util::val::truthy(h) {
        return None;
    }
    if h.s("mode", "") == "own" {
        return Some("own");
    }
    Some(if h.f("until", 0.0) > world.time { "rent" } else { "expired" })
}

pub fn city_of_home<'a>(cm: &'a CityManager, hid: &str) -> Option<&'a City> {
    cm.cities.iter().find(|c| hid.starts_with(&format!("{}-h", c.id)))
}

pub fn can_use(world: &World, cm: &CityManager, hid: &str) -> bool {
    if city_of_home(cm, hid).map_or(false, |c| c.fallen) {
        return false;
    }
    world.creative() || matches!(home_status(world, hid), Some("own") | Some("rent"))
}

pub fn rent_left(world: &World, hid: &str) -> f64 {
    let until = eco_ro(world).and_then(|e| e.get("homes")).and_then(|h| h.get(hid)).map_or(0.0, |h| h.f("until", 0.0));
    (until - world.time).max(0.0)
}

fn set_default_home(world: &mut World, hid: &str) {
    let st = eco_state(world);
    if !st.contains_key("home") {
        st.insert("home".into(), Val::from(hid));
    }
}

pub fn buy_home(world: &mut World, city: &City, home: &Home) -> String {
    if world.creative() {
        return "クリエイティブでは部屋は買わなくても使えます".into();
    }
    if home_status(world, &home.id) == Some("own") {
        return "もうあなたの部屋です".into();
    }
    let price = home_price(city, home);
    if credits(world) < price {
        return format!("クレジットが足りません（{price:.0} 必要）");
    }
    add_credits(world, -price);
    obj_mut(eco_state(world), "homes").insert(home.id.clone(), json!({"mode": "own"}));
    set_default_home(world, &home.id);
    format!("{} を {price:.0} クレジットで買いました（ベッドで休むと自宅になります）", home.name)
}

pub fn rent_home(world: &mut World, city: &City, home: &Home) -> String {
    if world.creative() {
        return "クリエイティブでは部屋は借りなくても使えます".into();
    }
    if home_status(world, &home.id) == Some("own") {
        return "もうあなたの部屋です".into();
    }
    let price = rent_price(city, home);
    if credits(world) < price {
        return format!("クレジットが足りません（{price:.0} 必要）");
    }
    add_credits(world, -price);
    let t = world.time;
    let until = eco_state(world).get("homes").and_then(|h| h.get(&home.id)).map_or(0.0, |h| h.f("until", 0.0));
    let start = t.max(until);
    obj_mut(eco_state(world), "homes").insert(home.id.clone(), json!({"mode": "rent", "until": start + RENT_SECONDS}));
    set_default_home(world, &home.id);
    let left = (start + RENT_SECONDS - t) / 60.0;
    format!("{} を {price:.0} クレジットで借りました（残り {left:.0} 分）", home.name)
}

/// 手持ち → 収納箱（amount < 0 で 収納箱 → 手持ち）
pub fn store(world: &mut World, hid: &str, res: &str, amount: f64) -> bool {
    let inv_have = world.player().inventory.get(res).copied().unwrap_or(0.0);
    let box_have = eco_state(world).get("storage").and_then(|s| s.get(hid)).map_or(0.0, |b| b.f(res, 0.0));
    let (src_have, to_box) = if amount > 0.0 { (inv_have, true) } else { (box_have, false) };
    let mv = amount.abs().min(src_have);
    if mv <= 0.0 {
        return false;
    }
    let (new_inv, new_box) = if to_box { (inv_have - mv, box_have + mv) } else { (inv_have + mv, box_have - mv) };
    {
        let inv = &mut world.player_mut().inventory;
        if new_inv <= 1e-9 {
            inv.shift_remove(res);
        } else {
            inv.insert(res.into(), new_inv);
        }
    }
    let bx = obj_mut(obj_mut(eco_state(world), "storage"), hid);
    if new_box <= 1e-9 {
        bx.shift_remove(res);
    } else {
        bx.insert(res.into(), Val::from(new_box));
    }
    true
}

/// 収納箱の中身
pub fn storage_of(world: &World, hid: &str) -> IndexMap<String, f64> {
    let mut out = IndexMap::new();
    if let Some(b) = eco_ro(world).and_then(|e| e.get("storage")).and_then(|s| s.get(hid)).and_then(|b| b.as_object()) {
        for (k, v) in b {
            out.insert(k.clone(), crate::util::val::as_f64(v).unwrap_or(0.0));
        }
    }
    out
}

pub fn set_home(world: &mut World, hid: &str) {
    eco_state(world).insert("home".into(), Val::from(hid));
}

/// 自宅の id（使えない部屋なら None）
pub fn home_id(world: &World) -> Option<String> {
    let hid = eco_ro(world)?.get("home").and_then(|v| v.as_str()).map(|s| s.to_string())?;
    if hid.is_empty() {
        return None;
    }
    if world.creative() || matches!(home_status(world, &hid), Some("own") | Some("rent") | Some("expired")) {
        Some(hid)
    } else {
        None
    }
}

pub fn give_starter(world: &mut World) {
    if world.creative() || world.player().credits_given {
        return;
    }
    let cur = credits(world);
    world.player_mut().inventory.insert(CURRENCY.into(), cur + STARTER_CREDITS);
    world.player_mut().credits_given = true;
    world.message(&format!("{STARTER_CREDITS:.0} クレジットを受け取りました（街の商人と取引できます）"));
}
