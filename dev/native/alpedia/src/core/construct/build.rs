//! 構築物：作る・形の作り直し（rebuild）・質量・起こす・眠らせる（担当：構築物）。

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};

use super::*;
use crate::util::v3::{self, add, cross, dot, mv, sub, M3};
use crate::util::val::{as_f64, as_i64};
use crate::util::Val;

/// numpy の 1 次元の合計と同じ順（ペアごとの和）
pub fn pw_sum(x: &[f64]) -> f64 {
    let n = x.len();
    if n < 8 {
        let mut r = 0.0;
        for v in x {
            r += v;
        }
        return r;
    }
    if n <= 128 {
        let mut r = [0.0; 8];
        r.copy_from_slice(&x[..8]);
        let mut i = 8;
        while i < n - (n % 8) {
            for j in 0..8 {
                r[j] += x[i + j];
            }
            i += 8;
        }
        let mut res = ((r[0] + r[1]) + (r[2] + r[3])) + ((r[4] + r[5]) + (r[6] + r[7]));
        for v in &x[i..] {
            res += v;
        }
        return res;
    }
    let mut n2 = n / 2;
    n2 -= n2 % 8;
    pw_sum(&x[..n2]) + pw_sum(&x[n2..])
}

/// 点の並びの重みつき平均（numpy の (pos * m[:, None]).sum(0) / m.sum() と同じ順）
pub fn wmean(p: &[V3], m: &[f64]) -> V3 {
    let mut s = [0.0; 3];
    for (q, w) in p.iter().zip(m) {
        for k in 0..3 {
            s[k] += q[k] * w;
        }
    }
    let t = pw_sum(m);
    [s[0] / t, s[1] / t, s[2] / t]
}

/// 点の平均
pub fn mean_pts(p: &[V3]) -> V3 {
    let mut s = [0.0; 3];
    for q in p {
        for k in 0..3 {
            s[k] += q[k];
        }
    }
    let n = p.len() as f64;
    [s[0] / n, s[1] / n, s[2] / n]
}

/// 3×3 の連立方程式（解けなければ None）
pub fn solve3(a: &M3, b: V3) -> Option<V3> {
    let m = nalgebra::Matrix3::new(a[0][0], a[0][1], a[0][2], a[1][0], a[1][1], a[1][2], a[2][0], a[2][1], a[2][2]);
    let x = m.lu().solve(&nalgebra::Vector3::new(b[0], b[1], b[2]))?;
    Some([x[0], x[1], x[2]])
}

/// 置く機器（作るときの元）
#[derive(Clone, Debug, Default)]
pub struct DevIn {
    pub def: String,
    pub dir: Option<i64>,
    pub name: Option<String>,
    pub state: Option<Dict>,
}

impl DevIn {
    pub fn new(def: &str, dir: i64) -> DevIn {
        DevIn { def: def.into(), dir: Some(dir), ..Default::default() }
    }
    /// 保存の形 {"def", "dir", "name", "state"} から（null・空なら None）
    pub fn from_val(v: &Val) -> Option<DevIn> {
        let o = v.as_object()?;
        let def = o.get("def")?.as_str()?.to_string();
        Some(DevIn {
            def,
            dir: o.get("dir").and_then(as_i64),
            name: o.get("name").and_then(|x| x.as_str()).map(|s| s.to_string()),
            state: o.get("state").and_then(|x| x.as_object()).cloned(),
        })
    }
}

/// 作るボクセル 1 つ
#[derive(Clone, Debug)]
pub struct VoxelIn {
    pub cell: Cell,
    pub mat: String,
    pub dev: Option<DevIn>,
}

impl VoxelIn {
    pub fn new(cell: Cell, mat: &str) -> VoxelIn {
        VoxelIn { cell, mat: mat.into(), dev: None }
    }
    pub fn with_dev(cell: Cell, mat: &str, dev: DevIn) -> VoxelIn {
        VoxelIn { cell, mat: mat.into(), dev: Some(dev) }
    }
}

/// 置き場所（格子の原点・向き（行が軸）・速度・角速度）
#[derive(Clone, Debug)]
pub struct Spawn {
    pub origin: V3,
    pub rotation: M3,
    pub velocity: V3,
    pub angular_velocity: V3,
}

impl Default for Spawn {
    fn default() -> Self {
        Spawn { origin: [0.0; 3], rotation: v3::eye(), velocity: [0.0; 3], angular_velocity: [0.0; 3] }
    }
}

impl Spawn {
    pub fn at(origin: V3) -> Spawn {
        Spawn { origin, ..Default::default() }
    }
}

static ID_SEQ: AtomicU64 = AtomicU64::new(0);

/// 10 桁の 16 進の id（os.urandom(5).hex() の代わり）
pub fn new_id() -> String {
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0);
    let s = ID_SEQ.fetch_add(1, Ordering::Relaxed);
    let mut x = t ^ s.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (std::process::id() as u64) << 32;
    x ^= x >> 33;
    x = x.wrapping_mul(0xff51_afd7_ed55_8ccd);
    x ^= x >> 33;
    format!("{:010x}", x & 0xff_ffff_ffff)
}

/// 置く機器の情報を決まった形にする。名前が無ければ定義の名前、それも無ければ def。
/// 状態は devstate の表のとおりにそろえる（定義の無い機器は渡された状態のまま）。cname：構築物の名前（ログ用）
pub fn init_device(reg: &Registry, cname: &str, def: &str, dir: Option<i64>, name: Option<&str>, state: Option<&Dict>) -> Device {
    let dd = reg.device(def);
    let nm = match name.filter(|s| !s.is_empty()) {
        Some(n) => n.to_string(),
        None => dd.and_then(|x| x.get("name")).and_then(|x| x.as_str()).filter(|s| !s.is_empty()).unwrap_or(def).to_string(),
    };
    let empty = Dict::new();
    let st = match dd {
        Some(dd) => {
            let t = dd.get("type").and_then(|x| x.as_str()).unwrap_or("");
            let params = crate::core::devices::params_of(dd);
            crate::core::devstate::normalize(t, params, state.unwrap_or(&empty), &format!("（{cname}/{nm}）"))
        }
        None => state.cloned().unwrap_or_default(),
    };
    Device { def: def.to_string(), dir: dir.unwrap_or(2).rem_euclid(6) as usize, name: nm, state: st }
}

/// 格子の座標（セル × 大きさ）の頂点の位置
pub fn lattice_corner(c: Cell, k: usize, size: f64) -> V3 {
    let b = CORNER_BITS[k];
    [(c[0] as f64 + b[0]) * size, (c[1] as f64 + b[1]) * size, (c[2] as f64 + b[2]) * size]
}

/// ボクセル 1 つの元の形（中心が 0、±size/2）
pub fn rest_block(size: f64) -> [V3; 8] {
    let mut r = [[0.0; 3]; 8];
    for (k, b) in CORNER_BITS.iter().enumerate() {
        r[k] = [(b[0] - 0.5) * size, (b[1] - 0.5) * size, (b[2] - 0.5) * size];
    }
    r
}

/// 素材の配列の値（rebuild の中で使う）
struct MatArrays {
    stiff: Vec<f64>,
    jstiff: Vec<f64>,
    brk: Vec<f64>,
    yld: Vec<f64>,
    dens: Vec<f64>,
    rbd: Vec<bool>,
    rdist: Vec<f64>,
    plast: Vec<f64>,
    damp: Vec<f64>,
    fric: Vec<f64>,
}

impl Construct {
    /// 空の構築物（id が無ければ新しく作る。名前が無ければ「構築物」）
    pub fn new(reg: Arc<Registry>, size: f64, id: Option<String>, name: Option<String>) -> Construct {
        Construct {
            id: id.filter(|s| !s.is_empty()).unwrap_or_else(new_id),
            name: name.unwrap_or_else(|| "構築物".into()),
            size,
            cells: vec![],
            mats: vec![],
            devs: vec![],
            links: BTreeSet::new(),
            extras: BTreeMap::new(),
            pos: vec![],
            rest: vec![],
            storage: Dict::new(),
            cavity_air: HashMap::new(),
            anchor_to: None,
            soft_ok: false,
            reg,
            vel: vec![],
            act_scale: vec![],
            far_time: 0.0,
            version: 0,
            powered: false,
            status: PowerStatus::default(),
            index: HashMap::new(),
            mode: Mode::Soft,
            no_contact: false,
            ext_colliders: vec![],
            ext_events: vec![],
            asleep: false,
            sleep_t: 0.0,
            frame: -2,
            force: vec![],
            mass: vec![],
            inv_mass: vec![],
            rotors: vec![],
            dirty: false,
            notes: vec![],
            settle: 0.0,
            stage_req: false,
            door_ver: 0,
            slow_dt: 0.0,
            phys: PhysState::default(),
            devc: Default::default(),
        }
    }

    /// ボクセルの並びから作る。defer なら形の作り直し（rebuild）と回転の速度は呼んだ側がする（読み込みで 2 回作らないように）
    pub fn from_voxels(reg: Arc<Registry>, voxels: &[VoxelIn], spawn: &Spawn, size: f64, links: Option<BTreeSet<LinkKey>>, defer: bool)
        -> Construct {
        let mut c = Construct::new(reg, size, None, None);
        for v in voxels {
            c.cells.push(v.cell);
            c.mats.push(v.mat.clone());
            let d = v.dev.as_ref().map(|d| init_device(&c.reg, &c.name, &d.def, d.dir, d.name.as_deref(), d.state.as_ref()));
            c.devs.push(d);
        }
        let n = c.cells.len();
        c.pos = Vec::with_capacity(8 * n);
        for t in &c.cells {
            for k in 0..8 {
                c.pos.push(add(mv(&spawn.rotation, lattice_corner(*t, k, size)), spawn.origin));
            }
        }
        c.vel = vec![spawn.velocity; 8 * n];
        c.rest = vec![rest_block(size); n];
        c.act_scale = vec![[1.0; 3]; n];
        c.links = match links {
            Some(l) => l,
            None => {
                let set: HashSet<Cell> = c.cells.iter().copied().collect();
                let mut l = BTreeSet::new();
                for t in &c.cells {
                    for d in [0usize, 2, 4] {
                        let nb = [t[0] + DIRS[d][0], t[1] + DIRS[d][1], t[2] + DIRS[d][2]];
                        if set.contains(&nb) {
                            l.insert(link_key(*t, nb));
                        }
                    }
                }
                l
            }
        };
        if defer {
            return c;
        }
        c.rebuild();
        if spawn.angular_velocity.iter().any(|x| *x != 0.0) {
            c.spin(spawn.angular_velocity);
        }
        c
    }

    fn mat_arrays(&self) -> MatArrays {
        let size = self.size;
        let defs: Vec<_> = self.mats.iter().map(|m| self.reg.material(m).clone()).collect();
        let clip = |x: f64| x.clamp(0.0, 1.0);
        MatArrays {
            stiff: defs.iter().map(|m| clip(m.stiffness)).collect(),
            jstiff: defs.iter().map(|m| clip(m.joint_stiffness)).collect(),
            brk: defs.iter().map(|m| m.break_distance * size).collect(),
            yld: defs.iter().map(|m| m.yield_strain).collect(),
            dens: defs.iter().map(|m| m.density).collect(),
            rbd: defs.iter().map(|m| m.rebond).collect(),
            rdist: defs.iter().map(|m| m.rebond_distance * size).collect(),
            plast: defs.iter().map(|m| clip(m.plasticity)).collect(),
            damp: defs.iter().map(|m| m.damping).collect(),
            fric: defs.iter().map(|m| m.friction).collect(),
        }
    }

    /// 形だけ作り直す（扉の開け閉め。ボクセル・結合は同じ）：形・当たり判定の点・接触・描き直し・気密（A-14）
    pub fn refresh_shape(&mut self) {
        if self.n() > 0 {
            self.make_shape();
        }
        // version は上げない（MOD が「手を加えた」と見なさないように）。描き直しは door_ver で
        self.door_ver += 1;
        self.dirty = true; // 気密（空洞）の数え直し
        self.wake(true);
    }

    /// 形の芯・当たり判定の点・頂点ごとの芯を作る
    pub(crate) fn make_shape(&mut self) {
        self.phys.topo = crate::core::shape::topology(self);
        self.phys.prox_w = Some(crate::core::shape::collision_proxies(self));
        self.build_contacts();
    }

    /// トポロジ（ボクセル・結合）が変わったら呼ぶ
    pub fn rebuild(&mut self) {
        let n = self.n();
        let size = self.size;
        self.index = self.cells.iter().enumerate().map(|(i, c)| (*c, i)).collect();
        let ma = self.mat_arrays();
        let mut v_plast = ma.plast.clone();
        if n > 0 {
            // ブロックの重さ：素材の密度 × 体積（機器に "mass" があればそれ）＋タンクの中身（A-01）
            let (vox_m, cm) = self.voxel_masses(&ma.dens);
            self.phys.mass_ref = cm;
            self.phys.mass_total = vox_m.iter().sum();
            self.phys.mass_ver += 1;
            let rep = |v: &[f64]| -> Vec<f64> { v.iter().flat_map(|x| std::iter::repeat(*x).take(8)).collect() };
            let vm: Vec<f64> = vox_m.iter().map(|m| m / 8.0).collect();
            self.inv_mass = rep(&vm.iter().map(|m| 1.0 / m).collect::<Vec<_>>());
            self.mass = rep(&vm);
            self.phys.damp = rep(&ma.damp);
            self.phys.fric = rep(&ma.fric);
        } else {
            self.inv_mass.clear();
            self.mass.clear();
            self.phys.damp.clear();
            self.phys.fric.clear();
        }
        let p = &mut self.phys;
        p.v_stiff = ma.stiff;
        p.v_jstiff = ma.jstiff.clone();
        p.v_break = ma.brk.clone();
        p.v_yield = ma.yld;
        p.v_density = ma.dens;
        p.v_rebond = ma.rbd;
        p.v_rebond_dist = ma.rdist;
        let (v_jstiff, v_break) = (ma.jstiff, ma.brk);
        // アクチュエーターの出力面の結合は「回転ジョイント」として別に扱う
        let mut rotor_of: HashMap<LinkKey, (usize, usize)> = HashMap::new();
        for (i, dv) in self.devs.iter().enumerate() {
            if let Some(dv) = dv {
                if self.reg.device_type(&dv.def) == Some("actuator") {
                    let d = dv.dir % 6;
                    let c = self.cells[i];
                    let du = DIRS[d];
                    rotor_of.insert(link_key(c, [c[0] + du[0], c[1] + du[1], c[2] + du[2]]), (i, d));
                }
            }
        }
        for (ia, _) in rotor_of.values() {
            v_plast[*ia] = 0.0; // アクチュエーター自身は塑性変形させない
        }
        // 結合（ジョイント）
        let keys: Vec<LinkKey> = self.links.iter().copied().collect();
        let mut good: Vec<Option<(usize, usize, usize)>> = Vec::with_capacity(keys.len());
        for k in &keys {
            let (a, b) = (self.index.get(&k.0).copied(), self.index.get(&k.1).copied());
            good.push(match (a, b) {
                (Some(a), Some(b)) => {
                    let dl = [self.cells[b][0] - self.cells[a][0], self.cells[b][1] - self.cells[a][1], self.cells[b][2] - self.cells[a][2]];
                    dir_index(dl).map(|d| (a, b, d))
                }
                _ => None,
            });
        }
        self.links = keys.iter().zip(&good).filter(|(_, g)| g.is_some()).map(|(k, _)| *k).collect();
        let mut rotors = vec![];
        for (q, k) in keys.iter().enumerate() {
            let (Some((ia, ib, _)), Some(&(i_act, d))) = (good[q], rotor_of.get(k)) else { continue };
            let i_out = if ia == i_act { ib } else { ia };
            v_plast[i_out] = 0.0;
            rotors.push(Rotor {
                a: i_act,
                b: i_out,
                d,
                dev: i_act,
                key: *k,
                br: (v_break[ia].min(v_break[ib]) * 3.0).max(0.3 * size),
            });
        }
        self.rotors = rotors;
        self.phys.v_plast = v_plast;
        let (mut ja, mut jb, mut jr, mut jk, mut jbrk, mut jkey) = (vec![], vec![], vec![], vec![], vec![], vec![]);
        for (q, k) in keys.iter().enumerate() {
            let Some((a, b, d)) = good[q] else { continue };
            if rotor_of.contains_key(k) {
                continue;
            }
            let k_ = v_jstiff[a].min(v_jstiff[b]);
            let br = v_break[a].min(v_break[b]);
            for (ca, cb) in joint_pairs(d) {
                ja.push((8 * a + ca) as i64);
                jb.push((8 * b + cb) as i64);
                jr.push(0.0);
                jk.push(k_);
                jbrk.push(br);
                jkey.push(JointKey::Link(*k));
            }
        }
        let ekeys: Vec<LinkKey> = self.extras.keys().copied().collect();
        for key in ekeys {
            let (Some(&ia), Some(&ib)) = (self.index.get(&key.0), self.index.get(&key.1)) else {
                self.extras.remove(&key);
                continue;
            };
            let k = v_jstiff[ia].min(v_jstiff[ib]);
            let br = v_break[ia].min(v_break[ib]);
            for &(ca, cb, rest) in &self.extras[&key] {
                ja.push((8 * ia + ca) as i64);
                jb.push((8 * ib + cb) as i64);
                jr.push(rest);
                jk.push(k);
                jbrk.push(br + rest);
                jkey.push(JointKey::Extra(key));
            }
        }
        let nv = 8 * n;
        let mut cnt = vec![0i64; nv];
        for &x in ja.iter().chain(jb.iter()) {
            if (x as usize) < nv {
                cnt[x as usize] += 1;
            }
        }
        let p = &mut self.phys;
        p.jcount = cnt.iter().map(|c| (*c).max(1) as f64).collect();
        p.ja = ja;
        p.jb = jb;
        p.jr = jr;
        p.jk = jk;
        p.jbrk = jbrk;
        p.jkey = jkey;
        // 表面（描画・OBJ 出力用）：結合していない向きの面
        let mut linked = vec![[false; 6]; n];
        for g in good.iter().flatten() {
            linked[g.0][g.2] = true;
            linked[g.1][g.2 ^ 1] = true;
        }
        p.face_vox.clear();
        p.face_dir.clear();
        p.face_idx.clear();
        for (i, l) in linked.iter().enumerate() {
            for d in 0..6 {
                if !l[d] {
                    p.face_vox.push(i);
                    p.face_dir.push(d);
                    let q = face_quad(d);
                    p.face_idx.push([8 * i + q[0], 8 * i + q[1], 8 * i + q[2], 8 * i + q[3]]);
                }
            }
        }
        if self.force.len() != nv {
            self.force = vec![[0.0; 3]; nv];
        }
        // 形（芯）と当たり判定の点
        if n > 0 {
            self.make_shape();
        } else {
            self.phys.topo = Topo::default();
            self.phys.prox_w = None;
            self.phys.ctype.clear();
            self.phys.cidx.clear();
        }
        self.version += 1;
        self.dirty = true; // 配管・電力・気密の再計算が必要
        self.wake(true);
    }

    /// 頂点ごとの当たり判定の芯（物理コアの build_contacts）
    pub(crate) fn build_contacts(&mut self) {
        let frames: Vec<f64> = self.voxel_frames().iter().flat_map(|m| m.iter().flatten().copied().collect::<Vec<_>>()).collect();
        let cen = self.voxel_centers();
        let t = &self.phys.topo;
        match crate::phys::build_contacts(&self.cells, self.pos.as_flattened(), &frames, &cen, &t.segs_i64(), &t.tris_i64()) {
            Ok((ct, ci)) => {
                self.phys.ctype = ct;
                self.phys.cidx = ci.into_iter().flatten().collect();
            }
            Err(e) => {
                log::warn!(target: "construct", "当たり判定の芯を作れません（{}）：{}", self.name, e);
                self.phys.ctype = vec![-1; self.pos.len()];
                self.phys.cidx = vec![0; 3 * self.pos.len()];
            }
        }
    }

    /// 形が変わる操作（アクチュエーターの動作・ブロックの追加削除）なら soft = true（剛体扱いも解く）
    pub fn wake(&mut self, soft: bool) {
        self.asleep = false;
        self.sleep_t = 0.0;
        if soft {
            self.phys.want_soft = true;
            self.phys.calm_t = 0.0;
            if self.mode != Mode::Soft && self.mode != Mode::Art {
                // 関節つき剛体はそのまま（形は作り直す）
                self.mode = Mode::Soft;
                self.phys.rb = None;
            }
        }
    }

    /// ほぼ静止している構築物は計算を省く（スリープ。既定 threshold 0.05・delay 1.0）
    pub fn update_sleep(&mut self, dt: f64, threshold: f64, delay: f64) {
        if self.asleep {
            return;
        }
        if self.n() == 0 || self.force_nonzero() {
            self.sleep_t = 0.0;
            return;
        }
        let mut vmax = f64::NEG_INFINITY;
        for x in self.vel.as_flattened() {
            let a = x.abs();
            if a.is_nan() || vmax.is_nan() {
                vmax = f64::NAN;
            } else if a > vmax {
                vmax = a;
            }
        }
        if vmax < threshold {
            self.sleep_t += dt;
            if self.sleep_t > delay && !self.phys.touch_moving {
                self.asleep = true;
                self.vel.iter_mut().for_each(|v| *v = [0.0; 3]);
                self.phys.sleep_epoch += 1;
            }
        } else {
            self.sleep_t = 0.0;
        }
    }

    /// 力を 0 にする
    pub fn clear_force(&mut self) {
        if self.force.iter().any(|f| *f != [0.0; 3]) {
            self.force.iter_mut().for_each(|f| *f = [0.0; 3]);
        }
    }
    /// 力に 0 でない値があるか
    pub fn force_nonzero(&self) -> bool {
        self.force.as_flattened().iter().any(|x| *x != 0.0)
    }
    /// 止めておく物の速度を 0 にする
    pub fn settle_vel(&mut self) {
        if self.vel.iter().any(|v| *v != [0.0; 3]) {
            self.vel.iter_mut().for_each(|v| *v = [0.0; 3]);
        }
    }

    // ---------------------------------------------------------------- 重さ（A-01：燃料の重さ・機器の重さ）
    /// 資源の中身の重さ（kg）。1 単位の重さは資源の "unit_mass"（無ければ 1 kg）
    pub fn contents_mass(reg: &Registry, cont: &Dict) -> f64 {
        let mut m = 0.0;
        for (k, v) in cont {
            let um = reg.get("resources", k).and_then(|d| d.get("unit_mass")).and_then(as_f64).unwrap_or(1.0);
            m += as_f64(v).unwrap_or(0.0).max(0.0) * um;
        }
        m
    }
    /// ブロックごとの重さ（kg）と、タンクの中身の重さの合計
    pub fn voxel_masses(&self, density: &[f64]) -> (Vec<f64>, f64) {
        let s3 = self.size.powi(3);
        let mut out = Vec::with_capacity(density.len());
        let mut cm = 0.0;
        for (i, d) in density.iter().enumerate() {
            let mut m = d * s3;
            if let Some(Some(dv)) = self.devs.get(i) {
                if let Some(dd) = self.reg.get("devices", &dv.def) {
                    if let Some(x) = dd.get("mass").and_then(as_f64) {
                        m = x;
                    }
                    if let Some(cont) = dv.state.get("contents").and_then(|x| x.as_object()) {
                        let c = Self::contents_mass(&self.reg, cont);
                        m += c;
                        cm += c;
                    }
                }
            }
            out.push(m.max(1e-3));
        }
        (out, cm)
    }
    /// 頂点の質量だけを計算し直す（燃料を使った・入れたとき。形は変わらない）。剛体なら重心・慣性も取り直す
    pub fn refresh_mass(&mut self) {
        let n = self.n();
        // 関節つきの剛体（art）は部分ごとの質量を別に持っているので、形を作り直すまで変えない
        if n == 0 || self.phys.art.is_some() || self.mode == Mode::Art || self.phys.v_density.len() != n {
            return;
        }
        let dens = self.phys.v_density.clone();
        let (vox_m, cm) = self.voxel_masses(&dens);
        self.mass = vox_m.iter().flat_map(|m| std::iter::repeat(m / 8.0).take(8)).collect();
        self.inv_mass = self.mass.iter().map(|m| 1.0 / m).collect();
        self.phys.mass_ref = cm;
        self.phys.mass_total = vox_m.iter().sum();
        self.phys.mass_ver += 1;
        if self.mode == Mode::Rigid && self.phys.rb.is_some() {
            self.enter_rigid();
        }
    }

    // ---------------------------------------------------------------- 剛体の動き
    /// (重心, 重心速度, 角速度, 慣性テンソル, 重心からの位置)
    pub fn rigid_motion(&self) -> (V3, V3, V3, M3, Vec<V3>) {
        let m = &self.mass;
        let x = wmean(&self.pos, m);
        let v = wmean(&self.vel, m);
        let r: Vec<V3> = self.pos.iter().map(|p| sub(*p, x)).collect();
        let mut l = [0.0; 3];
        let mut ii = [[0.0; 3]; 3];
        let mut mrr = Vec::with_capacity(m.len());
        for q in 0..r.len() {
            let c = cross(r[q], sub(self.vel[q], v));
            for k in 0..3 {
                l[k] += c[k] * m[q];
            }
            mrr.push(m[q] * dot(r[q], r[q]));
            for j in 0..3 {
                for k in 0..3 {
                    ii[j][k] -= m[q] * r[q][j] * r[q][k];
                }
            }
        }
        let s = pw_sum(&mrr);
        for k in 0..3 {
            ii[k][k] += s;
        }
        let tr = ii[0][0] + ii[1][1] + ii[2][2];
        let mut a = ii;
        for k in 0..3 {
            a[k][k] += 1e-9 * tr.max(1e-9);
        }
        let w = solve3(&a, l).unwrap_or([f64::NAN; 3]);
        (x, v, w, ii, r)
    }

    /// vel += w × (pos - 重心)
    pub fn spin(&mut self, w: V3) {
        let com = wmean(&self.pos, &self.mass);
        for (v, p) in self.vel.iter_mut().zip(&self.pos) {
            *v = add(*v, cross(w, sub(*p, com)));
        }
    }

    /// 現在の頂点位置にもっとも合う剛体変換 (R, t)：pos ≒ R · 格子の座標 + t。idx：その番号のブロックだけで合わせる
    pub fn fit(&self, idx: Option<&[usize]>) -> (M3, V3) {
        let all: Vec<usize>;
        let sel: &[usize] = match idx {
            Some(i) => i,
            None => {
                all = (0..self.n()).collect();
                &all
            }
        };
        if sel.is_empty() {
            return (v3::eye(), [0.0; 3]);
        }
        let mut local = Vec::with_capacity(8 * sel.len());
        let mut pp = Vec::with_capacity(8 * sel.len());
        for &i in sel {
            for k in 0..8 {
                local.push(lattice_corner(self.cells[i], k, self.size));
                pp.push(self.pos[8 * i + k]);
            }
        }
        let lc = mean_pts(&local);
        let pc = mean_pts(&pp);
        let mut h = nalgebra::Matrix3::<f64>::zeros();
        for (l, p) in local.iter().zip(&pp) {
            let (a, b) = (sub(*l, lc), sub(*p, pc));
            for i in 0..3 {
                for j in 0..3 {
                    h[(i, j)] += a[i] * b[j];
                }
            }
        }
        let svd = nalgebra::linalg::SVD::new(h, true, true);
        let (Some(u), Some(mut vt)) = (svd.u, svd.v_t) else { return (v3::eye(), sub(pc, lc)) };
        let mut r = vt.transpose() * u.transpose();
        if r.determinant() < 0.0 {
            let sv = svd.singular_values;
            let kmin = (0..3).min_by(|&a, &b| sv[a].partial_cmp(&sv[b]).unwrap_or(std::cmp::Ordering::Equal)).unwrap_or(2);
            for j in 0..3 {
                vt[(kmin, j)] *= -1.0;
            }
            r = vt.transpose() * u.transpose();
        }
        let rm = [[r[(0, 0)], r[(0, 1)], r[(0, 2)]], [r[(1, 0)], r[(1, 1)], r[(1, 2)]], [r[(2, 0)], r[(2, 1)], r[(2, 2)]]];
        let t = sub(pc, mv(&rm, lc));
        (rm, t)
    }
}
