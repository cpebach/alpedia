//! 構築物：数・重心・速さ・形・ボクセルの場所などを調べる（担当：構築物）。

use std::collections::HashSet;

use super::build::{mean_pts, solve3, wmean, pw_sum};
use super::physstate::{PoseKey, VKey};
use super::*;
use crate::util::v3::{self, cross, dot, norm, sub, M3};
use crate::util::val::{as_v3, truthy};

/// 描画の置き方（剛体・レール・静止中）
#[derive(Clone, Debug, PartialEq)]
pub struct RenderTransform {
    /// 向き（行が軸）と位置
    pub r: M3,
    pub x: V3,
    /// 目印（同じなら形も同じ）："rb" か "sleep"、回数、版
    pub tag: (&'static str, u64, u64),
}

impl Construct {
    /// (版, ボクセルの数)
    pub fn vkey(&self) -> VKey {
        (self.version, self.n())
    }
    /// 頂点の数
    pub fn n_vert(&self) -> usize {
        8 * self.n()
    }
    pub fn center_of_mass(&self) -> V3 {
        if self.mass.is_empty() || self.mass.len() != self.pos.len() {
            return if self.pos.is_empty() { [0.0; 3] } else { mean_pts(&self.pos) };
        }
        wmean(&self.pos, &self.mass)
    }
    pub fn velocity(&self) -> V3 {
        if self.mass.is_empty() || self.mass.len() != self.vel.len() {
            return [0.0; 3];
        }
        wmean(&self.vel, &self.mass)
    }
    pub fn total_mass(&self) -> f64 {
        pw_sum(&self.mass)
    }

    /// アンカーのブロックの番号（形が変わったときだけ数え直す）
    pub fn anchor_index(&mut self) -> Vec<usize> {
        let key = self.vkey();
        if let Some((k, v)) = &self.phys.anchor {
            if *k == key {
                return v.clone();
            }
        }
        let v = self.anchor_index_now();
        self.phys.anchor = Some((key, v.clone()));
        v
    }
    /// アンカーのブロックの番号（覚えを使わない）
    pub fn anchor_index_now(&self) -> Vec<usize> {
        self.devs.iter().enumerate().filter(|(_, d)| d.as_ref().map_or(false, |d| self.reg.device_type(&d.def) == Some("anchor"))).map(|(i, _)| i).collect()
    }
    /// アンカーで固定されているか
    pub fn anchored(&self) -> bool {
        if let Some((k, v)) = &self.phys.anchor {
            if *k == self.vkey() {
                return !v.is_empty();
            }
        }
        !self.anchor_index_now().is_empty()
    }
    /// 物理計算をせず、その場に止まっている（アンカーで固定・完全剛体の関節も止まっている）
    pub fn is_static(&self) -> bool {
        self.anchored() && self.mode != Mode::Art
    }
    fn still(&self) -> bool {
        self.is_static() || self.asleep
    }

    /// 機器のあるブロックの番号（kind が Some なら、その種類だけ）。形が変わったときだけ数え直す
    pub fn dev_ids(&mut self, kind: Option<&str>) -> Vec<usize> {
        let key = self.vkey();
        if !matches!(&self.phys.devid, Some((k, _, _)) if *k == key) {
            let mut all = vec![];
            let mut by: HashMap<String, Vec<usize>> = HashMap::new();
            for (i, d) in self.devs.iter().enumerate() {
                if let Some(d) = d {
                    all.push(i);
                    by.entry(self.reg.device_type(&d.def).unwrap_or("").to_string()).or_default().push(i);
                }
            }
            self.phys.devid = Some((key, all, by));
        }
        let (_, all, by) = self.phys.devid.as_ref().unwrap();
        match kind {
            None => all.clone(),
            Some(k) => by.get(k).cloned().unwrap_or_default(),
        }
    }
    /// アクチュエーター（ヒンジなども）の番号（形が変わったときだけ数え直す）
    pub fn actuator_indices(&mut self) -> Vec<usize> {
        let key = self.vkey();
        if let Some((k, v)) = &self.phys.act {
            if *k == key {
                return v.clone();
            }
        }
        let v: Vec<usize> =
            self.devs.iter().enumerate().filter(|(_, d)| d.as_ref().map_or(false, |d| self.reg.device_type(&d.def) == Some("actuator"))).map(|(i, _)| i).collect();
        self.phys.act = Some((key, v.clone()));
        v
    }
    /// 動いている途中のアクチュエーターがあるか
    pub fn actuator_busy(&mut self) -> bool {
        self.actuator_indices().iter().any(|&i| self.devs[i].as_ref().map_or(false, |d| crate::core::actuator::act_busy(&d.state)))
    }
    /// トルクに上限のある（0 なら自由に回る）回転・ヒンジがあるか（A-52）
    pub fn has_free_joint(&self) -> bool {
        self.rotors.iter().any(|r| self.devs[r.dev].as_ref().map_or(false, |d| crate::core::actuator::act_torque(&d.state).is_finite()))
    }
    /// 機器があるか
    pub fn has_devices(&mut self) -> bool {
        let key = self.vkey();
        if let Some((k, v)) = self.phys.hasdev {
            if k == key {
                return v;
            }
        }
        let any = self.devs.iter().any(|d| d.is_some());
        self.phys.hasdev = Some((key, any));
        any
    }

    /// アクチュエーター i の両側（本体の部分と出力の先の部分）が、どちらもアンカーで固定されている（動かせない）か
    pub fn actuator_locked(&mut self, i: usize) -> bool {
        let anc = self.anchor_index();
        let Some(Some(d)) = self.devs.get(i) else { return false };
        if anc.is_empty() {
            return false;
        }
        let _ = d;
        let oc = crate::core::actuator::output_cell(self, i);
        let Some(&j) = self.index.get(&oc) else { return false };
        let label = self.part_labels();
        let fixed: HashSet<usize> = anc.iter().map(|a| label[*a]).collect();
        fixed.contains(&label[i]) && fixed.contains(&label[j])
    }

    /// ブロックの「部分」の番号（アクチュエーターの出力面の結合をたどらずにつながっている物が同じ番号）
    pub fn part_labels(&mut self) -> Vec<usize> {
        let key = self.vkey();
        if let Some((k, v)) = &self.phys.part {
            if *k == key {
                return v.clone();
            }
        }
        let n = self.n();
        let mut parent: Vec<usize> = (0..n).collect();
        let joints: HashSet<LinkKey> = self.rotors.iter().map(|r| r.key).collect();
        for k in self.links.iter().chain(self.extras.keys()) {
            if joints.contains(k) {
                continue;
            }
            if let (Some(&a), Some(&b)) = (self.index.get(&k.0), self.index.get(&k.1)) {
                let rb = find(&mut parent, b);
                let ra = find(&mut parent, a);
                parent[ra] = rb;
            }
        }
        let label: Vec<usize> = (0..n).map(|k| find(&mut parent, k)).collect();
        self.phys.part = Some((key, label.clone()));
        label
    }
    /// ブロック i と同じ部分のブロックの番号
    pub fn part_of(&mut self, i: usize) -> Vec<usize> {
        let label = self.part_labels();
        let li = label[i];
        (0..label.len()).filter(|&k| label[k] == li).collect()
    }

    /// 形と置き場所が変わっていなければ同じになる値
    pub fn pose_key(&self) -> PoseKey {
        let n = self.n();
        let p = if n == 0 || self.pos.is_empty() {
            [0.0; 4]
        } else {
            let l = self.pos.len() - 1;
            [self.pos[0][0], self.pos[0][1], self.pos[l][2], self.pos[l][0]]
        };
        PoseKey { version: self.version, n, mode: self.mode, p }
    }

    /// ブロックの中心（止まっている物は計算を使い回す）
    pub fn centers_cached(&mut self) -> Vec<V3> {
        if !self.still() {
            return self.voxel_centers();
        }
        let k = self.pose_key();
        if let Some((kk, v)) = &self.phys.ctr {
            if *kk == k {
                return v.clone();
            }
        }
        let v = self.voxel_centers();
        self.phys.ctr = Some((k, v.clone()));
        v
    }
    pub fn frames_cached(&mut self) -> Vec<M3> {
        if !self.still() {
            return self.voxel_frames();
        }
        let k = self.pose_key();
        if let Some((kk, v)) = &self.phys.frm {
            if *kk == k {
                return v.clone();
            }
        }
        let v = self.voxel_frames();
        self.phys.frm = Some((k, v.clone()));
        v
    }

    /// 外側の球 (中心, 半径)。止まっている物は使い回す
    pub fn bounds(&mut self) -> (V3, f64) {
        let still = self.still();
        let k = self.pose_key();
        if still {
            if let Some((kk, v)) = &self.phys.bnd {
                if *kk == k {
                    return *v;
                }
            }
        }
        let b = self.bounds_now();
        if still {
            self.phys.bnd = Some((k, b));
        }
        b
    }
    /// 外側の球（覚えを使わない）
    pub fn bounds_now(&self) -> (V3, f64) {
        if self.pos.is_empty() {
            return ([0.0; 3], 0.0);
        }
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for q in &self.pos {
            for k in 0..3 {
                lo[k] = lo[k].min(q[k]);
                hi[k] = hi[k].max(q[k]);
            }
        }
        ([(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5, (lo[2] + hi[2]) * 0.5], norm(sub(hi, lo)) * 0.5)
    }

    /// 止まっていて、毎ティック処理する機器が無い。slow_ok：ライトのように、ときどきまとめて処理すれば足りる機器だけなら true
    pub fn is_quiet(&mut self, slow_ok: bool) -> bool {
        if !self.is_static() {
            return false;
        }
        let key = self.vkey();
        if !matches!(&self.phys.quiet, Some((k, ..)) if *k == key) {
            let (mut passive, mut slow, mut comps) = (true, true, vec![]);
            for (i, d) in self.devs.iter().enumerate() {
                let Some(d) = d else { continue };
                let t = self.reg.device_type(&d.def).unwrap_or("");
                let inp = PASSIVE_DEVICES.contains(&t);
                passive &= inp;
                slow &= inp || SLOW_DEVICES.contains(&t);
                if t == "computer" {
                    comps.push(i);
                }
            }
            self.phys.quiet = Some((key, passive, comps, slow));
        }
        let (_, passive, comps, slow) = self.phys.quiet.as_ref().unwrap();
        if !(if slow_ok { *slow } else { *passive }) {
            return false;
        }
        !comps.iter().any(|&i| self.devs[i].as_ref().map_or(false, |d| d.state.get("running").map_or(false, truthy)))
    }

    /// (R, t)：格子の座標（セル × 大きさ）→ ワールド。止まっている物は使い回す
    pub fn lattice_pose(&mut self) -> (M3, V3) {
        let still = self.still();
        if matches!(self.mode, Mode::Rigid | Mode::Rails) && self.phys.rb.is_some() && !still {
            return self.fit(None);
        }
        let k = self.pose_key();
        if still {
            if let Some((kk, v)) = &self.phys.lat {
                if *kk == k {
                    return *v;
                }
            }
        }
        let out = self.fit(None);
        if still {
            self.phys.lat = Some((k, out));
        }
        out
    }

    /// 遠くから見せる「それっぽい色の箱」：(中心, 半分の大きさ, 色)。格子の座標（セル単位）
    pub fn lod_boxes(&mut self) -> (Vec<V3>, Vec<V3>, Vec<V3>) {
        let key = self.vkey();
        if let Some((k, v)) = &self.phys.lod {
            if *k == key {
                return v.clone();
            }
        }
        let out = self.lod_boxes_now();
        self.phys.lod = Some((key, out.clone()));
        out
    }
    fn lod_boxes_now(&self) -> (Vec<V3>, Vec<V3>, Vec<V3>) {
        let n = self.n();
        if n == 0 {
            return (vec![], vec![], vec![]);
        }
        let lc = LOD_CELL;
        let grey = [0.6, 0.6, 0.6];
        let mut cols = vec![];
        let mut mid: Vec<(String, String)> = vec![];
        for (m, d) in self.mats.iter().zip(&self.devs) {
            cols.push(match (crate::core::paint::color(m), d) {
                (Some(c), _) => c,
                (None, Some(d)) => self.reg.get("devices", &d.def).and_then(|s| s.get("color")).and_then(as_v3).unwrap_or(grey),
                (None, None) => self.reg.material_color(m),
            });
            mid.push((m.clone(), d.as_ref().map(|d| d.def.clone()).unwrap_or_default()));
        }
        let key_of = |c: &Cell| [c[0].div_euclid(lc), c[1].div_euclid(lc), c[2].div_euclid(lc)];
        let mut uniq: Vec<Cell> = self.cells.iter().map(key_of).collect();
        uniq.sort();
        uniq.dedup();
        let inv: Vec<usize> = self.cells.iter().map(|c| uniq.binary_search(&key_of(c)).unwrap_or(0)).collect();
        let gn = uniq.len();
        let mut lo = vec![[i64::MAX; 3]; gn];
        let mut hi = vec![[i64::MIN; 3]; gn];
        let mut members: Vec<Vec<usize>> = vec![vec![]; gn];
        for (i, (c, &g)) in self.cells.iter().zip(&inv).enumerate() {
            members[g].push(i);
            for k in 0..3 {
                lo[g][k] = lo[g][k].min(c[k]);
                hi[g][k] = hi[g][k].max(c[k] + 1);
            }
        }
        let mut col = vec![[0.0; 3]; gn];
        for g in 0..gn {
            let sel = &members[g];
            let mut cnt: Vec<(&(String, String), usize)> = vec![];
            for &i in sel {
                match cnt.iter_mut().find(|x| x.0 == &mid[i]) {
                    Some(x) => x.1 += 1,
                    None => cnt.push((&mid[i], 1)),
                }
            }
            let mx = cnt.iter().map(|x| x.1).max().unwrap_or(0);
            let best: Vec<&(String, String)> = cnt.iter().filter(|x| x.1 == mx).map(|x| x.0).collect();
            let pick: Vec<V3> = sel.iter().filter(|&&i| best.contains(&&mid[i])).map(|&i| cols[i]).collect();
            col[g] = mean_pts(&pick);
        }
        let c = (0..gn).map(|g| [0, 1, 2].map(|k| (lo[g][k] + hi[g][k]) as f64 * 0.5)).collect();
        let e = (0..gn).map(|g| [0, 1, 2].map(|k| (hi[g][k] - lo[g][k]) as f64 * 0.5)).collect();
        (c, e, col)
    }

    /// 構築物どうしの押し出しに使う、ブロックごとの質量の逆数。アンカーで固定されたブロックはほぼ 0
    pub fn collision_inv(&self) -> Vec<f64> {
        let mut v: Vec<f64> = self.inv_mass.iter().step_by(8).copied().collect();
        if self.anchored() {
            let n = self.n();
            let mut done = false;
            if self.mode == Mode::Art {
                if let Some(a) = &self.phys.art {
                    if a.n == n && a.any_fixed() {
                        for (i, g) in a.gid.iter().enumerate() {
                            if a.fixed[*g] {
                                v[i] = FIXED_INV;
                            }
                        }
                        done = true;
                    }
                }
            }
            if !done {
                v.iter_mut().for_each(|x| *x = FIXED_INV);
            }
        }
        v
    }

    /// ブロック i の中心（ワールド座標）
    pub fn voxel_center(&self, i: usize) -> V3 {
        mean_pts(&self.pos[8 * i..8 * i + 8])
    }
    pub fn voxel_centers(&self) -> Vec<V3> {
        self.pos.chunks_exact(8).map(mean_pts).collect()
    }
    /// 各ボクセルのローカル軸。行が x, y, z 軸（単位ベクトル）
    pub fn voxel_frames(&self) -> Vec<M3> {
        self.pos
            .chunks_exact(8)
            .map(|b| {
                let mut out = [[0.0; 3]; 3];
                for (a, (hi, lo)) in [([1, 3, 5, 7], [0, 2, 4, 6]), ([2, 3, 6, 7], [0, 1, 4, 5]), ([4, 5, 6, 7], [0, 1, 2, 3])].iter().enumerate() {
                    let mut s = [0.0; 3];
                    for q in 0..4 {
                        let d = sub(b[hi[q]], b[lo[q]]);
                        for k in 0..3 {
                            s[k] += d[k];
                        }
                    }
                    let e = [s[0] / 4.0, s[1] / 4.0, s[2] / 4.0];
                    let l = ((0.0 + e[0] * e[0]) + e[1] * e[1] + e[2] * e[2]).sqrt().max(1e-9);
                    out[a] = [e[0] / l, e[1] / l, e[2] / l];
                }
                out
            })
            .collect()
    }

    /// 各頂点に対応する芯の最近点（この点から半径 size/2 が見た目の表面。内部の頂点は NaN）
    pub fn contact_cores(&self) -> Vec<V3> {
        crate::phys::contact_cores(self.pos.as_flattened(), &self.phys.ctype, &self.phys.cidx)
            .unwrap_or_else(|_| vec![[f64::NAN; 3]; self.pos.len()])
    }

    /// 現在の頂点位置にもっとも合う剛体変換 (R, t)（idx：その番号のブロックだけで合わせる）
    pub fn rigid_fit(&self, idx: Option<&[usize]>) -> (M3, V3) {
        self.fit(idx)
    }

    pub fn angular_velocity(&self) -> V3 {
        if self.mass.len() != self.pos.len() || self.pos.is_empty() {
            return [0.0; 3];
        }
        let m = &self.mass;
        let com = wmean(&self.pos, m);
        let vc = wmean(&self.vel, m);
        let mut lm = [0.0; 3];
        let mut ii = [[0.0; 3]; 3];
        for q in 0..self.pos.len() {
            let r = sub(self.pos[q], com);
            let c = cross(r, sub(self.vel[q], vc));
            let rr = dot(r, r);
            for k in 0..3 {
                lm[k] += c[k] * m[q];
                for j in 0..3 {
                    ii[k][j] += m[q] * ((if k == j { rr } else { 0.0 }) - r[k] * r[j]);
                }
            }
        }
        for k in 0..3 {
            ii[k][k] += 1e-6;
        }
        solve3(&ii, lm).unwrap_or([0.0; 3])
    }

    /// 描画用：剛体・レール・静止中なら置き方。ブロックごとに動いている間は None
    pub fn render_transform(&mut self) -> Option<RenderTransform> {
        if matches!(self.mode, Mode::Rigid | Mode::Rails) {
            if let Some(rb) = &self.phys.rb {
                return Some(RenderTransform { r: rb.r, x: rb.x, tag: ("rb", self.phys.rb_epoch, self.version) });
            }
        }
        if self.asleep {
            let ep = self.phys.sleep_epoch;
            if !matches!(self.phys.sleep_anchor, Some((e, _)) if e == ep) {
                let p0 = self.pos.first().copied().unwrap_or([0.0; 3]);
                self.phys.sleep_anchor = Some((ep, p0));
            }
            let anc = self.phys.sleep_anchor.map(|x| x.1).unwrap_or([0.0; 3]);
            return Some(RenderTransform { r: v3::eye(), x: anc, tag: ("sleep", ep, self.version) });
        }
        None
    }
}

/// つながりの根（経路を縮めながら）
pub(crate) fn find(parent: &mut [usize], mut x: usize) -> usize {
    while parent[x] != x {
        parent[x] = parent[parent[x]];
        x = parent[x];
    }
    x
}
