//! A-10：大都市の暮らし。百貨店と値下げ・高い部屋（駅近・高層階）・収益物件・工場の仕事（元の metro.py）。
//!
//! 大都市圏 MOD（megalopolis）が、場所ごとに街（City）を作るときに、ここの建物を使う。
//! 保存：world.json の "economy"（"props"：持っている物件、"job"：仕事中の状態）。

use indexmap::IndexMap;

use crate::core::world::World;
use crate::util::nprand::Rng;
use crate::util::v3::{M3, V3};
use crate::util::val::{json, obj_mut};
use crate::util::{Val, ValExt};

use super::cities::CityManager;
use super::citylife::{self, add_npc, build_housing, build_shop, eco_state, light, walls, FURN, T, WOOD};
use super::types::*;
use super::util::*;

// ---------------------------------------------------------------------------
// 百貨店
// ---------------------------------------------------------------------------
pub const DEPT_ITEMS: [&str; 7] = ["fuel", "water", "iron", "silica", "parts", "electronics", "rich_ore"];
pub const DEPT_MARKUP: f64 = 1.35;
pub const SALE_SLOT: f64 = 900.0;
pub const SALE_CHANCE: f64 = 0.55;
pub const SALE_OFF: [(f64, f64); 6] = [(0.2, 4.0), (0.3, 4.0), (0.5, 3.0), (0.6, 2.0), (0.7, 1.5), (0.8, 1.0)];
pub const SALE_DUR: (f64, f64) = (180.0, 420.0);
pub const BIG_SALE: f64 = 0.5;

/// 値下げ 1 つ：(資源, 割引, 始まり, 終わり)
pub type Sale = (String, f64, f64, f64);

/// 時間帯 slot の値下げ（街と時間帯で毎回同じ）
pub fn sales(city: &City, slot: i64) -> Vec<Sale> {
    let mut r = rng_of(&format!("sale|{}|{}", city.id, slot));
    if r.random() > SALE_CHANCE {
        return vec![];
    }
    let n = if r.random() < 0.7 { 1 } else { 2 };
    let items: Vec<&str> = choice_noreplace(&mut r, DEPT_ITEMS.len(), n).into_iter().map(|i| DEPT_ITEMS[i]).collect();
    let tot: f64 = SALE_OFF.iter().map(|x| x.1).sum();
    let w: Vec<f64> = SALE_OFF.iter().map(|x| x.1 / tot).collect();
    let mut out = vec![];
    for res in items {
        let off = SALE_OFF[r.choice_p(&w)].0;
        let dur = r.uniform(SALE_DUR.0, SALE_DUR.1);
        let t0 = slot as f64 * SALE_SLOT + r.uniform(0.0, SALE_SLOT - dur);
        out.push((res.to_string(), off, t0, t0 + dur));
    }
    out
}

/// 今の値下げ {資源: 割引}
pub fn sale_now(city: &City, t: f64) -> IndexMap<String, f64> {
    sales(city, (t / SALE_SLOT).floor() as i64).into_iter().filter(|s| s.2 <= t && t < s.3).map(|s| (s.0, s.1)).collect()
}

/// 今から ahead 時間帯先までの、まだ終わっていない大きな値下げ（始まる順）
pub fn upcoming(city: &City, t: f64, ahead: i64) -> Vec<Sale> {
    let s0 = (t / SALE_SLOT).floor() as i64;
    let mut out: Vec<Sale> = (s0..=s0 + ahead).flat_map(|s| sales(city, s)).filter(|x| x.1 >= BIG_SALE && x.3 > t).collect();
    out.sort_by(|a, b| a.2.partial_cmp(&b.2).unwrap());
    out
}

/// {資源: (今の値段, 割引, ふだんの値段)}
pub fn dept_prices(city: &City, t: f64) -> IndexMap<String, (f64, f64, f64)> {
    let base = citylife::prices_of(city);
    let on = sale_now(city, t);
    let mut out = IndexMap::new();
    for res in DEPT_ITEMS {
        let Some(b) = base.get(res) else { continue };
        let p = b.0 * DEPT_MARKUP;
        let off = on.get(res).copied().unwrap_or(0.0);
        out.insert(res.to_string(), (citylife::round2(p * (1.0 - off)), off, citylife::round2(p)));
    }
    out
}

pub fn dept_buy(world: &mut World, cm: &mut CityManager, ci: usize, res: &str, amount: f64) -> String {
    if world.creative() {
        return "クリエイティブでは取引はありません".into();
    }
    let Some(pr) = dept_prices(&cm.cities[ci], world.time).get(res).copied() else { return "その品物は扱っていません".into() };
    let price = pr.0;
    let amount = amount.min(if price > 0.0 { citylife::credits(world) / price } else { 0.0 }).floor();
    if amount <= 0.0 {
        return "クレジットが足りません".into();
    }
    let cost = citylife::round2(price * amount);
    citylife::add_credits(world, -cost);
    citylife::politics_trade(world, cm, ci, cost);
    let cur = world.player().inventory.get(res).copied().unwrap_or(0.0);
    world.player_mut().inventory.insert(res.into(), cur + amount);
    let sale = if pr.1 > 0.0 { format!("（{}割引）", py_round(pr.1 * 10.0)) } else { String::new() };
    format!("{} {:.0} を {:.1} クレジットで買いました{sale}", world.registry.res_name(res), amount, cost)
}

fn metro_cities(cm: &CityManager) -> Vec<usize> {
    (0..cm.cities.len()).filter(|&k| cm.cities[k].stype == "metro" && !cm.cities[k].fallen).collect()
}

/// 情報通のうわさ：百貨店の大きな値下げ（この街の百貨店を先に）。無ければ None
pub fn tip(world: &World, cm: &CityManager, ci: usize, t: f64) -> Option<String> {
    let city = &cm.cities[ci];
    let mut stores = metro_cities(cm);
    stores.sort_by(|a, b| {
        let ka = (*a != ci, norm(sub(cm.cities[*a].x, city.x)));
        let kb = (*b != ci, norm(sub(cm.cities[*b].x, city.x)));
        ka.partial_cmp(&kb).unwrap()
    });
    for k in stores {
        let c = &cm.cities[k];
        let up = upcoming(c, t, 2);
        let Some((res, off, a, b)) = up.into_iter().next() else { continue };
        let name = world.registry.res_name(&res);
        let wh = if k == ci { "ここの百貨店".to_string() } else { format!("{}の百貨店", c.name) };
        let pct = py_round(off * 10.0);
        if a <= t {
            return Some(format!("ねえ、{wh}で今、{name}が{pct}割引だって！あと {:.0} 分くらいで終わるよ", ((b - t) / 60.0).max(1.0)));
        }
        return Some(format!("ここだけの話、{wh}で {:.0} 分後から{name}が{pct}割引になるらしいよ（{:.0} 分くらいだけ）", ((a - t) / 60.0).max(1.0),
                            (b - a) / 60.0));
    }
    None
}

// ---------------------------------------------------------------------------
// 収益物件
// ---------------------------------------------------------------------------
pub struct PropDef {
    pub kind: &'static str,
    pub name: &'static str,
    pub price: f64,
    pub out: &'static [(&'static str, f64)],
}
pub const PROPS: [PropDef; 3] = [
    PropDef { kind: "factory", name: "工場", price: 30000.0, out: &[("credits", 120.0), ("electronics", 3.0), ("parts", 2.0)] },
    PropDef { kind: "mine", name: "鉱山の採掘権", price: 15000.0, out: &[("ore", 60.0)] },
    PropDef { kind: "farm", name: "農場・牧場", price: 12000.0, out: &[("credits", 150.0), ("water", 40.0)] },
];
pub const PROP_PERIOD: f64 = 600.0;
pub const MAX_BACKLOG: i64 = 6;

pub fn prop_kind(stype: &str) -> Option<&'static PropDef> {
    let k = match stype {
        "works" => "factory",
        "mine" => "mine",
        "farm" => "farm",
        _ => return None,
    };
    PROPS.iter().find(|p| p.kind == k)
}

/// 買える収益物件
#[derive(Clone, Debug)]
pub struct Prop {
    pub id: String,
    pub kind: &'static str,
    pub city: usize,
    pub name: String,
    pub price: f64,
}

pub fn properties(cm: &CityManager) -> Vec<Prop> {
    let mut out = vec![];
    for (k, c) in cm.cities.iter().enumerate() {
        let Some(def) = prop_kind(&c.stype) else { continue };
        let mut r = rng_of(&format!("prop|{}", c.id));
        let price = (py_round(def.price * r.uniform(0.85, 1.15) / 100.0) * 100) as f64;
        out.push(Prop { id: format!("prop-{}", c.id), kind: def.kind, city: k, name: format!("{}の{}", c.name, def.name), price });
    }
    out
}

/// 1 回分の収入。鉱山は場所で中身が変わる
pub fn prop_output(cm: &CityManager, p: &Prop) -> IndexMap<String, f64> {
    let def = PROPS.iter().find(|d| d.kind == p.kind).unwrap_or(&PROPS[0]);
    let mut out: IndexMap<String, f64> = def.out.iter().map(|(k, v)| (k.to_string(), *v)).collect();
    if p.kind == "mine" {
        match cm.cities[p.city].region.as_str() {
            "volcano" => {
                out.insert("sulfur".into(), 30.0);
            }
            "frontier" => {
                out.insert("rich_ore".into(), 15.0);
            }
            _ => {}
        }
    }
    out
}

pub fn owned(world: &mut World, pid: &str) -> bool {
    eco_state(world).get("props").and_then(|p| p.get(pid)).is_some()
}

pub fn buy_property(world: &mut World, cm: &CityManager, pid: &str) -> String {
    if world.creative() {
        return "クリエイティブでは物件は買えません".into();
    }
    let Some(p) = properties(cm).into_iter().find(|x| x.id == pid) else { return "その物件はありません".into() };
    if owned(world, pid) {
        return "もうあなたの物件です".into();
    }
    if cm.cities[p.city].fallen {
        return "滅びた場所の物件は買えません".into();
    }
    if citylife::credits(world) < p.price {
        return format!("クレジットが足りません（{:.0} 必要）", p.price);
    }
    citylife::add_credits(world, -p.price);
    let t = world.time;
    obj_mut(eco_state(world), "props").insert(pid.into(), json!({"paid": t}));
    let out = prop_output(cm, &p);
    let txt = world.registry.res_text(out.iter(), "、");
    format!("{} を {:.0} クレジットで買いました（{:.0} 分ごとに {txt} が届きます）", p.name, p.price, PROP_PERIOD / 60.0)
}

pub fn pay_properties(world: &mut World, cm: &CityManager) {
    let has = eco_state(world).get("props").and_then(|p| p.as_object()).map_or(false, |p| !p.is_empty());
    if !has || world.creative() {
        return;
    }
    let t = world.time;
    let by: std::collections::HashMap<String, Prop> = properties(cm).into_iter().map(|p| (p.id.clone(), p)).collect();
    let mut got: IndexMap<String, f64> = IndexMap::new();
    let props = obj_mut(eco_state(world), "props");
    for (pid, s) in props.iter_mut() {
        let Some(so) = s.as_object_mut() else { continue };
        if so.f("paid", t) > t {
            so.insert("paid".into(), Val::from(t));
        }
        let p = by.get(pid);
        if p.map_or(true, |p| cm.cities[p.city].fallen) {
            so.insert("paid".into(), Val::from(t));
            continue;
        }
        let p = p.unwrap();
        let paid = so.f("paid", t);
        let n = ((t - paid) / PROP_PERIOD).floor() as i64;
        if n <= 0 {
            continue;
        }
        so.insert("paid".into(), Val::from(paid + n as f64 * PROP_PERIOD));
        for (k, v) in prop_output(cm, p) {
            *got.entry(k).or_insert(0.0) += v * n.min(MAX_BACKLOG) as f64;
        }
    }
    if !got.is_empty() {
        for (k, v) in &got {
            let inv = &mut world.player_mut().inventory;
            let cur = inv.get(k).copied().unwrap_or(0.0);
            inv.insert(k.clone(), citylife::round2(cur + v));
        }
        let txt = world.registry.res_text(got.iter(), "、");
        world.message(&format!("収益物件から届きました：{txt}"));
    }
}

// ---------------------------------------------------------------------------
// 工場の仕事
// ---------------------------------------------------------------------------
pub const JOB_PAY: f64 = 14.0;
pub const JOB_FAST: f64 = 35.0;
pub const JOB_BONUS: f64 = 8.0;
pub const N_PADS: usize = 4;
pub const MACHINES: [(&str, V3); 3] = [("プレス機（赤）", [1.0, 0.25, 0.2]), ("溶接機（青）", [0.2, 0.5, 1.0]), ("検査装置（黄）", [1.0, 0.85, 0.15])];
pub const CARRY_ITEMS: [&str; 5] = ["部品の箱", "鉄板の束", "配線のロール", "電子部品のトレー", "ネジの袋"];
pub const FEED_ITEMS: [&[&str]; 3] = [&["鉄板", "アルミの板"], &["フレーム", "パイプ"], &["基板", "組み立てた部品"]];

fn new_task(world: &mut World) -> String {
    let t = world.time;
    let done = eco_state(world).get("job").map_or(0, |j| j.i("done", 0));
    let seed = ((t * 1000.0) as i64).rem_euclid(1 << 31) + 7 * done;
    let mut r = Rng::new(seed);
    let job = eco_state(world).get_mut("job").and_then(|j| j.as_object_mut());
    let Some(job) = job else { return String::new() };
    if r.random() < 0.5 {
        let k = r.integers(0, N_PADS as i64);
        let item = CARRY_ITEMS[r.integers(0, CARRY_ITEMS.len() as i64) as usize];
        job.insert("type".into(), json!("pad"));
        job.insert("target".into(), json!(k));
        job.insert("item".into(), json!(item));
        job.insert("t0".into(), json!(t));
        return format!("「{item}」を受け取りました → 置き場 {} に置いてください（E）", k + 1);
    }
    let k = r.integers(0, MACHINES.len() as i64) as usize;
    let item = FEED_ITEMS[k][r.integers(0, FEED_ITEMS[k].len() as i64) as usize];
    job.insert("type".into(), json!("machine"));
    job.insert("target".into(), json!(k));
    job.insert("item".into(), json!(item));
    job.insert("t0".into(), json!(t));
    format!("「{item}」を受け取りました → {} に入れてください（E）", MACHINES[k].0)
}

/// 班長に話す：仕事を始める／終える
pub fn job_talk(world: &mut World, city: &City, npc_name: &str) -> String {
    if world.creative() {
        return format!("{npc_name}「仕事はサバイバルでな」");
    }
    let job = eco_state(world).get("job").cloned().unwrap_or(Val::Null);
    if job.is_object() && job.s("city", "") == city.id {
        eco_state(world).insert("job".into(), Val::Null);
        return format!("{npc_name}「お疲れさん。{} 件で {:.0} クレジットだ。またな」", job.i("done", 0), job.f("earned", 0.0));
    }
    eco_state(world).insert("job".into(), json!({"city": city.id, "done": 0, "earned": 0.0}));
    format!("{npc_name}「よし、仕事だ。」{}（やめるときはもう一度話しかける）", new_task(world))
}

/// 置き場（"pad"）・装置（"machine"）で E
pub fn job_act(world: &mut World, city: &City, kind: &str, k: usize) -> String {
    let job = eco_state(world).get("job").cloned().unwrap_or(Val::Null);
    let what = if kind == "pad" { format!("置き場 {}", k + 1) } else { MACHINES[k.min(2)].0.to_string() };
    if world.creative() || !job.is_object() || job.s("city", "") != city.id {
        return format!("{what}（班長に話しかけると仕事がもらえます）");
    }
    let (jt, jk) = (job.s("type", "").to_string(), job.i("target", -1));
    if jt != kind || jk != k as i64 {
        let want = if jt == "pad" { format!("置き場 {}", jk + 1) } else { MACHINES[jk.clamp(0, 2) as usize].0.to_string() };
        return format!("ここは{what}です。「{}」は {want} へ", job.s("item", ""));
    }
    let fast = world.time - job.f("t0", world.time) <= JOB_FAST;
    let pay = JOB_PAY + if fast { JOB_BONUS } else { 0.0 };
    citylife::add_credits(world, pay);
    let item = job.s("item", "").to_string();
    if let Some(j) = eco_state(world).get_mut("job").and_then(|j| j.as_object_mut()) {
        let d = j.i("done", 0) + 1;
        let e = j.f("earned", 0.0) + pay;
        j.insert("done".into(), json!(d));
        j.insert("earned".into(), json!(e));
    }
    let done = if kind == "pad" { "置きました" } else { "入れました" };
    format!("「{item}」を{done}。+{pay:.0} クレジット{}　次：{}", if fast { "（早い！）" } else { "" }, new_task(world))
}

/// 仕事中なら (街の番号, 街ローカルの点, 名前)。目印に使う
pub fn job_target(world: &mut World, cm: &CityManager) -> Option<(usize, V3, String)> {
    let job = eco_state(world).get("job").cloned().unwrap_or(Val::Null);
    let ci = *cm.by_id.get(job.s("city", ""))?;
    let jt = job.get("type")?.as_str()?.to_string();
    let jk = job.i("target", -1);
    let city = &cm.cities[ci];
    for p in &city.parts {
        if let Some(tag) = &p.tag {
            if tag.kind() == jt && tag.index() as i64 == jk {
                let name = if jt == "pad" { format!("置き場 {}", jk + 1) } else { MACHINES[jk.clamp(0, 2) as usize].0.to_string() };
                return Some((ci, p.c, name));
            }
        }
    }
    None
}

// ---------------------------------------------------------------------------
// 建物
// ---------------------------------------------------------------------------

/// 百貨店：店員のカウンターと、売り場の台・棚・明かり
#[allow(clippy::too_many_arguments)]
pub fn build_dept(city: &mut City, rng: &mut Rng, base: V3, fr: M3, w: f64, d: f64, b: i64, with_walls: bool) -> Option<V3> {
    let [x, u, z] = fr;
    let top = build_shop(city, rng, base, fr, w, d, b, "dept", with_walls);
    let sc = citylife::sign("dept");
    for xx in [-w / 4.0, w / 4.0] {
        for zz in [-0.6, 1.6] {
            city.add(add(add(madd(base, u, 0.45), scl(x, xx)), scl(z, zz)), fr, [1.2, 0.45, 0.6], FURN, None, true, b, "furn");
            city.add(add(add(madd(base, u, 0.93), scl(x, xx)), scl(z, zz)), fr, [1.1, 0.03, 0.5], scl(sc, 0.7), Some(scl(sc, 0.7)), false, b, "neon");
        }
    }
    for xx in [-w / 3.0, 0.0, w / 3.0] {
        light(city, base, fr, xx, 1.0, b, [1.0, 0.92, 0.95]);
    }
    top
}

/// エレベーター（柱と、手の高さのエレベーターのブロック。同じ名前の物どうしを E で行き来する）
#[allow(clippy::too_many_arguments)]
pub fn lift(city: &mut City, base: V3, fr: M3, x: f64, z: f64, b: i64, hid: &str, name: &str) -> usize {
    let [xa, u, za] = fr;
    let p = |dx: f64, h: f64, dz: f64| add(add(madd(base, u, h), scl(xa, dx)), scl(za, dz));
    city.add(p(x, 1.25, z), fr, [0.5, 1.25, 0.25], [0.18, 0.2, 0.26], None, true, b, "furn");
    let dev = json!({"def": "elevator", "dir": 5, "name": name, "state": {"data": {"home": hid}}});
    let k = city.add(p(x + 0.25, 1.25, z), fr, [0.25, 0.25, 0.25], [0.18, 0.2, 0.26], None, true, b, "furn");
    city.parts[k].dev = Some(dev);
    let c = [0.4, 1.0, 1.0];
    city.add(p(x, 2.55, z), fr, [0.6, 0.05, 0.3], c, Some(c), false, b, "neon");
    city.add(p(x - 0.25, 1.25, z - 0.27), fr, [0.03, 1.1, 0.02], c, Some(c), false, b, "neon");
    k
}

/// 高層階の部屋：既にある高いビルの中の上の階に、床と家具。部屋の番号を返す
#[allow(clippy::too_many_arguments)]
pub fn build_view_floor(city: &mut City, rng: &mut Rng, base: V3, fr: M3, w: f64, d: f64, b: i64, lobby: V3, lobby_x: f64, name: &str,
                        inside: Option<String>, lobby_b: Option<i64>) -> usize {
    let _ = rng;
    let [x, u, z] = fr;
    let p = |dx: f64, h: f64, dz: f64| add(add(madd(base, u, h), scl(x, dx)), scl(z, dz));
    city.add(sub(base, scl(u, 0.15)), fr, [w / 2.0, 0.15, d / 2.0], [0.32, 0.3, 0.3], None, true, b, "found");
    let hid = format!("{}-h{}", city.id, city.homes.len());
    let (rw, rd) = (w.min(18.0), d.min(14.0));
    let bed = city.add(p(-rw / 2.0 + 0.8, 0.25, -rd / 2.0 + 1.2), fr, [0.5, 0.25, 1.0], [0.78, 0.78, 0.84], None, true, b, "furn");
    city.parts[bed].dev = Some(citylife::bed_dev(&hid));
    let chest = city.add(p(rw / 2.0 - 0.6, 0.4, -rd / 2.0 + 0.5), fr, [0.4, 0.4, 0.3], WOOD, None, true, b, "furn");
    city.parts[chest].tag = Some(Tag::Chest(hid.clone()));
    city.add(p(rw / 4.0, 0.3, rd / 2.0 - 1.5), fr, [1.6, 0.3, 0.5], [0.5, 0.2, 0.25], None, true, b, "furn");
    city.add(p(rw / 4.0, 0.25, rd / 2.0 - 3.0), fr, [0.8, 0.25, 0.5], WOOD, None, true, b, "furn");
    city.add(p(rw / 4.0, 0.01, rd / 2.0 - 2.6), fr, [2.2, 0.01, 1.6], [0.55, 0.45, 0.35], None, false, b, "decor");
    for xx in [-rw / 4.0, rw / 4.0] {
        light(city, base, fr, xx, 0.0, b, [1.0, 0.9, 0.75]);
    }
    lift(city, base, fr, -rw / 4.0, rd / 2.0 - 0.8, b, &hid, name);
    lift(city, lobby, fr, lobby_x, 0.0, lobby_b.unwrap_or(b), &hid, name);
    let stand = add(add(base, scl(x, -rw / 4.0)), scl(z, rd / 2.0 - 2.2));
    city.homes.push(Home { id: hid, name: name.into(), bld: b, door: stand, grade: "view".into(), inside });
    city.homes.len() - 1
}

/// 部屋の並ぶ建物（格と名前をつける）
#[allow(clippy::too_many_arguments)]
pub fn housing(city: &mut City, rng: &mut Rng, base: V3, fr: M3, w: f64, d: f64, b: i64, grade: &str, label: &str) -> V3 {
    let n0 = city.homes.len();
    let top = build_housing(city, rng, base, fr, w, d, b);
    let cname = city.name.clone();
    for (k, h) in city.homes[n0..].iter_mut().enumerate() {
        h.grade = grade.into();
        if !label.is_empty() {
            h.name = format!("{cname} {label} {}号室", n0 + k + 1);
        }
    }
    top
}

/// 工場（仕事場）：班長と机・置き場・装置 3 つ・ベルトコンベア・作業員
#[allow(clippy::too_many_arguments)]
pub fn build_factory_hall(city: &mut City, rng: &mut Rng, base: V3, fr: M3, w: f64, d: f64, b: i64, with_walls: bool) -> Option<V3> {
    let [x, u, z] = fr;
    let p = |dx: f64, h: f64, dz: f64| add(add(madd(base, u, h), scl(x, dx)), scl(z, dz));
    let top = if with_walls { Some(walls(city, base, fr, w, d, b, &[0.0], &[], "wall")) } else { None };
    let (hd, hw) = (d / 2.0, w / 2.0);
    let sc = citylife::sign("factory");
    if with_walls {
        city.add(madd(madd(base, u, citylife::DOOR_H + 0.55), z, hd + 0.08), fr, [2.4, 0.3, 0.06], sc, Some(sc), false, b, "sign");
    }
    for xx in [-w / 3.0, 0.0, w / 3.0] {
        for zz in [-d / 4.0, d / 4.0] {
            light(city, base, fr, xx, zz, b, citylife::LIGHT_COL);
        }
    }
    city.add(p(-hw + 3.0, 0.5, hd - 3.0), fr, [1.0, 0.5, 0.5], WOOD, None, true, b, "furn");
    add_npc(city, rng, "foreman", p(-hw + 3.0, 0.0, hd - 4.2), z, u, b, 0.0);
    for k in 0..N_PADS {
        let xx = -hw + 3.0 + k as f64 * (w - 6.0) / ((N_PADS - 1).max(1)) as f64;
        let zz = -hd + T + 1.5;
        let q = city.add(p(xx, 0.04, zz), fr, [0.9, 0.04, 0.9], scl(sc, 0.6), Some(scl(sc, 0.6)), false, b, "neon");
        city.parts[q].tag = Some(Tag::Pad(k));
        for j in 0..=k {
            city.add(p(xx - 0.3 * k as f64 / 2.0 + 0.3 * j as f64, 2.4, -hd + T + 0.06), fr, [0.1, 0.1, 0.03], sc, Some(sc), false, b, "sign");
        }
    }
    for (k, (_, col)) in MACHINES.iter().enumerate() {
        let xx = (k as f64 - 1.0) * w / 4.0;
        let m = city.add(p(xx, 0.85, 0.5), fr, [0.9, 0.85, 0.9], scl(*col, 0.55), None, true, b, "furn");
        city.parts[m].tag = Some(Tag::Machine(k));
        city.add(p(xx, 1.75, 0.5), fr, [0.95, 0.05, 0.95], *col, Some(*col), false, b, "neon");
        city.add(p(xx, 1.0, 1.42), fr, [0.5, 0.25, 0.03], *col, Some(*col), false, b, "neon");
    }
    city.add(p(hw - 1.5, 0.45, 0.0), fr, [0.6, 0.45, hd - 2.0], [0.2, 0.2, 0.22], None, true, b, "furn");
    for i in 0..5 {
        let zz = (-hd + 3.0) + ((hd - 3.0) - (-hd + 3.0)) * i as f64 / 4.0;
        city.add(p(hw - 1.5, 1.15, zz), fr, [0.35, 0.25, 0.35], [0.55, 0.42, 0.25], None, false, b, "decor");
    }
    for _ in 0..3 {
        let a = rng.uniform(-hw + 4.0, hw - 4.0);
        let c = rng.uniform(-hd + 3.5, hd - 4.0);
        let pos = add(add(base, scl(x, a)), scl(z, c));
        let wander = rng.uniform(1.0, 2.0);
        add_npc(city, rng, "worker", pos, z, u, b, wander);
    }
    top
}
