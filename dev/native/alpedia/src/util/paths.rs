//! ゲームのフォルダの構成。
//!
//! <ゲームフォルダ>/
//!     saves/   セーブデータ（ワールドごとのフォルダ）
//!     mods/    MOD（定義の JSON・テクスチャ・音など。プログラムの MOD は本体に入っている）
//!     sauce/   本体のテクスチャ・基本定義
//!     logs/    ログ
//!     config/  設定
//!     cache/   通信で受け取った MOD など
//!
//! ゲームフォルダは、環境変数 ALPEDIA_ROOT、実行ファイルの場所から上へ、今のフォルダから上へ、の順に
//! `sauce/` と `mods/` のあるフォルダを探して決める。

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

static ROOT: OnceLock<PathBuf> = OnceLock::new();

fn looks_like_root(p: &Path) -> bool {
    p.join("sauce").is_dir() && p.join("mods").is_dir()
}

fn find_root() -> PathBuf {
    if let Ok(r) = std::env::var("ALPEDIA_ROOT") {
        if !r.is_empty() {
            return PathBuf::from(r);
        }
    }
    let mut starts = vec![];
    if let Ok(exe) = std::env::current_exe() {
        if let Some(d) = exe.parent() {
            starts.push(d.to_path_buf());
        }
    }
    if let Ok(c) = std::env::current_dir() {
        starts.push(c);
    }
    for s in &starts {
        let mut p: Option<&Path> = Some(s.as_path());
        while let Some(d) = p {
            if looks_like_root(d) {
                return d.to_path_buf();
            }
            // 開発版：dev/native/alpedia から dev/ を見つける
            if looks_like_root(&d.join("dev")) {
                return d.join("dev");
            }
            p = d.parent();
        }
    }
    starts.into_iter().next().unwrap_or_else(|| PathBuf::from("."))
}

/// ゲームフォルダを決める（テストなどで別の所を使うとき。最初に呼んだ物が使われる）
pub fn set_root(p: PathBuf) {
    let _ = ROOT.set(p);
}

pub fn root() -> &'static Path {
    ROOT.get_or_init(find_root)
}
pub fn saves() -> PathBuf {
    root().join("saves")
}
pub fn mods() -> PathBuf {
    MODS_OVERRIDE.with(|m| m.borrow().clone()).unwrap_or_else(|| root().join("mods"))
}

thread_local! {
    static MODS_OVERRIDE: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// このスレッドの MOD のフォルダを別の所にする（マルチプレイの参加者：ホストから受け取った MOD。None で元に戻す）
pub fn set_mods_override(p: Option<PathBuf>) {
    MODS_OVERRIDE.with(|m| *m.borrow_mut() = p);
}
pub fn sauce() -> PathBuf {
    root().join("sauce")
}
pub fn logs() -> PathBuf {
    root().join("logs")
}
pub fn config_dir() -> PathBuf {
    root().join("config")
}
pub fn cache() -> PathBuf {
    root().join("cache")
}
pub fn base_defs() -> PathBuf {
    sauce().join("base")
}
pub fn textures() -> PathBuf {
    sauce().join("textures")
}
pub fn sounds() -> PathBuf {
    sauce().join("sounds")
}
pub fn photos() -> PathBuf {
    root().join("photos")
}
pub fn world_dir(name: &str) -> PathBuf {
    saves().join(name)
}

pub fn ensure_dirs() {
    for d in [saves(), mods(), sauce(), logs(), config_dir()] {
        let _ = std::fs::create_dir_all(d);
    }
}

/// ワールド名として使えるか（半角英数字と _ -。フォルダの外を指さない）
pub fn valid_world_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 64 && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}
