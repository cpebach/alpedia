//! 機器の状態の決まった形（スキーマ）。担当：機器。
//!
//! 機器（ブロック）ごとの状態 `Device::state` に入れてよい項目は、機器の種類ごとにここで決める。
//! - 保存する項目（saved）と、計算中だけ使う項目（saved でない：保存しない）を分ける
//! - 読み込み・設置のときに normalize で、足りない項目を既定値で埋め、型をそろえ、知らない項目を捨てる
//! - "_" で始まる項目は、実行中だけの内部用（スクリプトの実行環境など）。保存も検査もしない

use crate::util::val::{as_f64, num, truthy};
use crate::util::{Dict, Val};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Float,
    Int,
    Bool,
    Str,
    Dict,
    List,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Float => "float",
            Kind::Int => "int",
            Kind::Bool => "bool",
            Kind::Str => "str",
            Kind::Dict => "dict",
            Kind::List => "list",
        }
    }
}

/// 既定値の決め方
#[derive(Clone, Copy, Debug)]
pub enum Def {
    None,
    F(f64),
    B(bool),
    I(i64),
    EmptyDict,
    /// params[key]、無ければ値
    PF(&'static str, f64),
    PS(&'static str, &'static str),
    /// params["contents"] の複製（無ければ {}）
    PDictCopy(&'static str),
    /// st[key]、無ければ 0.0
    StF(&'static str),
    /// アクチュエーターの既定の動き（params["motion"] が piston ならピストン）
    Preset,
}

/// 項目 1 つ
#[derive(Clone, Copy, Debug)]
pub struct F {
    pub name: &'static str,
    pub kind: Kind,
    pub def: Def,
    pub saved: bool,
    pub optional: bool,
}

const fn f(name: &'static str, kind: Kind, def: Def) -> F {
    F { name, kind, def, saved: true, optional: false }
}
const fn opt(name: &'static str, kind: Kind) -> F {
    F { name, kind, def: Def::None, saved: true, optional: true }
}
const fn tmp(name: &'static str, kind: Kind) -> F {
    F { name, kind, def: Def::None, saved: false, optional: true }
}

use Kind::*;

/// どの機器にもある項目
pub const COMMON: &[F] = &[opt("error", Str), opt("error_line", Int), opt("display", Dict), tmp("active", Bool)];

/// 種類ごとの項目（知らない種類は None）
pub fn schema(dtype: &str) -> Option<Vec<F>> {
    Some(match dtype {
        // 推進機：lit＝燃えている。ignite＝点火の頼み。firing / throttle＝いまの出力 0〜1。manual＝操縦席のホットバーで噴射を ON にした（A-27）
        "thruster" => vec![f("lit", Bool, Def::B(false)), tmp("ignite", Bool), tmp("firing", Float), tmp("throttle", Float), opt("manual", Bool),
                           // limit＝出力の上限 0.01〜1（無ければ 1）
                           opt("limit", Float)],
        "tank" => vec![f("contents", Dict, Def::PDictCopy("contents"))],
        "pipe" => vec![],
        // バルブ：open＝開き具合 0〜1。set＝E で開け直すときの開き具合
        "valve" => vec![f("open", Float, Def::PF("open", 1.0)), opt("set", Float)],
        "battery" => vec![f("charge", Float, Def::PF("charge", 0.0))],
        "generator" => vec![f("enabled", Bool, Def::B(true))],
        "crank" => vec![opt("pending", Float)],
        "computer" => vec![f("script", Str, Def::PS("script", "")), f("running", Bool, Def::B(false)),
                        f("memory", Dict, Def::EmptyDict), opt("blocks", Str)],
        "actuator" => vec![tmp("attached", Bool), f("ext", Float, Def::F(0.0)), f("ext_target", Float, Def::StF("ext")),
                        f("ext_speed", Float, Def::PF("speed", 0.5)), f("angle", Float, Def::F(0.0)),
                        f("angle_target", Float, Def::StF("angle")), f("rot_speed", Float, Def::PF("rot_speed", 90.0)),
                        f("preset", Dict, Def::Preset), f("hinge", Int, Def::I(-1)),
                        // torque＝回転・ヒンジのトルクの上限（N·m。無いか負なら上限なし、0 は自由に回る。A-52）
                        opt("torque", Float)],
        "processor" => vec![f("progress", Float, Def::F(0.0)), f("enabled", Bool, Def::B(true)), opt("next", Int),
                         // recipe＝P で選んだレシピの番号（無ければ自動）
                         opt("recipe", Int), f("store", Dict, Def::EmptyDict), tmp("working", Bool)],
        // 操縦席：hotbar＝座っている間のホットバー（9 個の欄。A-27）
        "seat" => vec![opt("hotbar", List)],
        "anchor" => vec![],
        "rail" => vec![],
        // 扉：open＝開いているか（0 か 1。スクリプトの d.open）。開くと形・当たり判定・気密から外れる（A-14）
        "door" => vec![f("open", Float, Def::F(0.0))],
        "wheel" => vec![opt("off", Bool)],
        "light" => vec![f("enabled", Bool, Def::B(true)), opt("color", List), opt("blink", Float), opt("group", Str)],
        "air_vent" => vec![f("mode", Str, Def::PS("mode", "fill")), f("enabled", Bool, Def::B(true)), tmp("cavity", Bool)],
        "antenna" => vec![f("enabled", Bool, Def::B(true))],
        "custom" => vec![f("enabled", Bool, Def::B(true)), f("data", Dict, Def::EmptyDict)],
        _ => return None,
    })
}

/// その種類の項目（COMMON の後に種類ごとの項目。同じ名前は種類ごとのほうが勝つ）
pub fn fields(dtype: &str) -> Vec<F> {
    let mut out: Vec<F> = COMMON.to_vec();
    for x in schema(dtype).unwrap_or_default() {
        if let Some(k) = out.iter().position(|y| y.name == x.name) {
            out[k] = x;
        } else {
            out.push(x);
        }
    }
    out
}

/// アクチュエーターの既定の動き（P メニュー）
pub fn preset_for(params: &Val) -> Val {
    let piston = params.get("motion").and_then(|m| m.as_str()) == Some("piston");
    if piston {
        serde_json::json!({"action": "extend", "amount": 1.0, "speed": 0.5})
    } else {
        serde_json::json!({"action": "rotate", "amount": 90.0, "speed": 90.0})
    }
}

fn make_default(f: &F, params: &Val, st: &Dict) -> Val {
    match f.def {
        Def::None => Val::Null,
        Def::F(x) => num(x),
        Def::B(x) => Val::Bool(x),
        Def::I(x) => Val::from(x),
        Def::EmptyDict => Val::Object(Dict::new()),
        Def::PF(k, x) => params.get(k).cloned().unwrap_or_else(|| num(x)),
        Def::PS(k, x) => params.get(k).cloned().unwrap_or_else(|| Val::from(x)),
        Def::PDictCopy(k) => Val::Object(params.get(k).and_then(|v| v.as_object()).cloned().unwrap_or_default()),
        Def::StF(k) => st.get(k).cloned().unwrap_or_else(|| num(0.0)),
        Def::Preset => preset_for(params),
    }
}

/// Python の repr（警告の文に使う）
pub fn py_repr(v: &Val) -> String {
    match v {
        Val::Null => "None".into(),
        Val::Bool(b) => if *b { "True".into() } else { "False".into() },
        Val::Number(n) => {
            if n.is_f64() {
                py_float(n.as_f64().unwrap_or(0.0))
            } else {
                n.to_string()
            }
        }
        Val::String(s) => format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'")),
        Val::Array(a) => format!("[{}]", a.iter().map(py_repr).collect::<Vec<_>>().join(", ")),
        Val::Object(o) => format!("{{{}}}", o.iter().map(|(k, x)| format!("'{k}': {}", py_repr(x))).collect::<Vec<_>>().join(", ")),
    }
}

/// Python の str(値)
pub fn py_str(v: &Val) -> String {
    match v {
        Val::String(s) => s.clone(),
        o => py_repr(o),
    }
}

/// Python の repr(float)
pub fn py_float(x: f64) -> String {
    if x.is_nan() {
        return "nan".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "inf".into() } else { "-inf".into() };
    }
    let s = format!("{x:?}");
    if let Some(p) = s.find('e') {
        let (m, e) = s.split_at(p);
        let e = &e[1..];
        let (sign, digits) = if let Some(d) = e.strip_prefix('-') { ("-", d) } else { ("+", e) };
        let m = m.strip_suffix(".0").unwrap_or(m);
        return format!("{m}e{sign}{digits:0>2}");
    }
    // Python は 1e16 以上を指数で書く
    if x.abs() >= 1e16 {
        let s = format!("{x:e}");
        if let Some(p) = s.find('e') {
            let (m, e) = s.split_at(p);
            let e = &e[1..];
            let (sign, digits) = if let Some(d) = e.strip_prefix('-') { ("-", d) } else { ("+", e) };
            return format!("{m}e{sign}{digits:0>2}");
        }
    }
    s
}

/// 値をその型にそろえる（Python の float() / int() / bool() / str() / list() と同じ）。dict でない物を dict にはしない。
/// そろえられなければ None
pub fn coerce(kind: Kind, v: &Val) -> Option<Val> {
    if v.is_null() {
        return Some(Val::Null);
    }
    match kind {
        Kind::Float => match v {
            Val::Number(_) | Val::Bool(_) => as_f64(v).map(num),
            Val::String(s) => {
                let t = s.trim().replace('_', "");
                let lt = t.to_ascii_lowercase();
                let x = match lt.as_str() {
                    "inf" | "+inf" | "infinity" | "+infinity" => Some(f64::INFINITY),
                    "-inf" | "-infinity" => Some(f64::NEG_INFINITY),
                    "nan" | "+nan" | "-nan" => Some(f64::NAN),
                    _ => t.parse::<f64>().ok(),
                }?;
                Some(num(x))
            }
            _ => None,
        },
        Kind::Int => match v {
            Val::Bool(b) => Some(Val::from(*b as i64)),
            Val::Number(n) => {
                if let Some(i) = n.as_i64() {
                    Some(Val::from(i))
                } else if let Some(u) = n.as_u64() {
                    Some(Val::from(u))
                } else {
                    let x = n.as_f64()?;
                    if !x.is_finite() {
                        return None;
                    }
                    Some(Val::from(x.trunc() as i64))
                }
            }
            Val::String(s) => s.trim().replace('_', "").parse::<i64>().ok().map(Val::from),
            _ => None,
        },
        Kind::Bool => Some(Val::Bool(truthy(v))),
        Kind::Str => Some(Val::String(py_str(v))),
        Kind::Dict => v.is_object().then(|| v.clone()),
        Kind::List => match v {
            Val::Array(_) => Some(v.clone()),
            Val::String(s) => Some(Val::Array(s.chars().map(|c| Val::String(c.to_string())).collect())),
            Val::Object(o) => Some(Val::Array(o.keys().map(|k| Val::String(k.clone())).collect())),
            _ => None,
        },
    }
}

/// Python の == と同じ比べ方（数どうしは値で。True == 1）
pub fn py_eq(a: &Val, b: &Val) -> bool {
    let numlike = |v: &Val| matches!(v, Val::Number(_) | Val::Bool(_));
    if numlike(a) && numlike(b) {
        return as_f64(a) == as_f64(b);
    }
    match (a, b) {
        (Val::Array(x), Val::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| py_eq(p, q)),
        (Val::Object(x), Val::Object(y)) => x.len() == y.len() && x.iter().all(|(k, p)| y.get(k).map_or(false, |q| py_eq(p, q))),
        _ => a == b,
    }
}

/// 状態をこの種類の決まった形にした新しい辞書を返す（元の辞書は変えない）
pub fn normalize(dtype: &str, params: &Val, state: &Dict, where_: &str) -> Dict {
    let fs = fields(dtype);
    let mut out = Dict::new();
    for (k, v) in state {
        if k.starts_with('_') {
            out.insert(k.clone(), v.clone());
            continue;
        }
        match fs.iter().find(|f| f.name == k) {
            None => log::warn!(target: "devstate", "機器 {dtype}{where_} の状態の知らない項目 '{k}' を捨てました"),
            Some(f) => match coerce(f.kind, v) {
                Some(x) => {
                    out.insert(k.clone(), x);
                }
                None => log::warn!(target: "devstate",
                    "機器 {dtype}{where_} の状態 '{k}' の値 {} が {} でないので既定値にしました", py_repr(v), f.kind.name()),
            },
        }
    }
    fill(dtype, params, &mut out);
    out
}

/// 状態（Val。辞書でなければ空）から normalize
pub fn normalize_val(dtype: &str, params: &Val, state: &Val, where_: &str) -> Dict {
    let empty = Dict::new();
    normalize(dtype, params, state.as_object().unwrap_or(&empty), where_)
}

/// 足りない項目を既定値で埋める（その辞書をそのまま書き換える。動いている機器用）
pub fn fill(dtype: &str, params: &Val, st: &mut Dict) {
    for f in fields(dtype) {
        if !f.optional && !st.contains_key(f.name) {
            let d = make_default(&f, params, st);
            let v = coerce(f.kind, &d).unwrap_or(Val::Null);
            st.insert(f.name.to_string(), v);
        }
    }
}

/// 保存する分だけ（計算中だけの項目と "_" で始まる項目を除く）
pub fn to_saved(dtype: &str, state: &Dict) -> Dict {
    let fs = fields(dtype);
    let mut out = Dict::new();
    for (k, v) in state {
        if k.starts_with('_') {
            continue;
        }
        if fs.iter().find(|f| f.name == k).map_or(true, |f| f.saved) {
            out.insert(k.clone(), v.clone());
        }
    }
    out
}

/// 決まった形になっているか（テスト用）：問題のリスト
pub fn check(dtype: &str, state: &Dict) -> Vec<String> {
    let fs = fields(dtype);
    let mut bad = Vec::new();
    for (k, v) in state {
        if k.starts_with('_') {
            continue;
        }
        let Some(f) = fs.iter().find(|f| f.name == k) else {
            bad.push(format!("知らない項目 {k}"));
            continue;
        };
        if v.is_null() {
            continue;
        }
        match coerce(f.kind, v) {
            Some(x) if py_eq(&x, v) => {}
            _ => bad.push(format!("{k} の型が {} でない: {}", f.kind.name(), py_repr(v))),
        }
    }
    for f in &fs {
        if !f.optional && !state.contains_key(f.name) {
            bad.push(format!("{} がない", f.name));
        }
    }
    bad
}

/// その種類の項目：(名前, 型, 保存するか, 無くてよいか)
pub fn fields_info(dtype: &str) -> Vec<(&'static str, &'static str, bool, bool)> {
    fields(dtype).into_iter().map(|f| (f.name, f.kind.name(), f.saved, f.optional)).collect()
}

/// 1 つの項目を検査して型をそろえる（スクリプトの d.名前 = 値。知らない項目・型が違えば Err）
pub fn coerce_field(dtype: &str, key: &str, v: &Val) -> Result<Val, String> {
    let fs = fields(dtype);
    let Some(f) = fs.iter().find(|f| f.name == key) else {
        return Err(format!("機器 {dtype} に項目 '{key}' はありません"));
    };
    coerce(f.kind, v).ok_or_else(|| format!("'{key}' は {} にしてください（{}）", f.kind.name(), py_repr(v)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn devstate_normalize() {
        let st = json!({"ext": 1, "bogus": 3, "_env": {}});
        let st = normalize_val("actuator", &json!({"speed": 0.3}), &st, "");
        assert!(!st.contains_key("bogus"));
        assert!(st.contains_key("_env"));
        assert_eq!(st["ext_target"].as_f64(), Some(1.0));
        assert_eq!(st["ext_speed"].as_f64(), Some(0.3));
        assert!(st["ext"].is_f64(), "float にそろえる");
        assert_eq!(st["preset"]["action"], "rotate");
        assert_eq!(check("actuator", &st), Vec::<String>::new());
        let mut st2 = st.clone();
        st2.insert("attached".into(), json!(true));
        assert!(!to_saved("actuator", &st2).contains_key("attached"));
        assert!(!to_saved("actuator", &st2).contains_key("_env"));
    }

    #[test]
    fn coerce_like_python() {
        assert_eq!(coerce(Kind::Float, &json!("2.5")), Some(json!(2.5)));
        assert_eq!(coerce(Kind::Float, &json!("x")), None);
        assert_eq!(coerce(Kind::Int, &json!(1.9)), Some(json!(1)));
        assert_eq!(coerce(Kind::Int, &json!("3.5")), None);
        assert_eq!(coerce(Kind::Bool, &json!([])), Some(json!(false)));
        assert_eq!(coerce(Kind::Str, &json!(5)), Some(json!("5")));
        assert_eq!(coerce(Kind::Str, &json!(1.0)), Some(json!("1.0")));
        assert_eq!(coerce(Kind::Dict, &json!([1])), None);
        let st = json!({"open": "abc", "set": 0.5});
        let st = normalize_val("valve", &json!({"open": 0.7}), &st, "");
        assert_eq!(st["open"].as_f64(), Some(0.7), "読めない値は既定値");
        // check：数は値で比べる（1 と 1.0 は同じ）
        let mut s = Dict::new();
        s.insert("open".into(), json!(1));
        assert!(check("valve", &s).is_empty());
        s.insert("open".into(), json!("1"));
        assert_eq!(check("valve", &s).len(), 1);
    }

    #[test]
    fn tank_contents_is_a_copy() {
        let st = normalize("tank", &json!({"contents": {"fuel": 5}}), &Dict::new(), "");
        assert_eq!(st["contents"]["fuel"], 5);
        let st = normalize("piston", &json!({"motion": "piston"}), &Dict::new(), "");
        assert!(st.is_empty() || st.keys().all(|k| COMMON.iter().any(|c| c.name == k)));
        let st = normalize("actuator", &json!({"motion": "piston"}), &Dict::new(), "");
        assert_eq!(st["preset"]["action"], "extend");
    }
}
