//! 物語の中で選ぶ欄（第12章のあと、ネムリの前で）。選ぶまで閉じない（Esc でも閉じない）。元の choice.py。

use serde_json::json;

use crate::client::addon::PlayCtx;
use crate::client::panels::w::{dim, rgb, ub, ut, GREY, WHITE};
use crate::client::ui::{Act, Builder, Cx, Screen};

use super::client::{wrap, Playing};
use super::script::script;

pub struct ChoicePanel {
    playing: Playing,
}

impl ChoicePanel {
    pub fn new(playing: Playing) -> ChoicePanel {
        ChoicePanel { playing }
    }

    fn choose(&mut self, cx: &mut Cx<'_, PlayCtx>, key: &str) {
        cx.app.world.call_addon("story", "choose", &[json!(key)]);
        cx.close();
    }
}

impl Screen<PlayCtx> for ChoicePanel {
    fn build(&mut self, b: &mut Builder<'_>, _app: &mut PlayCtx) {
        let c = &script().choice;
        dim(b, 0.7);
        b.panel(0.0, 0.02, 1.1, 0.46, rgb(0.06, 0.07, 0.1));
        ut(b, &wrap(&c.title, 26), 0.0, 0.16, 1.05, (0.0, 0.0), WHITE);
        ut(b, "どうする？", 0.0, 0.065, 0.75, (0.0, 0.0), GREY);
        for (k, (key, label, _)) in c.options.iter().enumerate() {
            let col = if key == "shoot" { rgb(0.45, 0.22, 0.22) } else { rgb(0.22, 0.38, 0.55) };
            let key = key.clone();
            ub(b, label, 0.0, -0.02 - k as f64 * 0.085, 0.62, 0.065, col, 0.85, Act::on(move |p: &mut ChoicePanel, cx| p.choose(cx, &key)));
        }
    }

    /// 選ぶまで閉じない（キーは全部ここで止める）
    fn on_key(&mut self, _cx: &mut Cx<'_, PlayCtx>, _key: &str) -> bool {
        true
    }

    fn on_close(&mut self, _app: &mut PlayCtx) {
        *self.playing.borrow_mut() = None;
    }
}
