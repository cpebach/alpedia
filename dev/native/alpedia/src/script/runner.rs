//! コンピューター機器から動かすゲーム内 Python スクリプト（担当：スクリプト）。ここだけ Python（CPython を埋め込む）。
//!
//! スクリプトは saves/<ワールド>/scripts/*.py に置き、`tick(api)` 関数を定義する。
//! コンピューターが起動している間、一定間隔で tick(api) が呼ばれる。
//! import できるのは math / random / statistics のみ（公開の関数だけを写した物）。
//! サンドボックス：読み込むときに文を調べ、`_` で始まる属性・`__` で始まる名前・フレームなどの内側の属性を使う
//! スクリプトは動かさない（組み込みの外へ出る道を塞ぐ）。getattr / hasattr も `_` で始まる名前は断る。
//! 1回の呼び出しが SCRIPT_BUDGET 秒を超えたら、見張りのスレッドが止める（止まらないループでゲームが止まらないように）。
//!
//! Python に渡す `api`（ScriptAPI）・機器（DeviceHandle）は #[pyclass]。中身は `control::Port` を通して World を読み書きする。
//!
//! ## World への橋渡し（安全の考え方）
//! World は Python の物ではないので、pyclass は World を持てない。`ScriptRunner::tick(world, ..)` が Python を呼ぶ間だけ、
//! スレッドローカル（CTX）に World の生ポインタを置き（`CtxGuard`）、pyclass のメソッドはそこから借りる（`with_world`）。
//! - Python を呼んでいる間、呼んだ側の Rust は `world` に触らない（借用は Python の呼び出しの前に終え、後で取り直す）
//! - `with_world` は借りている間 CTX を空にする。借りている間に Python が動いて（値の変換などで）もう一度借りようとしても、
//!   同じ World への `&mut` が 2 つになることはなく、「使えません」のエラーになる
//! - Python の値の変換（float() など、ユーザーの __float__ が動きうる物）は、借りる前に済ませる
//! - CTX はガードが外れると前の値に戻る。Python を呼ぶのは CTX を置いたスレッド（ゲームのスレッド）だけ
//!   （CTX はスレッドローカルなので、ほかのスレッドから pyclass のメソッドを呼んでも World には届かずエラーになる）
//!
//! ## ビルド・テスト（Windows・MSVC）
//! pyo3 は PATH の python（3.13：C:\Users\<user>\AppData\Local\Programs\Python\Python313）を見て
//! abi3 で libs\python3.lib につなぐ。そのままで `cargo build` が通る（PYO3_PYTHON・PYO3_CONFIG_FILE は要らなかった）。
//! 動かすとき（テストの exe も）は python3.dll・python313.dll が PATH にあること：
//! ```text
//! PATH="<Python313>;$PATH" cargo test --test script_runner --test script_blocks
//! ```
//! 別の python を使うときは PYO3_PYTHON=<python.exe>。

#![allow(unexpected_cfgs)] // pyo3 0.22 のマクロが gil-refs を見る

use std::cell::Cell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, AtomicU64, AtomicUsize, Ordering};

use pyo3::exceptions::{PyAttributeError, PyFileNotFoundError, PyImportError, PyRuntimeError, PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::sync::GILOnceCell;
use pyo3::types::{PyBool, PyDict, PyFloat, PyInt, PyList, PySet, PyString, PyTuple};

use crate::core::world::World;
use crate::script::control::{DevInfo, Port, PortFail};
use crate::util::val::num;
use crate::util::{Dict, Val, ValExt};

type R<T> = PyResult<T>;

pyo3::create_exception!(alpedia, PortError, PyValueError);
pyo3::create_exception!(alpedia, RadioError, PyRuntimeError);

const SAFE_BUILTINS: [&str; 38] = [
    "abs", "all", "any", "bool", "dict", "enumerate", "filter", "float", "int", "len", "list", "map", "max", "min", "pow", "range",
    "reversed", "round", "set", "sorted", "str", "sum", "tuple", "zip", "isinstance", "Exception", "ValueError", "KeyError",
    "IndexError", "ZeroDivisionError", "True", "False", "None", "getattr", "hasattr", "TypeError", "AttributeError", "RuntimeError",
];
const ALLOWED: [&str; 3] = ["math", "random", "statistics"];
/// 使えない属性（`_` で始まる物のほか）：フレーム・コード・トレースバックなど、ゲームの中身へたどれる物
pub const BLOCKED_ATTRS: [&str; 20] = [
    "gi_frame", "gi_code", "gi_yieldfrom", "gi_running", "cr_frame", "cr_code", "cr_await", "ag_frame", "ag_code", "ag_await",
    "f_globals", "f_locals", "f_builtins", "f_back", "f_code", "tb_frame", "tb_next", "co_consts", "mro", "format_map",
];
/// 1回の呼び出し（tick・読み込み）の時間の上限（秒）
pub const SCRIPT_BUDGET: f64 = 0.25;
pub const FACE_NAMES: [&str; 6] = ["+X", "-X", "+Y", "-Y", "+Z", "-Z"];

// ---------------------------------------------------------------------------
// World への橋渡し
// ---------------------------------------------------------------------------
thread_local! {
    static CTX: Cell<*mut World> = const { Cell::new(std::ptr::null_mut()) };
}

/// Python を呼ぶ間だけ World を置く（外れると前の値に戻す）
struct CtxGuard(*mut World);

impl CtxGuard {
    fn enter(w: &mut World) -> CtxGuard {
        let prev = CTX.with(|c| c.replace(w as *mut World));
        CtxGuard(prev)
    }
}

impl Drop for CtxGuard {
    fn drop(&mut self) {
        CTX.with(|c| c.set(self.0));
    }
}

/// スクリプトの実行中だけ World を借りる（借りている間は CTX を空にして、二重に借りないようにする）
fn with_world<T>(f: impl FnOnce(&mut World) -> R<T>) -> R<T> {
    let p = CTX.with(|c| c.replace(std::ptr::null_mut()));
    if p.is_null() {
        return Err(PyRuntimeError::new_err("ゲーム内スクリプトの実行中ではないので使えません"));
    }
    struct Restore(*mut World);
    impl Drop for Restore {
        fn drop(&mut self) {
            CTX.with(|c| c.set(self.0));
        }
    }
    let _r = Restore(p);
    // 安全：p は ScriptRunner::tick の `&mut World` から作った物で、その呼び出しの間（Python を呼んでいる間）だけ置かれる。
    // 呼んだ側はその間 world に触らず、CTX を空にしたのでここ以外に `&mut` は無い
    unsafe { f(&mut *p) }
}

fn fail_to_py(e: PortFail) -> PyErr {
    match e {
        PortFail::Port(m) => PortError::new_err(m),
        PortFail::Radio(m) => RadioError::new_err(m),
        PortFail::Value(m) => PyValueError::new_err(m),
    }
}

/// Python から見た Port（api と機器で共有する。姿勢を 1 ティック覚える）
#[pyclass(module = "alpedia")]
pub struct PyPort {
    pub port: Port,
}

/// Port のメソッドを World を借りて呼ぶ
fn pcall<T>(port: &Py<PyPort>, py: Python<'_>, f: impl FnOnce(&mut Port, &mut World) -> Result<T, PortFail>) -> R<T> {
    let mut p = port.bind(py).try_borrow_mut()?;
    with_world(|w| f(&mut p.port, w).map_err(fail_to_py))
}

// ---------------------------------------------------------------------------
// Python の値と Val
// ---------------------------------------------------------------------------

/// Val → Python の値
pub fn val_to_py(py: Python<'_>, v: &Val) -> PyObject {
    match v {
        Val::Null => py.None(),
        Val::Bool(b) => b.into_py(py),
        Val::Number(n) => {
            if let Some(i) = n.as_i64() {
                i.into_py(py)
            } else if let Some(u) = n.as_u64() {
                u.into_py(py)
            } else {
                n.as_f64().unwrap_or(0.0).into_py(py)
            }
        }
        Val::String(s) => s.into_py(py),
        Val::Array(a) => PyList::new_bound(py, a.iter().map(|x| val_to_py(py, x))).into_any().unbind(),
        Val::Object(o) => {
            let d = PyDict::new_bound(py);
            for (k, x) in o {
                let _ = d.set_item(k, val_to_py(py, x));
            }
            d.into_any().unbind()
        }
    }
}

fn dict_to_py<'py>(py: Python<'py>, d: &Dict) -> Bound<'py, PyDict> {
    let out = PyDict::new_bound(py);
    for (k, x) in d {
        let _ = out.set_item(k, val_to_py(py, x));
    }
    out
}

/// Python の値 → Val。strict：送れない値（JSON にできない物）はエラー。でなければ文字（repr）にする
pub fn py_to_val(o: &Bound<'_, PyAny>, strict: bool) -> Result<Val, String> {
    fn go(o: &Bound<'_, PyAny>, strict: bool, depth: usize) -> Result<Val, String> {
        if depth > 100 {
            return Err("入れ子が深すぎます".into());
        }
        if o.is_none() {
            return Ok(Val::Null);
        }
        if let Ok(b) = o.downcast::<PyBool>() {
            return Ok(Val::Bool(b.is_true()));
        }
        if o.is_instance_of::<PyInt>() {
            if let Ok(i) = o.extract::<i64>() {
                return Ok(Val::from(i));
            }
            let f: f64 = o.extract().map_err(|e| e.to_string())?;
            return Ok(num(f));
        }
        if let Ok(f) = o.downcast::<PyFloat>() {
            let x = f.value();
            if !x.is_finite() && strict {
                return Err(format!("Out of range float values are not JSON compliant: {}", crate::script::pyfmt::float_repr(x)));
            }
            return Ok(num(x));
        }
        if let Ok(s) = o.downcast::<PyString>() {
            return Ok(Val::from(s.to_cow().map_err(|e| e.to_string())?.into_owned()));
        }
        if let Ok(d) = o.downcast::<PyDict>() {
            let mut m = Dict::new();
            for (k, v) in d.iter() {
                let key = if let Ok(s) = k.downcast::<PyString>() {
                    s.to_cow().map_err(|e| e.to_string())?.into_owned()
                } else if k.is_none() || k.is_instance_of::<PyBool>() || k.is_instance_of::<PyInt>() || k.is_instance_of::<PyFloat>() {
                    // json.dumps と同じく、文字以外のキーは文字にする
                    match go(&k, strict, depth + 1)? {
                        Val::Null => "null".into(),
                        Val::Bool(b) => if b { "true".into() } else { "false".into() },
                        x => crate::script::pyfmt::py_str(&x),
                    }
                } else if strict {
                    return Err(format!("keys must be str, int, float, bool or None, not {}", type_name(&k)));
                } else {
                    k.str().map(|s| s.to_string()).unwrap_or_default()
                };
                m.insert(key, go(&v, strict, depth + 1)?);
            }
            return Ok(Val::Object(m));
        }
        if o.is_instance_of::<PyList>() || o.is_instance_of::<PyTuple>() || (!strict && o.is_instance_of::<PySet>()) {
            let mut a = Vec::new();
            for x in o.iter().map_err(|e| e.to_string())? {
                a.push(go(&x.map_err(|e| e.to_string())?, strict, depth + 1)?);
            }
            return Ok(Val::Array(a));
        }
        if strict {
            return Err(format!("送れるのは数値・文字・True/False/None と、それらのリスト・辞書です（{}）", type_name(o)));
        }
        Ok(Val::from(o.repr().map(|s| s.to_string()).unwrap_or_default()))
    }
    go(o, strict, 0)
}

fn type_name(o: &Bound<'_, PyAny>) -> String {
    o.get_type().name().map(|n| n.to_string()).unwrap_or_else(|_| "?".into())
}

/// Python の float(v)
fn fl(v: &Bound<'_, PyAny>) -> R<f64> {
    module(v.py(), "builtins")?.getattr("float")?.call1((v,))?.extract()
}

fn vlist(v: &Bound<'_, PyAny>) -> R<Vec<f64>> {
    v.iter()?.map(|x| fl(&x?)).collect()
}

// ---------------------------------------------------------------------------
// サンドボックス
// ---------------------------------------------------------------------------

// ---- 時間の見張り：呼び出しの間だけ締め切りを置き、過ぎたら見張りのスレッドがそのスレッドに例外を投げる ----
static DEADLINE_MS: AtomicU64 = AtomicU64::new(0);
static TARGET_TID: AtomicI64 = AtomicI64::new(0);
/// 投げる例外の型（builtins.TimeoutError）。Python から引いた物を持つ（型は builtins が持つので消えない）
static TIMEOUT_TYPE: AtomicUsize = AtomicUsize::new(0);

fn clock_ms() -> u64 {
    static T0: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    T0.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64 + 1
}

fn start_watchdog() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        std::thread::spawn(|| loop {
            std::thread::sleep(std::time::Duration::from_millis(20));
            let dl = DEADLINE_MS.load(Ordering::SeqCst);
            if dl == 0 || clock_ms() < dl {
                continue;
            }
            Python::with_gil(|_py| {
                // GIL を持ってから見直す（呼び出しが終わって締め切りが消えていたら何もしない）
                let dl = DEADLINE_MS.load(Ordering::SeqCst);
                if dl != 0 && clock_ms() >= dl {
                    DEADLINE_MS.store(0, Ordering::SeqCst);
                    let tid = TARGET_TID.load(Ordering::SeqCst);
                    let t = TIMEOUT_TYPE.load(Ordering::SeqCst) as *mut pyo3::ffi::PyObject;
                    if !t.is_null() {
                        // 安全：GIL を持っている。t は builtins.TimeoutError（消えない型）
                        unsafe {
                            pyo3::ffi::PyThreadState_SetAsyncExc(tid as _, t);
                        }
                    }
                }
            });
        });
    });
}

/// f を時間の見張りつきで呼ぶ。時間切れなら TimeoutError
/// 見張りは 1 つなので、スクリプトは 1 度に 1 つだけ動かす（ゲームはもともと 1 つのスレッド。テストなどで
/// 複数のスレッドから動かしても、ほかのスレッドが期限を書き換えて止まらないループが見逃されないように）
static RUN_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn guarded<T>(py: Python<'_>, f: impl FnOnce() -> R<T>) -> R<T> {
    // 待つ間は GIL を手放す（持ったまま待つと、動いている側が GIL を取り戻せず止まる）
    let _run = loop {
        match RUN_LOCK.try_lock() {
            Ok(g) => break g,
            Err(std::sync::TryLockError::Poisoned(e)) => break e.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => py.allow_threads(|| std::thread::sleep(std::time::Duration::from_millis(1))),
        }
    };
    if TIMEOUT_TYPE.load(Ordering::SeqCst) == 0 {
        let t = module(py, "builtins")?.getattr("TimeoutError")?;
        TIMEOUT_TYPE.store(t.as_ptr() as usize, Ordering::SeqCst);
    }
    start_watchdog();
    let tid: i64 = module(py, "threading")?.call_method0("get_ident")?.extract()?;
    TARGET_TID.store(tid, Ordering::SeqCst);
    DEADLINE_MS.store(clock_ms() + (SCRIPT_BUDGET * 1000.0) as u64, Ordering::SeqCst);
    let r = f();
    DEADLINE_MS.store(0, Ordering::SeqCst);
    // 終わった直後に届いた例外が、ほかの所で出ないように消す。安全：GIL を持っている
    unsafe {
        pyo3::ffi::PyThreadState_SetAsyncExc(tid as _, std::ptr::null_mut());
    }
    r
}

/// 文を調べる：`_` で始まる属性・`__` で始まる名前・内側の属性・`_` で始まる名前の import は断る（SyntaxError）
pub fn check_script(py: Python<'_>, src: &str, path: &str) -> R<()> {
    // サンドボックスの外で呼ばれるので、ふつうの import（モジュールのロックを待つ）で取る。
    // sys.modules を直接見ると、別のスレッドが読み込み中の作りかけの ast を掴むことがある
    let ast = py.import_bound("ast")?;
    let tree = ast.call_method1("parse", (src, path))?;
    let (attr_t, name_t, alias_t) = (ast.getattr("Attribute")?, ast.getattr("Name")?, ast.getattr("alias")?);
    for node in ast.call_method1("walk", (&tree,))?.iter()? {
        let node = node?;
        let bad: Option<String> = if node.is_instance(&attr_t)? {
            let a: String = node.getattr("attr")?.extract()?;
            if a.starts_with('_') || BLOCKED_ATTRS.contains(&a.as_str()) { Some(format!("属性 .{a}")) } else { None }
        } else if node.is_instance(&name_t)? {
            let n: String = node.getattr("id")?.extract()?;
            if n.starts_with("__") { Some(format!("名前 {n}")) } else { None }
        } else if node.is_instance(&alias_t)? {
            let n: String = node.getattr("name")?.extract()?;
            if n.split('.').any(|x| x.starts_with('_')) { Some(format!("import {n}")) } else { None }
        } else {
            None
        };
        if let Some(what) = bad {
            let line: i64 = node.getattr("lineno").and_then(|l| l.extract()).unwrap_or(0);
            let msg = format!("ゲーム内スクリプトでは {what} は使えません（_ で始まる物・内側の属性は安全のため使えません）");
            let err = module(py, "builtins")?.getattr("SyntaxError")?.call1((msg, (path, line, 0, py.None())))?;
            return Err(PyErr::from_value_bound(err));
        }
    }
    Ok(())
}

/// getattr の代わり（`_` で始まる名前・内側の属性は断る）
#[pyfunction]
#[pyo3(signature = (obj, name, *default))]
fn safe_getattr<'py>(obj: &Bound<'py, PyAny>, name: &str, default: &Bound<'py, PyTuple>) -> R<Bound<'py, PyAny>> {
    if name.starts_with('_') || BLOCKED_ATTRS.contains(&name) {
        return Err(PyAttributeError::new_err(format!("ゲーム内スクリプトでは属性 {name} は使えません")));
    }
    match obj.getattr(name) {
        Ok(v) => Ok(v),
        Err(e) if !default.is_empty() && e.is_instance_of::<PyAttributeError>(obj.py()) => default.get_item(0),
        Err(e) => Err(e),
    }
}

/// hasattr の代わり
#[pyfunction]
fn safe_hasattr(obj: &Bound<'_, PyAny>, name: &str) -> R<bool> {
    if name.starts_with('_') || BLOCKED_ATTRS.contains(&name) {
        return Err(PyAttributeError::new_err(format!("ゲーム内スクリプトでは属性 {name} は使えません")));
    }
    obj.hasattr(name)
}

/// 読み込み済みのモジュール（sys.modules から。サンドボックスの中で呼んでも安全な __import__ を通らない）。
/// 無ければ読み込む（サンドボックスの外＝Python のフレームが無いときだけ。`warm_modules` で先に読んでおく）
fn module<'py>(py: Python<'py>, name: &str) -> R<Bound<'py, PyAny>> {
    // SAFETY: GIL を持っている。sys.modules の辞書への借りた参照（インタープリターが持っている）
    let mods = unsafe { Bound::from_borrowed_ptr(py, pyo3::ffi::PyImport_GetModuleDict()) };
    let mods = mods.downcast_into::<PyDict>()?;
    match mods.get_item(name)? {
        Some(m) => Ok(m),
        None => Ok(py.import_bound(name)?.into_any()),
    }
}

/// スクリプトの中から使うモジュールを先に読んでおく（サンドボックスの外で）
fn warm_modules(py: Python<'_>) -> R<()> {
    for m in ["builtins", "math", "random", "statistics", "types", "ast", "traceback", "threading"] {
        py.import_bound(m)?;
    }
    Ok(())
}

/// スクリプトの import（math / random / statistics だけ。公開の関数・値だけを写したモジュール）
#[pyfunction]
#[pyo3(signature = (name, *_a, **_k))]
fn safe_import<'py>(py: Python<'py>, name: &str, _a: &Bound<'py, PyTuple>, _k: Option<&Bound<'py, PyDict>>) -> R<Bound<'py, PyAny>> {
    if !ALLOWED.contains(&name) {
        return Err(PyImportError::new_err(format!("ゲーム内スクリプトでは '{name}' は使えません（math, random, statistics のみ）")));
    }
    static STORE: GILOnceCell<Py<PyDict>> = GILOnceCell::new();
    let store = STORE.get_or_init(py, || PyDict::new_bound(py).unbind()).bind(py);
    if let Some(m) = store.get_item(name)? {
        return Ok(m);
    }
    // statistics.sys・random._os のような、外へ出る道を渡さない
    let src = module(py, name)?;
    let types = module(py, "types")?;
    let module_t = types.getattr("ModuleType")?;
    let m = module_t.call1((name,))?;
    for k in src.dir()?.iter() {
        let k: String = k.extract()?;
        if k.starts_with('_') {
            continue;
        }
        let v = src.getattr(k.as_str())?;
        if v.is_instance(&module_t)? {
            continue;
        }
        m.setattr(k.as_str(), v)?;
    }
    store.set_item(name, &m)?;
    Ok(m)
}

fn safe_builtins<'py>(py: Python<'py>) -> R<Bound<'py, PyDict>> {
    let b = module(py, "builtins")?;
    let d = PyDict::new_bound(py);
    for k in SAFE_BUILTINS {
        if let Ok(v) = b.getattr(k) {
            d.set_item(k, v)?;
        }
    }
    d.set_item("__import__", wrap_pyfunction_bound!(safe_import, py)?)?;
    d.set_item("getattr", wrap_pyfunction_bound!(safe_getattr, py)?)?;
    d.set_item("hasattr", wrap_pyfunction_bound!(safe_hasattr, py)?)?;
    d.set_item("print", py.None())?;
    Ok(d)
}

/// scripts/ 内のファイルパス（フォルダ外を指す名前は拒否）
pub fn script_path(world_dir: &Path, name: &str) -> Result<PathBuf, String> {
    let ok = name.len() > 3
        && name.ends_with(".py")
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.')
        && !name.starts_with('.');
    if !ok {
        return Err(format!("ファイル名が不正です: '{name}'（半角英数字・- _ . で、.py で終わる名前）"));
    }
    Ok(world_dir.join("scripts").join(name))
}

// ---------------------------------------------------------------------------
// 表面の文字
// ---------------------------------------------------------------------------

/// display() の face
#[derive(Clone, Debug, PartialEq)]
pub enum Face {
    /// 省略：ブロックの向き
    Default,
    All,
    Name(String),
    Index(i64),
}

fn color(v: Option<Vec<f64>>, default: &[f64], n: usize) -> Vec<f64> {
    let Some(mut x) = v else { return default.to_vec() };
    x.truncate(4);
    if x.iter().any(|&a| a > 1.0) {
        x = x.iter().map(|a| a / 255.0).collect();
    }
    while x.len() < n {
        x.push(1.0);
    }
    x.into_iter().map(|a| a.clamp(0.0, 1.0)).collect()
}

/// 表面に出す文字の辞書（text が None なら None＝消す）。direction は機器の向きの番号（face 省略時に使う）
pub fn display_payload(direction: usize, text: Option<&str>, face: Face, width: Option<f64>, color_: Option<Vec<f64>>,
                       background: Option<Vec<f64>>) -> Result<Option<Val>, String> {
    let Some(text) = text.filter(|t| !t.is_empty()) else { return Ok(None) };
    let f = match face {
        Face::Default => Val::from(direction),
        Face::All => Val::from("all"),
        Face::Name(s) => {
            if s.to_lowercase() == "all" {
                Val::from("all")
            } else {
                let u = s.to_uppercase();
                match FACE_NAMES.iter().position(|n| *n == u) {
                    Some(k) => Val::from(k),
                    None => return Err("face は ['+X', '-X', '+Y', '-Y', '+Z', '-Z'] か 'all' です".into()),
                }
            }
        }
        Face::Index(k) => Val::from(k.rem_euclid(6)),
    };
    let w = match width {
        None => Val::Null,
        Some(w) => num(w.max(0.05).min(50.0)),
    };
    let txt: String = text.chars().take(2000).collect();
    let mut d = Dict::new();
    d.insert("text".into(), Val::from(txt));
    d.insert("face".into(), f);
    d.insert("width".into(), w);
    d.insert("color".into(), Val::Array(color(color_, &[1.0, 1.0, 1.0], 3).into_iter().map(num).collect()));
    d.insert("background".into(), Val::Array(color(background, &[0.04, 0.05, 0.08, 0.92], 4).into_iter().map(num).collect()));
    Ok(Some(Val::Object(d)))
}

/// Python の引数から display_payload
fn display_from_py(direction: usize, text: &Bound<'_, PyAny>, face: Option<&Bound<'_, PyAny>>, width: Option<&Bound<'_, PyAny>>,
                   color_: Option<&Bound<'_, PyAny>>, background: Option<&Bound<'_, PyAny>>) -> R<Option<Val>> {
    let txt = if text.is_none() || text.eq("")? { None } else { Some(text.str()?.to_string()) };
    let face = match face.filter(|f| !f.is_none()) {
        None => Face::Default,
        Some(f) => match f.downcast::<PyString>() {
            Ok(s) => Face::Name(s.to_string()),
            Err(_) => Face::Index(module(f.py(), "builtins")?.getattr("int")?.call1((f,))?.extract()?),
        },
    };
    let width = match width.filter(|w| !w.is_none()) {
        None => None,
        Some(w) => Some(fl(w)?),
    };
    let col = |c: Option<&Bound<'_, PyAny>>| -> R<Option<Vec<f64>>> {
        match c.filter(|c| !c.is_none()) {
            None => Ok(None),
            Some(c) => Ok(Some(vlist(c)?)),
        }
    };
    display_payload(direction, txt.as_deref(), face, width, col(color_)?, col(background)?).map_err(PyValueError::new_err)
}

// ---------------------------------------------------------------------------
// 機器（DeviceHandle）
// ---------------------------------------------------------------------------

/// スクリプトから見た機器。中身は Port を通して読み書きする
#[pyclass(module = "alpedia")]
pub struct DeviceHandle {
    port: Py<PyPort>,
    i: i64,
    /// 種類 ID（定義の id）
    kind_: String,
    /// スクリプトから見た種類（type。MOD の機器は behavior）
    type_: String,
    name_: String,
    dir_: &'static str,
}

impl DeviceHandle {
    fn from_info(port: Py<PyPort>, info: &DevInfo) -> DeviceHandle {
        DeviceHandle { port, i: info.index as i64, kind_: info.def.clone(), type_: info.kind.clone(), name_: info.name.clone(), dir_: info.dir_name }
    }
    fn get(&self, py: Python<'_>, key: &str, default: Val) -> R<PyObject> {
        let i = self.i;
        let v = pcall(&self.port, py, |p, w| p.device_get(w, i, key, default))?;
        Ok(val_to_py(py, &v))
    }
    fn set(&self, py: Python<'_>, key: &str, v: &Bound<'_, PyAny>) -> R<()> {
        let val = if key == "open" { num(fl(v)?) } else { Val::Bool(v.is_truthy()?) };
        let i = self.i;
        pcall(&self.port, py, |p, w| p.device_set(w, i, key, &val))
    }
    fn act_rotate(&self, py: Python<'_>, angle: &Bound<'_, PyAny>, speed: Option<&Bound<'_, PyAny>>, absolute: bool) -> R<()> {
        let a = fl(angle)?;
        let s = match speed.filter(|s| !s.is_none()) { Some(s) => Some(fl(s)?), None => None };
        let i = self.i;
        pcall(&self.port, py, |p, w| p.act_rotate(w, i, a, s, absolute))
    }
    fn act_extend(&self, py: Python<'_>, amount: Option<&Bound<'_, PyAny>>, speed: Option<&Bound<'_, PyAny>>, absolute: bool, retract: bool) -> R<()> {
        let a = match amount { Some(a) => fl(a)?, None => 1.0 };
        let s = match speed.filter(|s| !s.is_none()) { Some(s) => Some(fl(s)?), None => None };
        let i = self.i;
        if retract {
            pcall(&self.port, py, |p, w| p.act_retract(w, i, a, s))
        } else {
            pcall(&self.port, py, |p, w| p.act_extend(w, i, a, s, absolute))
        }
    }
}

#[pymethods]
impl DeviceHandle {
    #[getter]
    fn name(&self) -> String {
        self.name_.clone()
    }
    #[getter]
    fn r#type(&self) -> String {
        self.type_.clone()
    }
    #[getter]
    fn kind(&self) -> String {
        self.kind_.clone()
    }
    #[getter]
    fn direction(&self) -> &'static str {
        self.dir_
    }
    #[getter]
    fn state<'py>(&self, py: Python<'py>) -> R<Bound<'py, PyDict>> {
        let i = self.i;
        let st = pcall(&self.port, py, |p, w| p.device_state(w, i))?;
        Ok(dict_to_py(py, &st))
    }
    #[getter]
    fn index(&self) -> i64 {
        self.i
    }
    /// MOD の機器の state["data"]（コピー）
    #[getter]
    fn data<'py>(&self, py: Python<'py>) -> R<Bound<'py, PyDict>> {
        let i = self.i;
        let d = pcall(&self.port, py, |p, w| p.custom_data(w, i).map(|d| d.clone()))?;
        Ok(dict_to_py(py, &d))
    }

    /// MOD の機器（Addon::device_prop / device_method）の値・操作
    fn __getattr__(slf: &Bound<'_, Self>, name: &str) -> R<PyObject> {
        let py = slf.py();
        if name.starts_with('_') {
            return Err(PyAttributeError::new_err(name.to_string()));
        }
        let me = slf.borrow();
        let (beh, i) = (me.type_.clone(), me.i);
        let (prop, custom) = pcall(&me.port, py, |p, w| {
            let cid = p.cid.clone();
            let custom = p.con(w)?.dev_type(i as usize) == Some("custom");
            let v = w.ask_addons(|a, w| a.device_prop(w, &beh, &cid, i as usize, name));
            Ok((v, custom))
        })?;
        if let Some(v) = prop {
            return Ok(val_to_py(py, &v));
        }
        if custom {
            let m = ExtMethod { port: me.port.clone_ref(py), i, beh, name: name.to_string(), dev_name: me.name_.clone() };
            return Ok(Py::new(py, m)?.into_any());
        }
        Err(PyAttributeError::new_err(format!("{}（{}）に '{name}' はありません", me.name_, me.type_)))
    }

    /// このブロックの表面に文字を表示（コンピューターのみ）
    #[pyo3(signature = (text, face=None, width=None, color=None, background=None))]
    fn display(&self, py: Python<'_>, text: &Bound<'_, PyAny>, face: Option<&Bound<'_, PyAny>>, width: Option<&Bound<'_, PyAny>>,
               color: Option<&Bound<'_, PyAny>>, background: Option<&Bound<'_, PyAny>>) -> R<()> {
        if self.type_ != "computer" {
            return Err(PyValueError::new_err("display() はコンピューターでのみ使えます"));
        }
        let i = self.i;
        let dir = pcall(&self.port, py, |p, w| p.device_dir(w, i))?;
        let pl = display_from_py(dir, text, face, width, color, background)?;
        pcall(&self.port, py, |p, w| p.set_display(w, i, pl))
    }

    fn clear_display(&self, py: Python<'_>) -> R<()> {
        let i = self.i;
        pcall(&self.port, py, |p, w| p.set_display(w, i, None))
    }

    #[getter]
    fn cell<'py>(&self, py: Python<'py>) -> R<Bound<'py, PyTuple>> {
        let i = self.i;
        let c = pcall(&self.port, py, |p, w| p.device_cell(w, i))?;
        Ok(PyTuple::new_bound(py, c))
    }

    /// 構築物の重心から見たローカル座標での位置 [x,y,z] (m)
    #[getter]
    fn offset(&self, py: Python<'_>) -> R<Vec<f64>> {
        let i = self.i;
        Ok(pcall(&self.port, py, |p, w| p.device_offset(w, i))?.to_vec())
    }

    // 推進機 -----------------------------------------------------------
    /// 点火する（電気を使う。燃えていれば何もしない）
    fn ignite(&self, py: Python<'_>) -> R<()> {
        self.set(py, "ignite", PyBool::new_bound(py, true).as_any())
    }
    /// 燃えているか
    #[getter]
    fn lit(&self, py: Python<'_>) -> R<bool> {
        self.get(py, "lit", Val::Bool(false))?.bind(py).is_truthy()
    }
    /// いまの出力 0〜1（バルブから来る燃料の量で決まる）
    #[getter]
    fn get_throttle(&self, py: Python<'_>) -> R<PyObject> {
        let v = self.get(py, "firing", num(0.0))?;
        Ok(if v.bind(py).is_truthy()? { v } else { 0.0.into_py(py) })
    }

    // バルブ -----------------------------------------------------------
    /// 開き具合 0〜1（0 で閉）
    #[getter]
    fn get_open(&self, py: Python<'_>) -> R<PyObject> {
        self.get(py, "open", num(1.0))
    }
    #[setter]
    fn set_open(&self, py: Python<'_>, v: &Bound<'_, PyAny>) -> R<()> {
        self.set(py, "open", v)
    }
    #[getter]
    fn get_flow(&self, py: Python<'_>) -> R<PyObject> {
        self.get(py, "open", num(1.0))
    }
    #[setter]
    fn set_flow(&self, py: Python<'_>, v: &Bound<'_, PyAny>) -> R<()> {
        self.set(py, "open", v)
    }

    // アクチュエーター -------------------------------------------------
    /// 出力側を angle 度だけ回す（相対）。speed: 度/秒
    #[pyo3(signature = (angle, speed=None))]
    fn rotate(&self, py: Python<'_>, angle: &Bound<'_, PyAny>, speed: Option<&Bound<'_, PyAny>>) -> R<()> {
        self.act_rotate(py, angle, speed, false)
    }
    /// 角度 angle 度まで回す（絶対）
    #[pyo3(signature = (angle, speed=None))]
    fn rotate_to(&self, py: Python<'_>, angle: &Bound<'_, PyAny>, speed: Option<&Bound<'_, PyAny>>) -> R<()> {
        self.act_rotate(py, angle, speed, true)
    }
    /// amount ブロック分押し出す（相対）。speed: ブロック/秒
    #[pyo3(signature = (amount=None, speed=None))]
    fn extend(&self, py: Python<'_>, amount: Option<&Bound<'_, PyAny>>, speed: Option<&Bound<'_, PyAny>>) -> R<()> {
        self.act_extend(py, amount, speed, false, false)
    }
    /// amount ブロック分引き込む
    #[pyo3(signature = (amount=None, speed=None))]
    fn retract(&self, py: Python<'_>, amount: Option<&Bound<'_, PyAny>>, speed: Option<&Bound<'_, PyAny>>) -> R<()> {
        self.act_extend(py, amount, speed, false, true)
    }
    /// 伸び量を position ブロック（0〜1）にする（絶対）
    #[pyo3(signature = (position, speed=None))]
    fn extend_to(&self, py: Python<'_>, position: &Bound<'_, PyAny>, speed: Option<&Bound<'_, PyAny>>) -> R<()> {
        self.act_extend(py, Some(position), speed, true, false)
    }
    /// このアクチュエーターに action ができるか
    fn can(&self, py: Python<'_>, action: &str) -> R<bool> {
        let i = self.i;
        pcall(&self.port, py, |p, w| p.act_can(w, i, action))
    }
    /// アクチュエーターの種類："rotor" / "piston" / "hinge"
    #[getter]
    fn motion(&self, py: Python<'_>) -> R<&'static str> {
        let i = self.i;
        pcall(&self.port, py, |p, w| p.act_motion(w, i))
    }
    /// 出力面の結合を切り離す。切り離したら True
    fn detach(&self, py: Python<'_>) -> R<bool> {
        let i = self.i;
        pcall(&self.port, py, |p, w| p.act_detach(w, i))
    }
    /// 出力面の先のブロックと結合する。結果のメッセージを返す
    fn attach(&self, py: Python<'_>) -> R<String> {
        let i = self.i;
        pcall(&self.port, py, |p, w| p.act_attach(w, i))
    }
    /// P メニューで設定した動作を実行する
    fn execute(&self, py: Python<'_>) -> R<String> {
        let i = self.i;
        pcall(&self.port, py, |p, w| p.act_execute(w, i))
    }
    #[getter]
    fn angle(&self, py: Python<'_>) -> R<PyObject> {
        self.get(py, "angle", num(0.0))
    }
    #[getter]
    fn get_extension(&self, py: Python<'_>) -> R<PyObject> {
        self.get(py, "ext", num(0.0))
    }
    #[setter]
    fn set_extension(&self, py: Python<'_>, v: &Bound<'_, PyAny>) -> R<()> {
        self.act_extend(py, Some(v), None, true, false)
    }
    #[getter]
    fn attached(&self, py: Python<'_>) -> R<bool> {
        let i = self.i;
        pcall(&self.port, py, |p, w| p.act_attached(w, i))
    }
    /// 出力側ブロックの向き（度）
    #[getter]
    fn output_angle(&self, py: Python<'_>) -> R<f64> {
        let i = self.i;
        pcall(&self.port, py, |p, w| p.act_output_angle(w, i))
    }
    #[getter]
    fn busy(&self, py: Python<'_>) -> R<bool> {
        let i = self.i;
        pcall(&self.port, py, |p, w| p.act_busy(w, i))
    }

    // 汎用 ON/OFF
    #[getter]
    fn get_enabled(&self, py: Python<'_>) -> R<PyObject> {
        self.get(py, "enabled", Val::Bool(true))
    }
    #[setter]
    fn set_enabled(&self, py: Python<'_>, v: &Bound<'_, PyAny>) -> R<()> {
        self.set(py, "enabled", v)
    }

    // 読み取り
    #[getter]
    fn contents<'py>(&self, py: Python<'py>) -> R<Bound<'py, PyDict>> {
        let i = self.i;
        let v = pcall(&self.port, py, |p, w| p.device_get(w, i, "contents", Val::Null))?;
        Ok(match v {
            Val::Object(d) => dict_to_py(py, &d),
            _ => PyDict::new_bound(py),
        })
    }
    #[getter]
    fn charge(&self, py: Python<'_>) -> R<PyObject> {
        self.get(py, "charge", num(0.0))
    }

    fn __repr__(&self) -> String {
        format!("<{} '{}'>", self.type_, self.name_)
    }
}

/// MOD の機器の操作（`d.名前(...)`。Addon::device_method を呼ぶ）
#[pyclass(module = "alpedia")]
pub struct ExtMethod {
    port: Py<PyPort>,
    i: i64,
    beh: String,
    name: String,
    dev_name: String,
}

#[pymethods]
impl ExtMethod {
    #[pyo3(signature = (*args))]
    fn __call__(&self, py: Python<'_>, args: &Bound<'_, PyTuple>) -> R<PyObject> {
        let vals: Vec<Val> = args.iter().map(|a| py_to_val(&a, true)).collect::<Result<_, _>>().map_err(PyTypeError::new_err)?;
        let (beh, name, i) = (self.beh.clone(), self.name.clone(), self.i as usize);
        let r = pcall(&self.port, py, |p, w| {
            let cid = p.cid.clone();
            p.reset_pose();
            Ok(w.ask_addons(|a, w| a.device_method(w, &beh, &cid, i, &name, &vals)))
        })?;
        match r {
            Some(Ok(v)) => Ok(val_to_py(py, &v)),
            Some(Err(m)) => Err(PyValueError::new_err(m)),
            None => Err(PyAttributeError::new_err(format!("{}（{}）に '{}' はありません", self.dev_name, self.beh, self.name))),
        }
    }
    fn __repr__(&self) -> String {
        format!("<{} の {}>", self.dev_name, self.name)
    }
}

/// MOD が足した api の関数（`api.名前(...)`。Addon::api_func を呼ぶ）
#[pyclass(module = "alpedia")]
pub struct ExtApiFunc {
    port: Py<PyPort>,
    name: String,
}

#[pymethods]
impl ExtApiFunc {
    #[pyo3(signature = (*args))]
    fn __call__(&self, py: Python<'_>, args: &Bound<'_, PyTuple>) -> R<PyObject> {
        let vals: Vec<Val> = args.iter().map(|a| py_to_val(&a, true)).collect::<Result<_, _>>().map_err(PyTypeError::new_err)?;
        let name = self.name.clone();
        let r = pcall(&self.port, py, |p, w| {
            let cid = p.cid.clone();
            Ok(w.ask_addons(|a, w| a.api_func(w, &cid, &name, &vals)))
        })?;
        match r {
            Some(Ok(v)) => Ok(val_to_py(py, &v)),
            Some(Err(m)) => Err(PyValueError::new_err(m)),
            None => Err(PyAttributeError::new_err(format!("api に '{}' はありません", self.name))),
        }
    }
    fn __repr__(&self) -> String {
        format!("<api.{}>", self.name)
    }
}

// ---------------------------------------------------------------------------
// api（ScriptAPI）
// ---------------------------------------------------------------------------

/// スクリプトの tick(api) に渡す api。構築物の中身は Port を通してだけ読み書きする
#[pyclass(module = "alpedia")]
pub struct ScriptAPI {
    port: Py<PyPort>,
    /// このコンピューターの番号
    ci: i64,
    /// スクリプト用の保存領域（dict。セーブされる）
    #[pyo3(get, set)]
    memory: PyObject,
    /// このティックの api.log の文
    #[pyo3(get, set)]
    logs: Py<PyList>,
}

impl ScriptAPI {
    fn pose(&self, py: Python<'_>) -> R<crate::script::control::Pose> {
        pcall(&self.port, py, |p, w| p.pose(w))
    }
    fn up_v(&self, py: Python<'_>) -> R<[f64; 3]> {
        pcall(&self.port, py, |p, w| p.up(w))
    }
}

#[pymethods]
impl ScriptAPI {
    // 状態
    #[getter]
    fn time(&self, py: Python<'_>) -> R<f64> {
        pcall(&self.port, py, |p, w| Ok(p.time(w)))
    }
    #[getter]
    fn position(&self, py: Python<'_>) -> R<Vec<f64>> {
        Ok(self.pose(py)?.com.to_vec())
    }
    #[getter]
    fn velocity(&self, py: Python<'_>) -> R<Vec<f64>> {
        Ok(self.pose(py)?.vel.to_vec())
    }
    #[getter]
    fn speed(&self, py: Python<'_>) -> R<f64> {
        Ok(crate::util::v3::norm(self.pose(py)?.vel))
    }
    #[getter]
    fn mass(&self, py: Python<'_>) -> R<f64> {
        pcall(&self.port, py, |p, w| p.mass(w))
    }
    #[getter]
    fn up(&self, py: Python<'_>) -> R<Vec<f64>> {
        Ok(self.up_v(py)?.to_vec())
    }
    /// 重心の場所の重力加速度 [x,y,z] m/s²（近くのすべての天体の分を足したもの）
    #[getter]
    fn gravity(&self, py: Python<'_>) -> R<Vec<f64>> {
        Ok(pcall(&self.port, py, |p, w| p.gravity(w))?.to_vec())
    }
    /// 惑星の上方向を構築物のローカル座標で表したもの（直立なら [0,1,0]）
    #[getter]
    fn up_local(&self, py: Python<'_>) -> R<Vec<f64>> {
        let up = self.up_v(py)?;
        Ok(self.pose(py)?.to_local(up).to_vec())
    }
    #[getter]
    fn velocity_local(&self, py: Python<'_>) -> R<Vec<f64>> {
        let p = self.pose(py)?;
        Ok(p.to_local(p.vel).to_vec())
    }
    #[getter]
    fn angular_velocity_local(&self, py: Python<'_>) -> R<Vec<f64>> {
        let p = self.pose(py)?;
        Ok(p.to_local(p.ang_vel).to_vec())
    }
    #[getter]
    fn altitude(&self, py: Python<'_>) -> R<f64> {
        pcall(&self.port, py, |p, w| p.altitude(w))
    }
    #[getter]
    fn vertical_speed(&self, py: Python<'_>) -> R<f64> {
        let v = self.pose(py)?.vel;
        Ok(crate::util::v3::dot(v, self.up_v(py)?))
    }
    #[getter]
    fn power<'py>(&self, py: Python<'py>) -> R<Bound<'py, PyDict>> {
        let d = pcall(&self.port, py, |p, w| p.power(w))?;
        Ok(dict_to_py(py, &d))
    }
    /// 操縦席に座っている間に押されているキーの集合
    #[getter]
    fn input<'py>(&self, py: Python<'py>) -> R<Bound<'py, PySet>> {
        let keys = pcall(&self.port, py, |p, w| p.input_keys(w))?;
        PySet::new_bound(py, &keys)
    }
    /// この構築物の操縦席に誰かが座っているか
    #[getter]
    fn seated(&self, py: Python<'_>) -> R<bool> {
        pcall(&self.port, py, |p, w| p.seated(w))
    }
    #[getter]
    fn storage<'py>(&self, py: Python<'py>) -> R<Bound<'py, PyDict>> {
        let d = pcall(&self.port, py, |p, w| p.storage(w))?;
        Ok(dict_to_py(py, &d))
    }

    /// 構築物の回転行列（行が ローカルX,Y,Z 軸のワールド方向）
    fn orientation(&self, py: Python<'_>) -> R<Vec<Vec<f64>>> {
        Ok(self.pose(py)?.rot.iter().map(|r| r.to_vec()).collect())
    }

    /// 機器の一覧（type：種類 例 "thruster"、または種類 ID。name：名前）
    #[pyo3(signature = (r#type=None, name=None))]
    fn devices(&self, py: Python<'_>, r#type: Option<&Bound<'_, PyAny>>, name: Option<&Bound<'_, PyAny>>) -> R<Vec<Py<DeviceHandle>>> {
        // 文字でない type・name（数など）はどの機器とも等しくない
        let want = |o: Option<&Bound<'_, PyAny>>| -> R<Option<Option<String>>> {
            match o {
                Some(v) if v.is_truthy()? => Ok(Some(v.downcast::<PyString>().ok().map(|s| s.to_string()))),
                _ => Ok(None),
            }
        };
        let (t, n) = (want(r#type)?, want(name)?);
        let infos = pcall(&self.port, py, |p, w| p.devices(w))?;
        let mut out = Vec::new();
        for info in infos {
            if let Some(t) = &t {
                if t.as_deref() != Some(info.kind.as_str()) && t.as_deref() != Some(info.def.as_str()) {
                    continue;
                }
            }
            if let Some(n) = &n {
                if n.as_deref() != Some(info.name.as_str()) {
                    continue;
                }
            }
            out.push(Py::new(py, DeviceHandle::from_info(self.port.clone_ref(py), &info))?);
        }
        Ok(out)
    }

    /// 名前で機器を取得（無ければ None）
    fn device(&self, py: Python<'_>, name: &Bound<'_, PyAny>) -> R<PyObject> {
        let r = self.devices(py, None, Some(name))?;
        Ok(match r.into_iter().next() {
            Some(d) => d.into_any(),
            None => py.None(),
        })
    }

    // --- 表示（看板） ---------------------------------------------------
    /// このコンピューターの表面に文字を表示する
    #[pyo3(signature = (text, face=None, width=None, color=None, background=None))]
    fn display(&self, py: Python<'_>, text: &Bound<'_, PyAny>, face: Option<&Bound<'_, PyAny>>, width: Option<&Bound<'_, PyAny>>,
               color: Option<&Bound<'_, PyAny>>, background: Option<&Bound<'_, PyAny>>) -> R<()> {
        let ci = self.ci;
        let dir = pcall(&self.port, py, |p, w| p.device_dir(w, ci))?;
        let pl = display_from_py(dir, text, face, width, color, background)?;
        pcall(&self.port, py, |p, w| p.set_display(w, ci, pl))
    }

    fn clear_display(&self, py: Python<'_>) -> R<()> {
        let ci = self.ci;
        pcall(&self.port, py, |p, w| p.set_display(w, ci, None))
    }

    /// 矢印 vec（ワールド座標の [x,y,z]）を、構築物の重心から伸びる3Dの矢印で見せる（約0.3秒で消える）
    #[pyo3(signature = (vec, color=None, scale=None))]
    fn show_arrow(&self, py: Python<'_>, vec: &Bound<'_, PyAny>, color: Option<&Bound<'_, PyAny>>, scale: Option<&Bound<'_, PyAny>>) -> R<()> {
        let err = || PyValueError::new_err("show_arrow(vec, color, scale): vec は [x,y,z]、color は (r,g,b)");
        let v: Vec<f64> = vlist(vec).map_err(|_| err())?;
        if v.len() != 3 {
            return Err(err());
        }
        let col: Vec<f64> = match color {
            Some(c) => {
                let t = module(py, "builtins")?.getattr("tuple")?.call1((c,)).map_err(|_| err())?;
                let l = vlist(&t).map_err(|_| err())?;
                if l.len() < 3 {
                    return Err(err());
                }
                l[..3].to_vec()
            }
            None => vec![1.0, 0.85, 0.15],
        };
        let k = match scale {
            Some(s) => fl(s).map_err(|_| err())?,
            None => 1.0,
        };
        let ci = self.ci;
        pcall(&self.port, py, |p, w| {
            let t = p.time(w);
            let st = p.comp_state_mut(w, ci)?;
            let arrows = crate::util::val::obj_mut(st, "_arrows");
            let key = format!("{:.3},{:.3},{:.3}", col[0], col[1], col[2]);
            arrows.insert(key, serde_json::json!([num(v[0] * k), num(v[1] * k), num(v[2] * k), num(t)]));
            if arrows.len() > 8 {
                if let Some(first) = arrows.keys().next().cloned() {
                    arrows.shift_remove(&first);
                }
            }
            Ok(())
        })
    }

    /// このコンピューターを停止する（表示は残る）
    fn stop(&self, py: Python<'_>) -> R<()> {
        let ci = self.ci;
        pcall(&self.port, py, |p, w| p.device_set(w, ci, "running", &Val::Bool(false)))
    }

    // --- 惑星・軌道 -----------------------------------------------------
    /// 最寄りの惑星: {"name", "center", "radius", "mu", "surface_gravity"}
    fn planet(&self, py: Python<'_>) -> R<PyObject> {
        let d = pcall(&self.port, py, |p, w| p.planet(w))?;
        Ok(match d {
            Some(d) => dict_to_py(py, &d).into_any().unbind(),
            None => py.None(),
        })
    }
    /// 現在の軌道
    fn orbit(&self, py: Python<'_>) -> R<PyObject> {
        let v = pcall(&self.port, py, |p, w| p.orbit(w))?;
        Ok(val_to_py(py, &v))
    }
    /// 気密空洞の一覧と気圧
    fn cavities(&self, py: Python<'_>) -> R<PyObject> {
        let v = pcall(&self.port, py, |p, w| p.cavities(w))?;
        Ok(val_to_py(py, &Val::Array(v)))
    }

    // --- 無線通信（アンテナが必要） --------------------------------------
    /// この構築物に使えるアンテナ（電力が来ていて ON）があるか
    #[getter]
    fn antenna(&self, py: Python<'_>) -> R<bool> {
        Ok(pcall(&self.port, py, |p, w| p.antenna(w))?.is_some())
    }
    /// アンテナの届く距離 m（なければ 0）
    #[getter]
    fn antenna_range(&self, py: Python<'_>) -> R<f64> {
        Ok(pcall(&self.port, py, |p, w| p.antenna(w))?.map_or(0.0, |a| a.0))
    }
    /// チャンネル channel に data を送る
    fn send(&self, py: Python<'_>, channel: &Bound<'_, PyAny>, data: &Bound<'_, PyAny>) -> R<PyObject> {
        let ch = channel.str()?.to_string();
        let d = py_to_val(data, true).map_err(RadioError::new_err)?;
        let r = pcall(&self.port, py, |p, w| p.radio_send(w, &ch, d))?;
        Ok(val_to_py(py, &r))
    }
    /// 前回呼んだ後にチャンネル channel に届いた情報のリスト（古い順）
    fn receive(&self, py: Python<'_>, channel: &Bound<'_, PyAny>) -> R<PyObject> {
        let ch = channel.str()?.to_string();
        let ci = self.ci;
        let r = pcall(&self.port, py, |p, w| p.radio_receive(w, ci, &ch))?;
        Ok(val_to_py(py, &Val::Array(r)))
    }
    /// チャンネル channel に届いている一番新しい情報（max_age 秒より古いものや、無いときは default）
    #[pyo3(signature = (channel, default=None, max_age=1.0))]
    fn latest(&self, py: Python<'_>, channel: &Bound<'_, PyAny>, default: Option<&Bound<'_, PyAny>>, max_age: f64) -> R<PyObject> {
        let ch = channel.str()?.to_string();
        // 無いときは default をそのまま返す（Python の物のまま）
        const MISSING: &str = "\u{0}alpedia-missing";
        let r = pcall(&self.port, py, |p, w| p.radio_latest(w, &ch, Val::from(MISSING), max_age))?;
        if r.as_str() == Some(MISSING) {
            return Ok(default.map(|d| d.clone().unbind()).unwrap_or_else(|| py.None()));
        }
        Ok(val_to_py(py, &r))
    }

    /// MOD が足した api の口（Addon::api_func）
    fn __getattr__(slf: &Bound<'_, Self>, name: &str) -> R<PyObject> {
        let py = slf.py();
        if name.starts_with('_') {
            return Err(PyAttributeError::new_err(name.to_string()));
        }
        let me = slf.borrow();
        Ok(Py::new(py, ExtApiFunc { port: me.port.clone_ref(py), name: name.to_string() })?.into_any())
    }

    /// メッセージを出す（ゲーム画面・ログ・コンピューターの記録）。print もこれ
    #[pyo3(signature = (*msg))]
    fn log(&self, py: Python<'_>, msg: &Bound<'_, PyTuple>) -> R<()> {
        let parts: Vec<String> = msg.iter().map(|m| m.str().map(|s| s.to_string())).collect::<R<_>>()?;
        let text = parts.join(" ");
        self.logs.bind(py).append(&text)?;
        let ci = self.ci;
        pcall(&self.port, py, |p, w| {
            let t = p.time(w);
            let name = p.devices_name(w, ci)?;
            let st = p.comp_state_mut(w, ci)?;
            push_log(st, format!("[{t:.1}] {text}"));
            log::info!(target: "script", "[{name}] {text}");
            p.message(w, &format!("[{name}] {text}"));
            Ok(())
        })
    }
}

/// コンピューターの記録（state["_log"]。50 行まで）
fn push_log(st: &mut Dict, line: String) {
    if !st.get("_log").map_or(false, |v| v.is_array()) {
        st.insert("_log".into(), Val::Array(vec![]));
    }
    let buf = st.get_mut("_log").and_then(|v| v.as_array_mut()).unwrap();
    buf.push(Val::from(line));
    let n = buf.len();
    if n > 50 {
        buf.drain(0..n - 50);
    }
}

// ---------------------------------------------------------------------------
// ScriptRunner
// ---------------------------------------------------------------------------

/// プログラムの読み込みで使う時計（秒、起動からの経過）
fn script_clock() -> f64 {
    static T0: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    T0.get_or_init(std::time::Instant::now).elapsed().as_secs_f64()
}

/// 読み込んだスクリプト
struct CodeEnt {
    /// (更新時刻 ns, 大きさ)
    stamp: (u128, u64),
    code: Py<PyAny>,
    /// ファイルを確かめた時刻（script_clock）
    checked: f64,
}

/// コンピューター 1 つの Python の環境（state["_env"] の番号で引く。"_env" を消すと最初から）
struct CompEnv {
    code: Py<PyAny>,
    env: Py<PyDict>,
    memory: Py<PyAny>,
    /// state["memory"] に最後に書いた値（外で書き換えられたら読み直す）
    synced: Val,
    used: f64,
}

/// スクリプトのエラー（状態に書く文と行）
struct ScriptFail {
    msg: String,
    line: Option<i64>,
}

/// コンピューターのスクリプトを動かす（tick(api) を一定間隔で呼ぶ）。World の欄
#[derive(Default)]
pub struct ScriptRunner {
    codes: HashMap<String, CodeEnt>,
    envs: HashMap<u64, CompEnv>,
    next_token: u64,
    /// 構築物 → (形の版, ボクセル数, コンピューターの番号)
    comp_cache: HashMap<String, (u64, usize, Vec<usize>)>,
    last_prune: f64,
}

impl ScriptRunner {
    /// 読み込んだスクリプトを捨てる（次に使うときに読み直す）
    pub fn invalidate(&mut self, name: &str) {
        self.codes.remove(name);
    }

    /// コンピューターのスクリプトを最初からにする（state の "_env"・エラーを消す。エディタで保存・実行し直したとき）
    pub fn reset_state(st: &mut Dict) {
        for k in ["_env", "error", "error_line"] {
            st.remove(k);
        }
    }

    /// 構築物 cid のコンピューターのスクリプトを動かす（World::step から 1 ティックに 1 回）
    pub fn tick(world: &mut World, cid: &str, dt: f64) {
        let mut r = std::mem::take(&mut world.runner);
        r.tick_inner(world, cid, dt);
        world.runner = r;
    }

    fn computers(&mut self, world: &World, cid: &str) -> Vec<usize> {
        let Some(c) = world.constructs.get(cid) else { return vec![] };
        let key = (c.version, c.n());
        if let Some((v, n, ids)) = self.comp_cache.get(cid) {
            if (*v, *n) == key {
                return ids.clone();
            }
        }
        let ids: Vec<usize> = (0..c.devs.len()).filter(|&i| c.dev_type(i) == Some("computer")).collect();
        self.comp_cache.insert(cid.to_string(), (key.0, key.1, ids.clone()));
        ids
    }

    fn tick_inner(&mut self, world: &mut World, cid: &str, dt: f64) {
        let now = script_clock();
        if now - self.last_prune > 5.0 {
            // 使われなくなったコンピューターの環境を捨てる
            self.last_prune = now;
            self.envs.retain(|_, e| now - e.used < 10.0);
            let alive: std::collections::HashSet<&String> = world.constructs.keys().collect();
            self.comp_cache.retain(|k, _| alive.contains(k));
        }
        for i0 in self.computers(world, cid) {
            let Some(c) = world.constructs.get_mut(cid) else { return };
            if c.dev_type(i0) != Some("computer") {
                continue;
            }
            let interval = c.dev_def(i0).and_then(|d| d.get("params")).map_or(0.05, |p| p.f("interval", 0.05));
            let status = c.status.clone();
            let Some(d) = c.devs.get_mut(i0).and_then(|d| d.as_mut()) else { continue };
            let st = &mut d.state;
            if !st.b("running", false) {
                continue;
            }
            if status.ratio <= 0.0 || (status.stored <= 0.0 && status.production <= 0.0) {
                st.insert("running".into(), Val::Bool(false));
                st.insert("error".into(), Val::from("電力不足"));
                continue;
            }
            let acc = st.f("_acc", 0.0) + dt;
            st.insert("_acc".into(), num(acc));
            if acc < interval {
                continue;
            }
            st.insert("_acc".into(), num(0.0));
            let sname = st.s("script", "").to_string();
            let res = Python::with_gil(|py| self.run_one(py, world, cid, i0, &sname));
            if let Err((fail, token)) = res {
                self.report_error(world, cid, i0, token, &sname, fail);
            }
        }
    }

    /// 読み込み（外部エディタでの書き換えを見るためのファイルの確かめは、スクリプトごとに 1 秒に 1 回まで）
    fn load(&mut self, py: Python<'_>, world_dir: &Path, name: &str) -> R<Py<PyAny>> {
        let now = script_clock();
        if let Some(ent) = self.codes.get(name) {
            if now - ent.checked < 1.0 {
                return Ok(ent.code.clone_ref(py));
            }
        }
        let path = script_path(world_dir, name).map_err(PyValueError::new_err)?;
        let meta = match std::fs::metadata(&path) {
            Ok(m) if m.is_file() => m,
            _ => return Err(PyFileNotFoundError::new_err(format!("スクリプト {name} が scripts/ にありません"))),
        };
        let mt = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos());
        let stamp = (mt, meta.len());
        if let Some(ent) = self.codes.get_mut(name) {
            if ent.stamp == stamp {
                ent.checked = now;
                return Ok(ent.code.clone_ref(py));
            }
        }
        let bytes = std::fs::read(&path).map_err(|e| PyFileNotFoundError::new_err(format!("{}: {e}", path.display())))?;
        let src = String::from_utf8(bytes).map_err(|e| PyValueError::new_err(format!("'utf-8' codec can't decode: {e}")))?;
        let ps = path.display().to_string();
        check_script(py, &src, &ps)?;
        let code = module(py, "builtins")?.getattr("compile")?.call1((src, &ps, "exec"))?.unbind();
        self.codes.insert(name.to_string(), CodeEnt { stamp, code: code.clone_ref(py), checked: now });
        log::info!(target: "script", "スクリプト読み込み: {name}");
        Ok(code)
    }

    /// 1 つのコンピューターの tick(api) を呼ぶ。エラーは (文と行, 環境の番号)
    fn run_one(&mut self, py: Python<'_>, world: &mut World, cid: &str, i: usize, sname: &str) -> Result<(), (ScriptFail, Option<u64>)> {
        let wdir = world.dir.clone();
        let code = self.load(py, &wdir, sname).map_err(|e| (describe(py, &e, &wdir, sname), None))?;
        let now = script_clock();
        let state = |w: &mut World| -> Option<*mut Dict> {
            w.constructs.get_mut(cid).and_then(|c| c.devs.get_mut(i)).and_then(|d| d.as_mut()).map(|d| &mut d.state as *mut Dict)
        };
        let Some(stp) = state(world) else { return Ok(()) };
        // 安全：stp は world の中の state。下で Python を呼ぶ前に使い終える
        let st = unsafe { &mut *stp };
        let mut token = st.get("_env").and_then(|v| v.as_u64()).filter(|t| {
            self.envs.get(t).map_or(false, |e| e.code.bind(py).is(code.bind(py)))
        });
        let mem_val = st.get("memory").cloned().unwrap_or_else(|| Val::Object(Dict::new()));
        if token.is_none() {
            // 最初から：環境を作ってモジュールの中身を動かす
            let made: R<CompEnv> = (|| {
                let e = PyDict::new_bound(py);
                e.set_item("__builtins__", safe_builtins(py)?)?;
                warm_modules(py)?;
                e.set_item("math", py.import_bound("math")?)?;
                e.set_item("random", py.import_bound("random")?)?;
                let _g = CtxGuard::enter(world);
                guarded(py, || module(py, "builtins")?.getattr("exec")?.call1((code.bind(py), &e)).map(|_| ()))?;
                Ok(CompEnv { code: code.clone_ref(py), env: e.unbind(), memory: val_to_py(py, &mem_val), synced: mem_val.clone(), used: now })
            })();
            let env = made.map_err(|e| (describe(py, &e, &wdir, sname), None))?;
            self.next_token += 1;
            let t = self.next_token;
            self.envs.insert(t, env);
            token = Some(t);
            // exec の後なので state を引き直す
            match state(world) {
                Some(p) => unsafe { (*p).insert("_env".into(), Val::from(t)) },
                None => return Ok(()),
            };
        }
        let token = token.unwrap();
        let (env, memory) = {
            let ce = self.envs.get_mut(&token).unwrap();
            ce.used = now;
            if let Some(p) = state(world) {
                let cur = unsafe { (*p).get("memory").cloned() }.unwrap_or_else(|| Val::Object(Dict::new()));
                if cur != ce.synced {
                    // セーブの読み込みなどで書き換えられた：読み直す
                    ce.memory = val_to_py(py, &cur);
                    ce.synced = cur;
                }
            }
            (ce.env.clone_ref(py), ce.memory.clone_ref(py))
        };
        let port = Py::new(py, PyPort { port: Port { frame: Some(i), ..Port::new(cid) } })
            .map_err(|e| (describe(py, &e, &wdir, sname), Some(token)))?;
        let logs = PyList::empty_bound(py).unbind();
        let api = Py::new(py, ScriptAPI { port, ci: i as i64, memory, logs }).map_err(|e| (describe(py, &e, &wdir, sname), Some(token)))?;
        let called: R<()> = (|| {
            let envb = env.bind(py);
            let b = envb.get_item("__builtins__")?.ok_or_else(|| PyRuntimeError::new_err("__builtins__ がありません"))?;
            b.set_item("print", api.bind(py).getattr("log")?)?;
            let f = envb.get_item("tick")?.filter(|f| !f.is_none()).ok_or_else(|| PyRuntimeError::new_err("tick(api) 関数がありません"))?;
            let _g = CtxGuard::enter(world);
            guarded(py, || f.call1((api.clone_ref(py),)).map(|_| ()))
        })();
        // memory を state に写す（エラーでも、それまでに書いた物は残す）
        let mem = api.bind(py).borrow().memory.clone_ref(py);
        let val = py_to_val(mem.bind(py), false).unwrap_or_else(|_| Val::Object(Dict::new()));
        if let Some(ce) = self.envs.get_mut(&token) {
            ce.memory = mem;
            ce.synced = val.clone();
        }
        if let Some((c2, i2)) = find_comp(world, cid, i, token) {
            if let Some(d) = world.constructs.get_mut(&c2).and_then(|c| c.devs.get_mut(i2)).and_then(|d| d.as_mut()) {
                d.state.insert("memory".into(), val);
            }
        }
        called.map_err(|e| (describe(py, &e, &wdir, sname), Some(token)))
    }

    fn report_error(&mut self, world: &mut World, cid: &str, i: usize, token: Option<u64>, sname: &str, fail: ScriptFail) {
        let (c2, i2) = match token {
            Some(t) => find_comp(world, cid, i, t).unwrap_or((cid.to_string(), i)),
            None => (cid.to_string(), i),
        };
        if let Some(t) = token {
            self.envs.remove(&t);
        }
        let time = world.time;
        let Some(c) = world.constructs.get_mut(&c2) else { return };
        let cname = c.name.clone();
        let Some(d) = c.devs.get_mut(i2).and_then(|d| d.as_mut()) else { return };
        let st = &mut d.state;
        st.insert("running".into(), Val::Bool(false));
        let mut msg = fail.msg;
        match fail.line {
            Some(l) => {
                st.insert("error_line".into(), Val::from(l));
                msg.push_str(&format!("（{l} 行目）"));
            }
            None => {
                st.remove("error_line");
            }
        }
        st.insert("error".into(), Val::from(msg.clone()));
        push_log(st, format!("[{time:.1}] エラー: {msg}"));
        st.remove("_env");
        log::error!(target: "script", "スクリプトエラー [{cname}/{}]: {msg}（{sname}）", d.name);
        world.message(&format!("スクリプトエラー: {msg}"));
    }
}

/// tick の後のコンピューターの場所（分離・結合で番号や構築物が変わることがある。state["_env"] の番号で探す）
fn find_comp(world: &World, cid: &str, i: usize, token: u64) -> Option<(String, usize)> {
    let has = |d: &Option<crate::core::construct::Device>| d.as_ref().map_or(false, |d| d.state.get("_env").and_then(|v| v.as_u64()) == Some(token));
    if let Some(c) = world.constructs.get(cid) {
        if c.devs.get(i).map_or(false, has) {
            return Some((cid.to_string(), i));
        }
        if let Some(k) = c.devs.iter().position(has) {
            return Some((cid.to_string(), k));
        }
    }
    for (id, c) in &world.constructs {
        if let Some(k) = c.devs.iter().position(has) {
            return Some((id.clone(), k));
        }
    }
    None
}

/// Python のエラー → 状態に書く文と行
fn describe(py: Python<'_>, e: &PyErr, world_dir: &Path, sname: &str) -> ScriptFail {
    let ev = e.value_bound(py);
    let tn = type_name(ev.as_any());
    let msg = if tn == "TimeoutError" {
        format!("時間がかかりすぎたので止めました（1回 {SCRIPT_BUDGET} 秒まで。止まらないループになっていませんか）")
    } else {
        format!("{tn}: {}", ev.str().map(|s| s.to_string()).unwrap_or_default())
    };
    let mut line: Option<i64> = None;
    if e.is_instance_of::<pyo3::exceptions::PySyntaxError>(py) {
        line = ev.getattr("lineno").ok().and_then(|l| l.extract().ok());
    }
    if line.is_none() {
        if let Ok(p) = script_path(world_dir, sname) {
            let ps = p.display().to_string();
            if let Some(tb) = e.traceback_bound(py) {
                if let Ok(frames) = module(py, "traceback").and_then(|t| t.getattr("extract_tb")?.call1((tb,))) {
                    if let Ok(it) = frames.iter() {
                        for fr in it.flatten() {
                            let fname = fr.getattr("filename").and_then(|f| f.extract::<String>()).unwrap_or_default();
                            if fname == ps {
                                line = fr.getattr("lineno").ok().and_then(|l| l.extract().ok());
                            }
                        }
                    }
                }
            }
        }
    }
    ScriptFail { msg, line }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_names() {
        let d = Path::new("w");
        assert!(script_path(d, "a.py").is_ok());
        assert!(script_path(d, "../a.py").is_err());
        assert!(script_path(d, ".py").is_err());
        assert!(script_path(d, "a.txt").is_err());
        assert!(script_path(d, "").unwrap_err().contains("ファイル名が不正です"));
    }

    #[test]
    fn display_payload_like_before() {
        let p = display_payload(2, Some("hi"), Face::Default, None, None, None).unwrap().unwrap();
        assert_eq!(p["face"], 2);
        assert_eq!(p["width"], Val::Null);
        assert_eq!(p["background"].as_array().unwrap().len(), 4);
        let p = display_payload(0, Some("x"), Face::Name("-z".into()), Some(100.0), Some(vec![255.0, 0.0, 0.0]), None).unwrap().unwrap();
        assert_eq!(p["face"], 5);
        assert_eq!(p["width"], 50.0);
        assert_eq!(p["color"][0], 1.0);
        assert!(display_payload(0, Some("x"), Face::Name("up".into()), None, None, None).is_err());
        assert!(display_payload(0, Some(""), Face::Default, None, None, None).unwrap().is_none());
        assert_eq!(display_payload(0, Some("x"), Face::Index(-1), None, None, None).unwrap().unwrap()["face"], 5);
    }
}
