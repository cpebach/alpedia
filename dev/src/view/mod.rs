//! 画面と音（wgpu・winit・fontdue・image・rodio）。もとの Python 拡張 alpedia_view を、Python なしの Rust にした物。
//!
//! # 考え方
//! 呼ぶ側が「ノード（親子の行列）」「メッシュ（頂点 12 個ずつ：位置・法線・色・不透明度・UV）」「テクスチャ」
//! 「カメラ」を作って動かし、[`View::pump`] で入力を受け取り、[`View::render`] で描く。陰影は頂点の色に焼き込み済み
//! （Panda3D 版と同じ頂点をそのまま使える）。行列は Panda3D と同じ行ベクトル形式（p' = p M、平行移動は 4 行目）。
//! ノード・メッシュ・テクスチャ・骨の形・部品・音はどれも番号（usize）で指す。根のノードは 0（[`View::ROOT`]）。
//!
//! # スレッド
//! - [`View`] と [`Audio`] は作ったスレッドでだけ使う（どちらも Send ではない）。ゲームの 1 フレームは
//!   `pump()`（入力を待たずに取り出す）→ 場面を変える → `render()` の順に、同じスレッドから呼ぶ。
//!   コールバックは無い：入力は `pump()` が返す [`Event`] の並びで受け取る。
//! - winit のイベントループは View が持ち、pump_events で少しずつ回す（run は使わない）。winit の決まりで、
//!   1 つのプロセスで View を作れるのは 1 回だけ。Windows ではメインでないスレッドでも開ける。
//! - 窓に描くとき、`render()` は描く物を決めて GPU へ転送し、描画の命令（Job）を中の描画のスレッド
//!   （"alpedia-render"）に渡してすぐ戻る。描画のスレッドが窓の画を受け取り、描いて入れ替える。その間に呼ぶ側は
//!   次のフレームの物理などを進められる（A-22）。待っているフレームは最大 2 つで、カメラ・行列の入れ物は 3 組を回す。
//!   `set_target`（窓の外の画）・`screenshot` のときと、環境変数 ALPEDIA_NO_RENDER_THREAD があるときは、
//!   前のフレームを待ってから呼んだスレッドで描く。
//!
//! # API の早見
//! - 窓・入力：[`View::new`]・[`View::pump`]・`size`・`set_size`・`set_title`・`set_icon`・`set_icon_rgba`・
//!   `set_fullscreen`・`fullscreen`・`grab`
//! - フレーム：`set_clear`・`camera`・`set_fog`・`set_light`・`render`・`screenshot`・`culled_count`・`set_culling`・
//!   `set_render_thread`・`render_thread`・`render_prof`
//! - 窓の外の画（ムービーの道具）：`set_target`・`set_dof`・`read_target`
//! - ノード：`node_new`・`node_mat`・`node_pos`・`node_show`・`node_tint`・`node_parent`・`node_remove`
//! - メッシュ：`mesh_new`・`mesh_set`・`mesh_props`・`mesh_add`・`mesh_tex`・`mesh_overlay`・`mesh_cutoff`・
//!   `mesh_fade`・`mesh_wind`・`mesh_terrain`・`mesh_water`・`mesh_flow`・`mesh_night`・`mesh_holo`・`mesh_remove`・`debug_meshes`
//! - テクスチャ：`tex_load`・`tex_bytes`・`tex_rgba`・`tex_update`・`tex_size`（画素は RGBA・上の行から）
//! - 文字：`font_load`・`font_bytes`・`has_font`・`font_line_height`・`text_mesh`
//! - 骨で曲げる形（VRM）：`skin_geom`・`skin_part`・`skin_pose`・`skin_part_remove`・`skin_geom_remove`
//! - 音：[`Audio`]（`new`・`ok`・`load`・`load_bytes`・`load_pcm`・`play`・`stop`・`playing`・`set_volume`・
//!   `set_loop`・`length`・`unload`）
//!
//! もとの Python との違い：エラーは例外の代わりに `Err(String)`。番号が「無い」ことは -1 の代わりに `None`
//! （`tex_load`・`tex_bytes`・`Audio::load` など、`mesh_tex` の外す指定）。numpy の配列は平らなスライス
//! （三角形・骨の番号は u32）。read_target は Vec<u8>（RGB）。

mod app;
mod audio;
mod gfx;
mod light;
mod render;
mod scene;
mod skin;
mod text;
mod window;

pub use app::Event;
pub use audio::Audio;
pub use light::Light;
pub use scene::MeshInfo;
pub use window::View;

/// 画面の操作の結果（エラーは日本語の説明）
pub type ViewResult<T> = Result<T, String>;

/// 版
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// 頂点 1 つの数（位置 3・法線 3・色 3・不透明度 1・UV 2）
pub const VERT_STRIDE: usize = 12;
