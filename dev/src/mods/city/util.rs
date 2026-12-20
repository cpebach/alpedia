//! 街 MOD の小さな道具：向きのフレーム・回転・種から作る乱数・地表の高さ・ハッシュ。

use crate::core::planet::Planet;
use crate::util::rng::Rng;
use crate::util::v3::{self, M3, V3};
use crate::util::ValExt;

/// 長さ 1 に
pub fn unit(a: V3) -> V3 {
    let n = norm(a);
    [a[0] / n, a[1] / n, a[2] / n]
}

/// 長さ（sqrt(x²+y²+z²)）
pub fn norm(a: V3) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

pub fn add(a: V3, b: V3) -> V3 {
    v3::add(a, b)
}
pub fn sub(a: V3, b: V3) -> V3 {
    v3::sub(a, b)
}
pub fn scl(a: V3, k: f64) -> V3 {
    v3::scl(a, k)
}
pub fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn cross(a: V3, b: V3) -> V3 {
    v3::cross(a, b)
}
/// a + b * k
pub fn madd(a: V3, b: V3, k: f64) -> V3 {
    [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k]
}
/// 要素ごとの積
pub fn mul(a: V3, b: V3) -> V3 {
    [a[0] * b[0], a[1] * b[1], a[2] * b[2]]
}
/// 惑星中心 pc から p への向き
pub fn dir_from(pc: V3, p: V3) -> V3 {
    unit(sub(p, pc))
}

/// up を y 軸にした直交フレーム（行が x, y, z 軸）。ref の既定は +Z（元の cities._frame）
pub fn frame(up: V3, refv: Option<V3>) -> M3 {
    let up = unit(up);
    let mut r = refv.unwrap_or([0.0, 0.0, 1.0]);
    if dot(up, r).abs() > 0.95 {
        r = [1.0, 0.0, 0.0];
    }
    let z = unit(madd(r, up, -dot(r, up)));
    let x = cross(up, z);
    [x, up, z]
}

/// 軸 axis のまわりに ang 回す行列（元の cities._rot。axis は長さ 1 でなくてよい）
pub fn rot(axis: V3, ang: f64) -> M3 {
    let a = unit(axis);
    let k = [[0.0, -a[2], a[1]], [a[2], 0.0, -a[0]], [-a[1], a[0], 0.0]];
    let kk = v3::mm(&k, &k);
    let (s, c) = (ang.sin(), 1.0 - ang.cos());
    let mut m = v3::eye();
    for i in 0..3 {
        for j in 0..3 {
            m[i][j] += s * k[i][j] + c * kk[i][j];
        }
    }
    m
}

/// "|" でつないだ鍵の SHA-256 の先頭 8 バイトを種にした乱数（元の cities._rng(*keys)）
pub fn rng_of(key: &str) -> Rng {
    let h = crate::net::auth::sha256(key.as_bytes());
    let mut b = [0u8; 8];
    b.copy_from_slice(&h[..8]);
    Rng::from_u128(u64::from_le_bytes(b) as u128)
}

/// 四捨五入して整数に
pub fn round_i(x: f64) -> i64 {
    x.round() as i64
}

/// 惑星の (地表の半径, 水面の半径)（元の cities._ground。キャッシュのタイルを作らずノイズから）
pub fn ground(pl: &Planet, dirs: &[V3]) -> (Vec<f64>, Vec<f64>) {
    let v = pl.tile_values(dirs);
    (v.iter().map(|x| x[0]).collect(), v.iter().map(|x| x[1]).collect())
}

/// 大気圧（無ければ 101.3）。0 以下は空気が無い
pub fn air_pressure(pl: &Planet) -> f64 {
    match pl.defn.get("atmosphere_pressure") {
        Some(v) if v.is_null() => 0.0,
        Some(v) => crate::util::val::as_f64(v).unwrap_or(0.0),
        None => 101.3,
    }
}

/// np.linspace(0, 2π, n, endpoint=False)
pub fn ring_angles(n: usize) -> Vec<f64> {
    let step = 2.0 * std::f64::consts::PI / n as f64;
    (0..n).map(|k| k as f64 * step).collect()
}

/// フィボナッチ球面の n 点（th0 はずらす角）
pub fn fib_dirs(n: usize, th0: f64) -> Vec<V3> {
    let gold = std::f64::consts::PI * (1.0 + 5f64.sqrt());
    (0..n)
        .map(|i| {
            let k = i as f64 + 0.5;
            let phi = (1.0 - 2.0 * k / n as f64).acos();
            let th = gold * k + th0;
            [th.cos() * phi.sin(), phi.cos(), th.sin() * phi.sin()]
        })
        .collect()
}

/// 向き dirs のそれぞれについて、半径 rings（m）の輪に水がある割合（元の cities.water_near）
pub fn water_near(pl: &Planet, dirs: &[V3], rings: &[f64], n: usize) -> Vec<Vec<f64>> {
    if !pl.has_water() || dirs.is_empty() {
        return vec![vec![0.0; rings.len()]; dirs.len()];
    }
    let a = ring_angles(n);
    let mut pts = Vec::with_capacity(dirs.len() * rings.len() * n);
    for d in dirs {
        let f = frame(*d, None);
        for rr in rings {
            for aa in &a {
                let off = add(scl(f[0], aa.cos()), scl(f[2], aa.sin()));
                pts.push(unit(madd(*d, off, rr / pl.radius)));
            }
        }
    }
    let (r, w) = ground(pl, &pts);
    let mut out = vec![];
    for i in 0..dirs.len() {
        let mut row = vec![];
        for j in 0..rings.len() {
            let mut c = 0.0;
            for k in 0..n {
                let q = (i * rings.len() + j) * n + k;
                if w[q] > r[q] + 0.2 {
                    c += 1.0;
                }
            }
            row.push(c / n as f64);
        }
        out.push(row);
    }
    out
}

// ---------------------------------------------------------------- ハッシュ（毎回同じ）

/// 数の並びのハッシュ（splitmix64 で混ぜる。毎回同じ）
pub fn mix_hash(items: &[u64]) -> u64 {
    let mut h: u64 = 0x243f_6a88_85a3_08d3;
    for &x in items {
        let mut z = (h ^ x).wrapping_add(0x9e37_79b9_7f4a_7c15);
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        h = z ^ (z >> 31);
    }
    h
}

/// 文字の安定したハッシュ（SHA-256 から。毎回同じ値）
pub fn stable_hash(s: &str) -> u64 {
    let h = crate::net::auth::sha256(s.as_bytes());
    let mut b = [0u8; 8];
    b.copy_from_slice(&h[..8]);
    u64::from_le_bytes(b) & 0x7fff_ffff_ffff_ffff
}

/// 0..pop から重ならずに size 個（並びは乱数のまま）
pub fn choice_noreplace(r: &mut Rng, pop: usize, size: usize) -> Vec<usize> {
    let mut v = r.permutation(pop);
    v.truncate(size.min(pop));
    v
}

/// 百分位数（線形補間）
pub fn percentile(v: &[f64], q: f64) -> f64 {
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    if s.is_empty() {
        return f64::NAN;
    }
    let pos = q / 100.0 * (s.len() - 1) as f64;
    let lo = pos.floor() as usize;
    let hi = (lo + 1).min(s.len() - 1);
    let t = pos - lo as f64;
    s[lo] + (s[hi] - s[lo]) * t
}

/// 行が軸のフレームを列が軸の行列に
pub fn cols(f: M3) -> M3 {
    v3::transpose(&f)
}

/// 惑星の値（defn）を読む
pub fn defn_f(pl: &Planet, k: &str, d: f64) -> f64 {
    pl.defn.f(k, d)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn small_tools() {
        assert_eq!(mix_hash(&[1, 2, 3]), mix_hash(&[1, 2, 3]));
        assert_ne!(mix_hash(&[1, 2, 3]), mix_hash(&[3, 2, 1]));
        assert_eq!(round_i(2.5), 3);
        assert_eq!(round_i(-2.4), -2);
        let mut r = Rng::new(3);
        let mut c = choice_noreplace(&mut r, 20, 8);
        c.sort();
        c.dedup();
        assert_eq!(c.len(), 8);
        assert_eq!(percentile(&[1.0, 2.0, 3.0, 4.0, 5.0], 50.0), 3.0);
    }
}
