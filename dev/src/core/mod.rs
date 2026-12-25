//! ゲームの本体（コア）：ワールド・構築物・惑星・プレイヤー・機器・定義・保存・MOD の口。
//! 画面（`crate::client`）とゲーム内のプログラム（`crate::script`）はここを使う。コアは画面を知らない。

pub mod hooks;
pub mod construct;
pub mod world;
pub mod landmarks;
pub mod planet;
pub mod flora;
pub mod player;
pub mod registry;
pub mod paint;
pub mod devstate;
pub mod devices;
pub mod actuator;
pub mod airtight;
pub mod radio;
pub mod survival;
pub mod rail;
pub mod bedlift;
pub mod savefmt;
pub mod scenery;
pub mod buildkit;
pub mod shape;
pub mod objio;
pub mod modmeta;
pub mod content;
pub mod newworld;
