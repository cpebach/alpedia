//! ワールド：プレイヤー・出てくる場所・保存・メッセージ。担当：ワールド。

use std::collections::HashSet;


use super::{write_json, World};
use crate::core::player::Player;
use crate::util::v3::{self, V3};
use crate::util::{Dict, Val};

/// 出現地点：まわりの地面のいちばん高い所からこの高さ（m）の空中（A-46：60 m では低すぎた）
pub const SPAWN_AIR: f64 = 500.0;
/// 出現地点のまわりの地面を調べる半径（m）
pub const SPAWN_LOOK: f64 = 30.0;
/// メッセージは 8 個まで
pub const MSG_MAX: usize = 8;

impl World {
    /// プレイヤーの見た目の定義。無ければ（MOD を外したなど）宇宙飛行士
    pub fn player_def(&self, def_id: &str) -> Val {
        let id = if def_id.is_empty() { "default" } else { def_id };
        if let Some(d) = self.registry.get("players", id) {
            return d.clone();
        }
        log::warn!(target: "world", "プレイヤーの見た目 '{def_id}' の定義が無いので、宇宙飛行士にします");
        self.registry.get("players", "default").cloned().unwrap_or_else(super::load::default_player_def)
    }

    /// プレイヤーを作る（pos が無ければ最初の出現地点）
    pub fn make_player(&self, def_id: &str, pos: Option<V3>) -> Player {
        let p = pos.unwrap_or_else(|| self.default_spawn());
        Player::new(self.player_def(def_id), p)
    }

    /// いちばん近いプレイヤーまでの距離
    pub fn player_distance(&self, x: V3) -> f64 {
        self.players.iter().map(|p| v3::dist(x, p.pos)).fold(f64::INFINITY, f64::min)
    }

    /// 座っている人の押しているキー（この PC の人は world.input_keys）
    pub fn player_keys(&self, k: usize) -> &HashSet<String> {
        if k == 0 { &self.input_keys } else { &self.players[k].input_keys }
    }

    /// 構築物 cid の操縦席に座っている人が押しているキー
    pub fn keys_for(&self, cid: &str) -> HashSet<String> {
        let mut out = HashSet::new();
        for (k, p) in self.players.iter().enumerate() {
            if p.seated.as_ref().map_or(false, |s| s.0 == cid) {
                out.extend(self.player_keys(k).iter().cloned());
            }
        }
        out
    }

    /// リスポーン：休んだベッド・自宅など（MOD が決める）か最初の出現地点へ戻る。player が無ければ今の操作の主
    pub fn respawn(&mut self, player: Option<usize>) {
        let k = player.unwrap_or(self.actor).min(self.players.len() - 1);
        // 休んだベッド（A-31）。無ければ MOD（自宅など）
        let mut pos = crate::core::bedlift::bed_point(self, k);
        if pos.is_none() {
            pos = self.ask_addons(|a, w| a.respawn_point(w, k));
        }
        let pos = pos.unwrap_or_else(|| self.default_spawn());
        let pl = self.nearest_planet(pos);
        let up = pl.map(|i| self.planets[i].up(pos));
        {
            let p = &mut self.players[k];
            p.seated = None;
            p.jetpack = false;
            p.pos = pos;
            p.vel = [0.0; 3];
            p.frame = crate::core::world::orbit::UNKNOWN; // 月から離れても、月の公転の速さを足さない（X-113）
            if let Some(u) = up {
                p.up = u;
            }
        }
        let mut msgs = vec![];
        self.each_addon(|a, w| {
            if let Some(m) = a.on_respawn(w, k) {
                if !m.is_empty() {
                    msgs.push(m);
                }
            }
        });
        let tail = if msgs.is_empty() { String::new() } else { format!("：{}", msgs.join(" ")) };
        self.as_player(k, |w| w.message(&format!("リスポーンしました{tail}")));
    }

    /// 最初の出現地点：最初の惑星の北極（+Y）のまわり SPAWN_LOOK m の地面のいちばん高い所から SPAWN_AIR m 上の空中
    /// （A-39：深い地中の穴に出ることがあった）
    pub fn default_spawn(&self) -> V3 {
        let Some(p) = self.planets.first() else { return [0.0; 3] };
        let a = SPAWN_LOOK / p.radius.max(1.0);
        let mut dv = vec![[0.0, 1.0, 0.0]];
        for k in 0..12 {
            let t = k as f64 * std::f64::consts::TAU / 12.0;
            for f in [0.5, 1.0] {
                dv.push([(a * f).sin() * t.cos(), (a * f).cos(), (a * f).sin() * t.sin()]);
            }
        }
        let r = p.surface_radius(&dv).into_iter().fold(f64::MIN, f64::max);
        let c = p.center;
        [c[0], c[1] + (r + SPAWN_AIR), c[2]]
    }

    /// 保存する中身（ファイル名 → JSON）。保存と、マルチプレイの参加者へ送るのに使う。
    /// for_save：ディスクに書くとき。MOD が近づくと置き直す手を加えていない構築物（MOD の save_skip）は入れず、
    /// world.json に一覧用の要約（summary）を書く（A-25）
    pub fn snapshot(&mut self, for_save: bool) -> Vec<(String, Val)> {
        self.settings.insert("time".into(), crate::util::val::num(self.time));
        self.settings.insert("format".into(), Val::from(crate::core::savefmt::FORMAT));
        self.each_addon(|a, w| a.on_save(w));
        let pls: Vec<Val> = self.planets.iter().map(|pl| {
            let mut d = pl.to_save();
            if crate::util::val::truthy(&pl.defn_override) {
                if let Val::Object(o) = &mut d {
                    o.insert("override".into(), pl.defn_override.clone());
                }
            }
            d
        }).collect();
        self.settings.insert("planets".into(), Val::Array(pls));
        let mut skip: HashSet<String> = HashSet::new();
        if for_save {
            self.each_addon(|a, w| skip.extend(a.save_skip(w)));
        }
        let keep: Vec<&String> = self.constructs.keys().filter(|k| !skip.contains(*k)).collect();
        // 構築物の中身は大きいので、いくつかのスレッドで分けて集める（画面が止まる時間を短く）
        let cs: Vec<&crate::core::construct::Construct> = keep.iter().map(|k| &self.constructs[*k]).collect();
        let (cl, sl): (Vec<Val>, Vec<Val>) = crate::util::bg::par_map(&cs, |c| (c.to_save(), c.spawn_save())).into_iter().unzip();
        let sp: Dict = keep.iter().map(|k| (*k).clone()).zip(sl).collect();
        if for_save {
            // 一覧（ワールドの選択）用の要約：constructs.json を開かずに出せるように
            self.settings.insert("summary".into(), serde_json::json!({"constructs": keep.len()}));
        }
        vec![
            ("world.json".into(), Val::Object(self.settings.clone())),
            ("constructs.json".into(), Val::Array(cl)),
            ("spawn.json".into(), Val::Object(sp)),
            ("player.json".into(), self.players[0].to_save()),
            ("mods.json".into(), serde_json::json!({"enabled": self.mods})),
        ]
    }

    /// 保存する（参加者は保存しない）
    pub fn save(&mut self) {
        if let Some(n) = &self.net {
            if !n.can_save() {
                self.message("保存はホストが行います（ワールドはホストの PC にあります）");
                return;
            }
        }
        crate::util::bg::wait(); // 裏で書いている途中のオートセーブがあれば、終わってから
        let snap = self.snapshot(true);
        let mut ok = true;
        for (f, d) in &snap {
            if let Err(e) = write_json(&self.dir.join(f), d) {
                log::error!(target: "world", "保存に失敗: {e}");
                ok = false;
            }
        }
        // 参加した人の状態（players.json）
        if let Some(mut n) = self.net.take() {
            n.save_extra(self);
            self.net = Some(n);
        }
        if ok {
            log::info!(target: "world", "保存しました: {}", self.dir.display());
            self.message("保存しました");
        } else {
            self.message("保存に失敗しました（ログを見てください）");
        }
    }

    /// メッセージを出す（参加者の操作の間は、その人へ）
    pub fn message(&mut self, text: &str) {
        if self.actor != 0 && self.actor < self.players.len() {
            self.players[self.actor].msgs.push(text.to_string());
            return;
        }
        let t = crate::util::clock::wall();
        self.msgs.push_back((t, text.to_string()));
        while self.msgs.len() > MSG_MAX {
            self.msgs.pop_front();
        }
    }

    /// 構築物の id が今の操作の主の座っている物か
    pub fn seated_cid(&self, k: usize) -> Option<&str> {
        self.players.get(k)?.seated.as_ref().map(|s| s.0.as_str())
    }

    /// 構築物 cid の重心までのいちばん近いプレイヤーの距離（無ければ無限）
    pub fn construct_distance(&self, cid: &str) -> f64 {
        self.constructs.get(cid).map_or(f64::INFINITY, |c| self.player_distance(c.center_of_mass()))
    }
}
