//! サバイバル（本体の遊び方の1つ）：ブロックを置くのに資源を払い、掘って・精錬して資源を集める。担当：機器。
//!
//! world.json の "mode" が "survival" のワールドで、ワールドの拡張の先頭に入る（MOD ではない）。
//! "mode" が無い・"creative" ならクリエイティブ（資源なしで何でも置ける・タンクは満タン）。

use std::collections::HashSet;

use indexmap::IndexMap;

use crate::core::devices::{self, need};
use crate::core::hooks::{Addon, Cost, Hit};
use crate::core::world::World;
use crate::util::v3::{self, V3};
use crate::util::val::{num, obj_mut};
use crate::util::{Dict, Val, ValExt};

/// 1回掘ると手に入る資源（岩のブロック5個・鋼鉄のブロック1個分）
pub const DIG_AMOUNT: f64 = 10.0;
/// 1回くむと手に入る水（海や池の水は減らない）
pub const WATER_AMOUNT: f64 = 20.0;
/// 最初の所持品（詰まないように：精錬機・手回し発電機・太陽光パネル・タンクが作れて、少し飛べる）
pub const STARTER_KIT: [(&str, f64); 4] = [("iron", 250.0), ("silica", 40.0), ("parts", 12.0), ("fuel", 600.0)];
/// リスポーンしてもなくさない物（お金は口座にある扱い）
pub const KEEP_ON_RESPAWN: [&str; 1] = ["credits"];
/// サバイバルの目標（上から順に。画面の左上に出す）：(ID, 表示)
pub const GOALS: [(&str, &str); 7] = [
    ("ore", "地面を掘って鉱石を 30 集める（左クリック）"),
    ("refiner", "精錬機を置く（I → 機器 → 精錬機）"),
    ("iron", "精錬機に鉱石を入れて、鉄を受け取る（精錬機を E）"),
    ("fuel", "燃料を 2000 ためる（硫黄鉱石・水を精錬。タンクの分も数える）"),
    ("fly", "推進機の乗り物に乗って、高さ 50 m まで飛ぶ"),
    ("orbit", "軌道に乗る（近点が地表より上）"),
    ("moon", "月に降り立つ"),
];

fn goal_text(g: &str) -> &'static str {
    GOALS.iter().find(|x| x.0 == g).map(|x| x.1).unwrap_or("")
}

fn first_part(t: &str) -> &str {
    t.split('（').next().unwrap_or(t)
}

/// ワールドの遊び方："survival" か "creative"
pub fn mode_of(settings: &Dict) -> &'static str {
    if settings.get("mode").and_then(|v| v.as_str()) == Some("survival") { "survival" } else { "creative" }
}

/// world.settings["survival"]["goals"]
fn goals(world: &mut World) -> &mut Dict {
    obj_mut(obj_mut(&mut world.settings, "survival"), "goals")
}

/// サバイバルのルール（本体の拡張）
#[derive(Default)]
pub struct SurvivalRules {
    goal_t: f64,
}

impl SurvivalRules {
    pub fn new() -> SurvivalRules {
        SurvivalRules::default()
    }

    /// 画面用：[(ID, 表示, 済んだか)]
    pub fn goals_state(&self, world: &mut World) -> Vec<(&'static str, &'static str, bool)> {
        let s = goals(world);
        GOALS.iter().map(|(g, t)| (*g, *t, s.b(g, false))).collect()
    }

    fn done(world: &mut World, g: &str) {
        let s = goals(world);
        if !s.b(g, false) {
            s.insert(g.into(), Val::Bool(true));
            need::message(world, &format!("◎ 目標達成：{}", first_part(goal_text(g))));
        }
    }

    fn check_goals(world: &mut World) {
        let inv_ore = world.player().inventory.get("ore").copied().unwrap_or(0.0);
        if inv_ore >= 30.0 {
            Self::done(world, "ore");
        }
        if !goals(world).b("refiner", false) {
            let any = world.constructs.values().any(|c| c.devs.iter().flatten().any(|d| d.def == "refiner"));
            if any {
                Self::done(world, "refiner");
            }
        }
        let mut fuel = world.player().inventory.get("fuel").copied().unwrap_or(0.0);
        for c in world.constructs.values() {
            for d in c.devs.iter().flatten() {
                if d.def == "tank" {
                    fuel += d.state.get("contents").and_then(|v| v.as_object()).map_or(0.0, |o| o.f("fuel", 0.0));
                }
            }
        }
        if fuel >= 2000.0 {
            Self::done(world, "fuel");
        }
        let seated = world.player().seated.clone();
        if let Some((cid, _)) = &seated {
            if let Some(c) = world.constructs.get(cid) {
                let (com, vel) = com_vel(c);
                if let Some((alt, peri, apo)) = orbit_brief(world, com, vel) {
                    if alt >= 50.0 {
                        Self::done(world, "fly");
                    }
                    if peri > 0.0 && apo != f64::INFINITY {
                        Self::done(world, "orbit");
                    }
                }
            }
        }
        let p = world.player();
        if world.planets.len() > 1 && p.on_ground && seated.is_none() {
            if let Some(pl) = devices::nearest_planet(world, p.pos) {
                if pl != 0 {
                    let name = &world.planets[pl].name;
                    if name.contains("ルナ") || name.contains("月") {
                        Self::done(world, "moon");
                    }
                }
            }
        }
    }

    /// 所持品に足して知らせる
    fn gain(world: &mut World, res: &str, amount: f64) {
        let inv = &mut world.player_mut().inventory;
        let total = inv.get(res).copied().unwrap_or(0.0) + amount;
        inv.insert(res.to_string(), total);
        let name = world.registry.res_name(res);
        need::message(world, &format!("{name} +{amount:.0}（所持 {total:.0}）"));
    }

    fn give_starter(world: &mut World, player: usize) {
        let Some(p) = world.players.get_mut(player) else { return };
        if p.starter_given {
            return;
        }
        for (k, v) in STARTER_KIT {
            let cur = p.inventory.get(k).copied().unwrap_or(0.0);
            p.inventory.insert(k.to_string(), cur.max(v));
        }
        p.starter_given = true;
        need::message(world, "サバイバル開始: 最初の資材を受け取りました（I でインベントリ）");
    }
}

/// 構築物の重心と速度（質量の重みつき）
fn com_vel(c: &crate::core::construct::Construct) -> (V3, V3) {
    let m: f64 = c.mass.iter().sum();
    if m <= 0.0 {
        return ([0.0; 3], [0.0; 3]);
    }
    let mut p = [0.0; 3];
    let mut v = [0.0; 3];
    for (k, w) in c.mass.iter().enumerate() {
        if let Some(x) = c.pos.get(k) {
            p = v3::madd(p, *x, *w);
        }
        if let Some(x) = c.vel.get(k) {
            v = v3::madd(v, *x, *w);
        }
    }
    (v3::scl(p, 1.0 / m), v3::scl(v, 1.0 / m))
}

/// 要る：World::orbit_info(pos, vel)。仮：同じ二体問題の計算のうち (高さ, 近点, 遠点)（地表からの高さ）だけ
fn orbit_brief(world: &World, pos: V3, vel: V3) -> Option<(f64, f64, f64)> {
    let pl = devices::nearest_planet(world, pos)?;
    let pl = &world.planets[pl];
    let mu = pl.gm * world.settings.f("gravity_scale", 1.0);
    let rad = pl.radius;
    let r = v3::sub(pos, pl.center);
    let rn = v3::norm(r);
    let alt = rn - rad;
    if mu <= 0.0 {
        return Some((alt, alt, f64::INFINITY));
    }
    let energy = v3::dot(vel, vel) / 2.0 - mu / rn;
    let h = v3::norm(v3::cross(r, vel));
    let e = (1.0 + 2.0 * energy * h * h / (mu * mu)).max(0.0).sqrt();
    if energy < 0.0 {
        let a = -mu / (2.0 * energy);
        Some((alt, a * (1.0 - e) - rad, a * (1.0 + e) - rad))
    } else {
        Some((alt, (h * h / mu) / (1.0 + e) - rad, f64::INFINITY))
    }
}

/// 手持ちの燃料をタンクに入れる（入りきらない分は手元に残る）
fn fill_tank(world: &mut World, cid: &str, i: usize) -> Option<String> {
    let reg = world.registry.clone();
    let have = world.player().inventory.get("fuel").copied().unwrap_or(0.0);
    let c = world.constructs.get_mut(cid)?;
    let dd = c.dev_def(i)?.clone();
    let cap = devices::params_of(&dd).f("capacity", 0.0);
    let d = c.devs[i].as_mut()?;
    let name = d.name.clone();
    let cont = obj_mut(&mut d.state, "contents");
    let total: f64 = cont.values().map(|v| v.as_f64().unwrap_or(0.0)).sum();
    let room = (cap - total).max(0.0);
    if have <= 0.0 {
        let parts: Vec<String> = cont.iter().filter_map(|(k, v)| {
            let x = v.as_f64().unwrap_or(0.0);
            (x != 0.0).then(|| format!("{} {x:.0}", reg.res_name(k)))
        }).collect();
        let now = if parts.is_empty() { "空".to_string() } else { parts.join(", ") };
        return Some(format!("{name}: {now} / {cap:.0}（燃料を持っていません。硫黄鉱石や水を精錬機で燃料に）"));
    }
    if room <= 0.0 {
        return Some(format!("{name}: 満タンです"));
    }
    let mv = have.min(room);
    let cur = cont.f("fuel", 0.0);
    cont.insert("fuel".into(), num(cur + mv));
    world.player_mut().inventory.insert("fuel".into(), have - mv);
    Some(format!("{name}: 燃料 {mv:.0} を入れました（タンク {:.0}/{cap:.0}、手持ち {:.0}）", total + mv, have - mv))
}

/// 精錬機・加工機：所持品の原料を入れ、できた物を受け取る（何も動かなければ None：ふつうの操作へ）
fn exchange(world: &mut World, cid: &str, i: usize) -> Option<String> {
    let reg = world.registry.clone();
    let dd = world.constructs.get(cid)?.dev_def(i)?.clone();
    let mut moved: Vec<String> = Vec::new();
    let mut got_iron = false;
    {
        let ai = world.actor.min(world.players.len() - 1);
        let (players, constructs) = (&mut world.players, &mut world.constructs);
        let inv = &mut players[ai].inventory;
        let c = constructs.get_mut(cid)?;
        let d = c.devs[i].as_mut()?;
        let store = obj_mut(&mut d.state, "store");
        for k in devices::dev_proc_inputs(&dd).keys() {
            let amt = inv.shift_remove(k).unwrap_or(0.0);
            if amt != 0.0 {
                let cur = store.f(k, 0.0);
                store.insert(k.clone(), num(cur + amt));
                moved.push(format!("{} {amt:.0} 投入", reg.res_name(k)));
            }
        }
        for k in devices::dev_proc_outputs(&dd) {
            let amt = store.remove(&k).and_then(|v| v.as_f64()).unwrap_or(0.0);
            if amt >= 1e-6 {
                let cur = inv.get(&k).copied().unwrap_or(0.0);
                inv.insert(k.clone(), cur + amt);
                moved.push(format!("{} {amt:.0} 回収", reg.res_name(&k)));
                if k == "iron" {
                    got_iron = true;
                }
            }
        }
    }
    if got_iron {
        SurvivalRules::done(world, "iron");
    }
    if moved.is_empty() {
        return None;
    }
    let c = world.constructs.get(cid)?;
    let hint = if c.status.stored > 1.0 || c.status.production > 0.0 { "" } else { "（電気がありません：手回し発電機・太陽光パネル・燃えている推進機をつなげて）" };
    let name = c.devs[i].as_ref().map(|d| d.name.clone()).unwrap_or_default();
    Some(format!("{name}: {}{hint}", moved.join(", ")))
}

impl Addon for SurvivalRules {
    fn name(&self) -> &str {
        "survival"
    }
    fn settings_keys(&self) -> &[&'static str] {
        &["survival"]
    }
    fn resource_rules(&self) -> bool {
        true
    }
    crate::addon_any!();

    fn before_physics(&mut self, world: &mut World, dt: f64) -> HashSet<String> {
        self.goal_t += dt;
        if self.goal_t >= 0.5 {
            self.goal_t = 0.0;
            Self::check_goals(world);
        }
        HashSet::new()
    }

    fn on_load(&mut self, world: &mut World) {
        let a = world.actor.min(world.players.len().saturating_sub(1));
        Self::give_starter(world, a);
    }

    /// マルチプレイ：参加した人にも最初の資材を
    fn on_player_join(&mut self, world: &mut World, player: usize) {
        Self::give_starter(world, player);
    }

    fn on_respawn(&mut self, world: &mut World, player: usize) -> Option<String> {
        let p = world.players.get_mut(player)?;
        let mut lost: IndexMap<String, f64> = IndexMap::new();
        for (k, v) in p.inventory.iter() {
            if *v > 0.0 && !KEEP_ON_RESPAWN.contains(&k.as_str()) {
                lost.insert(k.clone(), *v);
            }
        }
        for k in lost.keys() {
            p.inventory.insert(k.clone(), 0.0);
        }
        if lost.is_empty() {
            return None;
        }
        let t = world.registry.res_text(&lost, "、");
        Some(format!("手持ちの資源をなくしました（{t}）。部屋の収納箱に預けた物は無事です"))
    }

    fn pay(&mut self, world: &mut World, cost: &Cost) -> bool {
        let inv = &world.player().inventory;
        let mut short: IndexMap<String, f64> = IndexMap::new();
        for (k, v) in cost {
            let have = inv.get(k).copied().unwrap_or(0.0);
            if have < *v {
                short.insert(k.clone(), v - have);
            }
        }
        if !short.is_empty() {
            let t = world.registry.res_text(&short, ", ");
            need::message(world, &format!("資源が足りません（不足: {t}）"));
            return false;
        }
        let inv = &mut world.player_mut().inventory;
        for (k, v) in cost {
            let cur = inv.get(k).copied().unwrap_or(0.0);
            inv.insert(k.clone(), cur - v);
        }
        true
    }

    fn refund(&mut self, world: &mut World, cost: &Cost) {
        let inv = &mut world.player_mut().inventory;
        for (k, v) in cost {
            let cur = inv.get(k).copied().unwrap_or(0.0);
            inv.insert(k.clone(), cur + v);
        }
    }

    /// 置いたばかりのバッテリーは空（置き直しで電気が増えないように）
    fn on_device_placed(&mut self, world: &mut World, cid: &str, i: usize) {
        let Some(c) = world.constructs.get_mut(cid) else { return };
        if c.dev_type(i) == Some("battery") {
            if let Some(d) = c.devs[i].as_mut() {
                d.state.insert("charge".into(), num(0.0));
            }
        }
    }

    fn on_dig(&mut self, world: &mut World, _hit: &Hit, resource: &str) {
        Self::gain(world, resource, DIG_AMOUNT);
    }

    fn on_water(&mut self, world: &mut World, _hit: &Hit) -> bool {
        Self::gain(world, "water", WATER_AMOUNT);
        true
    }

    fn interact_device(&mut self, world: &mut World, cid: &str, i: usize) -> Option<String> {
        let t = world.constructs.get(cid)?.dev_type(i)?.to_string();
        match t.as_str() {
            "tank" => fill_tank(world, cid, i),
            "processor" => exchange(world, cid, i),
            _ => None,
        }
    }

    /// 手持ちの燃料が要る（噴かしている間だけ減る）
    fn jetpack(&mut self, world: &mut World, player: usize, dt: f64, thrust_dir: V3) -> Option<(bool, V3)> {
        let p = world.players.get(player)?;
        let rate = p.defn.f("jetpack_fuel_rate", 1.0);
        let usef = rate * dt;
        let have = p.inventory.get("fuel").copied().unwrap_or(0.0);
        if p.on_ground && v3::dot(thrust_dir, p.up) <= 0.0 {
            return Some((have > 0.0, [0.0; 3])); // 地上を歩いているだけなら減らない
        }
        if v3::norm(thrust_dir) > 0.0 {
            if have <= 0.0 {
                if !p.out_of_fuel {
                    need::message(world, "燃料がないのでジェットパックが使えません（硫黄鉱石や水を精錬して燃料に）");
                }
                world.players[player].out_of_fuel = true;
                return Some((false, thrust_dir));
            }
            let p = &mut world.players[player];
            p.inventory.insert("fuel".into(), (have - usef).max(0.0));
            p.out_of_fuel = false;
            return Some((true, thrust_dir));
        }
        Some((have > 0.0, thrust_dir))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn survival_is_a_mode() {
        assert_eq!(mode_of(json!({"mode": "survival"}).as_object().unwrap()), "survival");
        assert_eq!(mode_of(&Dict::new()), "creative");
        assert_eq!(mode_of(json!({"mode": "creative"}).as_object().unwrap()), "creative");
        let s = SurvivalRules::new();
        assert_eq!(s.name(), "survival");
        assert!(s.resource_rules());
        assert_eq!(first_part(goal_text("ore")), "地面を掘って鉱石を 30 集める");
    }
}
