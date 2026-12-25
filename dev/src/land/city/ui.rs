//! 街の画面：取引（商人）・部屋の売買と賃貸（不動産屋）・百貨店・収納箱・マップ（訪れた都市と助言）。
//! 閉じるボタンで閉じる（Esc では閉じない）。街の状態を変える操作は `world.call_addon("city", …)`（マルチプレイではホストでも行う）。

use std::time::Instant;

use serde_json::json;

use crate::client::addon::PlayCtx;
use crate::client::panels::w::{dim, rgb, ub, ut, GREY};
use crate::client::gfx::Rgba;
use crate::client::ui::{Act, Builder, Cx, Screen};
use crate::core::hooks::AddonRef;
use crate::core::world::World;
use crate::util::v3::{self, V3};
use crate::util::{Val, ValExt};

use super::system::CitySystem;
use super::types::City;
use super::{citylife, metro, politics};

const YELLOW: Rgba = [1.0, 0.92, 0.016, 1.0];
const GOLD: Rgba = [1.0, 0.85, 0.3, 1.0];

/// 街の拡張を、World とは別に借りられるように取り出す
pub fn city_rc(w: &World) -> Option<AddonRef> {
    w.city.clone().map(|c| c as AddonRef)
}

/// 街の拡張を読みながら World も触る
pub fn with_city<R>(w: &mut World, f: impl FnOnce(&mut World, &CitySystem) -> R) -> Option<R> {
    let rc = city_rc(w)?;
    let b = rc.try_borrow().ok()?;
    let ca = b.as_any().downcast_ref::<CitySystem>()?;
    Some(f(w, ca))
}

fn city_by_id<'a>(ca: &'a CitySystem, id: &str) -> Option<&'a City> {
    ca.index(id).map(|i| &ca.cities.cities[i])
}

fn bld_state(c: &City, b: i64) -> i64 {
    if b < 0 {
        return 0;
    }
    c.state.as_ref().and_then(|s| s.get(b as usize)).copied().unwrap_or(0)
}

/// 操作の結果の文（空でなければ知らせに出す）
pub(crate) fn result_text(v: Option<Val>) -> String {
    v.and_then(|x| x.as_str().map(|s| s.to_string())).unwrap_or_default()
}

/// 枠（背景・題・説明・知らせ・閉じる）
pub(crate) fn frame(b: &mut Builder<'_>, title: &str, sub: &str, status: &str) {
    dim(b, 0.55);
    b.panel(0.0, 0.0, 1.5, 0.9, rgb(0.07, 0.08, 0.11));
    ut(b, title, -0.72, 0.42, 1.25, (-0.5, 0.5), rgb(1.0, 1.0, 1.0));
    ut(b, sub, -0.72, 0.36, 0.72, (-0.5, 0.5), GREY);
    ut(b, status, -0.72, -0.37, 0.75, (-0.5, 0.5), YELLOW);
}

pub(crate) fn tx(b: &mut Builder<'_>, s: &str, x: f64, y: f64, scale: f64, c: Rgba) {
    ut(b, s, x, y, scale, (-0.5, 0.0), c);
}

const WHITE: Rgba = [1.0, 1.0, 1.0, 1.0];
const BTN: Rgba = [0.22, 0.32, 0.45, 1.0];

/// ページの送り：「前へ 1/3 次へ」。n ページ中の p ページ目（1 ページだけなら何も出さない）
fn pages<S: 'static>(b: &mut Builder<'_>, p: usize, n: usize, y: f64, set: fn(&mut S, usize)) {
    if n < 2 {
        return;
    }
    tx(b, &format!("{}/{n}", p + 1), 0.24, y, 0.7, GREY);
    for (lab, x, to) in [("前へ", 0.17, (p + n - 1) % n), ("次へ", 0.36, (p + 1) % n)] {
        ub(b, lab, x, y, 0.1, 0.04, BTN, 0.65, Act::on(move |s: &mut S, cx: &mut Cx<'_, PlayCtx>| {
            set(s, to);
            cx.rebuild();
        }));
    }
}

/// 街の操作をして、結果を知らせに出す
fn run(cx: &mut Cx<'_, PlayCtx>, status: &mut String, path: &str, args: &[Val]) {
    let msg = result_text(cx.app.world.call_addon("city", path, args));
    if !msg.is_empty() {
        *status = msg.clone();
        cx.app.world.message(&msg);
    }
    cx.rebuild();
}

macro_rules! close_btn {
    ($b:expr, $t:ty) => {
        ub($b, "閉じる", 0.62, -0.39, 0.16, 0.04, rgb(0.3, 0.3, 0.33), 0.65, Act::on(|_: &mut $t, cx: &mut Cx<'_, PlayCtx>| cx.close()));
    };
}

// ---------------------------------------------------------------------------
// 取引
// ---------------------------------------------------------------------------

/// 商人との取引。買値＝店から買う値段、売値＝店に売る値段（1 単位あたり）
pub struct TradePanel {
    pub city: String,
    pub npc: usize,
    status: String,
    page: usize,
}

impl TradePanel {
    pub fn new(city: &str, npc: usize) -> TradePanel {
        TradePanel { city: city.into(), npc, status: String::new(), page: 0 }
    }
}

impl Screen<PlayCtx> for TradePanel {
    fn build(&mut self, b: &mut Builder<'_>, app: &mut PlayCtx) {
        let w = &mut app.world;
        let cid = self.city.clone();
        let npc = self.npc;
        let status = self.status.clone();
        with_city(w, |w, ca| {
            let Some(c) = city_by_id(ca, &cid) else { return };
            let info = citylife::region_info(c);
            let nname = c.npcs.get(npc).map_or("", |n| n.name.as_str());
            frame(b, &format!("{nname}（商人）  {}", c.name), &format!("{}：{}", info.name, info.note), &status);
            let reg = w.registry.clone();
            let inv = &w.player().inventory;
            let mut y = 0.28;
            tx(b, "品物", -0.7, y, 0.7, GREY);
            tx(b, "手持ち", -0.42, y, 0.7, GREY);
            tx(b, "買値", -0.27, y, 0.7, GREY);
            tx(b, "売値", -0.15, y, 0.7, GREY);
            const ROWS: usize = 9;
            let prices = citylife::prices_of(c);
            pages::<TradePanel>(b, self.page, prices.len().div_ceil(ROWS), -0.39, |s, p| s.page = p);
            for (res, (buy, sell)) in prices.into_iter().skip(self.page * ROWS).take(ROWS) {
                y -= 0.058;
                let have = inv.get(&res).copied().unwrap_or(0.0);
                tx(b, &reg.res_name(&res), -0.7, y, 0.7, WHITE);
                tx(b, &format!("{have:.0}"), -0.42, y, 0.7, WHITE);
                tx(b, &format!("{buy:.2}"), -0.27, y, 0.7, rgb(1.0, 0.75, 0.6));
                tx(b, &format!("{sell:.2}"), -0.15, y, 0.7, rgb(0.6, 1.0, 0.7));
                let btns: [(&str, &str, f64, Rgba); 5] = [("買う 1", "economy.buy", 1.0, BTN), ("買う 10", "economy.buy", 10.0, BTN),
                    ("売る 1", "economy.sell", 1.0, rgb(0.2, 0.45, 0.3)), ("売る 10", "economy.sell", 10.0, rgb(0.2, 0.45, 0.3)),
                    ("全部売る", "economy.sell", -1.0, rgb(0.25, 0.5, 0.35))];
                let mut x = 0.0;
                for (lab, path, amt, col) in btns {
                    let (r, cid2) = (res.clone(), cid.clone());
                    let wdt = if lab == "全部売る" { 0.12 } else { 0.1 };
                    ub(b, lab, x + 0.05, y, wdt, 0.04, col, 0.65, Act::on(move |p: &mut TradePanel, cx: &mut Cx<'_, PlayCtx>| {
                        let a = if amt < 0.0 { cx.app.world.player().inventory.get(&r).copied().unwrap_or(0.0) } else { amt };
                        run(cx, &mut p.status, path, &[json!(cid2), json!(r), json!(a)]);
                    }));
                    x += 0.115;
                }
            }
            tx(b, &format!("所持金  {:.1} クレジット", citylife::credits(w)), -0.7, y - 0.065, 0.85, GOLD);
            tx(b, "値段は1単位あたり。街の地域ごとに違います（軌道都市では燃料がとても高い など）。", -0.7, y - 0.105, 0.6, GREY);
        });
        close_btn!(b, TradePanel);
    }
}

// ---------------------------------------------------------------------------
// 不動産屋
// ---------------------------------------------------------------------------

/// 部屋の売買・賃貸。大都市（metro）の不動産屋は、駅近・高層階の部屋と、収益物件（工場・鉱山・農場）も扱う
pub struct EstatePanel {
    pub city: String,
    pub npc: usize,
    tab: &'static str,
    page: usize,
    status: String,
}

const PAGE: usize = 8;

impl EstatePanel {
    pub fn new(city: &str, npc: usize) -> EstatePanel {
        EstatePanel { city: city.into(), npc, tab: "rooms", page: 0, status: String::new() }
    }
}

fn pager<T: 'static>(b: &mut Builder<'_>, n: usize, page: usize, y: f64, set: fn(&mut T, usize)) {
    let pages = n.div_ceil(PAGE).max(1);
    if pages <= 1 {
        return;
    }
    tx(b, &format!("{} / {}", page + 1, pages), 0.43, y, 0.6, GREY);
    if page > 0 {
        ub(b, "◀ 前", 0.33, y, 0.1, 0.04, BTN, 0.65, Act::on(move |p: &mut T, cx: &mut Cx<'_, PlayCtx>| {
            set(p, page - 1);
            cx.rebuild();
        }));
    }
    if page + 1 < pages {
        ub(b, "次 ▶", 0.6, y, 0.1, 0.04, BTN, 0.65, Act::on(move |p: &mut T, cx: &mut Cx<'_, PlayCtx>| {
            set(p, page + 1);
            cx.rebuild();
        }));
    }
}

impl Screen<PlayCtx> for EstatePanel {
    fn build(&mut self, b: &mut Builder<'_>, app: &mut PlayCtx) {
        let w = &mut app.world;
        let cid = self.city.clone();
        let (npc, tab, page, status) = (self.npc, self.tab, self.page, self.status.clone());
        with_city(w, |w, ca| {
            let Some(c) = city_by_id(ca, &cid) else { return };
            let is_metro = c.stype == "metro";
            let nname = c.npcs.get(npc).map_or("", |n| n.name.as_str());
            let sub = format!("部屋には収納箱とベッドがあります。ベッドで休むとそこが自宅に（M キーで目印）。借りると {:.0} 分（ゲーム内の時間）使えます。",
                              citylife::RENT_SECONDS / 60.0);
            frame(b, &format!("{nname}（不動産屋）  {}", c.name), &sub, &status);
            let reg = w.registry.clone();
            let mut y = 0.29;
            if is_metro {
                for (k, (t, lab)) in [("rooms", "部屋"), ("props", "収益物件（工場・鉱山・農場）")].into_iter().enumerate() {
                    let col = if t == tab { rgb(0.3, 0.45, 0.65) } else { rgb(0.18, 0.2, 0.26) };
                    ub(b, lab, -0.6 + k as f64 * 0.3, y, if k > 0 { 0.28 } else { 0.2 }, 0.04, col, 0.65,
                       Act::on(move |p: &mut EstatePanel, cx: &mut Cx<'_, PlayCtx>| {
                           if p.tab != t {
                               p.tab = t;
                               p.page = 0;
                           }
                           cx.rebuild();
                       }));
                }
                y -= 0.065;
            }
            if tab == "props" {
                let mut props = metro::properties(&ca.cities);
                let owned = |pid: &str| citylife::eco_ro(w).and_then(|e| e.get("props")).and_then(|p| p.get(pid)).is_some();
                props.sort_by(|a, bb| {
                    let ka = (!owned(&a.id), a.kind != "factory", v3::norm(v3::sub(ca.cities.cities[a.city].x, c.x)));
                    let kb = (!owned(&bb.id), bb.kind != "factory", v3::norm(v3::sub(ca.cities.cities[bb.city].x, c.x)));
                    ka.partial_cmp(&kb).unwrap_or(std::cmp::Ordering::Equal)
                });
                if props.is_empty() {
                    tx(b, "買える物件がありません", -0.7, y, 0.7, WHITE);
                }
                for p in props.iter().skip(page * PAGE).take(PAGE) {
                    let pc = &ca.cities.cities[p.city];
                    let dist = v3::norm(v3::sub(pc.x, c.x));
                    let wh = if pc.host == c.host { format!("{:.1} km", dist / 1000.0) } else { w.planets.get(pc.host).map_or(String::new(), |x| x.name.clone()) };
                    let out = metro::prop_output(&ca.cities, p);
                    tx(b, &p.name, -0.7, y, 0.62, WHITE);
                    tx(b, &wh, -0.33, y, 0.58, GREY);
                    tx(b, &format!("{:.0} 分ごと {}", metro::PROP_PERIOD / 60.0, reg.res_text(out.iter(), "・")), -0.22, y, 0.55, rgb(0.6, 1.0, 0.7));
                    if owned(&p.id) {
                        tx(b, "あなたの物件", 0.45, y, 0.6, GOLD);
                    } else if pc.fallen {
                        tx(b, "（滅びた）", 0.45, y, 0.6, GREY);
                    } else {
                        let pid = p.id.clone();
                        ub(b, &format!("買う {:.0}", p.price), 0.53, y, 0.17, 0.04, rgb(0.25, 0.5, 0.35), 0.65,
                           Act::on(move |pp: &mut EstatePanel, cx: &mut Cx<'_, PlayCtx>| run(cx, &mut pp.status, "economy.buy_property", &[json!(pid)])));
                    }
                    y -= 0.06;
                }
                pages::<EstatePanel>(b, props.len(), page, y, |p, k| p.page = k);
                tx(b, "持っている物件の収入は、遊んでいる間に手持ちへ届きます（滅びた場所からは届きません）。", -0.7, y - 0.055, 0.55, GREY);
                y -= 0.06;
            } else {
                if c.homes.is_empty() {
                    tx(b, "この街には部屋がありません", -0.7, y, 0.7, WHITE);
                }
                for h in c.homes.iter().skip(page * PAGE).take(PAGE) {
                    let usable = bld_state(c, h.bld) < 2;
                    let st = citylife::home_status(w, &h.id);
                    let txt = if !usable {
                        "（建物が壊れていて使えません）".to_string()
                    } else {
                        match st {
                            Some("own") => "あなたの部屋".into(),
                            Some("rent") => format!("借りている（残り {:.0} 分）", citylife::rent_left(w, &h.id) / 60.0),
                            Some("expired") => "借りていた（期限切れ・荷物は預かり中）".into(),
                            _ => "空き".into(),
                        }
                    };
                    let grade = citylife::grade(&h.grade).1;
                    tx(b, &h.name, -0.7, y, 0.65, WHITE);
                    if !grade.is_empty() {
                        tx(b, grade, -0.3, y, 0.6, rgb(1.0, 0.8, 0.4));
                    }
                    tx(b, &txt, -0.15, y, 0.6, GREY);
                    if usable && st != Some("own") {
                        let (h1, h2) = (h.id.clone(), h.id.clone());
                        ub(b, &format!("買う {:.0}", citylife::home_price(c, h)), 0.36, y, 0.15, 0.04, rgb(0.25, 0.5, 0.35), 0.65,
                           Act::on(move |p: &mut EstatePanel, cx: &mut Cx<'_, PlayCtx>| run(cx, &mut p.status, "economy.buy_home", &[json!(h1)])));
                        let lab = format!("{}{:.0}", if st == Some("rent") { "延長 " } else { "借りる " }, citylife::rent_price(c, h));
                        ub(b, &lab, 0.53, y, 0.15, 0.04, BTN, 0.65,
                           Act::on(move |p: &mut EstatePanel, cx: &mut Cx<'_, PlayCtx>| run(cx, &mut p.status, "economy.rent_home", &[json!(h2)])));
                    }
                    y -= 0.06;
                }
                pages::<EstatePanel>(b, c.homes.len(), page, y, |p, k| p.page = k);
                if is_metro {
                    tx(b, "駅近：駅のそば。高層階：街でいちばん高いビルの上の方の階（ビルの 1 階のロビーのエレベーターで上がる）。", -0.7, y - 0.055, 0.55, GREY);
                    y -= 0.04;
                }
                y -= 0.02;
            }
            tx(b, &format!("所持金  {:.1} クレジット", citylife::credits(w)), -0.7, y - 0.03, 0.85, GOLD);
            let esc: Vec<(String, f64)> = citylife::eco_ro(w)
                .and_then(|e| e.get("escrow"))
                .and_then(|v| v.as_object())
                .map(|o| o.iter().filter_map(|(k, v)| Some((k.clone(), v.as_f64()?))).collect())
                .unwrap_or_default();
            if !esc.is_empty() && tab == "rooms" {
                let txt = reg.res_text(esc.iter().map(|(k, v)| (k, v)), "・");
                tx(b, &format!("預かり品（滅びた街の部屋の収納箱から）：{txt}"), -0.7, y - 0.085, 0.62, GREY);
                ub(b, "預かり品を受け取る", 0.35, y - 0.085, 0.24, 0.04, rgb(0.25, 0.5, 0.35), 0.65,
                   Act::on(|p: &mut EstatePanel, cx: &mut Cx<'_, PlayCtx>| run(cx, &mut p.status, "economy.claim_escrow", &[])));
            }
        });
        close_btn!(b, EstatePanel);
    }
}

// ---------------------------------------------------------------------------
// 百貨店
// ---------------------------------------------------------------------------

/// 百貨店：ふだんは商人より高いが、ときどき大きく値下げする（うわさは町の情報通から）
pub struct DeptPanel {
    pub city: String,
    pub npc: usize,
    status: String,
    sale: Option<Vec<(String, u64)>>,
    t: Instant,
}

impl DeptPanel {
    pub fn new(city: &str, npc: usize) -> DeptPanel {
        DeptPanel { city: city.into(), npc, status: String::new(), sale: None, t: Instant::now() }
    }
    fn sale_key(w: &mut World, cid: &str) -> Option<Vec<(String, u64)>> {
        let t = w.time;
        with_city(w, |_, ca| city_by_id(ca, cid).map(|c| metro::sale_now(c, t).into_iter().map(|(k, v)| (k, v.to_bits())).collect())).flatten()
    }
}

impl Screen<PlayCtx> for DeptPanel {
    fn build(&mut self, b: &mut Builder<'_>, app: &mut PlayCtx) {
        let w = &mut app.world;
        let cid = self.city.clone();
        self.sale = Self::sale_key(w, &cid);
        let (npc, status) = (self.npc, self.status.clone());
        let t = w.time;
        with_city(w, |w, ca| {
            let Some(c) = city_by_id(ca, &cid) else { return };
            let nname = c.npcs.get(npc).map_or("", |n| n.name.as_str());
            frame(b, &format!("{} 百貨店  （{nname}）", c.name),
                  "どの品もすぐに買えます。ふだんは少し高め。ときどき大きな値下げがあります（町の人のうわさを聞いてみて）。", &status);
            let reg = w.registry.clone();
            let inv = &w.player().inventory;
            let mut y = 0.28;
            tx(b, "品物", -0.7, y, 0.7, GREY);
            tx(b, "手持ち", -0.42, y, 0.7, GREY);
            tx(b, "値段（1単位）", -0.27, y, 0.7, GREY);
            for (res, (price, off, normal)) in metro::dept_prices(c, t) {
                y -= 0.055;
                tx(b, &reg.res_name(&res), -0.7, y, 0.7, WHITE);
                tx(b, &format!("{:.0}", inv.get(&res).copied().unwrap_or(0.0)), -0.42, y, 0.7, WHITE);
                if off > 0.0 {
                    tx(b, &format!("{price:.2}"), -0.27, y, 0.7, rgb(1.0, 0.35, 0.45));
                    tx(b, &format!("（{}割引・ふだん {normal:.2}）", (off * 10.0).round() as i64), -0.17, y, 0.58, rgb(1.0, 0.6, 0.6));
                } else {
                    tx(b, &format!("{price:.2}"), -0.27, y, 0.7, rgb(1.0, 0.75, 0.6));
                }
                let mut x = 0.2;
                for amt in [1.0, 10.0, 100.0] {
                    let (r, cid2) = (res.clone(), cid.clone());
                    ub(b, &format!("買う {amt:.0}"), x + 0.05, y, 0.1, 0.04, BTN, 0.65, Act::on(move |p: &mut DeptPanel, cx: &mut Cx<'_, PlayCtx>| {
                        run(cx, &mut p.status, "economy.dept_buy", &[json!(cid2), json!(r), json!(amt)])
                    }));
                    x += 0.115;
                }
            }
            tx(b, &format!("所持金  {:.1} クレジット", citylife::credits(w)), -0.7, y - 0.07, 0.85, GOLD);
            tx(b, "品物を売るときは、商人へ。", -0.7, y - 0.11, 0.6, GREY);
        });
        close_btn!(b, DeptPanel);
    }

    /// 値下げが始まった・終わったら描き直す
    fn update(&mut self, cx: &mut Cx<'_, PlayCtx>, _dt: f64) {
        if self.t.elapsed().as_secs_f64() > 1.0 {
            self.t = Instant::now();
            if Self::sale_key(&mut cx.app.world, &self.city) != self.sale {
                cx.rebuild();
            }
        }
    }
}

// ---------------------------------------------------------------------------
// 収納箱
// ---------------------------------------------------------------------------

pub struct StoragePanel {
    pub city: String,
    pub home: String,
    status: String,
    page: usize,
}

impl StoragePanel {
    pub fn new(city: &str, home: &str) -> StoragePanel {
        StoragePanel { city: city.into(), home: home.into(), status: String::new(), page: 0 }
    }
}

impl Screen<PlayCtx> for StoragePanel {
    fn build(&mut self, b: &mut Builder<'_>, app: &mut PlayCtx) {
        let w = &mut app.world;
        let hname = with_city(w, |_, ca| ca.find_home(&self.home).map(|(ci, hi)| ca.cities.cities[ci].homes[hi].name.clone())).flatten().unwrap_or_default();
        frame(b, &format!("収納箱  {hname}"), "手持ちの資源を預けたり、引き出したりできます（クレジットも預けられます）。", &self.status);
        let reg = w.registry.clone();
        let inv = w.player().inventory.clone();
        let bx = citylife::storage_of(w, &self.home);
        let mut keys: Vec<String> = inv.iter().filter(|(_, v)| **v > 0.0).map(|(k, _)| k.clone()).chain(bx.iter().filter(|(_, v)| **v > 0.0).map(|(k, _)| k.clone())).collect();
        keys.sort();
        keys.dedup();
        let mut y = 0.28;
        tx(b, "資源", -0.7, y, 0.7, GREY);
        tx(b, "手持ち", -0.45, y, 0.7, GREY);
        tx(b, "箱の中", -0.3, y, 0.7, GREY);
        if keys.is_empty() {
            tx(b, "手持ちも箱の中も空です", -0.7, y - 0.07, 0.7, WHITE);
        }
        const ROWS: usize = 9;
        let n = keys.len().div_ceil(ROWS);
        let page = self.page.min(n.saturating_sub(1));
        pages::<StoragePanel>(b, page, n, -0.39, |s, p| s.page = p);
        for k in keys.iter().skip(page * ROWS).take(ROWS) {
            y -= 0.065;
            tx(b, &reg.res_name(k), -0.7, y, 0.7, WHITE);
            tx(b, &format!("{:.0}", inv.get(k).copied().unwrap_or(0.0)), -0.45, y, 0.7, WHITE);
            tx(b, &format!("{:.0}", bx.get(k).copied().unwrap_or(0.0)), -0.3, y, 0.7, WHITE);
            let mut x = -0.12;
            for (lab, amt) in [("預ける 10", 10.0), ("全部預ける", 1e12), ("出す 10", -10.0), ("全部出す", -1e12)] {
                let (kk, hid) = (k.clone(), self.home.clone());
                let col = if amt > 0.0 { rgb(0.25, 0.4, 0.3) } else { BTN };
                ub(b, lab, x + 0.06, y, 0.13, 0.04, col, 0.65, Act::on(move |_: &mut StoragePanel, cx: &mut Cx<'_, PlayCtx>| {
                    cx.app.world.call_addon("city", "economy.store", &[json!(hid), json!(kk), json!(amt)]);
                    cx.rebuild();
                }));
                x += 0.145;
            }
        }
        close_btn!(b, StoragePanel);
    }
}

// ---------------------------------------------------------------------------
// マップ（訪れた都市）と都市への助言
// ---------------------------------------------------------------------------

fn region_col(r: &str) -> Rgba {
    match r {
        "coast" => rgb(0.3, 0.7, 1.0),
        "volcano" => rgb(1.0, 0.45, 0.2),
        "orbit" => rgb(0.85, 0.45, 1.0),
        "frontier" => rgb(0.6, 1.0, 0.6),
        _ => rgb(0.75, 0.75, 0.8),
    }
}

const MX0: f64 = -0.74;
const MX1: f64 = 0.02;
const MY0: f64 = -0.14;
const MY1: f64 = 0.26;

/// 訪れた都市の地図。天体ごとに経度・緯度で並べる（軌道都市は今いる真下の位置）。
/// 都市を選ぶと、ようす（緊張・計画・防御）と、助言のボタンが出る
pub struct MapPanel {
    pub planet: Option<usize>,
    pub sel: Option<String>,
    status: String,
    t: Instant,
}

impl MapPanel {
    pub fn new(w: &World) -> MapPanel {
        MapPanel { planet: w.nearest_planet(w.player().pos), sel: None, status: String::new(), t: Instant::now() }
    }

    fn xy(pc: V3, p: V3) -> (f64, f64) {
        let d = v3::unit(v3::sub(p, pc));
        let lon = d[2].atan2(d[0]);
        let lat = d[1].clamp(-1.0, 1.0).asin();
        let x = MX0 + (lon + std::f64::consts::PI) / (2.0 * std::f64::consts::PI) * (MX1 - MX0);
        let y = (MY0 + MY1) / 2.0 + lat / std::f64::consts::PI * (MY1 - MY0);
        (x, y)
    }
}

impl Screen<PlayCtx> for MapPanel {
    fn build(&mut self, b: &mut Builder<'_>, app: &mut PlayCtx) {
        let w = &mut app.world;
        frame(b, "マップ（訪れた都市）",
              &format!("都市を選ぶと、通信で助言できます（通信費 {:.0} クレジット・同じ都市へは {:.0} 分あける）。閉じる：閉じるボタン",
                       politics::ADVICE_FEE, politics::ADVICE_WAIT / 60.0), &self.status);
        let (planet, sel) = (self.planet, self.sel.clone());
        with_city(w, |w, ca| {
            let cm = &ca.cities;
            let visited: Vec<usize> = (0..cm.cities.len()).filter(|&k| politics::visited(w, &cm.cities[k].id)).collect();
            let mut bodies: Vec<usize> = vec![];
            for &k in &visited {
                let h = cm.cities[k].host;
                if !bodies.contains(&h) {
                    bodies.push(h);
                }
            }
            if let Some(p) = planet {
                if !bodies.contains(&p) {
                    bodies.insert(0, p);
                }
            }
            // 天体のタブ
            for (k, &pi) in bodies.iter().take(6).enumerate() {
                let col = if Some(pi) == planet { rgb(0.3, 0.45, 0.65) } else { rgb(0.18, 0.2, 0.26) };
                let name = w.planets.get(pi).map_or(String::new(), |p| p.name.clone());
                ub(b, &name, -0.66 + k as f64 * 0.15, 0.3, 0.14, 0.04, col, 0.65, Act::on(move |p: &mut MapPanel, cx: &mut Cx<'_, PlayCtx>| {
                    p.planet = Some(pi);
                    cx.rebuild();
                }));
            }
            let (cxm, cym) = ((MX0 + MX1) / 2.0, (MY0 + MY1) / 2.0);
            let base = planet.and_then(|pi| w.planets.get(pi)).map_or([0.2, 0.2, 0.25], |p| {
                let c = p.defn.list("color");
                [0, 1, 2].map(|i| c.get(i).and_then(|v| v.as_f64()).unwrap_or([0.3, 0.4, 0.3][i]))
            });
            b.panel(cxm, cym, MX1 - MX0, MY1 - MY0, rgb((base[0] * 0.45 + 0.04) as f32, (base[1] * 0.45 + 0.04) as f32, (base[2] * 0.45 + 0.04) as f32));
            for gx in 1..4 {
                b.panel(MX0 + (MX1 - MX0) * gx as f64 / 4.0, cym, 0.002, MY1 - MY0, [1.0, 1.0, 1.0, 0.12]); // 経線
            }
            b.panel(cxm, cym, MX1 - MX0, 0.002, [1.0, 1.0, 1.0, 0.12]);
            let Some(pi) = planet else { return };
            let pc = w.planets[pi].center;
            for &k in &visited {
                let c = &cm.cities[k];
                if c.host != pi {
                    continue;
                }
                let (x, y) = Self::xy(pc, c.x);
                let s = Val::Object(politics::st(w, &c.id).clone());
                let plan = s.get("plan").map_or(false, |p| !p.is_null());
                let col = if c.fallen { rgb(0.4, 0.4, 0.42) } else { region_col(&c.region) };
                let size = if sel.as_deref() == Some(c.id.as_str()) { 0.026 } else { 0.018 };
                if plan && !c.fallen {
                    b.panel(x, y, size * 1.9, size * 1.9, rgb(1.0, 0.15, 0.15));
                }
                let id = c.id.clone();
                ub(b, "", x, y, size, size, col, 0.5, Act::on(move |p: &mut MapPanel, cx: &mut Cx<'_, PlayCtx>| {
                    p.sel = Some(id.clone());
                    cx.rebuild();
                }));
                let label = format!("{}{}{}{}", c.name, if c.stype == "mine" { format!("（{}）", citylife::ore_name(citylife::mine_ore(c))) } else { String::new() }, if c.fallen { "（廃墟）" } else { "" }, if plan && !c.fallen { "  !" } else { "" });
                ut(b, &label, x + 0.016, y, 0.5, (-0.5, 0.0), if plan { rgb(1.0, 0.5, 0.5) } else { GREY });
            }
            // プレイヤー
            let p = w.player().pos;
            if w.nearest_planet(p) == Some(pi) {
                let (x, y) = Self::xy(pc, p);
                b.panel(x, y, 0.012, 0.012, WHITE);
                ut(b, "現在地", x, y - 0.018, 0.45, (0.0, 0.5), WHITE);
            }
            // 凡例
            let y0 = MY0 - 0.035;
            for (k, (rg, nm)) in [("plain", "平地"), ("coast", "海辺"), ("volcano", "火山"), ("orbit", "軌道"), ("frontier", "辺境")].into_iter().enumerate() {
                b.panel(MX0 + 0.01 + k as f64 * 0.12, y0, 0.014, 0.014, region_col(rg));
                ut(b, nm, MX0 + 0.025 + k as f64 * 0.12, y0, 0.5, (-0.5, 0.0), GREY);
            }
            ut(b, "赤い枠＝征服・攻撃を計画中", MX0 + 0.62, y0, 0.45, (-0.5, 0.0), rgb(1.0, 0.5, 0.5));
            // 横の欄：ニュースと選んだ都市
            let x0 = 0.08;
            let t = w.time;
            let news = politics::news(w);
            let lines: Vec<String> = news.iter().rev().take(5).map(|(tt, txt)| format!("{:4.0} 分前  {txt}", (t - tt) / 60.0)).collect();
            let body = if lines.is_empty() { "（まだありません）".to_string() } else { lines.join("\n") };
            ut(b, &format!("ニュース\n{body}"), -0.72, -0.2, 0.55, (-0.5, 0.5), GREY);
            let Some(ci) = sel.as_deref().and_then(|id| ca.index(id)) else {
                ut(b, "地図の都市を選んでください。\n\n都市は、短い間に取引しすぎると野心を、\n訪れてから長く取引しないと不満をためて、\nほかの都市を征服・攻撃しようとします。",
                   x0, 0.3, 0.62, (-0.5, 0.5), GREY);
                return;
            };
            let c = &cm.cities[ci];
            let s = Val::Object(politics::st(w, &c.id).clone());
            let info = citylife::region_info(c);
            let name_of = |id: &str| ca.index(id).map_or(id.to_string(), |k| cm.cities[k].name.clone());
            let tension = s.f("tension", 0.0);
            let bar_n = ((tension / 10.0).round() as usize).min(10);
            let mut lines = vec![format!("{}{}", c.name, if c.fallen { "（廃墟）" } else { "" }), format!("{}：{}", info.name, info.note)];
            if let Some(o) = s.get("owner").and_then(|v| v.as_str()) {
                lines.push(format!("支配：{}", name_of(o)));
            }
            if !c.fallen {
                lines.push(format!("緊張 {}{} {tension:.0}", "■".repeat(bar_n), "□".repeat(10 - bar_n)));
                if let Some(m) = s.get("motive").and_then(|v| v.as_str()) {
                    if tension > 5.0 {
                        lines.push(format!("理由：{}", politics::motive_text(m)));
                    }
                }
                if let Some(plan) = s.get("plan").filter(|p| p.is_object()) {
                    lines.push(format!("計画：{} への{}（あと {:.0} 分）", name_of(plan.s("target", "")), politics::action(plan.s("type", "")),
                                       (plan.f("eta", t) - t).max(0.0) / 60.0));
                }
                let (def, until) = (s.f("defense", 0.0), s.f("defense_until", 0.0));
                if def != 0.0 && until > t {
                    lines.push(format!("防御 {def:.0}（あと {:.0} 分）", (until - t) / 60.0));
                }
                let lt = s.get("last_trade").and_then(|v| v.as_f64());
                let lts = lt.map_or("なし".to_string(), |lt| format!("{:.0} 分前", (t - lt) / 60.0));
                lines.push(format!("最後の取引：{lts}　取引の勢い {:.0}", s.f("heat", 0.0)));
                lines.push(format!("力（建物）{}", c.alive()));
            }
            ut(b, &lines.join("\n"), x0, 0.3, 0.62, (-0.5, 0.5), WHITE);
            if c.fallen {
                return;
            }
            let mut y = -0.02;
            let (i1, i2) = (c.id.clone(), c.id.clone());
            ub(b, "説得する（緊張を下げる）", x0 + 0.15, y, 0.3, 0.04, rgb(0.25, 0.45, 0.35), 0.65,
               Act::on(move |p: &mut MapPanel, cx: &mut Cx<'_, PlayCtx>| run(cx, &mut p.status, "politics.persuade", &[json!(i1)])));
            ub(b, "防御を促す", x0 + 0.47, y, 0.24, 0.04, BTN, 0.65,
               Act::on(move |p: &mut MapPanel, cx: &mut Cx<'_, PlayCtx>| run(cx, &mut p.status, "politics.urge_defense", &[json!(i2)])));
            if let Some(plan) = s.get("plan").filter(|p| p.is_object()) {
                y -= 0.055;
                ut(b, "攻撃の目標を変える：", x0, y, 0.6, (-0.5, 0.0), WHITE);
                let target = plan.s("target", "").to_string();
                let cands: Vec<usize> = politics::candidates(w, cm, ci, 7).into_iter().filter(|&k| cm.cities[k].id != target).take(6).collect();
                for (k, tc) in cands.into_iter().enumerate() {
                    let yy = y - 0.048 * (1 + k / 2) as f64;
                    let xx = x0 + 0.15 + (k % 2) as f64 * 0.32;
                    let (from, to) = (c.id.clone(), cm.cities[tc].id.clone());
                    ub(b, &format!("→ {}", cm.cities[tc].name), xx, yy, 0.3, 0.04, rgb(0.5, 0.25, 0.25), 0.65,
                       Act::on(move |p: &mut MapPanel, cx: &mut Cx<'_, PlayCtx>| run(cx, &mut p.status, "politics.retarget", &[json!(from), json!(to)])));
                }
            }
        });
        close_btn!(b, MapPanel);
    }

    fn update(&mut self, cx: &mut Cx<'_, PlayCtx>, _dt: f64) {
        if self.t.elapsed().as_secs_f64() > 1.0 {
            self.t = Instant::now();
            cx.rebuild();
        }
    }
}
