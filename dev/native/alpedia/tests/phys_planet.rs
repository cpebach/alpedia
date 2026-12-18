//! 惑星の地形（PlanetShape）のテスト（前は dev/tests/test_native.py の TestPlanet・test_collide_planet）。

mod common;

use std::sync::Arc;

use alpedia::phys::{self, EarthParams, PlanetParams, PlanetShape};
use common::*;

const CELL: f64 = 8.0;

/// 洞窟 1 本（a → b、半径 ra・rb）が通る升目に、その洞窟を入れた地球型の値
fn earth_with_cave(a: [f64; 3], b: [f64; 3], ra: f64, rb: f64) -> EarthParams {
    let mut ck = vec![];
    let r = ra.max(rb) + 3.0;
    let lo = [0, 1, 2].map(|k| ((a[k].min(b[k]) - r) / CELL).floor() as i64);
    let hi = [0, 1, 2].map(|k| ((a[k].max(b[k]) + r) / CELL).floor() as i64);
    for x in lo[0]..=hi[0] {
        for y in lo[1]..=hi[1] {
            for z in lo[2]..=hi[2] {
                ck.push(((x + 4096) * 8192 + (y + 4096)) * 8192 + (z + 4096));
            }
        }
    }
    let n = ck.len();
    EarthParams {
        sea: 0.0,
        mountain_h: 120.0,
        hill_h: 22.0,
        flat_r: 38.0,
        spawn_h: 3.0,
        ponds_dir: vec![],
        ponds_rad: vec![],
        ponds_depth: vec![],
        ponds_level: vec![],
        cave_a: vec![a],
        cave_b: vec![b],
        cave_ra: vec![ra],
        cave_rb: vec![rb],
        cell: CELL,
        ck,
        cstart: vec![0; n],
        cend: vec![1; n],
        ccap: vec![0],
        rivers: 1.0,
        relief: 1.0,
        ..Default::default()
    }
}

/// 掘った穴・符号・勾配・タイルの補間を調べる（dev/tests/test_native.py の _compare と同じ）
fn compare(pl: &PlanetShape, radius: f64, n: usize) {
    let mut rng = Rng::new(5);
    let mut d: Vec<[f64; 3]> = (0..n).map(|_| rng.unit()).collect();
    for q in d.iter_mut().take(50) {
        *q = [0.0, 1.0, 0.0]; // 出現地点のまわり
    }
    let c = pl.center();
    let p: Vec<[f64; 3]> = d.iter().map(|&u| add(c, scale(u, radius + rng.uniform(-30.0, 30.0)))).collect();
    // 掘削跡（p[0]・p[1] のまわり）
    let cr = [p[0], p[1]].iter().zip([2.0, 3.0]).map(|(q, r)| { let l = sub(*q, c); [l[0], l[1], l[2], r] }).collect::<Vec<_>>();
    pl.set_craters(&cr);
    // タイルの補間値は、補間しない値に近い
    let s = pl.sample(&d);
    let tv = pl.tile_values(&d);
    let ex = pl.surface_radius_exact(&d);
    for i in 0..n {
        assert!((s[i][0] - tv[i][0]).abs() < 0.25, "補間 {} {}", s[i][0], tv[i][0]);
        assert!((ex[i] - tv[i][0]).abs() < 1e-9);
    }
    // 距離と勾配：sdf_grad の距離は sdf と同じ、勾配は単位ベクトルで、差分の向きとだいたい同じ
    let dd = pl.sdf(&p);
    let (dg, g) = pl.sdf_grad(&p, phys::shape_api::SDF_EPS);
    assert!(max_diff(&dd, &dg) < 1e-9);
    for q in &g[2..] {
        assert!((norm(*q) - 1.0).abs() < 1e-9);
    }
    let e = 1e-3;
    let mut al: Vec<f64> = (0..n)
        .map(|i| {
            let fd = [0, 1, 2].map(|k| {
                let mut a = p[i];
                let mut b = p[i];
                a[k] += e;
                b[k] -= e;
                (pl.sdf(&[a])[0] - pl.sdf(&[b])[0]) / (2.0 * e)
            });
            dot(scale(fd, 1.0 / norm(fd).max(1e-9)), g[i])
        })
        .collect();
    al.sort_by(|a, b| a.partial_cmp(b).unwrap());
    assert!(al[n / 2] > 0.99, "差分の向き {}", al[n / 2]);
    // 掘削跡：中心は地中ではない（くり抜かれている）
    for k in &cr {
        let q = add(c, [k[0], k[1], k[2]]);
        assert!(pl.sdf(&[q])[0] >= k[3] - 1e-6);
    }
    // 地表の上下で符号が変わる
    let up: Vec<[f64; 3]> = d[..200].iter().zip(&ex[..200]).map(|(u, r)| add(c, scale(*u, r + 1.0))).collect();
    let pos = pl.sdf(&up).iter().filter(|&&x| x > 0.0).count();
    assert!(pos as f64 > 0.95 * 200.0);
    pl.set_craters(&[]);
}

#[test]
fn sphere_planet() {
    let pl = PlanetShape::new(800.0, 20.0, 2.5, 1, [10.0, -20.0, 5.0], None).unwrap();
    compare(&pl, 800.0, 1500);
    assert!(pl.height0(&[[0.0, 1.0, 0.0]]).is_err(), "地球型ではない");
    assert!(pl.climate(&[[0.0, 1.0, 0.0]], &[0.0]).is_err());
    // 地球型でなければ名所は無し（木の種類 -1・水面 -1e9）
    let f = pl.features_at(&[[0.0, 1.0, 0.0]], &[0.0], &[0.0], None).unwrap();
    assert_eq!(f[0][5], -1.0);
    assert_eq!(f[0][6], -1e9);
    // 水の無い惑星では穴は満ちない
    pl.set_craters(&[[0.0, 800.0, 0.0, 3.0]]);
    assert_eq!(pl.flood_targets(), vec![f64::NEG_INFINITY]);
}

#[test]
fn earth_planet() {
    let r = 1500.0;
    let u = [0.0, 1.0, 0.0];
    let a = scale(add(u, [0.02, 0.0, 0.0]), r - 25.0);
    let b = scale(add(u, [0.04, 0.0, 0.01]), r - 30.0);
    let pl = PlanetShape::new(r, 150.0, 3.0, 3, [0.0; 3], Some(earth_with_cave(a, b, 4.0, 3.0))).unwrap();
    compare(&pl, r, 300);
    // 洞窟：中は負、向きは単位ベクトル
    let mid = scale(add(a, b), 0.5);
    let (cd, cg) = pl.cave_dist(&[mid, add(mid, [0.0, 2.0, 0.0])]);
    assert!(cd[0] < -2.9 && cd[1] < 0.0);
    assert!((norm(cg[1]) - 1.0).abs() < 1e-6);
    // 高さ・川・気候・名所が全部有限
    let mut rng = Rng::new(8);
    let d: Vec<[f64; 3]> = (0..64).map(|_| rng.unit()).collect();
    let hr = pl.height_rw(&d).unwrap();
    let h0 = pl.height0(&d).unwrap();
    for i in 0..d.len() {
        assert!((hr[i][0] - h0[i]).abs() < 1e-9, "height_rw の高さは height0 と同じ");
    }
    let h: Vec<f64> = h0.clone();
    let cl = pl.climate(&d, &h).unwrap();
    assert!(cl.iter().flatten().all(|x| x.is_finite()));
    let river: Vec<f64> = hr.iter().map(|x| x[1]).collect();
    let f1 = pl.features_at(&d, &h, &vec![0.0; d.len()], Some(&river)).unwrap();
    let f2 = pl.features_at(&d, &h, &vec![0.0; d.len()], None).unwrap();
    for i in 0..d.len() {
        assert!(max_diff(&f1[i], &f2[i]) < 1e-9, "川の水面を渡しても同じ");
    }
    assert!(pl.features_at(&d, &h[1..], &vec![0.0; d.len()], None).is_err());
    // 洞窟の範囲がおかしい値は断る
    let mut bad = earth_with_cave(a, b, 4.0, 3.0);
    bad.cend[0] = 5;
    assert!(PlanetShape::new(r, 150.0, 3.0, 3, [0.0; 3], Some(bad)).is_err());
}

#[test]
fn water_and_floods() {
    // 海面 0 の地球型：海の上から下を見ると水面に当たる
    let r = 1500.0;
    let pl = PlanetShape::new(r, 150.0, 3.0, 3, [0.0; 3], Some(earth_with_cave([0.0; 3], [1.0, 0.0, 0.0], 1.0, 1.0))).unwrap();
    let mut rng = Rng::new(9);
    let sea = (0..4000).map(|_| rng.unit()).find(|&u| { let s = pl.sample(&[u])[0]; s[1] > s[0] + 5.0 }).expect("海がある");
    let s = pl.sample(&[sea])[0];
    let eye = scale(sea, s[1] + 20.0);
    let hit = pl.water_raycast(eye, scale(sea, -1.0), 40.0).expect("水面に当たる");
    assert!((hit.0 - 20.0).abs() < 0.2);
    assert!(pl.water_raycast(scale(sea, s[1] - 1.0), scale(sea, -1.0), 10.0).is_none(), "目が水中なら None");
    assert!((pl.water_depth_at(scale(sea, s[1] - 2.0)) - 2.0).abs() < 1e-6);
    // 水の満ちた掘削跡
    let land = (0..4000).map(|_| rng.unit()).find(|&u| { let s = pl.sample(&[u])[0]; s[0] > s[1] + 10.0 }).expect("陸がある");
    let g = pl.sample(&[land])[0][0];
    let c = scale(land, g);
    pl.set_floods(&[[c[0], c[1], c[2], 3.0, g - 1.0]]);
    assert!((pl.water_depth_at(scale(land, g - 2.0)) - 1.0).abs() < 1e-6);
    assert!(pl.water_depth_at(scale(land, g - 0.5)) < 0.0);
    // 地表への球面行進
    let hit = pl.raycast(scale(land, g + 30.0), scale(land, -1.0), 100.0, 0.9).expect("地面に当たる");
    assert!((hit.0 - 30.0).abs() < 0.5);
}

/// 地面との接触：めり込んだ頂点だけを集め、押し戻したあとは地面の上（ほぼ）にある
#[test]
fn collide_planet() {
    let r = 600.0;
    let pl = PlanetShape::new(r, 10.0, 2.0, 4, [0.0; 3], None).unwrap();
    let up = [0.0, 1.0, 0.0];
    let g = pl.surface_radius_exact(&[up])[0];
    // 4×4 の板（ボクセル 0.5 m）の芯の点を、地面に 0.3 m めり込ませて置く
    let mut pts = vec![];
    for x in 0..4 {
        for z in 0..4 {
            pts.push([x as f64 * 0.5 - 0.75, g - 0.3, z as f64 * 0.5 - 0.75]);
        }
    }
    let n = pts.len();
    let pos0: Vec<f64> = pts.iter().flatten().copied().collect();
    let prev = pos0.clone();
    let vel: Vec<f64> = (0..n).flat_map(|_| [0.0, -5.0, 0.0]).collect();
    let fric = vec![0.5; n];
    let rad = 0.25;
    let sd: Vec<f64> = pl.sdf(&pts).iter().map(|x| x - rad).collect();
    let mut pos = pos0.clone();
    let (want, hit, dep, nrm) = pl.collide(&mut pos, &prev, &vel, &pos0, &fric, rad, r + 20.0, 1.0, Some(up), g, true, 1.0, 1.0, false).unwrap();
    assert!(!hit.is_empty());
    let mut want_hit: Vec<usize> = (0..n).filter(|&i| sd[i] < 0.0).collect();
    want_hit.sort();
    let mut h = hit.clone();
    h.sort();
    assert_eq!(h, want_hit, "めり込んだ頂点だけ");
    for (k, &i) in hit.iter().enumerate() {
        assert!((dep[k] + sd[i]).abs() < 1e-6);
        assert!((norm(nrm[k]) - 1.0).abs() < 1e-9);
        assert!(dot(nrm[k], up) > 0.5, "上向きに押す");
    }
    assert!(want, "剛体のまま速くぶつかる");
    assert_eq!(pos, pos0, "apply でなければ動かさない");
    pl.collide(&mut pos, &prev, &vel, &pos0, &fric, rad, r + 20.0, 1.0, Some(up), g, true, 1.0, 1.0, true).unwrap();
    let after: Vec<[f64; 3]> = pos.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
    let dmax = dep.iter().cloned().fold(0.0, f64::max);
    let m = hit.iter().map(|&i| pl.sdf(&[after[i]])[0] - rad).fold(f64::INFINITY, f64::min);
    assert!(m > -0.3 * dmax);
    assert!(pl.collide(&mut pos, &prev[..3], &vel, &pos0, &fric, rad, r, 1.0, None, g, true, 1.0, 1.0, true).is_err());
}

#[test]
fn bores_pave_volcanoes_and_ctx() {
    let pl = Arc::new(PlanetShape::new(800.0, 20.0, 2.5, 1, [0.0; 3], None).unwrap());
    let g = pl.surface_radius_exact(&[[0.0, 1.0, 0.0]])[0];
    // くり抜き：中は地中でなくなる
    let a = [-5.0, g - 3.0, 0.0];
    let b = [5.0, g - 3.0, 0.0];
    assert!(pl.sdf(&[[0.0, g - 3.0, 0.0]])[0] < 0.0);
    pl.set_bores(&[a], &[b], &[2.0]).unwrap();
    assert!(pl.has_bores());
    assert!(pl.sdf(&[[0.0, g - 3.0, 0.0]])[0] > 0.0);
    assert_eq!(pl.in_bores(&[[0.0, g - 3.0, 0.0], [0.0, g - 30.0, 0.0]]), vec![true, false]);
    assert_eq!(pl.bore_caps([0.0, g, 0.0], 10.0).len(), 1);
    assert!(pl.set_bores(&[a], &[], &[2.0]).is_err());
    // 舗装
    let d = [0.0, 1.0, 0.0];
    pl.set_pave_grid("town:a", d, [1.0, 0.0, 0.0], [0.0, 0.0, 1.0], -10.0, -10.0, 2.0, 10, 10, vec![1; 100], vec![[0.5, 0.4, 0.3]]).unwrap();
    let pv = pl.pave_at(&[d]);
    assert!(pv[0][3] > 0.5 && (pv[0][0] - 0.5).abs() < 1e-6);
    assert!(pl.set_pave_grid("x", d, [1.0, 0.0, 0.0], [0.0, 0.0, 1.0], 0.0, 0.0, 2.0, 3, 3, vec![1; 4], vec![]).is_err());
    pl.clear_pave("town:");
    assert_eq!(pl.pave_at(&[d])[0][3], 0.0);
    // 火山（2 回目は作らない）
    let n = pl.make_volcanoes(3, (60.0, 90.0), (20.0, 30.0), phys::shape_api::VOLCANO_CRATER, phys::shape_api::VOLCANO_DEPTH);
    assert_eq!(n, pl.volcanoes().len());
    assert_eq!(pl.make_volcanoes(9, (60.0, 90.0), (20.0, 30.0), 0.1, 0.1), n);
    // 別のスレッドから同時に使える
    let ths: Vec<_> = (0..4).map(|k| {
        let p = pl.clone();
        std::thread::spawn(move || p.sdf(&[[k as f64, 900.0, 0.0]])[0])
    }).collect();
    for t in ths {
        assert!(t.join().unwrap() > 0.0);
    }
    // 物理に渡す値
    pl.set_center([1.0, 2.0, 3.0]);
    let ctx = pl.ctx(&PlanetParams { bound: 900.0, gm: 1e6, radius: 800.0, ..Default::default() });
    assert_eq!(ctx.center, [1.0, 2.0, 3.0]);
    assert_eq!(ctx.air_h, 1.0);
}

#[test]
fn features_from_rows_checks_sizes() {
    assert!(phys::features_from_rows(&[0], &[0.0; 11]).is_err());
    assert!(phys::features_from_rows(&[999], &[0.0; 12]).is_err());
    let f = phys::features_from_rows(&[0], &[0.0, 1.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 300.0, 50.0, 7.0]).unwrap();
    assert_eq!(f[0].seed, 7);
}
