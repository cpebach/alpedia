//! 完全剛体モードの関節つき剛体の1サブステップ（construct._art_begin / _art_end と同じ計算）。
//!
//! 部分（アクチュエーターの出力面の結合を除いてつながっているブロックのまとまり）ごとの剛体を、
//! 関節（出力面の4隅を回転角だけ回した位置に合わせる）でつなぐ。部分ごとの姿勢 X・R、形 vl などは
//! 呼ぶ側の配列のまま持ち、ここでその場で書き換える。街などの MOD の箱との接触は呼ぶ側で集めて渡す。

use nalgebra::{Matrix3, Vector3};
use rayon::prelude::*;

use crate::phys::art;
use crate::phys::body::{self, PlanetCtx, Topo};

/// 頂点がこれより多い物は、頂点ごとの計算を並べて行う（大きな電車。A-55）
pub(crate) const PAR_MIN: usize = 8192;

/// 頂点ごとの値を部分ごとに足す（部分 k の n 個の値は out[n*k..n*k+n]）。頂点が多ければ並べて計算する
fn part_sums<F: Fn(usize, &mut [f64]) + Sync>(nv: usize, g: usize, n: usize, f: F) -> Vec<f64> {
    if nv < PAR_MIN {
        let mut acc = vec![0.0; g * n];
        for i in 0..nv {
            f(i, &mut acc);
        }
        return acc;
    }
    (0..nv)
        .into_par_iter()
        .with_min_len(2048)
        .fold(|| vec![0.0; g * n], |mut acc, i| {
            f(i, &mut acc);
            acc
        })
        .reduce(|| vec![0.0; g * n], |mut a, b| {
            for (p, q) in a.iter_mut().zip(b.iter()) {
                *p += q;
            }
            a
        })
}

/// 押し出し（アクチュエーターの出力面を押し出す）1つ
pub struct Ext {
    pub rows: [usize; 4],
    pub nb: [f64; 3],
    pub e0: f64,
}

/// 部分の分け方など、形が変わるまで変わらない値
pub struct ArtTopo {
    pub g: usize,
    pub vg: Vec<i64>,
    pub inv_m: Vec<f64>,
    pub iinv_b: Vec<f64>,
    pub ra: Vec<i64>,
    pub rb: Vec<i64>,
    pub a: Vec<usize>, // (R,4)
    pub b: Vec<usize>, // (R,4)
    pub c: Vec<usize>, // (R,8)
    pub exts: Vec<Ext>,
    /// (R,2)：関節ごとのヒンジの倒れる側の辺（出力面の4隅のうち2つ）。回転なら -1
    pub hk: Vec<i64>,
    pub iters: i64,
    pub max_contacts: usize,
    pub motor_step_x: f64,
    pub motor_hold_deg: f64,
    /// アンカーで固定された部分（動かない。地面にめり込んでいてよい）。空なら無し
    pub fixed: Vec<bool>,
    /// 固定の部分の基準点（固定した時の X、(G,3)）。姿勢は単位行列のまま
    pub xfix: Vec<f64>,
    /// 解くときの逆質量・逆慣性（固定の部分は 0）
    pub inv_m_s: Vec<f64>,
    pub iinv_b_s: Vec<f64>,
}

impl ArtTopo {
    fn is_fixed(&self, k: usize) -> bool {
        !self.fixed.is_empty() && self.fixed[k]
    }

    /// 固定の部分を、固定した時の姿勢に戻す
    fn hold_fixed(&self, x: &mut [f64], r: &mut [f64]) {
        for k in 0..self.g {
            if self.is_fixed(k) {
                x[3 * k..3 * k + 3].copy_from_slice(&self.xfix[3 * k..3 * k + 3]);
                r[9 * k..9 * k + 9].copy_from_slice(&[1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]);
            }
        }
    }
}

/// 部分ごとの姿勢の、今の頂点の位置への最適な当てはめ（construct._art_fit）
pub fn fit(pos: &[f64], x: &mut [f64], r: &mut [f64], vl: &[f64], mass: &[f64], at: &ArtTopo) {
    let g = at.g;
    let nv = mass.len();
    let sx = part_sums(nv, g, 3, |i, acc| {
        let k = at.vg[i] as usize;
        for a in 0..3 {
            acc[3 * k + a] += mass[i] * pos[3 * i + a];
        }
    });
    for k in 0..g {
        let m = 1.0 / at.inv_m[k];
        for a in 0..3 {
            x[3 * k + a] = sx[3 * k + a] / m;
        }
    }
    let xs: &[f64] = x;
    let hs = part_sums(nv, g, 9, |i, acc| {
        let k = at.vg[i] as usize;
        for a in 0..3 {
            let ma = mass[i] * vl[3 * i + a];
            for b in 0..3 {
                acc[9 * k + 3 * a + b] += ma * (pos[3 * i + b] - xs[3 * k + b]);
            }
        }
    });
    let hm: Vec<Matrix3<f64>> = (0..g).map(|k| Matrix3::from_fn(|a, b| hs[9 * k + 3 * a + b])).collect();
    for k in 0..g {
        let svd = hm[k].svd(true, true);
        let u = svd.u.unwrap();
        let mut vt = svd.v_t.unwrap();
        let mut rr = vt.transpose() * u.transpose();
        if rr.determinant() < 0.0 {
            let s = svd.singular_values;
            let mut m = 0;
            for i in 1..3 {
                if s[i] < s[m] {
                    m = i;
                }
            }
            for c in 0..3 {
                vt[(m, c)] = -vt[(m, c)];
            }
            rr = vt.transpose() * u.transpose();
        }
        for a in 0..3 {
            for b in 0..3 {
                r[9 * k + 3 * a + b] = rr[(a, b)];
            }
        }
    }
}

/// 部分ごとの姿勢から頂点の位置を作る
pub fn write(pos: &mut [f64], x: &[f64], r: &[f64], vl: &[f64], at: &ArtTopo) {
    let nv = at.vg.len();
    let one = |i: usize, p: &mut [f64]| p.copy_from_slice(&art::local_to_world(x, r, at.vg[i] as usize, &vl[3 * i..3 * i + 3]));
    if nv >= PAR_MIN {
        pos[..3 * nv].par_chunks_mut(3).enumerate().with_min_len(2048).for_each(|(i, p)| one(i, p));
    } else {
        pos[..3 * nv].chunks_mut(3).enumerate().for_each(|(i, p)| one(i, p));
    }
}

/// 部分ごとの速度（並進 V・角速度 W）。運動量・角運動量を保つ
fn part_velocity(pos: &[f64], vel: &[f64], x: &[f64], r: &[f64], mass: &[f64], at: &ArtTopo) -> (Vec<f64>, Vec<f64>) {
    let g = at.g;
    let nv = mass.len();
    let mut v = part_sums(nv, g, 3, |i, acc| {
        let k = at.vg[i] as usize;
        for a in 0..3 {
            acc[3 * k + a] += mass[i] * vel[3 * i + a];
        }
    });
    for k in 0..g {
        let m = 1.0 / at.inv_m[k];
        for a in 0..3 {
            v[3 * k + a] /= m;
        }
    }
    let vs: &[f64] = &v;
    let l = part_sums(nv, g, 3, |i, acc| {
        let k = at.vg[i] as usize;
        let ri = [pos[3 * i] - x[3 * k], pos[3 * i + 1] - x[3 * k + 1], pos[3 * i + 2] - x[3 * k + 2]];
        let dv = [vel[3 * i] - vs[3 * k], vel[3 * i + 1] - vs[3 * k + 1], vel[3 * i + 2] - vs[3 * k + 2]];
        let c = body::cross(ri, dv);
        for a in 0..3 {
            acc[3 * k + a] += c[a] * mass[i];
        }
    });
    let mut w = vec![0.0; 3 * g];
    for k in 0..g {
        let rm = body::m3(&r[9 * k..9 * k + 9]);
        let ib = body::m3(&at.iinv_b[9 * k..9 * k + 9]);
        let ww = rm * ib * rm.transpose() * Vector3::new(l[3 * k], l[3 * k + 1], l[3 * k + 2]);
        for a in 0..3 {
            w[3 * k + a] = ww[a];
        }
    }
    (v, w)
}

/// 前半の1：力で速度を進め、押し出しで形を変え、部分ごとの剛体として位置を進める。
/// 戻り値：押し出しで形が変わった頂点と、その変化（後半で速度から除く）
#[allow(clippy::too_many_arguments)]
pub fn predict(
    pos: &mut [f64], vel: &mut [f64], prev: &mut [f64], force: &[f64], t: &Topo, at: &ArtTopo, x: &mut [f64],
    r: &mut [f64], vl: &mut [f64], vl0: &[f64], ext_applied: &mut [f64], ext_want: &[f64], ext_speed: &[f64],
    planets: &[PlanetCtx], scale: f64, h: f64, cav: &[[i64; 6]], light: bool,
) -> (Vec<usize>, Vec<[f64; 3]>) {
    let mut pt = std::time::Instant::now();
    if light {
        body::integrate_forces_light(pos, vel, force, t, planets, scale, h);
    } else {
        body::integrate_forces(pos, vel, force, t, planets, scale, h, cav);
    }
    fit(pos, x, r, vl, &t.mass, at);
    let nv = t.mass.len();
    let mut defo = (Vec::new(), Vec::new());
    if !at.exts.is_empty() {
        let mut nvl = vl0.to_vec();
        let mut moved = false;
        for (k, e) in at.exts.iter().enumerate() {
            let spd = ext_speed[k].max(0.01) * h * 1.05;
            let cur = ext_applied[k] + (ext_want[k] - ext_applied[k]).clamp(-spd, spd);
            ext_applied[k] = cur;
            if cur != e.e0 {
                for &row in &e.rows {
                    for a in 0..3 {
                        nvl[3 * row + a] += e.nb[a] * ((cur - e.e0) * t.size);
                    }
                }
                moved = true;
            }
        }
        if moved {
            // 部分の重心が基準点（X）のままになるように、部分ごとに中心を合わせ直す
            let mut lbar = vec![0.0; 3 * at.g];
            for i in 0..nv {
                let k = at.vg[i] as usize;
                for a in 0..3 {
                    lbar[3 * k + a] += t.mass[i] * nvl[3 * i + a];
                }
            }
            for k in 0..at.g {
                let m = 1.0 / at.inv_m[k];
                for a in 0..3 {
                    // 固定の部分は基準点ごと動かさない（押し出した面だけが動く）
                    lbar[3 * k + a] = if at.is_fixed(k) { 0.0 } else { lbar[3 * k + a] / m };
                }
            }
            for i in 0..nv {
                let k = at.vg[i] as usize;
                for a in 0..3 {
                    nvl[3 * i + a] -= lbar[3 * k + a];
                }
            }
        }
        for i in 0..nv {
            let d = [nvl[3 * i] - vl[3 * i], nvl[3 * i + 1] - vl[3 * i + 1], nvl[3 * i + 2] - vl[3 * i + 2]];
            if d.iter().any(|&q| q.abs() > 0.0) {
                defo.0.push(i);
                defo.1.push(d);
            }
        }
        if !defo.0.is_empty() {
            vl.copy_from_slice(&nvl);
        }
    }
    let (mut v, mut w) = part_velocity(pos, vel, x, r, &t.mass, at);
    for k in 0..at.g {
        if at.is_fixed(k) {
            // 固定の部分は動かない（重力も効かない）
            v[3 * k..3 * k + 3].fill(0.0);
            w[3 * k..3 * k + 3].fill(0.0);
        }
    }
    at.hold_fixed(x, r);
    prev.copy_from_slice(pos);
    for k in 0..at.g {
        for a in 0..3 {
            x[3 * k + a] += v[3 * k + a] * h;
        }
        art::rot_left(&mut r[9 * k..9 * k + 9], w[3 * k] * h, w[3 * k + 1] * h, w[3 * k + 2] * h);
    }
    write(pos, x, r, vl, at);
    crate::phys::prof::add(17, &mut pt);
    defo
}

/// 接触点 1つ（P：頂点、D：めり込み、N：法線、VS：相手の速度、CI：MOD の箱の番号（地面は -1））
#[derive(Clone, Copy)]
pub struct Contact {
    pub p: usize,
    pub d: f64,
    pub n: [f64; 3],
    pub vs: [f64; 3],
    pub ci: i64,
}

/// 前半の2：地面との接触を集め（MOD の箱の接触は boxes で受け取る）、関節と接触を解いて位置を決める。
/// 戻り値：使った接触点（部分ごとに深い順で上限まで）とそれぞれの押し返しの大きさ
#[allow(clippy::too_many_arguments)]
pub fn solve(
    pos: &mut [f64], prev: &[f64], t: &Topo, at: &ArtTopo, x: &mut [f64], r: &mut [f64], vl: &[f64],
    applied: &mut [f64], want: &[f64], rot_speed: &[f64], planets: &[PlanetCtx], h: f64, boxes: &[Contact],
) -> (Vec<Contact>, Vec<f64>, Vec<f64>) {
    let mut pt = std::time::Instant::now();
    let rad = t.size * 0.5;
    let mut cs: Vec<Contact> = Vec::new();
    for pl in planets {
        if !body::near_planet(pos, t.nvox, t.size, pl) {
            continue;
        }
        let mut k = body::cores(pos, t);
        if !at.fixed.is_empty() {
            // 固定の部分の頂点は地面を調べない（めり込んでいてよく、下で捨てる接触なので先に外す）
            for i in 0..t.mass.len() {
                if at.is_fixed(at.vg[i] as usize) {
                    k[3 * i..3 * i + 3].fill(f64::NAN);
                }
            }
        }
        let (up, rs) = body::ground_ref(pos, pl);
        let vz = vec![0.0; pos.len()];
        let (_, hit) = body::collide_planet(pos, prev, &vz, &k, &t.fric, rad, pl, up, rs, false, 0.0, 1.0, false);
        cs.extend(hit.into_iter().map(|(i, d, n)| Contact { p: i, d: -d, n, vs: [0.0; 3], ci: -1 }));
    }
    crate::phys::prof::add(18, &mut pt);
    cs.extend_from_slice(boxes);
    if !at.fixed.is_empty() {
        // 固定の部分は地面にめり込んでいてよい（接触を解かない）
        cs.retain(|c| !at.is_fixed(at.vg[c.p] as usize));
    }
    // 部分ごとに深い順、上限まで
    let mut idx: Vec<usize> = (0..cs.len()).collect();
    idx.sort_by(|&i, &j| {
        let (gi, gj) = (at.vg[cs[i].p], at.vg[cs[j].p]);
        gi.cmp(&gj).then((-cs[i].d).partial_cmp(&-cs[j].d).unwrap_or(std::cmp::Ordering::Equal))
    });
    let mut kept: Vec<Contact> = Vec::new();
    let mut cnt = 0usize;
    let mut last = -1i64;
    for i in idx {
        let g = at.vg[cs[i].p];
        if g != last {
            last = g;
            cnt = 0;
        }
        if cnt < at.max_contacts {
            kept.push(cs[i]);
        }
        cnt += 1;
    }
    let nc = kept.len();
    let cg: Vec<i64> = kept.iter().map(|c| at.vg[c.p]).collect();
    let mut cl = vec![0.0; 3 * nc];
    for (k, c) in kept.iter().enumerate() {
        let g = cg[k] as usize;
        let rg = &r[9 * g..9 * g + 9];
        let d = [pos[3 * c.p] - x[3 * g], pos[3 * c.p + 1] - x[3 * g + 1], pos[3 * c.p + 2] - x[3 * g + 2]];
        for i in 0..3 {
            cl[3 * k + i] = rg[i] * d[0] + rg[3 + i] * d[1] + rg[6 + i] * d[2];
        }
    }
    let nr = at.ra.len();
    let mut la = vec![0.0; 12 * nr];
    let mut lb = vec![0.0; 12 * nr];
    let mut lc = vec![0.0; 3 * nr];
    for q in 0..nr {
        for k in 0..4 {
            for a in 0..3 {
                la[12 * q + 3 * k + a] = vl[3 * at.a[4 * q + k] + a];
                lb[12 * q + 3 * k + a] = vl[3 * at.b[4 * q + k] + a];
            }
        }
        for k in 0..8 {
            for a in 0..3 {
                lc[3 * q + a] += vl[3 * at.c[8 * q + k] + a];
            }
        }
        for a in 0..3 {
            lc[3 * q + a] /= 8.0;
        }
    }
    // 回転角はサブステップごとに少しずつ（回転の速さで）追いかける。1サブステップで直せる角度には上限
    let mut ang = vec![0.0; nr];
    let mut cap = vec![0.0; nr];
    for q in 0..nr {
        let spd = rot_speed[q].max(1.0) * h * 1.05;
        let step = (want[q] - applied[q]).clamp(-spd, spd);
        applied[q] += step;
        ang[q] = applied[q].to_radians();
        cap[q] = (step.abs() * at.motor_step_x + at.motor_hold_deg).to_radians();
    }
    let cn: Vec<f64> = kept.iter().flat_map(|c| c.n).collect();
    let cd: Vec<f64> = kept.iter().map(|c| c.d).collect();
    let cp: Vec<f64> = kept.iter().flat_map(|c| body::v3(pos, c.p)).collect();
    let cprev: Vec<f64> = kept.iter().flat_map(|c| body::v3(prev, c.p)).collect();
    let cvs: Vec<f64> = kept.iter().flat_map(|c| c.vs).collect();
    let cmu: Vec<f64> = kept.iter().map(|c| t.fric[c.p].clamp(0.0, 1.0)).collect();
    let mut lam = vec![0.0; nc];
    art::art_solve(
        x, r, &at.inv_m_s, &at.iinv_b_s, &at.ra, &at.rb, &la, &lb, &lc, &ang, &cap, &cg, &cl, &cn, &cd, &cp, &cprev, &cvs,
        &cmu, h, at.iters, &mut lam, &at.hk, rot_speed.get(nr..).unwrap_or(&[]),
    );
    write(pos, x, r, vl, at);
    crate::phys::prof::add(19, &mut pt);
    (kept, cl, lam)
}

/// 後半：ほかの構築物に押された分なども部分ごとの剛体の動きに直してから、速度を求める
#[allow(clippy::too_many_arguments)]
pub fn end(
    pos: &mut [f64], vel: &mut [f64], prev: &[f64], t: &Topo, at: &ArtTopo, x: &mut [f64], r: &mut [f64], vl: &[f64],
    defo: &[(usize, [f64; 3])], cg: &[i64], cl: &[f64], cn: &[f64], lam: &[f64], h: f64,
) {
    fit(pos, x, r, vl, &t.mass, at);
    at.hold_fixed(x, r); // ほかの構築物に押されても、固定の部分は元の姿勢のまま
    write(pos, x, r, vl, at);
    for i in 0..pos.len() {
        vel[i] = (pos[i] - prev[i]) / h;
    }
    if !at.fixed.is_empty() {
        for i in 0..t.mass.len() {
            if at.is_fixed(at.vg[i] as usize) {
                vel[3 * i..3 * i + 3].fill(0.0);
            }
        }
    }
    // 押し出しによる形の変化は速度に含めない
    for &(row, d) in defo {
        let g = at.vg[row] as usize;
        let rg = &r[9 * g..9 * g + 9];
        for a in 0..3 {
            vel[3 * row + a] -= (rg[3 * a] * d[0] + rg[3 * a + 1] * d[1] + rg[3 * a + 2] * d[2]) / h;
        }
    }
    if cg.is_empty() || !lam.iter().any(|&l| l > 0.0) {
        return;
    }
    // 部分ごとの速度に直し、地面から離れる向きの余計な速度を消してから頂点の速度に戻す
    let (mut v, mut w) = part_velocity(pos, vel, x, r, &t.mass, at);
    art::art_contact_vel(&mut v, &mut w, r, &at.inv_m_s, &at.iinv_b_s, cg, cl, cn, lam, 2);
    for k in 0..at.g {
        if at.is_fixed(k) {
            v[3 * k..3 * k + 3].fill(0.0);
            w[3 * k..3 * k + 3].fill(0.0);
        }
    }
    for i in 0..t.mass.len() {
        let g = at.vg[i] as usize;
        let ri = [pos[3 * i] - x[3 * g], pos[3 * i + 1] - x[3 * g + 1], pos[3 * i + 2] - x[3 * g + 2]];
        let c = body::cross([w[3 * g], w[3 * g + 1], w[3 * g + 2]], ri);
        for a in 0..3 {
            vel[3 * i + a] = v[3 * g + a] + c[a];
        }
    }
}
