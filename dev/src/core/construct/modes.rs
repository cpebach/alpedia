//! 構築物：動き方の切り替え（ブロックごと・剛体・関節つき剛体・レール・動く物への固定）（担当：構築物）。
//!
//! `update_mode` はワールドの中身を知らずに動くように、要る値だけを `ModeEnv` で受け取る：
//! - `full_rigid`：world.json の settings.full_rigid（完全剛体モード）
//! - `rigid_enabled`・`rails_enabled`・`rails_distance`：config の physics の値（既定 true・true・400）
//! - `player_distance(x)`：点 x からいちばん近いプレイヤーまでの距離（World.player_distance）
//! - `altitude(x)`：点 x のいちばん近い惑星の地面からの高さ（惑星の sdf。惑星が無ければ None）

use std::sync::Arc;

use super::build::mean_pts;
use super::query::find;
use super::*;
use crate::util::ValExt;
use crate::phys::{ArtTopo, ArtTopoDesc, PlanetCtx};
use crate::util::v3::{self, add, cross, dot, mm, mv, norm, scl, sub, vm, M3};

/// update_mode に渡す、ワールドの値
pub struct ModeEnv<'a> {
    pub full_rigid: bool,
    pub rigid_enabled: bool,
    pub rails_enabled: bool,
    pub rails_distance: f64,
    pub player_distance: &'a dyn Fn(V3) -> f64,
    pub altitude: &'a dyn Fn(V3) -> Option<f64>,
}

/// 点 p の重力加速度（惑星ごとの和 × 倍率。公転する惑星の影響圏の中では、その惑星の加速度を引く）
pub fn gravity_at(planets: &[PlanetCtx], gscale: f64, p: V3) -> V3 {
    crate::phys::body::gravity(planets, p, gscale)
}

impl Construct {
    /// 剛体化してよい構築物か（液体・粘土など柔らかい素材、動作中のアクチュエーターは不可）
    pub fn rigid_allowed(&self) -> bool {
        if self.n() < 2 {
            return false;
        }
        if self.phys.v_stiff.iter().any(|x| *x < 0.5) || self.phys.v_rebond.iter().any(|x| *x) {
            return false;
        }
        !self.devs.iter().flatten().any(|d| self.reg.device_type(&d.def) == Some("actuator") && crate::core::actuator::act_busy(&d.state))
    }
    /// 重力以外の力による全体の加速度 (m/s²)
    pub fn body_acceleration(&self) -> f64 {
        let mut s = [0.0; 3];
        for q in &self.force {
            for k in 0..3 {
                s[k] += q[k];
            }
        }
        norm(s) / super::build::pw_sum(&self.mass).max(1e-9)
    }
    /// 形がほとんど変わっていない（剛体として動いている）か
    pub fn calm_for_rigid(&self) -> bool {
        let (_, v, w, _, r) = self.rigid_motion();
        let mut dmax = 0.0f64;
        let mut ext2 = f64::NEG_INFINITY;
        for (q, rr) in r.iter().enumerate() {
            let d = sub(self.vel[q], add(v, cross(w, *rr)));
            for k in 0..3 {
                dmax = dmax.max(d[k].abs());
            }
            ext2 = ext2.max(dot(*rr, *rr));
        }
        let ext = ext2.sqrt();
        dmax < RIGID_DEFORM_V && dot(w, w) * ext < RIGID_ACC_IN && self.body_acceleration() < RIGID_ACC_IN
    }
    /// 丸ごと 1 つの剛体にする
    pub fn enter_rigid(&mut self) {
        let (x, v, w, ii, r) = self.rigid_motion();
        self.vel = r.iter().map(|rr| add(v, cross(w, *rr))).collect();
        self.phys.rb = Some(RigidState::new(r, v3::eye(), x, v, w, ii));
        self.mode = Mode::Rigid;
        self.phys.rb_epoch += 1;
        self.phys.want_soft = false;
    }
    pub fn leave_rigid(&mut self) {
        self.mode = Mode::Soft;
        self.phys.rb = None;
        self.phys.calm_t = 0.0;
        self.phys.want_soft = false;
    }

    /// 毎ティック：ブロックごと ⇔ 剛体 ⇔ レール（遠くの軌道計算）を切り替える
    pub fn update_mode(&mut self, dt: f64, env: &ModeEnv<'_>) {
        if self.n() == 0 || self.asleep {
            return;
        }
        // 完全剛体モードでも soft_ok の構築物（物語の見せ場の落石・木箱など）は、曲がる・ちぎれる
        let mut full = env.full_rigid && !self.soft_ok;
        if !self.anchor_index().is_empty() {
            full = true; // アンカーで固定：柔らかいブロックのモードでも剛体（＋関節）として扱う
        }
        self.phys.full_rigid = full;
        if full {
            return self.update_full_rigid(env, dt);
        }
        if self.mode == Mode::Art {
            // 完全剛体モードを切ったとき
            self.mode = Mode::Soft;
            self.phys.art = None;
        }
        let acc = self.body_acceleration();
        if matches!(self.mode, Mode::Rigid | Mode::Rails) {
            let mut out = self.phys.want_soft || acc > RIGID_ACC_OUT || !self.rigid_allowed();
            if !out && self.mode == Mode::Rigid {
                let (_, _, w, _, _) = self.rigid_motion();
                let ext = self.phys.rb.as_ref().map_or(0.0, |r| r.ext);
                out = dot(w, w) * ext > RIGID_ACC_OUT;
            }
            if out {
                if self.mode == Mode::Rails {
                    self.leave_rails();
                }
                return self.leave_rigid();
            }
        }
        if self.mode == Mode::Soft {
            if !env.rigid_enabled || self.phys.want_soft {
                self.phys.want_soft = false;
                self.phys.calm_t = 0.0;
                return;
            }
            if self.rigid_allowed() && self.calm_for_rigid() {
                self.phys.calm_t += dt;
                if self.phys.calm_t >= RIGID_CALM_T {
                    self.enter_rigid();
                }
            } else {
                self.phys.calm_t = 0.0;
            }
        }
        self.rails_switch(env);
    }

    /// 軽量化 2：プレイヤーから遠い構築物は「レール」に乗せる
    fn rails_switch(&mut self, env: &ModeEnv<'_>) {
        if self.mode == Mode::Rigid && env.rails_enabled {
            if self.rails_ok(env, env.rails_distance) {
                self.enter_rails();
            }
        } else if self.mode == Mode::Rails && !self.rails_ok(env, env.rails_distance * 0.9) {
            self.leave_rails();
        }
    }

    /// 完全剛体モード：丸ごと 1 つの剛体。アクチュエーターが動いている間は部分ごとの剛体を関節でつないで動かす（Art）
    fn update_full_rigid(&mut self, env: &ModeEnv<'_>, dt: f64) {
        self.phys.want_soft = false; // 衝突などによる「ブロックごとに戻す」要求は無視する
        if self.actuator_busy() || self.has_free_joint() {
            self.phys.art_hold = ART_HOLD;
            if self.mode == Mode::Rails {
                self.leave_rails();
            }
            if self.mode != Mode::Art {
                self.enter_art();
            }
            return;
        }
        if self.mode == Mode::Art && self.phys.art_hold > 0.0 {
            self.phys.art_hold -= dt;
            return;
        }
        if matches!(self.mode, Mode::Soft | Mode::Art) {
            self.phys.art = None;
            self.enter_rigid();
        }
        if !self.anchor_index().is_empty() {
            if self.mode == Mode::Rails {
                self.leave_rails();
            }
            return;
        }
        self.rails_switch(env);
    }

    /// 関節つき剛体の部分の番号（回転ジョイントの結合をたどらずにつながっている物が同じ番号。0 から）
    pub fn art_groups(&self) -> Vec<usize> {
        let n = self.n();
        let mut parent: Vec<usize> = (0..n).collect();
        let rk: std::collections::HashSet<LinkKey> = self.rotors.iter().map(|r| r.key).collect();
        for k in self.links.iter().chain(self.extras.keys()) {
            if rk.contains(k) {
                continue;
            }
            if let (Some(&a), Some(&b)) = (self.index.get(&k.0), self.index.get(&k.1)) {
                let (ra, rb) = (find(&mut parent, a), find(&mut parent, b));
                if ra != rb {
                    parent[ra] = rb;
                }
            }
        }
        let roots: Vec<usize> = (0..n).map(|i| find(&mut parent, i)).collect();
        let mut u = roots.clone();
        u.sort();
        u.dedup();
        roots.iter().map(|r| u.binary_search(r).unwrap_or(0)).collect()
    }

    /// 関節つき剛体の状態を作る
    pub fn art_build(&mut self) {
        let gid = self.art_groups();
        let gn = gid.iter().max().map(|x| x + 1).unwrap_or(0);
        let vg: Vec<usize> = gid.iter().flat_map(|g| std::iter::repeat(*g).take(8)).collect();
        let m = &self.mass;
        let pos = &self.pos;
        let mut mm_ = vec![0.0; gn];
        let mut x = vec![[0.0; 3]; gn];
        for (q, &g) in vg.iter().enumerate() {
            mm_[g] += m[q];
        }
        for k in 0..3 {
            for (q, &g) in vg.iter().enumerate() {
                x[g][k] += m[q] * pos[q][k];
            }
        }
        for g in 0..gn {
            for k in 0..3 {
                x[g][k] /= mm_[g];
            }
        }
        let vl: Vec<V3> = pos.iter().zip(&vg).map(|(p, &g)| sub(*p, x[g])).collect();
        let mut ib = vec![[[0.0; 3]; 3]; gn];
        for i in 0..3 {
            for j in 0..3 {
                for (q, &g) in vg.iter().enumerate() {
                    let rr = dot(vl[q], vl[q]);
                    ib[g][i][j] += m[q] * ((if i == j { rr } else { 0.0 }) - vl[q][i] * vl[q][j]);
                }
            }
        }
        let iinv: Vec<M3> = ib
            .iter()
            .map(|b| {
                let tr = b[0][0] + b[1][1] + b[2][2];
                let e = 1e-6 * tr.max(1e-6);
                let mut a = *b;
                for k in 0..3 {
                    a[k][k] += e;
                }
                v3::inv(&a).unwrap_or([[f64::NAN; 3]; 3])
            })
            .collect();
        let mut exts = vec![];
        for (i, d) in self.devs.iter().enumerate() {
            let Some(d) = d else { continue };
            if self.reg.device_type(&d.def) != Some("actuator") {
                continue;
            }
            let jp = joint_pairs(d.dir % 6);
            let rows = [8 * i + jp[0].0, 8 * i + jp[1].0, 8 * i + jp[2].0, 8 * i + jp[3].0];
            let face: Vec<V3> = rows.iter().map(|&r| pos[r]).collect();
            let nb = v3::unit_or(sub(mean_pts(&face), mean_pts(&pos[8 * i..8 * i + 8])), [0.0; 3]);
            let nb = if norm(nb) == 0.0 { [0.0; 3] } else { nb };
            exts.push(ArtExt { vox: i, rows, nb, e0: d.state.f("ext", 0.0) });
        }
        // アンカーのある部分は固定（動かない）。固定どうしをつなぐアクチュエーターは動かせない
        let mut fixed = vec![false; gn];
        for a in self.anchor_index_now() {
            fixed[gid[a]] = true;
        }
        let (mut ra, mut rbv, mut av, mut bv, mut cv, mut hk, mut devs, mut applied) = (vec![], vec![], vec![], vec![], vec![], vec![], vec![], vec![]);
        for r in &self.rotors {
            let (a, b) = (gid[r.a], gid[r.b]);
            if a == b || (fixed[a] && fixed[b]) {
                continue; // 輪になっていて回せない（固定されたまま）
            }
            ra.push(a);
            rbv.push(b);
            let jp = joint_pairs(r.d);
            av.push(jp.map(|p| 8 * r.a + p.0));
            bv.push(jp.map(|p| 8 * r.b + p.1));
            let mut c8 = [0usize; 8];
            for k in 0..8 {
                c8[k] = 8 * r.a + k;
            }
            cv.push(c8);
            let dv = self.devs[r.dev].as_ref();
            applied.push(dv.map_or(0.0, |d| d.state.f("angle", 0.0)));
            hk.push(match dv.and_then(|d| crate::core::actuator::hinge_of(Some(d), Some(&self.reg))) {
                Some((p, q)) => [p as i64, q as i64],
                None => [-1, -1],
            });
            devs.push(r.dev);
        }
        let any_fixed = fixed.iter().any(|x| *x);
        let inv_m: Vec<f64> = mm_.iter().map(|m| 1.0 / m).collect();
        let desc = ArtTopoDesc {
            vg: vg.iter().map(|x| *x as i64).collect(),
            inv_m: inv_m.clone(),
            iinv_b: iinv.iter().flat_map(|m| m.iter().flatten().copied().collect::<Vec<_>>()).collect(),
            ra: ra.iter().map(|x| *x as i64).collect(),
            rb: rbv.iter().map(|x| *x as i64).collect(),
            a: av.clone(),
            b: bv.clone(),
            c: cv.clone(),
            ext_rows: exts.iter().map(|e| e.rows).collect(),
            ext_nb: exts.iter().map(|e| e.nb).collect(),
            ext_e0: exts.iter().map(|e| e.e0).collect(),
            iters: ART_ITERS as i64,
            max_contacts: ART_CONTACTS,
            motor_step_x: MOTOR_STEP_X,
            motor_hold_deg: MOTOR_HOLD_DEG,
            hk: Some(hk.clone()),
            fixed: if any_fixed { Some(fixed.clone()) } else { None },
            xfix: if any_fixed { Some(x.clone()) } else { None },
        };
        let topo = match ArtTopo::new(desc) {
            Ok(t) => Some(Arc::new(t)),
            Err(e) => {
                log::warn!(target: "construct", "関節つき剛体を作れません（{}）：{}", self.name, e);
                None
            }
        };
        let ext_applied = exts.iter().map(|e| e.e0).collect();
        self.phys.art = Some(ArtState {
            version: self.version,
            n: self.n(),
            gid,
            vg,
            g: gn,
            vl0: vl.clone(),
            vl,
            inv_m,
            iinv_b: iinv,
            ib,
            x: x.clone(),
            r: vec![v3::eye(); gn],
            exts,
            ra,
            rb: rbv,
            a: av,
            b: bv,
            c: cv,
            devs,
            applied,
            ext_applied,
            hk,
            fixed,
            xfix: if any_fixed { Some(x) } else { None },
            topo,
            defo: vec![],
            contacts: None,
        });
    }

    /// 関節つき剛体にする
    pub fn enter_art(&mut self) {
        self.art_build();
        self.mode = Mode::Art;
        self.phys.rb = None;
        self.phys.want_soft = false;
    }

    /// 関節つき剛体の状態が今の形のものか（違えば作り直す）
    pub(crate) fn art_fresh(&mut self) {
        let fresh = self.phys.art.as_ref().map_or(false, |a| a.version == self.version && a.n == self.n());
        if !fresh {
            self.art_build();
        }
    }

    // ---------------------------------------------------------------- 軽量化 2：レール
    fn rails_ok(&self, env: &ModeEnv<'_>, dist: f64) -> bool {
        let x = match &self.phys.rb {
            None => self.center_of_mass(),
            Some(r) => r.x,
        };
        if (env.player_distance)(x) < dist {
            return false;
        }
        if self.force_nonzero() {
            return false;
        }
        // 地面の近くでは当たり判定が必要なのでレールに乗せない
        if let Some(alt) = (env.altitude)(x) {
            let ext = self.phys.rb.as_ref().map_or(10.0, |r| r.ext);
            if alt < ext + 15.0 {
                return false;
            }
        }
        true
    }
    pub fn enter_rails(&mut self) {
        self.mode = Mode::Rails;
        let (x, v, w, _, _) = self.rigid_motion();
        if let Some(rb) = &mut self.phys.rb {
            rb.x = x;
            rb.v = v;
            rb.w = w;
        }
        self.rails_sync();
    }
    pub fn leave_rails(&mut self) {
        self.rails_sync();
        self.mode = Mode::Rigid;
    }
    /// 重心は重力だけで（速度ベルレ法）、回転は一定の角速度で進める（sub：分割の数。既定 4）
    pub fn rails_step(&mut self, dt: f64, planets: &[PlanetCtx], gscale: f64, sub_n: usize) {
        let Some(rb) = &mut self.phys.rb else { return };
        let h = dt / sub_n.max(1) as f64;
        let (mut x, mut v) = (rb.x, rb.v);
        let mut a = gravity_at(planets, gscale, x);
        for _ in 0..sub_n.max(1) {
            v = add(v, scl(a, h * 0.5));
            x = add(x, scl(v, h));
            a = gravity_at(planets, gscale, x);
            v = add(v, scl(a, h * 0.5));
        }
        rb.x = x;
        rb.v = v;
        let wn = norm(rb.w);
        if wn > 1e-9 {
            rb.r = mm(&v3::rot_axis(rb.w, wn * dt), &rb.r);
        }
        self.rails_sync();
    }
    /// 剛体の状態から頂点の位置・速度を書く
    pub fn rails_sync(&mut self) {
        let Some(rb) = &self.phys.rb else { return };
        let rr: Vec<V3> = rb.local.iter().map(|l| mv(&rb.r, *l)).collect();
        self.pos = rr.iter().map(|q| add(rb.x, *q)).collect();
        self.vel = rr.iter().map(|q| add(rb.v, cross(rb.w, *q))).collect();
    }

    // ---------------------------------------------------------------- 外から位置を決める（MOD が、動く物体に固定した構築物を一緒に動かす）
    /// 座標系 (R, x) に今の形のまま固定する（形が変わったときだけ取り直す）。物理計算は止まる（Rails）
    pub fn hold_in_frame(&mut self, r: M3, x: V3, v: V3, w: V3) {
        let fresh = self.phys.frame_hold != Some(self.version) || self.phys.rb.is_none() || self.mode != Mode::Rails;
        if fresh {
            let local: Vec<V3> = self.pos.iter().map(|p| vm(sub(*p, x), &r)).collect();
            self.phys.frame_hold = Some(self.version);
            self.phys.rb = Some(RigidState::new(local, r, x, v, w, v3::eye()));
            self.mode = Mode::Rails;
            self.phys.rb_epoch += 1;
        }
    }
    /// 固定した座標系が (R, x, 速度 v, 角速度 w) に動いた：一緒に動かす
    pub fn move_with_frame(&mut self, r: M3, x: V3, v: V3, w: V3) {
        self.hold_in_frame(r, x, v, w);
        if let Some(rb) = &mut self.phys.rb {
            rb.r = r;
            rb.x = x;
            rb.v = v;
            rb.w = w;
        }
        self.rails_sync();
        self.asleep = false;
        self.phys.sleep_epoch += 1;
    }
    /// 固定をやめて、ふつうの物理計算に戻す
    pub fn release_frame(&mut self) {
        self.phys.frame_hold = None;
        if self.mode == Mode::Rails {
            self.mode = Mode::Soft;
            self.phys.rb = None;
        }
    }
}
