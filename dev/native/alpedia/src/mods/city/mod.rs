//! MOD「サイバーパンクの街」（city）：地表と軌道上の街・暮らしと経済・政治と、その画面（前の mods/city/code/*.py）。
//!
//! 取引・部屋の売買や賃貸は、サバイバルのワールドだけで使える。

pub mod util;
pub mod types;
pub mod cities;
pub mod citylife;
pub mod metro;
pub mod politics;
pub mod blockify;
pub mod settlements;
pub mod cliffside;
pub mod undercity;
pub mod addon;
pub mod client;
pub mod ui;
pub mod views;

pub use addon::CityAddon;
pub use types::City;

use std::cell::RefCell;
use std::rc::Rc;

use crate::client::addon::{ClientAddon, ClientCx};
use crate::core::hooks::AddonRef;

pub fn world_addon() -> Result<AddonRef, String> {
    Ok(Rc::new(RefCell::new(CityAddon::new())))
}

pub fn client_addon(cx: &mut ClientCx<'_>) -> Result<Box<dyn ClientAddon>, String> {
    Ok(Box::new(client::CityClient::new(cx)))
}
