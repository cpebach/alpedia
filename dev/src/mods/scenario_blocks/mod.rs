//! シナリオ再現ブロック（前の mods/scenario_blocks/code）：迎撃砲塔・レーダー・ミサイル発射機（MOD の機器 "type": "custom"）・
//! 燃料ポンプと、そのブロックプログラム。拡張の名前は "weapons"。
//!
//! ミサイルは構築物ではなく軽い「飛ぶ物」（位置・速度だけ）。目標（構築物か地点）へ曲がりながら飛び、
//! 構築物・地面・目標の地点に近づくと爆発する。爆発は近くのブロックを壊す（protected に入れた構築物は壊さない）。
//! 迎撃砲塔は state["data"]["aim"]（向き）と ["fire"]（撃つ頼み）で動き、ビームの線に近いミサイルを壊す。
//!
//! ほかの MOD から：
//! ```ignore
//! let mut w = world.addon::<WeaponsAddon>("weapons").unwrap();
//! w.spawn_missile(time, 位置, 速度, MissileOpt { target: Some(id), ..Default::default() });
//! w.protected.insert(構築物の ID);        // 爆発で壊れない（シナリオの船など）
//! w.take_events();                         // [(種類, 情報)]："intercept"・"hit"・"ground"・"miss"
//! ```
//! 名前で呼ぶなら `world.call_addon("weapons", "spawn_missile", &[json!({"pos": .., "vel": .., "target": .., ...})])`・
//! `"protect"`・`"ignore"`・`"events"`。

pub mod blocks;
pub mod client;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use crate::core::construct::{link_key, Construct, DIRS};
use crate::core::devices::{dev_rebuild_networks, vox_center, world_axis};
use crate::core::hooks::{Addon, AddonRef};
use crate::core::world::{NetRole, World};
use crate::util::v3::{self, V3};
use crate::util::val::{as_f64, as_v3, json, obj_mut, v3_val};
use crate::util::{Dict, Val, ValExt};

pub const MAX_MISSILES: usize = 60;
pub const EFFECT_LIFE: f64 = 1.6;

/// 飛んでいるミサイル
#[derive(Clone, Debug)]
pub struct Missile {
    pub id: i64,
    pub p: V3,
    pub v: V3,
    pub speed: f64,
    pub turn: f64,
    pub target: Option<String>,
    pub point: Option<V3>,
    pub owner: Option<String>,
    pub t0: f64,
    pub life: f64,
    pub blast: f64,
    pub tag: Val,
}

impl Missile {
    fn info(&self) -> Val {
        json!({"id": self.id, "position": v3_val(self.p), "owner": self.owner, "target": self.target, "tag": self.tag})
    }
}

/// spawn_missile の細かい指定
#[derive(Clone, Debug)]
pub struct MissileOpt {
    pub target: Option<String>,
    pub point: Option<V3>,
    pub owner: Option<String>,
    /// None なら速度の大きさ（1 以上）
    pub speed: Option<f64>,
    pub turn: f64,
    pub life: f64,
    pub blast: f64,
    pub tag: Val,
}

impl Default for MissileOpt {
    fn default() -> Self {
        MissileOpt { target: None, point: None, owner: None, speed: None, turn: 1.5, life: 25.0, blast: 1.2, tag: Val::Null }
    }
}

/// 見た目の効果：(種類, 位置, 終点, 時刻)。種類：beam / boom / spark / launch、艦隊戦の
/// lance（太い光）・lance_big・warn（これから撃つ線）・burst・blast（大きな爆発）・charge（撃つ前の赤い光）。_e は敵の色
pub type Effect = (String, V3, Option<V3>, f64);

/// 知らせを受け取る関数（種類, 情報）
pub type Listener = Box<dyn FnMut(&str, &Val)>;

#[derive(Default)]
pub struct WeaponsAddon {
    pub missiles: Vec<Missile>,
    pub effects: Vec<Effect>,
    pub protected: HashSet<String>,
    /// ミサイルが当たらない構築物（遠くの艦隊の張りぼてなど）
    pub ignore: HashSet<String>,
    pub listeners: Vec<Listener>,
    /// 知らせの記録（take_events で取り出す）
    pub events: Vec<(String, Val)>,
    next_id: i64,
    /// (構築物の版, 砲塔の番号, ポンプの番号)
    cache: HashMap<String, (u64, Vec<usize>, Vec<usize>)>,
}

fn behavior(c: &Construct, i: usize) -> Option<String> {
    let d = c.devs.get(i)?.as_ref()?;
    Some(c.reg.device(&d.def)?.s("behavior", "").to_string())
}

fn params(c: &Construct, i: usize) -> Val {
    c.devs.get(i).and_then(|d| d.as_ref()).and_then(|d| c.reg.device(&d.def)).and_then(|dd| dd.get("params").cloned()).unwrap_or(Val::Null)
}

fn data_mut(c: &mut Construct, i: usize) -> Option<&mut Dict> {
    Some(obj_mut(&mut c.devs.get_mut(i)?.as_mut()?.state, "data"))
}

fn active(c: &Construct, i: usize) -> bool {
    c.devs.get(i).and_then(|d| d.as_ref()).map_or(false, |d| d.state.b("active", false))
}

/// 機器のワールドの位置と、向いている方向
pub fn dev_world(c: &Construct, i: usize) -> (V3, V3) {
    let p = vox_center(c, i);
    let dir = c.devs[i].as_ref().map(|d| d.dir).unwrap_or(2);
    let f = world_axis(c, i, dir);
    (p, v3::scl(f, 1.0 / v3::norm(f).max(1e-9)))
}

impl WeaponsAddon {
    pub fn new() -> WeaponsAddon {
        WeaponsAddon { next_id: 1, ..Default::default() }
    }

    /// 知らせを取り出す
    pub fn take_events(&mut self) -> Vec<(String, Val)> {
        std::mem::take(&mut self.events)
    }

    pub fn spawn_missile(&mut self, time: f64, pos: V3, vel: V3, o: MissileOpt) -> Option<i64> {
        if self.missiles.len() >= MAX_MISSILES {
            return None;
        }
        let sp = o.speed.unwrap_or_else(|| v3::norm(vel).max(1.0));
        let id = self.next_id;
        self.next_id += 1;
        self.missiles.push(Missile { id, p: pos, v: vel, speed: sp, turn: o.turn, target: o.target, point: o.point, owner: o.owner, t0: time,
                                     life: o.life, blast: o.blast, tag: o.tag });
        self.effects.push(("launch".into(), pos, None, time));
        Some(id)
    }

    /// 発射機 i から target_point へ撃つ（冷えていなければ false）
    pub fn launch_from(&mut self, world: &mut World, cid: &str, i: usize, target_point: V3) -> bool {
        let time = world.time;
        let Some(c) = world.constructs.get_mut(cid) else { return false };
        if !active(c, i) {
            return false;
        }
        let prm = params(c, i);
        let Some(data) = data_mut(c, i) else { return false };
        if time - data.get("last").and_then(as_f64).unwrap_or(-99.0) < prm.f("cooldown", 1.2) {
            return false;
        }
        data.insert("last".into(), json!(time));
        let (p, f) = dev_world(c, i);
        let sp = prm.f("speed", 55.0);
        let pos = v3::madd(p, f, c.size * 1.2);
        let vel = v3::add(v3::scl(f, sp * 0.6), c.velocity());
        self.spawn_missile(time, pos, vel, MissileOpt { point: Some(target_point), owner: Some(cid.into()), speed: Some(sp), turn: prm.f("turn", 1.5),
                                                       life: prm.f("life", 25.0), blast: prm.f("blast", 1.2), ..Default::default() });
        true
    }

    pub fn turret_ready(time: f64, c: &Construct, i: usize) -> bool {
        let Some(d) = c.devs.get(i).and_then(|d| d.as_ref()) else { return false };
        let shot = d.state.get("data").and_then(|x| x.get("shot")).and_then(as_f64).unwrap_or(-99.0);
        d.state.b("active", false) && time - shot >= params(c, i).f("cooldown", 0.3)
    }

    /// 構築物 c のレーダー（電気が来ていて ON）に映るミサイル：[(位置, 速度, 距離)]（近い順）。自分の撃った物は除く
    pub fn radar_contacts(&self, c: &Construct) -> Vec<(V3, V3, f64)> {
        let mut rng = 0.0f64;
        for i in 0..c.devs.len() {
            if active(c, i) && behavior(c, i).as_deref() == Some("radar") {
                rng = rng.max(params(c, i).f("range", 1500.0));
            }
        }
        if rng <= 0.0 {
            return vec![];
        }
        let com = c.center_of_mass();
        let mut out: Vec<(V3, V3, f64)> = self.missiles.iter().filter(|m| m.owner.as_deref() != Some(c.id.as_str()))
            .map(|m| (m.p, m.v, v3::dist(m.p, com))).filter(|x| x.2 <= rng).collect();
        out.sort_by(|a, b| a.2.total_cmp(&b.2));
        out
    }

    fn ids(&mut self, c: &Construct) -> (Vec<usize>, Vec<usize>) {
        let e = self.cache.get(&c.id);
        if let Some((ver, t, p)) = e {
            if *ver == c.version {
                return (t.clone(), p.clone());
            }
        }
        let mut t = vec![];
        let mut p = vec![];
        for i in 0..c.devs.len() {
            match behavior(c, i).as_deref() {
                Some("turret") => t.push(i),
                Some("pump") => p.push(i),
                _ => {}
            }
        }
        self.cache.insert(c.id.clone(), (c.version, t.clone(), p.clone()));
        (t, p)
    }

    fn tell(&mut self, kind: &str, info: Val) {
        for f in self.listeners.iter_mut() {
            f(kind, &info);
        }
        self.events.push((kind.to_string(), info));
        if self.events.len() > 200 {
            self.events.remove(0);
        }
    }

    /// 燃料ポンプ（ON の間）：後ろの面の配管の区画のタンクから、前（向き）の面の区画のタンクへ流体を送る
    fn pumps(&mut self, world: &mut World, dt: f64) {
        let cids: Vec<String> = world.constructs.keys().cloned().collect();
        for cid in cids {
            let Some(c) = world.constructs.get(&cid) else { continue };
            let (_, pumps) = self.ids(c);
            if pumps.is_empty() {
                continue;
            }
            let c = world.constructs.get_mut(&cid).unwrap();
            if c.dirty || c.devc.net.is_none() {
                dev_rebuild_networks(c);
            }
            for &i in &pumps {
                let Some(d) = c.devs[i].as_ref() else { continue };
                if !d.state.b("enabled", true) {
                    continue;
                }
                let cell = c.cells[i];
                let dv = DIRS[d.dir.min(5)];
                let mut segs = [None, None];
                if let Some(net) = c.devc.net.as_ref() {
                    for (k, sgn) in [-1i64, 1].iter().enumerate() {
                        let nb = [cell[0] + sgn * dv[0], cell[1] + sgn * dv[1], cell[2] + sgn * dv[2]];
                        if let Some(&j) = c.index.get(&nb) {
                            if c.links.contains(&link_key(cell, nb)) {
                                segs[k] = net.pipe_of.get(&j).copied();
                            }
                        }
                    }
                }
                let (src, dst) = (segs[0], segs[1]);
                let moved = match (src, dst) {
                    (Some(s), Some(t)) if s != t => {
                        let net = c.devc.net.as_ref().unwrap();
                        let (sids, dids) = (net.pipes[s].clone(), net.pipes[t].clone());
                        let rate = params(c, i).f("rate", 60.0);
                        Some(pump_move(c, &sids, &dids, rate * dt))
                    }
                    _ => None,
                };
                let data = data_mut(c, i).unwrap();
                match moved {
                    Some(m) => {
                        data.insert("flow".into(), json!(m / dt.max(1e-6)));
                        let tot = data.get("total").and_then(as_f64).unwrap_or(0.0) + m;
                        data.insert("total".into(), json!(tot));
                    }
                    None => {
                        data.insert("flow".into(), json!(0.0));
                    }
                }
            }
        }
    }

    fn turrets(&mut self, world: &mut World) {
        let t = world.time;
        let cids: Vec<String> = world.constructs.keys().cloned().collect();
        for cid in cids {
            let Some(c) = world.constructs.get(&cid) else { continue };
            let (turrets, _) = self.ids(c);
            for i in turrets {
                let c = world.constructs.get_mut(&cid).unwrap();
                if c.devs.get(i).and_then(|d| d.as_ref()).is_none() {
                    continue;
                }
                let req = c.devs[i].as_ref().unwrap().state.get("data").and_then(|x| x.get("fire")).and_then(as_f64);
                let Some(req) = req else { continue };
                if t - req > 0.2 || !Self::turret_ready(t, c, i) {
                    continue;
                }
                let prm = params(c, i);
                let data = data_mut(c, i).unwrap();
                data.shift_remove("fire");
                data.insert("shot".into(), json!(t));
                let aim0 = data.get("aim").and_then(as_v3);
                let (p, f) = dev_world(c, i);
                let mut aim = aim0.unwrap_or(f);
                let n = v3::norm(aim);
                aim = if n > 1e-6 { v3::scl(aim, 1.0 / n) } else { f };
                let rng = prm.f("range", 450.0);
                let start = v3::madd(p, aim, c.size * 0.8);
                let mut end = v3::madd(start, aim, rng);
                let hit_r = prm.f("hit_radius", 3.0);
                let mut best: Option<(f64, usize)> = None;
                for (k, m) in self.missiles.iter().enumerate() {
                    if m.owner.as_deref() == Some(cid.as_str()) {
                        continue;
                    }
                    let rel = v3::sub(m.p, start);
                    let s = v3::dot(rel, aim);
                    if !(0.0..=rng).contains(&s) {
                        continue;
                    }
                    if v3::norm(v3::madd(rel, aim, -s)) <= hit_r && best.map_or(true, |b| s < b.0) {
                        best = Some((s, k));
                    }
                }
                if let Some((s, k)) = best {
                    end = v3::madd(start, aim, s);
                    let m = self.missiles.remove(k);
                    self.effects.push(("boom".into(), m.p, None, t));
                    self.tell("intercept", json!({"by": cid, "missile": m.info()}));
                }
                self.effects.push(("beam".into(), start, Some(end), t));
            }
        }
    }

    fn fly(&mut self, world: &mut World, dt: f64) {
        let t = world.time;
        let ms = std::mem::take(&mut self.missiles);
        let mut keep = vec![];
        for mut m in ms {
            if t - m.t0 > m.life {
                self.effects.push(("spark".into(), m.p, None, t));
                self.tell("miss", json!({"missile": m.info()}));
                continue;
            }
            let mut goal = None;
            if let Some(tc) = m.target.as_ref().and_then(|id| world.constructs.get(id)) {
                if tc.n() > 0 {
                    goal = Some(tc.center_of_mass());
                }
            }
            if goal.is_none() {
                goal = m.point;
            }
            let mut sp = v3::norm(m.v);
            let mut fwd = if sp > 1e-6 { v3::scl(m.v, 1.0 / sp) } else { [0.0, 1.0, 0.0] };
            if let Some(g) = goal {
                let to = v3::sub(g, m.p);
                let l = v3::norm(to);
                if l > 1e-6 {
                    let tgt = v3::scl(to, 1.0 / l);
                    let ang = v3::dot(fwd, tgt).clamp(-1.0, 1.0).acos();
                    let step = m.turn * dt;
                    if ang > 1e-6 {
                        let k = (step / ang).min(1.0);
                        fwd = v3::unit(v3::add(v3::scl(fwd, 1.0 - k), v3::scl(tgt, k)));
                    }
                }
            }
            sp += (m.speed - sp) * (dt * 1.5).min(1.0);
            m.v = v3::scl(fwd, sp);
            m.p = v3::madd(m.p, m.v, dt);
            if self.impact(world, &m) {
                continue;
            }
            keep.push(m);
        }
        // 飛んでいる間に足された物（知らせの中から撃った物）も残す
        keep.append(&mut self.missiles);
        self.missiles = keep;
    }

    /// 当たったら爆発して true
    fn impact(&mut self, world: &mut World, m: &Missile) -> bool {
        let p = m.p;
        let t = world.time;
        for pl in &world.planets {
            if v3::dist(p, pl.center) < pl.bound && pl.shape().sdf(&[p])[0] < 0.3 {
                self.explode(world, m, None);
                return true;
            }
        }
        let armed = t - m.t0 > 0.4;
        if armed && !world.push_sphere(p, 0.6).is_empty() {
            // 景色の箱（街・甲板など）
            self.explode(world, m, None);
            self.tell("ground", json!({"missile": m.info()}));
            return true;
        }
        for cid in world.constructs_near(p, 3.0) {
            let Some(c) = world.constructs.get_mut(&cid) else { continue };
            if c.n() == 0 || (Some(cid.as_str()) == m.owner.as_deref() && !armed) || self.ignore.contains(&cid) {
                continue;
            }
            let size = c.size;
            let dmin = c.centers_cached().iter().map(|q| v3::dist(*q, p)).fold(f64::INFINITY, f64::min);
            if dmin < size * 0.9 + 0.3 {
                self.explode(world, m, Some(cid));
                return true;
            }
        }
        if let (Some(pt), None) = (m.point, &m.target) {
            if v3::dist(p, pt) < 2.0 {
                self.explode(world, m, None);
                return true;
            }
        }
        false
    }

    fn explode(&mut self, world: &mut World, m: &Missile, cid: Option<String>) {
        let t = world.time;
        self.effects.push(("boom".into(), m.p, None, t));
        let Some(cid) = cid else { return };
        self.tell("hit", json!({"construct": cid, "missile": m.info()}));
        if self.protected.contains(&cid) || m.blast <= 0.0 {
            return;
        }
        let Some(c) = world.constructs.get_mut(&cid) else { return };
        let lim = m.blast + c.size * 0.5;
        let idx: Vec<i64> = c.voxel_centers().iter().enumerate().filter(|(_, q)| v3::dist(**q, m.p) < lim).map(|(k, _)| k as i64).collect();
        if idx.is_empty() {
            return;
        }
        let cells: HashSet<[i64; 3]> = idx.iter().map(|&k| c.cells[k as usize]).collect();
        let removed_cells = cells.clone();
        c.remove_voxels(&idx);
        let empty = c.n() == 0;
        for pl in world.players.iter_mut() {
            if let Some((sc, cell)) = &pl.seated {
                if *sc == cid && removed_cells.contains(cell) {
                    pl.seated = None;
                }
            }
        }
        if empty {
            world.constructs.shift_remove(&cid);
            return;
        }
        let c = world.constructs.get_mut(&cid).unwrap();
        c.wake(false);
        let parts = c.split();
        for part in parts {
            world.add_construct(part);
        }
    }
}

/// src の区画のタンクから dst の区画のタンクへ amount まで送る。送った量
fn pump_move(c: &mut Construct, src_ids: &[usize], dst_ids: &[usize], amount: f64) -> f64 {
    let reg = c.reg.clone();
    let tanks = |c: &Construct, ids: &[usize]| -> Vec<(usize, f64)> {
        ids.iter().filter(|&&k| c.dev_type(k) == Some("tank")).map(|&k| (k, c.dev_def(k).map(|dd| params_cap(dd)).unwrap_or(0.0))).collect()
    };
    let (src, dst) = (tanks(c, src_ids), tanks(c, dst_ids));
    let contents = |c: &Construct, k: usize| -> Dict {
        c.devs[k].as_ref().and_then(|d| d.state.get("contents")).and_then(|v| v.as_object()).cloned().unwrap_or_default()
    };
    let mut have: indexmap::IndexMap<String, f64> = indexmap::IndexMap::new();
    for (k, _) in &src {
        for (r, v) in contents(c, *k) {
            let v = as_f64(&v).unwrap_or(0.0);
            if v > 1e-9 && reg.is_fluid(&r) {
                *have.entry(r).or_insert(0.0) += v;
            }
        }
    }
    if have.is_empty() {
        return 0.0;
    }
    let res = if have.contains_key("fuel") {
        "fuel".to_string()
    } else {
        have.iter().fold(None::<(&String, f64)>, |b, (k, v)| if b.map_or(true, |b| *v > b.1) { Some((k, *v)) } else { b }).unwrap().0.clone()
    };
    let used = |d: &Dict| d.values().filter_map(as_f64).sum::<f64>();
    let free: f64 = dst.iter().map(|(k, cap)| (cap - used(&contents(c, *k))).max(0.0)).sum();
    let n = amount.min(have[&res]).min(free);
    if n <= 1e-9 {
        return 0.0;
    }
    let mut left = n;
    for (k, _) in &src {
        let mut d = contents(c, *k);
        let cur = d.get(&res).and_then(as_f64).unwrap_or(0.0);
        let tk = cur.min(left);
        d.insert(res.clone(), json!(cur - tk));
        left -= tk;
        set_contents(c, *k, d);
    }
    let mut left = n;
    for (k, cap) in &dst {
        let mut d = contents(c, *k);
        let tk = (cap - used(&d)).max(0.0).min(left);
        let cur = d.get(&res).and_then(as_f64).unwrap_or(0.0);
        d.insert(res.clone(), json!(cur + tk));
        left -= tk;
        set_contents(c, *k, d);
    }
    n
}

fn params_cap(dd: &Val) -> f64 {
    dd.get("params").map(|p| p.f("capacity", 0.0)).unwrap_or(0.0)
}

fn set_contents(c: &mut Construct, k: usize, d: Dict) {
    if let Some(dev) = c.devs[k].as_mut() {
        dev.state.insert("contents".into(), Val::Object(d));
    }
}

impl Addon for WeaponsAddon {
    fn name(&self) -> &str {
        "weapons"
    }
    fn mod_id(&self) -> &str {
        "scenario_blocks"
    }
    crate::addon_any!();

    fn on_load(&mut self, _world: &mut World) {
        blocks::register();
    }

    fn before_physics(&mut self, world: &mut World, dt: f64) -> HashSet<String> {
        if world.net.as_ref().map_or(false, |n| n.role() == NetRole::Client) {
            return HashSet::new();
        }
        self.turrets(world);
        self.pumps(world, dt);
        self.fly(world, dt);
        let t = world.time;
        self.effects.retain(|e| t - e.3 < EFFECT_LIFE);
        HashSet::new()
    }

    fn net_state(&mut self, _world: &World) -> Option<Val> {
        let r2 = |x: f64| (x * 100.0).round() / 100.0;
        let rv = |v: V3| json!([r2(v[0]), r2(v[1]), r2(v[2])]);
        let m: Vec<Val> = self.missiles.iter().map(|m| json!([m.id, r2(m.p[0]), r2(m.p[1]), r2(m.p[2]), r2(m.v[0]), r2(m.v[1]), r2(m.v[2])])).collect();
        let e: Vec<Val> = self.effects.iter().map(|(k, p, q, t)| json!([k, rv(*p), q.map(rv), r2(*t)])).collect();
        Some(json!({"m": m, "e": e}))
    }

    fn net_apply(&mut self, _world: &mut World, state: &Val) {
        if !state.is_object() {
            return;
        }
        let f = |v: &Val, k: usize| v.get(k).and_then(as_f64).unwrap_or(0.0);
        self.missiles = state.list("m").iter().map(|r| Missile {
            id: r.get(0).and_then(|x| x.as_i64()).unwrap_or(0), p: [f(r, 1), f(r, 2), f(r, 3)], v: [f(r, 4), f(r, 5), f(r, 6)], speed: 0.0, turn: 0.0,
            target: None, point: None, owner: None, t0: 0.0, life: 0.0, blast: 0.0, tag: Val::Null,
        }).collect();
        self.effects = state.list("e").iter().filter_map(|e| {
            Some((e.get(0)?.as_str()?.to_string(), e.get(1).and_then(as_v3)?, e.get(2).and_then(as_v3), e.get(3).and_then(as_f64).unwrap_or(0.0)))
        }).collect();
    }

    fn net_client_tick(&mut self, _world: &mut World, dt: f64) {
        for m in &mut self.missiles {
            m.p = v3::madd(m.p, m.v, dt);
        }
    }

    // --- スクリプト・ブロックプログラムの口
    fn device_prop(&mut self, world: &World, behavior: &str, cid: &str, i: usize, prop: &str) -> Option<Val> {
        if behavior == "turret" && prop == "ready" {
            let c = world.constructs.get(cid)?;
            return Some(Val::Bool(Self::turret_ready(world.time, c, i)));
        }
        None
    }

    fn device_method(&mut self, world: &mut World, behavior: &str, cid: &str, i: usize, method: &str, args: &[Val]) -> Option<Result<Val, String>> {
        let vec = |args: &[Val]| -> Result<V3, String> { args.first().and_then(as_v3).ok_or_else(|| "矢印は [x, y, z] で渡してください".to_string()) };
        match (behavior, method) {
            ("turret", "aim") => Some(vec(args).and_then(|v| {
                let c = world.constructs.get_mut(cid).ok_or("構築物がありません")?;
                data_mut(c, i).ok_or("機器がありません")?.insert("aim".into(), v3_val(v));
                Ok(Val::Null)
            })),
            ("turret", "fire") => {
                let t = world.time;
                Some(world.constructs.get_mut(cid).and_then(|c| data_mut(c, i)).map(|d| {
                    d.insert("fire".into(), json!(t));
                    Val::Null
                }).ok_or_else(|| "機器がありません".to_string()))
            }
            ("launcher", "launch") => Some(vec(args).map(|v| {
                let com = world.constructs.get(cid).map(|c| c.center_of_mass()).unwrap_or([0.0; 3]);
                Val::Bool(self.launch_from(world, cid, i, v3::add(com, v)))
            })),
            _ => None,
        }
    }

    fn api_func(&mut self, world: &mut World, cid: &str, name: &str, _args: &[Val]) -> Option<Result<Val, String>> {
        let c = world.constructs.get(cid)?;
        let cs = || self.radar_contacts(c);
        Some(Ok(match name {
            "missiles" => Val::Array(cs().iter().map(|(p, v, d)| json!({"position": v3_val(*p), "velocity": v3_val(*v), "distance": d})).collect()),
            "missile_count" => json!(cs().len()),
            "nearest_missile" => match cs().first() {
                Some(x) => v3_val(v3::sub(x.0, c.center_of_mass())),
                None => json!([0.0, 0.0, 0.0]),
            },
            "nearest_missile_distance" => json!(cs().first().map(|x| x.2).unwrap_or(0.0)),
            _ => return None,
        }))
    }

    fn call(&mut self, world: &mut World, path: &str, args: &[Val]) -> Option<Val> {
        let a0 = args.first().cloned().unwrap_or(Val::Null);
        match path {
            "spawn_missile" => {
                let o = MissileOpt {
                    target: a0.get("target").and_then(|x| x.as_str()).map(String::from),
                    point: a0.get("point").and_then(as_v3),
                    owner: a0.get("owner").and_then(|x| x.as_str()).map(String::from),
                    speed: a0.get("speed").and_then(as_f64),
                    turn: a0.f("turn", 1.5),
                    life: a0.f("life", 25.0),
                    blast: a0.f("blast", 1.2),
                    tag: a0.get("tag").cloned().unwrap_or(Val::Null),
                };
                let id = self.spawn_missile(world.time, a0.get("pos").and_then(as_v3)?, a0.get("vel").and_then(as_v3).unwrap_or([0.0; 3]), o);
                Some(id.map(Val::from).unwrap_or(Val::Null))
            }
            "protect" => {
                self.protected.insert(a0.as_str()?.to_string());
                Some(Val::Null)
            }
            "ignore" => {
                self.ignore.insert(a0.as_str()?.to_string());
                Some(Val::Null)
            }
            "events" => Some(Val::Array(self.take_events().into_iter().map(|(k, v)| json!([k, v])).collect())),
            _ => None,
        }
    }
}

pub fn world_addon() -> Result<AddonRef, String> {
    blocks::register();
    Ok(Rc::new(RefCell::new(WeaponsAddon::new())))
}
