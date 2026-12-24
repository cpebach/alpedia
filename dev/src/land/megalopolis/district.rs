//! 大都市圏の街の暮らし：場所ごとに街（City）を 1 つ作り、
//! 大都市圏の建物の中に店・部屋・仕事場を置く。中身（百貨店・値下げ・物件・仕事）は街の metro。

use std::collections::{HashMap, HashSet};

use crate::core::planet::Planet;
use crate::land::city::types::City;
use crate::land::city::util::round_i;
use crate::land::city::{blockify, citylife, metro};
use crate::land::region::{decks::Use, streets};
use crate::util::rng::Rng;
use crate::util::v3::{M3, V3};

use super::build as BLD;
use super::np::{self, add, scl, sub};
use super::plan::{self as P, Building, Plan, Seed, Site};

pub const CONC: V3 = [0.5, 0.5, 0.52];
pub const STEP: f64 = 0.5;
pub const STREET_NPCS: usize = 40;
pub const STREET_NPC_SEP: f64 = 22.0;
/// 旧街道を歩く住民の数
pub const OLD_NPCS: usize = 14;
/// 線路の端から、止まる所（編成の真ん中）まで（addon の STOP）
pub const STOP: f64 = 70.0;

/// 場所の駅の真ん中（単位ベクトル）
fn stations(mplan: &Plan, site: &Site) -> Vec<V3> {
    let mut out = vec![];
    for ln in &mplan.lines {
        if site.id != ln.a && site.id != ln.b {
            continue;
        }
        let u = np::units(&ln.p);
        let s = np::cumlen(&ln.p);
        let sv = if ln.a == site.id { STOP } else { s[s.len() - 1] - STOP };
        let i = (np::ss_left(&s, sv) as i64 - 1).clamp(0, s.len() as i64 - 2) as usize;
        out.push(u[i]);
    }
    out
}

/// 大都市圏の建物 1 つの中
pub struct Host {
    pub b: Building,
    pub pp: Option<BLD::Place>,
    pub s: f64,
    pub nx: i64,
    pub ny: i64,
    pub nz: i64,
    pub x_lo: f64,
    pub x_hi: f64,
    pub z_lo: f64,
    pub z_hi: f64,
    pub front_out: f64,
    pub ceil: f64,
    pub dw: i64,
    pub dh: i64,
    cx: V3,
}

impl Host {
    pub fn new(b: &Building, site: &Site, pl: &Planet, city_x: V3) -> Host {
        let pp = BLD::place(b, site, pl);
        let (s, nx, ny, nz) = BLD::dims(b);
        let (x0, z0) = ((-(nx / 2)) as f64, (-(nz / 2)) as f64);
        let (dw, dh) = BLD::door_cells(b.style, s, ny);
        Host {
            b: b.clone(), pp, s, nx, ny, nz,
            x_lo: (x0 + 1.0) * s - s / 2.0, x_hi: (x0 + nx as f64 - 2.0) * s + s / 2.0,
            z_lo: (z0 + 1.0) * s - s / 2.0, z_hi: (z0 + nz as f64 - 2.0) * s + s / 2.0,
            front_out: (z0 + nz as f64 - 1.0) * s + s / 2.0, ceil: (ny as f64 - 1.0) * s - s / 2.0, dw, dh, cx: city_x,
        }
    }
    pub fn ok(&self) -> bool {
        self.pp.is_some()
    }
    pub fn inner(&self) -> (f64, f64, f64) {
        (self.x_hi - self.x_lo, self.z_hi - self.z_lo, self.ceil - self.s)
    }
    pub fn fr(&self) -> M3 {
        let p = self.pp.as_ref().unwrap();
        [p.right, p.up, p.front]
    }
    /// 建物の足もと（真ん中）から 横 x・前 z・上 h m の点（街ローカル）
    pub fn at(&self, x: f64, z: f64, h: f64) -> V3 {
        let p = self.pp.as_ref().unwrap();
        sub(add(add(add(p.foot, scl(p.right, x)), scl(p.front, z)), scl(p.up, h)), self.cx)
    }
    /// 入口の前の階段と、扉の上の看板
    pub fn entrance(&self, c: &mut City, pl: &Planet, b: i64, sign_col: Option<V3>) {
        let fr = self.fr();
        let s = self.s;
        let pp = self.pp.as_ref().unwrap();
        let q = sub(add(pp.foot, scl(pp.front, self.front_out + 1.5)), pl.center);
        let (g, _) = P::ground1(pl, np::unit(q));
        let drop = pp.top - g;
        let rise = s + drop;
        let width = (2 * self.dw + 1) as f64 * s / 2.0;
        let hw = (2.0 * width / STEP).ceil().max(1.0) * STEP / 2.0;
        let n = (rise / STEP).ceil() as i64 - 1;
        for k in 0..n.max(0) {
            let top = s - (k + 1) as f64 * STEP;
            let m = ((top + drop + STEP) / STEP).ceil() as i64;
            if m <= 0 {
                break;
            }
            let mf = m as f64;
            c.add(self.at(0.0, self.front_out + (k as f64 + 0.5) * STEP, top - mf * STEP / 2.0), fr, [hw, mf * STEP / 2.0, STEP / 2.0], CONC, None, true, b, "stair");
        }
        if let Some(col) = sign_col {
            let h = s * (self.dh + 1) as f64 + 0.6;
            c.add(self.at(0.0, self.front_out + 0.1, h), fr, [(width + 1.0).min(4.0), 0.4, 0.06], col, Some(col), false, b, "sign");
            let c6 = scl(col, 0.6);
            c.add(self.at(0.0, self.front_out + 0.6, s + 0.03), fr, [width, 0.02, 0.5], c6, Some(c6), false, b, "neon");
        }
    }
    /// 中の床の上の、入口側（back なら奥）に寄せた売り場の真ん中（街ローカル）と、その広さ
    pub fn area(&self, w_max: f64, d_max: f64, back: bool) -> (V3, f64, f64) {
        let (iw, id_, _) = self.inner();
        let (w, d) = ((iw - 1.0).min(w_max), (id_ - 1.0).min(d_max));
        let xc = (self.x_lo + self.x_hi) / 2.0;
        let zc = if back { self.z_lo + d / 2.0 + 0.3 } else { self.z_hi - d / 2.0 - 0.3 };
        (self.at(xc, zc, self.s), w, d)
    }
}

struct Mine {
    b: Building,
    r: f64,
    st: f64,
}

struct Ctx<'a> {
    pl: &'a Planet,
    site: &'a Site,
    mine: Vec<Mine>,
    hosts: HashMap<String, Host>,
    used: HashSet<String>,
    spots: Vec<(f64, f64)>,
    bi: i64,
    works: bool,
    cx: V3,
}

impl<'a> Ctx<'a> {
    fn host(&mut self, k: usize) -> &Host {
        let id = self.mine[k].b.id.clone();
        if !self.hosts.contains_key(&id) {
            let h = Host::new(&self.mine[k].b, self.site, self.pl, self.cx);
            self.hosts.insert(id.clone(), h);
        }
        &self.hosts[&id]
    }
    fn faces_street(&self, k: usize) -> bool {
        // どの敷地も通りに面している。家のまとまりと、中に入れない設備は除く
        let b = &self.mine[k].b;
        b.houses.is_empty() && !super::forms::solid(b.style)
    }
    fn cands(&self, styles: &[&str], r0: f64, r1: f64, min_w: f64, min_d: f64, min_h: f64) -> Vec<usize> {
        let rr = self.site.r;
        (0..self.mine.len()).filter(|&k| {
            let m = &self.mine[k];
            if !styles.contains(&m.b.style) || !(r0 * rr <= m.r && m.r <= r1 * rr) || !self.faces_street(k) {
                return false;
            }
            let (s, nx, ny, nz) = BLD::dims(&m.b);
            !((nx - 2) as f64 * s < min_w || (nz - 2) as f64 * s < min_d || (ny - 2) as f64 * s < min_h)
        }).collect()
    }
    /// ちょうどいい建物を 1 つ（keys：建物ごとの並べる値。置けない所・使った建物・近すぎる所は飛ばす）
    fn choose(&mut self, bs: &[usize], keys: &[f64], sep: f64) -> Option<usize> {
        let mut ord: Vec<usize> = (0..bs.len()).collect();
        ord.sort_by(|a, b| keys[*a].partial_cmp(&keys[*b]).unwrap_or(std::cmp::Ordering::Equal));
        for o in ord {
            let k = bs[o];
            let (x, z, id) = (self.mine[k].b.x, self.mine[k].b.z, self.mine[k].b.id.clone());
            if self.used.contains(&id) || self.spots.iter().any(|(sx, sz)| (x - sx).hypot(z - sz) < sep) {
                continue;
            }
            if !self.host(k).ok() {
                continue;
            }
            self.used.insert(id);
            self.spots.push((x, z));
            return Some(k);
        }
        None
    }
    fn nb(&mut self) -> i64 {
        self.bi += 1;
        self.bi - 1
    }
    fn hid(&self, k: usize) -> &Host {
        &self.hosts[&self.mine[k].b.id]
    }
}

fn citizen(c: &mut City, rng: &mut Rng, h: &Host, k: usize, talk: &str) {
    let p = h.at(rng.uniform(-3.0, 3.0), h.front_out + 5.0, 0.0);
    let pp = h.pp.as_ref().unwrap();
    let wander = rng.uniform(2.0, 3.5);
    let i = citylife::add_npc(c, rng, "citizen", p, pp.front, pp.up, -1, wander);
    c.npcs[i].talk_set = talk.into();
    c.npcs[i].gossip = k % 2 == 0 && talk == "metro";
}

/// 場所 site の街（City）を作る。建てられる建物が無ければ None
pub fn build(pl: &Planet, pi: usize, site: &Site, mplan: &Plan, seed: &Seed) -> Option<City> {
    let mut keys = vec!["mega-district".to_string()];
    keys.extend(seed.keys());
    keys.push(site.id.clone());
    let mut rng = P::rng(&keys);
    let works = site.kind == "industrial";
    let mut c = City::new(&format!("{}{}-metro-{}", pl.id, pi, site.id), &site.name, "surface", pi);
    c.stype = if works { "works" } else { "metro" }.into();
    c.region = c.stype.clone();
    c.home = pi;
    let (g, _) = P::ground1(pl, site.d);
    c.x = add(pl.center, scl(site.d, g));
    let r = pl.radius;
    let c_x = c.x;
    let st_dirs = stations(mplan, site);
    let mine: Vec<Mine> = mplan.buildings.iter().filter(|b| b.site == site.id).map(|b| {
        let br = b.x.hypot(b.z);
        let st = st_dirs.iter().map(|q| P::angdist(b.dir, *q, r)).fold(None, |a: Option<f64>, x| Some(a.map_or(x, |a| a.min(x)))).unwrap_or(br);
        Mine { b: b.clone(), r: br, st }
    }).collect();
    let mut cx = Ctx { pl, site, mine, hosts: HashMap::new(), used: HashSet::new(), spots: vec![], bi: 0, works, cx: c.x };
    let talk_of = |w: bool| if w { "worker" } else { "metro" };

    // 店（role）を建物 k の中に
    let shop = |cx: &mut Ctx, c: &mut City, rng: &mut Rng, k: usize, role: &str, n: usize| {
        let b = cx.nb();
        let h = cx.hid(k);
        let (base, w, d) = h.area(14.0, 12.0, false);
        if role == "dept" {
            metro::build_dept(c, rng, base, h.fr(), w, d, b, false);
        } else {
            citylife::build_shop(c, rng, base, h.fr(), w, d, b, role, false);
        }
        if let Some(npc) = c.npcs.last_mut() {
            npc.inside = Some(h.b.id.clone());
        }
        h.entrance(c, pl, b, Some(citylife::sign(role)));
        citizen(c, rng, h, n, talk_of(cx.works));
    };
    let rooms = |cx: &mut Ctx, c: &mut City, rng: &mut Rng, k: usize, grade: &str, label: &str| {
        let b = cx.nb();
        let h = cx.hid(k);
        let (base, w, d) = h.area(12.0, 7.0, true);
        let n0 = c.homes.len();
        metro::housing(c, rng, base, h.fr(), w, d, b, grade, label);
        for hm in c.homes[n0..].iter_mut() {
            hm.inside = Some(h.b.id.clone());
        }
        h.entrance(c, pl, b, Some(citylife::sign("home")));
    };
    let st_keys = |cx: &Ctx, bs: &[usize]| -> Vec<f64> { bs.iter().map(|&k| cx.mine[k].st).collect() };

    if works {
        let bs = cx.cands(&["factory"], 0.0, 1e9, 28.0, 20.0, 6.0);
        let ks = st_keys(&cx, &bs);
        let fac = cx.choose(&bs, &ks, 0.0)?;
        let b = cx.nb();
        {
            let h = cx.hid(fac);
            let (base, w, d) = h.area(26.0, 18.0, false);
            metro::build_factory_hall(&mut c, &mut rng, base, h.fr(), w, d, b, false);
            h.entrance(&mut c, pl, b, Some(citylife::sign("factory")));
            for k in 0..2 {
                citizen(&mut c, &mut rng, h, k, "worker");
            }
        }
        let bs = cx.cands(&["warehouse", "factory"], 0.0, 1e9, 8.0, 8.0, 4.2);
        let ks = st_keys(&cx, &bs);
        if let Some(tr) = cx.choose(&bs, &ks, 60.0) {
            shop(&mut cx, &mut c, &mut rng, tr, "trader", 1);
        }
    } else {
        let office: [&str; 4] = ["office", "tower", "apartment", "mixed"];
        // 高層階：街でいちばん高いビル
        let mut towers: Vec<usize> = (0..cx.mine.len()).filter(|&k| cx.mine[k].b.style == "tower").collect();
        towers.sort_by(|a, b| cx.mine[*b].b.h.partial_cmp(&cx.mine[*a].b.h).unwrap_or(std::cmp::Ordering::Equal));
        let facing: Vec<usize> = towers.iter().cloned().filter(|&k| cx.faces_street(k)).take(6).collect();
        let list: Vec<usize> = if facing.is_empty() { towers.iter().cloned().take(6).collect() } else { facing };
        let mut top = None;
        for k in list {
            let h = cx.host(k);
            let (iw, id_, _) = h.inner();
            if h.ok() && iw >= 10.0 && id_ >= 10.0 && h.ceil > 40.0 {
                top = Some(k);
                let id = cx.mine[k].b.id.clone();
                cx.used.insert(id);
                break;
            }
        }
        if let Some(k) = top {
            let bt = cx.nb();
            let mut fbs = vec![];
            let floors: Vec<f64> = {
                let h = cx.hid(k);
                (0..3).map(|j| h.ceil - 4.5 - 14.0 * j as f64).filter(|x| *x > 30.0).collect()
            };
            for _ in &floors {
                fbs.push(cx.nb());
            }
            let h = cx.hid(k);
            let lobby = h.at((h.x_lo + h.x_hi) / 2.0, h.z_hi - 2.5, h.s);
            let nf = floors.len() as f64;
            for (j, hf) in floors.iter().enumerate() {
                let (iw, id_, _) = h.inner();
                let name = format!("{} タワー {} m の階", site.name, round_i(*hf));
                metro::build_view_floor(&mut c, &mut rng, h.at((h.x_lo + h.x_hi) / 2.0, (h.z_lo + h.z_hi) / 2.0, *hf), h.fr(), iw, id_, fbs[j], lobby,
                                        (j as f64 - (nf - 1.0) / 2.0) * 2.2, &name, Some(h.b.id.clone()), Some(bt));
            }
            h.entrance(&mut c, pl, bt, Some([0.4, 0.9, 1.0]));
        }
        let rr = site.r;
        // (役目, 候補, 並べ方：0 駅から・1 真ん中から・2 0.25R から・3 乱数)
        let picks: Vec<(&str, Vec<usize>, u8)> = vec![
            ("dept", { let v = cx.cands(&["dept"], 0.0, 0.9, 12.0, 10.0, 4.2); if v.is_empty() { cx.cands(&["tower", "office"], 0.0, 0.6, 12.0, 10.0, 4.2) } else { v } }, 1),
            ("estate", cx.cands(&office, 0.0, 0.5, 8.0, 8.0, 4.2), 0),
            ("trader", cx.cands(&office, 0.0, 0.4, 8.0, 8.0, 4.2), 2),
            ("dept", cx.cands(&["store", "office", "mixed", "apartment"], 0.55, 0.9, 12.0, 10.0, 4.2), 3),
            ("estate", cx.cands(&office, 0.5, 0.9, 8.0, 8.0, 4.2), 3),
            ("trader", cx.cands(&office, 0.45, 0.9, 8.0, 8.0, 4.2), 3),
        ];
        let mut n = 0;
        for (role, bs, how) in picks {
            let ks: Vec<f64> = bs.iter().map(|&k| match how {
                0 => cx.mine[k].st,
                1 => cx.mine[k].r,
                2 => (cx.mine[k].r - 0.25 * rr).abs(),
                _ => rng.random(),
            }).collect();
            if let Some(k) = cx.choose(&bs, &ks, 150.0) {
                shop(&mut cx, &mut c, &mut rng, k, role, n);
                n += 1;
            }
        }
        // 部屋：駅近 2 棟・郊外のふつうの部屋 2 棟
        for (grade, label, bs, rand) in [
            ("station", "駅前", cx.cands(&["apartment", "mixed", "office"], 0.0, 0.6, 9.0, 10.5, 4.2), false),
            ("normal", "", cx.cands(&["apartment", "slab", "mixed"], 0.4, 0.95, 9.0, 10.5, 4.2), true),
        ] {
            for _ in 0..2 {
                let ks: Vec<f64> = bs.iter().map(|&k| if rand { rng.random() } else { cx.mine[k].st }).collect();
                if let Some(k) = cx.choose(&bs, &ks, 60.0) {
                    rooms(&mut cx, &mut c, &mut rng, k, grade, label);
                }
            }
        }
    }
    // 道に面した建物の前を歩く住民（A-24）
    let street: Vec<usize> = (0..cx.mine.len()).filter(|&k| cx.faces_street(k)).collect();
    let order = rng.permutation(street.len());
    let mut walk: Vec<(f64, f64)> = vec![];
    for k in order {
        if walk.len() >= STREET_NPCS {
            break;
        }
        let bk = street[k];
        let (x, z) = (cx.mine[bk].b.x, cx.mine[bk].b.z);
        if walk.iter().any(|(wx, wz)| (x - wx).hypot(z - wz) < STREET_NPC_SEP) {
            continue;
        }
        if !cx.host(bk).ok() {
            continue;
        }
        walk.push((x, z));
        let h = cx.hid(bk);
        citizen(&mut c, &mut rng, h, walk.len(), talk_of(works));
    }
    // 地下街：駅のそばの店と、通りを歩く住民
    for m in mplan.malls.iter().filter(|m| m.site == site.id) {
        let at = |p: V3, up: V3| sub(add(add(pl.center, p), scl(up, 0.02)), c_x);
        if let Some((s, d)) = m.shop.and_then(|s| Some((s, m.front(s)?))) {
            let (p, f) = m.spot(s, r);
            let z = [f[0], f[2], scl(f[0], -1.0), scl(f[2], -1.0)][d];
            let b = cx.nb();
            // 店の殻は、ほかの店先と同じ（under::hall）
            let fr = [np::cross(f[1], z), f[1], z];
            citylife::signboard(&mut c, at(p, f[1]), fr, 1.4, 2.5, 2.5, b, "trader");
            citylife::furnish_shop(&mut c, &mut rng, at(p, f[1]), fr, 3.5, 3.5, b, "trader", 3.0);
        }
        let ways: Vec<usize> = (0..m.role.len()).filter(|&k| m.role[k] == Use::Street).collect();
        for (n, k) in ways.into_iter().step_by(5).enumerate() {
            let (p, f) = m.spot(k, r);
            let i = citylife::add_npc(&mut c, &mut rng, "citizen", at(p, f[1]), f[2], f[1], -1, 1.2);
            c.npcs[i].talk_set = "metro".into();
            c.npcs[i].gossip = n % 2 == 0;
        }
    }
    // 旧街道を歩く住民
    if let Some(t) = &site.town {
        let mut n = 0;
        for s in t.streets.iter().filter(|s| s.rank == streets::OLD) {
            for q in streets::resample(&s.p, 45.0) {
                if n >= OLD_NPCS || q[0].hypot(q[1]) > 1.4 * streets::CORE * site.r || t.relief.wet(q) {
                    continue;
                }
                let d = P::along(site.d, &site.f, q[0], q[1], r);
                let f = P::frame(d, Some(site.f[2]));
                let i = citylife::add_npc(&mut c, &mut rng, "citizen", sub(add(pl.center, scl(d, P::ground1(pl, d).0)), c_x), f[2], f[1], -1, 3.0);
                c.npcs[i].talk_set = "metro".into();
                c.npcs[i].gossip = n % 2 == 0;
                n += 1;
            }
        }
    }
    if c.parts.is_empty() {
        return None;
    }
    blockify::extract(&mut c);
    c.finish();
    c.radius = c.radius.max(blockify::extent(&c) + 1.0);
    Some(c)
}
