//! 動画（mp4：H.264 の絵と AAC の音）を読む。物語のムービー（mods/story/movies/*.mp4）で使う。
//!
//! - 絵：mp4 の表を自分で読み（[`mp4`]）、openh264 で読み解いて RGBA にする（[`video::VideoStream`]。裏のスレッドで、
//!   数枚の待ち行列）。呼ぶ側は `frame_at(時刻)` で、その時刻までのいちばん新しい絵をもらい、テクスチャに送る。
//! - 音：symphonia で全部読み解いて f32 の標本にする（[`audio::decode_audio`]）。`Audio::load_pcm` で鳴らす。
//!
//! Python（PyAV）は使わない。

pub mod audio;
pub mod mp4;
pub mod video;

pub use audio::{decode_audio, Pcm};
pub use video::{Frame, VideoStream};
