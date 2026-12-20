//! P：アクチュエーターの動作の設定（前の screens_dev.rs の ActuatorPanel）。
//!
//! 動作（回転・押し出し・引き込み・分離・結合・なし）と、その量・速さ・トルクを ◀ ▶ で選ぶ。
//! 「設定して閉じる」で保存（E で実行）、「今すぐ実行」で保存して動かす（Enter でも）。閉じるのはボタンだけ。

use crate::client::addon::PlayCtx;
use crate::client::ui::{color, Act, Builder, Cx, Screen, TextId};
use crate::core::actuator as ac;
use crate::core::world::World;
use crate::util::{Val, ValExt};

use super::w::{bt, quad, rgb, rgba, ta, t, GREY, WHITE};
use super::{push, PanelReq};

pub const ROT_AMOUNTS: [f64; 14] = [-360.0, -180.0, -90.0, -45.0, -30.0, -15.0, -5.0, 5.0, 15.0, 30.0, 45.0, 90.0, 180.0, 360.0];
pub const ROT_SPEEDS: [f64; 11] = [5.0, 15.0, 30.0, 45.0, 90.0, 180.0, 360.0, 720.0, 1440.0, 2160.0, 3600.0];
pub const EXT_AMOUNTS: [f64; 5] = [0.1, 0.25, 0.5, 0.75, 1.0];
pub const EXT_SPEEDS: [f64; 6] = [0.05, 0.1, 0.25, 0.5, 1.0, 2.0];
pub const TORQUES: [f64; 8] = [-1.0, 0.0, 50.0, 200.0, 1000.0, 5000.0, 20000.0, 100000.0];
pub const TORQUE_NAMES: [&str; 8] = ["上限なし", "0（自由に回る）", "50 N·m", "200 N·m", "1000 N·m", "5000 N·m", "2 万 N·m", "10 万 N·m"];
const BLUE: [f32; 4] = color::BUTTON;

/// values の中で v にいちばん近い物（v が無ければ dflt）
fn nearest(values: &[f64], v: Option<f64>, dflt: f64) -> f64 {
    let v = v.unwrap_or(dflt);
    values.iter().copied().min_by(|a, b| (a - v).abs().total_cmp(&(b - v).abs())).unwrap_or(dflt)
}

fn idx_of(values: &[f64], v: f64) -> usize {
    values.iter().position(|x| (x - v).abs() < 1e-9).unwrap_or(0)
}

/// アクチュエーターの設定の画面
pub struct ActuatorPanel {
    cid: String,
    cell: [i64; 3],
    actions: Vec<&'static str>,
    hinge: bool,
    action: String,
    amount: f64,
    speed: f64,
    torque: f64,
    status: Option<TextId>,
    name: String,
}

impl ActuatorPanel {
    pub fn new(play: &mut PlayCtx, cid: &str, idx: usize) -> Option<Self> {
        let c = play.world.constructs.get_mut(cid)?;
        let reg = c.reg.clone();
        let cell = c.cells[idx];
        let d = c.devs.get_mut(idx)?.as_mut()?;
        let params = reg.device(&d.def).and_then(|x| x.get("params")).cloned().unwrap_or(Val::Object(Default::default()));
        ac::act_init_state(&mut d.state, &params);
        let d = c.devs[idx].as_ref()?;
        let m = ac::motion(Some(d), Some(&reg));
        let actions = ac::actions_for(m).to_vec();
        let mut p = d.state.get("preset").filter(|p| p.is_object()).cloned().unwrap_or_else(|| ac::default_preset(Some(d), Some(&reg)));
        if !actions.contains(&p.s("action", "")) {
            p = ac::default_preset(Some(d), Some(&reg));
        }
        let mut s = ActuatorPanel {
            cid: cid.to_string(),
            cell,
            actions,
            hinge: ac::is_hinge_dev(Some(d), Some(&reg)),
            action: p.s("action", "rotate").to_string(),
            amount: p.f("amount", 90.0),
            speed: p.f("speed", 90.0),
            torque: d.state.f("torque", -1.0),
            status: None,
            name: d.name.clone(),
        };
        s.fix_values();
        Some(s)
    }

    fn index(&self, w: &World) -> Option<usize> {
        let c = w.constructs.get(&self.cid)?;
        let i = *c.index.get(&self.cell)?;
        c.devs.get(i)?.as_ref().map(|_| i)
    }

    fn fix_values(&mut self) {
        if self.action == "rotate" {
            let am: &[f64] = if self.hinge { &ac::HINGE_AMOUNTS } else { &ROT_AMOUNTS };
            self.amount = nearest(am, Some(self.amount), 90.0);
            self.speed = nearest(&ROT_SPEEDS, Some(self.speed), 90.0);
            self.torque = nearest(&TORQUES, Some(self.torque), -1.0);
        } else if self.action == "extend" || self.action == "retract" {
            let am = if self.amount != 0.0 { self.amount } else { 1.0 };
            self.amount = nearest(&EXT_AMOUNTS, Some(am.abs()), 1.0);
            self.speed = nearest(&EXT_SPEEDS, Some(self.speed), 0.5);
        }
    }

    fn set_action(&mut self, a: &str) {
        self.action = a.to_string();
        if a == "rotate" {
            self.amount = 90.0;
            self.speed = 90.0;
        } else if a == "extend" || a == "retract" {
            self.amount = 1.0;
            self.speed = 0.5;
        }
        self.fix_values();
    }

    /// 選んだ動作を機器に入れる（トルクは動作ではなくアクチュエーターの設定。A-52）
    fn store(&self, w: &mut World) -> bool {
        let Some(i) = self.index(w) else { return false };
        let c = w.constructs.get_mut(&self.cid).expect("構築物");
        let st = &mut c.devs[i].as_mut().expect("機器").state;
        st.insert("torque".into(), serde_json::json!(self.torque));
        st.insert("preset".into(), serde_json::json!({"action": self.action, "amount": self.amount, "speed": self.speed}));
        true
    }

    fn save_close(&mut self, cx: &mut Cx<'_, PlayCtx>) {
        let w = &mut cx.app.world;
        if self.store(w) {
            let i = self.index(w).expect("機器");
            let st = &w.constructs[&self.cid].devs[i].as_ref().expect("機器").state;
            let t = ac::act_preset_text(st, self.hinge);
            w.message(&format!("動作を設定: {t}（E で実行）"));
        }
        cx.close();
    }

    fn run_now(&mut self, cx: &mut Cx<'_, PlayCtx>) {
        let w = &mut cx.app.world;
        if self.store(w) {
            let i = self.index(w).expect("機器");
            if cx.app.is_client {
                push(PanelReq::ActuatorRun(self.cid.clone(), i));
            } else {
                let m = ac::act_execute_preset(w, &self.cid, i);
                if !m.is_empty() {
                    w.message(&m);
                }
            }
        }
        cx.close();
    }

    #[allow(clippy::too_many_arguments)]
    fn row(b: &mut Builder<'_>, label: &str, y: f64, labels: Vec<String>, idx: usize, set: impl Fn(&mut ActuatorPanel, usize) + 'static + Clone) {
        ta(b, label, -0.4, y, 0.0225, WHITE, (0.0, 0.5));
        let n = labels.len().max(1);
        ta(b, labels.get(idx).map(|s| s.as_str()).unwrap_or(""), 0.17, y, 0.0225, WHITE, (0.5, 0.5));
        let s2 = set.clone();
        bt(b, "◀", -0.02, y, 0.05, 0.05, BLUE, 0.022, Act::on(move |s: &mut ActuatorPanel, cx: &mut Cx<'_, PlayCtx>| {
            s2(s, (idx + n - 1) % n);
            cx.rebuild();
        }));
        bt(b, "▶", 0.36, y, 0.05, 0.05, BLUE, 0.022, Act::on(move |s: &mut ActuatorPanel, cx: &mut Cx<'_, PlayCtx>| {
            set(s, (idx + 1) % n);
            cx.rebuild();
        }));
    }

    fn status_text(&self, w: &World) -> String {
        let Some(i) = self.index(w) else { return "アクチュエーターが失われました".into() };
        let c = &w.constructs[&self.cid];
        let dev = c.devs[i].as_ref().expect("機器");
        let st = &dev.state;
        let att = if ac::is_attached(c, i) { "あり" } else { "なし" };
        let moving = if ac::act_busy(st) { "動作中" } else { "停止" };
        let val = match ac::motion(Some(dev), Some(&c.reg)) {
            "piston" => format!("伸び {:.2} ブロック   ", st.f("ext", 0.0)),
            "both" => format!("角度 {:.0}°   伸び {:.2} ブロック   ", st.f("angle", 0.0), st.f("ext", 0.0)),
            _ => format!("角度 {:.0}°   ", st.f("angle", 0.0)),
        };
        format!("{val}出力面の結合 {att}   {moving}\n電力 {:.2} MJ（動かすには電力が必要）", c.status.stored / 1e6)
    }
}

impl Screen<PlayCtx> for ActuatorPanel {
    fn build(&mut self, b: &mut Builder<'_>, play: &mut PlayCtx) {
        super::w::dim(b, 0.5);
        quad(b, -0.5, 0.39, 0.5, -0.39, rgba(0.06, 0.07, 0.1, 0.97));
        let i = self.index(&play.world);
        let dev = i.and_then(|i| play.world.constructs[&self.cid].devs[i].clone());
        self.name = dev.as_ref().map(|d| d.name.clone()).unwrap_or_default();
        let name = dev.as_ref().map(|d| d.name.clone()).unwrap_or_else(|| "アクチュエーター".into());
        ta(b, &format!("{name} の動作設定"), -0.1, 0.35, 0.032, WHITE, (0.5, 0.5));
        bt(b, "名前を変更", 0.36, 0.35, 0.26, 0.055, rgb(0.6, 0.45, 0.15), 0.02, Act::on(|s: &mut ActuatorPanel, cx: &mut Cx<'_, PlayCtx>| {
            if let Some(i) = s.index(&cx.app.world) {
                if let Some(p) = super::name_panel(cx.app, &s.cid.clone(), i) {
                    cx.open(p);
                }
            }
        }));
        self.status = Some(t(b, "", -0.46, 0.27, 0.0188, GREY));
        let y = 0.12;
        let names: Vec<String> = self.actions.iter().map(|a| {
            if self.hinge && *a == "rotate" {
                "曲げる".to_string()
            } else {
                ac::ACTION_NAMES.iter().find(|(k, _)| k == a).map(|(_, v)| v.to_string()).unwrap_or_else(|| a.to_string())
            }
        }).collect();
        let ai = self.actions.iter().position(|a| *a == self.action).unwrap_or(0);
        let acts = self.actions.clone();
        Self::row(b, "動作", y, names, ai, move |s, k| s.set_action(acts[k]));
        if self.action == "rotate" {
            let am: Vec<f64> = if self.hinge { ac::HINGE_AMOUNTS.to_vec() } else { ROT_AMOUNTS.to_vec() };
            let am2 = am.clone();
            Self::row(b, if self.hinge { "曲げる角度" } else { "回転量" }, y - 0.08, am.iter().map(|v| format!("{v:+.0}°")).collect(),
                      idx_of(&am, self.amount), move |s, k| s.amount = am2[k]);
            Self::row(b, "速さ", y - 0.16, ROT_SPEEDS.iter().map(|v| format!("{v:.0}°/秒")).collect(), idx_of(&ROT_SPEEDS, self.speed),
                      |s, k| s.speed = ROT_SPEEDS[k]);
            // トルクの上限（A-52）：0 は力を出さず自由に回る（車両の連結など）
            Self::row(b, "トルク", y - 0.24, TORQUE_NAMES.iter().map(|v| v.to_string()).collect(), idx_of(&TORQUES, self.torque),
                      |s, k| s.torque = TORQUES[k]);
            if self.hinge {
                let mode = ac::act_mode_name(dev.as_ref());
                b.text(&format!("{mode}：ブロックの中心を軸に -90〜+90° 振ります。E を押すたびにこの角度と 0° を行き来します。\n\
                                 倒れる側は置き方で決まります（置くときに見ていた側が +）"),
                       0.0, y - 0.31, crate::client::ui::Txt::new(0.015).color(GREY).center());
            }
        } else if self.action == "extend" || self.action == "retract" {
            Self::row(b, "移動量", y - 0.08, EXT_AMOUNTS.iter().map(|v| format!("{v:.2} ブロック")).collect(), idx_of(&EXT_AMOUNTS, self.amount),
                      |s, k| s.amount = EXT_AMOUNTS[k]);
            Self::row(b, "移動速度", y - 0.16, EXT_SPEEDS.iter().map(|v| format!("{v:.2} ブロック/秒")).collect(), idx_of(&EXT_SPEEDS, self.speed),
                      |s, k| s.speed = EXT_SPEEDS[k]);
        } else {
            let msg = match self.action.as_str() {
                "detach" => "出力面の先の部分を切り離します",
                "none" => "E・操縦席のキー（X）では動かしません（コンピューターのプログラムで動かす物に）",
                _ => "出力面の先にあるブロック（別の構築物でも可）とつなぎます",
            };
            ta(b, msg, 0.0, y - 0.11, 0.02, GREY, (0.5, 0.5));
        }
        b.text("閉じた後、このアクチュエーターを見て E で実行します\n操縦席では X キーで実行／コンピューターからは rotate() extend() など",
               0.0, -0.245, crate::client::ui::Txt::new(0.0155).color(GREY).center());
        bt(b, "設定して閉じる", -0.3, -0.3, 0.26, 0.055, rgb(0.2, 0.45, 0.3), 0.02,
           Act::on(|s: &mut ActuatorPanel, cx: &mut Cx<'_, PlayCtx>| s.save_close(cx)));
        bt(b, "今すぐ実行", 0.0, -0.3, 0.26, 0.055, rgb(0.2, 0.5, 0.3), 0.02, Act::on(|s: &mut ActuatorPanel, cx: &mut Cx<'_, PlayCtx>| s.run_now(cx)));
        bt(b, "キャンセル", 0.3, -0.3, 0.26, 0.055, rgb(0.3, 0.3, 0.33), 0.02, Act::on(|_: &mut ActuatorPanel, cx: &mut Cx<'_, PlayCtx>| cx.close()));
    }

    fn update(&mut self, cx: &mut Cx<'_, PlayCtx>, _dt: f64) {
        // 名前の画面で名前が変わったら作り直す
        let now = self.index(&cx.app.world).and_then(|i| cx.app.world.constructs[&self.cid].devs[i].as_ref().map(|d| d.name.clone()));
        if now.is_some_and(|n| n != self.name) {
            cx.rebuild();
            return;
        }
        let s = self.status_text(&cx.app.world);
        if let Some(id) = self.status {
            cx.set_text(id, &s);
        }
    }

    fn on_key(&mut self, cx: &mut Cx<'_, PlayCtx>, key: &str) -> bool {
        if key == "enter" {
            self.run_now(cx); // 閉じるのはボタンだけ（A-43）
        }
        true
    }
}
