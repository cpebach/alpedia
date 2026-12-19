//! （仮）settlements — 担当の分担で中身を書く

use crate::core::buildkit::Vox;
use crate::core::planet::Planet;
use crate::util::v3::{M3, V3};

use super::cities::GenCtx;
use super::types::*;

pub fn generate(cities: &[City], pl: &Planet, pi: usize, seed: &str, g: &mut GenCtx) -> Vec<City> {
    let _ = (cities, pl, pi, seed, g);
    vec![]
}

pub fn realize(city: &City, bl: &BlockEntry, planet: &Planet) -> Option<(Vec<Vox>, V3, M3, f64, String)> {
    let _ = (city, bl, planet);
    None
}
