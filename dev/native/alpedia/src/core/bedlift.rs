//! ベッドとエレベーターのブロック（A-31）。担当：機器。
//!
//! - ベッド（behavior "bed"）：E で休むと、そこがリスポーンする所になる（構築物の上ならどこでも）。ワールドを保存する。
//!   覚えるのは world.settings["beds"]（遊ぶ人の名前 → 構築物の ID とセル）。構築物が今そこに無い（遠くて片付けられた街など）
//!   ときは、ほかの決め方（MOD の自宅・最初の出現地点）で戻る。ベッドが壊された・別のブロックになったら忘れる。
//! - エレベーター（behavior "elevator"）：P で名前を付け、同じ名前のエレベーターどうしを E で行き来する
//!   （RANGE m 以内。3 つ以上なら高さの順に次の物へ、いちばん上からはいちばん下へ）。出るのはブロックの向きの前の床の上。
//! どちらも MOD が先に断れる（interact_device。借りていない部屋のベッドなど）。

use crate::core::construct::Device;
use crate::core::devices::{self, need, vox_center, vox_frame};
use crate::core::registry::Registry;
use crate::core::world::World;
use crate::util::v3::{self, V3};
use crate::util::val::{as_i3, i3_val, obj_mut};
use crate::util::{Dict, Val, ValExt};

/// 同じ名前のエレベーターを探す範囲（m）
pub const RANGE: f64 = 2000.0;
/// 出る所の床を、エレベーターの真ん中から下へこれだけ探す（m）
pub const FLOOR_DROP: f64 = 4.0;

/// 機器 d の behavior（custom 以外は種類）
pub fn behavior<'a>(reg: &'a Registry, d: Option<&Device>) -> Option<&'a str> {
    let dd = reg.device(&d?.def)?;
    let t = dd.get("type").and_then(|v| v.as_str());
    if t == Some("custom") { dd.get("behavior").and_then(|v| v.as_str()) } else { t }
}

fn front(world: &World, cid: &str, i: usize) -> V3 {
    let c = &world.constructs[cid];
    let di = c.devs[i].as_ref().map_or(2, |d| d.dir);
    let f = vox_frame(c, i);
    v3::scl(f[(di / 2).min(2)], if di % 2 == 0 { 1.0 } else { -1.0 })
}

fn up_at(world: &World, p: V3, player: usize) -> V3 {
    if let Some(pl) = devices::nearest_planet(world, p) {
        return devices::planet_up(world, pl, p);
    }
    v3::unit_or(world.players[player].up, [0.0, 1.0, 0.0])
}

fn key(world: &World, player: usize) -> String {
    let n = &world.players[player].name;
    if n.is_empty() { "player".into() } else { n.clone() }
}

fn player_radius(world: &World, player: usize) -> f64 {
    world.players[player].defn.f("radius", 0.35)
}

// --------------------------------------------------------------------------- ベッド

/// E でベッドを使う：ここをリスポーンする所にして保存する
pub fn use_bed(world: &mut World, cid: &str, i: usize, player: usize) -> String {
    let k = key(world, player);
    let (cell, name) = {
        let c = &world.constructs[cid];
        (c.cells[i], c.devs[i].as_ref().map(|d| d.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| "ベッド".into()))
    };
    let mut e = Dict::new();
    e.insert("c".into(), Val::from(cid));
    e.insert("cell".into(), i3_val(cell));
    obj_mut(&mut world.settings, "beds").insert(k, Val::Object(e));
    if world.net.as_ref().map_or(true, |n| n.can_save()) {
        need::save(world);
        return format!("{name} で休みました（保存しました）。ここからリスポーンします");
    }
    format!("{name} で休みました。ここからリスポーンします（保存はホストが行います）")
}

/// 覚えたベッドの上（リスポーンする所）か None
pub fn bed_point(world: &mut World, player: usize) -> Option<V3> {
    let k = key(world, player);
    let b = world.settings.get("beds")?.get(&k)?.clone();
    let cid = b.s("c", "").to_string();
    let c = world.constructs.get(&cid)?; // 今は無い（遠くの街など）。覚えたまま
    let i = b.get("cell").and_then(as_i3).and_then(|cell| c.index.get(&cell).copied());
    let ok = i.map_or(false, |i| behavior(&world.registry, c.devs.get(i).and_then(|d| d.as_ref())) == Some("bed"));
    if !ok {
        if let Some(beds) = world.settings.get_mut("beds").and_then(|v| v.as_object_mut()) {
            beds.remove(&k); // 壊された・別のブロックになった
        }
        return None;
    }
    let i = i?;
    let p = vox_center(c, i);
    let size = c.size;
    Some(v3::madd(p, up_at(world, p, player), size / 2.0 + player_radius(world, player) + 0.3))
}

// --------------------------------------------------------------------------- エレベーター

/// near から rng m 以内の、名前が name のエレベーター：[(構築物の ID, 番号)]
pub fn elevators(world: &World, name: &str, near: V3, rng: f64) -> Vec<(String, usize)> {
    let mut out = vec![];
    for (cid, c) in &world.constructs {
        for i in devices::dev_ids(c, "custom") {
            let d = c.devs[i].as_ref();
            if d.map_or(true, |d| d.name != name) || behavior(&world.registry, d) != Some("elevator") {
                continue;
            }
            if v3::dist(vox_center(c, i), near) <= rng {
                out.push((cid.clone(), i));
            }
        }
    }
    out
}

/// E でエレベーターを使う：同じ名前の次のエレベーターへ移る
pub fn use_elevator(world: &mut World, cid: &str, i: usize, player: usize) -> String {
    let (name, here) = {
        let c = &world.constructs[cid];
        (c.devs[i].as_ref().map(|d| d.name.clone()).unwrap_or_default(), vox_center(c, i))
    };
    let up = up_at(world, here, player);
    let mut all = elevators(world, &name, here, RANGE);
    if all.len() < 2 {
        return format!("「{name}」と同じ名前のエレベーターがありません（P で名前を合わせると行き来できます）");
    }
    // 高さの順（同じ高さなら近い順）に並べて、次の物へ
    let center = |w: &World, e: &(String, usize)| vox_center(&w.constructs[&e.0], e.1);
    let keyf = |w: &World, e: &(String, usize)| {
        let p = center(w, e);
        ((v3::dot(p, up) * 100.0).round_ties_even() / 100.0, v3::dist(p, here))
    };
    all.sort_by(|a, b| keyf(world, a).partial_cmp(&keyf(world, b)).unwrap_or(std::cmp::Ordering::Equal));
    let k = all.iter().position(|e| e.0 == cid && e.1 == i).unwrap_or(0);
    let (tc, ti) = all[(k + 1) % all.len()].clone();
    let tp = vox_center(&world.constructs[&tc], ti);
    let tsize = world.constructs[&tc].size;
    let tup = up_at(world, tp, player);
    let mut f = front(world, &tc, ti);
    f = v3::sub(f, v3::scl(tup, v3::dot(f, tup)));
    let out = if v3::norm(f) < 1e-6 {
        v3::madd(tp, tup, tsize / 2.0 + 0.1) // 上下を向いている：真上に出る
    } else {
        v3::madd(tp, v3::unit(f), tsize / 2.0 + 0.45)
    };
    // 床を探して、その上に立たせる（見つからなければその高さのまま）
    let hit = need::raycast(world, v3::madd(out, tup, 0.4), v3::neg(tup), FLOOR_DROP + 0.4);
    let foot = match hit {
        Some(h) => h.point,
        None => v3::madd(out, tup, -tsize / 2.0),
    };
    let r = player_radius(world, player);
    let p = &mut world.players[player];
    p.pos = v3::madd(foot, tup, r + 0.05);
    p.vel = [0.0; 3];
    p.up = tup;
    let (hu, tu) = (v3::dot(here, up), v3::dot(tp, up));
    let where_ = if tu > hu + 0.5 { "上" } else if tu < hu - 0.5 { "下" } else { "" };
    format!("エレベーター「{name}」で{}移動しました", if where_.is_empty() { String::new() } else { format!("{where_}へ") })
}

/// E：ベッド・エレベーターなら使ってメッセージを返す。それ以外は None
pub fn interact(world: &mut World, cid: &str, i: usize, player: usize) -> Option<String> {
    let c = world.constructs.get(cid)?;
    match behavior(&world.registry, c.devs.get(i).and_then(|d| d.as_ref())) {
        Some("bed") => Some(use_bed(world, cid, i, player)),
        Some("elevator") => Some(use_elevator(world, cid, i, player)),
        _ => None,
    }
}
