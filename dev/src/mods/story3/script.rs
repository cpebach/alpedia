//! シナリオ「ストーリー vol.3」の台本。文は `script.json`、型と読み方は vol.1 と同じ（`story::script`）。

use std::sync::LazyLock;

use crate::mods::story::script::{parse, Script};

static SCRIPT: LazyLock<Script> = LazyLock::new(|| parse(include_str!("script.json")));

/// 台本
pub fn script() -> &'static Script {
    &SCRIPT
}

/// 章の番号（無ければ大きな数）
pub fn ix(cid: &str) -> usize {
    SCRIPT.chapter_ids.iter().position(|c| c == cid).unwrap_or(99)
}
