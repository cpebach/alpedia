//! エンドロール。
//!
//! 画面の下から上へ、みんなのその後 → 制作 → 音楽 → お世話になったもの（ロゴ）→ 最後にタイトルロゴ。
//! 後ろでは世界が動き続ける（ロケットは軌道を回っている）。Esc・クリックで最後のタイトルまで飛ばせる。
//! ロゴの絵は mods/story/credits/<名前>.png があればそれを、無ければ名前を文字で出す。
//! 流れる部品は自分の Overlay に作り、根のノードを動かして流す（毎フレーム作り直さない）。


use crate::util::clock::Moment as Instant;
use crate::client::addon::PlayCtx;
use crate::client::gfx::{Gfx, Rgba};
use crate::client::sound;
use crate::client::ui::{half_width, Builder, Cx, OvId, Overlay, Screen, Txt};

use super::client::{wrap, Playing};
use super::flow::Book;

/// 1 秒に流れる高さ（画面の高さ = 1）
const SPEED: f64 = 0.075;
/// タイトルロゴを出しておく秒数
const TITLE_HOLD: f64 = 6.0;
/// 画面の重なりのすぐ下（HUD より上）
const BIN: i32 = 900_000;

const GOLD: Rgba = [1.0, 0.85, 0.45, 1.0];
const CYAN: Rgba = [0.5, 0.95, 1.0, 1.0];
const GRAY: Rgba = [0.8, 0.82, 0.86, 1.0];
const WHITE: Rgba = [1.0, 1.0, 1.0, 1.0];

pub struct CreditsRoll {
    book: &'static Book,
    playing: Playing,
    bg: Overlay,
    bg_id: OvId,
    roll: Overlay,
    title: Overlay,
    titles: Vec<(OvId, String, Rgba)>,
    hint: Option<OvId>,
    y: f64,
    end_y: f64,
    title_t: Option<Instant>,
    done: bool,
}

impl CreditsRoll {
    pub fn new(gfx: &mut Gfx, book: &'static Book, playing: Playing) -> CreditsRoll {
        let s = (book.script)();
        let mut bg = Overlay::new(gfx, BIN);
        let hw = half_width(gfx) + 0.1;
        let bg_id = bg.panel(gfx, [-hw, -0.6, hw, 0.6], [0.0, 0.0, 0.0, 0.62]);
        let mut roll = Overlay::new(gfx, BIN + 100);
        let mut y = 0.0;
        let mut text = |gfx: &mut Gfx, roll: &mut Overlay, t: &str, sc: f64, col: Rgba, x: f64, y: f64| {
            roll.label(gfx, t, x, y, Txt::scale(sc).origin(0.0, 0.5).color(col));
        };
        text(gfx, &mut roll, book.title, 1.6, GOLD, 0.0, y);
        y -= 0.12;
        text(gfx, &mut roll, "―― それから ――", 1.0, CYAN, 0.0, y);
        y -= 0.12;
        for (who, after) in &s.credits_after {
            text(gfx, &mut roll, who, 1.05, GOLD, 0.0, y);
            y -= 0.05;
            let body = wrap(after, 30);
            text(gfx, &mut roll, &body, 0.8, GRAY, 0.0, y);
            y -= 0.04 + 0.034 * (body.matches('\n').count() + 1) as f64 + 0.05;
        }
        y -= 0.1;
        text(gfx, &mut roll, "―― 制作 ――", 1.0, CYAN, 0.0, y);
        y -= 0.1;
        for (role, name) in &s.credits_staff {
            text(gfx, &mut roll, role, 0.75, GRAY, 0.0, y);
            y -= 0.045;
            text(gfx, &mut roll, name, 1.05, WHITE, 0.0, y);
            y -= 0.1;
        }
        y -= 0.08;
        // 音楽：BGM の MOD（mods/bgm）に入っていて、このシナリオで流した曲
        let lib = sound::library();
        let mut used: Vec<String> = vec![];
        let keys = s.bgm_chapters.values().chain(s.bgm_movies.values()).chain(std::iter::once(&s.bgm_credits));
        for (k, _) in keys {
            if let Some(tr) = lib.get(k) {
                if !used.contains(&tr.title) {
                    used.push(tr.title.clone());
                }
            }
        }
        if !used.is_empty() {
            text(gfx, &mut roll, "―― 音楽 ――", 1.0, CYAN, 0.0, y);
            y -= 0.1;
            for t in &used {
                text(gfx, &mut roll, t, 0.78, GRAY, 0.0, y);
                y -= 0.05;
            }
            y -= 0.1;
        }
        text(gfx, &mut roll, "―― お世話になったもの ――", 1.0, CYAN, 0.0, y);
        y -= 0.11;
        let logo_dir = crate::util::paths::mods().join("story").join("credits");
        for row in s.credits_thanks.chunks(3) {
            for (j, (logo, name, note)) in row.iter().enumerate() {
                let x = (j as f64 - (row.len() as f64 - 1.0) / 2.0) * 0.42;
                let img = logo_dir.join(format!("{logo}.png"));
                let mut shown = false;
                if img.exists() {
                    if let (Some(tex), Ok((iw, ih))) = (gfx.tex(&img.to_string_lossy(), false), image::image_dimensions(&img)) {
                        let h = 0.09;
                        let w = (h * iw as f64 / ih.max(1) as f64).min(0.36);
                        roll.image(gfx, tex, [x - w / 2.0, y - h, x + w / 2.0, y], WHITE);
                        shown = true;
                    } else {
                        log::warn!(target: "credits", "ロゴを読めません: {}", img.display());
                    }
                }
                if !shown {
                    text(gfx, &mut roll, name, 1.5, WHITE, x, y - 0.02);
                }
                text(gfx, &mut roll, note, 0.62, GRAY, x, y - 0.105);
            }
            y -= 0.2;
        }
        y -= 0.1;
        text(gfx, &mut roll, "そして、遊んでくれたあなたへ。", 1.0, GOLD, 0.0, y);
        y -= 0.1;
        let height = -y;
        let start = -0.62; // 画面の下から出てくる
        gfx.set_pos(roll.root, [0.0, start, 0.0]);
        // 最後のタイトル（流れ終わったら出す）
        let mut title = Overlay::new(gfx, BIN + 50);
        let mut titles = vec![];
        for (t, py, sc, col) in [("Alpedia", 0.06, 5.0, WHITE), (book.title, -0.06, 1.6, GOLD), ("Thank you for playing!", -0.15, 1.0, [0.8, 0.9, 1.0, 1.0])] {
            let mut c0 = col;
            c0[3] = 0.0;
            let id = title.label(gfx, t, 0.0, py, Txt::scale(sc).origin(0.0, 0.0).color(c0));
            titles.push((id, t.to_string(), col));
        }
        title.show_all(gfx, false);
        let hint = Some(bg.label(gfx, "Esc・クリックで飛ばす", half_width(gfx) - 0.03, -0.48, Txt::scale(0.6).origin(0.5, -0.5).color([1.0, 1.0, 1.0, 0.35])));
        CreditsRoll { book, playing, bg, bg_id, roll, title, titles, hint, y: start, end_y: height + 0.55, title_t: None, done: false }
    }

    fn skip(&mut self, cx: &mut Cx<'_, PlayCtx>) {
        match self.title_t {
            None => self.show_title(cx.gfx),
            Some(t) if t.elapsed().as_secs_f64() > 1.0 => self.finish(cx),
            _ => {}
        }
    }

    fn show_title(&mut self, gfx: &mut Gfx) {
        self.roll.show_all(gfx, false);
        self.title.show_all(gfx, true);
        self.title_t = Some(Instant::now());
        if let Some(h) = self.hint.take() {
            self.bg.remove(gfx, h);
        }
    }

    fn finish(&mut self, cx: &mut Cx<'_, PlayCtx>) {
        if self.done {
            return;
        }
        self.done = true;
        self.roll.destroy(cx.gfx);
        self.title.destroy(cx.gfx);
        self.bg.destroy(cx.gfx);
        cx.close();
    }
}

impl Screen<PlayCtx> for CreditsRoll {
    fn build(&mut self, _b: &mut Builder<'_>, _app: &mut PlayCtx) {}

    fn update(&mut self, cx: &mut Cx<'_, PlayCtx>, dt: f64) {
        if self.done {
            return;
        }
        let Some(t0) = self.title_t else {
            self.y += SPEED * dt.min(0.1);
            cx.gfx.set_pos(self.roll.root, [0.0, self.y, 0.0]);
            if self.y >= self.end_y {
                self.show_title(cx.gfx);
            }
            return;
        };
        let el = t0.elapsed().as_secs_f64();
        let a = (el / 2.0).min(1.0);
        for (k, (id, s, col)) in self.titles.iter().enumerate() {
            let mut c = *col;
            c[3] = if k == 2 { ((el - 1.2) / 1.5).clamp(0.0, 1.0) } else { a } as f32;
            self.title.set_text_color(cx.gfx, *id, s, c);
        }
        self.bg.set_color(cx.gfx, self.bg_id, [0.0, 0.0, 0.0, (0.62 + 0.38 * a) as f32]);
        if el > TITLE_HOLD {
            self.finish(cx);
        }
    }

    fn on_key(&mut self, cx: &mut Cx<'_, PlayCtx>, key: &str) -> bool {
        if matches!(key, "escape" | "space" | "enter") {
            self.skip(cx);
        }
        true
    }

    fn on_click_empty(&mut self, cx: &mut Cx<'_, PlayCtx>, _x: f64, _y: f64, button: i64) -> bool {
        if button == 0 {
            self.skip(cx);
        }
        true
    }

    fn on_close(&mut self, app: &mut PlayCtx) {
        *self.playing.borrow_mut() = None;
        app.world.call_addon(self.book.id, "credits_done", &[]);
        app.leave = Some(format!("menu|{} クリア！ 遊んでくれてありがとう", self.book.title));
    }
}
