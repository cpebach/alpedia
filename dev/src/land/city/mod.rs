//! 街：地表と軌道上の街・暮らしと経済・政治と、その画面。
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
pub mod shopfront;
pub mod mine;
pub mod terraces;
pub mod stacked;
pub mod cliffside;
pub mod undercity;
pub mod system;
pub mod client;
pub mod ui;
pub mod views;

pub use system::CitySystem;
pub use types::City;
