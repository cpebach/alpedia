//! ストーリーの巻（vol.1〜vol.3）で共通の進み方：巻の情報 `Book` と、セリフ・ムービーの記録（状態 `st` を直接さわる関数）。

use serde_json::json;

use crate::core::construct::Construct;
use crate::core::world::World;
use crate::util::Val;

use super::addon::say_time;
use super::script::Script;

/// 1 つの巻（MOD）
pub struct Book {
    /// MOD の id。world.settings のキー・拡張の名前・データのフォルダ（mods/<id>/movies）を兼ねる
    pub id: &'static str,
    pub title: &'static str,
    pub script: fn() -> &'static Script,
}

/// ストーリーの巻の全部（メニューの進み具合・人物との会話が見る）
pub const BOOKS: [&Book; 3] = [&super::BOOK, &crate::mods::story2::BOOK, &crate::mods::story3::BOOK];

/// セリフの記録に 1 つ足す（前のセリフを読み終える頃に出す）。t：今のワールド時刻
pub fn say(st: &mut Val, t: f64, who: &str, text: &str) {
    let due = match st["log"].as_array().and_then(|a| a.last()) {
        None => t,
        Some(last) => t.max(last[3].as_f64().unwrap_or(t) + say_time(last[1].as_str().unwrap_or(""), last[2].as_str().unwrap_or("")) + 0.4),
    };
    push(st, who, text, due);
}

fn push(st: &mut Val, who: &str, text: &str, due: f64) {
    let n = st["n"].as_i64().unwrap_or(0) + 1;
    st["n"] = json!(n);
    if !st["log"].is_array() {
        st["log"] = json!([]);
    }
    if let Some(a) = st["log"].as_array_mut() {
        a.push(json!([n, who, text, due]));
        if a.len() > 60 {
            let k = a.len() - 60;
            a.drain(..k);
        }
    }
}

/// 話しかけた人の返事を、すぐにセリフの欄へ出す（待っているセリフは、そのあとへ送る）。n0：返事の前のセリフの通し番号
pub fn reply(st: &mut Val, t: f64, who: &str, text: &str, n0: i64) {
    let (mut fresh, mut late) = (vec![], vec![]);
    if let Some(a) = st["log"].as_array_mut() {
        a.retain(|x| {
            let new = x[0].as_i64().unwrap_or(0) > n0;
            let keep = !new && x[3].as_f64().unwrap_or(0.0) <= t;
            if !keep {
                if new { fresh.push(x.clone()) } else { late.push(x.clone()) }
            }
            keep
        });
    }
    push(st, who, text, t);
    for x in fresh.into_iter().chain(late) {
        say(st, t, x[1].as_str().unwrap_or(""), x[2].as_str().unwrap_or(""));
    }
}

/// 「名前「文」」の形の返事を (名前, 文) に分ける
pub fn split_reply(s: &str) -> Option<(&str, &str)> {
    let (who, rest) = s.split_once('「')?;
    let text = rest.strip_suffix('」')?;
    (!who.is_empty() && who.chars().count() <= 8 && !text.is_empty()).then_some((who, text))
}

/// この返事は、もうセリフの欄に出したか（出したら画面の左下の知らせには出さない）
pub fn replied(st: &Val, msg: &str) -> bool {
    let Some((who, text)) = split_reply(msg) else { return false };
    st["log"].as_array().map_or(false, |a| a.iter().rev().take(12).any(|x| x[1].as_str() == Some(who) && x[2].as_str() == Some(text)))
}

/// 流すムービーを列に足す（台本に無い名前は足さない）
pub fn queue(st: &mut Val, s: &Script, names: &[String]) {
    if let Some(a) = st["movies"].as_array_mut() {
        a.extend(names.iter().filter(|n| s.movies.contains_key(*n)).map(|n| json!(n)));
    }
}

/// 画面側がムービーを流し終えた（飛ばした）
pub fn movie_done(st: &mut Val, name: &str) {
    if let Some(a) = st["movies"].as_array_mut() {
        if let Some(k) = a.iter().position(|x| x.as_str() == Some(name)) {
            a.remove(k);
        }
    }
    if let Some(a) = st["seen"].as_array_mut() {
        if !a.iter().any(|x| x.as_str() == Some(name)) {
            a.push(json!(name));
        }
    }
}

/// 役 role の構築物（状態の ids。無い・空なら None）
pub fn con<'w>(st: &Val, w: &'w World, role: &str) -> Option<&'w Construct> {
    let id = st["ids"][role].as_str()?;
    w.constructs.get(id).filter(|c| c.n() > 0)
}
pub fn con_mut<'w>(st: &Val, w: &'w mut World, role: &str) -> Option<&'w mut Construct> {
    let id = st["ids"][role].as_str()?;
    w.constructs.get_mut(id).filter(|c| c.n() > 0)
}
/// 役の構築物の機器（種類・名前で探す）
pub fn dev<'w>(st: &Val, w: &'w World, role: &str, def: Option<&str>, name: Option<&str>) -> Option<(&'w Construct, usize)> {
    let c = con(st, w, role)?;
    let i = c.devs.iter().position(|d| {
        d.as_ref().map_or(false, |d| def.map_or(true, |x| d.def == x) && name.map_or(true, |x| d.name == x))
    })?;
    Some((c, i))
}
