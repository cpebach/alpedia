//! シナリオモード（ワールド側）：舞台を最初に作る、章と目標の進み方、無線のセリフ、人物の立ち位置、ムービーの順番。
//!
//! 状態は world.settings["story"] に入れてセーブする（`StoryAddon::st` が持ち、保存のときに書き戻す）：
//!     built  構築物・地面の跡・スクリプトを作ったか
//!     ch     いまの章（script の chapters の番号）　goals  済んだ目標 {ID: true}
//!     ids    構築物の ID {役: ID}　log  セリフ [[番号, 話す人, 文, 出す時刻]]　n  セリフの通し番号
//!     movies まだ流していないムービーの名前のリスト（画面側が流して movie_done を呼ぶ）
//!     seen   流したムービー　events  一度だけのセリフ（済んだもの）　cnt  数える物 {名前: 数}
//!     flags  章の中の出来事 {名前: 値}　lights  基地の明かり　done  クリア
//! 舞台：ガイアの基地（sites.rs）・月のルナ・ポート（場所の MOD「lunaport」）・軌道都市アマツ（場所の MOD「amatsu」）と
//! そのまわりの艦隊（space.rs）。人物は登場人物の MOD（「cast」）、ミサイル・砲塔はシナリオ再現ブロックの MOD（「weapons」）。
//! マルチプレイでは、ホストが進み方を決めて参加者へ送る（net_state）。

use crate::core::paint::mats;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use indexmap::IndexMap;
use serde_json::json;

use crate::core::actuator::{act_output_angle, output_cell};
use crate::core::buildkit::{self, anchored, construct_from_voxels, MapSpawnOpt, Vox};
use crate::core::construct::{link_key, Cell, Construct, DevIn, Spawn, VoxelIn};
use crate::core::hooks::{Addon, Collider, Hit, Item, Push};
use crate::core::scenery::{self, cols, Map, Scenery};
use crate::core::world::{NetRole, World};
use crate::mods::amatsu::AmatsuAddon;
use crate::mods::lunaport::LunaPortAddon;
use crate::mods::scenario_blocks::{MissileOpt, WeaponsAddon};
use crate::mods::soredemo_cast::CastAddon;
use crate::script::blocks;
use crate::util::rng::Rng;
use crate::util::v3::{self, add, cross, dot, madd, mv, norm, scl, sub, unit_or, M3, V3};
use crate::util::val::{as_v3, truthy, v3_val};
use crate::util::{paths, Dict, Val, ValExt};

use super::programs;
use super::script::{self as sc, ix, script};
use super::sites::{self, PAD_HALF};
use super::space::{self, Deck};
use super::buildings;

/// 目標を調べる間隔（秒・ワールド時刻）
const CHECK_EVERY: f64 = 0.2;
/// 目標が済まないとき、この秒数でヒントのセリフ
const HINT_AFTER: f64 = 75.0;
/// 第12章のトワのロボット（sauce/blueprints の設計図）
const ROBOT_BLUEPRINT: &str = "transformer_robot.alp.json";
const ROBOT_NAME: &str = "変形ロボット ツバメ";
/// 拡張が位置を決める（物理計算しない）構築物
const ANCHORED: [&str; 4] = ["krobot", "kdrone", "cart", "rocket"];
// 旅立ちのロケットの打ち上げ（エピローグ。シナリオが位置を決める）
const COUNTDOWN: f64 = 5.0;
/// まっすぐ上へ（加速 LIFT_A）
const LIFT_T1: f64 = 4.0;
const LIFT_A: f64 = 3.0;
/// そのあと、この秒数で水平に倒しながら軌道の速さへ
const TURN_T: f64 = 24.0;
/// 軌道の高さ（発射台から。大きくなったガイアの山より上。A-01）
const ORBIT_H: f64 = 3000.0;
/// 第9章：月まで運ぶ道（A-01・L-08）。上昇・ガイアのまわり・月のまわり・着陸の秒数
const MOON_T: [f64; 4] = [25.0, 60.0, 35.0, 18.0];
/// まっすぐ上がる高さ
const MOON_CLIMB: f64 = 1500.0;
/// 月の手前の点：月の地表からの高さ
const MOON_GATE: f64 = 12000.0;
/// 発着場の上の点
const MOON_APPROACH: f64 = 3000.0;
/// 運び終える所：発着場の上面からの重心の高さ（少し上から下ろす）
const MOON_LAND_H: f64 = 2.4;
/// ブースター分離
const SEP_T: f64 = LIFT_T1 + 9.0;
/// 月の発着場の手前（章の移動の場所）
const PADM: f64 = PAD_HALF + 4.0;
/// 章が変わっても残す出来事
const KEEP_FLAGS: [&str; 3] = ["sakura_named", "landed", "choice"];

// --- 章ごとに使える物（物語が進むと増える。クリアしたら全部） ---------------------
/// 機器 → 使えるようになる章。ここに無い機器はクリアまで使えない（素材はいつでも使える）
const DEVICE_UNLOCK: [(&str, &str); 6] = [("pipe", "factory"), ("valve", "factory"), ("thruster", "repair"), ("tank", "repair"),
    ("battery", "repair"), ("rocket_module", "reaccel")];
/// ブロックプログラムの種類 → 出てくる章（無い種類は最初から）
const BLOCK_UNLOCK: [(&str, &str); 2] = [("radio", "drone"), ("vec", "launch")];
/// アクチュエーターの中の迎撃・ミサイルのブロック（group "weapon"）は艦隊戦から
const GROUP_UNLOCK: [(&str, &str); 1] = [("weapon", "fleet")];

fn lookup<'a>(t: &[(&'a str, &'a str)], k: &str) -> Option<&'a str> {
    t.iter().find(|(a, _)| *a == k).map(|(_, b)| *b)
}

thread_local! {
    /// セリフを読む秒数の決まり（声を当てた録画のとき：(話す人, 文) → 声の長さ）
    static LINE_TIME: RefCell<HashMap<(String, String), f64>> = RefCell::new(HashMap::new());
}

/// 声の長さを入れる（録画。入れなければ文字数から決める）
pub fn set_line_times(m: HashMap<(String, String), f64>) {
    LINE_TIME.with(|x| *x.borrow_mut() = m);
}

/// 声の長さ（録画のとき、声のあるセリフだけ）
pub fn voice_time(who: &str, text: &str) -> Option<f64> {
    LINE_TIME.with(|x| x.borrow().get(&(who.to_string(), text.to_string())).copied())
}

/// このセリフのあと、次のセリフを出すまでの秒数
fn say_time(who: &str, text: &str) -> f64 {
    voice_time(who, text).unwrap_or(1.6 + text.chars().count() as f64 * 0.075)
}

/// 「名前「文」」の形の返事を (名前, 文) に分ける
fn split_reply(s: &str) -> Option<(&str, &str)> {
    let (who, rest) = s.split_once('「')?;
    let text = rest.strip_suffix('」')?;
    (!who.is_empty() && who.chars().count() <= 8 && !text.is_empty()).then_some((who, text))
}

fn col(r: &M3, k: usize) -> V3 {
    [r[0][k], r[1][k], r[2][k]]
}

fn f3(c: Cell) -> V3 {
    [c[0] as f64, c[1] as f64, c[2] as f64]
}

fn mean(p: &[V3]) -> V3 {
    let n = p.len().max(1) as f64;
    let s = p.iter().fold([0.0; 3], |a, b| add(a, *b));
    scl(s, 1.0 / n)
}

/// 構築物の格子のセルのワールドの位置
pub fn cell_world(c: &Construct, cell: Cell) -> V3 {
    let (r, t0) = c.rigid_fit(None);
    add(mv(&r, scl(add(f3(cell), [0.5; 3]), c.size)), t0)
}

/// 動きを止める
fn stop(c: &mut Construct) {
    c.settle_vel();
    if let Some(rb) = c.phys.rb.as_mut() {
        rb.v = [0.0; 3];
        rb.w = [0.0; 3];
    }
}

fn is_client(w: &World) -> bool {
    w.net.as_ref().map_or(false, |n| n.role() == NetRole::Client)
}

fn dev_def(c: &Construct, i: usize) -> Option<&str> {
    c.devs.get(i)?.as_ref().map(|d| d.def.as_str())
}

fn dev_state(c: &Construct, i: usize) -> Option<&Dict> {
    c.devs.get(i)?.as_ref().map(|d| &d.state)
}

fn sf(d: Option<&Dict>, k: &str, dflt: f64) -> f64 {
    d.and_then(|s| s.get(k)).and_then(|v| v.as_f64()).unwrap_or(dflt)
}

fn sb(d: Option<&Dict>, k: &str) -> bool {
    d.and_then(|s| s.get(k)).map_or(false, truthy)
}

fn fuel_of(d: Option<&Dict>) -> f64 {
    d.and_then(|s| s.get("contents")).and_then(|c| c.get("fuel")).and_then(|v| v.as_f64()).unwrap_or(0.0)
}

fn objio_to_vox(v: Vec<crate::core::objio::Voxel>) -> Vec<Vox> {
    v.into_iter().map(|x| (x.cell, x.mat, x.dev)).collect()
}

/// ワールド側の拡張
pub struct StoryAddon {
    pub active: bool,
    /// world.settings["story"]
    pub st: Val,
    pub scenes: Vec<Scenery>,
    /// 目印の点（名前 → 世界座標。毎ティック景色の箱から取り直す）
    pub points: IndexMap<String, V3>,
    pub map: Option<Map>,
    pub lmap: Option<Map>,
    /// ツバメが倒れている秒数
    fallen_t: f64,
    pub deck: Option<Deck>,
    terra: usize,
    luna: usize,
    t: f64,
    look_prev: HashMap<usize, V3>,
    door: Option<&'static str>,
    crane: Option<&'static str>,
    lights_on: Option<bool>,
    /// スローモーションになったティックの数（テスト用）
    pub slow_ticks: usize,
    weapon_q: Rc<RefCell<Vec<(String, Val)>>>,
    /// 机から見た、ポッドの記録の端末のずれ
    record_off: Option<V3>,
}

impl Default for StoryAddon {
    fn default() -> Self {
        StoryAddon { active: false, st: json!({}), scenes: vec![], points: IndexMap::new(), map: None, lmap: None, fallen_t: 0.0, deck: None,
                     terra: 0, luna: 0, t: 0.0, look_prev: HashMap::new(), door: None, crane: None, lights_on: None, slow_ticks: 0,
                     weapon_q: Rc::new(RefCell::new(vec![])), record_off: None }
    }
}

impl StoryAddon {
    pub fn new() -> StoryAddon {
        StoryAddon::default()
    }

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
    pub fn flagf(&self, k: &str) -> f64 {
        self.flag(k).as_f64().unwrap_or(0.0)
    }
    fn set_flag(&mut self, k: &str, v: Val) {
        self.st["flags"][k] = v;
    }
    pub fn count(&self, k: &str) -> i64 {
        self.st["cnt"][k].as_i64().unwrap_or(0)
    }
    fn inc(&mut self, k: &str) {
        let n = self.count(k) + 1;
        self.st["cnt"][k] = json!(n);
    }
    fn done(&self) -> bool {
        truthy(&self.st["done"])
    }
    fn chapter(&self) -> Option<&'static sc::Chapter> {
        let s = script();
        if self.done() || self.ch() >= s.chapters.len() {
            return None;
        }
        Some(&s.chapters[self.ch()])
    }
    /// いまの章の id（クリアしたら "end"）
    pub fn cid(&self) -> &'static str {
        self.chapter().map_or("end", |c| c.id.as_str())
    }
    fn story_on(&self) -> bool {
        self.active && truthy(&self.st["built"]) && !self.done()
    }
    fn events_has(&self, k: &str) -> bool {
        self.st["events"].as_array().map_or(false, |a| a.iter().any(|x| x.as_str() == Some(k)))
    }
    fn talked(&self) -> usize {
        self.flag("talked").as_array().map_or(0, |a| a.len())
    }

    // ------------------------------------------------------------------ 構築物・場所
    pub fn con_id(&self, w: &World, role: &str) -> Option<String> {
        let id = self.st["ids"][role].as_str()?;
        w.constructs.get(id).filter(|c| c.n() > 0).map(|_| id.to_string())
    }
    pub fn con<'w>(&self, w: &'w World, role: &str) -> Option<&'w Construct> {
        let id = self.st["ids"][role].as_str()?;
        w.constructs.get(id).filter(|c| c.n() > 0)
    }
    fn con_mut<'w>(&self, w: &'w mut World, role: &str) -> Option<&'w mut Construct> {
        let id = self.st["ids"][role].as_str()?;
        w.constructs.get_mut(id).filter(|c| c.n() > 0)
    }
    /// 役の構築物の機器（種類・名前で探す）
    pub fn dev<'w>(&self, w: &'w World, role: &str, def: Option<&str>, name: Option<&str>) -> Option<(&'w Construct, usize)> {
        let c = self.con(w, role)?;
        let i = c.devs.iter().position(|d| {
            d.as_ref().map_or(false, |d| def.map_or(true, |x| d.def == x) && name.map_or(true, |x| d.name == x))
        })?;
        Some((c, i))
    }
    fn dev_state_mut<'w>(&self, w: &'w mut World, role: &str, def: Option<&str>, name: Option<&str>) -> Option<&'w mut Dict> {
        let i = self.dev(w, role, def, name)?.1;
        let c = self.con_mut(w, role)?;
        c.devs.get_mut(i)?.as_mut().map(|d| &mut d.state)
    }
    pub fn devpos(&self, w: &World, role: &str, def: Option<&str>, name: Option<&str>) -> Option<V3> {
        self.dev(w, role, def, name).map(|(c, i)| c.voxel_center(i))
    }
    fn planet_center(&self, w: &World, k: usize) -> V3 {
        w.planets.get(k).map_or([0.0; 3], |p| p.center)
    }
    fn tmap(&self) -> &Map {
        self.map.as_ref().expect("ガイアの地図")
    }

    /// 目印の場所（構築物なら今の位置）
    pub fn where_(&self, w: &World, key: &str) -> Option<V3> {
        let special: [(&str, (&str, &str, Option<&str>)); 11] = [
            ("navi", ("ship", "computer", None)), ("valve", ("power", "valve", None)), ("engine", ("power", "jet", None)),
            ("gate", ("gate", "actuator", None)), ("refiner", ("factory", "refiner", None)), ("fabricator", ("factory", "fabricator", None)),
            ("fuel_valve", ("factory", "valve", None)), ("turret_pc", ("interceptor", "computer", None)),
            ("unit_pc", ("unit", "computer", Some("再加速の航法"))), ("fuel_port", ("ship", "actuator", Some("給油口"))),
            ("pump", ("cart", "fuel_pump", None))];
        if key == "deck_land" {
            if let Some(d) = &self.deck {
                let (rx, rz) = space::ROBOT_START;
                return Some(d.point(rx, rz, 1.0));
            }
        }
        if key == "rocket_c" {
            return self.con(w, "rocket").map(|c| c.center_of_mass());
        }
        if key == "pump" && self.con(w, "cart").is_none() {
            return self.devpos(w, "ship", Some("fuel_pump"), None); // 給油口で結合したあとは船の一部
        }
        if let Some((_, (r, d, n))) = special.iter().find(|(k, _)| *k == key) {
            return self.devpos(w, r, Some(d), *n);
        }
        if key == "pipe" {
            return self.con(w, "factory").map(|c| cell_world(c, sites::FACTORY_CUT));
        }
        if matches!(key, "sakura" | "mikaga" | "kensu") {
            if let Some(cast) = w.addon_ref::<CastAddon>("cast") {
                if let Some(n) = cast.npcs.get(key) {
                    return Some(madd(n.pos, n.up, 1.0));
                }
            }
        }
        if let Some(p) = self.points.get(key) {
            return Some(*p);
        }
        self.con(w, key).map(|c| c.center_of_mass())
    }

    /// ガイアの地図の座標 (x, z)
    pub fn map_xz(&self, w: &World, p: V3) -> (f64, f64) {
        let m = self.tmap();
        let d = unit_or(sub(p, self.planet_center(w, self.terra)), m.up0);
        let k = m.radius / dot(d, m.up0).max(1e-6);
        (dot(d, m.right0) * k, dot(d, m.fwd0) * k)
    }

    fn near(&self, w: &World, p: Option<V3>, r: f64) -> bool {
        p.map_or(false, |p| w.players.iter().any(|pl| v3::dist(pl.pos, p) < r))
    }
    fn seated(&self, w: &World, role: &str) -> bool {
        let Some(id) = self.con_id(w, role) else { return false };
        w.players.iter().any(|pl| pl.seated.as_ref().map_or(false, |s| s.0 == id))
    }
    fn program(&self, w: &World, fname: &str) -> Option<Val> {
        blocks::load(&w.dir.join("scripts").join(fname)).ok()
    }
    fn running(&self, w: &World, role: &str, name: Option<&str>) -> bool {
        self.dev(w, role, Some("computer"), name).map_or(false, |(c, i)| sb(dev_state(c, i), "running"))
    }
    pub fn computer_var(&self, w: &World, role: &str, name: &str) -> Option<Val> {
        let (c, i) = self.dev(w, role, Some("computer"), None)?;
        dev_state(c, i)?.get("memory")?.get("vars")?.get(name).cloned()
    }

    /// 景色の箱・ほかの MOD から目印の点を取り直す（月は公転で動く）
    fn refresh_points(&mut self, w: &World) {
        let mut pts: IndexMap<String, V3> = IndexMap::new();
        for s in &self.scenes {
            for (k, v) in &s.points {
                pts.insert(k.clone(), *v);
            }
        }
        if let Some(d) = &self.deck {
            pts.insert("fleet".into(), space::fleet_origin(d)); // 艦隊（艦はブロック、推進の光はライト）の目印
        }
        if let Some(lp) = w.addon_ref::<LunaPortAddon>("lunaport") {
            for s in &lp.scenes {
                for (k, v) in &s.points {
                    pts.insert(k.clone(), *v);
                }
            }
        }
        if let (Some(d), Some(pad)) = (pts.get("desk").copied(), pts.get("pad").copied()) {
            // 第10章：ミカガの机の横の端末（ポッドの記録）
            if self.record_off.is_none() {
                let up = w.planets.get(self.luna).map_or([0.0, 1.0, 0.0], |p| p.up(d));
                let side = cross(up, sub(pad, d));
                let side = if norm(side) > 1e-6 { v3::unit(side) } else { v3::unit(cross(up, [1.0, 0.0, 0.0])) };
                self.record_off = Some(add(scl(side, 1.6), scl(up, 0.6)));
            }
            pts.insert("record".into(), add(d, self.record_off.unwrap_or([0.0; 3])));
        }
        self.points = pts;
    }

    // ------------------------------------------------------------------ 最初に 1 回：地面の跡・構築物・スクリプト・プレイヤーの位置
    fn build_world(&mut self, w: &mut World) {
        // 跡の深さは、跡の無い地形から測る（跡を足した地図から測ると、二重に深く削れる）
        let craters = match w.planets.get(self.terra) {
            Some(pl) => sites::terra_craters(&sites::terra_map(pl, self.terra, vec![])),
            None => vec![],
        };
        if let Some(p) = w.planets.get_mut(self.terra) {
            p.craters.extend(craters);
            p.version += 1;
            p.shape(); // 地形（地図と共有）へすぐ渡す：このあと構築物を置くときの地面の高さに、跡を入れる
        }
        self.ensure_constructs(w);
        self.write_scripts(w, false);
        // プレイヤー：ポッドの手前、奥（+Z）を向いて
        let (p, up) = self.tmap().ground(-1.5, -5.0, 1.2);
        let pl = w.local_player_mut();
        pl.pos = p;
        pl.vel = [0.0; 3];
        pl.up = up;
        let items = [("material", "steel"), ("material", mats::ALU_WHITE), ("material", "rock"), ("material", "glass"), ("material", "wood"),
                     ("device", "pipe"), ("device", "valve"), ("device", "thruster"), ("device", "tank")];
        pl.hotbar = Some(items.iter().map(|(k, id)| Some(if *k == "material" { Item::Material(id.to_string()) } else { Item::Device(id.to_string()) }))
            .collect()); // 機器は章が進むと使えるようになる（それまで薄く出る）
        self.st["built"] = json!(true);
        self.st["ch_t"] = json!(w.time);
        self.enter(w, 0, true);
        log::info!(target: "story", "シナリオのワールドを作りました（構築物 {}）", self.st["ids"].as_object().map_or(0, |o| o.len()));
    }

    /// 地図の場所に構築物を置く（地面・景色の箱にめり込まないように持ち上げ、center なら足もとの真ん中を場所に合わせる）
    #[allow(clippy::too_many_arguments)]
    fn spawn(&self, w: &mut World, vox: &[Vox], place: (f64, f64, f64, f64), on_luna: bool, name: &str, id: Option<&str>, center: bool,
             sink: bool) -> Option<String> {
        let mut scenes = self.scenes.clone();
        let m = if on_luna {
            if let Some(lp) = w.addon_ref::<LunaPortAddon>("lunaport") {
                scenes.extend(lp.scenes.iter().cloned());
            }
            self.lmap.clone()?
        } else {
            self.map.clone()?
        };
        let o = MapSpawnOpt { scenes: &scenes, center, sink, id, ..Default::default() };
        match buildkit::spawn_on_map(w, vox, &m, place, name, &o) {
            Ok(id) => Some(id),
            Err(e) => {
                log::error!(target: "story", "{name} を置けません: {e}");
                None
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn put(&mut self, w: &mut World, made: &mut Vec<String>, role: &str, name: &str, vox: Vec<Vox>, place: (f64, f64, f64, f64),
           on_luna: bool, center: bool, sink: bool) -> Option<String> {
        if self.st["ids"][role].as_str().map_or(false, |id| w.constructs.contains_key(id)) {
            return None;
        }
        let id = self.spawn(w, &vox, place, on_luna, name, None, center, sink)?;
        self.st["ids"][role] = json!(id);
        made.push(role.to_string());
        Some(id)
    }

    /// 役の構築物が無ければ作る（壊した物の作り直し）
    fn ensure_constructs(&mut self, w: &mut World) {
        use crate::core::newworld::{drone_remote_voxels, drone_voxels, rod_apparatus};
        let mut made = vec![];
        let p = sites::place;
        let a = |v: Vec<Vox>| anchored(&v, 2); // 動かない物はアンカーで地面に固定（物理計算しない・吹き飛ばない）
        let a1 = |v: Vec<Vox>| anchored(&v, 1);
        self.put(w, &mut made, "pod", "脱出ポッド", a(sites::pod_voxels()), p("pod"), false, false, false);
        self.put(w, &mut made, "beacon", "救難ビーコン", a1(sites::without_base(sites::beacon_voxels())), p("beacon"), false, false, false);
        if self.st["ids"].get("rocks").is_none() {
            if let Some(id) = self.put(w, &mut made, "rocks", "落石", sites::rock_voxels(5, 13, 6, 3), (-3.25, 27.0, 0.0, 0.05), false, false, false) {
                let n = w.constructs.get(&id).map_or(0, |c| c.cells.len());
                self.st["rocks0"] = json!(n);
            }
        }
        self.put(w, &mut made, "power", "観測基地の電源", a(sites::power_voxels()), p("power"), false, false, false);
        self.put(w, &mut made, "model", "お手本の装置", a(objio_to_vox(rod_apparatus("お手本", "otehon.blocks.json", "otehon.py"))), p("model"), false,
                 false, false);
        self.put(w, &mut made, "task", "課題の装置", a(objio_to_vox(rod_apparatus("課題", "kadai.blocks.json", "kadai.py"))), p("task"), false, false,
                 false);
        self.put(w, &mut made, "console", "ドローンの操縦台", a(objio_to_vox(drone_remote_voxels())), p("console"), false, false, false);
        self.put(w, &mut made, "drone", "ドローン", objio_to_vox(drone_voxels()), p("drone"), false, false, false);
        self.put(w, &mut made, "gate", "格納庫の遮断機", a1(sites::without_base(sites::gate_voxels())), p("gate"), false, false, false);
        self.put(w, &mut made, "bike", "ホバーバイク", sites::bike_voxels(), p("bike"), false, false, false);
        if self.st["ids"].get("ship").is_none() {
            self.put(w, &mut made, "ship", "ルミナス号", sites::ship_voxels(true, true), p("ship"), false, false, false);
        }
        self.put(w, &mut made, "sign_base", "看板",
                 a1(sites::without_base(sites::sign_voxels("観測基地 ALP-7\n（無人・電源停止中）", 2.4, 2, [1.0, 0.85, 0.4], sites::SIGN_BG))),
                 p("sign_base"), false, false, false);
        if self.st["ids"].get("sign_luna").is_none() {
            self.put(w, &mut made, "sign_luna", "看板",
                     a1(sites::without_base(sites::sign_voxels("ようこそ\n自由港ルナ・ポートへ", 2.6, 2, [0.6, 1.0, 1.0], sites::SIGN_BG))),
                     (-4.0, -14.0, 180.0, 0.05), true, false, false);
        }
        self.put(w, &mut made, "crane", "搬入クレーン", a(sites::crane_voxels()), p("crane"), false, false, false);
        self.put(w, &mut made, "factory", "工場", a(sites::factory_voxels()), p("factory"), false, false, false);
        let mut decos = sites::decorations();
        decos.extend(buildings::terra_buildings(sites::LAUNCH));
        for (role, name, vox, place, sink) in decos {
            self.put(w, &mut made, &role, &name, vox, place, false, true, sink); // まわりの飾り・建物（ブロック）
        }
        if let Some(d) = self.deck.clone() {
            let size = w.settings.f("voxel_size", 0.5);
            let ship = buildings::with_extra(buildkit::anchored_inside(&space::interceptor_voxels(), &space::SHIP_ANCHORS),
                                             buildings::union_interceptor_extra());
            self.put_space(w, "interceptor", "連盟の迎撃艦", &ship, space::fleet_origin(&d), d.frame(0.0), [6.0, 0.0, 12.0], size);
            // トワのロボット（変形ロボット ツバメ）は第12章の始めに迎撃艦の甲板へ出す（launch_robot）
            let (kx, kz) = space::KROBOT_START;
            self.put_space(w, "krobot", "キンギのロボット", &space::krobot_voxels(), d.point(kx, kz, 0.6), d.frame(180.0), [1.5, 0.0, 2.5], size);
            self.put_fleet(w, &d);
            let (ux, uz) = space::UNIT_AT;
            self.put_space(w, "unit", "再加速の作業台", &a(space::unit_voxels()), d.point(ux, uz, 0.05), d.frame(0.0), [4.0, 0.0, 4.0], size);
            let (bx, bz) = space::BOOTH_AT;
            self.put_space(w, "booth", "作業台の管制室", &a(space::booth_voxels()), d.point(bx, bz, 0.05), d.frame(0.0), [4.0, 0.0, 3.0], size);
        }
        if !made.is_empty() {
            self.write_scripts(w, true);
            log::info!(target: "story", "構築物を作りました: {made:?}");
        }
    }

    /// 艦隊（2 m のブロック。遠くに浮かぶ。ミサイルは当たらない）：連盟は箱っぽく無骨、帝国は流線型
    fn put_fleet(&mut self, w: &mut World, d: &Deck) {
        let s = buildings::FLEET_BLOCK;
        let (rx, up, fw) = (d.col(0), d.col(1), d.col(2));
        let o = space::fleet_origin(d);
        for (k, p) in space::empire_points(d).into_iter().enumerate() {
            let l = if k == 2 { 110.0 } else { 70.0 };
            let rk = cols([v3::neg(rx), up, v3::neg(fw)]); // 帝国艦はこちらを向く
            let n = (l / s) as i64;
            self.put_space(w, &format!("fleet_empire{k}"), "帝国の艦", &buildings::empire_ship(n, n as f64 * 0.15, k % 2 == 1), p, rk, [0.5, 0.5, 0.5], s);
        }
        for (k, (x, y, z)) in space::UNION_SHIPS.iter().enumerate() {
            let p = add(add(add(o, scl(rx, *x)), scl(up, *y)), scl(fw, *z));
            self.put_space(w, &format!("fleet_union{k}"), "連盟の艦", &buildings::union_ship(30, 7, false), p, d.r, [0.5, 2.0, 15.0], s);
        }
        let p = add(add(o, scl(up, 25.0)), scl(fw, 160.0));
        self.put_space(w, "fleet_artemis", "旗艦アルテミス", &buildings::union_ship(56, 11, true), p, d.r, [0.5, 2.0, 28.0], s);
        self.fleet_ignore(w);
    }

    fn fleet_ignore(&self, w: &World) {
        let Some(mut wp) = w.addon::<WeaponsAddon>("weapons") else { return };
        if let Some(o) = self.st["ids"].as_object() {
            for (role, id) in o {
                if let (true, Some(id)) = (role.starts_with("fleet_"), id.as_str()) {
                    wp.ignore.insert(id.to_string());
                    wp.protected.insert(id.to_string());
                }
            }
        }
    }

    /// 宇宙の構築物：ボクセルの (pivot) が pos に来るように置く
    #[allow(clippy::too_many_arguments)]
    fn put_space(&mut self, w: &mut World, role: &str, name: &str, vox: &[Vox], pos: V3, r: M3, pivot: V3, size: f64) -> Option<String> {
        if self.st["ids"][role].as_str().map_or(false, |id| w.constructs.contains_key(id)) {
            return None;
        }
        let origin = sub(pos, mv(&r, scl(pivot, size)));
        let reg = w.registry.clone();
        match construct_from_voxels(&reg, vox, origin, &r, size, name, None) {
            Ok(c) => {
                let id = w.add_construct(c);
                self.st["ids"][role] = json!(id);
                Some(id)
            }
            Err(e) => {
                log::error!(target: "story", "{name} を置けません: {e}");
                None
            }
        }
    }

    fn write_scripts(&mut self, w: &mut World, only_missing: bool) {
        use crate::core::content::{ROD_SWAY_SCRIPT, SCRIPT_README};
        use crate::core::newworld::{rod_solution_program, rod_starter_program};
        let sd = w.dir.join("scripts");
        let _ = std::fs::create_dir_all(&sd);
        let files = [("beacon.py", sites::BEACON_SCRIPT), ("power.py", sites::POWER_SCRIPT), ("sway.py", ROD_SWAY_SCRIPT),
                     ("factory.py", sites::FACTORY_SCRIPT), ("README.txt", SCRIPT_README)];
        for (fname, text) in files {
            if !(only_missing && sd.join(fname).exists()) {
                let _ = std::fs::write(sd.join(fname), text);
            }
        }
        let mut progs: Vec<(String, Val)> = vec![("kadai".into(), rod_starter_program()), ("otehon".into(), rod_solution_program())];
        for (name, make) in programs::PROGRAMS {
            progs.push((name.to_string(), make()));
        }
        if let (Some(pad), Some(up)) = (self.points.get("pad"), self.points.get("pad_up")) {
            progs.push(("moon".into(), programs::moon_program(*pad, *up)));
        }
        for (role, base) in [("bike", "bike"), ("drone", "drone"), ("console", "drone_remote")] {
            if let Some(s) = self.dev_state_mut(w, role, Some("computer"), None) {
                s.insert("script".into(), json!(format!("{base}.py")));
                s.insert("blocks".into(), json!(format!("{base}.blocks.json")));
            }
        }
        for (base, prog) in progs {
            let bf = format!("{base}.blocks.json");
            if only_missing && sd.join(&bf).exists() {
                continue;
            }
            if let Err(e) = blocks::save_with_python(&sd, &bf, &prog) {
                log::error!(target: "story", "{bf} を書けません: {e}");
            }
        }
        self.sign_target(w);
    }

    // ------------------------------------------------------------------ 目標の判定（目標の ID → 済んだら true）
    fn check(&mut self, w: &mut World, gid: &str) -> bool {
        match gid {
            // 序章
            "look" => self.st["look"].as_f64().unwrap_or(0.0) >= 150.0,
            "walk" => self.near(w, self.where_(w, "beacon"), 3.6),
            "beacon" => self.running(w, "beacon", None),
            // 第1章
            "sakura" => self.flagb("sakura_named"),
            "rocks" => self.check_rocks(w),
            "dig" => self.st["dig"].as_i64().unwrap_or(0) >= 3,
            "ledge" => w.players.iter().any(|p| self.map_xz(w, p.pos).1 > sites::Z_LEDGE + 3.0),
            // 第2章
            "valve" => self.dev(w, "power", Some("valve"), None).map_or(false, |(c, i)| sf(dev_state(c, i), "open", 0.0) > 0.0),
            "engine" => self.engines_lit(w) >= 2,
            "lights" => {
                let ok = self.con(w, "power").map_or(false, |c| c.status.production > 0.0);
                if ok {
                    self.st["lights"] = json!(true);
                    self.event("lit");
                }
                ok
            }
            "terminal" => self.flagb("terminal"),
            // 第3章
            "door" => self.count("door") >= 2,
            "trips" => self.count("trips") >= 3,
            // 第4章
            "model" => self.near(w, self.where_(w, "model"), 4.5),
            "rod" => self.st["rod_t"].as_f64().unwrap_or(0.0) >= 5.0,
            // 第5章
            "console" => self.seated(w, "console"),
            "ring" => match (self.con(w, "drone"), self.points.get("ring")) {
                (Some(c), Some(r)) => v3::dist(c.center_of_mass(), *r) < sites::RING_R * 0.95,
                _ => false,
            },
            // 第6章
            "ore" => self.count("dig_ore") >= 3,
            "sulfur" => self.count("dig_sulfur") >= 3,
            "load" => self.flagb("loaded"),
            "pipe" => {
                let Some(c) = self.con(w, "factory") else { return false };
                self.flagb("pipe_cut") && c.index.get(&sites::FACTORY_CUT).map_or(false, |&i| dev_def(c, i) == Some("pipe"))
            }
            "fuel" => self.dev(w, "factory", Some("tank"), None).map_or(false, |(c, i)| fuel_of(dev_state(c, i)) >= 80.0),
            "parts" => self.factory_store(w, "fabricator", "parts") >= 4.0 || self.flagb("parts_taken"),
            // 第7章
            "gate" => match self.dev(w, "gate", Some("actuator"), None) {
                None => true, // 遮断機を壊した（それでも通れる）
                Some((c, i)) => {
                    let a = sf(dev_state(c, i), "angle", 0.0).rem_euclid(360.0);
                    (50.0 < a && a < 130.0) || (230.0 < a && a < 310.0)
                }
            },
            "ride" => self.seated(w, "bike"),
            "reach" => self.near(w, self.where_(w, "ship"), 14.0),
            // 第8章
            "hull" => self.ship_progress(w).0 >= sites::SHIP_HOLES.len(),
            "thrusters" => self.ship_progress(w).1 >= sites::SHIP_THRUSTERS.len(),
            "hose" => self.hose_count(w) >= sites::HOSE.len(),
            "couple" => self.port_attached(w),
            "fuel_ship" => {
                let (full, n) = self.ship_progress(w).2;
                n > 0 && full >= n
            }
            // 第9章
            "seat" => self.seated(w, "ship"),
            "launch" => self.check_launch(w),
            "land" => {
                let (Some(c), Some(pad), Some(u)) = (self.con(w, "ship"), self.points.get("pad"), self.points.get("pad_up")) else { return false };
                let rel = sub(c.center_of_mass(), *pad);
                let h = dot(rel, *u);
                let side = norm(sub(rel, scl(*u, h)));
                let ok = h < 2.0 && side < PAD_HALF + 1.5 && norm(c.velocity()) < 0.4;
                if ok {
                    self.set_flag("landed", json!(true));
                }
                ok
            }
            // 第10章
            "mikaga" => self.flagb("met"),
            "record" => self.flagb("record"),
            "choice" => self.flagb("choice"),
            // 第11章
            "kensu" => self.flagb("kensu"),
            "intercept_prog" => {
                let Some(prog) = self.program(w, "intercept.blocks.json") else { return false };
                if !self.running(w, "interceptor", None) {
                    return false;
                }
                let txt = prog.to_string();
                txt.contains("nearest_missile") && txt.contains("turret_fire") && txt.contains("turret_aim")
            }
            "intercept" => self.count("intercepted") >= 12,
            // 第12章
            "takeoff" => match (self.con(w, "robot"), as_v3(self.flag("launch_at"))) {
                (Some(c), Some(s)) => v3::dist(c.center_of_mass(), s) > 20.0,
                _ => false,
            },
            "arrive" => {
                // アマツの甲板に降りた：甲板の上・低い・ゆっくり・人型
                let (Some(c), Some(_)) = (self.con(w, "robot"), &self.deck) else { return false };
                let (x, h, z) = self.on_deck(c.center_of_mass());
                let form = self.computer_var(w, "robot", "変形").and_then(|v| v.as_f64()).unwrap_or(0.0);
                x.abs() < space::DECK_W / 2.0 && z.abs() < space::DECK_L / 2.0 && h < 7.0 && norm(c.velocity()) < 4.0 && form == 0.0
            }
            "robot_walk" => self.robot_moved(w) >= 25.0,
            "dodge" => self.count("dodged") >= 8,
            "clash" => self.flagf("clash_t") >= 2.0,
            // 終章
            "modules" => self.unit_modules(w) >= 4,
            "thrust" => {
                let (lit, opens) = self.unit_balance(w);
                let mn = opens.iter().cloned().fold(f64::INFINITY, f64::min);
                let mx = opens.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
                let ok = lit >= 4 && opens.len() == 4 && mn >= 0.6 && mx - mn <= 0.05;
                if lit >= 1 {
                    self.event("lit");
                }
                ok
            }
            "navi" => self.check_navi(w),
            // エピローグ
            "talk3" => self.talked() >= 3,
            "photo" => self.flagb("photo"),
            "embark" => self.seated(w, "rocket") || truthy(&self.st["flight"]),
            "orbit" => truthy(&self.st["flight"]["orbit"]),
            "rise" => self.flagf("rise_t") >= 12.0,
            _ => {
                log::warn!(target: "story", "知らない目標: {gid}");
                false
            }
        }
    }

    /// 谷に、幅 1 m・高さ 1.9 m の通り道があるか（落石の間を抜けたらそれでも可）
    fn check_rocks(&self, w: &mut World) -> bool {
        if w.players.iter().any(|p| {
            let (x, z) = self.map_xz(w, p.pos);
            z > 33.0 && x.abs() < 20.0
        }) {
            return true;
        }
        let m = self.tmap().clone();
        let tc = self.planet_center(w, self.terra);
        let mut bins = [false; 28]; // x: -3.5〜3.5 を 0.25 m ごと
        let (g0, _) = m.ground(0.0, 28.0, 0.0);
        for cid in w.constructs_near(g0, 8.0) {
            // 谷の通り道（x ±3.6・z 24〜32）にかかる物だけ
            let Some(c) = w.constructs.get(&cid) else { continue };
            for p in c.voxel_centers() {
                let d = v3::unit(sub(p, tc));
                let k = m.radius / dot(d, m.up0).max(1e-6);
                let (x, z) = (dot(d, m.right0) * k, dot(d, m.fwd0) * k);
                if !(z > 24.0 && z < 32.0 && x.abs() < 3.6) {
                    continue;
                }
                let (g, up) = m.ground(x, z, 0.0);
                if dot(sub(p, g), up) > 1.9 {
                    continue;
                }
                let lo = ((x - 0.3 + 3.5) / 0.25).floor() as i64;
                let hi = ((x + 0.3 + 3.5) / 0.25).floor() as i64;
                for b in lo.max(0)..(hi + 1).min(28).max(0) {
                    bins[b as usize] = true;
                }
            }
        }
        let mut free = 0;
        for b in &bins[1..27] {
            free = if *b { 0 } else { free + 1 };
            if free >= 4 {
                return true;
            }
        }
        false
    }

    fn engines_lit(&self, w: &World) -> usize {
        let Some(c) = self.con(w, "power") else { return 0 };
        c.devs.iter().flatten().filter(|d| (d.def == "thruster" || d.def == "jet") && d.state.get("lit").map_or(false, truthy)).count()
    }

    fn act_angle(&self, w: &World, role: &str, name: &str) -> Option<f64> {
        self.dev(w, role, Some("actuator"), Some(name)).map(|(c, i)| sf(dev_state(c, i), "angle", 0.0))
    }

    /// 搬入の制御が、待つブロックを使ったプログラムで動いているか
    fn crane_program_ok(&self, w: &World) -> bool {
        if !self.running(w, "crane", None) {
            return false;
        }
        self.program(w, "crane.blocks.json")
            .map_or(false, |p| p["scripts"].as_array().map_or(false, |a| a.iter().any(|s| blocks::has_wait(&s["body"]))))
    }

    /// 扉の開け閉め・クレーンの往復を数える（プログラムで動かしている間だけ）
    fn watch_crane(&mut self, w: &World) {
        if self.cid() != "openloop" {
            return;
        }
        let ok = self.crane_program_ok(w);
        if let Some(a) = self.act_angle(w, "crane", "扉のモーター") {
            let state = if a.abs() > 60.0 { Some("open") } else if a.abs() < 15.0 { Some("closed") } else { None };
            if let Some(s) = state {
                if Some(s) != self.door {
                    if ok && self.door == Some("open") && s == "closed" {
                        self.inc("door");
                    }
                    self.door = Some(s);
                }
            }
        }
        if let Some(b) = self.act_angle(w, "crane", "クレーンの旋回") {
            let state = if b.abs() > 165.0 { Some("far") } else if b.abs() < 15.0 { Some("home") } else { None };
            if let Some(s) = state {
                if Some(s) != self.crane {
                    if ok && self.crane == Some("far") && s == "home" {
                        self.inc("trips");
                    }
                    self.crane = Some(s);
                }
            }
        }
    }

    fn rod_angle(&self, w: &World) -> Option<f64> {
        let (c, i) = self.dev(w, "task", Some("actuator"), Some("姿勢モーター"))?;
        Some(act_output_angle(c, i, Some(w)))
    }

    fn watch_rod(&mut self, w: &World, dt: f64) {
        if self.cid() != "control" || self.goal("rod") {
            return;
        }
        let a = self.rod_angle(w);
        let running = self.running(w, "task", Some("課題"));
        let t = self.st["rod_t"].as_f64().unwrap_or(0.0);
        self.st["rod_t"] = json!(if a.map_or(false, |a| running && a.abs() < 5.0) { t + dt } else { 0.0 });
    }

    fn factory_store(&self, w: &World, def: &str, key: &str) -> f64 {
        self.dev(w, "factory", Some(def), None)
            .and_then(|(c, i)| dev_state(c, i)?.get("store")?.get(key)?.as_f64())
            .unwrap_or(0.0)
    }

    /// (埋めた穴, 推進機, (満タンのタンク, タンクの数))
    fn ship_progress(&self, w: &World) -> (usize, usize, (usize, usize)) {
        let Some(c) = self.con(w, "ship") else { return (0, 0, (0, 0)) };
        let holes = sites::SHIP_HOLES.iter().filter(|h| c.index.contains_key(*h)).count();
        let thr = sites::SHIP_THRUSTERS.iter().filter(|t| c.index.get(*t).map_or(false, |&i| dev_def(c, i) == Some("thruster"))).count();
        // 船のタンク（給油車のは数えない）
        let tanks: Vec<usize> = sites::ship_tank_cells().iter().filter_map(|t| c.index.get(t).copied()).filter(|&i| dev_def(c, i) == Some("tank")).collect();
        let full = tanks.iter().filter(|&&i| fuel_of(dev_state(c, i)) >= 790.0).count();
        (holes, thr, (full, tanks.len()))
    }

    fn hose_count(&self, w: &World) -> usize {
        let mut n = 0;
        for cell in sites::HOSE {
            for role in ["cart", "ship"] {
                let Some(c) = self.con(w, role) else { continue };
                let ok = c.index.get(&cell).and_then(|&i| dev_def(c, i)).and_then(|d| c.reg.device(d)).map_or(false, |dd| truthy(&dd["pipe_port"]));
                if ok {
                    n += 1;
                    break;
                }
            }
        }
        n
    }

    /// 給油口が給油車と結合しているか
    pub fn port_attached(&self, w: &World) -> bool {
        let Some(c) = self.con(w, "ship") else { return false };
        let Some(&i) = c.index.get(&sites::FUEL_PORT) else { return false };
        if dev_def(c, i) != Some("actuator") {
            return false;
        }
        let key = link_key(c.cells[i], output_cell(c, i));
        c.links.contains(&key) || c.extras.keys().any(|k| k.0 == c.cells[i] || k.1 == c.cells[i])
    }

    fn check_launch(&self, w: &World) -> bool {
        self.dev(w, "ship", Some("computer"), None).map_or(false, |(c, i)| {
            let s = dev_state(c, i);
            sb(s, "running") && s.and_then(|s| s.get("script")).and_then(|v| v.as_str()) == Some("moon.py")
        })
    }

    /// 第12章のあと、ネムリの前で選んだ（画面の選ぶ欄から）。どちらでもトワは撃たない
    pub fn choose(&mut self, w: &World, key: &str) {
        if !self.active || self.cid() != "robot" || !self.goal("clash") || self.flagb("choice") {
            return;
        }
        for (k, _, lines) in &script().choice.options {
            if k == key {
                self.set_flag("choice", json!(key));
                for (who, text) in lines {
                    self.say(w, who, text);
                }
                return;
            }
        }
    }

    pub fn on_deck(&self, p: V3) -> (f64, f64, f64) {
        let Some(d) = &self.deck else { return (0.0, 0.0, 0.0) };
        let rp = sub(p, d.top);
        (dot(rp, d.col(0)), dot(rp, d.col(1)), dot(rp, d.col(2)))
    }

    pub fn robot_moved(&self, w: &World) -> f64 {
        match (self.con(w, "robot"), as_v3(self.flag("robot_start"))) {
            (Some(c), Some(s)) => v3::dist(c.center_of_mass(), s),
            _ => 0.0,
        }
    }

    fn unit_modules(&self, w: &World) -> usize {
        let Some(c) = self.con(w, "unit") else { return 0 };
        space::UNIT_SLOTS.iter().filter(|s| c.index.get(*s).map_or(false, |&i| dev_def(c, i) == Some("rocket_module"))).count()
    }

    /// (点火している数, バルブの開き具合のリスト)
    fn unit_balance(&self, w: &World) -> (usize, Vec<f64>) {
        let Some(c) = self.con(w, "unit") else { return (0, vec![]) };
        let lit = c.devs.iter().flatten().filter(|d| d.def == "rocket_module" && d.state.get("lit").map_or(false, truthy)).count();
        let opens = c.devs.iter().flatten().filter(|d| d.def == "valve").map(|d| d.state.get("open").and_then(|v| v.as_f64()).unwrap_or(0.0)).collect();
        (lit, opens)
    }

    /// 終章：アマツを戻す「目標の地点」（甲板の上・前の遠く。整数に丸める）
    pub fn target_point(&self) -> Option<V3> {
        let p = self.deck.as_ref()?.point(0.0, 400.0, 300.0);
        Some([p[0].round(), p[1].round(), p[2].round()])
    }

    fn check_navi(&self, w: &World) -> bool {
        if !self.running(w, "unit", Some("再加速の航法")) {
            return false;
        }
        let (Some(prog), Some(tgt)) = (self.program(w, "reaccel.blocks.json"), self.target_point()) else { return false };
        let mut found: Vec<V3> = vec![];
        fn walk(x: &Val, out: &mut Vec<V3>) {
            match x {
                Val::Object(o) => {
                    if o.get("type").and_then(|t| t.as_str()) == Some("vto") {
                        let v: Vec<Option<f64>> = ["x", "y", "z"].iter().map(|k| o.get(*k).and_then(|n| n.get("v")).and_then(|v| v.as_f64())).collect();
                        if let [Some(a), Some(b), Some(c)] = v[..] {
                            out.push([a, b, c]);
                        }
                    }
                    for v in o.values() {
                        walk(v, out);
                    }
                }
                Val::Array(a) => {
                    for v in a {
                        walk(v, out);
                    }
                }
                _ => {}
            }
        }
        walk(&prog, &mut found);
        found.iter().any(|f| v3::dist(*f, tgt) <= 10.0)
    }

    /// 目標の進み具合の文（数があるもの）
    pub fn progress(&self, w: &World, gid: &str) -> String {
        let st = &self.st;
        match gid {
            "hull" => format!("{}/{}", self.ship_progress(w).0, sites::SHIP_HOLES.len()),
            "thrusters" => format!("{}/{}", self.ship_progress(w).1, sites::SHIP_THRUSTERS.len()),
            "fuel_ship" => {
                let (full, n) = self.ship_progress(w).2;
                if n == 0 {
                    return String::new();
                }
                let cells = sites::ship_tank_cells();
                let fuel: f64 = self.con(w, "ship").map_or(0.0, |c| {
                    cells.iter().filter_map(|t| c.index.get(t).copied()).filter(|&i| dev_def(c, i) == Some("tank")).map(|i| fuel_of(dev_state(c, i))).sum()
                });
                format!("満タン {full}/{n}・燃料 {fuel:.0}/{}", cells.len() * 800)
            }
            "hose" => format!("{}/{}", self.hose_count(w), sites::HOSE.len()),
            "engine" => format!("{}/2", self.engines_lit(w)),
            "dig" => format!("{}/3", st["dig"].as_i64().unwrap_or(0).min(3)),
            "rod" => format!("{:.0}/5 秒", st["rod_t"].as_f64().unwrap_or(0.0).min(5.0)),
            "door" => format!("{}/2", self.count("door").min(2)),
            "trips" => format!("{}/3", self.count("trips").min(3)),
            "ore" => format!("{}/3", self.count("dig_ore").min(3)),
            "sulfur" => format!("{}/3", self.count("dig_sulfur").min(3)),
            "fuel" => self.dev(w, "factory", Some("tank"), None).map_or(String::new(), |(c, i)| format!("{:.0}/80", fuel_of(dev_state(c, i)))),
            "parts" => format!("{:.0}/4", self.factory_store(w, "fabricator", "parts").min(4.0)),
            "intercept" => format!("{}/12", self.count("intercepted").min(12)),
            "robot_walk" => format!("{:.0}/25 m", self.robot_moved(w).min(25.0)),
            "dodge" => format!("{}/8", self.count("dodged").min(8)),
            "clash" => format!("{:.1}/2 秒", self.flagf("clash_t").min(2.0)),
            "modules" => format!("{}/4", self.unit_modules(w)),
            "thrust" => {
                let (lit, opens) = self.unit_balance(w);
                if opens.is_empty() {
                    return String::new();
                }
                format!("点火 {lit}/4・開き {}", opens.iter().map(|o| format!("{o:.2}")).collect::<Vec<_>>().join(" "))
            }
            "navi" => self.target_point().map_or(String::new(), |t| format!("目標 ({:.0}, {:.0}, {:.0})", t[0], t[1], t[2])),
            "talk3" => format!("{}/3", self.talked().min(3)),
            "orbit" => {
                let fl = &st["flight"];
                if !truthy(fl) {
                    return String::new();
                }
                let t = fl.f("t", 0.0);
                if t < 0.0 {
                    format!("発射まで {:.0} 秒", -t)
                } else {
                    format!("高さ {:.0} m・速さ {:.0} m/s", fl.f("alt", 0.0), fl.f("speed", 0.0))
                }
            }
            "rise" => format!("{:.0}/12 秒", self.flagf("rise_t").min(12.0)),
            _ => String::new(),
        }
    }

    // ------------------------------------------------------------------ 進み方
    /// 無線のセリフを足す（前のセリフを読み終える頃に出す）
    pub fn say(&mut self, w: &World, who: &str, text: &str) {
        let t = w.time;
        let gap = 0.4;
        let due = match self.st["log"].as_array().and_then(|a| a.last()) {
            None => t,
            Some(last) => t.max(last[3].as_f64().unwrap_or(t) + say_time(last[1].as_str().unwrap_or(""), last[2].as_str().unwrap_or("")) + gap),
        };
        let n = self.st["n"].as_i64().unwrap_or(0) + 1;
        self.st["n"] = json!(n);
        if !self.st["log"].is_array() {
            self.st["log"] = json!([]);
        }
        if let Some(a) = self.st["log"].as_array_mut() {
            a.push(json!([n, who, text, due]));
            if a.len() > 60 {
                let k = a.len() - 60;
                a.drain(..k);
            }
        }
    }

    /// 話しかけた人の返事を、すぐにセリフの欄へ出す（待っているセリフは、そのあとへ送る）。n0：返事の前のセリフの通し番号
    fn reply(&mut self, w: &World, who: &str, text: &str, n0: i64) {
        let t = w.time;
        let (mut fresh, mut late) = (vec![], vec![]);
        if let Some(a) = self.st["log"].as_array_mut() {
            a.retain(|x| {
                let new = x[0].as_i64().unwrap_or(0) > n0;
                let keep = !new && x[3].as_f64().unwrap_or(0.0) <= t;
                if !keep {
                    if new { fresh.push(x.clone()) } else { late.push(x.clone()) }
                }
                keep
            });
        }
        let n = self.st["n"].as_i64().unwrap_or(0) + 1;
        self.st["n"] = json!(n);
        if !self.st["log"].is_array() {
            self.st["log"] = json!([]);
        }
        if let Some(a) = self.st["log"].as_array_mut() {
            a.push(json!([n, who, text, t]));
        }
        for x in fresh.into_iter().chain(late) {
            let (a, b) = (x[1].as_str().unwrap_or("").to_string(), x[2].as_str().unwrap_or("").to_string());
            self.say(w, &a, &b);
        }
    }

    /// この返事は、もうセリフの欄に出したか（出したら画面の左下の知らせには出さない）
    fn replied(&self, msg: &str) -> bool {
        let Some((who, text)) = split_reply(msg) else { return false };
        self.active && self.st["log"].as_array().map_or(false, |a| a.iter().rev().take(12).any(|x| x[1].as_str() == Some(who) && x[2].as_str() == Some(text)))
    }

    fn queue(&mut self, names: &[String]) {
        for n in names {
            if script().movies.contains_key(n) {
                if let Some(a) = self.st["movies"].as_array_mut() {
                    a.push(json!(n));
                }
            }
        }
    }

    /// 画面側がムービーを流し終えた（飛ばした）
    pub fn movie_done(&mut self, name: &str) {
        if !self.active {
            return;
        }
        if let Some(a) = self.st["movies"].as_array_mut() {
            if let Some(k) = a.iter().position(|x| x.as_str() == Some(name)) {
                a.remove(k);
            }
        }
        if let Some(a) = self.st["seen"].as_array_mut() {
            if !a.iter().any(|x| x.as_str() == Some(name)) {
                a.push(json!(name));
            }
        }
    }

    /// 一度だけの出来事（セリフとムービー）。今のワールド時刻は last_time を使う
    fn event(&mut self, key: &str) -> bool {
        let Some(c) = self.chapter() else { return false };
        if self.events_has(key) {
            return false;
        }
        if let Some(a) = self.st["events"].as_array_mut() {
            a.push(json!(key));
        }
        if let Some((who, text)) = c.events.get(key) {
            self.say_at(who, text);
        }
        if let Some(m) = c.event_movies.get(key) {
            self.queue(m);
        }
        true
    }

    /// say と同じ（ワールド時刻は覚えておいた今の時刻）
    fn say_at(&mut self, who: &str, text: &str) {
        let now = self.st["now"].as_f64().unwrap_or(0.0);
        let t = now;
        let due = match self.st["log"].as_array().and_then(|a| a.last()) {
            None => t,
            Some(last) => t.max(last[3].as_f64().unwrap_or(t) + say_time(last[1].as_str().unwrap_or(""), last[2].as_str().unwrap_or("")) + 0.4),
        };
        let n = self.st["n"].as_i64().unwrap_or(0) + 1;
        self.st["n"] = json!(n);
        if let Some(a) = self.st["log"].as_array_mut() {
            a.push(json!([n, who, text, due]));
            if a.len() > 60 {
                let k = a.len() - 60;
                a.drain(..k);
            }
        }
    }

    fn enter(&mut self, w: &mut World, ch: usize, intro: bool) {
        let st = &mut self.st;
        st["ch"] = json!(ch);
        st["goals"] = json!({});
        st["ch_t"] = json!(w.time);
        st["hinted"] = json!([]);
        st["rod_t"] = json!(0.0);
        st["cnt"] = json!({});
        st["events"] = json!([]);
        let keep: serde_json::Map<String, Val> = st["flags"].as_object().map(|o| o.iter().filter(|(k, _)| KEEP_FLAGS.contains(&k.as_str()))
            .map(|(k, v)| (k.clone(), v.clone())).collect()).unwrap_or_default();
        st["flags"] = Val::Object(keep);
        let s = script();
        if ch >= s.chapters.len() {
            self.st["done"] = json!(true);
            self.stage(w);
            return;
        }
        let c = &s.chapters[ch];
        if let Some(mut wp) = w.addon::<WeaponsAddon>("weapons") {
            // 前の章のミサイルは消す
            wp.missiles.retain(|m| !matches!(m.tag.as_str(), Some("fleet" | "duel")));
        }
        self.queue(&c.movie_in);
        self.say(w, sc::SYS, &format!("―― {} ――", c.title));
        if intro {
            for (who, text) in &c.intro {
                self.say(w, who, text);
            }
        }
        self.setup_chapter(w, &c.id);
        self.stage(w);
        self.st["autosave_due"] = json!(ch); // 次のティックで、この章の始めを保存する（オートセーブ）
    }

    fn finish_chapter(&mut self, w: &mut World) {
        let s = script();
        let c = &s.chapters[self.ch()];
        for (who, text) in &c.outro {
            self.say(w, who, text);
        }
        self.queue(&c.movie_out);
        match c.id.as_str() {
            "openloop" => self.drop_crate(w),
            "repair" => self.give_program(w),
            "bike" | "factory" => self.remove_role(w, "kdrone"),
            "reaccel" => {
                if let Some(mut a) = w.addon::<AmatsuAddon>("amatsu") {
                    a.alert = false;
                }
            }
            "depart" => {
                // 軌道に乗った：エンドロール（画面側が流して credits_done を呼ぶ）
                self.st["done"] = json!(true);
                self.st["ch"] = json!(s.chapters.len());
                self.st["credits"] = json!(true);
                self.stage(w);
                return;
            }
            _ => {}
        }
        let next = self.ch() + 1;
        self.enter(w, next, true);
    }

    /// 章の始めの準備（ホストだけ）：場所の移動、構築物の状態
    fn setup_chapter(&mut self, w: &mut World, cid: &str) {
        if is_client(w) {
            return;
        }
        if let Some(mut a) = w.addon::<AmatsuAddon>("amatsu") {
            a.alert = matches!(cid, "fleet" | "robot" | "reaccel");
        }
        if matches!(cid, "fleet" | "robot" | "reaccel") && self.deck.is_some() {
            self.teleport(w, cid, None);
        }
        if ix(cid) > ix("fleet") {
            // 艦隊戦は終わった：迎撃艦の砲塔は止める
            if let Some(s) = self.dev_state_mut(w, "interceptor", Some("computer"), None) {
                s.insert("running".into(), json!(false));
            }
        }
        match cid {
            "robot" => self.launch_robot(w),
            "reaccel" => self.sign_target(w),
            "repair" => self.place_cart(w),
            "depart" => {
                if let Some(o) = self.st.as_object_mut() {
                    o.remove("flight");
                }
                self.st["credits"] = json!(false);
                self.place_rocket(w);
                self.teleport(w, "depart", None);
            }
            _ => {}
        }
    }

    // --- ロボット（第12章） -------------------------------------------------
    /// トワのロボット：第12章より前には無い（あれば消す）。第12章でツバメでなければ迎撃艦の甲板に出し直す。燃料は満タンにして、制御を動かす
    fn prepare_robot(&mut self, w: &mut World) {
        if self.ch() < ix("robot") {
            if self.st["ids"].get("robot").is_some() {
                self.remove_role(w, "robot");
            }
            return;
        }
        let ok = self.con(w, "robot").map_or(false, |c| c.devs.iter().flatten().any(|x| x.name == "左肩"));
        if !ok {
            if self.cid() == "robot" && !self.seated(w, "robot") {
                self.launch_robot(w);
            }
            return;
        }
        if let Some(c) = self.con_mut(w, "robot") {
            fill_robot(c);
        }
    }

    /// 第12章の始め：迎撃艦の甲板に変形ロボット ツバメを出して、トワを操縦席に座らせる
    fn launch_robot(&mut self, w: &mut World) {
        let Some(ship) = self.con(w, "interceptor") else { return };
        let (r, _) = ship.rigid_fit(None);
        // 迎撃艦の甲板の真ん中（砲塔の間）に、艦と同じ向き（前 = +Z）で立てる
        let base = madd(cell_world(ship, space::ROBOT_ON_SHIP), col(&r, 1), -(ship.size * 0.5 - 0.05));
        self.remove_role(w, "robot");
        let path = paths::sauce().join("blueprints").join(ROBOT_BLUEPRINT);
        let data = match crate::core::objio::import_construct(&w.registry, &path, None, None, None, 1_000_000) {
            Ok(d) => d,
            Err(e) => {
                log::error!(target: "story", "変形ロボットの設計図を読めません: {e}");
                return;
            }
        };
        let sd = w.dir.join("scripts");
        let _ = std::fs::create_dir_all(&sd);
        for (fname, text) in &data.scripts {
            let _ = std::fs::write(sd.join(fname), text);
        }
        let size = data.size;
        let origin = sub(base, mv(&r, scl([2.5, 0.0, 0.5], size)));
        // ツバメの推進機は核融合推進機（燃費がとてもよい。ふつうの推進機では燃料がすぐ尽きる：A-01）
        let vin: Vec<VoxelIn> = data.voxels.iter().map(|v| {
            let mut dev = v.dev.clone();
            if let Some(d) = dev.as_mut() {
                if matches!(d.get("def").and_then(|x| x.as_str()), Some("thruster" | "jet")) {
                    d["def"] = json!("fusion_thruster"); // アマツは宇宙（ジェットは点かない）
                }
            }
            VoxelIn { cell: v.cell, mat: v.mat.clone(), dev: dev.as_ref().and_then(DevIn::from_val) }
        }).collect();
        let sp = Spawn { origin, rotation: r, ..Default::default() };
        let mut c = Construct::from_voxels(w.registry.clone(), &vin, &sp, size, data.links.clone(), false);
        c.name = ROBOT_NAME.into();
        c.storage = data.storage.clone();
        fill_robot(&mut c);
        let com = c.center_of_mass();
        let seat = c.devs.iter().position(|x| x.as_ref().map_or(false, |x| x.def == "seat"));
        let seat_at = seat.map(|k| (c.cells[k], cell_world(&c, c.cells[k])));
        let id = w.add_construct(c);
        self.st["ids"]["robot"] = json!(id);
        if let Some(mut wp) = w.addon::<WeaponsAddon>("weapons") {
            wp.protected.insert(id.clone());
        }
        self.set_flag("launch_at", v3_val(com));
        if let Some(o) = self.st["flags"].as_object_mut() {
            o.remove("robot_start");
        }
        if let Some((cell, p)) = seat_at {
            let pl = w.player_mut();
            pl.seated = Some((id, cell));
            pl.pos = p;
            pl.vel = [0.0; 3];
            pl.frame = crate::core::world::orbit::UNKNOWN;
        }
    }

    // --- 給油（第8章） -------------------------------------------------------
    /// 給油車を、ルミナス号の今の位置・向きに合わせて（同じ格子で）置く。給油が済むまで動かさない（ANCHORED）
    fn place_cart(&mut self, w: &mut World) {
        if self.port_attached(w) {
            return;
        }
        let Some(ship) = self.con(w, "ship") else { return };
        let (r, t0) = ship.rigid_fit(None);
        let size = ship.size;
        let m = self.tmap();
        let up = col(&r, 1);
        let legs: Vec<((i64, i64), i64)> = sites::CART_LEGS.iter().map(|&(x, z)| {
            let p = add(t0, mv(&r, scl([x as f64 + 0.5, 0.0, z as f64 + 0.5], size)));
            let h = m.height(&[p], up, t0)[0] / size; // 地面の高さ（船の格子の段）
            ((x, z), (h - 0.05).ceil() as i64)
        }).collect();
        self.remove_role(w, "cart");
        let reg = w.registry.clone();
        if let Ok(c) = construct_from_voxels(&reg, &sites::cart_voxels(&legs), t0, &r, size, "給油車", None) {
            let id = w.add_construct(c);
            self.st["ids"]["cart"] = json!(id);
        }
    }

    fn give_program(&self, w: &mut World) {
        if let Some(s) = self.dev_state_mut(w, "ship", Some("computer"), None) {
            s.insert("script".into(), json!("moon.py"));
            s.insert("blocks".into(), json!("moon.blocks.json"));
            s.remove("error");
        }
    }

    /// 終章の看板に「目標の地点」を出す
    fn sign_target(&self, w: &mut World) {
        let Some(t) = self.target_point() else { return };
        if let Some(s) = self.dev_state_mut(w, "unit", Some("computer"), Some("看板")) {
            s.insert("display".into(), json!({
                "text": format!("再加速の目標の地点\n({:.0}, {:.0}, {:.0})", t[0], t[1], t[2]), "face": 5, "width": 2.4,
                "color": [0.6, 1.0, 0.8], "background": [0.02, 0.06, 0.05, 0.92]}));
        }
    }

    fn remove_role(&mut self, w: &mut World, role: &str) {
        if let Some(id) = self.con_id(w, role) {
            for pl in w.players.iter_mut() {
                if pl.seated.as_ref().map_or(false, |s| s.0 == id) {
                    pl.seated = None;
                }
            }
            w.constructs.shift_remove(&id);
        }
        if let Some(o) = self.st["ids"].as_object_mut() {
            o.remove(role);
        }
    }

    // ------------------------------------------------------------------ 毎ティック
    pub fn anchored_set(&self, w: &World) -> HashSet<String> {
        let mut out: HashSet<String> = ANCHORED.iter().filter_map(|r| self.st["ids"][*r].as_str()).filter(|id| w.constructs.contains_key(*id))
            .map(String::from).collect();
        // ツバメ：だれも乗っていなければ止めておく（宇宙で流されて地球へ落ちないように）。
        // 第12章でアマツの甲板に降りたあとだけは、降りても甲板の上に着地させる
        if let Some(id) = self.con_id(w, "robot") {
            if !self.seated(w, "robot") && !(self.cid() == "robot" && self.goal("arrive")) {
                out.insert(id);
            }
        }
        out
    }

    fn goal_done(&mut self, w: &mut World, gid: &str) {
        let t = w.time;
        match gid {
            "load" => {
                self.set_flag("drone_t0", json!(t)); // キンギのドローンが来る
                let p = self.tmap().ground(-31.0, 140.0, 40.0).0;
                self.ensure_kdrone(w, p);
            }
            "sakura" => self.stage(w),
            "ride" => {
                self.set_flag("chase_t0", json!(t));
                let p = self.tmap().ground(-13.0, 70.0, 20.0).0;
                self.ensure_kdrone(w, p);
            }
            "kensu" => self.set_flag("wave_t", json!(t + 3.0)),
            "clash" => {
                self.event("clashed"); // 一騎打ちのムービー → そのあと選ぶ
            }
            "arrive" => {
                // ここから 25 m（甲板の上を進む）
                if let Some(c) = self.con(w, "robot") {
                    let p = c.center_of_mass();
                    self.set_flag("robot_start", v3_val(p));
                }
            }
            "robot_walk" => {
                self.set_flag("volley_t", json!(t + 1.0));
                self.event("volley");
            }
            "couple" => {
                self.event("coupled");
            }
            _ => {}
        }
    }

    fn chapter_tick(&mut self, w: &mut World, dt: f64) {
        let cid = self.cid();
        let t = w.time;
        match cid {
            "factory" if !self.flag("drone_t0").is_null() => {
                let age = t - self.flagf("drone_t0");
                self.drone_cut(w, age, dt);
            }
            "bike" if !self.flag("chase_t0").is_null() => {
                let age = t - self.flagf("chase_t0");
                self.drone_chase(w, age, dt);
            }
            "fleet" => self.fleet_waves(w, t),
            "robot" => {
                self.robot_upright(w, dt);
                self.duel(w, t, dt);
            }
            "reaccel" => {
                self.unit_fuel(w);
                self.rise(w, dt);
            }
            _ => {}
        }
        if cid == "depart" || truthy(&self.st["flight"]) {
            self.rocket_tick(w, dt);
        }
    }

    // --- 第9章：月へ（公転する遠い月まではシナリオが運ぶ。A-01・L-08） ------------------
    fn set_ship_var(&self, w: &mut World, name: &str, value: i64) {
        if let Some(s) = self.dev_state_mut(w, "ship", Some("computer"), None) {
            let mem = s.entry("memory").or_insert_with(|| json!({}));
            if !mem.is_object() {
                *mem = json!({});
            }
            if !mem["vars"].is_object() {
                mem["vars"] = json!({});
            }
            mem["vars"][name] = json!(value);
        }
    }

    /// 運ぶ道の点（世界座標）と船の上向き。s：0〜1（時刻の割合）。月の位置は今の位置で計算する
    fn moon_path(&self, w: &World, mf: &Val, s: f64) -> (V3, V3) {
        let (tp, lp) = (&w.planets[self.terra], &w.planets[self.luna]);
        let (tc, lc) = (tp.center, lp.center);
        let p0 = as_v3(&mf["p0"]).unwrap_or(tc);
        let u0 = as_v3(&mf["u0"]).unwrap_or([0.0, 1.0, 0.0]);
        let pad = self.points["pad"];
        let pu = self.points["pad_up"];
        let r0 = v3::dist(p0, tc);
        let top = madd(tc, u0, r0 + MOON_CLIMB); // まっすぐ上がった所
        let to_t = v3::unit(sub(tc, lc));
        let m = madd(lc, to_t, lp.radius + MOON_GATE); // 月の手前（ガイア側）
        let q = madd(pad, pu, MOON_APPROACH); // 発着場の上
        let land = madd(pad, pu, MOON_LAND_H);
        let ease = |x: f64| {
            let x = x.clamp(0.0, 1.0);
            x * x * (3.0 - 2.0 * x)
        };
        // 中心 c のまわりを a → b へ（向きは大円、半径は直線で）。bump：真ん中で外へふくらませる量
        let sph = |c: V3, a: V3, b: V3, k: f64, bump: f64| -> V3 {
            let (da, db) = (sub(a, c), sub(b, c));
            let (ra, rb) = (norm(da), norm(db));
            let (ua, ub) = (scl(da, 1.0 / ra), scl(db, 1.0 / rb));
            let om = dot(ua, ub).clamp(-1.0, 1.0).acos();
            let d = if om < 1e-6 { ua } else { scl(add(scl(ua, ((1.0 - k) * om).sin()), scl(ub, (k * om).sin())), 1.0 / om.sin()) };
            madd(c, v3::unit(d), ra + (rb - ra) * k + bump * (std::f64::consts::PI * k).sin())
        };
        let (a, b, c_) = (MOON_T[0], MOON_T[0] + MOON_T[1], MOON_T[0] + MOON_T[1] + MOON_T[2]);
        let tt = s * MOON_T.iter().sum::<f64>();
        if tt < a {
            // 上昇（ゆっくり始める）
            let k = ease(tt / a);
            return (v3::lerp(p0, top, k), u0);
        }
        if tt < b {
            // ガイアのまわりを月の手前へ
            let k = ease((tt - a) / MOON_T[1]);
            return (sph(tc, top, m, k, 4000.0), lerp_up(u0, v3::neg(to_t), k * 0.5));
        }
        if tt < c_ {
            // 月のまわりを発着場の上へ
            let k = ease((tt - b) / MOON_T[2]);
            return (sph(lc, m, q, k, 0.0), lerp_up(lerp_up(u0, v3::neg(to_t), 0.5), pu, k));
        }
        let k = ease((tt - c_) / MOON_T[3]); // 発着場へ降りる
        (v3::lerp(q, land, k), pu)
    }

    /// 船が上昇を始めたら（航法の段階が上昇以上）、発着場まで決まった道で運ぶ。ブースターは上昇の終わりで切り離す
    fn moon_flight(&mut self, w: &mut World, dt: f64) {
        let Some(cid) = self.con_id(w, "ship") else { return };
        if !self.points.contains_key("pad") || !self.points.contains_key("pad_up") || w.planets.len() <= self.luna.max(self.terra) {
            return;
        }
        if !truthy(&self.st["moonflight"]) {
            let ph = self.computer_var(w, "ship", "段階").and_then(|v| v.as_f64());
            let Some(ph) = ph else { return };
            let ph = ph as i64;
            if ph < programs::ASCENT || ph == programs::LANDED || self.flagb("landed") {
                return;
            }
            let c = &w.constructs[&cid];
            let (r0, _) = c.rigid_fit(None);
            let com = c.center_of_mass();
            let u0 = w.planets[self.terra].up(com);
            let dl0 = v3::dist(com, w.planets[self.luna].center);
            self.st["moonflight"] = json!({"t": 0.0, "p0": v3_val(com), "u0": v3_val(u0), "R0": r0, "dl0": dl0, "prev": v3_val(com), "sep": false});
        }
        if truthy(&self.st["moonflight"]["done"]) {
            return;
        }
        self.set_ship_var(w, "段階", programs::TRANSFER);
        let t = self.st["moonflight"].f("t", 0.0) + dt;
        self.st["moonflight"]["t"] = json!(t);
        let s = (t / MOON_T.iter().sum::<f64>()).min(1.0);
        let mf = self.st["moonflight"].clone();
        let (p, up) = self.moon_path(w, &mf, s);
        // 向き：最初の向きの「上」を、道の上向きへ回す
        let r0: M3 = serde_json::from_value(mf["R0"].clone()).unwrap_or_else(|_| v3::eye());
        let u0 = col(&r0, 1);
        let ax = cross(u0, up);
        let sn = norm(ax);
        let rot = if sn < 1e-9 { v3::eye() } else { v3::rot_axis(scl(ax, 1.0 / sn), sn.atan2(dot(u0, up))) };
        let r = v3::mm(&rot, &r0);
        let prev = as_v3(&mf["prev"]).unwrap_or(p);
        let mut v = scl(sub(p, prev), 1.0 / dt.max(1e-6));
        self.st["moonflight"]["prev"] = v3_val(p);
        let frame = w.constructs[&cid].frame;
        if frame >= 0 {
            // 月の影響圏の中では、速度は月に対する速度
            if let Some(pl) = w.planets.get(frame as usize) {
                v = sub(v, pl.ovel);
            }
        }
        if let Some(c) = w.constructs.get_mut(&cid) {
            c.move_with_frame(r, p, v, [0.0; 3]);
        }
        if !truthy(&mf["sep"]) && t > MOON_T[0] * 0.8 {
            self.st["moonflight"]["sep"] = json!(true);
            self.drop_boosters(w, &cid);
        }
        if s >= 1.0 {
            self.st["moonflight"]["done"] = json!(true);
            let (pad, pu) = (self.points["pad"], self.points["pad_up"]);
            if let Some(c) = w.constructs.get_mut(&cid) {
                c.release_frame();
                // 重心を発着場の上のちょうどの高さに（ブースターを外すと重心がずれるので、道の点ではなく重心で合わせる）
                let d = sub(madd(pad, pu, MOON_LAND_H), c.center_of_mass());
                c.translate(d);
                stop(c);
            }
            self.set_ship_var(w, "段階", programs::LANDED);
        }
    }

    /// ブースターの留め具（前・後）を外す（航法プログラムと同じ）
    fn drop_boosters(&self, w: &mut World, cid: &str) {
        let mut done = false;
        for side in ["前", "後"] {
            let name = format!("ブースターの留め具 {side}");
            let i = w.constructs.get(cid).and_then(|c| c.devs.iter().position(|d| d.as_ref().map_or(false, |d| d.name == name)));
            if let Some(i) = i {
                done |= w.actuator_detach(cid, i);
            }
        }
        if done {
            w.message("ブースターを切り離しました（第1段 → 第2段）");
        }
    }

    // --- 第6章・第7章：キンギのドローン ------------------------------------
    fn ensure_kdrone(&mut self, w: &mut World, pos: V3) {
        if self.con(w, "kdrone").is_some() {
            return;
        }
        let size = w.settings.f("voxel_size", 0.5);
        let up = w.planets[self.terra].up(pos);
        let (x, z) = self.map_xz(w, pos);
        let rx = self.tmap().frame(x, z, 0.0)[0];
        let r = cols([rx, up, cross(rx, up)]);
        let reg = w.registry.clone();
        if let Ok(c) = construct_from_voxels(&reg, &sites::kdrone_voxels(), pos, &r, size, "黒いドローン", None) {
            let id = w.add_construct(c);
            self.st["ids"]["kdrone"] = json!(id);
        }
    }

    /// 構築物を target へ max_speed で動かす（物理で動かさない物）。残りの距離を返す
    fn move_to(&self, w: &mut World, role: &str, target: V3, max_speed: f64, dt: f64) -> f64 {
        let Some(c) = self.con_mut(w, role) else { return 0.0 };
        let cur = c.center_of_mass();
        let d = sub(target, cur);
        let l = norm(d);
        let step = l.min(max_speed * dt);
        if l > 1e-6 {
            c.translate(scl(d, step / l));
        }
        stop(c);
        l
    }

    /// 第6章：工場の上に飛んできて、配管を切って去る
    fn drone_cut(&mut self, w: &mut World, age: f64, dt: f64) {
        let (Some(_), Some(fac)) = (self.con(w, "kdrone"), self.con(w, "factory")) else { return };
        let cut = cell_world(fac, sites::FACTORY_CUT);
        let fid = fac.id.clone();
        let up = w.planets[self.terra].up(cut);
        if age < 9.0 {
            self.move_to(w, "kdrone", madd(cut, up, 5.0), 14.0, dt);
            if age > 6.0 && !self.flagb("pipe_cut") {
                self.event("cut");
                let from = self.con(w, "kdrone").map(|c| c.center_of_mass()).unwrap_or(cut);
                let time = w.time;
                if let Some(mut wp) = w.addon::<WeaponsAddon>("weapons") {
                    wp.effects.push(("beam".into(), from, Some(cut), time));
                }
                let parts = w.constructs.get_mut(&fid).map(|f| {
                    if let Some(&i) = f.index.get(&sites::FACTORY_CUT) {
                        f.remove_voxels(&[i as i64]);
                        f.split()
                    } else {
                        vec![]
                    }
                }).unwrap_or_default();
                for p in parts {
                    w.add_construct(p);
                }
                self.set_flag("pipe_cut", json!(true));
                self.event("cut2");
            }
        } else if age < 18.0 {
            let right = self.tmap().right0;
            self.move_to(w, "kdrone", add(madd(cut, up, 60.0), scl(right, 120.0)), 18.0, dt);
        }
    }

    /// 第7章：バイクを後ろから追う。速く走ると振り切れる
    fn drone_chase(&mut self, w: &mut World, age: f64, dt: f64) {
        let Some(c) = self.con(w, "kdrone") else { return };
        let p = c.center_of_mass();
        if age > 1.0 {
            self.event("chase");
        }
        if age > 4.0 {
            self.event("chase2");
        }
        if self.flagb("lost") {
            let up = w.planets[self.terra].up(p);
            self.move_to(w, "kdrone", madd(p, up, 30.0), 12.0, dt);
            return;
        }
        let pl = w.local_player();
        let target = sub(madd(pl.pos, pl.up, 6.0), scl(pl.look_fwd, 6.0));
        let dist = self.move_to(w, "kdrone", target, 11.0, dt);
        if age > 6.0 && dist > 35.0 {
            self.set_flag("lost", json!(true));
            self.event("lost");
        }
    }

    // --- 第11章：ミサイルの雨 -----------------------------------------------
    fn fleet_waves(&mut self, w: &mut World, t: f64) {
        let (Some(ship), Some(d)) = (self.con(w, "interceptor"), self.deck.clone()) else { return };
        let Some(wave_t) = self.flag("wave_t").as_f64() else { return };
        if t < wave_t || !w.has_addon("weapons") {
            return;
        }
        let (sid, com) = (ship.id.clone(), ship.center_of_mass());
        self.event("wave");
        let live = w.addon_ref::<WeaponsAddon>("weapons").map_or(0, |wp| wp.missiles.iter().filter(|m| m.tag.as_str() == Some("fleet")).count());
        if live >= 8 {
            self.set_flag("wave_t", json!(t + 0.5));
            return;
        }
        let mut rng = Rng::new(((t * 1000.0) as i64).rem_euclid(100000));
        let (rx, up, fw) = (d.col(0), d.col(1), d.col(2));
        let src = add(add(madd(com, fw, -420.0), scl(rx, rng.uniform(-160.0, 160.0))), scl(up, rng.uniform(-40.0, 120.0)));
        let v = add(add(scl(v3::unit(sub(com, src)), 30.0), scl(rx, rng.uniform(-12.0, 12.0))), scl(up, 10.0));
        if let Some(mut wp) = w.addon::<WeaponsAddon>("weapons") {
            wp.spawn_missile(t, src, v, MissileOpt { target: Some(sid), speed: Some(42.0), turn: 0.7, life: 30.0, blast: 0.0, tag: json!("fleet"),
                                                     ..Default::default() });
        }
        self.set_flag("wave_t", json!(t + 1.6));
    }

    fn on_weapon(&mut self, w: &World, kind: &str, info: &Val) {
        let cid = self.cid();
        let want = match cid {
            "fleet" => "fleet",
            "robot" => "duel",
            _ => return,
        };
        if info["missile"]["tag"].as_str() != Some(want) {
            return;
        }
        if cid == "fleet" {
            if kind == "intercept" {
                self.inc("intercepted");
                if self.count("intercepted") >= 6 {
                    self.event("half");
                }
            } else if kind == "hit" {
                self.inc("hits");
                self.event("hit");
            }
        } else {
            let robot = self.con_id(w, "robot");
            if kind == "hit" && robot.is_some() && info["construct"].as_str() == robot.as_deref() {
                self.inc("robot_hits");
            } else {
                self.inc("dodged");
            }
        }
    }

    /// ツバメが甲板に倒れたまま 2 秒たったら、その場で立たせる（重力が弱くて自分では起きられず、先へ進めなかった。X-115）
    fn robot_upright(&mut self, w: &mut World, dt: f64) {
        let (Some(d), Some(c)) = (self.deck.clone(), self.con(w, "robot")) else { return };
        let (r, _) = c.rigid_fit(None);
        let com = c.center_of_mass();
        let (x, h, z) = self.on_deck(com);
        let near = x.abs() < space::DECK_W / 2.0 && z.abs() < space::DECK_L / 2.0 && (-2.0..8.0).contains(&h);
        let form = self.computer_var(w, "robot", "変形").and_then(|v| v.as_f64()).unwrap_or(0.0);
        // 甲板から落ちた・遠くへ行った：降りたあとは、甲板の上に戻す
        let lost = self.goal("arrive") && (x.abs() > space::DECK_W / 2.0 + 20.0 || z.abs() > space::DECK_L / 2.0 + 20.0 || !(-6.0..60.0).contains(&h));
        let fell = near && form == 0.0 && dot(col(&r, 1), d.col(1)) < 0.42;
        if !fell && !lost {
            self.fallen_t = 0.0;
            return;
        }
        self.fallen_t += dt;
        if self.fallen_t < 2.0 {
            return;
        }
        self.fallen_t = 0.0;
        // 前の向きは、なるべくそのまま（真上・真下を向いていたら甲板の前へ）
        let (up, f) = (d.col(1), col(&r, 2));
        let f = madd(f, up, -dot(f, up));
        let f = if norm(f) > 0.2 { v3::unit(f) } else { d.col(2) };
        let to = cols([cross(up, f), up, f]);
        let (x, z) = if lost { space::ROBOT_START } else { (x.clamp(-26.0, 26.0), z) };
        let at = d.point(x, z, 4.5);
        if let Some(c) = self.con_mut(w, "robot") {
            c.hold_in_frame(r, com, [0.0; 3], [0.0; 3]);
            c.move_with_frame(to, at, [0.0; 3], [0.0; 3]);
            c.release_frame();
            stop(c);
        }
        w.message(if lost { "ツバメを甲板に戻しました" } else { "ツバメを起こしました" });
    }

    // --- 第12章：キンギのロボット --------------------------------------------
    fn duel(&mut self, w: &mut World, t: f64, dt: f64) {
        let (Some(kr), Some(rb), Some(d)) = (self.con(w, "krobot"), self.con(w, "robot"), self.deck.clone()) else { return };
        let (kid, rid) = (kr.id.clone(), rb.id.clone());
        let rbc = rb.center_of_mass();
        let clash = self.flagf("clash_t");
        let rp = sub(rbc, d.top);
        let (rx_, rz_) = (dot(rp, d.col(0)), dot(rp, d.col(2)));
        let (_, kz) = space::KROBOT_START;
        if clash <= 0.0 || self.goal("dodge") {
            // 組みついている間も、ついて来る
            let (x, z, y) = if self.goal("dodge") {
                // ミサイルを撃ち尽くした：組み合いに来る（同じ高さで、すぐ前へ）
                (rx_.clamp(-28.0, 28.0), (rz_ + 7.0).clamp(-90.0, 90.0), dot(rp, d.col(1)).clamp(1.0, 8.0))
            } else if self.goal("robot_walk") {
                // 立ちはだかる：トワのロボットの前に回りこむ
                (rx_.clamp(-24.0, 24.0) + 6.0 * (t * 0.8).sin(), (rz_ + 30.0).clamp(kz - 10.0, kz + 35.0), 3.6)
            } else {
                (14.0 * (t * 0.35).sin(), kz, 3.6)
            };
            self.move_to(w, "krobot", d.point(x, z, y), 7.0, dt);
        }
        let krc = w.constructs.get(&kid).map_or(rbc, |c| c.center_of_mass());
        let dist = v3::dist(rbc, krc);
        if !self.goal("robot_walk") {
            return;
        }
        if dist < 9.0 {
            self.set_flag("clash_t", json!(clash + dt));
            self.event("near");
        } else if dist < 20.0 {
            self.event("near");
        }
        if !self.goal("dodge") && t >= self.flag("volley_t").as_f64().unwrap_or(1e18) {
            if let Some(mut wp) = w.addon::<WeaponsAddon>("weapons") {
                for k in 0..2 {
                    let s = (k * 2 - 1) as f64;
                    let p = add(madd(krc, d.col(1), 3.0), scl(d.col(0), s * 1.5));
                    let v = sub(add(scl(d.col(1), 16.0), scl(d.col(0), s * 6.0)), scl(d.col(2), 6.0));
                    wp.spawn_missile(t, p, v, MissileOpt { target: Some(rid.clone()), owner: Some(kid.clone()), speed: Some(26.0), turn: 1.3, life: 9.0,
                                                           blast: 0.0, tag: json!("duel"), ..Default::default() });
                }
            }
            self.set_flag("volley_t", json!(t + 3.2));
        }
        // 近くのミサイルでスローモーション
        if self.seated(w, "robot") {
            let near = w.addon_ref::<WeaponsAddon>("weapons")
                .map_or(false, |wp| wp.missiles.iter().any(|m| m.tag.as_str() == Some("duel") && v3::dist(m.p, rbc) < 20.0));
            if near {
                w.time_scale = 0.4;
                self.slow_ticks += 1;
                self.event("slow");
            }
        }
    }

    /// 作業台のタンクは空にしない（点火すると燃え続け、バルブをそろえる前に燃料が切れると、足す方法が無くて先へ進めなかった。X-114）
    fn unit_fuel(&self, w: &mut World) {
        let Some(c) = self.con_mut(w, "unit") else { return };
        for d in c.devs.iter_mut().flatten().filter(|d| d.def == "tank") {
            if let Some(f) = d.state.get_mut("contents").and_then(|m| m.get_mut("fuel")) {
                if f.as_f64().map_or(false, |x| x < 400.0) {
                    *f = json!(800.0);
                }
            }
        }
    }

    // --- 終章：上昇 ---------------------------------------------------------
    fn rise(&mut self, w: &mut World, dt: f64) {
        if !(self.goal("modules") && self.goal("thrust") && self.goal("navi")) {
            return;
        }
        let r = self.flagf("rise_t") + dt;
        self.set_flag("rise_t", json!(r));
        if r > 3.0 && self.event("collapse") {
            if let Some(mut cast) = w.addon::<CastAddon>("cast") {
                cast.set_pose("kingi", Some("slump"));
            }
        }
        if r > 5.0 && self.event("donachi") {
            if let (Some(mut cast), Some(d)) = (w.addon::<CastAddon>("cast"), &self.deck) {
                if let Some(k) = cast.npcs.get("kingi").map(|k| k.feet()) {
                    cast.walk_to("donachi", madd(k, d.col(0), 0.8), 1.2);
                }
            }
        }
        if r > 8.0 && self.event("rising") {
            if let Some(mut a) = w.addon::<AmatsuAddon>("amatsu") {
                a.alert = false;
            }
        }
    }

    // --- エピローグ：旅立ちのロケット ----------------------------------------
    /// 発射台にロケットを置く（打ち上げたあと・壊れたときは作り直す）
    fn place_rocket(&mut self, w: &mut World) {
        let (x, z) = sites::LAUNCH;
        if let Some(c) = self.con(w, "rocket") {
            if c.cells.len() == sites::rocket_voxels().len() {
                let p = self.tmap().ground(x, z, 0.0).0;
                if v3::dist(c.center_of_mass(), p) < 12.0 {
                    return;
                }
            }
        }
        self.remove_role(w, "rocket");
        if let Some(id) = self.spawn(w, &sites::rocket_voxels(), (x - 0.75, z - 0.75, 0.0, 0.35), false, "旅立ちのロケット", None, false, false) {
            self.st["ids"]["rocket"] = json!(id);
        }
    }

    /// 座ったらカウントダウン → まっすぐ上へ → 倒しながら軌道の速さへ（途中でブースター分離）→ 円い軌道を回り続ける。
    /// ロケットは物理で動かさず、決まった道を進める（ANCHORED）
    fn rocket_tick(&mut self, w: &mut World, dt: f64) {
        let Some(cid) = self.con_id(w, "rocket") else { return };
        if !truthy(&self.st["flight"]) {
            if self.cid() == "depart" && self.seated(w, "rocket") {
                let (x, z) = sites::LAUNCH;
                let (pad, up) = self.tmap().ground(x, z, 0.0);
                let f = self.tmap().frame(x, z, 0.0);
                let tc = self.planet_center(w, self.terra);
                self.st["flight"] = json!({"t": -COUNTDOWN, "theta": 0.0, "sep": false, "orbit": false, "C": v3_val(tc), "u": v3_val(up),
                                           "e": v3_val(f[0]), "n": v3_val(f[2]), "r0": v3::dist(pad, tc)});
                // 今の形のまま、ロケットの格子に固定する（このあと move_with_frame で動かす）
                if let Some(c) = w.constructs.get_mut(&cid) {
                    let (r, t0) = c.rigid_fit(None);
                    c.hold_in_frame(r, t0, [0.0; 3], [0.0; 3]);
                }
                self.event("count");
            }
            return;
        }
        let t = self.st["flight"].f("t", 0.0) + dt;
        self.st["flight"]["t"] = json!(t);
        if t < 0.0 {
            return;
        }
        self.event("lift");
        if t > 2.0 {
            self.event("lift2");
        }
        let fl = self.st["flight"].clone();
        let g = |k: &str| as_v3(&fl[k]).unwrap_or([0.0; 3]);
        let (c0, u, e, n) = (g("C"), g("u"), g("e"), g("n"));
        let r0 = fl.f("r0", 1.0);
        let rr = r0 + ORBIT_H;
        let gm = w.planets[self.terra].gm;
        let v_orb = (gm * w.settings.f("gravity_scale", 1.0) / rr).sqrt();
        let (r, vr, vt);
        let mut orbit = truthy(&fl["orbit"]);
        if t < LIFT_T1 {
            r = r0 + 0.5 * LIFT_A * t * t;
            vr = LIFT_A * t;
            vt = 0.0;
        } else if t < LIFT_T1 + TURN_T {
            let sg = (t - LIFT_T1) / TURN_T;
            let (p0, m0, p1) = (r0 + 0.5 * LIFT_A * LIFT_T1 * LIFT_T1, LIFT_A * LIFT_T1 * TURN_T, rr);
            let (h00, h10, h01) = (2.0 * sg.powi(3) - 3.0 * sg * sg + 1.0, sg.powi(3) - 2.0 * sg * sg + sg, -2.0 * sg.powi(3) + 3.0 * sg * sg);
            r = h00 * p0 + h10 * m0 + h01 * p1;
            vr = ((6.0 * sg * sg - 6.0 * sg) * p0 + (3.0 * sg * sg - 4.0 * sg + 1.0) * m0 + (-6.0 * sg * sg + 6.0 * sg) * p1) / TURN_T;
            vt = v_orb * (3.0 * sg * sg - 2.0 * sg.powi(3));
            if sg > 0.15 {
                self.event("turn");
            }
        } else {
            r = rr;
            vr = 0.0;
            vt = v_orb;
            orbit = true;
        }
        let th = fl.f("theta", 0.0) + vt / r * dt;
        let radial = add(scl(u, th.cos()), scl(e, th.sin()));
        let tang = add(scl(u, -th.sin()), scl(e, th.cos()));
        let p = madd(c0, radial, r);
        let vel = add(scl(radial, vr), scl(tang, vt));
        let sp = norm(vel);
        let yax = if sp > 0.5 { scl(vel, 1.0 / sp) } else { radial };
        let zax = v3::unit_or(sub(n, scl(yax, dot(n, yax))), e);
        let rn = cols([cross(yax, zax), yax, zax]);
        if let Some(c) = w.constructs.get_mut(&cid) {
            let piv = scl(sites::ROCKET_PIVOT, c.size);
            // 格子の原点が P - Rn·piv に来るように（固定した時の格子からの見た目のまま）
            let (rc, tc) = c.rigid_fit(None);
            if c.phys.frame_hold.is_none() {
                c.hold_in_frame(rc, tc, [0.0; 3], [0.0; 3]);
            }
            c.move_with_frame(rn, sub(p, mv(&rn, piv)), vel, [0.0; 3]);
            for d in c.devs.iter_mut().flatten() {
                // 炎の見た目
                if d.def == "thruster" {
                    d.state.insert("firing".into(), json!(if orbit { 0.0 } else { 1.0 }));
                }
            }
        }
        let f = &mut self.st["flight"];
        f["theta"] = json!(th);
        f["orbit"] = json!(orbit);
        f["alt"] = json!(r - r0);
        f["speed"] = json!(sp);
        f["vel"] = v3_val(vel);
        if t >= SEP_T && !truthy(&fl["sep"]) {
            self.st["flight"]["sep"] = json!(true);
            self.separate_boosters(w, &cid, vel, radial);
        }
    }

    fn separate_boosters(&mut self, w: &mut World, cid: &str, vel: V3, radial: V3) {
        for cell in sites::BOOSTER_ACTS {
            let Some(i) = w.constructs.get(cid).and_then(|c| c.index.get(&cell).copied()) else { continue };
            let before: HashSet<String> = w.constructs.keys().cloned().collect();
            w.actuator_detach(cid, i);
            let com = w.constructs.get(cid).map_or([0.0; 3], |c| c.center_of_mass());
            let new: Vec<String> = w.constructs.keys().filter(|k| !before.contains(*k)).cloned().collect();
            for pid in new {
                if let Some(part) = w.constructs.get_mut(&pid) {
                    part.name = "ブースター".into();
                    let side = sub(part.center_of_mass(), com);
                    let side = v3::unit_or(sub(side, scl(radial, dot(side, radial))), [0.0; 3]);
                    part.release_frame();
                    part.settle_vel();
                    part.add_velocity(add(scl(vel, 0.97), scl(side, 3.0)));
                    for d in part.devs.iter_mut().flatten() {
                        if d.def == "thruster" {
                            d.state.insert("firing".into(), json!(0.0));
                        }
                    }
                }
            }
        }
        self.event("sep");
    }

    /// エンドロールが終わった：発射台の広場に戻して、ロケットを置き直す（画面側はこのあとメニューへ）
    pub fn credits_done(&mut self, w: &mut World) {
        if !self.active {
            return;
        }
        self.st["credits"] = json!(false);
        if let Some(o) = self.st.as_object_mut() {
            o.remove("flight");
        }
        self.teleport(w, "end", None);
        self.place_rocket(w);
        self.stage(w);
    }

    // --- 月へ（第9章） ------------------------------------------------------
    fn flight_events(&mut self, w: &mut World) {
        let Some(ship) = self.con(w, "ship") else { return };
        let (Some(pad), true) = (self.points.get("pad").copied(), w.planets.len() > self.luna.max(self.terra)) else { return };
        let sid = ship.id.clone();
        let p = ship.center_of_mass();
        let (tp, lp) = (&w.planets[self.terra], &w.planets[self.luna]);
        let dt_ = v3::dist(p, tp.center) - tp.radius;
        let dl = v3::dist(p, lp.center);
        let dp = v3::dist(p, pad);
        if !self.flagb("cart_named") {
            // 切り離した給油車（「ルミナス号の破片」）の名前を戻す
            let mut named = false;
            for c in w.constructs.values_mut() {
                if c.id != sid && c.devs.iter().flatten().any(|d| d.def == "fuel_pump") {
                    c.name = "給油車".into();
                    named = true;
                }
            }
            if named {
                self.set_flag("cart_named", json!(true));
            }
        }
        let dl0 = self.st["moonflight"].f("dl0", 4600.0);
        let launched = self.check_launch(w);
        let conds = [("lift", dt_ > 25.0 && launched), ("space", dt_ > 1200.0), ("rutero", dt_ > 5000.0), ("half", dl < dl0 * 0.5), ("near", dp < 350.0)];
        for (k, ok) in conds {
            if ok {
                self.event(k);
            }
        }
    }

    fn watch_look(&mut self, w: &World) {
        if self.ch() != 0 || self.goal("look") {
            return;
        }
        let mut add_deg = 0.0;
        for (k, p) in w.players.iter().enumerate() {
            let f = sub(p.look_fwd, scl(p.up, dot(p.look_fwd, p.up)));
            let n = norm(f);
            if n < 1e-6 {
                continue;
            }
            let f = scl(f, 1.0 / n);
            if let Some(prev) = self.look_prev.get(&k) {
                add_deg += dot(f, *prev).clamp(-1.0, 1.0).acos().to_degrees();
            }
            self.look_prev.insert(k, f);
        }
        let l = self.st["look"].as_f64().unwrap_or(0.0);
        self.st["look"] = json!(l + add_deg);
    }

    /// 第3章の終わり：風で荷物がずれて落ちる（クレーンから外して、横へ飛ばす）
    fn drop_crate(&mut self, w: &mut World) {
        let Some(id) = self.con_id(w, "crane") else { return };
        let reg = w.registry.clone();
        let (parts, boxc) = {
            let c = w.constructs.get_mut(&id).unwrap();
            let idx: Vec<usize> = sites::CRANE_CRATE.iter().filter_map(|x| c.index.get(x).copied()).filter(|&i| c.mats[i] == "wood").collect();
            if idx.is_empty() {
                return;
            }
            let p = mean(&idx.iter().map(|&i| c.voxel_center(i)).collect::<Vec<_>>());
            let (r, _) = c.rigid_fit(None);
            let size = c.size;
            c.remove_voxels(&idx.iter().map(|&i| i as i64).collect::<Vec<_>>());
            let parts = c.split();
            let vin: Vec<VoxelIn> = (0..idx.len()).map(|k| VoxelIn::new([0, 0, k as i64], "wood")).collect();
            let sp = Spawn { origin: p, rotation: r, velocity: add(scl(col(&r, 0), 2.5), scl(col(&r, 1), 0.5)), ..Default::default() };
            let mut b = Construct::from_voxels(reg, &vin, &sp, size, None, false);
            b.name = "落ちた荷物".into();
            (parts, b)
        };
        for p in parts {
            w.add_construct(p);
        }
        w.add_construct(boxc);
    }

    // ------------------------------------------------------------------ 人物の立ち位置
    fn stage(&mut self, w: &mut World) {
        let reg = w.registry.clone();
        let cid = self.cid();
        let k = ix(cid).min(script().chapters.len());
        let Some(m) = self.map.clone() else { return };
        let mut places: Vec<(&str, V3, V3, V3, Option<&str>)> = vec![];
        let on_terra = |key: &'static str, x: f64, z: f64, face: (f64, f64), pose: Option<&'static str>| {
            let (p, up) = m.ground(x, z, 0.0);
            let (tgt, _) = m.ground(face.0, face.1, 0.0);
            (key, p, up, sub(tgt, p), pose)
        };
        let k = if cid == "end" { script().chapters.len() } else { k };
        let (valley, bike, launch) = (ix("valley"), ix("bike"), ix("launch"));
        if cid == "valley" && !self.flagb("sakura_named") {
            places.push(on_terra("sakura", -0.5, 6.5, (-1.5, -2.0), None));
        } else if valley <= k && k < bike {
            places.push(on_terra("sakura", 6.5, 46.0, (0.0, 44.0), if cid == "power" { Some("wave") } else { None }));
        } else if (bike <= k && k <= launch && cid != "bike") || (cid == "bike" && self.goal("reach")) {
            places.push(on_terra("sakura", 8.0, 142.0, (2.0, 150.0), Some("wave")));
        }
        if cid == "port" {
            if let (Some(p), Some(pad)) = (self.points.get("desk").copied(), self.points.get("pad").copied()) {
                let up = w.planets.get(self.luna).map_or([0.0, 1.0, 0.0], |l| l.up(p));
                places.push(("mikaga", p, up, sub(pad, p), None));
            }
        }
        if cid == "fleet" {
            if let Some(ship) = self.con(w, "interceptor") {
                // 艦橋の中（窓ごしに話す）
                let (r, _) = ship.rigid_fit(None);
                let p = add(madd(cell_world(ship, [5, 1, 19]), col(&r, 1), -ship.size * 0.5), scl(col(&r, 0), ship.size * 0.5));
                places.push(("kensu", p, col(&r, 1), v3::neg(col(&r, 2)), Some("crossed")));
            }
        }
        if cid == "reaccel" && self.deck.is_some() {
            if let Some(booth) = self.con(w, "booth") {
                // 管制室の中（窓ごしに話す）
                let (r, _) = booth.rigid_fit(None);
                let pk = madd(cell_world(booth, space::BOOTH_KINGI), col(&r, 1), -booth.size * 0.5);
                let pd = madd(cell_world(booth, space::BOOTH_DONACHI), col(&r, 1), -booth.size * 0.5);
                let kp = if self.events_has("collapse") { "slump" } else { "smoke" };
                places.push(("kingi", pk, col(&r, 1), col(&r, 0), Some(kp)));
                places.push(("donachi", pd, col(&r, 1), v3::neg(col(&r, 0)), Some("crossed")));
            }
        }
        let ending = self.done() || cid == "depart";
        if ending {
            // エピローグ・クリアのあと：ガイアの発射台の広場に、みんなが半円に並ぶ（カメラモードの間は手をふる）
            let (x0, z0) = sites::LPLAZA;
            let posing = self.flagb("posing");
            let ppos = w.local_player().pos;
            let crew: [(&str, Option<&str>); 10] = [("mikaga", None), ("sakura", Some("wave")), ("kingi", Some("crossed")), ("kensu", None),
                ("sirotsu", Some("crossed")), ("nekosa", None), ("dabai", None), ("rutero", Some("wave")), ("siyama", Some("think")),
                ("donachi", Some("crossed"))];
            for (k, (key, pose)) in crew.iter().enumerate() {
                let a = (-70.0 + 140.0 * k as f64 / (crew.len() - 1) as f64).to_radians();
                let (x, z) = (x0 + a.sin() * 4.5, z0 + 1.0 + a.cos() * 3.0);
                let (p, up) = m.ground(x, z, 0.0);
                let (mut tgt, _) = m.ground(x0, z0 - 4.0, 0.0);
                let mut pose = *pose;
                if posing {
                    tgt = ppos;
                    pose = Some(if k % 2 == 0 { "wave" } else { "cheer" });
                }
                places.push((key, madd(p, up, 0.02), up, sub(tgt, p), pose));
            }
        }
        let Some(mut cast) = w.addon::<CastAddon>("cast") else { return };
        cast.clear(Some("story"));
        for (key, p, up, face, pose) in places {
            cast.place(&reg, key, p, up, face, pose, Some("story"), None, true, None);
        }
    }

    // ------------------------------------------------------------------ 場所の移動（章の一覧・宇宙の章へ）
    fn teleport(&mut self, w: &mut World, cid: &str, player: Option<usize>) {
        let k = player.unwrap_or(w.actor).min(w.players.len().saturating_sub(1));
        w.players[k].seated = None;
        let (p, up) = if matches!(cid, "fleet" | "robot" | "reaccel") && self.deck.is_some() {
            let d = self.deck.clone().unwrap();
            if cid == "reaccel" {
                let (ux, uz) = space::UNIT_AT;
                (d.point(ux - 2.0, uz - 4.0, 1.2), d.col(1))
            } else {
                // fleet：艦橋の前、robot：迎撃艦の甲板（すぐにツバメの操縦席に座る：launch_robot）
                let Some(ship) = self.con(w, "interceptor") else { return };
                let (r, _) = ship.rigid_fit(None);
                let cell = if cid == "fleet" { [6, 1, 8] } else { [6, 1, 4] };
                (madd(cell_world(ship, cell), col(&r, 1), 0.6), col(&r, 1))
            }
        } else {
            let (lx, lz) = sites::LPLAZA;
            let spot: (bool, f64, f64) = match cid {
                "wake" => (false, -1.5, -5.0),
                "valley" => (false, -1.0, 2.0),
                "power" => (false, -2.0, 46.0),
                "openloop" => (false, 16.0, 50.0),
                "control" => (false, -12.5, 59.0),
                "drone" => (false, 6.0, 63.0),
                "factory" => (false, -24.0, 69.0),
                "bike" => (false, -9.0, 99.0),
                "repair" => (false, 0.0, 141.0),
                "launch" => (false, -2.0, 144.0),
                "port" => (true, 0.0, -PADM),
                _ => (false, lx - 1.0, lz - 6.0), // depart・end
            };
            let m = if spot.0 { self.lmap.as_ref() } else { self.map.as_ref() };
            let Some(m) = m else { return };
            m.ground(spot.1, spot.2, 1.2)
        };
        let pl = &mut w.players[k];
        pl.pos = p;
        pl.vel = [0.0; 3];
        pl.frame = crate::core::world::orbit::UNKNOWN; // 月から移っても、月の公転の速さを足さない（放り出されていた。X-113）
        pl.up = up;
    }

    /// 章の始めへ（やり直し・比べるとき用）。それより前の章で済ませることは済ませた状態にする
    pub fn jump(&mut self, w: &mut World, ch: i64) {
        if !self.active {
            return;
        }
        let s = script();
        let ch = ch.clamp(0, s.chapters.len() as i64 - 1) as usize;
        let cid = s.chapter_ids[ch].clone();
        if is_client(w) {
            // 参加者の PC では自分の体を動かすだけ（世界はホストが変える）
            self.teleport(w, &cid, None);
            return;
        }
        if ch > ix("power") {
            if let Some(c) = self.con_mut(w, "power") {
                for d in c.devs.iter_mut().flatten() {
                    if d.def == "valve" {
                        let set = d.state.get("set").and_then(|v| v.as_f64()).filter(|v| *v != 0.0).unwrap_or(0.15);
                        d.state.insert("open".into(), json!(set));
                    }
                    if d.def == "thruster" {
                        d.state.insert("ignite".into(), json!(true));
                    }
                }
            }
            self.st["lights"] = json!(true);
        }
        if ch > ix("valley") {
            self.set_flag("sakura_named", json!(true));
        }
        if ch > ix("factory") {
            self.repair_pipe(w);
            self.remove_role(w, "kdrone");
        }
        if ch >= ix("launch") {
            self.rebuild_ship(w, ch >= ix("port"));
            self.remove_role(w, "cart");
        }
        self.st["done"] = json!(false);
        self.st["events"] = json!([]);
        self.st["log"] = json!([]);
        self.st["movies"] = json!([]);
        if let Some(o) = self.st.as_object_mut() {
            o.remove("moonflight");
            o.remove("flight");
        }
        self.teleport(w, &cid, None);
        self.enter(w, ch, true);
        w.message(&format!("「{}」から始めます", s.chapters[ch].title));
    }

    /// 章ごとのオートセーブ（ワールドのフォルダの chapters/<章の番号>/）
    fn autosave(&mut self, w: &mut World, ch: usize) {
        if is_client(w) || !w.dir.exists() {
            return;
        }
        w.settings.insert("story".into(), self.st.clone());
        if let Err(e) = save_chapter(w, ch) {
            log::error!(target: "story", "章のオートセーブに失敗: {e}");
        }
    }

    /// 章の一覧から、ムービーをもう一度見る
    pub fn replay(&mut self, name: &str) {
        if self.active && script().movies.contains_key(name) {
            if let Some(a) = self.st["movies"].as_array_mut() {
                a.push(json!(name));
            }
        }
    }

    fn repair_pipe(&self, w: &mut World) {
        let Some(fac) = self.con_mut(w, "factory") else { return };
        let cell = sites::FACTORY_CUT;
        if !fac.index.contains_key(&cell) {
            add_cell(fac, cell, "steel", Some(DevIn { name: Some("配管".into()), ..DevIn::new("pipe", 2) }));
        }
    }

    /// ルミナス号を、直して燃料を入れた状態に作り直す（同じ ID。墜落地点か、月の発着場に）
    fn rebuild_ship(&mut self, w: &mut World, on_pad: bool) {
        let id = self.st["ids"]["ship"].as_str().map(String::from);
        if let Some(old) = self.con_id(w, "ship") {
            for pl in w.players.iter_mut() {
                if pl.seated.as_ref().map_or(false, |s| s.0 == old) {
                    pl.seated = None;
                }
            }
            w.constructs.shift_remove(&old);
        }
        let new = if on_pad {
            // 月の上：ブースターはもう切り離した
            self.spawn(w, &sites::ship_voxels(false, false), (0.0, 0.0, 0.0, 0.1), true, "ルミナス号", id.as_deref(), false, false)
        } else {
            self.spawn(w, &sites::ship_voxels(false, true), sites::place("ship"), false, "ルミナス号", id.as_deref(), false, false)
        };
        if let Some(n) = new {
            self.st["ids"]["ship"] = json!(n);
        }
        self.give_program(w);
    }

    // ------------------------------------------------------------------ 話す・触れる（画面から call で呼ぶ）
    /// シナリオの景色の触れる物（端末・写真）を E
    pub fn talk(&mut self, w: &mut World, tag: &str) -> Option<String> {
        if !self.active {
            return None;
        }
        let cid = self.cid();
        match tag {
            "terminal" => {
                if ix(cid) < ix("power") || (cid == "power" && !truthy(&self.st["lights"])) {
                    return Some("古い端末：電気が来ていない。画面は真っ暗だ".into());
                }
                self.set_flag("terminal", json!(true));
                if cid == "power" {
                    self.say(w, sc::MIKAGA, "聞こえる？端末からも話せるんだよ。この基地の機械とは昔からの知り合いみたいなものでどう知り合ったのかは聞かれたら困るんだけど。");
                } else {
                    self.say(w, sc::MIKAGA, "その端末まだ動くんだね。懐かしいなって言いたいけど懐かしいって言うと来たことがあるみたいになるからやめておくね。");
                }
                Some("古い端末が光った".into())
            }
            "rocket" => Some(self.board_rocket(w)),
            "record" => {
                if cid != "port" {
                    return Some("端末：ルナ・ポートの管制の記録".into());
                }
                if !self.flagb("met") {
                    return Some("端末：管制官の認証が要ります（先にミカガに会う）".into());
                }
                if !self.flagb("record") {
                    self.set_flag("record", json!(true));
                    for (who, text) in &script().record_lines {
                        self.say(w, who, text);
                    }
                }
                Some("脱出ポッドの記録を見た".into())
            }
            "photo" => {
                if let Some(a) = self.st["events"].as_array_mut() {
                    a.push(json!("photo"));
                }
                if let Some((who, text)) = script().chapters[ix("factory").min(script().chapters.len() - 1)].events.get("photo") {
                    self.say(w, who, text);
                }
                Some("古い記録写真を見た".into())
            }
            _ => None,
        }
    }

    fn board_rocket(&mut self, w: &mut World) -> String {
        if self.cid() != "depart" {
            return format!("発射台の乗り口：{}", if self.done() { "次の旅を待っている" } else { "まだ使えない" });
        }
        if !(self.goal("talk3") && self.goal("photo")) {
            return "サクラ「まだやで！みんなと話して記念写真撮ってからや！うちまだ目ぇつぶらん準備できてへん！」".into();
        }
        let Some((c, i)) = self.dev(w, "rocket", Some("seat"), None) else { return "ロケットが見つからない".into() };
        let seat = (c.id.clone(), c.cells[i]);
        w.player_mut().seated = Some(seat);
        "ロケットの操縦席に乗りました（座ると発射のカウントダウン）".into()
    }

    /// カメラモードで写真を保存した（画面側から）
    pub fn photo_taken(&mut self) {
        if self.active && self.cid() == "depart" {
            self.set_flag("photo", json!(true));
        }
    }

    /// カメラモードに入った・出た：エピローグの広場のみんなが、カメラ（プレイヤー）の方を向いて手をふる
    pub fn posing(&mut self, w: &mut World, on: bool) {
        if !self.active || !w.has_addon("cast") || !(self.cid() == "depart" || self.done()) {
            return;
        }
        self.set_flag("posing", json!(on));
        self.stage(w);
    }
}

impl StoryAddon {
    /// 話しかけた人の返事（「名前「文」」の形）
    fn npc_line(&mut self, w: &mut World, key: &str) -> Option<String> {
        let cid = self.cid();
        let s = script();
        if cid == "depart" {
            if !self.flag("talked").is_array() {
                self.set_flag("talked", json!([]));
            }
            if let Some(a) = self.st["flags"]["talked"].as_array_mut() {
                if !a.iter().any(|x| x.as_str() == Some(key)) {
                    a.push(json!(key));
                }
            }
            return s.depart_lines.get(key).cloned();
        }
        let done = self.done();
        match key {
            "sakura" => {
                if cid == "valley" && !self.flagb("sakura_named") {
                    self.set_flag("sakura_named", json!(true));
                    // 名付けの場面はムービー（event_movies の sakura）。セリフはそのあとの話
                    self.event("sakura");
                    self.say(w, sc::SAKURA, "ほんでなトワ！この谷の向こうに古い基地があんねんけど落石でふさがってて通られへんねん！うち？うちは見る係！");
                    self.say(w, sc::TOWA, "見てるだけなんだ。");
                    return Some("サクラ「よろしくなトワ！ええ名前やろ！つけたんうちやで！」".into());
                }
                if matches!(cid, "repair" | "launch") {
                    return Some("サクラ「ルミナス号めっちゃかっこええやん！特ダネ写真撮っといたるわ！あっ指写ってもうた！」".into());
                }
                if done {
                    return Some("サクラ「トワ！次の特ダネ待ってるからな！前のはもう三回売ってもうたわ！」".into());
                }
                return Some("サクラ「特ダネってどこに落ちてるんやろなあ。あっトワ！がんばりや！うちも探すんがんばる！」".into());
            }
            "mikaga" => {
                if cid == "port" && !self.flagb("met") {
                    self.set_flag("met", json!(true));
                    self.say(w, sc::MIKAGA, "お茶を淹れたんだけど何杯目かは聞かないでね。待ってる間ってほかにすることがないんだよ。");
                    return Some("ミカガ「わたしの目の色のことは今は置いておいて座って。あなたと同じだって言いたいのはわかるから」".into());
                }
                if done {
                    return Some("ミカガ「行っておいで。今度は見届けるから振り返らなくていいよ。振り返ってもいるけど」".into());
                }
                return None;
            }
            "kensu" if cid == "fleet" => {
                if !self.flagb("kensu") {
                    self.set_flag("kensu", json!(true));
                    self.say(w, sc::KENSU, "迎撃の制御は艦橋の前のコンピューターだ。P で開いて砲塔の向きを決めてくんな。俺に触らせると艦が沈むって評判でね。");
                    self.say(w, sc::KENSU, "撃ち方は任せるぜ。なあに昔も似たような戦場があって似たような止め方をしたもんだ。四十隻ばかり足りなくなったがね。");
                    return Some("ケンス「頼りにしてるぜトワ。艦王さまがこう言うのは生涯で二百回目くれえだ」".into());
                }
                return Some("ケンス「矢印を見な。ミサイルの方を向けば当たる。人生と違って話が早えだろ」".into());
            }
            "kingi" if cid == "reaccel" => {
                if self.events_has("collapse") {
                    return Some("キンギ「悪いのう。ちいと休ませてもらうわ。煙草は持っとくだけじゃけえ見逃せ」".into());
                }
                return Some("キンギ「解体はわしの仕事じゃ。壊すんにも救うんにも使えるとは知らんかったわ。教えといてくれや」".into());
            }
            "donachi" if cid == "reaccel" => return Some("ドナチ「無謀だね。楽譜のない連弾だ。だからぼくの指が熱くなる」".into()),
            _ => {}
        }
        if done {
            let line = match key {
                "kingi" => "キンギ「火ぃつけられんのよ。医者がやかましゅうてのう。くわえるだけなら肺も文句は言わんけえ」",
                "kensu" => "ケンス「艦王さまの新しい伝説ができちまったな。主役はおまえさんだが語るのは俺だ」",
                "sirotsu" => "シロツ「あん時とおんなじやった。撃ち方の止まった瞬間に全部わかったばい。わかったけん泣いたとは内緒やけんね」",
                "nekosa" => "先生「あの計算は合っていました！欣喜雀躍です！ですが半信半疑なのでもう一回確かめてもいいですか？」",
                "dabai" => "ダバイ「あのポッドの設計の癖に見覚えがあるんです。いえなんでもないです。僕の見覚えはだいたい悪い知らせなので」",
                "rutero" => "ルテロ「ありがとうねあたしの都市を取り戻してくれて！作るわよもっとすごいのを次は！泣いてないわよこれは設計に使う水よ！」",
                "siyama" => "シヤマ「家と向き合うよ。「呑気と見える人々も心の底を叩いて見ると、どこか悲しい音がする」というからわたしの家も一度叩いてみる」",
                "donachi" => "ドナチ「守るために飛ぶのも悪くないね。弱い音ほど指に力がいる。火の番に似ているよ」",
                _ => return None,
            };
            return Some(line.into());
        }
        None
    }
}

fn lerp_up(a: V3, b: V3, k: f64) -> V3 {
    let v = add(scl(a, 1.0 - k), scl(b, k));
    let n = norm(v);
    if n > 1e-9 { scl(v, 1.0 / n) } else { b }
}

fn fill_robot(c: &mut Construct) {
    let reg = c.reg.clone();
    for x in c.devs.iter_mut().flatten() {
        let dd = reg.device(&x.def).cloned().unwrap_or(Val::Null);
        if dd.s("type", "") == "tank" {
            let cap = dd.get("params").map_or(800.0, |p| p.f("capacity", 800.0));
            x.state.insert("contents".into(), json!({"fuel": cap}));
        }
        if x.def == "computer" {
            x.state.insert("running".into(), json!(true));
            x.state.remove("error");
        }
    }
}

/// 構築物の格子のセルにブロックを足す（今の位置・向きに合わせて）
fn add_cell(c: &mut Construct, cell: Cell, mat: &str, dev: Option<DevIn>) -> Option<usize> {
    let (r, t0) = c.rigid_fit(None);
    let mut pos = [[0.0; 3]; 8];
    for (k, p) in pos.iter_mut().enumerate() {
        let corner = [(k & 1) as f64, ((k >> 1) & 1) as f64, ((k >> 2) & 1) as f64];
        *p = add(mv(&r, scl(add(f3(cell), corner), c.size)), t0);
    }
    c.add_voxel(cell, mat, dev.as_ref(), &pos)
}

impl Addon for StoryAddon {
    fn name(&self) -> &str {
        "story"
    }
    fn mod_id(&self) -> &str {
        "story"
    }
    fn settings_keys(&self) -> &[&'static str] {
        &["story"]
    }
    crate::addon_any!();

    fn on_load(&mut self, w: &mut World) {
        let Some(st) = w.settings.get("story").filter(|s| s.is_object()).cloned() else { return }; // シナリオのワールドではない（MOD だけ入れた）
        let terra = w.planets.iter().position(|p| p.id == "earth");
        let luna = w.planets.iter().position(|p| p.id == "luna");
        let (lmap, port_ok) = w.addon_ref::<LunaPortAddon>("lunaport").map_or((None, false), |p| (p.map.clone(), p.active));
        let (Some(ti), Some(li), true) = (terra, luna, port_ok) else {
            log::warn!(target: "story", "シナリオにはガイアと月ルナ（とルナ・ポートの MOD）が必要です");
            return;
        };
        self.terra = ti;
        self.luna = li;
        self.active = true;
        let m0 = sites::terra_map(&w.planets[ti], ti, vec![]);
        let cr = sites::terra_craters(&m0);
        self.map = Some(sites::terra_map(&w.planets[ti], ti, cr));
        self.lmap = lmap;
        self.scenes = vec![sites::build_terra(&w.planets[ti], ti)];
        self.deck = w.addon_ref::<AmatsuAddon>("amatsu").filter(|a| a.active).and_then(|a| a.deck.as_ref().map(|d| Deck { c: d.c, r: d.r, top: d.top }));
        self.st = st;
        let defaults = json!({"built": false, "ch": 0, "goals": {}, "ids": {}, "log": [], "n": 0, "dig": 0, "look": 0.0, "rod_t": 0.0,
                              "events": [], "lights": false, "done": false, "ch_t": 0.0, "movies": [], "seen": [], "cnt": {}, "flags": {}});
        if let (Some(o), Some(d)) = (self.st.as_object_mut(), defaults.as_object()) {
            for (k, v) in d {
                if !o.contains_key(k) || o[k].is_null() {
                    o.insert(k.clone(), v.clone());
                }
            }
        }
        self.refresh_points(w);
        let host = !is_client(w);
        if !truthy(&self.st["built"]) && host {
            self.build_world(w);
        } else if host {
            self.ensure_constructs(w);
        }
        if host && truthy(&self.st["built"]) {
            self.prepare_robot(w);
        }
        if host && self.cid() == "repair" && self.con(w, "cart").is_none() && !self.port_attached(w) {
            self.place_cart(w);
        }
        if let Some(mut wp) = w.addon::<WeaponsAddon>("weapons") {
            let q = self.weapon_q.clone();
            wp.listeners.push(Box::new(move |kind: &str, info: &Val| q.borrow_mut().push((kind.to_string(), info.clone()))));
            for role in ["interceptor", "robot", "unit"] {
                if let Some(id) = self.st["ids"][role].as_str() {
                    wp.protected.insert(id.to_string());
                }
            }
        }
        self.fleet_ignore(w);
        self.stage(w);
        w.settings.insert("story".into(), self.st.clone());
    }

    fn on_save(&mut self, w: &mut World) {
        if self.active {
            w.settings.insert("story".into(), self.st.clone());
        }
    }

    fn before_physics(&mut self, w: &mut World, dt: f64) -> HashSet<String> {
        if !self.active || !truthy(&self.st["built"]) {
            return HashSet::new();
        }
        self.st["now"] = json!(w.time);
        self.refresh_points(w);
        let q = std::mem::take(&mut *self.weapon_q.borrow_mut());
        for (kind, info) in q {
            self.on_weapon(w, &kind, &info);
        }
        if self.cid() == "launch" {
            self.moon_flight(w, dt); // 物理の前に（運んでいる船は物理で動かさない）
        }
        let mut anchored = self.anchored_set(w);
        let mf = &self.st["moonflight"];
        if truthy(mf) && !truthy(&mf["done"]) {
            if let Some(id) = self.st["ids"]["ship"].as_str() {
                anchored.insert(id.to_string()); // 月へ運んでいる間は物理で動かさない
            }
        }
        let lights = truthy(&self.st["lights"]);
        if self.lights_on != Some(lights) {
            // 基地の明かり（ライトのまとまり base）
            self.lights_on = Some(lights);
            buildkit::set_light_group(w, "base", lights);
        }
        self.watch_look(w);
        self.watch_rod(w, dt);
        self.watch_crane(w);
        w.time_scale = 1.0;
        if let Some(ch) = self.st.get("autosave_due").and_then(|v| v.as_u64()) {
            if let Some(o) = self.st.as_object_mut() {
                o.remove("autosave_due");
            }
            self.autosave(w, ch as usize);
        }
        self.chapter_tick(w, dt);
        self.t += dt;
        if self.t < CHECK_EVERY {
            return anchored;
        }
        self.t = 0.0;
        let Some(c) = self.chapter() else { return anchored };
        for g in &c.goals {
            if self.goal(&g.id) {
                continue;
            }
            if self.check(w, &g.id) {
                self.st["goals"][&g.id] = json!(true);
                w.message(&format!("◎ 達成：{}", g.text.split('（').next().unwrap_or("")));
                self.goal_done(w, &g.id);
            }
        }
        if c.goals.iter().all(|g| self.goal(&g.id)) {
            self.finish_chapter(w);
            return self.anchored_set(w);
        }
        let ch_t = self.st["ch_t"].as_f64().unwrap_or(0.0);
        for (gid, (who, text)) in &c.hints {
            let hinted = self.st["hinted"].as_array().map_or(false, |a| a.iter().any(|x| x.as_str() == Some(gid)));
            if !self.goal(gid) && !hinted && w.time - ch_t > HINT_AFTER {
                if !self.st["hinted"].is_array() {
                    self.st["hinted"] = json!([]);
                }
                if let Some(a) = self.st["hinted"].as_array_mut() {
                    a.push(json!(gid));
                }
                self.say(w, who, text);
            }
        }
        if c.id == "launch" {
            self.flight_events(w);
        }
        anchored
    }

    fn colliders(&mut self, _w: &World, lo: V3, hi: V3, margin: f64) -> Vec<Collider> {
        scenery::colliders(&self.scenes, "story", lo, hi, margin)
    }
    fn raycast(&mut self, _w: &World, o: V3, d: V3, max_t: f64) -> Option<Hit> {
        scenery::raycast_hit(&self.scenes, "story", o, d, max_t)
    }
    fn push_sphere(&mut self, _w: &World, center: V3, r: f64) -> Vec<Push> {
        scenery::push_sphere_scenes(&self.scenes, "story", center, r)
    }
    fn scenes_mut(&mut self) -> Option<&mut Vec<Scenery>> {
        Some(&mut self.scenes)
    }

    fn item_allowed(&mut self, _w: &World, item: &Item) -> Option<bool> {
        if !self.story_on() {
            return None;
        }
        match item {
            Item::Material(_) => Some(true),
            Item::Device(id) => Some(lookup(&DEVICE_UNLOCK, id).map_or(false, |need| self.ch() >= ix(need))),
        }
    }

    /// リスポーン：今の章の始めの場所へ（構築物はそのまま）
    fn respawn_point(&mut self, w: &mut World, player: usize) -> Option<V3> {
        if !self.active || !truthy(&self.st["built"]) {
            return None;
        }
        let ids = &script().chapter_ids;
        let cid = ids[self.ch().min(ids.len() - 1)].clone();
        self.teleport(w, &cid, Some(player));
        w.players.get(player).map(|p| p.pos)
    }

    fn block_allowed(&mut self, _w: &World, kind: &str) -> Option<bool> {
        if !self.story_on() {
            return None;
        }
        let t = blocks::tables();
        let spec = t.statements.get(kind)?;
        let g = spec.get("group").and_then(|v| v.as_str()).or_else(|| spec.get("orig_cat").and_then(|v| v.as_str()))?;
        let need = lookup(&GROUP_UNLOCK, g)?;
        Some(self.ch() >= ix(need))
    }

    fn blueprints_allowed(&mut self, _w: &World) -> Option<bool> {
        self.story_on().then_some(false)
    }

    fn block_categories(&mut self, _w: &World) -> Option<HashSet<String>> {
        if !self.story_on() {
            return None;
        }
        let ch = self.ch();
        let t = blocks::tables();
        Some(t.categories.iter().map(|c| c.0.to_string()).filter(|c| ch >= ix(lookup(&BLOCK_UNLOCK, c).unwrap_or("wake"))).collect())
    }

    /// プログラム編集のヒントの見本（その章の課題で、まだ済んでいないときだけ）
    fn block_hint(&mut self, _w: &World, blocks_file: &str) -> Option<Val> {
        if !self.active {
            return None;
        }
        use crate::core::newworld::{rod_solution_program, rod_starter_program};
        let cid = self.cid();
        if blocks_file == "kadai.blocks.json" && cid == "control" && !self.goal("rod") {
            let mut sol = rod_starter_program();
            let rf = rod_solution_program();
            let head: Vec<Val> = rf["scripts"][1]["body"].as_array().map(|a| a.iter().take(2).cloned().collect()).unwrap_or_default();
            if let Some(b) = sol["scripts"][1]["body"].as_array_mut() {
                for (k, x) in head.into_iter().enumerate() {
                    b.insert(k, x); // 表示（「課題」）はそのまま
                }
            }
            return Some(sol);
        }
        if blocks_file == "crane.blocks.json" && cid == "openloop" && self.goal("door") && !self.goal("trips") {
            return Some(programs::crane_solution());
        }
        if blocks_file == "intercept.blocks.json" && cid == "fleet" && !self.goal("intercept_prog") {
            return Some(programs::intercept_solution());
        }
        if blocks_file == "reaccel.blocks.json" && cid == "reaccel" && !self.goal("navi") {
            return self.target_point().map(programs::reaccel_solution);
        }
        None
    }

    fn on_scenery_talk(&mut self, _w: &mut World, place: &str, tag: &str) -> Option<String> {
        if !self.active || place != "lunaport" || tag != "desk" {
            return None;
        }
        (self.cid() == "port" && !self.flagb("met")).then(|| "受付「管制官のミカガならそこにいますよ。朝から何を言って迎えるか三回も相談されました」".to_string())
    }

    fn on_npc_talk(&mut self, w: &mut World, key: &str) -> Option<String> {
        if !self.active {
            return None;
        }
        let n0 = self.st["n"].as_i64().unwrap_or(0);
        let msg = self.npc_line(w, key)?;
        if let Some((who, text)) = split_reply(&msg) {
            let (who, text) = (who.to_string(), text.to_string());
            self.reply(w, &who, &text, n0);
        }
        Some(msg)
    }

    fn on_dig(&mut self, w: &mut World, hit: &Hit, _resource: &str) {
        if !self.active {
            return;
        }
        let cid = self.cid();
        if cid == "valley" {
            let n = self.st["dig"].as_i64().unwrap_or(0) + 1;
            self.st["dig"] = json!(n);
        }
        if cid == "factory" || (cid != "end" && ix(cid) > ix("factory")) {
            let p = hit.point;
            for (key, res, cnt) in [("quarry_ore", "ore", "dig_ore"), ("quarry_sulfur", "sulfur", "dig_sulfur")] {
                let Some(q) = self.points.get(key).copied() else { continue };
                if v3::dist(p, q) < sites::QUARRY_R + 2.0 {
                    let name = w.registry.res_name(res);
                    let inv = &mut w.player_mut().inventory;
                    let have = inv.get(res).copied().unwrap_or(0.0) + 20.0;
                    inv.insert(res.to_string(), have);
                    self.inc(cnt);
                    w.message(&format!("{name} +20（所持 {have:.0}）"));
                }
            }
        }
    }

    fn interact_device(&mut self, w: &mut World, cid: &str, i: usize) -> Option<String> {
        if !self.active || self.st["ids"]["factory"].as_str() != Some(cid) {
            return None;
        }
        let c = w.constructs.get(cid)?;
        let def = dev_def(c, i)?.to_string();
        let dtype = c.reg.device(&def).map(|d| d.s("type", "").to_string()).unwrap_or_default();
        let reg = w.registry.clone();
        match def.as_str() {
            "refiner" => {
                let mut moved = vec![];
                let mut take: Vec<(String, f64)> = vec![];
                {
                    let inv = &mut w.player_mut().inventory;
                    for k in ["ore", "sulfur"] {
                        if let Some(amt) = inv.shift_remove(k) {
                            if amt != 0.0 {
                                take.push((k.to_string(), amt));
                            }
                        }
                    }
                }
                let state = &mut w.constructs.get_mut(cid)?.devs[i].as_mut()?.state;
                let store = crate::util::val::obj_mut(state, "store");
                for (k, amt) in &take {
                    let v = store.get(k).and_then(|x| x.as_f64()).unwrap_or(0.0) + amt;
                    store.insert(k.clone(), json!(v));
                    moved.push(format!("{} {amt:.0}", reg.res_name(k)));
                }
                if !moved.is_empty() {
                    self.set_flag("loaded", json!(true));
                    return Some(format!("精錬機に入れました：{}", moved.join("、")));
                }
                let now: Vec<String> = store.iter().filter_map(|(k, v)| v.as_f64().filter(|v| *v >= 0.5).map(|v| format!("{} {v:.0}", reg.res_name(k)))).collect();
                let now = if now.is_empty() { "空".to_string() } else { now.join("、") };
                Some(format!("精錬機：{now}（採掘場で掘った物を持って E で入れます）"))
            }
            "fabricator" => {
                let state = &mut w.constructs.get_mut(cid)?.devs[i].as_mut()?.state;
                let store = crate::util::val::obj_mut(state, "store");
                let n = store.get("parts").and_then(|x| x.as_f64()).unwrap_or(0.0);
                if n >= 1.0 {
                    store.insert("parts".into(), json!(0.0));
                    let inv = &mut w.player_mut().inventory;
                    let have = inv.get("parts").copied().unwrap_or(0.0);
                    inv.insert("parts".into(), have + n);
                    if n >= 4.0 {
                        self.set_flag("parts_taken", json!(true));
                    }
                    return Some(format!("機械部品 {n:.0} を受け取りました"));
                }
                Some("加工機：鉄が届くと機械部品を作ります（精錬機の鉄は配管で流れてきます）".into())
            }
            _ if dtype == "tank" => {
                let fuel = fuel_of(dev_state(w.constructs.get(cid)?, i));
                Some(format!("燃料タンク：燃料 {fuel:.0}（燃料のバルブを開けると、精錬機からたまります）"))
            }
            _ => None,
        }
    }

    /// ルミナス号の下の四隅の推進機・作業台の推進モジュールは、向きを上向きにそろえる
    fn on_device_placed(&mut self, w: &mut World, cid: &str, i: usize) {
        if !self.active {
            return;
        }
        let ship = self.st["ids"]["ship"].as_str() == Some(cid);
        let unit = self.st["ids"]["unit"].as_str() == Some(cid);
        let Some(c) = w.constructs.get_mut(cid) else { return };
        let cell = c.cells.get(i).copied();
        let Some(d) = c.devs.get_mut(i).and_then(|d| d.as_mut()) else { return };
        let fix = (ship && d.def == "thruster" && cell.map_or(false, |x| sites::SHIP_THRUSTERS.contains(&x))) || (unit && d.def == "rocket_module");
        if fix && d.dir != 2 {
            d.dir = 2;
            c.rebuild();
            w.message("ミカガ「向きは合わせておいたよ。置いてくれただけで満点だからね」");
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
        let s0 = || args.first().and_then(|a| a.as_str()).unwrap_or("").to_string();
        match path {
            "talk" => Some(self.talk(w, &s0()).map(Val::String).unwrap_or(Val::Null)),
            "replied" => Some(json!(self.replied(&s0()))),
            "movie_done" => {
                self.movie_done(&s0());
                Some(Val::Null)
            }
            "choose" => {
                self.choose(w, &s0());
                Some(Val::Null)
            }
            "credits_done" => {
                self.credits_done(w);
                Some(Val::Null)
            }
            "photo_taken" => {
                self.photo_taken();
                Some(Val::Null)
            }
            "posing" => {
                self.posing(w, args.first().map_or(false, truthy));
                Some(Val::Null)
            }
            "jump" => {
                self.jump(w, args.first().and_then(|a| a.as_i64()).unwrap_or(0));
                Some(Val::Null)
            }
            "replay" => {
                self.replay(&s0());
                Some(Val::Null)
            }
            "progress" => Some(json!(self.progress(w, &s0()))),
            _ => None,
        }
    }
}

// ---------------------------------------------------------------------------
// 章のオートセーブ：章の始めのワールド（world.json など）と scripts/ を chapters/<番号>/ にとっておき、
// 章の一覧（J）の「保存から」で戻す（ワールドを読み込み直す）。
// ---------------------------------------------------------------------------
pub const CHAPTER_DIR: &str = "chapters";

fn copy_dir(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for e in std::fs::read_dir(src)? {
        let e = e?;
        let to = dst.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy_dir(&e.path(), &to)?;
        } else {
            std::fs::copy(e.path(), to)?;
        }
    }
    Ok(())
}

/// 今のワールドを章 ch の始めとして保存する。中身を集めるところまでここで行い、書き出しは裏で進める（遊んでいる画面を止めない）
pub fn save_chapter(w: &mut World, ch: usize) -> Result<(), String> {
    crate::util::bg::wait();
    let base = w.dir.join(CHAPTER_DIR);
    let d = base.join(format!("{ch:02}"));
    let tmp = base.join(format!("{ch:02}.tmp"));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    let snap = w.snapshot(true);
    let sd = w.dir.join("scripts");
    if sd.exists() {
        copy_dir(&sd, &tmp.join("scripts")).map_err(|e| e.to_string())?;
    }
    let s = script();
    let saved = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
    let id = s.chapters.get(ch).map_or("", |c| c.id.as_str());
    crate::util::bg::run(move || {
        if let Err(e) = write_chapter(snap, ch, id, saved, &tmp, &d) {
            log::error!(target: "story", "章のオートセーブに失敗: {e}");
        }
    });
    Ok(())
}

/// 集めた中身を tmp に書いてから、章のフォルダ d と置き換える（途中で落ちても前の物が残る）
fn write_chapter(snap: Vec<(String, Val)>, ch: usize, id: &str, saved: f64, tmp: &Path, d: &Path) -> Result<(), String> {
    for (fname, data) in snap {
        std::fs::write(tmp.join(&fname), serde_json::to_string(&data).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    }
    std::fs::write(tmp.join("info.json"), json!({"ch": ch, "id": id, "saved": saved}).to_string()).map_err(|e| e.to_string())?;
    // 書いた直後のファイルをウイルス対策などが開いていると、置き換えを断られる：少し待ってやり直す
    let mut n = 0;
    loop {
        let r = if d.exists() { std::fs::remove_dir_all(d) } else { Ok(()) }.and_then(|_| std::fs::rename(tmp, d));
        match r {
            Ok(()) => break,
            Err(_) if n >= 50 => {
                // それでも断られるなら、中身を上から写す（古い保存だけが残るよりよい）
                copy_dir(tmp, d).map_err(|e| e.to_string())?;
                let _ = std::fs::remove_dir_all(tmp);
                break;
            }
            Err(_) => {
                n += 1;
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
    }
    log::info!(target: "story", "章のオートセーブ: {}", d.display());
    Ok(())
}

/// {章の番号: 保存した時刻}
pub fn chapter_saves(world_dir: &Path) -> std::collections::BTreeMap<usize, f64> {
    crate::util::bg::wait(); // 書いている途中の物も数える
    let mut out = std::collections::BTreeMap::new();
    let Ok(rd) = std::fs::read_dir(world_dir.join(CHAPTER_DIR)) else { return out };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let Ok(n) = name.parse::<usize>() else { continue };
        if !name.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        if let Ok(v) = crate::util::val::read_json(&e.path().join("info.json")) {
            out.insert(n, v.f("saved", 0.0));
        }
    }
    out
}

/// 章のオートセーブをワールドのフォルダに戻す（読み込み直すのは画面側）。戻す前のファイルは chapters/_before/ に
pub fn restore_chapter(world_dir: &Path, ch: usize) -> Result<(), String> {
    crate::util::bg::wait();
    let src = world_dir.join(CHAPTER_DIR).join(format!("{ch:02}"));
    if !src.join("info.json").exists() {
        return Err(format!("章 {ch} のオートセーブがありません"));
    }
    let bak = world_dir.join(CHAPTER_DIR).join("_before");
    let _ = std::fs::remove_dir_all(&bak);
    std::fs::create_dir_all(&bak).map_err(|e| e.to_string())?;
    let files: Vec<PathBuf> = std::fs::read_dir(&src).map_err(|e| e.to_string())?.flatten().map(|e| e.path())
        .filter(|p| p.extension().map_or(false, |x| x == "json") && p.file_name().map_or(false, |n| n != "info.json")).collect();
    for f in &files {
        let name = f.file_name().unwrap();
        let cur = world_dir.join(name);
        if cur.exists() {
            let _ = std::fs::copy(&cur, bak.join(name));
        }
    }
    for f in &files {
        std::fs::copy(f, world_dir.join(f.file_name().unwrap())).map_err(|e| e.to_string())?;
    }
    if src.join("scripts").exists() {
        copy_dir(&src.join("scripts"), &world_dir.join("scripts")).map_err(|e| e.to_string())?;
    }
    log::info!(target: "story", "章 {ch} のオートセーブに戻しました: {}", world_dir.display());
    Ok(())
}
