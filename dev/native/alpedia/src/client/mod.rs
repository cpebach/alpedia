//! 画面のあるクライアント：窓と描画の道具（gfx）、UI の道具（ui）、アイコン（icons）、音（sound）、
//! 起動時のメニュー（menu）、アプリの回り（app）。
//!
//! - [`gfx`]：`view::View` の上の安全な道具（ノードの木と受け継ぐ描き方・テクスチャ、作り直せる形、下地付きの文字、
//!   ディスプレイ、枠の箱、四角）。
//! - [`ui`]：画面の上の UI（座標は縦 1・真ん中が原点・y は上）。画面の重なり [`ui::Ui`]、部品を作る [`ui::Builder`]、
//!   MOD の HUD 用に作りっぱなしで中身を変えられる [`ui::Overlay`]。使い方は [`ui`] の説明に。
//! - [`icons`]：アイテムのアイコン（陰影付きの球＋マーク）・機器の面の記号（デカール）・タッチのボタンの絵。
//! - [`sound`]：BGM（mods/bgm）と効果音（sauce/sounds）。ゲームで 1 つの係を `sound::with` などで使う。
//! - [`menu`]：起動時のメニュー（ワールドの一覧・作成・設定・MOD・マルチプレイ）。
//! - [`app`]：窓を開いてメニュー ⇄ 遊ぶ画面（[`app::GameScene`]）を回す。[`run`] で始める。
pub mod addon;
pub mod app;
pub mod gfx;
pub mod icons;
pub mod menu;
pub mod play;
pub mod panels;
pub mod raster;
pub mod sound;
pub mod ui;

pub use app::run;
