//! ワールド：操縦席のホットバー（A-27）。担当：ワールド。
//!
//! 座っている間、画面の下のホットバーは操縦席の物になる（操縦席の state["hotbar"]：9 個の欄）。
//! 欄には、その構築物の機能ブロック（1 つ）か、まとめ（同じ向きの推進機すべて・次の段の切り離し）を入れる。
//! 数字キーで欄の機能ブロックを手で動かす（推進機は噴射の ON/OFF、アクチュエーターは設定の動作、ほかは E と同じ）。
//!
//! キーだけで推進機・アクチュエーター・切り離しが動く仕組みは無い。座って押したキーを使う物
//! （コンピューターのプログラム・車輪の W/S・ホットバー・MOD の seat_keys）が無ければ「このキーには動作が設定されていません」。

use std::collections::HashSet;

use crate::script::runner;
use super::World;
use crate::util::{Val, ValExt};

/// 欄の数（数字キー 1〜9）
pub const SLOTS: usize = 9;
/// 動かす物ではない機能ブロック（ホットバーに出さない）
const SKIP: [&str; 7] = ["seat", "tank", "pipe", "battery", "anchor", "rail", "wheel"];
/// 座っている間に意味のあるキー（押して何も起きなければ知らせる）
pub const CONTROL_KEYS: [&str; 21] = ["w", "a", "s", "d", "q", "e", "space", "left control", "left shift", "x", "z", "c", "g",
    "up arrow", "down arrow", "left arrow", "right arrow", "1", "2", "3", "4"];
const DIRV: [[i64; 3]; 6] = [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]];

/// プログラムの中に書いてあるキーの名前
pub fn keys_in_source(src: &str) -> Vec<String> {
    CONTROL_KEYS.iter().filter(|k| src.contains(&format!("\"{k}\"")) || src.contains(&format!("'{k}'"))).map(|k| k.to_string()).collect()
}

/// 操縦席から見た向きの名前（前は席の向き、上は席の上（ローカル +Y。席が上下を向いていれば +Z））
pub fn rel_name(seat_dir: usize, dir: usize) -> &'static str {
    let f = DIRV[seat_dir.min(5)];
    let up = if f[1] != 0 { [0, 0, 1] } else { [0, 1, 0] };
    // 右 = 上 × 前（左手系。画面の look_vectors と同じ）
    let r = [up[1] * f[2] - up[2] * f[1], up[2] * f[0] - up[0] * f[2], up[0] * f[1] - up[1] * f[0]];
    let v = DIRV[dir.min(5)];
    let eq = |a: [i64; 3], s: i64| a[0] * s == v[0] && a[1] * s == v[1] && a[2] * s == v[2];
    if eq(f, 1) { "前" } else if eq(f, -1) { "後ろ" } else if eq(up, 1) { "上" } else if eq(up, -1) { "下" } else if eq(r, 1) { "右" } else if eq(r, -1) { "左" } else { "?" }
}

impl World {
    pub(crate) fn who(&self, player: Option<usize>) -> usize {
        player.unwrap_or(self.actor).min(self.players.len() - 1)
    }

    /// 座っている (構築物の id, 操縦席の番号)。座っていなければ None
    pub fn seat_of(&self, player: usize) -> Option<(String, usize)> {
        let (cid, cell) = self.players.get(player)?.seated.clone()?;
        let i = *self.constructs.get(&cid)?.index.get(&cell)?;
        Some((cid, i))
    }

    /// 欄の中身の機器の番号（無くなった物は除く）
    fn entry_ids(&self, cid: &str, e: &Val) -> Vec<usize> {
        let Some(c) = self.constructs.get(cid) else { return vec![] };
        e.list("cells").iter().filter_map(|cell| {
            let cl = crate::util::val::as_i3(cell)?;
            let i = *c.index.get(&cl)?;
            c.devs.get(i)?.as_ref().map(|_| i)
        }).collect()
    }

    fn dev_type_of(&self, cid: &str, i: usize) -> String {
        self.constructs.get(cid).and_then(|c| c.dev_type(i)).unwrap_or("").to_string()
    }

    /// 座っている構築物の、操縦席のホットバー（9 個。空の欄は null）。座っていなければ None
    pub fn seat_bar(&mut self, player: Option<usize>) -> Option<Vec<Val>> {
        let k = self.who(player);
        let (cid, i) = self.seat_of(k)?;
        let d = self.constructs.get_mut(&cid)?.devs[i].as_mut()?;
        match d.state.get("hotbar") {
            Some(Val::Array(a)) if a.len() == SLOTS => Some(a.clone()),
            _ => {
                let l = vec![Val::Null; SLOTS];
                d.state.insert("hotbar".into(), Val::Array(l.clone()));
                Some(l)
            }
        }
    }

    /// ホットバーに入れられる物：[{"label", "def", "type", "kind": "dev"|"group"|"stage", "cells": [[x, y, z], ...], "count"}]
    /// まとめ（同じ向きの推進機すべて・次の段の切り離し）が先、そのあと機能ブロック 1 つずつ
    pub fn seat_bar_items(&self, player: Option<usize>) -> Vec<Val> {
        let mut out = vec![];
        let Some((cid, seat)) = self.seat_of(self.who(player)) else { return out };
        let c = &self.constructs[&cid];
        let seat_dir = c.devs[seat].as_ref().map_or(0, |d| d.dir);
        let mk = |label: String, def: &str, t: &str, kind: &str, ids: &[usize]| -> Val {
            let cells: Vec<Val> = ids.iter().map(|&i| crate::util::val::i3_val(c.cells[i])).collect();
            serde_json::json!({"label": label, "def": def, "type": t, "kind": kind, "cells": cells, "count": ids.len()})
        };
        let mut singles = vec![];
        let mut thr: Vec<Vec<usize>> = vec![vec![]; 6];
        let mut thr_def: Option<String> = None;
        let mut thr_name: indexmap::IndexMap<String, Vec<usize>> = Default::default();
        let mut decs: Vec<usize> = vec![];
        let mut dec_def: Option<String> = None;
        for (i, d) in c.devs.iter().enumerate() {
            let Some(d) = d else { continue };
            let Some(dd) = c.reg.get("devices", &d.def) else { continue };
            let t = dd.s("type", "");
            if SKIP.contains(&t) {
                continue;
            }
            let name = if d.name.is_empty() { dd.s("name", t).to_string() } else { d.name.clone() };
            if t == "thruster" {
                thr[d.dir.min(5)].push(i);
                if !d.name.is_empty() {
                    thr_name.entry(d.name.clone()).or_default().push(i);
                }
                thr_def.get_or_insert(d.def.clone());
            } else if t == "decoupler" {
                decs.push(i);
                dec_def.get_or_insert(d.def.clone());
            }
            let label = if t == "thruster" { format!("{name}（{}へ押す）", rel_name(seat_dir, d.dir)) } else { name };
            singles.push(mk(label, &d.def, t, "dev", &[i]));
        }
        if let Some(def) = &thr_def {
            let all: Vec<usize> = thr.iter().flatten().copied().collect();
            if thr.iter().filter(|v| !v.is_empty()).count() > 1 {
                out.push(mk(format!("推進機すべて（{} 個）", all.len()), def, "thruster", "group", &all));
            }
            for (k, ids) in thr.iter().enumerate() {
                if ids.len() > 1 || (ids.len() == 1 && all.len() > 1) {
                    out.push(mk(format!("{}へ押す推進機（{} 個）", rel_name(seat_dir, k), ids.len()), def, "thruster", "group", ids));
                }
            }
        }
        // 同じ名前を付けた推進機（向きが違ってもまとめて。スピン用など）
        for (name, ids) in thr_name.iter().filter(|x| x.1.len() > 1) {
            let def = &c.devs[ids[0]].as_ref().unwrap().def;
            out.push(mk(format!("{name}（{} 個）", ids.len()), def, "thruster", "group", ids));
        }
        if let Some(def) = &dec_def {
            out.push(mk("次の段を切り離す".into(), def, "decoupler", "stage", &decs));
        }
        out.extend(singles);
        out
    }

    /// ホットバーの欄 k に入れる（null で外す）
    pub fn seat_bar_set(&mut self, k: usize, entry: Val, player: Option<usize>) -> bool {
        if k >= SLOTS {
            return false;
        }
        let Some(mut hb) = self.seat_bar(player) else { return false };
        hb[k] = entry;
        let (cid, i) = self.seat_of(self.who(player)).unwrap();
        if let Some(d) = self.constructs.get_mut(&cid).and_then(|c| c.devs[i].as_mut()) {
            d.state.insert("hotbar".into(), Val::Array(hb));
        }
        true
    }

    /// 欄の今の状態の短い言葉（推進機の噴射・明かりなどの ON/OFF。無ければ None）
    pub fn seat_bar_state(&self, entry: &Val, player: Option<usize>) -> Option<String> {
        if entry.is_null() {
            return None;
        }
        let (cid, _) = self.seat_of(self.who(player))?;
        let ids = self.entry_ids(&cid, entry);
        if ids.is_empty() {
            return Some("無し".into());
        }
        let c = &self.constructs[&cid];
        let st = |i: usize| -> &crate::util::Dict { &c.devs[i].as_ref().unwrap().state };
        let kind = entry.s("kind", "dev");
        let t = self.dev_type_of(&cid, ids[0]);
        let onoff = |b: bool| if b { "ON".to_string() } else { "OFF".to_string() };
        match t.as_str() {
            "thruster" => {
                let on = ids.iter().filter(|&&i| st(i).b("manual", false)).count();
                // 噴射のつもりなのに火が消えている：燃料が尽きたか、届いていない
                if on > 0 && ids.iter().all(|&i| !st(i).b("lit", false)) && ids.iter().any(|&i| !st(i).s("error", "").is_empty()) {
                    return Some("燃料なし".into());
                }
                Some(if on == 0 { "OFF".into() } else if on == ids.len() { "ON".into() } else { format!("{on}/{}", ids.len()) })
            }
            "decoupler" if kind == "stage" => Some(format!("残り {}", ids.iter().filter(|&&i| !st(i).b("fired", false)).count())),
            "decoupler" => Some(if st(ids[0]).b("fired", false) { "済".into() } else { String::new() }),
            "computer" => Some(onoff(st(ids[0]).b("running", false))),
            "door" => Some(if st(ids[0]).f("open", 0.0) > 0.5 { "開".into() } else { "閉".into() }),
            "valve" => Some(if st(ids[0]).f("open", 1.0) > 0.0 { "開".into() } else { "閉".into() }),
            "generator" | "processor" | "air_vent" | "antenna" | "light" | "custom" => Some(onoff(st(ids[0]).b("enabled", true))),
            _ => None,
        }
    }

    /// 欄 k の機能ブロックを動かす。戻り値：動かしたか（欄が空なら false）
    pub fn seat_bar_use(&mut self, k: usize, player: Option<usize>) -> bool {
        let pk = self.who(player);
        let Some(hb) = self.seat_bar(Some(pk)) else { return false };
        let Some(e) = hb.get(k).cloned().filter(|e| !e.is_null()) else { return false };
        let Some((cid, _)) = self.seat_of(pk) else { return false };
        let label = e.s("label", "").to_string();
        let ids = self.entry_ids(&cid, &e);
        if ids.is_empty() {
            self.message(&format!("{label}: 見つかりません（壊れた・切り離された）"));
            return true;
        }
        let kind = e.s("kind", "dev").to_string();
        let t = self.dev_type_of(&cid, ids[0]);
        let msg: Option<String> = match t.as_str() {
            "thruster" => {
                // まとめは、全部点いていれば全部消す。そうでなければ全部点ける
                let c = self.constructs.get_mut(&cid).unwrap();
                let all_on = ids.iter().all(|&i| c.devs[i].as_ref().unwrap().state.b("manual", false));
                for &i in &ids {
                    let s = &mut c.devs[i].as_mut().unwrap().state;
                    s.insert("manual".into(), Val::Bool(!all_on));
                    if all_on {
                        s.insert("lit".into(), Val::Bool(false)); // OFF：火を消す（バルブを閉じなくても止まる）
                    } else {
                        s.insert("_ask".into(), Val::Bool(true)); // 点かなかったら理由を知らせる
                    }
                }
                Some(format!("{label}: 噴射 {}", if all_on { "OFF" } else { "ON" }))
            }
            "decoupler" if kind == "stage" => {
                self.constructs.get_mut(&cid).unwrap().stage_req = true;
                None
            }
            "decoupler" => {
                let s = &mut self.constructs.get_mut(&cid).unwrap().devs[ids[0]].as_mut().unwrap().state;
                if s.b("fired", false) {
                    Some(format!("{label}: もう切り離してあります"))
                } else {
                    s.insert("fire".into(), Val::Bool(true));
                    None
                }
            }
            "actuator" => {
                let mut last = String::new();
                for &i in &ids {
                    last = self.as_player(pk, |w| crate::core::actuator::act_execute_preset(w, &cid, i));
                }
                Some(last)
            }
            _ => {
                let mut last = None;
                for &i in &ids {
                    last = self.as_player(pk, |w| crate::core::devices::dev_interact(w, &cid, i));
                }
                last
            }
        };
        if let Some(m) = msg.filter(|m| !m.is_empty()) {
            self.as_player(pk, |w| w.message(&m));
        }
        true
    }

    /// 座っている構築物で、押したときに何かが動くキー（プログラムが読むキー・車輪の W/S・MOD の seat_keys）
    pub fn bound_keys(&mut self, cid: &str) -> HashSet<String> {
        let mut out = HashSet::new();
        let Some(c) = self.constructs.get(cid) else { return out };
        let mut scripts = vec![];
        for d in c.devs.iter().flatten() {
            let Some(dd) = c.reg.get("devices", &d.def) else { continue };
            let t = dd.s("type", "");
            if t == "wheel" {
                out.insert("w".to_string());
                out.insert("s".to_string());
            }
            if t == "computer" && d.state.b("running", false) {
                scripts.push(d.state.s("script", "").to_string());
            }
        }
        for name in scripts {
            let Ok(path) = runner::script_path(&self.dir, &name) else { continue };
            let Ok(mtime) = std::fs::metadata(&path).and_then(|m| m.modified()) else { continue };
            let ks = match self.cache.script_keys.get(&path) {
                Some((t, ks)) if *t == mtime => ks.clone(),
                _ => {
                    let ks = keys_in_source(&std::fs::read_to_string(&path).unwrap_or_default());
                    self.cache.script_keys.insert(path, (mtime, ks.clone()));
                    ks
                }
            };
            out.extend(ks);
        }
        for a in self.addons.clone() {
            let Ok(mut a) = a.try_borrow_mut() else { continue };
            if let Some(r) = a.seat_keys(self, cid) {
                out.extend(r);
            }
        }
        out
    }

    /// 操縦席で押されたキー：数字はホットバーの欄。何も動かないキーなら知らせる
    pub fn key_pressed(&mut self, key: &str, player: Option<usize>) {
        if crate::net::sync::is_client(self) {
            crate::net::sync::forward_act(self, "key", None, serde_json::json!({"key": key}));
            return;
        }
        let pk = self.who(player);
        let Some((cid, _)) = self.seat_of(pk) else { return };
        let digit = key.len() == 1 && "123456789".contains(key);
        if digit {
            let n: usize = key.parse::<usize>().unwrap_or(1) - 1;
            if self.seat_bar_use(n, Some(pk)) {
                return;
            }
        }
        if !CONTROL_KEYS.contains(&key) && !(key.len() == 1 && "56789".contains(key)) {
            return;
        }
        if !self.bound_keys(&cid).contains(key) {
            let name = match key {
                "space" => "Space".to_string(),
                "left shift" => "Shift".into(),
                "left control" => "Ctrl".into(),
                s => s.to_uppercase(),
            };
            self.as_player(pk, |w| {
                w.message(&format!("{name}: このキーには動作が設定されていません（コンピューターのプログラムで割り当てるか、I でホットバーに機能ブロックを入れて数字キーで動かす）"))
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rel_names() {
        assert_eq!(rel_name(4, 4), "前");
        assert_eq!(rel_name(4, 5), "後ろ");
        assert_eq!(rel_name(4, 2), "上");
        assert_eq!(rel_name(4, 0), "右");
        assert_eq!(rel_name(4, 1), "左");
        assert_eq!(keys_in_source("if \"space\" in keys or 'w' in keys:"), vec!["w".to_string(), "space".to_string()]);
    }
}
