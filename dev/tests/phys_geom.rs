//! 幾何・描画の準備・構築物の1ティックのテスト。

mod common;

use std::collections::{HashMap, HashSet};

use alpedia::phys::{self, Body, BodyDesc, PlanetParams, PlanetShape, Proxy, PushItem, TickJobIn, TickPartIn};
use common::*;

#[test]
fn pairs_match_brute_force() {
    let mut rng = Rng::new(7);
    let a: Vec<[f64; 3]> = (0..800).map(|_| [rng.random() * 10.0, rng.random() * 10.0, rng.random() * 10.0]).collect();
    let b: Vec<[f64; 3]> = (0..600).map(|_| [rng.random() * 10.0 + 2.0, rng.random() * 10.0 + 2.0, rng.random() * 10.0 + 2.0]).collect();
    let mut want = HashSet::new();
    for i in 0..a.len() {
        for j in i + 1..a.len() {
            if norm(sub(a[i], a[j])) <= 0.6 {
                want.insert((i, j));
            }
        }
    }
    let got: HashSet<(usize, usize)> = phys::pairs_within(&a, 0.6).into_iter().collect();
    assert_eq!(want, got);
    let mut want = HashSet::new();
    for i in 0..a.len() {
        for j in 0..b.len() {
            if norm(sub(a[i], b[j])) <= 0.7 {
                want.insert((i, j));
            }
        }
    }
    let got: HashSet<(usize, usize)> = phys::pairs_between(&a, &b, 0.7).into_iter().collect();
    assert_eq!(want, got);
}

/// 前は scipy・scikit-image でしていた計算（いちばん近い点・空洞の塗り分け・凸包・等値面）
#[test]
fn nearest_label_hull_mc() {
    let mut rng = Rng::new(9);
    let a: Vec<[f64; 3]> = (0..300).map(|_| [rng.random(), rng.random(), rng.random()]).collect();
    let b: Vec<[f64; 3]> = (0..200).map(|_| [0, 1, 2].map(|_| rng.random() * 1.2 - 0.1)).collect();
    let near = phys::nearest(&a, &b);
    for (k, q) in b.iter().enumerate() {
        let best = (0..a.len()).min_by(|&i, &j| norm(sub(*q, a[i])).partial_cmp(&norm(sub(*q, a[j]))).unwrap()).unwrap();
        assert_eq!(near[k], best as i64);
    }
    let dims = [7usize, 7, 7];
    let id = |x: usize, y: usize, z: usize| (x * 7 + y) * 7 + z;
    let mut solid = vec![true; 343];
    for x in 1..3 {
        for y in 1..3 {
            for z in 1..3 {
                solid[id(x, y, z)] = false; // 中の空洞
                solid[id(x + 3, y + 3, z + 3)] = false; // もう1つ
            }
        }
    }
    solid[0] = false; // 角（外）
    let (lab, n) = phys::label_empty(&solid, dims).unwrap();
    assert_eq!(n, 3);
    let ls: HashSet<i32> = [lab[id(1, 1, 1)], lab[id(5, 5, 5)], lab[0]].into_iter().collect();
    assert_eq!(ls.len(), 3);
    assert!(phys::label_empty(&solid[1..], dims).is_err());
    let mut cube = vec![];
    for x in [-1.0, 0.0, 1.0] {
        for y in [-1.0, 0.0, 1.0] {
            for z in [-1.0, 0.0, 1.0] {
                cube.push([x, y, z]);
            }
        }
    }
    let t = phys::convex_hull(&cube);
    let vol: f64 = t.iter().map(|f| dot(cube[f[0] as usize], cross(cube[f[1] as usize], cube[f[2] as usize]))).sum::<f64>().abs() / 6.0;
    assert!((vol - 8.0).abs() < 1e-9);
    let ng = 20;
    let g = |i: usize| -1.0 + 2.0 * i as f64 / (ng - 1) as f64;
    let mut vol3 = vec![0f32; ng * ng * ng];
    for i in 0..ng {
        for j in 0..ng {
            for k in 0..ng {
                vol3[(i * ng + j) * ng + k] = ((g(i) * g(i) + g(j) * g(j) + g(k) * g(k)).sqrt() - 0.7) as f32;
            }
        }
    }
    let (v, f) = phys::marching_cubes(&vol3, [ng, ng, ng], 0.0, [1.0; 3]).unwrap();
    for q in &v {
        let r = norm(sub(*q, [9.5; 3])) / 9.5; // 格子の番号 → 半径（中心は 9.5）
        assert!((r - 0.7).abs() < 0.02);
    }
    let svol: f64 = f.iter().map(|t| dot(v[t[0] as usize], cross(v[t[1] as usize], v[t[2] as usize]))).sum::<f64>() / 6.0;
    assert!(svol > 0.0, "外向き");
    let mut edges: HashMap<(i64, i64), usize> = HashMap::new();
    for t in &f {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            *edges.entry((a.min(b), a.max(b))).or_default() += 1;
        }
    }
    assert!(edges.values().all(|&n| n == 2), "閉じている");
}

/// 負にならない最小二乗：最適の条件（x≥0、x>0 の所は傾き 0、x=0 の所は傾き ≥0）を満たす
#[test]
fn nnls_optimality() {
    let mut rng = Rng::new(4);
    for n in [1usize, 3, 8, 32] {
        let j = rng.normals(n * 6, 1.0);
        let mut a = vec![0.0; n * n];
        for r in 0..n {
            for c in 0..n {
                a[r * n + c] = (0..6).map(|k| j[r * 6 + k] * j[c * 6 + k]).sum();
            }
        }
        let b: Vec<f64> = (0..n).map(|_| rng.normal() + 0.3).collect();
        let x = phys::nnls(&a, n, n, &b).unwrap();
        let res: Vec<f64> = (0..n).map(|r| (0..n).map(|c| a[r * n + c] * x[c]).sum::<f64>() - b[r]).collect();
        let grad: Vec<f64> = (0..n).map(|c| (0..n).map(|r| a[r * n + c] * res[r]).sum()).collect();
        let amax = a.iter().fold(0.0f64, |m, v| m.max(v.abs()));
        let bmax = b.iter().fold(0.0f64, |m, v| m.max(v.abs()));
        let tol = 1e-6 * 1f64.max(amax * amax * bmax.max(1.0));
        assert!(x.iter().all(|&v| v >= 0.0));
        for c in 0..n {
            if x[c] > 1e-9 {
                assert!(grad[c].abs() < tol);
            } else {
                assert!(grad[c] > -tol);
            }
        }
    }
    assert!(phys::nnls(&[1.0, 2.0], 2, 2, &[1.0, 1.0]).is_err());
}

/// 描画用の頂点（位置・法線・陰影・噴射の色・UV）が、ひとつずつ計算した値と同じ
#[test]
fn mesh_pack_matches_reference() {
    let mut rng = Rng::new(7);
    let (nvox, m, nf) = (6usize, 120usize, 200usize);
    let pos: Vec<f64> = rng.normals(24 * nvox, 1.0).into_iter().map(|x| x + 500.0).collect();
    let vidx: Vec<i64> = (0..8 * m).map(|_| rng.int(8 * nvox) as i64).collect();
    let mut w: Vec<f64> = (0..8 * m).map(|_| rng.random()).collect();
    for r in w.chunks_exact_mut(8) {
        let s: f64 = r.iter().sum();
        r.iter_mut().for_each(|x| *x /= s);
    }
    let faces: Vec<i64> = (0..3 * nf).map(|_| rng.int(m) as i64).collect();
    let origin = [499.0, 501.0, 500.5];
    let mut firing = vec![0.0; nvox];
    firing[2] = 0.7;
    let sl = norm([0.35, 0.85, 0.4]);
    let sun = [0.35 / sl, 0.85 / sl, 0.4 / sl];
    let amb = 0.38;
    let mut gd = vec![];
    for (st, step) in [(0usize, 2usize), (1, 3)] {
        let vs: Vec<i64> = (st..m).step_by(step).map(|x| x as i64).collect();
        let k = vs.len();
        let cols: Vec<f64> = (0..3 * k).map(|_| rng.random()).collect();
        let uv: Vec<f32> = (0..2 * k).map(|_| rng.random() as f32).collect();
        let owner: Vec<i64> = (0..k).map(|_| rng.int(nvox) as i64).collect();
        gd.push((vs, cols, uv, owner));
    }
    let groups: Vec<phys::MeshGroup> = gd.iter().map(|(v, c, u, o)| phys::MeshGroup { verts: v, cols: c, uv: u, owner: o }).collect();
    let skin = phys::skin(&pos, &vidx, &w).unwrap();
    let vv: Vec<f64> = skin.iter().flat_map(|q| sub(*q, origin)).collect();
    let nn = phys::vertex_normals(&vv, &faces).unwrap();
    for fr in [None, Some(&firing[..])] {
        let outs = phys::mesh_pack(&pos, &vidx, &w, &faces, origin, &groups, sun, amb, fr).unwrap();
        for ((vs, cols, uv, owner), o) in gd.iter().zip(&outs) {
            for (k, &vi) in vs.iter().enumerate() {
                let i = vi as usize;
                let n = nn[i];
                let kk = amb + (1.0 - amb) * dot(n, sun).clamp(0.0, 1.0);
                let mut dark = 1.0; // 噴射の炎は法線を短くして、夜も光らせる（shader.wgsl の relight。X-97）
                let mut col = [cols[3 * k] * kk, cols[3 * k + 1] * kk, cols[3 * k + 2] * kk];
                if let Some(f) = fr {
                    let fl = f[owner[k] as usize];
                    let hot = [1.0, 0.75, 0.25];
                    dark = 1.0 - fl;
                    col = [0, 1, 2].map(|a| col[a] * (1.0 - fl * 0.6) + hot[a] * fl);
                }
                let want = [vv[3 * i], vv[3 * i + 1], vv[3 * i + 2], n[0] * dark, n[1] * dark, n[2] * dark, col[0], col[1], col[2], 1.0,
                            uv[2 * k] as f64, uv[2 * k + 1] as f64];
                for q in 0..12 {
                    assert!((o[12 * k + q] as f64 - want[q]).abs() < 1e-5);
                }
            }
        }
    }
    let bad = [phys::MeshGroup { verts: &[999], cols: &[0.0; 3], uv: &[0.0; 2], owner: &[0] }];
    assert!(phys::mesh_pack(&pos, &vidx, &w, &faces, origin, &bad, sun, amb, None).is_err());
}

#[test]
fn lod_and_decal_vertices() {
    let id = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
    let v = phys::lod_vertices(&[0.0; 3], &[1.0; 3], &[0.5; 3], &id, [10.0, 0.0, 0.0], [0.0; 3], 0.5, [0.0, 1.0, 0.0], 0.4).unwrap();
    assert_eq!(v.len(), 24 * 12);
    for q in v.chunks_exact(12) {
        assert!((q[0] - 10.0).abs() <= 0.5 + 1e-6 && q[1].abs() <= 0.5 + 1e-6);
        assert_eq!(q[9], 1.0);
    }
    // 上の面は日なた（色そのまま）、下の面は環境光だけ
    assert!((v[2 * 4 * 12 + 6] - 0.5).abs() < 1e-6);
    assert!((v[3 * 4 * 12 + 6] - 0.2).abs() < 1e-6);
    assert!(phys::lod_vertices(&[0.0; 3], &[1.0; 2], &[0.5; 3], &id, [0.0; 3], [0.0; 3], 0.5, [0.0, 1.0, 0.0], 0.4).is_err());
    let mut p8 = vec![];
    for k in 0..8 {
        p8.extend([(k & 1) as f64 * 0.5, ((k >> 1) & 1) as f64 * 0.5, ((k >> 2) & 1) as f64 * 0.5]);
    }
    let q = phys::decal_quads(&p8, &[0.0, 1.0, 0.0], &[0.0, 0.0, 1.0], &[0.0, 0.0, 1.0, 1.0], 0.5, [0.0; 3], [0.0, 1.0, 0.0], 0.4).unwrap();
    assert_eq!(q.len(), 4 * 12);
    for r in q.chunks_exact(12) {
        assert!((r[1] - (0.25 + 0.25 * 1.012)).abs() < 1e-5, "上の面の少し外");
        assert!((r[4] - 1.0).abs() < 1e-6);
    }
}

#[test]
fn grade_path_respects_the_slope() {
    // 真ん中に高い壁（越えると高い）。壁の端を回る道を探す
    let (nu, nv) = (20usize, 20usize);
    let mut h = vec![0.0; nu * nv];
    for j in 0..16 {
        h[10 * nv + j] = 50.0;
    }
    let ex = vec![1.0; nu * nv];
    let cost = phys::GradeCost { climb: 1.0, steep: 100.0, grade: 0.1, greed: 1.0, reach: 0, earth: 0.0 };
    let s = 2 * nv + 2;
    let t = 17 * nv + 2;
    let path = phys::grade_path(&h, &ex, nu, nv, 1.0, s, t, &cost).unwrap();
    assert_eq!(path[0], s);
    assert_eq!(*path.last().unwrap(), t);
    assert!(path.iter().all(|&k| h[k] == 0.0), "壁を越えない");
    assert_eq!(phys::grade_path(&h, &ex, nu, nv, 1.0, s, s, &cost).unwrap(), vec![s]);
    assert!(phys::grade_path(&h, &ex[1..], nu, nv, 1.0, s, t, &cost).is_err());
    let cost = phys::GradeCost { reach: 4, earth: 5.0, ..cost };
    assert!(!phys::grade_path(&h, &ex, nu, nv, 1.0, s, t, &cost).unwrap().is_empty());
}

#[test]
fn noise_is_in_range_and_matches() {
    let mut rng = Rng::new(3);
    let p: Vec<[f64; 3]> = (0..1000).map(|_| rng.vec3(10.0)).collect();
    let a = phys::noise(&p, 5, 0);
    let b = phys::noise(&p, 5, 4);
    assert!(a.iter().chain(b.iter()).all(|&x| (0.0..=1.0).contains(&x)));
    for i in 0..p.len() {
        assert_eq!(a[i], phys::planet::value_noise(p[i], 5));
    }
}

#[test]
fn obj_and_voxelize() {
    let obj = "v 0 0 0\nv 2 0 0\nv 2 2 0\nv 0 2 0\nv 0 0 2\nv 2 0 2\nv 2 2 2\nv 0 2 2\nusemtl a\n\
               f 1 3 2\nf 1 4 3\nf 5 6 7\nf 5 7 8\nf 1 2 6\nf 1 6 5\nf 4 7 3\nf 4 8 7\nf 1 5 8\nf 1 8 4\nf 2 3 7\nf 2 7 6\n";
    let (v, t, m, names) = phys::obj_parse(obj).unwrap();
    assert_eq!((v.len(), t.len(), m.len()), (8, 12, 12));
    assert!(names.contains(&"a".to_string()));
    let (cells, ti) = phys::voxelize(&v, &t, 1.0, [2, 2, 2]).unwrap();
    assert_eq!(cells.len(), 8);
    assert_eq!(ti.len(), 8);
    assert!(phys::voxelize(&v, &[[0, 1, 99]], 1.0, [2, 2, 2]).is_err());
}

/// ボクセル 1 つの構築物（形の芯・当たり判定・Body・Proxy）
struct One {
    body: Body,
    proxy: Proxy,
    pos: Vec<f64>,
    local: Vec<f64>,
}

fn one_voxel(center: [f64; 3], size: f64) -> One {
    let h = size * 0.5;
    let mut pos = vec![];
    let mut local = vec![];
    for k in 0..8 {
        let o = [((k >> 2) & 1) as f64 * 2.0 - 1.0, ((k >> 1) & 1) as f64 * 2.0 - 1.0, (k & 1) as f64 * 2.0 - 1.0];
        pos.extend(add(center, scale(o, h)));
        local.extend(scale(o, h));
    }
    let cells = [[0i64, 0, 0]];
    let (points, segs, tris) = phys::topology(&cells, &[], &[], &[0], &[0; 257], &[]).unwrap();
    assert_eq!(points, vec![0]);
    let id = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
    let (ctype, cidx) = phys::build_contacts(&cells, &pos, &id, &[center], &segs, &tris).unwrap();
    let body = Body::new(BodyDesc {
        size,
        jcount: vec![1.0; 8],
        inv_mass: vec![1.0; 8],
        mass: vec![1.0; 8],
        damp: vec![0.0; 8],
        fric: vec![0.6; 8],
        stiff: vec![1.0],
        plast: vec![0.0],
        yield_: vec![1.0],
        density: vec![1000.0],
        ctype,
        cidx: cidx.into_iter().flatten().collect(),
        cells: Some(vec![0, 0, 0]),
        ..Default::default()
    })
    .unwrap();
    let proxy = Proxy::new(1, size, vec![0, 1], vec![0], vec![1.0], vec![1.0 / 8.0], &[], vec![1.0; 8]).unwrap();
    One { body, proxy, pos, local }
}

fn center_of(p: &[f64]) -> [f64; 3] {
    let mut c = [0.0; 3];
    for k in 0..8 {
        c = add(c, scale(v3(p, k), 1.0 / 8.0));
    }
    c
}

/// ボクセル 1 つが地面に落ちて止まる（剛体・ブロックごとの両方）
#[test]
fn one_voxel_falls_and_rests() {
    let r = 300.0;
    let pl = PlanetShape::new(r, 0.0, 1.0, 1, [0.0; 3], None).unwrap();
    let ground = pl.surface_radius_exact(&[[0.0, 1.0, 0.0]])[0];
    let ctx = [pl.ctx(&PlanetParams { bound: r + 5.0, lipschitz: 1.0, gm: 9.81 * r * r, radius: r, ..Default::default() })];
    let size = 0.5;
    for kind in [0, 1, 2] {
        let mut o = one_voxel([0.0, ground + 2.0, 0.0], size);
        let mut vel = vec![0.0; 24];
        let mut prev = o.pos.clone();
        let force = vec![0.0; 24];
        let (mut rest, mut last_r, mut quat, act) = (o.local.clone(), vec![1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], vec![1.0, 0.0, 0.0, 0.0], vec![1.0; 3]);
        let (mut rb_r, mut rb_x) = (vec![1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], center_of(&o.pos).to_vec());
        let i2 = 16.0 * (size * 0.5) * (size * 0.5);
        let rb_ib = vec![i2, 0.0, 0.0, 0.0, i2, 0.0, 0.0, 0.0, i2];
        for _ in 0..240 {
            let part = match kind {
                0 => TickPartIn::Soft { rest: &mut rest, last_r: &mut last_r, quat: &mut quat, crest: &mut [], act_scale: &act, angles: vec![] },
                _ => TickPartIn::Rigid { full: kind == 2, rb_r: &mut rb_r, rb_x: &mut rb_x, rb_ib: &rb_ib, local: &o.local },
            };
            assert_eq!(part.kind(), kind);
            let job = TickJobIn {
                body: &o.body, proxy: &o.proxy, pos: &mut o.pos, vel: &mut vel, prev: &mut prev, force: &force, cav: vec![], part,
                parallel: false, boxes: vec![], settle_cap: 0.0, no_contact: false,
            };
            let out = phys::step_tick(vec![job], vec![], &[], &ctx, 1.0, 1.0 / 180.0, 3, 6, 30.0, 1.0).unwrap();
            if out.done < 3 {
                break; // Python の処理が要ること（ここでは起きないはず）
            }
        }
        assert!(o.pos.iter().chain(vel.iter()).all(|x| x.is_finite()));
        let c = center_of(&o.pos);
        assert!((c[1] - (ground + size * 0.5)).abs() < 0.08, "kind {kind}: 地面に乗る（高さ {}）", c[1] - ground);
        assert!(c[0].abs() < 0.05 && c[2].abs() < 0.05, "kind {kind}: 横に滑らない");
        assert!(vel.iter().all(|v| v.abs() < 0.3), "kind {kind}: 止まる");
    }
}

#[test]
fn step_tick_rejects_bad_sizes() {
    let o = one_voxel([0.0; 3], 0.5);
    let (mut pos, mut vel, mut prev) = (vec![0.0; 21], vec![0.0; 24], vec![0.0; 24]);
    let (mut rb_r, mut rb_x) = (vec![0.0; 9], vec![0.0; 3]);
    let job = TickJobIn {
        body: &o.body, proxy: &o.proxy, pos: &mut pos, vel: &mut vel, prev: &mut prev, force: &[0.0; 24], cav: vec![],
        part: TickPartIn::Rigid { full: false, rb_r: &mut rb_r, rb_x: &mut rb_x, rb_ib: &[0.0; 9], local: &[0.0; 24] },
        parallel: false, boxes: vec![], settle_cap: 0.0, no_contact: false,
    };
    assert!(phys::step_tick(vec![job], vec![], &[], &[], 1.0, 0.01, 1, 1, 1.0, 1.0).is_err());
}

/// 重なった 2 つの構築物が押し出されて離れる
#[test]
fn push_apart_separates_overlapping() {
    let mut a = one_voxel([0.0; 3], 0.5);
    let mut b = one_voxel([0.2, 0.0, 0.0], 0.5);
    let vel = vec![0.0; 24];
    let d0 = norm(sub(center_of(&a.pos), center_of(&b.pos)));
    let (pa, pb) = (&mut a.pos, &mut b.pos);
    let mut items = [
        PushItem { proxy: &a.proxy, pos: pa, vel: &vel, rigid: false, fixed: false },
        PushItem { proxy: &b.proxy, pos: pb, vel: &vel, rigid: false, fixed: false },
    ];
    // 止まっている物どうしなので「触れている」にはならない（相対速度があるときだけ）
    let phys::PushOut { woke, touch, .. } = phys::push_apart(&mut items, 2).unwrap();
    assert!(woke.is_empty() && touch.iter().all(|&t| !t));
    let d1 = norm(sub(center_of(&a.pos), center_of(&b.pos)));
    assert!(d1 > d0 + 1e-4, "離れる向き {d0} → {d1}");
    assert!(a.pos.iter().chain(b.pos.iter()).all(|x| x.is_finite()));
}

#[test]
fn rigid_end_returns_the_fitted_pose() {
    let o = one_voxel([1.0, 2.0, 3.0], 0.5);
    let mut pos = o.pos.clone();
    let mut vel = vec![0.0; 24];
    let prev: Vec<f64> = o.pos.iter().enumerate().map(|(i, x)| if i % 3 == 1 { x - 0.01 } else { *x }).collect();
    let (r, x) = phys::rigid_end(&mut pos, &mut vel, &prev, &o.local, &[1.0; 8], 0.01).unwrap();
    assert!(max_diff(&r, &[1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]) < 1e-9);
    assert!(max_diff(&x, &[1.0, 2.0, 3.0]) < 1e-9);
    assert!(vel.chunks_exact(3).all(|v| (v[1] - 1.0).abs() < 1e-6));
    assert!(phys::rigid_end(&mut pos, &mut vel, &prev[3..], &o.local, &[1.0; 8], 0.01).is_err());
}
