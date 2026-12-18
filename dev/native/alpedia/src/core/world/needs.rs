//! ほかの担当に要る物（ワールドの担当が呼ぶ口の仮の置き場）。担当：ワールド。
//!
//! ここの trait は、ほかの担当の型（構築物・惑星・定義）に「まだ無いメソッド」を仮に足す。Rust はふつうのメソッド
//! （`impl Construct { fn xxx }`）を trait のメソッドより先に選ぶので、担当がふつうのメソッドを書けば自動でそちらが使われる。
//! **全部の担当がそろったら、このファイルは消す**（消して通らない所が、名前・引数の違う所）。
//!
//! 本体が `todo!()` の物は、その担当の中身が無いと動かない。惑星の物は、なめらかな球として仮の計算を置いてある
//! （テストでプレイヤーを歩かせるため）。

#![allow(unused_variables, dead_code)]

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::core::construct::{Cell, Construct, Device, LinkKey};
use crate::core::planet::{Orbit, Planet};
use crate::core::registry::Registry;
use crate::core::world::World;
use crate::phys::{PlanetCtx, Proxy, SleeperIn, TickJobIn};
use crate::util::v3::{self, M3, V3};
use crate::util::{Dict, Val, ValExt};

/// くっつけるときの向きの揃え方：ボクセルの番号 → (頂点の並べ替え, 旧ローカル → 新ローカルの回転)
pub type Xform = HashMap<usize, ([usize; 8], M3)>;

/// 置くブロック（セル, 素材, 機器）
pub type Vox = (Cell, String, Option<Device>);

// ---------------------------------------------------------------- 構築物（担当：構築物）

/// 要る：構築物のメソッド（元の名前。to_dict → to_save、spawn_dict → spawn_save）
pub trait ConstructNeeds: Sized {
    /// 要る：Construct::from_save（元の Construct.from_dict）
    fn from_save(reg: Arc<Registry>, d: &Val, spawn: &Val) -> Result<Construct, String> {
        todo!("構築物: Construct::from_save")
    }
    /// 要る：Construct::from_voxels（origin はセル (0,0,0) の中心、rot は列がローカルの軸）
    fn from_voxels(reg: Arc<Registry>, vox: &[Vox], origin: V3, rot: &M3, size: f64, name: &str, links: Option<&[LinkKey]>) -> Construct {
        todo!("構築物: Construct::from_voxels")
    }
    /// 要る：constructs.json の 1 つ（元の to_dict）
    fn to_save(&self) -> Val {
        todo!("構築物: Construct::to_save")
    }
    /// 要る：spawn.json の 1 つ（元の spawn_dict）
    fn spawn_save(&self) -> Val {
        todo!("構築物: Construct::spawn_save")
    }
    fn has_devices(&self) -> bool {
        todo!("構築物: Construct::has_devices")
    }
    fn is_quiet(&self, slow_ok: bool) -> bool {
        todo!("構築物: Construct::is_quiet")
    }
    fn clear_force(&mut self) {
        todo!("構築物: Construct::clear_force")
    }
    fn force_nonzero(&self) -> bool {
        todo!("構築物: Construct::force_nonzero")
    }
    fn settle_vel(&mut self) {
        todo!("構築物: Construct::settle_vel")
    }
    /// 要る：Construct::wake（soft = false）
    fn wake(&mut self) {
        todo!("構築物: Construct::wake")
    }
    fn update_mode(&mut self, dt: f64, world: &World) {
        todo!("構築物: Construct::update_mode")
    }
    fn is_static(&self) -> bool {
        todo!("構築物: Construct::is_static")
    }
    fn anchored(&self) -> bool {
        todo!("構築物: Construct::anchored")
    }
    /// 要る：Construct::_actuator_busy
    fn actuator_busy(&self) -> bool {
        todo!("構築物: Construct::actuator_busy")
    }
    /// 要る：剛体の重心だけを重力で進める（grav は世界座標 → 重力の加速度）
    fn rails_step(&mut self, dt: f64, grav: &dyn Fn(V3) -> V3, sub: usize) {
        todo!("構築物: Construct::rails_step")
    }
    fn update_sleep(&mut self, dt: f64, threshold: f64, delay: f64) {
        todo!("構築物: Construct::update_sleep")
    }
    /// 要る：つながっていない部分を別の構築物にして返す（自分は最初の部分のまま）
    fn split(&mut self) -> Vec<Construct> {
        todo!("構築物: Construct::split")
    }
    fn try_rebond(&mut self) -> bool {
        todo!("構築物: Construct::try_rebond")
    }
    /// 要る：外側の球（中心, 半径）
    fn bounds(&self) -> (V3, f64) {
        todo!("構築物: Construct::bounds")
    }
    fn center_of_mass(&self) -> V3 {
        todo!("構築物: Construct::center_of_mass")
    }
    fn velocity(&self) -> V3 {
        todo!("構築物: Construct::velocity")
    }
    fn total_mass(&self) -> f64 {
        todo!("構築物: Construct::total_mass")
    }
    fn n_vert(&self) -> usize {
        todo!("構築物: Construct::n_vert")
    }
    /// 要る：ボクセルごとの向き（行がローカルの軸）
    fn voxel_frames(&self) -> Vec<M3> {
        todo!("構築物: Construct::voxel_frames")
    }
    fn voxel_centers(&self) -> Vec<V3> {
        todo!("構築物: Construct::voxel_centers")
    }
    /// 要る：視線の当たり用の覚え（中心・向き。形が変わらない間は使い回す）
    fn centers_cached(&self) -> Vec<V3> {
        todo!("構築物: Construct::centers_cached")
    }
    fn frames_cached(&self) -> Vec<M3> {
        todo!("構築物: Construct::frames_cached")
    }
    /// 要る：球と形の最も近い点（shape.closest_on_shape）：(距離, 点, ボクセルの番号)
    fn closest_on_shape(&self, p: V3, radius: f64) -> Option<(f64, V3, usize)> {
        todo!("構築物: Construct::closest_on_shape（shape）")
    }
    /// 要る：verts は 8 頂点の世界座標（無ければ格子から）
    fn add_voxel(&mut self, cell: Cell, mat: &str, dev: Option<Device>, verts: Option<[V3; 8]>) {
        todo!("構築物: Construct::add_voxel")
    }
    fn remove_voxels(&mut self, idxs: &[usize]) {
        todo!("構築物: Construct::remove_voxels")
    }
    fn absorb(&mut self, other: Construct, cell_map: &HashMap<Cell, Cell>, xform: Option<&Xform>) -> Result<(), String> {
        todo!("構築物: Construct::absorb")
    }
    fn snap_to_lattice(&mut self, keep: &[usize]) {
        todo!("構築物: Construct::snap_to_lattice")
    }
    /// 要る：機器のあるブロックの番号（kind があればその種類だけ）
    fn dev_ids(&self, kind: Option<&str>) -> Vec<usize> {
        todo!("構築物: Construct::dev_ids")
    }
    /// 要る：構築物を d だけ平行に動かす（頂点・前の位置・剛体の重心・関節の部分の重心。元の world.con_translate）
    fn translate(&mut self, d: V3) {
        todo!("構築物: Construct::translate")
    }
    /// 要る：速度に dv を足して起こす（元の world.con_add_vel）
    fn add_velocity(&mut self, dv: V3) {
        todo!("構築物: Construct::add_velocity")
    }
    /// 要る：1 ティック分の物理の入力（まとめて計算できないときは None）。boxes：ワールドが集めた MOD の箱のまとまりの番号、
    /// cav_planets：気密の空洞の浮力を出す惑星
    fn tick_job(&mut self, boxes: Vec<usize>, planets: &[PlanetCtx]) -> Option<TickJobIn<'_>> {
        todo!("構築物: Construct::tick_job")
    }
    /// 要る：眠っている物として当たりの相手にする
    fn sleeper_in(&mut self, fixed: bool, can_wake: bool) -> Option<SleeperIn<'_>> {
        todo!("構築物: Construct::sleeper_in")
    }
    /// 要る：まとめた計算のあと（動く物に触れた・ブロックごとに戻したい。関節つき剛体の覚えを消す）
    fn native_tick_done(&mut self, touch: bool, want_soft: bool) {
        todo!("構築物: Construct::native_tick_done")
    }
    /// 要る：まとめた計算の間にちぎれた結合を外す
    fn tick_broken(&mut self, joints: &[i64], rotors: &[i64]) {
        todo!("構築物: Construct::tick_broken")
    }
    /// 要る：1 サブステップずつ進めるとき（MOD の動く箱に触れる物）
    fn substep_begin(&mut self, h: f64, iters: i64, planets: &[PlanetCtx], gscale: f64) {
        todo!("構築物: Construct::substep_begin")
    }
    fn substep_end(&mut self, h: f64) -> bool {
        todo!("構築物: Construct::substep_end")
    }
    /// 要る：構築物どうしの押し出しの相手（push_apart の 1 つ分）：(当たりの形, 位置, 速度, 剛体か)
    fn push_parts(&mut self) -> Option<(&Proxy, &mut [f64], &[f64], bool)> {
        todo!("構築物: Construct::push_parts")
    }
    /// 要る：動いている物に触れているか（元の touch_moving）
    fn set_touch_moving(&mut self, touch: bool) {
        todo!("構築物: Construct::set_touch_moving")
    }
    /// 要る：ブロックごとの計算に戻したい（元の want_soft = True）
    fn mark_want_soft(&mut self) {
        todo!("構築物: Construct::mark_want_soft")
    }
    /// 要る：剛体の (速度, 角速度)
    fn rigid_vw(&self) -> Option<(V3, V3)> {
        todo!("構築物: Construct::rigid_vw")
    }
    fn set_rigid_vw(&mut self, v: V3, w: V3) {
        todo!("構築物: Construct::set_rigid_vw")
    }
    /// 要る：前の位置を今の位置にそろえる（起こしたとき）
    fn reset_prev(&mut self) {
        todo!("構築物: Construct::reset_prev")
    }
}

impl ConstructNeeds for Construct {}

// ---------------------------------------------------------------- 惑星（担当：惑星）

/// 要る：惑星のメソッド。中身の無い間は、なめらかな球として計算する（仮）
pub trait PlanetNeeds {
    fn me(&self) -> &Planet;
    fn me_mut(&mut self) -> &mut Planet;
    /// 要る：Planet::make（定義・位置・world.json の override）
    fn make(pdef: &Val, position: V3, overrides: &Val) -> Result<Planet, String> {
        todo!("惑星: Planet::make")
    }
    fn up(&self, p: V3) -> V3 {
        v3::unit_or(v3::sub(p, self.me().center), [0.0, 1.0, 0.0])
    }
    fn normal(&self, p: V3) -> V3 {
        self.up(p)
    }
    fn sdf(&self, p: &[V3]) -> Vec<f64> {
        let pl = self.me();
        p.iter().map(|q| v3::dist(*q, pl.center) - pl.radius).collect()
    }
    fn sdf_grad(&self, p: &[V3]) -> (Vec<f64>, Vec<V3>) {
        (self.sdf(p), p.iter().map(|q| self.up(*q)).collect())
    }
    fn surface_radius(&self, dirs: &[V3]) -> Vec<f64> {
        vec![self.me().radius; dirs.len()]
    }
    fn surface_radius_exact(&self, dirs: &[V3]) -> Vec<f64> {
        self.surface_radius(dirs)
    }
    fn raycast(&self, o: V3, d: V3, max_dist: f64) -> Option<(f64, V3)> {
        let pl = self.me();
        let oc = v3::sub(o, pl.center);
        let b = v3::dot(oc, d);
        let c = v3::dot(oc, oc) - pl.radius * pl.radius;
        let disc = b * b - c;
        if disc < 0.0 {
            return None;
        }
        let t = -b - disc.sqrt();
        if t < 0.0 || t > max_dist {
            return None;
        }
        Some((t, v3::madd(o, d, t)))
    }
    fn water_raycast(&self, o: V3, d: V3, max_dist: f64) -> Option<(f64, V3)> {
        None
    }
    fn has_water(&self) -> bool {
        false
    }
    /// 水面からの深さ（水の外は負）
    fn water_depth(&self, p: V3) -> f64 {
        -1e9
    }
    fn update_water(&mut self, dt: f64) {}
    fn dig(&mut self, p: V3, radius: f64) {
        let pl = self.me_mut();
        let q = v3::sub(p, pl.center);
        pl.craters.push([q[0], q[1], q[2], radius]);
        pl.version += 1;
    }
    fn resource_at(&self, p: V3) -> String {
        self.me().defn.s("dig_resource", "ore").to_string()
    }
    fn move_center(&mut self, c: V3) {
        self.me_mut().center = c;
    }
    /// 要る：world.json の惑星の 1 つ（元の to_dict）：{def, position, craters, orbit}
    fn to_save(&self) -> Val {
        let pl = self.me();
        let orbit = match &pl.orbit {
            Some(o) => serde_json::json!({"around": o.parent, "axis": crate::util::val::v3_val(o.axis), "t0": o.t0}),
            None => Val::Bool(false),
        };
        serde_json::json!({
            "def": pl.id,
            "position": crate::util::val::v3_val(pl.center0),
            "craters": pl.craters.iter().map(|c| Val::Array(c.iter().map(|x| crate::util::val::num(*x)).collect())).collect::<Vec<_>>(),
            "orbit": orbit,
        })
    }
    /// 要る：物理の惑星の値（元の construct_native_planets の 1 つ）
    fn phys_ctx(&self) -> PlanetCtx {
        todo!("惑星: Planet::phys_ctx")
    }
}

impl PlanetNeeds for Planet {
    fn me(&self) -> &Planet {
        self
    }
    fn me_mut(&mut self) -> &mut Planet {
        self
    }
}

/// 要る：Orbit::at（時刻 t の親からの位置・速度・加速度）
pub trait OrbitNeeds {
    fn at(&self, t: f64) -> (V3, V3, V3);
}

impl OrbitNeeds for Orbit {
    fn at(&self, t: f64) -> (V3, V3, V3) {
        // 円軌道：rel0 を axis のまわりに omega (t - t0) 回す（ロドリゲス）
        let (s, c) = (self.omega * (t - self.t0)).sin_cos();
        let (k, v) = (self.axis, self.rel0);
        let kxv = v3::cross(k, v);
        let kd = v3::dot(k, v);
        let mut r = [0.0; 3];
        for a in 0..3 {
            r[a] = v[a] * c + kxv[a] * s + k[a] * kd * (1.0 - c);
        }
        let vel = v3::cross(v3::scl(k, self.omega), r);
        (r, vel, v3::scl(r, -self.omega * self.omega))
    }
}

// ---------------------------------------------------------------- 定義（担当：機器）

pub trait RegistryNeeds {
    /// 要る：Registry::load（sauce/base と MOD の JSON。errors・loaded_mods も入れる）
    fn load(mods: &[String]) -> Registry {
        todo!("機器: Registry::load")
    }
}

impl RegistryNeeds for Registry {}

// ---------------------------------------------------------------- ほかの担当の関数

/// 要る：機器の担当（devices.rs・actuator.rs・bedlift.rs・survival.rs・rail.rs）
pub mod devices {
    use super::*;
    /// 要る：devices::dev_update（機器の 1 ティック）
    pub fn dev_update(c: &mut Construct, dt: f64, air: f64) {
        todo!("機器: devices::dev_update")
    }
    /// 要る：devices::dev_interact（E・ホットバーで機器を動かす）
    pub fn dev_interact(world: &mut World, cid: &str, i: usize, player: usize) -> Option<String> {
        todo!("機器: devices::dev_interact")
    }
}

pub mod actuator {
    use super::*;
    /// 要る：actuator::act_cmd_detach（出力面の結合を外す）
    pub fn act_cmd_detach(c: &mut Construct, i: usize) -> bool {
        todo!("機器: actuator::act_cmd_detach")
    }
    /// 要る：actuator::act_execute_preset（設定の動作を行う。メッセージを返す）
    pub fn act_execute_preset(world: &mut World, cid: &str, i: usize) -> String {
        todo!("機器: actuator::act_execute_preset")
    }
    /// 要る：actuator::act_is_hinge_dev
    pub fn act_is_hinge_dev(dev: &Device, reg: &Registry) -> bool {
        todo!("機器: actuator::act_is_hinge_dev")
    }
    /// 要る：actuator::act_side_toward（frame の行がローカルの軸。見ている向きに近い側の DIRS の番号）
    pub fn act_side_toward(frame: &M3, dir: usize, look: V3) -> usize {
        todo!("機器: actuator::act_side_toward")
    }
}

pub mod bedlift {
    use super::*;
    /// 要る：bedlift::bed_point（休んだベッドの位置）
    pub fn bed_point(world: &World, player: usize) -> Option<V3> {
        todo!("機器: bedlift::bed_point")
    }
    /// 要る：bedlift::interact（ベッド・エレベーター）
    pub fn interact(world: &mut World, cid: &str, i: usize, player: usize) -> Option<String> {
        todo!("機器: bedlift::interact")
    }
}

pub mod survival {
    use super::*;
    /// 要る：survival::mode_of（world.json の mode。"survival" か "creative"）
    pub fn mode_of(settings: &Dict) -> String {
        settings.s("mode", "creative").to_string()
    }
    /// 要る：survival::SurvivalRules::new()
    pub fn rules() -> crate::core::hooks::AddonRef {
        todo!("機器: survival::SurvivalRules")
    }
}

pub mod rail {
    /// 要る：rail::RailAddon::new()
    pub fn addon() -> crate::core::hooks::AddonRef {
        todo!("機器: rail::RailAddon")
    }
}

/// 要る：スクリプトの担当（modmeta.rs・content.rs・objio.rs・script）
pub mod modmeta {
    /// 要る：modmeta::resolve（依存する MOD を足して並べる）：(並べた物, 足した物, 無い物 (MOD, 親))
    pub fn resolve(enabled: &[String]) -> (Vec<String>, Vec<String>, Vec<(String, String)>) {
        (enabled.to_vec(), vec![], vec![])
    }
    /// 要る：modmeta::name_of（MOD の表示名）
    pub fn name_of(id: &str) -> String {
        id.to_string()
    }
}

pub mod content {
    /// 要る：content::SCRIPT_README（scripts/README.txt の中身）
    pub fn script_readme() -> Option<&'static str> {
        None
    }
}

pub mod objio {
    use super::*;
    /// 要る：objio::import_construct の結果
    pub struct Imported {
        pub name: String,
        pub size: f64,
        pub voxels: Vec<Vox>,
        pub links: Option<Vec<LinkKey>>,
        pub storage: Dict,
        /// 一緒に入っていたプログラム（ファイル名 → 中身）
        pub scripts: Vec<(String, String)>,
    }
    /// 要る：objio::import_construct（.alp.json か .obj）
    pub fn import_construct(reg: &Registry, path: &Path) -> Result<Imported, String> {
        todo!("スクリプト: objio::import_construct")
    }
    /// 要る：objio::export_construct（書いた .obj のパス）
    pub fn export_construct(c: &Construct, dir: &Path, name: &str, scripts_dir: &Path) -> Result<PathBuf, String> {
        todo!("スクリプト: objio::export_construct")
    }
}

pub mod script {
    use super::*;
    /// 要る：ScriptRunner の tick（コンピューターのプログラムを動かす。world.runner を使う）
    pub fn runner_tick(world: &mut World, cid: &str, dt: f64) {
        todo!("スクリプト: ScriptRunner::tick")
    }
    /// 要る：scripting::script_path（scripts/ の中のプログラムのパス。外へ出る名前は Err）
    pub fn script_path(world_dir: &Path, name: &str) -> Result<PathBuf, String> {
        if name.is_empty() || name.contains("..") || name.contains('/') || name.contains('\\') {
            return Err(format!("プログラムの名前が正しくありません: {name}"));
        }
        Ok(world_dir.join("scripts").join(name))
    }
}

/// 要る：MOD のプログラムの景色の箱（月の港など）を公転する惑星に付いて動かす口（元は addon.scenes の Scenery.follow）
pub fn follow_scenery(world: &mut World) {}

/// 上方向 up に立てた回転（列がローカルの x, y, z の世界の向き。元の content.rot_for）
pub fn rot_for(up: V3) -> M3 {
    let u = v3::unit(up);
    let f = v3::unit(v3::cross([1.0, 0.0, 0.0], u));
    let r = v3::cross(u, f);
    [[r[0], u[0], f[0]], [r[1], u[1], f[1]], [r[2], u[2], f[2]]]
}

/// ボクセルの頂点の中心
pub fn mean8(p: &[V3]) -> V3 {
    let mut m = [0.0; 3];
    for q in p {
        m = v3::add(m, *q);
    }
    v3::scl(m, 1.0 / p.len().max(1) as f64)
}
