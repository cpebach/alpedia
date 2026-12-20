//! メニューの口（`crate::client::menu::MenuHost`）の通信の分：LAN で公開中のワールドを探す・参加を始める。
//!
//! アプリを始める前に `crate::client::app::set_menu_host(alpedia::net::menuhost::make)` で入れる。
//! 参加の準備が済むと、アプリは `set_joined_opener` で入れた関数に `Box<dyn Any>`（中身は [`JoinResult`]）を渡す。
//!
//! [`JoinResult`]: crate::net::client::JoinResult

use super::client::{JoinCfg, Joiner};
use super::Browser;
use crate::client::menu::{self, LanBrowser, LanWorld, MenuHost};
use crate::client::ui::Screen;

/// LAN で公開中のワールドを探す係
pub struct NetLanBrowser {
    br: Browser,
}

impl NetLanBrowser {
    pub fn new(port: u16) -> NetLanBrowser {
        NetLanBrowser { br: Browser::new(port) }
    }
}

impl LanBrowser for NetLanBrowser {
    fn worlds(&mut self) -> Vec<LanWorld> {
        self.br.worlds(3.5).into_iter().map(|w| LanWorld { ip: w.ip, port: w.port, info: w.info }).collect()
    }
    fn error(&self) -> Option<String> {
        self.br.error().map(|s| s.to_string())
    }
    fn close(&mut self) {
        self.br.close();
    }
}

/// メニューの口（通信の分）。キー設定の画面などは、ほかの担当が `inner` に入れた口へ回す
pub struct NetMenuHost {
    pub inner: Option<Box<dyn MenuHost>>,
}

impl MenuHost for NetMenuHost {
    fn create_world(&mut self, name: &str, patch: &crate::util::Val, mods: &[String], planet: &str) -> Result<(), String> {
        match self.inner.as_mut() {
            Some(h) => h.create_world(name, patch, mods, planet),
            None => crate::core::newworld::create_world(name, mods, patch.as_object(), planet).map(|_| ()),
        }
    }
    fn lan_browser(&mut self) -> Option<Box<dyn LanBrowser>> {
        Some(Box::new(NetLanBrowser::new(super::DISCOVERY_PORT)))
    }
    fn join(&mut self, host: &str, port: u16, name: &str, password: &str) -> Result<Box<dyn menu::Joiner>, String> {
        let host = host.trim();
        if host.is_empty() {
            return Err("IP アドレスを入れてください".into());
        }
        Ok(Box::new(Joiner::start(JoinCfg::new(host, port, name, password))))
    }
    fn keys_panel(&mut self) -> Option<Box<dyn Screen<menu::MenuCtx>>> {
        self.inner.as_mut().and_then(|h| h.keys_panel()).or_else(|| Some(crate::client::panels::keys_panel_menu()))
    }
    fn default_port(&self) -> u16 {
        super::PORT
    }
}

/// `set_menu_host` に渡す関数
pub fn make() -> Box<dyn MenuHost> {
    Box::new(NetMenuHost { inner: None })
}
