//! テストの道具：決まった乱数・回転・比べる関数。
#![allow(dead_code)]

/// 決まった乱数（splitmix64）
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x1234_5678)
    }
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// 0..1
    pub fn random(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
    pub fn uniform(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.random()
    }
    /// 0..n の整数
    pub fn int(&mut self, n: usize) -> usize {
        (self.next_u64() % n as u64) as usize
    }
    /// 標準正規分布（Box-Muller）
    pub fn normal(&mut self) -> f64 {
        let u = self.random().max(1e-300);
        let v = self.random();
        (-2.0 * u.ln()).sqrt() * (std::f64::consts::TAU * v).cos()
    }
    pub fn normals(&mut self, n: usize, s: f64) -> Vec<f64> {
        (0..n).map(|_| self.normal() * s).collect()
    }
    pub fn vec3(&mut self, s: f64) -> [f64; 3] {
        [self.normal() * s, self.normal() * s, self.normal() * s]
    }
    pub fn unit(&mut self) -> [f64; 3] {
        loop {
            let v = self.vec3(1.0);
            let l = norm(v);
            if l > 1e-6 {
                return [v[0] / l, v[1] / l, v[2] / l];
            }
        }
    }
    /// でたらめな回転（行優先 3×3、行列式 +1）
    pub fn rot(&mut self) -> [[f64; 3]; 3] {
        let a = self.unit();
        let mut b = self.unit();
        let d = dot(a, b);
        b = [b[0] - a[0] * d, b[1] - a[1] * d, b[2] - a[2] * d];
        let l = norm(b);
        b = [b[0] / l, b[1] / l, b[2] / l];
        [a, b, cross(a, b)]
    }
}

pub fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
pub fn norm(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}
pub fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub fn scale(a: [f64; 3], s: f64) -> [f64; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}
pub fn mat_vec(r: &[[f64; 3]; 3], v: [f64; 3]) -> [f64; 3] {
    [dot(r[0], v), dot(r[1], v), dot(r[2], v)]
}
pub fn max_diff(a: &[f64], b: &[f64]) -> f64 {
    assert_eq!(a.len(), b.len());
    a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0, f64::max)
}
pub fn v3(s: &[f64], i: usize) -> [f64; 3] {
    [s[3 * i], s[3 * i + 1], s[3 * i + 2]]
}
