//! 街パック（ワールド側）：サイバーパンクの街・経済・政治をコアにつなぐ。
//!
//! コアからは hooks::Addon の口だけで呼ばれる。画面側は `world.addon_ref::<CityAddon>("city")` で読み、
//! 操作は `world.call_addon("city", 名前, 値)`（参加者の操作はホストへ送られる）を使う。call の名前は下の `call` の表。

use std::collections::{HashMap, HashSet};

use crate::core::hooks::{Addon, Collider, Hit, MapPlace, Owner, Push};
use crate::core::world::World;
use crate::mods::region::chronicle;
use crate::util::v3::{self, V3};
use crate::util::val::json;
use crate::util::{Val, ValExt};

use super::blockify::Streamer;
use super::cities::{CityHit, CityManager};
use super::types::*;
use super::util::*;
use super::{citylife, metro, politics};

pub struct CityAddon {
    pub cities: CityManager,
    pub blocks: Streamer,
    pol_acc: f64,
    eco_acc: f64,
}

impl Default for CityAddon {
    fn default() -> Self {
        CityAddon { cities: CityManager::none(), blocks: Streamer::default(), pol_acc: 0.0, eco_acc: 0.0 }
    }
}

pub fn stype_kind(st: &str) -> &'static str {
    match st {
        "village" | "cliff" | "under" => "village",
        "farm" => "farm",
        "port" => "port",
        "mine" => "mine",
        "industrial" => "industrial",
        "residential" => "residential",
        _ => "city",
    }
}

fn arg_s(args: &[Val], k: usize) -> &str {
    args.get(k).and_then(|v| v.as_str()).unwrap_or("")
}
fn arg_f(args: &[Val], k: usize) -> f64 {
    args.get(k).and_then(crate::util::val::as_f64).unwrap_or(0.0)
}

impl CityAddon {
    pub fn new() -> CityAddon {
        CityAddon::default()
    }
    pub fn enabled(&self) -> bool {
        self.cities.enabled
    }
    /// 街の番号（id から）
    pub fn index(&self, cid: &str) -> Option<usize> {
        self.cities.by_id.get(cid).copied()
    }
    /// 自宅：(街の番号, 部屋の番号)
    pub fn home(&self, world: &World) -> Option<(usize, usize)> {
        let hid = citylife::home_id(world)?;
        for (ci, c) in self.cities.cities.iter().enumerate() {
            if let Some(hi) = c.homes.iter().position(|h| h.id == hid) {
                return Some((ci, hi));
            }
        }
        None
    }
    pub fn can_use_home(&self, world: &World, hid: &str) -> bool {
        citylife::can_use(world, &self.cities, hid)
    }
    /// 部屋を id で探す：(街の番号, 部屋の番号)
    pub fn find_home(&self, hid: &str) -> Option<(usize, usize)> {
        for (ci, c) in self.cities.cities.iter().enumerate() {
            if let Some(hi) = c.homes.iter().position(|h| h.id == hid) {
                return Some((ci, hi));
            }
        }
        None
    }

    /// 軌道上の街に固定された構築物：{街 ID: [構築物 ID]}
    fn anchored(&mut self, world: &mut World) -> HashMap<String, Vec<String>> {
        let mut out: HashMap<String, Vec<String>> = HashMap::new();
        for c in world.constructs.values_mut() {
            let Some(a) = c.anchor_to.clone() else { continue };
            if !self.cities.enabled || !self.cities.by_id.contains_key(&a) {
                c.anchor_to = None;
                c.release_frame();
                continue;
            }
            out.entry(a).or_default().push(c.id.clone());
        }
        out
    }

    /// E：軌道上の街に固定する／切り離す
    pub fn anchor_toggle(&mut self, world: &mut World, cid: &str) -> Option<String> {
        let c = world.constructs.get_mut(cid)?;
        if let Some(a) = c.anchor_to.take() {
            c.release_frame();
            c.wake(false);
            let cname = self.cities.get(&a).map_or("街".to_string(), |x| x.name.clone());
            return Some(format!("{} を {} から切り離しました", c.name, cname));
        }
        if !self.cities.enabled {
            return None;
        }
        let k: Vec<V3> = c.contact_cores().into_iter().filter(|p| !p.iter().any(|x| x.is_nan())).collect();
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for p in &c.pos {
            for a in 0..3 {
                lo[a] = lo[a].min(p[a]);
                hi[a] = hi[a].max(p[a]);
            }
        }
        let (size, name) = (c.size, c.name.clone());
        let kf: Vec<f64> = k.iter().flatten().copied().collect();
        for bx in self.cities.boxes_for_p(&world.planets, lo, hi, 1.0) {
            let city = &self.cities.cities[bx.city];
            if !(city.kind == "orbit" || city.kind == "wreck") || k.is_empty() {
                continue;
            }
            let cf: Vec<f64> = bx.c.iter().flatten().copied().collect();
            let af: Vec<f64> = bx.a.iter().flat_map(|m| m.iter().flatten().copied().collect::<Vec<_>>()).collect();
            let ef: Vec<f64> = bx.e.iter().flatten().copied().collect();
            let Ok((d, _, _)) = crate::phys::kern_api::box_sdf(&kf, &cf, &af, &ef) else { continue };
            if d.iter().copied().fold(f64::INFINITY, f64::min) < size * 0.5 + 0.35 {
                let (id, cn) = (city.id.clone(), city.name.clone());
                if let Some(c) = world.constructs.get_mut(cid) {
                    c.anchor_to = Some(id);
                }
                return Some(format!("{name} を {cn} に固定しました（推進機で街ごと動かせます。もう一度 E で切り離し）"));
            }
        }
        None
    }

    /// NPC に話しかけた（言葉を返す）
    pub fn npc_talk(&mut self, world: &mut World, ci: usize, ni: usize) -> String {
        let t = world.time;
        let tip = if self.cities.cities[ci].npcs[ni].gossip { Some(metro::tip(world, &self.cities, ci, t)) } else { None };
        let mut npc = self.cities.cities[ci].npcs[ni].clone();
        let line = citylife::talk_line(&self.cities.cities[ci], &mut npc, tip);
        self.cities.cities[ci].npcs[ni] = npc;
        line
    }
}

impl Addon for CityAddon {
    crate::addon_any!();
    fn name(&self) -> &str {
        "city"
    }
    fn mod_id(&self) -> &str {
        "city"
    }
    fn settings_keys(&self) -> &[&'static str] {
        &["city_state", "economy", "politics"]
    }

    fn on_load(&mut self, world: &mut World) {
        self.cities = CityManager::new(world);
        if self.cities.enabled {
            self.cities.clear_overlaps(world);
        }
        self.blocks = Streamer::new(world);
        citylife::eco_state(world);
        if self.cities.enabled {
            citylife::give_starter(world);
        }
        politics::init(world, &mut self.cities);
    }

    fn on_save(&mut self, world: &mut World) {
        if self.cities.enabled {
            world.settings.insert("city_state".into(), self.cities.to_state());
            self.blocks.save(world);
        }
    }

    fn save_skip(&mut self, world: &mut World) -> HashSet<String> {
        if self.cities.enabled {
            self.blocks.save_skip(world)
        } else {
            HashSet::new()
        }
    }

    fn map_places(&mut self, _world: &World) -> Vec<MapPlace> {
        if !self.cities.enabled {
            return vec![];
        }
        let mut out = vec![];
        for c in &self.cities.cities {
            if c.stype == "metro" || c.stype == "works" {
                continue;
            }
            let kind = if c.kind == "orbit" { "orbit" } else { stype_kind(&c.stype) };
            let r = if c.radius > 0.0 { c.radius } else { 60.0 };
            out.push(MapPlace {
                id: format!("city:{}", c.id),
                name: format!("{}{}", c.name, if c.fallen { "（廃墟）" } else { "" }),
                kind: kind.into(),
                planet: c.host,
                pos: c.x,
                radius: r + if c.kind == "orbit" { 250.0 } else { 120.0 },
            });
        }
        out
    }

    fn map_detail(&mut self, world: &World, place_id: &str) -> Option<Vec<String>> {
        if !place_id.starts_with("city:") || !self.cities.enabled {
            return None;
        }
        let c = self.cities.get(&place_id[5..])?;
        let info = citylife::region_info(c);
        let mut lines = vec![format!("{}：{}", info.name, info.note)];
        if c.kind != "wreck" {
            let s = world.settings.get("politics").and_then(|p| p.get("cities")).and_then(|x| x.get(&c.id));
            let tension = s.map_or(0.0, |s| s.f("tension", 0.0));
            let plan = s.map_or(false, |s| s.get("plan").map_or(false, crate::util::val::truthy));
            lines.push(format!("緊張 {tension:.0}{}", if plan { "（計画あり）" } else { "" }));
        }
        let n = c.npcs.iter().filter(|x| x.role == "trader").count();
        if n > 0 {
            lines.push(format!("商人 {n} 人"));
        }
        if c.kind != "wreck" {
            let links = world.addon_ref::<crate::mods::megalopolis::MegaAddon>("megalopolis").map_or(Default::default(), |m| m.links(&format!("t:{}", c.id)));
            lines.extend(chronicle::lines(&chronicle::of(&c.id, if c.stype.is_empty() { &c.kind } else { &c.stype }, c.origin, &links)));
        }
        Some(lines)
    }

    fn before_physics(&mut self, world: &mut World, dt: f64) -> HashSet<String> {
        politics::update(world, &mut self.cities, &mut self.pol_acc, dt);
        if self.cities.enabled {
            self.eco_acc += dt;
            if self.eco_acc >= 2.0 {
                self.eco_acc = 0.0;
                metro::pay_properties(world, &self.cities);
            }
        }
        let anchored = self.anchored(world);
        let mut out = HashSet::new();
        if self.cities.enabled {
            let mut masses: HashMap<String, f64> = HashMap::new();
            for (cid, lst) in &anchored {
                let Some(&ci) = self.cities.by_id.get(cid) else { continue };
                for id in lst {
                    let Some(c) = world.constructs.get_mut(id) else { continue };
                    let city = &mut self.cities.cities[ci];
                    c.hold_in_frame(city.r, city.x, city.v, city.w);
                    if city.kind == "orbit" && c.force.iter().any(|f| *f != [0.0; 3]) {
                        for (p, f) in c.pos.iter().zip(c.force.iter()) {
                            city.force = add(city.force, *f);
                            city.torque = add(city.torque, cross(sub(*p, city.x), *f));
                        }
                    }
                    *masses.entry(cid.clone()).or_insert(0.0) += c.total_mass();
                }
            }
            self.cities.step(world, dt, &masses);
            for (cid, lst) in &anchored {
                let Some(&ci) = self.cities.by_id.get(cid) else { continue };
                let city = &self.cities.cities[ci];
                for id in lst {
                    if let Some(c) = world.constructs.get_mut(id) {
                        c.move_with_frame(city.r, city.x, city.v, city.w);
                    }
                    out.insert(id.clone());
                }
            }
        }
        out
    }

    fn colliders(&mut self, world: &World, lo: V3, hi: V3, margin: f64) -> Vec<Collider> {
        if !self.cities.enabled || self.cities.cities.is_empty() {
            return vec![];
        }
        let mut out = vec![];
        for bx in self.cities.boxes_for_p(&world.planets, lo, hi, margin) {
            let city = &self.cities.cities[bx.city];
            let owner = Owner { addon: "city".into(), id: city.id.clone(), moving: city.is_moving(), vel: city.v, ang_vel: city.w, origin: city.x };
            for i in 0..bx.c.len() {
                out.push(Collider { owner: owner.clone(), c: bx.c[i], a: bx.a[i], e: bx.e[i], part: bx.idx[i] as i64 });
            }
        }
        out
    }

    fn after_physics(&mut self, world: &mut World, cons: &[String]) {
        if !self.cities.enabled {
            return;
        }
        self.blocks.update(world, &self.cities, None);
        for cid in cons {
            let Some(c) = world.constructs.get(cid) else { continue };
            let evs = c.ext_events.clone();
            for ev in evs {
                if ev.owner.addon != "city" {
                    continue;
                }
                let Some(&ci) = self.cities.by_id.get(&ev.owner.id) else { continue };
                let city = &mut self.cities.cities[ci];
                if !ev.damage.is_empty() {
                    let before = city.alive();
                    for (part, v) in &ev.damage {
                        if *part >= 0 {
                            city.hit(*part as usize, *v);
                        }
                    }
                    if before > 0 && city.alive() == 0 {
                        let msg = format!("{} は壊滅しました", city.name);
                        world.message(&msg);
                    }
                }
                if !ev.impulses.is_empty() && city.is_moving() {
                    for (j, p) in ev.impulses.iter().zip(ev.points.iter()) {
                        city.impulse = add(city.impulse, *j);
                        city.ang_impulse = add(city.ang_impulse, cross(sub(*p, city.x), *j));
                    }
                }
            }
        }
    }

    fn raycast(&mut self, world: &World, o: V3, d: V3, max_t: f64) -> Option<Hit> {
        if !self.cities.enabled {
            return None;
        }
        let (h, t, n) = self.cities.raycast(&world.planets, world.time, o, d, max_t)?;
        let (kind, ci, extra) = match h {
            CityHit::Part { city, part } => ("city", city, json!({"part": part, "placeable": true})),
            CityHit::Npc { city, npc } => ("npc", city, json!({"npc": npc, "npc_id": self.cities.cities[city].npcs[npc].id})),
        };
        Some(Hit { kind: kind.into(), t, point: madd(o, d, t), normal: n, addon: Some(self.cities.cities[ci].id.clone()), extra, ..Default::default() })
    }

    fn push_sphere(&mut self, world: &World, center: V3, r: f64) -> Vec<Push> {
        if !self.cities.enabled {
            return vec![];
        }
        self.cities
            .push_sphere(&world.planets, center, r)
            .into_iter()
            .map(|(p, n, ci)| {
                let c = &self.cities.cities[ci];
                Push { push: p, normal: n, owner: Owner { addon: "city".into(), id: c.id.clone(), moving: c.is_moving(), vel: c.v, ang_vel: c.w, origin: c.x } }
            })
            .collect()
    }

    fn interact(&mut self, world: &mut World, cid: &str, _i: usize) -> Option<String> {
        self.anchor_toggle(world, cid)
    }

    fn on_placed(&mut self, world: &mut World, hit: &Hit, cid: &str) {
        if hit.kind != "city" {
            return;
        }
        let Some(city) = hit.addon.as_ref().and_then(|id| self.cities.get(id)) else { return };
        let Some(c) = world.constructs.get_mut(cid) else { return };
        for k in 0..c.vel.len().min(c.pos.len()) {
            c.vel[k] = city.point_velocity(c.pos[k]);
        }
        if city.kind == "orbit" || city.kind == "wreck" {
            c.anchor_to = Some(city.id.clone());
        }
    }

    fn on_player_join(&mut self, world: &mut World, player: usize) {
        if self.cities.enabled {
            world.as_player(player, citylife::give_starter);
        }
    }

    fn net_state(&mut self, world: &World) -> Option<Val> {
        if !self.cities.enabled {
            return None;
        }
        Some(json!({"cities": self.cities.to_state(), "eco": world.settings.get("economy").cloned().unwrap_or(Val::Null),
                    "pol": world.settings.get("politics").cloned().unwrap_or(Val::Null)}))
    }

    fn net_apply(&mut self, world: &mut World, st: &Val) {
        if !self.cities.enabled {
            return;
        }
        if let Some(cs) = st.get("cities").and_then(|v| v.as_object()) {
            for (cid, d) in cs {
                let Some(c) = self.cities.get_mut(cid) else { continue };
                let mut want = vec![0i64; c.n_buildings()];
                if let Some(b) = d.get("b").and_then(|b| b.as_object()) {
                    for (k, v) in b {
                        if let (Ok(k), Some(v)) = (k.parse::<usize>(), crate::util::val::as_i64(v)) {
                            if k < want.len() {
                                want[k] = v;
                            }
                        }
                    }
                }
                if c.state() != want.as_slice() {
                    c.load_state(&json!({"b": d.get("b").cloned().unwrap_or(json!({}))}));
                }
                if d.get("x").is_some() {
                    if let Some(k) = d.get("kind").and_then(|k| k.as_str()) {
                        c.kind = k.into();
                    }
                    c.x = d.v3("x").unwrap_or(c.x);
                    c.v = d.v3("v").unwrap_or(c.v);
                    c.r = d.get("R").and_then(as_m3).unwrap_or(c.r);
                    c.w = d.v3("w").unwrap_or(c.w);
                }
            }
        }
        for (key, new) in [("economy", st.get("eco")), ("politics", st.get("pol"))] {
            if let Some(Val::Object(n)) = new {
                world.settings.insert(key.into(), Val::Object(n.clone()));
            }
        }
    }

    fn net_client_tick(&mut self, _world: &mut World, dt: f64) {
        if !self.cities.enabled {
            return;
        }
        for c in self.cities.cities.iter_mut() {
            if c.kind != "orbit" {
                continue;
            }
            c.x = madd(c.x, c.v, dt);
            let wn = norm(c.w);
            if wn > 1e-12 {
                c.r = v3::mm(&rot(c.w, wn * dt), &c.r);
            }
        }
    }

    fn respawn_point(&mut self, world: &mut World, _player: usize) -> Option<V3> {
        let (ci, hi) = self.home(world)?;
        let city = &self.cities.cities[ci];
        let home = &city.homes[hi];
        if !citylife::can_use(world, &self.cities, &home.id) {
            return None;
        }
        let up = match world.nearest_planet(city.x) {
            Some(pi) => world.planets[pi].up(city.x),
            None => [city.r[0][1], city.r[1][1], city.r[2][1]],
        };
        Some(madd(city.to_world(home.door), up, 1.2))
    }

    fn interact_device(&mut self, world: &mut World, cid: &str, i: usize) -> Option<String> {
        let c = world.constructs.get(cid)?;
        let d = c.devs.get(i)?.as_ref()?;
        let b = world.registry.device(&d.def).and_then(|x| x.get("behavior")).and_then(|x| x.as_str()).unwrap_or("").to_string();
        if b != "bed" && b != "elevator" {
            return None;
        }
        let hid = d.state.get("data").and_then(|x| x.get("home")).and_then(|x| x.as_str())?.to_string();
        if hid.is_empty() {
            return None;
        }
        let name = self.find_home(&hid).map_or("部屋".to_string(), |(ci, hi)| self.cities.cities[ci].homes[hi].name.clone());
        if !citylife::can_use(world, &self.cities, &hid) {
            let what = if b == "bed" { "ベッド" } else { "専用のエレベーター" };
            return Some(format!("{name} の{what}です（不動産屋で買うか借りると使えます）"));
        }
        if b == "bed" {
            citylife::set_home(world, &hid);
        }
        None
    }

    /// 名前で呼ぶ操作（画面から。参加者の操作はホストへ送られてここで動く）。街・部屋・NPC は id で渡す
    fn call(&mut self, world: &mut World, path: &str, args: &[Val]) -> Option<Val> {
        let city_at = |s: &Self, k: usize| s.cities.by_id.get(arg_s(args, k)).copied();
        let msg = |s: String| Some(Val::from(s));
        match path {
            "economy.buy" => {
                let ci = city_at(self, 0)?;
                msg(citylife::buy(world, &mut self.cities, ci, arg_s(args, 1), arg_f(args, 2)))
            }
            "economy.sell" => {
                let ci = city_at(self, 0)?;
                msg(citylife::sell(world, &mut self.cities, ci, arg_s(args, 1), arg_f(args, 2)))
            }
            "economy.dept_buy" => {
                let ci = city_at(self, 0)?;
                msg(metro::dept_buy(world, &mut self.cities, ci, arg_s(args, 1), arg_f(args, 2)))
            }
            "economy.claim_escrow" => msg(citylife::claim_escrow(world)),
            "economy.buy_home" | "economy.rent_home" => {
                let (ci, hi) = self.find_home(arg_s(args, 0))?;
                let city = self.cities.cities[ci].clone();
                let home = city.homes[hi].clone();
                msg(if path == "economy.buy_home" { citylife::buy_home(world, &city, &home) } else { citylife::rent_home(world, &city, &home) })
            }
            "economy.buy_property" => msg(metro::buy_property(world, &self.cities, arg_s(args, 0))),
            "economy.store" => Some(Val::from(citylife::store(world, arg_s(args, 0), arg_s(args, 1), arg_f(args, 2)))),
            "economy.set_home" => {
                citylife::set_home(world, arg_s(args, 0));
                Some(Val::Null)
            }
            "economy.job_talk" => {
                let ci = city_at(self, 0)?;
                let ni = arg_f(args, 1) as usize;
                let city = self.cities.cities[ci].clone();
                let name = city.npcs.get(ni)?.name.clone();
                msg(metro::job_talk(world, &city, &name))
            }
            "economy.job_act" => {
                let ci = city_at(self, 0)?;
                let city = self.cities.cities[ci].clone();
                msg(metro::job_act(world, &city, arg_s(args, 1), arg_f(args, 2) as usize))
            }
            "npc.talk" => {
                let ci = city_at(self, 0)?;
                let ni = arg_f(args, 1) as usize;
                if ni >= self.cities.cities[ci].npcs.len() {
                    return None;
                }
                msg(self.npc_talk(world, ci, ni))
            }
            "politics.persuade" => {
                let ci = city_at(self, 0)?;
                msg(politics::persuade(world, &self.cities, ci))
            }
            "politics.urge_defense" => {
                let ci = city_at(self, 0)?;
                msg(politics::urge_defense(world, &self.cities, ci))
            }
            "politics.retarget" => {
                let ci = city_at(self, 0)?;
                let ti = city_at(self, 1)?;
                msg(politics::retarget(world, &self.cities, ci, ti))
            }
            "anchor_toggle" => self.anchor_toggle(world, arg_s(args, 0)).map(Val::from),
            _ => None,
        }
    }
}
