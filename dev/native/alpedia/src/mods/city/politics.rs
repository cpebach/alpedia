//! 都市の思惑：訪れた都市は、取引のされ方で「緊張」がたまり、ほかの都市を征服したり攻撃して滅ぼしたりする（元の politics.py）。
//!
//! - 野心（取引のしすぎ）：短い時間に大量の取引をされた都市は、ほかの都市を「征服」して自分と同じ取引の傾向（地域）にする。
//! - 不満（放っておかれる）：訪れてから長い間取引のない都市は、ほかの都市を「攻撃」して滅ぼそうとする。
//! - 緊張が PLAN_AT を超えると計画を立て、その時刻にまだ緊張が高ければ実行する。
//! - プレイヤーはマップから助言できる：説得する／防御を促す／攻撃の目標を変える。
//! - サバイバルで、街があるときだけ動く。保存は world.json の "politics"（そのまま読み書きする）。

use crate::core::world::World;
use crate::util::nprand::Rng;
use crate::util::val::{json, obj_mut};
use crate::util::{Dict, Val, ValExt};

use super::cities::CityManager;
use super::citylife;
use super::types::City;
use super::util::*;

pub const MIN: f64 = 60.0;
pub const NEGLECT_AFTER: f64 = 25.0 * MIN;
pub const NEGLECT_RATE: f64 = 2.5 / MIN;
pub const HEAT_TAU: f64 = 10.0 * MIN;
pub const HEAT_LIMIT: f64 = 400.0;
pub const HEAT_RATE: f64 = 1.0 / 100.0 / MIN;
pub const MAX_RATE: f64 = 3.0 / MIN;
pub const CALM_RATE: f64 = 1.0 / MIN;
pub const CALM_AFTER_TRADE: f64 = 3.0 / MIN;
pub const PLAN_AT: f64 = 70.0;
pub const PLAN_ETA: f64 = 12.0 * MIN;
pub const COOLDOWN: f64 = 20.0 * MIN;
pub const ADVICE_FEE: f64 = 20.0;
pub const ADVICE_WAIT: f64 = 5.0 * MIN;
pub const PERSUADE: f64 = 35.0;
pub const DEFENSE_TIME: f64 = 30.0 * MIN;
pub const VISIT_MARGIN: f64 = 30.0;

pub fn motive_text(m: &str) -> &'static str {
    match m {
        "ambition" => "野心（取引が多すぎて強気）",
        _ => "不満（取引がなく放っておかれている）",
    }
}
pub fn action(t: &str) -> &'static str {
    if t == "conquer" {
        "征服"
    } else {
        "攻撃"
    }
}

/// world.settings["politics"]["cities"]
pub fn cities_state(world: &mut World) -> &mut Dict {
    let st = obj_mut(&mut world.settings, "politics");
    if !st.get("news").map_or(false, |v| v.is_array()) {
        st.insert("news".into(), json!([]));
    }
    obj_mut(st, "cities")
}

/// 読み込んだ直後：保存されていた地域・滅びた印を街に戻す
pub fn init(world: &mut World, cm: &mut CityManager) {
    let st = cities_state(world).clone();
    for c in cm.cities.iter_mut() {
        if let Some(s) = st.get(&c.id) {
            if let Some(r) = s.get("region").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
                c.region = r.into();
                c.prices_cache = None;
            }
            if s.b("fallen", false) {
                c.fallen = true;
            }
        }
    }
}

pub fn active(world: &World, cm: &CityManager) -> bool {
    cm.enabled && !world.creative()
}

/// 都市の状態（無ければ作る）
pub fn st<'a>(world: &'a mut World, cid: &str) -> &'a mut Dict {
    let cs = cities_state(world);
    if !cs.contains_key(cid) {
        cs.insert(cid.into(), json!({"visited": false, "tension": 0.0, "heat": 0.0, "last_trade": null, "plan": null, "defense": 0,
                                     "defense_until": 0.0, "cooldown": 0.0, "advice_at": -1e9, "owner": null, "region": null, "fallen": false}));
    }
    cs.get_mut(cid).and_then(|v| v.as_object_mut()).expect("politics state")
}

pub fn visited(world: &mut World, cid: &str) -> bool {
    cities_state(world).get(cid).map_or(false, |s| s.b("visited", false))
}

pub fn say(world: &mut World, text: &str) {
    let t = (world.time * 10.0).round() / 10.0;
    let p = obj_mut(&mut world.settings, "politics");
    let news = p.entry("news").or_insert_with(|| json!([]));
    if let Some(a) = news.as_array_mut() {
        a.push(json!([t, text]));
        let n = a.len();
        if n > 30 {
            a.drain(0..n - 30);
        }
    }
    world.message(text);
    log::info!(target: "politics", "{text}");
}

pub fn news(world: &World) -> Vec<(f64, String)> {
    world.settings.get("politics").and_then(|p| p.get("news")).and_then(|n| n.as_array()).map_or(vec![], |a| {
        a.iter().filter_map(|x| Some((crate::util::val::as_f64(x.get(0)?)?, x.get(1)?.as_str()?.to_string()))).collect()
    })
}

/// 都市の力（残っている建物の数）×防御
pub fn strength(world: &mut World, city: &City) -> f64 {
    let t = world.time;
    let s = st(world, &city.id);
    let mut base = city.alive() as f64;
    let d = s.f("defense", 0.0);
    if d > 0.0 && s.f("defense_until", 0.0) > t {
        base *= 1.0 + 0.6 * d;
    }
    base
}

pub fn record_trade(world: &mut World, cm: &CityManager, city: &City, value: f64) {
    if !active(world, cm) {
        return;
    }
    let t = world.time;
    let s = st(world, &city.id);
    let h = s.f("heat", 0.0) + value.abs();
    s.insert("heat".into(), json!(h));
    s.insert("last_trade".into(), json!(t));
    s.insert("visited".into(), json!(true));
}

pub fn mark_visit(world: &mut World, cm: &CityManager, pos: crate::util::v3::V3) {
    for c in &cm.cities {
        if c.fallen {
            continue;
        }
        if norm(sub(pos, c.x)) < c.radius + VISIT_MARGIN {
            let t = world.time;
            let s = st(world, &c.id);
            if !s.b("visited", false) {
                s.insert("visited".into(), json!(true));
                s.insert("last_trade".into(), json!(t));
                world.message(&format!("{} を訪れました（K でマップに記録）", c.name));
            }
        }
    }
}

/// 毎ティック（acc は呼ぶ側が持つ 1 秒の時計）
pub fn update(world: &mut World, cm: &mut CityManager, acc: &mut f64, dt: f64) {
    if !active(world, cm) {
        return;
    }
    *acc += dt;
    if *acc < 1.0 {
        return;
    }
    let step = *acc;
    *acc = 0.0;
    let t = world.time;
    let pos = world.player().pos;
    mark_visit(world, cm, pos);
    let ids: Vec<String> = cities_state(world).keys().cloned().collect();
    for cid in ids {
        let Some(&ci) = cm.by_id.get(&cid) else { continue };
        let s = st(world, &cid);
        if s.b("fallen", false) || !s.b("visited", false) {
            continue;
        }
        let heat = s.f("heat", 0.0) * (-step / HEAT_TAU).exp();
        s.insert("heat".into(), json!(heat));
        let lt = s.get("last_trade").and_then(crate::util::val::as_f64).unwrap_or(t);
        let since = t - lt;
        let mut d = 0.0;
        let mut motive: Option<&str> = None;
        if heat > HEAT_LIMIT {
            d += ((heat - HEAT_LIMIT) * HEAT_RATE).min(MAX_RATE) * step;
            motive = Some("ambition");
        }
        if since > NEGLECT_AFTER {
            d += NEGLECT_RATE * step;
            motive = motive.or(Some("resentment"));
        }
        if d == 0.0 {
            d = -(if since < 5.0 * MIN { CALM_AFTER_TRADE } else { CALM_RATE }) * step;
        }
        let tension = (s.f("tension", 0.0) + d).clamp(0.0, 100.0);
        s.insert("tension".into(), json!(tension));
        if let Some(m) = motive {
            s.insert("motive".into(), json!(m));
        }
        if s.f("defense", 0.0) != 0.0 && s.f("defense_until", 0.0) <= t {
            s.insert("defense".into(), json!(0));
        }
        let plan = s.get("plan").cloned().filter(|p| p.is_object());
        let cooldown = s.f("cooldown", 0.0);
        match plan {
            None if tension >= PLAN_AT && t >= cooldown => make_plan(world, cm, ci),
            Some(plan) => {
                if tension < PLAN_AT - 15.0 {
                    st(world, &cid).insert("plan".into(), Val::Null);
                    let msg = format!("{} は {} への{}をやめました", cm.cities[ci].name, name_of(cm, plan.s("target", "")),
                                      action(plan.s("type", "")));
                    say(world, &msg);
                } else if t >= plan.f("eta", 0.0) {
                    execute(world, cm, ci);
                }
            }
            _ => {}
        }
    }
}

fn name_of(cm: &CityManager, cid: &str) -> String {
    cm.get(cid).map_or("？".into(), |c| c.name.clone())
}

/// 攻める候補（近い順に k 個）
pub fn candidates(world: &mut World, cm: &CityManager, ci: usize, k: usize) -> Vec<usize> {
    let city = &cm.cities[ci];
    let cs = cities_state(world).clone();
    let mut out: Vec<(f64, usize)> = vec![];
    for (j, c) in cm.cities.iter().enumerate() {
        if j == ci || c.fallen || c.alive() == 0 {
            continue;
        }
        if cs.get(&c.id).and_then(|s| s.get("owner")).and_then(|o| o.as_str()) == Some(city.id.as_str()) {
            continue;
        }
        out.push((norm(sub(c.x, city.x)), j));
    }
    out.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    out.into_iter().take(k).map(|x| x.1).collect()
}

fn make_plan(world: &mut World, cm: &CityManager, ci: usize) {
    let cands = candidates(world, cm, ci, 6);
    let Some(&target) = cands.first() else { return };
    let t = world.time;
    let s = st(world, &cm.cities[ci].id);
    let typ = if s.s("motive", "") == "ambition" { "conquer" } else { "attack" };
    s.insert("plan".into(), json!({"type": typ, "target": cm.cities[target].id, "eta": t + PLAN_ETA}));
    let msg = format!("⚠ {} が {} への{}を計画しています（約 {:.0} 分後）", cm.cities[ci].name, cm.cities[target].name, action(typ), PLAN_ETA / MIN);
    say(world, &msg);
}

fn execute(world: &mut World, cm: &mut CityManager, ci: usize) {
    let t = world.time;
    let cid = cm.cities[ci].id.clone();
    let s = st(world, &cid);
    let plan = s.get("plan").cloned().unwrap_or(Val::Null);
    s.insert("plan".into(), Val::Null);
    s.insert("cooldown".into(), json!(t + COOLDOWN));
    let tension = s.f("tension", 0.0);
    let Some(&ti) = cm.by_id.get(plan.s("target", "")) else { return };
    if cm.cities[ti].fallen {
        return;
    }
    let typ = plan.s("type", "attack").to_string();
    let atk = cm.cities[ci].alive() as f64 * (1.0 + tension / 100.0);
    let tgt_strength = strength(world, &cm.cities[ti]);
    if atk <= tgt_strength {
        st(world, &cid).insert("tension".into(), json!((tension - 50.0).max(0.0)));
        let msg = format!("{} が {} の{}を退けました", cm.cities[ti].name, cm.cities[ci].name, action(&typ));
        say(world, &msg);
        damage(world, &mut cm.cities[ti], 0.15);
        return;
    }
    st(world, &cid).insert("tension".into(), json!(20.0));
    if typ == "conquer" {
        let region = cm.cities[ci].region.clone();
        let tid = cm.cities[ti].id.clone();
        let ts = st(world, &tid);
        ts.insert("owner".into(), json!(cid));
        ts.insert("region".into(), json!(region));
        ts.insert("tension".into(), json!(0.0));
        ts.insert("plan".into(), Val::Null);
        cm.cities[ti].region = region;
        cm.cities[ti].prices_cache = None;
        damage(world, &mut cm.cities[ti], 0.1);
        let msg = format!("{} が {} を征服しました（取引の傾向が {} と同じになりました）", cm.cities[ci].name, cm.cities[ti].name, cm.cities[ci].name);
        say(world, &msg);
    } else {
        fall(world, cm, ti);
        let msg = format!("{} の攻撃で {} が滅びました", cm.cities[ci].name, cm.cities[ti].name);
        say(world, &msg);
    }
}

fn damage(world: &mut World, city: &mut City, frac: f64) {
    let mut rng = Rng::new(((world.time * 1000.0) as i64).rem_euclid(1 << 31));
    let core = city.core;
    for b in 0..city.n_buildings() {
        if Some(b as i64) == core {
            continue;
        }
        if city.state()[b] == 0 && rng.random() < frac {
            city.state_mut()[b] = 1;
        }
    }
    city.version += 1;
}

/// 都市が滅びる（元は hash(city.id) の種で、起動ごとに壊れ方が変わっていた。ここでは毎回同じ）
pub fn fall(world: &mut World, cm: &mut CityManager, ci: usize) {
    let city = &mut cm.cities[ci];
    let mut rng = Rng::new((stable_hash(&city.id) % (1 << 31)) as i64);
    let core = city.core;
    for b in 0..city.n_buildings() {
        if Some(b as i64) == core {
            city.state_mut()[b] = 1;
            continue;
        }
        city.state_mut()[b] = if rng.random() < 0.75 { 2 } else { 1 };
    }
    city.version += 1;
    city.fallen = true;
    let cid = city.id.clone();
    let s = st(world, &cid);
    s.insert("fallen".into(), json!(true));
    s.insert("plan".into(), Val::Null);
    s.insert("tension".into(), json!(0.0));
    for (_, o) in cities_state(world).iter_mut() {
        if o.get("plan").map_or(false, |p| p.s("target", "") == cid) {
            if let Some(o) = o.as_object_mut() {
                o.insert("plan".into(), Val::Null);
            }
        }
    }
    let c = cm.cities[ci].clone();
    citylife::city_fallen(world, &c);
}

// --- プレイヤーの助言 -----------------------------------------------------
fn advice_check(world: &mut World, cm: &CityManager, city: &City) -> Option<String> {
    if !active(world, cm) {
        return Some("助言はサバイバルだけです".into());
    }
    let t = world.time;
    let s = st(world, &city.id).clone();
    if !s.b("visited", false) {
        return Some("訪れたことのない都市には助言できません".into());
    }
    if city.fallen {
        return Some("この都市は滅びています".into());
    }
    let wait = s.f("advice_at", -1e9) + ADVICE_WAIT - t;
    if wait > 0.0 {
        return Some(format!("{} への助言は {:.0} 分後にできます", city.name, wait / MIN));
    }
    if citylife::credits(world) < ADVICE_FEE {
        return Some(format!("通信費 {ADVICE_FEE:.0} クレジットが足りません"));
    }
    None
}

fn pay(world: &mut World, city: &City) {
    citylife::add_credits(world, -ADVICE_FEE);
    let t = world.time;
    st(world, &city.id).insert("advice_at".into(), json!(t));
}

pub fn persuade(world: &mut World, cm: &CityManager, ci: usize) -> String {
    let city = &cm.cities[ci];
    if let Some(e) = advice_check(world, cm, city) {
        return e;
    }
    pay(world, city);
    let s = st(world, &city.id);
    let tension = (s.f("tension", 0.0) - PERSUADE).max(0.0);
    s.insert("tension".into(), json!(tension));
    let h = s.f("heat", 0.0) * 0.5;
    s.insert("heat".into(), json!(h));
    let mut msg = format!("{} を説得しました（緊張 {tension:.0}）", city.name);
    let plan = s.get("plan").cloned().filter(|p| p.is_object());
    if let Some(plan) = plan {
        if tension < PLAN_AT - 15.0 {
            s.insert("plan".into(), Val::Null);
            msg += &format!("。{} への{}をやめました", name_of(cm, plan.s("target", "")), action(plan.s("type", "")));
        }
    }
    msg
}

pub fn urge_defense(world: &mut World, cm: &CityManager, ci: usize) -> String {
    let city = &cm.cities[ci];
    if let Some(e) = advice_check(world, cm, city) {
        return e;
    }
    pay(world, city);
    let t = world.time;
    let s = st(world, &city.id);
    let cur = if s.f("defense_until", 0.0) > t { s.i("defense", 0) } else { 0 };
    let d = (cur + 1).min(3);
    s.insert("defense".into(), json!(d));
    s.insert("defense_until".into(), json!(t + DEFENSE_TIME));
    format!("{} に防御を促しました（防御 {d}・{:.0} 分）", city.name, DEFENSE_TIME / MIN)
}

pub fn retarget(world: &mut World, cm: &CityManager, ci: usize, ti: usize) -> String {
    let city = &cm.cities[ci];
    if let Some(e) = advice_check(world, cm, city) {
        return e;
    }
    let plan = st(world, &city.id).get("plan").cloned().filter(|p| p.is_object());
    let Some(plan) = plan else { return format!("{} は今、何も計画していません", city.name) };
    let target = &cm.cities[ti];
    if ti == ci || target.fallen {
        return "その都市は目標にできません".into();
    }
    pay(world, city);
    if let Some(p) = st(world, &city.id).get_mut("plan").and_then(|p| p.as_object_mut()) {
        p.insert("target".into(), json!(target.id));
    }
    format!("{} の{}の目標を {} に変えさせました", city.name, action(plan.s("type", "")), target.name)
}
