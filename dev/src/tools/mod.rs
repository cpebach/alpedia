//! 素材を数式で作る道具と、配布用のパッケージを作る道具（ゲームのワールドは使わない）。実行ファイル `alpedia-tools` から呼ぶ。
//!
//! ```text
//!     alpedia-tools make-sounds            効果音 sauce/sounds/*.wav
//!     alpedia-tools make-plant-textures    草・木の絵 sauce/textures/plants.png
//!     alpedia-tools make-water-textures    滝の絵 sauce/textures/waterfall.png
//!     alpedia-tools make-story-doc         ストーリーの台本の文書 docs/ストーリー台本.md・ストーリー台本 vol2.md
//!     alpedia-tools package [--zip] [--test]  配布用の zip packages/windows/dist（package.rs）
//! ```
//!
//! 絵と音の道具は `--out <フォルダ>` で書く所を変えられる（確かめるときに本物を上書きしないように）。
//! 乱数は種を決めてあるので、毎回同じ物ができる。

pub mod package;
pub mod pilimg;
pub mod plant_textures;
pub mod sounds;
pub mod story_doc;
pub mod water_textures;

use std::path::PathBuf;

/// 道具の名前・説明・入り口
pub type ToolFn = fn(&[String]) -> Result<(), String>;

pub const TOOLS: [(&str, &str, ToolFn); 5] = [
    ("make-sounds", "効果音（sauce/sounds/*.wav）を作る", sounds::run),
    ("make-plant-textures", "草・木の絵（sauce/textures/plants.png）を作る", plant_textures::run),
    ("make-water-textures", "滝の絵（sauce/textures/waterfall.png）を作る", water_textures::run),
    ("make-story-doc", "ストーリーの台本の文書（docs/ストーリー台本.md・ストーリー台本 vol2.md）を作る", story_doc::run),
    ("package", "配布用の zip（packages/windows/dist）を作る。--zip・--test", package::run),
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
