//! 人物のポーズ（VRM の見た目 MOD のモーションと同じ書き方：秒 t → 骨の向き。前の code/poses.py）。

use std::f64::consts::PI;

use crate::util::val::json;
use crate::util::Val;

const TAU: f64 = 2.0 * PI;
const DOWN: [f64; 3] = [0.25, -1.0, 0.05];
const FORE_DOWN: [f64; 3] = [0.15, -1.0, 0.15];

fn s(t: f64, hz: f64) -> f64 {
    (TAU * hz * t).sin()
}

pub fn wave(t: f64) -> Val {
    let k = s(t, 1.6);
    json!({"arm_r": [0.85, 0.75, 0.2], "fore_r": [0.45 * k + 0.1, 1.0, 0.15], "arm_l": DOWN, "fore_l": FORE_DOWN,
           "head": [0.0, 0.15, 1.0], "hand_r": "open", "palm_r": [0.0, 0.1, 1.0]})
}

pub fn crossed(t: f64) -> Val {
    json!({"arm_l": [0.3, -0.5, 0.8], "fore_l": [-0.95, 0.15, 0.25], "arm_r": [0.3, -0.5, 0.8],
           "fore_r": [-0.95, 0.25, 0.15], "chest": [0.0, 1.0, -0.05], "bob": 0.005 * s(t, 0.25)})
}

pub fn salute(_t: f64) -> Val {
    // ひじを肩の高さで横へ張り、指先をこめかみ（まゆの横）へ
    json!({"arm_r": [0.85, 0.0, 0.5], "fore_r": [-0.75, 0.6, -0.15], "arm_l": DOWN, "fore_l": FORE_DOWN,
           "hand_r": "flat", "palm_r": [0.15, -0.4, 1.0], "hand_l": "flat", "palm_l": [-1.0, 0.0, 0.0]})
}

pub fn think(_t: f64) -> Val {
    json!({"arm_r": [0.25, -0.55, 0.6], "fore_r": [-0.6, 0.75, 0.3], "arm_l": [0.3, -0.5, 0.8],
           "fore_l": [-0.95, 0.15, 0.25], "head": [0.1, -0.15, 1.0], "tilt": 0.12,
           "hand_r": "grip", "palm_r": [-0.6, 0.0, -0.8]})
}

pub fn slump(_t: f64) -> Val {
    // 片ひざをつく：左は立てひざ、右はひざを地面につける
    json!({"chest": [0.0, 0.8, 0.55], "spine": [0.0, 0.92, 0.35], "head": [0.0, -0.55, 1.0],
           "arm_l": [0.15, -0.6, 0.8], "fore_l": [-0.1, -0.85, 0.5], "arm_r": [0.3, -1.0, 0.25],
           "fore_r": [0.1, -1.0, 0.2], "thigh_l": [0.1, -0.15, 1.0], "shin_l": [0.0, -1.0, 0.05],
           "thigh_r": [0.05, -1.0, -0.2], "shin_r": [0.0, -0.15, -1.0], "bob": -0.42})
}

pub fn point(_t: f64) -> Val {
    json!({"arm_r": [0.35, 0.15, 0.95], "fore_r": [0.2, 0.15, 1.0], "arm_l": DOWN, "fore_l": FORE_DOWN,
           "hand_r": "point", "palm_r": [-0.6, -1.0, 0.0]})
}

pub fn smoke(_t: f64) -> Val {
    json!({"arm_r": [0.25, -0.5, 0.55], "fore_r": [-0.6, 0.75, 0.3], "arm_l": [0.3, -0.5, 0.8],
           "fore_l": [-0.95, 0.15, 0.25], "hand_r": "pinch", "palm_r": [-0.3, 0.0, -1.0]})
}

pub fn bow(_t: f64) -> Val {
    json!({"spine": [0.0, 0.85, 0.5], "chest": [0.0, 0.9, 0.3], "head": [0.0, -0.4, 1.0], "arm_l": DOWN, "arm_r": DOWN})
}

pub fn cheer(t: f64) -> Val {
    // 片手のばんざい（右手だけ）。こぶしをにぎる
    json!({"arm_r": [0.4, 1.0, 0.1], "fore_r": [0.0, 1.0, 0.1], "arm_l": DOWN, "fore_l": FORE_DOWN,
           "bob": 0.03 * s(t, 1.2).abs(), "hand_r": "fist", "palm_r": [-1.0, 0.0, 0.3]})
}

/// (ポーズの名前, 表示名, 関数)
pub const POSES: [(&str, &str, fn(f64) -> Val); 9] = [
    ("wave", "見送る（手をふる）", wave),
    ("crossed", "腕を組む", crossed),
    ("salute", "敬礼", salute),
    ("think", "考える", think),
    ("slump", "ひざをつく", slump),
    ("point", "指さす", point),
    ("smoke", "煙草", smoke),
    ("bow", "おじぎ", bow),
    ("cheer", "ばんざい（片手）", cheer),
];

pub fn pose(name: &str) -> Option<fn(f64) -> Val> {
    POSES.iter().find(|p| p.0 == name).map(|p| p.2)
}
