//! ワールド：マップの場所と路線（A-27）。担当：ワールド。
//!
//! MOD が map_places / map_routes で場所（大都市・村・港・名所など）と路線を出し、
//! 本体は 1 秒ごとにプレイヤーが場所の半径に入ったかを見て、world.json の "visited"（id → 初めて訪れた時刻）に残す。
//! マップは訪れた場所と、両端を訪れた路線だけを描く。

use super::World;
use crate::core::hooks::{MapPlace, MapRoute};
use crate::util::v3::{self, V3};
use crate::util::Val;

/// 何秒ごとに訪れたかを見るか
pub const VISIT_EVERY: f64 = 1.0;
/// 場所の半径の既定（m。MOD が 0 以下にしたとき）
pub const PLACE_RADIUS: f64 = 150.0;

impl World {
    /// 1 秒ごと（step から）：プレイヤーが入った場所を訪れたことにする
    pub fn visit_tick(&mut self, dt: f64) {
        self.cache.visit_t += dt;
        if self.cache.visit_t < VISIT_EVERY {
            return;
        }
        self.cache.visit_t = 0.0;
        let places = self.map_places();
        if places.is_empty() {
            return;
        }
        let ps: Vec<V3> = self.players.iter().map(|p| p.pos).collect();
        let time = self.time;
        let mut found = vec![];
        {
            let visited = crate::util::val::obj_mut(&mut self.settings, "visited");
            for pl in &places {
                if visited.contains_key(&pl.id) {
                    continue;
                }
                if ps.iter().any(|p| v3::norm2(v3::sub(*p, pl.pos)) < pl.radius * pl.radius) {
                    visited.insert(pl.id.clone(), crate::util::val::num(time));
                    if !pl.name.is_empty() {
                        found.push(pl.name.clone());
                    }
                }
            }
        }
        for name in found {
            self.message(&format!("マップに「{name}」を載せました（K でマップ）"));
        }
    }

    /// MOD が出す場所（planet が惑星の数より大きければ（usize::MAX など）いちばん近い惑星にする。radius が 0 以下なら 150 m）
    pub fn map_places(&mut self) -> Vec<MapPlace> {
        let mut out = vec![];
        for a in self.addons.clone() {
            let Ok(mut a) = a.try_borrow_mut() else { continue };
            for mut p in a.map_places(self) {
                if p.planet >= self.planets.len() {
                    match self.nearest_planet_index(p.pos) {
                        Some(i) => p.planet = i,
                        None => continue,
                    }
                }
                if p.radius <= 0.0 {
                    p.radius = PLACE_RADIUS;
                }
                out.push(p);
            }
        }
        out
    }

    /// MOD が出す路線
    pub fn map_routes(&mut self) -> Vec<MapRoute> {
        let mut out = vec![];
        for a in self.addons.clone() {
            if let Ok(mut a) = a.try_borrow_mut() {
                out.extend(a.map_routes(self));
            }
        }
        out
    }

    /// 場所の説明の行（MOD の map_detail）
    pub fn map_detail(&mut self, place_id: &str) -> Vec<String> {
        for a in self.addons.clone() {
            let Ok(mut a) = a.try_borrow_mut() else { continue };
            if let Some(r) = a.map_detail(self, place_id) {
                return r;
            }
        }
        vec![]
    }

    /// 訪れたか
    pub fn is_visited(&self, place_id: &str) -> bool {
        matches!(self.settings.get("visited"), Some(Val::Object(o)) if o.contains_key(place_id))
    }

    /// 点に一番近い惑星の番号（表面からの距離で）
    pub fn nearest_planet_index(&self, p: V3) -> Option<usize> {
        let mut best: Option<(f64, usize)> = None;
        for (i, pl) in self.planets.iter().enumerate() {
            if pl.star {
                continue;
            }
            let d = v3::dist(p, pl.center) - pl.radius;
            if best.map_or(true, |q| d < q.0) {
                best = Some((d, i));
            }
        }
        best.map(|b| b.1)
    }
}
