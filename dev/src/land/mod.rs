//! 陸の暮らし：街道と町の歴史（region）・街と集落（city）・大都市圏と鉄道（megalopolis）・地形の名所の案内（places）。
//!
//! 前は MOD（city・megalopolis・earth）だった物。今は本体の一部で、どのワールドにもある：
//! [`crate::core::world::World`] が `city`・`mega`・`places` を持ち、読み込みのときに [`install`] で作る。
//! 読むときは `world.city()`・`world.mega()`、書くときは `world.city_mut()`・`world.mega_mut()`。
//! 1 ティックごとの処理・当たり判定・地図などは、レールやサバイバルと同じく `core::hooks` の口で呼ばれる。
//!
//! world.json の `"towns": false` のワールドには、街と大都市圏を作らない（自然だけの惑星。シナリオの舞台もこれ）。

pub mod city;
pub mod megalopolis;
pub mod places;
pub mod region;

use std::cell::RefCell;
use std::rc::Rc;

use crate::client::addon::{ClientAddon, ClientCx};
use crate::core::hooks::AddonRef;
use crate::core::world::World;
use crate::util::Dict;

/// 街と大都市圏を作るワールドか（world.json の "towns"。書いてなければ作る）
pub fn towns_on(settings: &Dict) -> bool {
    settings.get("towns").and_then(|v| v.as_bool()).unwrap_or(true)
}

/// ワールドに陸の仕組みを入れる（読み込みの始め、MOD の前）。名所 → 街 → 大都市圏 の順に動く（大都市圏は街を読む）
pub fn install(w: &mut World, towns: bool) {
    let mut list: Vec<AddonRef> = vec![Rc::new(RefCell::new(places::Places::new()))];
    if towns {
        let city = Rc::new(RefCell::new(city::CitySystem::new()));
        let mega = Rc::new(RefCell::new(megalopolis::MegaSystem::new()));
        w.city = Some(city.clone());
        w.mega = Some(mega.clone());
        list.push(city);
        list.push(mega);
    }
    w.addons.splice(0..0, list);
}

/// 画面側（街と大都市圏のあるワールドだけ）
pub fn client_parts(cx: &mut ClientCx<'_>) -> Vec<Box<dyn ClientAddon>> {
    let mut out: Vec<Box<dyn ClientAddon>> = vec![];
    if cx.play.world.city.is_some() {
        out.push(Box::new(city::client::CityClient::new(cx)));
    }
    if cx.play.world.mega.is_some() {
        out.push(Box::new(megalopolis::client::MegaClient::new(cx)));
    }
    out
}
