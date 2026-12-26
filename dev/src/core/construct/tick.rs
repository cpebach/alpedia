//! 構築物：物理の 1 サブステップ・1 ティック（物理コア `crate::phys` とのやり取り）（担当：構築物）。
//!
//! ふつうはワールドが全部の構築物の `tick_job` を集めて `phys::step_tick` で 1 ティックをまとめて進め、
//! 結果のちぎれた結合を `tick_broken` で外す。動いている MOD の箱（ステーションなど）に触れうる構築物があると
//! まとめて進められない（`tick_job` が None）ので、そのときはサブステップごとに `substep_begin`・構築物どうしの押し出し・
//! `substep_end` を呼ぶ（MOD の箱を押した反動を ext_events に入れる）。

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use super::*;
use crate::util::ValExt;
use crate::core::hooks::Owner;
use crate::phys::{BoxContact, BoxGroupIn, Body, BodyDesc, PlanetCtx, Proxy, PushItem, SleeperIn, TickJobIn, TickPartIn, PUSH_SPEED, PUSH_SPEED_JOINT};
use crate::util::v3::{add, dot, scl, sub, M3};

/// 同じ持ち主の MOD の箱の集まり（ext_colliders の続いた物）
#[derive(Clone, Debug)]
pub struct BoxSet {
    pub owner: Owner,
    pub c: Vec<V3>,
    pub a: Vec<M3>,
    pub e: Vec<V3>,
    pub part: Vec<i64>,
}

/// 1 ティックの MOD の箱のまとまり（同じ箱は 1 つにまとめる）。`tick_job` が足していく
#[derive(Default)]
pub struct BoxGroups {
    keys: HashMap<u64, usize>,
    pub groups: Vec<BoxSet>,
    flat: Vec<(Vec<f64>, Vec<f64>, Vec<f64>)>,
}

impl BoxGroups {
    fn add(&mut self, s: &BoxSet) -> usize {
        let mut h = DefaultHasher::new();
        s.owner.addon.hash(&mut h);
        s.owner.id.hash(&mut h);
        for v in s.c.iter().chain(s.e.iter()) {
            for x in v {
                x.to_bits().hash(&mut h);
            }
        }
        for m in &s.a {
            for x in m.iter().flatten() {
                x.to_bits().hash(&mut h);
            }
        }
        s.part.hash(&mut h);
        let key = h.finish();
        if let Some(&k) = self.keys.get(&key) {
            return k;
        }
        let k = self.groups.len();
        self.keys.insert(key, k);
        self.flat.push((
            s.c.as_flattened().to_vec(),
            s.a.iter().flat_map(|m| m.iter().flatten().copied().collect::<Vec<_>>()).collect(),
            s.e.as_flattened().to_vec(),
        ));
        self.groups.push(s.clone());
        k
    }
    /// step_tick に渡す形
    pub fn inputs(&self) -> Vec<BoxGroupIn<'_>> {
        self.flat
            .iter()
            .zip(&self.groups)
            .map(|((c, a, e), g)| BoxGroupIn { c, a, e, part: &g.part })
            .collect()
    }
    /// まとまり g の持ち主
    pub fn owner(&self, g: usize) -> Option<&Owner> {
        self.groups.get(g).map(|s| &s.owner)
    }
}

/// step_tick の建物の損傷の記録を、構築物ごとの ext_events に直す。
/// cons：tick_job を渡した順の構築物、hits：TickOut.hits（job, まとまり, 部分, 速さ, サブステップ）
pub fn apply_tick_hits(cons: &mut [&mut Construct], groups: &BoxGroups, hits: &[crate::phys::tickjob::Hit]) {
    // (job, まとまり, サブステップ) ごとに {部分: 速さ}
    let mut ev: Vec<((usize, usize, usize), BTreeMap<i64, f64>)> = vec![];
    for &(k, g, part, sp, stp) in hits {
        let key = (k, g, stp);
        let i = match ev.iter().position(|e| e.0 == key) {
            Some(i) => i,
            None => {
                ev.push((key, BTreeMap::new()));
                ev.len() - 1
            }
        };
        ev[i].1.insert(part, sp);
    }
    ev.sort_by_key(|e| e.0 .2);
    for ((k, g, _), best) in ev {
        if let (Some(c), Some(o)) = (cons.get_mut(k), groups.owner(g)) {
            c.ext_events.push(ExtEvent { owner: o.clone(), impulses: vec![], points: vec![], damage: best });
        }
    }
}

/// MOD の箱との接触（集めたとき）：頂点・めり込み・法線・相手の速さ
type BoxHits = (Vec<usize>, Vec<f64>, Vec<V3>, Vec<V3>);

impl Construct {
    /// 気密の空洞を入れる（機器の担当が配管・空洞を数え直したとき）。空洞ごとのセル
    pub fn set_cavities(&mut self, cav: Vec<Vec<Cell>>) {
        self.phys.cavities = cav;
        self.phys.cav_ver += 1;
    }

    /// MOD の箱を持ち主ごとにまとめる
    pub fn box_sets(&self) -> Vec<BoxSet> {
        let mut out: Vec<BoxSet> = vec![];
        for b in &self.ext_colliders {
            match out.last_mut() {
                Some(s) if s.owner.addon == b.owner.addon && s.owner.id == b.owner.id => {
                    s.c.push(b.c);
                    s.a.push(b.a);
                    s.e.push(b.e);
                    s.part.push(b.part);
                }
                _ => out.push(BoxSet { owner: b.owner.clone(), c: vec![b.c], a: vec![b.a], e: vec![b.e], part: vec![b.part] }),
            }
        }
        out
    }

    /// 気密の空洞セルと、その 6 方向で最初に当たるボクセル（ボクセル × 128 ＋ 距離。浮力を伝える先）
    pub fn cavity_neighbors(&mut self) -> Vec<[i64; 6]> {
        // 形が変わって配管・空洞をまだ数え直していない（分かれた直後など）：古い番号を使わないように、このティックは浮力なし
        if self.phys.cavities.is_empty() || self.dirty {
            return vec![];
        }
        let ver = (self.version, self.door_ver, self.phys.cav_ver); // 扉の開け閉めでも作り直す（A-14）
        if let Some((k, v)) = &self.phys.cav {
            if *k == ver {
                return v.clone();
            }
        }
        let mut nb = vec![];
        for cav in &self.phys.cavities {
            for c in cav {
                let mut row = [-1i64; 6];
                for (d, du) in DIRS.iter().enumerate() {
                    // その向きで最初に当たるブロック（空洞のまん中のセルも、まわりの壁に浮力を渡す）
                    for k in 1..=64 {
                        if let Some(&v) = self.index.get(&[c[0] + du[0] * k, c[1] + du[1] * k, c[2] + du[2] * k]) {
                            row[d] = v as i64 * 128 + k;
                            break;
                        }
                    }
                }
                if row.iter().any(|x| *x >= 0) {
                    nb.push(row);
                }
            }
        }
        self.phys.cav = Some((ver, nb.clone()));
        nb
    }

    /// 浮力の行（水のある惑星があるときだけ）
    pub fn cav_rows(&mut self, planets: &[PlanetCtx]) -> Vec<[i64; 6]> {
        if !planets.iter().any(|p| p.has_water) {
            return vec![];
        }
        self.cavity_neighbors()
    }

    /// この構築物の物理コアの Body（形・質量・ヒンジが変わったら作り直す）
    pub fn native_body(&mut self) -> Result<Arc<Body>, String> {
        let hk: Vec<i64> = self
            .rotors
            .iter()
            .flat_map(|r| match self.devs[r.dev].as_ref().and_then(|d| crate::core::actuator::hinge_of(Some(d), Some(&self.reg))) {
                Some((a, b)) => [a as i64, b as i64],
                None => [-1, -1],
            })
            .collect();
        let key = (self.version, self.n(), hk.clone(), self.phys.mass_ver);
        if let Some((k, b)) = &self.phys.nb {
            if *k == key {
                return Ok(b.clone());
            }
        }
        let p = &self.phys;
        let mut ok = vec![true; self.n()];
        for i in self.actuator_indices_now() {
            ok[i] = false; // まとまりの形合わせにアクチュエーターは入れない
        }
        let desc = BodyDesc {
            size: self.size,
            ja: p.ja.clone(),
            jb: p.jb.clone(),
            jr: p.jr.clone(),
            jk: p.jk.clone(),
            jbrk: p.jbrk.clone(),
            jcount: p.jcount.clone(),
            inv_mass: self.inv_mass.clone(),
            mass: self.mass.clone(),
            damp: p.damp.clone(),
            fric: p.fric.clone(),
            stiff: p.v_stiff.clone(),
            plast: p.v_plast.clone(),
            yield_: p.v_yield.clone(),
            density: p.v_density.clone(),
            ctype: p.ctype.clone(),
            cidx: p.cidx.clone(),
            rotor_avox: self.rotors.iter().map(|r| r.a as i64).collect(),
            rotor_a: self.rotors.iter().map(|r| joint_pairs(r.d).map(|q| (8 * r.a + q.0) as i64)).collect(),
            rotor_b: self.rotors.iter().map(|r| joint_pairs(r.d).map(|q| (8 * r.b + q.1) as i64)).collect(),
            rotor_br: self.rotors.iter().map(|r| r.br).collect(),
            rotor_hk: Some(hk.chunks_exact(2).map(|c| [c[0], c[1]]).collect()),
            cells: Some(self.cells.iter().flatten().copied().collect()),
            cluster_ok: Some(ok),
        };
        let body = Arc::new(Body::new(desc)?);
        self.phys.nb = Some((key, body.clone()));
        Ok(body)
    }

    fn actuator_indices_now(&self) -> Vec<usize> {
        self.devs
            .iter()
            .enumerate()
            .filter(|(_, d)| d.as_ref().map_or(false, |d| self.reg.device_type(&d.def) == Some("actuator")))
            .map(|(i, _)| i)
            .collect()
    }

    /// まとまりの基準の並び（Body ごと。作り直した Body では NaN から：最初の計算で今の形から作る）
    fn ensure_crest(&mut self, body: &Arc<Body>) {
        let id = Arc::as_ptr(body) as usize;
        if self.phys.crest_of != id {
            let m = body.n_cluster_members();
            self.phys.crest = vec![f64::NAN; 3 * m];
            self.phys.crest_of = id;
        }
    }

    /// 構築物どうしの押し出しに使う物理コアの Proxy（形・固定が変わったら作り直す）
    pub fn native_proxy(&mut self) -> Result<Arc<Proxy>, String> {
        let vinv = self.collision_inv();
        let anch = if self.anchored() { Some(vinv.iter().map(|x| x.to_bits()).collect()) } else { None };
        let key = (self.version, self.n(), anch);
        if let Some((k, p)) = &self.phys.nproxy {
            if *k == key {
                return Ok(p.clone());
            }
        }
        let n = self.n();
        let w = match &self.phys.prox_w {
            Some(w) => w.clone(),
            None => crate::core::shape::collision_proxies(self),
        };
        let mut pairs = vec![];
        for k in self.links.iter().chain(self.extras.keys()) {
            if let (Some(&a), Some(&b)) = (self.index.get(&k.0), self.index.get(&k.1)) {
                pairs.push([a, b]);
            }
        }
        let inv = w.mul_vec(&vinv);
        let px = Arc::new(Proxy::new(n, self.size, w.indptr, w.indices, w.data, inv, &pairs, self.mass.clone())?);
        self.phys.nproxy = Some((key, px.clone()));
        Ok(px)
    }

    /// 回転ジョイントの角度（ラジアン）。トルクに上限のあるジョイントがあれば、後ろにトルク（N·m。上限なしは inf）を続ける（A-52）
    pub fn rotor_angles(&self) -> Vec<f64> {
        let mut out = vec![];
        let mut tq = vec![];
        for r in &self.rotors {
            let st = self.devs[r.dev].as_ref().map(|d| &d.state);
            out.push(st.map_or(0.0, |s| s.f("angle", 0.0)).to_radians());
            tq.push(st.map_or(f64::INFINITY, crate::core::actuator::act_torque));
        }
        if tq.iter().any(|t| t.is_finite()) {
            out.extend(tq);
        }
        out
    }

    /// 関節つき剛体の (角度（度）, 回転の速さ（＋トルク）)
    fn rot_targets(&self) -> (Vec<f64>, Vec<f64>) {
        let Some(a) = &self.phys.art else { return (vec![], vec![]) };
        let (mut w, mut s, mut tq) = (vec![], vec![], vec![]);
        for &i in &a.devs {
            let st = self.devs[i].as_ref().map(|d| &d.state);
            w.push(st.map_or(0.0, |s| s.f("angle", 0.0)));
            s.push(st.map_or(90.0, |s| s.f("rot_speed", 90.0)));
            tq.push(st.map_or(f64::INFINITY, crate::core::actuator::act_torque));
        }
        if tq.iter().any(|t| t.is_finite()) {
            s.extend(tq);
        }
        (w, s)
    }
    /// 関節つき剛体の押し出しの (目標の伸び, 速さ)
    fn ext_targets(&self) -> (Vec<f64>, Vec<f64>) {
        let Some(a) = &self.phys.art else { return (vec![], vec![]) };
        let (mut w, mut s) = (vec![], vec![]);
        for e in &a.exts {
            let st = self.devs[e.vox].as_ref().map(|d| &d.state);
            w.push(st.map_or(e.e0, |s| s.f("ext", e.e0)));
            s.push(st.map_or(0.5, |s| s.f("ext_speed", 0.5)));
        }
        (w, s)
    }

    /// 前の位置・形合わせの向きの配列の大きさをそろえる
    fn ensure_arrays(&mut self) {
        let n = self.n();
        if self.phys.prev.len() != self.pos.len() {
            self.phys.prev = self.pos.clone();
        }
        if self.phys.last_r.len() != n {
            self.phys.last_r = vec![crate::util::v3::eye(); n];
        }
        if self.phys.quat.len() != n {
            self.phys.quat = vec![[1.0, 0.0, 0.0, 0.0]; n];
        }
        if self.force.len() != self.pos.len() {
            self.force = vec![[0.0; 3]; self.pos.len()];
        }
    }

    // ------------------------------------------------------------------ 1 サブステップ（1 つずつ）
    /// 1 サブステップの前半。gscale：重力の倍率
    pub fn substep_begin(&mut self, h: f64, iters: usize, planets: &[PlanetCtx], gscale: f64) -> Result<(), String> {
        if self.n() == 0 {
            return Ok(());
        }
        if self.mode == Mode::Art {
            return self.art_begin(h, planets, gscale);
        }
        let body = self.native_body()?;
        let rigid = self.mode == Mode::Rigid;
        let full = rigid && self.phys.full_rigid;
        self.ensure_arrays();
        let cav = self.cav_rows(planets);
        if rigid {
            let Some(rb) = &self.phys.rb else { return Err("剛体の状態（rb）がありません".into()) };
            let defer = full && !self.ext_colliders.is_empty();
            let rot: Vec<f64> = rb.r.iter().flatten().copied().collect();
            let ib: Vec<f64> = rb.ib.iter().flatten().copied().collect();
            let want = body.rigid_begin(
                self.pos.as_flattened_mut(), self.vel.as_flattened_mut(), self.phys.prev.as_flattened_mut(), self.force.as_flattened(),
                &rot, &ib, planets, gscale, h, &cav, full, IMPACT_SPEED, CONTACT_SOFT, defer,
            )?;
            if want {
                self.phys.want_soft = true;
            }
            self.phys.free.clone_from(&self.vel);
            if defer {
                // 完全剛体で MOD の箱（街の建物など）に触れうるとき：箱との接触は集めて、地面と一緒に解く
                let (owners, boxes) = self.collect_boxes(h);
                let (want, used) = body.rigid_contacts(
                    self.pos.as_flattened_mut(), self.phys.prev.as_flattened(), self.vel.as_flattened(), planets, h, IMPACT_SPEED, CONTACT_SOFT, &boxes,
                )?;
                if want {
                    self.phys.want_soft = true;
                }
                let ci: Vec<i64> = used.iter().map(|u| u.ci).collect();
                let lam: Vec<f64> = used.iter().map(|u| u.lam).collect();
                let cn: Vec<V3> = used.iter().map(|u| u.n).collect();
                let pts: Vec<V3> = used.iter().map(|u| u.before).collect();
                self.push_back_events(&owners, &ci, &lam, &cn, &pts, h);
                self.phys.nb_used = true;
                return Ok(());
            }
        } else {
            self.ensure_crest(&body);
            let par = self.n() >= PARALLEL_MIN_VOXELS && !self.phys.in_pool;
            let angles = self.rotor_angles();
            let p = &mut self.phys;
            let crest = if p.crest.is_empty() { None } else { Some(p.crest.as_mut_slice()) };
            p.touch = body.soft_begin(
                self.pos.as_flattened_mut(), self.vel.as_flattened_mut(), p.prev.as_flattened_mut(), self.force.as_flattened(),
                self.rest.as_flattened().as_flattened(), self.act_scale.as_flattened(), p.last_r.as_flattened_mut().as_flattened_mut(),
                p.quat.as_flattened_mut(), planets, gscale, h, iters as i64, &angles, par, &cav, CONTACT_SOFT, crest,
            )?;
        }
        self.phys.free.clone_from(&self.vel); // 当たる前の速度（X-78）
        for s in self.box_sets() {
            self.collide_boxes(&s, h, false);
        }
        self.phys.nb_used = true;
        Ok(())
    }

    /// 1 サブステップの後半。結合がちぎれたら true（形は作り直してある）
    pub fn substep_end(&mut self, h: f64) -> Result<bool, String> {
        if self.n() == 0 {
            return Ok(false);
        }
        if self.mode == Mode::Art {
            if self.phys.nb_art {
                self.phys.nb_art = false;
                self.art_end(h)?;
            }
            return Ok(false);
        }
        if !self.phys.nb_used {
            return Ok(false);
        }
        self.phys.nb_used = false;
        let (touch, with) = (std::mem::take(&mut self.phys.touch), self.phys.with.take());
        let (u, extra) = with.unwrap_or(([0.0; 3], 0.0));
        if self.mode == Mode::Rigid {
            let Some(rb) = &mut self.phys.rb else { return Ok(false) };
            let (r, x) = crate::phys::rigid_end(
                self.pos.as_flattened_mut(), self.vel.as_flattened_mut(), self.phys.prev.as_flattened(), rb.local.as_flattened(), &self.mass, h,
            )?;
            rb.r = [[r[0], r[1], r[2]], [r[3], r[4], r[5]], [r[6], r[7], r[8]]];
            rb.x = x;
            let body = self.native_body()?;
            body.cap_speed(self.vel.as_flattened_mut(), self.phys.free.as_flattened(), true, u, PUSH_SPEED + extra);
            return Ok(false);
        }
        let body = self.native_body()?;
        self.ensure_crest(&body);
        let angles = self.rotor_angles();
        let p = &mut self.phys;
        let crest = if p.crest.is_empty() { None } else { Some(p.crest.as_mut_slice()) };
        let last_r: &[f64] = if p.last_r.len() == self.cells.len() { p.last_r.as_flattened().as_flattened() } else { &[] };
        let (broken, rot) = body.soft_end(
            self.pos.as_flattened(), self.vel.as_flattened_mut(), p.prev.as_flattened(), self.rest.as_flattened_mut().as_flattened_mut(),
            self.act_scale.as_flattened(), last_r, h, &angles, crest,
        )?;
        let floor = if self.rotors.is_empty() { PUSH_SPEED } else { PUSH_SPEED_JOINT };
        body.cap_speed(self.vel.as_flattened_mut(), self.phys.free.as_flattened(), touch || with.is_some(), u, floor + extra);
        let broke = !broken.is_empty() || !rot.is_empty();
        if broke {
            self.tick_broken(&broken, &rot);
        }
        Ok(broke)
    }

    /// 関節つき剛体の 1 サブステップの前半。MOD の箱との接触だけ集めて渡す
    fn art_begin(&mut self, h: f64, planets: &[PlanetCtx], gscale: f64) -> Result<(), String> {
        self.art_fresh();
        let body = self.native_body()?;
        self.ensure_arrays();
        let cav = self.cav_rows(planets);
        let (ext_want, ext_speed) = self.ext_targets();
        let (want, spd) = self.rot_targets();
        let (owners, boxes) = self.collect_boxes(h);
        let Some(a) = &mut self.phys.art else { return Ok(()) };
        let Some(topo) = a.topo.clone() else { return Ok(()) };
        let (rows, d) = topo.predict(
            &body, self.pos.as_flattened_mut(), self.vel.as_flattened_mut(), self.phys.prev.as_flattened_mut(), self.force.as_flattened(),
            a.x.as_flattened_mut(), a.r.as_flattened_mut().as_flattened_mut(), a.vl.as_flattened_mut(), a.vl0.as_flattened(),
            &mut a.ext_applied, &ext_want, &ext_speed, planets, gscale, h, &cav,
        )?;
        a.defo = rows.into_iter().zip(d).collect();
        let sv = topo.solve(
            &body, self.pos.as_flattened_mut(), self.phys.prev.as_flattened(), a.x.as_flattened_mut(), a.r.as_flattened_mut().as_flattened_mut(),
            a.vl.as_flattened(), &mut a.applied, &want, &spd, planets, h, &boxes,
        )?;
        let pts: Vec<V3> = sv.cp.iter().map(|&i| self.pos[i]).collect();
        let (ci, lam, cn) = (sv.ci.clone(), sv.lam.clone(), sv.cn.clone());
        a.contacts = Some(sv);
        // 動いている街（ステーション）を押した分の反動
        self.push_back_events(&owners, &ci, &lam, &cn, &pts, h);
        self.phys.nb_art = true;
        Ok(())
    }

    fn art_end(&mut self, h: f64) -> Result<(), String> {
        let body = self.native_body()?;
        let Some(a) = &mut self.phys.art else { return Ok(()) };
        let Some(topo) = a.topo.clone() else { return Ok(()) };
        let ct = a.contacts.take().unwrap_or_default();
        let defo = std::mem::take(&mut a.defo);
        topo.end(
            &body, self.pos.as_flattened_mut(), self.vel.as_flattened_mut(), self.phys.prev.as_flattened(), a.x.as_flattened_mut(),
            a.r.as_flattened_mut().as_flattened_mut(), a.vl.as_flattened(), &defo, &ct.cg, &ct.cl, &ct.cn, &ct.lam, h,
        )
    }

    /// MOD の箱との接触を集める：(箱の持ち主（まとまりの番号順）, 接触点)
    fn collect_boxes(&mut self, h: f64) -> (Vec<Owner>, Vec<BoxContact>) {
        let mut owners = vec![];
        let mut out = vec![];
        for (bi, s) in self.box_sets().into_iter().enumerate() {
            if let Some((p, d, n, vs)) = self.collide_boxes(&s, h, true) {
                for q in 0..p.len() {
                    out.push(BoxContact { p: p[q], d: d[q], n: n[q], vs: vs[q], ci: bi as i64 });
                }
            }
            owners.push(s.owner);
        }
        (owners, out)
    }

    /// 動いている街（ステーション）を押した分の反動を ext_events に
    fn push_back_events(&mut self, owners: &[Owner], ci: &[i64], lam: &[f64], cn: &[V3], pts: &[V3], h: f64) {
        let mut ids: Vec<i64> = ci.iter().copied().filter(|x| *x >= 0).collect();
        ids.sort();
        ids.dedup();
        for bi in ids {
            let sel: Vec<usize> = (0..ci.len()).filter(|&q| ci[q] == bi && lam[q] > 0.0).collect();
            if sel.is_empty() {
                continue;
            }
            let Some(o) = owners.get(bi as usize) else { continue };
            self.ext_events.push(ExtEvent {
                owner: o.clone(),
                impulses: sel.iter().map(|&q| scl(cn[q], -(lam[q] / h))).collect(),
                points: sel.iter().map(|&q| pts[q]).collect(),
                damage: BTreeMap::new(),
            });
        }
    }

    /// MOD の箱（街の建物など）との当たり判定。強くぶつかった速さと、動いている物を押した力積は ext_events に記録する。
    /// collect なら押し戻さずに接触を返す
    pub fn collide_boxes(&mut self, s: &BoxSet, h: f64, collect: bool) -> Option<BoxHits> {
        let kc = self.contact_cores();
        let r = self.size * 0.5;
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for (q, cc) in s.c.iter().enumerate() {
            let rb = crate::util::v3::norm(s.e[q]);
            for k in 0..3 {
                lo[k] = lo[k].min(cc[k] - rb);
                hi[k] = hi[k].max(cc[k] + rb);
            }
        }
        for k in 0..3 {
            lo[k] -= r;
            hi[k] += r;
        }
        let sel: Vec<usize> = (0..kc.len()).filter(|&i| (0..3).all(|k| kc[i][k] > lo[k] && kc[i][k] < hi[k])).collect();
        if sel.is_empty() {
            return None;
        }
        let ks: Vec<f64> = sel.iter().flat_map(|&i| kc[i]).collect();
        let a: Vec<f64> = s.a.iter().flat_map(|m| m.iter().flatten().copied().collect::<Vec<_>>()).collect();
        let (d, nn, kk) = crate::phys::box_sdf(&ks, s.c.as_flattened(), &a, s.e.as_flattened()).ok()?;
        let (mut hit, mut dep, mut n, mut parts) = (vec![], vec![], vec![], vec![]);
        for q in 0..sel.len() {
            let dd = d[q] - r;
            if dd < 0.0 {
                hit.push(sel[q]);
                dep.push(dd);
                n.push(nn[q]);
                parts.push(s.part.get(kk[q] as usize).copied().unwrap_or(-1));
            }
        }
        if hit.is_empty() {
            return None;
        }
        let moving = s.owner.is_moving();
        let vs: Vec<V3> = hit.iter().map(|&i| if moving { s.owner.point_velocity(self.pos[i]) } else { [0.0; 3] }).collect();
        self.phys.touch = true;
        if moving {
            // 動いている街：いちばん速く動いている所から見て、当たった後の勢いを比べる
            let v = vs.iter().copied().max_by(|a, b| dot(*a, *a).total_cmp(&dot(*b, *b))).unwrap_or([0.0; 3]);
            self.phys.with = Some((v, crate::util::v3::norm(s.owner.ang_vel) * self.size * self.n() as f64));
        }
        let vn: Vec<f64> = (0..hit.len()).map(|q| -dot(sub(self.vel[hit[q]], vs[q]), n[q])).collect();
        if vn.iter().any(|v| *v >= 7.0) {
            // 建物の損傷（いちばん強く当たった速さ）
            let mut best: BTreeMap<i64, f64> = BTreeMap::new();
            for (pa, v) in parts.iter().zip(&vn) {
                let cur = best.get(pa).copied().unwrap_or(0.0);
                if *v > cur {
                    best.insert(*pa, *v);
                }
            }
            self.ext_events.push(ExtEvent { owner: s.owner.clone(), impulses: vec![], points: vec![], damage: best });
        }
        if collect {
            return Some((hit, dep.iter().map(|x| -x).collect(), n, vs));
        }
        let (mut jv, mut pts) = (vec![], vec![]);
        for q in 0..hit.len() {
            let i = hit[q];
            let corr = scl(n[q], -dep[q]);
            self.pos[i] = add(self.pos[i], corr);
            let prev = self.phys.prev.get(i).copied().unwrap_or(self.pos[i]);
            let disp = sub(sub(self.pos[i], prev), scl(vs[q], h));
            let tang = sub(disp, scl(n[q], dot(disp, n[q])));
            let fr = self.phys.fric.get(i).copied().unwrap_or(0.0).clamp(0.0, 1.0);
            self.pos[i] = sub(self.pos[i], scl(tang, fr));
            if moving {
                let j = scl(sub(corr, scl(tang, fr)), self.mass[i] / h);
                jv.push(scl(j, -1.0));
                pts.push(self.pos[i]);
            }
        }
        if moving {
            self.ext_events.push(ExtEvent { owner: s.owner.clone(), impulses: jv, points: pts, damage: BTreeMap::new() });
        }
        None
    }

    // ------------------------------------------------------------------ 1 ティック（まとめて）
    /// ワールドが step_tick に渡す、この構築物の 1 ティック分。まとめて計算できないとき（動いている MOD の箱に触れうる・
    /// 物理コアの物が作れない）は None。groups：このティックの MOD の箱のまとまり（ここで足す）。
    /// 気密の浮力（cav）は入れてある。settle_cap は 0 なので、結合した直後のおさえは呼んだ側が入れる
    pub fn tick_job(&mut self, groups: &mut BoxGroups, planets: &[PlanetCtx]) -> Option<TickJobIn<'_>> {
        if self.n() == 0 || !matches!(self.mode, Mode::Soft | Mode::Rigid | Mode::Art) {
            return None;
        }
        let body = self.native_body().ok()?;
        let sets = self.box_sets();
        if sets.iter().any(|s| s.owner.is_moving()) {
            return None; // 動いている街：サブステップごとに進めて押した反動を MOD に渡す
        }
        let boxes: Vec<usize> = sets.iter().map(|s| groups.add(s)).collect();
        self.ensure_arrays();
        let cav = self.cav_rows(planets);
        let proxy = self.native_proxy().ok()?;
        let parallel = self.n() >= PARALLEL_MIN_VOXELS;
        let part_kind = self.mode;
        let angles = self.rotor_angles();
        if part_kind == Mode::Art {
            // 角度・伸びを読む前に作り直す（ブロックを消した直後は、覚えている機器の番号が古い。X-92）
            self.art_fresh();
            self.phys.art.as_ref()?.topo.as_ref()?;
        }
        let (want, spd) = self.rot_targets();
        let (ext_want, ext_speed) = self.ext_targets();
        if part_kind == Mode::Rigid {
            self.phys.rb.as_ref()?;
        }
        self.ensure_crest(&body);
        // ここから先は欄ごとに借りる（body・proxy は覚えの中の物を借りる）
        let full = self.phys.full_rigid;
        let Construct { pos, vel, force, rest, act_scale, no_contact, phys, .. } = self;
        let PhysState { prev, last_r, quat, crest, rb, art, nb, nproxy, .. } = phys;
        let body: &Body = &nb.as_ref()?.1;
        let proxy_ref: &Proxy = &nproxy.as_ref()?.1;
        let _ = proxy;
        let part = match part_kind {
            Mode::Art => {
                let a = art.as_mut()?;
                let topo = a.topo.as_ref()?;
                TickPartIn::Art {
                    topo,
                    x: a.x.as_flattened_mut(),
                    r: a.r.as_flattened_mut().as_flattened_mut(),
                    vl: a.vl.as_flattened_mut(),
                    applied: &mut a.applied,
                    ext_applied: &mut a.ext_applied,
                    vl0: a.vl0.as_flattened(),
                    want,
                    rot_speed: spd,
                    ext_want,
                    ext_speed,
                }
            }
            Mode::Rigid => {
                let rb = rb.as_mut()?;
                TickPartIn::Rigid {
                    full,
                    rb_r: rb.r.as_flattened_mut(),
                    rb_x: &mut rb.x,
                    rb_ib: rb.ib.as_flattened(),
                    local: rb.local.as_flattened(),
                }
            }
            _ => TickPartIn::Soft {
                rest: rest.as_flattened_mut().as_flattened_mut(),
                last_r: last_r.as_flattened_mut().as_flattened_mut(),
                quat: quat.as_flattened_mut(),
                crest: crest.as_mut_slice(),
                act_scale: act_scale.as_flattened(),
                angles,
            },
        };
        Some(TickJobIn {
            body,
            proxy: proxy_ref,
            pos: pos.as_flattened_mut(),
            vel: vel.as_flattened_mut(),
            prev: prev.as_flattened_mut(),
            force: force.as_flattened(),
            cav,
            part,
            parallel,
            boxes,
            settle_cap: 0.0,
            no_contact: *no_contact,
        })
    }

    /// まとめて計算した間（またはサブステップ）にちぎれた結合を外して形を作り直す。
    /// broken：ちぎれた結合（jkey の番号）、rot：ちぎれた回転ジョイント（rotors の番号）
    pub fn tick_broken(&mut self, broken: &[i64], rot: &[i64]) {
        for &q in rot {
            if let Some(r) = self.rotors.get(q as usize) {
                let k = r.key;
                self.links.remove(&k);
            }
        }
        for &j in broken {
            match self.phys.jkey.get(j as usize) {
                Some(JointKey::Extra(k)) => {
                    let k = *k;
                    self.extras.remove(&k);
                }
                Some(JointKey::Link(k)) => {
                    let k = *k;
                    self.links.remove(&k);
                }
                None => {}
            }
        }
        self.rebuild();
    }

    /// 1 ティックの後始末（関節つき剛体の途中の値を消す）
    pub fn tick_done(&mut self) {
        if let Some(a) = &mut self.phys.art {
            a.defo.clear();
            a.contacts = None;
        }
    }

    // ------------------------------------------------------------------ ワールドが使う口
    /// 眠っている物として step_tick の当たりの相手にする（fixed：アンカーで固定（押されても戻す）、can_wake：押されたら起きる）。
    /// 物理コアの形が作れなければ None
    pub fn sleeper_in(&mut self, fixed: bool, can_wake: bool) -> Option<SleeperIn<'_>> {
        if self.n() == 0 {
            return None;
        }
        self.native_proxy().ok()?;
        if self.vel.len() != self.pos.len() {
            self.vel = vec![[0.0; 3]; self.pos.len()];
        }
        let rigid = self.mode == Mode::Rigid;
        let Construct { pos, vel, phys, .. } = self;
        let proxy: &Proxy = &phys.nproxy.as_ref()?.1;
        Some(SleeperIn { proxy, pos: pos.as_flattened_mut(), vel: vel.as_flattened(), rigid, fixed, can_wake })
    }

    /// 構築物どうしの押し出し（phys::push_apart）の 1 つ分。物理コアの形が作れなければ None
    pub fn push_item(&mut self) -> Option<PushItem<'_>> {
        if self.n() == 0 {
            return None;
        }
        self.native_proxy().ok()?;
        if self.vel.len() != self.pos.len() {
            self.vel = vec![[0.0; 3]; self.pos.len()];
        }
        let rigid = self.mode == Mode::Rigid;
        let Construct { pos, vel, phys, .. } = self;
        let proxy: &Proxy = &phys.nproxy.as_ref()?.1;
        Some(PushItem { proxy, pos: pos.as_flattened_mut(), vel: vel.as_flattened(), rigid, fixed: false })
    }

    /// 構築物どうしの押し出しの結果（剛体の接触点・触れた相手の動き）を受け取る（X-78）
    pub fn pushed(&mut self, pts: &[crate::phys::Push], with: Option<(V3, f64)>, h: f64) {
        if with.is_some() {
            self.phys.with = with;
        }
        if self.mode == Mode::Rigid && !pts.is_empty() {
            if let Ok(body) = self.native_body() {
                if let Err(e) = body.rigid_push(self.pos.as_flattened_mut(), self.phys.prev.as_flattened(), pts, h) {
                    log::error!(target: "world", "押し出しに失敗（{}）: {e}", self.name);
                }
            }
        }
    }

    /// 構築物を d だけ平行に動かす（頂点・前の位置・剛体の重心・関節の部分の重心。元の world.con_translate）
    pub fn translate(&mut self, d: V3) {
        for p in self.pos.iter_mut() {
            *p = add(*p, d);
        }
        for p in self.phys.prev.iter_mut() {
            *p = add(*p, d);
        }
        if let Some(rb) = &mut self.phys.rb {
            rb.x = add(rb.x, d);
        }
        if let Some(a) = &mut self.phys.art {
            for x in a.x.iter_mut() {
                *x = add(*x, d);
            }
        }
        // 眠っている物の描画の基準は位置から取り直す
        self.phys.sleep_anchor = None;
    }

    /// 速度に dv を足して起こす（元の world.con_add_vel）
    pub fn add_velocity(&mut self, dv: V3) {
        for v in self.vel.iter_mut() {
            *v = add(*v, dv);
        }
        if let Some(rb) = &mut self.phys.rb {
            rb.v = add(rb.v, dv);
        }
        self.asleep = false;
        self.phys.sleep_epoch += 1;
    }
}
