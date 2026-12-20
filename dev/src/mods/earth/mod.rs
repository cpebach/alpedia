//! 場所の MOD「地球の名所（Earth）」（前の mods/earth/code）：主な惑星アースの地形の名所に近づくと、その名前を知らせる。
//! 地形そのものは惑星の定義（planets/earth.json の "features"）で決まり、惑星の地形（phys::features）が作る。

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::core::hooks::{Addon, AddonRef, MapPlace};
use crate::core::world::World;
use crate::util::v3::{self, V3};
use crate::util::ValExt;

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
pub struct EarthAddon {
    pub places: Vec<Place>,
    /// プレイヤーの番号 → 今いる名所の名前
    inside: HashMap<usize, Option<String>>,
    t: f64,
}

impl EarthAddon {
    pub fn new() -> EarthAddon {
        EarthAddon::default()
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

impl Addon for EarthAddon {
    fn name(&self) -> &str {
        "earth"
    }
    fn mod_id(&self) -> &str {
        "earth"
    }
    crate::addon_any!();

    fn on_load(&mut self, world: &mut World) {
        self.places.clear();
        for (pi, pl) in world.planets.iter().enumerate() {
            for f in pl.defn.list("features") {
                let at = f.get("at").and_then(|a| a.as_array()).cloned().unwrap_or_default();
                let g = |k: usize| at.get(k).and_then(crate::util::val::as_f64).unwrap_or(0.0);
                let (x, z) = (g(0), g(1));
                let dist = x.hypot(z);
                let a = dist / pl.radius;
                let d = if dist < 1e-9 { [0.0, 1.0, 0.0] } else { [a.sin() * x / dist, a.cos(), a.sin() * z / dist] };
                let name = match f.s("name", "") {
                    "" => f.s("kind", "").to_string(),
                    n => n.to_string(),
                };
                self.places.push(Place { name, planet: pi, dir: v3::unit(d), radius: f.f("radius", 0.0) });
            }
        }
        if !self.places.is_empty() {
            log::info!(target: "earth", "地形の名所 {}", self.places.len());
        }
    }

    /// マップ（A-27）：地形の名所。名所の範囲（半径の 8 割）に入ると訪れたことになる
    fn map_places(&mut self, world: &World) -> Vec<MapPlace> {
        self.places.iter().enumerate().filter_map(|(k, p)| {
            let pl = world.planets.get(p.planet)?;
            Some(MapPlace { id: format!("earth:{k}"), name: p.name.clone(), kind: "landmark".into(), planet: p.planet,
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

pub fn world_addon() -> Result<AddonRef, String> {
    Ok(Rc::new(RefCell::new(EarthAddon::new())))
}
