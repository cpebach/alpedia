//! 構築物の物理を 1 サブステップ・1 ティック進めるテスト。
//! 半径 200 のなめらかな球の惑星の上（+y）に置く。反復の回数は config の既定（physics.iterations = 2）。

mod construct_util;

use alpedia::core::construct::tick::BoxGroups;
use alpedia::core::construct::{Construct, DevIn, Mode, VoxelIn};
use alpedia::phys::{self, PlanetCtx, PlanetShape};
use construct_util::*;

const H: f64 = 1.0 / 180.0;
const R: f64 = 200.0;

/// いちばん低い所が地面から extra の高さになるように置き、少し揺らして下向きに速さを付ける
fn place(reg: &std::sync::Arc<alpedia::core::registry::Registry>, v: &[VoxelIn], extra: f64, pl: &PlanetShape) -> Construct {
    let mut c = make_at(reg, v, [0.0, R, 0.0]);
    let k: Vec<[f64; 3]> = c.contact_cores().into_iter().filter(|p| !p[0].is_nan()).collect();
    let low = pl.sdf(&k).into_iter().fold(f64::INFINITY, f64::min) - c.size * 0.5;
    let dy = extra - low;
    let mut s = 7u64;
    for p in c.pos.iter_mut() {
        p[1] += dy;
        for a in p.iter_mut() {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            *a += ((s >> 33) as f64 / (1u64 << 31) as f64 - 0.5) * 0.02;
        }
    }
    for v in c.vel.iter_mut() {
        *v = [0.0, -2.0, 0.0];
    }
    c
}

fn touch(c: &Construct, pl: &PlanetShape) -> f64 {
    let k: Vec<[f64; 3]> = c.contact_cores().into_iter().filter(|p| !p[0].is_nan()).collect();
    pl.sdf(&k).into_iter().fold(f64::INFINITY, f64::min) - c.size * 0.5
}

fn run(c: &mut Construct, planets: &[PlanetCtx], pl: &PlanetShape, n: usize) -> Vec<bool> {
    let x0 = c.pos.clone();
    let mut br = vec![];
    for _ in 0..n {
        c.substep_begin(H, 2, planets, 1.0).unwrap();
        br.push(c.substep_end(H).unwrap());
    }
    assert!(c.phys.nb.is_some(), "物理コアの Body で計算した");
    assert!(c.pos.iter().chain(&c.vel).all(|p| p.iter().all(|x| x.is_finite())));
    let moved = c.pos.iter().zip(&x0).map(|(a, b)| (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f64::max)).fold(0.0, f64::max);
    assert!(moved > 1e-6, "動いた");
    let vmax = c.vel.iter().flat_map(|v| v.iter().map(|x| x.abs())).fold(0.0, f64::max);
    assert!(vmax < 200.0, "吹き飛んでいない");
    assert!(touch(c, pl) > -0.2, "地面に深くめり込んでいない");
    br
}

fn slab() -> Vec<VoxelIn> {
    (0..4).flat_map(|x| (0..3).map(move |z| VoxelIn::new([x, 0, z], "steel"))).collect()
}

#[test]
fn soft_on_ground() {
    let reg = registry();
    let (pl, planets) = sphere(R);
    let mut c = place(&reg, &slab(), 0.02, &pl);
    run(&mut c, &planets, &pl, 12);
    assert!(touch(&c, &pl) < 0.01, "地面に乗る");
}

#[test]
fn soft_falls_and_rests() {
    let reg = registry();
    let (pl, planets) = sphere(R);
    let mut c = place(&reg, &slab(), 0.5, &pl);
    run(&mut c, &planets, &pl, 180);
    let t = touch(&c, &pl);
    assert!(t < 0.05 && t > -0.1, "落ちて地面に乗る：{}", t);
}

#[test]
fn rigid_and_full() {
    let reg = registry();
    let (pl, planets) = sphere(R);
    for full in [false, true] {
        let mut c = place(&reg, &slab(), 0.3, &pl);
        c.enter_rigid();
        c.phys.full_rigid = full;
        assert_eq!(c.mode, Mode::Rigid);
        run(&mut c, &planets, &pl, 24);
        assert!(c.phys.rb.is_some());
    }
}

#[test]
fn soft_rotor_and_art() {
    let reg = registry();
    let (pl, planets) = sphere(R);
    let v = vec![
        VoxelIn::with_dev([0, 0, 0], "steel", DevIn::new("battery", 2)),
        VoxelIn::with_dev([1, 0, 0], "steel", DevIn::new("actuator", 2)),
        VoxelIn::new([1, 1, 0], "steel"),
        VoxelIn::new([2, 1, 0], "steel"),
    ];
    let mut c = place(&reg, &v, 0.3, &pl);
    c.devs[1].as_mut().unwrap().state.insert("angle".into(), serde_json::json!(35.0));
    assert_eq!(c.rotors.len(), 1);
    run(&mut c, &planets, &pl, 12);
    // 関節つき剛体
    let mut c = place(&reg, &v, 0.3, &pl);
    c.devs[1].as_mut().unwrap().state.insert("angle_target".into(), serde_json::json!(35.0));
    c.enter_art();
    assert_eq!(c.mode, Mode::Art);
    assert_eq!(c.phys.art.as_ref().unwrap().g, 2);
    assert!(c.phys.art.as_ref().unwrap().topo.is_some());
    run(&mut c, &planets, &pl, 12);
}

#[test]
fn soft_breaks() {
    let reg = registry();
    let (pl, planets) = sphere(R);
    let mut c = place(&reg, &vox(&[[0, 0, 0], [1, 0, 0]], "wood"), 2.0, &pl);
    for p in &mut c.pos[8..16] {
        p[0] += 2.0; // 2 つめのボクセルを引きはがす
    }
    let br = run(&mut c, &planets, &pl, 2);
    assert!(c.links.is_empty());
    assert!(br.iter().any(|x| *x));
}

#[test]
fn tick_job_step_tick() {
    let reg = registry();
    let (pl, planets) = sphere(R);
    let mut a = place(&reg, &slab(), 0.3, &pl);
    let mut b = place(&reg, &vox(&[[0, 0, 0], [1, 0, 0], [2, 0, 0]], "steel"), 0.3, &pl);
    for p in b.pos.iter_mut() {
        p[0] += 5.0;
    }
    b.enter_rigid();
    let ya = a.center_of_mass()[1];
    let yb = b.center_of_mass()[1];
    let mut groups = BoxGroups::default();
    {
        let ja = a.tick_job(&mut groups, &planets).expect("ブロックごと");
        let jb = b.tick_job(&mut groups, &planets).expect("剛体");
        let gi = groups.inputs();
        let out = phys::step_tick(vec![ja, jb], vec![], &gi, &planets, 1.0, H, 3, 2, 2.0, 1.0).unwrap();
        assert_eq!(out.done, 3);
        assert!(out.broken.iter().all(|x| x.1.is_empty() && x.2.is_empty()));
    }
    a.tick_done();
    b.tick_done();
    assert!(a.center_of_mass()[1] < ya, "落ちた");
    assert!(b.center_of_mass()[1] < yb, "落ちた");
    assert!(a.pos.iter().all(|p| p.iter().all(|x| x.is_finite())));
}

#[test]
fn update_mode_goes_rigid_when_calm() {
    use alpedia::core::construct::modes::ModeEnv;
    let reg = registry();
    let mut c = make_at(&reg, &slab(), [0.0, R + 5.0, 0.0]);
    let far = |_: [f64; 3]| 1e9;
    let alt = |_: [f64; 3]| Some(1e9);
    let env = ModeEnv { full_rigid: false, rigid_enabled: true, rails_enabled: false, rails_distance: 400.0, player_distance: &far, altitude: &alt };
    c.phys.want_soft = false;
    for _ in 0..30 {
        c.update_mode(1.0 / 60.0, &env);
    }
    assert_eq!(c.mode, Mode::Rigid);
    // レール：遠く・高い所
    let env2 = ModeEnv { rails_enabled: true, ..env };
    c.update_mode(1.0 / 60.0, &env2);
    assert_eq!(c.mode, Mode::Rails);
    let (_, planets) = sphere(R);
    let y0 = c.center_of_mass()[1];
    c.rails_step(0.1, &planets, 1.0, 4);
    assert!(c.center_of_mass()[1] < y0, "重力で落ちる");
}

/// 動いているヒンジのある物のブロックを消しても、次のティックで古い番号を読まない（X-92。走る電車のブロックを消すと落ちた）
#[test]
fn removing_a_block_while_jointed_does_not_panic() {
    let reg = registry();
    let (_, planets) = sphere(1000.0);
    // ヒンジを並びの最後に置く（前のブロックを消すと、覚えている番号が範囲の外になる）
    let mut v = vox(&[[0, 0, 0], [0, 0, 1], [0, 0, 3]], "steel");
    v.push(VoxelIn { cell: [0, 0, 2], mat: "steel".into(), dev: dev("hinge", 4) });
    let mut c = make(&reg, &v);
    assert_eq!(c.rotors.len(), 1, "ヒンジがつながっている");
    c.enter_art();
    let mut g = alpedia::core::construct::tick::BoxGroups::default();
    assert!(c.tick_job(&mut g, &planets).is_some());
    c.remove_voxels(&[0]);
    assert!(c.tick_job(&mut g, &planets).is_some());
    assert_eq!(c.phys.art.as_ref().unwrap().devs, vec![2], "番号を付け直す");
}
