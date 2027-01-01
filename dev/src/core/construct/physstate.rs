//! 構築物の物理の覚え（材料の配列・結合・面・Body・Proxy・剛体の状態など）。担当：構築物。
//! 計算中だけの値で、保存しない。

use std::collections::HashMap;
use std::sync::{mpsc, Arc};

use super::{Cell, LinkKey};
use crate::core::shape::ShapeMesh;
use crate::phys::{ArtSolveOut, ArtTopo, Body, Proxy};
use crate::util::v3::{M3, V3};

/// 結合（頂点どうしの距離拘束）の元：格子の隣どうしの結合か、くっつけた後の結合か
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum JointKey {
    Link(LinkKey),
    Extra(LinkKey),
}

/// 形の芯：点（ボクセル）・線（ボクセルの組）・三角形（ボクセルの 3 つ組）。番号はボクセルの番号
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Topo {
    pub points: Vec<usize>,
    pub segs: Vec<[usize; 2]>,
    pub tris: Vec<[usize; 3]>,
}

impl Topo {
    pub fn segs_i64(&self) -> Vec<[i64; 2]> {
        self.segs.iter().map(|s| [s[0] as i64, s[1] as i64]).collect()
    }
    pub fn tris_i64(&self) -> Vec<[i64; 3]> {
        self.tris.iter().map(|t| [t[0] as i64, t[1] as i64, t[2] as i64]).collect()
    }
}

/// 疎な行列（行ごとに、列の番号と値。行の中は列の順）。当たり判定の点（行）× ボクセル（列）の重み
#[derive(Clone, Debug, Default)]
pub struct Csr {
    pub rows: usize,
    pub cols: usize,
    pub indptr: Vec<usize>,
    pub indices: Vec<usize>,
    pub data: Vec<f64>,
}

impl Csr {
    /// (行, 列, 値) の並びから作る（行・列の順に並べ替える。同じ位置は別々に持つ）
    pub fn build(rows: Vec<usize>, cols: Vec<usize>, vals: Vec<f64>, shape: (usize, usize)) -> Csr {
        let mut order: Vec<usize> = (0..rows.len()).collect();
        order.sort_by_key(|&i| (rows[i], cols[i]));
        let mut indptr = vec![0usize; shape.0 + 1];
        for &i in &order {
            indptr[rows[i] + 1] += 1;
        }
        for k in 1..indptr.len() {
            indptr[k] += indptr[k - 1];
        }
        Csr {
            rows: shape.0,
            cols: shape.1,
            indptr,
            indices: order.iter().map(|&i| cols[i]).collect(),
            data: order.iter().map(|&i| vals[i]).collect(),
        }
    }
    /// 行列 × ベクトル（列の数の長さ）
    pub fn mul_vec(&self, x: &[f64]) -> Vec<f64> {
        (0..self.rows)
            .map(|r| (self.indptr[r]..self.indptr[r + 1]).map(|q| self.data[q] * x[self.indices[q]]).sum())
            .collect()
    }
    /// 行列 × 点の並び（列の数の点）
    pub fn mul_v3(&self, x: &[V3]) -> Vec<V3> {
        (0..self.rows)
            .map(|r| {
                let mut o = [0.0; 3];
                for q in self.indptr[r]..self.indptr[r + 1] {
                    for k in 0..3 {
                        o[k] += self.data[q] * x[self.indices[q]][k];
                    }
                }
                o
            })
            .collect()
    }
}

/// 剛体・レールの間の状態
#[derive(Clone, Debug)]
pub struct RigidState {
    /// 向き（行が軸）
    pub r: M3,
    /// 重心
    pub x: V3,
    pub v: V3,
    /// 角速度
    pub w: V3,
    /// 慣性テンソル（体の向き）
    pub ib: M3,
    /// 頂点の、重心からの位置（体の向き。8n）
    pub local: Vec<V3>,
    /// 重心からいちばん遠い頂点までの距離
    pub ext: f64,
}

impl RigidState {
    pub fn new(local: Vec<V3>, r: M3, x: V3, v: V3, w: V3, ib: M3) -> RigidState {
        let ext = local.iter().map(|l| crate::util::v3::norm(*l)).fold(f64::NEG_INFINITY, f64::max);
        RigidState { r, x, v, w, ib, local, ext }
    }
}

/// 押し出しのアクチュエーター（関節つき剛体の中）
#[derive(Clone, Debug)]
pub struct ArtExt {
    /// アクチュエーターのボクセル
    pub vox: usize,
    /// 出力面の 4 頂点
    pub rows: [usize; 4],
    /// 土台の向き（長さ 1）
    pub nb: V3,
    /// 作ったときの伸び
    pub e0: f64,
}

/// 関節つき剛体の状態（mode Art の間だけ）
pub struct ArtState {
    /// 作ったときの構築物の版・ボクセルの数（変わったら作り直す）
    pub version: u64,
    pub n: usize,
    /// ボクセル → 部分、頂点 → 部分、部分の数
    pub gid: Vec<usize>,
    pub vg: Vec<usize>,
    pub g: usize,
    /// 頂点の、部分の重心からの位置（最初・今）
    pub vl0: Vec<V3>,
    pub vl: Vec<V3>,
    /// 部分の質量の逆数・慣性の逆数（体の向き）・慣性
    pub inv_m: Vec<f64>,
    pub iinv_b: Vec<M3>,
    pub ib: Vec<M3>,
    /// 部分の重心・向き
    pub x: Vec<V3>,
    pub r: Vec<M3>,
    pub exts: Vec<ArtExt>,
    /// 回転ジョイント：部分 a・b、面の頂点 A・B、アクチュエーターの頂点 C
    pub ra: Vec<usize>,
    pub rb: Vec<usize>,
    pub a: Vec<[usize; 4]>,
    pub b: Vec<[usize; 4]>,
    pub c: Vec<[usize; 8]>,
    /// 回転ジョイントのアクチュエーターのボクセル
    pub devs: Vec<usize>,
    /// 今の角度（度）・押し出しの伸び
    pub applied: Vec<f64>,
    pub ext_applied: Vec<f64>,
    /// ヒンジの倒れる側の辺（-1 は回転）
    pub hk: Vec<[i64; 2]>,
    /// アンカーで固定の部分と、その基準の位置（固定があるときだけ）
    pub fixed: Vec<bool>,
    pub xfix: Option<Vec<V3>>,
    /// 物理コアの ArtTopo（作れないときは None）
    pub topo: Option<Arc<ArtTopo>>,
    /// 1 サブステップの途中の値（形の変わり・接触）
    pub defo: Vec<(usize, V3)>,
    pub contacts: Option<ArtSolveOut>,
}

impl ArtState {
    pub fn any_fixed(&self) -> bool {
        self.fixed.iter().any(|x| *x)
    }
}

/// 形と置き場所が変わっていなければ同じになる値（止まっている物の計算の使い回しに）
#[derive(Clone, Debug, PartialEq)]
pub struct PoseKey {
    pub version: u64,
    pub n: usize,
    pub mode: super::Mode,
    pub p: [f64; 4],
}

/// (版, ボクセルの数)
pub type VKey = (u64, usize);

/// 構築物ごとのメッシュの覚え（なめらか・平ら）
#[derive(Default)]
pub struct MeshSlots {
    /// (鍵, メッシュ)
    pub cache: [Option<((u64, usize, u64), Arc<ShapeMesh>)>; 2],
    /// 裏で作っているメッシュ（Mutex：構築物をほかのスレッドから読めるように。保存のとき）
    pub jobs: [Option<((u64, usize, u64), std::sync::Mutex<mpsc::Receiver<Arc<ShapeMesh>>>)>; 2],
}

/// 物理の覚え
#[derive(Default)]
pub struct PhysState {
    // ---- rebuild で作る配列（ボクセルごと n・頂点ごと 8n・結合ごと） ----
    /// 前のサブステップの頂点の位置
    pub prev: Vec<V3>,
    pub damp: Vec<f64>,
    pub fric: Vec<f64>,
    pub v_stiff: Vec<f64>,
    pub v_jstiff: Vec<f64>,
    pub v_break: Vec<f64>,
    pub v_yield: Vec<f64>,
    pub v_density: Vec<f64>,
    pub v_rebond_dist: Vec<f64>,
    pub v_plast: Vec<f64>,
    pub v_rebond: Vec<bool>,
    pub ja: Vec<i64>,
    pub jb: Vec<i64>,
    pub jr: Vec<f64>,
    pub jk: Vec<f64>,
    pub jbrk: Vec<f64>,
    pub jcount: Vec<f64>,
    pub jkey: Vec<JointKey>,
    /// 表面（結合していない向きの面）：ボクセル・向き・4 頂点
    pub face_vox: Vec<usize>,
    pub face_dir: Vec<usize>,
    pub face_idx: Vec<[usize; 4]>,
    /// ボクセルごとの形合わせの向き・四元数
    pub last_r: Vec<M3>,
    pub quat: Vec<[f64; 4]>,
    /// 頂点ごとの当たり判定の芯（種類 8n・番号 8n×3）
    pub ctype: Vec<i64>,
    pub cidx: Vec<i64>,
    /// 形の芯
    pub topo: Topo,
    /// 当たり判定の点の重み（点 × ボクセル）
    pub prox_w: Option<Csr>,

    // ---- 動き方の切り替え ----
    pub calm_t: f64,
    /// ブロックごとに戻したい（ぶつかった・形が変わった）
    pub want_soft: bool,
    pub rb: Option<RigidState>,
    /// 剛体に入った回数（描画の目印）
    pub rb_epoch: u64,
    /// 眠った回数（描画の目印）
    pub sleep_epoch: u64,
    /// ワールドが並列に計算している（中で並列にしない）
    pub in_pool: bool,
    /// 完全剛体モードで動いている
    pub full_rigid: bool,
    /// このサブステップで物理コアを使った（後半を呼ぶ）
    pub nb_used: bool,
    /// 動いている物に触れている（眠らない）
    pub touch_moving: bool,
    /// 1 サブステップの間だけ：当たる前の速度・何かに触れたか・触れた相手の（速度, 速い所との差）（X-78）
    pub free: Vec<V3>,
    pub touch: bool,
    pub with: Option<(V3, f64)>,
    pub art: Option<ArtState>,
    /// 重さ（A-01）：最後に質量を計算したときのタンクの中身の重さ・全体の重さ（kg）・質量の版
    pub mass_ref: f64,
    pub mass_total: f64,
    pub mass_ver: u64,
    /// つなぎ直しを最後に確かめたときの (version, 眠った回数, 眠っていたか)
    pub rebond_key: Option<(u64, u64, bool)>,

    // ---- 気密の空洞（機器の担当が数え直して入れる） ----
    /// 空洞ごとのセル（`set_cavities` で入れる）
    pub cavities: Vec<Vec<Cell>>,
    pub cav_ver: u64,

    // ---- 計算の覚え ----
    pub part: Option<(VKey, Vec<usize>)>,
    pub art_hold: f64,
    pub frame_hold: Option<u64>,
    pub sleep_anchor: Option<(u64, V3)>,
    pub nb_art: bool,
    pub devid: Option<(VKey, Vec<usize>, HashMap<String, Vec<usize>>)>,
    pub act: Option<(VKey, Vec<usize>)>,
    pub anchor: Option<(VKey, Vec<usize>)>,
    pub ctr: Option<(PoseKey, Vec<V3>)>,
    pub frm: Option<(PoseKey, Vec<M3>)>,
    pub bnd: Option<(PoseKey, (V3, f64))>,
    pub lat: Option<(PoseKey, (M3, V3))>,
    /// (鍵, 毎ティック処理する機器が無い, コンピューターの番号, ゆっくりでよい機器だけ)
    pub quiet: Option<(VKey, bool, Vec<usize>, bool)>,
    pub hasdev: Option<(VKey, bool)>,
    pub lod: Option<(VKey, (Vec<V3>, Vec<V3>, Vec<V3>))>,
    pub cav: Option<((u64, u64, u64), Vec<[i64; 6]>)>,
    pub nb: Option<((u64, usize, Vec<i64>, u64), Arc<Body>)>,
    /// まとまりの基準の並び（Body ごと）と、その Body
    pub crest: Vec<f64>,
    pub crest_of: usize,
    pub nproxy: Option<((u64, usize, Option<Vec<u64>>), Arc<Proxy>)>,
    /// 描画のメッシュ
    pub mesh: MeshSlots,
}
