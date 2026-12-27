//! ワールド：近くの構築物・光線・ボクセルとの接触・外側の球・遠い物。担当：ワールド。

use std::collections::HashSet;

use super::{Bounds, World};
use crate::core::hooks::{Hit, Push};
use crate::util::v3::{self, V3};
use crate::util::ValExt;

/// 球と構築物の接触：(構築物の id, ボクセルの番号, 押し出し, 法線)
pub type VoxelContact = (String, usize, V3, V3);

impl World {
    /// すべての構築物の外側の球（このティックの間は使い回す）
    pub fn bounds(&mut self) -> &Bounds {
        let n = self.constructs.len();
        if self.cache.bnd.as_ref().map_or(true, |b| b.n != n) {
            let mut b = Bounds { n, ..Default::default() };
            for (id, c) in self.constructs.iter_mut() {
                if c.n() == 0 {
                    continue;
                }
                let (ctr, r) = c.bounds();
                b.at.insert(id.clone(), b.ids.len());
                b.ids.push(id.clone());
                b.c.push(ctr);
                b.r0.push(r);
                b.rr.push(r + c.size);
            }
            self.cache.bnd = Some(b);
        }
        self.cache.bnd.as_ref().unwrap()
    }

    /// 物理のあと：動いた物の外側の球だけ直す（全部を作り直さない）。形が変わった・ちぎれた物があれば作り直す
    pub fn patch_bounds(&mut self, moved: &[String], broken: bool) {
        let n = self.constructs.len();
        let Some(b) = self.cache.bnd.as_mut() else { return };
        if broken || b.n != n {
            self.cache.bnd = None;
            return;
        }
        for id in moved {
            let (Some(&k), Some(c)) = (b.at.get(id), self.constructs.get_mut(id)) else {
                self.cache.bnd = None;
                return;
            };
            if c.n() == 0 {
                self.cache.bnd = None;
                return;
            }
            let (ctr, r) = c.bounds();
            b.c[k] = ctr;
            b.r0[k] = r;
            b.rr[k] = r + c.size;
        }
    }

    /// 点 p から r 以内に外側の球がかかる構築物
    pub fn constructs_near(&mut self, p: V3, r: f64) -> Vec<String> {
        let b = self.bounds();
        (0..b.ids.len()).filter(|&k| v3::dist(b.c[k], p) < b.rr[k] + r).map(|k| b.ids[k].clone()).collect()
    }

    /// 線分 o → o + d × length の近くに外側の球がかかる構築物
    pub fn constructs_on_ray(&mut self, o: V3, d: V3, length: f64) -> Vec<String> {
        let b = self.bounds();
        (0..b.ids.len()).filter(|&k| {
            let rel = v3::sub(b.c[k], o);
            let t = v3::dot(rel, d).clamp(0.0, length);
            v3::norm(v3::sub(rel, v3::scl(d, t))) < b.rr[k]
        }).map(|k| b.ids[k].clone()).collect()
    }

    /// 球（プレイヤーなど）と構築物の形（球・カプセル・斜面）の接触
    pub fn voxel_contacts(&mut self, center: V3, radius: f64) -> Vec<VoxelContact> {
        let mut out = vec![];
        let mut ctr = center;
        for id in self.constructs_near(center, radius + 1.0) {
            let Some(c) = self.constructs.get_mut(&id) else { continue };
            if c.n() == 0 {
                continue;
            }
            for _ in 0..2 {
                let Some((dist, q, vi)) = crate::core::shape::closest_on_shape(c, ctr, radius) else { break };
                if dist >= radius {
                    break;
                }
                let v = v3::sub(ctr, q);
                let l = v3::norm(v);
                let n = if l > 1e-9 {
                    v3::scl(v, 1.0 / l)
                } else {
                    let vc = c.voxel_center(vi);
                    let d = v3::sub(ctr, vc);
                    v3::scl(d, 1.0 / v3::norm(d).max(1e-9))
                };
                let push = v3::scl(n, radius - dist);
                out.push((id.clone(), vi, push, n));
                ctr = v3::add(ctr, push);
            }
        }
        out
    }

    /// 視線の先のボクセル・地形・水面・MOD の物
    pub fn raycast(&mut self, origin: V3, direction: V3, max_dist: f64) -> Option<Hit> {
        let o = origin;
        let d = v3::unit(direction);
        let mut best: Option<Hit> = None;
        let bt = |b: &Option<Hit>| b.as_ref().map(|h| h.t);
        for id in self.constructs_on_ray(o, d, max_dist) {
            let Some(c) = self.constructs.get_mut(&id) else { continue };
            if c.n() == 0 {
                continue;
            }
            let (cc, ff) = (c.centers_cached(), c.frames_cached());
            let hit = crate::phys::voxel_raycast(&cc, &ff, o, d, c.size, max_dist).ok().flatten();
            if let Some((t, i, f)) = hit {
                if bt(&best).map_or(true, |b| t < b) {
                    best = Some(Hit {
                        kind: "voxel".into(), t, point: v3::madd(o, d, t), construct: Some(id.clone()), index: i.max(0) as usize,
                        face: f.max(0) as usize, ..Default::default()
                    });
                }
            }
        }
        for (pi, pl) in self.planets.iter().enumerate() {
            if pl.star || v3::dist(o, pl.center) > pl.bound + max_dist {
                continue;
            }
            if let Some((t, p1)) = pl.raycast(o, d, max_dist) {
                if bt(&best).map_or(true, |b| t < b) {
                    best = Some(Hit { kind: "terrain".into(), t, point: p1, normal: pl.normal(&[p1])[0], planet: Some(pi), ..Default::default() });
                }
            }
            // 水面（海・池）：地面や構築物より手前にあれば水を指す
            if pl.has_water() {
                let lim = bt(&best).unwrap_or(max_dist);
                if let Some((t, p1)) = pl.water_raycast(o, d, lim) {
                    if bt(&best).map_or(true, |b| t < b) {
                        best = Some(Hit { kind: "water".into(), t, point: p1, normal: pl.up(p1), planet: Some(pi), ..Default::default() });
                    }
                }
            }
        }
        let mut res = best;
        let list = self.addons.clone();
        for a in list {
            let Ok(mut a) = a.try_borrow_mut() else { continue };
            let lim = res.as_ref().map_or(max_dist, |h| h.t);
            if let Some(r) = a.raycast(self, o, d, lim) {
                if res.as_ref().map_or(true, |h| r.t < h.t) {
                    res = Some(r);
                }
            }
        }
        res
    }

    /// 遊ぶ人が狙う物：[`World::raycast`] に、生えている木（kind "tree"、extra の sp が種類）も加える（X-82）
    pub fn raycast_aim(&mut self, origin: V3, direction: V3, max_dist: f64) -> Option<Hit> {
        let hit = self.raycast(origin, direction, max_dist);
        let pi = self.nearest_planet(origin)?;
        let pl = &self.planets[pi];
        if !pl.is_earth() || !pl.defn.b("vegetation", false) {
            return hit;
        }
        let (o, d) = (v3::sub(origin, pl.center), v3::unit(direction));
        let lim = hit.as_ref().map_or(max_dist, |h| h.t);
        match crate::core::flora::Flora::new(pl).ray(o, d, lim) {
            Some((t, p)) if t < lim => Some(Hit {
                kind: "tree".into(), t, point: v3::add(pl.center, p.base()), normal: p.dir, planet: Some(pi),
                extra: serde_json::json!({"sp": p.sp}), ..Default::default()
            }),
            _ => hit,
        }
    }

    /// 拡張の物体（街の建物など）から球を押し出す
    pub fn push_sphere(&mut self, center: V3, r: f64) -> Vec<Push> {
        let mut out = vec![];
        let list = self.addons.clone();
        for a in list {
            if let Ok(mut a) = a.try_borrow_mut() {
                out.extend(a.push_sphere(self, center, r));
            }
        }
        out
    }

    /// 機能処理の距離（m）。0 なら全部（距離に関係なく処理する）
    pub fn process_distance(&self) -> f64 {
        self.phys_cfg().f("process_distance", 0.0).max(0.0)
    }

    /// どのプレイヤーからも機能処理の距離より遠い構築物の id（座っている物は近い扱い）
    pub fn far_ids(&mut self) -> HashSet<String> {
        let lim = self.process_distance();
        let mut out = HashSet::new();
        if lim <= 0.0 || self.constructs.is_empty() {
            return out;
        }
        let pp: Vec<V3> = self.players.iter().map(|p| p.pos).collect();
        let seated: HashSet<String> = self.players.iter().filter_map(|p| p.seated.as_ref().map(|s| s.0.clone())).collect();
        let prev = std::mem::take(&mut self.cache.far_prev);
        let b = self.bounds();
        for k in 0..b.ids.len() {
            let id = &b.ids[k];
            if seated.contains(id) {
                continue;
            }
            let d = pp.iter().map(|p| v3::dist(b.c[k], *p)).fold(f64::INFINITY, f64::min) - b.rr[k];
            // 境目で行ったり来たりしないように、止まっていた物は少し近づくまで止めたまま
            if d > lim || (prev.contains(id) && d > lim * 0.9) {
                out.insert(id.clone());
            }
        }
        self.cache.far_prev = out.clone();
        out
    }

    /// 押し出しの相手にする止まっている構築物：動いている物のどれかの外側の球にかかる物だけ
    pub fn sleeping_near(&mut self, cons: &[String], sleeping: Vec<String>, dt: f64) -> Vec<String> {
        if cons.is_empty() || sleeping.is_empty() {
            return if cons.is_empty() { vec![] } else { sleeping };
        }
        let mut ac = vec![];
        let mut ar = vec![];
        for id in cons {
            let Some(c) = self.constructs.get_mut(id) else { continue };
            let (ctr, r) = c.bounds();
            let vmax = c.vel.iter().flat_map(|v| v.iter()).fold(0.0f64, |a, b| a.max(b.abs()));
            ac.push(ctr);
            ar.push(r + vmax * dt * 2.0 + c.size * 2.0);
        }
        let mut bs: Vec<(V3, f64)> = Vec::with_capacity(sleeping.len());
        {
            self.bounds();
            let b = self.cache.bnd.as_ref().unwrap();
            for id in &sleeping {
                match b.at.get(id) {
                    Some(&k) => bs.push((b.c[k], b.r0[k])),
                    None => bs.push(self.constructs.get(id).map_or(([0.0; 3], 0.0), |c| c.bounds_now())),
                }
            }
        }
        sleeping.into_iter().zip(bs).filter(|(_, (bc, br))| (0..ac.len()).any(|a| v3::dist(*bc, ac[a]) < ar[a] + br)).map(|(id, _)| id).collect()
    }
}
