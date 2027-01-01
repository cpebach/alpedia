//! シナリオモード「ストーリー vol.2　二号」：vol.1 の前の話。遊ぶ人はネムリ、舞台は月。
//!
//! - ワールド側：[`addon::Story2Addon`]（章と目標の進み方・舞台を作る・人物の立ち位置）
//! - 舞台の形と場所：[`stage`]
//! - 画面側・選ぶ欄・ムービー・エンドロール・章の保存は vol.1 と同じ物を使う（`story::client` の `Host`）

pub mod addon;
pub mod client;
pub mod script;
pub mod stage;

use std::cell::RefCell;
use std::rc::Rc;

use crate::core::hooks::AddonRef;
use crate::mods::story::flow::Book;

pub use client::client_addon;

/// この巻
pub const BOOK: Book = Book { id: "story2", title: "ストーリー vol.2", script: script::script };

pub fn world_addon() -> Result<AddonRef, String> {
    Ok(Rc::new(RefCell::new(addon::Story2Addon::default())))
}
