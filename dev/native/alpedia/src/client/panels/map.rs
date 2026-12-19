//! マップ（K。前の map_screen.py）
//!
//! 仮：まだ写していない（このあと元の map_screen.py を写す）。開くと「準備中」と出して閉じるだけ。

use crate::client::addon::PlayCtx;
use crate::client::ui::{Act, Builder, Cx, Screen};

use super::w::{bt, dim, rgb, ta, WHITE};

pub struct MapScreen {}

impl MapScreen {
    pub fn new(_play: &mut PlayCtx, _select: Option<String>, _openable: std::collections::HashSet<String>) -> Self {
        MapScreen {}
    }
}

impl Screen<PlayCtx> for MapScreen {
    fn build(&mut self, b: &mut Builder<'_>, _p: &mut PlayCtx) {
        dim(b, 0.5);
        ta(b, "マップは準備中です", 0.0, 0.05, 0.03, WHITE, (0.5, 0.5));
        bt(b, "閉じる", 0.0, -0.08, 0.2, 0.05, rgb(0.2, 0.45, 0.3), 0.02, Act::on(|_: &mut MapScreen, cx: &mut Cx<'_, PlayCtx>| cx.close()));
    }
    fn on_key(&mut self, cx: &mut Cx<'_, PlayCtx>, key: &str) -> bool {
        if key == "escape" {
            cx.close();
        }
        true
    }
}
