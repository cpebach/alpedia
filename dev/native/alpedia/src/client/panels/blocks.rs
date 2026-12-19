//! ブロック（ノード）プログラムの画面（前の block_editor）
//!
//! 仮：まだ写していない（このあと元の block_editor.rs を写す）。開くと「準備中」と出して閉じるだけ。

use crate::client::addon::PlayCtx;
use crate::client::ui::{Act, Builder, Cx, Screen};

use super::w::{bt, dim, rgb, ta, WHITE};

pub struct BlockEditor {}

impl BlockEditor {
    pub fn new(_play: &mut PlayCtx, _cid: &str, _idx: usize) -> Option<Self> {
        Some(BlockEditor {})
    }
}

impl Screen<PlayCtx> for BlockEditor {
    fn build(&mut self, b: &mut Builder<'_>, _p: &mut PlayCtx) {
        dim(b, 0.5);
        ta(b, "ブロックの編集は準備中です", 0.0, 0.05, 0.03, WHITE, (0.5, 0.5));
        bt(b, "閉じる", 0.0, -0.08, 0.2, 0.05, rgb(0.2, 0.45, 0.3), 0.02, Act::on(|_: &mut BlockEditor, cx: &mut Cx<'_, PlayCtx>| cx.close()));
    }
    fn on_key(&mut self, cx: &mut Cx<'_, PlayCtx>, key: &str) -> bool {
        if key == "escape" {
            cx.close();
        }
        true
    }
}
