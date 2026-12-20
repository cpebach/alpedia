//! 音（rodio）：効果音（wav）と BGM（mp3 など）。もとの Python の alpedia_view.Audio。
//! 音の出口が無い PC でもエラーにせず、何も鳴らさないだけにする。

use std::io::Cursor;
use std::sync::Arc;
use std::time::Duration;

use rodio::{Decoder, OutputStream, OutputStreamHandle, Sink, Source};

struct Snd {
    data: Arc<[u8]>,
    pcm: Option<(Arc<Vec<f32>>, u16, u32)>,     // 読み解いた音（標本・チャンネル数・毎秒の標本数）
    sink: Option<Sink>,
    looping: bool,
    volume: f32,
    length: f64,
}

/// 音の係。作ったスレッドでだけ使う（Send ではない）。音の番号は load・load_bytes・load_pcm が返す
pub struct Audio {
    out: Option<(OutputStream, OutputStreamHandle)>,
    sounds: Vec<Snd>,
}

impl Default for Audio {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for Audio {
    fn drop(&mut self) {
        for s in &mut self.sounds {
            if let Some(k) = s.sink.take() {
                k.stop();
            }
        }
        // 音の出口は閉じずに残す（終わるときに閉じると、環境によっては止まることがある）
        if let Some(o) = self.out.take() {
            std::mem::forget(o);
        }
    }
}

impl Audio {
    /// 既定の音の出口を開く（無ければ鳴らさない係になる）
    pub fn new() -> Self {
        Audio { out: OutputStream::try_default().ok(), sounds: vec![] }
    }

    /// 音の出口があるか
    pub fn ok(&self) -> bool {
        self.out.is_some()
    }

    /// 音のファイルを読む。戻り値は音の番号（読めなければ None）
    pub fn load(&mut self, path: &str) -> Option<usize> {
        self.load_bytes(std::fs::read(path).ok()?)
    }

    /// 音のファイルの中身（wav・mp3・ogg など）から。戻り値は音の番号（読めなければ None）
    pub fn load_bytes(&mut self, data: Vec<u8>) -> Option<usize> {
        let data: Arc<[u8]> = data.into();
        let length = Decoder::new(Cursor::new(data.clone())).ok()?.total_duration().map(|t| t.as_secs_f64()).unwrap_or(0.0);
        self.sounds.push(Snd { data, pcm: None, sink: None, looping: false, volume: 1.0, length });
        Some(self.sounds.len() - 1)
    }

    /// 読み解いた音（f32、チャンネルを交互に並べた標本）から。動画の音など。戻り値は音の番号
    pub fn load_pcm(&mut self, samples: Vec<f32>, channels: u16, rate: u32) -> Option<usize> {
        if channels == 0 || rate == 0 {
            return None;
        }
        let length = samples.len() as f64 / channels as f64 / rate as f64;
        self.sounds.push(Snd { data: Arc::from(Vec::new()), pcm: Some((Arc::new(samples), channels, rate)), sink: None,
                               looping: false, volume: 1.0, length });
        Some(self.sounds.len() - 1)
    }

    /// 鳴らす（鳴っていれば最初から）。start：始める秒（もとの既定値は 0）
    pub fn play(&mut self, id: usize, start: f64) {
        let handle = match &self.out {
            Some((_, h)) => h,
            None => return,
        };
        let Some(s) = self.sounds.get_mut(id) else { return };
        if let Some(old) = s.sink.take() {
            old.stop();
        }
        let Ok(sink) = Sink::try_new(handle) else { return };
        sink.set_volume(s.volume);
        // 始める秒は読み飛ばす（mp3 の seek は環境によって止まるので使わない）
        let skip = Duration::from_secs_f64(start.max(0.0));
        if let Some((pcm, ch, rate)) = &s.pcm {
            let src = rodio::buffer::SamplesBuffer::new(*ch, *rate, pcm.as_ref().clone()).skip_duration(skip);
            if s.looping {
                sink.append(src.repeat_infinite());
            } else {
                sink.append(src);
            }
            s.sink = Some(sink);
            return;
        }
        if s.data.is_empty() {
            return; // 捨てた音（unload）
        }
        let cur = Cursor::new(s.data.clone());
        if s.looping {
            match Decoder::new_looped(cur) {
                Ok(d) => sink.append(d.skip_duration(skip)),
                Err(_) => return,
            }
        } else {
            match Decoder::new(cur) {
                Ok(d) => sink.append(d.skip_duration(skip)),
                Err(_) => return,
            }
        }
        s.sink = Some(sink);
    }

    pub fn stop(&mut self, id: usize) {
        if let Some(s) = self.sounds.get_mut(id) {
            if let Some(k) = s.sink.take() {
                k.stop();
            }
        }
    }

    /// 鳴っているか
    pub fn playing(&self, id: usize) -> bool {
        self.sounds.get(id).and_then(|s| s.sink.as_ref()).map(|k| !k.empty()).unwrap_or(false)
    }

    /// 音量（0〜4）
    pub fn set_volume(&mut self, id: usize, v: f32) {
        if let Some(s) = self.sounds.get_mut(id) {
            s.volume = v.clamp(0.0, 4.0);
            if let Some(k) = &s.sink {
                k.set_volume(s.volume);
            }
        }
    }

    /// くり返すか（次の play から効く）
    pub fn set_loop(&mut self, id: usize, on: bool) {
        if let Some(s) = self.sounds.get_mut(id) {
            s.looping = on;
        }
    }

    /// 長さ（秒、わからなければ 0）
    pub fn length(&self, id: usize) -> f64 {
        self.sounds.get(id).map(|s| s.length).unwrap_or(0.0)
    }

    /// 音を捨てる（BGM を替えたとき）
    pub fn unload(&mut self, id: usize) {
        if let Some(s) = self.sounds.get_mut(id) {
            if let Some(k) = s.sink.take() {
                k.stop();
            }
            s.data = Arc::from(Vec::new());
            s.pcm = None;
        }
    }
}
