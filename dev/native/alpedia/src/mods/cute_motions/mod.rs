//! かわいいモーション MOD（前の mods/cute_motions/code）：カメラモード（C・カメラのボタン）の「モーション」で選べる動きを足す。
//!
//! 各関数は秒 t を受け取り、骨の向きの辞書を返す（書き方は mods/README.md の「モーション」）。
//! 体を動かすのは見た目の MOD（VRM の見た目）なので、一緒に入れて使う（宇宙飛行士の箱の体は動かない）。
//!
//! 向きは体の向きで表す：腕・脚は (外, 上, 前)（左右とも「外」が体の外側）、胴・顔は (右, 上, 前)。

use std::cell::RefCell;
use std::f64::consts::PI;
use std::rc::Rc;

use crate::client::addon::{ClientAddon, ClientCx};
use crate::core::hooks::{Addon, AddonRef};
use crate::util::val::json;
use crate::util::Val;

const TAU: f64 = 2.0 * PI;
/// 腕を下ろした向き（ふだん）
const DOWN: [f64; 3] = [0.25, -1.0, 0.05];
const FORE_DOWN: [f64; 3] = [0.15, -1.0, 0.15];

fn s(t: f64, hz: f64) -> f64 {
    (TAU * hz * t).sin()
}

fn ease(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// 手をふる
pub fn wave(t: f64) -> Val {
    let k = s(t, 1.8);
    json!({"arm_r": [0.85, 0.55, 0.2], "fore_r": [0.45 * k + 0.1, 1.0, 0.15], "arm_l": DOWN, "fore_l": FORE_DOWN,
           "tilt": 0.12 + 0.04 * s(t, 0.6), "head": [0.0, 0.05, 1.0], "bob": 0.01 * s(t, 0.9), "hand_r": "open",
           "palm_r": [0.0, 0.1, 1.0]})
}

/// ピース（右手は顔の横、左手は腰）
pub fn peace(t: f64) -> Val {
    json!({"arm_r": [0.45, -0.25, 0.6], "fore_r": [0.05, 1.0, 0.4], "arm_l": [0.7, -0.75, -0.15], "fore_l": [-0.75, -0.2, 0.35],
           "chest": [0.06, 1.0, 0.0], "tilt": 0.28, "head": [0.05, 0.03, 1.0], "bob": 0.006 * s(t, 0.5),
           "hand_r": "peace", "palm_r": [0.0, 0.0, 1.0], "hand_l": "flat", "palm_l": [-1.0, 0.0, 0.0]})
}

/// ほっぺに手
pub fn cheeks(t: f64) -> Val {
    let sway = 0.18 * s(t, 0.55);
    // ひじは前で少し外、前腕はほぼ真上へ（手のひらがほっぺに来る）
    let arm = [0.3, -0.75, 0.6];
    let fore = [-0.12, 1.0, 0.12];
    json!({"arm_l": arm, "arm_r": arm, "fore_l": fore, "fore_r": fore, "spine": [0.0, 1.0, 0.08], "tilt": sway,
           "head": [sway * 0.3, 0.05, 1.0], "twist": -sway * 0.3, "hand_l": "open", "hand_r": "open",
           "palm_l": [-1.0, 0.0, -0.35], "palm_r": [-1.0, 0.0, -0.35]})
}

/// ばんざい（ぴょんと跳ねる）
pub fn banzai(t: f64) -> Val {
    let hop = s(t, 1.1).max(0.0);
    let crouch = (-s(t, 1.1)).max(0.0);
    let arm = [0.3, 1.0, 0.05 + 0.1 * crouch];
    let knee = 0.45 * crouch;
    json!({"arm_l": arm, "arm_r": arm, "fore_l": [0.15, 1.0, 0.0], "fore_r": [0.15, 1.0, 0.0],
           "thigh_l": [0.05, -1.0, knee], "thigh_r": [0.05, -1.0, knee], "shin_l": [0.05, -1.0, -knee], "shin_r": [0.05, -1.0, -knee],
           "bob": 0.14 * hop - 0.07 * crouch, "head": [0.0, 0.2, 1.0], "hand_l": "open", "hand_r": "open",
           "palm_l": [-0.6, 0.0, 1.0], "palm_r": [-0.6, 0.0, 1.0]})
}

/// 頭の上でハート
pub fn heart(t: f64) -> Val {
    let sway = 0.12 * s(t, 0.5);
    // 指先を頭の上で合わせて、腕でハートの形
    let hh = json!({"Thumb": [0.3, 0.2], "Index": [0.55, 0.0], "Middle": [0.6, 0.0], "Ring": [0.65, 0.0], "Little": [0.7, 0.0]});
    json!({"arm_l": [0.6, 0.85, 0.12], "arm_r": [0.6, 0.85, 0.12], "fore_l": [-0.55, 0.85, 0.05], "fore_r": [-0.55, 0.85, 0.05],
           "tilt": sway, "twist": sway * 0.5, "bob": 0.008 * s(t, 1.0), "hand_l": hh.clone(), "hand_r": hh,
           "palm_l": [-0.3, -1.0, 0.0], "palm_r": [-0.3, -1.0, 0.0]})
}

/// うさぎジャンプ（手は胸の前でうさぎの手）
pub fn bunny(t: f64) -> Val {
    let ph = (t * 1.6).rem_euclid(1.0);
    let hop = (PI * ph).sin(); // 0 → 1 → 0
    let crouch = 1.0 - (hop * 3.0).min(1.0);
    let paw_a = [0.2, -0.85, 0.45];
    let paw_f = [-0.2, 0.55, 0.85];
    let knee = 0.6 * crouch;
    json!({"arm_l": paw_a, "arm_r": paw_a, "fore_l": paw_f, "fore_r": paw_f,
           "thigh_l": [0.08, -1.0, knee], "thigh_r": [0.08, -1.0, knee], "shin_l": [0.05, -1.0, -knee * 1.2],
           "shin_r": [0.05, -1.0, -knee * 1.2], "spine": [0.0, 1.0, 0.12 * crouch], "bob": 0.22 * hop - 0.1 * crouch,
           "head": [0.0, 0.1, 1.0], "tilt": 0.1 * (TAU * 0.8 * t).sin(), "hand_l": "paw", "hand_r": "paw",
           "palm_l": [0.0, -1.0, -0.3], "palm_r": [0.0, -1.0, -0.3]})
}

/// くるっと回る（回ったあと、ちょっと決めポーズ）
pub fn spin(t: f64) -> Val {
    let cyc = t.rem_euclid(3.0);
    if cyc < 1.0 {
        let turn = ease(cyc) * TAU;
        let arm = [1.0, 0.15, -0.1];
        return json!({"face": turn, "arm_l": arm, "arm_r": arm, "fore_l": [1.0, 0.25, 0.0], "fore_r": [1.0, 0.25, 0.0],
                      "bob": 0.04 * (PI * cyc).sin(), "head": [0.0, 0.15, 1.0], "hand_l": "open", "hand_r": "open",
                      "palm_l": [0.0, -1.0, 0.0], "palm_r": [0.0, -1.0, 0.0]});
    }
    let mut p = peace(t);
    p["blink"] = json!(if 1.2 < cyc && cyc < 1.7 { 1.0 } else { 0.0 }); // ウインクの代わりに目を閉じる
    p
}

/// おじぎ
pub fn bow(t: f64) -> Val {
    let m = t.rem_euclid(2.6);
    let k = ease((m / 0.7).min(1.0)) * (1.0 - ease(((m - 1.5) / 0.7).max(0.0)));
    let hands = [0.1, -1.0, 0.2 + 0.3 * k];
    json!({"spine": [0.0, 1.0, 0.75 * k], "chest": [0.0, 1.0, 0.3 * k], "head": [0.0, -0.25 * k, 1.0],
           "arm_l": hands, "arm_r": hands, "fore_l": [-0.45, -0.9, 0.35], "fore_r": [-0.45, -0.9, 0.35],
           "hand_l": "flat", "hand_r": "flat", "palm_l": [-0.2, 0.0, -1.0], "palm_r": [-0.2, 0.0, -1.0]})
}

/// 首をかしげる（手は後ろで組む）
pub fn wonder(t: f64) -> Val {
    let tilt = 0.32 * (TAU * 0.35 * t).sin();
    json!({"arm_l": [0.25, -0.9, -0.45], "arm_r": [0.25, -0.9, -0.45], "fore_l": [-0.7, -0.3, -0.55], "fore_r": [-0.7, -0.3, -0.55],
           "tilt": tilt, "head": [tilt * 0.4, 0.12, 1.0], "chest": [-tilt * 0.08, 1.0, -0.04], "bob": 0.006 * s(t, 0.7)})
}

/// (表示名, 関数)
pub const MOTIONS: [(&str, fn(f64) -> Val); 9] = [
    ("手をふる", wave),
    ("ピース", peace),
    ("ほっぺに手", cheeks),
    ("ばんざい", banzai),
    ("ハート", heart),
    ("うさぎジャンプ", bunny),
    ("くるっと回る", spin),
    ("おじぎ", bow),
    ("首をかしげる", wonder),
];

pub struct CuteMotions;

impl Addon for CuteMotions {
    fn name(&self) -> &str {
        "cute_motions"
    }
    fn mod_id(&self) -> &str {
        "cute_motions"
    }
    crate::addon_any!();
}

pub fn world_addon() -> Result<AddonRef, String> {
    Ok(Rc::new(RefCell::new(CuteMotions)))
}

pub struct CuteMotionsClient;

impl ClientAddon for CuteMotionsClient {
    fn name(&self) -> &str {
        "cute_motions"
    }
    crate::client_any!();
    fn emotes(&self) -> Vec<(String, Rc<dyn Fn(f64) -> Val>)> {
        MOTIONS.iter().map(|(n, f)| (n.to_string(), Rc::new(*f) as Rc<dyn Fn(f64) -> Val>)).collect()
    }
}

pub fn client_addon(_cx: &mut ClientCx<'_>) -> Result<Box<dyn ClientAddon>, String> {
    // VRM の体が名前で探せるように入れておく
    for (n, f) in MOTIONS {
        crate::mods::skinmodel::register_emote(n, Rc::new(f));
    }
    Ok(Box::new(CuteMotionsClient))
}
