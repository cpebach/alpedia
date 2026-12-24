//! 種から毎回同じ並びを出す乱数（xoshiro256++。種は splitmix64 で広げる）。
//! 地形（池・洞窟）・街・路線などの配置は、ワールドの種からこれで作るので、同じ種なら同じ物ができる。

/// 種から毎回同じ並びを出す乱数
#[derive(Clone, Debug)]
pub struct Rng {
    s: [u64; 4],
    /// standard_normal の 2 つ目の値（Box–Muller は 2 つずつ作る）
    spare: Option<f64>,
}

fn splitmix64(x: &mut u64) -> u64 {
    *x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *x;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

impl Rng {
    /// 種から作る
    pub fn new(seed: i64) -> Rng {
        Rng::from_u128(seed as u64 as u128)
    }
    /// 大きな種から作る（上と下の 64 ビットを混ぜる）
    pub fn from_u128(seed: u128) -> Rng {
        let mut x = (seed as u64) ^ splitmix64(&mut ((seed >> 64) as u64));
        let s = [splitmix64(&mut x), splitmix64(&mut x), splitmix64(&mut x), splitmix64(&mut x)];
        Rng { s, spare: None }
    }
    pub fn next_u64(&mut self) -> u64 {
        let s = &mut self.s;
        let r = s[0].wrapping_add(s[3]).rotate_left(23).wrapping_add(s[0]);
        let t = s[1] << 17;
        s[2] ^= s[0];
        s[3] ^= s[1];
        s[1] ^= s[2];
        s[0] ^= s[3];
        s[2] ^= t;
        s[3] = s[3].rotate_left(45);
        r
    }
    pub fn next_u32(&mut self) -> u32 {
        (self.next_u64() >> 32) as u32
    }
    /// [0, 1) の一様乱数
    pub fn random(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 * (1.0 / 9007199254740992.0)
    }
    /// [a, b) の一様乱数
    pub fn uniform(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.random()
    }
    /// [0, n) の整数（偏りなし。n = 0 なら 0）
    fn below(&mut self, n: u64) -> u64 {
        if n == 0 {
            return 0;
        }
        // Lemire の方法
        let mut m = self.next_u64() as u128 * n as u128;
        if (m as u64) < n {
            let t = n.wrapping_neg() % n;
            while (m as u64) < t {
                m = self.next_u64() as u128 * n as u128;
            }
        }
        (m >> 64) as u64
    }
    /// [lo, hi) の整数。hi <= lo なら lo
    pub fn integers(&mut self, lo: i64, hi: i64) -> i64 {
        if hi <= lo {
            return lo;
        }
        lo.wrapping_add(self.below(hi.wrapping_sub(lo) as u64) as i64)
    }
    /// [0, n) の整数
    pub fn choice(&mut self, n: usize) -> usize {
        self.below(n as u64) as usize
    }
    /// 並びから 1 つ
    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.choice(items.len())]
    }
    /// 重みつきで [0, p.len()) から 1 つ（p の合計で割る）
    pub fn choice_p(&mut self, p: &[f64]) -> usize {
        let total: f64 = p.iter().sum();
        let mut u = self.random() * total;
        for (i, &x) in p.iter().enumerate() {
            if u < x {
                return i;
            }
            u -= x;
        }
        p.len().saturating_sub(1)
    }
    /// 並べ替え（Fisher–Yates）
    pub fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            let j = self.below(i as u64 + 1) as usize;
            v.swap(i, j);
        }
    }
    /// 0..n を並べ替えた物
    pub fn permutation(&mut self, n: usize) -> Vec<usize> {
        let mut v: Vec<usize> = (0..n).collect();
        self.shuffle(&mut v);
        v
    }
    /// 正規分布（平均 mean・標準偏差 sd）
    pub fn normal(&mut self, mean: f64, sd: f64) -> f64 {
        mean + sd * self.standard_normal()
    }
    /// 標準正規分布（Box–Muller）
    pub fn standard_normal(&mut self) -> f64 {
        if let Some(z) = self.spare.take() {
            return z;
        }
        let u1 = 1.0 - self.random(); // (0, 1]
        let u2 = self.random();
        let r = (-2.0 * u1.ln()).sqrt();
        let a = std::f64::consts::TAU * u2;
        self.spare = Some(r * a.sin());
        r * a.cos()
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn same_seed_same_numbers() {
        let (mut a, mut b) = (Rng::new(12345), Rng::new(12345));
        for _ in 0..100 {
            assert_eq!(a.next_u64(), b.next_u64());
        }
        assert_ne!(Rng::new(1).next_u64(), Rng::new(2).next_u64());
        assert_ne!(Rng::from_u128(5).next_u64(), Rng::from_u128((1u128 << 70) + 5).next_u64());
    }
    #[test]
    fn ranges_and_spread() {
        let mut r = Rng::new(7);
        let mut hist = [0usize; 10];
        for _ in 0..100_000 {
            let x = r.random();
            assert!((0.0..1.0).contains(&x));
            hist[(x * 10.0) as usize] += 1;
            let k = r.integers(-5, 5);
            assert!((-5..5).contains(&k));
        }
        assert!(hist.iter().all(|&h| (9_000..11_000).contains(&h)), "{hist:?}");
        assert_eq!(r.integers(3, 3), 3);
        let mut p = r.permutation(50);
        p.sort();
        assert_eq!(p, (0..50).collect::<Vec<_>>());
        let n = 100_000;
        let (mut s, mut s2) = (0.0, 0.0);
        for _ in 0..n {
            let z = r.standard_normal();
            s += z;
            s2 += z * z;
        }
        let m = s / n as f64;
        assert!(m.abs() < 0.02 && (s2 / n as f64 - m * m - 1.0).abs() < 0.03);
        let c: usize = (0..10_000).filter(|_| r.choice_p(&[1.0, 3.0]) == 1).count();
        assert!((7_000..8_000).contains(&c));
    }
}
