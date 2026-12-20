//! 複数行の文字の編集の画面（ゲームの中でスクリプトを書く。コンピューターの画面の「ゲームの中で編集」）。
//!
//! - 文字の入力・Enter（字下げをそろえる）・Tab（空白 4 つ）・BS・Delete・矢印・Home/End・PageUp/PageDown
//! - Shift＋移動で選ぶ、マウスのドラッグでも選べる。Ctrl+A 全部
//! - Ctrl+C コピー（選んでいなければその行）・Ctrl+X 切り取り・Ctrl+V 貼り付け（Windows のクリップボード）
//! - Ctrl+S 保存（保存の仕方は開く側が決める）。Esc で閉じる（未保存ならもう一度）

use std::path::PathBuf;

use crate::client::addon::PlayCtx;
use crate::client::ui::{color, Act, Builder, Cx, Screen, Txt};

use super::clip;
use super::w::{rgb, rgba, ub, ut, GREY};

/// 保存の仕方：(遊ぶ画面の中身, 中身) → 知らせの文
pub type SaveFn = Box<dyn Fn(&mut PlayCtx, &str) -> String>;

const LH: f64 = 0.027;
const SIZE: f64 = 0.0215;
const TOP: f64 = 0.4;
const BOTTOM: f64 = -0.39;

/// 文字の編集の画面
pub struct TextEditor {
    title: String,
    lines: Vec<Vec<char>>,
    /// カーソル（行, 文字）
    cur: (usize, usize),
    /// 選び始め（None は選んでいない）
    anchor: Option<(usize, usize)>,
    scroll: usize,
    dirty: bool,
    close_warned: bool,
    status: String,
    status_t: f64,
    ctrl: bool,
    shift: bool,
    dragging: bool,
    err_line: Option<usize>,
    save: SaveFn,
    /// 文字の欄の左端・行番号の幅（作るときに決める）
    x0: f64,
    x1: f64,
}

impl TextEditor {
    /// title：上に出す名前。text：最初の中身。err_line：印を付ける行（1 から）
    pub fn new(title: &str, text: &str, err_line: Option<usize>, save: SaveFn) -> Self {
        let lines: Vec<Vec<char>> = text.replace("\r\n", "\n").replace('\t', "    ").split('\n').map(|l| l.chars().collect()).collect();
        TextEditor { title: title.to_string(), lines, cur: (0, 0), anchor: None, scroll: 0, dirty: false, close_warned: false, status: String::new(),
                     status_t: 0.0, ctrl: false, shift: false, dragging: false, err_line, save, x0: -0.8, x1: 0.8 }
    }

    /// ファイルを開く（無ければ空）
    pub fn open_file(title: &str, path: &PathBuf, err_line: Option<usize>, save: SaveFn) -> Self {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        Self::new(title, &text, err_line, save)
    }

    pub fn text(&self) -> String {
        self.lines.iter().map(|l| l.iter().collect::<String>()).collect::<Vec<_>>().join("\n")
    }

    fn visible(&self) -> usize {
        ((TOP - BOTTOM) / LH).floor() as usize
    }

    fn set_status(&mut self, s: &str) {
        self.status = s.to_string();
        self.status_t = 0.0;
    }

    fn sel(&self) -> Option<((usize, usize), (usize, usize))> {
        let a = self.anchor?;
        if a == self.cur {
            return None;
        }
        Some(if a < self.cur { (a, self.cur) } else { (self.cur, a) })
    }

    fn sel_text(&self) -> Option<String> {
        let (a, b) = self.sel()?;
        let mut out = String::new();
        for r in a.0..=b.0 {
            let l = &self.lines[r];
            let s = if r == a.0 { a.1 } else { 0 };
            let e = if r == b.0 { b.1 } else { l.len() };
            out.extend(&l[s.min(l.len())..e.min(l.len())]);
            if r != b.0 {
                out.push('\n');
            }
        }
        Some(out)
    }

    fn delete_sel(&mut self) -> bool {
        let Some((a, b)) = self.sel() else {
            self.anchor = None;
            return false;
        };
        let tail: Vec<char> = self.lines[b.0][b.1.min(self.lines[b.0].len())..].to_vec();
        self.lines[a.0].truncate(a.1);
        self.lines[a.0].extend(tail);
        self.lines.drain(a.0 + 1..=b.0);
        self.cur = a;
        self.anchor = None;
        self.dirty = true;
        true
    }

    fn insert(&mut self, s: &str) {
        self.delete_sel();
        for (k, part) in s.replace("\r\n", "\n").replace('\t', "    ").split('\n').enumerate() {
            if k > 0 {
                let (r, c) = self.cur;
                let rest = self.lines[r].split_off(c);
                self.lines.insert(r + 1, rest);
                self.cur = (r + 1, 0);
            }
            let (r, c) = self.cur;
            let chars: Vec<char> = part.chars().filter(|ch| !ch.is_control()).collect();
            let n = chars.len();
            self.lines[r].splice(c..c, chars);
            self.cur.1 = c + n;
        }
        self.dirty = true;
    }

    fn newline(&mut self) {
        self.delete_sel();
        let (r, _) = self.cur;
        let mut indent: usize = self.lines[r].iter().take_while(|c| **c == ' ').count();
        if self.lines[r][..self.cur.1].iter().collect::<String>().trim_end().ends_with(':') {
            indent += 4;
        }
        self.insert(&format!("\n{}", " ".repeat(indent)));
    }

    fn backspace(&mut self) {
        if self.delete_sel() {
            return;
        }
        let (r, c) = self.cur;
        if c > 0 {
            // 字下げの中なら 4 つずつ消す
            let n = if self.lines[r][..c].iter().all(|ch| *ch == ' ') && c % 4 == 0 { 4 } else { 1 };
            self.lines[r].drain(c - n..c);
            self.cur.1 = c - n;
        } else if r > 0 {
            let l = self.lines.remove(r);
            self.cur = (r - 1, self.lines[r - 1].len());
            self.lines[r - 1].extend(l);
        }
        self.dirty = true;
    }

    fn delete(&mut self) {
        if self.delete_sel() {
            return;
        }
        let (r, c) = self.cur;
        if c < self.lines[r].len() {
            self.lines[r].remove(c);
        } else if r + 1 < self.lines.len() {
            let l = self.lines.remove(r + 1);
            self.lines[r].extend(l);
        }
        self.dirty = true;
    }

    fn move_to(&mut self, r: usize, c: usize) {
        if self.shift {
            if self.anchor.is_none() {
                self.anchor = Some(self.cur);
            }
        } else {
            self.anchor = None;
        }
        let r = r.min(self.lines.len() - 1);
        self.cur = (r, c.min(self.lines[r].len()));
    }

    fn keep_visible(&mut self) {
        let v = self.visible();
        if self.cur.0 < self.scroll {
            self.scroll = self.cur.0;
        } else if self.cur.0 >= self.scroll + v {
            self.scroll = self.cur.0 + 1 - v;
        }
    }

    fn do_save(&mut self, cx: &mut Cx<'_, PlayCtx>) {
        let text = self.text();
        let msg = (self.save)(cx.app, &text);
        self.dirty = false;
        self.close_warned = false;
        self.set_status(&msg);
    }

    fn copy(&mut self, cut: bool) {
        let s = match self.sel_text() {
            Some(s) => s,
            None => {
                let l: String = self.lines[self.cur.0].iter().collect();
                format!("{l}\n")
            }
        };
        if clip::set(&s) {
            if cut {
                if self.sel().is_some() {
                    self.delete_sel();
                } else if self.lines.len() > 1 {
                    self.lines.remove(self.cur.0);
                    self.move_to(self.cur.0, self.cur.1);
                } else {
                    self.lines[0].clear();
                    self.cur = (0, 0);
                }
                self.dirty = true;
            }
            self.set_status(if cut { "切り取りました" } else { "コピーしました" });
        } else {
            self.set_status("クリップボードを使えません");
        }
    }

    /// 画面の位置 → (行, 文字)
    fn pos_at(&self, gfx: &crate::client::gfx::Gfx, x: f64, y: f64) -> (usize, usize) {
        let row = ((TOP - y) / LH).floor().max(0.0) as usize + self.scroll;
        let row = row.min(self.lines.len() - 1);
        let line = &self.lines[row];
        let mut best = (line.len(), f64::INFINITY);
        let mut s = String::new();
        for c in 0..=line.len() {
            let w = gfx.text_width(&s, SIZE as f32).unwrap_or(0.0) as f64;
            let d = (self.x0 + w - x).abs();
            if d < best.1 {
                best = (c, d);
            }
            if c < line.len() {
                s.push(line[c]);
            }
        }
        (row, best.0)
    }

    fn try_close(&mut self, cx: &mut Cx<'_, PlayCtx>) {
        if self.dirty && !self.close_warned {
            self.close_warned = true;
            self.set_status("未保存の変更があります。保存しないで閉じるには、もう一度押してください");
            cx.rebuild();
            return;
        }
        cx.close();
    }
}

impl Screen<PlayCtx> for TextEditor {
    fn build(&mut self, b: &mut Builder<'_>, _play: &mut PlayCtx) {
        let hw = b.half_width();
        b.rect([-hw - 0.1, -0.6, hw + 0.1, 0.6], rgba(0.02, 0.03, 0.05, 0.97));
        let mark = if self.dirty { "  ●（未保存）" } else { "" };
        ut(b, &format!("{}{}", self.title, mark), -hw + 0.04, 0.475, 1.0, (-0.5, 0.5), color::WHITE);
        ub(b, "保存", hw - 0.47, 0.455, 0.14, 0.042, rgb(0.2, 0.5, 0.3), 0.75, Act::on(|s: &mut TextEditor, cx: &mut Cx<'_, PlayCtx>| {
            s.do_save(cx);
            cx.rebuild();
        }));
        ub(b, "保存して閉じる", hw - 0.28, 0.455, 0.22, 0.042, rgb(0.2, 0.45, 0.3), 0.75, Act::on(|s: &mut TextEditor, cx: &mut Cx<'_, PlayCtx>| {
            s.do_save(cx);
            cx.close();
        }));
        ub(b, "閉じる", hw - 0.09, 0.455, 0.14, 0.042, color::QUIET, 0.75, Act::on(|s: &mut TextEditor, cx: &mut Cx<'_, PlayCtx>| s.try_close(cx)));
        // 文字の欄
        let gx0 = -hw + 0.04;
        self.x0 = gx0 + 0.07;
        self.x1 = hw - 0.04;
        b.rect([gx0, BOTTOM - 0.005, self.x1, TOP + 0.005], rgba(0.06, 0.07, 0.1, 1.0));
        let v = self.visible();
        self.scroll = self.scroll.min(self.lines.len().saturating_sub(1));
        let sel = self.sel();
        for (k, r) in (self.scroll..self.lines.len()).take(v).enumerate() {
            let y = TOP - k as f64 * LH;
            if self.err_line == Some(r + 1) {
                b.rect([gx0, y - LH, self.x1, y], rgba(0.45, 0.12, 0.1, 0.6));
            } else if r == self.cur.0 {
                b.rect([gx0, y - LH, self.x1, y], rgba(1.0, 1.0, 1.0, 0.05));
            }
            let line: String = self.lines[r].iter().collect();
            if let Some((a, bb)) = sel {
                if r >= a.0 && r <= bb.0 {
                    let s = if r == a.0 { a.1 } else { 0 };
                    let e = if r == bb.0 { bb.1 } else { self.lines[r].len() };
                    let w0 = b.gfx.text_width(&self.lines[r][..s].iter().collect::<String>(), SIZE as f32).unwrap_or(0.0) as f64;
                    let w1 = b.gfx.text_width(&self.lines[r][..e.min(self.lines[r].len())].iter().collect::<String>(), SIZE as f32).unwrap_or(0.0) as f64;
                    let w1 = if r != bb.0 { w1 + 0.008 } else { w1 };
                    b.rect([self.x0 + w0, y - LH, self.x0 + w1, y], rgba(0.25, 0.45, 0.8, 0.55));
                }
            }
            b.text(&format!("{}", r + 1), self.x0 - 0.012, y - (LH - SIZE) / 2.0, Txt::new(SIZE * 0.85).color([0.45, 0.5, 0.58, 1.0]).anchor(1.0, 0.0).align(2));
            if !line.is_empty() {
                b.text(&line, self.x0, y - (LH - SIZE) / 2.0, Txt::new(SIZE).color([0.9, 0.92, 0.95, 1.0]));
            }
            if r == self.cur.0 {
                let w = b.gfx.text_width(&self.lines[r][..self.cur.1].iter().collect::<String>(), SIZE as f32).unwrap_or(0.0) as f64;
                b.rect([self.x0 + w - 0.001, y - LH + 0.002, self.x0 + w + 0.0015, y - 0.002], [1.0, 0.85, 0.3, 1.0]);
            }
        }
        // 下の説明と知らせ
        ut(b, &format!("{} 行目・{} 文字目　　Ctrl+S 保存　Ctrl+C コピー　Ctrl+X 切り取り　Ctrl+V 貼り付け　Ctrl+A 全部選ぶ　Esc 閉じる",
                       self.cur.0 + 1, self.cur.1 + 1), -hw + 0.04, -0.415, 0.6, (-0.5, 0.5), GREY);
        ut(b, &self.status, -hw + 0.04, -0.452, 0.7, (-0.5, 0.5), color::ORANGE);
    }

    fn update(&mut self, cx: &mut Cx<'_, PlayCtx>, dt: f64) {
        if !self.status.is_empty() {
            self.status_t += dt;
            if self.status_t > 8.0 {
                self.status.clear();
                cx.rebuild();
            }
        }
    }

    fn on_key(&mut self, cx: &mut Cx<'_, PlayCtx>, key: &str) -> bool {
        let (r, c) = self.cur;
        let page = self.visible().saturating_sub(1).max(1);
        match key {
            "control" => {
                self.ctrl = true;
                return true;
            }
            "shift" => {
                self.shift = true;
                return true;
            }
            "escape" => {
                self.try_close(cx);
                return true;
            }
            _ => {}
        }
        if self.ctrl {
            match key {
                "s" => self.do_save(cx),
                "c" => self.copy(false),
                "x" => self.copy(true),
                "v" => {
                    if let Some(t) = clip::get() {
                        self.insert(&t);
                    }
                }
                "a" => {
                    self.anchor = Some((0, 0));
                    let last = self.lines.len() - 1;
                    self.cur = (last, self.lines[last].len());
                }
                "home" => self.move_to(0, 0),
                "end" => {
                    let last = self.lines.len() - 1;
                    self.move_to(last, self.lines[last].len());
                }
                _ => return true,
            }
        } else {
            match key {
                "enter" => self.newline(),
                "tab" => self.insert("    "),
                "backspace" => self.backspace(),
                "delete" => self.delete(),
                "left arrow" => {
                    if c > 0 {
                        self.move_to(r, c - 1);
                    } else if r > 0 {
                        self.move_to(r - 1, usize::MAX);
                    } else {
                        self.move_to(r, c);
                    }
                }
                "right arrow" => {
                    if c < self.lines[r].len() {
                        self.move_to(r, c + 1);
                    } else if r + 1 < self.lines.len() {
                        self.move_to(r + 1, 0);
                    } else {
                        self.move_to(r, c);
                    }
                }
                "up arrow" => self.move_to(r.saturating_sub(1), c),
                "down arrow" => self.move_to(r + 1, c),
                "home" => {
                    let ind = self.lines[r].iter().take_while(|ch| **ch == ' ').count();
                    self.move_to(r, if c == ind { 0 } else { ind });
                }
                "end" => self.move_to(r, usize::MAX),
                "pageup" => self.move_to(r.saturating_sub(page), c),
                "pagedown" => self.move_to(r + page, c),
                _ => return true,
            }
        }
        if self.dirty {
            self.close_warned = false;
        }
        self.keep_visible();
        cx.rebuild();
        true
    }

    fn on_key_up(&mut self, _cx: &mut Cx<'_, PlayCtx>, key: &str) -> bool {
        match key {
            "control" => self.ctrl = false,
            "shift" => self.shift = false,
            _ => {}
        }
        true
    }

    fn on_text(&mut self, cx: &mut Cx<'_, PlayCtx>, t: &str) -> bool {
        if self.ctrl {
            return true;
        }
        self.insert(t);
        self.close_warned = false;
        self.keep_visible();
        cx.rebuild();
        true
    }

    fn on_click_empty(&mut self, cx: &mut Cx<'_, PlayCtx>, x: f64, y: f64, button: i64) -> bool {
        if button != 0 || !(BOTTOM..=TOP).contains(&y) || x < self.x0 - 0.07 || x > self.x1 {
            return true;
        }
        let p = self.pos_at(cx.gfx, x, y);
        self.anchor = if self.shift { self.anchor.or(Some(self.cur)) } else { Some(p) };
        self.cur = p;
        self.dragging = true;
        cx.rebuild();
        true
    }

    fn on_move(&mut self, cx: &mut Cx<'_, PlayCtx>, x: f64, y: f64) {
        if self.dragging {
            let p = self.pos_at(cx.gfx, x, y.clamp(BOTTOM + 0.001, TOP - 0.001));
            if p != self.cur {
                self.cur = p;
                cx.rebuild();
            }
        }
    }

    fn on_release(&mut self, _cx: &mut Cx<'_, PlayCtx>, _x: f64, _y: f64, button: i64) {
        if button == 0 {
            self.dragging = false;
        }
    }

    fn on_wheel(&mut self, cx: &mut Cx<'_, PlayCtx>, d: f64, _x: f64, _y: f64) -> bool {
        let n = (d.abs().ceil() as usize).max(1) * 3;
        self.scroll = if d > 0.0 { self.scroll.saturating_sub(n) } else { (self.scroll + n).min(self.lines.len().saturating_sub(1)) };
        cx.rebuild();
        true
    }
}
