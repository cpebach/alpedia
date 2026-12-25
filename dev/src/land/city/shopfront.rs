//! X-63：店の建物を、その町の家と同じ作り（同じ素材・屋根・窓・土台）で建てる。中身（カウンター・棚・商人）は citylife。

use crate::core::buildkit::{anchored, Kit, Side, Vox};
use crate::core::planet::Planet;
use crate::util::rng::Rng;
use crate::util::v3::{self, M3, V3};

use super::cities::{fmax, fmin};
use super::citylife;
use super::settlements::roof;
use super::types::*;
use super::util::*;

/// 屋根の形
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Roof {
    /// 切妻（村の家）
    Gable(&'static str),
    /// 平ら（崖の白い町・倉庫）
    Flat(&'static str),
    /// 平らな瓦に、ひとまわり小さい段（谷の町・地下の町）
    Tier(&'static str),
}

/// 町の家の見た目
#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub wall: &'static str,
    pub floor: &'static str,
    /// 扉の上の横木
    pub lintel: &'static str,
    pub roof: Roof,
}

/// 天井の高さ（床から m）
pub const CEIL: f64 = 3.0;

/// 店の殻（セル 1 m。床の板はセル y = 0、扉は +z の真ん中）。w, d：半分の大きさ
pub fn shell(look: &Look, w: i64, d: i64) -> Kit {
    let mut k = Kit::new();
    let (wf, df) = (w as f64, d as f64);
    k.shell(-wf, 0.0, -df, wf, 4.0, df, look.wall, Side::Mat(look.floor.into()), Side::Wall);
    k.fill(-1.0, 3.0, df, 1.0, 3.0, df, look.lintel);
    k.door(0.0, 1.0, df, 0.0, 2.0, df);
    for x in [-w + 1, w - 1] {
        k.paint("glass", x as f64, 2.0, df, x as f64, 2.0, df, None);
        k.paint("glass", x as f64, 2.0, -df, x as f64, 2.0, -df, None);
    }
    match look.roof {
        Roof::Gable(m) => roof(&mut k, -w - 1, w + 1, 5, -d, d, m),
        Roof::Flat(m) => {
            k.fill(-wf, 4.0, -df, wf, 4.0, df, m);
        }
        Roof::Tier(m) => {
            k.fill(-wf, 4.0, -df, wf, 4.0, df, m);
            k.fill(-wf + 1.0, 5.0, -df + 1.0, wf - 1.0, 5.0, df - 1.0, m);
        }
    }
    k
}

/// 床が base（街ローカル）、向き fr（行が軸）の構築物としてボクセルを置く。セル (0, 0, 0) の上の面の真ん中が base
pub fn put(city: &mut City, vox: Vec<Vox>, base: V3, fr: M3, b: i64, radius: f64, name: &str) {
    let org = sub(madd(madd(base, fr[0], -0.5), fr[2], -0.5), fr[1]);
    city.blocks.push(BlockEntry {
        bld: b,
        kind: BlockKind::Voxels { voxels: std::rc::Rc::new(anchored(&vox, 3)), rot: v3::transpose(&fr), size: 1.0, name: name.into() },
        origin: Some(org),
        radius,
    });
}

/// 扉の前の階段：床 floor（惑星の中心から m）から、外（fr の +z）の地面まで 0.4 m ずつ下りる。front：真ん中から扉の外の面まで
pub fn front_steps(city: &mut City, pl: &Planet, base: V3, fr: M3, front: f64, half_w: f64, b: i64) {
    const STEP: f64 = 0.5; // 奥行きと、ブロックの大きさ
    const RISE: f64 = 0.4;
    const N: usize = 16;
    let at = |k: usize| madd(base, fr[2], front + (k as f64 + 0.5) * STEP);
    let dirs: Vec<V3> = (0..N).map(|k| unit(sub(add(city.x, at(k)), pl.center))).collect();
    let (g, w) = ground(pl, &dirs);
    for k in 0..N {
        let p = at(k);
        let gy = g[k].max(w[k]) - dot(sub(add(city.x, p), pl.center), dirs[k]); // 床から見た地面の高さ
        let top = -((k + 1) as f64) * RISE;
        if top <= gy + 0.05 {
            break;
        }
        let n = ((top - gy) / STEP).ceil() + 1.0;
        city.add(madd(p, fr[1], top - n * STEP / 2.0), fr, [half_w, n * STEP / 2.0, STEP / 2.0], [0.5, 0.5, 0.52], None, true, b, "stair");
    }
}

/// 地面の上に店を 1 軒。p：場所（世界。高さは見ない）、front：扉の向き、w, d：半分の大きさ（セル）、low：床の下限（中心から m）
#[allow(clippy::too_many_arguments)]
pub fn stand(city: &mut City, pl: &Planet, rng: &mut Rng, p: V3, front: V3, look: &Look, (w, d): (i64, i64), low: f64, b: i64, role: &str) {
    let up = unit(sub(p, pl.center));
    let fr = frame(up, Some(front));
    let (hw, hd) = (w as f64 + 0.5, d as f64 + 0.5);
    let mut dirs = vec![];
    for a in [-1.0, 0.0, 1.0] {
        for c in [-1.0, 0.0, 1.0] {
            dirs.push(unit(sub(madd(madd(p, fr[0], a * hw), fr[2], c * hd), pl.center)));
        }
    }
    let (g, _) = ground(pl, &dirs);
    let floor = (fmax(&g) + 0.1).max(low);
    let base = sub(madd(pl.center, up, floor), city.x);
    let mut k = shell(look, w, d);
    // 土台：坂の低い所まで
    let depth = (floor - fmin(&g)).ceil().max(1.0);
    k.fill(-(w as f64), -depth, -(d as f64), w as f64, -1.0, d as f64, "concrete");
    put(city, k.voxels(), base, fr, b, hw.max(hd) * 1.5 + 6.0, "店");
    citylife::signboard(city, base, fr, 1.4, hd, 2.6, b, role);
    citylife::furnish_shop(city, rng, base, fr, 2.0 * w as f64 - 0.5, 2.0 * d as f64 - 0.5, b, role, CEIL);
    front_steps(city, pl, base, fr, hd, 1.0, -1);
}
