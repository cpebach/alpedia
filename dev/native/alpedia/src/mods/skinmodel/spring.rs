//! 揺れもの（髪・ベルトなど）。VRM のスプリングボーンの決まり（慣性・元の形に戻る力・重力・体との当たり）を、
//! 骨の段ごとに計算する（前の code/spring.py）。ワールド座標で計算するので、走ったり向きを変えたりすると揺れる。
//!
//! VRM 0.x（secondaryAnimation）と VRM 1.0（VRMC_springBone）の両方を読む。

use std::collections::{HashMap, HashSet};

use super::vrm::{m3_of, m3v, m4_pos, mat_to_quat, qmat, unscale_cols, Vrm, M4, Q};
use crate::util::v3::{self, V3};
use crate::util::{Val, ValExt};

type M3 = [[f64; 3]; 3];

fn mm3(a: &M3, b: &M3) -> M3 {
    v3::mm(a, b)
}

#[derive(Clone)]
struct Prm {
    stiff: f64,
    drag: f64,
    grav: V3,
    hit: f64,
    cols: Vec<(usize, V3, f64)>,
}

/// 揺れもの
pub struct Spring {
    /// 揺れる骨の数（0 なら何もしない）
    pub n: usize,
    node: Vec<usize>,
    axis: Vec<V3>,
    length: Vec<f64>,
    stiff: Vec<f64>,
    drag: Vec<f64>,
    grav: Vec<V3>,
    hit: Vec<f64>,
    col_node: Vec<usize>,
    col_off: Vec<V3>,
    col_r: Vec<f64>,
    levels: Vec<Vec<usize>>,
    rl: Vec<M3>,
    /// 揺れる骨の下に揺れない骨が無い（全体の行列を計算し直さなくてよい）
    pub complete: bool,
    cur: Option<Vec<V3>>,
    prev: Vec<V3>,
}

fn v3of(v: &Val, d: V3) -> V3 {
    match v {
        Val::Object(_) => [v.f("x", d[0]), v.f("y", d[1]), v.f("z", d[2])],
        Val::Array(a) => [0, 1, 2].map(|k| a.get(k).and_then(crate::util::val::as_f64).unwrap_or(d[k])),
        _ => d,
    }
}

impl Spring {
    pub fn new(vrm: &Vrm) -> Spring {
        let mut joints: Vec<(usize, Prm)> = vec![];
        let mut children: HashMap<usize, Vec<usize>> = HashMap::new();
        for (i, &p) in vrm.parent.iter().enumerate() {
            if p >= 0 {
                children.entry(p as usize).or_default().push(i);
            }
        }
        let ext = vrm.js.get("extensions").cloned().unwrap_or(Val::Null);
        if vrm.version == 0 {
            let sa = vrm.ext.get("secondaryAnimation").cloned().unwrap_or(Val::Null);
            let cols: Vec<Vec<(usize, V3, f64)>> = sa.list("colliderGroups").iter().map(|cg| {
                let node = cg.i("node", 0).max(0) as usize;
                cg.list("colliders").iter().map(|c| (node, v3of(c.get("offset").unwrap_or(&Val::Null), [0.0; 3]), c.f("radius", 0.0))).collect()
            }).collect();
            for g in sa.list("boneGroups") {
                let gd = v3of(g.get("gravityDir").unwrap_or(&Val::Null), [0.0, -1.0, 0.0]);
                let gp = g.f("gravityPower", 0.0);
                let stiff = g.get("stiffiness").or(g.get("stiffness")).and_then(crate::util::val::as_f64).unwrap_or(1.0);
                let mut cl = vec![];
                for k in g.list("colliderGroups") {
                    if let Some(k) = k.as_u64() {
                        if let Some(c) = cols.get(k as usize) {
                            cl.extend(c.iter().cloned());
                        }
                    }
                }
                let prm = Prm { stiff, drag: g.f("dragForce", 0.4), grav: v3::scl(gd, gp), hit: g.f("hitRadius", 0.02), cols: cl };
                for root in g.list("bones") {
                    let Some(root) = root.as_u64() else { continue };
                    let mut stack = vec![root as usize];
                    while let Some(n) = stack.pop() {
                        joints.push((n, prm.clone()));
                        stack.extend(children.get(&n).cloned().unwrap_or_default());
                    }
                }
            }
        } else if let Some(sb) = ext.get("VRMC_springBone") {
            let colliders: Vec<Option<(usize, V3, f64)>> = sb.list("colliders").iter().map(|c| {
                let sh = c.get("shape").and_then(|s| s.get("sphere"))?;
                Some((c.i("node", 0).max(0) as usize, v3of(sh.get("offset").unwrap_or(&Val::Null), [0.0; 3]), sh.f("radius", 0.0)))
            }).collect();
            let cgs: Vec<Vec<(usize, V3, f64)>> = sb.list("colliderGroups").iter().map(|cg| {
                cg.list("colliders").iter().filter_map(|i| colliders.get(i.as_u64()? as usize).cloned().flatten()).collect()
            }).collect();
            for s in sb.list("springs") {
                let cl: Vec<(usize, V3, f64)> = s.list("colliderGroups").iter()
                    .filter_map(|k| cgs.get(k.as_u64()? as usize)).flatten().cloned().collect();
                for j in s.list("joints") {
                    let gd = v3of(j.get("gravityDir").unwrap_or(&Val::Null), [0.0, -1.0, 0.0]);
                    let prm = Prm { stiff: j.f("stiffness", 1.0), drag: j.f("dragForce", 0.5), grav: v3::scl(gd, j.f("gravityPower", 0.0)),
                                    hit: j.f("hitRadius", 0.0), cols: cl.clone() };
                    joints.push((j.i("node", 0).max(0) as usize, prm));
                }
            }
        }
        // 重複を除き、親から順の段に分ける
        let nn = vrm.parent.len();
        let mut seen = HashSet::new();
        let uniq: Vec<(usize, Prm)> = joints.into_iter().filter(|(n, _)| *n < nn && seen.insert(*n)).collect();
        let n = uniq.len();
        let mut sp = Spring {
            n, node: vec![], axis: vec![], length: vec![], stiff: vec![], drag: vec![], grav: vec![], hit: vec![], col_node: vec![],
            col_off: vec![], col_r: vec![], levels: vec![], rl: vec![], complete: true, cur: None, prev: vec![],
        };
        if n == 0 {
            return sp;
        }
        sp.node = uniq.iter().map(|(n, _)| *n).collect();
        let idx: HashSet<usize> = sp.node.iter().copied().collect();
        for &nd in &sp.node {
            let ch = children.get(&nd).cloned().unwrap_or_default();
            let t = if let Some(&c) = ch.first() {
                [vrm.t[c][0] * vrm.s[c][0], vrm.t[c][1] * vrm.s[c][1], vrm.t[c][2] * vrm.s[c][2]]
            } else {
                // 末端：自分の向きに 7cm 伸ばす（VRM と同じ）
                let t = vrm.t[nd];
                v3::scl(t, 0.07 / v3::norm(t).max(1e-9))
            };
            let l = v3::norm(t);
            sp.length.push(l);
            sp.axis.push(v3::scl(t, 1.0 / l.max(1e-9)));
        }
        for (_, p) in &uniq {
            sp.stiff.push(p.stiff);
            sp.drag.push(p.drag);
            sp.grav.push(p.grav);
            sp.hit.push(p.hit);
        }
        // 当たりの球（全部まとめる。組ごとの区別はしない）
        let mut cs: Vec<(usize, V3, f64)> = vec![];
        for (_, p) in &uniq {
            for c in &p.cols {
                if !cs.iter().any(|x| x.0 == c.0 && x.1 == c.1 && x.2 == c.2) && c.0 < nn {
                    cs.push(*c);
                }
            }
        }
        sp.col_node = cs.iter().map(|c| c.0).collect();
        sp.col_off = cs.iter().map(|c| c.1).collect();
        sp.col_r = cs.iter().map(|c| c.2).collect();
        let mut depth = vec![0usize; n];
        for (k, &nd) in sp.node.iter().enumerate() {
            let (mut d, mut p) = (0, vrm.parent[nd]);
            while p >= 0 && idx.contains(&(p as usize)) {
                d += 1;
                p = vrm.parent[p as usize];
            }
            depth[k] = d;
        }
        let maxd = depth.iter().copied().max().unwrap_or(0);
        sp.levels = (0..=maxd).map(|d| (0..n).filter(|&k| depth[k] == d).collect()).collect();
        sp.rl = sp.node.iter().map(|&nd| qmat(vrm.r[nd])).collect();
        sp.complete = sp.node.iter().all(|nd| children.get(nd).map_or(true, |ch| ch.iter().all(|c| idx.contains(c))));
        sp
    }

    /// 見えていなかった間の動きで跳ねないように、次の step で元の形から始める
    pub fn reset(&mut self) {
        self.cur = None;
    }

    /// g：姿勢をつけた骨の行列（モデル座標）、t・r：ローカルの位置と回転、a・tr：モデル → ワールドの変換、dt：秒。
    /// 戻り値：(揺れを入れた骨の行列, ローカルの回転（complete でないときだけ更新）)
    #[allow(clippy::too_many_arguments)]
    pub fn step(&mut self, vrm: &Vrm, mut g: Vec<M4>, t: &[V3], r: &[Q], a: &M3, tr: V3, dt: f64) -> (Vec<M4>, Vec<Q>) {
        let mut r = r.to_vec();
        if self.n == 0 || dt <= 0.0 {
            return (g, r);
        }
        let dt = dt.min(1.0 / 20.0);
        let ainv = v3::inv(a).unwrap_or_else(v3::eye);
        let scale = v3::det(a).abs().cbrt();
        let cc: Vec<V3> = (0..self.col_r.len()).map(|k| {
            let gm = &g[self.col_node[k]];
            let p = v3::add(m3v(&m3_of(gm), self.col_off[k]), m4_pos(gm));
            v3::add(m3v(a, p), tr)
        }).collect();
        let rr: Vec<f64> = self.col_r.iter().map(|x| x * scale).collect();
        let first = self.cur.is_none();
        let mut cur = self.cur.take().unwrap_or_else(|| vec![[0.0; 3]; self.n]);
        if first {
            self.prev = vec![[0.0; 3]; self.n];
        }
        let wa = v3::mm(a, &v3::eye());
        for lv in self.levels.clone() {
            for k in lv {
                let nd = self.node[k];
                let par = vrm.parent[nd];
                let gp = if par >= 0 { g[par as usize] } else { super::vrm::m4_eye() };
                let lp = m3_of(&gp);
                let head_m = v3::add(m3v(&lp, t[nd]), m4_pos(&gp));
                let lr = mm3(&lp, &self.rl[k]);
                let rest_m = m3v(&lr, self.axis[k]);
                let head = v3::add(m3v(&wa, head_m), tr);
                let rest_w = v3::scl(m3v(&wa, rest_m), 1.0 / (v3::norm(m3v(&wa, rest_m)) + 1e-12));
                let ln = self.length[k] * scale;
                if first {
                    cur[k] = v3::madd(head, rest_w, ln);
                    self.prev[k] = cur[k];
                }
                if v3::dist(cur[k], head) > 4.0 * ln + 1.0 {
                    // 瞬間移動したら元の形から
                    cur[k] = v3::madd(head, rest_w, ln);
                    self.prev[k] = cur[k];
                }
                let (c0, p0) = (cur[k], self.prev[k]);
                let mut nxt = v3::add(c0, v3::scl(v3::sub(c0, p0), 1.0 - self.drag[k]));
                nxt = v3::madd(nxt, rest_w, self.stiff[k] * dt);
                nxt = v3::madd(nxt, m3v(a, self.grav[k]), dt / scale.max(1e-9));
                let d = v3::sub(nxt, head);
                nxt = v3::madd(head, d, ln / (v3::norm(d) + 1e-12));
                if !cc.is_empty() {
                    let mut push = [0.0; 3];
                    let mut any = false;
                    for (ci, c) in cc.iter().enumerate() {
                        let q = v3::sub(nxt, *c);
                        let dist = v3::norm(q);
                        let lim = rr[ci] + self.hit[k] * scale;
                        if dist < lim {
                            any = true;
                            push = v3::madd(push, q, (lim - dist) / dist.max(1e-9));
                        }
                    }
                    if any {
                        nxt = v3::add(nxt, push);
                        let d = v3::sub(nxt, head);
                        nxt = v3::madd(head, d, ln / (v3::norm(d) + 1e-12));
                    }
                }
                self.prev[k] = c0;
                cur[k] = nxt;
                // 回転：初期の向き a → 新しい向き b（モデル座標）。ロドリゲスの式
                let b = v3::unit_or(m3v(&ainv, v3::sub(nxt, head)), [0.0, 1.0, 0.0]);
                let av = v3::scl(rest_m, 1.0 / (v3::norm(rest_m) + 1e-12));
                let v = v3::cross(av, b);
                let c = v3::dot(av, b);
                let km = [[0.0, -v[2], v[1]], [v[2], 0.0, -v[0]], [-v[1], v[0], 0.0]];
                let k2 = mm3(&km, &km);
                let f = 1.0 / (1.0 + c.max(-0.999));
                let mut qm = v3::eye();
                for i in 0..3 {
                    for j in 0..3 {
                        qm[i][j] += km[i][j] + k2[i][j] * f;
                    }
                }
                let w = mm3(&qm, &lr); // 骨の新しい向き（モデル座標、拡大縮小なし）
                for i in 0..3 {
                    for j in 0..3 {
                        g[nd][i][j] = w[i][j] * vrm.s[nd][j];
                    }
                    g[nd][i][3] = head_m[i];
                }
                if !self.complete {
                    let lpn = unscale_cols(&lp);
                    r[nd] = mat_to_quat(&mm3(&v3::transpose(&lpn), &w));
                }
            }
        }
        self.cur = Some(cur);
        (g, r)
    }
}
