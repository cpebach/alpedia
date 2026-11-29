//! ワールド：操縦席のホットバー（A-27）
//!
//! 座っている間、画面の下のホットバーは操縦席の物になる（操縦席の state["hotbar"]：9 個の欄）。
//! 欄には、その構築物の機能ブロック（1 つ）か、まとめ（同じ向きの推進機すべて・次の段の切り離し）を入れる。
//! 数字キーで欄の機能ブロックを手で動かす（推進機は噴射の ON/OFF、アクチュエーターは設定の動作、ほかは E と同じ）。
//!
//! キーだけで推進機・アクチュエーター・切り離しが動く仕組みは無い。座って押したキーを使う物
//! （コンピューターのプログラム・車輪の W/S・ホットバー・MOD の seat_keys）が無ければ「このキーには動作が設定されていません」。

use super::*;
use crate::game::construct::{con, Construct};
use std::collections::HashMap;
use std::sync::Mutex;

/// 欄の数（数字キー 1〜9）
pub const SLOTS: usize = 9;
/// 動かす物ではない機能ブロック（ホットバーに出さない）
const SKIP: [&str; 7] = ["seat", "tank", "pipe", "battery", "anchor", "rail", "wheel"];
/// 座っている間に意味のあるキー（押して何も起きなければ知らせる）
pub const CONTROL_KEYS: [&str; 21] = ["w", "a", "s", "d", "q", "e", "space", "left control", "left shift", "x", "z", "c", "g",
    "up arrow", "down arrow", "left arrow", "right arrow", "1", "2", "3", "4"];
const DIRV: [[i64; 3]; 6] = [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]];

/// プログラムの中のキーの名前（ファイルの名前と更新時刻ごとに覚えておく）
static SCRIPT_KEYS: Mutex<Option<HashMap<String, (f64, Vec<String>)>>> = Mutex::new(None);

fn keys_in_source(src: &str) -> Vec<String> {
    CONTROL_KEYS.iter().filter(|k| src.contains(&format!("\"{k}\"")) || src.contains(&format!("'{k}'"))).map(|k| k.to_string()).collect()
}

fn dir_of(d: &Bound<'_, PyAny>) -> R<usize> {
    let v: i64 = d.dget2("dir", 0)?.extract().unwrap_or(0);
    Ok(v.clamp(0, 5) as usize)
}

/// 操縦席から見た向きの名前（前は席の向き、上は席の上（ローカル +Y。席が上下を向いていれば +Z））
fn rel_name(seat_dir: usize, dir: usize) -> &'static str {
    let f = DIRV[seat_dir];
    let up = if f[1] != 0 { [0, 0, 1] } else { [0, 1, 0] };
    // 右 = 上 × 前（左手系。画面の look_vectors と同じ）
    let r = [up[1] * f[2] - up[2] * f[1], up[2] * f[0] - up[0] * f[2], up[0] * f[1] - up[1] * f[0]];
    let v = DIRV[dir];
    let eq = |a: [i64; 3], s: i64| a[0] * s == v[0] && a[1] * s == v[1] && a[2] * s == v[2];
    if eq(f, 1) { "前" } else if eq(f, -1) { "後ろ" } else if eq(up, 1) { "上" } else if eq(up, -1) { "下" } else if eq(r, 1) { "右" } else if eq(r, -1) { "左" } else { "?" }
}

impl World {
    /// 座っている (構築物, 操縦席の番号)。座っていなければ None
    fn seat_of<'py>(slf: &Bound<'py, Self>, p: &Bound<'py, PyAny>) -> R<Option<(Bound<'py, PyAny>, usize)>> {
        let s = p.getattr("seated")?;
        if !s.is_truthy()? {
            return Ok(None);
        }
        let c = Self::g_constructs(slf)?.dget1(s.get_item(0)?)?;
        if !c.is_truthy()? {
            return Ok(None);
        }
        let cell = PyTuple::new_bound(slf.py(), s.get_item(1)?.iter()?.collect::<R<Vec<_>>>()?);
        let i = c.getattr("index")?.dget1(cell)?;
        if i.is_none() {
            return Ok(None);
        }
        Ok(Some((c, i.extract()?)))
    }

    /// 欄の中身の機器の番号（無くなった物は除く）
    fn entry_ids(c: &Bound<'_, PyAny>, e: &Bound<'_, PyAny>) -> R<Vec<usize>> {
        let idx = c.getattr("index")?;
        let devs = Construct::g_devs(con(c)?)?;
        let mut out = vec![];
        for cell in getd(e, "cells", PyList::empty_bound(c.py()))?.iter()? {
            let cell = cell?;
            let t = PyTuple::new_bound(c.py(), cell.iter()?.collect::<R<Vec<_>>>()?);
            let i = idx.dget1(t)?;
            if !i.is_none() {
                let i: usize = i.extract()?;
                if devs.get_item(i)?.is_truthy()? {
                    out.push(i);
                }
            }
        }
        Ok(out)
    }

    fn dev_type(c: &Bound<'_, PyAny>, i: usize) -> R<String> {
        let d = Construct::g_devs(con(c)?)?.get_item(i)?;
        let dd = crate::game::registry::dev_dict(&Construct::g_reg(con(c)?)?, &d.get_item("def")?)?;
        Ok(if dd.is_truthy()? { dd.get_item("type")?.extract()? } else { String::new() })
    }
}

#[pymethods]
impl World {

    /// 座っている構築物の、操縦席のホットバー（9 個。空の欄は None）。座っていなければ None
    #[pyo3(signature = (player=None))]
    pub(crate) fn seat_bar<'py>(slf: &Bound<'py, Self>, player: Option<&Bound<'py, PyAny>>) -> R<Option<Bound<'py, PyList>>> {
        let py = slf.py();
        let p = match player { Some(p) if !p.is_none() => p.clone(), _ => Self::g_player(slf)? };
        let Some((c, i)) = Self::seat_of(slf, &p)? else { return Ok(None) };
        let st = Construct::g_devs(con(&c)?)?.get_item(i)?.dsetdefault("state", PyDict::new_bound(py))?;
        let hb = st.dget1("hotbar")?;
        if hb.is_instance_of::<PyList>() && hb.len()? == SLOTS {
            return Ok(Some(hb.downcast_into::<PyList>()?));
        }
        let l = PyList::new_bound(py, (0..SLOTS).map(|_| py.None()));
        st.set_item("hotbar", &l)?;
        Ok(Some(l))
    }

    /// ホットバーに入れられる物：[{"label", "def", "type", "kind": "dev"|"group"|"stage", "cells": [[x, y, z], ...], "count"}]
    /// まとめ（同じ向きの推進機すべて・次の段の切り離し）が先、そのあと機能ブロック 1 つずつ
    #[pyo3(signature = (player=None))]
    pub(crate) fn seat_bar_items<'py>(slf: &Bound<'py, Self>, player: Option<&Bound<'py, PyAny>>) -> R<Bound<'py, PyList>> {
        let py = slf.py();
        let out = PyList::empty_bound(py);
        let p = match player { Some(p) if !p.is_none() => p.clone(), _ => Self::g_player(slf)? };
        let Some((c, seat)) = Self::seat_of(slf, &p)? else { return Ok(out) };
        let devs = Construct::g_devs(con(&c)?)?;
        let reg = Construct::g_reg(con(&c)?)?;
        let cells = c.getattr("cells")?;
        let seat_dir = dir_of(&devs.get_item(seat)?)?;
        let mk = |label: String, def: &Bound<'py, PyAny>, t: &str, kind: &str, ids: &[usize]| -> R<Bound<'py, PyDict>> {
            let e = PyDict::new_bound(py);
            e.set_item("label", label)?;
            e.set_item("def", def)?;
            e.set_item("type", t)?;
            e.set_item("kind", kind)?;
            let l = PyList::empty_bound(py);
            for &i in ids {
                l.append(PyList::new_bound(py, cells.get_item(i)?.iter()?.map(|v| v.and_then(|x| x.extract::<i64>())).collect::<R<Vec<_>>>()?))?;
            }
            e.set_item("cells", l)?;
            e.set_item("count", ids.len())?;
            Ok(e)
        };
        let mut singles: Vec<Bound<'py, PyDict>> = vec![];
        let mut thr: Vec<Vec<usize>> = vec![vec![]; 6];
        let mut thr_def: Option<Bound<'py, PyAny>> = None;
        let mut decs: Vec<usize> = vec![];
        let mut dec_def: Option<Bound<'py, PyAny>> = None;
        for (i, d) in devs.iter()?.enumerate() {
            let d = d?;
            if !d.is_truthy()? {
                continue;
            }
            let dd = crate::game::registry::dev_dict(&reg, &d.get_item("def")?)?;
            if !dd.is_truthy()? {
                continue;
            }
            let t: String = dd.get_item("type")?.extract()?;
            if SKIP.contains(&t.as_str()) {
                continue;
            }
            let def = d.get_item("def")?;
            let name = d.dget2("name", "")?.str()?.to_string();
            let name = if name.is_empty() { dd.dget2("name", t.as_str())?.str()?.to_string() } else { name };
            if t == "thruster" {
                thr[dir_of(&d)?].push(i);
                thr_def.get_or_insert(def.clone());
            } else if t == "decoupler" {
                decs.push(i);
                dec_def.get_or_insert(def.clone());
            }
            let label = if t == "thruster" { format!("{name}（{}へ押す）", rel_name(seat_dir, dir_of(&d)?)) } else { name };
            singles.push(mk(label, &def, &t, "dev", &[i])?);
        }
        if let Some(def) = &thr_def {
            let all: Vec<usize> = thr.iter().flatten().copied().collect();
            if thr.iter().filter(|v| !v.is_empty()).count() > 1 {
                out.append(mk(format!("推進機すべて（{} 個）", all.len()), def, "thruster", "group", &all)?)?;
            }
            for (k, ids) in thr.iter().enumerate() {
                if ids.len() > 1 || (ids.len() == 1 && all.len() > 1) {
                    out.append(mk(format!("{}へ押す推進機（{} 個）", rel_name(seat_dir, k), ids.len()), def, "thruster", "group", ids)?)?;
                }
            }
        }
        if let Some(def) = &dec_def {
            out.append(mk("次の段を切り離す".into(), def, "decoupler", "stage", &decs)?)?;
        }
        for e in singles {
            out.append(e)?;
        }
        Ok(out)
    }

    /// ホットバーの欄 k に入れる（None で外す）
    #[pyo3(signature = (k, entry, player=None))]
    pub(crate) fn seat_bar_set(slf: &Bound<'_, Self>, k: usize, entry: &Bound<'_, PyAny>, player: Option<&Bound<'_, PyAny>>) -> R<bool> {
        if k >= SLOTS {
            return Ok(false);
        }
        match Self::seat_bar(slf, player)? {
            Some(hb) => {
                hb.set_item(k, entry)?;
                Ok(true)
            }
            None => Ok(false),
        }
    }

    /// 欄の今の状態の短い言葉（推進機の噴射・明かりなどの ON/OFF。無ければ None）
    #[pyo3(signature = (entry, player=None))]
    pub(crate) fn seat_bar_state(slf: &Bound<'_, Self>, entry: &Bound<'_, PyAny>, player: Option<&Bound<'_, PyAny>>) -> R<Option<String>> {
        if entry.is_none() {
            return Ok(None);
        }
        let p = match player { Some(p) if !p.is_none() => p.clone(), _ => Self::g_player(slf)? };
        let Some((c, _)) = Self::seat_of(slf, &p)? else { return Ok(None) };
        let ids = Self::entry_ids(&c, entry)?;
        if ids.is_empty() {
            return Ok(Some("無し".into()));
        }
        let devs = Construct::g_devs(con(&c)?)?;
        let st = |i: usize| -> R<Bound<'_, PyAny>> { devs.get_item(i)?.dget2("state", PyDict::new_bound(slf.py())) };
        let kind = getd(entry, "kind", "dev")?.str()?.to_string();
        let t = Self::dev_type(&c, ids[0])?;
        Ok(match t.as_str() {
            "thruster" => {
                let on = ids.iter().filter(|&&i| st(i).and_then(|s| s.dget2("manual", false)?.is_truthy()).unwrap_or(false)).count();
                Some(if on == 0 { "OFF".into() } else if on == ids.len() { "ON".into() } else { format!("{on}/{}", ids.len()) })
            }
            "decoupler" if kind == "stage" => {
                let left = ids.iter().filter(|&&i| !st(i).and_then(|s| s.dget2("fired", false)?.is_truthy()).unwrap_or(true)).count();
                Some(format!("残り {left}"))
            }
            "decoupler" => Some(if st(ids[0])?.dget2("fired", false)?.is_truthy()? { "済".into() } else { "".into() }),
            "computer" => Some(if st(ids[0])?.dget2("running", false)?.is_truthy()? { "ON".into() } else { "OFF".into() }),
            "door" => Some(if st(ids[0])?.dget2("open", 0.0)?.extract::<f64>().unwrap_or(0.0) > 0.5 { "開".into() } else { "閉".into() }),
            "valve" => Some(if st(ids[0])?.dget2("open", 1.0)?.extract::<f64>().unwrap_or(1.0) > 0.0 { "開".into() } else { "閉".into() }),
            "generator" | "processor" | "air_vent" | "antenna" | "light" | "custom" => {
                Some(if st(ids[0])?.dget2("enabled", true)?.is_truthy()? { "ON".into() } else { "OFF".into() })
            }
            _ => None,
        })
    }

    /// 欄 k の機能ブロックを動かす。戻り値：動かしたか（欄が空なら false）
    #[pyo3(signature = (k, player=None))]
    pub(crate) fn seat_bar_use(slf: &Bound<'_, Self>, k: usize, player: Option<&Bound<'_, PyAny>>) -> R<bool> {
        let py = slf.py();
        let Some(hb) = Self::seat_bar(slf, player)? else { return Ok(false) };
        let e = if k < SLOTS { hb.get_item(k)? } else { return Ok(false) };
        if e.is_none() {
            return Ok(false);
        }
        let p = match player { Some(p) if !p.is_none() => p.clone(), _ => Self::g_player(slf)? };
        let Some((c, _)) = Self::seat_of(slf, &p)? else { return Ok(false) };
        let label = getd(&e, "label", "")?.str()?.to_string();
        let ids = Self::entry_ids(&c, &e)?;
        if ids.is_empty() {
            Self::message(slf, &format!("{label}: 見つかりません（壊れた・切り離された）"))?;
            return Ok(true);
        }
        let devs = Construct::g_devs(con(&c)?)?;
        let kind = getd(&e, "kind", "dev")?.str()?.to_string();
        let t = Self::dev_type(&c, ids[0])?;
        let msg: Option<String> = match t.as_str() {
            "thruster" => {
                // まとめは、全部点いていれば全部消す。そうでなければ全部点ける
                let sts: Vec<Bound<'_, PyAny>> = ids.iter().map(|&i| devs.get_item(i)?.dsetdefault("state", PyDict::new_bound(py))).collect::<R<_>>()?;
                let all_on = sts.iter().all(|s| s.dget2("manual", false).and_then(|v| v.is_truthy()).unwrap_or(false));
                for s in &sts {
                    s.set_item("manual", !all_on)?;
                    if all_on {
                        s.set_item("lit", false)?; // OFF：火を消す（バルブを閉じなくても止まる）
                    } else {
                        s.set_item("_ask", true)?; // 点かなかったら理由を知らせる
                    }
                }
                Some(format!("{label}: 噴射 {}", if all_on { "OFF" } else { "ON" }))
            }
            "decoupler" if kind == "stage" => {
                c.setattr("_stage_req", true)?;
                None
            }
            "decoupler" => {
                let st = devs.get_item(ids[0])?.dsetdefault("state", PyDict::new_bound(py))?;
                if st.dget2("fired", false)?.is_truthy()? {
                    Some(format!("{label}: もう切り離してあります"))
                } else {
                    st.set_item("fire", true)?;
                    None
                }
            }
            "actuator" => {
                let mut last = String::new();
                for &i in &ids {
                    last = crate::game::actuator::act_execute_preset(slf.as_any(), &c, i)?;
                }
                Some(last)
            }
            _ => {
                let mut last = None;
                for &i in &ids {
                    last = crate::game::devices::dev_interact(py, &c, i, Some(p.clone().unbind()))?;
                }
                last
            }
        };
        if let Some(m) = msg.filter(|m| !m.is_empty()) {
            Self::message(slf, &m)?;
        }
        Ok(true)
    }

    /// 座っている構築物で、押したときに何かが動くキー（プログラムが読むキー・車輪の W/S・MOD の seat_keys）
    pub(crate) fn bound_keys<'py>(slf: &Bound<'py, Self>, c: &Bound<'py, PyAny>) -> R<Bound<'py, PySet>> {
        let py = slf.py();
        let out = PySet::empty_bound(py)?;
        let devs = Construct::g_devs(con(c)?)?;
        let reg = Construct::g_reg(con(c)?)?;
        let dir = Self::g_dir(slf)?;
        for d in devs.iter()? {
            let d = d?;
            if !d.is_truthy()? {
                continue;
            }
            let dd = crate::game::registry::dev_dict(&reg, &d.get_item("def")?)?;
            if !dd.is_truthy()? {
                continue;
            }
            let t: String = dd.get_item("type")?.extract()?;
            if t == "wheel" {
                out.add("w")?;
                out.add("s")?;
            }
            if t != "computer" {
                continue;
            }
            let st = d.dget2("state", PyDict::new_bound(py))?;
            if !st.dget2("running", false)?.is_truthy()? {
                continue;
            }
            let Ok(path) = crate::game::scripting::script_path(&dir, &st.dget1("script")?) else { continue };
            let key = path.str()?.to_string();
            let mtime: f64 = match path.call_method0("stat") {
                Ok(s) => s.getattr("st_mtime")?.extract()?,
                Err(_) => continue,
            };
            let mut g = SCRIPT_KEYS.lock().unwrap();
            let m = g.get_or_insert_with(HashMap::new);
            let ks = match m.get(&key) {
                Some((t, ks)) if *t == mtime => ks.clone(),
                _ => {
                    let src: String = path.call_method("read_text", (), Some(&[("encoding", "utf-8")].into_py_dict_bound(py)))
                        .and_then(|s| s.extract()).unwrap_or_default();
                    let ks = keys_in_source(&src);
                    m.insert(key, (mtime, ks.clone()));
                    ks
                }
            };
            for k in ks {
                out.add(k)?;
            }
        }
        for a in Self::addons_v(slf)? {
            if let Ok(f) = a.getattr("seat_keys") {
                let r = f.call1((slf, c))?;
                if !r.is_none() {
                    for k in r.iter()? {
                        out.add(k?)?;
                    }
                }
            }
        }
        Ok(out)
    }

    /// 操縦席で押されたキー：数字はホットバーの欄。何も動かないキーなら知らせる
    #[pyo3(signature = (key, player=None))]
    pub(crate) fn key_pressed(slf: &Bound<'_, Self>, key: &Bound<'_, PyAny>, player: Option<&Bound<'_, PyAny>>) -> R<()> {
        let p = match player { Some(p) if !p.is_none() => p.clone(), _ => Self::g_player(slf)? };
        let Some((c, _)) = Self::seat_of(slf, &p)? else { return Ok(()) };
        let k: String = key.str()?.to_string();
        if k.len() == 1 && "123456789".contains(k.as_str()) {
            let n: usize = k.parse::<usize>().unwrap() - 1;
            if Self::seat_bar_use(slf, n, Some(&p))? {
                return Ok(());
            }
        }
        if !CONTROL_KEYS.contains(&k.as_str()) && !(k.len() == 1 && "56789".contains(k.as_str())) {
            return Ok(());
        }
        if !Self::bound_keys(slf, &c)?.contains(&k)? {
            let name = match k.as_str() { "space" => "Space".to_string(), "left shift" => "Shift".into(), "left control" => "Ctrl".into(),
                                          s => s.to_uppercase() };
            Self::message(slf, &format!("{name}: このキーには動作が設定されていません（コンピューターのプログラムで割り当てるか、I でホットバーに機能ブロックを入れて数字キーで動かす）"))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rel_names() {
        assert_eq!(rel_name(4, 4), "前");
        assert_eq!(rel_name(4, 5), "後ろ");
        assert_eq!(rel_name(4, 2), "上");
        assert_eq!(rel_name(4, 0), "右");
        assert_eq!(rel_name(4, 1), "左");
        assert_eq!(keys_in_source("if \"space\" in keys or 'w' in keys:"), vec!["w".to_string(), "space".to_string()]);
    }
}
