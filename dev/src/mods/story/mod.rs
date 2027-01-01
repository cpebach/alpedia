//! シナリオモード「ストーリー vol.1」（元の mods/story/code）。
//!
//! - ワールド側：[`addon::StoryAddon`]（舞台を作る・章と目標の進み方・セリフ・人物の立ち位置・章のオートセーブ）
//! - 画面側：[`client::StoryClient`]（目標の欄・無線のセリフ・目印・光る枠・章の一覧・ムービー・エンドロール・選ぶ欄）

pub mod addon;
pub mod buildings;
pub mod choice;
pub mod client;
pub mod credits;
pub mod flow;
pub mod movie;
pub mod panel;
pub mod programs;
pub mod script;
pub mod sites;
pub mod space;

use std::cell::RefCell;
use std::rc::Rc;

use crate::core::hooks::AddonRef;

pub use client::client_addon;

/// この巻
pub const BOOK: flow::Book = flow::Book { id: "story", title: "ストーリー vol.1", script: script::script };

pub fn world_addon() -> Result<AddonRef, String> {
    Ok(Rc::new(RefCell::new(addon::StoryAddon::new())))
}
