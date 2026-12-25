//! 物理コア（ボクセルの構築物・関節つき剛体・惑星の地形・幾何・描画の準備）。
//!
//! 下の計算（art・body・kernels・planet など）と、それを配列で使う入り口（*_api・tickjob）に分かれる。
//! 入り口は大きさ・番号を確かめ、合わなければ Err(String) を返す。よく使う物は phys の直下にも出してある。

pub mod art;
pub mod artstep;
pub mod body;
pub mod cluster;
pub mod contacts;
pub mod features;
pub mod geomq;
pub mod geomx;
pub mod kernels;
pub mod mc_tables;
pub mod mesh;
pub mod pairs;
pub mod pave;
pub mod planet;
pub mod polyu;
pub mod tick;
pub mod topo;

pub mod body_api;
pub mod geom_api;
pub mod kern_api;
pub mod prof;
pub mod render_api;
pub mod shape_api;
pub mod tickjob;

#[cfg(test)]
mod tests_core;

pub use body::PlanetCtx;
pub use contacts::{Outcome as PushOut, Push};
pub use tick::{PUSH_SPEED, PUSH_SPEED_JOINT};
pub use body_api::{nnls, push_apart, rigid_end, ArtSolveOut, ArtTopo, ArtTopoDesc, Body, BodyDesc, BoxContact, Proxy, PushItem, UsedContact};
pub use geom_api::{
    block_ao, build_contacts, closest_on_shape, convex_hull, grade_path, label_empty, marching_cubes, nearest, noise, obj_parse,
    pairs_between, pairs_within, ray_boxes, shape_sdf, topology, voxel_raycast, voxelize, GradeCost, SdfPrim,
};
pub use kern_api::{art_contact_vel, art_solve, art_write, box_sdf, contact_cores, gravity, shape_match, skin, solve_joints, vertex_normals};
pub use render_api::{decal_quads, lod_vertices, mesh_pack, MeshGroup};
pub use shape_api::{EarthParams, PlanetParams, PlanetShape};
pub use tickjob::{step_tick, BoxGroupIn, SleeperIn, TickJobIn, TickOut, TickPartIn};

/// この物理コアの版（クレートの版）
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
