//! ストーリー vol.3（ワールド側）：舞台を作る、章と目標の進み方、人物の立ち位置、追っ手のミサイル、戦いの段取り。
//!
//! 状態は world.settings["story3"]（形は vol.1・vol.2 と同じ）。vol.3 だけの欄：
//!     flags.t_<人・物>  いちどでも話した・触れた　flags.ask  いま出す選ぶ欄の名前　flags.bomb_t・esc_t  時間切れの時刻
//!     bt  戦いの様子（目標の欄に出す文）
//! 撃ち合いそのものは [`super::battle`]。乗り物と敵の構築物は保存しない（読み込むと、その場面の始めから作る）。

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use indexmap::IndexMap;
use serde_json::json;

use crate::core::buildkit::{self, construct_from_voxels, MapSpawnOpt, Vox};
use crate::core::construct::{Cell, Construct, DevIn};
use crate::core::hooks::{Addon, Collider, Hit, Item, Push};
use crate::core::scenery::{self, Map, Scenery};
use crate::core::world::World;
use crate::mods::amatsu::AmatsuAddon;
use crate::mods::scenario_blocks::{MissileOpt, WeaponsAddon};
use crate::mods::soredemo_cast::CastAddon;
use crate::mods::story::addon::{add_cell, cell_world, is_client, save_chapter};
use crate::mods::story::client::Host;
use crate::mods::story::script::{Chapter, Choice, Line, SYS};
use crate::mods::story::space::Deck;
use crate::mods::story::{flow, programs, sites};
use crate::script::blocks;
use crate::util::rng::Rng;
use crate::util::v3::{self, madd, sub, M3, V3};
use crate::util::val::truthy;
use crate::util::{Val, ValExt};

use super::battle::{self, Battle, Ev, Kind, TAG};
use super::car::Car;
use super::script::{ix, script};
use super::stage::{self, Spot};

const CHECK_EVERY: f64 = 0.2;
const HINT_AFTER: f64 = 75.0;
const OWNER: &str = "story3";
/// 爆薬の時間・脱出の時間（秒）
const BOMB_TIME: f64 = 80.0;
const ESCAPE_TIME: f64 = 25.0;
/// 先頭の艦をのぞく距離・角度・秒
const SCAN: (f64, f64, f64) = (55.0, 20.0, 4.0);
/// 操縦席のキー
const CRAFT_KEYS: [&str; 7] = ["w", "a", "s", "d", "q", "space", "left shift"];
/// 戦いの章：（章, 乗り物の役, 名前）
const FIGHTS: [(&str, &str, &str); 4] = [("mask", "artemis", "旗艦アルテミス"), ("guard", "heron", "シラサギ"), ("fleet", "artemis", "旗艦アルテミス"),
    ("nocturne", "heron", "シラサギ")];

/// 倒す数（章, 目標）
fn quota(cid: &str, gid: &str) -> i64 {
    match (cid, gid) {
        ("mask", "sink") => 8,
        ("fleet", "sink") => 12,
        (_, "drones") => 10,
        (_, "guns") => 6,
        (_, "shield" | "cores") => 4,
        _ => 1,
    }
}

/// ワールド側の拡張
#[derive(Default)]
pub struct Story3Addon {
    pub active: bool,
    /// world.settings["story3"]
    pub st: Val,
    /// 月の景色と、ガイアの高軌道の景色
    pub scenes: Vec<Scenery>,
    pub points: IndexMap<String, V3>,
    pub map: Option<Map>,
    /// 高軌道の戦場と、アマツの甲板
    pub arena: Option<Deck>,
    pub deck: Option<Deck>,
    pub battle: Option<Battle>,
    /// 第1章のホバーカー（いちど座ってから、章が終わるまで）
    pub car: Option<Car>,
    /// 戦いの、いまの場面（目標の id）
    phase: String,
    scan_t: f64,
    flash_t: f64,
    t: f64,
    weapon_q: Rc<RefCell<Vec<(String, Val)>>>,
}

impl Story3Addon {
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
    /// 中継塔に残っている留め具
    pub fn clamps_left(&self, w: &World) -> Vec<Cell> {
        self.con(w, "relay").map_or(vec![], |c| stage::RELAY_CLAMPS.iter().filter(|x| c.index.contains_key(*x)).copied().collect())
    }
    /// まだ外していない爆薬
    pub fn bombs_left(&self, w: &World) -> Vec<usize> {
        (0..stage::BOMBS.len()).filter(|k| self.con(w, &format!("bomb{k}")).map_or(false, |c| c.index.contains_key(&stage::BOMB))).collect()
    }
    fn talked_n(&self, ks: &[&str]) -> usize {
        ks.iter().filter(|k| self.talked(k)).count()
    }
    /// 済んでいない最初の目標
    fn current(&self) -> &'static str {
        self.chapter().and_then(|c| c.goals.iter().find(|g| !self.goal(&g.id))).map_or("", |g| g.id.as_str())
    }
    /// いまの章の乗り物（役, 名前）
    fn fight(&self) -> Option<(&'static str, &'static str)> {
        let cid = self.cid();
        FIGHTS.iter().find(|f| f.0 == cid).map(|f| (f.1, f.2))
    }
    /// 役の構築物の席に座っている人の番号
    fn rider(&self, w: &World, role: &str) -> Option<usize> {
        let id = self.st["ids"][role].as_str()?;
        w.players.iter().position(|p| p.seated.as_ref().map_or(false, |s| s.0 == id))
    }

    /// 目印の場所（構築物・人物なら今の位置）
    pub fn where_(&self, w: &World, key: &str) -> Option<V3> {
        let npc = |k: &str| w.addon_ref::<CastAddon>("cast").and_then(|c| c.npcs.get(k).map(|n| madd(n.pos, n.up, 1.0)));
        let next = |ks: &[&str]| ks.iter().find(|k| !self.talked(k)).map(|k| k.to_string());
        // 席を離れていたら、まず席へ
        if let (Some((role, _)), "foe" | "node" | "lead" | "exit") = (self.fight(), key) {
            if self.rider(w, role).is_none() {
                return self.devpos(w, role, "seat");
            }
        }
        match key {
            "guest" => self.points.get(&next(&["guest1", "guest2", "guest3"])?).copied(),
            "part" => self.points.get(&next(&["part1", "part2", "part3"])?).copied(),
            "friends" => npc(&next(&["kensu", "dabai", "donachi"])?),
            "bike" => self.devpos(w, "bike", "seat"),
            "helm" => self.devpos(w, "artemis", "seat"),
            "robot" => self.devpos(w, "heron", "seat"),
            "gate" => self.points.get(&format!("gate{}", self.count("gate"))).copied(),
            "garage" => self.map.as_ref().map(|m| stage::inside(m, "garage").point(0.0, -9.0, 1.5)),
            "bomb" => {
                let k = *self.bombs_left(w).first()?;
                self.con(w, &format!("bomb{k}")).map(|c| cell_world(c, stage::BOMB))
            }
            "relay" => Some(cell_world(self.con(w, "relay")?, *self.clamps_left(w).first()?)),
            "foe" | "node" | "lead" => {
                // いちばん近い敵
                let b = self.battle.as_ref()?;
                let d = |f: &&battle::Foe| v3::dist(f.p, b.p);
                let f = if key == "lead" { b.foes.first() } else { b.foes.iter().min_by(|x, y| d(x).total_cmp(&d(y))) };
                f.map(|f| battle::to_world(&b.f, f.p))
            }
            _ => npc(key).or_else(|| self.points.get(key).copied()).or_else(|| self.con(w, key).map(|c| c.center_of_mass())),
        }
    }

    /// 画面に「近くのボタン」を出してよい物か（ほかの章の端末のボタンは出さない）
    pub fn tag_usable(&self, tag: &str) -> bool {
        let c: &[&str] = match tag {
            "guest1" | "guest2" | "guest3" | "shelf" | "ledger" => &["soiree"],
            "part1" | "part2" | "part3" | "order" => &["workshop"],
            "stand" | "box" => &["hearing"],
            "tani" | "hama" | "ishi" => &["lobby"],
            "vote" => &["lobby", "testimony"],
            "father" | "clock" => &["house"],
            "podium" => &["testimony"],
            _ => &[],
        };
        c.contains(&self.cid())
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
            Err(e) => log::error!(target: "story3", "{name} を置けません: {e}"),
        }
    }

    /// 役の構築物を消す（同じ名前の、切り離した部分も）
    fn remove_role(&mut self, w: &mut World, role: &str, name: &str) {
        let id = self.st["ids"][role].as_str().unwrap_or("").to_string();
        w.constructs.retain(|k, c| *k != id && (name.is_empty() || c.name != name));
        for pl in w.players.iter_mut() {
            if pl.seated.as_ref().map_or(false, |s| !w.constructs.contains_key(&s.0)) {
                pl.seated = None;
            }
        }
        if let Some(o) = self.st["ids"].as_object_mut() {
            o.remove(role);
        }
    }

    /// 空中・宇宙の構築物を、中心のマス pivot が pos に来るように置く
    #[allow(clippy::too_many_arguments)]
    fn put_space(&mut self, w: &mut World, role: &str, name: &str, vox: &[Vox], pos: V3, r: &M3, pivot: V3, size: f64) -> Option<String> {
        if let Some(id) = self.st["ids"][role].as_str().filter(|id| w.constructs.contains_key(*id)) {
            return Some(id.to_string());
        }
        let id = spawn_at(w, name, vox, pos, r, pivot, size)?;
        self.st["ids"][role] = json!(id);
        Some(id)
    }

    /// いまの章までに出てくる構築物を、無ければ作る
    fn ensure_constructs(&mut self, w: &mut World) {
        let k = if self.done() { script().chapters.len() } else { self.ch() };
        for (role, name, x, z, _) in stage::BUILDINGS {
            self.put_building(w, role, name, x, z);
        }
        self.put(w, "bike", "ヤマシナ家のホバーカー", &sites::bike_voxels(), (stage::BIKE.0, stage::BIKE.1, stage::BIKE.2, 0.0), 0.5, false);
        let (x, z) = stage::RELAY;
        let relay = stage::relay().into_iter().filter(|v| k <= ix("house") || (v.0[1] < 3 && !stage::RELAY_CLAMPS.contains(&v.0))).collect::<Vec<_>>();
        self.put(w, "relay", "庭の中継塔", &relay, (x, z, 0.0, 0.0), 0.5, true);
        self.ensure_pod(w);
        if k == ix("workshop") {
            self.ensure_bombs(w);
        }
        for (role, name, v, place) in stage::decorations() {
            self.put(w, &role, name, &v, place, 0.5, true);
        }
        let Some(a) = self.arena.clone() else { return };
        if k == ix("guard") {
            if let Some(d) = self.deck.clone() {
                let (x, z) = stage::ENVOY_AT;
                let o = buildkit::SpawnOpt { name: Some("帝国の使節船"), center: true, size: 0.5, ..Default::default() };
                if self.con(w, "envoy").is_none() {
                    match buildkit::spawn(w, &stage::envoy(), d.point(x, z, 0.0), &d.frame(160.0), &o) {
                        Ok(id) => self.st["ids"]["envoy"] = json!(id),
                        Err(e) => log::error!(target: "story3", "使節船を置けません: {e}"),
                    }
                }
            }
        }
        if k >= ix("fleet") {
            let n = stage::NOCTURNE_AT;
            self.put_space(w, "nocturne", "ノクターン", &stage::nocturne(), a.point(n[0], n[2], n[1]), &a.frame(0.0), stage::NOCTURNE_PIVOT, stage::NOCTURNE_BLOCK);
            for (j, (p, len, empire)) in stage::ALLIES.iter().enumerate() {
                let name = if *empire { "黒鉄艦隊の艦" } else { "連盟の艦" };
                let yaw = if p[0] > 0.0 { 8.0 } else { -8.0 };
                self.put_space(w, &format!("ally{j}"), name, &stage::ally(*len, *empire), a.point(p[0], p[2], p[1]), &a.frame(yaw), [0.5; 3], 2.0);
            }
        }
    }

    /// 建物：床の真ん中が stage::inside の座標の原点に来るように
    fn put_building(&mut self, w: &mut World, role: &str, name: &str, x: f64, z: f64) {
        if self.st["ids"].get(role).is_some() {
            return;
        }
        let Some(m) = self.map.clone() else { return };
        let (vox, size) = stage::building(role);
        let f = stage::inside(&m, role);
        let (base, _) = m.ground(x, z, stage::LIFT);
        let _ = self.put_space(w, role, name, &vox, base, &f.r, [0.5, 0.0, 0.5], size);
    }

    fn ensure_pod(&mut self, w: &mut World) {
        if let Some(f) = self.map.as_ref().map(|m| stage::inside(m, "garage")).filter(|_| self.st["ids"].get("pod").is_none()) {
            self.put_space(w, "pod", "ポッド N-03 の残骸", &stage::pod(), f.point(0.0, 2.4, 0.0), &f.frame(25.0), [1.5, 0.0, 1.5], 1.0);
        }
    }
    fn ensure_bombs(&mut self, w: &mut World) {
        let Some(f) = self.map.as_ref().map(|m| stage::inside(m, "garage")) else { return };
        for (k, (x, z)) in stage::BOMBS.iter().enumerate() {
            let role = format!("bomb{k}");
            if self.con(w, &role).map_or(true, |c| !c.index.contains_key(&stage::BOMB)) {
                self.remove_role(w, &role, "");
                self.put_space(w, &role, "爆薬", &stage::bomb(), f.point(*x, *z, 0.0), &f.frame(0.0), [0.5, 0.0, 0.5], 0.5);
            }
        }
    }

    fn write_scripts(&self, w: &World, only_missing: bool) {
        let sd = w.dir.join("scripts");
        let _ = std::fs::create_dir_all(&sd);
        let f = "bike.blocks.json";
        if only_missing && sd.join(f).exists() {
            return;
        }
        if let Err(e) = blocks::save_with_python(&sd, f, &programs::bike_program()) {
            log::error!(target: "story3", "{f} を書けません: {e}");
        }
    }

    fn build_world(&mut self, w: &mut World) {
        self.ensure_constructs(w);
        self.write_scripts(w, false);
        self.st["built"] = json!(true);
        self.teleport(w, "soiree", None);
        self.enter(w, 0);
        log::info!(target: "story3", "vol.3 のワールドを作りました（構築物 {}）", self.st["ids"].as_object().map_or(0, |o| o.len()));
    }

    /// 中継塔：赤くない所や、錠を開ける前に外した所は、元に戻す
    fn mend(&mut self, w: &mut World) {
        let left = self.clamps_left(w);
        if left.is_empty() && self.goal("clock") {
            return;
        }
        let locked = !self.goal("clock");
        let vox = stage::relay();
        let Some(c) = self.con(w, "relay") else { return };
        // 無くなったマス（錠を開けたあとの赤い留め具は外れていてよい。アンカーは置くときに地面まで下がるので見ない）
        let anchor = |v: &Vox| v.2.as_ref().map_or(false, |d| d["def"] == "anchor");
        if vox.iter().all(|v| c.index.contains_key(&v.0) || anchor(v) || (!locked && stage::RELAY_CLAMPS.contains(&v.0))) {
            return;
        }
        if locked || left.is_empty() {
            self.remove_role(w, "relay", "庭の中継塔");
            self.ensure_constructs(w);
            w.message("中継塔の留め具は錠で守られている（先に当主と話し、時計台を開ける）");
            return;
        }
        let Some(c) = flow::con_mut(&self.st, w, "relay") else { return };
        let mut rest: Vec<Vox> = vox.into_iter().filter(|v| !c.index.contains_key(&v.0) && !anchor(v) && !stage::RELAY_CLAMPS.contains(&v.0)).collect();
        // となりがある物から順に（まとめて外れた所も、つながった形で戻る）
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
        if !is_client(w) {
            self.end_battle(w);
        }
        flow::queue(&mut self.st, script(), &c.movie_in);
        self.say(SYS, &format!("―― {} ――", c.title));
        self.say_all(&c.intro);
        if !is_client(w) {
            self.ensure_constructs(w);
            self.dress(w);
            if c.id != "flight" {
                self.start_battle(w); // 乗り物が無ければ、乗る所も無い
                self.teleport(w, &c.id, None);
            }
        }
        self.stage(w);
        self.st["autosave_due"] = json!(ch); // 次のティックで、この章の始めを保存する
    }

    fn finish_chapter(&mut self, w: &mut World) {
        let Some(c) = self.chapter() else { return };
        self.say_all(&c.outro);
        flow::queue(&mut self.st, script(), &c.movie_out);
        if c.id == "testimony" {
            self.st["done"] = json!(true);
            self.st["ch"] = json!(script().chapters.len());
            self.st["credits"] = json!(true); // 画面側がエンドロールを流して credits_done を呼ぶ
            self.stage(w);
            return;
        }
        let next = self.ch() + 1;
        self.enter(w, next);
    }

    /// 章の主役の姿にする
    fn dress(&self, w: &mut World) {
        let id = stage::hero(self.cid());
        if w.local_player().defn.s("id", "") != id {
            let d = w.player_def(id);
            w.local_player_mut().defn = d;
        }
    }

    fn check(&mut self, w: &mut World, gid: &str) -> bool {
        match gid {
            "guests" => self.talked_n(&["guest1", "guest2", "guest3"]) >= 3,
            "parts" => self.talked_n(&["part1", "part2", "part3"]) >= 3,
            "friends" => self.talked_n(&["kensu", "dabai", "donachi"]) >= 3,
            "ride" if self.cid() == "flight" => self.rider(w, "bike").is_some(),
            "ride" => self.rider(w, "heron").is_some(),
            "helm" => self.rider(w, "artemis").is_some(),
            "gates" => self.count("gate") >= stage::GATES.len() as i64,
            "reach" => self.goal("gates") && self.near(w, self.where_(w, "garage"), 17.0),
            "bombs" => self.goal("parts") && self.bombs_left(w).is_empty(),
            "relay" => self.goal("clock") && self.con(w, "relay").is_some() && self.clamps_left(w).is_empty(),
            "scan" | "escape" => self.flagb(gid),
            "sink" | "drones" | "copy" | "shield" | "guns" | "cores" => self.count(gid) >= quota(self.cid(), gid),
            _ => self.talked(gid) || self.flagb(gid), // 人・触れる物：話した（触れた・選んだ）か
        }
    }

    pub fn progress(&self, w: &World, gid: &str) -> String {
        let left = |k: &str| (self.flag(k).as_f64().unwrap_or(0.0) - w.time).max(0.0);
        let bt = || if self.current() == gid { self.st["bt"].as_str().unwrap_or("").to_string() } else { String::new() };
        match gid {
            "guests" => format!("{}/3", self.talked_n(&["guest1", "guest2", "guest3"])),
            "parts" => format!("{}/3", self.talked_n(&["part1", "part2", "part3"])),
            "friends" => format!("{}/3", self.talked_n(&["kensu", "dabai", "donachi"])),
            "gates" => format!("{}/{}", self.count("gate"), stage::GATES.len()),
            "bombs" if self.goal("parts") => format!("{}/{}　残り {:.0} 秒", stage::BOMBS.len() - self.bombs_left(w).len(), stage::BOMBS.len(), left("bomb_t")),
            "relay" if self.goal("clock") => format!("{}/{}", stage::RELAY_CLAMPS.len() - self.clamps_left(w).len(), stage::RELAY_CLAMPS.len()),
            "sink" | "drones" | "shield" | "guns" | "cores" => {
                let n = quota(self.cid(), gid);
                format!("{}/{n}{}", self.count(gid).min(n), bt())
            }
            "scan" | "copy" => bt(),
            "escape" if self.current() == "escape" => format!("残り {:.0} 秒", left("esc_t")),
            _ => String::new(),
        }
    }

    fn goal_done(&mut self, w: &mut World, gid: &str) {
        match gid {
            "shelf" => {
                self.event("opened");
            }
            "parts" => {
                self.set_flag("bomb_t", json!(w.time + BOMB_TIME));
                self.event("alarm");
            }
            "relay" => {
                self.event("split");
            }
            "vote" | "final" => {
                self.event("counted");
            }
            _ => {}
        }
    }

    /// 毎回の確かめ（0.2 秒ごと）：直す・数を見てセリフ
    fn watch(&mut self, w: &mut World) {
        match self.cid() {
            "house" => {
                self.mend(w);
                if self.goal("clock") && self.clamps_left(w).len() == 3 {
                    self.event("half");
                }
            }
            "workshop" if self.goal("parts") && !self.goal("bombs") => {
                let left = self.bombs_left(w);
                if left.len() == 2 {
                    self.event("half");
                }
                if !left.is_empty() && w.time > self.flag("bomb_t").as_f64().unwrap_or(0.0) {
                    // 時間切れ：不発。もう一度
                    let t = w.time;
                    if let (Some(p), Some(mut wp)) = (self.where_(w, "bomb"), w.addon::<WeaponsAddon>("weapons")) {
                        wp.effects.push(("spark".into(), p, None, t));
                    }
                    if !self.event("dud") {
                        w.message("また不発でした。時限装置が動き直しています");
                    }
                    self.ensure_bombs(w);
                    self.set_flag("bomb_t", json!(t + BOMB_TIME));
                }
            }
            _ => {}
        }
    }

    /// 第1章のホバーカーを走らせる。章が終わったら、ふつうの構築物に戻す
    fn drive(&mut self, w: &mut World, dt: f64) -> Option<String> {
        if self.cid() != "flight" || self.con(w, "bike").is_none() {
            if let Some(c) = self.car.take().and_then(|c| w.constructs.get_mut(&c.id)) {
                c.release_frame();
            }
            return None;
        }
        let m = self.map.clone()?;
        let pilot = self.rider(w, "bike");
        // 読み込み・章の移動で作り直された車
        if self.car.as_ref().map_or(false, |c| self.st["ids"]["bike"].as_str() != Some(c.id.as_str())) {
            self.car = None;
        }
        if self.car.is_none() && pilot.is_some() {
            let id = self.con(w, "bike")?.id.clone();
            self.car = Car::new(w, &m, &id);
        }
        let look = pilot.map(|k| (w.player_keys(k).clone(), w.players[k].look_fwd));
        let car = self.car.as_mut()?;
        car.tick(w, &m, dt, look.as_ref().map(|(k, l)| (k, *l)));
        Some(car.id.clone())
    }

    // --- 第1章：光る輪と、追ってくるミサイル --------------------------------------
    fn flight(&mut self, w: &mut World) {
        let Some(k) = self.rider(w, "bike") else { return };
        let (t, p) = (w.time, w.players[k].pos);
        let n = self.count("gate");
        if let Some(g) = self.points.get(&format!("gate{n}")).copied() {
            if v3::dist(p, g) < stage::GATE_R + 1.0 {
                let n = self.inc("gate");
                w.message(&format!("輪を抜けた（{n}/{}）", stage::GATES.len()));
                if n == 3 {
                    self.event("half");
                }
            }
        }
        let Some(m) = self.map.clone() else { return };
        let Some(id) = self.con(w, "bike").map(|c| c.id.clone()) else { return };
        let mut rng = Rng::new(((t * 1000.0) as i64).rem_euclid(1_000_003));
        let up = m.ground(-40.0, -20.0, 0.0).1;
        let due = self.flag("wave_t").as_f64().unwrap_or_else(|| t + 4.0);
        let fire = t >= due && n > 0 && !self.goal("gates");
        let covered;
        {
            let Some(mut wp) = w.addon::<WeaponsAddon>("weapons") else { return };
            if fire {
                let (src, u) = m.ground(-88.0 + rng.uniform(-14.0, 14.0), -20.0 + rng.uniform(-14.0, 14.0), rng.uniform(16.0, 30.0));
                let v = madd(v3::scl(v3::unit(sub(p, src)), 16.0), u, 10.0);
                wp.spawn_missile(t, src, v, MissileOpt { target: Some(id), speed: Some(30.0), turn: 1.1, life: 12.0, blast: 0.0, tag: json!(TAG), ..Default::default() });
            }
            // ドナチの援護：近づいたミサイルを、ときどき撃ち落とす
            let near = wp.missiles.iter().position(|m| m.tag.as_str() == Some(TAG) && v3::dist(m.p, p) < 20.0);
            covered = near.is_some() && rng.uniform(0.0, 1.0) < 0.035;
            if let (Some(j), true) = (near, covered) {
                let q = wp.missiles.remove(j).p;
                wp.effects.push(("beam".into(), madd(q, up, 60.0), Some(q), t));
                wp.effects.push(("boom".into(), q, None, t));
            }
        }
        if fire {
            self.event("wave");
        }
        if covered {
            self.event("cover");
        }
        if fire || self.flag("wave_t").is_null() {
            self.set_flag("wave_t", json!(t + 2.6));
        }
    }

    // ------------------------------------------------------------------ 戦い
    /// 乗り物を出して、戦いの場を用意する（撃ち合いは、乗ってから）
    fn start_battle(&mut self, w: &mut World) {
        let (Some((role, name)), Some(a), Some(d)) = (self.fight(), self.arena.clone(), self.deck.clone()) else { return };
        if self.battle.is_some() {
            return;
        }
        let (vox, size, pivot) = if role == "artemis" { (stage::artemis(), 1.0, stage::ARTEMIS_PIVOT) } else { (stage::heron(), 0.5, stage::ROBOT_PIVOT) };
        let (f, start, lo, hi) = match self.cid() {
            "guard" => (d, [stage::HERON_AT.0, 0.0, stage::HERON_AT.1], [-24.0, 0.0, -33.0], [24.0, 24.0, 24.0]),
            "nocturne" => (stage::back_of(&a), [0.0, 0.0, -88.0], [-38.0, 0.0, -96.0], [38.0, 32.0, 112.0]),
            _ => (a, stage::ARTEMIS_AT, [-190.0, -75.0, -175.0], [190.0, 90.0, 85.0]),
        };
        let Some(id) = self.put_space(w, role, name, &vox, battle::to_world(&f, start), &f.frame(0.0), pivot, size) else { return };
        if let Some(mut wp) = w.addon::<WeaponsAddon>("weapons") {
            wp.protected.insert(id.clone());
        }
        let spec = if role == "artemis" { battle::ARTEMIS } else { battle::HERON };
        let mut b = Battle::new(f, spec, id, start, lo, hi, w.time);
        b.off = hold(w, &b.craft, battle::to_world(&b.f, start), &b.f.frame(0.0));
        if self.cid() == "guard" {
            b.guard = Some(([stage::ENVOY_AT.0, 3.0, stage::ENVOY_AT.1], 100.0));
        }
        self.battle = Some(b);
        self.phase.clear();
    }

    /// 乗り物・敵・ミサイルを片付ける
    fn end_battle(&mut self, w: &mut World) {
        if let Some(b) = self.battle.take() {
            for id in b.foe_ids() {
                w.constructs.shift_remove(id);
            }
        }
        for (_, role, name) in FIGHTS {
            self.remove_role(w, role, name);
        }
        if self.cid() != "guard" {
            self.remove_role(w, "envoy", "帝国の使節船");
        }
        if let Some(mut wp) = w.addon::<WeaponsAddon>("weapons") {
            wp.missiles.retain(|m| m.tag.as_str() != Some(TAG));
        }
        self.phase.clear();
        self.scan_t = 0.0;
        self.st["bt"] = json!("");
    }

    fn add_foe(&mut self, w: &mut World, b: &mut Battle, kind: Kind, p: V3, hp: i64) {
        let (name, vox, size, pivot) = stage::foe(kind);
        let (pos, r) = (battle::to_world(&b.f, p), b.f.frame(180.0));
        if let Some(id) = spawn_at(w, name, &vox, pos, &r, pivot, size) {
            let off = hold(w, &id, pos, &r);
            b.add(id, kind, p, hp, off, w.time);
        }
    }

    /// 場面（目標）が変わったときの用意と、次の敵
    fn direct(&mut self, w: &mut World, b: &mut Battle) {
        let (cid, gid) = (self.cid(), self.current());
        let fresh = self.phase != gid;
        if fresh {
            self.phase = gid.to_string();
            b.armed = !matches!(gid, "helm" | "ride" | "rutero" | "scan");
            b.weapons = b.armed;
            b.lance_off();
        }
        let left = quota(cid, gid) - self.count(gid) - b.foes.len() as i64;
        match gid {
            // 先頭の艦とうしろの列
            "helm" | "scan" if fresh && cid == "mask" && b.foes.is_empty() => {
                for k in 0..4 {
                    self.add_foe(w, b, Kind::Ship, [(k as f64 - 1.5) * 45.0, 8.0, 70.0 + 20.0 * k as f64], 6);
                }
            }
            "sink" => {
                let most = if cid == "mask" { 4 } else { 5 };
                for k in 0..left.min(most - b.foes.len() as i64) {
                    let sx = if (left + k) % 2 == 0 { 1.0 } else { -1.0 };
                    self.add_foe(w, b, Kind::Ship, [sx * (60.0 + 25.0 * k as f64), 25.0, 165.0], 6);
                }
            }
            "drones" => {
                for k in 0..left.min(4 - b.foes.len() as i64) {
                    let a = (left * 2 + k) as f64 * 1.7;
                    self.add_foe(w, b, Kind::Drone, [a.sin() * 24.0, 22.0, a.cos() * 24.0], 4);
                }
            }
            "copy" if fresh => {
                let p = madd(b.p, [0.0, 8.0, 0.0], 1.0);
                let z = if b.p[2] > (b.lo[2] + b.hi[2]) / 2.0 { -24.0 } else { 24.0 };
                self.add_foe(w, b, Kind::Copy, [p[0], p[1].min(b.hi[1]), p[2] + z], if cid == "guard" { 44 } else { 60 });
                self.event("copy");
                self.event("not_him");
            }
            "guns" | "cores" | "shield" if fresh => {
                let (kind, all, hp): (Kind, &[V3], i64) = match gid {
                    "guns" => (Kind::Gun, &stage::GUNS, 9),
                    "cores" => (Kind::Node, &stage::CORES, 14),
                    _ => (Kind::Node, &stage::SHIELDS, 8),
                };
                for p in all.iter().take(left.max(0) as usize) {
                    self.add_foe(w, b, kind, *p, hp);
                }
                if gid == "shield" {
                    b.set_lance(stage::MUZZLE, w.time);
                }
            }
            "escape" if fresh => {
                self.set_flag("esc_t", json!(w.time + ESCAPE_TIME));
                self.event("boom");
            }
            _ => {}
        }
    }

    fn fighting(&mut self, w: &mut World, dt: f64) -> HashSet<String> {
        let mut held = HashSet::new();
        let (Some((role, _)), Some(mut b)) = (self.fight(), self.battle.take()) else { return held };
        let (gid, cid, t) = (self.current(), self.cid(), w.time);
        self.direct(w, &mut b);
        let pilot = self.rider(w, role);
        let (keys, look) = match pilot {
            Some(k) => {
                let pl = &w.players[k];
                (Some(w.player_keys(k).clone()), madd(v3::scl(pl.look_fwd, pl.pitch.cos()), pl.up, pl.pitch.sin()))
            }
            None => (None, b.f.col(2)),
        };
        let gone: Vec<String> = b.foe_ids().cloned().collect();
        let evs = b.tick(w, dt, keys.as_ref(), look);
        for id in gone.iter().filter(|id| b.foe_ids().all(|x| x != *id)) {
            w.constructs.shift_remove(id);
        }
        for e in evs {
            self.battle_event(w, &e, gid);
        }
        match gid {
            "scan" if pilot.is_some() => self.scan(w, &b, look, dt),
            "escape" => {
                if v3::dist(b.p, stage::EXIT) < stage::EXIT_R + 1.5 {
                    self.set_flag("escape", json!(true));
                } else if t > self.flag("esc_t").as_f64().unwrap_or(t) {
                    if !self.event("late") {
                        w.message("ダバイ「もう一回止めました！本当に最後です！」");
                    }
                    self.set_flag("esc_t", json!(t + ESCAPE_TIME));
                }
            }
            _ => {}
        }
        self.ambience(w, &b, cid, gid);
        let body = if role == "artemis" { "船体" } else { "機体" };
        let mut bt = format!("　{body} {:.0} %", b.hull);
        if let (Some(g), "drones") = (b.guard, gid) {
            bt += &format!("　使節船 {:.0} %", g.1);
        }
        if gid == "scan" {
            bt = format!("{:.0} / {:.0} 秒", self.scan_t.floor(), SCAN.2);
        }
        if let (Some(f), "copy") = (b.foes.first(), gid) {
            bt += &format!("　相手 あと {} 発", f.hp);
        }
        self.st["bt"] = json!(bt);
        held.insert(b.craft.clone());
        held.extend(b.foe_ids().cloned());
        // 乗り物から落ちて遠くへ流された人は、始めの場所（甲板・席のそば）へ戻す
        let lim = if cid == "guard" { 180.0 } else { 60.0 };
        let lost: Vec<usize> = (0..w.players.len()).filter(|&k| {
            let pl = &w.players[k];
            pl.seated.is_none() && v3::dist(battle::to_local(&b.f, pl.pos), b.p) > lim
        }).collect();
        self.battle = Some(b);
        for k in lost {
            self.teleport(w, cid, Some(k));
            w.message("落ちたので、元の場所へ戻りました");
        }
        held
    }

    /// 第5章：先頭の艦に寄って、しばらく見る
    fn scan(&mut self, w: &World, b: &Battle, look: V3, dt: f64) {
        let Some(f) = b.foes.first() else { return };
        if w.time - self.st["ch_t"].as_f64().unwrap_or(w.time) > 5.0 {
            self.event("shot");
        }
        let to = sub(battle::to_world(&b.f, f.p), battle::to_world(&b.f, b.p));
        let d = v3::norm(to);
        if d < SCAN.0 * 1.7 {
            self.event("close");
        }
        let ok = d < SCAN.0 && v3::dot(v3::unit(to), v3::unit(look)) > SCAN.1.to_radians().cos();
        self.scan_t = if ok { self.scan_t + dt } else { (self.scan_t - dt * 0.5).max(0.0) };
        if self.scan_t >= SCAN.2 {
            self.set_flag("scan", json!(true));
        }
    }

    fn battle_event(&mut self, w: &mut World, e: &Ev, gid: &str) {
        let cid = self.cid();
        match e {
            Ev::Kill(kind) => {
                let n = self.inc(gid);
                let all = quota(cid, gid);
                match (kind, gid) {
                    (Kind::Drone, _) if n == 1 => {
                        self.event("first");
                    }
                    (Kind::Node, "shield") => {
                        self.event("node");
                    }
                    _ => {}
                }
                if n == all / 2 && matches!(gid, "sink" | "drones" | "guns") {
                    self.event("half");
                }
                if n == all * 3 / 4 && gid == "sink" {
                    self.event("sirotsu");
                }
            }
            Ev::Hit => {
                self.event("hit");
            }
            Ev::Down => {
                if !self.event("down") {
                    w.message("いったん下がって立て直した（倒した数はそのまま）");
                }
            }
            Ev::GuardHit => {
                self.event("ship_hit");
            }
            Ev::GuardDown => w.message("使節船の外板が破れかけた。ルテロが泣きながら直している"),
            Ev::Charge => {
                if !self.event("charge") {
                    w.message("艦首砲が光っている。赤い線から離れる");
                }
            }
            Ev::Lance => {
                self.event("lance");
            }
        }
    }

    /// 遠くの撃ち合いと、崩れていく艦の爆発（見た目だけ）
    fn ambience(&mut self, w: &mut World, b: &Battle, cid: &str, gid: &str) {
        let t = w.time;
        if t < self.flash_t || gid == "helm" || !matches!((cid, gid), ("fleet", _) | (_, "escape")) {
            return;
        }
        let mut rng = Rng::new(((t * 1000.0) as i64).rem_euclid(1_000_003));
        self.flash_t = t + rng.uniform(0.25, 0.7);
        let Some(a) = self.arena.clone() else { return };
        let Some(mut wp) = w.addon::<WeaponsAddon>("weapons") else { return };
        if gid == "escape" {
            let p = [rng.uniform(-38.0, 38.0), 0.5, b.p[2] - rng.uniform(5.0, 40.0)];
            wp.effects.push(("burst".into(), battle::to_world(&b.f, p), None, t));
            return;
        }
        let (p, ..) = stage::ALLIES[rng.uniform(0.0, stage::ALLIES.len() as f64 - 0.01) as usize];
        let q = [p[0] * 1.3 + rng.uniform(-60.0, 60.0), rng.uniform(-80.0, 110.0), rng.uniform(170.0, 330.0)];
        let (x, y) = (battle::to_world(&a, p), battle::to_world(&a, q));
        if rng.uniform(0.0, 1.0) < 0.6 {
            wp.effects.push(("lance".into(), x, Some(y), t));
            wp.effects.push(("burst".into(), y, None, t));
        } else {
            wp.effects.push(("lance_e".into(), y, Some(madd(x, a.col(1), 25.0)), t));
        }
    }

    fn on_weapon(&mut self, kind: &str, info: &Val, t: f64) -> Vec<Ev> {
        if kind != "hit" || info["missile"]["tag"].as_str() != Some(TAG) {
            return vec![];
        }
        if self.cid() == "flight" {
            self.event("hit");
            if let Some(c) = self.car.as_mut() {
                c.hit();
            }
        }
        match self.battle.as_mut().filter(|b| info["construct"].as_str() == Some(b.craft.as_str())) {
            Some(b) => b.missile_hit(t),
            None => vec![],
        }
    }

    // ------------------------------------------------------------------ 人物の立ち位置
    fn stage(&mut self, w: &mut World) {
        let reg = w.registry.clone();
        let cid = self.cid();
        let Some(m) = self.map.clone() else { return };
        // (key, 足もと, 上, 向き, ポーズ, 話せるか)
        let mut out: Vec<(&str, V3, V3, V3, Option<&str>, bool)> = vec![];
        let posing = self.flagb("posing");
        for (house, key, x, z, face, pose) in stage::stands(cid) {
            let f = stage::inside(&m, house);
            let p = f.point(x, z, 0.02);
            let to = if posing { w.local_player().pos } else { f.point(face.0, face.1, 0.0) };
            out.push((key, p, f.col(1), sub(to, p), if posing { Some("wave") } else { pose }, true));
        }
        if let (true, Some(d)) = (cid == "guard", &self.deck) {
            let p = d.point(3.0, -27.5, 0.02);
            out.push(("rutero", p, d.col(1), sub(d.point(2.0, -32.0, 0.0), p), Some("think"), true));
        }
        let Some(mut cast) = w.addon::<CastAddon>("cast") else { return };
        cast.clear(Some(OWNER));
        for (key, p, up, face, pose, talk) in out {
            cast.place(&reg, key, p, up, face, pose, Some(OWNER), None, talk, None);
        }
    }

    fn teleport(&mut self, w: &mut World, cid: &str, player: Option<usize>) {
        let Some(m) = self.map.clone() else { return };
        let mut seat = None;
        let (p, up, look) = match stage::spot(cid) {
            Spot::In(house, x, z, to) => {
                let f = stage::inside(&m, house);
                let p = f.point(x, z, 0.9);
                (p, f.col(1), sub(f.point(to.0, to.1, 0.9), p))
            }
            Spot::Deck(x, z, to) => {
                let Some(d) = &self.deck else { return };
                let p = d.point(x, z, 0.9);
                (p, d.col(1), sub(d.point(to.0, to.1, 0.9), p))
            }
            Spot::Helm | Spot::Robot => {
                let Some(b) = &self.battle else { return };
                let robot = matches!(stage::spot(cid), Spot::Robot);
                if robot {
                    seat = Some((b.craft.clone(), stage::ROBOT_SEAT));
                }
                let q = if robot { [0.0, 2.2, 0.0] } else { [0.0, 7.9, -4.0] };
                (battle::to_world(&b.f, v3::add(b.p, q)), b.f.col(1), b.f.col(2))
            }
        };
        let k = player.unwrap_or(w.actor).min(w.players.len().saturating_sub(1));
        let pl = &mut w.players[k];
        pl.seated = seat;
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
        self.end_battle(w);
        for (role, name) in [("relay", "庭の中継塔"), ("bike", "ヤマシナ家のホバーカー")] {
            self.remove_role(w, role, name);
        }
        for k in 0..stage::BOMBS.len() {
            self.remove_role(w, &format!("bomb{k}"), "爆薬");
        }
        if ch < ix("fleet") {
            self.remove_role(w, "nocturne", "ノクターン");
            for (j, (_, _, empire)) in stage::ALLIES.iter().enumerate() {
                self.remove_role(w, &format!("ally{j}"), if *empire { "黒鉄艦隊の艦" } else { "連盟の艦" });
            }
        }
        self.st["done"] = json!(false);
        self.st["credits"] = json!(false);
        self.st["log"] = json!([]);
        self.st["movies"] = json!([]);
        self.teleport(w, &cid, None);
        self.enter(w, ch);
        self.teleport(w, &cid, None);
        w.message(&format!("「{}」から始めます", s.chapters[ch].title));
    }

    // ------------------------------------------------------------------ 話す・触れる・選ぶ
    /// 台本の TALK のセリフを出す。最初の 1 つはすぐに、残りは順に。戻り値：その最初のセリフ
    fn talk_lines(&mut self, key: &str, early: bool) -> Option<Line> {
        // エンドロールのあとも、終章の人には話しかけられる
        let cid = if self.done() { "testimony" } else { self.cid() };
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
            "shelf" => {
                if self.flagb("shelf") {
                    return Some("本棚：もう開いている".into());
                }
                if !self.goal("guests") {
                    return Some("本棚：人目がある。先に来賓の話を聞いて、場になじもう".into());
                }
                self.set_flag("ask", json!("shelf"));
                None
            }
            "tani" | "hama" | "ishi" => {
                if self.flagb(tag) {
                    return Some("もう話はついている".into());
                }
                self.set_flag("ask", json!(tag));
                None
            }
            "stand" | "father" | "podium" => {
                // 順番に聞かれる
                let (qs, before): (&[&str], &str) = match tag {
                    "stand" => (&["q1", "q2", "q3"], "siyama"),
                    "father" => (&["father1", "father2", "father3"], ""),
                    _ => (&["ev1", "ev2", "ev3", "name"], "friends"),
                };
                if !before.is_empty() && !self.goal(before) {
                    return Some("まだ早い。先に仲間と話そう".into());
                }
                let Some(q) = qs.iter().find(|q| !self.flagb(q)) else { return Some("もう話は終わった".into()) };
                self.set_flag("ask", json!(q));
                None
            }
            _ => {
                let early = match tag {
                    "ledger" => !self.goal("shelf"),
                    "order" => !self.goal("bombs"),
                    "box" => !self.goal("q3"),
                    "clock" => !self.goal("father3"),
                    "vote" if self.cid() == "lobby" => !["tani", "hama", "ishi", "kensu"].iter().all(|g| self.goal(g)),
                    "vote" => !self.goal("name"),
                    _ => false,
                };
                self.talk_lines(if tag == "vote" && self.cid() == "testimony" { "final" } else { tag }, early);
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
    pub fn choose(&mut self, _w: &mut World, key: &str) {
        let Some(ask) = self.flag("ask").as_str().map(String::from) else { return };
        let Some(c) = script().choices.get(&ask) else { return };
        let Some((_, _, lines)) = c.options.iter().find(|o| o.0 == key) else { return };
        self.say_all(lines);
        self.set_flag("ask", Val::Null);
        if c.ok.is_empty() || c.ok == key {
            self.set_flag(&ask, json!(key));
        }
    }
}

/// 置いたばかりの構築物を、その形のまま運べるようにする。戻り値：置いた点 pos から見た重心（構築物の向きで）
fn hold(w: &mut World, id: &str, pos: V3, r: &M3) -> V3 {
    let Some(c) = w.constructs.get_mut(id) else { return [0.0; 3] };
    let com = c.center_of_mass();
    c.move_with_frame(*r, com, [0.0; 3], [0.0; 3]);
    v3::vm(sub(com, pos), r)
}

/// 中心のマス pivot が pos に来るように作る
fn spawn_at(w: &mut World, name: &str, vox: &[Vox], pos: V3, r: &M3, pivot: V3, size: f64) -> Option<String> {
    let origin = sub(pos, v3::mv(r, v3::scl(pivot, size)));
    let reg = w.registry.clone();
    match construct_from_voxels(&reg, vox, origin, r, size, name, None) {
        Ok(c) => Some(w.add_construct(c)),
        Err(e) => {
            log::error!(target: "story3", "{name} を置けません: {e}");
            None
        }
    }
}

/// ボクセルの機器の値 → 置くときの形
fn dev_in(d: &Val) -> DevIn {
    DevIn { name: d.get("name").and_then(|n| n.as_str()).map(String::from), state: d.get("state").and_then(|s| s.as_object()).cloned(),
            ..DevIn::new(d.s("def", ""), d.i("dir", 0)) }
}

impl Addon for Story3Addon {
    fn name(&self) -> &str {
        Self::BOOK.id
    }
    fn mod_id(&self) -> &str {
        Self::BOOK.id
    }
    fn settings_keys(&self) -> &[&'static str] {
        &["story3"]
    }
    crate::addon_any!();

    fn on_load(&mut self, w: &mut World) {
        let Some(st) = w.settings.get("story3").filter(|s| s.is_object()).cloned() else { return }; // MOD だけ入れたワールド
        let Some(ti) = w.planets.iter().position(|p| p.id == "earth") else {
            log::warn!(target: "story3", "シナリオにはガイアが必要です");
            return;
        };
        let Some(d) = w.addon_ref::<AmatsuAddon>("amatsu").and_then(|a| a.deck.as_ref().map(|d| Deck { c: d.c, r: d.r, top: d.top })) else {
            log::warn!(target: "story3", "シナリオには軌道都市アマツの MOD が必要です");
            return;
        };
        let m = sites::terra_map(&w.planets[ti], ti, vec![]);
        stage::pave(&m);
        let gaia = match stage::build_gaia(&m) {
            Ok(s) => s,
            Err(e) => {
                log::error!(target: "story3", "ガイアの舞台を作れません: {e}");
                return;
            }
        };
        let a = stage::arena(&d, w.planets[ti].center);
        self.scenes = vec![gaia, stage::build_space(&a, &d)];
        self.map = Some(m);
        self.arena = Some(a);
        self.deck = Some(d);
        self.active = true;
        self.st = st;
        let defaults = json!({"built": false, "ch": 0, "goals": {}, "ids": {}, "log": [], "n": 0, "events": [], "hinted": [], "bt": "",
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
                // 戦いの章は、その場面の始めから（乗り物と敵は保存していない）
                self.end_battle(w);
                self.ensure_constructs(w);
                self.start_battle(w);
                self.dress(w);
                if self.battle.is_some() {
                    let cid = self.cid();
                    self.teleport(w, cid, None);
                }
            } else {
                self.build_world(w);
            }
        }
        if let Some(mut wp) = w.addon::<WeaponsAddon>("weapons") {
            let q = self.weapon_q.clone();
            wp.listeners.push(Box::new(move |kind: &str, info: &Val| q.borrow_mut().push((kind.to_string(), info.clone()))));
            if let Some(id) = self.st["ids"]["bike"].as_str() {
                wp.protected.insert(id.to_string());
            }
        }
        self.stage(w);
        w.settings.insert("story3".into(), self.st.clone());
    }

    fn on_save(&mut self, w: &mut World) {
        if self.active {
            w.settings.insert("story3".into(), self.st.clone());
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
            for e in self.on_weapon(&kind, &info, w.time) {
                let gid = self.current();
                self.battle_event(w, &e, gid);
            }
        }
        if let Some(ch) = self.st.get("autosave_due").and_then(|v| v.as_u64()) {
            if let Some(o) = self.st.as_object_mut() {
                o.remove("autosave_due");
            }
            if !is_client(w) && w.dir.exists() {
                w.settings.insert("story3".into(), self.st.clone());
                let id = script().chapters.get(ch as usize).map_or("", |c| c.id.as_str());
                if let Err(e) = save_chapter(w, ch as usize, id) {
                    log::error!(target: "story3", "章のオートセーブに失敗: {e}");
                }
            }
        }
        let mut held = HashSet::new();
        if !is_client(w) {
            if self.cid() == "flight" {
                self.flight(w);
            }
            held = self.fighting(w, dt);
            held.extend(self.drive(w, dt));
        }
        self.t += dt;
        if self.t < CHECK_EVERY {
            return held;
        }
        self.t = 0.0;
        let Some(c) = self.chapter() else { return held };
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
            return held;
        }
        // ヒント：今の目標（済んでいない最初の物）が 75 秒たっても済まないとき、1 回だけ
        let since = self.st["ch_t"].as_f64().unwrap_or(0.0);
        let Some(g) = c.goals.iter().find(|g| !self.goal(&g.id)) else { return held };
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
        held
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

    /// 乗り物と敵は保存しない（読み込んだときに、その場面の始めから作る）
    fn save_skip(&mut self, _w: &mut World) -> HashSet<String> {
        self.battle.as_ref().map_or(HashSet::new(), |b| b.foe_ids().cloned().chain([b.craft.clone()]).collect())
    }
    fn seat_keys(&mut self, _w: &World, cid: &str) -> Option<Vec<String>> {
        let craft = self.battle.as_ref().map_or(false, |b| b.craft == cid);
        craft.then(|| CRAFT_KEYS.iter().map(|k| k.to_string()).collect())
    }

    /// 素材はいつでも。機器はクリアのあと
    fn item_allowed(&mut self, _w: &World, item: &Item) -> Option<bool> {
        self.story_on().then(|| matches!(item, Item::Material(_)))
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
    fn on_npc_talk(&mut self, _w: &mut World, key: &str) -> Option<String> {
        if !self.active {
            return None;
        }
        let (who, text) = self.talk_lines(key, key == "siyama" && self.cid() == "workshop" && !self.goal("order"))?;
        Some(format!("{who}「{text}」"))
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
            "posing" if self.active && matches!(self.cid(), "testimony" | "end") => {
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
