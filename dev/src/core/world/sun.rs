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

/// 太陽のふちの高さがこれより低いと、直接の光は当たらない（ラジアン）
const DAWN: f64 = -0.02;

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

    /// 点 p に直接当たる太陽の光（0：夜・日陰、1：日が当たる。シェーダーの direct と同じ）。太陽光パネルの発電はこれに比例する
    pub fn sunshine(&self, p: V3) -> f64 {
        self.sun_height(p).map_or(1.0, |g| smoothstep(DAWN, 0.05, g))
    }

    /// 天体 pi の上の、中心からの向き d の所で、日の出から次の日の入りまで：(日の出の時刻, 昼の長さ, 1 日の長さ)（秒）。
    /// 太陽が pi のまわりを回って見えるワールドだけ（無ければ None）。月などの影は数えない
    pub fn day_of(&self, pi: usize, d: V3) -> Option<(f64, f64, f64)> {
        const N: usize = 720;
        let o = self.planets[self.sun_index()?].orbit.as_ref().filter(|o| o.parent == pi && o.omega.abs() > 1e-9)?;
        let len = std::f64::consts::TAU / o.omega.abs();
        let r = self.planets[pi].radius;
        let p = v3::scl(d, r * 1.0005);
        let h: Vec<f64> = (0..N).map(|k| sun_gap(p, v3::unit(v3::sub(o.at(len * k as f64 / N as f64).0, p)), [0.0; 3], r)).collect();
        // 極の近くでは太陽が地平線のあたりを回るので、真ん中の高さを境にする
        let (lo, hi) = h.iter().fold((f64::MAX, f64::MIN), |a, x| (a.0.min(*x), a.1.max(*x)));
        let edge = 0.03f64.min(0.5 * (lo + hi));
        let up = (0..N).find(|&k| h[k] >= edge && h[(k + N - 1) % N] < edge)?;
        let n = (0..N).take_while(|j| h[(up + j) % N] >= edge).count();
        Some((len * up as f64 / N as f64, len * n as f64 / N as f64, len))
    }
}
