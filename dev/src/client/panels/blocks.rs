//! コンピューターのブロック（ノード）プログラミング画面（前の block_editor）。スクラッチのようにブロックを並べて作る。
//!
//! - 左のパレットでブロックを選ぶと、選択中の行の下（帽子ブロックや「ここに追加」を選んでいればその中）に入る
//! - 入力欄を押すと選ぶ（パレットの式ブロックがそこに入る）。選んである欄をもう一度押すと、数値・センサー・計算などを選ぶ窓
//! - 保存すると scripts/<名前>.blocks.json と、変換した <名前>.py ができ、コンピューターは .py を実行する
//! - 「Python をコピー」で変換したコードをクリップボードへ
//!
//! プログラム（ブロックの木）は JSON の値のまま持ち、選んでいる行・入力欄・ヒントはその中の場所（[`ValPath`]）で覚える。

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;

use crate::client::addon::PlayCtx;
use crate::client::gfx::Rgba;
use crate::client::ui::draw::tri_mesh;
use crate::client::ui::{color, Act, Btn, Builder, Cx, Fld, Screen, TextId, TEXT_UNIT};
use crate::core::world::World;
use crate::script::blocks::{self, tables, val_at, val_at_mut, Hint, Seg, ValPath, MENU_FIELDS};
use crate::script::runner;
use crate::util::val::truthy;
use crate::util::{Val, ValExt};

use super::w::{rgb, rgba, ub, ut};

const ROW_H: f64 = 0.037;
const VISIBLE: usize = 22;
/// 見本のあるプログラムを、この秒数（開いている時間の合計）作っても完成しなければヒントを出す
const HINT_AFTER: f64 = 30.0;
const HINT_RGB: [f64; 3] = [0.35, 1.0, 0.55];
const AREA_X0: f64 = -0.50;
const AREA_X1: f64 = 0.44;
const AREA_TOP: f64 = 0.42;
const NAME_CHARS: &str = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-_";
const TEXT_EXTRA: &str = " .,:;!?+-*/=()[]%#@&'\"<>";

thread_local! {
    /// (ワールドのフォルダ, ファイル) → 見本のあるプログラムを開いていた秒数の合計
    static HINT_TIME: RefCell<HashMap<(String, String), f64>> = RefCell::new(HashMap::new());
}

fn c3(c: [f64; 3]) -> Rgba {
    [c[0] as f32, c[1] as f32, c[2] as f32, 1.0]
}
fn dim(c: [f64; 3], k: f64) -> [f64; 3] {
    [c[0] * k, c[1] * k, c[2] * k]
}
/// 同じ色の入れ子を少し明るく（暗く）する
fn shade(c: [f64; 3]) -> [f64; 3] {
    let lum = 0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2];
    let f = |v: f64| if lum < 0.55 { (v * 1.22 + 0.06).min(1.0) } else { v * 0.8 };
    [f(c[0]), f(c[1]), f(c[2])]
}
fn wrap(s: &str, n: usize) -> String {
    let c: Vec<char> = s.chars().collect();
    if c.len() <= n {
        return s.to_string();
    }
    c.chunks(n).map(|x| x.iter().collect::<String>()).collect::<Vec<_>>().join("\n")
}
fn to_float(s: &str) -> f64 {
    s.trim().parse::<f64>().unwrap_or(0.0)
}
fn join(p: &[Seg], s: Seg) -> ValPath {
    let mut v = p.to_vec();
    v.push(s);
    v
}
fn key(k: &str) -> Seg {
    Seg::Key(k.to_string())
}
fn type_of(v: &Val) -> &str {
    v.get("type").and_then(|t| t.as_str()).unwrap_or("")
}

/// 箱の形
#[derive(Clone, Copy)]
enum Radius {
    Arrow,
    R(f64),
}

/// 角の丸い四角・矢印の三角形（左端 x0・真ん中の高さ y）
fn shape_tris(x0: f64, y: f64, w: f64, h: f64, radius: Radius) -> Vec<[f64; 2]> {
    let mut poly: Vec<[f64; 2]> = vec![];
    let center;
    match radius {
        Radius::Arrow => {
            // 左にくぼみ、右がとがる（幅 a・高さ 1 の形を w×h に）
            let a = (w / h).max(0.8);
            let t = 0.42;
            let pts = [(-a / 2.0, 0.5), (a / 2.0 - t, 0.5), (a / 2.0, 0.0), (a / 2.0 - t, -0.5), (-a / 2.0, -0.5), (-a / 2.0 + t * 0.75, 0.0)];
            let xc = x0 + w / 2.0;
            for (px, py) in pts {
                poly.push([xc + px / a * w, y + py * h]);
            }
            let cxp = (-a / 2.0 + t * 0.75 + a / 2.0 - t) / 2.0;
            center = [xc + cxp / a * w, y];
        }
        Radius::R(r) => {
            let rr = (r * h).min(w / 2.0).min(h / 2.0);
            let (x1, y0, y1) = (x0 + w, y - h / 2.0, y + h / 2.0);
            let corners = [([x1 - rr, y1 - rr], 0.0), ([x0 + rr, y1 - rr], 90.0), ([x0 + rr, y0 + rr], 180.0), ([x1 - rr, y0 + rr], 270.0)];
            for (c, a0) in corners {
                for k in 0..=3 {
                    let a = (a0 + k as f64 * 30.0f64).to_radians();
                    poly.push([c[0] + rr * a.cos(), c[1] + rr * a.sin()]);
                }
            }
            center = [x0 + w / 2.0, y];
        }
    }
    let mut out = vec![];
    for k in 0..poly.len() {
        out.extend_from_slice(&[center, poly[k], poly[(k + 1) % poly.len()]]);
    }
    out
}

/// 入れ子の深さ → (高さ, 文字の大きさ)
fn metrics(depth: usize) -> (f64, f64) {
    let d = depth as f64;
    let h = ROW_H * (0.84 - 0.13 * d).max(0.46);
    let ts = (0.66 - 0.035 * d).max(0.52);
    (h, ts)
}

/// 式ブロックの色
fn expr_rgb(node: &Val) -> [f64; 3] {
    let t = tables();
    let ty = type_of(node);
    let cat = if blocks::VEC_TYPES.contains(&ty) || ["vlen", "vcomp", "vdot", "vangle"].contains(&ty) {
        "vec"
    } else {
        match ty {
            "var" => "var",
            "sensor" | "bsensor" | "devval" | "devbool" | "key" => "sensor",
            "radio_val" | "radio_has" | "radio_ok" => "radio",
            _ => "op",
        }
    };
    t.cat_color(cat).unwrap_or([0.5, 0.5, 0.5])
}

/// 入れ物の式ブロックの並び
enum Part {
    Text(String),
    Child(&'static str, &'static str),
    Menu(&'static str, Vec<String>, String),
}

fn expr_parts(node: &Val) -> Vec<Part> {
    let t = tables();
    let g = |k: &str, d: &str| node.get(k).map(crate::script::pyfmt::py_str).unwrap_or_else(|| d.to_string());
    let keys = |m: &indexmap::IndexMap<String, String>| m.keys().cloned().collect::<Vec<_>>();
    use Part::{Child as C, Menu as M, Text as T};
    let tx = |s: &str| T(s.to_string());
    match type_of(node) {
        "op" => vec![C("a", "num"), M("op", keys(&t.ops), g("op", "+")), C("b", "num")],
        "cmp" => vec![C("a", "num"), M("op", keys(&t.cmps), g("op", "=")), C("b", "num")],
        "logic" => {
            let shown = if g("op", "") == "and" { "かつ" } else { "または" };
            vec![C("a", "bool"), M("op", vec!["and".into(), "or".into()], shown.into()), C("b", "bool")]
        }
        "not" => vec![C("a", "bool"), tx("ではない")],
        "func" => vec![M("fn", keys(&t.funcs), g("fn", "絶対値")), C("a", "num")],
        "random" => vec![C("a", "num"), tx("から"), C("b", "num"), tx("の乱数")],
        "join" => vec![C("a", "text"), tx("と"), C("b", "text")],
        "devval" => vec![C("dev", "dev:*"), tx("の"), M("prop", keys(&t.devprops), g("prop", "角度"))],
        "devbool" => vec![C("dev", "dev:*"), tx("が"), M("prop", keys(&t.devbools), g("prop", "動作中"))],
        "key" => vec![tx("キー"), C("key", "key"), tx("が押されている")],
        "radio_val" => vec![tx("チャンネル"), C("ch", "text"), tx("の受信値")],
        "radio_has" => vec![tx("チャンネル"), C("ch", "text"), tx("に届いている")],
        "vec" => vec![M("frame", t.vframes.clone(), g("frame", "ワールド")), tx("矢印"), C("x", "num"), C("y", "num"), C("z", "num")],
        "vto" => vec![tx("地点"), C("x", "num"), C("y", "num"), C("z", "num"), tx("への矢印")],
        "vop" => vec![C("a", "vec"), M("op", keys(&t.vops), g("op", "+")), C("b", "vec")],
        "vscale" => vec![C("a", "vec"), M("op", keys(&t.vscales), g("op", "×")), C("b", "num")],
        "vnorm" => vec![C("a", "vec"), tx("の向き")],
        "vclamp" => vec![C("a", "vec"), tx("の長さを"), C("b", "num"), tx("までに")],
        "vperp" => vec![C("a", "vec"), tx("の"), C("b", "vec"), tx("に垂直な部分")],
        "vtilt" => vec![C("a", "vec"), tx("を"), C("b", "vec"), tx("から"), C("n", "num"), tx("度以内に")],
        "vlen" => vec![C("a", "vec"), tx("の長さ")],
        "vcomp" => vec![C("a", "vec"), tx("の"), M("axis", keys(&t.vcomps), g("axis", "前")), tx("成分")],
        "vdot" => vec![C("a", "vec"), tx("と"), C("b", "vec"), tx("の内積")],
        "vangle" => vec![C("a", "vec"), tx("と"), C("b", "vec"), tx("の角度")],
        _ => {
            drop(t);
            vec![T(blocks::summary(node))]
        }
    }
}

/// 画面の 1 行
struct Row {
    kind: &'static str, // block / end / label / gap
    depth: usize,
    /// block・end：入っているリストの場所と番号
    list: ValPath,
    index: usize,
    /// block・label：そのブロックの場所
    node: ValPath,
    text: String,
}

#[derive(Clone, PartialEq)]
struct Sel {
    list: ValPath,
    index: usize,
    kind: &'static str,
}

/// 入力欄（持ち主のノード, キー, 種類）
#[derive(Clone, PartialEq)]
struct Slot {
    owner: ValPath,
    key: String,
    kind: String,
}

/// 押せる所（入れ子は深い物ほど後に足して、上に来るように）
type Clicks = Vec<(usize, [f64; 4], Act)>;

fn on(f: impl Fn(&mut BlockEditor, &mut Cx<'_, PlayCtx>) + 'static) -> Act {
    Act::on(f)
}

pub struct BlockEditor {
    cid: String,
    cell: [i64; 3],
    prog: Val,
    /// ファイル名（.blocks.json の前）
    base: String,
    cat: String,
    scroll: usize,
    sel: Option<Sel>,
    slot_sel: Option<Slot>,
    dialogs: Vec<Slot>,
    dlg_seq: u64,
    dirty: bool,
    discard_armed: bool,
    hint: Option<Hint>,
    hint_sol: Option<Val>,
    hint_sig: String,
    hint_poll: f64,
    status: String,
    status_t: f64,
    title_t: f64,
    names_before: Option<Vec<(usize, String)>>,
    ctrl: bool,
    title: Option<TextId>,
    info: Option<TextId>,
    log: Option<TextId>,
    status_id: Option<TextId>,
    hint_id: Option<TextId>,
}

impl BlockEditor {
    pub fn new(play: &mut PlayCtx, cid: &str, idx: usize) -> Option<Self> {
        let c = play.world.constructs.get(cid)?;
        c.devs.get(idx)?.as_ref()?;
        let mut s = BlockEditor {
            cid: cid.to_string(), cell: c.cells[idx], prog: blocks::new_program(), base: String::new(), cat: "event".into(), scroll: 0, sel: None,
            slot_sel: None, dialogs: vec![], dlg_seq: 0, dirty: false, discard_armed: false, hint: None, hint_sol: None, hint_sig: String::new(),
            hint_poll: 0.0, status: String::new(), status_t: 0.0, title_t: 0.0, names_before: None, ctrl: false, title: None, info: None, log: None,
            status_id: None, hint_id: None,
        };
        s.load(&mut play.world);
        s.poll_solution(&mut play.world);
        Some(s)
    }

    /// 今のヒント（自動プレイ用）
    pub fn hint(&self) -> Option<&Hint> {
        self.hint.as_ref()
    }
    /// ヒントをすぐ出す（自動プレイ用）
    pub fn hint_now(&mut self, w: &World) {
        let k = self.hint_key(w);
        HINT_TIME.with(|m| m.borrow_mut().insert(k, HINT_AFTER));
    }
    /// 値を選ぶ窓が開いているか（自動プレイ用）
    pub fn in_dialog(&self) -> bool {
        !self.dialogs.is_empty()
    }
    /// 見本があり、まだ完成していないか（自動プレイ用。ヒントが出る前でも分かる）
    pub fn unfinished(&mut self) -> bool {
        self.hint_sol.as_ref().map_or(false, |s| blocks::find_hint(&mut self.prog, s).is_some())
    }

    // ------------------------------------------------------------------
    // 機器・ファイル
    // ------------------------------------------------------------------
    fn index(&self, w: &World) -> Option<usize> {
        let c = w.constructs.get(&self.cid)?;
        let i = *c.index.get(&self.cell)?;
        c.devs.get(i)?.as_ref().map(|_| i)
    }
    fn state<'a>(&self, w: &'a mut World) -> Option<&'a mut crate::util::Dict> {
        let i = self.index(w)?;
        Some(&mut w.constructs.get_mut(&self.cid)?.devs[i].as_mut()?.state)
    }
    fn scripts_dir(w: &World) -> PathBuf {
        let d = w.dir.join("scripts");
        let _ = std::fs::create_dir_all(&d);
        d
    }

    fn load(&mut self, w: &mut World) {
        let name = self.state(w).map(|st| st.s("blocks", "").to_string()).unwrap_or_default();
        let mut loaded = false;
        if !name.is_empty() {
            match blocks::load(&Self::scripts_dir(w).join(&name)) {
                Ok(p) => {
                    self.prog = p;
                    self.base = name.strip_suffix(".blocks.json").unwrap_or(&name).to_string();
                    loaded = true;
                }
                Err(e) => self.status = wrap(&format!("{name} を読めません: {e}"), 24),
            }
        }
        if !loaded {
            let mut prog = blocks::new_program();
            for k in ["on_start", "on_tick"] {
                if let (Some(Val::Array(a)), Ok(n)) = (prog.get_mut("scripts"), blocks::new_stmt(k)) {
                    a.push(n);
                }
            }
            self.prog = prog;
            let d = Self::scripts_dir(w);
            let mut k = 1;
            while d.join(format!("blocks{k}.blocks.json")).exists() {
                k += 1;
            }
            self.base = format!("blocks{k}");
            self.dirty = true;
            if let Some(sc) = self.state(w).map(|st| st.s("script", "").to_string()).filter(|s| !s.is_empty()) {
                self.status = wrap(&format!("新しいブロックプログラムです（今の {sc} は変換されません）"), 24);
            }
        }
        self.fix_lists();
    }

    /// 帽子・中身のあるブロックに body / else が無ければ足す（古いファイル・手で書いたファイル）
    fn fix_lists(&mut self) {
        let t = tables();
        fn walk(t: &blocks::BlockTables, v: &mut Val) {
            if let Val::Array(a) = v {
                for n in a.iter_mut() {
                    walk(t, n);
                }
                return;
            }
            let Val::Object(o) = v else { return };
            let ty = o.get("type").and_then(|x| x.as_str()).unwrap_or("").to_string();
            if let Some(spec) = t.statements.get(&ty) {
                if truthy_k(spec, "hat") || truthy_k(spec, "body") {
                    o.entry("body".to_string()).or_insert_with(|| Val::Array(vec![]));
                }
                if truthy_k(spec, "orelse") {
                    o.entry("else".to_string()).or_insert_with(|| Val::Array(vec![]));
                }
            }
            for k in ["body", "else"] {
                if let Some(x) = o.get_mut(k) {
                    walk(t, x);
                }
            }
        }
        if !self.prog.get("scripts").map_or(false, |s| s.is_array()) {
            if let Val::Object(o) = &mut self.prog {
                o.insert("scripts".into(), Val::Array(vec![]));
            }
        }
        if let Some(s) = self.prog.get_mut("scripts") {
            walk(&t, s);
        }
    }

    fn file_base(&self, cx: &Cx<'_, PlayCtx>) -> String {
        let n: String = cx.field_text("name").trim().chars().filter(|c| NAME_CHARS.contains(*c)).collect();
        if n.is_empty() {
            "blocks".into()
        } else {
            n
        }
    }

    fn set_status(&mut self, cx: &mut Cx<'_, PlayCtx>, msg: &str) {
        self.status = wrap(msg, 24);
        self.status_t = 0.0;
        if let Some(id) = self.status_id {
            cx.set_text(id, &self.status);
        }
    }

    /// scripts/ にあるブロックプログラムを順に開く（保存するとこのコンピューターに設定される）
    fn open_next_file(&mut self, cx: &mut Cx<'_, PlayCtx>) {
        let d = Self::scripts_dir(&cx.app.world);
        let mut files: Vec<String> = std::fs::read_dir(&d)
            .map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| n.ends_with(".blocks.json")).collect())
            .unwrap_or_default();
        files.sort();
        if files.is_empty() {
            return self.set_status(cx, "scripts/ にブロックプログラムがありません");
        }
        let cur = format!("{}.blocks.json", self.base);
        let nxt = match files.iter().position(|f| *f == cur) {
            Some(i) => files[(i + 1) % files.len()].clone(),
            None => files[0].clone(),
        };
        match blocks::load(&d.join(&nxt)) {
            Ok(p) => self.prog = p,
            Err(e) => return self.set_status(cx, &format!("{nxt} を読めません: {e}")),
        }
        self.fix_lists();
        self.base = nxt.strip_suffix(".blocks.json").unwrap_or(&nxt).to_string();
        cx.set_field("name", &self.base);
        self.sel = None;
        self.slot_sel = None;
        self.scroll = 0;
        let same = self.state(&mut cx.app.world).map_or(false, |st| st.s("blocks", "") == nxt);
        self.dirty = !same;
        let msg = format!("{nxt} を開きました{}", if self.dirty { "（保存するとこのコンピューターに設定されます）" } else { "" });
        self.set_status(cx, &msg);
        self.poll_solution(&mut cx.app.world);
        self.refresh_hint(cx, true);
        cx.rebuild();
    }

    fn code(&self, base: &str) -> Result<String, String> {
        blocks::to_python(&self.prog, &format!("{base}.blocks.json"))
    }

    fn save(&mut self, cx: &mut Cx<'_, PlayCtx>) -> bool {
        if self.index(&cx.app.world).is_none() {
            self.set_status(cx, "コンピューターが見つかりません");
            return false;
        }
        let base = self.file_base(cx);
        let py_name = format!("{base}.py");
        let pyp = match runner::script_path(&cx.app.world.dir, &py_name) {
            Ok(p) => p,
            Err(e) => {
                self.set_status(cx, &e);
                return false;
            }
        };
        let code = match self.code(&base) {
            Ok(c) => c,
            Err(e) => {
                self.set_status(cx, &format!("変換エラー: {e}"));
                return false;
            }
        };
        if let Err((msg, ln)) = super::script::check_source(&code, &py_name) {
            // 変換の不具合（通常は起きない）
            self.set_status(cx, &format!("変換エラー: {ln} 行目 {msg}"));
            return false;
        }
        let dir = Self::scripts_dir(&cx.app.world);
        if let Err(e) = blocks::save(&dir.join(format!("{base}.blocks.json")), &self.prog).and_then(|_| std::fs::write(&pyp, &code).map_err(|e| e.to_string())) {
            self.set_status(cx, &format!("保存できません: {e}"));
            return false;
        }
        cx.app.world.runner.invalidate(&py_name);
        if let Some(st) = self.state(&mut cx.app.world) {
            st.insert("script".into(), Val::String(py_name.clone()));
            st.insert("blocks".into(), Val::String(format!("{base}.blocks.json")));
            for k in ["_env", "error", "error_line"] {
                st.remove(k);
            }
        }
        self.base = base.clone();
        self.dirty = false;
        self.set_status(cx, &format!("{base}.blocks.json と {py_name} を保存しました"));
        log::info!(target: "blocks", "ブロックプログラム保存: {base}");
        true
    }

    fn save_and_run(&mut self, cx: &mut Cx<'_, PlayCtx>) {
        if self.save(cx) {
            if let Some(st) = self.state(&mut cx.app.world) {
                st.insert("running".into(), Val::Bool(true));
            }
            self.set_status(cx, "保存して実行しました");
        }
    }

    fn stop(&mut self, cx: &mut Cx<'_, PlayCtx>) {
        if let Some(st) = self.state(&mut cx.app.world) {
            st.insert("running".into(), Val::Bool(false));
            self.set_status(cx, "停止しました");
        }
    }

    fn copy_python(&mut self, cx: &mut Cx<'_, PlayCtx>) {
        let base = self.file_base(cx);
        let code = match self.code(&base) {
            Ok(c) => c,
            Err(e) => return self.set_status(cx, &format!("変換エラー: {e}")),
        };
        match crate::util::clipboard::copy(&code) {
            Ok(()) => self.set_status(cx, &format!("Python コード（{} 行）をクリップボードにコピーしました", code.lines().count())),
            Err(e) => {
                log::warn!(target: "blocks", "クリップボードにコピーできません: {e}");
                self.set_status(cx, "クリップボードにコピーできませんでした（保存すると scripts/ に .py ができます）");
            }
        }
    }

    fn open_python(&mut self, cx: &mut Cx<'_, PlayCtx>) {
        if self.dirty && !self.save(cx) {
            return;
        }
        let Some(i) = self.index(&cx.app.world) else { return };
        let cid = self.cid.clone();
        cx.close();
        if let Some(p) = super::script::ScriptPanel::new(cx.app, &cid, i) {
            cx.open(Box::new(p.with_status("ブロックから作ったコードです（「エディタで開く」で見られます。「Python モードにする」で Python として使えます）")));
        }
    }

    fn close(&mut self, cx: &mut Cx<'_, PlayCtx>) {
        if self.dirty && !self.discard_armed {
            self.discard_armed = true;
            return self.set_status(cx, "未保存の変更があります。保存するか、もう一度「閉じる」で破棄して閉じます");
        }
        cx.close();
    }

    fn dev_names_now(&self, w: &World) -> Vec<(usize, String)> {
        w.constructs.get(&self.cid).map(|c| c.devs.iter().enumerate().filter_map(|(k, d)| d.as_ref().map(|d| (k, d.name.clone()))).collect()).unwrap_or_default()
    }

    fn open_rename(&mut self, cx: &mut Cx<'_, PlayCtx>) {
        let Some(i) = self.index(&cx.app.world) else { return };
        self.names_before = Some(self.dev_names_now(&cx.app.world));
        let cid = self.cid.clone();
        if let Some(p) = super::name_panel(cx.app, &cid, i) {
            cx.open(p);
        }
    }

    /// 名前を変えたら、プログラム中の古い名前も新しい名前に置き換える（ほかに同名がなければ）
    fn after_rename(&mut self, cx: &mut Cx<'_, PlayCtx>) {
        let Some(before) = &self.names_before else { return };
        let now = self.dev_names_now(&cx.app.world);
        if *before == now {
            return;
        }
        let before = self.names_before.take().unwrap();
        let names_now: Vec<&String> = now.iter().map(|(_, n)| n).collect();
        let mut changes: HashMap<String, String> = HashMap::new();
        for (k, old) in &before {
            if let Some((_, nw)) = now.iter().find(|(j, _)| j == k) {
                if nw != old && !names_now.contains(&old) {
                    changes.insert(old.clone(), nw.clone());
                }
            }
        }
        if changes.is_empty() {
            return;
        }
        fn walk(x: &mut Val, ch: &HashMap<String, String>, hit: &mut bool) {
            match x {
                Val::Object(o) => {
                    if let Some(Val::String(d)) = o.get("dev") {
                        if let Some(nw) = ch.get(d) {
                            o.insert("dev".into(), Val::String(nw.clone()));
                            *hit = true;
                        }
                    }
                    for (_, v) in o.iter_mut() {
                        walk(v, ch, hit);
                    }
                }
                Val::Array(a) => a.iter_mut().for_each(|v| walk(v, ch, hit)),
                _ => {}
            }
        }
        let mut hit = false;
        walk(&mut self.prog, &changes, &mut hit);
        if hit {
            self.dirty = true;
            self.set_status(cx, "名前の変更をプログラムにも反映しました（保存してください）");
            cx.rebuild();
        }
    }

    // ------------------------------------------------------------------
    // 名前の一覧
    // ------------------------------------------------------------------
    fn device_names(&self, w: &World, kind: Option<&str>) -> Vec<String> {
        let Some(c) = w.constructs.get(&self.cid) else { return vec![] };
        let k = kind.unwrap_or("");
        let (kind_, action) = k.split_once('.').unwrap_or((k, "")); // "actuator.rotate"：その動作ができる物だけ
        let mut names: Vec<String> = vec![];
        for d in c.devs.iter().flatten() {
            let dd = c.reg.device(&d.def);
            let ty = dd.map(|x| x.s("type", "").to_string()).unwrap_or_default();
            if !action.is_empty()
                && (ty != kind_ || !crate::core::actuator::actions_for(crate::core::actuator::motion(Some(d), Some(&c.reg))).contains(&action)) {
                continue;
            }
            if kind.is_none() || k == "*" || ty == kind_ || crate::script::control::behavior_of(dd) == kind_ {
                if !names.contains(&d.name) {
                    names.push(d.name.clone());
                }
            }
        }
        names
    }

    fn var_names(&self, vec: bool) -> Vec<String> {
        fn walk(x: &Val, vec: bool, found: &mut Vec<String>) {
            match x {
                Val::Object(o) => {
                    let t = o.get("type").and_then(|v| v.as_str()).unwrap_or("");
                    let set_t: &[&str] = if vec { &["set_vvar"] } else { &["set_var", "change_var"] };
                    if set_t.contains(&t) {
                        if let Some(Val::String(n)) = o.get("var") {
                            found.push(n.clone());
                        }
                    }
                    if t == if vec { "vvar" } else { "var" } {
                        if let Some(Val::String(n)) = o.get("name") {
                            found.push(n.clone());
                        }
                    }
                    for (_, v) in o {
                        walk(v, vec, found);
                    }
                }
                Val::Array(a) => a.iter().for_each(|v| walk(v, vec, found)),
                _ => {}
            }
        }
        let mut found = vec![];
        walk(&self.prog, vec, &mut found);
        let t = tables();
        found.extend(if vec { t.preset_vvars.clone() } else { t.preset_vars.clone() });
        let mut out: Vec<String> = vec![];
        for n in found {
            if !n.is_empty() && !out.contains(&n) {
                out.push(n);
            }
        }
        out
    }

    // ------------------------------------------------------------------
    // プログラムの行
    // ------------------------------------------------------------------
    fn flatten(&self) -> Vec<Row> {
        let t = tables();
        let mut rows = vec![];
        fn body(t: &blocks::BlockTables, prog: &Val, rows: &mut Vec<Row>, lp: ValPath, depth: usize, owner: ValPath) {
            let n = val_at(prog, &lp).and_then(|l| l.as_array()).map_or(0, |a| a.len());
            for i in 0..n {
                let np = join(&lp, Seg::Idx(i));
                let node = val_at(prog, &np).cloned().unwrap_or(Val::Null);
                rows.push(Row { kind: "block", depth, list: lp.clone(), index: i, node: np.clone(), text: String::new() });
                if let Some(spec) = t.statements.get(type_of(&node)) {
                    if truthy_k(spec, "body") {
                        body(t, prog, rows, join(&np, key("body")), depth + 1, np.clone());
                        if truthy_k(spec, "orelse") {
                            rows.push(Row { kind: "label", depth, list: vec![], index: 0, node: np.clone(), text: "でなければ".into() });
                            body(t, prog, rows, join(&np, key("else")), depth + 1, np.clone());
                        }
                    }
                }
            }
            rows.push(Row { kind: "end", depth, list: lp, index: n, node: owner, text: String::new() });
        }
        let sp = vec![key("scripts")];
        let n = val_at(&self.prog, &sp).and_then(|l| l.as_array()).map_or(0, |a| a.len());
        for i in 0..n {
            let np = join(&sp, Seg::Idx(i));
            rows.push(Row { kind: "block", depth: 0, list: sp.clone(), index: i, node: np.clone(), text: String::new() });
            body(&t, &self.prog, &mut rows, join(&np, key("body")), 1, np.clone());
            rows.push(Row { kind: "gap", depth: 0, list: vec![], index: 0, node: vec![], text: String::new() });
        }
        rows.push(Row { kind: "end", depth: 0, list: sp, index: n, node: vec![], text: "＋ 新しいスクリプト（イベントのブロックを押す）".into() });
        rows
    }

    fn same_sel(&self, r: &Row) -> bool {
        self.sel.as_ref().map_or(false, |s| s.list == r.list && s.index == r.index && s.kind == r.kind)
    }
    fn is_sel(&self, owner: &ValPath, k: &str) -> bool {
        self.slot_sel.as_ref().map_or(false, |s| s.owner == *owner && s.key == k)
    }
    fn hinted(&self, owner: &ValPath, k: &str) -> bool {
        self.hint.as_ref().map_or(false, |h| (h.kind == "expr" || h.kind == "value") && h.owner.as_ref() == Some(owner) && h.key.as_deref() == Some(k))
    }
    fn get_at(&self, owner: &ValPath, k: &str) -> Val {
        val_at(&self.prog, owner).and_then(|o| o.get(k)).cloned().unwrap_or(Val::Null)
    }
    fn set_at(&mut self, owner: &ValPath, k: &str, v: Val) {
        if let Some(Val::Object(o)) = val_at_mut(&mut self.prog, owner) {
            o.insert(k.to_string(), v);
        }
    }
    fn list_mut(&mut self, p: &ValPath) -> Option<&mut Vec<Val>> {
        // 無ければ作る（親が辞書なら）
        if val_at(&self.prog, p).is_none() {
            if let (Some((Seg::Key(k), parent)), true) = (p.split_last().map(|(a, b)| (a.clone(), b.to_vec())), !p.is_empty()) {
                if let Some(Val::Object(o)) = val_at_mut(&mut self.prog, &parent) {
                    o.insert(k, Val::Array(vec![]));
                }
            }
        }
        val_at_mut(&mut self.prog, p).and_then(|v| v.as_array_mut())
    }

    // ------------------------------------------------------------------
    // 描く
    // ------------------------------------------------------------------
    /// 文字を置いて、幅を返す
    fn label(b: &mut Builder<'_>, text: &str, x: f64, y: f64, scale: f64, dark: bool) -> f64 {
        let c = if dark { rgb(0.08, 0.08, 0.1) } else { color::WHITE };
        let id = ut(b, text, x, y, scale, (-0.5, 0.0), c);
        b.text_size(id).0
    }

    /// 押せる箱（角の丸い・矢印）。bin：先に取っておいた描く順（3 つ）
    #[allow(clippy::too_many_arguments)]
    fn boxx(b: &mut Builder<'_>, clicks: &mut Clicks, bin: i32, x: f64, y: f64, w: f64, h: f64, c: [f64; 3], depth: usize, radius: Radius, act: Act,
            outline: bool, glow: bool) {
        let node = b.node();
        if glow {
            tri_mesh(b.gfx, node, &shape_tris(x - 0.008, y, w + 0.016, h + 0.016, radius), c3(HINT_RGB), bin);
            b.mark("hint:slot", [x, y - h / 2.0, x + w, y + h / 2.0]);
        }
        if outline {
            tri_mesh(b.gfx, node, &shape_tris(x - 0.004, y, w + 0.008, h + 0.008, radius), rgb(1.0, 0.85, 0.1), bin + 1);
        }
        tri_mesh(b.gfx, node, &shape_tris(x, y, w, h, radius), c3(c), bin + 2);
        clicks.push((depth, [x, y - h / 2.0, x + w, y + h / 2.0], act));
    }

    /// 文ブロックの入力欄を描く（中の式ブロックも入れ子で）。幅を返す
    #[allow(clippy::too_many_arguments)]
    fn draw_slot(&self, b: &mut Builder<'_>, clicks: &mut Clicks, owner: &ValPath, k: &str, kind: &str, x: f64, y: f64, depth: usize,
                 outer: Option<[f64; 3]>) -> f64 {
        let base = kind.split(':').next().unwrap_or("");
        let val = self.get_at(owner, k);
        let (h, ts) = metrics(depth);
        let sel = self.is_sel(owner, k);
        if ["var", "vvar", "dev", "key", "choice"].contains(&base) {
            // 選ぶだけの欄（変数・機器・キー・選択）：▼ の付いた丸い札
            let crgb = {
                let t = tables();
                match base {
                    "var" => t.cat_color("var").unwrap_or([0.8, 0.5, 0.2]),
                    "vvar" => t.cat_color("vec").unwrap_or([0.3, 0.6, 0.6]),
                    "dev" => [0.25, 0.50, 0.85], // 機器を選ぶ札は青
                    _ => [0.82, 0.85, 0.9],
                }
            };
            let dark = base == "key" || base == "choice";
            let bin = b.next_bin(3);
            let tw = Self::label(b, &format!("{} ▼", blocks::summary(&val)), x + 0.008, y, ts, dark);
            let w = tw + 0.016;
            let (o, kk, kd) = (owner.clone(), k.to_string(), kind.to_string());
            let act = on(move |s, cx| s.open_dialog(cx, o.clone(), &kk, &kd));
            Self::boxx(b, clicks, bin, x, y, w, h, crgb, depth, Radius::R(0.5), act, sel, self.hinted(owner, k));
            return w;
        }
        self.draw_expr(b, clicks, &val, owner, k, kind, x, y, depth, outer)
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_expr(&self, b: &mut Builder<'_>, clicks: &mut Clicks, node: &Val, owner: &ValPath, k: &str, kind: &str, x: f64, y: f64, depth: usize,
                 outer: Option<[f64; 3]>) -> f64 {
        let (h, ts) = metrics(depth);
        let sel = self.is_sel(owner, k);
        let glow = self.hinted(owner, k);
        let (o, kk, kd) = (owner.clone(), k.to_string(), kind.to_string());
        let click = on(move |s, cx| s.slot_click(cx, o.clone(), &kk, &kd));
        let t = if node.is_object() { Some(type_of(node).to_string()) } else { None };
        let vk = blocks::value_kind(node);
        let base = kind.split(':').next().unwrap_or("");
        let arrow = vk == Some("vec") || base == "vec";
        let radius = if arrow {
            Radius::Arrow
        } else if vk == Some("bool") || base == "bool" {
            Radius::R(0.18)
        } else {
            Radius::R(0.5)
        };
        let (pad0, pad1) = if arrow { (h * 0.32, h * 0.42) } else { (0.0, 0.0) }; // 矢印の形：左のくぼみと右の先の分
        let plain = t.is_none() || matches!(t.as_deref(), Some("num") | Some("text") | Some("bool"));
        if plain || depth >= 5 {
            // 値（数値・文字・はい/いいえ）：白い入力欄。深すぎる入れ子はまとめて表示
            let txt = if t.as_deref() != Some("text") { blocks::summary(node) } else { node.s("v", "").to_string() };
            let txt = super::short(&txt, 30);
            let bin = b.next_bin(3);
            let tw = Self::label(b, if txt.is_empty() { " " } else { &txt }, x + 0.008, y, ts, true);
            let w = (tw + 0.016).max(0.03);
            Self::boxx(b, clicks, bin, x, y, w, h, [0.96, 0.96, 0.96], depth, radius, click, sel, glow);
            return w;
        }
        let mut crgb = expr_rgb(node);
        if outer == Some(crgb) {
            crgb = shade(crgb); // 同じ色の入れ子は少し明るく（境目が分かるように）
        }
        if matches!(t.as_deref(), Some("var") | Some("sensor") | Some("bsensor") | Some("radio_ok") | Some("vsensor") | Some("vvar")) {
            let sm = blocks::summary(node);
            let sm = sm.trim_matches(|c| c == '〈' || c == '〉');
            let bin = b.next_bin(3);
            let tw = Self::label(b, sm, x + 0.008 + pad0, y, ts, false);
            let w = tw + 0.016 + pad0 + pad1;
            Self::boxx(b, clicks, bin, x, y, w, h, crgb, depth, radius, click, sel, glow);
            return w;
        }
        // 入れ物（演算・比較・機器の値など）：中の入力欄を順に並べる
        let bin = b.next_bin(3);
        let np = join(owner, key(k));
        let mut cx = x + 0.007 + pad0;
        for part in expr_parts(node) {
            match part {
                Part::Text(s) => cx += Self::label(b, &s, cx, y, ts, false) + 0.005,
                Part::Menu(mkey, opts, shown) => {
                    let (hh, ts2) = metrics(depth + 1);
                    let bin2 = b.next_bin(3);
                    let tw = Self::label(b, &format!("{shown} ▼"), cx + 0.006, y, ts2 * 0.92, false);
                    let mw = tw + 0.012;
                    let n2 = np.clone();
                    let act = on(move |s, c| s.menu_click(c, n2.clone(), mkey, &opts));
                    Self::boxx(b, clicks, bin2, cx, y, mw, hh, dim(crgb, 0.75), depth + 1, Radius::R(0.5), act, false, self.hinted(&np, mkey));
                    cx += mw + 0.005;
                }
                Part::Child(ck, ckind) => cx += self.draw_slot(b, clicks, &np, ck, ckind, cx, y, depth + 1, Some(crgb)) + 0.005,
            }
        }
        let w = cx - x + 0.002 + pad1;
        Self::boxx(b, clicks, bin, x, y, w, h, crgb, depth, radius, click, sel, glow);
        w
    }

    fn flush(b: &mut Builder<'_>, clicks: &mut Clicks) {
        clicks.sort_by_key(|c| c.0);
        for (_, r, a) in clicks.drain(..) {
            b.click_area(r, a);
        }
    }

    fn draw_rows(&mut self, b: &mut Builder<'_>) {
        let rows = self.flatten();
        let n = rows.len();
        self.scroll = self.scroll.min(n.saturating_sub(VISIBLE));
        let mut y = AREA_TOP;
        let t = tables();
        let cat_color = |c: &str| t.cat_color(c).unwrap_or([0.4, 0.4, 0.4]);
        let hint_ins = self.hint.as_ref().filter(|h| h.kind == "insert").cloned();
        let mut clicks: Clicks = vec![];
        for (ri, r) in rows.iter().enumerate().skip(self.scroll).take(VISIBLE) {
            let x0 = AREA_X0 + r.depth as f64 * 0.035;
            let w = AREA_X1 - x0;
            if let Some(h) = &hint_ins {
                if (r.kind == "block" || r.kind == "end") && h.list.as_ref() == Some(&r.list) && h.index == Some(r.index) {
                    // ここに入れる：行の上に光る線と印
                    b.panel(x0 + w / 2.0, y + ROW_H * 0.5, w, 0.005, c3(HINT_RGB));
                    ut(b, "◀ ここに入れる", AREA_X1 - 0.005, y + ROW_H * 0.5, 0.55, (0.5, 0.0), c3(HINT_RGB));
                }
            }
            let selected = self.same_sel(r);
            let pick = move |s: &mut BlockEditor, cx: &mut Cx<'_, PlayCtx>| s.select_row(cx, ri);
            match r.kind {
                "gap" => {
                    y -= ROW_H * 0.6;
                    continue;
                }
                "end" => {
                    let txt = if r.text.is_empty() { "＋ ここに追加" } else { &r.text };
                    let c = if selected { rgb(0.35, 0.4, 0.5) } else { rgb(0.12, 0.13, 0.17) };
                    b.button(txt, x0 + w / 2.0, y, w, ROW_H * 0.8,
                             Btn::new().color(c).text_size(TEXT_UNIT * 0.55).text_color(color::LIGHT_GRAY).left(w * 0.02), on(pick));
                    y -= ROW_H;
                    continue;
                }
                "label" => {
                    let node = val_at(&self.prog, &r.node).cloned().unwrap_or(Val::Null);
                    let cat = t.statements.get(type_of(&node)).map(|s| s.s("cat", "control").to_string()).unwrap_or_else(|| "control".into());
                    b.panel(x0 + w / 2.0, y, w, ROW_H * 0.85, c3(dim(cat_color(&cat), 0.8)));
                    ut(b, &r.text, x0 + 0.01, y, 0.75, (-0.5, 0.0), color::WHITE);
                    y -= ROW_H;
                    continue;
                }
                _ => {}
            }
            let node = val_at(&self.prog, &r.node).cloned().unwrap_or(Val::Null);
            let ty = type_of(&node).to_string();
            let spec = t.statements.get(&ty).cloned().unwrap_or_else(|| serde_json::json!({"label": if ty.is_empty() { "?" } else { &ty }, "cat": "control"}));
            let crgb = cat_color(spec.s("cat", "control"));
            let c = if selected { [(crgb[0] * 1.25).min(1.0), (crgb[1] * 1.25).min(1.0), (crgb[2] * 1.25).min(1.0)] } else { dim(crgb, 0.8) };
            b.button("", x0 + w / 2.0, y, w, ROW_H * 0.88, Btn::new().color(c3(c)), on(pick));
            if selected {
                b.panel(x0 - 0.006, y, 0.006, ROW_H * 0.88, color::WHITE);
            }
            let mut x = x0 + 0.01;
            let mut parts = blocks::label_parts(spec.s("label", "?")).unwrap_or_default();
            if truthy_k(&spec, "hat") {
                parts.insert(0, ("text", "▶ ".into()));
            }
            for (pk, ps) in parts {
                if pk == "text" {
                    let id = ut(b, &ps, x, y, 0.75, (-0.5, 0.0), color::WHITE);
                    x += b.text_size(id).0;
                } else {
                    let sk = {
                        let spec_slots = spec.get("slots").and_then(|s| s.get(&ps)).map(crate::script::pyfmt::py_str);
                        spec_slots.unwrap_or_else(|| "num".into())
                    };
                    x += self.draw_slot(b, &mut clicks, &r.node, &ps, &sk, x, y, 0, None) + 0.006;
                }
            }
            Self::flush(b, &mut clicks);
            y -= ROW_H;
        }
        // スクロール位置
        if n > VISIBLE {
            ut(b, &format!("{}〜{} / {} 行（ホイールでスクロール）", self.scroll + 1, n.min(self.scroll + VISIBLE), n), AREA_X1, -0.43, 0.55,
               (0.5, 0.0), color::LIGHT_GRAY);
        }
    }

    fn glow(b: &mut Builder<'_>, x: f64, y: f64, w: f64, h: f64) {
        b.mark("hint:palette", [x - w / 2.0, y - h / 2.0, x + w / 2.0, y + h / 2.0]);
        b.tris(&shape_tris(x - w / 2.0 - 0.007, y, w + 0.014, h + 0.014, Radius::R(0.3)), c3(HINT_RGB));
    }

    /// ヒントで光らせるパレット：(カテゴリ, 文のブロックの種類, 式ブロックのノード)
    fn hint_palette(&self) -> (Option<String>, Option<String>, Option<Val>) {
        let Some(h) = &self.hint else { return (None, None, None) };
        let t = tables();
        if h.kind == "insert" {
            let ty = h.ty.as_ref().and_then(|v| v.as_str()).unwrap_or("").to_string();
            let cat = t.statements.get(&ty).map(|s| s.s("cat", "").to_string());
            return (cat, Some(ty), None);
        }
        if h.kind == "expr" {
            let n = h.node.clone().unwrap_or(Val::Null);
            let mut cat = t.expr_palette.iter().find(|e| type_of(&e.2) == type_of(&n) && e.2.get("name") == n.get("name")).map(|e| e.0.clone());
            if cat.is_none() {
                cat = match type_of(&n) {
                    "vvar" => Some("vec".into()),
                    "var" => Some("var".into()),
                    _ => None,
                };
            }
            return (cat, None, Some(n));
        }
        (None, None, None)
    }

    fn draw_palette(&mut self, b: &mut Builder<'_>, w: &mut World) {
        let allowed = w.block_categories(); // シナリオでは章ごとに出す種類を絞る
        let (cats, stmts, expr_pal) = {
            let t = tables();
            let cats: Vec<(String, String, [f64; 3])> = t.categories.iter().filter(|c| allowed.as_ref().map_or(true, |a| a.contains(&c.0))).cloned().collect();
            let stmts: Vec<(String, Val)> = t.statements.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
            (cats, stmts, t.expr_palette.clone())
        };
        if !cats.is_empty() && !cats.iter().any(|c| c.0 == self.cat) {
            self.cat = cats[0].0.clone();
        }
        let cat = self.cat.clone();
        let (want_cat, want_kind, want_node) = self.hint_palette();
        for (k, (cid, name, crgb)) in cats.iter().enumerate() {
            let x = -0.79 + (k % 2) as f64 * 0.17;
            let y = 0.42 - (k / 2) as f64 * 0.042;
            let cc = if *cid == cat { c3(*crgb) } else { c3(dim(*crgb, 0.45)) };
            if want_cat.as_deref() == Some(cid) && *cid != cat {
                Self::glow(b, x, y, 0.165, 0.036);
            }
            let id = cid.clone();
            ub(b, name, x, y, 0.165, 0.036, cc, 0.65, on(move |s, cx| {
                s.cat = id.clone();
                cx.rebuild();
            }));
        }
        let mut y = 0.42 - cats.len().div_ceil(2) as f64 * 0.042 - 0.024;
        let crgb = cats.iter().find(|c| c.0 == cat).map(|c| c.2).unwrap_or([0.4, 0.4, 0.4]);
        for (kind, spec) in &stmts {
            if spec.s("cat", "") != cat || truthy_k(spec, "hidden") || !w.block_allowed(kind) {
                continue;
            }
            let mut label: String = blocks::label_parts(spec.s("label", "")).unwrap_or_default().into_iter()
                .map(|(k, s)| if k == "slot" { "□".to_string() } else { s }).collect();
            if truthy_k(spec, "hat") {
                label = format!("▶ {label}");
            }
            if want_kind.as_deref() == Some(kind) {
                Self::glow(b, -0.705, y, 0.34, 0.036);
            }
            let kd = kind.clone();
            b.button(&label, -0.705, y, 0.34, 0.036, Btn::new().color(c3(crgb)).text_size(TEXT_UNIT * 0.6).left(0.01),
                     on(move |s, cx| s.insert(cx, &kd)));
            y -= 0.041;
        }
        // 式ブロック（値・条件）：選んだ入力欄に入る
        let mut items: Vec<(String, Val)> = expr_pal.iter().filter(|e| e.0 == cat).map(|e| (e.1.clone(), e.2.clone())).collect();
        if cat == "var" {
            for n in self.var_names(false) {
                items.push((n.clone(), serde_json::json!({"type": "var", "name": n})));
            }
        }
        if cat == "vec" {
            for n in self.var_names(true) {
                items.push((n.clone(), serde_json::json!({"type": "vvar", "name": n})));
            }
        }
        let mut best: Option<usize> = None;
        if let Some(wn) = &want_node {
            let same: Vec<usize> = (0..items.len()).filter(|&i| type_of(&items[i].1) == type_of(wn) && items[i].1.get("name") == wn.get("name")).collect();
            let exact: Vec<usize> = same.iter().copied()
                .filter(|&i| MENU_FIELDS.iter().all(|f| wn.get(*f).map_or(true, |v| items[i].1.get(*f) == Some(v)))).collect();
            best = exact.first().or(same.first()).copied();
        }
        if !items.is_empty() {
            ut(b, "値・条件のブロック（選んだ枠に入る）", -0.87, y + 0.018, 0.55, (-0.5, 0.5), color::LIGHT_GRAY);
            y -= 0.022;
            // 下にはみ出すときは行をつめて、全部見せる（はみ出したブロックは押せず、章が進まなかった。X-112）
            let wide = |label: &str| if label.chars().count() <= 8 { 0.165 } else { 0.34 };
            let (mut rows, mut rx) = (0usize, -0.875);
            for (label, _) in &items {
                if rx + wide(label) > -0.53 {
                    rx = -0.875;
                    rows += 1;
                }
                rx += wide(label) + 0.01;
            }
            let step = ((y + 0.42) / rows.max(1) as f64).clamp(0.02, 0.04);
            let mut x = -0.875;
            for (i, (label, n)) in items.iter().enumerate() {
                let w = wide(label);
                if x + w > -0.53 {
                    x = -0.875;
                    y -= step;
                }
                if best == Some(i) {
                    Self::glow(b, x + w / 2.0, y, w, step * 0.85);
                }
                self.reporter_btn(b, label, n, x + w / 2.0, y, w, step * 0.85);
                x += w + 0.01;
            }
            y -= 0.03;
        }
        if y > -0.36 {
            ut(b, "入力欄を押して選んでから、値・条件のブロックを押す。\n入力欄をもう一度押すと数値などを入力", -0.87, y - 0.01, 0.55, (-0.5, 0.5),
               color::LIGHT_GRAY);
        }
    }

    /// パレットの式ブロック（丸い形。条件は角ばった形、矢印は矢印の形）
    fn reporter_btn(&self, b: &mut Builder<'_>, label: &str, node: &Val, x: f64, y: f64, w: f64, h: f64) {
        let kind = blocks::value_kind(node);
        let erg = expr_rgb(node);
        let ok = self.slot_sel.as_ref().map_or(true, |s| blocks::fits(node, s.kind.split(':').next().unwrap_or("")));
        let c = if ok { erg } else { dim(erg, 0.4) };
        let text = if kind != Some("bool") { label.replace('□', "○") } else { label.to_string() };
        let radius = match kind {
            Some("vec") => Radius::Arrow,
            Some("bool") => Radius::R(0.18),
            _ => Radius::R(0.5),
        };
        b.tris(&shape_tris(x - w / 2.0, y, w, h, radius), c3(c));
        ut(b, &text, x, y, 0.58 * (h / 0.034).max(0.8), (0.0, 0.0), color::WHITE);
        let n = node.clone();
        b.click_area([x - w / 2.0, y - h / 2.0, x + w / 2.0, y + h / 2.0], on(move |s, cx| s.put_reporter(cx, &n)));
    }

    fn draw_right(&mut self, b: &mut Builder<'_>) {
        let x = 0.665;
        let blue = color::BUTTON;
        ub(b, "このコンピューターの名前を変更", x, 0.475, 0.4, 0.035, blue, 0.7, on(|s, cx| s.open_rename(cx)));
        ut(b, "ファイル名", x - 0.2, 0.43, 0.7, (-0.5, 0.5), color::WHITE);
        ub(b, "別のファイルを開く ▶", x + 0.1, 0.422, 0.2, 0.032, blue, 0.6, on(|s, cx| s.open_next_file(cx)));
        b.field("name", x, 0.38, 0.4, 0.04, Fld::new(self.base.clone()).limit(30).chars(NAME_CHARS));
        ub(b, "保存", x - 0.1, 0.32, 0.19, 0.04, rgb(0.2, 0.45, 0.3), 0.7, on(|s, cx| {
            s.save(cx);
        }));
        ub(b, "保存して実行", x + 0.1, 0.32, 0.19, 0.04, rgb(0.2, 0.5, 0.3), 0.7, on(|s, cx| s.save_and_run(cx)));
        ub(b, "停止", x - 0.1, 0.275, 0.19, 0.04, rgb(0.5, 0.25, 0.2), 0.7, on(|s, cx| s.stop(cx)));
        ub(b, "Python をコピー", x + 0.1, 0.275, 0.19, 0.04, blue, 0.7, on(|s, cx| s.copy_python(cx)));
        ub(b, "Python で開く", x - 0.1, 0.23, 0.19, 0.04, blue, 0.7, on(|s, cx| s.open_python(cx)));
        ub(b, "閉じる", x + 0.1, 0.23, 0.19, 0.04, rgb(0.3, 0.3, 0.33), 0.7, on(|s, cx| s.close(cx)));
        ut(b, "選んだブロック", x - 0.2, 0.18, 0.7, (-0.5, 0.5), color::WHITE);
        ub(b, "▲ 上へ", x - 0.1, 0.135, 0.19, 0.04, blue, 0.7, on(|s, cx| s.move_sel(cx, -1)));
        ub(b, "▼ 下へ", x + 0.1, 0.135, 0.19, 0.04, blue, 0.7, on(|s, cx| s.move_sel(cx, 1)));
        ub(b, "複製", x - 0.1, 0.09, 0.19, 0.04, blue, 0.7, on(|s, cx| s.duplicate(cx)));
        ub(b, "削除", x + 0.1, 0.09, 0.19, 0.04, rgb(0.5, 0.2, 0.2), 0.7, on(|s, cx| s.delete(cx)));
        self.status_id = Some(ut(b, &self.status, x - 0.2, 0.045, 0.62, (-0.5, 0.5), color::ORANGE));
        self.info = Some(ut(b, "", x - 0.2, -0.04, 0.62, (-0.5, 0.5), color::WHITE));
        self.log = Some(ut(b, "", x - 0.2, -0.17, 0.58, (-0.5, 0.5), color::LIGHT_GRAY));
        ut(b, "左のブロックを押すと、選んだ行の下（「＋ここに追加」を選べばその中）に入ります。白い枠をクリックすると値やセンサー・計算を選べます。 Ctrl+S 保存 / Ctrl+R 保存して実行",
           -0.87, -0.455, 0.6, (-0.5, 0.5), color::LIGHT_GRAY);
    }

    // ------------------------------------------------------------------
    // 値を選ぶ窓
    // ------------------------------------------------------------------
    fn open_dialog(&mut self, cx: &mut Cx<'_, PlayCtx>, owner: ValPath, k: &str, kind: &str) {
        self.dialogs.push(Slot { owner, key: k.to_string(), kind: kind.to_string() });
        self.dlg_seq += 1;
        cx.rebuild();
    }
    fn close_dialog(&mut self, cx: &mut Cx<'_, PlayCtx>, all: bool) {
        if all {
            self.dialogs.clear();
        } else {
            self.dialogs.pop();
        }
        self.dlg_seq += 1;
        cx.rebuild();
    }
    fn set_value(&mut self, cx: &mut Cx<'_, PlayCtx>, owner: &ValPath, k: &str, v: Val, stay: bool) {
        self.set_at(owner, k, v);
        self.dirty = true;
        self.discard_armed = false;
        if !stay {
            self.close_dialog(cx, false);
        } else {
            cx.rebuild();
        }
    }
    /// 押すと値を入れるボタンの動き
    fn sv(owner: &ValPath, k: &str, v: Val, stay: bool) -> Act {
        let (o, kk) = (owner.clone(), k.to_string());
        on(move |s, cx| s.set_value(cx, &o, &kk, v.clone(), stay))
    }

    /// 種類を順に変えるボタン（演算・比較・関数など）：(表示, 押したときの動き)
    fn op_cycle(&self, cur_path: &ValPath, cur: &Val) -> Option<(String, Act)> {
        let t = tables();
        let keys = |m: &indexmap::IndexMap<String, String>| m.keys().cloned().collect::<Vec<_>>();
        let (ops, k): (Vec<String>, &str) = match type_of(cur) {
            "op" => (keys(&t.ops), "op"),
            "cmp" => (keys(&t.cmps), "op"),
            "logic" => (vec!["and".into(), "or".into()], "op"),
            "func" => (keys(&t.funcs), "fn"),
            "devval" => (keys(&t.devprops), "prop"),
            "devbool" => (keys(&t.devbools), "prop"),
            "vop" => (keys(&t.vops), "op"),
            "vscale" => (keys(&t.vscales), "op"),
            "vcomp" => (keys(&t.vcomps), "axis"),
            "vec" => (t.vframes.clone(), "frame"),
            _ => return None,
        };
        let cv = cur.get(k).map(crate::script::pyfmt::py_str).unwrap_or_default();
        let shown = match cv.as_str() {
            "and" => "かつ".to_string(),
            "or" => "または".to_string(),
            _ => cv.clone(),
        };
        let p = cur_path.clone();
        Some((shown, on(move |s, cx| {
            let v = s.get_at(&p, k).as_str().unwrap_or("").to_string();
            let i = ops.iter().position(|o| *o == v).map_or(0, |i| (i + 1) % ops.len().max(1));
            if let Some(o) = ops.get(i) {
                s.set_at(&p, k, Val::String(o.clone()));
            }
            s.dirty = true;
            cx.rebuild();
        })))
    }

    /// items: [(表示, 動き, 色)] を並べる。次の y を返す
    fn grid(b: &mut Builder<'_>, items: Vec<(String, Act, Rgba)>, y: f64, cols: usize, w: f64) -> f64 {
        let n = items.len();
        for (k, (label, act, c)) in items.into_iter().enumerate() {
            let x = -0.45 + (k % cols) as f64 * (w + 0.02);
            let yy = y - (k / cols) as f64 * 0.045;
            ub(b, &label, x, yy, w, 0.038, c, 0.62, act);
        }
        y - n.div_ceil(cols) as f64 * 0.045 - 0.01
    }

    /// 文字を入れる行（「決定」か Enter で on_ok(文字)）
    fn input_row(&self, b: &mut Builder<'_>, y: f64, label: &str, value: &str, chars: &str,
                 on_ok: impl Fn(&mut BlockEditor, &mut Cx<'_, PlayCtx>, String) + Clone + 'static) -> f64 {
        let fk = format!("dlg{}", self.dlg_seq);
        ut(b, label, -0.6, y, 0.7, (-0.5, 0.0), color::WHITE);
        let (k1, f1) = (fk.clone(), on_ok.clone());
        let go = move |s: &mut BlockEditor, cx: &mut Cx<'_, PlayCtx>| {
            let t = cx.field_text(&k1).trim().to_string();
            f1(s, cx, t);
        };
        b.field(&fk, 0.02, y, 0.34, 0.04, Fld::new(value).limit(40).chars(chars).active(true).submit(on(go.clone())));
        ub(b, "決定", 0.26, y, 0.1, 0.04, rgb(0.2, 0.45, 0.3), 0.7, on(go));
        y - 0.055
    }

    fn draw_dialog(&self, b: &mut Builder<'_>, w: &World) {
        let Some(last) = self.dialogs.last().cloned() else { return };
        let (node, k, kind) = (last.owner, last.key, last.kind);
        let cur = self.get_at(&node, &k);
        let hw = b.half_width() + 0.1;
        b.rect([-hw, -0.6, hw, 0.6], rgba(0.0, 0.0, 0.0, 0.55));
        b.click_area([-hw, -0.6, hw, 0.6], on(|_, _| {}));
        b.panel(0.0, 0.0, 1.25, 0.9, rgb(0.1, 0.11, 0.15));
        let base = kind.split(':').next().unwrap_or("").to_string();
        let kind_name = match base.as_str() {
            "num" => "数値",
            "bool" => "条件",
            "text" => "文字",
            "key" => "キー",
            "var" => "変数",
            "vec" => "矢印",
            "vvar" => "矢印の変数",
            _ if kind.starts_with("dev") => "機器",
            _ => "選択",
        };
        ut(b, &format!("入力欄（{kind_name}）を設定"), -0.6, 0.42, 1.0, (-0.5, 0.5), color::WHITE);
        ut(b, &format!("今の値: {}", blocks::summary(&cur)), -0.6, 0.37, 0.8, (-0.5, 0.5), color::LIGHT_GRAY);
        let mut y = 0.30;
        // 組み合わせの式なら、中身を編集できるようにする
        let children = if cur.is_object() { blocks::expr_children(&cur) } else { vec![] };
        let combo = cur.is_object() && ["op", "cmp", "logic", "func"].contains(&type_of(&cur));
        let cur_path = join(&node, key(&k));
        if !children.is_empty() || combo {
            let mut x = -0.6;
            ut(b, "中身:", x, y, 0.75, (-0.5, 0.0), color::WHITE);
            x += 0.07;
            if let Some((name, act)) = self.op_cycle(&cur_path, &cur) {
                ub(b, &format!("種類: {name}  ⟳"), x + 0.1, y, 0.2, 0.04, color::BUTTON, 0.7, act);
                x += 0.215;
            }
            for (ck, ckind) in children {
                let label = format!("{ck}: {}", blocks::summary(cur.get(ck).unwrap_or(&Val::Null)));
                let bw = 0.5f64.min(0.14f64.max(label.chars().count() as f64 * 0.013));
                let p = cur_path.clone();
                b.button(&label, x + bw / 2.0, y, bw, 0.04, Btn::new().color(rgb(0.85, 0.85, 0.85)).text_color(color::BLACK).text_size(TEXT_UNIT * 0.7),
                         on(move |s, cx| s.open_dialog(cx, p.clone(), ck, ckind)));
                x += bw + 0.01;
            }
            y -= 0.06;
        }
        ut(b, "置き換える:", -0.6, y, 0.75, (-0.5, 0.0), color::LIGHT_GRAY);
        y -= 0.045;
        self.options(b, w, &node, &k, &kind, &cur, y);
        if self.dialogs.len() > 1 {
            ub(b, "◀ 戻る", 0.36, -0.40, 0.15, 0.04, color::BUTTON, 0.7, on(|s, cx| s.close_dialog(cx, false)));
        }
        ub(b, "閉じる", 0.53, -0.40, 0.15, 0.04, rgb(0.3, 0.3, 0.33), 0.7, on(|s, cx| s.close_dialog(cx, true)));
    }

    #[allow(clippy::too_many_arguments)]
    fn options(&self, b: &mut Builder<'_>, w: &World, node: &ValPath, k: &str, kind: &str, cur: &Val, y: f64) -> f64 {
        let (cat_c, keys_list, sensors, vsensors, expr_pal) = {
            let t = tables();
            let cc: HashMap<String, [f64; 3]> = t.categories.iter().map(|c| (c.0.clone(), c.2)).collect();
            (cc, t.keys.clone(), t.sensors.clone(), t.vsensors.clone(), t.expr_palette.clone())
        };
        let cc = |n: &str| c3(dim(cat_c.get(n).copied().unwrap_or([0.4, 0.4, 0.4]), 0.9));
        let (sens_c, op_c, var_c, vec_c) = (cc("sensor"), cc("op"), cc("var"), cc("vec"));
        let grey = rgb(0.3, 0.3, 0.4);
        let base = kind.split(':').next().unwrap_or("");
        let after = kind.split_once(':').map(|x| x.1).unwrap_or("");
        let sv = |v: Val, stay: bool| Self::sv(node, k, v, stay);
        let json = |v: serde_json::Value| v;
        match base {
            "key" => {
                let items = keys_list.iter().map(|x| (x.clone(), sv(Val::String(x.clone()), false), grey)).collect();
                return Self::grid(b, items, y, 5, 0.2);
            }
            "choice" => {
                let items = after.split('|').map(|o| (o.to_string(), sv(Val::String(o.to_string()), false), grey)).collect();
                return Self::grid(b, items, y, 4, 0.27);
            }
            "dev" => {
                let mut items = vec![("すべて".to_string(), sv(Val::String("*".into()), false), grey)];
                for n in self.device_names(w, Some(after)) {
                    items.push((n.clone(), sv(Val::String(n), false), rgb(0.25, 0.4, 0.6)));
                }
                let y = Self::grid(b, items, y, 4, 0.27);
                ut(b, "同じ名前の機器はまとめて動きます", -0.6, y, 0.65, (-0.5, 0.5), color::LIGHT_GRAY);
                return y - 0.04;
            }
            "var" | "vvar" => {
                let c = if base == "vvar" { vec_c } else { var_c };
                let items = self.var_names(base == "vvar").into_iter().map(|n| (n.clone(), sv(Val::String(n), false), c)).collect();
                let y = Self::grid(b, items, y, 4, 0.27);
                let (o, kk) = (node.clone(), k.to_string());
                return self.input_row(b, y, "新しい変数名（半角英数字）", "", NAME_CHARS, move |s, cx, t| {
                    if !t.is_empty() {
                        s.set_value(cx, &o, &kk, Val::String(t), false);
                    }
                });
            }
            "vec" => {
                let items = vsensors.iter().map(|(id, (name, _))| (name.clone(), sv(json(serde_json::json!({"type": "vsensor", "name": id})), false), vec_c)).collect();
                let mut y = Self::grid(b, items, y, 4, 0.24);
                let mut ops = vec![];
                for (_, label, n) in &expr_pal {
                    if blocks::value_kind(n) == Some("vec") && type_of(n) != "vsensor" {
                        let mut nn = n.clone();
                        if blocks::value_kind(cur) == Some("vec") && nn.get("a").is_some() {
                            nn["a"] = cur.clone();
                        }
                        ops.push((label.clone(), sv(nn, true), vec_c));
                    }
                }
                y = Self::grid(b, ops, y, 3, 0.33);
                let vitems = self.var_names(true).into_iter().map(|n| (n.clone(), sv(serde_json::json!({"type": "vvar", "name": n}), false), vec_c)).collect();
                return Self::grid(b, vitems, y, 6, 0.16);
            }
            "num" | "text" => {
                let mut y = y;
                let isd = cur.is_object();
                let (o, kk) = (node.clone(), k.to_string());
                if base == "num" {
                    let v0 = if isd && type_of(cur) == "num" { blocks::fmt_num(cur.get("v").unwrap_or(&Val::Null)) } else { String::new() };
                    y = self.input_row(b, y, "数値を入力", &v0, "0123456789.-", move |s, cx, t| {
                        s.set_value(cx, &o, &kk, serde_json::json!({"type": "num", "v": to_float(&t)}), false);
                    });
                } else {
                    let v0 = if isd && type_of(cur) == "text" { cur.s("v", "").to_string() } else { String::new() };
                    let chars = format!("{NAME_CHARS}{TEXT_EXTRA}");
                    y = self.input_row(b, y, "文字を入力（半角）", &v0, &chars, move |s, cx, t| {
                        s.set_value(cx, &o, &kk, serde_json::json!({"type": "text", "v": t}), false);
                    });
                    let a = if isd { cur.clone() } else { serde_json::json!({"type": "text", "v": ""}) };
                    let j = serde_json::json!({"type": "join", "a": a, "b": {"type": "sensor", "name": "altitude"}});
                    y = Self::grid(b, vec![("□ と □ をつなぐ".to_string(), sv(j, true), op_c)], y, 4, 0.27);
                }
                let mut items: Vec<(String, Act, Rgba)> =
                    sensors.iter().map(|(id, (name, _))| (name.clone(), sv(serde_json::json!({"type": "sensor", "name": id}), false), sens_c)).collect();
                items.push(("機器の値…".into(), sv(serde_json::json!({"type": "devval", "dev": "*", "prop": "角度"}), true), sens_c));
                items.push(("通信の受信値…".into(), sv(serde_json::json!({"type": "radio_val", "ch": {"type": "text", "v": "ch1"}}), true), cc("radio")));
                for (_, label, n) in &expr_pal {
                    if matches!(type_of(n), "vlen" | "vcomp") {
                        items.push((label.replace('→', "矢印"), sv(n.clone(), true), vec_c));
                    }
                }
                y = Self::grid(b, items, y, 5, 0.2);
                let mut ops = vec![];
                for (_, label, n) in &expr_pal {
                    if matches!(type_of(n), "op" | "func" | "random") {
                        let mut nn = n.clone();
                        if isd && ["num", "sensor", "var", "op", "func"].contains(&type_of(cur)) {
                            nn["a"] = cur.clone();
                        }
                        ops.push((label.clone(), sv(nn, true), op_c));
                    }
                }
                y = Self::grid(b, ops, y, 4, 0.24);
                let vitems = self.var_names(false).into_iter().map(|n| (n.clone(), sv(serde_json::json!({"type": "var", "name": n}), false), var_c)).collect();
                return Self::grid(b, vitems, y, 6, 0.16);
            }
            "bool" => {
                let isd = cur.is_object();
                let mut items = vec![];
                for (_, label, n) in &expr_pal {
                    let ty = type_of(n);
                    if ["cmp", "logic", "not", "key", "devbool", "radio_has", "radio_ok"].contains(&ty) {
                        let mut nn = n.clone();
                        if ty == "cmp" {
                            nn["a"] = serde_json::json!({"type": "sensor", "name": "altitude"});
                            nn["b"] = serde_json::json!({"type": "num", "v": 10});
                        }
                        if (ty == "logic" || ty == "not") && isd {
                            nn["a"] = cur.clone();
                        }
                        items.push((label.clone(), sv(nn, true), op_c));
                    }
                }
                items.push(("はい（常に成り立つ）".into(), sv(serde_json::json!({"type": "bool", "v": true}), false), op_c));
                items.push(("いいえ".into(), sv(serde_json::json!({"type": "bool", "v": false}), false), op_c));
                return Self::grid(b, items, y, 3, 0.33);
            }
            _ => {}
        }
        y
    }

    // ------------------------------------------------------------------
    // 編集
    // ------------------------------------------------------------------
    /// 入力欄を押した：1 回目は選ぶ（パレットの式ブロックがここに入る）、選んである欄をもう一度押すと値の入力
    fn slot_click(&mut self, cx: &mut Cx<'_, PlayCtx>, owner: ValPath, k: &str, kind: &str) {
        if self.is_sel(&owner, k) {
            return self.open_dialog(cx, owner, k, kind);
        }
        self.slot_sel = Some(Slot { owner, key: k.to_string(), kind: kind.to_string() });
        self.set_status(cx, "左の「値・条件のブロック」を押すとここに入ります（もう一度押すと数値などを入力）");
        cx.rebuild();
    }

    /// 演算の種類・機器の値の種類などの ▼：かつ／または は押すたびに切り替え、ほかは選ぶ窓
    fn menu_click(&mut self, cx: &mut Cx<'_, PlayCtx>, node: ValPath, k: &str, opts: &[String]) {
        let cur = val_at(&self.prog, &node).cloned().unwrap_or(Val::Null);
        if k == "op" && type_of(&cur) == "logic" {
            let nv = if cur.s("op", "") == "and" { "or" } else { "and" };
            self.set_at(&node, "op", Val::String(nv.into()));
            self.dirty = true;
            cx.rebuild();
            return;
        }
        self.open_dialog(cx, node, k, &format!("choice:{}", opts.join("|")));
    }

    /// パレットの式ブロックを、選んだ入力欄に入れる（演算などは、今の値を左側に入れたまま包む）
    fn put_reporter(&mut self, cx: &mut Cx<'_, PlayCtx>, node: &Val) {
        let mut ssel = self.slot_sel.clone();
        if let Some(h) = &self.hint {
            if h.kind == "expr" {
                let hn = h.node.clone().unwrap_or(Val::Null);
                if type_of(node) == type_of(&hn) && node.get("name") == hn.get("name") {
                    // ヒントの欄に入れる
                    if let (Some(o), Some(k), Some(sl)) = (&h.owner, &h.key, &h.slot) {
                        ssel = Some(Slot { owner: o.clone(), key: k.clone(), kind: sl.clone() });
                    }
                }
            }
        }
        let Some(ssel) = ssel else {
            return self.set_status(cx, "先に、入れたい入力欄（白い枠など）を押して選んでください");
        };
        let base = ssel.kind.split(':').next().unwrap_or("").to_string();
        let vbase = ["num", "bool", "text", "vec"];
        if !vbase.contains(&base.as_str()) || !blocks::fits(node, &base) {
            let need = match base.as_str() {
                "num" => "数値",
                "bool" => "条件",
                "text" => "文字",
                "vec" => "矢印",
                _ => "選ぶだけ",
            };
            return self.set_status(cx, &format!("この欄（{need}）には入れられません"));
        }
        let mut nn = node.clone();
        let cur = self.get_at(&ssel.owner, &ssel.key);
        let children = blocks::expr_children(&nn);
        let np = join(&ssel.owner, key(&ssel.key));
        let mut nxt: Option<Slot> = None;
        if let Some((c0, c0k)) = children.first().copied() {
            if vbase.contains(&c0k) {
                let vkc = blocks::value_kind(&cur);
                if vkc.is_some() && blocks::fits(&cur, c0k) && !(c0k == "text" && vkc == Some("vec")) {
                    nn[c0] = cur.clone(); // 今の値を左側に
                    if let Some((c1, c1k)) = children.get(1) {
                        nxt = Some(Slot { owner: np.clone(), key: c1.to_string(), kind: c1k.to_string() });
                    }
                } else {
                    nxt = Some(Slot { owner: np.clone(), key: c0.to_string(), kind: c0k.to_string() });
                }
            }
        }
        self.set_at(&ssel.owner, &ssel.key, nn);
        self.slot_sel = Some(nxt.unwrap_or(ssel));
        self.dirty = true;
        self.discard_armed = false;
        self.refresh_hint(cx, true);
        cx.rebuild();
    }

    fn select_row(&mut self, cx: &mut Cx<'_, PlayCtx>, ri: usize) {
        let rows = self.flatten();
        if let Some(r) = rows.get(ri) {
            self.sel = Some(Sel { list: r.list.clone(), index: r.index, kind: r.kind });
        }
        cx.rebuild();
    }

    fn changed(&mut self, cx: &mut Cx<'_, PlayCtx>) {
        self.dirty = true;
        self.discard_armed = false;
        self.slot_sel = None; // 行が動くと場所が変わるので
        self.dialogs.clear();
        self.refresh_hint(cx, true);
        cx.rebuild();
    }

    fn insert(&mut self, cx: &mut Cx<'_, PlayCtx>, kind: &str) {
        let spec = match tables().statements.get(kind) {
            Some(s) => s.clone(),
            None => return,
        };
        let Ok(mut node) = blocks::new_stmt(kind) else { return };
        if let Some(Val::Object(slots)) = spec.get("slots") {
            for (sl, k) in slots {
                if let Some(dk) = k.as_str().and_then(|k| k.strip_prefix("dev:")) {
                    let names = self.device_names(&cx.app.world, Some(dk));
                    if names.len() == 1 {
                        node[sl.as_str()] = Val::String(names[0].clone());
                    }
                }
            }
        }
        let sp = vec![key("scripts")];
        let n_scripts = val_at(&self.prog, &sp).and_then(|l| l.as_array()).map_or(0, |a| a.len());
        let hint_here = self.hint.as_ref().filter(|h| h.kind == "insert" && h.ty.as_ref().and_then(|v| v.as_str()) == Some(kind))
            .and_then(|h| Some((h.list.clone()?, h.index?)));
        if truthy_k(&spec, "hat") {
            if let Some(l) = self.list_mut(&sp) {
                l.push(node);
            }
            self.sel = Some(Sel { list: sp, index: n_scripts, kind: "block" });
        } else if let Some((lp, i)) = hint_here {
            // ヒントの所に入れる
            if let Some(l) = self.list_mut(&lp) {
                let i = i.min(l.len());
                l.insert(i, node);
                self.sel = Some(Sel { list: lp, index: i, kind: "block" });
            }
        } else {
            let mut target: Option<(ValPath, usize)> = None;
            if let Some(s) = &self.sel {
                let len = val_at(&self.prog, &s.list).and_then(|l| l.as_array()).map_or(0, |a| a.len());
                if s.kind == "end" && s.list != sp {
                    target = Some((s.list.clone(), s.index));
                } else if s.kind == "block" && s.list == sp && s.index < n_scripts {
                    target = Some((join(&join(&sp, Seg::Idx(s.index)), key("body")), 0));
                } else if s.kind == "block" && s.index < len {
                    target = Some((s.list.clone(), s.index + 1));
                }
            }
            let (lp, idx) = match target {
                Some(t) => t,
                None => {
                    if n_scripts == 0 {
                        if let (Some(l), Ok(n)) = (self.list_mut(&sp), blocks::new_stmt("on_tick")) {
                            l.push(n);
                        }
                    }
                    let n = val_at(&self.prog, &sp).and_then(|l| l.as_array()).map_or(1, |a| a.len());
                    let bp = join(&join(&sp, Seg::Idx(n - 1)), key("body"));
                    let len = val_at(&self.prog, &bp).and_then(|l| l.as_array()).map_or(0, |a| a.len());
                    (bp, len)
                }
            };
            if let Some(l) = self.list_mut(&lp) {
                let idx = idx.min(l.len());
                l.insert(idx, node);
                self.sel = Some(Sel { list: lp, index: idx, kind: "block" });
            }
        }
        self.ensure_visible();
        self.changed(cx);
    }

    fn ensure_visible(&mut self) {
        let rows = self.flatten();
        if let Some(k) = rows.iter().position(|r| self.same_sel(r)) {
            if k < self.scroll {
                self.scroll = k;
            } else if k >= self.scroll + VISIBLE {
                self.scroll = k + 2 - VISIBLE;
            }
        }
    }

    fn selected_block(&mut self, cx: &mut Cx<'_, PlayCtx>) -> Option<(ValPath, usize)> {
        let Some(s) = self.sel.clone().filter(|s| s.kind == "block") else {
            self.set_status(cx, "ブロックを選んでください");
            return None;
        };
        let len = val_at(&self.prog, &s.list).and_then(|l| l.as_array()).map_or(0, |a| a.len());
        (s.index < len).then_some((s.list, s.index))
    }

    fn move_sel(&mut self, cx: &mut Cx<'_, PlayCtx>, d: i64) {
        let Some((lp, i)) = self.selected_block(cx) else { return };
        let j = i as i64 + d;
        let Some(l) = self.list_mut(&lp) else { return };
        if j >= 0 && (j as usize) < l.len() {
            l.swap(i, j as usize);
            self.sel = Some(Sel { list: lp, index: j as usize, kind: "block" });
            self.changed(cx);
        }
    }

    fn duplicate(&mut self, cx: &mut Cx<'_, PlayCtx>) {
        let Some((lp, i)) = self.selected_block(cx) else { return };
        let Some(l) = self.list_mut(&lp) else { return };
        let n = l[i].clone();
        l.insert(i + 1, n);
        self.sel = Some(Sel { list: lp, index: i + 1, kind: "block" });
        self.changed(cx);
    }

    fn delete(&mut self, cx: &mut Cx<'_, PlayCtx>) {
        let Some((lp, i)) = self.selected_block(cx) else { return };
        let Some(l) = self.list_mut(&lp) else { return };
        l.remove(i);
        let n = l.len();
        self.sel = if n > 0 { Some(Sel { list: lp, index: i.min(n - 1), kind: "block" }) } else { None };
        self.changed(cx);
    }

    // ------------------------------------------------------------------
    // ヒント（MOD の見本と比べる）
    // ------------------------------------------------------------------
    fn hint_key(&self, w: &World) -> (String, String) {
        (w.dir.to_string_lossy().to_string(), format!("{}.blocks.json", self.base))
    }

    /// MOD に見本を聞く（シナリオの課題など。目標が済んだら MOD は None を返す）
    fn poll_solution(&mut self, w: &mut World) {
        let f = format!("{}.blocks.json", self.base);
        self.hint_sol = w.ask_addons(|a, w| a.block_hint(w, &f)).filter(truthy);
    }

    fn refresh_hint(&mut self, cx: &mut Cx<'_, PlayCtx>, force: bool) {
        let k = self.hint_key(&cx.app.world);
        let time = HINT_TIME.with(|m| m.borrow().get(&k).copied().unwrap_or(0.0));
        let h = match &self.hint_sol {
            Some(sol) if time >= HINT_AFTER => blocks::find_hint(&mut self.prog, sol),
            _ => None,
        };
        let sig = format!("{h:?}");
        if let Some(id) = self.hint_id {
            cx.set_text(id, &blocks::hint_text(h.as_ref()));
        }
        self.hint = h;
        if sig != self.hint_sig {
            self.hint_sig = sig;
            if !force {
                cx.rebuild();
            }
        }
    }

    fn title_text(&self, w: &World, base: &str) -> String {
        let Some(i) = self.index(w) else { return "コンピューターが失われました".into() };
        let c = &w.constructs[&self.cid];
        let d = c.devs[i].as_ref().unwrap();
        let run = if d.state.b("running", false) { "実行中" } else { "停止中" };
        let mark = if self.dirty { " ●未保存" } else { "" };
        format!("ブロックプログラム — {}（{}） [{base}]  {run}{mark}", d.name, c.name)
    }
}

fn truthy_k(v: &Val, k: &str) -> bool {
    v.get(k).map_or(false, truthy)
}

impl Screen<PlayCtx> for BlockEditor {
    fn build(&mut self, b: &mut Builder<'_>, play: &mut PlayCtx) {
        let hw = b.half_width() + 0.1;
        b.rect([-hw, -0.6, hw, 0.6], rgba(0.03, 0.035, 0.05, 0.95));
        b.panel((AREA_X0 + AREA_X1) / 2.0, 0.02, AREA_X1 - AREA_X0 + 0.02, 0.86, rgb(0.08, 0.09, 0.12));
        let base = self.base.clone();
        self.title = Some(ut(b, &self.title_text(&play.world, &base), -0.87, 0.485, 1.0, (-0.5, 0.5), color::WHITE));
        self.draw_palette(b, &mut play.world);
        self.draw_rows(b);
        self.draw_right(b);
        self.hint_id = Some(ut(b, &blocks::hint_text(self.hint.as_ref()), AREA_X0, -0.398, 0.62, (-0.5, 0.5), c3(HINT_RGB)));
        self.draw_dialog(b, &play.world);
    }

    fn update(&mut self, cx: &mut Cx<'_, PlayCtx>, dt: f64) {
        let dt = dt.min(0.5);
        if self.hint_sol.is_some() {
            let k = self.hint_key(&cx.app.world);
            HINT_TIME.with(|m| *m.borrow_mut().entry(k).or_insert(0.0) += dt);
        }
        self.hint_poll -= dt;
        if self.hint_poll <= 0.0 {
            self.hint_poll = 1.0;
            self.poll_solution(&mut cx.app.world);
            self.refresh_hint(cx, false);
        }
        self.after_rename(cx);
        let w = &cx.app.world;
        if let Some(i) = self.index(w) {
            let c = &w.constructs[&self.cid];
            let st = &c.devs[i].as_ref().unwrap().state;
            let mut info = vec![format!("状態: {}", if st.b("running", false) { "実行中" } else { "停止中" }),
                                format!("電力: {:.2} MJ", c.status.stored / 1e6)];
            let err = st.s("error", "");
            if !err.is_empty() {
                info.push(format!("エラー: {}", wrap(err, 30)));
            }
            let logs = st.list("_log");
            let n = logs.len();
            let lines: Vec<String> = logs.iter().skip(n.saturating_sub(10)).map(|l| wrap(&crate::script::pyfmt::py_str(l), 38)).collect();
            let (info, log) = (info.join("\n"), format!("出力:\n{}", lines.join("\n")));
            if let Some(id) = self.info {
                cx.set_text(id, &info);
            }
            if let Some(id) = self.log {
                cx.set_text(id, &log);
            }
        }
        if !self.status.is_empty() {
            self.status_t += dt;
            if self.status_t > 8.0 {
                self.set_status(cx, "");
            }
        }
        self.title_t += dt;
        if self.title_t >= 0.5 {
            self.title_t = 0.0;
            let base = self.file_base(cx);
            let t = self.title_text(&cx.app.world, &base);
            if let Some(id) = self.title {
                cx.set_text(id, &t);
            }
        }
    }

    fn on_key(&mut self, cx: &mut Cx<'_, PlayCtx>, key: &str) -> bool {
        if key == "control" {
            self.ctrl = true;
            return true;
        }
        if !self.dialogs.is_empty() {
            return true; // 閉じるのはボタンだけ（Esc では閉じない。A-43）
        }
        match key {
            "s" if self.ctrl => {
                self.save(cx);
            }
            "r" if self.ctrl => self.save_and_run(cx),
            "delete" => self.delete(cx),
            _ => {}
        }
        true
    }

    fn on_key_up(&mut self, _cx: &mut Cx<'_, PlayCtx>, key: &str) -> bool {
        if key == "control" {
            self.ctrl = false;
        }
        true
    }

    fn on_wheel(&mut self, cx: &mut Cx<'_, PlayCtx>, d: f64, _x: f64, _y: f64) -> bool {
        if self.dialogs.is_empty() && d != 0.0 {
            self.scroll = if d > 0.0 { self.scroll.saturating_sub(2) } else { self.scroll + 2 };
            cx.rebuild();
        }
        true
    }
}
