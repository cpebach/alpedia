//! 構築物の形（芯・メッシュ・当たり判定の点）のテスト。

mod construct_util;

use std::collections::{HashMap, HashSet};

use alpedia::core::construct::{link_key, DevIn, VoxelIn};
use alpedia::core::shape::{self, ShapeMesh};
use alpedia::util::v3::{cross, sub};
use construct_util::*;

fn tris(mats: [&str; 3], dev: Option<DevIn>) -> usize {
    let reg = registry();
    let v = vec![VoxelIn::new([0, 0, 0], mats[0]), VoxelIn { cell: [1, 0, 0], mat: mats[1].into(), dev }, VoxelIn::new([1, 1, 0], mats[2])];
    make(&reg, &v).phys.topo.tris.len()
}

#[test]
fn stairs_fill_only_between_same_kind() {
    assert_eq!(tris(["steel"; 3], None), 1);
    assert_eq!(tris(["steel", "wood", "steel"], None), 0);
    assert_eq!(tris(["steel", "steel", "wood"], None), 0);
    assert_eq!(tris(["steel"; 3], Some(DevIn::new("battery", 2))), 0);
}

/// (頂点, 三角形, 穴（向かいの辺が無い辺）の数)
fn mesh_of(v: &[VoxelIn]) -> (ShapeMesh, usize) {
    let reg = registry();
    let c = make(&reg, v);
    let m = shape::build_mesh(&c, true).expect("メッシュ");
    let key = |p: [f64; 3]| p.map(|x| (x * 1e5).round() as i64);
    let mut e: HashMap<([i64; 3], [i64; 3]), usize> = HashMap::new();
    for f in &m.faces {
        for (a, b) in [(0, 1), (1, 2), (2, 0)] {
            *e.entry((key(m.rest[f[a] as usize]), key(m.rest[f[b] as usize]))).or_default() += 1;
        }
    }
    let holes = e.iter().filter(|((a, b), n)| e.get(&(*b, *a)).copied().unwrap_or(0) != **n).count();
    (m, holes)
}

#[test]
fn low_poly_mesh() {
    let (m, holes) = mesh_of(&[VoxelIn::new([0, 0, 0], "wood")]);
    assert!(m.faces.len() <= 60, "{}", m.faces.len());
    assert_eq!(holes, 0);
    let mut normals = HashSet::new();
    for f in &m.faces {
        let p = [0, 1, 2].map(|k| m.rest[f[k] as usize]);
        let n = cross(sub(p[1], p[0]), sub(p[2], p[0]));
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        normals.insert(n.map(|x| (x / l * 1000.0).round() as i64));
    }
    assert_eq!(normals.len(), 26, "軸・辺・角の 26 の面");
    assert_eq!(m.w.len(), m.rest.len());
    assert_eq!(m.inner.len(), m.faces.len());

    let block: Vec<VoxelIn> = (0..6).flat_map(|x| (0..6).flat_map(move |y| (0..6).map(move |z| VoxelIn::new([x, y, z], "concrete")))).collect();
    let stairs: Vec<VoxelIn> = (0..5)
        .flat_map(|i| (0..=i).flat_map(move |y| (0..4).map(move |z| VoxelIn::new([i, y, z], if z < 2 { "wood" } else { "steel" }))))
        .collect();
    for v in [&block, &stairs] {
        let (_, holes) = mesh_of(v);
        assert_eq!(holes, 0);
    }
    let (m, _) = mesh_of(&block);
    for f in &m.faces {
        let c = [0, 1, 2].map(|k| (m.rest[f[0] as usize][k] + m.rest[f[1] as usize][k] + m.rest[f[2] as usize][k]) / 3.0);
        assert!(!c.iter().all(|x| *x > 0.6 && *x < 5.4), "詰まった塊の中に面が無い");
    }
}

#[test]
fn hollow_box_has_inner_faces() {
    // 中が空いた箱：内側の面は inner
    let v: Vec<VoxelIn> = (0..5)
        .flat_map(|x| (0..5).flat_map(move |y| (0..5).map(move |z| [x, y, z])))
        .filter(|q: &[i64; 3]| q.iter().any(|a| *a == 0 || *a == 4))
        .map(|q| VoxelIn::new(q, "concrete"))
        .collect();
    let (m, holes) = mesh_of(&v);
    assert_eq!(holes, 0);
    assert!(m.inner.iter().any(|x| *x), "空洞を向いた面がある");
    assert!(m.inner.iter().any(|x| !*x));
    assert_eq!(shape::find_cavities(&v.iter().map(|x| x.cell).collect::<Vec<_>>()).len(), 1);
}

#[test]
fn adjacent_slopes_of_different_kinds_join() {
    let reg = registry();
    let l = [(0, 0), (1, 0), (1, 1)];
    let mut v: Vec<VoxelIn> = l.iter().map(|&(x, y)| VoxelIn::new([x, y, 0], "steel")).collect();
    v.extend(l.iter().map(|&(x, y)| VoxelIn::new([x, y, 1], "wood")));
    let c = make(&reg, &v);
    let kinds: HashSet<Vec<String>> = c
        .phys
        .topo
        .tris
        .iter()
        .map(|t| {
            let mut s: Vec<String> = t.iter().map(|&i| c.mats[i].clone()).collect::<HashSet<_>>().into_iter().collect();
            s.sort();
            s
        })
        .collect();
    assert!(kinds.contains(&vec!["steel".to_string(), "wood".to_string()]), "鋼鉄と木をまたぐ斜面の三角形がある");
}

#[test]
fn flat_mesh_and_background() {
    let reg = registry();
    let v: Vec<VoxelIn> = (0..3).flat_map(|x| (0..3).map(move |y| VoxelIn::new([x, y, 0], "steel"))).collect();
    let mut c = make(&reg, &v);
    let m = shape::build_mesh(&c, false).unwrap();
    assert!(m.flat);
    assert_eq!(m.faces.len(), 12, "6 つの面がそれぞれ 1 つの四角（三角形 2 つ）");
    // 裏で作る
    let mut ok = false;
    for _ in 0..500 {
        if c.request_mesh(true) {
            ok = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(ok, "裏でメッシュができる");
    let a = c.cached_mesh(true).unwrap();
    let b = c.mesh_for(true);
    assert!(std::sync::Arc::ptr_eq(&a, &b));
    // 形が変わったら作り直し
    c.remove_voxels(&[0]);
    assert!(!c.mesh_ready(true));
    assert!(!c.mesh_for(true).faces.is_empty());
}

/// 結合した相手は升目の上で 1000 マス以上離れた所に置かれる。空いている所を端から調べて固まらない（X-102）
#[test]
fn flat_mesh_with_far_parts() {
    let reg = registry();
    let part = |o: i64| (0..3).flat_map(move |x| (0..3).map(move |y| VoxelIn::new([x + o, y + o, o], "steel")));
    let c = make(&reg, &part(0).chain(part(1003)).collect::<Vec<_>>());
    let t0 = std::time::Instant::now();
    let m = shape::build_mesh(&c, false).unwrap();
    assert!(t0.elapsed().as_secs_f64() < 5.0, "すぐに終わる: {:?}", t0.elapsed());
    assert_eq!(m.faces.len(), 24, "離れた 2 つの板が、それぞれ 6 つの四角");
    let far = m.rest.iter().filter(|p| p[0] > 500.0).fold([f64::MIN; 3], |a, p| [a[0].max(p[0]), a[1].max(p[1]), a[2].max(p[2])]);
    assert_eq!(far, [1006.0, 1006.0, 1004.0], "座標は詰める前のまま");
}

/// 格子のずれた相手と結合したあとの、なめらかな形：遠い升目との間に棒を作らず、すぐに終わる（X-102）
#[test]
fn smooth_mesh_with_coupled_far_part() {
    let reg = registry();
    let part = |o: i64| (0..3).flat_map(move |x| (0..3).map(move |y| VoxelIn::new([x + o, y + o, o], "steel")));
    let mut c = make(&reg, &part(0).chain(part(1003)).collect::<Vec<_>>());
    c.extras.insert(link_key([2, 2, 0], [1003, 1003, 1003]), (0..4).map(|k| (k, k, 0.1)).collect());
    c.phys.topo = shape::topology(&c);
    let i = |q: [i64; 3]| c.index[&q];
    let far = [i([2, 2, 0]), i([1003, 1003, 1003])];
    assert!(c.phys.topo.segs.iter().any(|s| s.contains(&far[0]) && s.contains(&far[1])), "結合の線は芯に入っている");
    let t0 = std::time::Instant::now();
    let m = shape::build_mesh(&c, true).unwrap();
    assert!(t0.elapsed().as_secs_f64() < 5.0, "すぐに終わる: {:?}", t0.elapsed());
    assert!(m.rest.iter().all(|p| p[0] < 4.0 || p[0] > 1002.0), "2 つの板の間には何も無い");
    assert!(m.rest.iter().any(|p| p[0] < 4.0) && m.rest.iter().any(|p| p[0] > 1002.0));
}

#[test]
fn collision_proxies_rows() {
    let reg = registry();
    let v = vec![VoxelIn::new([0, 0, 0], "steel"), VoxelIn::new([1, 0, 0], "steel"), VoxelIn::new([1, 1, 0], "steel")];
    let c = make(&reg, &v);
    let w = shape::collision_proxies(&c);
    let t = &c.phys.topo;
    assert_eq!(w.rows, 3 + t.segs.len() + t.tris.len());
    let s = w.mul_vec(&[1.0, 1.0, 1.0]);
    assert!(s.iter().all(|x| (x - 1.0).abs() < 1e-12), "重みの和は 1");
}

#[test]
fn closest_and_doors() {
    let reg = registry();
    let mut c = make(&reg, &vox(&[[0, 0, 0], [1, 0, 0]], "steel"));
    let (d, _, i) = shape::closest_on_shape(&mut c, [0.25, 2.0, 0.25], 10.0).unwrap();
    assert!((d - 1.5).abs() < 1e-6, "{}", d);
    assert_eq!(i, 0);
    // 開いた扉は形に入れない
    let mut st = alpedia::util::Dict::new();
    st.insert("open".into(), serde_json::json!(1.0));
    let v = vec![VoxelIn::new([0, 0, 0], "steel"), VoxelIn { cell: [1, 0, 0], mat: "steel".into(), dev: Some(DevIn { def: "door".into(), dir: Some(2), name: None, state: Some(st) }) }];
    let c = make(&reg, &v);
    assert_eq!(shape::open_doors(&c), vec![false, true]);
    assert_eq!(c.phys.topo.points, vec![0]);
    assert!(c.phys.topo.segs.is_empty());
}
