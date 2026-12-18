//! numpy の `Generator.normal`（ジッグラト法）と同じ並びの正規分布の乱数。
//! `util::nprand::Rng` の normal は numpy と並びが違うので、前の版と同じ絵を作る道具ではこちらを使う。

use crate::util::nprand::Rng;

mod table;
use table::{FI, KI, WI};

const ZIGGURAT_NOR_R: f64 = 3.6541528853610087963519472518;
const ZIGGURAT_NOR_INV_R: f64 = 0.27366123732975827203338247596;

/// numpy の random_standard_normal
pub fn standard_normal(rng: &mut Rng) -> f64 {
    loop {
        let mut r = rng.next_u64();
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
                let xx = -ZIGGURAT_NOR_INV_R * (-rng.random()).ln_1p();
                let yy = -(-rng.random()).ln_1p();
                if yy + yy > xx * xx {
                    return if (rabs >> 8) & 1 == 1 { -(ZIGGURAT_NOR_R + xx) } else { ZIGGURAT_NOR_R + xx };
                }
            }
        } else if (FI[idx - 1] - FI[idx]) * rng.random() + FI[idx] < (-0.5 * x * x).exp() {
            return x;
        }
    }
}

/// `rng.normal(loc, scale)`
pub fn normal(rng: &mut Rng, loc: f64, scale: f64) -> f64 {
    loc + scale * standard_normal(rng)
}

#[cfg(test)]
mod tests {
    use super::*;
    // numpy 2.3 で確かめた値：np.random.default_rng(5).normal(size=3)
    #[test]
    fn matches_numpy() {
        let mut r = Rng::new(5);
        let v: Vec<f64> = (0..3).map(|_| standard_normal(&mut r)).collect();
        assert_eq!(v, REF.to_vec());
    }
    const REF: [f64; 3] = [-0.8019314252534474, -1.324358995628145, -0.24836162209524854];
}
