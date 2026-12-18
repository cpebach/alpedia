//! 惑星（core::planet）のテスト：地球型の惑星「ガイア」を作り、前の作り（Python ＋ alpedia_core の EarthPlanet）と
//! 同じ池・洞窟・地表ができるかを調べる。参照の値は前の作りで次のようにして出した：
//! `make_planet(base.json の gaia, [0, 0, 0], None)`（ワールドの既定の設定。override なし）。

use alpedia::core::planet::{fib_sphere, np_normal, seg_dist, smoothstep, tangent_frame, Planet};
use alpedia::util::nprand::Rng;
use alpedia::util::{Val, ValExt};

fn planet_def(id: &str) -> Val {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../sauce/base/planets/base.json");
    let v: Val = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    v.as_array().unwrap().iter().find(|d| d.s("id", "") == id).unwrap().clone()
}

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol * (1.0 + b.abs())
}

#[test]
fn numpy_normal_matches() {
    // np.random.default_rng(777).normal(0, 0.35, 6)
    let want = [-0.2966304300976585, 0.023989886481001185, -0.4378240907013205, -0.5542728419963505, 0.22136015454411168, -0.16438638615977155];
    let mut r = Rng::new(777);
    for w in want {
        assert_eq!(np_normal(&mut r, 0.0, 0.35), w);
    }
}

#[test]
fn small_helpers() {
    assert_eq!(smoothstep(0.0, 1.0, 0.5), 0.5);
    assert_eq!(smoothstep(0.0, 1.0, -1.0), 0.0);
    let (t1, t2) = tangent_frame([0.0, 1.0, 0.0]);
    assert!((t1[0] * t2[0] + t1[1] * t2[1] + t1[2] * t2[2]).abs() < 1e-12);
    let f = fib_sphere(100, 3.0);
    assert!(f.iter().all(|d| ((d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() - 1.0).abs() < 1e-12));
    let (d, ..) = seg_dist([0.0, 2.0, 0.0], [-1.0, 0.0, 0.0], [1.0, 0.0, 0.0], 0.5, 0.5);
    assert!((d - 1.5).abs() < 1e-12);
}

#[test]
fn gaia_same_as_before() {
    let pl = Planet::make(&planet_def("gaia"), [0.0; 3], &Val::Null).unwrap();
    assert_eq!(pl.bound, 22364.0);
    assert_eq!(pl.amp, 900.0);
    assert_eq!(pl.lipschitz, 0.45);
    let e = pl.earth().unwrap();
    assert_eq!(e.ponds.len(), 1201);
    assert_eq!(e.cave_ra.len(), 28640);
    assert_eq!(e.deco.kind.len(), 901);
    assert_eq!(e.deco.kind.iter().filter(|k| **k == 1).count(), 213);
    assert_eq!(e.deco.kind.iter().filter(|k| **k == 2).count(), 52);
    assert_eq!((e.deco.drips.len(), e.deco.lakes.len(), e.deco.ores.len(), e.deco.caverns.len()), (25261, 173, 901, 52));
    assert_eq!((e.ck.len(), e.ccap.len()), (107896, 495267));
    // 池
    let p0 = e.ponds[0];
    assert!(close(p0.0[0], -0.0009999991800010086, 1e-12) && close(p0.0[1], 0.9999991800010085, 1e-12));
    assert!(close(p0.3, 0.9552108614207814, 1e-9));
    let p1 = e.ponds[1];
    assert!(close(p1.0[0], -0.21767690875297457, 1e-12) && close(p1.0[1], 0.39699999999999996, 1e-12) && close(p1.0[2], -0.8916320784918795, 1e-12));
    assert!(close(p1.1, 11.026915547188132, 1e-12) && close(p1.2, 1.364330508169458, 1e-12) && close(p1.3, 9.957121027447121, 1e-9));
    let pl_ = e.ponds[1200];
    assert!(close(pl_.0[0], 0.7513332923410888, 1e-12) && close(pl_.1, 9.974486996313379, 1e-12));
    // 洞窟
    let a1 = e.cave_a[1];
    assert!(close(a1[0], 12902.270989358101, 1e-9) && close(a1[1], 15132.176194748114, 1e-9) && close(a1[2], 2219.9784454772343, 1e-9));
    assert!(close(e.cave_ra[1], 2.5591999054001278, 1e-12));
    let bl = *e.cave_b.last().unwrap();
    assert!(close(bl[0], -12532.93957225957, 1e-9) && close(bl[1], 11139.716610259797, 1e-9) && close(bl[2], 10885.64368086396, 1e-9));
    assert!(close(*e.cave_rb.last().unwrap(), 6.2641565764193485, 1e-9));
    // 地表
    let d = [[0.0, 1.0, 0.0], [0.6, 0.8, 0.0], [0.0, 0.6, -0.8], [0.36, 0.48, 0.8]];
    let sr = pl.surface_radius(&d);
    for (a, b) in sr.iter().zip([20001.310482018696, 20080.450053230303, 19886.41984470258, 19968.88572133564]) {
        assert!(close(*a, b, 1e-9), "{a} {b}");
    }
    assert!(pl.water_radius(&d).iter().all(|w| close(*w, 20000.0, 1e-12)));
    assert_eq!(pl.resource_at([0.0, 20010.0, 0.0]), "ore");
    let (r, col) = pl.far_samples(&d);
    for (a, b) in r.iter().zip([20001.310482018696, 20080.450053230303, 20000.0, 20000.0]) {
        assert!(close(*a, b, 1e-9), "{a} {b}");
    }
    for (a, b) in col[0].iter().zip([0.4270515839097542, 0.5497623070120087, 0.3119500682262933]) {
        assert!(close(*a, b, 1e-9), "{a} {b}");
    }
    assert_eq!(col[1], [0.93, 0.94, 0.96]);
    assert_eq!(col[2], [0.16, 0.33, 0.55]);
    let s = pl.sdf(&[[0.0, 20010.0, 0.0], [100.0, 19990.0, 50.0]]);
    assert!(close(s[0], 8.689517981303652, 1e-6) && close(s[1], -30.83578538394795, 1e-6), "{s:?}");
    let cd = pl.cave_dist(&[e.cave_a[5]]).0[0];
    assert!(close(cd, -1.958047873792225, 1e-9), "{cd}");
    let sv = pl.to_save();
    assert_eq!(sv["def"], "gaia");
    assert_eq!(sv["orbit"], false);
}

/// 海のそばを水面より深く掘ると、少しずつ水が満ちる。水から遠い穴は乾いたまま（L-01。前は test_core.py の
/// test_dug_hole_floods_from_nearby_water）
#[test]
fn dug_hole_floods_from_nearby_water() {
    let mut pl = Planet::make(&planet_def("gaia"), [0.0; 3], &Val::Null).unwrap();
    let mut rng = alpedia::util::nprand::Rng::new(1);
    let dirs: Vec<[f64; 3]> = (0..8000)
        .map(|_| {
            let v = [np_normal(&mut rng, 0.0, 1.0), np_normal(&mut rng, 0.0, 1.0), np_normal(&mut rng, 0.0, 1.0)];
            let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
            [v[0] / l, v[1] / l, v[2] / l]
        })
        .collect();
    let s = pl.sample(&dirs);
    pl.update_water(1.0 / 60.0);
    let mut shore = None;
    'outer: for i in 0..dirs.len() {
        if !(s[i][1] > s[i][0] && (s[i][1] - pl.radius).abs() < 0.05) {
            continue;
        }
        let t = alpedia::util::v3::unit(alpedia::util::v3::cross(dirs[i], [0.0, 1.0, 0.0]));
        for k in 1..40 {
            let d = alpedia::util::v3::unit(alpedia::util::v3::madd(dirs[i], t, k as f64 * 0.1 / pl.radius));
            let sd = pl.sample(&[d])[0];
            if sd[0] > sd[1] + 0.05 {
                shore = Some((d, sd));
                break 'outer;
            }
        }
    }
    let (d, sd) = shore.expect("海の岸が見つからない");
    for k in 0..3 {
        let p = alpedia::util::v3::scl(d, sd[0] - 0.6 * (k + 1) as f64);
        pl.dig(p, 1.2);
    }
    let q = alpedia::util::v3::scl(d, sd[1] - 0.3);
    for _ in 0..12 {
        pl.update_water(1.0 / 60.0);
    }
    assert!(pl.water_depth(&[q])[0] < 0.0, "掘ってすぐに満ちた（少しずつ満ちるはず）");
    for _ in 0..300 {
        pl.update_water(1.0 / 60.0);
    }
    assert!((pl.water_depth(&[q])[0] - 0.3).abs() < 0.05, "{}", pl.water_depth(&[q])[0]);
    // 一番高い所は乾いたまま
    let i = (0..dirs.len()).max_by(|&a, &b| (s[a][0] - s[a][1]).partial_cmp(&(s[b][0] - s[b][1])).unwrap()).unwrap();
    pl.dig(alpedia::util::v3::scl(dirs[i], s[i][0] - 0.5), 1.2);
    for _ in 0..60 {
        pl.update_water(1.0 / 60.0);
    }
    assert!(pl.water_depth(&[alpedia::util::v3::scl(dirs[i], s[i][0] - 1.0)])[0] < 0.0);
}
