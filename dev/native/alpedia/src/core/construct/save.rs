//! 構築物：保存の形（constructs.json の 1 つ・spawn.json の 1 つ）との行き来（担当：構築物）。
//! キーは元の JSON と同じ（id・name・voxel_size・voxels・links・extras・storage・cavity_air・vertices・rest・anchor・soft_ok）。

use std::collections::BTreeSet;

use super::build::{DevIn, Spawn, VoxelIn};
use super::*;
use crate::util::v3::{add, mv, sub, vm};
use crate::util::val::{as_f64, as_i3, as_i64, as_v3, i3_val, num, truthy};
use crate::util::{Val, ValExt};

fn rnd(x: f64) -> f64 {
    (x * 1e4).round_ties_even() / 1e4
}

fn v3r(p: V3) -> Val {
    Val::Array(p.iter().map(|x| num(rnd(*x))).collect())
}

/// 3×3 の行列を読む（行のリスト）
fn as_m3(v: &Val) -> Option<M3v> {
    let a = v.as_array()?;
    if a.len() < 3 {
        return None;
    }
    Some([as_v3(&a[0])?, as_v3(&a[1])?, as_v3(&a[2])?])
}
type M3v = [[f64; 3]; 3];

/// 保存する形の機器（devstate の表で保存する項目だけ。計算中だけの `_` で始まる項目は除く）
pub fn saved_dev(reg: &Registry, d: &Device) -> Val {
    let st = match reg.device_type(&d.def) {
        Some(t) => crate::core::devstate::to_saved(t, &d.state),
        None => d.state.iter().filter(|(k, _)| !k.starts_with('_')).map(|(k, v)| (k.clone(), v.clone())).collect(),
    };
    let mut o = Dict::new();
    o.insert("def".into(), Val::from(d.def.clone()));
    o.insert("dir".into(), Val::from(d.dir as i64));
    o.insert("name".into(), Val::from(d.name.clone()));
    o.insert("state".into(), Val::Object(st));
    Val::Object(o)
}

impl Construct {
    /// 保存の形（constructs.json の 1 つ）
    pub fn to_save(&self) -> Val {
        let mut o = Dict::new();
        o.insert("id".into(), Val::from(self.id.clone()));
        o.insert("name".into(), Val::from(self.name.clone()));
        o.insert("voxel_size".into(), num(self.size));
        let vox: Vec<Val> = self
            .cells
            .iter()
            .zip(&self.mats)
            .zip(&self.devs)
            .map(|((c, m), d)| {
                Val::Array(vec![Val::from(c[0]), Val::from(c[1]), Val::from(c[2]), Val::from(m.clone()), d.as_ref().map_or(Val::Null, |d| saved_dev(&self.reg, d))])
            })
            .collect();
        o.insert("voxels".into(), Val::Array(vox));
        o.insert("links".into(), Val::Array(self.links.iter().map(|k| Val::Array(vec![i3_val(k.0), i3_val(k.1)])).collect()));
        let ex: Vec<Val> = self
            .extras
            .iter()
            .map(|(k, v)| {
                let l = v.iter().map(|(a, b, r)| Val::Array(vec![Val::from(*a as i64), Val::from(*b as i64), num(*r)])).collect();
                Val::Array(vec![i3_val(k.0), i3_val(k.1), Val::Array(l)])
            })
            .collect();
        o.insert("extras".into(), Val::Array(ex));
        o.insert("storage".into(), Val::Object(self.storage.clone()));
        let mut ca: Vec<(&Cell, &f64)> = self.cavity_air.iter().collect();
        ca.sort_by_key(|x| *x.0);
        o.insert("cavity_air".into(), Val::Array(ca.into_iter().map(|(k, v)| Val::Array(vec![i3_val(*k), num(*v)])).collect()));
        // 現在の形（回転したアーム・伸びたアクチュエーター・変形）を保存
        let (r, t) = self.fit(None);
        o.insert("vertices".into(), Val::Array(self.pos.iter().map(|p| v3r(vm(sub(*p, t), &r))).collect()));
        o.insert("rest".into(), Val::Array(self.rest.iter().map(|b| Val::Array(b.iter().map(|q| v3r(*q)).collect())).collect()));
        if let Some(a) = &self.anchor_to {
            o.insert("anchor".into(), Val::from(a.clone()));
        }
        if self.soft_ok {
            o.insert("soft_ok".into(), Val::Bool(true));
        }
        Val::Object(o)
    }

    /// 置き場所の保存の形（spawn.json の 1 つ）：position・rotation・velocity・angular_velocity
    pub fn spawn_save(&self) -> Val {
        let (r, t) = self.fit(None);
        let mut o = Dict::new();
        o.insert("position".into(), crate::util::val::v3_val(t));
        o.insert("rotation".into(), Val::Array(r.iter().map(|x| crate::util::val::v3_val(*x)).collect()));
        o.insert("velocity".into(), crate::util::val::v3_val(self.velocity()));
        o.insert("angular_velocity".into(), crate::util::val::v3_val(self.angular_velocity()));
        Val::Object(o)
    }

    /// 保存の形から作る（spawn は置き場所。無い項目は原点・向きそのまま・止まっている）
    pub fn from_save(reg: Arc<Registry>, data: &Val, spawn: &Val) -> Result<Construct, String> {
        let mut vox = vec![];
        for v in data.list("voxels") {
            let a = v.as_array().ok_or("voxels の形が違います")?;
            if a.len() < 4 {
                return Err("voxels の項目が足りません".into());
            }
            let cell = [as_i64(&a[0]).ok_or("セルが数ではありません")?, as_i64(&a[1]).ok_or("セルが数ではありません")?, as_i64(&a[2]).ok_or("セルが数ではありません")?];
            let mat = a[3].as_str().unwrap_or("rock").to_string();
            let dev = a.get(4).and_then(DevIn::from_val);
            vox.push(VoxelIn { cell, mat, dev });
        }
        let links: Option<BTreeSet<LinkKey>> = data.get("links").and_then(|l| l.as_array()).map(|l| {
            l.iter()
                .filter_map(|x| {
                    let a = x.as_array()?;
                    Some(link_key(as_i3(a.first()?)?, as_i3(a.get(1)?)?))
                })
                .collect()
        });
        let rot = spawn.get("rotation").and_then(as_m3).unwrap_or_else(crate::util::v3::eye);
        let sp = Spawn {
            origin: spawn.v3("position").unwrap_or([0.0; 3]),
            rotation: rot,
            velocity: spawn.v3("velocity").unwrap_or([0.0; 3]),
            angular_velocity: spawn.v3("angular_velocity").unwrap_or([0.0; 3]),
        };
        let size = data.f("voxel_size", 1.0);
        let mut c = Construct::from_voxels(reg, &vox, &sp, size, links, true);
        if let Some(id) = data.get("id").and_then(|x| x.as_str()).filter(|s| !s.is_empty()) {
            c.id = id.to_string();
        }
        c.name = data.s("name", "構築物").to_string();
        for e in data.list("extras") {
            let Some(a) = e.as_array() else { continue };
            let (Some(ka), Some(kb)) = (a.first().and_then(as_i3), a.get(1).and_then(as_i3)) else { continue };
            let lst: Vec<(usize, usize, f64)> = a
                .get(2)
                .and_then(|x| x.as_array())
                .map(|l| {
                    l.iter()
                        .filter_map(|x| {
                            let t = x.as_array()?;
                            Some((as_i64(t.first()?)? as usize % 8, as_i64(t.get(1)?)? as usize % 8, as_f64(t.get(2)?)?))
                        })
                        .collect()
                })
                .unwrap_or_default();
            c.extras.insert(link_key(ka, kb), lst);
        }
        c.storage = data.get("storage").and_then(|x| x.as_object()).cloned().unwrap_or_default();
        for kv in data.list("cavity_air") {
            let Some(a) = kv.as_array() else { continue };
            if let (Some(k), Some(v)) = (a.first().and_then(as_i3), a.get(1).and_then(as_f64)) {
                c.cavity_air.insert(k, v);
            }
        }
        let n = c.n();
        let verts = data.list("vertices");
        if verts.len() == 8 * n {
            let vv: Vec<Option<V3>> = verts.iter().map(as_v3).collect();
            if vv.iter().all(|v| v.is_some()) {
                c.pos = vv.into_iter().map(|v| add(mv(&rot, v.unwrap()), sp.origin)).collect();
            }
        }
        let rest = data.list("rest");
        if rest.len() == n {
            let mut rr = Vec::with_capacity(n);
            for b in rest {
                let pts: Vec<V3> = b.as_array().map(|l| l.iter().filter_map(as_v3).collect()).unwrap_or_default();
                if pts.len() != 8 {
                    rr.clear();
                    break;
                }
                let mut blk = [[0.0; 3]; 8];
                blk.copy_from_slice(&pts);
                rr.push(blk);
            }
            if rr.len() == n {
                c.rest = rr;
            }
        }
        c.rebuild();
        if sp.angular_velocity.iter().any(|x| *x != 0.0) {
            c.spin(sp.angular_velocity);
        }
        if let Some(a) = data.get("anchor").filter(|x| truthy(x)) {
            // 動く物体（軌道上の街など）に固定。中身は MOD が決める
            c.anchor_to = Some(a.as_str().map(|s| s.to_string()).unwrap_or_else(|| a.to_string()));
        }
        if data.get("soft_ok").map_or(false, truthy) {
            c.soft_ok = true;
        }
        Ok(c)
    }
}
