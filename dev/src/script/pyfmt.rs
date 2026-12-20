//! Python と同じ書き方で値を文字にする道具（ブロックプログラムを Python に変換するときに使う）。
//! 元は Python の repr()・str()・format(x, "g")・str.format() で作っていたので、同じ文字が出るように写した。
//! Python を呼ばずに使える（ブロックのエディタからも使う）。

use crate::util::Val;

/// Python の repr(float)：いちばん短く元に戻せる桁数。1e16 以上・1e-4 未満は指数の形
pub fn float_repr(x: f64) -> String {
    if x.is_nan() {
        return "nan".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "inf".into() } else { "-inf".into() };
    }
    if x == 0.0 {
        return if x.is_sign_negative() { "-0.0".into() } else { "0.0".into() };
    }
    let (neg, digits, e) = sci_parts(&format!("{:e}", x));
    let body = if (-4..=15).contains(&e) { fixed_from(&digits, e, true) } else { sci_from(&digits, e) };
    if neg { format!("-{body}") } else { body }
}

/// Python の format(x, "g")（有効数字 6 桁。末尾の 0 は消す）
pub fn fmt_g(x: f64) -> String {
    if x.is_nan() {
        return "nan".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "inf".into() } else { "-inf".into() };
    }
    if x == 0.0 {
        return if x.is_sign_negative() { "-0".into() } else { "0".into() };
    }
    let (neg, digits, e) = sci_parts(&format!("{:.5e}", x));
    let digits = digits.trim_end_matches('0').to_string();
    let digits = if digits.is_empty() { "0".to_string() } else { digits };
    let body = if (-4..6).contains(&e) { fixed_from(&digits, e, false) } else { sci_from(&digits, e) };
    if neg { format!("-{body}") } else { body }
}

/// "1.2345e2" → (負か, "12345", 2)
fn sci_parts(s: &str) -> (bool, String, i32) {
    let (neg, s) = match s.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, s),
    };
    let (m, e) = s.split_once('e').unwrap_or((s, "0"));
    let digits: String = m.chars().filter(|c| c.is_ascii_digit()).collect();
    (neg, digits, e.parse().unwrap_or(0))
}

/// 桁の並びと指数から小数の形（always_point：整数でも ".0" を付ける）
fn fixed_from(digits: &str, e: i32, always_point: bool) -> String {
    let n = digits.len() as i32;
    if e >= 0 {
        let ip = (e + 1) as usize;
        let (int_part, frac) = if n as usize <= ip {
            (format!("{digits}{}", "0".repeat(ip - n as usize)), String::new())
        } else {
            (digits[..ip].to_string(), digits[ip..].to_string())
        };
        if frac.is_empty() {
            if always_point { format!("{int_part}.0") } else { int_part }
        } else {
            format!("{int_part}.{frac}")
        }
    } else {
        format!("0.{}{digits}", "0".repeat((-e - 1) as usize))
    }
}

fn sci_from(digits: &str, e: i32) -> String {
    let mut m = digits[..1].to_string();
    if digits.len() > 1 {
        m.push('.');
        m.push_str(&digits[1..]);
    }
    let sign = if e < 0 { '-' } else { '+' };
    format!("{m}e{sign}{:02}", e.abs())
}

/// Python で表示できない（repr で \x.. にする）文字か。全部は覚えていないので、よく出る物だけ
fn non_printable(c: char) -> bool {
    let u = c as u32;
    u < 0x20
        || (0x7f..=0xa0).contains(&u)
        || u == 0xad
        || u == 0x1680
        || (0x2000..=0x200f).contains(&u)
        || (0x2028..=0x202f).contains(&u)
        || (0x205f..=0x2064).contains(&u)
        || (0x2066..=0x206f).contains(&u)
        || u == 0x3000
        || u == 0xfeff
        || (0xfff9..=0xfffb).contains(&u)
        || (0xe000..=0xf8ff).contains(&u)
        || u >= 0xf0000
}

/// Python の repr(str)
pub fn repr_str(s: &str) -> String {
    let q = if s.contains('\'') && !s.contains('"') { '"' } else { '\'' };
    let mut out = String::with_capacity(s.len() + 2);
    out.push(q);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == q => {
                out.push('\\');
                out.push(c);
            }
            c if non_printable(c) => {
                let u = c as u32;
                if u <= 0xff {
                    out.push_str(&format!("\\x{u:02x}"));
                } else if u <= 0xffff {
                    out.push_str(&format!("\\u{u:04x}"));
                } else {
                    out.push_str(&format!("\\U{u:08x}"));
                }
            }
            c => out.push(c),
        }
    }
    out.push(q);
    out
}

/// 数の値の Python の書き方（整数は整数、小数は repr(float)）
pub fn num_str(n: &serde_json::Number) -> String {
    if let Some(i) = n.as_i64() {
        i.to_string()
    } else if let Some(u) = n.as_u64() {
        u.to_string()
    } else {
        float_repr(n.as_f64().unwrap_or(0.0))
    }
}

/// Python の str(値)
pub fn py_str(v: &Val) -> String {
    match v {
        Val::String(s) => s.clone(),
        _ => py_repr(v),
    }
}

/// Python の repr(値)
pub fn py_repr(v: &Val) -> String {
    match v {
        Val::Null => "None".into(),
        Val::Bool(b) => if *b { "True".into() } else { "False".into() },
        Val::Number(n) => num_str(n),
        Val::String(s) => repr_str(s),
        Val::Array(a) => format!("[{}]", a.iter().map(py_repr).collect::<Vec<_>>().join(", ")),
        Val::Object(o) => format!("{{{}}}", o.iter().map(|(k, v)| format!("{}: {}", repr_str(k), py_repr(v))).collect::<Vec<_>>().join(", ")),
    }
}

/// Python の float(値)（数にできなければ None）
pub fn py_float(v: &Val) -> Option<f64> {
    match v {
        Val::Number(n) => n.as_f64(),
        Val::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        Val::String(s) => {
            let t = s.trim().replace('_', "");
            let l = t.to_ascii_lowercase();
            match l.trim_start_matches(['+', '-']) {
                "inf" | "infinity" | "nan" => l.parse().ok(),
                _ => t.parse().ok(),
            }
        }
        _ => None,
    }
}

/// 数として比べる Python の ==（True == 1、1 == 1.0）
pub fn py_eq(a: &Val, b: &Val) -> bool {
    match (a, b) {
        (Val::Number(_) | Val::Bool(_), Val::Number(_) | Val::Bool(_)) => {
            if let (Val::Bool(x), Val::Bool(y)) = (a, b) {
                return x == y;
            }
            match (py_float(a), py_float(b)) {
                (Some(x), Some(y)) => x == y,
                _ => false,
            }
        }
        (Val::Array(x), Val::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| py_eq(p, q)),
        (Val::Object(x), Val::Object(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).map_or(false, |w| py_eq(v, w))),
        _ => a == b,
    }
}

/// Python の str.format(**kw) の簡単な物：{名前} を置き換える（{{ と }} は { と }）。書式の指定（:）は使えない
pub fn format_kw(template: &str, get: &dyn Fn(&str) -> Option<String>) -> Result<String, String> {
    let mut out = String::with_capacity(template.len());
    let mut it = template.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '{' => {
                if it.peek() == Some(&'{') {
                    it.next();
                    out.push('{');
                    continue;
                }
                let mut name = String::new();
                loop {
                    match it.next() {
                        Some('}') => break,
                        Some(ch) => name.push(ch),
                        None => return Err("Single '{' encountered in format string".into()),
                    }
                }
                if name.contains(':') || name.contains('!') {
                    return Err(format!("書式の指定は使えません: {{{name}}}"));
                }
                match get(&name) {
                    Some(v) => out.push_str(&v),
                    None => return Err(format!("KeyError: {}", repr_str(&name))),
                }
            }
            '}' => {
                if it.peek() == Some(&'}') {
                    it.next();
                    out.push('}');
                } else {
                    return Err("Single '}' encountered in format string".into());
                }
            }
            c => out.push(c),
        }
    }
    Ok(out)
}

/// json.dumps(sort_keys=True) と同じ並びの文字（比べるため）
pub fn sorted_json(v: &Val) -> String {
    fn sort(v: &Val) -> Val {
        match v {
            Val::Object(o) => {
                let mut keys: Vec<&String> = o.keys().collect();
                keys.sort();
                let mut m = serde_json::Map::new();
                for k in keys {
                    m.insert(k.clone(), sort(&o[k]));
                }
                Val::Object(m)
            }
            Val::Array(a) => Val::Array(a.iter().map(sort).collect()),
            x => x.clone(),
        }
    }
    serde_json::to_string(&sort(v)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn floats_like_python() {
        assert_eq!(float_repr(1.0), "1.0");
        assert_eq!(float_repr(0.85), "0.85");
        assert_eq!(float_repr(1e16), "1e+16");
        assert_eq!(float_repr(1.5e16), "1.5e+16");
        assert_eq!(float_repr(123456789012345.0), "123456789012345.0");
        assert_eq!(float_repr(0.0001), "0.0001");
        assert_eq!(float_repr(0.00001), "1e-05");
        assert_eq!(float_repr(-2.5), "-2.5");
        assert_eq!(fmt_g(0.5), "0.5");
        assert_eq!(fmt_g(1.25), "1.25");
        assert_eq!(fmt_g(3.14159265), "3.14159");
        assert_eq!(fmt_g(1234567.0), "1.23457e+06");
        assert_eq!(fmt_g(0.0001), "0.0001");
        assert_eq!(fmt_g(0.00001234), "1.234e-05");
        assert_eq!(fmt_g(100000.4), "100000");
    }

    #[test]
    fn strings_like_python() {
        assert_eq!(repr_str("abc"), "'abc'");
        assert_eq!(repr_str("it's"), "\"it's\"");
        assert_eq!(repr_str("a'b\"c"), "'a\\'b\"c'");
        assert_eq!(repr_str("目標\n"), "'目標\\n'");
        assert_eq!(repr_str("\\"), "'\\\\'");
        assert_eq!(py_str(&json!(null)), "None");
        assert_eq!(py_str(&json!(2)), "2");
        assert_eq!(py_str(&json!(2.0)), "2.0");
        assert_eq!(py_repr(&json!(["a", 1, true])), "['a', 1, True]");
        assert!(py_eq(&json!(1), &json!(1.0)));
        assert!(py_eq(&json!(true), &json!(1)));
        assert!(!py_eq(&json!("1"), &json!(1)));
        assert_eq!(format_kw("a {x} {{b}}", &|k| (k == "x").then(|| "1".to_string())).unwrap(), "a 1 {b}");
        assert!(format_kw("{y}", &|_| None).is_err());
    }
}
