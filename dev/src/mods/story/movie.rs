//! ムービーをゲームの中で流す。
//!
//! 映像は media::VideoStream（H.264 を読み解く）で 1 コマずつテクスチャへ、音は media::decode_audio で全部読み解いて鳴らす。
//! 画面いっぱいに黒い背景と映像。Esc・Space・Enter・クリックで飛ばせる。流している間、世界の時間は止める
//! （遊ぶ画面が PlayCtx::hold を見る。マルチプレイ中は止めない）。読めないときは、名前だけ出してすぐ終わる。

use std::path::PathBuf;

use serde_json::json;

use crate::util::clock::Moment as Instant;
use crate::client::addon::PlayCtx;
use crate::client::panels::w::{rgba, ta, GREY};
use crate::client::sound;
use crate::client::ui::{Builder, Cx, Screen, TextId, Txt};
use crate::media::{self, VideoStream};

use super::client::Playing;
use super::flow::Book;

const MAX_W: u32 = 1280;

pub fn movie_path(mod_id: &str, name: &str) -> PathBuf {
    crate::util::paths::mods().join(mod_id).join("movies").join(format!("{name}.mp4"))
}

pub struct MoviePlayer {
    book: &'static Book,
    name: String,
    title: String,
    playing: Playing,
    video: Option<VideoStream>,
    tex: Option<usize>,
    size: (u32, u32),
    aspect: f64,
    error: Option<String>,
    audio: Option<usize>,
    length: f64,
    t0: Instant,
    started: bool,
    hint: Option<TextId>,
    dimmed: bool,
    done: bool,
}

impl MoviePlayer {
    pub fn new(book: &'static Book, name: &str, playing: Playing) -> MoviePlayer {
        let title = (book.script)().movies.get(name).cloned().unwrap_or_else(|| name.to_string());
        MoviePlayer { book, name: name.into(), title, playing, video: None, tex: None, size: (2, 2), aspect: 16.0 / 9.0, error: None, audio: None,
                      length: 2.5, t0: Instant::now(), started: false, hint: None, dimmed: false, done: false }
    }

    /// 開く：映像・音を読む（読めなければ題名だけ）
    fn open(&mut self, gfx: &mut crate::client::gfx::Gfx) {
        sound::set_override((self.book.script)().bgm_movies.get(&self.name).cloned());
        let path = movie_path(self.book.id, &self.name);
        let res = if path.exists() { VideoStream::open(&path, MAX_W, 8) } else { Err(format!("ファイルがありません: {}", path.display())) };
        match res {
            Ok(v) => {
                self.size = (v.width, v.height);
                self.aspect = v.src_width as f64 / v.src_height.max(1) as f64;
                self.length = v.duration;
                self.tex = gfx.tex_rgba(v.width, v.height, &vec![0u8; (v.width * v.height * 4) as usize], false);
                self.video = Some(v);
                match media::decode_audio(&path) {
                    Ok(Some(pcm)) => {
                        self.audio = sound::with(|s| s.load_pcm(pcm.samples, pcm.channels, pcm.rate));
                    }
                    Ok(None) => {}
                    Err(e) => log::warn!(target: "movie", "ムービーの音を鳴らせません: {e}"),
                }
            }
            Err(e) => {
                log::warn!(target: "movie", "ムービー {} を流せません: {e}", self.name);
                self.error = Some(e);
                self.length = 2.5;
            }
        }
        self.t0 = Instant::now();
        if let Some(id) = self.audio {
            sound::with(|s| s.play(id, 0.0));
        }
    }

    fn finish(&mut self, cx: &mut Cx<'_, PlayCtx>) {
        if self.done {
            return;
        }
        self.done = true;
        cx.close();
    }
}

impl Screen<PlayCtx> for MoviePlayer {
    fn build(&mut self, b: &mut Builder<'_>, app: &mut PlayCtx) {
        app.hold = true;
        if !self.started {
            self.started = true;
            self.open(b.gfx);
        }
        let hw = b.half_width() + 0.1;
        b.rect([-hw, -0.6, hw, 0.6], [0.0, 0.0, 0.0, 1.0]);
        if let Some(tex) = self.tex {
            let w = (b.half_width() * 2.0).min(self.aspect);
            let h = w / self.aspect;
            b.image(tex, 0.0, 0.0, w, h, 1.0);
        } else {
            let e = self.error.clone().unwrap_or_default();
            ta(b, &format!("ムービー「{}」\n（再生できません：{e}）", self.title), 0.0, 0.0, 0.04, GREY, (0.5, 0.5));
        }
        let x = b.half_width() - 0.02;
        let c = if self.dimmed { rgba(1.0, 1.0, 1.0, 0.22) } else { rgba(1.0, 1.0, 1.0, 0.5) };
        self.hint = Some(b.text(&format!("{}　　Esc・クリックで飛ばす", self.title), x, -0.48, Txt::new(0.02).color(c).anchor(1.0, 1.0).align(2)));
    }

    fn update(&mut self, cx: &mut Cx<'_, PlayCtx>, _dt: f64) {
        if self.done {
            return;
        }
        let t = self.t0.elapsed().as_secs_f64();
        if let (Some(v), Some(tex)) = (self.video.as_mut(), self.tex) {
            if let Some(fr) = v.frame_at(t) {
                cx.gfx.tex_update(tex, self.size.0, self.size.1, &fr.rgba);
            }
            if v.ended && t > 0.5 {
                self.length = self.length.min(t).max(0.0);
            }
            if let Some(e) = v.error.take() {
                log::warn!(target: "movie", "ムービーの 1 コマを読めません: {e}");
            }
        }
        if t > self.length + 0.3 {
            self.finish(cx);
            return;
        }
        if t > 3.0 && !self.dimmed {
            self.dimmed = true;
            cx.rebuild();
        }
    }

    fn on_key(&mut self, cx: &mut Cx<'_, PlayCtx>, key: &str) -> bool {
        if matches!(key, "escape" | "space" | "enter") {
            self.finish(cx);
        }
        true
    }

    fn on_click_empty(&mut self, cx: &mut Cx<'_, PlayCtx>, _x: f64, _y: f64, button: i64) -> bool {
        if button == 0 {
            self.finish(cx);
        }
        true
    }

    fn on_close(&mut self, app: &mut PlayCtx) {
        app.hold = false;
        sound::set_override(None);
        if let Some(id) = self.audio.take() {
            sound::with(|s| {
                s.stop(id);
                s.unload(id); // 読み解いた音は大きいので捨てる
            });
        }
        self.video = None;
        *self.playing.borrow_mut() = None;
        app.world.call_addon(self.book.id, "movie_done", &[json!(self.name)]);
    }
}
