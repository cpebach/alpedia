//! 構築物を外から読み書きする窓口（スクリプト・ブロックプログラム用）。担当：スクリプト。Python は使わない。
//!
//! スクリプトの api（`runner`）は構築物の中の配列（頂点の位置・機器のリストなど）を直接触らず、必ずこの Port を通す。
//! - 読み取りは値のコピー（数・リスト・辞書）を返す
//! - 書き込みは決まった項目だけ（WRITABLE）。値は検査してから入れる
//! - 機器は番号（構築物の中のブロックの番号）で指す。分離などで番号が変わることがあるので、
//!   機器の番号は毎ティック devices() で取り直す
//!
//! Port は構築物の id だけを持ち、使うたびに World から構築物を引く（World を持たない）。

use crate::core::construct::{Construct, DIR_NAMES};
use crate::core::world::World;
use crate::util::v3::{self, M3, V3};
use crate::util::val::{num, truthy, v3_val};
use crate::util::{Dict, Val, ValExt};

/// スクリプトから書き換えてよい機器の状態
pub const WRITABLE: [&str; 4] = ["ignite", "open", "enabled", "running"];

/// Port の使い方が正しくない（無い機器・書き換えられない項目など）。Python では PortError（ValueError の仲間）
#[derive(Clone, Debug, PartialEq)]
pub struct PortError(pub String);

impl std::fmt::Display for PortError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// 失敗の種類（Python の例外の型に読み替える）
#[derive(Clone, Debug, PartialEq)]
pub enum PortFail {
    /// PortError（ValueError の仲間）
    Port(String),
    /// RadioError（RuntimeError の仲間）：アンテナが無い・送れない値など
    Radio(String),
    /// ValueError
    Value(String),
}

impl PortFail {
    pub fn msg(&self) -> &str {
        match self {
            PortFail::Port(m) | PortFail::Radio(m) | PortFail::Value(m) => m,
        }
    }
}

impl From<PortError> for PortFail {
    fn from(e: PortError) -> Self {
        PortFail::Port(e.0)
    }
}

pub type PR<T> = Result<T, PortFail>;

fn perr<T>(m: impl Into<String>) -> PR<T> {
    Err(PortFail::Port(m.into()))
}

/// 構築物の姿勢（1 ティックの間は使い回す）
#[derive(Clone, Copy, Debug)]
pub struct Pose {
    /// 重心
    pub com: V3,
    /// 回転（行 0・1・2 がローカルの X・Y・Z 軸の世界の向き）
    pub rot: M3,
    pub vel: V3,
    pub ang_vel: V3,
}

impl Pose {
    /// 世界の向き v をローカルの座標に
    pub fn to_local(&self, v: V3) -> V3 {
        v3::mv(&self.rot, v)
    }
}

/// devices() の 1 つ：(番号, 種類ID, スクリプトから見た種類, 名前, 向きの名前)
#[derive(Clone, Debug, PartialEq)]
pub struct DevInfo {
    pub index: usize,
    pub def: String,
    pub kind: String,
    pub name: String,
    pub dir_name: &'static str,
}

/// 機器の定義 → スクリプトから見た種類（type。custom なら behavior）
pub fn behavior_of(dd: Option<&Val>) -> String {
    let Some(dd) = dd.filter(|d| truthy(d)) else { return "?".into() };
    if dd.s("type", "") == "custom" {
        let b = dd.get("behavior").filter(|b| truthy(b));
        return match b {
            Some(b) => crate::script::pyfmt::py_str(b),
            None => "custom".into(),
        };
    }
    dd.get("type").map(crate::script::pyfmt::py_str).unwrap_or_else(|| "None".into())
}

/// 構築物を外から読み書きする窓口
#[derive(Clone, Debug, Default)]
pub struct Port {
    /// 構築物の id
    pub cid: String,
    /// 姿勢を測るブロック（コンピューター）：その部分の向きを使う（変形しても傾きが狂わない）
    pub frame: Option<usize>,
    pub(crate) pose_cache: Option<Pose>,
}

impl Port {
    pub fn new(cid: &str) -> Port {
        Port { cid: cid.to_string(), frame: None, pose_cache: None }
    }

    /// 構築物（無くなっていれば PortError）
    pub fn con<'a>(&self, w: &'a World) -> PR<&'a Construct> {
        match w.constructs.get(&self.cid) {
            Some(c) => Ok(c),
            None => perr(format!("構築物 {} がありません", self.cid)),
        }
    }
    pub fn con_mut<'a>(&self, w: &'a mut World) -> PR<&'a mut Construct> {
        match w.constructs.get_mut(&self.cid) {
            Some(c) => Ok(c),
            None => perr(format!("構築物 {} がありません", self.cid)),
        }
    }

    fn check_dev(c: &Construct, i: i64) -> PR<usize> {
        if i < 0 || i as usize >= c.devs.len() || c.devs[i as usize].is_none() {
            return perr(format!("機器 {i} がありません"));
        }
        Ok(i as usize)
    }
    fn dev_type<'a>(c: &'a Construct, i: usize) -> Option<&'a str> {
        c.dev_type(i)
    }

    // ------------------------------------------------------------------
    // 構築物全体
    // ------------------------------------------------------------------
    pub fn time(&self, w: &World) -> f64 {
        w.time
    }

    pub fn name(&self, w: &World) -> PR<String> {
        Ok(self.con(w)?.name.clone())
    }

    /// 姿勢を測り直す（ティックの初めに）
    pub fn reset_pose(&mut self) {
        self.pose_cache = None;
    }

    /// (重心, 回転, 速度, 角速度)。同じティック中は使い回す
    pub fn pose(&mut self, w: &World) -> PR<Pose> {
        if let Some(p) = self.pose_cache {
            return Ok(p);
        }
        let c = self.con(w)?;
        let use_part = self.frame.filter(|&k| !c.rotors.is_empty() && k < c.n());
        // rigid_fit の R は列がローカルの軸。Pose は行がローカルの軸なので転置する（元の pose の R.T）
        let (rf, _) = match use_part {
            Some(k) => {
                let part: Vec<usize> = {
                    let lab = c.art_groups();
                    (0..c.n()).filter(|&i| lab[i] == lab[k]).collect()
                };
                c.rigid_fit(Some(&part))
            }
            None => c.rigid_fit(None),
        };
        let p = Pose { com: c.center_of_mass(), rot: v3::transpose(&rf), vel: c.velocity(), ang_vel: c.angular_velocity() };
        self.pose_cache = Some(p);
        Ok(p)
    }

    pub fn mass(&self, w: &World) -> PR<f64> {
        Ok(self.con(w)?.total_mass())
    }

    /// {"production", "demand", "stored", "capacity", "ratio"}
    pub fn power(&self, w: &World) -> PR<Dict> {
        let s = &self.con(w)?.status;
        let mut d = Dict::new();
        for (k, v) in [("production", s.production), ("demand", s.demand), ("stored", s.stored), ("capacity", s.capacity), ("ratio", s.ratio)] {
            d.insert(k.into(), num(v));
        }
        Ok(d)
    }

    pub fn storage(&self, w: &World) -> PR<Dict> {
        Ok(crate::core::devices::dev_storage_total(self.con(w)?).into_iter().map(|(k, v)| (k, num(v))).collect())
    }

    /// [{"cells", "pressure_kpa"}]
    pub fn cavities(&self, w: &mut World) -> PR<Vec<Val>> {
        Ok(crate::core::devices::dev_cavity_report(self.con_mut(w)?).into_iter()
            .map(|(_, cells, kpa)| serde_json::json!({"cells": cells, "pressure_kpa": num(kpa)})).collect())
    }

    /// 操縦席に座っている間に押されているキー（座っていなければ空）
    pub fn input_keys(&self, w: &World) -> PR<Vec<String>> {
        self.con(w)?;
        let mut ks: Vec<String> = w.keys_for(&self.cid).into_iter().collect();
        ks.sort();
        Ok(ks)
    }

    /// この構築物の操縦席に誰かが座っているか
    pub fn seated(&self, w: &World) -> PR<bool> {
        self.con(w)?;
        Ok(w.players.iter().any(|p| p.seated.as_ref().map_or(false, |s| s.0 == self.cid)))
    }

    // ------------------------------------------------------------------
    // 惑星
    // ------------------------------------------------------------------
    fn planet_index(&mut self, w: &World) -> PR<Option<usize>> {
        let p = self.pose(w)?.com;
        Ok(w.nearest_planet(p))
    }

    pub fn up(&mut self, w: &World) -> PR<V3> {
        let p = self.pose(w)?.com;
        Ok(match self.planet_index(w)? {
            Some(k) => w.planets[k].up(p),
            None => [0.0, 1.0, 0.0],
        })
    }

    pub fn altitude(&mut self, w: &World) -> PR<f64> {
        let p = self.pose(w)?.com;
        Ok(match self.planet_index(w)? {
            Some(k) => w.planets[k].sdf(&[p])[0],
            None => f64::INFINITY,
        })
    }

    /// 重心の場所の重力加速度（すべての天体の分を足したもの）m/s²
    pub fn gravity(&mut self, w: &World) -> PR<V3> {
        let p = self.pose(w)?.com;
        Ok(w.gravity(p))
    }

    /// {"name", "center", "radius", "mu", "surface_gravity"}（惑星が無ければ None）
    pub fn planet(&mut self, w: &World) -> PR<Option<Dict>> {
        let Some(k) = self.planet_index(w)? else { return Ok(None) };
        let pl = &w.planets[k];
        let g = w.settings.f("gravity_scale", 1.0);
        let mut d = Dict::new();
        d.insert("name".into(), Val::from(pl.name.clone()));
        d.insert("center".into(), v3_val(pl.center));
        d.insert("radius".into(), num(pl.radius));
        d.insert("mu".into(), num(pl.gm * g));
        d.insert("surface_gravity".into(), num(pl.gm * g / (pl.radius * pl.radius)));
        Ok(Some(d))
    }

    pub fn orbit(&mut self, w: &World) -> PR<Val> {
        let p = self.pose(w)?;
        Ok(w.orbit_info(p.com, p.vel).map_or(Val::Null, |o| o.to_val()))
    }

    // ------------------------------------------------------------------
    // 機器
    // ------------------------------------------------------------------
    pub fn devices(&self, w: &World) -> PR<Vec<DevInfo>> {
        let c = self.con(w)?;
        let mut out = Vec::new();
        for (i, d) in c.devs.iter().enumerate() {
            let Some(d) = d else { continue };
            out.push(DevInfo {
                index: i,
                def: d.def.clone(),
                kind: behavior_of(c.reg.get("devices", &d.def)),
                name: d.name.clone(),
                dir_name: DIR_NAMES[d.dir % 6],
            });
        }
        Ok(out)
    }

    pub fn devices_name(&self, w: &World, i: i64) -> PR<String> {
        let c = self.con(w)?;
        let i = Self::check_dev(c, i)?;
        Ok(c.devs[i].as_ref().map(|d| d.name.clone()).unwrap_or_default())
    }

    /// 機器の状態のコピー（"_" で始まる内部用の項目は除く）
    pub fn device_state(&self, w: &World, i: i64) -> PR<Dict> {
        let c = self.con(w)?;
        let i = Self::check_dev(c, i)?;
        let st = &c.devs[i].as_ref().unwrap().state;
        Ok(st.iter().filter(|(k, _)| !k.starts_with('_')).map(|(k, v)| (k.clone(), v.clone())).collect())
    }

    /// 状態の 1 つ（無ければ default）
    pub fn device_get(&self, w: &World, i: i64, key: &str, default: Val) -> PR<Val> {
        let c = self.con(w)?;
        let i = Self::check_dev(c, i)?;
        Ok(c.devs[i].as_ref().unwrap().state.get(key).cloned().unwrap_or(default))
    }

    /// 決まった項目だけ書き換える。value は "open" なら数、ほかは真偽として読む
    pub fn device_set(&self, w: &mut World, i: i64, key: &str, value: &Val) -> PR<()> {
        if !WRITABLE.contains(&key) {
            return perr(format!("'{key}' はスクリプトから書き換えられません"));
        }
        let c = self.con_mut(w)?;
        let i = Self::check_dev(c, i)?;
        let v = match key {
            "open" => {
                let f = crate::script::pyfmt::py_float(value).ok_or_else(|| PortFail::Value(format!(
                    "could not convert to float: {}", crate::script::pyfmt::py_repr(value))))?;
                num(f.clamp(0.0, 1.0))
            }
            _ => Val::Bool(truthy(value)),
        };
        let t = Self::dev_type(c, i).map(String::from);
        if let Some(t) = &t {
            if !crate::core::devstate::fields(t).iter().any(|f| f.name == key) {
                return Ok(()); // その機器には無い項目（例：推進機の enabled）：何もしない
            }
        }
        let st = &mut c.devs[i].as_mut().unwrap().state;
        let lit = st.b("lit", false);
        if key == "ignite" {
            if truthy(&v) && !lit {
                st.insert("ignite".into(), Val::Bool(true));
            }
            return Ok(());
        }
        if key == "open" && t.as_deref() == Some("door") {
            // 扉：となりの扉ごと開け閉めして、形・気密を作り直す（A-14）
            crate::core::devices::door_set(c, i, v.as_f64().unwrap_or(0.0) > 0.5);
            return Ok(());
        }
        st.insert(key.into(), v);
        Ok(())
    }

    /// MOD の機器（type custom）の state["data"]（MOD が書き換えてよい）
    pub fn custom_data<'a>(&self, w: &'a mut World, i: i64) -> PR<&'a mut Dict> {
        let c = self.con_mut(w)?;
        let i = Self::check_dev(c, i)?;
        let st = &mut c.devs[i].as_mut().unwrap().state;
        Ok(crate::util::val::obj_mut(st, "data"))
    }

    pub fn device_cell(&self, w: &World, i: i64) -> PR<[i64; 3]> {
        let c = self.con(w)?;
        let i = Self::check_dev(c, i)?;
        Ok(c.cells[i])
    }

    pub fn device_dir(&self, w: &World, i: i64) -> PR<usize> {
        let c = self.con(w)?;
        let i = Self::check_dev(c, i)?;
        Ok(c.devs[i].as_ref().unwrap().dir)
    }

    /// 構築物の重心から見た、ローカル座標での機器の位置 [x,y,z] (m)
    pub fn device_offset(&mut self, w: &World, i: i64) -> PR<V3> {
        let i = Self::check_dev(self.con(w)?, i)?;
        let pose = self.pose(w)?;
        let p = self.con(w)?.voxel_center(i);
        Ok(pose.to_local(v3::sub(p, pose.com)))
    }

    /// 表面の文字（None で消す）
    pub fn set_display(&self, w: &mut World, i: i64, payload: Option<Val>) -> PR<()> {
        let c = self.con_mut(w)?;
        let i = Self::check_dev(c, i)?;
        let st = &mut c.devs[i].as_mut().unwrap().state;
        match payload {
            None => {
                st.remove("display");
            }
            Some(p) => {
                st.insert("display".into(), p);
            }
        }
        Ok(())
    }

    fn check_computer(c: &Construct, i: i64) -> PR<usize> {
        let i = Self::check_dev(c, i)?;
        if Self::dev_type(c, i) != Some("computer") {
            return perr("コンピューターではありません");
        }
        Ok(i)
    }

    /// コンピューター自身の状態（スクリプトの memory・無線の受信位置など）。コンピューターの番号だけ
    pub fn comp_state<'a>(&self, w: &'a World, i: i64) -> PR<&'a Dict> {
        let c = self.con(w)?;
        let i = Self::check_computer(c, i)?;
        Ok(&c.devs[i].as_ref().unwrap().state)
    }
    pub fn comp_state_mut<'a>(&self, w: &'a mut World, i: i64) -> PR<&'a mut Dict> {
        let c = self.con_mut(w)?;
        let i = Self::check_computer(c, i)?;
        Ok(&mut c.devs[i].as_mut().unwrap().state)
    }

    // --- アクチュエーター ---------------------------------------------
    /// アクチュエーターの番号を確かめて、状態の足りない項目を埋める
    fn act_dev(&self, w: &mut World, i: i64) -> PR<usize> {
        let c = self.con_mut(w)?;
        let i = Self::check_dev(c, i)?;
        if Self::dev_type(c, i) != Some("actuator") {
            return perr(format!("{} はアクチュエーターではありません", c.devs[i].as_ref().unwrap().name));
        }
        let params = c.dev_def(i).map(|d| crate::core::devices::params_of(d).clone()).unwrap_or(Val::Object(Dict::new()));
        crate::core::devstate::fill("actuator", &params, &mut c.devs[i].as_mut().unwrap().state);
        Ok(i)
    }

    fn can(&self, w: &World, i: usize, action: &str) -> PR<()> {
        crate::core::actuator::act_check_action(self.con(w)?, i, action).map_err(PortFail::Port)
    }

    pub fn act_can(&self, w: &World, i: i64, action: &str) -> PR<bool> {
        let c = self.con(w)?;
        let i = Self::check_dev(c, i)?;
        Ok(Self::dev_type(c, i) == Some("actuator") && crate::core::actuator::actions_for(crate::core::actuator::motion(c.devs[i].as_ref(), Some(&c.reg))).contains(&action))
    }

    pub fn act_motion(&self, w: &mut World, i: i64) -> PR<&'static str> {
        let i = self.act_dev(w, i)?;
        let c = self.con(w)?;
        Ok(crate::core::actuator::motion(c.devs[i].as_ref(), Some(&c.reg)))
    }

    pub fn act_rotate(&self, w: &mut World, i: i64, angle: f64, speed: Option<f64>, absolute: bool) -> PR<()> {
        let i = self.act_dev(w, i)?;
        self.can(w, i, "rotate")?;
        crate::core::actuator::act_cmd_rotate(self.con_mut(w)?, i, angle, speed, absolute);
        Ok(())
    }

    pub fn act_extend(&self, w: &mut World, i: i64, amount: f64, speed: Option<f64>, absolute: bool) -> PR<()> {
        let i = self.act_dev(w, i)?;
        self.can(w, i, "extend")?;
        crate::core::actuator::act_cmd_extend(self.con_mut(w)?, i, Some(amount), speed, absolute);
        Ok(())
    }

    pub fn act_retract(&self, w: &mut World, i: i64, amount: f64, speed: Option<f64>) -> PR<()> {
        let i = self.act_dev(w, i)?;
        self.can(w, i, "retract")?;
        crate::core::actuator::act_cmd_retract(self.con_mut(w)?, i, amount, speed);
        Ok(())
    }

    pub fn act_detach(&self, w: &mut World, i: i64) -> PR<bool> {
        let i = self.act_dev(w, i)?;
        Ok(w.actuator_detach(&self.cid, i))
    }

    pub fn act_attach(&self, w: &mut World, i: i64) -> PR<String> {
        let i = self.act_dev(w, i)?;
        Ok(crate::core::actuator::act_cmd_attach(w, &self.cid, i))
    }

    pub fn act_execute(&self, w: &mut World, i: i64) -> PR<String> {
        let i = self.act_dev(w, i)?;
        Ok(crate::core::actuator::act_execute_preset(w, &self.cid, i))
    }

    pub fn act_attached(&self, w: &mut World, i: i64) -> PR<bool> {
        let i = self.act_dev(w, i)?;
        Ok(crate::core::actuator::is_attached(self.con(w)?, i))
    }

    pub fn act_output_angle(&self, w: &mut World, i: i64) -> PR<f64> {
        let i = self.act_dev(w, i)?;
        Ok(crate::core::actuator::act_output_angle(self.con(w)?, i, Some(w)))
    }

    pub fn act_busy(&self, w: &mut World, i: i64) -> PR<bool> {
        let i = self.act_dev(w, i)?;
        Ok(crate::core::actuator::act_busy(&self.con(w)?.devs[i].as_ref().unwrap().state))
    }

    // ------------------------------------------------------------------
    // 無線
    // ------------------------------------------------------------------
    /// (届く距離, 位置) か None
    pub fn antenna(&self, w: &World) -> PR<Option<(f64, V3)>> {
        Ok(crate::core::radio::antenna(self.con(w)?))
    }

    pub fn radio_send(&self, w: &mut World, channel: &str, data: Val) -> PR<Val> {
        self.con(w)?;
        let World { constructs, radio, time, .. } = w;
        let c = &constructs[&self.cid];
        radio.send(c, *time, channel, &data).map(Val::from).map_err(PortFail::Radio)
    }

    pub fn radio_receive(&self, w: &mut World, comp_i: i64, channel: &str) -> PR<Vec<Val>> {
        let i = Self::check_computer(self.con(w)?, comp_i)?;
        // コンピューターの状態は受信の位置を覚えるので、いったん取り出して渡す
        let mut st = std::mem::take(&mut self.con_mut(w)?.devs[i].as_mut().unwrap().state);
        let r = {
            let World { constructs, radio, time, .. } = &mut *w;
            radio.receive(&constructs[&self.cid], *time, &mut st, channel)
        };
        self.con_mut(w)?.devs[i].as_mut().unwrap().state = st;
        r.map_err(PortFail::Radio)
    }

    pub fn radio_latest(&self, w: &mut World, channel: &str, default: Val, max_age: f64) -> PR<Val> {
        self.con(w)?;
        let World { constructs, radio, time, .. } = w;
        radio.latest(&constructs[&self.cid], *time, channel, default, max_age).map_err(PortFail::Radio)
    }

    // ------------------------------------------------------------------
    pub fn message(&self, w: &mut World, text: &str) {
        w.message(text);
    }
}
