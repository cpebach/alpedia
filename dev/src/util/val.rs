//! 動的な値。機器の状態・ワールドの設定・MOD の保存データ・通信のメッセージなど、形が決まりきらない値は
//! JSON と同じ形（`serde_json::Value`。辞書は入れた順を保つ）で持つ。読み書きを短く書くための道具をここに置く。

pub use serde_json::Value as Val;
pub use serde_json::Map as JMap;
pub use serde_json::json;

/// 辞書（入れた順を保つ）
/// 決まった言葉（種類の名前など）。読み込むときは [`name`]・[`names`] で同じ言葉を 1 つだけ持つ
pub type Name = &'static str;

/// 言葉 s を、ずっと残る 1 つの言葉にする（同じ言葉は 1 回だけ覚える）
fn intern(s: String) -> Name {
    use std::collections::HashSet;
    use std::sync::Mutex;
    static ALL: Mutex<Option<HashSet<Name>>> = Mutex::new(None);
    let mut g = ALL.lock().unwrap_or_else(|e| e.into_inner());
    let set = g.get_or_insert_with(HashSet::new);
    if let Some(x) = set.get(s.as_str()) {
        return x;
    }
    let x: Name = Box::leak(s.into_boxed_str());
    set.insert(x);
    x
}
pub fn name<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Name, D::Error> {
    <String as serde::Deserialize>::deserialize(d).map(intern)
}
pub fn names<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Name>, D::Error> {
    <Vec<String> as serde::Deserialize>::deserialize(d).map(|v| v.into_iter().map(intern).collect())
}

pub type Dict = serde_json::Map<String, Val>;

/// 値を読み書きする道具。無い・型が違うときは既定値を返す（Python の `d.get(k, 既定値)` に当たる）
pub trait ValExt {
    fn f(&self, k: &str, d: f64) -> f64;
    fn i(&self, k: &str, d: i64) -> i64;
    fn b(&self, k: &str, d: bool) -> bool;
    fn s<'a>(&'a self, k: &str, d: &'a str) -> &'a str;
    fn v3(&self, k: &str) -> Option<[f64; 3]>;
    fn get_v(&self, k: &str) -> Option<&Val>;
    fn list(&self, k: &str) -> &[Val];
    fn has(&self, k: &str) -> bool {
        self.get_v(k).map_or(false, |v| !v.is_null())
    }
}

static EMPTY: Vec<Val> = Vec::new();

/// 値を数として読む（bool は 0/1、文字は読めれば）
pub fn as_f64(v: &Val) -> Option<f64> {
    match v {
        Val::Number(n) => n.as_f64(),
        Val::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        Val::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}
pub fn as_i64(v: &Val) -> Option<i64> {
    match v {
        Val::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|x| x as i64)),
        Val::Bool(b) => Some(*b as i64),
        Val::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}
/// Python の真偽と同じ（0・空・None は偽）
pub fn truthy(v: &Val) -> bool {
    match v {
        Val::Null => false,
        Val::Bool(b) => *b,
        Val::Number(n) => n.as_f64().map_or(false, |x| x != 0.0),
        Val::String(s) => !s.is_empty(),
        Val::Array(a) => !a.is_empty(),
        Val::Object(o) => !o.is_empty(),
    }
}
pub fn as_v3(v: &Val) -> Option<[f64; 3]> {
    let a = v.as_array()?;
    if a.len() < 3 {
        return None;
    }
    Some([as_f64(&a[0])?, as_f64(&a[1])?, as_f64(&a[2])?])
}
pub fn as_i3(v: &Val) -> Option<[i64; 3]> {
    let a = v.as_array()?;
    if a.len() < 3 {
        return None;
    }
    Some([as_i64(&a[0])?, as_i64(&a[1])?, as_i64(&a[2])?])
}
pub fn v3_val(p: [f64; 3]) -> Val {
    Val::Array(p.iter().map(|x| num(*x)).collect())
}
pub fn i3_val(p: [i64; 3]) -> Val {
    Val::Array(p.iter().map(|x| Val::from(*x)).collect())
}
/// f64 を値に（NaN・無限は null）
pub fn num(x: f64) -> Val {
    serde_json::Number::from_f64(x).map(Val::Number).unwrap_or(Val::Null)
}

impl ValExt for Val {
    fn f(&self, k: &str, d: f64) -> f64 {
        self.get(k).and_then(as_f64).unwrap_or(d)
    }
    fn i(&self, k: &str, d: i64) -> i64 {
        self.get(k).and_then(as_i64).unwrap_or(d)
    }
    fn b(&self, k: &str, d: bool) -> bool {
        match self.get(k) {
            Some(Val::Null) | None => d,
            Some(v) => truthy(v),
        }
    }
    fn s<'a>(&'a self, k: &str, d: &'a str) -> &'a str {
        self.get(k).and_then(|v| v.as_str()).unwrap_or(d)
    }
    fn v3(&self, k: &str) -> Option<[f64; 3]> {
        self.get(k).and_then(as_v3)
    }
    fn get_v(&self, k: &str) -> Option<&Val> {
        self.get(k)
    }
    fn list(&self, k: &str) -> &[Val] {
        self.get(k).and_then(|v| v.as_array()).map(|a| a.as_slice()).unwrap_or(&EMPTY)
    }
}

impl ValExt for Dict {
    fn f(&self, k: &str, d: f64) -> f64 {
        self.get(k).and_then(as_f64).unwrap_or(d)
    }
    fn i(&self, k: &str, d: i64) -> i64 {
        self.get(k).and_then(as_i64).unwrap_or(d)
    }
    fn b(&self, k: &str, d: bool) -> bool {
        match self.get(k) {
            Some(Val::Null) | None => d,
            Some(v) => truthy(v),
        }
    }
    fn s<'a>(&'a self, k: &str, d: &'a str) -> &'a str {
        self.get(k).and_then(|v| v.as_str()).unwrap_or(d)
    }
    fn v3(&self, k: &str) -> Option<[f64; 3]> {
        self.get(k).and_then(as_v3)
    }
    fn get_v(&self, k: &str) -> Option<&Val> {
        self.get(k)
    }
    fn list(&self, k: &str) -> &[Val] {
        self.get(k).and_then(|v| v.as_array()).map(|a| a.as_slice()).unwrap_or(&EMPTY)
    }
}

/// 辞書の中の辞書を取る（無ければ作る）。Python の `d.setdefault(k, {})`
pub fn obj_mut<'a>(d: &'a mut Dict, k: &str) -> &'a mut Dict {
    if !d.get(k).map_or(false, |v| v.is_object()) {
        d.insert(k.to_string(), Val::Object(Dict::new()));
    }
    d.get_mut(k).unwrap().as_object_mut().unwrap()
}

/// 辞書 base に over を深く重ねる（辞書どうしは中まで、ほかは over の値で置き換え）
pub fn merge(base: &Val, over: &Val) -> Val {
    match (base, over) {
        (Val::Object(b), Val::Object(o)) => {
            let mut r = b.clone();
            for (k, v) in o {
                let nv = match r.get(k) {
                    Some(bv) => merge(bv, v),
                    None => v.clone(),
                };
                r.insert(k.clone(), nv);
            }
            Val::Object(r)
        }
        (_, o) => o.clone(),
    }
}

/// JSON ファイルを読む（無い・壊れているときは Err）
pub fn read_json(path: &std::path::Path) -> Result<Val, String> {
    let s = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let s = s.strip_prefix('\u{feff}').unwrap_or(&s);
    serde_json::from_str(s).map_err(|e| format!("{}: {e}", path.display()))
}

/// JSON ファイルを書く（字下げ 2・日本語はそのまま）。いったん別名に書いてから置き換える（途中で落ちても壊さない）
pub fn write_json(path: &std::path::Path, v: &Val) -> Result<(), String> {
    write_json_opt(path, v, true)
}
pub fn write_json_opt(path: &std::path::Path, v: &Val, pretty: bool) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let s = if pretty { serde_json::to_string_pretty(v) } else { serde_json::to_string(v) }.map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, s.as_bytes()).map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn get_and_merge() {
        let a = json!({"a": 1, "b": {"c": 2, "d": [1, 2, 3]}});
        assert_eq!(a.f("a", 0.0), 1.0);
        assert_eq!(a.i("zz", 7), 7);
        let m = merge(&a, &json!({"b": {"c": 5}}));
        assert_eq!(m["b"]["c"], 5);
        assert_eq!(m["b"]["d"][2], 3);
        assert!(truthy(&json!([1])));
        assert!(!truthy(&json!("")));
    }
}
