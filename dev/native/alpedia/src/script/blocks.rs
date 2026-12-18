//! ブロック（ノード）プログラミング：データ構造・ブロックの表・要約・ヒント・Python コードへの変換。担当：スクリプト。
//!
//! プログラムは JSON で保存する（scripts/<名前>.blocks.json）。保存時に同名の .py を作り、
//! コンピューターはその .py を動かす（動かし方は Python で書いたスクリプトと同じ。`crate::script::runner`）。
//!
//! ノードの形:
//!   文 :  {"type": "if", "cond": 式, "body": [文...], "else": [文...]}
//!   式 :  {"type": "num", "v": 1.0} / {"type": "op", "op": "+", "a": 式, "b": 式} など
//!
//! ブロックの表（文・センサー・パレットなど）は `blocks_tables.json`（元の main/blocks.py の表を写した物）。
//! MOD は `blocks_register_ext` で足し、`blocks_reset_ext` で本体の表に戻す。
//! Python への変換（`to_python`）は元と同じ文字を出す（Python の repr・format の書き方は `pyfmt`）。

use std::path::Path;
use std::sync::{OnceLock, RwLock, RwLockReadGuard};

use indexmap::IndexMap;
use serde_json::json;

use super::pyfmt::{fmt_g, float_repr, format_kw, py_eq, py_float, py_str, repr_str, sorted_json};
use crate::util::val::truthy;
use crate::util::{Dict, Val};

pub const FORMAT: &str = "alpedia-blocks";

/// Python に変換したプログラムの頭（補助の関数）。{src} にブロックのファイル名が入る
pub const HEADER: &str = include_str!("blocks_header.py.txt");

/// 式ブロックの値の種類（入れられる入力欄）：num＝数値 / bool＝条件 / text＝文字 / vec＝矢印
pub const NUM_TYPES: &[&str] = &["num", "op", "func", "random", "sensor", "var", "devval", "radio_val", "vlen", "vcomp", "vdot", "vangle"];
pub const BOOL_TYPES: &[&str] = &["bool", "cmp", "logic", "not", "key", "devbool", "radio_has", "radio_ok", "bsensor"];
pub const TEXT_TYPES: &[&str] = &["text", "join"];
pub const VEC_TYPES: &[&str] = &["vsensor", "vvar", "vec", "vto", "vop", "vscale", "vnorm", "vclamp", "vperp", "vtilt"];
/// ▼ で選ぶ欄
pub const MENU_FIELDS: [&str; 5] = ["op", "fn", "frame", "axis", "prop"];

// ---------------------------------------------------------------------------
// ブロックの表
// ---------------------------------------------------------------------------

/// ブロックの表（本体の物に MOD が足した物）
#[derive(Clone, Debug, Default)]
pub struct BlockTables {
    /// 種類：(ID, 表示名, 色)
    pub categories: Vec<(String, String, [f64; 3])>,
    /// MOD の種類 → まとめた先（"device"・"weapon" → "actuator"。元の種類は文の "orig_cat" に残す）
    pub cat_merge: IndexMap<String, String>,
    pub keys: Vec<String>,
    pub preset_vars: Vec<String>,
    /// 文（命令）ブロック：種類 → {cat, label, slots, hat, body, orelse, code（MOD）...}。
    /// label の {名前} が入力欄。slots：名前 → 種類（num/bool/text/key/var/vvar/vec/dev:<種類>/choice:<a>|<b>）
    pub statements: IndexMap<String, Val>,
    pub stmt_defaults: IndexMap<String, Val>,
    /// センサー：ID → (表示名, Python の式)
    pub sensors: IndexMap<String, (String, String)>,
    pub bool_sensors: IndexMap<String, (String, String)>,
    pub vsensors: IndexMap<String, (String, String)>,
    pub ops: IndexMap<String, String>,
    pub cmps: IndexMap<String, String>,
    pub funcs: IndexMap<String, String>,
    pub devprops: IndexMap<String, String>,
    pub devbools: IndexMap<String, String>,
    pub vframes: Vec<String>,
    pub vops: IndexMap<String, String>,
    pub vscales: IndexMap<String, String>,
    pub vcomps: IndexMap<String, String>,
    pub arrow_colors: IndexMap<String, [f64; 3]>,
    pub preset_vvars: Vec<String>,
    /// パレットに並べる式ブロック：(種類, 表示名, 作るノード)
    pub expr_palette: Vec<(String, String, Val)>,
}

impl BlockTables {
    /// 種類の色
    pub fn cat_color(&self, cat: &str) -> Option<[f64; 3]> {
        self.categories.iter().find(|c| c.0 == cat).map(|c| c.2)
    }
    fn stmt_spec(&self, t: &Val) -> Val {
        t.as_str().and_then(|s| self.statements.get(s)).cloned().unwrap_or_else(|| Val::Object(Dict::new()))
    }
}

/// MOD が足すブロック（`blocks_register_ext`）
#[derive(Clone, Debug, Default)]
pub struct BlockExt {
    /// 文：種類 → spec。spec の "code" は Python の行のリスト（{入力欄の名前} にその欄の式が入る。機器は名前の文字列）
    pub statements: Vec<(String, Val)>,
    pub defaults: Vec<(String, Val)>,
    /// センサー：ID → (表示名, Python の式)
    pub sensors: Vec<(String, (String, String))>,
    pub bool_sensors: Vec<(String, (String, String))>,
    pub vsensors: Vec<(String, (String, String))>,
    pub palette: Vec<(String, String, Val)>,
    pub devprops: Vec<(String, String)>,
    pub devbools: Vec<(String, String)>,
    pub categories: Vec<(String, String, [f64; 3])>,
}

fn parse_tables() -> BlockTables {
    let v: Val = serde_json::from_str(include_str!("blocks_tables.json")).expect("blocks_tables.json");
    let strs = |k: &str| -> Vec<String> { v[k].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default() };
    let smap = |k: &str| -> IndexMap<String, String> {
        v[k].as_object().map(|o| o.iter().map(|(a, b)| (a.clone(), b.as_str().unwrap_or("").to_string())).collect()).unwrap_or_default()
    };
    let vmap = |k: &str| -> IndexMap<String, Val> { v[k].as_object().map(|o| o.iter().map(|(a, b)| (a.clone(), b.clone())).collect()).unwrap_or_default() };
    let pairs = |k: &str| -> IndexMap<String, (String, String)> {
        v[k].as_object()
            .map(|o| o.iter().map(|(a, b)| (a.clone(), (b[0].as_str().unwrap_or("").to_string(), b[1].as_str().unwrap_or("").to_string()))).collect())
            .unwrap_or_default()
    };
    let rgb = |x: &Val| -> [f64; 3] { [x[0].as_f64().unwrap_or(1.0), x[1].as_f64().unwrap_or(1.0), x[2].as_f64().unwrap_or(1.0)] };
    BlockTables {
        categories: v["CATEGORIES"].as_array().unwrap().iter()
            .map(|c| (c[0].as_str().unwrap().to_string(), c[1].as_str().unwrap().to_string(), rgb(&c[2]))).collect(),
        cat_merge: smap("CAT_MERGE"),
        keys: strs("KEYS"),
        preset_vars: strs("PRESET_VARS"),
        statements: vmap("STATEMENTS"),
        stmt_defaults: vmap("STMT_DEFAULTS"),
        sensors: pairs("SENSORS"),
        bool_sensors: pairs("BOOL_SENSORS"),
        vsensors: pairs("VSENSORS"),
        ops: smap("OPS"),
        cmps: smap("CMPS"),
        funcs: smap("FUNCS"),
        devprops: smap("DEVPROPS"),
        devbools: smap("DEVBOOLS"),
        vframes: strs("VFRAMES"),
        vops: smap("VOPS"),
        vscales: smap("VSCALES"),
        vcomps: smap("VCOMPS"),
        arrow_colors: v["ARROW_COLORS"].as_object().unwrap().iter().map(|(k, c)| (k.clone(), rgb(c))).collect(),
        preset_vvars: strs("PRESET_VVARS"),
        expr_palette: v["EXPR_PALETTE"].as_array().unwrap().iter()
            .map(|p| (p[0].as_str().unwrap().to_string(), p[1].as_str().unwrap().to_string(), p[2].clone())).collect(),
    }
}

fn base() -> &'static BlockTables {
    static BASE: OnceLock<BlockTables> = OnceLock::new();
    BASE.get_or_init(parse_tables)
}

fn store() -> &'static RwLock<BlockTables> {
    static T: OnceLock<RwLock<BlockTables>> = OnceLock::new();
    T.get_or_init(|| RwLock::new(base().clone()))
}

/// 今のブロックの表（読むだけ。持ったまま `blocks_register_ext` を呼ばないこと）
pub fn tables() -> RwLockReadGuard<'static, BlockTables> {
    store().read().unwrap_or_else(|e| e.into_inner())
}

/// MOD が足したブロックを消して、本体のブロックだけに戻す
pub fn blocks_reset_ext() {
    let mut t = store().write().unwrap_or_else(|e| e.into_inner());
    *t = base().clone();
}

/// MOD がブロックを足す（文・センサー・矢印のセンサー・パレット・機器の値・種類）
pub fn blocks_register_ext(ext: BlockExt) {
    let mut t = store().write().unwrap_or_else(|e| e.into_inner());
    for (k, name, col) in ext.categories {
        if t.cat_merge.contains_key(&k) {
            continue; // まとめた種類（機器・迎撃など）はアクチュエーターに入る
        }
        if !t.categories.iter().any(|c| c.0 == k) {
            t.categories.push((k, name, col));
        }
    }
    for (kind, spec) in ext.statements {
        let c = spec.get("cat").and_then(|c| c.as_str()).map(String::from);
        let spec = match c.as_ref().and_then(|c| t.cat_merge.get(c).cloned()) {
            Some(to) => {
                let mut d = spec.as_object().cloned().unwrap_or_default();
                d.insert("cat".into(), Val::from(to));
                d.insert("orig_cat".into(), Val::from(c.unwrap()));
                Val::Object(d)
            }
            None => spec,
        };
        t.statements.insert(kind, spec);
    }
    for (k, v) in ext.defaults {
        t.stmt_defaults.insert(k, v);
    }
    for (k, v) in &ext.sensors {
        t.sensors.insert(k.clone(), v.clone());
    }
    for (k, v) in &ext.bool_sensors {
        t.bool_sensors.insert(k.clone(), v.clone());
    }
    for (k, v) in &ext.vsensors {
        t.vsensors.insert(k.clone(), v.clone());
    }
    for (k, v) in ext.devprops {
        t.devprops.insert(k, v);
    }
    for (k, v) in ext.devbools {
        t.devbools.insert(k, v);
    }
    for (list, cat, ty) in [(&ext.sensors, "sensor", "sensor"), (&ext.bool_sensors, "sensor", "bsensor"), (&ext.vsensors, "vec", "vsensor")] {
        for (k, (name, _)) in list {
            t.expr_palette.push((cat.into(), name.clone(), json!({"type": ty, "name": k})));
        }
    }
    t.expr_palette.extend(ext.palette);
}

// ---------------------------------------------------------------------------
// ノードの読み方（Python の dict.get と同じ）
// ---------------------------------------------------------------------------
static NULL: Val = Val::Null;

/// node.get(key)（dict でなければ None）
fn get<'a>(node: &'a Val, key: &str) -> Option<&'a Val> {
    node.as_object().and_then(|o| o.get(key))
}
/// node.get(key)（無ければ None の値）
fn gv<'a>(node: &'a Val, key: &str) -> &'a Val {
    get(node, key).unwrap_or(&NULL)
}
/// str(node.get(key))
fn gs(node: &Val, key: &str) -> String {
    py_str(gv(node, key))
}
/// str(node.get(key, default))
fn gsd(node: &Val, key: &str, default: &str) -> String {
    match get(node, key) {
        Some(v) => py_str(v),
        None => default.into(),
    }
}
fn type_of(node: &Val) -> Option<&str> {
    get(node, "type").and_then(|t| t.as_str())
}
fn is(v: &Val, s: &str) -> bool {
    v.as_str() == Some(s)
}
/// repr(str(v))
fn q(v: &Val) -> String {
    repr_str(&py_str(v))
}
fn spec_flag(spec: &Val, k: &str) -> bool {
    get(spec, k).map_or(false, truthy)
}
fn pick(t: &IndexMap<String, (String, String)>, key: &Val, idx: usize, default: &str) -> String {
    match key.as_str().and_then(|k| t.get(k)) {
        Some((a, b)) => if idx == 0 { a.clone() } else { b.clone() },
        None => default.into(),
    }
}
fn map_get(t: &IndexMap<String, String>, key: &Val, default: &str) -> String {
    key.as_str().and_then(|k| t.get(k)).cloned().unwrap_or_else(|| default.into())
}

// ---------------------------------------------------------------------------
// 種類・入力欄
// ---------------------------------------------------------------------------

/// 式ブロックの値の種類（num/bool/text/vec。式でなければ None）
pub fn value_kind(node: &Val) -> Option<&'static str> {
    let t = type_of(node)?;
    if NUM_TYPES.contains(&t) {
        Some("num")
    } else if BOOL_TYPES.contains(&t) {
        Some("bool")
    } else if TEXT_TYPES.contains(&t) {
        Some("text")
    } else if VEC_TYPES.contains(&t) {
        Some("vec")
    } else {
        None
    }
}

/// 式ブロック node を、種類 slot（num/bool/text/vec）の入力欄に入れられるか
pub fn fits(node: &Val, slot: &str) -> bool {
    let Some(k) = value_kind(node) else { return false };
    if slot == "text" {
        return true;
    }
    if k == "vec" || slot == "vec" {
        return k == slot;
    }
    if slot == "num" {
        return k == "num" || k == "bool";
    }
    k == slot
}

/// 'もし {cond} なら' → [("text","もし "), ("slot","cond"), ("text"," なら")]
pub fn label_parts(label: &str) -> Result<Vec<(&'static str, String)>, String> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < label.len() {
        match label[i..].find('{') {
            None => {
                out.push(("text", label[i..].to_string()));
                break;
            }
            Some(dj) => {
                let j = i + dj;
                if j > i {
                    out.push(("text", label[i..j].to_string()));
                }
                let k = j + label[j..].find('}').ok_or_else(|| "substring not found".to_string())?;
                out.push(("slot", label[j + 1..k].to_string()));
                i = k + 1;
            }
        }
    }
    Ok(out)
}

/// 数の表示（整数なら小数点なし。数でなければそのまま）
pub fn fmt_num(v: &Val) -> String {
    let Some(f) = py_float(v) else { return py_str(v) };
    if !f.is_finite() {
        return float_repr(f);
    }
    if f == f.trunc() && f.abs() < 1e12 {
        return (f.trunc() as i64).to_string();
    }
    fmt_g(f)
}

/// 表示用の要約
pub fn summary(node: &Val) -> String {
    summary_t(&tables(), node)
}

fn summary_t(t: &BlockTables, node: &Val) -> String {
    if node.is_null() {
        return "?".into();
    }
    if !node.is_object() {
        if is(node, "*") {
            return "すべて".into();
        }
        return py_str(node);
    }
    let s = |k: &str| summary_t(t, gv(node, k));
    match type_of(node).unwrap_or("") {
        "num" => match get(node, "v") {
            Some(v) => fmt_num(v),
            None => "0".into(),
        },
        "text" => format!("「{}」", gsd(node, "v", "").replace('\n', "⏎")),
        "bool" => if get(node, "v").map_or(false, truthy) { "はい".into() } else { "いいえ".into() },
        "var" => gsd(node, "name", "x"),
        "sensor" => pick(&t.sensors, gv(node, "name"), 0, "?"),
        "op" => format!("({} {} {})", s("a"), gs(node, "op"), s("b")),
        "cmp" => format!("〈{} {} {}〉", s("a"), gs(node, "op"), s("b")),
        "logic" => {
            let word = if gs(node, "op") == "and" { "かつ" } else { "または" };
            format!("〈{} {word} {}〉", s("a"), s("b"))
        }
        "not" => format!("〈{} ではない〉", s("a")),
        "func" => format!("{}({})", gs(node, "fn"), s("a")),
        "random" => format!("乱数({}〜{})", s("a"), s("b")),
        "join" => format!("({}＋{})", s("a"), s("b")),
        "key" => format!("〈キー {} が押されている〉", gs(node, "key")),
        "devval" => format!("({} の {})", s("dev"), gs(node, "prop")),
        "devbool" => format!("〈{} が {}〉", s("dev"), gs(node, "prop")),
        "radio_val" => format!("(チャンネル {} の受信値)", s("ch")),
        "radio_has" => format!("〈チャンネル {} に届いている〉", s("ch")),
        "radio_ok" => "〈アンテナが使える〉".into(),
        "bsensor" => format!("〈{}〉", pick(&t.bool_sensors, gv(node, "name"), 0, "?")),
        "vsensor" => pick(&t.vsensors, gv(node, "name"), 0, "?"),
        "vvar" => gsd(node, "name", "向き"),
        "vec" => {
            let pre = if gs(node, "frame") == "船から見た" { "船から見た" } else { "" };
            format!("{pre}矢印({}, {}, {})", s("x"), s("y"), s("z"))
        }
        "vto" => format!("地点({}, {}, {})への矢印", s("x"), s("y"), s("z")),
        "vop" | "vscale" => format!("[{} {} {}]", s("a"), gs(node, "op"), s("b")),
        "vnorm" => format!("[{} の向き]", s("a")),
        "vclamp" => format!("[{} の長さを {} までに]", s("a"), s("b")),
        "vperp" => format!("[{} の {} に垂直な部分]", s("a"), s("b")),
        "vtilt" => format!("[{} を {} から {} 度以内に]", s("a"), s("b"), s("n")),
        "vlen" => format!("({} の長さ)", s("a")),
        "vcomp" => format!("({} の {} 成分)", s("a"), gs(node, "axis")),
        "vdot" => format!("({} と {} の内積)", s("a"), s("b")),
        "vangle" => format!("({} と {} の角度)", s("a"), s("b")),
        _ => "?".into(),
    }
}

/// 式ノードの中の入力欄: [(キー, 種類)]
pub fn expr_children(node: &Val) -> Vec<(&'static str, &'static str)> {
    match type_of(node).unwrap_or("") {
        "op" | "random" | "cmp" => vec![("a", "num"), ("b", "num")],
        "logic" => vec![("a", "bool"), ("b", "bool")],
        "not" => vec![("a", "bool")],
        "func" => vec![("a", "num")],
        "join" => vec![("a", "text"), ("b", "text")],
        "devval" | "devbool" => vec![("dev", "dev:*")],
        "key" => vec![("key", "key")],
        "radio_val" | "radio_has" => vec![("ch", "text")],
        "vec" | "vto" => vec![("x", "num"), ("y", "num"), ("z", "num")],
        "vop" | "vperp" | "vdot" | "vangle" => vec![("a", "vec"), ("b", "vec")],
        "vscale" | "vclamp" => vec![("a", "vec"), ("b", "num")],
        "vnorm" | "vlen" | "vcomp" => vec![("a", "vec")],
        "vtilt" => vec![("a", "vec"), ("b", "vec"), ("n", "num")],
        _ => vec![],
    }
}

/// 文の入力欄の種類（無ければ num）
pub fn slot_kind(stmt_type: &str, slot: &str) -> String {
    slot_kind_t(&tables(), stmt_type, slot)
}

fn slot_kind_t(t: &BlockTables, stmt_type: &str, slot: &str) -> String {
    t.statements.get(stmt_type).and_then(|s| get(s, "slots")).and_then(|s| get(s, slot)).map(py_str).unwrap_or_else(|| "num".into())
}

/// 新しい文ブロック（既定の値・中身の入れ物つき）
pub fn new_stmt(kind: &str) -> Result<Val, String> {
    let t = tables();
    let spec = t.statements.get(kind).ok_or_else(|| format!("KeyError: {}", repr_str(kind)))?;
    let mut node = Dict::new();
    node.insert("type".into(), Val::from(kind));
    if let Some(Val::Object(d)) = t.stmt_defaults.get(kind) {
        for (k, v) in d {
            node.insert(k.clone(), v.clone());
        }
    }
    if spec_flag(spec, "hat") || spec_flag(spec, "body") {
        node.insert("body".into(), json!([]));
    }
    if spec_flag(spec, "orelse") {
        node.insert("else".into(), json!([]));
    }
    Ok(Val::Object(node))
}

/// 新しい空のプログラム
pub fn new_program() -> Val {
    json!({"format": FORMAT, "version": 1, "scripts": []})
}

/// プログラムを読む（形式が違えば Err）
pub fn load(path: &Path) -> Result<Val, String> {
    let t = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let data: Val = serde_json::from_str(t.trim_start_matches('\u{feff}')).map_err(|e| format!("{}: {e}", path.display()))?;
    if !is(gv(&data, "format"), FORMAT) {
        return Err("ブロックプログラムの形式ではありません".into());
    }
    Ok(data)
}

/// プログラムを保存する（字下げ 1・日本語はそのまま）
pub fn save(path: &Path, prog: &Val) -> Result<(), String> {
    let mut buf = Vec::new();
    let fmt = serde_json::ser::PrettyFormatter::with_indent(b" ");
    let mut ser = serde_json::Serializer::with_formatter(&mut buf, fmt);
    serde::Serialize::serialize(prog, &mut ser).map_err(|e| e.to_string())?;
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    std::fs::write(path, buf).map_err(|e| format!("{}: {e}", path.display()))
}

// ---------------------------------------------------------------------------
// ヒント：見本（MOD が渡す完成形）と比べて、次にすること（置くブロック・入れる式・入力する値）を1つ探す
// ---------------------------------------------------------------------------

/// プログラムの中の場所（辞書のキー・リストの番号の並び）
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Seg {
    Key(String),
    Idx(usize),
}

pub type ValPath = Vec<Seg>;

pub fn val_at<'a>(root: &'a Val, p: &[Seg]) -> Option<&'a Val> {
    let mut v = root;
    for s in p {
        v = match s {
            Seg::Key(k) => v.get(k.as_str())?,
            Seg::Idx(i) => v.get(*i)?,
        };
    }
    Some(v)
}

pub fn val_at_mut<'a>(root: &'a mut Val, p: &[Seg]) -> Option<&'a mut Val> {
    let mut v = root;
    for s in p {
        v = match s {
            Seg::Key(k) => v.get_mut(k.as_str())?,
            Seg::Idx(i) => v.get_mut(*i)?,
        };
    }
    Some(v)
}

fn join(p: &[Seg], s: Seg) -> ValPath {
    let mut v = p.to_vec();
    v.push(s);
    v
}

/// ヒント（光らせる所）。owner・list はプログラムの中の場所（`val_at` で引く）
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hint {
    /// "insert"（ブロックを置く）| "expr"（欄に式を入れる）| "value"（欄の値を変える）
    pub kind: String,
    /// 欄を持つノード（一番上に置く insert では None）
    pub owner: Option<ValPath>,
    pub key: Option<String>,
    pub slot: Option<String>,
    pub value: Option<Val>,
    /// "value" のときの値の種類（num/text/bool）
    pub ty: Option<Val>,
    /// ▼ で選ぶ欄
    pub menu: bool,
    /// "insert"：置くリストと番号
    pub list: Option<ValPath>,
    pub index: Option<usize>,
    /// "insert"・"expr"：置く物（見本のノード）
    pub node: Option<Val>,
}

fn num_eq(a: &Val, b: &Val) -> bool {
    match (py_float(a), py_float(b)) {
        (Some(x), Some(y)) => (x - y).abs() <= 1e-6 + 1e-4 * x.abs().max(y.abs()),
        _ => py_eq(a, b),
    }
}

fn slot_keys(t: &BlockTables, stmt_type: &Val) -> Vec<String> {
    let spec = t.stmt_spec(stmt_type);
    let label = gsd(&spec, "label", "");
    label_parts(&label).unwrap_or_default().into_iter().filter(|(k, _)| *k == "slot").map(|(_, s)| s).collect()
}

fn hint_expr(owner: &[Seg], key: &str, kind: &str, cv: &Val, sv: &Val) -> Option<Hint> {
    let value_hint = |value: Val, ty: Option<Val>| Hint {
        kind: "value".into(), owner: Some(owner.to_vec()), key: Some(key.into()), slot: Some(kind.into()), value: Some(value), ty,
        ..Default::default()
    };
    if !sv.is_object() {
        if !py_eq(cv, sv) {
            return Some(value_hint(sv.clone(), None));
        }
        return None;
    }
    let st = gv(sv, "type");
    let ct = if cv.is_object() { gv(cv, "type") } else { &NULL };
    let sts = st.as_str().unwrap_or("");
    if sts == "num" || sts == "text" || sts == "bool" {
        let same = py_eq(ct, st) && if sts == "num" { num_eq(gv(cv, "v"), gv(sv, "v")) } else { py_eq(gv(cv, "v"), gv(sv, "v")) };
        if !same {
            return Some(value_hint(gv(sv, "v").clone(), Some(st.clone())));
        }
        return None;
    }
    if !py_eq(ct, st) || !py_eq(gv(cv, "name"), gv(sv, "name")) {
        return Some(Hint { kind: "expr".into(), owner: Some(owner.to_vec()), key: Some(key.into()), slot: Some(kind.into()),
                           node: Some(sv.clone()), ..Default::default() });
    }
    let cpath = join(owner, Seg::Key(key.into()));
    for f in MENU_FIELDS {
        if let Some(sf) = get(sv, f) {
            if !py_eq(gv(cv, f), sf) {
                return Some(Hint { kind: "value".into(), owner: Some(cpath), key: Some(f.into()), slot: Some("menu".into()),
                                   value: Some(sf.clone()), menu: true, ..Default::default() });
            }
        }
    }
    for (ck, ckind) in expr_children(sv) {
        if let Some(h) = hint_expr(&cpath, ck, ckind, gv(cv, ck), gv(sv, ck)) {
            return Some(h);
        }
    }
    None
}

/// d[key] が無ければ [] を入れる（Python の setdefault(key, [])）
fn setdefault_list(root: &mut Val, at: &[Seg], key: &str) {
    if let Some(Val::Object(o)) = val_at_mut(root, at) {
        o.entry(key.to_string()).or_insert_with(|| json!([]));
    }
}

fn insert_hint(list: ValPath, index: usize, owner: Option<ValPath>, sn: &Val) -> Hint {
    Hint { kind: "insert".into(), list: Some(list), index: Some(index), owner, ty: Some(gv(sn, "type").clone()), node: Some(sn.clone()),
           ..Default::default() }
}

fn hint_stmt(t: &BlockTables, root: &mut Val, cn: &[Seg], sn: &Val) -> Option<Hint> {
    let st = gv(sn, "type");
    for key in slot_keys(t, st) {
        let kind = slot_kind_t(t, st.as_str().unwrap_or(""), &key);
        let cur = val_at(root, cn).map(|c| gv(c, &key).clone()).unwrap_or(Val::Null);
        if let Some(h) = hint_expr(cn, &key, &kind, &cur, gv(sn, &key)) {
            return Some(h);
        }
    }
    let spec = t.stmt_spec(st);
    if spec_flag(&spec, "body") || spec_flag(&spec, "hat") {
        setdefault_list(root, cn, "body");
        let sl = get(sn, "body").cloned().unwrap_or_else(|| json!([]));
        if let Some(h) = hint_list(t, root, &join(cn, Seg::Key("body".into())), &sl, cn) {
            return Some(h);
        }
        if spec_flag(&spec, "orelse") {
            setdefault_list(root, cn, "else");
            let sl = get(sn, "else").cloned().unwrap_or_else(|| json!([]));
            return hint_list(t, root, &join(cn, Seg::Key("else".into())), &sl, cn);
        }
    }
    None
}

fn hint_list(t: &BlockTables, root: &mut Val, cl: &[Seg], sl: &Val, owner: &[Seg]) -> Option<Hint> {
    let empty = vec![];
    for (k, sn) in sl.as_array().unwrap_or(&empty).iter().enumerate() {
        let (n, same) = match val_at(root, cl).and_then(|l| l.as_array()) {
            Some(l) => (l.len(), l.get(k).map_or(false, |c| py_eq(gv(c, "type"), gv(sn, "type")))),
            None => (0, false),
        };
        if k >= n || !same {
            return Some(insert_hint(cl.to_vec(), k, Some(owner.to_vec()), sn));
        }
        if let Some(h) = hint_stmt(t, root, &join(cl, Seg::Idx(k)), sn) {
            return Some(h);
        }
    }
    None
}

/// 今のプログラム cur（エディタが編集中の物そのもの）を、見本 sol と比べて、最初の違いを返す（同じなら None）。
/// cur には無い入れ物（scripts・body）を足すことがある
pub fn find_hint(cur: &mut Val, sol: &Val) -> Option<Hint> {
    let t = tables();
    if !cur.is_object() {
        return None;
    }
    setdefault_list(cur, &[], "scripts");
    let mut used: Vec<usize> = Vec::new();
    let empty = vec![];
    for s in gv(sol, "scripts").as_array().unwrap_or(&empty) {
        let stype = gv(s, "type");
        let scripts = cur["scripts"].as_array().cloned().unwrap_or_default();
        let n = scripts.len();
        let cands: Vec<usize> = (0..n).filter(|k| !used.contains(k) && py_eq(gv(&scripts[*k], "type"), stype)).collect();
        let keys = slot_keys(&t, stype);
        let same: Vec<usize> = cands.iter().copied()
            .filter(|&k| keys.iter().all(|key| sorted_json(gv(&scripts[k], key)) == sorted_json(gv(s, key)))).collect();
        let Some(m) = same.first().or(cands.first()).copied() else {
            return Some(insert_hint(vec![Seg::Key("scripts".into())], n, None, s));
        };
        used.push(m);
        if let Some(h) = hint_stmt(&t, cur, &[Seg::Key("scripts".into()), Seg::Idx(m)], s) {
            return Some(h);
        }
    }
    None
}

/// ヒントの説明（画面の下に出す文）
pub fn hint_text(h: Option<&Hint>) -> String {
    let Some(h) = h else { return String::new() };
    let t = tables();
    if h.kind == "insert" {
        let ty = h.ty.clone().unwrap_or(Val::Null);
        let spec = t.stmt_spec(&ty);
        let lab = get(&spec, "label").map(py_str).unwrap_or_else(|| py_str(&ty));
        let label: String = label_parts(&lab).unwrap_or_default().into_iter().map(|(k, s)| if k == "slot" { "□".to_string() } else { s }).collect();
        return format!("ヒント：光っているブロック「{label}」を、光っている所に置こう");
    }
    if h.kind == "expr" {
        return format!("ヒント：光っている欄に「{}」を入れよう（欄を押してから、光っている値のブロックを押す）",
                       summary_t(&t, h.node.as_ref().unwrap_or(&NULL)));
    }
    let v = h.value.clone().unwrap_or(Val::Null);
    let ty = h.ty.clone().unwrap_or(Val::Null);
    if is(&ty, "num") {
        return format!("ヒント：光っている欄の数を {} にしよう（欄を2回押すと入力できる）", fmt_num(&v));
    }
    if h.menu {
        let shown = if is(&v, "and") { "かつ".to_string() } else if is(&v, "or") { "または".to_string() } else { py_str(&v) };
        return format!("ヒント：光っている ▼ を押して「{shown}」を選ぼう");
    }
    if is(&ty, "bool") {
        return format!("ヒント：光っている欄を「{}」にしよう", if truthy(&v) { "はい" } else { "いいえ" });
    }
    format!("ヒント：光っている欄を「{}」にしよう", py_str(&v))
}

// ---------------------------------------------------------------------------
// Python への変換
// ---------------------------------------------------------------------------

/// 式 → Python の式（kind：欄の種類。分からない式の既定値に使う）
pub fn gen_expr(node: &Val, kind: &str) -> String {
    gen_expr_t(&tables(), node, kind)
}

fn gen_expr_t(t: &BlockTables, node: &Val, kind: &str) -> String {
    if !node.is_object() {
        return q(node);
    }
    let g = |k: &str, kind: &str| gen_expr_t(t, gv(node, k), kind);
    let gn = |k: &str| g(k, "num");
    match type_of(node).unwrap_or("") {
        "num" => {
            let v = gv(node, "v");
            if matches!(v, Val::Number(_) | Val::Bool(_)) { fmt_num(v) } else { format!("_num({})", q(v)) }
        }
        "text" => repr_str(&gsd(node, "v", "")),
        "bool" => if get(node, "v").map_or(false, truthy) { "True".into() } else { "False".into() },
        "var" => format!("v.get({}, 0)", repr_str(&gsd(node, "name", "x"))),
        "sensor" => pick(&t.sensors, gv(node, "name"), 1, "0"),
        "op" => {
            let (a, b) = (gn("a"), gn("b"));
            let op = get(node, "op").cloned().unwrap_or_else(|| Val::from("+"));
            if is(&op, "÷") {
                format!("_div({a}, {b})")
            } else if is(&op, "余り") {
                format!("_mod({a}, {b})")
            } else {
                format!("({a} {} {b})", map_get(&t.ops, &op, "+"))
            }
        }
        "cmp" => format!("({} {} {})", gn("a"), map_get(&t.cmps, gv(node, "op"), "=="), gn("b")),
        "logic" => {
            let op = if gs(node, "op") == "and" { "and" } else { "or" };
            format!("({} {op} {})", g("a", "bool"), g("b", "bool"))
        }
        "not" => format!("(not {})", g("a", "bool")),
        "func" => format!("{}({})", map_get(&t.funcs, gv(node, "fn"), "abs"), gn("a")),
        "random" => format!("random.uniform({}, {})", gn("a"), gn("b")),
        "join" => format!("(_txt({}) + _txt({}))", g("a", "text"), g("b", "text")),
        "key" => format!("({} in keys)", repr_str(&gsd(node, "key", "space"))),
        "devval" => format!("_val(api, {}, {})", repr_str(&gsd(node, "dev", "*")), repr_str(&map_get(&t.devprops, gv(node, "prop"), "angle"))),
        "devbool" => format!("bool(_val(api, {}, {}))", repr_str(&gsd(node, "dev", "*")), repr_str(&map_get(&t.devbools, gv(node, "prop"), "busy"))),
        "radio_val" => format!("_radio(api, {})", g("ch", "text")),
        "radio_has" => format!("(api.latest(str({})) is not None)", g("ch", "text")),
        "radio_ok" => "api.antenna".into(),
        "bsensor" => format!("bool({})", pick(&t.bool_sensors, gv(node, "name"), 1, "False")),
        "vsensor" => pick(&t.vsensors, gv(node, "name"), 1, "[0.0, 0.0, 0.0]"),
        "vvar" => format!("_vget(v, {})", repr_str(&gsd(node, "name", "向き"))),
        "vec" => {
            let xyz = format!("{}, {}, {}", gn("x"), gn("y"), gn("z"));
            if gs(node, "frame") == "船から見た" { format!("_vship(api, {xyz})") } else { format!("[{xyz}]") }
        }
        "vto" => format!("_vsub([{}, {}, {}], _V(api.position))", gn("x"), gn("y"), gn("z")),
        "vop" => format!("{}({}, {})", map_get(&t.vops, gv(node, "op"), "_vadd"), g("a", "vec"), g("b", "vec")),
        "vscale" => format!("{}({}, {})", map_get(&t.vscales, gv(node, "op"), "_vmul"), g("a", "vec"), gn("b")),
        "vnorm" => format!("_vunit({})", g("a", "vec")),
        "vclamp" => format!("_vclamp({}, {})", g("a", "vec"), gn("b")),
        "vperp" => format!("_vperp({}, {})", g("a", "vec"), g("b", "vec")),
        "vtilt" => format!("_vtilt({}, {}, {})", g("a", "vec"), g("b", "vec"), gn("n")),
        "vlen" => format!("_vlen({})", g("a", "vec")),
        "vcomp" => format!("_vcomp(api, {}, {})", g("a", "vec"), repr_str(&map_get(&t.vcomps, gv(node, "axis"), "f"))),
        "vdot" => format!("_vdot({}, {})", g("a", "vec"), g("b", "vec")),
        "vangle" => format!("_vangle({}, {})", g("a", "vec"), g("b", "vec")),
        _ => if kind == "vec" { "[0.0, 0.0, 0.0]".into() } else { "0".into() },
    }
}

fn dev_loop(node: &Val, kind: Option<&str>, line: String) -> Vec<String> {
    let k = match kind {
        Some(k) => repr_str(k),
        None => "'None'".into(),
    };
    vec![format!("for d in _devs(api, {}, {k}):", repr_str(&gsd(node, "dev", "*"))), format!("    {line}")]
}

/// アクチュエーターの動作。「すべて」なら、その動作ができる種類だけ
fn act_loop(node: &Val, action: &str, line: String) -> Vec<String> {
    if get(node, "dev").map_or(false, |d| !is(d, "*")) {
        return dev_loop(node, Some("actuator"), line);
    }
    vec!["for d in _devs(api, '*', 'actuator'):".into(), format!("    if d.can({}):", repr_str(action)), format!("        {line}")]
}

fn indent(lines: Vec<String>) -> Vec<String> {
    lines.into_iter().map(|l| format!("    {l}")).collect()
}

/// 文 → Python の行のリスト（インデントなし）
pub fn gen_stmt(node: &Val) -> Result<Vec<String>, String> {
    gen_stmt_t(&tables(), node)
}

fn gen_stmt_t(t: &BlockTables, node: &Val) -> Result<Vec<String>, String> {
    let tobj = gv(node, "type");
    let ty = tobj.as_str().unwrap_or("");
    let spec = tobj.as_str().and_then(|s| t.statements.get(s)).filter(|s| truthy(s)).cloned().unwrap_or_else(|| Val::Object(Dict::new()));
    let g = |k: &str, kind: &str| gen_expr_t(t, gv(node, k), kind);
    let gn = |k: &str| g(k, "num");
    if let Some(code) = get(&spec, "code").filter(|c| truthy(c)) {
        // MOD が足したブロック（blocks_register_ext）
        let mut vals: IndexMap<String, String> = IndexMap::new();
        if let Some(slots) = get(&spec, "slots").and_then(|s| s.as_object()) {
            for (sname, kind) in slots {
                let kind = py_str(kind);
                let v = gv(node, sname);
                if kind.starts_with("dev:") || kind.starts_with("choice:") || ["var", "vvar", "key"].contains(&kind.as_str()) {
                    let x = if v.is_null() { Val::from("*") } else { v.clone() };
                    vals.insert(sname.clone(), q(&x));
                } else {
                    let k = if ["num", "bool", "text", "vec"].contains(&kind.as_str()) { kind.as_str() } else { "num" };
                    vals.insert(sname.clone(), gen_expr_t(t, v, k));
                }
            }
        }
        let mut out = Vec::new();
        for ln in code.as_array().cloned().unwrap_or_default() {
            out.push(format_kw(&py_str(&ln), &|k| vals.get(k).cloned())?);
        }
        return Ok(out);
    }
    let st = |k: &str, want: &str| get(node, k).map_or(false, |v| is(v, want));
    let pyb = |b: bool| if b { "True" } else { "False" };
    Ok(match ty {
        "wait" | "wait_until" => vec!["pass  # 待つブロックは、イベントのすぐ下（または「くり返す」の中）で使います".into()],
        "if" | "if_else" => {
            let mut out = vec![format!("if {}:", g("cond", "bool"))];
            out.extend(indent(gen_body_t(t, gv(node, "body"))?));
            if ty == "if_else" {
                out.push("else:".into());
                out.extend(indent(gen_body_t(t, gv(node, "else"))?));
            }
            out
        }
        "repeat" => {
            let mut out = vec![format!("for _i in range(max(0, int({}))):", gn("n"))];
            out.extend(indent(gen_body_t(t, gv(node, "body"))?));
            out
        }
        "reset_timer" => vec!["m['_timer'] = api.time".into()],
        "stop" => vec!["api.stop()".into(), "return".into()],
        "valve" => dev_loop(node, Some("valve"), format!("d.open = {}", pyb(st("state", "開く")))),
        "ignite" => dev_loop(node, Some("thruster"), "d.ignite()".into()),
        "valve_flow" => dev_loop(node, Some("valve"), format!("d.open = max(0.0, min(1.0, {}))", gn("value"))),
        "enable" => {
            let on = pyb(st("state", "ON"));
            if !st("dev", "*") {
                dev_loop(node, None, format!("d.enabled = {on}"))
            } else {
                vec!["for d in api.devices():".into(), format!("    d.enabled = {on}")]
            }
        }
        "act_rotate" => act_loop(node, "rotate", format!("d.rotate({}, speed={})", gn("angle"), gn("speed"))),
        "act_rotate_to" => act_loop(node, "rotate", format!("d.rotate_to({}, speed={})", gn("angle"), gn("speed"))),
        "act_extend" => act_loop(node, "extend", format!("d.extend({}, speed={})", gn("amount"), gn("speed"))),
        "act_retract" => act_loop(node, "retract", format!("d.retract({}, speed={})", gn("amount"), gn("speed"))),
        "act_detach" => dev_loop(node, Some("actuator"), "d.detach()".into()),
        "act_attach" => dev_loop(node, Some("actuator"), "d.attach()".into()),
        "act_execute" => dev_loop(node, Some("actuator"), "d.execute()".into()),
        "display" => vec![format!("api.display(str({}), width={})", g("text", "text"), gn("width"))],
        "clear_display" => vec!["api.clear_display()".into()],
        "print" => vec![format!("print({})", g("text", "text"))],
        "set_var" => vec![format!("v[{}] = {}", repr_str(&gsd(node, "var", "x")), gn("value"))],
        "change_var" => {
            let name = repr_str(&gsd(node, "var", "x"));
            vec![format!("v[{name}] = _num(v.get({name}, 0)) + {}", gn("value"))]
        }
        "radio_send" => vec![format!("api.send(str({}), {})", g("ch", "text"), gn("value"))],
        "set_vvar" => vec![format!("v[{}] = {}", repr_str(&gsd(node, "var", "向き")), g("value", "vec"))],
        "show_vec" => {
            let rgb = gv(node, "color").as_str().and_then(|c| t.arrow_colors.get(c)).or_else(|| t.arrow_colors.get("黄")).copied()
                .unwrap_or([1.0, 0.85, 0.15]);
            let rgb = format!("({}, {}, {})", float_repr(rgb[0]), float_repr(rgb[1]), float_repr(rgb[2]));
            vec![format!("api.show_arrow({}, color={rgb}, scale={})", g("value", "vec"), gn("scale"))]
        }
        _ => vec![format!("pass  # 未対応のブロック {}", py_str(tobj))],
    })
}

/// 文のリスト → Python の行（空なら pass）
pub fn gen_body(body: &Val) -> Result<Vec<String>, String> {
    gen_body_t(&tables(), body)
}

fn gen_body_t(t: &BlockTables, body: &Val) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for n in body.as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
        out.extend(gen_stmt_t(t, n)?);
    }
    if out.is_empty() {
        out.push("pass".into());
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// 待つブロック（順番に動かす）：イベントの下に「待つ」があると、上から順に1つずつ進める
// ---------------------------------------------------------------------------

/// 中に「待つ」があるか（くり返しの中も）
pub fn has_wait(body: &Val) -> bool {
    let Some(a) = body.as_array() else { return false };
    for n in a {
        let t = gv(n, "type");
        if is(t, "wait") || is(t, "wait_until") {
            return true;
        }
        if is(t, "repeat") && has_wait(gv(n, "body")) {
            return true;
        }
    }
    false
}

enum Op {
    Do(Vec<String>),
    Wait(String),
    Until(String),
    Loop(String, usize),
    End(usize),
}

fn flatten(t: &BlockTables, body: &Val, ops: &mut Vec<Op>) -> Result<(), String> {
    let mut buf: Vec<Val> = Vec::new();
    let flush = |buf: &mut Vec<Val>, ops: &mut Vec<Op>| -> Result<(), String> {
        if !buf.is_empty() {
            ops.push(Op::Do(gen_body_t(t, &Val::Array(std::mem::take(buf)))?));
        }
        Ok(())
    };
    for n in body.as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
        let ty = gv(n, "type");
        if is(ty, "wait") {
            flush(&mut buf, ops)?;
            ops.push(Op::Wait(gen_expr_t(t, gv(n, "n"), "num")));
        } else if is(ty, "wait_until") {
            flush(&mut buf, ops)?;
            ops.push(Op::Until(gen_expr_t(t, gv(n, "cond"), "bool")));
        } else if is(ty, "repeat") && has_wait(gv(n, "body")) {
            flush(&mut buf, ops)?;
            let k = ops.len();
            ops.push(Op::Loop(gen_expr_t(t, gv(n, "n"), "num"), k));
            flatten(t, gv(n, "body"), ops)?;
            ops.push(Op::End(k));
        } else {
            buf.push(n.clone());
        }
    }
    flush(&mut buf, ops)
}

/// 順番に動かすプログラム（インデントなし）。restart：最後まで行ったら最初から。戻り値：(行, 段の数)
pub fn gen_sequence(body: &Val, k: usize, restart: bool) -> Result<(Vec<String>, usize), String> {
    gen_sequence_t(&tables(), body, k, restart)
}

fn gen_sequence_t(t: &BlockTables, body: &Val, k: usize, restart: bool) -> Result<(Vec<String>, usize), String> {
    let mut ops = Vec::new();
    flatten(t, body, &mut ops)?;
    let n = ops.len();
    let key = repr_str(&format!("_sq{k}"));
    let mut out = vec![format!("sq = m.setdefault({key}, {{'i': 0, 't': api.time, 'c': {{}}}})"), "for _g in range(200):".into(),
                       "    _s = sq['i']".into()];
    for (j, op) in ops.iter().enumerate() {
        out.push(format!("    if _s == {j}:"));
        match op {
            Op::Do(lines) => {
                out.extend(lines.iter().map(|l| format!("        {l}")));
                out.push(format!("        sq['i'] = {}; sq['t'] = api.time; continue", j + 1));
            }
            Op::Wait(e) => {
                out.push(format!("        if api.time - sq['t'] < {e}: break"));
                out.push(format!("        sq['i'] = {}; sq['t'] = api.time; continue", j + 1));
            }
            Op::Until(e) => {
                out.push(format!("        if not ({e}): break"));
                out.push(format!("        sq['i'] = {}; sq['t'] = api.time; continue", j + 1));
            }
            Op::Loop(e, id) => {
                out.push(format!("        sq['c']['{id}'] = int(max(0, {e}))"));
                let end = ops.iter().position(|x| matches!(x, Op::End(i) if i == id)).ok_or("くり返しの終わりがありません")?;
                out.push(format!("        sq['i'] = {} if sq['c']['{id}'] > 0 else {}; sq['t'] = api.time; continue", j + 1, end + 1));
            }
            Op::End(id) => {
                let start = ops.iter().position(|x| matches!(x, Op::Loop(_, i) if i == id)).ok_or("くり返しの始まりがありません")?;
                out.push(format!("        sq['c']['{id}'] = sq['c'].get('{id}', 1) - 1"));
                out.push(format!("        sq['i'] = {} if sq['c']['{id}'] > 0 else {}; sq['t'] = api.time; continue", start + 1, j + 1));
            }
        }
    }
    if restart {
        out.push("    sq['i'] = 0; sq['t'] = api.time".into());
    }
    out.push("    break".into());
    Ok((out, n))
}

fn label_format(t: &BlockTables, spec: &Val, ty: &Val, s: &Val) -> Result<String, String> {
    let label = get(spec, "label").map(py_str).unwrap_or_else(|| py_str(ty));
    let mut kw: IndexMap<String, String> = IndexMap::new();
    if let Some(slots) = get(spec, "slots").and_then(|x| x.as_object()) {
        for k in slots.keys() {
            kw.insert(k.clone(), summary_t(t, gv(s, k)));
        }
    }
    format_kw(&label, &|k| kw.get(k).cloned())
}

/// ブロックのプログラム → コンピューターが動かす Python のプログラム
pub fn to_python(prog: &Val, src_name: &str) -> Result<String, String> {
    let t = tables();
    let head = format_kw(HEADER, &|k| (k == "src").then(|| src_name.to_string()))?;
    let mut lines: Vec<String> = vec![head];
    for l in ["def tick(api):", "    m = api.memory", "    if api.time - m.get('_last', -99.0) > 0.5:   # 起動し直したら最初から",
              "        m.clear()", "    m['_last'] = api.time", "    v = m.setdefault('vars', {})", "    first = '_t0' not in m",
              "    if first:", "        m['_t0'] = api.time", "        m['_timer'] = api.time", "    keys = api.input",
              "    prev = set(m.get('_keys', []))", "    m['_keys'] = sorted(keys)"] {
        lines.push(l.into());
    }
    let scripts: Vec<Val> = gv(prog, "scripts").as_array().cloned().unwrap_or_default();
    // 起動したとき（on_start）を先に（並べ替えは安定）
    let mut order: Vec<&Val> = scripts.iter().filter(|s| is(gv(s, "type"), "on_start")).collect();
    order.extend(scripts.iter().filter(|s| !is(gv(s, "type"), "on_start")));
    for (k, s) in order.iter().enumerate() {
        let tobj = gv(s, "type");
        let ty = tobj.as_str().unwrap_or("");
        let spec = t.stmt_spec(tobj);
        lines.push(format!("    # --- {} ---", label_format(&t, &spec, tobj, s)?));
        let body = gen_body_t(&t, gv(s, "body"))?;
        let sbody = gv(s, "body");
        if has_wait(sbody) {
            let (seq, n) = gen_sequence_t(&t, sbody, k, ty == "on_tick")?;
            let sk = repr_str(&format!("_sq{k}"));
            if ty == "on_start" || ty == "on_tick" {
                lines.extend(indent(seq));
            } else if ty == "on_key" {
                lines.push(format!("    if {} in keys:", repr_str(&gsd(s, "key", "space"))));
                lines.extend(indent(indent(seq)));
            } else {
                let trig;
                let mut flag = String::new();
                if ty == "on_key_down" {
                    let key = repr_str(&gsd(s, "key", "x"));
                    trig = format!("{key} in keys and {key} not in prev");
                } else {
                    flag = repr_str(&format!("_w{k}"));
                    lines.push(format!("    _c = {}", gen_expr_t(&t, gv(s, "cond"), "bool")));
                    trig = format!("_c and not m.get({flag})");
                }
                lines.push(format!("    if {sk} not in m:"));
                lines.push(format!("        m[{sk}] = {{'i': {n}, 't': api.time, 'c': {{}}}}"));
                lines.push(format!("    if {trig} and m[{sk}]['i'] >= {n}:"));
                lines.push(format!("        m[{sk}]['i'] = 0"));
                lines.push(format!("        m[{sk}]['t'] = api.time"));
                if ty == "on_when" {
                    lines.push(format!("    m[{flag}] = bool(_c)"));
                }
                lines.extend(indent(seq));
            }
            continue;
        }
        match ty {
            "on_start" => {
                lines.push("    if first:".into());
                lines.extend(indent(indent(body)));
            }
            "on_tick" => lines.extend(indent(body)),
            "on_key" => {
                lines.push(format!("    if {} in keys:", repr_str(&gsd(s, "key", "space"))));
                lines.extend(indent(indent(body)));
            }
            "on_key_down" => {
                let key = repr_str(&gsd(s, "key", "x"));
                lines.push(format!("    if {key} in keys and {key} not in prev:"));
                lines.extend(indent(indent(body)));
            }
            "on_when" => {
                let flag = repr_str(&format!("_w{k}"));
                lines.push(format!("    _c = {}", gen_expr_t(&t, gv(s, "cond"), "bool")));
                lines.push(format!("    if _c and not m.get({flag}):"));
                lines.extend(indent(indent(body)));
                lines.push(format!("    m[{flag}] = bool(_c)"));
            }
            _ => {}
        }
    }
    if scripts.is_empty() {
        lines.push("    pass".into());
    }
    Ok(lines.join("\n") + "\n")
}

/// ブロックのファイル（.blocks.json）を、コンピューターが動かす .py にして保存する。戻り値：.py の名前
pub fn save_with_python(scripts_dir: &Path, blocks_file: &str, prog: &Val) -> Result<String, String> {
    let stem = blocks_file.strip_suffix(".blocks.json").ok_or_else(|| format!("ブロックのファイル名が不正です: {blocks_file}"))?;
    let py_name = format!("{stem}.py");
    save(&scripts_dir.join(blocks_file), prog)?;
    let code = to_python(prog, blocks_file)?;
    std::fs::write(scripts_dir.join(&py_name), code).map_err(|e| e.to_string())?;
    Ok(py_name)
}
