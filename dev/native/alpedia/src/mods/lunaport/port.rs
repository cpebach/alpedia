//! ルナ・ポートの舞台：月の発着場・受付・畑・岩（景色の箱。前の code/port.py）。
//!
//! 月の座標 (x, z) は発着場が原点で、+Z が「月の北」（ワールドの +Y の方）。発着場の上の面は、月とガイアの重力を合わせた
//! 向きに垂直（ガイアに引かれて船がすべらないように）。ガイア（主な惑星）からの高さ・向きで場所を決めるので、
//! 月とガイア（または主な惑星）があるワールドなら、どのワールドでも同じ形になる。

use crate::core::planet::Planet;
use crate::core::scenery::{cols, unit, BoxOpt, Map, Scenery, DARK, MOON_G, OFF};
use crate::util::nprand::Rng;
use crate::util::v3::{self, M3, V3};

/// 月の発着場：ガイアの真下の点から、月の北へこの角度（ガイアが地平線の上に低く見える）
pub const PAD_TILT: f64 = 70.0;
pub const PAD_HALF: f64 = 6.0;

/// 月の発着場の向き。ガイアの真下の点から、月の北（ワールドの +Y）へ PAD_TILT 度
pub fn luna_pad_dir(terra_center: V3, luna_center: V3) -> V3 {
    let p = v3::add(terra_center, [0.0, 600.0, 150.0]);
    let u0 = unit(v3::sub(p, luna_center));
    let n = unit(v3::madd([0.0, 1.0, 0.0], u0, -u0[1]));
    let a = PAD_TILT.to_radians();
    unit(v3::add(v3::scl(u0, a.cos()), v3::scl(n, a.sin())))
}

/// 月の地図（基準の時刻の中心で向きを決める。公転しても発着場の向きが変わらない）
pub fn luna_map(luna: &Planet, luna_index: usize, terra_center0: V3) -> Map {
    let u = luna_pad_dir(terra_center0, luna.center0);
    Map::new(luna, luna_index, u, [0.0, 1.0, 0.0], vec![])
}

/// 発着場の向き：上の面が、月とガイアの重力を合わせた向きに垂直
pub fn pad_frame(luna: &Planet, terra: &Planet, top: V3, fwd0: V3) -> M3 {
    let g = |pl: &Planet| {
        let d = v3::sub(pl.center, top);
        v3::scl(d, pl.gm / v3::norm(d).powi(3))
    };
    let up = unit(v3::neg(v3::add(g(luna), g(terra))));
    let f = unit(v3::madd(fwd0, up, -v3::dot(fwd0, up)));
    cols([v3::cross(up, f), up, f])
}

fn bx(color: V3) -> BoxOpt {
    BoxOpt { color: Some(color), ..Default::default() }
}

/// ルナ・ポートの景色の箱（月 luna の、ガイア terra の方の地平線が見える所）
pub fn build(luna: &Planet, luna_index: usize, terra: &Planet) -> Result<Scenery, String> {
    let m = luna_map(luna, luna_index, terra.center0);
    let mut s = Scenery::new("lunaport", Some(m.clone()));
    let mut rng = Rng::new(23);
    // 発着場（平らな台。上の面は、下の地面のいちばん高い所より少し上）
    let g: Vec<f64> = (0..7).map(|k| -PAD_HALF + 2.0 * PAD_HALF * k as f64 / 6.0).collect();
    let pts: Vec<V3> = g.iter().flat_map(|&x| g.iter().map(move |&z| (x, z))).map(|(x, z)| m.ground(x, z, 0.0).0).collect();
    let base = v3::madd(m.center(), m.up0, m.radius);
    let hs = m.height(&pts, m.up0, base);
    let g0 = m.height(&[base], m.up0, base)[0];
    let top = hs.iter().copied().fold(f64::NEG_INFINITY, f64::max) - g0 + 0.6;
    let t = v3::madd(base, m.up0, g0 + top);
    let r = pad_frame(luna, terra, t, m.fwd0);
    let up = [r[0][1], r[1][1], r[2][1]];
    let depth = top + 4.0;
    s.raw(v3::madd(t, up, -depth / 2.0), &r, [PAD_HALF, depth / 2.0, PAD_HALF], &bx([0.30, 0.31, 0.34]));
    let yl = BoxOpt { color: Some(OFF), glow: Some([1.0, 0.85, 0.2]), collide: false, ..Default::default() };
    s.raw(v3::madd(t, up, 0.03), &r, [3.0, 0.03, 0.25], &yl);
    s.raw(v3::madd(t, up, 0.03), &r, [0.25, 0.03, 3.0], &yl);
    s.points.insert("pad".into(), t);
    s.points.insert("pad_up".into(), up);
    // 発着場の灯・建物の明かりはライトのブロック（blocks.rs）。管制塔もブロック
    let (tx, tz) = (-15.0, 2.0);
    s.add_box(tx + 3.3, tz + 2.0, 0.6, 1.1, 0.8,
              &BoxOpt { color: Some([0.25, 0.3, 0.4]), glow: Some([0.5, 0.95, 1.0]), tag: Some("desk".into()), ..Default::default() })?; // 受付
    s.point("desk", tx + 4.2, tz + 2.0, 0.0)?;
    s.point("plaza", 6.0, -2.0, 0.0)?;
    // 温室の中が見えるように、ドームの前に光る畑
    for k in 0..4 {
        s.add_box(-1.0 + k as f64 * 3.3, 12.4, 2.6, 0.25, 1.0,
                  &BoxOpt { color: Some([0.2, 0.35, 0.18]), glow: Some([0.35, 0.9, 0.35]), collide: false, ..Default::default() })?;
    }
    // 岩
    for _ in 0..14 {
        let a = rng.uniform(0.0, 2.0 * std::f64::consts::PI);
        let rr = rng.uniform(32.0, 55.0);
        let sz = rng.uniform(1.0, 3.0);
        let yaw = rng.uniform(0.0, 90.0);
        let pitch = rng.uniform(-10.0, 10.0);
        s.add_box(a.cos() * rr, a.sin() * rr, sz, sz * 0.7, sz * 1.2, &BoxOpt { yaw, color: Some(MOON_G), pitch, ..Default::default() })?;
    }
    let _ = DARK;
    s.finish();
    Ok(s)
}
