//! 1ティックの物理をまとめて進める入り口（world.step のサブステップの繰り返し。中身は tick.rs）。
//!
//! 動いている構築物ごとに TickJobIn（状態の配列は呼ぶ側の物を借りて、その場で書き換える）、眠っている物に SleeperIn、
//! MOD の箱のまとまりに BoxGroupIn を渡す。配列の大きさを全部確かめてから計算する（合わなければ Err で、何も書き換えない）。

use crate::phys::body::PlanetCtx;
use crate::phys::body_api::{need, ArtTopo, Body, Proxy};
use crate::phys::prof;
use crate::phys::tick;

/// 1ティックの結果（進めたサブステップの数・起きた眠っていた物・触れているか（jobs＋sleepers の順）・
/// ブロックごとに戻したいか・ちぎれた物・建物の損傷）
pub use crate::phys::tick::Outcome as TickOut;
/// 建物の損傷の記録：(job, 箱のまとまり, 部分, 速さ, サブステップ)
pub use crate::phys::tick::Hit;

/// 構築物の種類ごとの配列（全部 呼ぶ側が持ち、計算がその場で書き換える）
pub enum TickPartIn<'a> {
    /// ブロックごと（kind 0）
    Soft {
        rest: &'a mut [f64],
        last_r: &'a mut [f64],
        quat: &'a mut [f64],
        /// まとまりの基準の並び（無ければ空）
        crest: &'a mut [f64],
        act_scale: &'a [f64],
        /// 回転ジョイントの角度（nr か 2nr 個）
        angles: Vec<f64>,
    },
    /// 剛体（kind 1）・完全剛体（kind 2、full）
    Rigid {
        full: bool,
        /// 姿勢 (3×3)・重心 (3)。後半ごとに更新
        rb_r: &'a mut [f64],
        rb_x: &'a mut [f64],
        /// 物体座標の慣性 (3×3)・重心からの頂点の位置 (nv×3)
        rb_ib: &'a [f64],
        local: &'a [f64],
    },
    /// 関節つき剛体（kind 3）
    Art {
        topo: &'a ArtTopo,
        x: &'a mut [f64],
        r: &'a mut [f64],
        vl: &'a mut [f64],
        applied: &'a mut [f64],
        ext_applied: &'a mut [f64],
        vl0: &'a [f64],
        want: Vec<f64>,
        rot_speed: Vec<f64>,
        ext_want: Vec<f64>,
        ext_speed: Vec<f64>,
    },
}

impl TickPartIn<'_> {
    /// 0 ブロックごと / 1 剛体 / 2 完全剛体 / 3 関節つき剛体
    pub fn kind(&self) -> i64 {
        match self {
            TickPartIn::Soft { .. } => 0,
            TickPartIn::Rigid { full: false, .. } => 1,
            TickPartIn::Rigid { full: true, .. } => 2,
            TickPartIn::Art { .. } => 3,
        }
    }
}

/// 1 つの構築物の1ティック分の入力
pub struct TickJobIn<'a> {
    pub body: &'a Body,
    pub proxy: &'a Proxy,
    pub pos: &'a mut [f64],
    pub vel: &'a mut [f64],
    pub prev: &'a mut [f64],
    pub force: &'a [f64],
    /// 気密の空洞の浮力の行（水のある惑星のときだけ。無ければ空）
    pub cav: Vec<[i64; 6]>,
    pub part: TickPartIn<'a>,
    /// ブロックごとの計算を並列にするか
    pub parallel: bool,
    /// MOD の箱のまとまりの番号（groups の番号）
    pub boxes: Vec<usize>,
    /// 1サブステップの速さの変化の上限（0 なら無し）
    pub settle_cap: f64,
    /// 当たりを調べない（Construct.no_contact）
    pub no_contact: bool,
}

/// 眠っている物（pos は押されたら書き換える）
pub struct SleeperIn<'a> {
    pub proxy: &'a Proxy,
    pub pos: &'a mut [f64],
    pub vel: &'a [f64],
    pub rigid: bool,
    /// アンカーで固定：押されても戻す
    pub fixed: bool,
    /// 押されたら起きる（拡張が位置を決めている物は起きない）
    pub can_wake: bool,
}

/// MOD の箱のまとまり：中心 c (n×3)・軸 a (n×9)・半分の大きさ e (n×3)・箱ごとの部分の番号 part (n)
pub struct BoxGroupIn<'a> {
    pub c: &'a [f64],
    pub a: &'a [f64],
    pub e: &'a [f64],
    pub part: &'a [i64],
}

/// 1ティックの物理をまとめて進める。planets：PlanetShape::ctx で作った、世界の全部の惑星
#[allow(clippy::too_many_arguments)]
pub fn step_tick(
    jobs: Vec<TickJobIn<'_>>, sleepers: Vec<SleeperIn<'_>>, groups: &[BoxGroupIn<'_>], planets: &[PlanetCtx], scale: f64, h: f64,
    substeps: usize, iters: i64, impact_speed: f64, soft: f64,
) -> Result<TickOut, String> {
    let mut pt = std::time::Instant::now();
    let mut gs = Vec::with_capacity(groups.len());
    for g in groups {
        let n = g.c.len() / 3;
        need(n > 0 && g.c.len() == 3 * n && g.a.len() == 9 * n && g.e.len() == 3 * n && g.part.len() == n, "step_tick 箱")?;
        gs.push(tick::BoxGroup::new(g.c.to_vec(), g.a.to_vec(), g.e.to_vec(), g.part.to_vec()));
    }
    let mut list = Vec::with_capacity(jobs.len());
    for j in jobs {
        need(j.boxes.iter().all(|&g| g < gs.len()), "step_tick boxes")?;
        let t = &j.body.t;
        let nv = 8 * t.nvox;
        if !(j.pos.len() == 3 * nv && j.vel.len() == 3 * nv && j.prev.len() == 3 * nv && j.force.len() == 3 * nv
             && j.cav.iter().flatten().all(|&c| (c >> 7) < t.nvox as i64) && j.proxy.p.n == t.nvox) {
            return Err(format!("step_tick 構築物: 配列の大きさが合いません（pos {} vel {} prev {} force {} 頂点 {} 当たり {}）",
                j.pos.len() / 3, j.vel.len() / 3, j.prev.len() / 3, j.force.len() / 3, nv, j.proxy.p.n));
        }
        let contact_rigid = matches!(j.part, TickPartIn::Rigid { .. });
        let part = match j.part {
            TickPartIn::Soft { rest, last_r, quat, crest, act_scale, angles } => {
                need(rest.len() == 3 * nv && act_scale.len() == 3 * t.nvox && last_r.len() == 9 * t.nvox && quat.len() == 4 * t.nvox
                     && (angles.len() == t.rotors.len() || angles.len() == 2 * t.rotors.len()), "step_tick ブロックごと")?;
                tick::Part::Soft(tick::SoftPart { rest, crest, act_scale, last_r, quat, angles, parallel: j.parallel })
            }
            TickPartIn::Rigid { full, rb_r, rb_x, rb_ib, local } => {
                need(rb_r.len() == 9 && rb_x.len() == 3 && rb_ib.len() == 9 && local.len() == 3 * nv && nv > 0, "step_tick 剛体")?;
                tick::Part::Rigid(tick::RigidPart { full, rb_r, rb_ib, local, rb_x })
            }
            TickPartIn::Art { topo, x, r, vl, applied, ext_applied, vl0, want, rot_speed, ext_want, ext_speed } => {
                let at = &topo.at;
                let (nr, ne) = (at.ra.len(), at.exts.len());
                need(at.vg.len() == nv && x.len() == 3 * at.g && r.len() == 9 * at.g && vl.len() == 3 * nv
                     && vl0.len() == 3 * nv && applied.len() == nr && want.len() == nr && (rot_speed.len() == nr || rot_speed.len() == 2 * nr)
                     && ext_applied.len() == ne && ext_want.len() == ne && ext_speed.len() == ne, "step_tick 関節つき剛体")?;
                tick::Part::Art(tick::ArtPart { at, x, r, vl, vl0, applied, ext_applied, want, rot_speed, ext_want, ext_speed })
            }
        };
        list.push(tick::Job {
            t,
            proxy: &j.proxy.p,
            pos: j.pos,
            vel: j.vel,
            prev: j.prev,
            force: j.force,
            cav: j.cav,
            part,
            boxes: if j.no_contact { Vec::new() } else { j.boxes },
            contact_rigid,
            settle_cap: j.settle_cap,
            no_contact: j.no_contact,
        });
    }
    let mut slist = Vec::with_capacity(sleepers.len());
    for s in sleepers {
        need(s.pos.len() == 24 * s.proxy.p.n && s.vel.len() == 24 * s.proxy.p.n, "step_tick 眠っている物")?;
        slist.push(tick::Sleeper { proxy: &s.proxy.p, pos: s.pos, vel: s.vel, rigid: s.rigid, fixed: s.fixed, can_wake: s.can_wake });
    }
    prof::add(12, &mut pt);
    Ok(tick::run(&mut list, &mut slist, &gs, planets, scale, h, substeps, iters, impact_speed, soft))
}
