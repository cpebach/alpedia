//! VRM（.vrm = glTF バイナリ + VRM の拡張）を読む（前の code/vrm.py）。
//!
//! 読むもの：骨（ノードの親子と初期姿勢）、人型の骨の対応（hips・leftUpperArm など）、
//! メッシュ（位置・法線・UV・骨の番号と重み・三角形）、素材（色・テクスチャ・透明）、画像（PNG/JPEG のバイト列）、
//! まばたきの形（ブレンドシェイプ）、作者・利用条件（meta）。
//! VRM 0.x（extensions.VRM）と VRM 1.0（extensions.VRMC_vrm）の両方に対応する。JSON の部分は serde_json で読む。

use std::collections::HashMap;

use crate::util::v3::{self, V3};
use crate::util::{Val, ValExt};

/// 四元数（glTF と同じ x, y, z, w の順）
pub type Q = [f64; 4];
/// 4x4 の行列（列ベクトルにかける形。平行移動は [i][3]）
pub type M4 = [[f64; 4]; 4];

pub const QI: Q = [0.0, 0.0, 0.0, 1.0];

// ---------------------------------------------------------------- 四元数
pub fn qmul(a: Q, b: Q) -> Q {
    let [ax, ay, az, aw] = a;
    let [bx, by, bz, bw] = b;
    [
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
        aw * bw - ax * bx - ay * by - az * bz,
    ]
}

pub fn qinv(q: Q) -> Q {
    [-q[0], -q[1], -q[2], q[3]]
}

/// 軸 axis のまわりに ang（rad）回す
pub fn qaxis(axis: V3, ang: f64) -> Q {
    let n = v3::norm(axis);
    if n < 1e-12 || ang.abs() < 1e-12 {
        return QI;
    }
    let s = (ang / 2.0).sin() / n;
    [axis[0] * s, axis[1] * s, axis[2] * s, (ang / 2.0).cos()]
}

/// 四元数 q で v を回す
pub fn qrot(q: Q, v: V3) -> V3 {
    let u = [q[0], q[1], q[2]];
    let t = v3::scl(v3::cross(u, v), 2.0);
    v3::add(v3::add(v, v3::scl(t, q[3])), v3::cross(u, t))
}

/// 回転行列（列ベクトルにかける形）
pub fn qmat(q: Q) -> [[f64; 3]; 3] {
    let [x, y, z, w] = q;
    [
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - z * w), 2.0 * (x * z + y * w)],
        [2.0 * (x * y + z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - x * w)],
        [2.0 * (x * z - y * w), 2.0 * (y * z + x * w), 1.0 - 2.0 * (x * x + y * y)],
    ]
}

/// 回転行列 → 四元数
pub fn mat_to_quat(m: &[[f64; 3]; 3]) -> Q {
    let (m00, m11, m22) = (m[0][0], m[1][1], m[2][2]);
    let mut q = [
        (0f64).max(1.0 + m00 - m11 - m22).sqrt() / 2.0,
        (0f64).max(1.0 - m00 + m11 - m22).sqrt() / 2.0,
        (0f64).max(1.0 - m00 - m11 + m22).sqrt() / 2.0,
        (0f64).max(1.0 + m00 + m11 + m22).sqrt() / 2.0,
    ];
    q[0] = q[0].copysign(m[2][1] - m[1][2]);
    q[1] = q[1].copysign(m[0][2] - m[2][0]);
    q[2] = q[2].copysign(m[1][0] - m[0][1]);
    let n = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    [q[0] / n, q[1] / n, q[2] / n, q[3] / n]
}

pub fn qdot(a: Q, b: Q) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3]
}

pub fn qnorm(q: Q) -> Q {
    let n = qdot(q, q).sqrt().max(1e-300);
    [q[0] / n, q[1] / n, q[2] / n, q[3] / n]
}

// ---------------------------------------------------------------- 行列
pub fn m4_eye() -> M4 {
    let mut m = [[0.0; 4]; 4];
    for (i, r) in m.iter_mut().enumerate() {
        r[i] = 1.0;
    }
    m
}

pub fn m4_mul(a: &M4, b: &M4) -> M4 {
    let mut o = [[0.0; 4]; 4];
    for i in 0..4 {
        for j in 0..4 {
            o[i][j] = a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j] + a[i][3] * b[3][j];
        }
    }
    o
}

/// 左上の 3x3
pub fn m3_of(m: &M4) -> [[f64; 3]; 3] {
    [[m[0][0], m[0][1], m[0][2]], [m[1][0], m[1][1], m[1][2]], [m[2][0], m[2][1], m[2][2]]]
}

pub fn m4_pos(m: &M4) -> V3 {
    [m[0][3], m[1][3], m[2][3]]
}

/// 3x3 の行列 × ベクトル（列ベクトル）
pub fn m3v(m: &[[f64; 3]; 3], v: V3) -> V3 {
    [
        m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2],
        m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2],
        m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2],
    ]
}

/// 列ごとに長さ 1 に（拡大縮小を除く）
pub fn unscale_cols(m: &[[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let mut o = *m;
    for c in 0..3 {
        let l = (m[0][c] * m[0][c] + m[1][c] * m[1][c] + m[2][c] * m[2][c]).sqrt().max(1e-300);
        for row in o.iter_mut() {
            row[c] /= l;
        }
    }
    o
}

/// VRM を読めなかった
pub type VrmError = String;

/// 素材
#[derive(Clone, Debug)]
pub struct Material {
    pub name: String,
    /// 画像の番号（images）
    pub texture: Option<usize>,
    /// UV のずらし (offset, scale)
    pub uv: ([f64; 2], [f64; 2]),
    pub color: [f64; 4],
    /// "OPAQUE" / "MASK" / "BLEND"
    pub alpha: String,
    pub cutoff: f64,
    pub double: bool,
    pub shade: [f64; 3],
}

impl Default for Material {
    fn default() -> Self {
        Material { name: String::new(), texture: None, uv: ([0.0, 0.0], [1.0, 1.0]), color: [1.0; 4], alpha: "OPAQUE".into(),
                   cutoff: 0.5, double: false, shade: [0.7, 0.7, 0.75] }
    }
}

/// 1 つのメッシュ（頂点は共有、三角形は素材ごと）
#[derive(Clone, Debug, Default)]
pub struct Mesh {
    pub pos: Vec<[f32; 3]>,
    pub nrm: Vec<[f32; 3]>,
    pub uv: Vec<[f32; 2]>,
    pub joints: Vec<[u32; 4]>,
    pub weights: Vec<[f32; 4]>,
    /// まばたきで閉じたときのずれ
    pub morph: Vec<[f32; 3]>,
    /// [(三角形の頂点番号, 素材番号（-1 は無し）)]
    pub parts: Vec<(Vec<u32>, i64)>,
    rigid_node: Option<usize>,
    targets: Vec<Option<Vec<[f32; 3]>>>,
}

/// 読み込んだ VRM
pub struct Vrm {
    pub path: String,
    pub js: Val,
    pub bin: Vec<u8>,
    /// 0（VRM 0.x）か 1（VRM 1.0）
    pub version: i32,
    /// extensions.VRM か extensions.VRMC_vrm
    pub ext: Val,
    pub meta: Val,
    pub names: Vec<String>,
    pub parent: Vec<i64>,
    pub t: Vec<V3>,
    pub r: Vec<Q>,
    pub s: Vec<V3>,
    /// 親から順に計算するための段（深さごとのノード）
    pub levels: Vec<Vec<usize>>,
    pub rest_global: Vec<M4>,
    /// 初期姿勢の向き（モデル座標）
    pub rest_rot: Vec<Q>,
    /// 人型の骨の名前 → ノード
    pub human: HashMap<String, usize>,
    pub materials: Vec<Material>,
    /// 骨の表（スキンごとに別の行）→ ノード
    pub joint_node: Vec<usize>,
    pub ibm: Vec<M4>,
    skin_base: Vec<usize>,
    pub meshes: Vec<Mesh>,
    mesh_of: HashMap<usize, Vec<usize>>,
    pub has_blink: bool,
}

const NEED: [&str; 11] = ["hips", "spine", "head", "leftUpperLeg", "rightUpperLeg", "leftLowerLeg", "rightLowerLeg", "leftUpperArm",
                          "rightUpperArm", "leftLowerArm", "rightLowerArm"];

fn ncomp(t: &str) -> Option<usize> {
    Some(match t {
        "SCALAR" => 1,
        "VEC2" => 2,
        "VEC3" => 3,
        "VEC4" => 4,
        "MAT4" => 16,
        _ => return None,
    })
}

fn csize(ct: i64) -> Option<usize> {
    Some(match ct {
        5120 | 5121 => 1,
        5122 | 5123 => 2,
        5125 | 5126 => 4,
        _ => return None,
    })
}

fn read_comp(b: &[u8], ct: i64) -> f64 {
    match ct {
        5120 => b[0] as i8 as f64,
        5121 => b[0] as f64,
        5122 => i16::from_le_bytes([b[0], b[1]]) as f64,
        5123 => u16::from_le_bytes([b[0], b[1]]) as f64,
        5125 => u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f64,
        _ => f32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f64,
    }
}

fn norm_div(ct: i64) -> Option<f64> {
    match ct {
        5120 => Some(127.0),
        5121 => Some(255.0),
        5122 => Some(32767.0),
        5123 => Some(65535.0),
        _ => None,
    }
}

fn vf(v: &Val, i: usize, d: f64) -> f64 {
    v.get(i).and_then(crate::util::val::as_f64).unwrap_or(d)
}

/// 属性の辞書を、キーの順にそろえた文字（同じ頂点を使う三角形をまとめる鍵）
fn sorted_key(v: &Val) -> String {
    match v.as_object() {
        Some(o) => {
            let mut ks: Vec<_> = o.iter().map(|(k, x)| format!("{k}={x}")).collect();
            ks.sort();
            ks.join(",")
        }
        None => String::new(),
    }
}

impl Vrm {
    /// ファイルを読む
    pub fn load(path: &str) -> Result<Vrm, VrmError> {
        let data = std::fs::read(path).map_err(|e| format!("{path} を読めません: {e}"))?;
        Vrm::from_bytes(path, &data)
    }

    pub fn from_bytes(path: &str, data: &[u8]) -> Result<Vrm, VrmError> {
        if data.len() < 20 || &data[..4] != b"glTF" {
            return Err("VRM（glTF バイナリ）ではありません".into());
        }
        let u32at = |o: usize| u32::from_le_bytes([data[o], data[o + 1], data[o + 2], data[o + 3]]) as usize;
        let ver = u32at(4);
        let length = u32at(8);
        if ver != 2 {
            return Err(format!("glTF のバージョン {ver} には対応していません"));
        }
        let mut off = 12;
        let (mut js, mut bin) = (None, Vec::new());
        let end = length.min(data.len());
        while off + 8 <= end {
            let clen = u32at(off);
            let ctype = u32at(off + 4);
            let a = off + 8;
            let b = (a + clen).min(data.len());
            let chunk = &data[a..b];
            if ctype == 0x4E4F534A {
                js = Some(serde_json::from_slice::<Val>(chunk).map_err(|e| format!("glTF の JSON を読めません: {e}"))?);
            } else if ctype == 0x004E4942 {
                bin = chunk.to_vec();
            }
            off += 8 + clen;
        }
        let js = js.ok_or("glTF の JSON がありません")?;
        let exts = js.get("extensions").cloned().unwrap_or(Val::Null);
        let (version, ext) = if let Some(e) = exts.get("VRMC_vrm") {
            (1, e.clone())
        } else if let Some(e) = exts.get("VRM") {
            (0, e.clone())
        } else {
            return Err("VRM の情報（extensions.VRM / VRMC_vrm）がありません。普通の glTF は読めません".into());
        };
        let meta = ext.get("meta").cloned().filter(|m| m.is_object()).unwrap_or(Val::Object(Default::default()));
        let mut v = Vrm {
            path: path.to_string(), js, bin, version, ext, meta, names: vec![], parent: vec![], t: vec![], r: vec![], s: vec![],
            levels: vec![], rest_global: vec![], rest_rot: vec![], human: HashMap::new(), materials: vec![], joint_node: vec![],
            ibm: vec![], skin_base: vec![], meshes: vec![], mesh_of: HashMap::new(), has_blink: false,
        };
        v.nodes()?;
        v.humanoid()?;
        v.read_materials();
        v.skins()?;
        v.read_meshes()?;
        v.blink();
        Ok(v)
    }

    // ---------------------------------------------------------------- 中身の取り出し
    /// アクセサー i の中身（n 行 × nc 列を平らに。normalized なら 0〜1 に）
    pub fn accessor(&self, i: usize) -> Result<(usize, usize, Vec<f64>), VrmError> {
        let a = self.js["accessors"].get(i).ok_or_else(|| format!("アクセサー {i} がありません"))?;
        let ct = a.i("componentType", 5126);
        let n = a.i("count", 0).max(0) as usize;
        let nc = ncomp(a.s("type", "")).ok_or("アクセサーの type が分かりません")?;
        let mut out = match a.get("bufferView").and_then(|x| x.as_u64()) {
            Some(bv) => self.view(bv as usize, a.i("byteOffset", 0) as usize, ct, n, nc)?,
            None => vec![0.0; n * nc],
        };
        if let Some(sp) = a.get("sparse").filter(|s| s.is_object()) {
            let cnt = sp.i("count", 0) as usize;
            let ix = &sp["indices"];
            let vl = &sp["values"];
            let idx = self.view(ix.i("bufferView", 0) as usize, ix.i("byteOffset", 0) as usize, ix.i("componentType", 5125), cnt, 1)?;
            let val = self.view(vl.i("bufferView", 0) as usize, vl.i("byteOffset", 0) as usize, ct, cnt, nc)?;
            for (k, &ii) in idx.iter().enumerate() {
                let ii = ii as usize;
                if ii < n {
                    out[ii * nc..ii * nc + nc].copy_from_slice(&val[k * nc..k * nc + nc]);
                }
            }
        }
        if a.b("normalized", false) {
            if let Some(d) = norm_div(ct) {
                for x in out.iter_mut() {
                    *x /= d;
                }
            }
        }
        Ok((n, nc, out))
    }

    fn view(&self, vi: usize, boff: usize, ct: i64, n: usize, nc: usize) -> Result<Vec<f64>, VrmError> {
        let bv = self.js["bufferViews"].get(vi).ok_or_else(|| format!("bufferView {vi} がありません"))?;
        if bv.i("buffer", 0) != 0 {
            return Err("外部ファイルのバッファには対応していません".into());
        }
        let cs = csize(ct).ok_or("componentType が分かりません")?;
        let start = bv.i("byteOffset", 0) as usize + boff;
        let stride = match bv.i("byteStride", 0) {
            0 => cs * nc,
            s => s as usize,
        };
        if n == 0 {
            return Ok(vec![]);
        }
        let need = stride * (n - 1) + cs * nc;
        if start + need > self.bin.len() {
            return Err("バッファの範囲の外を読もうとしました".into());
        }
        let mut out = Vec::with_capacity(n * nc);
        for r in 0..n {
            let o = start + r * stride;
            for c in 0..nc {
                out.push(read_comp(&self.bin[o + c * cs..], ct));
            }
        }
        Ok(out)
    }

    /// 画像 i の中身（ファイルのまま）と MIME
    pub fn image_bytes(&self, i: usize) -> Result<(Vec<u8>, String), VrmError> {
        let im = self.js["images"].get(i).ok_or_else(|| format!("画像 {i} がありません"))?;
        let bvi = im.get("bufferView").and_then(|x| x.as_u64()).ok_or("外部ファイルの画像には対応していません")?;
        let bv = &self.js["bufferViews"][bvi as usize];
        let s = bv.i("byteOffset", 0) as usize;
        let l = bv.i("byteLength", 0) as usize;
        if s + l > self.bin.len() {
            return Err("画像の範囲がバッファの外です".into());
        }
        Ok((self.bin[s..s + l].to_vec(), im.s("mimeType", "image/png").to_string()))
    }

    fn nodes(&mut self) -> Result<(), VrmError> {
        let nodes: Vec<Val> = self.js.list("nodes").to_vec();
        let n = nodes.len();
        self.names = nodes.iter().enumerate().map(|(i, nd)| nd.s("name", &format!("node{i}")).to_string()).collect();
        self.parent = vec![-1; n];
        self.t = vec![[0.0; 3]; n];
        self.r = vec![QI; n];
        self.s = vec![[1.0; 3]; n];
        for (i, nd) in nodes.iter().enumerate() {
            for c in nd.list("children") {
                if let Some(c) = c.as_u64() {
                    if (c as usize) < n {
                        self.parent[c as usize] = i as i64;
                    }
                }
            }
            if let Some(m) = nd.get("matrix").and_then(|m| m.as_array()).filter(|m| m.len() == 16) {
                // glTF は列の順。m[r][c] = matrix[c*4 + r]
                let g = |r: usize, c: usize| m[c * 4 + r].as_f64().unwrap_or(0.0);
                self.t[i] = [g(0, 3), g(1, 3), g(2, 3)];
                let mut sc = [0.0; 3];
                for (c, x) in sc.iter_mut().enumerate() {
                    *x = (g(0, c).powi(2) + g(1, c).powi(2) + g(2, c).powi(2)).sqrt();
                }
                self.s[i] = sc;
                let mut r3 = [[0.0; 3]; 3];
                for (r, row) in r3.iter_mut().enumerate() {
                    for (c, x) in row.iter_mut().enumerate() {
                        *x = g(r, c) / sc[c].max(1e-300);
                    }
                }
                self.r[i] = mat_to_quat(&r3);
            } else {
                let t = nd.get("translation").cloned().unwrap_or(Val::Null);
                let r = nd.get("rotation").cloned().unwrap_or(Val::Null);
                let s = nd.get("scale").cloned().unwrap_or(Val::Null);
                self.t[i] = [vf(&t, 0, 0.0), vf(&t, 1, 0.0), vf(&t, 2, 0.0)];
                self.r[i] = [vf(&r, 0, 0.0), vf(&r, 1, 0.0), vf(&r, 2, 0.0), vf(&r, 3, 1.0)];
                self.s[i] = [vf(&s, 0, 1.0), vf(&s, 1, 1.0), vf(&s, 2, 1.0)];
            }
        }
        let mut depth = vec![0usize; n];
        for i in 0..n {
            let (mut d, mut p) = (0, self.parent[i]);
            while p >= 0 {
                d += 1;
                p = self.parent[p as usize];
                if d > n {
                    return Err("ノードの親子が循環しています".into());
                }
            }
            depth[i] = d;
        }
        let maxd = depth.iter().copied().max().map(|d| d + 1).unwrap_or(0);
        self.levels = (0..maxd).map(|d| (0..n).filter(|&i| depth[i] == d).collect()).collect();
        self.rest_global = self.globals(&self.t, &self.r, &self.s);
        self.rest_rot = self.rest_global.iter().map(|g| mat_to_quat(&unscale_cols(&m3_of(g)))).collect();
        Ok(())
    }

    /// 各ノードのモデル座標の行列
    pub fn globals(&self, t: &[V3], r: &[Q], s: &[V3]) -> Vec<M4> {
        let n = t.len();
        let mut l = vec![m4_eye(); n];
        for i in 0..n {
            let m = qmat(r[i]);
            for a in 0..3 {
                for b in 0..3 {
                    l[i][a][b] = m[a][b] * s[i][b];
                }
                l[i][a][3] = t[i][a];
            }
        }
        let mut g = l.clone();
        for lv in self.levels.iter().skip(1) {
            for &i in lv {
                let p = self.parent[i];
                if p >= 0 {
                    g[i] = m4_mul(&g[p as usize], &l[i]);
                }
            }
        }
        g
    }

    fn humanoid(&mut self) -> Result<(), VrmError> {
        let hb = self.ext.get("humanoid").and_then(|h| h.get("humanBones")).cloned().unwrap_or(Val::Null);
        match &hb {
            Val::Array(a) => {
                for h in a {
                    if let (Some(b), Some(nd)) = (h.get("bone").and_then(|x| x.as_str()), h.get("node").and_then(|x| x.as_i64())) {
                        if nd >= 0 {
                            self.human.insert(b.to_string(), nd as usize);
                        }
                    }
                }
            }
            Val::Object(o) => {
                for (k, v) in o {
                    if let Some(nd) = v.get("node").and_then(|x| x.as_i64()) {
                        if nd >= 0 {
                            self.human.insert(k.clone(), nd as usize);
                        }
                    }
                }
            }
            _ => {}
        }
        self.human.retain(|_, n| *n < self.parent.len());
        let miss: Vec<&str> = NEED.iter().copied().filter(|b| !self.human.contains_key(*b)).collect();
        if !miss.is_empty() {
            return Err(format!("人型の骨が足りません: {}", miss.join(", ")));
        }
        Ok(())
    }

    fn read_materials(&mut self) {
        let mut props: HashMap<String, Val> = HashMap::new();
        if self.version == 0 {
            for mp in self.ext.list("materialProperties") {
                props.insert(mp.s("name", "").to_string(), mp.clone());
            }
        }
        self.materials.clear();
        for m in self.js.list("materials") {
            let pbr = m.get("pbrMetallicRoughness").cloned().unwrap_or(Val::Null);
            let mut mt = Material { name: m.s("name", "").to_string(), ..Default::default() };
            if let Some(bct) = pbr.get("baseColorTexture").filter(|b| b.is_object()) {
                let ti = bct.i("index", 0) as usize;
                mt.texture = self.js["textures"].get(ti).and_then(|t| t.get("source")).and_then(|s| s.as_u64()).map(|s| s as usize);
                if let Some(tt) = bct.get("extensions").and_then(|e| e.get("KHR_texture_transform")) {
                    let o = tt.get("offset").cloned().unwrap_or(Val::Null);
                    let s = tt.get("scale").cloned().unwrap_or(Val::Null);
                    mt.uv = ([vf(&o, 0, 0.0), vf(&o, 1, 0.0)], [vf(&s, 0, 1.0), vf(&s, 1, 1.0)]);
                }
            }
            mt.alpha = m.s("alphaMode", "OPAQUE").to_string();
            mt.cutoff = m.f("alphaCutoff", 0.5);
            let mut shade = None;
            if let Some(mp) = props.get(m.s("name", "")) {
                let fp = mp.get("floatProperties").cloned().unwrap_or(Val::Null);
                let vp = mp.get("vectorProperties").cloned().unwrap_or(Val::Null);
                let bm = fp.f("_BlendMode", 0.0) as i64;
                mt.alpha = match bm {
                    0 => "OPAQUE".into(),
                    1 => "MASK".into(),
                    2 | 3 => "BLEND".into(),
                    _ => mt.alpha,
                };
                mt.cutoff = fp.f("_Cutoff", mt.cutoff);
                if let Some(sc) = vp.get("_ShadeColor") {
                    shade = Some([vf(sc, 0, 0.72), vf(sc, 1, 0.72), vf(sc, 2, 0.78)]);
                }
            }
            if let Some(mx) = m.get("extensions").and_then(|e| e.get("VRMC_materials_mtoon")) {
                if let Some(sc) = mx.get("shadeColorFactor") {
                    shade = Some([vf(sc, 0, 0.72), vf(sc, 1, 0.72), vf(sc, 2, 0.78)]);
                }
            }
            let bc = pbr.get("baseColorFactor").cloned().unwrap_or(Val::Null);
            mt.color = [vf(&bc, 0, 1.0), vf(&bc, 1, 1.0), vf(&bc, 2, 1.0), vf(&bc, 3, 1.0)];
            mt.double = m.b("doubleSided", false);
            mt.shade = shade.unwrap_or([0.72, 0.72, 0.78]);
            self.materials.push(mt);
        }
    }

    fn skins(&mut self) -> Result<(), VrmError> {
        let skins: Vec<Val> = self.js.list("skins").to_vec();
        for sk in &skins {
            self.skin_base.push(self.joint_node.len());
            let j: Vec<usize> = sk.list("joints").iter().filter_map(|x| x.as_u64().map(|x| x as usize)).collect();
            let ibm: Vec<M4> = match sk.get("inverseBindMatrices").and_then(|x| x.as_u64()) {
                Some(a) => {
                    let (n, _, d) = self.accessor(a as usize)?;
                    (0..n).map(|k| {
                        let mut m = [[0.0; 4]; 4];
                        for (r, row) in m.iter_mut().enumerate() {
                            for (c, x) in row.iter_mut().enumerate() {
                                *x = d[k * 16 + c * 4 + r];
                            }
                        }
                        m
                    }).collect()
                }
                None => vec![m4_eye(); j.len()],
            };
            for (k, &nd) in j.iter().enumerate() {
                self.joint_node.push(nd);
                self.ibm.push(ibm.get(k).copied().unwrap_or_else(m4_eye));
            }
        }
        Ok(())
    }

    fn read_meshes(&mut self) -> Result<(), VrmError> {
        let nodes: Vec<Val> = self.js.list("nodes").to_vec();
        for (ni, nd) in nodes.iter().enumerate() {
            let Some(mi) = nd.get("mesh").and_then(|x| x.as_u64()) else { continue };
            let mi = mi as usize;
            let gm = self.js["meshes"].get(mi).cloned().unwrap_or(Val::Null);
            let (base, rigid) = match nd.get("skin").and_then(|x| x.as_u64()) {
                Some(sk) => (self.skin_base.get(sk as usize).copied(), None),
                None => (None, Some(ni)),
            };
            let mut shared: HashMap<String, usize> = HashMap::new();
            for pr in gm.list("primitives") {
                if pr.i("mode", 4) != 4 {
                    continue; // 三角形以外（線・点）は描かない
                }
                let at = pr.get("attributes").cloned().unwrap_or(Val::Null);
                let key = format!("{}|{}", sorted_key(&at), pr.list("targets").iter().map(sorted_key).collect::<Vec<_>>().join(";"));
                let mat = pr.i("material", -1);
                let acc = |v: &Val, k: &str| v.get(k).and_then(|x| x.as_u64()).map(|x| x as usize);
                if let Some(&k) = shared.get(&key) {
                    let nv = self.meshes[k].pos.len();
                    let idx = match acc(pr, "indices") {
                        Some(a) => self.accessor(a)?.2.iter().map(|x| *x as u32).collect(),
                        None => (0..nv as u32).collect(),
                    };
                    self.meshes[k].parts.push((idx, mat));
                    continue;
                }
                let pa = acc(&at, "POSITION").ok_or("POSITION がありません")?;
                let (nv, _, p) = self.accessor(pa)?;
                let mut m = Mesh { pos: p.chunks(3).map(|c| [c[0] as f32, c[1] as f32, c[2] as f32]).collect(), ..Default::default() };
                m.nrm = match acc(&at, "NORMAL") {
                    Some(a) => self.accessor(a)?.2.chunks(3).map(|c| [c[0] as f32, c[1] as f32, c[2] as f32]).collect(),
                    None => vec![[0.0; 3]; nv],
                };
                m.uv = match acc(&at, "TEXCOORD_0") {
                    Some(a) => self.accessor(a)?.2.chunks(2).map(|c| [c[0] as f32, c[1] as f32]).collect(),
                    None => vec![[0.0; 2]; nv],
                };
                match (rigid, base, acc(&at, "JOINTS_0")) {
                    (None, Some(b), Some(ja)) => {
                        m.joints = self.accessor(ja)?.2.chunks(4).map(|c| [0, 1, 2, 3].map(|k| c[k] as u32 + b as u32)).collect();
                        let w = match acc(&at, "WEIGHTS_0") {
                            Some(wa) => self.accessor(wa)?.2,
                            None => vec![0.0; nv * 4],
                        };
                        m.weights = w.chunks(4).map(|c| {
                            let s: f64 = c.iter().sum();
                            if s > 0.0 {
                                [0, 1, 2, 3].map(|k| (c[k] / s.max(1e-9)) as f32)
                            } else {
                                [1.0, 0.0, 0.0, 0.0]
                            }
                        }).collect();
                    }
                    _ => {
                        m.rigid_node = Some(ni);
                        m.weights = vec![[1.0, 0.0, 0.0, 0.0]; nv];
                    }
                }
                let idx = match acc(pr, "indices") {
                    Some(a) => self.accessor(a)?.2.iter().map(|x| *x as u32).collect(),
                    None => (0..nv as u32).collect(),
                };
                m.parts = vec![(idx, mat)];
                let mut targets = vec![];
                for t in pr.list("targets") {
                    targets.push(match acc(t, "POSITION") {
                        Some(a) => Some(self.accessor(a)?.2.chunks(3).map(|c| [c[0] as f32, c[1] as f32, c[2] as f32]).collect()),
                        None => None,
                    });
                }
                m.targets = targets;
                m.morph = vec![[0.0; 3]; nv];
                self.mesh_of.entry(mi).or_default().push(self.meshes.len());
                shared.insert(key, self.meshes.len());
                self.meshes.push(m);
            }
        }
        // スキンの無いメッシュは、置かれたノードを骨として足す（逆バインド行列は単位行列）
        for k in 0..self.meshes.len() {
            if let Some(rn) = self.meshes[k].rigid_node {
                let j = self.joint_node.len() as u32;
                self.joint_node.push(rn);
                self.ibm.push(m4_eye());
                let nv = self.meshes[k].pos.len();
                self.meshes[k].joints = vec![[j; 4]; nv];
            }
        }
        if self.meshes.is_empty() {
            return Err("メッシュがありません".into());
        }
        Ok(())
    }

    /// まばたきの形（両目）。メッシュの頂点に「閉じたときのずれ」を足しておく
    fn blink(&mut self) {
        let mut binds: Vec<(usize, usize, f64)> = vec![];
        if self.version == 0 {
            let groups = self.ext.get("blendShapeMaster").map(|b| b.list("blendShapeGroups").to_vec()).unwrap_or_default();
            for g in groups {
                if g.s("presetName", "").to_lowercase() == "blink" || g.s("name", "").to_lowercase() == "blink" {
                    binds = g.list("binds").iter()
                        .filter_map(|b| Some((b.get("mesh")?.as_u64()? as usize, b.get("index")?.as_u64()? as usize, b.f("weight", 100.0) / 100.0)))
                        .collect();
                    break;
                }
            }
        } else {
            let ex = self.ext.get("expressions").and_then(|e| e.get("preset")).and_then(|p| p.get("blink")).cloned().unwrap_or(Val::Null);
            for b in ex.list("morphTargetBinds") {
                let Some(node) = b.get("node").and_then(|x| x.as_u64()) else { continue };
                if let Some(mesh) = self.js["nodes"].get(node as usize).and_then(|nd| nd.get("mesh")).and_then(|x| x.as_u64()) {
                    binds.push((mesh as usize, b.i("index", 0) as usize, b.f("weight", 1.0)));
                }
            }
        }
        self.has_blink = false;
        for (mesh_i, ti, w) in binds {
            for &k in self.mesh_of.get(&mesh_i).cloned().unwrap_or_default().iter() {
                let m = &mut self.meshes[k];
                if let Some(Some(t)) = m.targets.get(ti) {
                    for (a, b) in m.morph.iter_mut().zip(t.iter()) {
                        for c in 0..3 {
                            a[c] += b[c] * w as f32;
                        }
                    }
                    self.has_blink = true;
                }
            }
        }
        for m in &mut self.meshes {
            m.targets = vec![]; // 使い終わった形は捨てる（メモリ）
        }
    }

    // ---------------------------------------------------------------- 姿勢
    pub fn bone_pos(&self, bone: &str) -> V3 {
        self.human.get(bone).map(|&n| m4_pos(&self.rest_global[n])).unwrap_or([0.0; 3])
    }

    /// モデルの (右, 上, 前) の向き（モデル座標）。腕と頭の位置から求める（VRM 0 は -Z、1.0 は +Z が前）
    pub fn basis(&self) -> (V3, V3, V3) {
        let up = v3::unit_or(v3::sub(self.bone_pos("head"), self.bone_pos("hips")), [0.0, 1.0, 0.0]);
        let mut right = v3::sub(self.bone_pos("rightUpperArm"), self.bone_pos("leftUpperArm"));
        right = v3::madd(right, up, -v3::dot(right, up));
        let right = v3::unit_or(right, [1.0, 0.0, 0.0]);
        let fwd = v3::cross(up, right); // 右手系（glTF）では 上 × 右 = 前
        (right, up, fwd)
    }

    pub fn bounds(&self) -> (V3, V3) {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for m in &self.meshes {
            for p in &m.pos {
                for c in 0..3 {
                    lo[c] = lo[c].min(p[c] as f64);
                    hi[c] = hi[c].max(p[c] as f64);
                }
            }
        }
        (lo, hi)
    }

    /// 回転 rot（ノード → 初期姿勢からの回転。モデル座標の向き）と hips のずれから、ローカルの位置と回転
    pub fn apply(&self, rot: &HashMap<usize, Q>, hips_offset: Option<V3>) -> (Vec<V3>, Vec<Q>) {
        let mut t = self.t.clone();
        let mut r = self.r.clone();
        for (&n, &q) in rot {
            if n < r.len() {
                let w = self.rest_rot[n];
                r[n] = qmul(r[n], qmul(qinv(w), qmul(q, w)));
            }
        }
        if let Some(off) = hips_offset {
            let h = self.human["hips"];
            let p = self.parent[h];
            let mut o = off;
            if p >= 0 {
                // 親の向きに直す
                if let Some(inv) = v3::inv(&m3_of(&self.rest_global[p as usize])) {
                    o = m3v(&inv, off);
                }
            }
            t[h] = v3::add(t[h], o);
        }
        (t, r)
    }

    /// 骨の行列（骨ごとに 3x4 の 12 個。skin_pose に渡す形）。
    /// spring：(揺れもの, モデル → ワールドの 3x3（列ベクトルにかける形）, 位置, dt)
    pub fn pose(&self, rot: &HashMap<usize, Q>, hips_offset: Option<V3>, spring: Option<(&mut super::spring::Spring, [[f64; 3]; 3], V3, f64)>) -> Vec<f32> {
        let (t, r) = self.apply(rot, hips_offset);
        let mut g = self.globals(&t, &r, &self.s);
        if let Some((sp, a, tr, dt)) = spring {
            if sp.n > 0 {
                let (g2, r2) = sp.step(self, g, &t, &r, &a, tr, dt);
                g = if sp.complete { g2 } else { self.globals(&t, &r2, &self.s) };
            }
        }
        let mut out = Vec::with_capacity(self.joint_node.len() * 12);
        for (k, &nd) in self.joint_node.iter().enumerate() {
            let m = m4_mul(&g[nd.min(g.len() - 1)], &self.ibm[k]);
            for row in m.iter().take(3) {
                out.extend(row.iter().map(|x| *x as f32));
            }
        }
        out
    }
}
