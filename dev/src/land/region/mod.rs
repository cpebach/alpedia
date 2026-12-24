//! 地域の計画：集落 → 街道 → 町の成長 を時代の順に作る（docs/都市と交通の生成アルゴリズム.md の段階 1）。
//!
//! 街（city）と大都市圏（megalopolis）が同じ計画を読む。惑星と種から毎回同じ結果になる（セーブには入れない）。
//! 後の時代は前の時代が残した物を読む：集落は水と地形から、街道は集落と地形とすでにある道から、町の大きさは街道を通る量から決まる。

pub mod cross;
pub mod field;
pub mod history;
pub mod potential;
pub mod decks;
pub mod life;
pub mod road;
pub mod chronicle;
pub mod streets;
pub mod trunk;
pub mod zoning;

pub use field::Field;
pub use history::{Hamlet, Region, Role};
pub use potential::Layers;
pub use road::Road;

use std::sync::{Arc, Mutex};

use crate::core::planet::Planet;
use crate::land::city::util::air_pressure;

/// 地域の計画を作る惑星の、いちばん小さい半径（m）。これより小さい惑星と空気の無い惑星は、街（city）が前と同じに置く
pub const MIN_RADIUS: f64 = 8000.0;

static LAST: Mutex<Option<(String, Arc<Region>)>> = Mutex::new(None);

/// 惑星 pl の地域の計画（小さい・空気の無い惑星は None）。いちばん新しい 1 つを覚えておき、街と大都市圏で使い回す
pub fn of(pl: &Planet) -> Option<Arc<Region>> {
    if pl.radius < MIN_RADIUS || air_pressure(pl) <= 0.0 {
        return None;
    }
    let key = format!("{}|{}|{}|{:?}|{:?}", pl.id, pl.seed, pl.radius, pl.craters, pl.defn);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((k, r)) = last.as_ref() {
        if *k == key {
            return Some(r.clone());
        }
    }
    let t0 = std::time::Instant::now();
    let r = Arc::new(Region::build(pl));
    log::info!(target: "region", "地域の計画：集落 {}・街道 {:.0} km・{:.1} 秒", r.hamlets.len(), r.road_km(), t0.elapsed().as_secs_f64());
    *last = Some((key, r.clone()));
    Some(r)
}
