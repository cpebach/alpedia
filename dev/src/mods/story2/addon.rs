//! ストーリー vol.2（ワールド側）：舞台を作る、章と目標の進み方、人物の立ち位置、ミサイルの雨。
//!
//! 状態は world.settings["story2"]（形は vol.1 の `story::addon` と同じ）。vol.2 だけの欄：
//!     flags.t_<人・物>  いちどでも話した・触れた　flags.ask  いま出す選ぶ欄の名前（台本の CHOICES）
//! セリフ・ムービーの列は `story::flow`、章のオートセーブは `story::addon::save_chapter` を使う。
//! 会話の文は全部、台本の TALK（章 → 相手 → first・wait・again）にある。

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use indexmap::IndexMap;
use serde_json::json;

use crate::core::buildkit::{self, anchored, construct_from_voxels, MapSpawnOpt, Vox};
use crate::core::construct::{Cell, Construct, DevIn};
use crate::core::hooks::{Addon, Collider, Hit, Item, Push};
use crate::core::paint::mats;
use crate::core::scenery::{self, Map, Scenery};
use crate::core::world::World;
use crate::mods::scenario_blocks::{MissileOpt, WeaponsAddon};
use crate::mods::soredemo_cast::CastAddon;
use crate::mods::story::addon::{add_cell, cell_world, dev_def, dev_state, is_client, save_chapter, sb, sf};
use crate::mods::story::client::Host;
use crate::mods::story::script::{Chapter, Choice, Line, SYS};
use crate::mods::story::{flow, programs, sites};
use crate::script::blocks;
use crate::util::rng::Rng;
use crate::util::v3::{self, madd, sub, V3};
use crate::util::val::truthy;
use crate::util::{Val, ValExt};

use super::script::{ix, script};
use super::stage::{self, Bridge};

const CHECK_EVERY: f64 = 0.2;
const HINT_AFTER: f64 = 75.0;
/// 撃ち落とすミサイルの数（第6章）
const SHOTS: i64 = 10;
const OWNER: &str = "story2";

/// 留め具・がれきを外す艦：(役, 名前, 章, 外す物)
const BREAK: [(&str, &str, &str, &[Cell]); 3] = [("scrap", "廃船", "scrap", &stage::SCRAP_CLAMPS), ("wreck", "墜落した艦", "rescue", &stage::HATCH),
    ("rebel", "反乱旗艦", "breaker", &stage::REBEL_CLAMPS)];

fn break_vox(role: &str) -> Vec<Vox> {
    match role {
        "scrap" => stage::scrap(),
        "wreck" => stage::wreck(),
        _ => stage::rebel(),
    }
}
/// 章が済んだあとの形：留め具と、切り離して地面に落ちた所を除く
fn broken_vox(role: &str) -> Vec<Vox> {
    let keep = match role {
        "scrap" => 10,
        "rebel" => 16,
        _ => 0,
    };
    let clamps = BREAK.iter().find(|b| b.0 == role).map_or(&[] as &[Cell], |b| b.3);
    break_vox(role).into_iter().filter(|v| v.0[2] >= keep && !clamps.contains(&v.0)).collect()
}

/// キンギの運搬車：vol.1 のホバーバイクを、空気の要らない推進機で
fn bike_vox() -> Vec<Vox> {
    let mut v = sites::bike_voxels();
    for d in v.iter_mut().filter_map(|x| x.2.as_mut()) {
        if d["def"] == "jet" {
            d["def"] = json!("fusion_thruster");
        }
    }
    v
}

/// ワールド側の拡張
#[derive(Default)]
pub struct Story2Addon {
    pub active: bool,
    /// world.settings["story2"]
    pub st: Val,
    /// 月の景色と、ガイアの高軌道の景色
    pub scenes: Vec<Scenery>,
    pub points: IndexMap<String, V3>,
    pub map: Option<Map>,
    pub bridge: Option<Bridge>,
    luna: usize,
    t: f64,
    lights_on: Option<bool>,
    weapon_q: Rc<RefCell<Vec<(String, Val)>>>,
}

impl Story2Addon {
    // ------------------------------------------------------------------ 状態
    fn ch(&self) -> usize {
        self.st["ch"].as_u64().unwrap_or(0) as usize
    }
    pub fn goal(&self, g: &str) -> bool {
        truthy(&self.st["goals"][g])
    }
    pub fn flag(&self, k: &str) -> &Val {
        &self.st["flags"][k]
    }
    pub fn flagb(&self, k: &str) -> bool {
        truthy(self.flag(k))
    }
    fn set_flag(&mut self, k: &str, v: Val) {
        self.st["flags"][k] = v;
    }
    /// その人・物に、この章で話した（触れた）か
    fn talked(&self, k: &str) -> bool {
        self.flagb(&format!("t_{k}"))
    }
    pub fn count(&self, k: &str) -> i64 {
        self.st["cnt"][k].as_i64().unwrap_or(0)
    }
    fn inc(&mut self, k: &str) -> i64 {
        let n = self.count(k) + 1;
        self.st["cnt"][k] = json!(n);
        n
    }
    fn done(&self) -> bool {
        truthy(&self.st["done"])
    }
    fn chapter(&self) -> Option<&'static Chapter> {
        if self.done() {
            return None;
        }
        script().chapters.get(self.ch())
    }
    /// いまの章の id（クリアしたら "end"）
    pub fn cid(&self) -> &'static str {
        self.chapter().map_or("end", |c| c.id.as_str())
    }
    fn story_on(&self) -> bool {
        self.active && truthy(&self.st["built"]) && !self.done()
    }

    // ------------------------------------------------------------------ 構築物・場所
    pub fn con<'w>(&self, w: &'w World, role: &str) -> Option<&'w Construct> {
        flow::con(&self.st, w, role)
    }
    pub fn devpos(&self, w: &World, role: &str, def: &str) -> Option<V3> {
        flow::dev(&self.st, w, role, Some(def), None).map(|(c, i)| c.voxel_center(i))
    }
    fn running(&self, w: &World, role: &str) -> bool {
        flow::dev(&self.st, w, role, Some("computer"), None).map_or(false, |(c, i)| sb(dev_state(c, i), "running"))
    }
    /// 役の艦に残っている、外す物
    fn clamps_left(&self, w: &World, role: &str) -> Vec<Cell> {
        let Some(b) = BREAK.iter().find(|b| b.0 == role) else { return vec![] };
        self.con(w, role).map_or(vec![], |c| b.3.iter().filter(|x| c.index.contains_key(*x)).copied().collect())
    }
    pub fn holes_left(&self, w: &World) -> Vec<Cell> {
        self.con(w, "flagship").map_or(vec![], |c| stage::FLAG_HOLES.iter().filter(|h| !c.index.contains_key(*h)).copied().collect())
    }
    fn modules(&self, w: &World) -> usize {
        self.con(w, "flagship").map_or(0, |c| {
            stage::FLAG_MODULES.iter().filter(|h| c.index.get(*h).map_or(false, |&i| dev_def(c, i) == Some("rocket_module"))).count()
        })
    }
    fn lit(&self, w: &World) -> usize {
        self.con(w, "power").map_or(0, |c| c.devs.iter().flatten().filter(|d| d.def == "fusion_thruster" && sb(Some(&d.state), "lit")).count())
    }
    fn crew(&self) -> [&'static str; 3] {
        ["kingi", "nekosa", "sirotsu"]
    }
    fn crew_n(&self) -> usize {
        self.crew().iter().filter(|k| self.talked(k)).count()
    }
    fn records_n(&self) -> usize {
        (1..4).filter(|k| self.talked(&format!("record{k}"))).count()
    }

    /// 目印の場所（構築物・人物なら今の位置）
    pub fn where_(&self, w: &World, key: &str) -> Option<V3> {
        let npc = |k: &str| w.addon_ref::<CastAddon>("cast").and_then(|c| c.npcs.get(k).map(|n| madd(n.pos, n.up, 1.0)));
        let cell = |role: &str, c: Option<Cell>| Some(cell_world(self.con(w, role)?, c?));
        match key {
            "rivet" => cell("scrap", self.clamps_left(w, "scrap").first().copied()),
            "hatch" => cell("wreck", self.clamps_left(w, "wreck").first().copied()),
            "clamp" => cell("rebel", self.clamps_left(w, "rebel").first().copied()),
            "flagship" => {
                let m = self.con(w, "flagship").and_then(|c| stage::FLAG_MODULES.iter().find(|h| !c.index.contains_key(*h)).copied());
                cell("flagship", self.holes_left(w).first().copied().or(m))
            }
            "valve" => self.devpos(w, "power", "valve"),
            "engine" => {
                let c = self.con(w, "power")?;
                let i = c.devs.iter().position(|d| d.as_ref().map_or(false, |d| d.def == "fusion_thruster" && !sb(Some(&d.state), "lit")))?;
                Some(c.voxel_center(i))
            }
            "crew" => self.crew().iter().find(|k| !self.talked(k)).and_then(|k| npc(k)),
            "record" => (1..4).map(|k| format!("record{k}")).find(|k| !self.talked(k)).and_then(|k| self.points.get(&k).copied()),
            _ => npc(key).or_else(|| self.points.get(key).copied()).or_else(|| self.con(w, key).map(|c| c.center_of_mass())),
        }
    }

    /// 画面に「近くのボタン」を出してよい物か（ほかの章の端末のボタンは出さない）
    pub fn tag_usable(&self, tag: &str) -> bool {
        let c = match tag {
            "melter" => "water",
            "rain" | "storm" | "sunny" => "council",
            "podium" => "founding",
            "captain" => "breaker",
            "record1" | "record2" | "record3" => "parting",
            _ => "star",
        };
        self.cid() == c || (c == "star" && self.done())
    }

    fn near(&self, w: &World, p: Option<V3>, r: f64) -> bool {
        p.map_or(false, |p| w.players.iter().any(|pl| v3::dist(pl.pos, p) < r))
    }

    fn refresh_points(&mut self) {
        self.points = self.scenes.iter().flat_map(|s| s.points.iter().map(|(k, v)| (k.clone(), *v))).collect();
    }

    // ------------------------------------------------------------------ 舞台を作る
    fn put(&mut self, w: &mut World, role: &str, name: &str, vox: &[Vox], place: (f64, f64, f64, f64), size: f64, center: bool) {
        if self.st["ids"].get(role).is_some() {
            return; // もう作った（遊ぶ人が壊した物も作り直さない）
        }
        let Some(m) = self.map.clone() else { return };
        let scenes = self.scenes[..1].to_vec();
        let o = MapSpawnOpt { scenes: &scenes, center, size, ..Default::default() };
        match buildkit::spawn_on_map(w, vox, &m, place, name, &o) {
            Ok(id) => self.st["ids"][role] = json!(id),
            Err(e) => log::error!(target: "story2", "{name} を置けません: {e}"),
        }
    }

    /// 役の構築物を消す（同じ名前の、切り離した部分も）
    fn remove_role(&mut self, w: &mut World, role: &str, name: &str) {
        let id = self.st["ids"][role].as_str().unwrap_or("").to_string();
        w.constructs.retain(|k, c| *k != id && c.name != name);
        for pl in w.players.iter_mut() {
            if pl.seated.as_ref().map_or(false, |s| !w.constructs.contains_key(&s.0)) {
                pl.seated = None;
            }
        }
        if let Some(o) = self.st["ids"].as_object_mut() {
            o.remove(role);
        }
    }

    /// いまの章までに出てくる構築物を、無ければ作る
    fn ensure_constructs(&mut self, w: &mut World) {
        let p = stage::place;
        let k = if self.done() { script().chapters.len() } else { self.ch() };
        self.put(w, "shuttle", "オミクの着陸船", &anchored(&stage::shuttle(), 3), p("shuttle"), 0.5, false);
        self.put(w, "radio", "廃港の通信機", &stage::radio(), p("radio"), 0.5, false);
        self.put(w, "shed", "保管庫", &stage::shed(), p("shed"), 0.5, true);
        self.put(w, "power", "静かの都の発電所", &stage::power(), p("power"), 0.5, false);
        self.put(w, "bike", "キンギの運搬車", &bike_vox(), p("bike"), 0.5, false);
        self.put(w, "battery", "議場の砲台", &stage::battery(), p("battery"), 0.5, false);
        for (role, name, cid, _) in BREAK {
            if role == "rebel" && k < ix(cid) {
                continue; // 反乱旗艦は第7章に下りてくる
            }
            let v = if k > ix(cid) { broken_vox(role) } else { break_vox(role) };
            self.put(w, role, name, &v, p(role), 1.0, false);
        }
        if k >= ix("council") {
            self.put(w, "flagship", "旗艦", &stage::flagship(k > ix("fleet")), p("flagship"), 1.0, false);
        }
        for (role, name, v, place) in stage::decorations() {
            self.put(w, &role, name, &v, place, 0.5, true);
        }
        if k > ix("founding") {
            self.banners(w);
        }
        if k >= ix("star") {
            self.put_bridge(w);
        }
    }

    fn banners(&mut self, w: &mut World) {
        let (x, z) = stage::PODIUM;
        for (k, dx) in [-9.0, -5.5, 4.5, 8.0].iter().enumerate() {
            self.put(w, &format!("banner{k}"), "帝国の旗", &stage::banner(), (x + dx, z + 4.5, 0.0, 0.0), 0.5, false);
        }
    }

    /// 終章の旗艦の甲板（ガイアの高軌道に固定）
    fn put_bridge(&mut self, w: &mut World) {
        let Some(b) = self.bridge.clone().filter(|_| self.st["ids"].get("bridge").is_none()) else { return };
        let size = 0.5;
        let origin = sub(b.top, v3::mv(&b.r, v3::scl(stage::DECK_PIVOT, size)));
        let reg = w.registry.clone();
        match construct_from_voxels(&reg, &stage::bridge(), origin, &b.r, size, "帝国旗艦", None) {
            Ok(c) => {
                let id = w.add_construct(c);
                self.st["ids"]["bridge"] = json!(id);
            }
            Err(e) => log::error!(target: "story2", "旗艦の甲板を置けません: {e}"),
        }
    }

    fn write_scripts(&self, w: &World, only_missing: bool) {
        let sd = w.dir.join("scripts");
        let _ = std::fs::create_dir_all(&sd);
        let power = sites::POWER_SCRIPT.replace("観測基地の電源", "静かの都の発電所").replace("観測基地 電源", "静かの都 発電所");
        for (f, text) in [("radio2.py", stage::RADIO_SCRIPT), ("flag2.py", stage::FLAG_SCRIPT), ("power2.py", power.as_str())] {
            if !(only_missing && sd.join(f).exists()) {
                let _ = std::fs::write(sd.join(f), text);
            }
        }
        for (f, prog) in [("bike.blocks.json", programs::moon_bike_program()), ("intercept.blocks.json", programs::intercept_starter())] {
            if only_missing && sd.join(f).exists() {
                continue;
            }
            if let Err(e) = blocks::save_with_python(&sd, f, &prog) {
                log::error!(target: "story2", "{f} を書けません: {e}");
            }
        }
    }

    fn build_world(&mut self, w: &mut World) {
        self.ensure_constructs(w);
        self.write_scripts(w, false);
        let items = [("material", mats::ALU_BLACK), ("device", "rocket_module"), ("material", "steel"), ("material", mats::ALU_RED), ("material", "glass")];
        w.local_player_mut().hotbar = Some(items.iter()
            .map(|(k, id)| Some(if *k == "material" { Item::Material(id.to_string()) } else { Item::Device(id.to_string()) })).collect());
        self.st["built"] = json!(true);
        self.teleport(w, "wake", None);
        self.enter(w, 0);
        log::info!(target: "story2", "vol.2 のワールドを作りました（構築物 {}）", self.st["ids"].as_object().map_or(0, |o| o.len()));
    }

    /// 赤くない所を外したら、元に戻す（外した留め具はそのまま）。全部外して切り離したあとは見ない
    fn mend(&mut self, w: &mut World, role: &str) {
        let left = self.clamps_left(w, role);
        if left.is_empty() {
            return;
        }
        let clamps = BREAK.iter().find(|b| b.0 == role).map_or(&[] as &[Cell], |b| b.3);
        let Some(c) = flow::con_mut(&self.st, w, role) else { return };
        let vox = break_vox(role);
        if c.n() >= vox.len() - (clamps.len() - left.len()) {
            return;
        }
        let missing: Vec<Vox> = vox.into_iter().filter(|v| !c.index.contains_key(&v.0) && !clamps.contains(&v.0)).collect();
        // となりがある物から順に（まとめて外れた所も、つながった形で戻る）
        let mut rest = missing;
        while !rest.is_empty() {
            let n = rest.len();
            rest.retain(|(cell, mat, d)| {
                let touch = crate::core::construct::DIRS.iter().any(|q| c.index.contains_key(&[cell[0] + q[0], cell[1] + q[1], cell[2] + q[2]]));
                !(touch && add_cell(c, *cell, mat, d.as_ref().map(dev_in)).is_some())
            });
            if rest.len() == n {
                break;
            }
        }
        if !self.event("wrong") {
            w.message("赤くない所は、元どおりに付け直されました");
        }
    }

    // ------------------------------------------------------------------ 進み方
    pub fn say(&mut self, who: &str, text: &str) {
        let t = self.st["now"].as_f64().unwrap_or(0.0);
        flow::say(&mut self.st, t, who, text);
    }
    fn say_all(&mut self, lines: &[Line]) {
        for (who, text) in lines {
            self.say(who, text);
        }
    }

    /// 一度だけのセリフ（この章で初めてなら true）
    fn event(&mut self, key: &str) -> bool {
        let Some(c) = self.chapter() else { return false };
        let Some(a) = self.st["events"].as_array_mut() else { return false };
        if a.iter().any(|x| x.as_str() == Some(key)) {
            return false;
        }
        a.push(json!(key));
        if let Some((who, text)) = c.events.get(key) {
            self.say(who, text);
        }
        if let Some(m) = c.event_movies.get(key) {
            flow::queue(&mut self.st, script(), m);
        }
        true
    }

    fn enter(&mut self, w: &mut World, ch: usize) {
        let st = &mut self.st;
        st["ch"] = json!(ch);
        st["now"] = json!(w.time);
        st["ch_t"] = json!(w.time);
        for k in ["goals", "cnt", "flags"] {
            st[k] = json!({});
        }
        for k in ["hinted", "events"] {
            st[k] = json!([]);
        }
        let Some(c) = script().chapters.get(ch) else { return };
        if let Some(mut wp) = w.addon::<WeaponsAddon>("weapons") {
            wp.missiles.retain(|m| m.tag.as_str() != Some("revolt")); // 前の章のミサイルは消す
        }
        flow::queue(&mut self.st, script(), &c.movie_in);
        self.say(SYS, &format!("―― {} ――", c.title));
        self.say_all(&c.intro);
        if !is_client(w) {
            self.ensure_constructs(w);
            if c.id == "star" {
                self.teleport(w, "star", None);
            }
        }
        self.stage(w);
        self.st["autosave_due"] = json!(ch); // 次のティックで、この章の始めを保存する
    }

    fn finish_chapter(&mut self, w: &mut World) {
        let Some(c) = self.chapter() else { return };
        self.say_all(&c.outro);
        flow::queue(&mut self.st, script(), &c.movie_out);
        match c.id.as_str() {
            "founding" => self.banners(w),
            "revolt" => {
                // 撃ち合いは終わり：砲台は止める
                if let Some(s) = self.computer_mut(w, "battery") {
                    s.insert("running".into(), json!(false));
                }
            }
            "star" => {
                self.st["done"] = json!(true);
                self.st["ch"] = json!(script().chapters.len());
                self.st["credits"] = json!(true); // 画面側がエンドロールを流して credits_done を呼ぶ
                self.stage(w);
                return;
            }
            _ => {}
        }
        let next = self.ch() + 1;
        self.enter(w, next);
    }

    fn computer_mut<'w>(&self, w: &'w mut World, role: &str) -> Option<&'w mut crate::util::Dict> {
        let i = flow::dev(&self.st, w, role, Some("computer"), None)?.1;
        flow::con_mut(&self.st, w, role)?.devs.get_mut(i)?.as_mut().map(|d| &mut d.state)
    }

    fn check(&mut self, w: &mut World, gid: &str) -> bool {
        match gid {
            "radio" => self.running(w, "radio"),
            "rivets" => self.con(w, "scrap").is_some() && self.clamps_left(w, "scrap").is_empty(),
            "hatch" => self.con(w, "wreck").is_some() && self.clamps_left(w, "wreck").is_empty(),
            "clamps" => self.con(w, "rebel").is_some() && self.clamps_left(w, "rebel").is_empty(),
            "valve" => flow::dev(&self.st, w, "power", Some("valve"), None).map_or(false, |(c, i)| sf(dev_state(c, i), "open", 0.0) > 0.0),
            "engine" => self.lit(w) >= 2,
            "ice" => self.count("ice") >= 3,
            "melt" => self.flagb("melt"),
            "ride" => {
                let id = self.con(w, "bike").map(|c| c.id.clone());
                id.is_some() && w.players.iter().any(|p| p.seated.as_ref().map(|s| &s.0) == id.as_ref())
            }
            "reach" => self.near(w, self.where_(w, "wreck"), 16.0),
            "rain" | "storm" | "sunny" | "decide" | "speech" => self.flagb(gid),
            "hull" => self.con(w, "flagship").is_some() && self.holes_left(w).is_empty(),
            "modules" => self.modules(w) >= 4,
            "boot" => self.running(w, "flagship") && self.goal("hull") && self.goal("modules"),
            "prog" => {
                let Ok(p) = blocks::load(&w.dir.join("scripts").join("intercept.blocks.json")) else { return false };
                let txt = p.to_string();
                self.running(w, "battery") && ["nearest_missile", "turret_fire", "turret_aim"].iter().all(|k| txt.contains(k))
            }
            "shots" => self.count("intercepted") >= SHOTS,
            "records" => self.records_n() >= 3,
            "crew" => self.crew_n() >= 3,
            _ => self.talked(gid), // 人・触れる物：話した（触れた）か
        }
    }

    pub fn progress(&self, w: &World, gid: &str) -> String {
        let clamps = |role: &str| {
            let n = BREAK.iter().find(|b| b.0 == role).map_or(0, |b| b.3.len());
            format!("{}/{n}", n - self.clamps_left(w, role).len())
        };
        match gid {
            "rivets" => clamps("scrap"),
            "hatch" => clamps("wreck"),
            "clamps" if self.con(w, "rebel").is_some() => clamps("rebel"),
            "engine" => format!("{}/2", self.lit(w).min(2)),
            "ice" => format!("{}/3", self.count("ice").min(3)),
            "hull" => format!("{}/{}", stage::FLAG_HOLES.len() - self.holes_left(w).len(), stage::FLAG_HOLES.len()),
            "modules" => format!("{}/4", self.modules(w)),
            "shots" => format!("{}/{SHOTS}", self.count("intercepted").min(SHOTS)),
            "records" => format!("{}/3", self.records_n()),
            "crew" => format!("{}/3", self.crew_n()),
            _ => String::new(),
        }
    }

    fn goal_done(&mut self, w: &mut World, gid: &str) {
        match gid {
            "radio" => {
                self.event("voices");
            }
            "rivets" | "clamps" => {
                self.event("split");
            }
            "engine" => {
                self.st["lights"] = json!(true);
                self.event("lit");
            }
            "reach" => {
                self.event("near");
            }
            "hatch" => {
                self.event("open");
                self.stage(w); // シロツが立ち上がる
            }
            "hull" => {
                self.event("hull_ok");
            }
            "sirotsu" if self.cid() == "revolt" => self.set_flag("wave_t", json!(w.time + 3.0)),
            "scope" => {
                self.event("rutero");
                self.event("listen");
            }
            _ => {}
        }
    }

    /// 毎回の確かめ（0.2 秒ごと）：直す・数を見てセリフ
    fn watch(&mut self, w: &mut World) {
        match self.cid() {
            "scrap" => {
                self.mend(w, "scrap");
                if self.clamps_left(w, "scrap").len() == 3 {
                    self.event("half");
                }
            }
            "rescue" => self.mend(w, "wreck"),
            "breaker" => {
                self.mend(w, "rebel");
                if self.clamps_left(w, "rebel").len() == 4 {
                    self.event("half");
                }
            }
            _ => {}
        }
    }

    // --- 第6章：ミサイルの雨（西の地平線から砲台へ） ------------------------------
    fn waves(&mut self, w: &mut World) {
        let t = w.time;
        let Some(wave_t) = self.flag("wave_t").as_f64().filter(|x| t >= *x) else { return };
        let (Some(c), Some(m)) = (self.con(w, "battery"), self.map.as_ref()) else { return };
        let (id, com) = (c.id.clone(), c.center_of_mass());
        let mut rng = Rng::new(((wave_t * 1000.0) as i64).rem_euclid(100000));
        let (src, up) = m.ground(-330.0, 128.0 + rng.uniform(-130.0, 130.0), rng.uniform(70.0, 150.0));
        let v = madd(v3::scl(v3::unit(sub(com, src)), 30.0), up, 8.0);
        self.event("wave");
        if let Some(mut wp) = w.addon::<WeaponsAddon>("weapons") {
            if wp.missiles.iter().filter(|m| m.tag.as_str() == Some("revolt")).count() < 6 {
                wp.spawn_missile(t, src, v, MissileOpt { target: Some(id), speed: Some(42.0), turn: 0.7, life: 30.0, blast: 0.0, tag: json!("revolt"),
                                                         ..Default::default() });
            }
        }
        self.set_flag("wave_t", json!(t + 1.8));
    }

    fn on_weapon(&mut self, kind: &str, info: &Val) {
        if self.cid() != "revolt" || info["missile"]["tag"].as_str() != Some("revolt") {
            return;
        }
        if kind == "intercept" {
            if self.inc("intercepted") >= SHOTS / 2 {
                self.event("half");
            }
        } else if kind == "hit" {
            self.event("hit");
        }
    }

    // ------------------------------------------------------------------ 人物の立ち位置
    fn stage(&mut self, w: &mut World) {
        let reg = w.registry.clone();
        let cid = self.cid();
        let Some(m) = self.map.clone() else { return };
        // (key, 足もと, 上, 向き, ポーズ, 話せるか)
        let mut out: Vec<(&str, V3, V3, V3, Option<&str>, bool)> = vec![];
        for (key, x, z, face, pose) in stage::stands(cid) {
            if key == "omiku" && self.flagb("decide") {
                continue;
            }
            let (p, up) = m.ground(x, z, 0.02);
            out.push((key, p, up, sub(m.ground(face.0, face.1, 0.0).0, p), pose, true));
        }
        if cid == "rescue" {
            if let Some(c) = self.con(w, "wreck") {
                // 艦の中（扉は -Z の面）。がれきをどけるまでは座りこんでいる
                let (r, _) = c.rigid_fit(None);
                let ax = |k: usize| [r[0][k], r[1][k], r[2][k]];
                let p = madd(cell_world(c, stage::WRECK_INSIDE), ax(1), -c.size * 0.5);
                let free = self.goal("hatch");
                out.push(("sirotsu", p, ax(1), v3::neg(ax(2)), Some(if free { "salute" } else { "slump" }), free));
            }
        }
        if let (true, Some(b)) = (matches!(cid, "star" | "end"), &self.bridge) {
            let posing = self.flagb("posing");
            for (key, x, z, face, pose) in stage::DECK_CREW {
                let p = b.point(x, z, 0.02);
                let tgt = if posing { w.local_player().pos } else { b.point(face.0, face.1, 0.0) };
                out.push((key, p, b.col(1), sub(tgt, p), if posing { Some("wave") } else { pose }, true));
            }
        }
        let Some(mut cast) = w.addon::<CastAddon>("cast") else { return };
        cast.clear(Some(OWNER));
        for (key, p, up, face, pose, talk) in out {
            // 昔の姿（少し小さい）と、そのころの呼び名
            let (def, label) = match key {
                "sirotsu" => ("sirotsu_young", Some("シロツ")),
                "nekosa" => ("nekosa_young", Some("ネコサ")),
                k => (k, None),
            };
            cast.place(&reg, key, p, up, face, pose, Some(OWNER), label, talk, Some(def));
        }
    }

    fn teleport(&mut self, w: &mut World, cid: &str, player: Option<usize>) {
        let (p, up, look) = if matches!(cid, "star" | "end") {
            let Some(b) = &self.bridge else { return };
            (b.point(0.0, -3.0, 0.8), b.col(1), b.col(2))
        } else {
            let Some(m) = &self.map else { return };
            let ((x, z), to) = stage::spot(cid);
            let (p, up) = m.ground(x, z, 1.0);
            (p, up, sub(m.ground(to.0, to.1, 1.0).0, p))
        };
        let k = player.unwrap_or(w.actor).min(w.players.len().saturating_sub(1));
        let pl = &mut w.players[k];
        pl.seated = None;
        pl.pos = p;
        pl.vel = [0.0; 3];
        pl.frame = crate::core::world::orbit::UNKNOWN; // 前の場所の公転の速さを足さない
        pl.up = up;
        pl.look_fwd = v3::unit(madd(look, up, -v3::dot(look, up)));
        pl.pitch = 0.0;
    }

    /// 章の始めへ（章の一覧の「ここから」）。それより前の章で済ませることは済ませた状態に、あとの章の物は元どおりにする
    pub fn jump(&mut self, w: &mut World, ch: i64) {
        if !self.active {
            return;
        }
        let s = script();
        let ch = ch.clamp(0, s.chapters.len() as i64 - 1) as usize;
        let cid = s.chapter_ids[ch].clone();
        if is_client(w) {
            self.teleport(w, &cid, None); // 参加者の PC では自分の体を動かすだけ（世界はホストが変える）
            return;
        }
        for (role, name, ..) in BREAK {
            self.remove_role(w, role, name);
        }
        self.remove_role(w, "flagship", "旗艦");
        self.remove_role(w, "bike", "キンギの運搬車");
        if ch <= ix("founding") {
            for k in 0..4 {
                self.remove_role(w, &format!("banner{k}"), "帝国の旗");
            }
        }
        let lit = ch > ix("water");
        if let Some(c) = flow::con_mut(&self.st, w, "power") {
            for d in c.devs.iter_mut().flatten() {
                match d.def.as_str() {
                    "valve" => {
                        d.state.insert("open".into(), json!(if lit { 0.15 } else { 0.0 }));
                    }
                    "fusion_thruster" => {
                        d.state.insert("ignite".into(), json!(lit));
                        d.state.insert("lit".into(), json!(lit));
                    }
                    _ => {}
                }
            }
        }
        for (role, on) in [("radio", ch > 0), ("battery", false)] {
            if let Some(s) = self.computer_mut(w, role) {
                s.insert("running".into(), json!(on));
            }
        }
        self.st["lights"] = json!(lit);
        self.st["done"] = json!(false);
        self.st["credits"] = json!(false);
        self.st["log"] = json!([]);
        self.st["movies"] = json!([]);
        self.teleport(w, &cid, None);
        self.enter(w, ch);
        w.message(&format!("「{}」から始めます", s.chapters[ch].title));
    }

    // ------------------------------------------------------------------ 話す・触れる・選ぶ
    /// 台本の TALK のセリフを出す。最初の 1 つはすぐに、残りは順に。戻り値：その最初のセリフ
    fn talk_lines(&mut self, key: &str, early: bool) -> Option<Line> {
        // エンドロールのあとも、終章の人には話しかけられる
        let cid = if self.done() { "star" } else { self.cid() };
        let t = script().talk.get(cid)?.get(key)?;
        let n0 = self.st["n"].as_i64().unwrap_or(0);
        let first = if early && t.wait.is_some() {
            t.wait.clone()?
        } else if self.talked(key) || self.done() {
            t.again.clone()
        } else {
            self.set_flag(&format!("t_{key}"), json!(true));
            self.say_all(&t.first[1..]);
            t.first.first()?.clone()
        };
        let now = self.st["now"].as_f64().unwrap_or(0.0);
        flow::reply(&mut self.st, now, &first.0, &first.1, n0);
        Some(first)
    }

    /// 景色の触れる物を E
    pub fn talk(&mut self, tag: &str) -> Option<String> {
        if !self.active || !self.tag_usable(tag) {
            return Some("いまは用がない".into());
        }
        match tag {
            "melter" => {
                if self.flagb("melt") {
                    return Some("溶解炉：水が都へ流れている".into());
                }
                if !self.goal("engine") {
                    return Some("溶解炉：電気が来ていない（先に発電所を動かす）".into());
                }
                if self.count("ice") < 3 {
                    return Some("溶解炉：氷が足りない（氷の採掘場で掘ってくる）".into());
                }
                self.set_flag("melt", json!(true));
                Some("溶解炉に氷を入れた。水が配管を走っていく音がする".into())
            }
            "rain" | "storm" | "sunny" => {
                if self.flagb(tag) {
                    return Some("もう話はついている".into());
                }
                self.set_flag("ask", json!(tag));
                None
            }
            "podium" => {
                if !self.goal("crew") {
                    return Some("演壇：まだ早い。先に仲間の 3 人と話そう".into());
                }
                self.set_flag("t_podium", json!(true));
                self.set_flag("ask", json!("speech"));
                None
            }
            _ => {
                let early = match tag {
                    "captain" => !self.goal("clamps"),
                    "order" => !(self.goal("scope") && self.goal("crew")) && !self.done(),
                    _ => false,
                };
                self.talk_lines(tag, early);
                None
            }
        }
    }

    /// いま出す選ぶ欄（その前のセリフを読み終えてから）
    pub fn choice_ready(&self) -> Option<&'static Choice> {
        let c = script().choices.get(self.flag("ask").as_str()?)?;
        let now = self.st["now"].as_f64()?;
        let busy = self.st["log"].as_array().and_then(|a| a.last()).map_or(false, |x| {
            let (who, text) = (x[1].as_str().unwrap_or(""), x[2].as_str().unwrap_or(""));
            now < x[3].as_f64().unwrap_or(0.0) + crate::mods::story::addon::say_time(who, text) * 0.8
        });
        (!busy).then_some(c)
    }

    /// 選んだ（画面の選ぶ欄から）。正しい答えの決まっている欄では、外れたら話しかけるところからやり直し
    pub fn choose(&mut self, w: &mut World, key: &str) {
        let Some(ask) = self.flag("ask").as_str().map(String::from) else { return };
        let Some(c) = script().choices.get(&ask) else { return };
        let Some((_, _, lines)) = c.options.iter().find(|o| o.0 == key) else { return };
        self.say_all(lines);
        self.set_flag("ask", Val::Null);
        if c.ok.is_empty() || c.ok == key {
            let goal = if ask == "parting" { "decide" } else { ask.as_str() };
            self.set_flag(goal, json!(key));
            if ask == "parting" {
                self.stage(w);
            }
        }
    }
}

/// ボクセルの機器の値 → 置くときの形
fn dev_in(d: &Val) -> DevIn {
    DevIn { name: d.get("name").and_then(|n| n.as_str()).map(String::from), state: d.get("state").and_then(|s| s.as_object()).cloned(),
            ..DevIn::new(d.s("def", ""), d.i("dir", 0)) }
}

impl Addon for Story2Addon {
    fn name(&self) -> &str {
        Self::BOOK.id
    }
    fn mod_id(&self) -> &str {
        Self::BOOK.id
    }
    fn settings_keys(&self) -> &[&'static str] {
        &["story2"]
    }
    crate::addon_any!();

    fn on_load(&mut self, w: &mut World) {
        let Some(st) = w.settings.get("story2").filter(|s| s.is_object()).cloned() else { return }; // MOD だけ入れたワールド
        let find = |id: &str| w.planets.iter().position(|p| p.id == id);
        let (Some(ti), Some(li)) = (find("earth"), find("luna")) else {
            log::warn!(target: "story2", "シナリオにはガイアと月ルナが必要です");
            return;
        };
        self.luna = li;
        let m = stage::luna_map(&w.planets[li], li, w.planets[ti].center0);
        let luna = match stage::build_luna(&m) {
            Ok(s) => s,
            Err(e) => {
                log::error!(target: "story2", "月の舞台を作れません: {e}");
                return;
            }
        };
        let (space, bridge) = stage::build_space(w.planets[ti].center, w.planets[ti].radius);
        self.map = Some(m);
        self.scenes = vec![luna, space];
        self.bridge = Some(bridge);
        self.active = true;
        self.st = st;
        let defaults = json!({"built": false, "ch": 0, "goals": {}, "ids": {}, "log": [], "n": 0, "events": [], "hinted": [], "lights": false,
                              "done": false, "ch_t": 0.0, "now": w.time, "movies": [], "seen": [], "cnt": {}, "flags": {}});
        if let (Some(o), Some(d)) = (self.st.as_object_mut(), defaults.as_object()) {
            for (k, v) in d {
                if o.get(k).map_or(true, |x| x.is_null()) {
                    o.insert(k.clone(), v.clone());
                }
            }
        }
        self.refresh_points();
        if !is_client(w) {
            if truthy(&self.st["built"]) {
                self.write_scripts(w, true);
            } else {
                self.build_world(w);
            }
        }
        if let Some(mut wp) = w.addon::<WeaponsAddon>("weapons") {
            let q = self.weapon_q.clone();
            wp.listeners.push(Box::new(move |kind: &str, info: &Val| q.borrow_mut().push((kind.to_string(), info.clone()))));
            if let Some(id) = self.st["ids"]["battery"].as_str() {
                wp.protected.insert(id.to_string());
            }
        }
        self.stage(w);
        w.settings.insert("story2".into(), self.st.clone());
    }

    fn on_save(&mut self, w: &mut World) {
        if self.active {
            w.settings.insert("story2".into(), self.st.clone());
        }
    }

    fn before_physics(&mut self, w: &mut World, dt: f64) -> HashSet<String> {
        let none = HashSet::new();
        if !self.active || !truthy(&self.st["built"]) {
            return none;
        }
        self.st["now"] = json!(w.time);
        self.refresh_points();
        let q = std::mem::take(&mut *self.weapon_q.borrow_mut());
        for (kind, info) in q {
            self.on_weapon(&kind, &info);
        }
        let lights = truthy(&self.st["lights"]);
        if self.lights_on != Some(lights) {
            self.lights_on = Some(lights);
            buildkit::set_light_group(w, "city", lights);
        }
        if let Some(ch) = self.st.get("autosave_due").and_then(|v| v.as_u64()) {
            if let Some(o) = self.st.as_object_mut() {
                o.remove("autosave_due");
            }
            if !is_client(w) && w.dir.exists() {
                w.settings.insert("story2".into(), self.st.clone());
                let id = script().chapters.get(ch as usize).map_or("", |c| c.id.as_str());
                if let Err(e) = save_chapter(w, ch as usize, id) {
                    log::error!(target: "story2", "章のオートセーブに失敗: {e}");
                }
            }
        }
        if self.cid() == "revolt" {
            self.waves(w);
        }
        self.t += dt;
        if self.t < CHECK_EVERY {
            return none;
        }
        self.t = 0.0;
        let Some(c) = self.chapter() else { return none };
        self.watch(w);
        for g in &c.goals {
            if !self.goal(&g.id) && self.check(w, &g.id) {
                self.st["goals"][&g.id] = json!(true);
                w.message(&format!("◎ 達成：{}", g.text.split('（').next().unwrap_or("")));
                self.goal_done(w, &g.id);
            }
        }
        if c.goals.iter().all(|g| self.goal(&g.id)) {
            self.finish_chapter(w);
            return none;
        }
        // ヒント：今の目標（済んでいない最初の物）が 75 秒たっても済まないとき、1 回だけ
        let since = self.st["ch_t"].as_f64().unwrap_or(0.0);
        let Some(g) = c.goals.iter().find(|g| !self.goal(&g.id)) else { return none };
        if self.st["hint_goal"].as_str() != Some(&g.id) {
            self.st["hint_goal"] = json!(g.id);
            self.st["ch_t"] = json!(w.time);
        } else if w.time - since > HINT_AFTER && !self.st["hinted"].as_array().map_or(false, |a| a.iter().any(|x| x.as_str() == Some(&g.id))) {
            if let Some(a) = self.st["hinted"].as_array_mut() {
                a.push(json!(g.id));
            }
            if let Some((who, text)) = c.hints.get(&g.id) {
                self.say(who, text);
            }
        }
        none
    }

    fn colliders(&mut self, _w: &World, lo: V3, hi: V3, margin: f64) -> Vec<Collider> {
        scenery::colliders(&self.scenes, OWNER, lo, hi, margin)
    }
    fn raycast(&mut self, _w: &World, o: V3, d: V3, max_t: f64) -> Option<Hit> {
        scenery::raycast_hit(&self.scenes, OWNER, o, d, max_t)
    }
    fn push_sphere(&mut self, _w: &World, center: V3, r: f64) -> Vec<Push> {
        scenery::push_sphere_scenes(&self.scenes, OWNER, center, r)
    }
    fn scenes_mut(&mut self) -> Option<&mut Vec<Scenery>> {
        Some(&mut self.scenes)
    }

    /// 素材はいつでも、推進モジュールは第5章から。ほかの機器はクリアのあと
    fn item_allowed(&mut self, _w: &World, item: &Item) -> Option<bool> {
        self.story_on().then(|| match item {
            Item::Material(_) => true,
            Item::Device(id) => id == "rocket_module" && self.ch() >= ix("fleet"),
        })
    }
    fn respawn_point(&mut self, w: &mut World, player: usize) -> Option<V3> {
        if !self.active || !truthy(&self.st["built"]) {
            return None;
        }
        self.teleport(w, self.cid(), Some(player));
        w.players.get(player).map(|p| p.pos)
    }
    fn blueprints_allowed(&mut self, _w: &World) -> Option<bool> {
        self.story_on().then_some(false)
    }
    fn block_hint(&mut self, _w: &World, blocks_file: &str) -> Option<Val> {
        (self.active && blocks_file == "intercept.blocks.json" && self.cid() == "revolt" && !self.goal("prog")).then(programs::intercept_solution)
    }

    fn on_npc_talk(&mut self, _w: &mut World, key: &str) -> Option<String> {
        if !self.active {
            return None;
        }
        let parting = self.cid() == "parting" && key == "omiku";
        let (who, text) = self.talk_lines(key, parting && !self.goal("records"))?;
        if parting && self.talked(key) && !self.flagb("decide") {
            self.set_flag("ask", json!("parting"));
        }
        Some(format!("{who}「{text}」"))
    }

    fn on_dig(&mut self, w: &mut World, hit: &Hit, _resource: &str) {
        if !self.active || self.cid() != "water" || self.flagb("melt") {
            return;
        }
        let Some(p) = self.points.get("ice").copied() else { return };
        if v3::dist(hit.point, p) < stage::ICE_R + 2.0 {
            let n = self.inc("ice");
            w.message(&format!("氷を掘った（{}/3）", n.min(3)));
            self.event("ice1");
        }
    }

    /// 推進モジュールは、艦尾を向くようにそろえる
    fn on_device_placed(&mut self, w: &mut World, cid: &str, i: usize) {
        if !self.active || self.st["ids"]["flagship"].as_str() != Some(cid) {
            return;
        }
        let Some(c) = w.constructs.get_mut(cid) else { return };
        let Some(d) = c.devs.get_mut(i).and_then(|d| d.as_mut()) else { return };
        if d.def == "rocket_module" && d.dir != 5 {
            d.dir = 5;
            c.rebuild();
            w.message("キンギ「向きは直しといたで。置く場所が合うとりゃ上出来じゃ」");
        }
    }

    fn net_state(&mut self, _w: &World) -> Option<Val> {
        self.active.then(|| self.st.clone())
    }
    fn net_apply(&mut self, _w: &mut World, state: &Val) {
        if self.active && state.is_object() {
            self.st = state.clone();
        }
    }

    fn call(&mut self, w: &mut World, path: &str, args: &[Val]) -> Option<Val> {
        let s0 = args.first().and_then(|a| a.as_str()).unwrap_or("").to_string();
        match path {
            "talk" => return Some(self.talk(&s0).map_or(Val::Null, Val::String)),
            "replied" => return Some(json!(self.active && flow::replied(&self.st, &s0))),
            "progress" => return Some(json!(self.progress(w, &s0))),
            "movie_done" if self.active => flow::movie_done(&mut self.st, &s0),
            "choose" if self.active => self.choose(w, &s0),
            "credits_done" if self.active => {
                self.st["credits"] = json!(false);
                self.teleport(w, "end", None);
                self.stage(w);
            }
            "posing" if self.active && matches!(self.cid(), "star" | "end") => {
                self.set_flag("posing", json!(args.first().map_or(false, truthy)));
                self.stage(w);
            }
            "jump" => self.jump(w, args.first().and_then(|a| a.as_i64()).unwrap_or(0)),
            "replay" if self.active => flow::queue(&mut self.st, script(), &[s0]),
            _ => return None,
        }
        Some(Val::Null)
    }
}
