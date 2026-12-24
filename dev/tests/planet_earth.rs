//! 惑星（core::planet）のテスト：地球型の惑星「アース」を作り、同じ種から毎回同じ池・洞窟・地表ができ、
//! それぞれがほどよい数・形になっているかを調べる。

use alpedia::core::planet::{fib_sphere, seg_dist, smoothstep, tangent_frame, Planet};
use alpedia::util::{Val, ValExt};

fn planet_def(id: &str) -> Val {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("sauce/base/planets/base.json");
    let v: Val = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    v.as_array().unwrap().iter().find(|d| d.s("id", "") == id).unwrap().clone()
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
fn earth_is_deterministic_and_sane() {
    let pl = Planet::make(&planet_def("earth"), [0.0; 3], &Val::Null).unwrap();
    let again = Planet::make(&planet_def("earth"), [0.0; 3], &Val::Null).unwrap();
    assert_eq!(pl.bound, 23744.0);
    assert_eq!(pl.amp, 900.0);
    assert_eq!(pl.lipschitz, 0.45);
    let (e, e2) = (pl.earth().unwrap(), again.earth().unwrap());
    // 同じ種なら同じ物
    assert_eq!(e.ponds.len(), e2.ponds.len());
    assert_eq!(e.cave_a, e2.cave_a);
    assert_eq!(e.cave_ra, e2.cave_ra);
    assert_eq!(e.deco.kind, e2.deco.kind);
    // 数は定義どおり・ほどよく
    assert!((700..1400).contains(&e.ponds.len()), "池 {}", e.ponds.len());
    assert!(e.cave_ra.len() > 10_000, "洞窟の区間 {}", e.cave_ra.len());
    assert_eq!(e.deco.kind.len(), e.deco.ores.len());
    assert!(e.deco.kind.iter().any(|k| *k == 1) && e.deco.kind.iter().any(|k| *k == 2));
    assert!(!e.deco.drips.is_empty() && !e.deco.lakes.is_empty() && !e.deco.caverns.is_empty());
    assert!(e.cave_ra.iter().all(|r| *r > 0.0 && *r < 50.0));
    for p in &e.ponds {
        assert!((p.0[0] * p.0[0] + p.0[1] * p.0[1] + p.0[2] * p.0[2] - 1.0).abs() < 1e-9, "池の向きは長さ 1");
    }
    // 地表：海面のまわり、山の高さの中
    let d = [[0.0, 1.0, 0.0], [0.6, 0.8, 0.0], [0.0, 0.6, -0.8], [0.36, 0.48, 0.8]];
    let sr = pl.surface_radius(&d);
    assert_eq!(sr, again.surface_radius(&d));
    assert!(sr.iter().all(|r| (19000.0..21000.0).contains(r)), "{sr:?}");
    assert!(pl.water_radius(&d).iter().all(|w| (*w - 20000.0).abs() < 1e-9));
    let (r, col) = pl.far_samples(&d);
    for (a, b) in r.iter().zip(&sr) {
        assert!(*a >= b.min(20000.0) - 1e-6, "遠くの見た目は地表か海面");
    }
    assert!(col.iter().all(|c| c.iter().all(|x| (0.0..=1.0).contains(x))));
    // 地表の上は外（正）、深い所は中（負）
    let up = [0.0, 1.0, 0.0];
    let s = pl.sdf(&[[0.0, sr[0] + 10.0, 0.0], [0.0, sr[0] - 200.0, 0.0]]);
    assert!(s[0] > 0.0 && s[1] < 0.0, "{s:?} {up:?}");
    let cd = pl.cave_dist(&[e.cave_a[5]]).0[0];
    assert!(cd < 0.0, "洞窟の芯は洞窟の中 {cd}");
    let sv = pl.to_save();
    assert_eq!(sv["def"], "earth");
    assert_eq!(sv["orbit"], false);
}

/// 海のそばを水面より深く掘ると、少しずつ水が満ちる。水から遠い穴は乾いたまま（L-01。前は test_core.py の
/// test_dug_hole_floods_from_nearby_water）
#[test]
fn dug_hole_floods_from_nearby_water() {
    let mut pl = Planet::make(&planet_def("earth"), [0.0; 3], &Val::Null).unwrap();
    let mut rng = alpedia::util::rng::Rng::new(1);
    let dirs: Vec<[f64; 3]> = (0..8000)
        .map(|_| {
            let v = [rng.normal(0.0, 1.0), rng.normal(0.0, 1.0), rng.normal(0.0, 1.0)];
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
