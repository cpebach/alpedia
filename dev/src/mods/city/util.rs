//! 街 MOD の小さな道具：向きのフレーム・回転・種から作る乱数・地表の高さ・Python と同じハッシュ。

use crate::core::planet::Planet;
use crate::util::nprand::Rng;
use crate::util::v3::{self, M3, V3};
use crate::util::ValExt;

/// 長さ 1 に（numpy の v / np.linalg.norm(v) と同じ順の計算）
pub fn unit(a: V3) -> V3 {
    let n = norm(a);
    [a[0] / n, a[1] / n, a[2] / n]
}

/// np.linalg.norm と同じ（sqrt(x²+y²+z²)）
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

/// Python の round（偶数への丸め）を整数に
pub fn py_round(x: f64) -> i64 {
    let r = x.round();
    if (x - x.trunc()).abs() == 0.5 {
        let t = x.trunc();
        if (t as i64) % 2 == 0 {
            return t as i64;
        }
        return r as i64;
    }
    r as i64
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

// ---------------------------------------------------------------- Python のハッシュ（数の tuple だけ。毎回同じ）

const PY_MOD: u64 = (1u64 << 61) - 1;
const PY_BITS: u32 = 61;

/// Python の hash(float)
pub fn py_hash_f64(v: f64) -> i64 {
    if v.is_nan() || v.is_infinite() {
        return 0;
    }
    let (mut m, mut e) = frexp(v);
    let mut sign: i64 = 1;
    if m < 0.0 {
        sign = -1;
        m = -m;
    }
    let mut x: u64 = 0;
    while m != 0.0 {
        x = ((x << 28) & PY_MOD) | (x >> (PY_BITS - 28));
        m *= 268435456.0;
        e -= 28;
        let y = m as u64;
        m -= y as f64;
        x += y;
        if x >= PY_MOD {
            x -= PY_MOD;
        }
    }
    let e = if e >= 0 { (e as u32) % PY_BITS } else { PY_BITS - 1 - (((-1 - e) as u32) % PY_BITS) };
    x = ((x << e) & PY_MOD) | (x >> (PY_BITS - e));
    let mut r = x as i64 * sign;
    if r == -1 {
        r = -2;
    }
    r
}

fn frexp(v: f64) -> (f64, i32) {
    if v == 0.0 {
        return (0.0, 0);
    }
    let bits = v.to_bits();
    let exp = ((bits >> 52) & 0x7ff) as i32;
    if exp == 0 {
        let (m, e) = frexp(v * (1u64 << 54) as f64);
        return (m, e - 54);
    }
    let e = exp - 1022;
    let m = f64::from_bits((bits & !(0x7ffu64 << 52)) | (1022u64 << 52));
    (m, e)
}

/// Python の hash(int)
pub fn py_hash_i64(n: i64) -> i64 {
    let a = (n.unsigned_abs() % PY_MOD) as i64;
    let mut r = if n < 0 { -a } else { a };
    if r == -1 {
        r = -2;
    }
    r
}

/// Python の hash(tuple)（要素のハッシュから）
pub fn py_hash_tuple(items: &[i64]) -> i64 {
    const P1: u64 = 11400714785074694791;
    const P2: u64 = 14029467366897019727;
    const P5: u64 = 2870177450012600261;
    let mut acc = P5;
    for &h in items {
        acc = acc.wrapping_add((h as u64).wrapping_mul(P2));
        acc = acc.rotate_left(31);
        acc = acc.wrapping_mul(P1);
    }
    acc = acc.wrapping_add((items.len() as u64) ^ (P5 ^ 3527539));
    if acc == u64::MAX {
        return 1546275796;
    }
    acc as i64
}

/// 文字の安定したハッシュ（元は Python の hash(str) で、起動ごとに変わっていた。ここでは SHA-256 から毎回同じ値）
pub fn stable_hash(s: &str) -> u64 {
    let h = crate::net::auth::sha256(s.as_bytes());
    let mut b = [0u8; 8];
    b.copy_from_slice(&h[..8]);
    u64::from_le_bytes(b) & 0x7fff_ffff_ffff_ffff
}

/// numpy の rng.choice(pop, size, replace=False)（Floyd の方法＋並べ替え。pop が 10000 以下のとき numpy と同じ並び）
pub fn choice_noreplace(r: &mut Rng, pop: usize, size: usize) -> Vec<usize> {
    let size = size.min(pop);
    if size == 0 {
        return vec![];
    }
    let set_size = (1.2 * size as f64) as u64;
    let mut mask = set_size;
    for s in [1, 2, 4, 8, 16, 32] {
        mask |= mask >> s;
    }
    let set_size = (1 + mask) as usize;
    let mut hs = vec![u64::MAX; set_size];
    let mut idx = vec![0usize; size];
    for j in (pop - size)..pop {
        let val = r.integers(0, j as i64 + 1) as u64;
        let mut loc = (val & mask) as usize;
        while hs[loc] != u64::MAX && hs[loc] != val {
            loc = (loc + 1) & mask as usize;
        }
        if hs[loc] == u64::MAX {
            hs[loc] = val;
            idx[j + size - pop] = val as usize;
        } else {
            let mut loc = (j as u64 & mask) as usize;
            while hs[loc] != u64::MAX {
                loc = (loc + 1) & mask as usize;
            }
            hs[loc] = j as u64;
            idx[j + size - pop] = j;
        }
    }
    r.shuffle(&mut idx);
    idx
}

/// numpy の percentile（線形補間）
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

/// 行が軸のフレームを列が軸の行列に（np.stack(..., axis=1)）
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
    fn py_hashes() {
        // Python: hash(1.25) == 576460752303423489, hash((1.25, 2, -3)) は 3.8 以降の xxHash
        assert_eq!(py_hash_f64(1.25), 576460752303423489);
        assert_eq!(py_hash_f64(-0.5), -1152921504606846976);
        assert_eq!(py_hash_i64(-1), -2);
        assert_eq!(py_round(2.5), 2);
        assert_eq!(py_round(3.5), 4);
        assert_eq!(py_round(-2.5), -2);
    }
}
