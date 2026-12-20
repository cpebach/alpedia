//! mp4（ISO BMFF）の中の絵の流れ（H.264）を読む小さな道具。
//!
//! moov → trak（hdlr が "vide" の物）→ mdia/minf/stbl の表（stsd の avc1/avcC・stts・ctts・stsc・stsz・stco/co64・stss）と
//! edts/elst（最初の絵の時刻のずれ）だけを見る。音の流れは symphonia で読む（[`super::audio`]）。

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// 絵 1 枚分のデータの場所と時刻
#[derive(Clone, Debug)]
pub struct Sample {
    pub offset: u64,
    pub size: u32,
    /// 見せる時刻（秒。編集リストのずれを引いた物）
    pub pts: f64,
    pub key: bool,
}

/// 絵の流れの表
#[derive(Clone, Debug, Default)]
pub struct VideoTrack {
    pub width: u32,
    pub height: u32,
    pub timescale: u32,
    /// 長さ（秒）
    pub duration: f64,
    /// 長さを表す数（avcC の NAL の長さのバイト数）
    pub nal_len: usize,
    pub sps: Vec<Vec<u8>>,
    pub pps: Vec<Vec<u8>>,
    /// デコードする順（ファイルの順）
    pub samples: Vec<Sample>,
}

fn be16(b: &[u8], i: usize) -> u32 {
    b.get(i..i + 2).map_or(0, |x| u16::from_be_bytes([x[0], x[1]]) as u32)
}
fn be32(b: &[u8], i: usize) -> u32 {
    b.get(i..i + 4).map_or(0, |x| u32::from_be_bytes([x[0], x[1], x[2], x[3]]))
}
fn be64(b: &[u8], i: usize) -> u64 {
    b.get(i..i + 8).map_or(0, |x| u64::from_be_bytes([x[0], x[1], x[2], x[3], x[4], x[5], x[6], x[7]]))
}

/// 箱の並び（種類, 中身）
fn boxes(b: &[u8]) -> Vec<([u8; 4], &[u8])> {
    let mut out = vec![];
    let mut i = 0usize;
    while i + 8 <= b.len() {
        let mut size = be32(b, i) as u64;
        let kind = [b[i + 4], b[i + 5], b[i + 6], b[i + 7]];
        let mut head = 8u64;
        if size == 1 {
            size = be64(b, i + 8);
            head = 16;
        } else if size == 0 {
            size = (b.len() - i) as u64;
        }
        if size < head || i as u64 + size > b.len() as u64 {
            break;
        }
        out.push((kind, &b[i + head as usize..i + size as usize]));
        i += size as usize;
    }
    out
}

fn child<'a>(b: &'a [u8], kind: &[u8; 4]) -> Option<&'a [u8]> {
    boxes(b).into_iter().find(|(k, _)| k == kind).map(|(_, v)| v)
}

/// ファイルの一番上の moov を読む（mdat は読まない）
fn read_moov(f: &mut File) -> Result<Vec<u8>, String> {
    let len = f.seek(SeekFrom::End(0)).map_err(|e| e.to_string())?;
    let mut pos = 0u64;
    while pos + 8 <= len {
        f.seek(SeekFrom::Start(pos)).map_err(|e| e.to_string())?;
        let mut h = [0u8; 16];
        f.read_exact(&mut h[..8]).map_err(|e| e.to_string())?;
        let mut size = be32(&h, 0) as u64;
        let mut head = 8u64;
        if size == 1 {
            f.read_exact(&mut h[8..16]).map_err(|e| e.to_string())?;
            size = be64(&h, 8);
            head = 16;
        } else if size == 0 {
            size = len - pos;
        }
        if size < head {
            break;
        }
        if &h[4..8] == b"moov" {
            let mut buf = vec![0u8; (size - head) as usize];
            f.read_exact(&mut buf).map_err(|e| e.to_string())?;
            return Ok(buf);
        }
        pos += size;
    }
    Err("mp4 の中に moov がありません".into())
}

/// 絵の流れの表を読む
pub fn read_video_track(path: &Path) -> Result<VideoTrack, String> {
    let mut f = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let moov = read_moov(&mut f)?;
    for (k, trak) in boxes(&moov) {
        if &k != b"trak" {
            continue;
        }
        let Some(mdia) = child(trak, b"mdia") else { continue };
        let Some(hdlr) = child(mdia, b"hdlr") else { continue };
        if hdlr.get(8..12) != Some(b"vide") {
            continue;
        }
        return parse_trak(trak, mdia);
    }
    Err("mp4 の中に絵の流れがありません".into())
}

fn parse_trak(trak: &[u8], mdia: &[u8]) -> Result<VideoTrack, String> {
    let mut t = VideoTrack::default();
    let mdhd = child(mdia, b"mdhd").ok_or("mdhd がありません")?;
    let (timescale, dur) = if mdhd.first() == Some(&1) { (be32(mdhd, 20), be64(mdhd, 24)) } else { (be32(mdhd, 12), be32(mdhd, 16) as u64) };
    t.timescale = timescale.max(1);
    t.duration = dur as f64 / t.timescale as f64;
    // 編集リスト：最初の項目の media_time（B フレームのある流れは、見せる時刻がこの分ずれている）
    let mut media_time = 0i64;
    if let Some(elst) = child(trak, b"edts").and_then(|e| child(e, b"elst")) {
        let ver = elst.first().copied().unwrap_or(0);
        let n = be32(elst, 4);
        let mut i = 8usize;
        for _ in 0..n {
            let (seg, mt, step) = if ver == 1 { (be64(elst, i), be64(elst, i + 8) as i64, 20) } else { (be32(elst, i) as u64, be32(elst, i + 4) as i32 as i64, 12) };
            let _ = seg;
            if mt >= 0 {
                media_time = mt;
                break;
            }
            i += step;
        }
    }
    let stbl = child(mdia, b"minf").and_then(|m| child(m, b"stbl")).ok_or("stbl がありません")?;
    // stsd → avc1 → avcC
    let stsd = child(stbl, b"stsd").ok_or("stsd がありません")?;
    let entries = boxes(stsd.get(8..).unwrap_or(&[]));
    let (kind, avc1) = entries.first().ok_or("stsd が空です")?;
    if kind != b"avc1" && kind != b"avc3" {
        return Err(format!("絵の形式 {} は読めません（H.264 だけ）", String::from_utf8_lossy(kind)));
    }
    t.width = be16(avc1, 24);
    t.height = be16(avc1, 26);
    let avcc = child(avc1.get(78..).unwrap_or(&[]), b"avcC").ok_or("avcC がありません")?;
    t.nal_len = (avcc.get(4).copied().unwrap_or(3) & 3) as usize + 1;
    let mut i = 5usize;
    let nsps = avcc.get(i).copied().unwrap_or(0) & 0x1f;
    i += 1;
    for _ in 0..nsps {
        let n = be16(avcc, i) as usize;
        t.sps.push(avcc.get(i + 2..i + 2 + n).unwrap_or(&[]).to_vec());
        i += 2 + n;
    }
    let npps = avcc.get(i).copied().unwrap_or(0);
    i += 1;
    for _ in 0..npps {
        let n = be16(avcc, i) as usize;
        t.pps.push(avcc.get(i + 2..i + 2 + n).unwrap_or(&[]).to_vec());
        i += 2 + n;
    }
    // 大きさ
    let stsz = child(stbl, b"stsz").ok_or("stsz がありません")?;
    let fixed = be32(stsz, 4);
    let count = be32(stsz, 8) as usize;
    let sizes: Vec<u32> = (0..count).map(|k| if fixed != 0 { fixed } else { be32(stsz, 12 + 4 * k) }).collect();
    // 塊の場所
    let chunks: Vec<u64> = if let Some(stco) = child(stbl, b"stco") {
        (0..be32(stco, 4) as usize).map(|k| be32(stco, 8 + 4 * k) as u64).collect()
    } else if let Some(co64) = child(stbl, b"co64") {
        (0..be32(co64, 4) as usize).map(|k| be64(co64, 8 + 8 * k)).collect()
    } else {
        return Err("stco がありません".into());
    };
    let stsc = child(stbl, b"stsc").ok_or("stsc がありません")?;
    let sc: Vec<(u32, u32)> = (0..be32(stsc, 4) as usize).map(|k| (be32(stsc, 8 + 12 * k), be32(stsc, 12 + 12 * k))).collect();
    let mut offsets = Vec::with_capacity(count);
    let mut s = 0usize;
    for (ci, &base) in chunks.iter().enumerate() {
        let chunk_no = ci as u32 + 1;
        let per = sc.iter().rev().find(|(first, _)| *first <= chunk_no).map_or(0, |x| x.1);
        let mut off = base;
        for _ in 0..per {
            if s >= count {
                break;
            }
            offsets.push(off);
            off += sizes[s] as u64;
            s += 1;
        }
    }
    // デコードの時刻（stts）と見せる時刻のずれ（ctts）
    let stts = child(stbl, b"stts").ok_or("stts がありません")?;
    let mut dts = Vec::with_capacity(count);
    let mut d = 0i64;
    for k in 0..be32(stts, 4) as usize {
        let (n, delta) = (be32(stts, 8 + 8 * k), be32(stts, 12 + 8 * k));
        for _ in 0..n {
            dts.push(d);
            d += delta as i64;
        }
    }
    let mut cts = vec![0i64; count];
    if let Some(ctts) = child(stbl, b"ctts") {
        let ver = ctts.first().copied().unwrap_or(0);
        let mut s = 0usize;
        for k in 0..be32(ctts, 4) as usize {
            let n = be32(ctts, 8 + 8 * k);
            let raw = be32(ctts, 12 + 8 * k);
            let off = if ver == 1 { raw as i32 as i64 } else { raw as i64 };
            for _ in 0..n {
                if s < count {
                    cts[s] = off;
                }
                s += 1;
            }
        }
    }
    let keys: Option<Vec<u32>> = child(stbl, b"stss").map(|st| (0..be32(st, 4) as usize).map(|k| be32(st, 8 + 4 * k)).collect());
    let n = count.min(offsets.len()).min(dts.len());
    for k in 0..n {
        let key = keys.as_ref().map_or(true, |ks| ks.binary_search(&(k as u32 + 1)).is_ok());
        let pts = (dts[k] + cts[k] - media_time) as f64 / t.timescale as f64;
        t.samples.push(Sample { offset: offsets[k], size: sizes[k], pts, key });
    }
    Ok(t)
}

impl VideoTrack {
    /// 流れの始めに渡す SPS・PPS（Annex B：開始の符号つき）
    pub fn header_annexb(&self) -> Vec<u8> {
        let mut out = vec![];
        for n in self.sps.iter().chain(self.pps.iter()) {
            out.extend_from_slice(&[0, 0, 0, 1]);
            out.extend_from_slice(n);
        }
        out
    }

    /// 絵 1 枚分（長さつきの NAL の並び）を Annex B（開始の符号つき）にする
    pub fn to_annexb(&self, data: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(data.len() + 16);
        let mut i = 0usize;
        while i + self.nal_len <= data.len() {
            let mut n = 0usize;
            for k in 0..self.nal_len {
                n = (n << 8) | data[i + k] as usize;
            }
            i += self.nal_len;
            let end = (i + n).min(data.len());
            out.extend_from_slice(&[0, 0, 0, 1]);
            out.extend_from_slice(&data[i..end]);
            i = end;
        }
        out
    }
}
