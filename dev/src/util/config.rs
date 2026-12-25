//! config/settings.json の読み書き。無ければ既定値で作る。読むときは既定値に重ねる（新しい項目が増えても困らない）。

use super::val::{merge, read_json, write_json, Val};
use serde_json::json;

/// 設定の既定値
pub fn defaults() -> Val {
    json!({
        "window": {"width": 1280, "height": 720, "fullscreen": false, "vsync": true},
        "graphics": {"fov": 80, "terrain_patch_cells": 48, "terrain_patch_step": 1.0, "view_distance": 3000,
                     // 遠くの地形を細かく描く距離（m。遠景の区画を分ける範囲。A-49）
                     "terrain_far_detail": 360,
                     // 描画の読み込み距離（m）：これより遠い構築物は、それっぽい色の箱で描く。0 = 全部ブロック
                     "load_distance": 400.0,
                     "decal_distance": 30.0,
                     // ブロックの見た目：輪郭の線（セルの境目）・角の暗さ（環境光の遮り）
                     "block_edges": true, "block_ao": true,
                     // 街：この距離（m、街の外周から）より近い街だけ詳しく描く／これより遠い街は描かない
                     "city_detail_distance": 100.0, "city_view_distance": 2500.0,
                     // 開発用の表示（処理の重さ・頂点数など）。F3 で切り替え
                     "debug_hud": false},
        "controls": {
            "mouse_sensitivity": 60.0,
            "forward": "w", "back": "s", "left": "a", "right": "d",
            "jump": "space", "down": "left control", "jetpack": "f",
            "interact": "e", "rotate": "r", "edit_script": "p", "new_construct": "n",
            "save": "f5", "export": "f9", "import": "f8", "toggle_help": "f1", "inventory": "i", "city_marker": "m", "map": "k",
            "third_person": "v", "camera_mode": "c", "story_menu": "j", "debug_hud": "f3",
            // タッチ操作：画面左下の仮想ジョイスティックで移動・画面をなぞって視点
            "touch": false, "paint_menu": "b"
        },
        // ホイールクリックで塗る色（"rrggbb"。空なら塗装をはがす）と、最近の色
        "paint": {"color": "d92e26", "recent": []},
        "physics": {"tick_rate": 60, "substeps": 3, "iterations": 2,
                    "rigid_enabled": true, "rails_enabled": true, "rails_distance": 400.0,
                    // 機能処理の距離（m）：どのプレイヤーからもこれより遠い構築物は、機器・プログラム・物理を止める。0 = 全部処理する
                    "process_distance": 1500.0,
                    // 結合した直後は、めり込みの押し出しを速度にしない
                    "merge_settle_time": 1.0, "merge_settle_acc": 30.0,
                    // 構築物ごとの計算に使うスレッド数（0 = 自動）
                    "threads": 0},
        "game": {"default_world": "scenario", "language": "ja",
                 // スクリプトを開くエディタのコマンド（空なら自動）
                 "editor": ""},
        // 音量（0〜100 %）
        "audio": {"bgm": 60, "sfx": 80},
        // マルチプレイ（LAN）：自分の名前（空ならパソコンのユーザー名）、公開するポート
        "multiplayer": {"name": "", "port": 47620},
        "log_level": "INFO"
    })
}

fn path() -> std::path::PathBuf {
    super::paths::config_dir().join("settings.json")
}

/// 設定を読む（無ければ既定値で作る。壊れていれば既定値を使い、ファイルはそのまま）
pub fn load() -> Val {
    let d = defaults();
    let p = path();
    match read_json(&p) {
        Ok(v) if v.is_object() => merge(&d, &v),
        Ok(_) | Err(_) if p.exists() => {
            log::warn!(target: "config", "設定ファイルが読めないので既定値を使います: {}", p.display());
            d
        }
        _ => {
            let _ = write_json(&p, &d);
            d
        }
    }
}

/// 設定を保存する
pub fn save(cfg: &Val) -> Result<(), String> {
    write_json(&path(), cfg)
}
