//! ずっと出しておく画面の上の部品（HUD・MOD の画面：目標の箱・会話の箱・印・押せるボタン）。
//!
//! ```ignore
//! let mut hud = Overlay::new(gfx, 100_000);
//! let box_ = hud.panel(gfx, [-0.3, 0.3, 0.3, 0.45], color::rgba(0.0, 0.0, 0.0, 0.6));
//! let goal = hud.label(gfx, "目標：月へ行く", -0.28, 0.43, Txt::new(0.024));
//! let ok = hud.button(gfx, "はい", 0.0, -0.2, 0.2, 0.06, Btn::new(), Act::new(MyAct::Yes));
//! hud.set_text(gfx, goal, "目標：達成！");
//! if let Some(act) = hud.click(x, y) { ... }        // 遊ぶ画面が押した場所を渡す
//! ```
//! 部品はそれぞれノードを持つ。`set_pos` はそのノードを動かす（部品の形は作ったときの場所のまま、ずらす量）。

use super::draw::{self, color, centered, inside, Txt};
use super::{Act, Btn};
use crate::client::gfx::{Gfx, Rgba, Text, ROOT};

/// 部品の番号
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct OvId(pub usize);

enum Kind {
    Rect { mesh: usize, rect: [f64; 4], color: Rgba },
    Label { text: Text, st: Txt, x: f64, y: f64 },
    Tris { mesh: usize },
    Button { mesh: usize, rect: [f64; 4], color: Rgba, label: Option<(Text, Txt, f64, f64)> },
}

struct Item {
    node: usize,
    kind: Kind,
    click: Option<Act>,
    offset: (f64, f64),
    visible: bool,
}

/// 画面の上の部品の集まり
pub struct Overlay {
    pub root: usize,
    bin: i32,
    seq: i32,
    items: Vec<Option<Item>>,
    hover: Option<usize>,
}

impl Overlay {
    /// 部品の集まり（描く順は bin から、作った順に手前）
    pub fn new(gfx: &mut Gfx, bin: i32) -> Overlay {
        let root = gfx.node(ROOT);
        Overlay { root, bin, seq: 0, items: vec![], hover: None }
    }

    fn next_bin(&mut self, n: i32) -> i32 {
        let b = self.bin + self.seq;
        self.seq += n;
        b
    }

    fn push(&mut self, node: usize, kind: Kind, click: Option<Act>) -> OvId {
        self.items.push(Some(Item { node, kind, click, offset: (0.0, 0.0), visible: true }));
        OvId(self.items.len() - 1)
    }

    /// 色の四角
    pub fn panel(&mut self, gfx: &mut Gfx, r: [f64; 4], c: Rgba) -> OvId {
        let node = gfx.node(self.root);
        let bin = self.next_bin(1);
        let mesh = draw::rect_mesh(gfx, node, r, c, None, bin);
        self.push(node, Kind::Rect { mesh, rect: r, color: c }, None)
    }

    /// 画像（色を掛ける）
    pub fn image(&mut self, gfx: &mut Gfx, tex: usize, r: [f64; 4], tint: Rgba) -> OvId {
        let node = gfx.node(self.root);
        let bin = self.next_bin(1);
        let mesh = draw::rect_mesh(gfx, node, r, tint, Some(tex), bin);
        self.push(node, Kind::Rect { mesh, rect: r, color: tint }, None)
    }

    /// 文字
    pub fn label(&mut self, gfx: &mut Gfx, s: &str, x: f64, y: f64, st: Txt) -> OvId {
        let node = gfx.node(self.root);
        let bin = self.next_bin(2);
        let (text, _, _) = draw::make_text(gfx, node, s, x, y, &st, bin);
        self.push(node, Kind::Label { text, st, x, y }, None)
    }

    /// 三角形の集まり（円・線・印）
    pub fn tris(&mut self, gfx: &mut Gfx, pts: &[[f64; 2]], c: Rgba) -> OvId {
        let node = gfx.node(self.root);
        let bin = self.next_bin(1);
        let mesh = draw::tri_mesh(gfx, node, pts, c, bin).unwrap_or(usize::MAX);
        self.push(node, Kind::Tris { mesh }, None)
    }
    /// 塗った円
    pub fn disc(&mut self, gfx: &mut Gfx, x: f64, y: f64, r: f64, c: Rgba) -> OvId {
        self.tris(gfx, &draw::disc_tris(x, y, r, 32), c)
    }
    /// 折れ線
    pub fn lines(&mut self, gfx: &mut Gfx, lines: &[Vec<[f64; 2]>], width: f64, c: Rgba) -> OvId {
        self.tris(gfx, &draw::line_tris(lines, width), c)
    }

    /// 押せるボタン（真ん中 (x, y)）
    #[allow(clippy::too_many_arguments)]
    pub fn button(&mut self, gfx: &mut Gfx, label: &str, x: f64, y: f64, w: f64, h: f64, st: Btn, act: Act) -> OvId {
        let node = gfx.node(self.root);
        let r = centered(x, y, w, h);
        let base = if st.enabled { st.color } else { color::DISABLED };
        let bin = self.next_bin(3);
        let mesh = draw::rect_mesh(gfx, node, r, base, st.tex, bin);
        let label = if label.is_empty() {
            None
        } else {
            let ts = Txt::new(st.text_size).color(if st.enabled { st.text_color } else { color::GRAY });
            let (ts, tx) = match st.left {
                Some(inset) => (ts.left_mid(), r[0] + inset),
                None => (ts.center(), x),
            };
            let (t, _, _) = draw::make_text(gfx, node, label, tx, y, &ts, bin + 1);
            Some((t, ts, tx, y))
        };
        self.push(node, Kind::Button { mesh, rect: r, color: base, label }, if st.enabled { Some(act) } else { None })
    }

    fn item(&mut self, id: OvId) -> Option<&mut Item> {
        self.items.get_mut(id.0).and_then(|x| x.as_mut())
    }

    /// 文字を変える（文字・ボタンの部品）。戻り値 (幅, 高さ)
    pub fn set_text(&mut self, gfx: &mut Gfx, id: OvId, s: &str) -> (f64, f64) {
        let Some(it) = self.item(id) else { return (0.0, 0.0) };
        match &mut it.kind {
            Kind::Label { text, st, x, y } | Kind::Button { label: Some((text, st, x, y)), .. } => {
                let (w, h) = text.set(gfx, s, st.size, st.color, st.wrap, st.align, st.pad);
                draw::place_text(gfx, text, *x, *y, st, w, h);
                (w, h)
            }
            _ => (0.0, 0.0),
        }
    }

    /// 文字と色を変える
    pub fn set_text_color(&mut self, gfx: &mut Gfx, id: OvId, s: &str, c: Rgba) -> (f64, f64) {
        if let Some(it) = self.item(id) {
            if let Kind::Label { st, .. } | Kind::Button { label: Some((_, st, _, _)), .. } = &mut it.kind {
                st.color = c;
            }
        }
        self.set_text(gfx, id, s)
    }

    /// 文字の大きさ (幅, 高さ)
    pub fn text_size(&self, id: OvId) -> (f64, f64) {
        match self.items.get(id.0).and_then(|x| x.as_ref()).map(|it| &it.kind) {
            Some(Kind::Label { text, .. }) | Some(Kind::Button { label: Some((text, ..)), .. }) => text.size(),
            _ => (0.0, 0.0),
        }
    }

    /// 四角（板・画像・ボタン）の場所と大きさを変える
    pub fn set_rect(&mut self, gfx: &mut Gfx, id: OvId, r: [f64; 4]) {
        let Some(it) = self.item(id) else { return };
        match &mut it.kind {
            Kind::Rect { mesh, rect, color } | Kind::Button { mesh, rect, color, .. } => {
                *rect = r;
                draw::set_rect(gfx, *mesh, r, *color);
            }
            _ => {}
        }
    }

    /// 色を変える（板・画像・ボタン・三角形は掛ける色）
    pub fn set_color(&mut self, gfx: &mut Gfx, id: OvId, c: Rgba) {
        let Some(it) = self.item(id) else { return };
        match &mut it.kind {
            Kind::Rect { mesh, rect, color } | Kind::Button { mesh, rect, color, .. } => {
                *color = c;
                draw::set_rect(gfx, *mesh, *rect, c);
            }
            _ => gfx.tint(it.node, c),
        }
    }

    /// 三角形の部品の形を変える
    pub fn set_tris(&mut self, gfx: &mut Gfx, id: OvId, pts: &[[f64; 2]], c: Rgba) {
        let Some(it) = self.item(id) else { return };
        if let Kind::Tris { mesh } = it.kind {
            let (v, t) = draw::tri_verts(pts, c);
            let _ = gfx.view.mesh_set(mesh, &v, Some(&t));
        }
    }

    /// 作ったときの場所からずらす
    pub fn set_pos(&mut self, gfx: &mut Gfx, id: OvId, dx: f64, dy: f64) {
        let Some(it) = self.item(id) else { return };
        it.offset = (dx, dy);
        gfx.set_pos(it.node, [dx, dy, 0.0]);
    }

    /// 見せる・隠す
    pub fn show(&mut self, gfx: &mut Gfx, id: OvId, on: bool) {
        let Some(it) = self.item(id) else { return };
        it.visible = on;
        gfx.show(it.node, on);
    }

    /// 全部を見せる・隠す
    pub fn show_all(&mut self, gfx: &mut Gfx, on: bool) {
        gfx.show(self.root, on);
    }

    /// 部品を消す
    pub fn remove(&mut self, gfx: &mut Gfx, id: OvId) {
        if let Some(it) = self.items.get_mut(id.0).and_then(|x| x.take()) {
            gfx.remove(it.node);
        }
        if self.hover == Some(id.0) {
            self.hover = None;
        }
    }

    /// 全部の部品を消す（集まりは使い続けられる）
    pub fn clear(&mut self, gfx: &mut Gfx) {
        gfx.remove(self.root);
        self.root = gfx.node(ROOT);
        self.items.clear();
        self.seq = 0;
        self.hover = None;
    }

    /// 集まりごと消す
    pub fn destroy(&mut self, gfx: &mut Gfx) {
        gfx.remove(self.root);
        self.items.clear();
    }

    fn hit(&self, x: f64, y: f64) -> Option<usize> {
        self.items.iter().rposition(|it| match it {
            Some(it) if it.visible && it.click.is_some() => {
                if let Kind::Button { rect, .. } = &it.kind {
                    inside(*rect, x - it.offset.0, y - it.offset.1)
                } else {
                    false
                }
            }
            _ => false,
        })
    }

    /// 押した所のボタンの Act（無ければ None）
    pub fn click(&self, x: f64, y: f64) -> Option<Act> {
        self.hit(x, y).and_then(|i| self.items[i].as_ref()).and_then(|it| it.click.clone())
    }

    /// マウスが押せるボタンの上にあるか（乗っていれば明るくする）
    pub fn hover(&mut self, gfx: &mut Gfx, x: f64, y: f64) -> bool {
        let h = self.hit(x, y);
        if h != self.hover {
            for (k, on) in [(self.hover, false), (h, true)] {
                if let Some(Some(it)) = k.and_then(|k| self.items.get(k)) {
                    if let Kind::Button { mesh, rect, color, .. } = &it.kind {
                        draw::set_rect(gfx, *mesh, *rect, if on { color::highlight(*color) } else { *color });
                    }
                }
            }
            self.hover = h;
        }
        h.is_some()
    }
}
