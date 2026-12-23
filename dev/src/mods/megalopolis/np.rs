//! 大都市圏の計画に使う小さな数の道具（ベクトル・並びの補間・勾配など）。

use crate::util::v3::V3;

/// 長さ 1 に（長さ 0 のときは 1e-12 で割る。plan.unit と同じ）
pub fn unit(v: V3) -> V3 {
    let n = norm(v).max(1e-12);
    [v[0] / n, v[1] / n, v[2] / n]
}

pub fn norm(a: V3) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

pub fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn scl(a: V3, k: f64) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}

/// a + b·k
pub fn madd(a: V3, b: V3, k: f64) -> V3 {
    [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k]
}

pub fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// a·(1−f) + b·f
pub fn lerp(a: V3, b: V3, f: f64) -> V3 {
    [a[0] * (1.0 - f) + b[0] * f, a[1] * (1.0 - f) + b[1] * f, a[2] * (1.0 - f) + b[2] * f]
}

/// arccos(clip(x, -1, 1))
pub fn acos_c(x: f64) -> f64 {
    x.clamp(-1.0, 1.0).acos()
}

/// 向きどうしの角度（arccos(clip(a·b))）
pub fn ang(a: V3, b: V3) -> f64 {
    acos_c(dot(a, b))
}

/// 点の並びの区間の長さの累積（先頭は 0）
pub fn cumlen(p: &[V3]) -> Vec<f64> {
    let mut s = Vec::with_capacity(p.len().max(1));
    s.push(0.0);
    let mut acc = 0.0;
    for k in 1..p.len() {
        acc += norm(sub(p[k], p[k - 1]));
        s.push(acc);
    }
    s
}

/// 向きの並びの区間の弧の長さの累積（arccos の和 × R。先頭は 0）
pub fn cumarc(d: &[V3], r: f64) -> Vec<f64> {
    let mut s = Vec::with_capacity(d.len().max(1));
    s.push(0.0);
    let mut acc = 0.0;
    for k in 1..d.len() {
        acc += ang(d[k], d[k - 1]) * r;
        s.push(acc);
    }
    s
}

/// np.searchsorted(a, v)（side="left"）
pub fn ss_left(a: &[f64], v: f64) -> usize {
    a.partition_point(|x| *x < v)
}

/// np.searchsorted(a, v, side="right")
pub fn ss_right(a: &[f64], v: f64) -> usize {
    a.partition_point(|x| *x <= v)
}

/// np.gradient（1 次元・間隔 1）
pub fn gradient(x: &[f64]) -> Vec<f64> {
    let n = x.len();
    if n < 2 {
        return vec![0.0; n];
    }
    let mut g = vec![0.0; n];
    g[0] = x[1] - x[0];
    g[n - 1] = x[n - 1] - x[n - 2];
    for i in 1..n - 1 {
        g[i] = (x[i + 1] - x[i - 1]) / 2.0;
    }
    g
}

/// np.gradient(P, axis=0)（点の並び）
pub fn gradient3(p: &[V3]) -> Vec<V3> {
    let n = p.len();
    if n < 2 {
        return vec![[0.0; 3]; n];
    }
    let mut g = vec![[0.0; 3]; n];
    g[0] = sub(p[1], p[0]);
    g[n - 1] = sub(p[n - 1], p[n - 2]);
    for i in 1..n - 1 {
        g[i] = scl(sub(p[i + 1], p[i - 1]), 0.5);
    }
    g
}

/// np.linspace(a, b, n)（endpoint=True）
pub fn linspace(a: f64, b: f64, n: usize) -> Vec<f64> {
    if n == 0 {
        return vec![];
    }
    if n == 1 {
        return vec![a];
    }
    let div = (n - 1) as f64;
    let step = (b - a) / div;
    let mut v: Vec<f64> = (0..n).map(|i| a + i as f64 * step).collect();
    v[n - 1] = b;
    v
}

/// np.linspace(a, b, n, endpoint=False)
pub fn linspace_open(a: f64, b: f64, n: usize) -> Vec<f64> {
    let step = (b - a) / n as f64;
    (0..n).map(|i| a + i as f64 * step).collect()
}

/// np.arange(a, b, step)（浮動小数）
pub fn arange(a: f64, b: f64, step: f64) -> Vec<f64> {
    let n = ((b - a) / step).ceil().max(0.0) as usize;
    (0..n).map(|i| a + i as f64 * step).collect()
}

/// np.interp（xp は増える並び）
pub fn interp(x: f64, xp: &[f64], fp: &[f64]) -> f64 {
    let n = xp.len();
    if n == 0 {
        return f64::NAN;
    }
    if x <= xp[0] {
        return fp[0];
    }
    if x >= xp[n - 1] {
        return fp[n - 1];
    }
    let j = ss_right(xp, x) - 1;
    let dx = xp[j + 1] - xp[j];
    if dx == 0.0 {
        return fp[j];
    }
    let slope = (fp[j + 1] - fp[j]) / dx;
    let v = slope * (x - xp[j]) + fp[j];
    if v.is_nan() {
        let v2 = slope * (x - xp[j + 1]) + fp[j + 1];
        if v2.is_nan() && fp[j] == fp[j + 1] {
            return fp[j];
        }
        return v2;
    }
    v
}

/// 百分位数（線形補間）
pub fn percentile(v: &[f64], q: f64) -> f64 {
    let mut s: Vec<f64> = v.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = s.len();
    if n == 0 {
        return f64::NAN;
    }
    let pos = q / 100.0 * (n - 1) as f64;
    let lo = pos.floor() as usize;
    let hi = (lo + 1).min(n - 1);
    let f = pos - lo as f64;
    s[lo] + (s[hi] - s[lo]) * f
}

/// 向きの並びの真ん中の向き（P.unit(P) の行ごと）
pub fn units(p: &[V3]) -> Vec<V3> {
    p.iter().map(|x| unit(*x)).collect()
}

pub fn norms(p: &[V3]) -> Vec<f64> {
    p.iter().map(|x| norm(*x)).collect()
}

/// a + (b − a) の点ごとの向きの差を正規化した、となりどうしの角度（度）
pub fn bends_deg(p: &[V3]) -> Vec<f64> {
    if p.len() < 3 {
        return vec![];
    }
    let t: Vec<V3> = (0..p.len() - 1).map(|k| {
        let d = sub(p[k + 1], p[k]);
        let n = norm(d).max(1e-12);
        scl(d, 1.0 / n)
    }).collect();
    (0..t.len() - 1).map(|k| acos_c(dot(t[k], t[k + 1])).to_degrees()).collect()
}

/// 線 u（向き）の、前後 w m の 3 点を通る円の半径：[(始まりからの長さ, 半径)] を 10 m おきに
pub fn radii(u: &[V3], r: f64, w: f64) -> Vec<(f64, f64)> {
    let s = cumarc(u, r);
    let l = *s.last().unwrap_or(&0.0);
    let at = |x: f64| -> V3 {
        let i = ss_right(&s, x).clamp(1, s.len() - 1);
        scl(lerp(u[i - 1], u[i], (x - s[i - 1]) / (s[i] - s[i - 1]).max(1e-9)), r)
    };
    if l <= 2.0 * w {
        return vec![];
    }
    arange(w, l - w, 10.0).into_iter().map(|x| {
        let (a, b, c) = (at(x - w), at(x), at(x + w));
        let ar = 0.5 * norm(cross(sub(b, a), sub(c, a)));
        (x, norm(sub(b, a)) * norm(sub(c, b)) * norm(sub(a, c)) / (4.0 * ar).max(1e-9))
    }).collect()
}

/// 行列とベクトル（行が軸）：F·v = [F0·v, F1·v, F2·v]
pub fn mv(f: &[V3; 3], v: V3) -> V3 {
    [dot(f[0], v), dot(f[1], v), dot(f[2], v)]
}
