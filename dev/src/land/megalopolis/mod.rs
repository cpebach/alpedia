//! 大都市圏：東京やニューヨークのような大都市・大工業地帯と、
//! それをつなぐ複線の線路・時刻表どおりに走る電車・港どうしのフェリー。
//!
//! レールと車輪は本体の機能（core::rail）。この線路にも、プレイヤーの車輪のある乗り物が乗れる。

pub mod np;
pub mod plan;
pub mod transit;
pub mod curve;
pub mod tier;
pub mod hybrid;
pub mod network;
pub mod build;
pub mod pave;
pub mod trains;
pub mod yard;
pub mod depot;
pub mod district;
pub mod forms;
pub mod under;
pub mod store;
pub mod system;
pub mod client;

pub use system::MegaSystem;
