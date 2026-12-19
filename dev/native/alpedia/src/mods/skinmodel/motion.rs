//! プレイヤーの簡単なモーション（手で書いた動き。アニメーションのファイルは使わない。前の code/motion.py）。
//!
//! 状態ごとの姿勢（立つ・歩く・走る・跳ぶ／落ちる・ジェットパック・泳ぐ・座る）を数値で作り、なめらかに切り替える。
//! 骨の回転は「初期姿勢（T ポーズ）からの回転」をモデル座標で表して `Vrm::pose` に渡す。
//! 角度の向きは「骨の向きを、ある方向へ倒す」形で決める（右手系・左手系の取り違えが起きない）。
//!
//! MOD のモーション（`crate::client::addon::Pose` の形：秒 t → 辞書）の書き方は mods/README.md の「モーション」。

use std::collections::HashMap;
use std::f64::consts::PI;

use super::vrm::{qaxis, qinv, qmul, qnorm, qrot, Vrm, Q, QI};
use crate::util::v3::{self, V3};
use crate::util::{Val, ValExt};

pub const PARAMS: [&str; 17] = ["leg_l", "leg_r", "knee_l", "knee_r", "arm_l", "arm_r", "swing_l", "swing_r", "elbow_l", "elbow_r", "lean",
                                "twist", "bob", "head", "seat", "spread", "grip"];

const FINGERS: [&str; 5] = ["Thumb", "Index", "Middle", "Ring", "Little"];
const JOINT_SHARE: [f64; 3] = [1.0, 1.1, 0.8];

/// 手の形：指ごとの (曲げる角度 rad, 横に開く角度 rad)。親指は (手のひらへ寄せる角度, 曲げる角度)
pub fn hand_shape(name: &str) -> Option<[(f64, f64); 5]> {
    Some(match name {
        "relax" => [(0.35, 0.25), (0.3, 0.03), (0.38, 0.0), (0.46, -0.03), (0.54, -0.06)],
        "open" => [(0.1, 0.05), (0.04, 0.08), (0.04, 0.0), (0.05, -0.08), (0.06, -0.16)],
        "flat" => [(0.25, 0.05), (0.02, 0.0), (0.02, 0.0), (0.02, 0.0), (0.02, 0.0)],
        "fist" => [(0.75, 0.7), (1.45, 0.0), (1.5, 0.0), (1.5, 0.0), (1.45, 0.0)],
        "grip" => [(0.6, 0.45), (1.05, 0.0), (1.1, 0.0), (1.1, 0.0), (1.05, 0.0)],
        "point" => [(0.7, 0.6), (0.02, 0.0), (1.5, 0.0), (1.5, 0.0), (1.45, 0.0)],
        "peace" => [(0.75, 0.65), (0.02, 0.18), (0.02, -0.12), (1.5, 0.0), (1.45, 0.0)],
        "paw" => [(0.5, 0.35), (0.9, 0.0), (0.95, 0.0), (1.0, 0.0), (1.0, 0.0)],
        "pinch" => [(0.65, 0.35), (0.75, 0.0), (0.55, 0.0), (0.6, 0.0), (0.7, 0.0)],
        _ => return None,
    })
}

/// 体の状態（モーションに渡す）
#[derive(Clone, Copy, Debug, Default)]
pub struct State {
    /// 地面に沿った速さ（m/s）
    pub speed: f64,
    /// 上向きの速さ
    pub vup: f64,
    /// 地面に沿った速度
    pub tang: V3,
    pub on_ground: bool,
    /// ジェットパック
    pub flying: bool,
    /// 水につかっている割合（0〜1）
    pub water: f64,
    pub seated: bool,
    /// 視線の上下（rad）
    pub pitch: f64,
}

struct Hand {
    dir: V3,
    palm: V3,
    across: V3,
    /// 指 → [(ノード, 骨の向き)]
    fingers: Vec<(&'static str, Vec<(usize, V3)>)>,
    node: usize,
}

type Rot = HashMap<usize, Q>;

/// 1 人分のモーション
pub struct Motion {
    pub r: V3,
    pub u: V3,
    pub f: V3,
    node: HashMap<String, usize>,
    dir: HashMap<&'static str, V3>,
    hands: HashMap<&'static str, Hand>,
    hand_cache: HashMap<(String, String, u64), Rot>,
    pub leg_len: f64,
    /// 足もとから hips までの高さ（モデル座標）
    pub hips_h: f64,
    pub p: HashMap<&'static str, f64>,
    phase: f64,
    t: f64,
    blink_t: f64,
    blink: f64,
    emote_w: f64,
    emote_last: Option<(Rot, Val)>,
    rng: u64,
}

fn unit(v: V3) -> V3 {
    let n = v3::norm(v);
    if n > 1e-9 {
        v3::scl(v, 1.0 / n)
    } else {
        v
    }
}

/// 向き a を向き b に回す、いちばん小さい回転
pub fn arc(a: V3, b: V3) -> Q {
    let a = v3::scl(a, 1.0 / v3::norm(a).max(1e-12));
    let b = v3::scl(b, 1.0 / v3::norm(b).max(1e-12));
    let c = v3::dot(a, b);
    if c < -0.9999 {
        let mut ax = v3::cross(a, [1.0, 0.0, 0.0]);
        if v3::norm(ax) < 1e-6 {
            ax = v3::cross(a, [0.0, 1.0, 0.0]);
        }
        return qaxis(ax, PI);
    }
    let v = v3::cross(a, b);
    qnorm([v[0], v[1], v[2], 1.0 + c])
}

pub fn slerp(q0: Q, q1: Q, t: f64) -> Q {
    let mut q1 = q1;
    let mut d = super::vrm::qdot(q0, q1);
    if d < 0.0 {
        q1 = [-q1[0], -q1[1], -q1[2], -q1[3]];
        d = -d;
    }
    if d > 0.9995 {
        return qnorm([0, 1, 2, 3].map(|k| q0[k] + (q1[k] - q0[k]) * t));
    }
    let th = d.acos();
    let (a, b, s) = (((1.0 - t) * th).sin(), (t * th).sin(), th.sin());
    [0, 1, 2, 3].map(|k| (a * q0[k] + b * q1[k]) / s)
}

fn clip(x: f64, a: f64, b: f64) -> f64 {
    x.max(a).min(b)
}

/// Val の [x, y, z]（3 つの数）
fn v3val(v: &Val) -> Option<V3> {
    let a = v.as_array()?;
    let g = |k: usize| a.get(k).and_then(crate::util::val::as_f64).unwrap_or(0.0);
    Some([g(0), g(1), g(2)])
}

impl Motion {
    pub fn new(vrm: &Vrm) -> Motion {
        let (r, u, f) = vrm.basis();
        let h = vrm.human.clone();
        let p_ = |b: &str| vrm.bone_pos(b);
        let d = |a: &str, b: &str, default: V3| -> V3 {
            if h.contains_key(a) && h.contains_key(b) {
                let x = v3::sub(p_(b), p_(a));
                let n = v3::norm(x);
                if n > 1e-6 {
                    return v3::scl(x, 1.0 / n);
                }
            }
            default
        };
        let down = v3::neg(u);
        let mut dir = HashMap::new();
        dir.insert("leftUpperLeg", d("leftUpperLeg", "leftLowerLeg", down));
        dir.insert("rightUpperLeg", d("rightUpperLeg", "rightLowerLeg", down));
        dir.insert("leftLowerLeg", d("leftLowerLeg", "leftFoot", down));
        dir.insert("rightLowerLeg", d("rightLowerLeg", "rightFoot", down));
        dir.insert("leftUpperArm", d("leftUpperArm", "leftLowerArm", v3::neg(r)));
        dir.insert("rightUpperArm", d("rightUpperArm", "rightLowerArm", r));
        dir.insert("leftLowerArm", d("leftLowerArm", "leftHand", v3::neg(r)));
        dir.insert("rightLowerArm", d("rightLowerArm", "rightHand", r));
        let foot = if h.contains_key("leftFoot") { p_("leftFoot") } else { v3::madd(p_("leftLowerLeg"), u, -0.4) };
        let leg_len = v3::dist(p_("leftUpperLeg"), p_("leftLowerLeg")) + v3::dist(p_("leftLowerLeg"), foot);
        let hips_h = v3::dot(v3::sub(p_("hips"), vrm.bounds().0), u);
        let mut p: HashMap<&'static str, f64> = PARAMS.iter().map(|k| (*k, 0.0)).collect();
        p.insert("arm_l", 1.25);
        p.insert("arm_r", 1.25);
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1)
            ^ (vrm as *const Vrm as u64);
        let mut m = Motion {
            r, u, f, node: h, dir, hands: HashMap::new(), hand_cache: HashMap::new(), leg_len, hips_h, p, phase: 0.0, t: 0.0,
            blink_t: 0.0, blink: 0.0, emote_w: 0.0, emote_last: None, rng: seed | 1,
        };
        m.blink_t = m.uniform(1.0, 4.0);
        m.setup_hands(vrm);
        m
    }

    fn uniform(&mut self, a: f64, b: f64) -> f64 {
        // xorshift（まばたきの間だけに使う）
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng = x;
        a + (b - a) * ((x >> 11) as f64 / (1u64 << 53) as f64)
    }

    fn has(&self, b: &str) -> bool {
        self.node.contains_key(b)
    }

    // ---------------------------------------------------------------- 手と指
    /// 指の骨の並び・向きと、手のひらの向き（初期姿勢）を調べておく。指の骨が無いモデルでは何もしない
    fn setup_hands(&mut self, vrm: &Vrm) {
        let h = &self.node;
        let pp = |b: &str| vrm.bone_pos(b);
        for s in ["left", "right"] {
            if !h.contains_key(&format!("{s}Hand")) || !h.contains_key(&format!("{s}MiddleProximal")) {
                continue;
            }
            let hand = pp(&format!("{s}Hand"));
            let d_hand = unit(v3::sub(pp(&format!("{s}MiddleProximal")), hand));
            let mut across = if h.contains_key(&format!("{s}LittleProximal")) {
                v3::sub(pp(&format!("{s}IndexProximal")), pp(&format!("{s}LittleProximal")))
            } else {
                self.f
            };
            let mut palm = unit(v3::cross(d_hand, across)); // 手のひらの向き（甲の反対）
            if v3::dot(palm, self.u) > 0.0 {
                palm = v3::neg(palm); // 初期姿勢（T ポーズ）では手のひらは下向き
            }
            let mut fingers = vec![];
            for f in FINGERS {
                let names: Vec<String> = if f == "Thumb" && h.contains_key(&format!("{s}ThumbMetacarpal")) {
                    vec![format!("{s}ThumbMetacarpal"), format!("{s}ThumbProximal"), format!("{s}ThumbDistal")]
                } else {
                    vec![format!("{s}{f}Proximal"), format!("{s}{f}Intermediate"), format!("{s}{f}Distal")]
                };
                let names: Vec<String> = names.into_iter().filter(|n| h.contains_key(n)).collect();
                if names.is_empty() {
                    continue;
                }
                let mut chain: Vec<(usize, V3)> = vec![];
                for (k, n) in names.iter().enumerate() {
                    let d = if k + 1 < names.len() {
                        v3::sub(pp(&names[k + 1]), pp(n))
                    } else if let Some(last) = chain.last() {
                        last.1
                    } else {
                        d_hand
                    };
                    let d = v3::scl(d, 1.0 / v3::norm(d).max(1e-9));
                    chain.push((h[n], d));
                }
                fingers.push((f, chain));
            }
            across = v3::madd(across, d_hand, -v3::dot(across, d_hand));
            across = v3::scl(across, 1.0 / v3::norm(across).max(1e-9)); // 小指 → 人さし指（親指の側）
            let node = h[&format!("{s}Hand")];
            self.hands.insert(s, Hand { dir: d_hand, palm, across, fingers, node });
        }
    }

    /// 手の形 shape（名前の文字か、{指: [曲げ, 開き]} の辞書）→ {指の骨のノード: 四元数}。amount で弱める
    pub fn hand_quats(&mut self, side: &str, shape: &Val, amount: f64) -> Rot {
        if !self.hands.contains_key(side) {
            return Rot::new();
        }
        let key = shape.as_str().map(|s| (side.to_string(), s.to_string(), amount.to_bits()));
        if let Some(k) = &key {
            if let Some(r) = self.hand_cache.get(k) {
                return r.clone(); // 名前の形はいつも同じなので使い回す（毎フレーム・人数分）
            }
        }
        let relax = hand_shape("relax").unwrap();
        let sh: [(f64, f64); 5] = match shape {
            Val::String(s) => hand_shape(s).unwrap_or(relax),
            Val::Object(o) => {
                let mut out = relax;
                for (i, f) in FINGERS.iter().enumerate() {
                    if let Some(v) = o.get(*f).and_then(|v| v.as_array()) {
                        let g = |k: usize| v.get(k).and_then(crate::util::val::as_f64).unwrap_or(0.0);
                        out[i] = (g(0), g(1));
                    }
                }
                out
            }
            _ => relax,
        };
        let out = self.hand_quats_of(side, &sh, amount);
        if let Some(k) = key {
            self.hand_cache.insert(k, out.clone());
        }
        out
    }

    fn hand_quats_of(&self, side: &str, sh: &[(f64, f64); 5], amount: f64) -> Rot {
        let hd = &self.hands[side];
        let (palm, d_hand, across) = (hd.palm, hd.dir, hd.across);
        let mut out = Rot::new();
        for (f, chain) in &hd.fingers {
            let fi = FINGERS.iter().position(|x| x == f).unwrap_or(0);
            let (curl, spread) = (sh[fi].0 * amount, sh[fi].1 * amount);
            if *f == "Thumb" {
                // 親指：付け根（中手骨）を、手に沿う・手のひらの側へ・小指の側へ の向きにする。先の 2 つは手のひらの側へ曲げる
                let opp = curl;
                let want = v3::add(v3::add(v3::scl(d_hand, 0.85 - 0.3 * opp), v3::scl(palm, 0.2 + 0.55 * opp)),
                                   v3::scl(across, 0.55 - 1.05 * opp));
                let q0 = arc(chain[0].1, want);
                out.insert(chain[0].0, q0);
                let toward = qrot(qinv(q0), v3::madd(palm, across, -0.4));
                for (k, (node, d)) in chain.iter().enumerate().skip(1) {
                    let ax = v3::cross(*d, toward);
                    let n = v3::norm(ax);
                    out.insert(*node, if n > 1e-6 { qaxis(v3::scl(ax, 1.0 / n), spread * JOINT_SHARE[k.min(2)]) } else { QI });
                }
                continue;
            }
            for (k, (node, d)) in chain.iter().enumerate() {
                let ang = curl * JOINT_SHARE[k.min(2)];
                let ax = v3::cross(*d, palm);
                let n = v3::norm(ax);
                let mut q = if n > 1e-6 && ang.abs() > 1e-4 { qaxis(v3::scl(ax, 1.0 / n), ang) } else { QI };
                if k == 0 && spread.abs() > 1e-4 {
                    // 付け根で横に開く（人さし指側へ +。左右とも親指側が +）
                    q = qmul(q, qaxis(palm, if side == "right" { -spread } else { spread }));
                }
                out.insert(*node, q);
            }
        }
        out
    }

    /// 手首をひねって、手のひらを want（モデル座標の向き）へ向ける回転（手の骨、初期姿勢の向きで）
    fn palm_quat(&self, side: &str, arm_rot: Q, want: V3) -> Option<Q> {
        let hd = self.hands.get(side)?;
        let (d, p0) = (hd.dir, hd.palm);
        let mut t = qrot(qinv(arm_rot), want); // 前腕の向きに戻して考える
        t = v3::madd(t, d, -v3::dot(t, d));
        let mut p = v3::madd(p0, d, -v3::dot(p0, d));
        if v3::norm(t) < 1e-6 || v3::norm(p) < 1e-6 {
            return None;
        }
        t = v3::scl(t, 1.0 / v3::norm(t));
        p = v3::scl(p, 1.0 / v3::norm(p));
        let ang = v3::dot(v3::cross(p, t), d).atan2(v3::dot(p, t));
        let ang = ang.clamp(-2.0, 2.0); // 手首がねじれすぎないように
        Some(qaxis(d, ang))
    }

    // ---------------------------------------------------------------- 状態 → 目標の姿勢
    fn target(&self, st: &State) -> HashMap<&'static str, f64> {
        let speed = st.speed;
        let t = self.t;
        let mut p: HashMap<&'static str, f64> = PARAMS.iter().map(|k| (*k, 0.0)).collect();
        let mut set = |p: &mut HashMap<&'static str, f64>, kv: &[(&'static str, f64)]| {
            for (k, v) in kv {
                p.insert(k, *v);
            }
        };
        set(&mut p, &[("arm_l", 1.25), ("arm_r", 1.25), ("elbow_l", 0.15), ("elbow_r", 0.15), ("head", clip(st.pitch, -1.0, 1.0) * 0.5)]);
        let breath = (t * 2.0 * PI * 0.25).sin();
        if st.seated {
            set(&mut p, &[("leg_l", 1.45), ("leg_r", 1.45), ("knee_l", 1.45), ("knee_r", 1.45), ("arm_l", 1.3), ("arm_r", 1.3),
                          ("swing_l", 0.45), ("swing_r", 0.45), ("elbow_l", 0.7), ("elbow_r", 0.7), ("seat", 1.0),
                          ("lean", 0.05 + 0.01 * breath)]);
            return p;
        }
        if st.water > 0.5 && !st.on_ground {
            let k = (t * 2.0 * PI * 1.6).sin();
            let a = 0.85 + 0.3 * (t * 2.0 * PI * 0.8).sin();
            set(&mut p, &[("leg_l", 0.25 * k), ("leg_r", -0.25 * k), ("knee_l", 0.35 + 0.2 * k), ("knee_r", 0.35 - 0.2 * k),
                          ("arm_l", a), ("arm_r", a), ("swing_l", 0.5), ("swing_r", 0.5), ("elbow_l", 0.6), ("elbow_r", 0.6),
                          ("lean", 0.25)]);
            return p;
        }
        if st.flying {
            let w = (t * 2.0 * PI * 0.7).sin() * 0.04;
            set(&mut p, &[("leg_l", -0.15 + w), ("leg_r", -0.05 - w), ("knee_l", 0.35), ("knee_r", 0.25), ("arm_l", 1.05),
                          ("arm_r", 1.05), ("swing_l", -0.35), ("swing_r", -0.35), ("elbow_l", 0.25), ("elbow_r", 0.25), ("lean", 0.12)]);
            return p;
        }
        if !st.on_ground {
            let k = clip(-st.vup / 6.0, -1.0, 1.0); // 上がる時は脚を曲げ、落ちる時は伸ばして腕を広げる
            set(&mut p, &[("leg_l", 0.45 - 0.2 * k), ("leg_r", -0.05), ("knee_l", 0.8 - 0.4 * k), ("knee_r", 0.45 - 0.2 * k),
                          ("arm_l", 0.75 - 0.2 * k), ("arm_r", 0.75 - 0.2 * k), ("swing_l", 0.15), ("swing_r", 0.15),
                          ("elbow_l", 0.4), ("elbow_r", 0.4), ("lean", 0.05)]);
            return p;
        }
        // 地面の上：立つ・歩く・走る
        if speed < 0.25 {
            set(&mut p, &[("lean", 0.01 * breath), ("bob", 0.004 * breath), ("arm_l", 1.25 + 0.02 * breath), ("arm_r", 1.25 + 0.02 * breath)]);
            return p;
        }
        let run = clip((speed - 2.0) / 3.0, 0.0, 1.0);
        let walk = clip(speed / 1.2, 0.2, 1.0);
        let (s, c) = (self.phase.sin(), self.phase.cos());
        let amp = (0.32 + 0.3 * run) * walk;
        let kb = (0.55 + 0.8 * run) * walk;
        let arm = (0.3 + 0.35 * run) * walk;
        set(&mut p, &[("leg_l", amp * s), ("leg_r", -amp * s), ("knee_l", 0.08 + kb * c.max(0.0) + 0.15 * run),
                      ("knee_r", 0.08 + kb * (-c).max(0.0) + 0.15 * run), ("swing_l", -arm * s), ("swing_r", arm * s),
                      ("elbow_l", 0.25 + run), ("elbow_r", 0.25 + run), ("arm_l", 1.25 - 0.1 * run), ("arm_r", 1.25 - 0.1 * run),
                      ("lean", 0.04 + 0.16 * run), ("twist", 0.08 * s * walk),
                      ("bob", -(0.02 + 0.04 * run) * (1.0 - c.abs()) - 0.03 * run)]);
        p
    }

    /// 1 フレーム進めて、(骨の回転, hips のずれ, まばたき 0〜1, 座り具合 0〜1, 体の向きのずれ rad) を返す。
    /// emote：MOD のモーション（秒 → 辞書）、et：モーションを始めてからの秒
    pub fn update(&mut self, st: &State, dt: f64, emote: Option<&dyn Fn(f64) -> Val>, et: f64) -> (Rot, V3, f64, f64, f64) {
        let (rot, hips, blink, seat) = self.step(st, dt);
        self.emote(rot, hips, blink, seat, emote, et, dt)
    }

    fn step(&mut self, st: &State, dt: f64) -> (Rot, V3, f64, f64) {
        let dt = dt.clamp(0.0, 0.1);
        self.t += dt;
        let speed = st.speed;
        if st.on_ground && !st.seated && speed >= 0.25 {
            let run = ((speed - 2.0) / 3.0).clamp(0.0, 1.0);
            let stride = self.leg_len * (0.9 + 0.5 * run);
            self.phase = (self.phase + dt * PI * speed / stride.max(0.2)).rem_euclid(2.0 * PI);
        }
        let tgt = self.target(st);
        let a = 1.0 - (-dt * 14.0).exp();
        for k in PARAMS {
            let cur = self.p[k];
            self.p.insert(k, cur + (tgt[k] - cur) * a);
        }
        // まばたき
        self.blink_t -= dt;
        if self.blink_t <= 0.0 {
            self.blink_t = self.uniform(2.0, 5.5);
        }
        let x = self.blink_t;
        self.blink = if x < 0.14 { (1.0 - (x - 0.07).abs() / 0.07).max(0.0) } else { 0.0 };
        let hips = v3::scl(self.u, self.p["bob"] * (self.hips_h / 0.95));
        (self.rotations(), hips, self.blink, self.p["seat"])
    }

    // ---------------------------------------------------------------- 姿勢 → 骨の回転
    pub fn rotations(&mut self) -> Rot {
        let p = self.p.clone();
        let (r, u, f) = (self.r, self.u, self.f);
        let mut out = Rot::new();
        let tilt = |dir: &HashMap<&'static str, V3>, bone: &str, toward: V3, ang: f64| -> Q {
            let b = dir.get(bone).copied().unwrap_or(u);
            let mut ax = v3::cross(b, toward);
            if v3::norm(ax) < 1e-6 {
                ax = r;
            }
            qaxis(ax, ang)
        };
        let h = self.node.clone();
        let mut put = |out: &mut Rot, bone: &str, q: Q| {
            if let Some(&n) = h.get(bone) {
                let v = match out.get(&n) {
                    Some(o) => qmul(q, *o),
                    None => q,
                };
                out.insert(n, v);
            }
        };
        let side = v3::cross(v3::neg(u), f); // 脚を前後に振る軸
        for (s_, leg, knee) in [("left", "leg_l", "knee_l"), ("right", "leg_r", "knee_r")] {
            let (th, kn) = (p[leg], p[knee].max(0.0));
            put(&mut out, &format!("{s_}UpperLeg"), qaxis(side, th));
            put(&mut out, &format!("{s_}LowerLeg"), qaxis(side, -kn));
            put(&mut out, &format!("{s_}Foot"), qaxis(side, if p["seat"] < 0.5 { -(th - kn) * 0.8 } else { 0.0 }));
        }
        for (s_, arm, sw, el) in [("left", "arm_l", "swing_l", "elbow_l"), ("right", "arm_r", "swing_r", "elbow_r")] {
            let ua = if s_ == "left" { "leftUpperArm" } else { "rightUpperArm" };
            let la = if s_ == "left" { "leftLowerArm" } else { "rightLowerArm" };
            let down = tilt(&self.dir, ua, v3::neg(u), p[arm]);
            put(&mut out, ua, qmul(qaxis(side, p[sw]), down));
            put(&mut out, la, tilt(&self.dir, la, f, p[el]));
        }
        put(&mut out, "hips", qaxis(u, p["twist"]));
        let lean = qaxis(v3::cross(u, f), p["lean"]);
        put(&mut out, "spine", qmul(lean, qaxis(u, -p["twist"] * 1.6)));
        let ch = if self.has("upperChest") { "upperChest" } else { "chest" };
        put(&mut out, ch, qaxis(v3::cross(u, f), p["lean"] * 0.4));
        put(&mut out, "neck", qaxis(v3::cross(u, v3::neg(f)), p["head"] * 0.4 - p["lean"] * 0.5));
        put(&mut out, "head", qaxis(v3::cross(u, v3::neg(f)), p["head"] * 0.6 - p["lean"] * 0.3));
        // 指：ふだんは力を抜いて軽く曲げる。座っている間は握る
        for s_ in ["left", "right"] {
            let shape = Val::String(if p["seat"] > 0.5 { "grip" } else { "relax" }.into());
            out.extend(self.hand_quats(s_, &shape, 1.0));
        }
        out
    }

    // ---------------------------------------------------------------- MOD のモーション
    #[allow(clippy::too_many_arguments)]
    fn emote(&mut self, rot: Rot, hips: V3, blink: f64, seat: f64, emote: Option<&dyn Fn(f64) -> Val>, et: f64, dt: f64) -> (Rot, V3, f64, f64, f64) {
        let a = 1.0 - (-dt * 8.0).exp();
        if let Some(fn_) = emote {
            let pose = fn_(et);
            let pose = if pose.is_object() { pose } else { Val::Object(Default::default()) };
            let q = self.emote_quats(&pose);
            self.emote_last = Some((q, pose));
            self.emote_w += (1.0 - self.emote_w) * a;
        } else {
            self.emote_w *= 1.0 - a;
        }
        let w = self.emote_w;
        let Some((quats, pose)) = self.emote_last.as_ref().filter(|_| w >= 1e-3) else {
            return (rot, hips, blink, seat, 0.0);
        };
        let mut out = rot.clone();
        for (n, q) in quats {
            out.insert(*n, slerp(rot.get(n).copied().unwrap_or(QI), *q, w));
        }
        let hips = v3::add(v3::scl(hips, 1.0 - w), v3::scl(self.u, pose.f("bob", 0.0) * w));
        let blink = match pose.get("blink").and_then(crate::util::val::as_f64) {
            Some(b) => blink * (1.0 - w) + b * w,
            None => blink,
        };
        (out, hips, blink, seat, pose.f("face", 0.0) * w)
    }

    /// 体の向きの (外または右, 上, 前) → モデル座標
    fn body(&self, v: V3, side: Option<&str>) -> V3 {
        let x = if side == Some("left") { -v[0] } else { v[0] };
        let d = v3::add(v3::add(v3::scl(self.r, x), v3::scl(self.u, v[1])), v3::scl(self.f, v[2]));
        let n = v3::norm(d);
        if n > 1e-9 {
            v3::scl(d, 1.0 / n)
        } else {
            self.u
        }
    }

    fn emote_quats(&mut self, pose: &Val) -> Rot {
        let h = self.node.clone();
        let mut out = Rot::new();
        let pv = |k: &str| pose.get(k).and_then(v3val);
        for (s_, sl) in [("left", "l"), ("right", "r")] {
            for (upper, lower, ku, kl) in [(format!("{s_}UpperArm"), format!("{s_}LowerArm"), format!("arm_{sl}"), format!("fore_{sl}")),
                                           (format!("{s_}UpperLeg"), format!("{s_}LowerLeg"), format!("thigh_{sl}"), format!("shin_{sl}"))] {
                if !h.contains_key(&upper) {
                    continue;
                }
                let dir_u = self.dir.get(upper.as_str()).copied().unwrap_or(self.u);
                let dir_l = self.dir.get(lower.as_str()).copied().unwrap_or(self.u);
                let mut qu = None;
                let mut ql = None;
                if let Some(v) = pv(&ku) {
                    let q = arc(dir_u, self.body(v, Some(s_)));
                    out.insert(h[&upper], q);
                    qu = Some(q);
                }
                if let (Some(v), true) = (pv(&kl), h.contains_key(&lower)) {
                    let mut t = self.body(v, Some(s_));
                    if let Some(q) = qu {
                        t = qrot(qinv(q), t);
                    }
                    let q = arc(dir_l, t);
                    out.insert(h[&lower], q);
                    ql = Some(q);
                    let foot = format!("{s_}Foot");
                    if upper.contains("Leg") && h.contains_key(&foot) {
                        let tot = match qu {
                            Some(u) => qmul(u, q),
                            None => q,
                        };
                        out.insert(h[&foot], qinv(tot)); // 足先は地面と平行のまま
                    }
                }
                if upper.contains("Arm") {
                    if let Some(shape) = pose.get(&format!("hand_{sl}")) {
                        let hq = self.hand_quats(s_, shape, 1.0);
                        out.extend(hq);
                    }
                    if let (Some(pw), Some(qu)) = (pv(&format!("palm_{sl}")), qu) {
                        if self.hands.contains_key(s_) {
                            let arm = qmul(qu, ql.unwrap_or(QI));
                            if let Some(tw) = self.palm_quat(s_, arm, self.body(pw, Some(s_))) {
                                // ひねりは前腕に 6 割、手首に 4 割（手首だけをひねると、肌がしぼったようにねじれる）
                                let d = self.hands[s_].dir;
                                let tv = [tw[0], tw[1], tw[2]];
                                let sg = if v3::dot(tv, d) >= 0.0 { 1.0 } else { -1.0 };
                                let ang = 2.0 * v3::norm(tv).atan2(tw[3]) * sg;
                                if h.contains_key(&lower) {
                                    out.insert(h[&lower], qmul(ql.unwrap_or(QI), qaxis(d, ang * 0.6)));
                                }
                                out.insert(self.hands[s_].node, qaxis(d, ang * 0.4));
                            }
                        }
                    }
                }
            }
        }
        let ch = if self.has("upperChest") { "upperChest" } else { "chest" };
        for (key, bone) in [("spine", "spine"), ("chest", ch)] {
            if let (Some(v), Some(&n)) = (pv(key), h.get(bone)) {
                out.insert(n, arc(self.u, self.body(v, None)));
            }
        }
        if let (Some(tw), Some(&n)) = (pose.get("twist").and_then(crate::util::val::as_f64), h.get("hips")) {
            out.insert(n, qaxis(self.u, tw));
        }
        if (pose.get("head").is_some() || pose.get("tilt").is_some()) && h.contains_key("head") {
            let f = self.body(pv("head").unwrap_or([0.0, 0.0, 1.0]), None);
            let q = arc(self.f, f);
            out.insert(h["head"], qmul(qaxis(f, pose.f("tilt", 0.0)), q));
        }
        out
    }
}
