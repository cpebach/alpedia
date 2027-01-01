//! シナリオモード「ストーリー vol.3　夜会」：vol.1 の四か月あと、地球連盟の側の話。章ごとに、シヤマ・ダバイ・ケンス・ドナチを動かす。
//!
//! - ワールド側：[`addon::Story3Addon`]（章と目標の進み方・舞台を作る・人物の立ち位置・戦いの段取り）
//! - 舞台の形と場所：[`stage`]　艦隊戦とロボット戦の動きと撃ち合い：[`battle`]
//! - 画面側・選ぶ欄・ムービー・エンドロール・章の保存は vol.1 と同じ物を使う（`story::client` の `Host`）

pub mod addon;
pub mod battle;
pub mod car;
pub mod client;
pub mod script;
pub mod stage;

use std::cell::RefCell;
use std::rc::Rc;

use crate::core::hooks::AddonRef;
use crate::mods::story::flow::Book;

pub use client::client_addon;

/// この巻
pub const BOOK: Book = Book { id: "story3", title: "ストーリー vol.3", script: script::script };

pub fn world_addon() -> Result<AddonRef, String> {
    Ok(Rc::new(RefCell::new(addon::Story3Addon::default())))
}
