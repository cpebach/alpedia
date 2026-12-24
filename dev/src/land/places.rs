//! 地形の名所の案内：惑星の名所（置き場所は `core::landmarks`、形は `phys::features`）を地図に出し、近づくと名前を知らせる。

use std::collections::HashMap;

use crate::core::hooks::{Addon, MapPlace};
use crate::core::world::World;
use crate::util::v3::{self, V3};

/// 名所 1 つ
#[derive(Clone, Debug)]
pub struct Place {
    pub name: String,
    pub planet: usize,
    /// 惑星の中心から見た向き
    pub dir: V3,
    pub radius: f64,
}

#[derive(Default)]
pub struct Places {
    pub places: Vec<Place>,
    /// プレイヤーの番号 → 今いる名所の名前
    inside: HashMap<usize, Option<String>>,
    t: f64,
}

impl Places {
    pub fn new() -> Places {
        Places::default()
    }

    /// 点 p がいる名所（範囲は半径の 8 割）
    pub fn place_at(&self, world: &World, p: V3) -> Option<&Place> {
        self.places.iter().find(|pl| {
            let Some(planet) = world.planets.get(pl.planet) else { return false };
            let q = v3::sub(p, planet.center);
            let n = v3::norm(q);
            n > 1e-6 && (v3::dot(q, pl.dir) / n).clamp(-1.0, 1.0).acos() * planet.radius < pl.radius * 0.8
        })
    }
}

impl Addon for Places {
    fn name(&self) -> &str {
        "places"
    }
    crate::addon_any!();

    fn on_load(&mut self, world: &mut World) {
        self.places.clear();
        for (pi, pl) in world.planets.iter().enumerate() {
            for f in pl.landmarks() {
                self.places.push(Place { name: f.name.clone(), planet: pi, dir: f.dir, radius: f.radius });
            }
        }
        if !self.places.is_empty() {
            log::info!(target: "places", "地形の名所 {}", self.places.len());
        }
    }

    /// マップ（A-27）：地形の名所。名所の範囲（半径の 8 割）に入ると訪れたことになる
    fn map_places(&mut self, world: &World) -> Vec<MapPlace> {
        self.places.iter().enumerate().filter_map(|(k, p)| {
            let pl = world.planets.get(p.planet)?;
            Some(MapPlace { id: format!("place:{k}"), name: p.name.clone(), kind: "landmark".into(), planet: p.planet,
                            pos: v3::madd(pl.center, p.dir, pl.radius), radius: p.radius * 0.8 + 50.0 })
        }).collect()
    }

    fn before_physics(&mut self, world: &mut World, dt: f64) -> std::collections::HashSet<String> {
        self.t += dt;
        if self.t < 1.0 || self.places.is_empty() {
            return Default::default();
        }
        self.t = 0.0;
        for k in 0..world.players.len() {
            let here = self.place_at(world, world.players[k].pos).map(|p| p.name.clone());
            let before = self.inside.get(&k).cloned().flatten();
            if here != before {
                self.inside.insert(k, here.clone());
                if let (Some(h), 0) = (here, k) {
                    world.message(&format!("{h}に入りました"));
                }
            }
        }
        Default::default()
    }
}
