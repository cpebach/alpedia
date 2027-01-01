//! H.264 の絵を読み解いて RGBA にする（openh264）。裏のスレッドで読み解き、小さな待ち行列で渡す。

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TryRecvError};
use std::sync::Arc;
use std::thread::JoinHandle;

use openh264::decoder::{Decoder, DecoderConfig, Flush};
use openh264::formats::YUVSource;
use openh264::OpenH264API;
use rayon::prelude::*;

use super::mp4::{read_video_track, VideoTrack};

/// 読み解いた絵 1 枚
pub struct Frame {
    /// 見せる時刻（秒）
    pub pts: f64,
    /// RGBA（上の行から）
    pub rgba: Vec<u8>,
}

/// 送る大きさ：幅が max_w を超えたら縮める（高さは偶数）
pub fn out_size(w: u32, h: u32, max_w: u32) -> (u32, u32) {
    let tw = w.min(max_w).max(2);
    let th = ((h as f64 * tw as f64 / w.max(1) as f64 / 2.0).round() as u32 * 2).max(2);
    (tw, th)
}

/// YUV420（BT.601・狭い範囲。PyAV の to_ndarray("rgba") と同じ）を、大きさ (tw, th) の RGBA にする（線形の補間）
pub fn yuv_to_rgba(src: &impl YUVSource, tw: u32, th: u32) -> Vec<u8> {
    let (w, h) = src.dimensions();
    let (sy, su, sv) = src.strides();
    let (yp, up, vp) = (src.y(), src.u(), src.v());
    let (tw, th) = (tw as usize, th as usize);
    let mut out = vec![0u8; tw * th * 4];
    // 横の位置と重み（先に作っておく）
    let xs: Vec<(usize, usize, f32)> = (0..tw)
        .map(|x| {
            let fx = ((x as f64 + 0.5) * w as f64 / tw as f64 - 0.5).max(0.0);
            let x0 = (fx as usize).min(w - 1);
            (x0, (x0 + 1).min(w - 1), (fx - x0 as f64) as f32)
        })
        .collect();
    out.par_chunks_mut(tw * 4).enumerate().for_each(|(y, row)| {
        let fy = ((y as f64 + 0.5) * h as f64 / th as f64 - 0.5).max(0.0);
        let y0 = (fy as usize).min(h - 1);
        let y1 = (y0 + 1).min(h - 1);
        let wy = (fy - y0 as f64) as f32;
        let cy = ((fy * 0.5) as usize).min(h / 2 - 1);
        for (x, &(x0, x1, wx)) in xs.iter().enumerate() {
            let a = yp[y0 * sy + x0] as f32 * (1.0 - wx) + yp[y0 * sy + x1] as f32 * wx;
            let b = yp[y1 * sy + x0] as f32 * (1.0 - wx) + yp[y1 * sy + x1] as f32 * wx;
            let yy = a * (1.0 - wy) + b * wy;
            let cx = (((x0 as f32 + wx) * 0.5) as usize).min(w / 2 - 1);
            let u = up[cy * su + cx] as f32 - 128.0;
            let v = vp[cy * sv + cx] as f32 - 128.0;
            let c = (yy - 16.0) * 1.164;
            let r = c + 1.596 * v;
            let g = c - 0.392 * u - 0.813 * v;
            let bb = c + 2.017 * u;
            let o = &mut row[x * 4..x * 4 + 4];
            o[0] = r.clamp(0.0, 255.0) as u8;
            o[1] = g.clamp(0.0, 255.0) as u8;
            o[2] = bb.clamp(0.0, 255.0) as u8;
            o[3] = 255;
        }
    });
    out
}

/// 絵の流れ（裏のスレッドで読み解く）
pub struct VideoStream {
    rx: Receiver<Result<Frame, String>>,
    pending: Option<Frame>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    /// 送る大きさ
    pub width: u32,
    pub height: u32,
    /// 元の大きさ
    pub src_width: u32,
    pub src_height: u32,
    /// 長さ（秒）
    pub duration: f64,
    /// 最後まで読んだ（スレッドが終わった）
    pub ended: bool,
    /// 読み解けなかったときの説明
    pub error: Option<String>,
}

impl VideoStream {
    /// 開く（幅が max_w より大きければ縮める）。待ち行列は queue 枚まで
    pub fn open(path: &Path, max_w: u32, queue: usize) -> Result<VideoStream, String> {
        let track = read_video_track(path)?;
        if track.samples.is_empty() {
            return Err("絵がありません".into());
        }
        let (tw, th) = out_size(track.width, track.height, max_w);
        let (tx, rx) = sync_channel(queue.max(1));
        let stop = Arc::new(AtomicBool::new(false));
        let (sw, sh, dur) = (track.width, track.height, track.duration);
        let st = stop.clone();
        let p = path.to_path_buf();
        let thread = std::thread::Builder::new()
            .name("alpedia-movie".into())
            .spawn(move || decode_loop(p, track, tw, th, tx, st))
            .map_err(|e| e.to_string())?;
        Ok(VideoStream { rx, pending: None, stop, thread: Some(thread), width: tw, height: th, src_width: sw, src_height: sh,
                         duration: dur, ended: false, error: None })
    }

    /// 時刻 t（秒）までの絵のうち、いちばん新しい物（まだ見せていない物が無ければ None）
    pub fn frame_at(&mut self, t: f64) -> Option<Frame> {
        let mut last = None;
        loop {
            let fr = match self.pending.take() {
                Some(f) => f,
                // 録画中は、絵ができるまで待つ（コマを落とさない）
                None if crate::util::clock::is_virtual() => match self.rx.recv() {
                    Ok(Ok(f)) => f,
                    Ok(Err(e)) => {
                        self.error = Some(e);
                        self.ended = true;
                        break;
                    }
                    Err(_) => {
                        self.ended = true;
                        break;
                    }
                },
                None => match self.rx.try_recv() {
                    Ok(Ok(f)) => f,
                    Ok(Err(e)) => {
                        self.error = Some(e);
                        self.ended = true;
                        break;
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        self.ended = true;
                        break;
                    }
                },
            };
            if fr.pts > t {
                self.pending = Some(fr);
                break;
            }
            last = Some(fr);
        }
        last
    }

    /// 次の絵を待って受け取る（道具・テスト用。終わりなら None）
    pub fn next_blocking(&mut self) -> Option<Frame> {
        if let Some(f) = self.pending.take() {
            return Some(f);
        }
        match self.rx.recv() {
            Ok(Ok(f)) => Some(f),
            Ok(Err(e)) => {
                self.error = Some(e);
                self.ended = true;
                None
            }
            Err(_) => {
                self.ended = true;
                None
            }
        }
    }
}

impl Drop for VideoStream {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // 待ち行列を空けて、スレッドが送るのを待っていれば抜けられるようにする
        while self.rx.try_recv().is_ok() {}
        drop(std::mem::replace(&mut self.rx, sync_channel(1).1));
        if let Some(h) = self.thread.take() {
            let _ = h.join();
        }
    }
}

fn decode_loop(path: PathBuf, track: VideoTrack, tw: u32, th: u32, tx: SyncSender<Result<Frame, String>>, stop: Arc<AtomicBool>) {
    if let Err(e) = decode_inner(&path, &track, tw, th, &tx, &stop) {
        let _ = tx.send(Err(e));
    }
}

fn decode_inner(path: &Path, track: &VideoTrack, tw: u32, th: u32, tx: &SyncSender<Result<Frame, String>>, stop: &AtomicBool)
                -> Result<(), String> {
    let mut f = File::open(path).map_err(|e| e.to_string())?;
    // B フレームの並べ替えを読み解き器に任せる（読み解くたびに押し出さない）
    let cfg = DecoderConfig::new().flush_after_decode(Flush::NoFlush);
    let mut dec = Decoder::with_api_config(OpenH264API::from_source(), cfg).map_err(|e| format!("H.264 の読み解き器を作れません: {e}"))?;
    // 出てくる絵は見せる順なので、見せる時刻を小さい順に当てる
    let mut pts: Vec<f64> = track.samples.iter().map(|s| s.pts).collect();
    pts.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mut k = 0usize;
    let _ = dec.decode(&track.header_annexb());
    let mut buf = vec![];
    let mut warned = false;
    let send = |yuv: &dyn Fn() -> Vec<u8>, k: &mut usize| -> bool {
        let t = pts.get(*k).copied().unwrap_or_else(|| pts.last().copied().unwrap_or(0.0) + 0.04 * (*k + 1 - pts.len()) as f64);
        *k += 1;
        tx.send(Ok(Frame { pts: t, rgba: yuv() })).is_ok()
    };
    for s in &track.samples {
        if stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        buf.resize(s.size as usize, 0);
        f.seek(SeekFrom::Start(s.offset)).map_err(|e| e.to_string())?;
        f.read_exact(&mut buf).map_err(|e| e.to_string())?;
        let nal = track.to_annexb(&buf);
        match dec.decode(&nal) {
            Ok(Some(yuv)) => {
                if !send(&|| yuv_to_rgba(&yuv, tw, th), &mut k) {
                    return Ok(());
                }
            }
            Ok(None) => {}
            Err(e) => {
                if !warned {
                    log::warn!(target: "movie", "絵を読み解けない所があります: {e}");
                    warned = true;
                }
            }
        }
    }
    if let Ok(rest) = dec.flush_remaining() {
        for yuv in rest {
            if stop.load(Ordering::Relaxed) || !send(&|| yuv_to_rgba(&yuv, tw, th), &mut k) {
                return Ok(());
            }
        }
    }
    Ok(())
}
