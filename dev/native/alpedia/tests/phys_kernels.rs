//! 構築物の物理の小さな計算（kern_api）のテスト（前は dev/tests/test_native.py の TestKernels）。

mod common;

use alpedia::phys;
use common::*;

fn corners() -> Vec<[f64; 3]> {
    let mut v = vec![];
    for x in [0.0, 1.0] {
        for y in [0.0, 1.0] {
            for z in [0.0, 1.0] {
                v.push([x - 0.5, y - 0.5, z - 0.5]);
            }
        }
    }
    v
}

/// 形が回って動いただけ（伸び縮みなし）なら、形合わせは位置を変えず、その回転を返す
#[test]
fn shape_match_keeps_rigid_shape() {
    let n = 200;
    let mut rng = Rng::new(1);
    let c = corners();
    let rest: Vec<f64> = (0..n).flat_map(|_| c.iter().flatten().copied().collect::<Vec<_>>()).collect();
    let rs: Vec<[[f64; 3]; 3]> = (0..n).map(|_| rng.rot()).collect();
    let mut pos = vec![];
    for r in &rs {
        let t = rng.vec3(5.0);
        for q in &c {
            pos.extend(add(mat_vec(r, *q), t));
        }
    }
    let (sc, st) = (vec![1.0; 3 * n], vec![1.0; n]);
    let vox: Vec<i64> = (0..n as i64).collect();
    for par in [false, true] {
        let mut p = pos.clone();
        let mut r = vec![0.0; 9 * n];
        let mut q = vec![0.0; 4 * n];
        for i in 0..n {
            q[4 * i] = 1.0;
        }
        phys::shape_match(&mut p, &rest, &sc, &st, &vox, &mut r, &mut q, par).unwrap();
        assert!(max_diff(&p, &pos) < 1e-7);
        let want: Vec<f64> = rs.iter().flat_map(|m| m.iter().flatten().copied().collect::<Vec<_>>()).collect();
        assert!(max_diff(&r, &want) < 1e-6);
    }
    // 並列のときに同じ番号があれば断る
    let mut p = pos.clone();
    let (mut r, mut q) = (vec![0.0; 9 * n], vec![0.0; 4 * n]);
    assert!(phys::shape_match(&mut p, &rest, &sc, &st, &[0, 0], &mut r, &mut q, true).is_err());
}

#[test]
fn joints_keep_satisfied_lengths() {
    let mut rng = Rng::new(2);
    let nv = 400;
    let pos = rng.normals(3 * nv, 1.0);
    let ja: Vec<i64> = (0..300).map(|_| rng.int(nv) as i64).collect();
    let jb: Vec<i64> = (0..300).map(|_| rng.int(nv) as i64).collect();
    let jr: Vec<f64> = (0..300).map(|k| norm(sub(v3(&pos, ja[k] as usize), v3(&pos, jb[k] as usize)))).collect();
    let mut p = pos.clone();
    phys::solve_joints(&mut p, &ja, &jb, &jr, &[1.0; 300], &vec![1.0; nv], &vec![1.0; nv]).unwrap();
    assert!(max_diff(&p, &pos) < 1e-9);
    // 縮めたい長さ：近づく
    let jr2: Vec<f64> = jr.iter().map(|x| x * 0.5).collect();
    let mut p = pos.clone();
    phys::solve_joints(&mut p, &ja, &jb, &jr2, &[1.0; 300], &vec![1.0; nv], &vec![1.0; nv]).unwrap();
    let mean = |q: &[f64]| (0..300).map(|k| norm(sub(v3(q, ja[k] as usize), v3(q, jb[k] as usize)))).sum::<f64>() / 300.0;
    assert!(mean(&p) < mean(&pos));
}

#[test]
fn skin_normals_write() {
    let mut rng = Rng::new(3);
    let pos = rng.normals(1500, 1.0);
    let vi: Vec<i64> = (0..1600).map(|_| rng.int(500) as i64).collect();
    let w: Vec<f64> = (0..1600).map(|_| rng.random()).collect();
    let s = phys::skin(&pos, &vi, &w).unwrap();
    for m in 0..200 {
        let mut e = [0.0; 3];
        for k in 0..8 {
            e = add(e, scale(v3(&pos, vi[8 * m + k] as usize), w[8 * m + k]));
        }
        assert!(max_diff(&s[m], &e) < 1e-9);
    }
    let n = phys::vertex_normals(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0], &[0, 1, 2]).unwrap();
    assert!(n.iter().all(|q| (q[2].abs() - 1.0).abs() < 1e-9));
    let x = rng.normals(12, 1.0);
    let rs: Vec<[[f64; 3]; 3]> = (0..4).map(|_| rng.rot()).collect();
    let r: Vec<f64> = rs.iter().flat_map(|m| m.iter().flatten().copied().collect::<Vec<_>>()).collect();
    let gv: Vec<i64> = (0..30).collect();
    let vg: Vec<i64> = (0..30).map(|_| rng.int(4) as i64).collect();
    let vl = rng.normals(90, 1.0);
    let mut p = vec![0.0; 90];
    phys::art_write(&mut p, &x, &r, &gv, &vg, &vl).unwrap();
    for k in 0..30 {
        let g = vg[k] as usize;
        let e = add(v3(&x, g), mat_vec(&rs[g], v3(&vl, k)));
        assert!(max_diff(&v3(&p, k), &e) < 1e-9);
    }
}

/// 箱までの距離を、ひとつずつ計算した値と比べる
fn box_ref(p: [f64; 3], c: &[f64], a: &[f64], e: &[f64]) -> (f64, usize) {
    let nb = c.len() / 3;
    let mut best = (f64::INFINITY, 0);
    for b in 0..nb {
        let d = sub(p, v3(c, b));
        let q = [0, 1, 2].map(|i| a[9 * b + 3 * i] * d[0] + a[9 * b + 3 * i + 1] * d[1] + a[9 * b + 3 * i + 2] * d[2]);
        let aq = [0, 1, 2].map(|i| q[i].abs() - e[3 * b + i]);
        let out = norm(aq.map(|x| x.max(0.0)));
        let dist = out + aq[0].max(aq[1]).max(aq[2]).min(0.0);
        if dist < best.0 {
            best = (dist, b);
        }
    }
    best
}

fn boxes(rng: &mut Rng, nb: usize) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
    let c = rng.normals(3 * nb, 3.0);
    let a: Vec<f64> = (0..nb).flat_map(|_| rng.rot().iter().flatten().copied().collect::<Vec<_>>()).collect();
    let e: Vec<f64> = (0..3 * nb).map(|_| rng.random() + 0.2).collect();
    (c, a, e)
}

#[test]
fn box_sdf_matches_reference() {
    let mut rng = Rng::new(3);
    let (c, a, e) = boxes(&mut rng, 20);
    let p = rng.normals(1500, 4.0);
    let (d, n, k) = phys::box_sdf(&p, &c, &a, &e).unwrap();
    for i in 0..500 {
        let (d1, k1) = box_ref(v3(&p, i), &c, &a, &e);
        assert!((d1 - d[i]).abs() < 1e-9);
        assert_eq!(k1 as i64, k[i]);
        assert!((norm(n[i]) - 1.0).abs() < 1e-9);
        if d1 > 0.0 {
            // 外の点：向きは最近点からの向き
            let q = add(v3(&p, i), scale(n[i], 1e-4));
            let (d3, _, _) = phys::box_sdf(&q, &c, &a, &e).unwrap();
            assert!((d3[0] - d1 - 1e-4).abs() < 1e-6);
        }
    }
    assert!(phys::box_sdf(&p, &[], &[], &[]).is_err());
}

#[test]
fn ray_boxes_hit_the_surface_first() {
    let mut rng = Rng::new(4);
    let mut n_hit = 0;
    for _ in 0..300 {
        let nb = 1 + rng.int(7);
        let (c, a, e) = boxes(&mut rng, nb);
        let o = rng.vec3(6.0);
        let dd = sub(v3(&c, 0), o);
        let d = scale(dd, 1.0 / norm(dd));
        let cr: Vec<[f64; 3]> = (0..nb).map(|b| v3(&c, b)).collect();
        let er: Vec<[f64; 3]> = (0..nb).map(|b| v3(&e, b)).collect();
        let ar: Vec<[[f64; 3]; 3]> = (0..nb).map(|b| [v3(&a, 3 * b), v3(&a, 3 * b + 1), v3(&a, 3 * b + 2)]).collect();
        let Some((t, _k, nrm)) = phys::ray_boxes(o, d, &cr, &ar, &er, 30.0).unwrap() else { continue };
        n_hit += 1;
        let p = add(o, scale(d, t));
        if t > 0.0 {
            assert!(box_ref(p, &c, &a, &e).0.abs() < 1e-6, "当たった点は箱の表面");
            assert!(dot(nrm, d) < 0.0, "法線はレイと向き合う");
        }
        if t == 0.0 {
            assert!(box_ref(o, &c, &a, &e).0 < 1e-9, "t = 0 は目が箱の中のとき");
            continue;
        }
        // それより手前の点はどの箱にも入っていない
        let tm = (t - 1e-3).max(0.0);
        for s in 0..19 {
            let q = add(o, scale(d, tm * s as f64 / 19.0));
            assert!(box_ref(q, &c, &a, &e).0 > -1e-9, "t {t} s {s} d0 {}", box_ref(o, &c, &a, &e).0);
        }
    }
    assert!(n_hit > 100);
}

/// 関節つき剛体の解き方（回転だけ・ヒンジあり）が、値を壊さずに動く
#[test]
fn art_runs() {
    let mut rng = Rng::new(4);
    let (g, nr, nc) = (4usize, 3usize, 20usize);
    let x0 = rng.normals(3 * g, 1.0);
    let r0: Vec<f64> = (0..g).flat_map(|_| rng.rot().iter().flatten().copied().collect::<Vec<_>>()).collect();
    let inv_m: Vec<f64> = (0..g).map(|_| rng.random() + 0.5).collect();
    let mut ib = vec![0.0; 9 * g];
    for k in 0..g {
        for a in 0..3 {
            ib[9 * k + 4 * a] = rng.random() + 0.5;
        }
    }
    let (ra, rb) = ([0i64, 1, 2], [1i64, 2, 3]);
    let (la, lb, lc) = (rng.normals(12 * nr, 1.0), rng.normals(12 * nr, 1.0), rng.normals(3 * nr, 1.0));
    let (ang, cap) = (rng.normals(nr, 1.0), vec![0.3; nr]);
    let cg: Vec<i64> = (0..nc).map(|_| rng.int(g) as i64).collect();
    let cl = rng.normals(3 * nc, 1.0);
    let cn: Vec<f64> = (0..nc).flat_map(|_| rng.unit()).collect();
    let cd: Vec<f64> = (0..nc).map(|_| rng.random() * 0.1).collect();
    let (cp, cprev, cvs) = (rng.normals(3 * nc, 1.0), rng.normals(3 * nc, 1.0), rng.normals(3 * nc, 1.0));
    let cmu: Vec<f64> = (0..nc).map(|_| rng.random()).collect();
    let hk = [[0i64, 1], [-1, -1], [2, 3]];
    for h in [None, Some(&hk[..])] {
        let (mut x, mut r, mut lam) = (x0.clone(), r0.clone(), vec![0.0; nc]);
        phys::art_solve(&mut x, &mut r, &inv_m, &ib, &ra, &rb, &la, &lb, &lc, &ang, &cap, &cg, &cl, &cn, &cd, &cp, &cprev, &cvs, &cmu,
                        0.005, 6, &mut lam, h).unwrap();
        assert!(x.iter().chain(r.iter()).all(|v| v.is_finite()) && lam.iter().all(|&l| l >= 0.0));
        for k in 0..g {
            let m = &r[9 * k..9 * k + 9];
            for i in 0..3 {
                for j in 0..3 {
                    let rr: f64 = (0..3).map(|q| m[3 * i + q] * m[3 * j + q]).sum();
                    assert!((rr - if i == j { 1.0 } else { 0.0 }).abs() < 1e-6, "回転のまま");
                }
            }
        }
    }
    let (mut v, mut w) = (rng.normals(3 * g, 1.0), rng.normals(3 * g, 1.0));
    let lam: Vec<f64> = (0..nc).map(|_| rng.normal().abs()).collect();
    phys::art_contact_vel(&mut v, &mut w, &r0, &inv_m, &ib, &cg, &cl, &cn, &lam, 3).unwrap();
    assert!(v.iter().chain(w.iter()).all(|q| q.is_finite()));
    // ヒンジの辺の番号がおかしければ断る
    let mut lam = vec![0.0; nc];
    let (mut x, mut r) = (x0.clone(), r0.clone());
    assert!(phys::art_solve(&mut x, &mut r, &inv_m, &ib, &ra, &rb, &la, &lb, &lc, &ang, &cap, &cg, &cl, &cn, &cd, &cp, &cprev, &cvs, &cmu,
                            0.005, 6, &mut lam, Some(&[[0, 7], [-1, -1], [2, 3]])).is_err());
}

#[test]
fn bad_arrays_are_rejected() {
    let mut p = vec![0.0; 12];
    assert!(phys::solve_joints(&mut p, &[0, 9], &[1, 2], &[0.0; 2], &[0.0; 2], &[1.0; 4], &[1.0; 4]).is_err());
    assert!(phys::skin(&p, &[0, 1, 2, 3, 4, 5, 6, 99], &[1.0; 8]).is_err());
    assert!(phys::vertex_normals(&p, &[0, 1, 5]).is_err());
    assert!(phys::contact_cores(&p, &[0; 4], &[0; 12]).is_err(), "頂点が 8 の倍数でない");
    assert!(phys::art_write(&mut p, &[0.0; 3], &[0.0; 9], &[0], &[3], &[0.0; 3]).is_err());
}

#[test]
fn gravity_is_the_sum_over_planets() {
    let c = [[0.0, 0.0, 0.0], [0.0, 0.0, 4000.0]];
    let (gm, r) = ([1e6, 3e5], [600.0, 200.0]);
    let mut rng = Rng::new(6);
    let p: Vec<[f64; 3]> = (0..100).map(|_| rng.vec3(800.0)).collect();
    let g = phys::gravity(&p, &c, &gm, &r).unwrap();
    for (i, q) in p.iter().enumerate() {
        let mut e = [0.0; 3];
        for k in 0..2 {
            let d = sub(c[k], *q);
            let r2 = dot(d, d).max((r[k] * 0.5f64).powi(2));
            e = add(e, scale(d, gm[k] / r2.powf(1.5)));
        }
        assert!(max_diff(&g[i], &e) < 1e-12);
    }
    assert!(phys::gravity(&p, &c[..1], &gm, &r).is_err());
}
