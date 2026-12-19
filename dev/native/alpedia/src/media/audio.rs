//! mp4 の音（AAC）を全部読み解いて、f32 の標本（チャンネルを交互）にする（symphonia）。

use std::fs::File;
use std::path::Path;

use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error as SymErr;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

/// 読み解いた音
pub struct Pcm {
    /// 標本（チャンネルを交互に並べた物）
    pub samples: Vec<f32>,
    pub channels: u16,
    pub rate: u32,
}

impl Pcm {
    /// 長さ（秒）
    pub fn duration(&self) -> f64 {
        self.samples.len() as f64 / self.channels.max(1) as f64 / self.rate.max(1) as f64
    }
}

/// ファイルの最初の音の流れを全部読み解く（音が無ければ Ok(None)）
pub fn decode_audio(path: &Path) -> Result<Option<Pcm>, String> {
    let file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let probed = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())
        .map_err(|e| format!("音の流れを読めません: {e}"))?;
    let mut format = probed.format;
    let Some(track) = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL && t.codec_params.sample_rate.is_some())
    else {
        return Ok(None);
    };
    let tid = track.id;
    let mut dec = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| format!("音を読み解けません: {e}"))?;
    let mut rate = track.codec_params.sample_rate.unwrap_or(48000);
    let mut channels = track.codec_params.channels.map(|c| c.count() as u16).unwrap_or(2);
    let mut out: Vec<f32> = vec![];
    let mut buf: Option<SampleBuffer<f32>> = None;
    loop {
        let pkt = match format.next_packet() {
            Ok(p) => p,
            Err(SymErr::IoError(_)) => break, // 終わり
            Err(SymErr::ResetRequired) => break,
            Err(e) => return Err(format!("音の流れを読めません: {e}")),
        };
        if pkt.track_id() != tid {
            continue;
        }
        match dec.decode(&pkt) {
            Ok(ab) => {
                let spec = *ab.spec();
                rate = spec.rate;
                channels = spec.channels.count() as u16;
                let need = ab.capacity() as u64;
                if buf.as_ref().map_or(true, |b| b.capacity() < need as usize * spec.channels.count()) {
                    buf = Some(SampleBuffer::<f32>::new(need, spec));
                }
                if let Some(b) = buf.as_mut() {
                    b.copy_interleaved_ref(ab);
                    out.extend_from_slice(b.samples());
                }
            }
            Err(SymErr::DecodeError(e)) => log::warn!(target: "movie", "音の 1 つを読み解けません（飛ばします）: {e}"),
            Err(e) => return Err(format!("音を読み解けません: {e}")),
        }
    }
    if out.is_empty() {
        return Ok(None);
    }
    Ok(Some(Pcm { samples: out, channels, rate }))
}
