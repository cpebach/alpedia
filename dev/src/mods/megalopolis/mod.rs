//! MOD「大都市圏（メガロポリス）」（前の mods/megalopolis/code）：東京やニューヨークのような大都市・大工業地帯と、
//! それをつなぐ複線の線路・時刻表どおりに走る電車・港どうしのフェリー。
//!
//! レールと車輪は本体の機能（core::rail）。この MOD の線路にも、プレイヤーの車輪のある乗り物が乗れる。

pub mod np;
pub mod plan;
pub mod transit;
pub mod curve;
pub mod network;
pub mod build;
pub mod pave;
pub mod trains;
pub mod district;
pub mod forms;
pub mod addon;
pub mod client;

pub use addon::MegaAddon;

use std::cell::RefCell;
use std::rc::Rc;

use crate::client::addon::{ClientAddon, ClientCx};
use crate::core::hooks::AddonRef;

pub fn world_addon() -> Result<AddonRef, String> {
    Ok(Rc::new(RefCell::new(MegaAddon::new())))
}

pub fn client_addon(cx: &mut ClientCx<'_>) -> Result<Box<dyn ClientAddon>, String> {
    Ok(Box::new(client::MegaClient::new(cx)))
}
