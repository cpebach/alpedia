//! 迎撃砲塔・レーダー・ミサイル発射機の、ブロックプログラムの口（前の code/blocks.py）。
//!
//! スクリプト（Python）からは：
//! - `d = api.devices("turret")[0]; d.aim([x, y, z]); d.fire()`：砲塔を矢印の向きに向けて撃つ（ビームは一瞬で届く）。`d.ready`：撃てるか
//! - `api.devices("launcher")[0].launch([x, y, z])`：矢印の先の地点へミサイルを撃つ（構築物の重心から）
//! - `api.nearest_missile()`・`api.missile_count()`・`api.missiles()`・`api.nearest_missile_distance()`（レーダーが要る）
//!
//! スクリプトの中身は `WeaponsAddon` の device_prop・device_method・api_func。ここはブロックの表に足すだけ。

use crate::script::blocks::{blocks_register_ext, BlockExt};
use crate::util::val::json;

/// ブロックの表に足す（何回呼んでも同じ）
pub fn register() {
    let s = |k: &str, v| (k.to_string(), v);
    let ext = BlockExt {
        statements: vec![
            s("turret_aim", json!({"cat": "actuator", "group": "weapon", "label": "砲塔 {dev} を {vec} に向ける",
                                   "slots": {"dev": "dev:turret", "vec": "vec"},
                                   "code": ["for d in _devs(api, {dev}, 'turret'):", "    d.aim({vec})"]})),
            s("turret_fire", json!({"cat": "actuator", "group": "weapon", "label": "砲塔 {dev} で撃つ", "slots": {"dev": "dev:turret"},
                                    "code": ["for d in _devs(api, {dev}, 'turret'):", "    d.fire()"]})),
            s("launcher_fire", json!({"cat": "actuator", "group": "weapon", "label": "発射機 {dev} で {vec} の先へミサイルを撃つ",
                                      "slots": {"dev": "dev:launcher", "vec": "vec"},
                                      "code": ["for d in _devs(api, {dev}, 'launcher'):", "    d.launch({vec})"]})),
        ],
        defaults: vec![
            s("turret_aim", json!({"dev": "*", "vec": {"type": "vsensor", "name": "nearest_missile"}})),
            s("turret_fire", json!({"dev": "*"})),
            s("launcher_fire", json!({"dev": "*", "vec": {"type": "vec", "frame": "船から見た", "x": {"type": "num", "v": 0},
                                                          "y": {"type": "num", "v": 0}, "z": {"type": "num", "v": 100}}})),
        ],
        sensors: vec![
            ("missile_count".into(), ("ミサイルの数".into(), "api.missile_count()".into())),
            ("missile_dist".into(), ("いちばん近いミサイルまでの距離".into(), "api.nearest_missile_distance()".into())),
        ],
        vsensors: vec![("nearest_missile".into(), ("いちばん近いミサイルへの矢印".into(), "_V(api.nearest_missile())".into()))],
        devbools: vec![("撃てる".into(), "ready".into())],
        ..Default::default()
    };
    blocks_register_ext(ext);
}
