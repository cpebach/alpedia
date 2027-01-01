//! シナリオの章の一覧（J）：章ごとの状態、その章の始めからやり直す、見たムービーをもう一度見る、セリフの記録。

use serde_json::json;

use crate::client::addon::PlayCtx;
use crate::client::panels::w::{dim, rgb, rgba, ub, ut, GREY};
use crate::client::ui::{Act, Builder, Cx, Screen};
use crate::util::ValExt;

use super::addon::{chapter_saves, restore_chapter};
use super::client::{wrap, StateFn};
use super::flow::Book;

pub struct StoryPanel {
    book: &'static Book,
    state: StateFn,
}

impl StoryPanel {
    pub fn new(book: &'static Book, state: StateFn) -> StoryPanel {
        StoryPanel { book, state }
    }

    fn jump(&mut self, cx: &mut Cx<'_, PlayCtx>, k: usize) {
        cx.app.world.call_addon(self.book.id, "jump", &[json!(k)]);
        cx.close();
    }

    /// 章のオートセーブに戻す：ファイルを戻して、保存せずに読み込み直す
    fn restore(&mut self, cx: &mut Cx<'_, PlayCtx>, k: usize) {
        let w = &mut cx.app.world;
        if let Err(e) = restore_chapter(&w.dir, k) {
            w.message(&format!("戻せません: {e}"));
            return;
        }
        let title = (self.book.script)().chapters.get(k).map_or(String::new(), |c| c.title.clone());
        cx.app.leave = Some(format!("play:{}!nosave|「{title}」の始めに戻しました", w.name));
        cx.close();
    }

    fn replay(&mut self, cx: &mut Cx<'_, PlayCtx>, name: &str) {
        cx.app.world.call_addon(self.book.id, "replay", &[json!(name)]);
        cx.close();
    }
}

impl Screen<PlayCtx> for StoryPanel {
    fn build(&mut self, b: &mut Builder<'_>, app: &mut PlayCtx) {
        let w = &app.world;
        let Some(st) = (self.state)(w) else { return };
        let s = (self.book.script)();
        dim(b, 0.55);
        b.panel(0.0, 0.0, 1.6, 0.94, rgb(0.07, 0.08, 0.11));
        ut(b, self.book.title, -0.77, 0.44, 1.25, (-0.5, 0.5), rgb(1.0, 1.0, 1.0));
        ut(b, "「保存から」：章の始めに自動で保存した所に戻ります（読み込み直し）。「ここから」：その章の始めを作り直します（前の章で済ませることは済んだ状態に）",
           -0.77, 0.385, 0.55, (-0.5, 0.5), GREY);
        let saves = if w.net.is_some() { Default::default() } else { chapter_saves(&w.dir) };
        let cur = if st.b("done", false) { s.chapters.len() } else { st.get("ch").and_then(|v| v.as_u64()).unwrap_or(0) as usize };
        for (k, c) in s.chapters.iter().enumerate() {
            let y = 0.33 - k as f64 * 0.045;
            let mark = if k < cur { "■" } else if k == cur { "▶" } else { "・" };
            let col = if k < cur { rgb(0.5, 0.9, 0.6) } else if k == cur { rgb(1.0, 0.9, 0.4) } else { GREY };
            ut(b, &format!("{mark} {}", c.title), -0.77, y + 0.006, 0.7, (-0.5, 0.0), col);
            ut(b, &c.place, -0.77, y - 0.015, 0.5, (-0.5, 0.0), rgb(0.5, 0.5, 0.5));
            ub(b, "ここから", -0.22, y - 0.004, 0.085, 0.032, rgb(0.22, 0.32, 0.45), 0.55, Act::on(move |p: &mut StoryPanel, cx| p.jump(cx, k)));
            if saves.contains_key(&k) {
                ub(b, "保存から", -0.315, y - 0.004, 0.085, 0.032, rgb(0.25, 0.42, 0.3), 0.55, Act::on(move |p: &mut StoryPanel, cx| p.restore(cx, k)));
            }
        }
        // ムービー（見たものだけ、もう一度見られる）
        ut(b, "ムービー（見たもの）", -0.13, 0.33, 0.75, (-0.5, 0.0), rgb(1.0, 0.85, 0.5));
        let seen_list: Vec<&str> = st["seen"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).collect()).unwrap_or_default();
        let seen: Vec<(&String, &String)> = s.movies.iter().filter(|(n, _)| seen_list.contains(&n.as_str())).collect();
        if seen.is_empty() {
            ut(b, "（まだありません）", -0.13, 0.29, 0.6, (-0.5, 0.0), rgb(0.5, 0.5, 0.5));
        }
        for (k, (n, title)) in seen.into_iter().enumerate() {
            let x = -0.13 + (k % 2) as f64 * 0.22;
            let y = 0.29 - (k / 2) as f64 * 0.042;
            let n = n.clone();
            ub(b, title, x + 0.105, y, 0.21, 0.036, rgb(0.3, 0.26, 0.18), 0.55, Act::on(move |p: &mut StoryPanel, cx| p.replay(cx, &n)));
        }
        // セリフの記録
        ut(b, "セリフの記録", 0.33, 0.33, 0.75, (-0.5, 0.0), rgb(0.45, 0.95, 1.0));
        let t = w.time;
        let lines: Vec<String> = st["log"].as_array().map(|l| {
            let shown: Vec<_> = l.iter().filter(|x| x[3].as_f64().unwrap_or(0.0) <= t).collect();
            // 新しい方から、欄に入る 36 行ぶん
            let mut left = 36;
            let mut v: Vec<String> = shown.iter().rev().map(|x| wrap(&format!("{}：{}", x[1].as_str().unwrap_or(""), x[2].as_str().unwrap_or("")), 27))
                .take_while(|s| {
                    left -= s.matches('\n').count() as i64 + 1;
                    left >= 0
                }).collect();
            v.reverse();
            v
        }).unwrap_or_default();
        let body = if lines.is_empty() { "（まだありません）".to_string() } else { lines.join("\n") };
        ut(b, &body, 0.33, 0.30, 0.55, (-0.5, 0.5), rgb(1.0, 1.0, 1.0));
        ub(b, "閉じる", 0.66, -0.42, 0.16, 0.045, rgb(0.3, 0.3, 0.33), 0.7, Act::on(|_: &mut StoryPanel, cx: &mut Cx<'_, PlayCtx>| cx.close()));
        let _ = rgba;
    }

    fn on_key(&mut self, cx: &mut Cx<'_, PlayCtx>, key: &str) -> bool {
        let menu = cx.app.cfg.get("controls").map_or("j".to_string(), |c| c.s("story_menu", "j").to_string());
        if key == "escape" || key == menu {
            cx.close();
            return true;
        }
        false
    }

    fn on_close(&mut self, _app: &mut PlayCtx) {}
}
