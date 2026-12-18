//! 構築物。各ボクセルは自分専用の 8 頂点を持つ「ポリゴンのボクセル」。
//! 物理の本体（Body・Proxy・ArtTopo、`crate::phys`）のまとめ役（形の作り直し・剛体化・編集・保存）。
//!
//! 担当の分け方：このファイルは型（欄）と小さな道具。メソッドは
//! - `build.rs`（作る・rebuild・質量）・`tick.rs`（物理の 1 ティック）・`modes.rs`（剛体・完全剛体・レールの切り替え）・
//!   `edit.rs`（足す・消す・分ける・くっつける）・`query.rs`（問い合わせ）・`save.rs`（保存）・`physstate.rs`（物理の覚え）
//! - 機器の覚え（`DevCache`）は `crate::core::devices`。

pub mod build;
pub mod devlink;
pub mod edit;
pub mod modes;
pub mod physstate;
pub mod query;
pub mod save;
pub mod tick;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use crate::core::hooks::{Collider, Owner};
use crate::core::registry::Registry;
use crate::util::v3::V3;
use crate::util::Dict;

pub use physstate::{ArtExt, ArtState, Csr, JointKey, PhysState, RigidState, Topo};
pub use build::{pw_sum, DevIn, Spawn, VoxelIn};
pub use tick::BoxSet;

pub type Cell = [i64; 3];
/// 結合（隣のセルどうし）の鍵。小さい方が先（`link_key`）
pub type LinkKey = (Cell, Cell);

pub const CORNER_BITS: [[f64; 3]; 8] = [
    [0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [1., 1., 0.], [0., 0., 1.], [1., 0., 1.], [0., 1., 1.], [1., 1., 1.]];
/// 面の向き：+X, -X, +Y, -Y, +Z, -Z
pub const DIRS: [[i64; 3]; 6] = [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]];
pub const DIR_NAMES: [&str; 6] = ["+X", "-X", "+Y", "-Y", "+Z", "-Z"];
pub const CONTACT_SOFT: f64 = 1.0;
/// これ以上のボクセル数なら、ボクセルごとに複数コアで計算する
pub const PARALLEL_MIN_VOXELS: usize = 256;
/// ぶつかったとみなす速さ（m/s）
pub const IMPACT_SPEED: f64 = 2.0;
pub const LOD_CELL: i64 = 4;
pub const FIXED_INV: f64 = 1e-12;
pub const WATER_DENSITY: f64 = 1000.0;
pub const RIGID_ACC_IN: f64 = 25.0;
pub const RIGID_ACC_OUT: f64 = 35.0;
pub const RIGID_DEFORM_V: f64 = 0.05;
pub const RIGID_CALM_T: f64 = 0.3;
pub const ART_HOLD: f64 = 1.0;
pub const ART_ITERS: usize = 6;
pub const ART_CONTACTS: usize = 24;
pub const MOTOR_STEP_X: f64 = 10.0;
pub const MOTOR_HOLD_DEG: f64 = 20.0;
/// 物理で何もしない機器（これしか無い構築物は機器の処理を飛ばせる）
pub const PASSIVE_DEVICES: [&str; 11] = ["anchor", "pipe", "tank", "valve", "battery", "seat", "generator", "antenna", "computer", "rail", "door"];
/// ゆっくり（0.25 秒ごと）でよい機器
pub const SLOW_DEVICES: [&str; 1] = ["light"];

/// 面 d の 4 頂点（角の番号）
pub fn face_quad(d: usize) -> [usize; 4] {
    let (axis, positive) = (d / 2, d % 2 == 0);
    let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
    let mut q = [0usize; 4];
    for (k, (bu, bv)) in [(0, 0), (1, 0), (1, 1), (0, 1)].iter().enumerate() {
        let mut bits = [0usize; 3];
        bits[axis] = if positive { 1 } else { 0 };
        bits[u] = *bu;
        bits[v] = *bv;
        q[k] = bits[0] + 2 * bits[1] + 4 * bits[2];
    }
    if !positive {
        q.reverse();
    }
    q
}

/// リンク a→b（b = a + DIRS[d]）で結合する頂点ペア
pub fn joint_pairs(d: usize) -> [(usize, usize); 4] {
    let q = face_quad(d);
    let ax = d / 2;
    let mut o = [(0, 0); 4];
    for k in 0..4 {
        o[k] = (q[k], q[k] ^ (1 << ax));
    }
    o
}

/// 結合の鍵（小さい方が先）
pub fn link_key(a: Cell, b: Cell) -> LinkKey {
    if a <= b { (a, b) } else { (b, a) }
}

/// b - a が DIRS のどれか（無ければ None）
pub fn dir_index(delta: Cell) -> Option<usize> {
    DIRS.iter().position(|d| *d == delta)
}

/// 機器（ブロックの上に 1 つ）
#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    /// 定義の id（registry の devices）
    pub def: String,
    /// 向き（DIRS の番号）
    pub dir: usize,
    /// 名前（P で変える。スクリプトの api.device(名前)）
    pub name: String,
    /// 状態（devstate の表で決まった項目。`_` で始まる項目は保存しない計算中の値）
    pub state: Dict,
}

/// 構築物の動き方
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode {
    /// ボクセルごと（やわらかい）
    #[default]
    Soft,
    /// 丸ごと 1 つの剛体
    Rigid,
    /// 遠くのレールの上（簡単な計算）
    Rails,
    /// 完全剛体モードの関節つき剛体
    Art,
}

impl Mode {
    pub fn name(&self) -> &'static str {
        match self {
            Mode::Soft => "soft",
            Mode::Rigid => "rigid",
            Mode::Rails => "rails",
            Mode::Art => "art",
        }
    }
}

/// 電力のまとめ（機器の 1 ティックの結果）
#[derive(Clone, Debug, Default)]
pub struct PowerStatus {
    pub production: f64,
    pub demand: f64,
    pub stored: f64,
    pub capacity: f64,
    pub ratio: f64,
}

/// MOD の箱に当たった・押した記録（after_physics で MOD が読む）
#[derive(Clone, Debug)]
pub struct ExtEvent {
    pub owner: Owner,
    /// 力積（N·s）と、当たった点（世界座標）
    pub impulses: Vec<V3>,
    pub points: Vec<V3>,
    /// 強く当たった箱の部分の番号 → いちばん強く当たった速さ（m/s。建物の損傷。無ければ空）
    pub damage: BTreeMap<i64, f64>,
}

/// アクチュエーターの出力面の結合（回る関節として扱う）
#[derive(Clone, Debug)]
pub struct Rotor {
    /// 結合の両側のボクセル番号
    pub a: usize,
    pub b: usize,
    /// 出力の向き（DIRS の番号）
    pub d: usize,
    /// アクチュエーターのボクセル
    pub dev: usize,
    pub key: LinkKey,
    /// ちぎれる距離（m）
    pub br: f64,
}

/// 構築物
pub struct Construct {
    // ---- 保存する物 ----
    pub id: String,
    pub name: String,
    /// ボクセルの大きさ（m）
    pub size: f64,
    pub cells: Vec<Cell>,
    pub mats: Vec<String>,
    pub devs: Vec<Option<Device>>,
    /// 格子の隣どうしの結合
    pub links: BTreeSet<LinkKey>,
    /// 格子からずれた頂点どうしの結合（くっつけた後）：(角 a, 角 b, 自然長)
    pub extras: BTreeMap<LinkKey, Vec<(usize, usize, f64)>>,
    /// 頂点の世界座標（ボクセル i が 8i..8i+8）
    pub pos: Vec<V3>,
    /// ボクセルごとの元の形（中心が 0、±size/2）
    pub rest: Vec<[V3; 8]>,
    /// 前の版の共有の資源（最初の精錬機に移す）
    pub storage: Dict,
    /// 気密の空洞ごとの空気の量（代表のセル → kg）
    pub cavity_air: HashMap<Cell, f64>,
    /// 動く物（MOD が決める。軌道都市など）に固定されている
    pub anchor_to: Option<String>,
    /// 完全剛体モードでも、やわらかくしてよい
    pub soft_ok: bool,

    // ---- 計算中だけの物 ----
    pub reg: Arc<Registry>,
    pub vel: Vec<V3>,
    /// アクチュエーターの伸びの倍率（ボクセルごと）
    pub act_scale: Vec<V3>,
    /// プレイヤーから遠くにいた時間（片付けに使う）
    pub far_time: f64,
    /// 形（つながり）が変わるたびに増える
    pub version: u64,
    pub powered: bool,
    pub status: PowerStatus,
    /// セル → ボクセルの番号
    pub index: HashMap<Cell, usize>,
    pub mode: Mode,
    /// 当たりを調べない（電車。A-55）
    pub no_contact: bool,
    pub ext_colliders: Vec<Collider>,
    pub ext_events: Vec<ExtEvent>,
    pub asleep: bool,
    pub sleep_t: f64,
    /// 公転する天体の影響圏の番号（-2 = まだ、-1 = 無し）
    pub frame: i64,
    pub force: Vec<V3>,
    pub mass: Vec<f64>,
    pub inv_mass: Vec<f64>,
    pub rotors: Vec<Rotor>,
    /// 配管・電力・気密を数え直す
    pub dirty: bool,
    /// 機器のメッセージ（World.step がチャットに出す）
    pub notes: Vec<String>,
    /// 結合した直後のおさえの残り秒
    pub settle: f64,
    /// 操縦席のホットバーの「次の段を切り離す」
    pub stage_req: bool,
    /// 扉の開け閉めのたびに増える（描き直す）
    pub door_ver: u64,
    /// 明かりだけの建物の間引き
    pub slow_dt: f64,
    /// 物理の覚え（材料の配列・結合・Body など。`physstate.rs`）
    pub phys: PhysState,
    /// 機器の覚え（配管・空洞・機器の計画。`crate::core::devices`）
    pub devc: crate::core::devices::DevCache,
}

impl Construct {
    /// ボクセルの数
    #[inline]
    pub fn n(&self) -> usize {
        self.cells.len()
    }
    /// 機器の定義（無ければ None）
    pub fn dev_def(&self, i: usize) -> Option<&serde_json::Value> {
        let d = self.devs.get(i)?.as_ref()?;
        self.reg.get("devices", &d.def)
    }
    /// 機器の種類（定義の type）
    pub fn dev_type(&self, i: usize) -> Option<&str> {
        self.dev_def(i).and_then(|d| d.get("type")).and_then(|t| t.as_str())
    }
}
