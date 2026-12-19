//! 遊ぶ画面の 3D の描画（前の main/client/render.py・game/render/*.rs）：構築物・惑星・地表・看板などの頂点を作り、
//! 画面（[`crate::client::gfx`]）のメッシュに渡す。
//!
//! 浮動原点：全ての描画位置は「カメラ（プレイヤーの目）からの相対座標」にしてから f32 にするので、
//! 世界がどれだけ広くても精度が落ちない。
//!
//! - [`planet_view`]：遠景の惑星（距離で細かさを変える [`planet_lod`]・草木 [`vegetation`]・滝 [`waterfall`]）と、
//!   プレイヤーのまわりの詳細な地表と水面（TerrainPatch）
//! - [`construct_view`]：構築物 1 つの形（テクスチャごとのメッシュ）・機器の記号（[`decal`]）・看板
//! - [`layers`]：読み込み距離より遠い構築物の箱（LodLayer）・ライトの光る箱（LightLayer）
//! - [`scenery_view`]：MOD の景色の箱

pub mod carve;
pub mod construct_view;
pub mod decal;
pub mod layers;
pub mod planet_lod;
pub mod planet_view;
pub mod scenery_view;
pub mod vegetation;
pub mod waterfall;

use crate::client::gfx::{DynMesh, Gfx};

/// 太陽の向き（[0.35, 0.85, 0.4] を長さ 1 に）
pub fn sun() -> [f64; 3] {
    let s = [0.35f64, 0.85, 0.4];
    let n = dot(s, s).sqrt();
    [s[0] / n, s[1] / n, s[2] / n]
}
/// 環境光の明るさ
pub const AMBIENT: f64 = 0.38;
pub fn ambient() -> f64 {
    AMBIENT
}

/// 見た目の設定（config の graphics から）
#[derive(Clone, Copy, Debug)]
pub struct Style {
    /// ブロックの輪郭の線
    pub edges: bool,
    /// 角の暗さ（環境光の遮り）
    pub ao: bool,
}

pub fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
/// 陰影：色 × (AMBIENT + (1 − AMBIENT)·clip(法線·SUN, 0, 1))
pub fn shade_rs(s: [f64; 3], amb: f64, n: [f64; 3], c: [f64; 3]) -> [f64; 3] {
    let lam = dot(n, s).clamp(0.0, 1.0);
    let k = amb + (1.0 - amb) * lam;
    [c[0] * k, c[1] * k, c[2] * k]
}

/// 四角 nq 個の三角形
pub fn quad_tris(nq: usize) -> Vec<u32> {
    let mut v = Vec::with_capacity(nq * 6);
    for q in 0..nq as u32 {
        let b = q * 4;
        v.extend_from_slice(&[b, b + 1, b + 2, b, b + 2, b + 3]);
    }
    v
}

/// i64 の三角形を u32 に
pub fn tris32(t: &[i64]) -> Vec<u32> {
    t.iter().map(|&x| x.max(0) as u32).collect()
}

/// メッシュに頂点と三角形を入れる（エラーはログに出すだけ）
pub fn set_mesh(gfx: &mut Gfx, m: &mut DynMesh, v: &[f32], t: &[u32]) {
    if let Err(e) = m.set(gfx, v, Some(t)) {
        log::warn!(target: "render", "メッシュを入れられません: {e}");
    }
}

/// 地形の描き方にする（頂点の不透明さが高さ m。急な所に地層の縞。A-35）
pub fn terrain_mode(gfx: &mut Gfx, m: &DynMesh) {
    let _ = gfx.view.mesh_terrain(m.mesh, true);
}

/// 定義のテクスチャ（パス）を読む（見つからなければ None）
pub fn def_texture(gfx: &mut Gfx, path: &str, nearest: bool) -> Option<usize> {
    if path.is_empty() {
        return None;
    }
    let p = crate::client::icons::resolve_texture(path)?;
    gfx.tex(&p.to_string_lossy(), nearest)
}

/// sauce/textures の画像
pub fn sauce_texture(gfx: &mut Gfx, name: &str, nearest: bool) -> Option<usize> {
    let p = crate::util::paths::textures().join(name);
    gfx.tex(&p.to_string_lossy(), nearest)
}

/// 箱の面（8 頂点の番号）と法線
pub const BOX_FACES: [[usize; 4]; 6] = [[1, 3, 7, 5], [0, 4, 6, 2], [2, 6, 7, 3], [0, 1, 5, 4], [4, 5, 7, 6], [0, 2, 3, 1]];

/// (8,3) の頂点 → ボクセルのローカル軸（construct.voxel_frames と同じ）
pub fn frames8(p8: &[[f64; 3]; 8]) -> [[f64; 3]; 3] {
    let mean4 = |a: [usize; 4], b: [usize; 4], c: usize| -> f64 {
        let mut s = 0.0;
        for j in 0..4 {
            s += p8[a[j]][c] - p8[b[j]][c];
        }
        s / 4.0
    };
    let mut f = [[0.0; 3]; 3];
    for c in 0..3 {
        f[0][c] = mean4([1, 3, 5, 7], [0, 2, 4, 6], c);
        f[1][c] = mean4([2, 3, 6, 7], [0, 1, 4, 5], c);
        f[2][c] = mean4([4, 5, 6, 7], [0, 1, 2, 3], c);
    }
    for r in f.iter_mut() {
        let n = dot(*r, *r).sqrt().max(1e-9);
        for x in r.iter_mut() {
            *x /= n;
        }
    }
    f
}

/// ボクセルの 8 頂点とローカル軸から、面 d の (中心, 右, 上, 手前向き)
pub fn face_frame(p8: &[[f64; 3]; 8], f: [[f64; 3]; 3], d: usize, size: f64) -> ([f64; 3], [f64; 3], [f64; 3], [f64; 3]) {
    let (axis, sign) = (d / 2, if d % 2 == 0 { 1.0 } else { -1.0 });
    let n = [f[axis][0] * sign, f[axis][1] * sign, f[axis][2] * sign];
    let mut up = if axis == 1 { [f[2][0] * -sign, f[2][1] * -sign, f[2][2] * -sign] } else { f[1] };
    let dd = dot(up, n);
    up = [up[0] - n[0] * dd, up[1] - n[1] * dd, up[2] - n[2] * dd];
    let un = dot(up, up).sqrt().max(1e-9);
    up = [up[0] / un, up[1] / un, up[2] / un];
    let fwd = [-n[0], -n[1], -n[2]];
    let right = cross(up, fwd);
    let mut ctr = [0.0; 3];
    for c in 0..3 {
        let s: f64 = p8.iter().map(|p| p[c]).sum();
        ctr[c] = s / 8.0 + n[c] * (size * 0.5 + 0.004);
    }
    (ctr, right, up, fwd)
}
