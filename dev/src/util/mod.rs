//! 小さな道具：値（JSON の形の動的な値）、パス、設定、ログ、Python と同じ並びを出す乱数。
pub mod val;
pub mod paths;
pub mod config;
pub mod log;
pub mod rng;
pub mod v3;
pub mod clipboard;
pub mod bg;
pub mod clock;

pub use val::{Val, ValExt, Dict};
