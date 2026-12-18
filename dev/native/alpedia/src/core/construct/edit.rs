//! 構築物：ボクセルを足す・消す・分ける・合わせる・向きを直す・つなぎ直す（担当：構築物）。

use std::collections::{BTreeSet, HashSet};

use super::build::{lattice_corner, mean_pts, rest_block, DevIn};
use super::query::find;
use super::*;
use crate::util::v3::{mv, norm, sub, M3};

/// 向きをそろえる 1 つのボクセルの並べ替え：頂点の並べ替え perm（古い番号 → 新しい番号）と、旧ローカル→新ローカルの回転
#[derive(Clone, Debug)]
pub struct Reorient {
    pub perm: [usize; 8],
    pub m: M3,
}

impl Construct {
    /// ボクセルを足す。positions：新しいボクセルの 8 頂点の位置。隣のボクセルと近ければ結合する。
    /// 足したボクセルの番号（そのセルにもうあれば None）
    pub fn add_voxel(&mut self, cell: Cell, mat: &str, dev: Option<&DevIn>, positions: &[V3; 8]) -> Option<usize> {
        if self.index.contains_key(&cell) {
            return None;
        }
        self.cells.push(cell);
        self.mats.push(mat.to_string());
        let d = dev.map(|d| super::build::init_device(&self.reg, &self.name, &d.def, d.dir, d.name.as_deref(), d.state.as_ref()));
        self.devs.push(d);
        let n = self.n();
        let mut v = [0.0; 3];
        if n > 1 {
            let ctr = mean_pts(positions);
            let mut best = (f64::INFINITY, 0usize);
            for j in 0..n - 1 {
                let dd = norm(sub(mean_pts(&self.pos[8 * j..8 * j + 8]), ctr));
                if dd < best.0 {
                    best = (dd, j);
                }
            }
            v = mean_pts(&self.vel[8 * best.1..8 * best.1 + 8]);
        }
        self.pos.extend_from_slice(positions);
        self.vel.extend(std::iter::repeat(v).take(8));
        self.rest.push(rest_block(self.size));
        self.act_scale.push([1.0; 3]);
        let i = n - 1;
        for d in 0..6 {
            let nb = [cell[0] + DIRS[d][0], cell[1] + DIRS[d][1], cell[2] + DIRS[d][2]];
            let Some(&j) = self.index.get(&nb) else { continue };
            let dist = joint_pairs(d).iter().map(|&(ca, cb)| norm(sub(positions[ca], self.pos[8 * j + cb]))).fold(f64::NEG_INFINITY, f64::max);
            if dist < self.size * 0.35 {
                self.links.insert(link_key(cell, nb));
            }
        }
        self.force = vec![[0.0; 3]; 8 * n];
        self.rebuild();
        Some(i)
    }

    /// ボクセルを消す（負の番号は後ろから）。消したセルを返す
    pub fn remove_voxels(&mut self, idxs: &[i64]) -> Vec<Cell> {
        let n = self.n();
        let mut keep = vec![true; n];
        let mut removed = vec![];
        for &i in idxs {
            let i = if i < 0 { i + n as i64 } else { i };
            if i < 0 || i as usize >= n {
                continue;
            }
            keep[i as usize] = false;
            removed.push(self.cells[i as usize]);
        }
        self.apply_keep(&keep);
        let rs: HashSet<Cell> = removed.iter().copied().collect();
        self.links.retain(|k| !rs.contains(&k.0) && !rs.contains(&k.1));
        self.rebuild();
        removed
    }

    /// keep のボクセルだけ残す（結合・形はそのまま。呼んだ側が rebuild する）
    pub fn apply_keep(&mut self, keep: &[bool]) {
        let pick = |i: &usize| keep.get(*i).copied().unwrap_or(false);
        let idx: Vec<usize> = (0..self.n()).filter(pick).collect();
        self.cells = idx.iter().map(|&i| self.cells[i]).collect();
        self.mats = idx.iter().map(|&i| self.mats[i].clone()).collect();
        self.devs = idx.iter().map(|&i| self.devs[i].clone()).collect();
        self.pos = idx.iter().flat_map(|&i| self.pos[8 * i..8 * i + 8].to_vec()).collect();
        self.vel = idx.iter().flat_map(|&i| self.vel[8 * i..8 * i + 8].to_vec()).collect();
        self.rest = idx.iter().map(|&i| self.rest[i]).collect();
        self.act_scale = idx.iter().map(|&i| self.act_scale[i]).collect();
        self.force = vec![[0.0; 3]; 8 * idx.len()];
    }

    /// 結合で繋がっているボクセル群に分ける（最初に出てきた順）
    pub fn components(&self) -> Vec<Vec<usize>> {
        let n = self.n();
        let mut parent: Vec<usize> = (0..n).collect();
        for k in self.links.iter().chain(self.extras.keys()) {
            if let (Some(&a), Some(&b)) = (self.index.get(&k.0), self.index.get(&k.1)) {
                let (ra, rb) = (find(&mut parent, a), find(&mut parent, b));
                if ra != rb {
                    parent[ra] = rb;
                }
            }
        }
        let mut order: Vec<usize> = vec![];
        let mut groups: HashMap<usize, Vec<usize>> = HashMap::new();
        for i in 0..n {
            let r = find(&mut parent, i);
            groups
                .entry(r)
                .or_insert_with(|| {
                    order.push(r);
                    vec![]
                })
                .push(i);
        }
        order.into_iter().filter_map(|r| groups.remove(&r)).collect()
    }

    /// ちぎれた部分を別の構築物に分ける。新しい構築物を返す（いちばん大きい部分が自分に残る）
    pub fn split(&mut self) -> Vec<Construct> {
        let mut comps = self.components();
        if comps.len() <= 1 {
            return vec![];
        }
        comps.sort_by(|a, b| b.len().cmp(&a.len()));
        let name = format!("{}の破片", self.name);
        let mut out = vec![];
        for comp in &comps[1..] {
            let mut sb = Construct::new(self.reg.clone(), self.size, None, Some(name.clone()));
            sb.soft_ok = self.soft_ok; // 破片も柔らかいまま（完全剛体モードの中の見せ場）
            sb.cells = comp.iter().map(|&i| self.cells[i]).collect();
            sb.mats = comp.iter().map(|&i| self.mats[i].clone()).collect();
            sb.devs = comp.iter().map(|&i| self.devs[i].clone()).collect();
            sb.pos = comp.iter().flat_map(|&i| self.pos[8 * i..8 * i + 8].to_vec()).collect();
            sb.vel = comp.iter().flat_map(|&i| self.vel[8 * i..8 * i + 8].to_vec()).collect();
            sb.rest = comp.iter().map(|&i| self.rest[i]).collect();
            sb.act_scale = comp.iter().map(|&i| self.act_scale[i]).collect();
            let cs: HashSet<Cell> = sb.cells.iter().copied().collect();
            sb.links = self.links.iter().filter(|l| cs.contains(&l.0) && cs.contains(&l.1)).copied().collect();
            sb.extras = self.extras.iter().filter(|(k, _)| cs.contains(&k.0) && cs.contains(&k.1)).map(|(k, v)| (*k, v.clone())).collect();
            sb.force = vec![[0.0; 3]; 8 * comp.len()];
            sb.rebuild();
            out.push(sb);
        }
        let mut keep = vec![false; self.n()];
        for &i in &comps[0] {
            keep[i] = true;
        }
        self.apply_keep(&keep);
        let cs: HashSet<Cell> = self.cells.iter().copied().collect();
        self.links.retain(|l| cs.contains(&l.0) && cs.contains(&l.1));
        self.rebuild();
        out
    }

    /// 別の構築物を取り込む。cell_map：other のセル → このセルの対応。
    /// xform：ボクセル番号 → 向きの並べ替え（90° 単位で向きをそろえるとき）
    pub fn absorb(&mut self, mut other: Construct, cell_map: &HashMap<Cell, Cell>, xform: Option<&HashMap<usize, Reorient>>)
        -> Result<(), String> {
        let map = |c: &Cell| -> Result<Cell, String> { cell_map.get(c).copied().ok_or_else(|| "セルの対応がありません".to_string()) };
        for c in &other.cells {
            if self.index.contains_key(&map(c)?) {
                return Err("セルが重なっています".into());
            }
        }
        if let Some(x) = xform {
            if !x.is_empty() {
                other.reorient(x);
            }
        }
        for c in &other.cells {
            self.cells.push(map(c)?);
        }
        self.mats.extend(other.mats.drain(..));
        self.devs.extend(other.devs.drain(..));
        self.pos.extend_from_slice(&other.pos);
        self.vel.extend_from_slice(&other.vel);
        self.rest.extend_from_slice(&other.rest);
        self.act_scale.extend_from_slice(&other.act_scale);
        for k in &other.links {
            self.links.insert(link_key(map(&k.0)?, map(&k.1)?));
        }
        for (k, v) in &other.extras {
            self.extras.insert(link_key(map(&k.0)?, map(&k.1)?), v.clone());
        }
        for (k, v) in &other.storage {
            let cur = self.storage.get(k).and_then(crate::util::val::as_f64).unwrap_or(0.0);
            let add = crate::util::val::as_f64(v).unwrap_or(0.0);
            self.storage.insert(k.clone(), crate::util::val::num(cur + add));
        }
        for (k, v) in &other.cavity_air {
            self.cavity_air.insert(cell_map.get(k).copied().unwrap_or(*k), *v);
        }
        self.force = vec![[0.0; 3]; 8 * self.n()];
        self.rebuild();
        Ok(())
    }

    /// ブロック keep の今の位置から格子の置き方を求め、残りのブロックをその格子の位置に置き直す
    pub fn snap_to_lattice(&mut self, keep: &[usize]) {
        let n = self.n();
        if keep.is_empty() || keep.len() == n {
            return;
        }
        let ks: BTreeSet<usize> = keep.iter().copied().collect();
        let anc: BTreeSet<usize> = self.anchor_index().into_iter().filter(|a| ks.contains(a)).collect();
        let fit: Vec<usize> = if anc.is_empty() {
            keep.to_vec()
        } else {
            // 固定されている部分（アクチュエーターの先で回っている所は除く）で格子を求める
            let mut s = BTreeSet::new();
            for a in &anc {
                s.extend(self.part_of(*a));
            }
            s.into_iter().collect()
        };
        let (r, t) = self.fit(Some(&fit));
        let amax = |c: &Cell| c.iter().map(|x| x.abs()).max().unwrap_or(0);
        let span = keep.iter().map(|&k| amax(&self.cells[k])).max().unwrap_or(0) as f64 + 50.0;
        let others: Vec<usize> = (0..n).filter(|i| !ks.contains(i)).filter(|&i| (amax(&self.cells[i]) as f64) < span).collect();
        if others.is_empty() {
            return;
        }
        let prev_ok = self.phys.prev.len() == 8 * n;
        for &i in &others {
            for k in 0..8 {
                let p = crate::util::v3::add(mv(&r, lattice_corner(self.cells[i], k, self.size)), t);
                self.pos[8 * i + k] = p;
                self.vel[8 * i + k] = [0.0; 3];
                if prev_ok {
                    self.phys.prev[8 * i + k] = p;
                }
            }
        }
        self.wake(true);
    }

    /// ボクセルの頂点番号と向きを、指定の回転で並べ替える（格子にそろえるため）
    pub fn reorient(&mut self, xform: &HashMap<usize, Reorient>) {
        let mut pmap: HashMap<Cell, [usize; 8]> = HashMap::new();
        for (&k, x) in xform {
            if k >= self.n() {
                continue;
            }
            let (p0, v0, r0) = (self.pos[8 * k..8 * k + 8].to_vec(), self.vel[8 * k..8 * k + 8].to_vec(), self.rest[k]);
            for old in 0..8 {
                self.pos[8 * k + x.perm[old]] = p0[old];
                self.vel[8 * k + x.perm[old]] = v0[old];
                self.rest[k][x.perm[old]] = mv(&x.m, r0[old]);
            }
            let m = &x.m;
            let am = [[m[0][0].abs(), m[0][1].abs(), m[0][2].abs()], [m[1][0].abs(), m[1][1].abs(), m[1][2].abs()], [m[2][0].abs(), m[2][1].abs(), m[2][2].abs()]];
            self.act_scale[k] = mv(&am, self.act_scale[k]);
            pmap.insert(self.cells[k], x.perm);
            if let Some(d) = &mut self.devs[k] {
                let dv = DIRS[d.dir % 6];
                let r = mv(m, [dv[0] as f64, dv[1] as f64, dv[2] as f64]);
                let t = [r[0].round_ties_even() as i64, r[1].round_ties_even() as i64, r[2].round_ties_even() as i64];
                if let Some(nd) = dir_index(t) {
                    d.dir = nd;
                }
            }
        }
        for (key, lst) in self.extras.iter_mut() {
            let (pa, pb) = (pmap.get(&key.0), pmap.get(&key.1));
            for e in lst.iter_mut() {
                if let Some(p) = pa {
                    e.0 = p[e.0];
                }
                if let Some(p) = pb {
                    e.1 = p[e.1];
                }
            }
        }
    }

    /// 再結合する素材どうしが近づいていたら結合を足す。足したら true
    pub fn try_rebond(&mut self) -> bool {
        // 眠っていて、前に確かめてから形も眠りも変わっていなければ、近づいたブロックも無い（A-23）
        let key = (self.version, self.phys.sleep_epoch, self.asleep);
        if key.2 && self.phys.rebond_key == Some(key) {
            return false;
        }
        self.phys.rebond_key = Some(key);
        let rbd = &self.phys.v_rebond;
        if !rbd.iter().any(|x| *x) {
            return false;
        }
        let idx: Vec<usize> = (0..rbd.len()).filter(|&i| rbd[i]).collect();
        let ctr = self.voxel_centers();
        let sel: Vec<V3> = idx.iter().map(|&i| ctr[i]).collect();
        let pairs = crate::phys::pairs_within(&sel, self.size * 1.15);
        let mut added = false;
        for (a, b) in pairs {
            let (ia, ib) = (idx[a], idx[b]);
            let key = link_key(self.cells[ia], self.cells[ib]);
            if self.links.contains(&key) || self.extras.contains_key(&key) {
                continue;
            }
            let (ia, ib) = (self.index[&key.0], self.index[&key.1]);
            let mut dd = Vec::with_capacity(64);
            for ca in 0..8 {
                for cb in 0..8 {
                    dd.push((norm(sub(self.pos[8 * ia + ca], self.pos[8 * ib + cb])), ca * 8 + cb));
                }
            }
            let lim = self.phys.v_rebond_dist[ia].max(self.phys.v_rebond_dist[ib]);
            dd.sort_by(|x, y| x.0.partial_cmp(&y.0).unwrap_or(std::cmp::Ordering::Equal));
            let lst: Vec<(usize, usize, f64)> = dd.iter().take(4).filter(|(d, _)| *d < lim).map(|(d, o)| (o / 8, o % 8, d * 0.5)).collect();
            if !lst.is_empty() {
                self.extras.insert(key, lst);
                added = true;
            }
        }
        if added {
            self.rebuild();
        }
        added
    }
}
