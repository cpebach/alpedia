//! 構築物を作る・保存・手を加える・調べるテスト（前は dev/tests/test_core.py の TestPhysics・TestDistances など）。

mod construct_util;

use std::collections::HashMap;

use alpedia::core::construct::{Construct, DevIn, Mode, VoxelIn};
use alpedia::util::v3::{norm, sub};
use construct_util::*;

fn row(n: i64) -> Vec<[i64; 3]> {
    (0..n).map(|x| [x, 0, 0]).collect()
}

#[test]
fn from_voxels_links_mass_faces() {
    let reg = registry();
    let c = make(&reg, &vox(&row(3), "steel"));
    assert_eq!(c.n(), 3);
    assert_eq!(c.links.len(), 2);
    assert_eq!(c.pos.len(), 24);
    // 結合 1 つにつき 4 組の頂点の距離拘束
    assert_eq!(c.phys.ja.len(), 8);
    // 鋼鉄の密度 7800 × 0.5³ × 3
    assert!((c.total_mass() - 7800.0 * 0.125 * 3.0).abs() < 1e-6);
    // 外の面：3 × 6 − 2 × 2
    assert_eq!(c.phys.face_vox.len(), 14);
    assert_eq!(c.phys.topo.points.len(), 3);
    assert_eq!(c.phys.topo.segs.len(), 2);
    assert_eq!(c.phys.ctype.len(), 24);
    let com = c.center_of_mass();
    assert!(norm(sub(com, [0.75, 0.25, 0.25])) < 1e-9);
    assert_eq!(c.id.len(), 10);
}

#[test]
fn rotor_and_actuator() {
    let reg = registry();
    let v = vec![
        VoxelIn::with_dev([0, 0, 0], "steel", DevIn::new("battery", 2)),
        VoxelIn::with_dev([1, 0, 0], "steel", DevIn::new("actuator", 2)),
        VoxelIn::new([1, 1, 0], "steel"),
        VoxelIn::new([2, 1, 0], "steel"),
    ];
    let mut c = make(&reg, &v);
    assert_eq!(c.rotors.len(), 1, "出力面（+y）の結合は回転ジョイント");
    assert_eq!(c.rotors[0].a, 1);
    assert_eq!(c.rotors[0].b, 2);
    assert!(c.rotors[0].br > 0.0);
    assert_eq!(c.actuator_indices(), vec![1]);
    assert_eq!(c.dev_ids(None), vec![0, 1]);
    assert!(c.has_devices());
    let g = c.art_groups();
    assert_eq!(g[0], g[1]);
    assert_eq!(g[2], g[3]);
    assert_ne!(g[0], g[2]);
    assert_eq!(c.part_of(3), vec![2, 3]);
}

#[test]
fn save_roundtrip() {
    let reg = registry();
    let v = vec![VoxelIn::new([0, 0, 0], "wood"), VoxelIn::with_dev([1, 0, 0], "steel", DevIn::new("battery", 4)), VoxelIn::new([1, 1, 0], "glass")];
    let mut c = make_at(&reg, &v, [10.0, 20.0, 30.0]);
    c.name = "テスト".into();
    c.soft_ok = true;
    c.cavity_air.insert([5, 5, 5], 0.5);
    let data = c.to_save();
    let sp = c.spawn_save();
    let d = Construct::from_save(reg.clone(), &data, &sp).unwrap();
    assert_eq!(d.id, c.id);
    assert_eq!(d.name, "テスト");
    assert_eq!(d.cells, c.cells);
    assert_eq!(d.mats, c.mats);
    assert_eq!(d.links, c.links);
    assert!(d.soft_ok);
    assert_eq!(d.cavity_air.get(&[5, 5, 5]), Some(&0.5));
    assert_eq!(d.devs[1].as_ref().unwrap().def, "battery");
    assert_eq!(d.devs[1].as_ref().unwrap().dir, 4);
    for (a, b) in c.pos.iter().zip(&d.pos) {
        assert!(norm(sub(*a, *b)) < 1e-3, "{:?} {:?}", a, b);
    }
    // JSON の文字にしても同じ
    let s = serde_json::to_string(&data).unwrap();
    let back: alpedia::util::Val = serde_json::from_str(&s).unwrap();
    assert_eq!(back, data);
}

#[test]
fn add_remove_split_absorb() {
    let reg = registry();
    let mut c = make(&reg, &vox(&row(4), "steel"));
    // 足す
    let pos: [[f64; 3]; 8] = std::array::from_fn(|k| {
        let b = alpedia::core::construct::CORNER_BITS[k];
        [(4.0 + b[0]) * 0.5, b[1] * 0.5, b[2] * 0.5]
    });
    let v0 = c.version;
    assert_eq!(c.add_voxel([4, 0, 0], "wood", None, &pos), Some(4));
    assert!(c.version > v0);
    assert_eq!(c.links.len(), 4);
    assert_eq!(c.add_voxel([4, 0, 0], "wood", None, &pos), None);
    // 真ん中を消すと 2 つに分かれる
    let rm = c.remove_voxels(&[2]);
    assert_eq!(rm, vec![[2, 0, 0]]);
    assert_eq!(c.components().len(), 2);
    let parts = c.split();
    assert_eq!(parts.len(), 1);
    assert_eq!(c.n(), 2);
    assert_eq!(parts[0].n(), 2);
    assert!(parts[0].name.ends_with("の破片"));
    // 取り込み直す
    let other = parts.into_iter().next().unwrap();
    let map: HashMap<[i64; 3], [i64; 3]> = other.cells.iter().map(|q| (*q, *q)).collect();
    c.absorb(other, &map, None).unwrap();
    assert_eq!(c.n(), 4);
    assert_eq!(c.components().len(), 2, "結合は足していない");
}

#[test]
fn rebond_clay() {
    let reg = registry();
    assert!(reg.mats["clay"].rebond, "粘土は再結合する素材");
    let v = vec![VoxelIn::new([0, 0, 0], "clay"), VoxelIn::new([1, 0, 0], "clay")];
    let mut c = construct_util::make(&reg, &v);
    c.links.clear();
    c.rebuild();
    assert_eq!(c.components().len(), 2);
    assert!(c.try_rebond());
    assert_eq!(c.extras.len(), 1);
    assert_eq!(c.components().len(), 1);
    assert!(!c.try_rebond(), "もう結合している");
}

#[test]
fn queries() {
    let reg = registry();
    let mut c = make(&reg, &vox(&row(3), "steel"));
    let (ctr, r) = c.bounds();
    assert!(norm(sub(ctr, [0.75, 0.25, 0.25])) < 1e-9);
    assert!((r - norm([1.5, 0.5, 0.5]) * 0.5).abs() < 1e-9);
    let (rm, t) = c.lattice_pose();
    assert!(norm(sub(rm[0], [1.0, 0.0, 0.0])) < 1e-9);
    assert!(norm(t) < 1e-9);
    let f = c.voxel_frames();
    assert!(norm(sub(f[1][2], [0.0, 0.0, 1.0])) < 1e-9);
    assert!(norm(c.angular_velocity()) < 1e-9);
    assert!(!c.anchored());
    assert!(c.rigid_allowed());
    assert!(c.calm_for_rigid());
    c.enter_rigid();
    assert_eq!(c.mode, Mode::Rigid);
    let rt = c.render_transform().unwrap();
    assert_eq!(rt.tag.0, "rb");
    c.leave_rigid();
    assert_eq!(c.mode, Mode::Soft);
    let k = c.contact_cores();
    assert_eq!(k.len(), 24);
}

#[test]
fn lod_boxes_outline_and_color() {
    let reg = registry();
    let mut v = vec![];
    for x in 0..8 {
        for y in 0..6 {
            for z in 0..8 {
                if x == 0 || x == 7 || z == 0 || z == 7 || y == 0 || y == 5 {
                    v.push(VoxelIn::new([x, y, z], if y < 4 { "steel" } else { "wood" }));
                }
            }
        }
    }
    let mut c = make(&reg, &v);
    let (cc, h, col) = c.lod_boxes();
    assert!((cc.len() as f64) < v.len() as f64 / 5.0, "遠景は少しの箱");
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for (a, b) in cc.iter().zip(&h) {
        for k in 0..3 {
            lo[k] = lo[k].min(a[k] - b[k]);
            hi[k] = hi[k].max(a[k] + b[k]);
        }
    }
    assert_eq!(lo, [0.0, 0.0, 0.0]);
    assert_eq!(hi, [8.0, 6.0, 8.0]);
    let wood = alpedia::util::val::as_v3(reg.get("materials", "wood").unwrap().get("color").unwrap()).unwrap();
    assert!(col.iter().any(|k| norm(sub(*k, wood)) < 1e-9), "上の段は木の色");
}

#[test]
fn sleep_and_wake() {
    let reg = registry();
    let mut c = make(&reg, &vox(&row(2), "steel"));
    c.update_sleep(0.6, 0.05, 1.0);
    assert!(!c.asleep);
    c.update_sleep(0.6, 0.05, 1.0);
    assert!(c.asleep);
    assert!(c.render_transform().is_some());
    c.wake(false);
    assert!(!c.asleep);
}
