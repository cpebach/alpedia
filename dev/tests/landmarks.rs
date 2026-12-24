//! 地形の名所（core::landmarks・phys::features）のテスト：種ごとに、気候と地形に合う所へ置かれ、
//! 川が名所で切れず、段々の湖やテプイの滝の水が必ず上から続いているか。

use alpedia::core::planet::Planet;
use alpedia::core::registry::Registry;
use alpedia::phys::features::{Feature, Kind, Stream};
use alpedia::util::v3::{self, V3};
use serde_json::json;

fn earth(seed: i64, marks: bool) -> Planet {
    let reg = Registry::load(&[]);
    let mut o = json!({"seed": seed});
    if !marks {
        o["landmarks"] = json!([]);
    }
    Planet::make(reg.get("planets", "earth").unwrap(), [0.0; 3], &o).unwrap()
}

fn dist(a: V3, b: V3, r: f64) -> f64 {
    v3::dot(a, b).clamp(-1.0, 1.0).acos() * r
}

/// 名所の中心から (x, z) m の向き
fn at(f: &Feature, x: f64, z: f64, r: f64) -> V3 {
    v3::unit(v3::madd(v3::madd(f.dir, f.e1, x / r), f.e2, z / r))
}

/// 流れの線の、点 i での向き（下流へ）と右
fn axes(s: &Stream, i: usize) -> (V3, V3) {
    let (a, b) = (s.pts[i.saturating_sub(1)].d, s.pts[(i + 1).min(s.pts.len() - 1)].d);
    let t = v3::unit(v3::sub(b, a));
    (t, v3::unit(v3::cross(s.pts[i].d, t)))
}

fn check(seed: i64) -> Vec<(Kind, V3)> {
    let pl = earth(seed, true);
    let bare = earth(seed, false);
    let (sh, sb) = (pl.shape(), bare.shape());
    let r = pl.radius;
    let fs = pl.landmarks();
    println!("[{seed}] 名所 {}", fs.len());
    assert!(fs.len() >= 9, "[{seed}] 名所が少ない：{}", fs.len());
    for (i, f) in fs.iter().enumerate() {
        assert!(dist(f.dir, [0.0, 1.0, 0.0], r) > f.radius + 1700.0, "[{seed}] {} が出現地点に近い", f.name);
        for g in &fs[..i] {
            assert!(dist(f.dir, g.dir, r) > f.radius + g.radius, "[{seed}] {} と {} が重なる", f.name, g.name);
        }
    }
    // 気候と地形（名所の無い地形で調べる）
    let ring = |f: &Feature| -> Vec<V3> {
        std::iter::once(f.dir).chain((0..16).map(|k| {
            let a = k as f64 * std::f64::consts::TAU / 16.0;
            at(f, a.cos() * f.radius * 0.6, a.sin() * f.radius * 0.6, r)
        })).collect()
    };
    for f in fs {
        let h: Vec<f64> = sb.tile_values(&ring(f)).iter().map(|v| v[0] - r).collect();
        let mean = h.iter().sum::<f64>() / h.len() as f64;
        let [t, m] = sb.climate(&[f.dir], &[h[0]]).unwrap()[0];
        println!("[{seed}] {:15} 標高 {mean:5.0} 気温 {t:.2} 湿り気 {m:.2}", f.kind.name());
        match f.kind {
            Kind::StarDunes | Kind::Monolith | Kind::Canyon => assert!(t > 0.5 && m < 0.6, "[{seed}] {} は暑く乾いた土地", f.name),
            Kind::Tepui | Kind::KarstSea => assert!(t > 0.5 && m > 0.4, "[{seed}] {} は暖かく湿った土地", f.name),
            Kind::HighMountains => assert!(mean > 250.0, "[{seed}] {} は山地（{mean}）", f.name),
            Kind::CascadeLakes => assert!(mean > 60.0, "[{seed}] {} は山の中（{mean}）", f.name),
            _ => {}
        }
        if f.kind == Kind::KarstSea {
            assert!(h.iter().filter(|x| **x < 0.0).count() * 2 > h.len(), "[{seed}] {} は海の中", f.name);
        }
    }
    // もとの川は、名所の中でも切れない
    let (mut all, mut cut) = (0, 0);
    for f in fs.iter().filter(|f| f.kind != Kind::KarstSea && f.kind != Kind::CascadeLakes) {
        let n = 260i64;
        let ds: Vec<V3> = (0..n * n).map(|k| at(f, ((k % n) as f64 / n as f64 * 2.0 - 1.0) * f.radius, ((k / n) as f64 / n as f64 * 2.0 - 1.0) * f.radius, r)).collect();
        for ((a, b), d) in sb.tile_values(&ds).iter().zip(sh.tile_values(&ds)).zip(&ds) {
            // 川の真ん中（水が 0.9 m より深い）だけを見る
            if a[1] > a[0] + 0.9 && a[1] > r + 3.0 && dist(*d, f.dir, r) < f.radius {
                all += 1;
                if b[1] < b[0] {
                    cut += 1;
                }
            }
        }
    }
    println!("[{seed}] 名所の中の川の点 {all}・水の無くなった点 {cut}");
    assert!(cut * 50 <= all, "[{seed}] 川が名所で切れる（{cut}/{all}）");
    for f in fs {
        for s in &f.streams {
            stream_ok(seed, f, s, &pl);
        }
        if f.kind == Kind::CascadeLakes {
            let s = &f.streams[0];
            // 湖の上には、もっと高い所から来る川がある
            let (t, _) = axes(s, 1);
            let up: Vec<V3> = (1..=30).map(|k| v3::unit(v3::madd(s.pts[0].d, t, -(k as f64) * 2.0 / r))).collect();
            let (_, side) = axes(s, 0);
            let wet = up.iter().filter(|q| (-12..=12).any(|j| {
                let v = sh.tile_values(&[v3::unit(v3::madd(**q, side, j as f64 * 3.0 / r))])[0];
                v[1] > v[0] && v[1] - r > s.pts[0].level - 0.5
            })).count();
            assert!(wet >= 28, "[{seed}] 段々の湖の上に川が続く（{wet}/30）");
            assert!(s.pts[0].level - s.pts.last().unwrap().level > 20.0, "[{seed}] 段々の湖の落差");
        }
    }
    let tepui = fs.iter().filter(|f| f.kind == Kind::Tepui).all(|f| !f.streams.is_empty());
    assert!(tepui, "[{seed}] テプイに滝がある");
    assert!(!pl.shape().waterfalls().is_empty());
    fs.iter().map(|f| (f.kind, f.dir)).collect()
}

/// 流れ：下るだけで、途切れず、水が岸からあふれない
fn stream_ok(seed: i64, f: &Feature, s: &Stream, pl: &Planet) {
    let (sh, r) = (pl.shape(), pl.radius);
    for w in s.pts.windows(2) {
        assert!(w[1].level <= w[0].level + 1e-9, "[{seed}] {} の水が上る", f.name);
        assert!(dist(w[0].d, w[1].d, r) < 120.0, "[{seed}] {} の流れが飛ぶ（{:.0} m）", f.name, dist(w[0].d, w[1].d, r));
    }
    let mut spill = 0;
    for i in 1..s.pts.len() - 1 {
        let v = sh.tile_values(&[s.pts[i].d])[0];
        assert!(v[1] > v[0], "[{seed}] {} の流れの {i} 番目に水が無い", f.name);
        let (_, side) = axes(s, i);
        for sg in [-1.0, 1.0] {
            // 横へ出ていって、最初に乾いた所の地面が水面より低くない
            let mut last = v[1];
            for k in 1..60 {
                let q = sh.tile_values(&[v3::unit(v3::madd(s.pts[i].d, side, sg * k as f64 / r))])[0];
                if q[1] < q[0] {
                    if q[0] < last - 1.0 {
                        spill += 1;
                        println!("  spill i={i} sg={sg} k={k} 水 {last:.1} 地面 {:.1} 水面の列 {:?}", q[0], s.pts[i - 1..(i + 3).min(s.pts.len())].iter().map(|p| (p.level + r).round() as i64).collect::<Vec<_>>());
                    }
                    break;
                }
                last = q[1];
            }
        }
    }
    assert!(spill * 12 <= s.pts.len(), "[{seed}] {} の水が岸からはみ出す（{spill}/{}）", f.name, s.pts.len());
}

#[test]
fn landmarks_fit_the_land() {
    let a = check(3);
    let b = check(12345);
    // 種が違えば場所も違う。同じ種なら同じ
    let same = a.iter().filter(|x| b.iter().any(|y| y.0 == x.0 && dist(x.1, y.1, 20000.0) < 500.0)).count();
    assert!(same <= 1, "種を変えても名所の場所が同じ（{same}）");
    let again: Vec<V3> = earth(3, true).landmarks().iter().map(|f| f.dir).collect();
    assert_eq!(again, a.iter().map(|x| x.1).collect::<Vec<_>>());
}

#[test]
fn landmarks_fit_other_seeds() {
    for s in [7, 99, 2024, 555] {
        check(s);
    }
}
