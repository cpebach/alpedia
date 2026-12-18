//! 気密判定：ボクセルで完全に囲まれた空洞を探す。担当：機器。

use crate::phys::geomx;

pub const AIR_DENSITY_1ATM: f64 = 1.2; // kg/m^3
pub const ATM_KPA: f64 = 101.3;
/// これより大きな格子は調べない（重すぎる）
pub const GRID_MAX: usize = 4_000_000;

/// cells → 空洞ごとのセル（外とつながっていない空きのセルの集まり。番号の順）
pub fn find_cavities(cells: &[[i64; 3]]) -> Vec<Vec<[i64; 3]>> {
    if cells.len() < 6 {
        return Vec::new();
    }
    let mut lo = [i64::MAX; 3];
    let mut hi = [i64::MIN; 3];
    for c in cells {
        for a in 0..3 {
            lo[a] = lo[a].min(c[a] - 1);
            hi[a] = hi[a].max(c[a] + 1);
        }
    }
    let span = |a: usize| (hi[a] - lo[a] + 1) as u128;
    if span(0) * span(1) * span(2) > GRID_MAX as u128 {
        return Vec::new(); // 大きすぎる場合は省略
    }
    let dims = [span(0) as usize, span(1) as usize, span(2) as usize];
    let n = dims[0] * dims[1] * dims[2];
    let idx = |x: usize, y: usize, z: usize| (x * dims[1] + y) * dims[2] + z;
    let mut solid = vec![false; n];
    for c in cells {
        solid[idx((c[0] - lo[0]) as usize, (c[1] - lo[1]) as usize, (c[2] - lo[2]) as usize)] = true;
    }
    let (lab, count) = geomx::label_empty(&solid, dims);
    if count <= 1 {
        return Vec::new();
    }
    let mut border = vec![false; count as usize + 1];
    for x in 0..dims[0] {
        for y in 0..dims[1] {
            for z in 0..dims[2] {
                if x == 0 || y == 0 || z == 0 || x == dims[0] - 1 || y == dims[1] - 1 || z == dims[2] - 1 {
                    border[lab[idx(x, y, z)] as usize] = true;
                }
            }
        }
    }
    let mut out: Vec<Vec<[i64; 3]>> = vec![Vec::new(); count as usize + 1];
    for x in 0..dims[0] {
        for y in 0..dims[1] {
            for z in 0..dims[2] {
                let k = lab[idx(x, y, z)] as usize;
                if k > 0 && !border[k] {
                    out[k].push([x as i64 + lo[0], y as i64 + lo[1], z as i64 + lo[2]]);
                }
            }
        }
    }
    (1..=count as usize).filter(|&k| !border[k]).map(|k| std::mem::take(&mut out[k])).collect()
}

/// 空気の量 (kg) と体積 (m³) → 気圧 (kPa)
pub fn pressure_kpa(air_kg: f64, volume_m3: f64) -> f64 {
    if volume_m3 <= 0.0 {
        return 0.0;
    }
    air_kg / volume_m3 / AIR_DENSITY_1ATM * ATM_KPA
}

/// 気圧 (kPa) にするのに要る空気の量 (kg)
pub fn air_for_pressure(kpa: f64, volume_m3: f64) -> f64 {
    kpa / ATM_KPA * AIR_DENSITY_1ATM * volume_m3
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 3×3×3 の殻（真ん中が空き）
    fn shell(n: i64) -> Vec<[i64; 3]> {
        let mut v = vec![];
        for x in 0..n {
            for y in 0..n {
                for z in 0..n {
                    if x == 0 || y == 0 || z == 0 || x == n - 1 || y == n - 1 || z == n - 1 {
                        v.push([x, y, z]);
                    }
                }
            }
        }
        v
    }

    #[test]
    fn closed_box_has_one_cavity() {
        let cav = find_cavities(&shell(3));
        assert_eq!(cav, vec![vec![[1, 1, 1]]]);
        let cav = find_cavities(&shell(4));
        assert_eq!(cav.len(), 1);
        assert_eq!(cav[0].len(), 8);
    }

    #[test]
    fn hole_breaks_the_seal() {
        let mut s = shell(3);
        s.retain(|c| *c != [1, 1, 0]);
        assert!(find_cavities(&s).is_empty());
    }

    #[test]
    fn pressure() {
        assert!((pressure_kpa(1.2, 1.0) - ATM_KPA).abs() < 1e-9);
        assert!((air_for_pressure(ATM_KPA, 2.0) - 2.4).abs() < 1e-9);
        assert_eq!(pressure_kpa(1.0, 0.0), 0.0);
    }
}
