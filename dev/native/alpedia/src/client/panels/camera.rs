//! カメラモード（前の camera_mode）
//!
//! 仮：まだ写していない（このあと元の camera_mode.rs を写す）。開くと「準備中」と出して閉じるだけ。

use crate::client::addon::PlayCtx;
use crate::client::ui::{Act, Builder, Cx, Screen};

use super::w::{bt, dim, rgb, ta, WHITE};

pub struct CameraMode {}

impl CameraMode {
    pub fn new(_play: &mut PlayCtx, _emotes: Vec<(String, String)>) -> Self {
        CameraMode {}
    }
    /// カメラの位置・視線・上（カメラモードが動かしているとき）
    pub fn camera(&mut self) -> Option<([f64; 3], [f64; 3], [f64; 3])> {
        None
    }
}

impl Screen<PlayCtx> for CameraMode {
    fn build(&mut self, b: &mut Builder<'_>, _p: &mut PlayCtx) {
        dim(b, 0.5);
        ta(b, "カメラモードは準備中です", 0.0, 0.05, 0.03, WHITE, (0.5, 0.5));
        bt(b, "閉じる", 0.0, -0.08, 0.2, 0.05, rgb(0.2, 0.45, 0.3), 0.02, Act::on(|_: &mut CameraMode, cx: &mut Cx<'_, PlayCtx>| cx.close()));
    }
    fn on_key(&mut self, cx: &mut Cx<'_, PlayCtx>, key: &str) -> bool {
        if key == "escape" {
            cx.close();
        }
        true
    }
}
