//! 操縦席のホットバーの画面（座っている間に I。A-27。前の seat_screen.py）。
//!
//! その構築物の機能ブロック（と、同じ向きの推進機のまとめ・次の段の切り離し）を、下の 9 個の欄に入れる。
//! 座っている間は数字キーで欄の機能ブロックを動かす（Space Engineers のツールバーのように）。
//! 中身の一覧・欄の読み書き・動かす処理はワールド（seat_bar_items / seat_bar / seat_bar_set / seat_bar_use）。

use crate::client::addon::PlayCtx;
use crate::client::icons;
use crate::client::ui::draw::{centered, inside};
use crate::client::ui::{Act, Btn, Builder, Cx, Screen};
use crate::util::{Val, ValExt};

use super::short;
use super::w::{bt, quad, rgb, rgba, t, ta, GREY, WHITE};

const SLOTS: usize = 9;
const COLS: usize = 3;
const ROWS: usize = 9;

/// 操縦席のホットバーの画面
pub struct SeatBar {
    /// 持ち上げている欄の中身
    held: Option<Val>,
    page: usize,
    /// 一覧の枠（四角, 中身）
    cells: Vec<([f64; 4], Val)>,
    mouse: (f64, f64),
}

impl Default for SeatBar {
    fn default() -> Self {
        Self::new()
    }
}

impl SeatBar {
    pub fn new() -> Self {
        SeatBar { held: None, page: 0, cells: vec![], mouse: (0.0, 0.0) }
    }

    fn buttons(b: &mut Builder<'_>) {
        bt(b, "全部外す", -0.2, -0.435, 0.2, 0.038, rgb(0.3, 0.3, 0.33), 0.017, on(|s, p| {
            for k in 0..SLOTS {
                p.world.seat_bar_set(k, Val::Null, None);
            }
            s.held = None;
        }));
        bt(b, "閉じる", 0.2, -0.435, 0.26, 0.038, rgb(0.2, 0.45, 0.3), 0.017, Act::on(|_: &mut SeatBar, cx: &mut Cx<'_, PlayCtx>| cx.close()));
    }

    fn click_slot(&mut self, p: &mut PlayCtx, k: usize) {
        let Some(bar) = p.world.seat_bar(None) else { return };
        match self.held.take() {
            None => {
                if let Some(e) = bar.get(k).filter(|e| !e.is_null()) {
                    self.held = Some(e.clone()); // 持ち上げて動かす
                    p.world.seat_bar_set(k, Val::Null, None);
                }
            }
            Some(h) => {
                p.world.seat_bar_set(k, h, None);
            }
        }
    }
}

fn on(f: impl Fn(&mut SeatBar, &mut PlayCtx) + 'static) -> Act {
    Act::on(move |s: &mut SeatBar, cx: &mut Cx<'_, PlayCtx>| {
        f(s, cx.app);
        cx.rebuild();
    })
}

fn same(a: &Val, b: &Val) -> bool {
    a.get("cells") == b.get("cells") && a.get("kind") == b.get("kind")
}

impl Screen<PlayCtx> for SeatBar {
    fn build(&mut self, b: &mut Builder<'_>, p: &mut PlayCtx) {
        let reg = p.world.registry.clone();
        let hw = b.half_width() + 0.1;
        b.button("", 0.0, 0.0, hw * 2.0, 1.2, Btn::new().color(rgba(0.0, 0.0, 0.0, 0.55)).right(on(|s, _| s.held = None)), on(|s, _| s.held = None));
        quad(b, -0.68, 0.46, 0.68, -0.46, crate::client::ui::color::PANEL);
        let seat = p.world.local_player().seated.clone();
        let cname = seat.and_then(|(cid, _)| p.world.constructs.get(&cid).map(|c| c.name.clone())).unwrap_or_default();
        t(b, &format!("操縦席のホットバー  {cname}"), -0.65, 0.44, 0.03, WHITE);
        t(b, "機能ブロックをクリックで持ち上げ → 下の欄をクリックで入れる（マウスを合わせて 1〜9 キーでも）。右クリックで外す。\n\
              座っている間は数字キーで動かす：推進機は噴射の ON/OFF、アクチュエーターは設定した動作、ほかは E と同じ",
          -0.65, 0.395, 0.0155, GREY);
        let items = p.world.seat_bar_items(None);
        let Some(bar) = p.world.seat_bar(None) else {
            t(b, "操縦席に座っていません", -0.65, 0.2, 0.024, WHITE);
            Self::buttons(b);
            return;
        };
        let per = COLS * ROWS;
        let pages = items.len().div_ceil(per).max(1);
        self.page = self.page.min(pages - 1);
        let (cw, ch) = (0.43, 0.052);
        let (x0, y0) = (-0.65 + cw / 2.0, 0.30);
        if items.is_empty() {
            t(b, "この構築物には、ホットバーで動かせる機能ブロックがありません", -0.65, 0.25, 0.022, GREY);
        }
        self.cells.clear();
        for (k, e) in items.iter().skip(self.page * per).take(per).enumerate() {
            let x = x0 + (k % COLS) as f64 * (cw + 0.01);
            let y = y0 - (k / COLS) as f64 * (ch + 0.008);
            let held = self.held.as_ref().map_or(false, |h| same(h, e));
            let col = if held { rgb(0.55, 0.45, 0.15) } else if e.s("kind", "") != "dev" { rgb(0.2, 0.3, 0.42) } else { rgb(0.15, 0.17, 0.22) };
            let e2 = e.clone();
            b.button("", x, y, cw, ch, Btn::new().color(col), on(move |s, _| s.held = Some(e2.clone())));
            self.cells.push((centered(x, y, cw, ch), e.clone()));
            if let Some(tex) = icons::item_texture(b.gfx, &reg, "device", e.s("def", ""), 64) {
                b.image(tex, x - cw / 2.0 + 0.03, y, 0.042, 0.042, 1.0);
            }
            ta(b, &short(e.s("label", ""), 22), x - cw / 2.0 + 0.06, y, 0.017, WHITE, (0.0, 0.5));
        }
        if pages > 1 {
            bt(b, "◀", 0.44, 0.44, 0.05, 0.04, rgb(0.22, 0.32, 0.45), 0.022, on(|s, _| s.page = s.page.saturating_sub(1)));
            ta(b, &format!("{}/{}", self.page + 1, pages), 0.51, 0.44, 0.018, WHITE, (0.5, 0.5));
            bt(b, "▶", 0.58, 0.44, 0.05, 0.04, rgb(0.22, 0.32, 0.45), 0.022, on(|s, _| s.page += 1));
        }
        // 欄
        let sw = 0.11;
        for k in 0..SLOTS {
            let x = (k as f64 - (SLOTS - 1) as f64 / 2.0) * (sw + 0.012);
            let y = -0.355;
            let e = bar.get(k).cloned().unwrap_or(Val::Null);
            b.button("", x, y, sw, sw, Btn::new().color(rgb(0.16, 0.18, 0.23)).right(on(move |_, p| {
                p.world.seat_bar_set(k, Val::Null, None);
            })), on(move |s, p| s.click_slot(p, k)));
            t(b, &(k + 1).to_string(), x - sw / 2.0 + 0.006, y + sw / 2.0 - 0.004, 0.015, WHITE);
            if !e.is_null() {
                if let Some(tex) = icons::item_texture(b.gfx, &reg, "device", e.s("def", ""), 64) {
                    b.image(tex, x, y + 0.012, sw * 0.6, sw * 0.6, 1.0);
                }
                ta(b, &short(e.s("label", ""), 8), x, y - sw / 2.0 + 0.016, 0.0125, WHITE, (0.5, 0.5));
                if let Some(st) = p.world.seat_bar_state(&e, None).filter(|s| !s.is_empty()) {
                    ta(b, &st, x + sw / 2.0 - 0.006, y + sw / 2.0 - 0.004, 0.0125, [0.6, 1.0, 0.6, 1.0], (1.0, 0.0));
                }
            }
        }
        if let Some(h) = &self.held {
            t(b, &format!("持ち上げ中：{}", h.s("label", "")), -0.65, -0.275, 0.017, [1.0, 0.85, 0.4, 1.0]);
        }
        Self::buttons(b);
    }

    fn on_move(&mut self, _cx: &mut Cx<'_, PlayCtx>, x: f64, y: f64) {
        self.mouse = (x, y);
    }

    fn on_key(&mut self, cx: &mut Cx<'_, PlayCtx>, key: &str) -> bool {
        // 閉じるのはボタンだけ（A-43）
        if key.chars().count() == 1 && "123456789".contains(key) {
            let (x, y) = self.mouse;
            let e = self.cells.iter().find(|(r, _)| inside(*r, x, y)).map(|(_, e)| e.clone()).or_else(|| self.held.clone());
            if let Some(e) = e.filter(|e| e.get("label").is_some()) {
                cx.app.world.seat_bar_set(key.parse::<usize>().unwrap_or(1) - 1, e, None);
                self.held = None;
                cx.rebuild();
            }
        }
        true
    }
}
