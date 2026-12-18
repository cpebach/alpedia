//! 構築物のテストの道具：sauce/base の定義を読んだ Registry・球の惑星・作る関数。
#![allow(dead_code)]

use std::path::PathBuf;
use std::sync::Arc;

use alpedia::core::construct::{Construct, DevIn, Spawn, VoxelIn};
use alpedia::core::registry::{MaterialDef, Registry};
use alpedia::phys::{PlanetCtx, PlanetParams, PlanetShape};
use alpedia::util::val::as_f64;
use alpedia::util::Val;
use indexmap::IndexMap;

fn base_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../sauce/base")
}

fn f(o: &Val, k: &str, d: f64) -> f64 {
    o.get(k).and_then(as_f64).unwrap_or(d)
}

/// sauce/base の資源・素材・機器を読んだ定義（素材は extends を継ぎ、既定値を入れる）
// 要る：機器の担当の Registry::load ができたら、そちらを使う
pub fn registry() -> Arc<Registry> {
    let mut reg = Registry::default();
    for cat in ["resources", "materials", "devices"] {
        let p = base_dir().join(cat).join("base.json");
        let txt = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{} を読めません：{}", p.display(), e));
        let v: Val = serde_json::from_str(&txt).expect("JSON");
        let mut m: IndexMap<String, Val> = IndexMap::new();
        for d in v.as_array().expect("リスト") {
            let id = d.get("id").and_then(|x| x.as_str()).expect("id").to_string();
            let mut d = d.clone();
            if let Some(base) = d.get("extends").and_then(|x| x.as_str()).and_then(|b| m.get(b)).cloned() {
                d = alpedia::util::val::merge(&base, &d);
            }
            m.insert(id, d);
        }
        reg.defs.insert(cat.to_string(), m);
    }
    let mats: Vec<(String, Val)> = reg.defs["materials"].iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    for (id, d) in mats {
        reg.mats.insert(
            id,
            MaterialDef {
                stiffness: f(&d, "stiffness", 0.8),
                joint_stiffness: f(&d, "joint_stiffness", 0.8),
                break_distance: f(&d, "break_distance", 0.05),
                yield_strain: f(&d, "yield_strain", 0.1),
                plasticity: f(&d, "plasticity", 0.0),
                density: f(&d, "density", 1000.0),
                damping: f(&d, "damping", 0.02),
                friction: f(&d, "friction", 0.6),
                rebond: d.get("rebond").and_then(|x| x.as_bool()).unwrap_or(false),
                rebond_distance: f(&d, "rebond_distance", 0.2),
            },
        );
    }
    Arc::new(reg)
}

/// 半径 r のなめらかな球の惑星（中心は原点）
pub fn sphere(r: f64) -> (PlanetShape, Vec<PlanetCtx>) {
    let pl = PlanetShape::new(r, 0.0, 1.0, 1, [0.0; 3], None).unwrap();
    let gm = 9.81 * r * r;
    let ctx = pl.ctx(&PlanetParams { bound: r + 10.0, lipschitz: 1.0, gm, radius: r, ..Default::default() });
    (pl, vec![ctx])
}

pub fn vox(cells: &[[i64; 3]], mat: &str) -> Vec<VoxelIn> {
    cells.iter().map(|c| VoxelIn::new(*c, mat)).collect()
}

pub fn dev(def: &str, dir: i64) -> Option<DevIn> {
    Some(DevIn::new(def, dir))
}

/// 原点に置いた構築物（大きさ 0.5）
pub fn make(reg: &Arc<Registry>, v: &[VoxelIn]) -> Construct {
    Construct::from_voxels(reg.clone(), v, &Spawn::default(), 0.5, None, false)
}

/// 置き場所つき
pub fn make_at(reg: &Arc<Registry>, v: &[VoxelIn], origin: [f64; 3]) -> Construct {
    Construct::from_voxels(reg.clone(), v, &Spawn::at(origin), 0.5, None, false)
}
