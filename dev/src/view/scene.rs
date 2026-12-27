//! 場面：ノード（親子の行列）とメッシュ（頂点・三角形・見え方）。

use super::gfx::{mat_mul, Mesh, Node, IDENT};
use super::window::View;
use super::ViewResult;

/// 調べる用：生きているメッシュ 1 つ（debug_meshes）
#[derive(Clone, Debug, PartialEq)]
pub struct MeshInfo {
    pub id: usize,
    pub node: usize,
    pub overlay: bool,
    pub blend: bool,
    pub bin: i32,
    pub tris: usize,
    pub visible: bool,
}

impl View {
    pub(super) fn world(&self, n: usize, cache: &mut Vec<Option<([f32; 16], bool)>>) -> ([f32; 16], bool) {
        if let Some(v) = cache[n] {
            return v;
        }
        let nd = &self.nodes[n];
        let r = match nd.parent {
            Some(p) if p < self.nodes.len() && self.nodes[p].alive => {
                let (pm, pv) = self.world(p, cache);
                (mat_mul(&pm, &nd.local), pv && nd.visible)
            }
            _ => (nd.local, nd.visible),
        };
        cache[n] = Some(r);
        r
    }

    pub(super) fn check_node(&self, n: usize) -> ViewResult<()> {
        if n < self.nodes.len() && self.nodes[n].alive {
            Ok(())
        } else {
            Err("ノードがありません".into())
        }
    }

    pub(super) fn check_mesh(&self, m: usize) -> ViewResult<()> {
        if m < self.meshes.len() && self.meshes[m].alive {
            Ok(())
        } else {
            Err("メッシュがありません".into())
        }
    }

    // ---- ノード ----
    /// 根のノードは 0（いつもある）
    pub const ROOT: usize = 0;

    /// 新しいノード（親 parent。根は 0）。戻り値はノードの番号
    pub fn node_new(&mut self, parent: usize) -> ViewResult<usize> {
        self.check_node(parent)?;
        let n = Node { parent: Some(parent), local: IDENT, visible: true, alive: true, tint: [1.0; 4] };
        Ok(if let Some(k) = self.free_nodes.pop() {
            self.nodes[k] = n;
            k
        } else {
            self.nodes.push(n);
            self.nodes.len() - 1
        })
    }

    /// 行ベクトル形式の 4x4（16 個、行の順。Panda3D と同じく平行移動は 12〜14 番目）
    pub fn node_mat(&mut self, n: usize, m: &[f64; 16]) -> ViewResult<()> {
        self.check_node(n)?;
        self.nodes[n].local = m.map(|x| x as f32);
        Ok(())
    }

    /// 平行移動だけ変える
    pub fn node_pos(&mut self, n: usize, x: f64, y: f64, z: f64) -> ViewResult<()> {
        self.check_node(n)?;
        let l = &mut self.nodes[n].local;
        l[12] = x as f32;
        l[13] = y as f32;
        l[14] = z as f32;
        Ok(())
    }

    /// 見せるか（親が隠れていれば子も隠れる）
    pub fn node_show(&mut self, n: usize, on: bool) -> ViewResult<()> {
        self.check_node(n)?;
        self.nodes[n].visible = on;
        Ok(())
    }

    /// 色を掛ける（頂点の色・不透明度に）
    pub fn node_tint(&mut self, n: usize, r: f32, g: f32, b: f32, a: f32) -> ViewResult<()> {
        self.check_node(n)?;
        self.nodes[n].tint = [r, g, b, a];
        Ok(())
    }

    /// 親を替える（自分や自分の子孫は親にできない）
    pub fn node_parent(&mut self, n: usize, p: usize) -> ViewResult<()> {
        self.check_node(n)?;
        self.check_node(p)?;
        // 輪になると行列の計算が終わらないので断る
        let mut k = Some(p);
        while let Some(q) = k {
            if q == n {
                return Err("自分や自分の子孫は親にできません".into());
            }
            k = self.nodes[q].parent.filter(|&x| x < self.nodes.len() && self.nodes[x].alive);
        }
        self.nodes[n].parent = Some(p);
        Ok(())
    }

    /// ノードとその子・メッシュを消す（根 0 は消さない）
    pub fn node_remove(&mut self, n: usize) {
        if n == 0 || n >= self.nodes.len() || !self.nodes[n].alive {
            return;
        }
        let mut gone = vec![false; self.nodes.len()];
        gone[n] = true;
        loop {
            let mut changed = false;
            for k in 0..self.nodes.len() {
                if !gone[k] && self.nodes[k].alive {
                    if let Some(p) = self.nodes[k].parent {
                        if gone[p] {
                            gone[k] = true;
                            changed = true;
                        }
                    }
                }
            }
            if !changed {
                break;
            }
        }
        for k in 0..self.nodes.len() {
            if gone[k] {
                self.nodes[k].alive = false;
                self.free_nodes.push(k);
            }
        }
        for (m, mesh) in self.meshes.iter_mut().enumerate() {
            if mesh.alive && gone[mesh.node] {
                mesh.alive = false;
                mesh.vbuf = None;
                mesh.ibuf = None;
                mesh.verts = Vec::new();
                mesh.idx = Vec::new();
                self.free_meshes.push(m);
            }
        }
    }

    // ---- メッシュ ----
    /// ノード node に新しいメッシュ（空）。戻り値はメッシュの番号
    pub fn mesh_new(&mut self, node: usize) -> ViewResult<usize> {
        self.check_node(node)?;
        let m = Mesh {
            node, verts: vec![], idx: vec![], dirty_v: false, dirty_i: false, vbuf: None, ibuf: None, n_idx: 0, tex: [None, None],
            blend: false, depth_write: true, two_sided: true, depth_offset: 0, bin: 0, alive: true, overlay: false, cutoff: 0.0, add: false,
            extra: [0.0; 4], fade: 0.0, bound: None,
        };
        Ok(if let Some(k) = self.free_meshes.pop() {
            self.meshes[k] = m;
            k
        } else {
            self.meshes.push(m);
            self.meshes.len() - 1
        })
    }

    /// 頂点（12 個ずつ：位置 3・法線 3・色 3・不透明度 1・UV 2）と、三角形（頂点の番号 3 つずつ。None なら前と同じ）
    pub fn mesh_set(&mut self, m: usize, verts: &[f32], tris: Option<&[u32]>) -> ViewResult<()> {
        self.check_mesh(m)?;
        if verts.len() % 12 != 0 {
            return Err("頂点は 12 個ずつ".into());
        }
        let nv = verts.len() / 12;
        let mesh = &mut self.meshes[m];
        if let Some(t) = tris {
            if t.iter().any(|&i| i as usize >= nv) {
                return Err("三角形の頂点の番号が範囲外".into());
            }
            mesh.idx.clear();
            mesh.idx.extend_from_slice(t);
            mesh.dirty_i = true;
        } else if mesh.idx.iter().any(|&i| i as usize >= nv) {
            return Err("頂点の数が変わるときは三角形も渡す".into());
        }
        mesh.verts.clear();
        mesh.verts.extend_from_slice(verts);
        mesh.dirty_v = true;
        mesh.bound = None; // 包む球は頂点を入れたときだけ作り直す（A-22）
        Ok(())
    }

    /// 見え方：半透明・奥行きを書く・両面・手前に寄せる量（0〜8）・描く順（大きいほど後）。
    /// もとの既定値は blend=false, depth_write=true, two_sided=true, depth_offset=0, bin=0
    pub fn mesh_props(&mut self, m: usize, blend: bool, depth_write: bool, two_sided: bool, depth_offset: i32, bin: i32) -> ViewResult<()> {
        self.check_mesh(m)?;
        let x = &mut self.meshes[m];
        x.blend = blend;
        x.depth_write = depth_write;
        x.two_sided = two_sided;
        x.depth_offset = depth_offset.clamp(0, 8);
        x.bin = bin;
        Ok(())
    }

    /// 足し算で重ねるか（光る物。半透明として後で描く）
    pub fn mesh_add(&mut self, m: usize, on: bool) -> ViewResult<()> {
        self.check_mesh(m)?;
        self.meshes[m].add = on;
        Ok(())
    }

    /// テクスチャ：slot 0（本来のテクスチャ）・1（掛け合わせる 2 枚目）。None で外す
    pub fn mesh_tex(&mut self, m: usize, slot: usize, tex: Option<usize>) -> ViewResult<()> {
        self.check_mesh(m)?;
        if slot > 1 || tex.is_some_and(|t| t >= self.textures.len()) {
            return Err("mesh_tex: テクスチャ・場所がありません".into());
        }
        self.meshes[m].tex[slot] = tex;
        Ok(())
    }

    /// 立体映像（ホログラム）の描き方にする（on）・その時刻（走査線が流れる）。頂点の色は (縁の光り方, 高さ m, 明るさの倍率)、
    /// 不透明度は濃さ、ノードの色（tint）が光の色。ムービーの道具が使う
    pub fn mesh_holo(&mut self, m: usize, on: bool, time: f32) -> ViewResult<()> {
        self.check_mesh(m)?;
        self.meshes[m].extra = [if on { 1.0 } else { 0.0 }, time, 0.0, 0.0];
        Ok(())
    }

    /// 不透明さがこれより小さい所は描かない（VRM の MASK）
    pub fn mesh_cutoff(&mut self, m: usize, cutoff: f32) -> ViewResult<()> {
        self.check_mesh(m)?;
        self.meshes[m].cutoff = cutoff;
        Ok(())
    }

    /// 遠くを不透明に（ガラス）：目からこの距離（m）より遠い所は不透明（近づくと急に透ける）。0 で切る（A-14・A-16）
    pub fn mesh_fade(&mut self, m: usize, dist: f32) -> ViewResult<()> {
        self.check_mesh(m)?;
        self.meshes[m].fade = dist.max(0.0);
        Ok(())
    }

    /// 草木の揺れ：メッシュを風で揺らす強さ（m。頂点の法線の長さ − 1 が揺れる割合）
    pub fn mesh_wind(&mut self, m: usize, strength: f32) -> ViewResult<()> {
        self.check_mesh(m)?;
        self.meshes[m].extra[2] = strength;
        Ok(())
    }

    /// 地形の描き方（A-35）：頂点の不透明さの所が高さ（m）。急な所に地層の縞を描き、テクスチャを高さに沿って貼る
    pub fn mesh_terrain(&mut self, m: usize, on: bool) -> ViewResult<()> {
        self.check_mesh(m)?;
        self.meshes[m].extra[0] = if on { -1.0 } else { 0.0 };
        Ok(())
    }

    /// 水面の描き方（X-72）：頂点の不透明さの所が水の深さ（m）。below：目が水の中（下から見る）
    pub fn mesh_water(&mut self, m: usize, below: bool) -> ViewResult<()> {
        self.check_mesh(m)?;
        self.meshes[m].extra[0] = if below { -3.0 } else { -2.0 };
        Ok(())
    }

    /// 2 枚目のテクスチャを、掛け合わせずに夜だけ光る窓明かりにする（X-99。座標は 1/8 にして引く）
    pub fn mesh_night(&mut self, m: usize) -> ViewResult<()> {
        self.check_mesh(m)?;
        self.meshes[m].extra[0] = 0.25;
        Ok(())
    }

    /// 絵を流す速さ（1 秒に絵の何枚分、下へ。滝の水）
    pub fn mesh_flow(&mut self, m: usize, speed: f32) -> ViewResult<()> {
        self.check_mesh(m)?;
        self.meshes[m].extra[3] = speed;
        Ok(())
    }

    /// 画面の上（2D、奥行きなし・最後に描く）に置くか。座標は縦の高さが 1、真ん中が原点、x 右・y 上
    pub fn mesh_overlay(&mut self, m: usize, on: bool) -> ViewResult<()> {
        self.check_mesh(m)?;
        self.meshes[m].overlay = on;
        Ok(())
    }

    /// メッシュを消す
    pub fn mesh_remove(&mut self, m: usize) {
        if m < self.meshes.len() && self.meshes[m].alive {
            let x = &mut self.meshes[m];
            x.alive = false;
            x.vbuf = None;
            x.ibuf = None;
            x.verts = Vec::new();
            x.idx = Vec::new();
            self.free_meshes.push(m);
        }
    }

    /// 調べる用：生きているメッシュの一覧
    pub fn debug_meshes(&self) -> Vec<MeshInfo> {
        let mut cache: Vec<Option<([f32; 16], bool)>> = vec![None; self.nodes.len()];
        self.meshes.iter().enumerate().filter(|(_, m)| m.alive).map(|(k, m)| {
            let vis = m.node < self.nodes.len() && self.nodes[m.node].alive && self.world(m.node, &mut cache).1;
            MeshInfo { id: k, node: m.node, overlay: m.overlay, blend: m.blend, bin: m.bin, tris: m.idx.len() / 3, visible: vis }
        }).collect()
    }
}
