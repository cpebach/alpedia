//! 登場人物の MOD（前の mods/soredemo_cast/code）：ストーリー vol.1 の 13 人の見た目（players/cast.json）と、人物（NPC）を立たせる仕組み。
//!
//! 人物は保存しない（置いた MOD がワールドを読み込むたびに置き直す）。マルチプレイではホストが送る。
//!
//! ```ignore
//! let mut cast = world.addon::<CastAddon>("cast").unwrap();   // ほかの MOD の口の中なら（自分以外は借りられる）
//! cast.place(&reg, "sakura", 足元, 上向き, 向き, Some("wave"), Some("story"), None, true, None);
//! cast.walk_to("donachi", 目的地の足元, 1.4);
//! cast.remove("sakura"); cast.clear(Some("story"));
//! ```
//! 名前で呼ぶなら `world.call_addon("cast", "place", &[json!({"key": .., "feet": [..], "up": [..], "face": [..], "pose": .., "owner": .., "label": ..})])`
//! （ほか "walk_to"・"set_pose"・"face"・"remove"・"clear"・"talk"）。
//! ポーズ：None（立つ）・"wave"・"crossed"・"salute"・"think"・"slump"・"point"・"smoke"・"bow"・"cheer"。
//! 話しかけられたら（E）各 MOD の `on_npc_talk(world, key)` が呼ばれる。描くのは VRM の見た目 MOD（skinmodel）の体。

pub mod client;
pub mod poses;

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use indexmap::IndexMap;

use crate::core::hooks::{Addon, AddonRef, Hit};
use crate::core::registry::Registry;
use crate::core::world::World;
use crate::util::v3::{self, V3};
use crate::util::val::{as_v3, json, v3_val};
use crate::util::{Val, ValExt};

/// 話しかけたときの決まった返事
pub fn line_of(key: &str) -> Option<&'static str> {
    Some(match key {
        "towa" => "トワ「なに」",
        "mikaga" => "ミカガ「なあに？答えなら持ってないけど質問なら預かれるよ。返すときに少し形が変わってたらごめんね」",
        "nemuri" => "ネムリ「面会の予定は入っていないはずだ。議題があるなら書面で出してくれ。無いなら無いで五分だけ聞こう」",
        "sakura" => "サクラ「特ダネのにおいがするで！なあなんか面白いことあった？ない？ほな今から起こそか！」",
        "siyama" => "シヤマ「縁談なら留守だと言ってくれ。なんだきみか。「吾輩は猫である。名前はまだ無い」と名乗るところだったよ」",
        "sirotsu" => "シロツ「おっ元気しとうね！飯は食うたとね？食うとらんなら食いながら話すばい！」",
        "kensu" => "ケンス「艦王さまに何か用かい？伝説なら長えのと短えのがあるが短えほうでも日が暮れるぜ」",
        "kingi" => "キンギ「火ぃ持っとらんか。冗談じゃ。半分はの」",
        "donachi" => "ドナチ「静かに。いま頭の中で緩やかな楽章が燃えているところなんだ。きみも薪にどうだい」",
        "nekosa" => "先生「あっすみません一心不乱に計算の見直しをしていました！わたしに用ですか？青天の霹靂です！」",
        "dabai" => "ダバイ「何か手伝いましょうか。僕が触ると一度壊れますが直すところまで込みで慣れてます」",
        "rutero" => "ルテロ「聞きたいのねあたしの設計の話を！話すわよ三日三晩！寝ないでよ途中で！寝たら泣くわよ！」",
        "omiku" => "オミク「記録には残さなくていい。どうせ誰かが覚えている」",
        _ => return None,
    })
}

fn unit(v: V3) -> V3 {
    let n = v3::norm(v);
    if n > 1e-9 {
        v3::scl(v, 1.0 / n)
    } else {
        v
    }
}

fn valid_pose(p: Option<&str>) -> Option<String> {
    p.filter(|p| poses::pose(p).is_some()).map(|s| s.to_string())
}

/// 人物 1 人（VRM の体がプレイヤーと同じように読めるように、プレイヤーと同じ名前の項目を持つ）
#[derive(Clone, Debug)]
pub struct Npc {
    pub key: String,
    pub defn: Val,
    pub owner: Option<String>,
    pub label: String,
    pub talkable: bool,
    pub radius: f64,
    pub height: f64,
    pub up: V3,
    pub pos: V3,
    pub vel: V3,
    pub face_dir: V3,
    pub look_fwd: V3,
    /// ポーズ（None は立つ）
    pub emote: Option<String>,
    pub emote_t0: f64,
    /// 歩く先（体の中心）
    pub target: Option<V3>,
    pub speed: f64,
}

impl Npc {
    #[allow(clippy::too_many_arguments)]
    pub fn new(key: &str, defn: Val, feet: V3, up: V3, face: V3, pose: Option<String>, owner: Option<String>, label: &str, talk: bool) -> Npc {
        let radius = defn.f("radius", 0.3);
        let height = defn.f("height", 1.7);
        let up = unit(up);
        let fd = unit(v3::madd(face, up, -v3::dot(face, up)));
        Npc { key: key.into(), defn, owner, label: label.into(), talkable: talk, radius, height, up, pos: v3::madd(feet, up, radius),
              vel: [0.0; 3], face_dir: fd, look_fwd: fd, emote: pose, emote_t0: 0.0, target: None, speed: 1.3 }
    }
    pub fn feet(&self) -> V3 {
        v3::madd(self.pos, self.up, -self.radius)
    }
    pub fn def_id(&self) -> &str {
        self.defn.s("id", "")
    }
    pub fn to_val(&self) -> Val {
        json!({"key": self.key, "def": self.def_id(), "feet": v3_val(self.feet()), "up": v3_val(self.up), "face": v3_val(self.face_dir),
               "pose": self.emote, "label": self.label, "talk": self.talkable, "vel": v3_val(self.vel)})
    }
}

/// ワールド側：人物の置き場所・向き・ポーズ・歩く先、話しかけたときの処理
#[derive(Default)]
pub struct CastAddon {
    pub npcs: IndexMap<String, Npc>,
}

impl CastAddon {
    pub fn new() -> CastAddon {
        CastAddon::default()
    }

    /// 人物を置く（見た目の定義 def_id、無ければ key）。定義が無ければ None
    #[allow(clippy::too_many_arguments)]
    pub fn place(&mut self, reg: &Registry, key: &str, feet: V3, up: V3, face: V3, pose: Option<&str>, owner: Option<&str>,
                 label: Option<&str>, talk: bool, def_id: Option<&str>) -> Option<&Npc> {
        let did = def_id.unwrap_or(key);
        let Some(defn) = reg.get("players", did).cloned() else {
            log::warn!(target: "cast", "人物 '{did}' の見た目の定義がありません");
            return None;
        };
        let label = label.map(|s| s.to_string()).unwrap_or_else(|| defn.s("name", key).to_string());
        let n = Npc::new(key, defn, feet, up, face, valid_pose(pose), owner.map(String::from), &label, talk);
        self.npcs.insert(key.into(), n);
        self.npcs.get(key)
    }

    pub fn set_pose(&mut self, key: &str, pose: Option<&str>) {
        if let Some(n) = self.npcs.get_mut(key) {
            n.emote = valid_pose(pose);
        }
    }

    /// 点 point の方を向く
    pub fn face(&mut self, key: &str, point: V3) {
        if let Some(n) = self.npcs.get_mut(key) {
            let d = v3::sub(point, n.pos);
            let d = v3::madd(d, n.up, -v3::dot(d, n.up));
            if v3::norm(d) > 1e-6 {
                n.face_dir = unit(d);
                n.look_fwd = n.face_dir;
            }
        }
    }

    pub fn walk_to(&mut self, key: &str, feet: V3, speed: f64) {
        if let Some(n) = self.npcs.get_mut(key) {
            n.target = Some(v3::madd(feet, n.up, n.radius));
            n.speed = speed;
        }
    }

    pub fn remove(&mut self, key: &str) {
        self.npcs.shift_remove(key);
    }

    pub fn clear(&mut self, owner: Option<&str>) {
        self.npcs.retain(|_, n| !(owner.is_none() || n.owner.as_deref() == owner));
    }

    /// pos から radius m 以内の人物 [(距離, key)]（近い順）
    pub fn near(&self, pos: V3, radius: f64) -> Vec<(f64, String)> {
        let mut out: Vec<(f64, String)> = self.npcs.values().map(|n| (v3::dist(n.pos, pos), n.key.clone())).filter(|x| x.0 <= radius).collect();
        out.sort_by(|a, b| a.0.total_cmp(&b.0));
        out
    }

    /// 話しかける：ほかの MOD の on_npc_talk が先。無ければ決まった返事
    pub fn talk(&mut self, world: &mut World, key: &str) -> Option<String> {
        let n = self.npcs.get(key).filter(|n| n.talkable)?;
        let label = n.label.clone();
        if let Some(m) = world.ask_addons(|a, w| a.on_npc_talk(w, key)) {
            return Some(m);
        }
        Some(line_of(key).map(String::from).unwrap_or_else(|| format!("{label}「なに」")))
    }
}

/// 光線 o + t d（d は単位）とカプセル（線分 a-b・半径 r）の最初の交わり
pub fn ray_capsule(o: V3, d: V3, a: V3, b: V3, r: f64, max_t: f64) -> Option<f64> {
    let mut best: Option<f64> = None;
    for k in 0..9 {
        // 線分を点で近似（人物の大きさなら十分）
        let c = v3::lerp(a, b, k as f64 / 8.0);
        let oc = v3::sub(o, c);
        let bq = v3::dot(oc, d);
        let cq = v3::dot(oc, oc) - r * r;
        let disc = bq * bq - cq;
        if disc < 0.0 {
            continue;
        }
        let t = -bq - disc.sqrt();
        if (0.0..=max_t).contains(&t) && best.map_or(true, |b| t < b) {
            best = Some(t);
        }
    }
    best
}

impl Addon for CastAddon {
    fn name(&self) -> &str {
        "cast"
    }
    fn mod_id(&self) -> &str {
        "soredemo_cast"
    }
    crate::addon_any!();

    /// 月にいる人物は、月の公転といっしょに動く（動かさないと、月が毎秒 260 m ほどで離れていく）
    fn on_orbit(&mut self, moved: &dyn Fn(V3) -> V3) {
        for n in self.npcs.values_mut() {
            let p = moved(n.pos);
            n.target = n.target.map(|t| v3::add(t, v3::sub(p, n.pos)));
            n.pos = p;
        }
    }

    /// 毎ティック：歩く
    fn before_physics(&mut self, _world: &mut World, dt: f64) -> HashSet<String> {
        for n in self.npcs.values_mut() {
            let Some(tg) = n.target else {
                n.vel = [0.0; 3];
                continue;
            };
            let d = v3::sub(tg, n.pos);
            let d = v3::madd(d, n.up, -v3::dot(d, n.up));
            let l = v3::norm(d);
            if l < 0.05 {
                n.target = None;
                n.vel = [0.0; 3];
                continue;
            }
            let step = l.min(n.speed * dt);
            let u = v3::scl(d, 1.0 / l);
            n.vel = v3::scl(u, n.speed);
            n.pos = v3::madd(n.pos, u, step);
            n.face_dir = u;
            n.look_fwd = u;
        }
        HashSet::new()
    }

    /// 視線が人物（縦長のカプセル）に当たるか
    fn raycast(&mut self, _world: &World, o: V3, d: V3, max_t: f64) -> Option<Hit> {
        let mut best: Option<Hit> = None;
        for n in self.npcs.values() {
            let a = v3::madd(n.feet(), n.up, 0.3);
            let b = v3::madd(n.feet(), n.up, n.height - 0.25);
            if let Some(t) = ray_capsule(o, d, a, b, 0.35, max_t) {
                if best.as_ref().map_or(true, |h| t < h.t) {
                    best = Some(Hit { kind: "npc".into(), t, point: v3::madd(o, d, t), normal: v3::neg(d), addon: Some(n.key.clone()),
                                      extra: json!({"key": n.key, "placeable": false}), ..Default::default() });
                }
            }
        }
        best
    }

    fn net_state(&mut self, _world: &World) -> Option<Val> {
        Some(json!({"npcs": self.npcs.values().map(|n| n.to_val()).collect::<Vec<_>>()}))
    }

    fn net_apply(&mut self, world: &mut World, state: &Val) {
        if !state.is_object() {
            return;
        }
        let mut keep = IndexMap::new();
        for d in state.list("npcs") {
            let key = d.s("key", "").to_string();
            let def = d.s("def", "").to_string();
            let feet = d.get("feet").and_then(as_v3).unwrap_or([0.0; 3]);
            let up = d.get("up").and_then(as_v3).unwrap_or([0.0, 1.0, 0.0]);
            let face = d.get("face").and_then(as_v3).unwrap_or([0.0, 0.0, 1.0]);
            let pose = d.get("pose").and_then(|p| p.as_str()).map(String::from);
            let mut n = match self.npcs.shift_remove(&key) {
                Some(mut n) if n.def_id() == def => {
                    n.up = unit(up);
                    n.pos = v3::madd(feet, n.up, n.radius);
                    n.face_dir = unit(face);
                    n.look_fwd = n.face_dir;
                    n.emote = pose;
                    n
                }
                _ => {
                    let Some(defn) = world.registry.get("players", &def).cloned() else { continue };
                    Npc::new(&key, defn, feet, up, face, pose, None, d.s("label", &key), d.b("talk", true))
                }
            };
            n.vel = d.get("vel").and_then(as_v3).unwrap_or([0.0; 3]);
            keep.insert(key, n);
        }
        self.npcs = keep;
    }

    fn call(&mut self, world: &mut World, path: &str, args: &[Val]) -> Option<Val> {
        let a0 = args.first().cloned().unwrap_or(Val::Null);
        let key = a0.as_str().map(String::from).unwrap_or_else(|| a0.s("key", "").to_string());
        match path {
            "talk" => Some(self.talk(world, &key).map(Val::String).unwrap_or(Val::Null)),
            "place" => {
                let v3o = |k: &str, d: V3| a0.get(k).and_then(as_v3).unwrap_or(d);
                let reg = world.registry.clone();
                let ok = self.place(&reg, &key, v3o("feet", [0.0; 3]), v3o("up", [0.0, 1.0, 0.0]), v3o("face", [0.0, 0.0, 1.0]),
                                    a0.get("pose").and_then(|p| p.as_str()), a0.get("owner").and_then(|p| p.as_str()),
                                    a0.get("label").and_then(|p| p.as_str()), a0.b("talk", true), a0.get("def").and_then(|p| p.as_str()))
                    .is_some();
                Some(Val::Bool(ok))
            }
            "set_pose" => {
                let p = args.get(1).and_then(|p| p.as_str()).map(String::from);
                self.set_pose(&key, p.as_deref());
                Some(Val::Null)
            }
            "face" => {
                self.face(&key, args.get(1).and_then(as_v3)?);
                Some(Val::Null)
            }
            "walk_to" => {
                self.walk_to(&key, args.get(1).and_then(as_v3)?, args.get(2).and_then(crate::util::val::as_f64).unwrap_or(1.3));
                Some(Val::Null)
            }
            "remove" => {
                self.remove(&key);
                Some(Val::Null)
            }
            "clear" => {
                self.clear(a0.as_str());
                Some(Val::Null)
            }
            _ => None,
        }
    }
}

pub fn world_addon() -> Result<AddonRef, String> {
    Ok(Rc::new(RefCell::new(CastAddon::new())))
}
