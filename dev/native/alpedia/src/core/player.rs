//! プレイヤー（歩く・泳ぐ・ジェットパック・座る）。担当：ワールド。

use crate::util::v3::V3;
use crate::util::{Dict, Val};
use crate::core::hooks::Item;

/// プレイヤー
#[derive(Clone, Debug)]
pub struct Player {
    /// 定義（registry の players）
    pub defn: Val,
    /// 足の球の中心
    pub pos: V3,
    pub vel: V3,
    /// 公転する天体の影響圏の番号（-2 = まだ、-1 = 無し）
    pub frame: i64,
    pub up: V3,
    pub on_ground: bool,
    pub ground_vel: V3,
    /// 座っている操縦席（構築物の id, セル）
    pub seated: Option<(String, [i64; 3])>,
    /// 持ち物（資源 → 量）
    pub inventory: indexmap::IndexMap<String, f64>,
    /// アイテムバー（9 枠）
    pub hotbar: Option<Vec<Option<Item>>>,
    pub jetpack: bool,
    pub mass: f64,
    /// 水に浸かっている割合
    pub in_water: f64,
    pub starter_given: bool,
    pub credits_given: bool,
    pub out_of_fuel: bool,
    // ---- マルチプレイ ----
    pub name: String,
    /// 参加者の番号（ローカルは 0）
    pub pid: u32,
    /// この人に出すメッセージ（参加者へ送る）
    pub msgs: Vec<String>,
    /// 座っている間に押しているキー
    pub input_keys: std::collections::HashSet<String>,
    pub flying: bool,
    pub thrust: V3,
    pub look_fwd: V3,
    pub pitch: f64,
    /// 立っている構築物（id, セル）
    pub stand: Option<(String, [i64; 3])>,
    /// 身ぶり（カメラモード・NPC）
    pub emote: String,
    pub emote_t0: f64,
    pub face_dir: Option<V3>,
    /// MOD の地面に立っている（持ち主の名前）
    pub ext_ground: Option<String>,
    /// MOD が足す値
    pub extra: Dict,
}
