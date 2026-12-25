//! ワールド：ブロックを置く・消す・掘る・崩れる。資源の支払い（MOD が決める）。担当：ワールド。

use std::collections::HashSet;

use super::World;
use crate::core::construct::{Construct, DevIn, Device, Spawn, VoxelIn, CORNER_BITS, DIRS, DIR_NAMES};
use crate::core::hooks::{Cost, Hit, Item};
use crate::util::v3::{self, M3, V3};
use crate::util::{Dict, Val, ValExt};

/// 定義の cost（{資源: 量}）を Cost に
fn cost_of(d: Option<&Val>) -> Cost {
    let mut c = Cost::new();
    if let Some(Val::Object(o)) = d.and_then(|d| d.get("cost")) {
        for (k, v) in o {
            c.insert(k.clone(), crate::util::val::as_f64(v).unwrap_or(0.0));
        }
    }
    c
}

/// 上方向 up に立てた回転（列がローカルの x, y, z の世界の向き。元の content.rot_for）
pub fn rot_for(up: V3) -> M3 {
    let u = v3::unit(up);
    let f = v3::unit(v3::cross([1.0, 0.0, 0.0], u));
    let r = v3::cross(u, f);
    [[r[0], u[0], f[0]], [r[1], u[1], f[1]], [r[2], u[2], f[2]]]
}

/// ボクセルの並びから構築物を作る（origin：格子の原点、rot：列がローカルの軸、name：名前）
pub fn make_construct(world: &World, vox: &[VoxelIn], origin: V3, rot: &M3, size: f64, name: &str,
                      links: Option<std::collections::BTreeSet<crate::core::construct::LinkKey>>) -> Construct {
    let sp = Spawn { origin, rotation: *rot, ..Default::default() };
    let mut c = Construct::from_voxels(world.registry.clone(), vox, &sp, size, links, false);
    c.name = name.to_string();
    c
}

/// 置くときの向き：列が (右, 上, 前)
pub fn frame_of(up: V3, look: V3) -> M3 {
    let mut fwd = v3::madd(look, up, -v3::dot(look, up));
    if v3::norm(fwd) < 1e-6 {
        fwd = v3::cross(up, [1.0, 0.0, 0.0]);
    }
    let fwd = v3::unit(fwd);
    let right = v3::cross(up, fwd);
    [[right[0], up[0], fwd[0]], [right[1], up[1], fwd[1]], [right[2], up[2], fwd[2]]]
}

impl World {
    /// 置く・読み込む費用を払う（資源のルールを持つ MOD が決める。払えなければ false）
    pub fn pay(&mut self, cost: &Cost) -> bool {
        let list = self.addons.clone();
        for a in list {
            if let Ok(mut a) = a.try_borrow_mut() {
                if !a.pay(self, cost) {
                    return false;
                }
            }
        }
        true
    }
    pub fn refund(&mut self, cost: &Cost) {
        self.each_addon(|a, w| a.refund(w, cost));
    }

    /// 機器を置いた：クリエイティブならタンクは燃料満タン。MOD に知らせる
    pub fn device_placed(&mut self, cid: &str, i: usize) {
        let creative = self.creative();
        let reg = self.registry.clone();
        let Some(c) = self.constructs.get_mut(cid) else { return };
        let Some(Some(d)) = c.devs.get_mut(i) else { return };
        if creative {
            // クリエイティブ：置いたタンクは燃料満タン（E で中身を切り替え）
            if let Some(dd) = reg.get("devices", &d.def) {
                if dd.s("type", "") == "tank" {
                    let cap = dd.get("params").map_or(0.0, |p| p.f("capacity", 0.0));
                    d.state.insert("contents".into(), serde_json::json!({"fuel": cap}));
                }
            }
        }
        self.each_addon(|a, w| a.on_device_placed(w, cid, i));
    }

    /// そのアイテムを今使えるか（MOD が絞っていれば従う）
    pub fn item_allowed(&mut self, item: &Item) -> bool {
        !self.addons.clone().iter().any(|a| a.try_borrow_mut().ok().and_then(|mut a| a.item_allowed(self, item)) == Some(false))
    }
    pub fn blueprints_allowed(&mut self) -> bool {
        !self.addons.clone().iter().any(|a| a.try_borrow_mut().ok().and_then(|mut a| a.blueprints_allowed(self)) == Some(false))
    }
    /// ブロックプログラムのパレットに出す分類（None なら全部）。MOD の答えの共通部分
    pub fn block_categories(&mut self) -> Option<HashSet<String>> {
        let mut out: Option<HashSet<String>> = None;
        for a in self.addons.clone() {
            let Ok(mut a) = a.try_borrow_mut() else { continue };
            if let Some(s) = a.block_categories(self) {
                out = Some(match out {
                    None => s,
                    Some(o) => o.intersection(&s).cloned().collect(),
                });
            }
        }
        out
    }
    pub fn block_allowed(&mut self, kind: &str) -> bool {
        !self.addons.clone().iter().any(|a| a.try_borrow_mut().ok().and_then(|mut a| a.block_allowed(self, kind)) == Some(false))
    }

    /// アイテムの費用（素材は素材の、機器は機器の cost）
    pub fn item_cost(&self, item: &Item) -> Cost {
        match item {
            Item::Material(id) => cost_of(self.registry.get("materials", id).or_else(|| self.registry.get("materials", "rock"))),
            Item::Device(id) => cost_of(self.registry.get("devices", id)),
        }
    }

    /// 置く。hit が構築物のブロックならその面の隣に、地面・水面・MOD の置ける所なら新しい構築物、何も無ければ目の前 3 m に
    pub fn place(&mut self, hit: Option<&Hit>, item: &Item, dir_index: usize, look_dir: V3) -> bool {
        if crate::net::sync::is_client(self) {
            // マルチプレイの参加者：ホストのワールドで置く
            let x = serde_json::json!({"item": [item.kind(), item.id()], "dir": dir_index, "air": hit.is_none()});
            crate::net::sync::forward_act(self, "place", Some(look_dir), x);
            return true;
        }
        if !self.item_allowed(item) {
            self.message("それは今はまだ使えません（物語が進むと使えるようになります）");
            return false;
        }
        let (mat, mut dev): (String, Option<DevIn>) = match item {
            Item::Material(id) => (id.clone(), None),
            Item::Device(id) => {
                let m = self.registry.get("devices", id).map(|d| d.s("material", "steel").to_string()).unwrap_or_else(|| "steel".into());
                (m, Some(DevIn::new(id, dir_index.min(5) as i64)))
            }
        };
        let look = look_dir;
        if let Some(h) = hit.filter(|h| h.kind == "voxel") {
            let cid = h.construct.clone().unwrap_or_default();
            let Some(c) = self.constructs.get(&cid) else { return false };
            let (i, face) = (h.index, h.face.min(5));
            if i >= c.n() {
                return false;
            }
            let du = DIRS[face];
            let cell0 = c.cells[i];
            let cell = [cell0[0] + du[0], cell0[1] + du[1], cell0[2] + du[2]];
            if c.index.contains_key(&cell) {
                self.message("そこには既にボクセルがあります");
                return false;
            }
            let fm = crate::core::devices::vox_frame(c, i);
            let size = c.size;
            let (axis, sign) = (face / 2, if face % 2 == 0 { 1.0 } else { -1.0 });
            let m = c.voxel_center(i);
            let ctr = v3::madd(m, fm[axis], sign * size);
            let mut verts = [[0.0; 3]; 8];
            for (k, cb) in CORNER_BITS.iter().enumerate() {
                let l = [(cb[0] - 0.5) * size, (cb[1] - 0.5) * size, (cb[2] - 0.5) * size];
                verts[k] = v3::add(ctr, v3::vm(l, &fm));
            }
            self.hinge_side(dev.as_mut(), &fm, look);
            if self.blocked(ctr, size) {
                return false;
            }
            if !self.pay(&self.item_cost(item)) {
                return false;
            }
            let c = self.constructs.get_mut(&cid).unwrap();
            if let Some(ni) = c.add_voxel(cell, &mat, dev.as_ref(), &verts) {
                self.device_placed(&cid, ni);
            }
            return true;
        }
        // 何もない所・地面 → 新しい構築物
        let size = self.settings.f("voxel_size", 0.5);
        let placeable = hit.map_or(false, |h| h.extra.b("placeable", false));
        let (up, ctr) = match hit {
            Some(h) if h.kind == "terrain" || h.kind == "water" || placeable => (h.normal, v3::madd(h.point, h.normal, size * 0.55)),
            _ => {
                let pp = self.player().pos;
                let up = self.nearest_planet(pp).map_or([0.0, 1.0, 0.0], |k| self.planets[k].up(pp));
                (up, v3::madd(self.player().eye(), look, 3.0))
            }
        };
        if self.blocked(ctr, size) {
            return false;
        }
        let rm = frame_of(up, look);
        self.hinge_side(dev.as_mut(), &v3::transpose(&rm), look);
        if !self.pay(&self.item_cost(item)) {
            return false;
        }
        let origin = v3::sub(ctr, v3::mv(&rm, [0.5 * size; 3]));
        let vox = vec![VoxelIn { cell: [0, 0, 0], mat, dev }];
        let c = make_construct(self, &vox, origin, &rm, size, "構築物", None);
        let cid = self.add_construct(c);
        self.device_placed(&cid, 0);
        if let Some(h) = hit.filter(|_| placeable) {
            let h = h.clone();
            self.each_addon(|a, w| a.on_placed(w, &h, &cid));
        }
        true
    }

    /// ヒンジを置くとき：曲がる側を、置くときに見ている向きで決める（frame の行がローカルの軸）
    fn hinge_side(&mut self, dev: Option<&mut DevIn>, frame: &M3, look: V3) {
        let Some(dev) = dev else { return };
        let dir = dev.dir.unwrap_or(2).rem_euclid(6) as usize;
        let probe = Device { def: dev.def.clone(), dir, name: String::new(), state: Dict::new() };
        if !crate::core::actuator::is_hinge_dev(Some(&probe), Some(&self.registry)) {
            return;
        }
        let side = crate::core::actuator::act_side_toward(frame, dir, look).min(5);
        dev.state.get_or_insert_with(Dict::new).insert("hinge".into(), Val::from(side as i64));
        self.message(&format!("ヒンジ：+ の角度で {} 側へ倒れます（置くときに見ていた側。-90〜+90°。R で出力の向き）", DIR_NAMES[side]));
    }

    /// そこにプレイヤーがいて置けないか（いればメッセージを出して true）
    fn blocked(&mut self, ctr: V3, size: f64) -> bool {
        let me = self.actor;
        let mut msg = None;
        'outer: for (k, p) in self.players.iter().enumerate() {
            let (h, r) = (p.height(), p.radius());
            for off in [0.0, h - 2.0 * r] {
                if v3::dist(v3::madd(p.pos, p.up, off), ctr) < size * 0.5 + r * 0.9 {
                    msg = Some(if k == me { "自分の位置には置けません".to_string() } else { format!("{} がいる所には置けません", p.name) });
                    break 'outer;
                }
            }
        }
        match msg {
            Some(m) => {
                self.message(&m);
                true
            }
            None => false,
        }
    }

    /// ブロックを消す（費用は戻す）。分かれた部分は別の構築物に
    pub fn remove(&mut self, hit: Option<&Hit>) -> bool {
        if crate::net::sync::is_client(self) {
            let look = crate::net::sync::look_at(self, hit);
            crate::net::sync::forward_act(self, "remove", look, serde_json::json!({}));
            return true;
        }
        let Some(h) = hit.filter(|h| h.kind == "voxel") else { return false };
        let cid = h.construct.clone().unwrap_or_default();
        let i = h.index;
        let Some(c) = self.constructs.get(&cid) else { return false };
        if i >= c.n() {
            return false;
        }
        let cell = c.cells[i];
        let item = match &c.devs[i] {
            Some(d) => Item::Device(d.def.clone()),
            None => Item::Material(crate::core::paint::base(&c.mats[i]).to_string()),
        };
        for p in &mut self.players {
            if p.seated.as_ref().map_or(false, |s| s.0 == cid && s.1 == cell) {
                p.seated = None;
            }
        }
        let c = self.constructs.get_mut(&cid).unwrap();
        c.remove_voxels(&[i as i64]);
        let parts = if c.n() == 0 { None } else { Some(c.split()) };
        let cost = self.item_cost(&item);
        self.refund(&cost);
        match parts {
            None => {
                self.constructs.shift_remove(&cid);
            }
            Some(ps) => {
                for p in ps {
                    self.add_part(&cid, p);
                }
            }
        }
        true
    }

    /// ホイールクリック：狙っているブロックを塗る（X-80）。hex："rrggbb"、空なら塗装をはがす。機器も塗れる。塗れたら true
    pub fn paint(&mut self, hit: Option<&Hit>, hex: &str) -> bool {
        if crate::net::sync::is_client(self) {
            let look = crate::net::sync::look_at(self, hit);
            crate::net::sync::forward_act(self, "paint", look, serde_json::json!({"color": hex}));
            return true;
        }
        let Some(h) = hit.filter(|h| h.kind == "voxel") else { return false };
        let Some(c) = h.construct.as_ref().and_then(|id| self.constructs.get_mut(id)) else { return false };
        let Some(m) = c.mats.get_mut(h.index) else { return false };
        let new = crate::core::paint::painted(m, Some(hex).filter(|x| !x.is_empty()));
        if *m == new {
            return false;
        }
        *m = new;
        c.version += 1; // 見た目・保存・通信に知らせる（形と物理は変わらない）
        true
    }

    /// 左クリック：地面を掘る（資源は MOD が受け取る）。水面は MOD が使えば使う
    pub fn dig(&mut self, hit: Option<&Hit>, radius: f64) -> bool {
        if crate::net::sync::is_client(self) {
            let look = crate::net::sync::look_at(self, hit);
            crate::net::sync::forward_act(self, "dig", look, serde_json::json!({}));
            return true;
        }
        let Some(h) = hit else { return false };
        if h.kind == "water" {
            let h = h.clone();
            return self.ask_addons(|a, w| a.on_water(w, &h).then_some(())).is_some();
        }
        if h.kind != "terrain" && h.kind != "tree" {
            return false;
        }
        let Some(pi) = h.planet.filter(|&k| k < self.planets.len()) else { return false };
        if h.kind == "tree" {
            // 木を切る（X-82）。その木はもう生えない
            let pl = &mut self.planets[pi];
            pl.felled.push(v3::sub(h.point, pl.center));
            let items = crate::core::flora::SPECIES.get(h.extra.i("sp", 0).max(0) as usize).map_or(&[][..], |s| s.3);
            self.each_addon(|a, w| a.on_harvest(w, items));
            return true;
        }
        let grass = self.planets[pi].grass_at(h.point);
        let pl = &mut self.planets[pi];
        let res = pl.resource_at(h.point); // 掘る前の場所で判定
        pl.update_water(0.0); // 今までの穴の水を確かめておく（新しい穴は底から満ちる）
        pl.dig(h.point, radius);
        self.cave_in(pi, h.point, radius);
        let h = h.clone();
        self.each_addon(|a, w| a.on_dig(w, &h, &res));
        if grass {
            self.each_addon(|a, w| a.on_harvest(w, &[("plant", 3.0)]));
        }
        true
    }

    /// 掘った穴の上が薄い（地中を掘って天井が薄い・深く掘って穴の縁が張り出した）とき、上を崩す：
    /// 穴の上に縦の掘削跡を足して地表まで開け、崩れた土を土のブロックのかたまり（構築物）として落とす
    pub fn cave_in(&mut self, pi: usize, point: V3, radius: f64) {
        let pl = &self.planets[pi];
        let ctr = pl.center;
        let c = v3::sub(point, ctr);
        let rc = v3::norm(c);
        if rc < 1e-6 || radius <= 0.0 {
            return;
        }
        let up = v3::scl(c, 1.0 / rc);
        let surf = pl.surface_radius_exact(&[up])[0];
        let roof = surf - (rc + radius); // 穴の上の土の厚さ（負なら地表に開いている）
        let depth = surf - rc; // 穴の中心の深さ
        let roof_min = (radius * 1.2).clamp(1.0, 3.0);
        let thin_roof = roof > 0.0 && roof < roof_min;
        let overhang = roof <= 0.0 && depth > radius * 0.5;
        if !(thin_roof || overhang) {
            return;
        }
        // 上がまだ土か（すでに掘ってあれば崩す物は無い）
        let rf = if up[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
        let t1 = v3::unit(v3::cross(up, rf));
        let t2 = v3::cross(up, t1);
        let top = surf + 0.2;
        let rr = radius * 0.9;
        // 崩れる所の土（0.5 m おきの点で、今は土の所）
        let mut pts: Vec<V3> = vec![];
        let mut h = rc + radius * 0.5;
        while h < top {
            let mut x = -rr;
            while x <= rr {
                let mut y = -rr;
                while y <= rr {
                    if x * x + y * y <= rr * rr {
                        pts.push(v3::add(v3::add(v3::madd(ctr, up, h), v3::scl(t1, x)), v3::scl(t2, y)));
                    }
                    y += 0.5;
                }
                x += 0.5;
            }
            h += 0.5;
        }
        if pts.is_empty() {
            return;
        }
        let sd = pl.sdf(&pts);
        let solid = sd.iter().filter(|d| **d < -0.1).count();
        if solid < 2 {
            return;
        }
        // 縦に掘削跡を重ねて地表まで開ける
        let step = rr * 0.8;
        let mut k = 1.0;
        loop {
            let h = rc + step * k;
            self.planets[pi].dig(v3::madd(ctr, up, h), rr);
            if h - rr > top {
                break;
            }
            k += 1.0;
            if k > 40.0 {
                break;
            }
        }
        // 崩れた土：開けた縦穴の真ん中に、下から積んで落とす（壁にめり込まないように）。穴が太ければ 2×2×2 のかたまり
        // （1 m 角）、細ければ 1 ブロック。数は崩れた土の量まで（多すぎるときは 8 個まで）
        let big = rr >= 0.8;
        let per = if big { 8 } else { 1 };
        let edge = if big { 1.0 } else { 0.5 };
        let n_chunk = ((solid + per - 1) / per).clamp(1, 8);
        let rot = rot_for(up);
        let soil = if self.registry.get("materials", "soil").is_some() { "soil" } else { "clay" };
        let h0 = rc - radius * 0.5;
        for q in 0..n_chunk {
            let h = h0 + q as f64 * (edge + 0.15);
            if h + edge > top + 2.0 {
                break;
            }
            // かたまりの真ん中が縦穴の軸に来るように（from_voxels の原点はブロック (0,0,0) の中心）
            let half = (edge - 0.5) * 0.5;
            let off = v3::mv(&rot, [half; 3]);
            let o = v3::sub(v3::madd(ctr, up, h), off);
            let k = if big { 2 } else { 1 };
            let mut vox: Vec<VoxelIn> = vec![];
            for x in 0..k {
                for y in 0..k {
                    for z in 0..k {
                        vox.push(VoxelIn::new([x, y, z], soil));
                    }
                }
            }
            let cn = make_construct(self, &vox, o, &rot, 0.5, "崩れた土", None);
            self.add_construct(cn);
        }
        self.message("掘った穴の上が崩れた");
    }
}
