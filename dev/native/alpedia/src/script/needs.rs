//! ほかの担当に要る物（スクリプトの担当から使う、ほかの担当のメソッド）。
//!
//! PORTING.md の決まりどおり、ほかの担当のファイルには手を入れず、ここに仮の入口を置く。
//! それぞれの担当の本物ができたら、ここの中身をその呼び出しに置き換える（呼ぶ側はこのままでよい）。
//! - `todo!("担当名: ...")` の物：まだ無い。元のコードの名前を書いてある
//! - 中身を書いてある物：共有の型の欄だけで書ける小さな物（本物ができたら置き換える）
//!
//! 行列は PORTING.md のとおり「行が軸」：`rigid_fit` の回転は、行 0・1・2 がローカルの X・Y・Z 軸の世界の向き。

#![allow(unused_variables)]

use crate::core::construct::{Construct, LinkKey};
use crate::core::planet::Planet;
use crate::core::world::World;
use crate::util::v3::{M3, V3};
use crate::util::{Dict, Val};

// ---------------------------------------------------------------- 構築物

/// 要る：Construct::rigid_fit(part)。剛体として当てはめた姿勢（回転（行がローカル軸）, 並進）。part はその部分のボクセルだけで測る
pub fn rigid_fit(c: &Construct, part: Option<&[usize]>) -> (M3, V3) {
    todo!("構築物: Construct::rigid_fit")
}
/// 要る：Construct::part_of(i)。ボクセル i を含む部分（アクチュエーターの関節で分けた物）のボクセル
pub fn part_of(c: &Construct, i: usize) -> Vec<usize> {
    todo!("構築物: Construct::part_of")
}
/// 要る：Construct::center_of_mass()
pub fn center_of_mass(c: &Construct) -> V3 {
    todo!("構築物: Construct::center_of_mass")
}
/// 要る：Construct::velocity()（重心の速度）
pub fn velocity(c: &Construct) -> V3 {
    todo!("構築物: Construct::velocity")
}
/// 要る：Construct::angular_velocity()
pub fn angular_velocity(c: &Construct) -> V3 {
    todo!("構築物: Construct::angular_velocity")
}
/// 要る：Construct::total_mass()
pub fn total_mass(c: &Construct) -> f64 {
    todo!("構築物: Construct::total_mass")
}
/// 要る：Construct::voxel_center(i)。仮：8 頂点の平均（pos はボクセル i が 8i..8i+8）
pub fn voxel_center(c: &Construct, i: usize) -> V3 {
    let mut s = [0.0; 3];
    for k in 0..8 {
        let p = c.pos.get(8 * i + k).copied().unwrap_or([0.0; 3]);
        for a in 0..3 {
            s[a] += p[a] / 8.0;
        }
    }
    s
}
/// 要る：construct_clean_dev(dev, reg)。保存する形の機器（"_" で始まる計算中の値を除く）
pub fn clean_dev(c: &Construct, i: usize) -> Val {
    todo!("構築物: construct_clean_dev")
}
/// 見た目の形（OBJ の出力用）。vidx・w は 1 頂点ごとに 8 個（`crate::phys::kernels::skin` に渡す）
pub struct SkinMesh {
    pub vidx: Vec<i64>,
    pub w: Vec<f64>,
    /// 頂点ごとの持ち主のボクセル
    pub owner: Vec<i64>,
    pub faces: Vec<[i64; 3]>,
}
/// 要る：shape_build_mesh(c, None, true)（担当：構築物の shape.rs）。形が無ければ None
pub fn build_mesh(c: &Construct) -> Option<SkinMesh> {
    todo!("構築物: shape::build_mesh")
}
/// 要る：Construct::from_voxels の結合の形（objio の links を作るとき）
pub fn link_key(a: [i64; 3], b: [i64; 3]) -> LinkKey {
    crate::core::construct::link_key(a, b)
}

// ---------------------------------------------------------------- 機器

/// 要る：devstate::fields(type) の項目の名前（担当：機器）
pub fn devstate_field_names(dev_type: &str) -> Vec<&'static str> {
    todo!("機器: devstate::fields")
}
/// 要る：devstate::fill(type, params, state)。足りない項目を既定値で埋める
pub fn devstate_fill(dev_type: &str, params: Option<&Val>, state: &mut Dict) {
    todo!("機器: devstate::fill")
}
/// 要る：devices::door_set(c, i, open)。となりの扉ごと開け閉めして、形・気密を作り直す（A-14）
pub fn door_set(c: &mut Construct, i: usize, open: bool) {
    todo!("機器: devices::door_set")
}
/// 要る：devices::storage_total(c)。精錬機・加工機の中にある物の合計
pub fn storage_total(c: &Construct) -> Dict {
    todo!("機器: devices::storage_total")
}
/// 気密の空洞（cavity_report の 1 つ）
pub struct CavityInfo {
    pub cells: usize,
    pub pressure_kpa: f64,
}
/// 要る：devices::cavity_report(c)
pub fn cavity_report(c: &Construct) -> Vec<CavityInfo> {
    todo!("機器: devices::cavity_report")
}
/// 要る：actuator::motion(dev, reg)。"rotor" | "piston" | "hinge"
pub fn act_motion(c: &Construct, i: usize) -> &'static str {
    todo!("機器: actuator::motion")
}
/// 要る：actuator::actions_for(motion)
pub fn act_actions_for(motion: &str) -> &'static [&'static str] {
    todo!("機器: actuator::actions_for")
}
/// 要る：actuator::act_check_action(c, i, action)。できなければ MotionError の文
pub fn act_check_action(c: &Construct, i: usize, action: &str) -> Result<(), String> {
    todo!("機器: actuator::act_check_action")
}
/// 要る：actuator::act_cmd_rotate(c, i, angle, speed, absolute)
pub fn act_cmd_rotate(c: &mut Construct, i: usize, angle: f64, speed: Option<f64>, absolute: bool) -> Result<(), String> {
    todo!("機器: actuator::act_cmd_rotate")
}
/// 要る：actuator::act_cmd_extend(c, i, amount, speed, absolute)
pub fn act_cmd_extend(c: &mut Construct, i: usize, amount: f64, speed: Option<f64>, absolute: bool) -> Result<(), String> {
    todo!("機器: actuator::act_cmd_extend")
}
/// 要る：World::actuator_detach(cid, i)。切り離したら true
pub fn actuator_detach(w: &mut World, cid: &str, i: usize) -> Result<bool, String> {
    todo!("機器: World::actuator_detach")
}
/// 要る：actuator::cmd_attach(world, c, i)。結果のメッセージ
pub fn actuator_attach(w: &mut World, cid: &str, i: usize) -> Result<String, String> {
    todo!("機器: actuator::cmd_attach")
}
/// 要る：actuator::act_execute_preset(world, c, i)
pub fn actuator_execute(w: &mut World, cid: &str, i: usize) -> Result<String, String> {
    todo!("機器: actuator::act_execute_preset")
}
/// 要る：actuator::is_attached(c, i)
pub fn act_is_attached(c: &Construct, i: usize) -> bool {
    todo!("機器: actuator::is_attached")
}
/// 要る：actuator::act_output_angle(c, i, world)
pub fn act_output_angle(w: &World, c: &Construct, i: usize) -> f64 {
    todo!("機器: actuator::act_output_angle")
}
/// 要る：actuator::act_busy(state)
pub fn act_busy(state: &Dict) -> bool {
    todo!("機器: actuator::act_busy")
}

// ---------------------------------------------------------------- 無線（担当：機器）

/// 要る：radio::radio_antenna_info(c)。(届く距離, 位置) か None
pub fn radio_antenna(w: &World, c: &Construct) -> Option<(f64, V3)> {
    todo!("機器: radio::radio_antenna_info")
}
/// 要る：RadioBus::send(world, cid, channel, data)。エラーは RadioError の文
pub fn radio_send(w: &mut World, cid: &str, channel: &str, data: Val) -> Result<Val, String> {
    todo!("機器: RadioBus::send")
}
/// 要る：RadioBus::receive(world, cid, comp_state, channel)。comp_i はコンピューターの番号（受信の位置を state に覚える）
pub fn radio_receive(w: &mut World, cid: &str, comp_i: usize, channel: &str) -> Result<Vec<Val>, String> {
    todo!("機器: RadioBus::receive")
}
/// 要る：RadioBus::latest(world, cid, channel, default, max_age)
pub fn radio_latest(w: &World, cid: &str, channel: &str, default: Val, max_age: f64) -> Result<Val, String> {
    todo!("機器: RadioBus::latest")
}

// ---------------------------------------------------------------- ワールド・惑星

/// 要る：World::keys_for(c)。操縦席に座っている人が押しているキー
pub fn keys_for(w: &World, cid: &str) -> Vec<String> {
    todo!("ワールド: World::keys_for")
}
/// 要る：World::nearest_planet(p)（番号）
pub fn nearest_planet(w: &World, p: V3) -> Option<usize> {
    todo!("ワールド: World::nearest_planet")
}
/// 要る：World::gravity(p)（すべての天体の分を足した重力加速度）
pub fn gravity(w: &World, p: V3) -> V3 {
    todo!("ワールド: World::gravity")
}
/// 要る：World::orbit_info(pos, vel)。{"altitude", "apoapsis", ...} の辞書
pub fn orbit_info(w: &World, pos: V3, vel: V3) -> Val {
    todo!("ワールド: World::orbit_info")
}
/// 要る：Planet::up(p)
pub fn planet_up(pl: &Planet, p: V3) -> V3 {
    todo!("惑星: Planet::up")
}
/// 要る：Planet::sdf(p)（地面からの高さ。中は負）
pub fn planet_sdf(pl: &Planet, p: V3) -> f64 {
    todo!("惑星: Planet::sdf")
}
/// 要る：World::message(text)。仮：メッセージの列に足す（8 個まで）
pub fn message(w: &mut World, text: &str) {
    log::info!(target: "world", "{text}");
    w.msgs.push_back((w.time, text.to_string()));
    while w.msgs.len() > 8 {
        w.msgs.pop_front();
    }
}
/// 要る：World::place_import(data, pos, rot)。読み込んだ構築物を置く。置いた構築物の id
pub fn place_import(w: &mut World, data: &crate::core::objio::ImportData, pos: V3) -> Option<String> {
    todo!("ワールド: World::place_import")
}
/// 要る：world.DEFAULT_SETTINGS（world.json の既定値）
pub fn default_settings() -> Dict {
    todo!("ワールド: DEFAULT_SETTINGS")
}
/// 要る：world.default_bodies(main, moon, asteroids)（惑星のリスト）
pub fn default_bodies(main: &str, moon: bool, asteroids: bool) -> Val {
    todo!("ワールド: default_bodies")
}
/// 要る：savefmt::FORMAT（保存形式の版）
pub fn save_format() -> i64 {
    todo!("ワールド: savefmt::FORMAT")
}
