//! 1つのメッセージ（`Msg`）と、送るバイト列への書き方・読み方。
//!
//! メッセージ = JSON の形の値（`Val`。ふつうは `{"t": "種類", ...}` の辞書）＋ 生のデータ（`blobs`）。
//! MOD のファイルの中身・大きな数の並びは JSON に入れず、`blobs` に生のまま載せて、値の中には
//! 目印（`{"__b__": 番号}` など）だけを置く。
//!
//! 送る形（1つのメッセージ）：
//! ```text
//! [本体の長さ+1 : u32 LE][フラグ : u8][本体]
//! 本体（フラグの 1 ビット目が立っていたら zlib で縮めてある）：
//!   [JSON の長さ : u32][生のデータの数 n : u32][それぞれの大きさ : u32 × n][JSON（UTF-8）][生のデータを順に]
//! ```

use std::io::{Read, Write};

use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use flate2::Compression;

use crate::util::val::{Dict, Val};

/// 1つのメッセージの大きさの上限（送られてきた長さのまま確保すると、嘘の長さでメモリを使い切らされる）
pub const MAX_FRAME: usize = 256 << 20;
/// 展開したあとの大きさの上限（小さく縮めた物を展開させてメモリを使い切らせる「圧縮爆弾」を断る）
pub const MAX_INFLATE: u64 = 512 << 20;
/// 1つのメッセージに載せられる生のデータの数の上限
pub const MAX_BLOBS: usize = 1 << 16;
/// これより大きい本体は zlib で縮めてみる
const COMPRESS_OVER: usize = 2048;

/// 生のデータの目印の名前
const K_BYTES: &str = "__b__";
const K_F32: &str = "__f32__";
const K_F64: &str = "__f64__";

/// 1つのメッセージ
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Msg {
    /// 中身（ふつうは辞書）
    pub v: Val,
    /// 生のデータ（`v` の中の目印が番号で指す）
    pub blobs: Vec<Vec<u8>>,
}

impl Msg {
    /// 値からメッセージを作る（生のデータ無し）
    pub fn new(v: Val) -> Msg {
        Msg { v, blobs: Vec::new() }
    }

    /// `{"t": t}` だけのメッセージ。`.set(..)` で足していく
    pub fn typed(t: &str) -> Msg {
        let mut d = Dict::new();
        d.insert("t".into(), Val::from(t));
        Msg::new(Val::Object(d))
    }

    /// 種類（`"t"` の文字。無ければ空）
    pub fn t(&self) -> &str {
        self.v.get("t").and_then(|x| x.as_str()).unwrap_or("")
    }

    /// 辞書の中の値
    pub fn get(&self, k: &str) -> Option<&Val> {
        self.v.get(k)
    }

    /// 辞書に値を入れる（中身が辞書でなければ辞書にする）
    pub fn set(&mut self, k: &str, x: impl Into<Val>) -> &mut Msg {
        self.top().insert(k.to_string(), x.into());
        self
    }

    fn top(&mut self) -> &mut Dict {
        if !self.v.is_object() {
            self.v = Val::Object(Dict::new());
        }
        self.v.as_object_mut().unwrap()
    }

    // ---- 生のデータを載せる（返る値は目印。値のどこに置いてもよい）

    /// バイト列を載せて、目印 `{"__b__": 番号}` を返す
    pub fn put_bytes(&mut self, data: Vec<u8>) -> Val {
        self.put(K_BYTES, data)
    }
    /// f32 の並びを載せて、目印 `{"__f32__": 番号}` を返す（リトルエンディアン）
    pub fn put_f32s(&mut self, a: &[f32]) -> Val {
        let mut b = Vec::with_capacity(a.len() * 4);
        for x in a {
            b.extend_from_slice(&x.to_le_bytes());
        }
        self.put(K_F32, b)
    }
    /// f64 の並びを載せて、目印 `{"__f64__": 番号}` を返す（リトルエンディアン）
    pub fn put_f64s(&mut self, a: &[f64]) -> Val {
        let mut b = Vec::with_capacity(a.len() * 8);
        for x in a {
            b.extend_from_slice(&x.to_le_bytes());
        }
        self.put(K_F64, b)
    }
    fn put(&mut self, kind: &str, data: Vec<u8>) -> Val {
        self.blobs.push(data);
        let mut d = Dict::new();
        d.insert(kind.into(), Val::from(self.blobs.len() as u64 - 1));
        Val::Object(d)
    }

    /// 辞書のキー k にバイト列を入れる
    pub fn set_bytes(&mut self, k: &str, data: Vec<u8>) -> &mut Msg {
        let m = self.put_bytes(data);
        self.set(k, m)
    }
    /// 辞書のキー k に f32 の並びを入れる
    pub fn set_f32s(&mut self, k: &str, a: &[f32]) -> &mut Msg {
        let m = self.put_f32s(a);
        self.set(k, m)
    }
    /// 辞書のキー k に f64 の並びを入れる
    pub fn set_f64s(&mut self, k: &str, a: &[f64]) -> &mut Msg {
        let m = self.put_f64s(a);
        self.set(k, m)
    }

    // ---- 生のデータを読む（目印の値を渡す）

    fn blob(&self, kind: &str, v: &Val) -> Option<&[u8]> {
        let o = v.as_object()?;
        if o.len() != 1 {
            return None;
        }
        let i = o.get(kind)?.as_u64()? as usize;
        self.blobs.get(i).map(|b| b.as_slice())
    }
    /// 目印 `{"__b__": 番号}` の指すバイト列
    pub fn bytes(&self, v: &Val) -> Option<&[u8]> {
        self.blob(K_BYTES, v)
    }
    /// 目印 `{"__f32__": 番号}` の指す f32 の並び（長さが 4 の倍数でなければ None）
    pub fn f32s(&self, v: &Val) -> Option<Vec<f32>> {
        let b = self.blob(K_F32, v)?;
        if b.len() % 4 != 0 {
            return None;
        }
        Some(b.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect())
    }
    /// 目印 `{"__f64__": 番号}` の指す f64 の並び（長さが 8 の倍数でなければ None）
    pub fn f64s(&self, v: &Val) -> Option<Vec<f64>> {
        let b = self.blob(K_F64, v)?;
        if b.len() % 8 != 0 {
            return None;
        }
        Some(b.chunks_exact(8).map(|c| f64::from_le_bytes(c.try_into().unwrap())).collect())
    }
    /// 辞書のキー k のバイト列
    pub fn bytes_of(&self, k: &str) -> Option<&[u8]> {
        self.bytes(self.v.get(k)?)
    }
    /// 辞書のキー k の f32 の並び
    pub fn f32s_of(&self, k: &str) -> Option<Vec<f32>> {
        self.f32s(self.v.get(k)?)
    }
    /// 辞書のキー k の f64 の並び
    pub fn f64s_of(&self, k: &str) -> Option<Vec<f64>> {
        self.f64s(self.v.get(k)?)
    }
}

impl From<Val> for Msg {
    fn from(v: Val) -> Msg {
        Msg::new(v)
    }
}

/// メッセージ → 送るバイト列（先頭の長さ・フラグ込み）。大きすぎるときはエラー
pub fn encode(m: &Msg) -> Result<Vec<u8>, String> {
    if m.blobs.len() > MAX_BLOBS {
        return Err(format!("生のデータが多すぎます（{} 個）", m.blobs.len()));
    }
    let js = serde_json::to_vec(&m.v).map_err(|e| format!("メッセージを JSON にできません: {e}"))?;
    let total: usize = m.blobs.iter().map(|b| b.len()).sum::<usize>() + js.len() + 8 + 4 * m.blobs.len();
    if total + 1 > MAX_FRAME {
        return Err(format!("大きすぎるメッセージ（{} MB）", total >> 20));
    }
    let mut body = Vec::with_capacity(total);
    body.extend_from_slice(&(js.len() as u32).to_le_bytes());
    body.extend_from_slice(&(m.blobs.len() as u32).to_le_bytes());
    for b in &m.blobs {
        body.extend_from_slice(&(b.len() as u32).to_le_bytes());
    }
    body.extend_from_slice(&js);
    for b in &m.blobs {
        body.extend_from_slice(b);
    }
    let mut flag = 0u8;
    if body.len() > COMPRESS_OVER {
        let mut e = ZlibEncoder::new(Vec::with_capacity(body.len() / 2), Compression::new(1));
        if e.write_all(&body).is_ok() {
            if let Ok(z) = e.finish() {
                if (z.len() as f64) < body.len() as f64 * 0.9 {
                    body = z;
                    flag = 1;
                }
            }
        }
    }
    let mut out = Vec::with_capacity(body.len() + 5);
    out.extend_from_slice(&((body.len() + 1) as u32).to_le_bytes());
    out.push(flag);
    out.extend_from_slice(&body);
    Ok(out)
}

/// 受けた本体（フラグの後ろ）→ メッセージ。形がおかしい・大きすぎるときはエラー
pub fn decode(flag: u8, body: &[u8]) -> Result<Msg, String> {
    let owned;
    let body: &[u8] = if flag & 1 != 0 {
        let mut d = ZlibDecoder::new(body).take(MAX_INFLATE + 1);
        let mut v = Vec::new();
        d.read_to_end(&mut v).map_err(|e| format!("展開できません: {e}"))?;
        if v.len() as u64 > MAX_INFLATE {
            return Err("展開すると大きすぎるメッセージ".into());
        }
        owned = v;
        &owned
    } else {
        body
    };
    let u32_at = |o: usize| -> Option<usize> { body.get(o..o + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize) };
    let jl = u32_at(0).ok_or("短すぎるメッセージ")?;
    let n = u32_at(4).ok_or("短すぎるメッセージ")?;
    if n > MAX_BLOBS {
        return Err("生のデータが多すぎます".into());
    }
    let mut sizes = Vec::with_capacity(n);
    for k in 0..n {
        sizes.push(u32_at(8 + 4 * k).ok_or("生のデータの大きさが読めません")?);
    }
    let mut off = 8 + 4 * n;
    if off + jl > body.len() {
        return Err("メッセージの長さが合いません".into());
    }
    let v: Val = serde_json::from_slice(&body[off..off + jl]).map_err(|e| format!("JSON を読めません: {e}"))?;
    off += jl;
    let mut blobs = Vec::with_capacity(n);
    for s in sizes {
        if off + s > body.len() {
            return Err("生のデータが足りません".into());
        }
        blobs.push(body[off..off + s].to_vec());
        off += s;
    }
    if off != body.len() {
        return Err("メッセージの後ろに余計なものがあります".into());
    }
    Ok(Msg { v, blobs })
}
