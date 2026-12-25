//! 構築物1つの「形が変わるまで変わらない値」（Body・ArtTopo・Proxy）と、それを使う1サブステップの計算の入り口。
//!
//! 頂点ごとの状態（pos・vel・prev・force など）は xyz の平らな並び（頂点数 × 3）で、呼ぶ側が持ち、ここでその場で書き換える。
//! 惑星は PlanetShape::ctx で作った PlanetCtx の並びで渡す（ティックの初めに 1 回作ればよい）。
//! 大きさの合わない配列は Err（何も書き換えない）。

use std::collections::HashSet;

use crate::phys::artstep;
use crate::phys::body::{self, PlanetCtx};
use crate::phys::cluster;
use crate::phys::contacts;

/// MOD の箱との接触点 1つ（P：頂点、D：めり込み、N：法線、VS：相手の速度、CI：MOD の箱の番号（地面は -1））
pub use crate::phys::artstep::Contact as BoxContact;

pub(crate) fn need(ok: bool, what: &str) -> Result<(), String> {
    if ok {
        Ok(())
    } else {
        Err(format!("{what}: 配列の大きさが合いません"))
    }
}

/// ヒンジの辺。None なら全部 -1（回転）。番号は 0〜3 か、2 つとも -1
pub(crate) fn hinge_rows(hk: Option<&[[i64; 2]]>, nr: usize) -> Result<Vec<i64>, String> {
    match hk {
        None => Ok(vec![-1; 2 * nr]),
        Some(v) => {
            need(
                v.len() == nr && v.iter().all(|p| (p[0] == -1 && p[1] == -1) || (0..4).contains(&p[0]) && (0..4).contains(&p[1])),
                "ヒンジの辺 hk",
            )?;
            Ok(v.iter().flatten().copied().collect())
        }
    }
}

fn cav_ok(cav: &[[i64; 6]], nvox: usize) -> bool {
    cav.iter().flatten().all(|&j| (j >> 7) < nvox as i64)
}

/// Body を作る値（構築物の rebuild ごとに作り直す）。nvox ボクセル・nv = 8 × nvox 頂点・nj 結合・nr 回転ジョイント
#[derive(Clone, Debug, Default)]
pub struct BodyDesc {
    /// ボクセルの大きさ（m）
    pub size: f64,
    /// 結合の両端の頂点 (nj)
    pub ja: Vec<i64>,
    pub jb: Vec<i64>,
    /// 結合の長さ・固さ・ちぎれる伸び (nj)
    pub jr: Vec<f64>,
    pub jk: Vec<f64>,
    pub jbrk: Vec<f64>,
    /// 頂点ごとの結合の数・質量の逆数・質量・減衰・摩擦 (nv)
    pub jcount: Vec<f64>,
    pub inv_mass: Vec<f64>,
    pub mass: Vec<f64>,
    pub damp: Vec<f64>,
    pub fric: Vec<f64>,
    /// ボクセルごとの固さ・塑性・降伏・密度 (nvox)
    pub stiff: Vec<f64>,
    pub plast: Vec<f64>,
    pub yield_: Vec<f64>,
    pub density: Vec<f64>,
    /// 頂点ごとの当たり判定の芯の種類 (nv) と番号 (nv × 3。build_contacts の戻り値)
    pub ctype: Vec<i64>,
    pub cidx: Vec<i64>,
    /// 回転ジョイント：土台のボクセル (nr)、土台側と出力側の4頂点、ちぎれる距離 (nr)
    pub rotor_avox: Vec<i64>,
    pub rotor_a: Vec<[i64; 4]>,
    pub rotor_b: Vec<[i64; 4]>,
    pub rotor_br: Vec<f64>,
    /// ヒンジの倒れる側の辺（rotor_a の4つのうち2つ。None・-1 なら回転）
    pub rotor_hk: Option<Vec<[i64; 2]>>,
    /// ボクセルの格子の座標 (nvox × 3)。あれば、まとまりの形合わせと空気の抵抗を作る
    pub cells: Option<Vec<i64>>,
    /// まとまりに入れてよいボクセルか（None なら全部）
    pub cluster_ok: Option<Vec<bool>>,
}

/// 構築物の「形が変わるまで変わらない値」
pub struct Body {
    pub t: body::Topo,
}

/// 剛体の接触を解いた結果 1つ：頂点・法線・押し返しの大きさ・箱の番号（地面は -1）・解く前のその点の位置
#[derive(Clone, Copy, Debug)]
pub struct UsedContact {
    pub p: usize,
    pub n: [f64; 3],
    pub lam: f64,
    pub ci: i64,
    pub before: [f64; 3],
}

impl Body {
    pub fn new(d: BodyDesc) -> Result<Self, String> {
        let nvox = d.stiff.len();
        let nv = 8 * nvox;
        let nj = d.ja.len();
        need(d.jb.len() == nj && d.ja.iter().chain(d.jb.iter()).all(|&i| i >= 0 && (i as usize) < nv), "Body 結合")?;
        let nr = d.rotor_avox.len();
        need(d.rotor_a.len() == nr && d.rotor_b.len() == nr && d.rotor_br.len() == nr, "Body 回転ジョイント")?;
        need(
            d.rotor_avox.iter().all(|&i| i >= 0 && (i as usize) < nvox)
                && d.rotor_a.iter().chain(d.rotor_b.iter()).flatten().all(|&i| i >= 0 && (i as usize) < nv),
            "Body 回転ジョイントの番号",
        )?;
        let rhk = hinge_rows(d.rotor_hk.as_deref(), nr)?;
        let u4 = |a: [i64; 4]| [a[0] as usize, a[1] as usize, a[2] as usize, a[3] as usize];
        let rotors = (0..nr)
            .map(|q| body::Rotor {
                hk: [rhk[2 * q], rhk[2 * q + 1]],
                a_vox: d.rotor_avox[q] as usize,
                a: u4(d.rotor_a[q]),
                b: u4(d.rotor_b[q]),
                br: d.rotor_br[q],
            })
            .collect();
        need(
            d.jr.len() == nj && d.jk.len() == nj && d.jbrk.len() == nj && d.jcount.len() == nv && d.inv_mass.len() == nv
                && d.mass.len() == nv && d.damp.len() == nv && d.fric.len() == nv && d.plast.len() == nvox
                && d.yield_.len() == nvox && d.density.len() == nvox && d.ctype.len() == nv && d.cidx.len() == 3 * nv,
            "Body",
        )?;
        let mut t = body::Topo {
            size: d.size,
            nvox,
            ja: d.ja,
            jb: d.jb,
            jr: d.jr,
            jk: d.jk,
            jbrk: d.jbrk,
            jcount: d.jcount,
            inv_mass: d.inv_mass,
            mass: d.mass,
            damp: d.damp,
            fric: d.fric,
            stiff: d.stiff,
            plast: d.plast,
            yield_: d.yield_,
            density: d.density,
            ctype: d.ctype,
            cidx: d.cidx,
            rotors,
            clusters: Default::default(),
            drag_area: Vec::new(),
        };
        if let Some(c) = &d.cells {
            if c.len() == 3 * nvox {
                let ok = d.cluster_ok.unwrap_or_else(|| vec![true; nvox]);
                if ok.len() == nvox {
                    t.clusters = cluster::build(nvox, c, &ok, &t.ja, &t.jb, &t.mass, &t.stiff, &t.plast, &t.yield_);
                }
                t.drag_area = body::drag_areas(c, nvox, d.size);
            }
        }
        Ok(Body { t })
    }

    /// ボクセルの数
    pub fn nvox(&self) -> usize {
        self.t.nvox
    }

    /// まとまりの形合わせの、まとまりに入っているブロックの数の合計（基準の並び crest の長さは この3倍）
    pub fn n_cluster_members(&self) -> usize {
        self.t.clusters.n_members()
    }

    /// ブロックごとの計算の1サブステップの前半（重力・浮力・減衰・積分・形合わせ・結合・回転ジョイント・地面）。
    /// angles：回転ジョイントの角度（ラジアン。nr か 2nr 個）。cav：気密の空洞の6方向のボクセル番号（無ければ空）。
    /// crest：まとまりの基準の並び（無ければ None）
    #[allow(clippy::too_many_arguments)]
    pub fn soft_begin(
        &self, pos: &mut [f64], vel: &mut [f64], prev: &mut [f64], force: &[f64], rest: &[f64], act_scale: &[f64],
        last_r: &mut [f64], quat: &mut [f64], planets: &[PlanetCtx], scale: f64, h: f64, iters: i64, angles: &[f64],
        parallel: bool, cav: &[[i64; 6]], soft: f64, crest: Option<&mut [f64]>,
    ) -> Result<bool, String> {
        let t = &self.t;
        let nv = 8 * t.nvox;
        need(
            pos.len() == 3 * nv && vel.len() == 3 * nv && prev.len() == 3 * nv && force.len() == 3 * nv && rest.len() == 3 * nv
                && act_scale.len() == 3 * t.nvox && last_r.len() == 9 * t.nvox && quat.len() == 4 * t.nvox
                && (angles.len() == t.rotors.len() || angles.len() == 2 * t.rotors.len()) && cav_ok(cav, t.nvox),
            "soft_begin",
        )?;
        let cr: &mut [f64] = crest.unwrap_or(&mut []);
        Ok(body::soft_begin(pos, vel, prev, force, rest, act_scale, last_r, quat, t, planets, scale, h, iters, angles, parallel, cav, soft, cr))
    }

    /// 剛体：ほかの構築物との接触点（push_apart の push）をまとめて解く（X-78）
    pub fn rigid_push(&self, pos: &mut [f64], prev: &[f64], pts: &[contacts::Push], h: f64) -> Result<(), String> {
        let nv = 8 * self.t.nvox;
        need(pos.len() == 3 * nv && prev.len() == 3 * nv && pts.iter().all(|p| p.0 < nv), "rigid_push")?;
        if !pts.is_empty() {
            body::rigid_contacts(pos, prev, &self.t, pts.iter().map(|&(i, d, n)| (i, d, n, [0.0; 3], -2)).collect(), h);
        }
        Ok(())
    }

    /// 当たったあとの勢いの上限（body::cap_speed）。ほかの引数はそちらと同じ
    pub fn cap_speed(&self, vel: &mut [f64], free: &[f64], touch: bool, u: [f64; 3], floor: f64) {
        body::cap_speed(vel, free, &self.t.mass, touch, u, floor);
    }

    /// 後半：速度・塑性変形・ちぎれの判定。last_r は空でもよい。戻り値 (ちぎれた結合の番号, ちぎれた回転ジョイントの番号)
    #[allow(clippy::too_many_arguments, clippy::type_complexity)]
    pub fn soft_end(
        &self, pos: &[f64], vel: &mut [f64], prev: &[f64], rest: &mut [f64], act_scale: &[f64], last_r: &[f64], h: f64,
        angles: &[f64], crest: Option<&mut [f64]>,
    ) -> Result<(Vec<i64>, Vec<i64>), String> {
        let t = &self.t;
        let nv = 8 * t.nvox;
        need(
            pos.len() == 3 * nv && vel.len() == 3 * nv && prev.len() == 3 * nv && rest.len() == 3 * nv && act_scale.len() == 3 * t.nvox
                && (last_r.is_empty() || last_r.len() == 9 * t.nvox)
                && (angles.len() == t.rotors.len() || angles.len() == 2 * t.rotors.len()),
            "soft_end",
        )?;
        let cr: &mut [f64] = crest.unwrap_or(&mut []);
        Ok(body::soft_end(pos, vel, prev, rest, act_scale, last_r, t, h, angles, cr))
    }

    /// 剛体の1サブステップの前半。rot：今の姿勢 (3×3)、ib：物体座標の慣性 (3×3)。full：完全剛体モード（接触をまとめて解く）。
    /// defer なら完全剛体モードの接触は rigid_contacts に回す。戻り値：速くぶつかりそうか
    #[allow(clippy::too_many_arguments)]
    pub fn rigid_begin(
        &self, pos: &mut [f64], vel: &mut [f64], prev: &mut [f64], force: &[f64], rot: &[f64], ib: &[f64], planets: &[PlanetCtx],
        scale: f64, h: f64, cav: &[[i64; 6]], full: bool, impact_speed: f64, soft: f64, defer: bool,
    ) -> Result<bool, String> {
        let t = &self.t;
        let nv = 8 * t.nvox;
        need(
            pos.len() == 3 * nv && vel.len() == 3 * nv && prev.len() == 3 * nv && force.len() == 3 * nv && rot.len() == 9
                && ib.len() == 9 && cav_ok(cav, t.nvox),
            "rigid_begin",
        )?;
        Ok(body::rigid_begin(pos, vel, prev, force, rot, ib, t, planets, scale, h, cav, full, impact_speed, soft, defer))
    }

    /// 完全剛体モードの接触（地面＋MOD の箱）をまとめて解く（rigid_begin を defer=true で呼んだあと）。
    /// 戻り値 (速くぶつかりそうか, 使った接触点)
    #[allow(clippy::too_many_arguments)]
    pub fn rigid_contacts(
        &self, pos: &mut [f64], prev: &[f64], vel: &[f64], planets: &[PlanetCtx], h: f64, impact_speed: f64, soft: f64,
        boxes: &[BoxContact],
    ) -> Result<(bool, Vec<UsedContact>), String> {
        let t = &self.t;
        let nv = 8 * t.nvox;
        need(pos.len() == 3 * nv && prev.len() == 3 * nv && vel.len() == 3 * nv && boxes.iter().all(|b| b.p < nv), "rigid_contacts")?;
        let bx: Vec<body::RContact> = boxes.iter().map(|b| (b.p, b.d, b.n, b.vs, b.ci)).collect();
        let (want, used) = body::full_contacts(pos, prev, vel, t, planets, h, impact_speed, soft, bx);
        Ok((want, used.into_iter().map(|u| UsedContact { p: u.0 .0, n: u.0 .2, lam: u.1, ci: u.0 .4, before: u.2 }).collect()))
    }
}

/// ArtTopo を作る値（construct._art_build で作り直す）。G 部分・R 回転関節・E 押し出し・nv 頂点
#[derive(Clone, Debug, Default)]
pub struct ArtTopoDesc {
    /// 頂点ごとの部分の番号 (nv)
    pub vg: Vec<i64>,
    /// 部分ごとの逆質量 (G) と物体座標の逆慣性 (G × 9)
    pub inv_m: Vec<f64>,
    pub iinv_b: Vec<f64>,
    /// 回転関節の土台側・出力側の部分 (R)
    pub ra: Vec<i64>,
    pub rb: Vec<i64>,
    /// 出力面の4頂点（土台側 a・出力側 b）と、アクチュエーターの8頂点 c
    pub a: Vec<[usize; 4]>,
    pub b: Vec<[usize; 4]>,
    pub c: Vec<[usize; 8]>,
    /// 押し出し：4頂点・土台の向き・初めの長さ (E)
    pub ext_rows: Vec<[usize; 4]>,
    pub ext_nb: Vec<[f64; 3]>,
    pub ext_e0: Vec<f64>,
    pub iters: i64,
    pub max_contacts: usize,
    pub motor_step_x: f64,
    pub motor_hold_deg: f64,
    /// ヒンジの倒れる側の辺（None・-1 なら回転）
    pub hk: Option<Vec<[i64; 2]>>,
    /// アンカーで固定された部分 (G。None なら無し) と、その基準点 (G)
    pub fixed: Option<Vec<bool>>,
    pub xfix: Option<Vec<[f64; 3]>>,
}

/// 完全剛体モードの関節つき剛体の部分の分け方など
pub struct ArtTopo {
    pub at: artstep::ArtTopo,
}

/// ArtTopo::solve の結果：接触ごとの部分の番号・部分の座標での接触点・法線・押し返し・頂点・箱の番号（地面は -1）
#[derive(Clone, Debug, Default)]
pub struct ArtSolveOut {
    pub cg: Vec<i64>,
    pub cl: Vec<[f64; 3]>,
    pub cn: Vec<[f64; 3]>,
    pub lam: Vec<f64>,
    pub cp: Vec<usize>,
    pub ci: Vec<i64>,
}

impl ArtTopo {
    pub fn new(d: ArtTopoDesc) -> Result<Self, String> {
        let g = d.inv_m.len();
        let nv = d.vg.len();
        need(d.vg.iter().all(|&k| k >= 0 && (k as usize) < g), "ArtTopo vg")?;
        need(d.iinv_b.len() == 9 * g, "ArtTopo iinv_b")?;
        need(d.ra.len() == d.rb.len() && d.ra.iter().chain(d.rb.iter()).all(|&k| k >= 0 && (k as usize) < g), "ArtTopo ra/rb")?;
        let nr = d.ra.len();
        need(d.a.len() == nr && d.b.len() == nr && d.c.len() == nr, "ArtTopo a/b/c")?;
        need(
            d.a.iter().flatten().chain(d.b.iter().flatten()).chain(d.c.iter().flatten()).chain(d.ext_rows.iter().flatten()).all(|&i| i < nv),
            "ArtTopo 頂点の番号",
        )?;
        let ne = d.ext_e0.len();
        need(d.ext_rows.len() == ne && d.ext_nb.len() == ne, "ArtTopo ext")?;
        let exts = (0..ne).map(|k| artstep::Ext { rows: d.ext_rows[k], nb: d.ext_nb[k], e0: d.ext_e0[k] }).collect();
        let fx = d.fixed.unwrap_or_default();
        need(fx.is_empty() || fx.len() == g, "ArtTopo fixed")?;
        let xf: Vec<f64> = d.xfix.map(|v| v.into_iter().flatten().collect()).unwrap_or_default();
        need(fx.is_empty() || xf.len() == 3 * g, "ArtTopo xfix")?;
        let ims: Vec<f64> = (0..g).map(|k| if !fx.is_empty() && fx[k] { 0.0 } else { d.inv_m[k] }).collect();
        let ibs: Vec<f64> = (0..9 * g).map(|j| if !fx.is_empty() && fx[j / 9] { 0.0 } else { d.iinv_b[j] }).collect();
        let hk = hinge_rows(d.hk.as_deref(), nr)?;
        Ok(ArtTopo {
            at: artstep::ArtTopo {
                g,
                vg: d.vg,
                inv_m: d.inv_m,
                iinv_b: d.iinv_b,
                ra: d.ra,
                rb: d.rb,
                a: d.a.into_iter().flatten().collect(),
                b: d.b.into_iter().flatten().collect(),
                c: d.c.into_iter().flatten().collect(),
                exts,
                hk,
                iters: d.iters,
                max_contacts: d.max_contacts,
                motor_step_x: d.motor_step_x,
                motor_hold_deg: d.motor_hold_deg,
                fixed: fx,
                xfix: xf,
                inv_m_s: ims,
                iinv_b_s: ibs,
            },
        })
    }

    /// 前半の1（力・押し出し・部分ごとに位置を進める）。x (G×3)・r (G×9)：部分の位置と姿勢、vl・vl0：部分の座標での頂点。
    /// 戻り値 (形が変わった頂点, その変化)
    #[allow(clippy::too_many_arguments, clippy::type_complexity)]
    pub fn predict(
        &self, body: &Body, pos: &mut [f64], vel: &mut [f64], prev: &mut [f64], force: &[f64], x: &mut [f64], r: &mut [f64],
        vl: &mut [f64], vl0: &[f64], ext_applied: &mut [f64], ext_want: &[f64], ext_speed: &[f64], planets: &[PlanetCtx],
        scale: f64, h: f64, cav: &[[i64; 6]],
    ) -> Result<(Vec<usize>, Vec<[f64; 3]>), String> {
        let (t, at) = (&body.t, &self.at);
        let nv = 8 * t.nvox;
        let ne = at.exts.len();
        need(
            at.vg.len() == nv && pos.len() == 3 * nv && vel.len() == 3 * nv && prev.len() == 3 * nv && force.len() == 3 * nv
                && vl.len() == 3 * nv && vl0.len() == 3 * nv && x.len() == 3 * at.g && r.len() == 9 * at.g
                && ext_applied.len() == ne && ext_want.len() == ne && ext_speed.len() == ne && cav_ok(cav, t.nvox),
            "art predict",
        )?;
        Ok(artstep::predict(pos, vel, prev, force, t, at, x, r, vl, vl0, ext_applied, ext_want, ext_speed, planets, scale, h, cav, false))
    }

    /// 前半の2（接触を集めて関節と接触を解く）。boxes：MOD の箱との接触
    #[allow(clippy::too_many_arguments)]
    pub fn solve(
        &self, body: &Body, pos: &mut [f64], prev: &[f64], x: &mut [f64], r: &mut [f64], vl: &[f64], applied: &mut [f64],
        want: &[f64], rot_speed: &[f64], planets: &[PlanetCtx], h: f64, boxes: &[BoxContact],
    ) -> Result<ArtSolveOut, String> {
        let (t, at) = (&body.t, &self.at);
        let nv = 8 * t.nvox;
        let nr = at.ra.len();
        need(
            at.vg.len() == nv && pos.len() == 3 * nv && prev.len() == 3 * nv && vl.len() == 3 * nv && x.len() == 3 * at.g
                && r.len() == 9 * at.g && applied.len() == nr && want.len() == nr
                && (rot_speed.len() == nr || rot_speed.len() == 2 * nr) && boxes.iter().all(|b| b.p < nv),
            "art solve",
        )?;
        let (kept, cl, lam) = artstep::solve(pos, prev, t, at, x, r, vl, applied, want, rot_speed, planets, h, boxes);
        Ok(ArtSolveOut {
            cg: kept.iter().map(|c| at.vg[c.p]).collect(),
            cl: cl.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect(),
            cn: kept.iter().map(|c| c.n).collect(),
            lam,
            cp: kept.iter().map(|c| c.p).collect(),
            ci: kept.iter().map(|c| c.ci).collect(),
        })
    }

    /// 後半（部分ごとの剛体の動きに直して速度を求める）。defo：predict の戻り値、cg・cl・cn・lam：solve の戻り値
    #[allow(clippy::too_many_arguments)]
    pub fn end(
        &self, body: &Body, pos: &mut [f64], vel: &mut [f64], prev: &[f64], x: &mut [f64], r: &mut [f64], vl: &[f64],
        defo: &[(usize, [f64; 3])], cg: &[i64], cl: &[[f64; 3]], cn: &[[f64; 3]], lam: &[f64], h: f64,
    ) -> Result<(), String> {
        let (t, at) = (&body.t, &self.at);
        let nv = 8 * t.nvox;
        let nc = cg.len();
        need(
            at.vg.len() == nv && pos.len() == 3 * nv && vel.len() == 3 * nv && prev.len() == 3 * nv && vl.len() == 3 * nv
                && x.len() == 3 * at.g && r.len() == 9 * at.g && defo.iter().all(|d| d.0 < nv) && cl.len() == nc
                && cn.len() == nc && lam.len() == nc && cg.iter().all(|&g| g >= 0 && (g as usize) < at.g),
            "art end",
        )?;
        artstep::end(pos, vel, prev, t, at, x, r, vl, defo, cg, cl.as_flattened(), cn.as_flattened(), lam, h);
        Ok(())
    }
}

/// 構築物1つの当たり判定の点の作り方など（形が変わったら作り直す）
pub struct Proxy {
    pub p: contacts::Proxy,
}

impl Proxy {
    /// n：ボクセル数、indptr/indices/data：重み行列 W（点 × ボクセル、CSR）、inv：点ごとの質量の逆数、
    /// links：結合しているボクセルの組、mass：頂点ごとの質量 (8n)
    #[allow(clippy::too_many_arguments)]
    pub fn new(n: usize, size: f64, indptr: Vec<usize>, indices: Vec<usize>, data: Vec<f64>, inv: Vec<f64>, links: &[[usize; 2]],
               mass: Vec<f64>) -> Result<Self, String> {
        let np = indptr.len().saturating_sub(1);
        need(
            !indptr.is_empty() && np >= n && indptr.windows(2).all(|w| w[0] <= w[1]) && *indptr.last().unwrap() == indices.len()
                && data.len() == indices.len() && indices.iter().all(|&j| j < n) && inv.len() == np && mass.len() == 8 * n,
            "Proxy",
        )?;
        let links: HashSet<(usize, usize)> = links.iter().map(|&[a, b]| if a < b { (a, b) } else { (b, a) }).collect();
        Ok(Proxy { p: contacts::Proxy { n, size, indptr, indices, data, inv, links, mass } })
    }
}

/// 構築物どうしの押し出しに渡す構築物 1つ（pos は書き換える。どちらも 8n 頂点 × 3）
pub struct PushItem<'a> {
    pub proxy: &'a Proxy,
    pub pos: &'a mut [f64],
    pub vel: &'a [f64],
    pub rigid: bool,
    /// アンカーで固定・拡張が動かす物（押されても動かない）
    pub fixed: bool,
}

/// 構築物どうしの押し出し。items の最初の n_active 個が動いている構築物。
/// 戻り値：起きた眠っていた構築物の番号・動いている物と触れているか・速くぶつかった剛体か・剛体の接触点・触れた相手の動き
pub fn push_apart(items: &mut [PushItem<'_>], n_active: usize) -> Result<contacts::Outcome, String> {
    for it in items.iter() {
        need(it.pos.len() == 24 * it.proxy.p.n && it.vel.len() == 24 * it.proxy.p.n, "contacts")?;
    }
    let mut list: Vec<contacts::Item> = items
        .iter_mut()
        .enumerate()
        .map(|(k, it)| contacts::Item { p: &it.proxy.p, pos: &mut *it.pos, vel: it.vel, active: k < n_active, rigid: it.rigid, pts: None, fixed: it.fixed, collect: k < n_active && it.rigid })
        .collect();
    let na = n_active.min(list.len());
    Ok(contacts::solve(&mut list, na))
}

/// 剛体の形に戻して速度を出す（construct._rigid_fit_pos と速度）。local：重心からの頂点の位置（物体座標）、mass：頂点ごと。
/// 戻り値 (R (3×3、行優先), 重心)
pub fn rigid_end(pos: &mut [f64], vel: &mut [f64], prev: &[f64], local: &[f64], mass: &[f64], h: f64) -> Result<([f64; 9], [f64; 3]), String> {
    let nv = mass.len();
    need(pos.len() == 3 * nv && vel.len() == 3 * nv && prev.len() == 3 * nv && local.len() == 3 * nv && nv > 0, "rigid_end")?;
    Ok(body::rigid_end(pos, vel, prev, local, mass, h))
}

/// 非負の最小二乗：a（n × m、行優先）、b (n)。x ≥ 0 で |a x − b| を最小にする x (m)
pub fn nnls(a: &[f64], n: usize, m: usize, b: &[f64]) -> Result<Vec<f64>, String> {
    need(a.len() == n * m && b.len() == n, "nnls")?;
    let am = nalgebra::DMatrix::from_row_slice(n, m, a);
    let bv = nalgebra::DVector::from_column_slice(b);
    let x = body::nnls(&am, &bv, 200).ok_or("nnls: 解けません")?;
    Ok(x.as_slice().to_vec())
}
