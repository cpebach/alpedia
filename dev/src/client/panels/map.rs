//! K：マップ。上のタブで「地図」と「軌道」を切り替える。
//!
//! - 地図：訪れた場所（MOD の map_places：大都市・街・村・港・名所など）と、両端の場所を訪れた路線（map_routes）。
//!   惑星を、見ている所を真ん中にした正距方位図法で描く（ホイール・＋／－で拡大縮小。いちばん縮めると惑星全体）
//! - 軌道：今の軌道（予測の線）・遠点 Ap と近点 Pe・惑星の今の位置と公転の円（World::orbit_map）
//!
//! 閉じるのはボタンだけ（開いたキー・Esc では閉じない。A-43）。

use std::collections::{HashMap, HashSet};
use std::f64::consts::PI;

use crate::client::addon::PlayCtx;
use crate::client::gfx::Rgba;
use crate::client::ui::{Act, Builder, Cx, Screen};
use crate::core::hooks::{MapPlace, MapRoute};
use crate::util::v3::{add, cross, dot, norm, scl, sub, V3};
use crate::util::{Val, ValExt};

use super::w::{bt, dim, quad, rgb, rgba, t, ta, tw, WHITE};
use super::{push, PanelReq};

const GREY: Rgba = [0.75, 0.75, 0.75, 1.0];
const DIM: Rgba = [0.55, 0.58, 0.62, 1.0];
const TAB_ON: Rgba = [0.3, 0.45, 0.65, 1.0];
const TAB_OFF: Rgba = [0.18, 0.2, 0.25, 1.0];

/// 場所の種類：名前・色
fn kind_info(k: &str) -> Option<(&'static str, [f32; 3])> {
    Some(match k {
        "megacity" => ("大都市", [1.0, 0.85, 0.3]),
        "industrial" => ("工業地帯", [0.85, 0.55, 0.35]),
        "city" => ("街", [0.95, 0.5, 0.95]),
        "orbit" => ("軌道都市", [0.85, 0.45, 1.0]),
        "village" => ("村", [0.6, 0.95, 0.55]),
        "farm" => ("農場", [0.75, 0.9, 0.4]),
        "residential" => ("住宅地", [0.7, 0.8, 0.95]),
        "mine" => ("鉱山", [0.75, 0.65, 0.55]),
        "port" => ("港", [0.35, 0.75, 1.0]),
        "landmark" => ("名所", [1.0, 0.45, 0.4]),
        "base" => ("基地", [0.8, 0.8, 0.85]),
        _ => return None,
    })
}
fn route_col(k: &str) -> Rgba {
    match k {
        "rail" => [1.0, 0.62, 0.25, 0.95],
        "ferry" => [0.35, 0.8, 1.0, 0.9],
        "road" => [0.75, 0.75, 0.75, 0.8],
        _ => WHITE,
    }
}
const BIG: [&str; 5] = ["megacity", "city", "orbit", "landmark", "port"];

// 地図の枠：真ん中と半分の大きさ
const MX: f64 = -0.2;
const MY: f64 = -0.03;
const MH: f64 = 0.39;
const BOX: [f64; 4] = [MX - MH, MY - MH, MX + MH, MY + MH];

pub fn fmt_dist(m: f64) -> String {
    if m.abs() < 1000.0 {
        format!("{m:.0} m")
    } else if m.abs() < 1e6 {
        format!("{:.1} km", m / 1000.0)
    } else {
        let s = format!("{:.0}", m / 1000.0);
        // 3 桁ごとにカンマ
        let (neg, digits) = s.strip_prefix('-').map_or((false, s.as_str()), |d| (true, d));
        let mut out = String::new();
        for (i, ch) in digits.chars().enumerate() {
            if i > 0 && (digits.len() - i) % 3 == 0 {
                out.push(',');
            }
            out.push(ch);
        }
        format!("{}{out} km", if neg { "-" } else { "" })
    }
}

pub fn fmt_time(s: Option<f64>) -> String {
    let Some(s) = s else { return "-".into() };
    let s = s.max(0.0) as i64;
    let (h, r) = (s / 3600, s % 3600);
    let (mi, se) = (r / 60, r % 60);
    if h > 0 {
        format!("{h}時間{mi:02}分{se:02}秒")
    } else if mi > 0 {
        format!("{mi}分{se:02}秒")
    } else {
        format!("{se}秒")
    }
}

fn unit(v: V3) -> V3 {
    let n = norm(v);
    if n > 1e-12 { scl(v, 1.0 / n) } else { v }
}

fn inside(x: f64, y: f64) -> bool {
    BOX[0] <= x && x <= BOX[2] && BOX[1] <= y && y <= BOX[3]
}

/// 点の列を枠の中だけの折れ線に分ける
fn clip_lines(pts: &[[f64; 2]]) -> Vec<Vec<[f64; 2]>> {
    let mut out = vec![];
    let mut cur: Vec<[f64; 2]> = vec![];
    for &[x, y] in pts {
        if x.is_finite() && y.is_finite() && inside(x, y) {
            cur.push([x, y]);
        } else {
            if cur.len() > 1 {
                out.push(std::mem::take(&mut cur));
            }
            cur.clear();
        }
    }
    if cur.len() > 1 {
        out.push(cur);
    }
    out
}

fn v3of(v: &Val) -> V3 {
    let l = v.as_array();
    let g = |i: usize| l.and_then(|l| l.get(i)).and_then(|x| x.as_f64()).unwrap_or(0.0);
    [g(0), g(1), g(2)]
}
fn opt_f(v: &Val, k: &str) -> Option<f64> {
    v.get(k).and_then(|x| x.as_f64())
}

fn on(f: impl Fn(&mut MapScreen, &mut Cx<'_, PlayCtx>) + 'static) -> Act {
    Act::on(f)
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Map,
    Orbit,
}

pub struct MapScreen {
    tab: Tab,
    /// 選んだ場所の id
    sel: Option<String>,
    /// MOD の「くわしい画面」がある場所
    openable: HashSet<String>,
    // 地図
    planet: Option<usize>,
    /// 真ん中の向き（惑星の中心から）
    center: Option<V3>,
    /// 枠の半分に映る角度（ラジアン）
    view: f64,
    // 軌道
    focus: Option<usize>,
    yaw: f64,
    pitch: f64,
    ozoom: f64,
    since: f64,
}

impl MapScreen {
    pub fn new(play: &mut PlayCtx, select: Option<String>, openable: HashSet<String>) -> Self {
        let w = &mut play.world;
        let planet = w.nearest_planet_index(w.local_player().pos);
        let mut s = MapScreen {
            tab: Tab::Map, sel: None, openable, planet, center: None, view: PI, focus: None, yaw: 0.0, pitch: 0.0, ozoom: 1.0, since: 0.0,
        };
        if let Some(id) = select {
            if let Some(p) = w.map_places().into_iter().find(|p| p.id == id) {
                s.planet = Some(p.planet);
                s.center_on(play, &p);
                s.sel = Some(id);
            }
        }
        s
    }

    fn set_tab(&mut self, cx: &mut Cx<'_, PlayCtx>, t: Tab) {
        self.tab = t;
        self.since = 0.0;
        cx.rebuild();
    }

    fn wheel(&mut self, play: &PlayCtx, zoom_in: bool) {
        if self.tab == Tab::Map {
            self.view = (self.view * if zoom_in { 0.7 } else { 1.43 }).clamp(self.min_view(play), PI);
        } else {
            self.ozoom = (self.ozoom * if zoom_in { 1.43 } else { 0.7 }).clamp(0.005, 2000.0);
        }
    }

    // ================================================================ 地図
    fn min_view(&self, play: &PlayCtx) -> f64 {
        match self.planet.and_then(|i| play.world.planets.get(i)) {
            Some(pl) => (300.0 / pl.radius.max(1.0)).min(PI),
            None => 1e-4,
        }
    }

    fn basis(&self) -> (V3, V3, V3) {
        let d = unit(self.center.unwrap_or([0.0, 1.0, 0.0]));
        let r = if d[1].abs() < 0.99 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
        let east = unit(cross(r, d)); // 左手系：右 = 上 × 前 の向きに合わせる
        let north = unit(cross(d, east));
        (d, east, north)
    }

    /// 惑星の中心からの向き → 枠の上の (x, y)（正距方位図法）
    fn proj(&self, dirs: &[V3]) -> Vec<[f64; 2]> {
        let (d, e, n) = self.basis();
        let k = MH / self.view;
        dirs.iter().map(|&u| {
            let u = scl(u, 1.0 / norm(u).max(1e-12));
            let ang = dot(u, d).clamp(-1.0, 1.0).acos();
            let (tx, ty) = (dot(u, e), dot(u, n));
            let tn = tx.hypot(ty).max(1e-12);
            [MX + ang * tx / tn * k, MY + ang * ty / tn * k]
        }).collect()
    }

    fn center_on(&mut self, play: &PlayCtx, p: &MapPlace) {
        let Some(pl) = play.world.planets.get(p.planet) else { return };
        self.center = Some(sub(p.pos, pl.center));
        self.view = self.view.min((3000.0 / pl.radius.max(1.0)).max(self.min_view(play)));
    }

    fn build_map(&mut self, b: &mut Builder<'_>, play: &mut PlayCtx) {
        let w = &mut play.world;
        let visited: HashMap<String, f64> = match w.settings.get("visited") {
            Some(Val::Object(o)) => o.iter().map(|(k, v)| (k.clone(), v.as_f64().unwrap_or(0.0))).collect(),
            _ => HashMap::new(),
        };
        let all = w.map_places();
        let places: Vec<&MapPlace> = all.iter().filter(|p| visited.contains_key(&p.id)).collect();
        let routes: Vec<MapRoute> = w.map_routes().into_iter().filter(|r| visited.contains_key(&r.a) && visited.contains_key(&r.b)).collect();
        let pos = w.local_player().pos;
        let here = w.nearest_planet_index(pos);
        // 惑星のタブ（訪れた場所のある惑星と今の惑星）
        let mut tabs: Vec<usize> = places.iter().map(|p| p.planet).chain(here).collect();
        tabs.sort_unstable();
        tabs.dedup();
        if self.planet.is_none() {
            self.planet = tabs.first().copied();
        }
        for (k, &i) in tabs.iter().take(7).enumerate() {
            let c = if Some(i) == self.planet { TAB_ON } else { TAB_OFF };
            bt(b, &w.planets[i].name, -0.62 + k as f64 * 0.125, 0.385, 0.115, 0.036, c, 0.016, on(move |s, cx| {
                s.planet = Some(i);
                s.center = None;
                s.view = PI;
                cx.rebuild();
            }));
        }
        let Some(pi) = self.planet.filter(|&i| i < w.planets.len()) else {
            t(b, "まだどこも訪れていません", -0.6, 0.2, 0.022, GREY);
            return;
        };
        let pl = &w.planets[pi];
        let (pc, prad) = (pl.center, pl.radius);
        if self.center.is_none() {
            self.center = Some(if here == Some(pi) { sub(pos, pc) } else { [0.0, 1.0, 0.0] });
        }
        let base = v3of(pl.defn.get("color").unwrap_or(&Val::Null));
        let base = if base == [0.0; 3] { [0.3, 0.4, 0.3] } else { base };
        let land: Rgba = [(base[0] * 0.45 + 0.05) as f32, (base[1] * 0.45 + 0.05) as f32, (base[2] * 0.45 + 0.05) as f32, 1.0];
        quad(b, BOX[0], BOX[1], BOX[2], BOX[3], rgb(0.03, 0.04, 0.06));
        let r_disc = PI * MH / self.view;
        if r_disc < MH {
            b.disc(MX, MY, r_disc, land);
        } else {
            quad(b, BOX[0], BOX[1], BOX[2], BOX[3], land);
        }
        // 緯線・経線（30 度ごと）
        let mut grid = vec![];
        for lat in (-60..90).step_by(30) {
            let a = (lat as f64).to_radians();
            let pts: Vec<V3> = (0..73).map(|k| {
                let t = 2.0 * PI * k as f64 / 72.0;
                [a.cos() * t.cos(), a.sin(), a.cos() * t.sin()]
            }).collect();
            grid.extend(clip_lines(&self.proj(&pts)));
        }
        for lon in (0..360).step_by(30) {
            let t = (lon as f64).to_radians();
            let pts: Vec<V3> = (0..61).map(|k| {
                let a = -1.5 + 3.0 * k as f64 / 60.0;
                [a.cos() * t.cos(), a.sin(), a.cos() * t.sin()]
            }).collect();
            grid.extend(clip_lines(&self.proj(&pts)));
        }
        if !grid.is_empty() {
            b.lines(&grid, 0.0015, [1.0, 1.0, 1.0, 0.12]);
        }
        // 路線
        for kind in ["road", "rail", "ferry"] {
            let mut ls = vec![];
            for r in &routes {
                let rk = if r.kind.is_empty() { "rail" } else { r.kind.as_str() };
                if rk != kind || (r.planet != pi && r.planet < w.planets.len()) {
                    continue;
                }
                let step = r.pts.len().div_ceil(400).max(1);
                let pts: Vec<V3> = r.pts.iter().step_by(step).map(|q| sub(*q, pc)).collect();
                ls.extend(clip_lines(&self.proj(&pts)));
            }
            if !ls.is_empty() {
                b.lines(&ls, if kind == "rail" { 0.004 } else { 0.003 }, route_col(kind));
            }
        }
        // 場所
        let shown: Vec<&MapPlace> = places.iter().copied().filter(|p| p.planet == pi).collect();
        if !shown.is_empty() {
            let xy = self.proj(&shown.iter().map(|p| sub(p.pos, pc)).collect::<Vec<_>>());
            let many = shown.len() > 40 && self.view > 0.3;
            for (p, &[x, y]) in shown.iter().zip(&xy) {
                if !inside(x, y) {
                    continue;
                }
                let col = kind_info(&p.kind).map_or([0.9, 0.9, 0.9], |k| k.1);
                let is_sel = self.sel.as_deref() == Some(p.id.as_str());
                let s = if is_sel { 0.022 } else { 0.014 };
                if is_sel {
                    b.disc(x, y, 0.017, [1.0, 1.0, 1.0, 0.9]);
                }
                let id = p.id.clone();
                bt(b, "", x, y, s, s, [col[0], col[1], col[2], 1.0], 0.016, on(move |s, cx| {
                    s.sel = Some(id.clone());
                    cx.rebuild();
                }));
                if !many || BIG.contains(&p.kind.as_str()) || is_sel {
                    ta(b, &p.name, x + 0.012, y, 0.0135, [0.92, 0.92, 0.92, 1.0], (0.0, 0.5));
                }
            }
        }
        // 現在地
        if here == Some(pi) {
            let [x, y] = self.proj(&[sub(pos, pc)])[0];
            if inside(x, y) {
                b.tris(&crate::client::ui::draw::disc_tris(x, y, 0.009, 4), WHITE);
                ta(b, "現在地", x, y - 0.012, 0.013, WHITE, (0.5, 0.0));
            }
        }
        // 目盛り
        let m_per = self.view * prad / MH; // 枠の 1 あたりの m
        let target = m_per * 0.15;
        let mut step = 10f64.powf(target.max(1e-9).log10().floor());
        for f in [5.0, 2.0, 1.0] {
            if step * f <= target {
                step *= f;
                break;
            }
        }
        let l = step / m_per;
        b.lines(&[vec![[BOX[0] + 0.02, BOX[1] + 0.02], [BOX[0] + 0.02 + l, BOX[1] + 0.02]]], 0.003, WHITE);
        ta(b, &fmt_dist(step), BOX[0] + 0.02 + l / 2.0, BOX[1] + 0.028, 0.013, WHITE, (0.5, 1.0));
        // 操作
        let bx = BOX[0] + 0.03;
        let by = BOX[3] - 0.03;
        let btn = [0.18, 0.2, 0.25, 1.0];
        bt(b, "＋", bx, by, 0.04, 0.04, btn, 0.02, on(|s, cx| {
            s.wheel(cx.app, true);
            cx.rebuild();
        }));
        bt(b, "－", bx + 0.045, by, 0.04, 0.04, btn, 0.02, on(|s, cx| {
            s.wheel(cx.app, false);
            cx.rebuild();
        }));
        bt(b, "全体", bx + 0.105, by, 0.07, 0.04, btn, 0.015, on(|s, cx| {
            s.view = PI;
            cx.rebuild();
        }));
        if here == Some(pi) {
            bt(b, "現在地へ", bx + 0.2, by, 0.11, 0.04, btn, 0.015, on(move |s, cx| {
                let w = &cx.app.world;
                s.center = Some(sub(w.local_player().pos, w.planets[pi].center));
                cx.rebuild();
            }));
        }
        // 凡例
        let mut used: Vec<&str> = vec![];
        for p in &shown {
            if kind_info(&p.kind).is_some() && !used.contains(&p.kind.as_str()) {
                used.push(&p.kind);
            }
        }
        for (k, kind) in used.iter().take(5).enumerate() {
            let x = -0.58 + k as f64 * 0.11;
            let y = -0.445;
            let (nm, c) = kind_info(kind).unwrap();
            b.disc(x, y, 0.006, [c[0], c[1], c[2], 1.0]);
            ta(b, nm, x + 0.01, y, 0.013, GREY, (0.0, 0.5));
        }
        for (k, (kind, nm)) in [("rail", "線路"), ("ferry", "フェリー")].iter().enumerate() {
            let x = -0.02 + k as f64 * 0.1;
            b.lines(&[vec![[x, -0.445], [x + 0.025, -0.445]]], 0.004, route_col(kind));
            ta(b, nm, x + 0.03, -0.445, 0.013, GREY, (0.0, 0.5));
        }
        // 横の説明
        let x0 = 0.24;
        let n_vis = visited.keys().filter(|k| all.iter().any(|p| &p.id == *k)).count();
        t(b, &format!("訪れた場所 {n_vis}（近づくとマップに載ります）"), x0, 0.385, 0.015, GREY);
        let Some(p) = self.sel.as_ref().and_then(|id| all.iter().find(|p| &p.id == id)).cloned() else {
            t(b, "地図の場所をクリックすると、\nくわしく見られます。\n\n路線は両端の場所を訪れると載ります。\n\nホイール・＋／－：拡大・縮小\nTab：軌道マップ", x0, 0.32, 0.017, GREY);
            return;
        };
        let kname = kind_info(&p.kind).map_or(p.kind.clone(), |k| k.0.to_string());
        let pname = w.planets.get(p.planet).map_or(String::new(), |pl| pl.name.clone());
        let mut lines = vec![format!("{kname}（{pname}）")];
        if here == Some(p.planet) {
            lines.push(format!("ここから {}", fmt_dist(norm(sub(p.pos, pos)))));
        }
        if let Some(&tv) = visited.get(&p.id) {
            let ago = (w.time - tv) / 60.0;
            lines.push(if ago >= 1.0 { format!("初めて訪れた：{ago:.0} 分前") } else { "初めて訪れた：いま".into() });
        }
        lines.extend(w.map_detail(&p.id));
        t(b, &p.name, x0, 0.33, 0.022, WHITE);
        tw(b, &lines.join("\n"), x0, 0.29, 0.016, GREY, 0.44);
        // MOD の画面（街の様子・助言など）
        if self.openable.contains(&p.id) {
            let id = p.id.clone();
            bt(b, "くわしい画面を開く", x0 + 0.13, -0.05, 0.26, 0.042, rgb(0.25, 0.4, 0.55), 0.016, on(move |_, cx| {
                push(PanelReq::MapOpen(id.clone()));
                cx.close();
            }));
        }
        bt(b, "ここを真ん中に", x0 + 0.13, -0.1, 0.26, 0.042, btn, 0.016, on(move |s, cx| {
            s.center_on(cx.app, &p);
            cx.rebuild();
        }));
    }

    // ================================================================ 軌道
    fn obasis(&self, refn: V3) -> (V3, V3) {
        let n = unit(refn);
        let r = if n[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 0.0, 1.0] };
        let e1 = unit(cross(n, r));
        let e2 = cross(n, e1);
        let (cy, sy) = (self.yaw.cos(), self.yaw.sin());
        let a = add(scl(e1, cy), scl(e2, sy));
        let b0 = add(scl(e1, -sy), scl(e2, cy));
        let (cp, sp) = (self.pitch.cos(), self.pitch.sin());
        (a, add(scl(b0, cp), scl(n, sp)))
    }

    fn build_orbit(&mut self, b: &mut Builder<'_>, play: &mut PlayCtx) {
        let d = play.world.orbit_map(None, 256);
        let bodies = d.list("bodies");
        let cr = d.get("craft").filter(|c| !c.is_null());
        if bodies.is_empty() {
            t(b, "天体がありません", -0.6, 0.2, 0.022, GREY);
            return;
        }
        let crf = cr.map(|c| c.i("frame", 0) as usize);
        let fi = self.focus.or(crf).unwrap_or(0).min(bodies.len() - 1);
        let fb = &bodies[fi];
        let fc = v3of(&fb["center"]);
        for (k, bd) in bodies.iter().take(7).enumerate() {
            let i = bd.i("i", k as i64) as usize;
            let c = if i == fi { TAB_ON } else { TAB_OFF };
            bt(b, bd.s("name", ""), -0.62 + k as f64 * 0.125, 0.385, 0.115, 0.036, c, 0.016, on(move |s, cx| {
                s.focus = Some(i);
                s.ozoom = 1.0;
                cx.rebuild();
            }));
        }
        let (a, bv) = self.obasis(v3of(&d["ref_normal"]));
        // 大きさ：乗り物の軌道（同じ天体なら）か、子の公転（太陽は遠すぎるので数えない。縮小すれば見える）、無ければ天体の 3 倍
        let frad = fb.f("radius", 1.0);
        let mut ext = frad * 3.0;
        let craft_pts: Vec<V3> = cr.map(|c| c.list("pts").iter().map(v3of).collect()).unwrap_or_default();
        if crf == Some(fi) && !craft_pts.is_empty() {
            let m = craft_pts.iter().map(|q| norm(*q)).fold(0.0, f64::max);
            ext = (frad * 1.3).max(m * 1.1);
        } else {
            let kids: Vec<f64> = bodies.iter().filter(|x| x.i("parent", -1) == fi as i64 && !x.b("star", false)).map(|x| x.f("orbit_r", 0.0)).collect();
            if !kids.is_empty() {
                ext = kids.iter().cloned().fold(0.0, f64::max) * 1.15;
            }
        }
        let k = MH / ext * self.ozoom;
        let proj = |q: V3| -> [f64; 2] {
            let q = sub(q, fc);
            [MX + dot(q, a) * k, MY + dot(q, bv) * k]
        };
        quad(b, BOX[0], BOX[1], BOX[2], BOX[3], rgb(0.01, 0.015, 0.03));
        // 公転の円と天体
        let mut orbit_lines = vec![];
        for bd in bodies {
            let path: Vec<[f64; 2]> = bd.list("path").iter().map(|q| proj(v3of(q))).collect();
            if !path.is_empty() {
                orbit_lines.extend(clip_lines(&path));
            }
        }
        if !orbit_lines.is_empty() {
            b.lines(&orbit_lines, 0.002, [0.6, 0.7, 0.9, 0.55]);
        }
        for bd in bodies {
            let [x, y] = proj(v3of(&bd["center"]));
            let r = (bd.f("radius", 0.0) * k).max(0.004);
            if BOX[0] - r <= x && x <= BOX[2] + r && BOX[1] - r <= y && y <= BOX[3] + r && r < MH * 3.0 {
                let c = v3of(&bd["color"]);
                let col: Rgba = [(c[0] * 0.8 + 0.1) as f32, (c[1] * 0.8 + 0.1) as f32, (c[2] * 0.8 + 0.1) as f32, 1.0];
                if r <= MH * 1.2 {
                    b.disc(x, y, r, col);
                }
                let soi = bd.f("soi", 0.0);
                if soi > 0.0 && bd.i("i", -1) == fi as i64 {
                    let ring: Vec<[f64; 2]> = (0..97).map(|j| {
                        let t = 2.0 * PI * j as f64 / 96.0;
                        [x + soi * k * t.cos(), y + soi * k * t.sin()]
                    }).collect();
                    let cl = clip_lines(&ring);
                    if !cl.is_empty() {
                        b.lines(&cl, 0.0015, [1.0, 1.0, 1.0, 0.18]);
                    }
                }
                if inside(x, y) {
                    t(b, bd.s("name", ""), x + r + 0.006, y + r * 0.7, 0.014, [0.85, 0.9, 1.0, 1.0]);
                }
            }
        }
        // 乗り物の予測の軌道
        let x0 = 0.24;
        let Some(cr) = cr else {
            t(b, "軌道の値がありません", x0, 0.3, 0.018, GREY);
            return;
        };
        let cf = crf.unwrap_or(0).min(bodies.len() - 1);
        let frame_c = v3of(&bodies[cf]["center"]);
        let fname = bodies[cf].s("name", "").to_string();
        let pts: Vec<V3> = craft_pts.iter().map(|q| add(*q, frame_c)).collect();
        if pts.len() > 1 {
            let cl = clip_lines(&pts.iter().map(|q| proj(*q)).collect::<Vec<_>>());
            if !cl.is_empty() {
                b.lines(&cl, 0.004, [0.35, 1.0, 0.45, 0.95]);
            }
        }
        let [px, py] = proj(add(frame_c, v3of(&cr["pos"])));
        if inside(px, py) {
            b.tris(&crate::client::ui::draw::disc_tris(px, py, 0.008, 4), WHITE);
            let nm = cr.s("name", "");
            t(b, if nm.is_empty() { "自分" } else { nm }, px + 0.01, py - 0.004, 0.013, WHITE);
        }
        let fr = bodies[cf].f("radius", 0.0);
        let pe_dir = v3of(&cr["pe_dir"]);
        let e = cr.f("e", 0.0);
        let ap = opt_f(cr, "ap");
        let pe = cr.f("pe", 0.0);
        let mut marks: Vec<(&str, V3, f64, Rgba)> = vec![];
        if let Some(ap) = ap.filter(|_| e < 0.999 && norm(pe_dir) > 0.5) {
            marks.push(("Ap", sub(frame_c, scl(pe_dir, ap + fr)), ap, [0.4, 0.75, 1.0, 1.0]));
        }
        if norm(pe_dir) > 0.5 && pe + fr > 1.0 {
            marks.push(("Pe", add(frame_c, scl(pe_dir, pe + fr)), pe, [1.0, 0.75, 0.3, 1.0]));
        }
        for (nm, q, alt, col) in marks {
            let [x, y] = proj(q);
            if inside(x, y) {
                b.disc(x, y, 0.0065, col);
                t(b, &format!("{nm} {}", fmt_dist(alt)), x + 0.009, y + 0.009, 0.013, col);
            }
        }
        let impact = cr.b("impact", false);
        if impact {
            if let Some(&last) = pts.last() {
                let [x, y] = proj(last);
                if inside(x, y) {
                    b.tris(&crate::client::ui::draw::disc_tris(x, y, 0.007, 4), [1.0, 0.3, 0.3, 1.0]);
                    t(b, "地表", x + 0.009, y - 0.004, 0.013, [1.0, 0.5, 0.5, 1.0]);
                }
            }
        }
        // 値
        let t_ap = opt_f(cr, "t_ap");
        let t_pe = opt_f(cr, "t_pe");
        let period = opt_f(cr, "period").filter(|p| *p != 0.0);
        let mut lines = vec![
            format!("中心の天体  {fname}"),
            format!("高度  {}", fmt_dist(cr.f("alt", 0.0))),
            format!("速さ  {:.1} m/s（{fname}に対して）", cr.f("speed", 0.0)),
            format!("Ap（遠点）  {}{}", ap.map_or("なし（脱出）".into(), fmt_dist), t_ap.map_or(String::new(), |x| format!("  あと {}", fmt_time(Some(x))))),
            format!("Pe（近点）  {}{}", fmt_dist(pe), t_pe.map_or(String::new(), |x| format!("  あと {}", fmt_time(Some(x))))),
            format!("離心率  {e:.3}"),
            format!("周期  {}", if period.is_some() { fmt_time(period) } else { "-".into() }),
            format!("軌道傾斜角  {:.1}°", cr.f("inc", 0.0)),
        ];
        if impact {
            lines.push("このままだと地表に落ちます（Pe が地面より下）".into());
        } else if cr.b("escape", false) {
            lines.push("このままだと影響圏の外へ出ます".into());
        } else if pe > 0.0 {
            lines.push("周回軌道です".into());
        }
        tw(b, &lines.join("\n"), x0, 0.33, 0.0165, WHITE, 0.44);
        // 見る向き・大きさ
        let y = -0.18;
        let btn = [0.18, 0.2, 0.25, 1.0];
        t(b, "見る向き", x0, y + 0.04, 0.015, GREY);
        let rotb = |b: &mut Builder<'_>, label: &str, dx: f64, dy: f64, dp: f64| {
            bt(b, label, x0 + dx, y, 0.05, 0.04, btn, 0.018, on(move |s, cx| {
                s.yaw += dy.to_radians();
                s.pitch = (s.pitch + dp.to_radians()).clamp(-PI / 2.0, PI / 2.0);
                cx.rebuild();
            }));
        };
        rotb(b, "◀", 0.03, -15.0, 0.0);
        rotb(b, "▶", 0.09, 15.0, 0.0);
        rotb(b, "▲", 0.15, 0.0, 15.0);
        rotb(b, "▼", 0.21, 0.0, -15.0);
        bt(b, "＋", x0 + 0.29, y, 0.05, 0.04, btn, 0.018, on(|s, cx| {
            s.wheel(cx.app, true);
            cx.rebuild();
        }));
        bt(b, "－", x0 + 0.35, y, 0.05, 0.04, btn, 0.018, on(|s, cx| {
            s.wheel(cx.app, false);
            cx.rebuild();
        }));
        bt(b, "元に戻す", x0 + 0.13, y - 0.055, 0.26, 0.04, btn, 0.016, on(|s, cx| {
            s.yaw = 0.0;
            s.pitch = 0.0;
            s.ozoom = 1.0;
            s.focus = None;
            cx.rebuild();
        }));
        t(b, "緑の線：今の軌道（エンジンを止めたときの予測）\n青い円：天体の公転　白い円：影響圏\nホイール：拡大・縮小　Tab：地図", x0, -0.28, 0.0135, DIM);
    }
}

impl Screen<PlayCtx> for MapScreen {
    fn build(&mut self, b: &mut Builder<'_>, play: &mut PlayCtx) {
        dim(b, 0.55);
        quad(b, -0.70, -0.47, 0.70, 0.47, rgba(0.08, 0.09, 0.12, 0.97));
        t(b, "マップ", -0.67, 0.455, 0.03, WHITE);
        for (k, (tab, name)) in [(Tab::Map, "地図"), (Tab::Orbit, "軌道")].into_iter().enumerate() {
            let c = if self.tab == tab { TAB_ON } else { TAB_OFF };
            bt(b, name, -0.42 + k as f64 * 0.13, 0.43, 0.12, 0.042, c, 0.019, on(move |s, cx| s.set_tab(cx, tab)));
        }
        bt(b, "閉じる", 0.56, 0.43, 0.24, 0.042, rgb(0.2, 0.45, 0.3), 0.017, on(|_, cx| cx.close()));
        match self.tab {
            Tab::Map => self.build_map(b, play),
            Tab::Orbit => self.build_orbit(b, play),
        }
    }

    fn update(&mut self, cx: &mut Cx<'_, PlayCtx>, dt: f64) {
        self.since += dt;
        if self.tab == Tab::Orbit && self.since > 0.5 {
            self.since = 0.0;
            cx.rebuild(); // 軌道は動くので 0.5 秒ごとに描き直す
        }
    }

    fn on_wheel(&mut self, cx: &mut Cx<'_, PlayCtx>, d: f64, _x: f64, _y: f64) -> bool {
        self.wheel(cx.app, d > 0.0);
        cx.rebuild();
        true
    }

    fn on_key(&mut self, cx: &mut Cx<'_, PlayCtx>, key: &str) -> bool {
        if key == "tab" {
            let t = if self.tab == Tab::Map { Tab::Orbit } else { Tab::Map };
            self.set_tab(cx, t);
        }
        true
    }
}
