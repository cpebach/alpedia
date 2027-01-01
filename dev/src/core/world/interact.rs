//! ワールド：ジェットパック・触る（E）・OBJ の書き出しと読み込み。担当：ワールド。

use crate::core::objio::{self, ImportData, Voxel};
use super::World;
use crate::core::construct::{DevIn, VoxelIn};
use crate::core::hooks::{Cost, Hit, Item};
use crate::util::v3::{self, M3, V3};
use crate::util::ValExt;

/// 読み込んだ物を置く向き：列が (右, 上, 前)
fn frame_of_import(up: V3, look: V3) -> M3 {
    let fwd = v3::madd(look, up, -v3::dot(look, up));
    let fwd = if v3::norm(fwd) > 1e-6 { v3::unit(fwd) } else { v3::cross(up, [1.0, 0.0, 0.0]) };
    let right = v3::cross(up, fwd);
    [[right[0], up[0], fwd[0]], [right[1], up[1], fwd[1]], [right[2], up[2], fwd[2]]]
}

impl World {
    /// ジェットパックを使えるか（燃料などは MOD が決める）：(使えるか, 噴射の向き)
    pub fn jetpack(&mut self, player: usize, dt: f64, thrust_dir: V3) -> (bool, V3) {
        let mut flying = self.players[player].jetpack;
        let mut td = thrust_dir;
        for a in self.addons.clone() {
            if !flying {
                break;
            }
            let Ok(mut a) = a.try_borrow_mut() else { continue };
            if let Some((f, d)) = a.jetpack(self, player, dt, td) {
                flying = f;
                td = d;
            }
        }
        (flying, td)
    }

    /// 人の体（足・胴・頭の 3 球）が、足の球の中心を p にして入る
    fn body_fits(&mut self, k: usize, p: V3) -> bool {
        let (up, r, h) = (self.players[k].up, self.players[k].radius(), self.players[k].height());
        let top = h - 2.0 * r;
        [0.0, top * 0.5, top].iter().all(|off| {
            let c = v3::madd(p, up, *off);
            self.planets.iter().all(|pl| pl.sdf_grad(&[c], crate::phys::shape_api::SDF_EPS).0[0] > r * 0.8)
                && self.voxel_contacts(c, r * 0.95).is_empty()
                && self.push_sphere(c, r * 0.95).is_empty()
        })
    }
    /// 席を降りた所が狭くて立てないとき、いちばん近い立てる場所へ出す（傾いて着いたロケットなどで、壁に挟まって出られなくなる。X-116）
    fn step_out(&mut self, k: usize) {
        let (p0, up) = (self.players[k].pos, self.players[k].up);
        if self.body_fits(k, p0) {
            return;
        }
        let x = v3::unit(v3::cross(up, if up[0].abs() < 0.8 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] }));
        let y = v3::cross(up, x);
        let mut spots = vec![];
        for d in 0..14 {
            let d = d as f64 * 0.5;
            for h in -4..9 {
                let h = h as f64 * 0.5;
                for a in 0..if d == 0.0 { 1 } else { 12 } {
                    let a = a as f64 * std::f64::consts::PI / 6.0;
                    let q = v3::madd(v3::madd(v3::madd(p0, x, d * a.cos()), y, d * a.sin()), up, h);
                    spots.push(((d * d + h * h).sqrt(), q));
                }
            }
        }
        spots.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut best: Option<(f64, V3)> = None;
        for (l, q) in spots {
            if best.map_or(false, |b| b.0 <= l) {
                break;
            }
            if self.body_fits(k, q) {
                // 高い所より、すぐ下に足場のある所
                let drop = self.raycast(q, v3::scl(up, -1.0), 6.0).map_or(6.0, |h| h.t);
                let s = l + drop * 0.5;
                if best.map_or(true, |b| s < b.0) {
                    best = Some((s, q));
                }
            }
        }
        if let Some((_, q)) = best {
            self.players[k].pos = q;
        }
    }

    /// E：座っていれば降りる。機器なら座る・MOD・ベッド・タンクの中身・アクチュエーター・機器ごとの動作。ブロックなら説明
    pub fn interact(&mut self, hit: Option<&Hit>) {
        if crate::net::sync::is_client(self) {
            let look = crate::net::sync::look_at(self, hit);
            let x = crate::net::sync::interact_extra(self, hit);
            crate::net::sync::forward_act(self, "interact", look, x);
            return;
        }
        let k = self.actor.min(self.players.len() - 1);
        if self.players[k].seated.is_some() {
            self.players[k].seated = None;
            self.step_out(k);
            self.message("操縦席から降りました");
            return;
        }
        let Some(h) = hit.filter(|h| h.kind == "voxel") else { return };
        let cid = h.construct.clone().unwrap_or_default();
        let i = h.index;
        let Some(c) = self.constructs.get(&cid) else { return };
        if i >= c.n() {
            return;
        }
        let cname = c.name.clone();
        if let Some(d) = c.devs[i].clone() {
            let dd = self.registry.get("devices", &d.def).cloned();
            let dtype = dd.as_ref().map(|x| x.s("type", "").to_string());
            if dtype.as_deref() == Some("seat") {
                let cell = c.cells[i];
                self.players[k].seated = Some((cid.clone(), cell));
                self.message(&format!("{cname} の操縦席に座りました（E で降りる）"));
                return;
            }
            if let Some(m) = self.ask_addons(|a, w| a.interact_device(w, &cid, i).filter(|m| !m.is_empty())) {
                self.message(&m);
                return;
            }
            // ベッド・エレベーター（A-31）
            if let Some(m) = crate::core::bedlift::interact(self, &cid, i, k) {
                self.message(&m);
                return;
            }
            if dtype.as_deref() == Some("tank") {
                // E でタンクの中身を 燃料満タン → 空気満タン → 空 と切り替え
                let cap = dd.as_ref().and_then(|x| x.get("params")).map_or(0.0, |p| p.f("capacity", 0.0));
                let c = self.constructs.get_mut(&cid).unwrap();
                let dv = c.devs[i].as_mut().unwrap();
                let dn = dv.name.clone();
                let cont = crate::util::val::obj_mut(&mut dv.state, "contents");
                let msg = if cont.f("fuel", 0.0) >= cap * 0.99 {
                    cont.clear();
                    cont.insert("air".into(), crate::util::val::num(cap));
                    format!("{dn}: 空気を満タンにしました（E で空に）")
                } else if cont.f("air", 0.0) >= cap * 0.99 {
                    cont.clear();
                    format!("{dn}: 空にしました（E で燃料満タン）")
                } else {
                    cont.clear();
                    cont.insert("fuel".into(), crate::util::val::num(cap));
                    format!("{dn}: 燃料を満タンにしました（E で空気に）")
                };
                self.message(&msg);
                return;
            }
            if dtype.as_deref() == Some("actuator") {
                let m = crate::core::actuator::act_execute_preset(self, &cid, i);
                self.message(&m);
                return;
            }
            if let Some(m) = crate::core::devices::dev_interact(self, &cid, i) {
                if !m.is_empty() {
                    self.message(&m);
                }
            }
            return;
        }
        if let Some(m) = self.ask_addons(|a, w| a.interact(w, &cid, i).filter(|m| !m.is_empty())) {
            self.message(&m);
            return;
        }
        let c = &self.constructs[&cid];
        let mname = self.registry.material_val(&c.mats[i]).s("name", &c.mats[i]).to_string();
        let msg = format!("{cname}: {mname} / ボクセル {} / 質量 {:.1} t", c.n(), c.total_mass() / 1000.0);
        self.message(&msg);
    }

    // ------------------------------------------------------------------ OBJ
    /// 構築物を exports/ に書き出す
    pub fn export_obj(&mut self, cid: &str) -> Result<std::path::PathBuf, String> {
        let c = self.constructs.get(cid).ok_or_else(|| format!("構築物 {cid} がありません"))?;
        let safe: String = c.name.chars().map(|ch| if ch.is_alphanumeric() || ch == '-' || ch == '_' { ch } else { '_' }).collect();
        let name = format!("{safe}_{}", c.id.chars().take(4).collect::<String>());
        let ed = self.dir.join("exports");
        let path = objio::export_construct(c, &ed, &name, Some(&self.dir.join("scripts")))?;
        self.message(&format!("OBJ 出力: exports/{}", path.file_name().and_then(|n| n.to_str()).unwrap_or("")));
        Ok(path)
    }

    /// ボクセル一覧を置くのに必要な資源（機器は機器の費用、それ以外は素材の費用）
    pub fn voxels_cost(&self, voxels: &[Voxel]) -> Cost {
        let mut total = Cost::new();
        for v in voxels {
            let item = match v.dev.as_ref().and_then(DevIn::from_val) {
                Some(d) => Item::Device(d.def),
                None => Item::Material(v.mat.clone()),
            };
            for (k, x) in self.item_cost(&item) {
                *total.entry(k).or_insert(0.0) += x;
            }
        }
        total
    }

    /// OBJ・設計図を読み込んで置く
    pub fn import_obj(&mut self, path: &std::path::Path, position: Option<V3>, look_dir: Option<V3>) -> Option<String> {
        match objio::import_construct(&self.registry, path, None, None, None, 200_000) {
            Ok(d) => self.place_import(d, position, look_dir),
            Err(e) => {
                self.message(&format!("読み込めません: {e}"));
                None
            }
        }
    }

    /// 読み込んだ構築物をプレイヤーの前に置く。サバイバルでは資源を払う。置いた構築物の id
    pub fn place_import(&mut self, data: ImportData, position: Option<V3>, look_dir: Option<V3>) -> Option<String> {
        if crate::net::sync::is_client(self) {
            let x = serde_json::json!({"data": crate::net::sync::pack_import(&data)});
            crate::net::sync::forward_act(self, "import", look_dir, x);
            self.message(&format!("読み込み: {}（ホストに送りました）", data.name));
            return None;
        }
        if data.voxels.is_empty() {
            self.message("ボクセルが0個でした");
            return None;
        }
        if !self.pay(&self.voxels_cost(&data.voxels)) {
            return None;
        }
        let size = data.size;
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for v in &data.voxels {
            let c = v.cell;
            for k in 0..3 {
                lo[k] = lo[k].min(c[k] as f64);
                hi[k] = hi[k].max(c[k] as f64);
            }
        }
        let pp = self.player().pos;
        let pl = self.nearest_planet(pp);
        let up = pl.map_or([0.0, 1.0, 0.0], |k| self.planets[k].up(pp));
        let look = look_dir.unwrap_or([0.0, 0.0, 1.0]);
        let rm = frame_of_import(up, look);
        let fwd = [rm[0][2], rm[1][2], rm[2][2]];
        let ext = [(hi[0] - lo[0] + 1.0) * size, (hi[1] - lo[1] + 1.0) * size, (hi[2] - lo[2] + 1.0) * size];
        let position = position.unwrap_or_else(|| {
            let em = ext[0].max(ext[1]).max(ext[2]);
            let mut base = v3::madd(pp, fwd, em * 0.7 + 3.0);
            if let Some(k) = pl {
                // 地表の上に置く
                let dd = self.planets[k].sdf(&[base])[0];
                base = v3::add(v3::madd(base, up, -dd), v3::scl(up, 0.5));
            }
            base
        });
        let lmin = v3::scl(lo, size);
        let co = [ext[0] / 2.0 + lmin[0], lmin[1], ext[2] / 2.0 + lmin[2]];
        let origin = v3::sub(position, v3::mv(&rm, co));
        let vox: Vec<VoxelIn> = data.voxels.iter().map(|v| VoxelIn { cell: v.cell, mat: v.mat.clone(), dev: v.dev.as_ref().and_then(DevIn::from_val) }).collect();
        let mut c = super::edit::make_construct(self, &vox, origin, &rm, size, &data.name, data.links.clone());
        c.storage = data.storage.clone();
        let n = c.n();
        let cid = self.add_construct(c);
        // 一緒に入っていたプログラムを scripts へ（同じ名前で中身が違うものがあれば上書きしない）
        let sdir = self.dir.join("scripts");
        let _ = std::fs::create_dir_all(&sdir);
        let mut kept = vec![];
        for (f, text) in &data.scripts {
            if f.contains('/') || f.contains('\\') || f.contains("..") {
                continue;
            }
            let fp = sdir.join(f);
            if !fp.exists() {
                let _ = std::fs::write(&fp, text);
            } else if std::fs::read_to_string(&fp).ok().as_deref() != Some(text.as_str()) {
                kept.push(f.clone());
            }
        }
        if !kept.is_empty() {
            self.message(&format!("同じ名前のプログラムが既にあるので、そちらを使います: {}", kept.join(", ")));
        }
        self.message(&format!("読み込み: {}（{n} ボクセル）", data.name));
        Some(cid)
    }
}
