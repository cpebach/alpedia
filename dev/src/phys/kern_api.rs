//! 構築物の物理の小さな計算の入り口（kernels.rs・art.rs）と、惑星ごとの重力の和。
//!
//! 配列は行優先の平らな並び（頂点 × 3、姿勢 × 9 など）。大きさ・番号が合わなければ Err（何も書き換えない）。

use crate::phys::art;
use crate::phys::body_api::{hinge_rows, need};
use crate::phys::kernels;

fn in_range(v: &[i64], n: usize) -> bool {
    v.iter().all(|&i| i >= 0 && (i as usize) < n)
}

/// ボクセルごとの形合わせ（vox の番号のボクセルだけ）。pos・rest (nvox×24)、act_scale (nvox×3)、stiff (nvox)、
/// last_r (nvox×9)、quat (nvox×4)。parallel なら複数コアで（そのときは vox に同じ番号を入れてはいけない）
#[allow(clippy::too_many_arguments)]
pub fn shape_match(
    pos: &mut [f64], rest: &[f64], act_scale: &[f64], stiff: &[f64], vox: &[i64], last_r: &mut [f64], quat: &mut [f64],
    parallel: bool,
) -> Result<(), String> {
    let nvox = stiff.len();
    need(
        in_range(vox, nvox) && pos.len() >= 24 * nvox && rest.len() >= 24 * nvox && act_scale.len() >= 3 * nvox
            && last_r.len() >= 9 * nvox && quat.len() >= 4 * nvox,
        "shape_match",
    )?;
    if parallel {
        // 並列のときは、同じボクセルを2つのスレッドが書き換えないように
        let mut seen = vec![false; nvox];
        for &i in vox {
            if std::mem::replace(&mut seen[i as usize], true) {
                return Err("shape_match: vox に同じ番号があります".into());
            }
        }
    }
    kernels::shape_match(pos, rest, act_scale, stiff, vox, last_r, quat, parallel);
    Ok(())
}

/// 頂点どうしの結合（距離拘束）。pos (nv×3)、ja・jb・jr・jk (nj)、inv_mass・jcount (nv)
pub fn solve_joints(pos: &mut [f64], ja: &[i64], jb: &[i64], jr: &[f64], jk: &[f64], inv_mass: &[f64], jcount: &[f64]) -> Result<(), String> {
    let nv = pos.len() / 3;
    let nj = ja.len();
    need(
        jb.len() == nj && jr.len() >= nj && jk.len() >= nj && in_range(ja, nv) && in_range(jb, nv) && inv_mass.len() >= nv && jcount.len() >= nv,
        "solve_joints",
    )?;
    kernels::solve_joints(pos, ja, jb, jr, jk, inv_mass, jcount);
    Ok(())
}

/// 頂点ごとの当たり判定の芯の最近点（内部の頂点は NaN）。pos (nv×3、nv = 8 × ボクセル数)、ctype (nv)、cidx (nv×3)
pub fn contact_cores(pos: &[f64], ctype: &[i64], cidx: &[i64]) -> Result<Vec<[f64; 3]>, String> {
    let nv = pos.len() / 3;
    let n = nv / 8;
    need(pos.len() == 24 * n && ctype.len() >= nv && cidx.len() >= 3 * nv && in_range(&cidx[..3 * nv], n), "contact_cores")?;
    let mut out = vec![[0.0; 3]; nv];
    kernels::contact_cores(pos, ctype, cidx, out.as_flattened_mut());
    Ok(out)
}

/// 表面の頂点 = 8 つの頂点の重みつきの和。vidx・w (m×8)
pub fn skin(pos: &[f64], vidx: &[i64], w: &[f64]) -> Result<Vec<[f64; 3]>, String> {
    let m = vidx.len() / 8;
    let nv = pos.len() / 3;
    need(vidx.len() == 8 * m && w.len() >= 8 * m && in_range(vidx, nv), "skin")?;
    let mut out = vec![[0.0; 3]; m];
    kernels::skin(pos, vidx, w, out.as_flattened_mut());
    Ok(out)
}

/// 頂点の法線（面の法線の和を正規化）。v (n×3)、faces (f×3)
pub fn vertex_normals(v: &[f64], faces: &[i64]) -> Result<Vec<[f64; 3]>, String> {
    let n = v.len() / 3;
    if faces.len() % 3 != 0 || !in_range(faces, n) {
        return Err("vertex_normals: 面の番号が範囲外です".into());
    }
    let mut out = vec![[0.0; 3]; n];
    kernels::vertex_normals(v, faces, out.as_flattened_mut());
    Ok(out)
}

/// 向き付きの箱までの符号付き距離：p (n×3)、箱の中心 c (b×3)・軸 a (b×9)・半分の大きさ e (b×3)。
/// 戻り値 (いちばん近い箱までの距離, その向き, 箱の番号)
#[allow(clippy::type_complexity)]
pub fn box_sdf(p: &[f64], c: &[f64], a: &[f64], e: &[f64]) -> Result<(Vec<f64>, Vec<[f64; 3]>, Vec<i64>), String> {
    let n = p.len() / 3;
    let nb = c.len() / 3;
    if nb == 0 || a.len() < 9 * nb || e.len() < 3 * nb {
        return Err("box_sdf: 箱の配列の大きさが合いません".into());
    }
    let (mut d, mut nn, mut k) = (vec![0.0; n], vec![[0.0; 3]; n], vec![0i64; n]);
    kernels::box_sdf(p, c, a, e, &mut d, nn.as_flattened_mut(), &mut k);
    Ok((d, nn, k))
}

/// 関節つき剛体の関節と接触を解く（完全剛体モード）。G 部分・R 関節・C 接触。
/// x (G×3)・r (G×9)・inv_m (G)・iinv_b (G×9)、ra・rb (R)、la・lb (R×12)・lc (R×3)・ang・cap (R)、
/// cg (C)・cl・cn (C×3)・cd (C)・cp・cprev・cvs (C×3)・cmu (C)、lam_n (C。書き換える)。
/// hk：関節ごとのヒンジの倒れる側の辺（出力面の4隅のうち2つ）。None・-1 なら回転
#[allow(clippy::too_many_arguments)]
pub fn art_solve(
    x: &mut [f64], r: &mut [f64], inv_m: &[f64], iinv_b: &[f64], ra: &[i64], rb: &[i64], la: &[f64], lb: &[f64], lc: &[f64],
    ang: &[f64], cap: &[f64], cg: &[i64], cl: &[f64], cn: &[f64], cd: &[f64], cp: &[f64], cprev: &[f64], cvs: &[f64], cmu: &[f64],
    h: f64, iters: i64, lam_n: &mut [f64], hk: Option<&[[i64; 2]]>,
) -> Result<(), String> {
    let ng = inv_m.len();
    let nr = ra.len();
    let nc = cg.len();
    let ok = x.len() >= 3 * ng && r.len() >= 9 * ng && iinv_b.len() >= 9 * ng
        && in_range(ra, ng) && in_range(rb, ng) && in_range(cg, ng)
        && rb.len() == nr && la.len() >= 12 * nr && lb.len() >= 12 * nr && lc.len() >= 3 * nr && ang.len() >= nr && cap.len() >= nr
        && cl.len() >= 3 * nc && cn.len() >= 3 * nc && cd.len() >= nc && cp.len() >= 3 * nc && cprev.len() >= 3 * nc
        && cvs.len() >= 3 * nc && cmu.len() >= nc && lam_n.len() >= nc;
    need(ok, "art_solve")?;
    let hkv = hinge_rows(hk, nr)?;
    art::art_solve(x, r, inv_m, iinv_b, ra, rb, la, lb, lc, ang, cap, cg, cl, cn, cd, cp, cprev, cvs, cmu, h, iters, lam_n, &hkv, &[]);
    Ok(())
}

/// 接触点の速度の後始末（離れる向きの速度を消す、はね返り 0）。v・w (G×3。書き換える)
#[allow(clippy::too_many_arguments)]
pub fn art_contact_vel(
    v: &mut [f64], w: &mut [f64], r: &[f64], inv_m: &[f64], iinv_b: &[f64], cg: &[i64], cl: &[f64], cn: &[f64], lam_n: &[f64],
    iters: i64,
) -> Result<(), String> {
    let ng = inv_m.len();
    let nc = cg.len();
    need(
        v.len() >= 3 * ng && w.len() >= 3 * ng && r.len() >= 9 * ng && iinv_b.len() >= 9 * ng && in_range(cg, ng)
            && cl.len() >= 3 * nc && cn.len() >= 3 * nc && lam_n.len() >= nc,
        "art_contact_vel",
    )?;
    art::art_contact_vel(v, w, r, inv_m, iinv_b, cg, cl, cn, lam_n, iters);
    Ok(())
}

/// 部分ごとの姿勢から頂点の位置を書く：pos[gv[k]] = x[vg[k]] + r[vg[k]] · vl[k]
pub fn art_write(pos: &mut [f64], x: &[f64], r: &[f64], gv: &[i64], vg: &[i64], vl: &[f64]) -> Result<(), String> {
    let (nv, ng) = (pos.len() / 3, x.len() / 3);
    need(in_range(gv, nv) && in_range(vg, ng) && vg.len() >= gv.len() && vl.len() >= 3 * gv.len() && r.len() >= 9 * ng, "art_write")?;
    art::art_write(pos, x, r, gv, vg, vl);
    Ok(())
}

/// 点ごとの重力加速度（惑星ごとの和）。gm・radius：惑星ごと。半径の半分より近い所は一定にする
pub fn gravity(p: &[[f64; 3]], centers: &[[f64; 3]], gm: &[f64], radius: &[f64]) -> Result<Vec<[f64; 3]>, String> {
    let np = gm.len();
    if centers.len() < np || radius.len() < np {
        return Err("gravity: 惑星の配列の大きさが合いません".into());
    }
    Ok(p.iter()
        .map(|pp| {
            let mut o = [0.0; 3];
            for k in 0..np {
                let c = centers[k];
                let q = [c[0] - pp[0], c[1] - pp[1], c[2] - pp[2]];
                let r2 = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2]).max((radius[k] * 0.5).powi(2));
                let s = gm[k] / (r2 * r2.sqrt());
                for a in 0..3 {
                    o[a] += q[a] * s;
                }
            }
            o
        })
        .collect())
}
