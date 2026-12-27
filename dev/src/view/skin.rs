//! 骨で曲げる形（VRM の人物など）：もとの頂点（形）と、材質ごとの部品。骨の行列を受け取ると CPU で曲げて
//! 部品のメッシュに書き込み、陰影はトゥーン調（明るい面と影の面）で頂点の色に焼き込む。

use std::collections::HashMap;

use super::gfx::{smoothstep, SkinGeom, SkinPart};
use super::window::View;
use super::ViewResult;

impl View {
    /// もとの頂点：位置（3 個ずつ）・法線（3 個ずつ）・骨の番号（4 個ずつ）・重み（4 個ずつ）・まばたきのずれ（3 個ずつ）。
    /// 戻り値は形の番号
    pub fn skin_geom(&mut self, pos: &[f32], nrm: &[f32], joints: &[u32], weights: &[f32], morph: &[f32]) -> ViewResult<usize> {
        let nv = pos.len() / 3;
        if pos.len() != nv * 3 || nrm.len() != nv * 3 || joints.len() != nv * 4 || weights.len() != nv * 4 || morph.len() != nv * 3 {
            return Err("skin_geom: 配列の大きさが合いません".into());
        }
        self.skins.push(SkinGeom {
            pos: pos.to_vec(), nrm: nrm.to_vec(), joints: joints.to_vec(), weights: weights.to_vec(), morph: morph.to_vec(), alive: true,
        });
        Ok(self.skins.len() - 1)
    }

    /// 体の部品：形 geom の三角形 idx（頂点の番号、3 個ずつ）を mesh に描く。uv（2 個ずつ）は形の頂点ごと。
    /// color は材質の色（不透明度つき）、shade は影の面の明るさ。戻り値は部品の番号
    pub fn skin_part(&mut self, geom: usize, mesh: usize, idx: &[u32], uv: &[f32], color: [f32; 4], shade: [f32; 3]) -> ViewResult<usize> {
        self.check_mesh(mesh)?;
        if geom >= self.skins.len() || !self.skins[geom].alive {
            return Err("形がありません".into());
        }
        let nv = self.skins[geom].pos.len() / 3;
        if uv.len() != nv * 2 {
            return Err("skin_part: uv の大きさが合いません".into());
        }
        let mut map: HashMap<u32, u32> = HashMap::new();
        let mut src: Vec<u32> = Vec::new();
        let mut tri: Vec<u32> = Vec::with_capacity(idx.len());
        for &i in idx {
            if i as usize >= nv {
                return Err("skin_part: 頂点の番号が範囲の外です".into());
            }
            let k = *map.entry(i).or_insert_with(|| {
                src.push(i);
                (src.len() - 1) as u32
            });
            tri.push(k);
        }
        let mut verts = vec![0f32; src.len() * 12];
        for (k, &i) in src.iter().enumerate() {
            verts[k * 12 + 9] = color[3];
            verts[k * 12 + 10] = uv[i as usize * 2];
            verts[k * 12 + 11] = uv[i as usize * 2 + 1];
        }
        let m = &mut self.meshes[mesh];
        m.verts = verts;
        m.idx = tri;
        m.dirty_v = true;
        m.bound = None; // 包む球は頂点を入れたときだけ作り直す（A-22）
        m.dirty_i = true;
        self.parts.push(SkinPart { geom, mesh, src, color, shade, alive: true });
        Ok(self.parts.len() - 1)
    }

    /// 骨の行列 bones（骨ごとに 3x4 の 12 個を並べた物：p' = M[:, :3] p + M[:, 3]）で部品を曲げる。blink：まばたき（0〜1）、
    /// sun：光の向き（形の座標）。陰影はトゥーン調（明るい面と影の面）で頂点の色に焼き込む。
    pub fn skin_pose(&mut self, parts: &[usize], bones: &[f32], blink: f32, sun: [f32; 3]) {
        let b = bones;
        let nb = b.len() / 12;
        if nb == 0 {
            return;
        }
        let sl = (sun[0] * sun[0] + sun[1] * sun[1] + sun[2] * sun[2]).sqrt().max(1e-9);
        let sd = [sun[0] / sl, sun[1] / sl, sun[2] / sl];
        for &pi in parts {
            if pi >= self.parts.len() || !self.parts[pi].alive {
                continue;
            }
            let part = &self.parts[pi];
            let g = &self.skins[part.geom];
            if !g.alive || part.mesh >= self.meshes.len() || !self.meshes[part.mesh].alive {
                continue;
            }
            let mesh = &mut self.meshes[part.mesh];
            if mesh.verts.len() != part.src.len() * 12 {
                continue;
            }
            for (k, &i) in part.src.iter().enumerate() {
                let i = i as usize;
                let mut m = [0f32; 12];
                for t in 0..4 {
                    let w = g.weights[i * 4 + t];
                    if w == 0.0 {
                        continue;
                    }
                    let j = (g.joints[i * 4 + t] as usize).min(nb - 1);
                    let bj = &b[j * 12..j * 12 + 12];
                    for q in 0..12 {
                        m[q] += bj[q] * w;
                    }
                }
                let p = [g.pos[i * 3] + g.morph[i * 3] * blink, g.pos[i * 3 + 1] + g.morph[i * 3 + 1] * blink,
                         g.pos[i * 3 + 2] + g.morph[i * 3 + 2] * blink];
                let n = [g.nrm[i * 3], g.nrm[i * 3 + 1], g.nrm[i * 3 + 2]];
                let o = &mut mesh.verts[k * 12..k * 12 + 12];
                for r in 0..3 {
                    o[r] = m[r * 4] * p[0] + m[r * 4 + 1] * p[1] + m[r * 4 + 2] * p[2] + m[r * 4 + 3];
                    o[3 + r] = m[r * 4] * n[0] + m[r * 4 + 1] * n[1] + m[r * 4 + 2] * n[2];
                }
                let nl = (o[3] * o[3] + o[4] * o[4] + o[5] * o[5]).sqrt();
                let ndl = if nl > 1e-6 { (o[3] * sd[0] + o[4] * sd[1] + o[5] * sd[2]) / nl } else { 1.0 };
                let kk = smoothstep(-0.1, 0.2, ndl);
                // 長さ 3 の法線：陰影は付けてある（シェーダーは昼夜の明るさだけを掛ける。shader.wgsl の relight）
                if nl > 1e-6 {
                    for r in 0..3 {
                        o[3 + r] *= 3.0 / nl;
                    }
                }
                for c in 0..3 {
                    o[6 + c] = part.color[c] * (part.shade[c] + (1.0 - part.shade[c]) * kk);
                }
            }
            mesh.dirty_v = true;
            mesh.bound = None; // 曲げると形が動くので包む球も作り直す
        }
    }

    /// 部品を捨てる（メッシュは残す）
    pub fn skin_part_remove(&mut self, part: usize) {
        if part < self.parts.len() && self.parts[part].alive {
            self.parts[part].alive = false;
            self.parts[part].src = Vec::new();
        }
    }

    /// 形を捨てる
    pub fn skin_geom_remove(&mut self, geom: usize) {
        if geom < self.skins.len() {
            let g = &mut self.skins[geom];
            g.alive = false;
            g.pos = Vec::new();
            g.nrm = Vec::new();
            g.joints = Vec::new();
            g.weights = Vec::new();
            g.morph = Vec::new();
        }
    }
}
