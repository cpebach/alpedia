//! （仮）街の画面側 — 担当の分担で中身を書く

use crate::client::addon::{ClientAddon, ClientCx};

pub struct CityClient {}

impl CityClient {
    pub fn new(cx: &mut ClientCx<'_>) -> CityClient {
        let _ = cx;
        CityClient {}
    }
}

impl ClientAddon for CityClient {
    crate::client_any!();
    fn name(&self) -> &str {
        "city"
    }
}
