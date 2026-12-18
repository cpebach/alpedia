//! 描画の準備（構築物の表面メッシュ・遠景の箱・記号の四角）。
//!
//! どれも頂点ごとに 12 個の f32（位置 3・法線 3・色 3・1・UV 2）の平らな並びを返す（そのまま頂点バッファにできる）。

use crate::phys::body;
use crate::phys::body_api::need;
use crate::phys::mesh;

/// 構築物の表面メッシュのテクスチャのまとまり 1つ：頂点番号・色 (k×3)・UV (k×2)・持ち主のボクセル (k)
pub use crate::phys::mesh::Group as MeshGroup;

const BOX_FACES: [[usize; 4]; 6] = [[1, 3, 7, 5], [0, 4, 6, 2], [2, 6, 7, 3], [0, 1, 5, 4], [4, 5, 7, 6], [0, 2, 3, 1]];
const BOX_N: [[f64; 3]; 6] = [[1.0, 0.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, -1.0]];

fn shade1(n: [f64; 3], c: [f64; 3], sun: [f64; 3], amb: f64) -> [f64; 3] {
    let lam = (n[0] * sun[0] + n[1] * sun[1] + n[2] * sun[2]).clamp(0.0, 1.0);
    let k = amb + (1.0 - amb) * lam;
    [c[0] * k, c[1] * k, c[2] * k]
}

/// 構築物の表面メッシュの頂点を、テクスチャのまとまりごとに (k×12) で返す（client/render.py の _update_blob と同じ）。
/// pos (nv×3)、vidx・w (m×8)：表面の頂点の作り方、faces (f×3)：表面の三角形、firing：ボクセルごとの噴射（無ければ None）
#[allow(clippy::too_many_arguments)]
pub fn mesh_pack(
    pos: &[f64], vidx: &[i64], w: &[f64], faces: &[i64], origin: [f64; 3], groups: &[MeshGroup<'_>], sun: [f64; 3], ambient: f64,
    firing: Option<&[f64]>,
) -> Result<Vec<Vec<f32>>, String> {
    let nv = pos.len() / 3;
    let m = vidx.len() / 8;
    if vidx.len() != 8 * m || w.len() != vidx.len() || faces.len() % 3 != 0 || vidx.iter().any(|&i| i < 0 || i as usize >= nv)
        || faces.iter().any(|&i| i < 0 || i as usize >= m)
    {
        return Err("mesh_pack: 配列の大きさが合いません".into());
    }
    let nvox = nv / 8;
    for g in groups {
        let k = g.verts.len();
        if g.cols.len() != 3 * k || g.uv.len() != 2 * k || g.owner.len() != k || g.verts.iter().any(|&i| i < 0 || i as usize >= m)
            || firing.is_some_and(|f| g.owner.iter().any(|&o| o < 0 || o as usize >= f.len()))
            || g.owner.iter().any(|&o| o < 0 || o as usize >= nvox.max(1))
        {
            return Err("mesh_pack: まとまりの配列の大きさが合いません".into());
        }
    }
    Ok(mesh::pack(pos, vidx, w, faces, origin, groups, sun, ambient, firing))
}

/// 遠景の箱（render.lod_vertices）：格子の座標の箱（中心 c・半分の大きさ hh・色 col、どれも k×3）を、
/// r (3×3)・t でワールドに置き base を引いた頂点 (箱×24 頂点 × 12)
#[allow(clippy::too_many_arguments)]
pub fn lod_vertices(
    c: &[f64], hh: &[f64], col: &[f64], r: &[f64], t: [f64; 3], base: [f64; 3], size: f64, sun: [f64; 3], ambient: f64,
) -> Result<Vec<f32>, String> {
    let k = c.len() / 3;
    need(c.len() == 3 * k && hh.len() == 3 * k && col.len() == 3 * k && r.len() == 9, "lod_vertices")?;
    let mut out = vec![0f32; k * 24 * 12];
    let rot = |v: [f64; 3]| [r[0] * v[0] + r[1] * v[1] + r[2] * v[2], r[3] * v[0] + r[4] * v[1] + r[5] * v[2],
                             r[6] * v[0] + r[7] * v[1] + r[8] * v[2]];
    let nrm: Vec<[f64; 3]> = BOX_N.iter().map(|&n| rot(n)).collect();
    for b in 0..k {
        let mut wv = [[0.0; 3]; 8];
        for (q, wq) in wv.iter_mut().enumerate() {
            let bits = [(q & 1) as f64 * 2.0 - 1.0, ((q >> 1) & 1) as f64 * 2.0 - 1.0, ((q >> 2) & 1) as f64 * 2.0 - 1.0];
            let l = [(c[3 * b] + hh[3 * b] * bits[0]) * size, (c[3 * b + 1] + hh[3 * b + 1] * bits[1]) * size,
                     (c[3 * b + 2] + hh[3 * b + 2] * bits[2]) * size];
            let g = rot(l);
            *wq = [g[0] + t[0] - base[0], g[1] + t[1] - base[1], g[2] + t[2] - base[2]];
        }
        let colr = [col[3 * b], col[3 * b + 1], col[3 * b + 2]];
        for (f, face) in BOX_FACES.iter().enumerate() {
            let n = nrm[f];
            let sh = shade1(n, colr, sun, ambient);
            for (j, &vi) in face.iter().enumerate() {
                let o = ((b * 6 + f) * 4 + j) * 12;
                for a in 0..3 {
                    out[o + a] = wv[vi][a] as f32;
                    out[o + 3 + a] = n[a] as f32;
                    out[o + 6 + a] = sh[a] as f32;
                }
                out[o + 9] = 1.0;
            }
        }
    }
    Ok(out)
}

/// 記号の四角（render.DecalView._write）：p8 (D×8×3) のブロックの頂点、nl・al (D×3) はブロックの向きでの面の法線と上、
/// uv (D×4：u0, v0, u1, v1)。戻り値 (D×4 頂点 × 12)
#[allow(clippy::too_many_arguments)]
pub fn decal_quads(
    p8: &[f64], nl: &[f64], al: &[f64], uv: &[f32], size: f64, origin: [f64; 3], sun: [f64; 3], ambient: f64,
) -> Result<Vec<f32>, String> {
    let d = p8.len() / 24;
    need(p8.len() == 24 * d && nl.len() == 3 * d && al.len() == 3 * d && uv.len() == 4 * d, "decal_quads")?;
    let mut out = vec![0f32; d * 4 * 12];
    let h = size * 0.31;
    for i in 0..d {
        let q = |k: usize, a: usize| p8[24 * i + 3 * k + a];
        let mut cen = [0.0; 3];
        for k in 0..8 {
            for a in 0..3 {
                cen[a] += q(k, a) / 8.0;
            }
        }
        let axis = |hi: [usize; 4], lo: [usize; 4]| {
            let mut v = [0.0; 3];
            for a in 0..3 {
                for j in 0..4 {
                    v[a] += (q(hi[j], a) - q(lo[j], a)) / 4.0;
                }
            }
            let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-9);
            [v[0] / l, v[1] / l, v[2] / l]
        };
        let f = [axis([1, 3, 5, 7], [0, 2, 4, 6]), axis([2, 3, 6, 7], [0, 1, 4, 5]), axis([4, 5, 6, 7], [0, 1, 2, 3])];
        let mut n = [0.0; 3];
        let mut up = [0.0; 3];
        for k in 0..3 {
            for a in 0..3 {
                n[a] += nl[3 * i + k] * f[k][a];
                up[a] += al[3 * i + k] * f[k][a];
            }
        }
        let r = body::cross(up, n);
        let pc = [cen[0] + n[0] * (size * 0.5 * 1.012) - origin[0], cen[1] + n[1] * (size * 0.5 * 1.012) - origin[1],
                  cen[2] + n[2] * (size * 0.5 * 1.012) - origin[2]];
        let sgn = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
        let uvs = [(uv[4 * i], uv[4 * i + 1]), (uv[4 * i + 2], uv[4 * i + 1]), (uv[4 * i + 2], uv[4 * i + 3]), (uv[4 * i], uv[4 * i + 3])];
        let sh = shade1(n, [1.0, 1.0, 1.0], sun, ambient);
        for j in 0..4 {
            let o = (i * 4 + j) * 12;
            for a in 0..3 {
                out[o + a] = (pc[a] + r[a] * h * sgn[j].0 + up[a] * h * sgn[j].1) as f32;
                out[o + 3 + a] = n[a] as f32;
                out[o + 6 + a] = sh[a] as f32;
            }
            out[o + 9] = 1.0;
            out[o + 10] = uvs[j].0;
            out[o + 11] = uvs[j].1;
        }
    }
    Ok(out)
}
