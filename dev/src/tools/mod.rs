//! 素材を数式で作る道具（ゲームのワールドは使わない）。実行ファイル `alpedia-tools` から呼ぶ。
//!
//! ```text
//!     alpedia-tools make-sounds            効果音 sauce/sounds/*.wav
//!     alpedia-tools make-plant-textures    草・木の絵 sauce/textures/plants.png
//!     alpedia-tools make-water-textures    滝の絵 sauce/textures/waterfall.png
//! ```
//!
//! どれも `--out <フォルダ>` で書く所を変えられる（確かめるときに本物を上書きしないように）。
//! 乱数・絵の描き方は前の版（Python の numpy と Pillow）と同じなので、同じ物ができる。

pub mod pilimg;
pub mod plant_textures;
pub mod sounds;
pub mod water_textures;

use std::path::PathBuf;

/// 道具の名前・説明・入り口
pub type ToolFn = fn(&[String]) -> Result<(), String>;

pub const TOOLS: [(&str, &str, ToolFn); 3] = [
    ("make-sounds", "効果音（sauce/sounds/*.wav）を作る", sounds::run),
    ("make-plant-textures", "草・木の絵（sauce/textures/plants.png）を作る", plant_textures::run),
    ("make-water-textures", "滝の絵（sauce/textures/waterfall.png）を作る", water_textures::run),
];

/// 名前で道具を探して動かす
pub fn run(name: &str, args: &[String]) -> Result<(), String> {
    match TOOLS.iter().find(|(n, _, _)| *n == name) {
        Some((_, _, f)) => f(args),
        None => Err(format!("「{name}」という道具はありません")),
    }
}

/// 引数の `--out <フォルダ>`（無ければ None）
pub fn out_dir(args: &[String]) -> Result<Option<PathBuf>, String> {
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == "--out" {
            return match it.next() {
                Some(p) => Ok(Some(PathBuf::from(p))),
                None => Err("--out の後にフォルダを書いてください".into()),
            };
        } else if let Some(p) = a.strip_prefix("--out=") {
            return Ok(Some(PathBuf::from(p)));
        } else {
            return Err(format!("知らない引数です：{a}"));
        }
    }
    Ok(None)
}
