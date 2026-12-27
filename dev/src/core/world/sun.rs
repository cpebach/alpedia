//! ワールド：太陽の光。担当：ワールド。
//!
//! 太陽（恒星）に向いた面が昼、裏側が夜になる。球の影は、点から見た「太陽と天体のふちの間の角度」で決める
//! （地面に立つ人なら太陽の高さそのもの。0 で日の出・日の入り）。同じ式で、月が太陽を隠す日食・月食も出る。
//! 画面のシェーダー（view/shader.wgsl の sun_gap）と同じ式。

use super::World;
use crate::core::planet::smoothstep;
use crate::util::v3::{self, V3};

/// 点 p から見た、太陽の向き s と天体（中心 c・半径 r）のふちの間の角度（ラジアン。負なら隠れている）
pub fn sun_gap(p: V3, s: V3, c: V3, r: f64) -> f64 {
    let v = v3::sub(c, p);
    let d = v3::norm(v).max(1e-9);
    let a = (v3::dot(v, s) / d).clamp(-1.0, 1.0).acos();
    a - (r / d).min(1.0).asin()
}

impl World {
    /// 太陽（最初の恒星）の番号
    pub fn sun_index(&self) -> Option<usize> {
        self.planets.iter().position(|p| p.star)
    }

    /// 点 p から太陽への向き（太陽が無ければ None）
    pub fn sun_dir(&self, p: V3) -> Option<V3> {
        self.sun_index().map(|i| v3::unit(v3::sub(self.planets[i].center, p)))
    }

    /// 点 p の、太陽と天体のふちの間の角度（いちばん小さい物。ラジアン。太陽が無ければ None）
    pub fn sun_height(&self, p: V3) -> Option<f64> {
        let s = self.sun_dir(p)?;
        Some(self.planets.iter().filter(|x| !x.star).map(|x| sun_gap(p, s, x.center, x.radius)).fold(std::f64::consts::PI, f64::min))
    }

    /// 点 p の昼の度合い（0：夜、1：昼。日の出・日の入りの前後はなめらかに変わる。太陽の無いワールドは 1）
    pub fn daylight(&self, p: V3) -> f64 {
        self.sun_height(p).map_or(1.0, |g| smoothstep(-0.15, 0.12, g))
    }
}
