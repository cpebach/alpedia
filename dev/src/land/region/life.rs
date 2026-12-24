//! 区画の一生（X-57）：成長・破壊・衰退を、時間を進めながら決める。
//!
//! どの区画も活性度（Activity）と保存耐性（Resistance）を持つ。1 歩（STEP 年）ごとに、活性度は場所の力（地価）と、
//! 隣の区画の活性度に引かれて動く。
//! - 成長：活性度が BUILD を越えると建て替わり（高くなる）、隣とまとまる。耐性の高い区画（寺社・史跡・岩の上）はそのまま残るので、
//!   高い建物の間に古い物が虫食いに残る
//! - 破壊：災害・戦災（Shock）の範囲の活性度は 0 になり、耐性の低い建物は更地になって、計画の格子で建て直される
//! - 衰退：場所の力が尽きる（鉱脈が尽きる・国境が動く・町外れ）と活性度が下がり、RUIN を割ると廃墟になる

use crate::land::city::util::rng_of;
use crate::util::rng::Rng;

use super::history::{Hamlet, Role};

/// 1 歩の年数と、歩数
pub const STEP: i32 = 25;
pub const STEPS: usize = 12;
/// 建て替わる・廃墟になる活性度
pub const BUILD: f64 = 0.62;
pub const RUIN: f64 = 0.16;
/// これ以上なら壊れず、建て替わらない
pub const KEEP: f64 = 0.7;
/// 1 歩で場所の力に近づく割合と、隣に引かれる割合
const PULL: f64 = 0.3;
const SPREAD: f64 = 0.15;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum State {
    /// 建ったときのまま
    #[default]
    Old,
    /// 建て替わった（回数は Life::built）
    Grown,
    /// 災害・戦災で壊れ、建て直された
    Rebuilt,
    /// 人が住まなくなった
    Ruin,
}

#[derive(Clone, Copy, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Life {
    /// 活性度 0..1
    pub act: f64,
    /// 保存耐性 0..1
    pub hold: f64,
    pub state: State,
    /// 建て替わった回数
    pub built: u8,
    /// いちばん後に建った歩
    pub at: u8,
}

impl Life {
    pub fn new(act: f64, hold: f64) -> Life {
        Life { act, hold, ..Life::default() }
    }

    /// 1 歩進める。force：場所の力 0..1、near：隣の活性度の平均、t：今の歩
    pub fn step(&mut self, force: f64, near: f64, t: usize) {
        self.act = (self.act + PULL * (force - self.act) + SPREAD * (near - self.act)).clamp(0.0, 1.0);
        let new = t.saturating_sub(self.at as usize) >= 3;
        if self.act > BUILD && self.hold < KEEP && new && self.built < 3 {
            self.built += 1;
            self.at = t as u8;
            self.state = State::Grown;
        } else if self.act < RUIN && force < RUIN {
            self.state = State::Ruin;
        } else if self.state == State::Ruin {
            self.state = State::Rebuilt; // 人が戻る
            self.at = t as u8;
        }
    }

    /// 災害・戦災に遭う。壊れたら true
    pub fn shock(&mut self, t: usize) -> bool {
        self.act = 0.0;
        if self.hold >= KEEP {
            return false;
        }
        self.state = State::Rebuilt;
        self.at = t as u8;
        true
    }
}

/// 災害・戦災
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub struct Shock {
    /// 場所の中の (x, z) と半径（m）
    pub at: [f64; 2],
    pub r: f64,
    /// 起きた歩
    pub t: usize,
    /// 戦災か（でなければ大火・地震）
    pub war: bool,
}

/// 街（半径 rk m）に起きた災害：旧市街のまわりに 1〜2 回
pub fn shocks(r: &mut Rng, rk: f64) -> Vec<Shock> {
    let n = 1 + (r.random() < 0.3) as usize;
    (0..n).map(|k| {
        let (a, d) = (r.uniform(0.0, std::f64::consts::TAU), r.uniform(0.1, 0.45) * rk);
        Shock { at: [a.cos() * d, a.sin() * d], r: r.uniform(0.13, 0.2) * rk, t: 5 + 3 * k as usize, war: r.random() < 0.5 }
    }).collect()
}

/// 集落の衰え 0..1。鉱脈が尽きた鉱山・国境が動いて人の通らなくなった関所・街道から外れた村が衰える
pub fn town_decay(key: &str, h: &Hamlet, ore: f64) -> f64 {
    let mut r = rng_of(&format!("life|{key}"));
    // 場所の力と、それが尽きる歩
    let (force, end) = match h.role {
        // 鉱脈が細いほど早く尽きる
        Role::Mine => (0.8, r.uniform(2.5, 9.5) + 5.0 * ore),
        Role::Border => (0.8, if r.random() < 0.3 { r.uniform(3.0, 7.0) } else { f64::INFINITY }),
        Role::Hidden => (0.35, if r.random() < 0.3 { r.uniform(4.0, 9.0) } else { f64::INFINITY }),
        _ => (0.35 + 0.6 * h.size.min(1.0).max(h.flow), if h.flow < 0.004 && r.random() < 0.35 { r.uniform(4.0, 9.0) } else { f64::INFINITY }),
    };
    let mut l = Life::new(force, 0.2);
    for t in 0..STEPS {
        let f = if (t as f64) < end { force } else { 0.0 };
        l.step(f, if f > 0.0 { l.act } else { 0.0 }, t);
    }
    ((0.3 - l.act) / 0.3).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(force: impl Fn(usize) -> f64, hold: f64) -> Life {
        let mut l = Life::new(0.3, hold);
        for t in 0..STEPS {
            l.step(force(t), l.act, t);
        }
        l
    }

    #[test]
    fn growth_keeps_shrines_and_decline_leaves_ruins() {
        let (a, b) = (run(|_| 0.95, 0.15), run(|_| 0.95, 0.95));
        assert!(a.built >= 2 && a.state == State::Grown, "{a:?}");
        assert!(b.built == 0 && b.state == State::Old, "寺社は建て替わらない {b:?}");
        let c = run(|t| if t < 4 { 0.8 } else { 0.0 }, 0.15);
        assert!(c.state == State::Ruin && c.act < RUIN, "{c:?}");
    }

    #[test]
    fn shocks_reset_only_weak_lots() {
        let (mut a, mut b) = (Life::new(0.6, 0.15), Life::new(0.6, 0.95));
        assert!(a.shock(5) && !b.shock(5));
        assert!(a.act == 0.0 && b.act == 0.0 && a.state == State::Rebuilt && b.state == State::Old);
    }
}
