//! numpy の `np.random.default_rng(seed)`（PCG64 と SeedSequence）と同じ並びの乱数。
//! 地形（池・洞窟）・街・路線などの配置は、前の版（Python と numpy）と同じ種から同じ物ができるように、ここで作る。
//! 同じになるのは random・uniform・integers・choice・permutation・shuffle・normal（normal は ziggurat 法の表を zig.rs に写した）。

mod zig;

const INIT_A: u32 = 0x43b0d7e5;
const MULT_A: u32 = 0x931e8875;
const INIT_B: u32 = 0x8b51f9dd;
const MULT_B: u32 = 0x58f38ded;
const MIX_MULT_L: u32 = 0xca01f9dd;
const MIX_MULT_R: u32 = 0x4973f715;
const XSHIFT: u32 = 16;
const PCG_MULT: u128 = (2549297995355413924u128 << 64) | 4865540595714422341u128;

fn hashmix(mut value: u32, hc: &mut u32) -> u32 {
    value ^= *hc;
    *hc = hc.wrapping_mul(MULT_A);
    value = value.wrapping_mul(*hc);
    value ^= value >> XSHIFT;
    value
}

fn mix(x: u32, y: u32) -> u32 {
    let mut r = MIX_MULT_L.wrapping_mul(x).wrapping_sub(MIX_MULT_R.wrapping_mul(y));
    r ^= r >> XSHIFT;
    r
}

/// numpy の SeedSequence（種は 0 以上の整数）の pool（4 語）
fn seed_pool(seed: u128) -> [u32; 4] {
    let mut ent: Vec<u32> = vec![];
    let mut s = seed;
    loop {
        ent.push((s & 0xffff_ffff) as u32);
        s >>= 32;
        if s == 0 {
            break;
        }
    }
    let mut pool = [0u32; 4];
    let mut hc = INIT_A;
    for i in 0..4 {
        pool[i] = hashmix(if i < ent.len() { ent[i] } else { 0 }, &mut hc);
    }
    for i_src in 0..4 {
        for i_dst in 0..4 {
            if i_src != i_dst {
                let h = hashmix(pool[i_src], &mut hc);
                pool[i_dst] = mix(pool[i_dst], h);
            }
        }
    }
    for &e in ent.iter().skip(4) {
        for i_dst in 0..4 {
            let h = hashmix(e, &mut hc);
            pool[i_dst] = mix(pool[i_dst], h);
        }
    }
    pool
}

fn generate_state_u64(pool: &[u32; 4], n_words64: usize) -> Vec<u64> {
    let n = n_words64 * 2;
    let mut st = vec![0u32; n];
    let mut hc = INIT_B;
    for i in 0..n {
        let mut d = pool[i % 4];
        d ^= hc;
        hc = hc.wrapping_mul(MULT_B);
        d = d.wrapping_mul(hc);
        d ^= d >> XSHIFT;
        st[i] = d;
    }
    (0..n_words64).map(|k| st[2 * k] as u64 | ((st[2 * k + 1] as u64) << 32)).collect()
}

/// numpy の Generator（PCG64）と同じ並びの乱数
#[derive(Clone, Debug)]
pub struct Rng {
    state: u128,
    inc: u128,
    has_u32: bool,
    u32buf: u32,
}

impl Rng {
    /// `np.random.default_rng(seed)`。負の種は絶対値（numpy は負の種を断る）
    pub fn new(seed: i64) -> Rng {
        Rng::from_u128(seed.unsigned_abs() as u128)
    }
    pub fn from_u128(seed: u128) -> Rng {
        let pool = seed_pool(seed);
        let v = generate_state_u64(&pool, 4);
        let s = ((v[0] as u128) << 64) | v[1] as u128;
        let i = ((v[2] as u128) << 64) | v[3] as u128;
        let mut r = Rng { state: 0, inc: (i << 1) | 1, has_u32: false, u32buf: 0 };
        r.step();
        r.state = r.state.wrapping_add(s);
        r.step();
        r
    }
    fn step(&mut self) {
        self.state = self.state.wrapping_mul(PCG_MULT).wrapping_add(self.inc);
    }
    pub fn next_u64(&mut self) -> u64 {
        self.step();
        let s = self.state;
        let x = ((s >> 64) as u64) ^ (s as u64);
        x.rotate_right((s >> 122) as u32)
    }
    pub fn next_u32(&mut self) -> u32 {
        if self.has_u32 {
            self.has_u32 = false;
            return self.u32buf;
        }
        let n = self.next_u64();
        self.has_u32 = true;
        self.u32buf = (n >> 32) as u32;
        (n & 0xffff_ffff) as u32
    }
    /// [0, 1) の一様乱数（`rng.random()`）
    pub fn random(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 * (1.0 / 9007199254740992.0)
    }
    /// `rng.uniform(a, b)`
    pub fn uniform(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.random()
    }
    /// [lo, hi) の整数（`rng.integers(lo, hi)`）。hi <= lo なら lo
    pub fn integers(&mut self, lo: i64, hi: i64) -> i64 {
        if hi <= lo {
            return lo;
        }
        let rng = (hi as i128 - lo as i128 - 1) as u64;
        lo.wrapping_add(self.bounded(rng) as i64)
    }
    /// [0, rng] の整数（numpy の random_bounded_uint64 の Lemire 法）
    fn bounded(&mut self, rng: u64) -> u64 {
        if rng == 0 {
            return 0;
        }
        if rng <= 0xffff_ffff {
            if rng == 0xffff_ffff {
                return self.next_u32() as u64;
            }
            let r = rng as u32;
            let excl = r as u64 + 1;
            let mut m = self.next_u32() as u64 * excl;
            let mut left = (m & 0xffff_ffff) as u32;
            if (left as u64) < excl {
                let th = ((u32::MAX - r) as u64 % excl) as u32;
                while left < th {
                    m = self.next_u32() as u64 * excl;
                    left = (m & 0xffff_ffff) as u32;
                }
            }
            return m >> 32;
        }
        if rng == u64::MAX {
            return self.next_u64();
        }
        let excl = rng as u128 + 1;
        let mut m = self.next_u64() as u128 * excl;
        let mut left = m as u64;
        if (left as u128) < excl {
            let th = ((u64::MAX - rng) as u128 % excl) as u64;
            while left < th {
                m = self.next_u64() as u128 * excl;
                left = m as u64;
            }
        }
        (m >> 64) as u64
    }
    /// `rng.choice(n)`：[0, n) の整数
    pub fn choice(&mut self, n: usize) -> usize {
        self.integers(0, n as i64) as usize
    }
    /// `rng.choice(items)`
    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.choice(items.len())]
    }
    /// `rng.choice(n, p=p)`：重みつき（p の合計で割る）
    pub fn choice_p(&mut self, p: &[f64]) -> usize {
        let mut cdf = Vec::with_capacity(p.len());
        let mut s = 0.0;
        for &x in p {
            s += x;
            cdf.push(s);
        }
        let last = *cdf.last().unwrap_or(&1.0);
        for c in cdf.iter_mut() {
            *c /= last;
        }
        let u = self.random();
        cdf.iter().position(|&c| c > u).unwrap_or(p.len().saturating_sub(1))
    }
    /// numpy の random_interval（[0, max]）
    fn interval(&mut self, max: u64) -> u64 {
        if max == 0 {
            return 0;
        }
        let mut mask = max;
        mask |= mask >> 1;
        mask |= mask >> 2;
        mask |= mask >> 4;
        mask |= mask >> 8;
        mask |= mask >> 16;
        mask |= mask >> 32;
        if max <= 0xffff_ffff {
            loop {
                let v = self.next_u32() as u64 & mask;
                if v <= max {
                    return v;
                }
            }
        }
        loop {
            let v = self.next_u64() & mask;
            if v <= max {
                return v;
            }
        }
    }
    /// `rng.shuffle(v)`
    pub fn shuffle<T>(&mut self, v: &mut [T]) {
        let n = v.len();
        if n < 2 {
            return;
        }
        for i in (1..n).rev() {
            let j = self.interval(i as u64) as usize;
            v.swap(i, j);
        }
    }
    /// `rng.permutation(n)`
    pub fn permutation(&mut self, n: usize) -> Vec<usize> {
        let mut v: Vec<usize> = (0..n).collect();
        self.shuffle(&mut v);
        v
    }
    /// numpy の `rng.normal(mean, sd)`（Generator の ziggurat 法。numpy と同じ並び）
    pub fn normal(&mut self, mean: f64, sd: f64) -> f64 {
        mean + sd * self.standard_normal()
    }
    /// numpy の `rng.standard_normal()`（random_standard_normal）
    pub fn standard_normal(&mut self) -> f64 {
        use zig::*;
        loop {
            let mut r = self.next_u64();
            let idx = (r & 0xff) as usize;
            r >>= 8;
            let sign = r & 1;
            let rabs = (r >> 1) & 0x000f_ffff_ffff_ffff;
            let mut x = rabs as f64 * WI[idx];
            if sign == 1 {
                x = -x;
            }
            if rabs < KI[idx] {
                return x; // ほとんどはここで返る
            }
            if idx == 0 {
                loop {
                    let xx = -NOR_INV_R * (-self.random()).ln_1p();
                    let yy = -(-self.random()).ln_1p();
                    if yy + yy > xx * xx {
                        return if (rabs >> 8) & 1 == 1 { -(NOR_R + xx) } else { NOR_R + xx };
                    }
                }
            } else if (FI[idx - 1] - FI[idx]) * self.random() + FI[idx] < (-0.5 * x * x).exp() {
                return x;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // numpy 2.x で確かめた値：np.random.default_rng(12345)
    #[test]
    fn matches_numpy() {
        let mut r = Rng::new(12345);
        assert_eq!(r.random(), 0.22733602246716966);
        assert_eq!(r.integers(0, 10), 7);
        assert_eq!(r.integers(-5, 1000000), 316754);
        assert_eq!(r.uniform(2.0, 3.0), 2.797365457332734);
        assert_eq!(r.integers(0, 1 << 40), 743549873828);
        assert_eq!(r.permutation(7), vec![6, 2, 1, 4, 3, 0, 5]);
        assert_eq!(r.choice(5), 1);
        assert_eq!(r.choice_p(&[0.1, 0.2, 0.3, 0.4]), 3);
        assert_eq!(r.random(), 0.9418028652699372);
        assert_eq!(Rng::from_u128((1u128 << 70) + 5).random(), 0.19448009399688115);
        // np.random.default_rng(5).normal(size=3)
        let mut r = Rng::new(5);
        let v: Vec<f64> = (0..3).map(|_| r.standard_normal()).collect();
        assert_eq!(v, vec![-0.8019314252534474, -1.324358995628145, -0.24836162209524854]);
        assert_eq!(Rng::new(0).random(), 0.6369616873214543);
    }
}
