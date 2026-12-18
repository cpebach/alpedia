//! 無線通信：アンテナのある構築物どうしで、コンピューターがチャンネルを決めて情報をやり取りする。担当：機器。
//!
//! - 送る側・受ける側のどちらにも、電力が来ていて ON のアンテナが必要
//! - 届く距離は、送る側と受ける側のアンテナの届く距離（params.range）の短いほう。アンテナが複数あるときはいちばん遠くまで届くもの
//! - 送った情報は少しの間（KEEP 秒）だけ空中に残り、その間に受信した各コンピューターが1回ずつ受け取れる
//! - 送れる情報は数値・文字・True/False/None と、それらのリスト・辞書（JSON にできるもの）。大きさの上限あり
//! - 同じ構築物から送った情報は、その構築物では受け取らない（自分の声は聞こえない）

use std::collections::{HashMap, VecDeque};

use crate::core::construct::Construct;
use crate::core::devices::{params_of, vox_center};
use crate::core::devstate::py_float;
use crate::util::val::{num, obj_mut};
use crate::util::v3::{self, V3};
use crate::util::{Dict, Val, ValExt};

/// 送った情報が空中に残る時間（秒）
pub const KEEP: f64 = 2.0;
/// チャンネルごとに残しておく数
pub const MAX_PER_CHANNEL: usize = 64;
/// 1回に送れる大きさ（JSON にしたときの文字数）
pub const MAX_BYTES: usize = 4096;
pub const MAX_CHANNEL: usize = 40;

/// 構築物の、使えるアンテナの (届く距離, 位置) か None
pub fn antenna(c: &Construct) -> Option<(f64, V3)> {
    let mut best: Option<(f64, usize)> = None;
    for i in 0..c.devs.len() {
        if c.dev_type(i) != Some("antenna") {
            continue;
        }
        let st = &c.devs[i].as_ref()?.state;
        if !st.b("enabled", true) || !st.b("active", false) {
            continue;
        }
        let rng = c.dev_def(i).map_or(3000.0, |dd| params_of(dd).f("range", 3000.0));
        if best.map_or(true, |b| rng > b.0) {
            best = Some((rng, i));
        }
    }
    let (rng, i) = best?;
    if c.pos.len() < 8 * i + 8 {
        return None;
    }
    Some((rng, vox_center(c, i)))
}

fn channel_name(ch: &str) -> Result<String, String> {
    let n = ch.chars().count();
    if n == 0 || n > MAX_CHANNEL {
        return Err(format!("チャンネル名は 1〜{MAX_CHANNEL} 文字です"));
    }
    Ok(ch.to_string())
}

/// json.dumps(ensure_ascii=False) の文字数（区切りは ", " と ": "）
pub fn dumped_len(v: &Val) -> usize {
    match v {
        Val::Null => 4,
        Val::Bool(b) => if *b { 4 } else { 5 },
        Val::Number(n) => {
            if n.is_f64() {
                py_float(n.as_f64().unwrap_or(0.0)).chars().count()
            } else {
                n.to_string().len()
            }
        }
        Val::String(s) => serde_json::to_string(s).map(|x| x.chars().count()).unwrap_or(2),
        Val::Array(l) => 2 + l.iter().map(dumped_len).sum::<usize>() + 2 * l.len().saturating_sub(1),
        Val::Object(d) => 2 + d.iter().map(|(k, x)| dumped_len(&Val::String(k.clone())) + 2 + dumped_len(x)).sum::<usize>()
            + 2 * d.len().saturating_sub(1),
    }
}

fn clean(data: &Val) -> Result<Val, String> {
    let n = dumped_len(data);
    if n > MAX_BYTES {
        return Err(format!("一度に送れるのは {MAX_BYTES} 文字までです（{n} 文字）"));
    }
    Ok(data.clone())
}

#[derive(Clone, Debug)]
struct Message {
    seq: i64,
    time: f64,
    cid: String,
    cname: String,
    pos: V3,
    range: f64,
    data: Val,
}

/// 無線のメッセージの集まり（ワールドに 1 つ）
#[derive(Default)]
pub struct RadioBus {
    channels: HashMap<String, VecDeque<Message>>,
    pub seq: i64,
}

impl RadioBus {
    pub fn new() -> RadioBus {
        RadioBus::default()
    }

    fn expire(q: &mut VecDeque<Message>, t: f64) {
        // 古いもの（ワールドを読み直して時刻が戻った場合も）
        while let Some(m) = q.front() {
            if t - m.time > KEEP || m.time > t {
                q.pop_front();
            } else {
                break;
            }
        }
    }

    /// 構築物 c に届いている情報：(列の番号, 距離)
    fn visible(&mut self, c: &Construct, now: f64, ch: &str) -> Result<Vec<(usize, f64)>, String> {
        let Some((rng, pos)) = antenna(c) else {
            return Err("アンテナがない（または電力が来ていない・OFF）ので受信できません".into());
        };
        let name = channel_name(ch)?;
        let Some(q) = self.channels.get_mut(&name) else { return Ok(Vec::new()) };
        Self::expire(q, now);
        let mut out = Vec::new();
        for (k, m) in q.iter().enumerate() {
            if m.cid == c.id {
                continue;
            }
            let d = v3::dist(m.pos, pos);
            if d <= rng.min(m.range) {
                out.push((k, d));
            }
        }
        Ok(out)
    }

    /// 送る。送った情報の番号を返す
    pub fn send(&mut self, c: &Construct, now: f64, channel: &str, data: &Val) -> Result<i64, String> {
        let Some((rng, pos)) = antenna(c) else {
            return Err("アンテナがない（または電力が来ていない・OFF）ので送信できません".into());
        };
        let ch = channel_name(channel)?;
        let data = clean(data)?;
        self.seq += 1;
        let q = self.channels.entry(ch).or_default();
        Self::expire(q, now);
        q.push_back(Message { seq: self.seq, time: now, cid: c.id.clone(), cname: c.name.clone(), pos, range: rng, data });
        while q.len() > MAX_PER_CHANNEL {
            q.pop_front();
        }
        Ok(self.seq)
    }

    /// 前回の受信より後に届いた情報のリスト（古い順）。comp_state はコンピューターの状態（"_radio_seen" に覚える）
    pub fn receive(&mut self, c: &Construct, now: f64, comp_state: &mut Dict, channel: &str) -> Result<Vec<Val>, String> {
        let ch = channel_name(channel)?;
        let vis = self.visible(c, now, channel)?;
        let seen = obj_mut(comp_state, "_radio_seen");
        let last = seen.i(&ch, 0);
        let mut out = Vec::new();
        let Some(q) = self.channels.get(&ch) else { return Ok(out) };
        for (k, dist) in vis {
            let m = &q[k];
            if m.seq > last {
                let mut d = Dict::new();
                d.insert("data".into(), m.data.clone());
                d.insert("from".into(), Val::from(m.cname.clone()));
                d.insert("distance".into(), num(dist));
                d.insert("time".into(), num(m.time));
                d.insert("age".into(), num(now - m.time));
                out.push(Val::Object(d));
                let prev = seen.i(&ch, 0);
                seen.insert(ch.clone(), Val::from(prev.max(m.seq)));
            }
        }
        Ok(out)
    }

    /// 届いている中でいちばん新しい情報（なければ default）。受け取っても消えない
    pub fn latest(&mut self, c: &Construct, now: f64, channel: &str, default: Val, max_age: f64) -> Result<Val, String> {
        let vis = self.visible(c, now, channel)?;
        let ch = channel_name(channel)?;
        let mut best: Option<&Message> = None;
        if let Some(q) = self.channels.get(&ch) {
            for (k, _) in vis {
                let m = &q[k];
                if now - m.time <= max_age && best.map_or(true, |b| m.seq > b.seq) {
                    best = Some(m);
                }
            }
        }
        Ok(best.map(|m| m.data.clone()).unwrap_or(default))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn dumped_len_like_python() {
        assert_eq!(dumped_len(&json!({"t": 1.5, "a": [1, true, null]})), r#"{"t": 1.5, "a": [1, true, null]}"#.len());
        assert_eq!(dumped_len(&json!("日本")), 4);
        assert_eq!(dumped_len(&json!(1e20)), "1e+20".len());
        assert!(channel_name("").is_err());
        assert!(channel_name(&"x".repeat(41)).is_err());
    }
}
