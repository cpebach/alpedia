//! 第5・6・8・9章の戦い：見ている方へ向く乗り物（艦・ロボット）と、敵の動き・撃ち合い。
//!
//! 物理ではなく、戦場の座標（[`Deck`]：x 右・y 上・z 前）の中で位置と速度を自分で進め、構築物を `move_with_frame` で運ぶ。
//! 傾かない（上下・前後・左右に動き、左右に首を振るだけ）ので、三人称で見ていて向きを見失わない。
//! ここは「何が起きたか」（[`Ev`]）を返すだけで、セリフと目標は addon.rs が見る。途中の様子は保存しない（読み込むと、その場面の始めから）。

use std::collections::HashSet;

use serde_json::json;

use crate::core::world::World;
use crate::mods::scenario_blocks::{MissileOpt, WeaponsAddon};
use crate::mods::story::space::Deck;
use crate::util::rng::Rng;
use crate::util::v3::{self, madd, sub, V3};

/// この巻のミサイルの印
pub const TAG: &str = "story3";

/// 乗り物の性能
#[derive(Clone, Copy, Debug)]
pub struct Spec {
    /// 前へ・横へ・上下の速さ（m/秒）と、速さの追いつきやすさ・首を振る速さ（1/秒）
    pub speed: [f64; 3],
    pub grip: f64,
    pub turn: f64,
    /// 撃つ間隔（秒）・届く距離・狙いを合わせる角度（度）
    pub cool: f64,
    pub range: f64,
    pub cone: f64,
    /// 砲の位置（乗り物の向きで x 右・y 上・z 前）。順番に撃つ
    pub guns: &'static [V3],
    /// 当たる半径
    pub radius: f64,
}

/// 旗艦アルテミス
pub const ARTEMIS: Spec = Spec { speed: [26.0, 20.0, 14.0], grip: 1.1, turn: 1.3, cool: 0.55, range: 340.0, cone: 9.0,
                                 guns: &[[-2.0, 7.0, 16.0], [2.0, 7.0, 16.0], [-2.0, 7.0, 8.0], [2.0, 7.0, 8.0]], radius: 7.0 };
/// ロボット「シラサギ」
pub const HERON: Spec = Spec { speed: [15.0, 14.0, 9.0], grip: 4.5, turn: 7.0, cool: 0.24, range: 130.0, cone: 10.0,
                               guns: &[[-1.6, 2.4, 1.6], [1.6, 2.4, 1.6]], radius: 1.5 };

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// 無人艦：大きな円を回りながらミサイルを撃つ
    Ship,
    /// 無人機：まわりを飛びながら撃つ
    Drone,
    /// キンギの動きを写した機体：左へ寄ってから 3 発
    Copy,
    /// 動かない砲台
    Gun,
    /// 壊す物（盾の発生器・冷却柱）。撃たない
    Node,
}

#[derive(Clone, Debug)]
pub struct Foe {
    pub id: String,
    pub kind: Kind,
    pub p: V3,
    pub v: V3,
    pub yaw: f64,
    pub hp: i64,
    /// 次に撃ちはじめる時刻
    next: f64,
    /// 撃つ時刻と狙った点（赤く光っている間）。shot：続けて撃つ残り
    aim: Option<(f64, V3, bool)>,
    shots: i64,
    phase: f64,
    /// 守る物（使節船）を狙う
    raid: bool,
    /// 位置 p から見た、構築物の重心（構築物の向きで）
    off: V3,
}

/// 起きたこと
#[derive(Clone, Debug, PartialEq)]
pub enum Ev {
    Kill(Kind),
    /// 自分に当たった
    Hit,
    /// 耐久が無くなって、始めの場所まで下がった
    Down,
    /// 守る物に当たった
    GuardHit,
    GuardDown,
    Charge,
    Lance,
}

/// 大きな艦の艦首砲
#[derive(Clone, Debug)]
struct Lance {
    from: V3,
    next: f64,
    /// 撃つ時刻と、狙った先
    fire: Option<(f64, V3)>,
}

pub struct Battle {
    pub f: Deck,
    pub spec: Spec,
    /// 乗り物の構築物
    pub craft: String,
    pub off: V3,
    pub p: V3,
    pub v: V3,
    pub yaw: f64,
    pub hull: f64,
    start: (V3, f64),
    /// 動ける範囲（最小・最大）
    pub lo: V3,
    pub hi: V3,
    pub foes: Vec<Foe>,
    /// 撃ってよいか・敵が当ててくるか
    pub weapons: bool,
    pub armed: bool,
    /// 守る物の場所と残り（%）
    pub guard: Option<(V3, f64)>,
    lance: Option<Lance>,
    cool: f64,
    gun: usize,
    calm: f64,
    grace: f64,
    piloted: bool,
    rng: Rng,
}

fn rot(a: f64) -> ([f64; 2], [f64; 2]) {
    // 首の向き a の（前・右）を (x, z) で
    ([a.sin(), a.cos()], [a.cos(), -a.sin()])
}
fn wrap(a: f64) -> f64 {
    let t = std::f64::consts::TAU;
    (a + t / 2.0).rem_euclid(t) - t / 2.0
}
pub fn to_world(f: &Deck, p: V3) -> V3 {
    f.point(p[0], p[2], p[1])
}
pub fn to_local(f: &Deck, p: V3) -> V3 {
    dir_local(f, sub(p, f.top))
}
pub fn dir_local(f: &Deck, d: V3) -> V3 {
    [v3::dot(d, f.col(0)), v3::dot(d, f.col(1)), v3::dot(d, f.col(2))]
}
/// 点 q から、線分 a-b までの距離
pub fn seg_dist(q: V3, a: V3, b: V3) -> f64 {
    let ab = sub(b, a);
    let t = (v3::dot(sub(q, a), ab) / v3::norm2(ab).max(1e-9)).clamp(0.0, 1.0);
    v3::dist(q, madd(a, ab, t))
}

impl Foe {
    fn radius(&self) -> f64 {
        match self.kind {
            Kind::Ship => 7.0,
            Kind::Node => 2.5,
            _ => 1.8,
        }
    }
}

impl Battle {
    pub fn new(f: Deck, spec: Spec, craft: String, start: V3, lo: V3, hi: V3, now: f64) -> Battle {
        Battle { f, spec, craft, off: [0.0; 3], p: start, v: [0.0; 3], yaw: 0.0, hull: 100.0, start: (start, 0.0), lo, hi, foes: vec![], weapons: true, armed: true,
                 guard: None, lance: None, cool: 0.0, gun: 0, calm: 0.0, grace: now + 2.0, piloted: false, rng: Rng::new(33) }
    }

    pub fn foe_ids(&self) -> impl Iterator<Item = &String> {
        self.foes.iter().map(|f| &f.id)
    }
    pub fn alive(&self, k: Kind) -> usize {
        self.foes.iter().filter(|f| f.kind == k).count()
    }
    pub fn set_lance(&mut self, from: V3, now: f64) {
        self.lance = Some(Lance { from, next: now + 9.0, fire: None });
    }
    pub fn lance_off(&mut self) {
        self.lance = None;
    }
    pub fn add(&mut self, id: String, kind: Kind, p: V3, hp: i64, off: V3, now: f64) {
        let (phase, wait, raid) = (self.rng.uniform(0.0, 6.28), self.rng.uniform(2.0, 5.0), self.guard.is_some() && self.foes.len() % 2 == 1);
        self.foes.push(Foe { id, kind, p, v: [0.0; 3], yaw: std::f64::consts::PI, hp, next: now + wait, aim: None, shots: 0, phase, raid, off });
    }

    fn pick(&self, from: V3, dir: V3, pts: impl Iterator<Item = (V3, f64)>) -> Option<(usize, f64)> {
        let cone = self.spec.cone.to_radians();
        let mut best: Option<(usize, f64)> = None;
        for (k, (p, r)) in pts.enumerate() {
            let to = sub(p, from);
            let d = v3::norm(to);
            if d > self.spec.range || d < 1e-6 {
                continue;
            }
            let a = (v3::dot(to, dir) / d).clamp(-1.0, 1.0).acos() - (r / d).min(1.0).asin();
            if a < cone && best.map_or(true, |b| a < b.1) {
                best = Some((k, a));
            }
        }
        best
    }

    /// 撃つ：見ている方にいちばん近い敵か、飛んでくるミサイルに当たる
    fn fire(&mut self, wp: &mut WeaponsAddon, dir: V3, t: f64, out: &mut Vec<Ev>) {
        self.cool = self.spec.cool;
        let g = self.spec.guns[self.gun % self.spec.guns.len()];
        self.gun += 1;
        let (fw, rt) = rot(self.yaw);
        let from = [self.p[0] + rt[0] * g[0] + fw[0] * g[2], self.p[1] + g[1], self.p[2] + rt[1] * g[0] + fw[1] * g[2]];
        let foe = self.pick(from, dir, self.foes.iter().map(|f| (f.p, f.radius())));
        let ms: Vec<(usize, V3)> = wp.missiles.iter().enumerate().filter(|(_, m)| m.tag.as_str() == Some(TAG)).map(|(k, m)| (k, to_local(&self.f, m.p))).collect();
        let mis = self.pick(from, dir, ms.iter().map(|(_, p)| (*p, 2.0)));
        let a = to_world(&self.f, from);
        let end = match (foe, mis) {
            (f, Some((k, am))) if f.map_or(true, |x| am < x.1) => {
                let m = wp.missiles.remove(ms[k].0);
                wp.effects.push(("boom".into(), m.p, None, t));
                m.p
            }
            (Some((k, _)), _) => {
                let p = to_world(&self.f, self.foes[k].p);
                wp.effects.push(("boom".into(), p, None, t));
                self.foes[k].hp -= 1;
                if self.foes[k].hp <= 0 {
                    let f = self.foes.remove(k);
                    wp.effects.push((if f.kind == Kind::Ship { "blast" } else { "burst" }.into(), p, None, t));
                    out.push(Ev::Kill(f.kind));
                }
                p
            }
            _ => madd(a, sub(to_world(&self.f, madd(from, dir, self.spec.range)), a), 1.0),
        };
        wp.effects.push((if self.spec.radius > 3.0 { "lance" } else { "beam" }.into(), a, Some(end), t));
    }

    fn hurt(&mut self, n: f64, t: f64, out: &mut Vec<Ev>) {
        if t < self.grace {
            return;
        }
        self.hull -= n;
        self.calm = t;
        out.push(Ev::Hit);
        if self.hull <= 0.0 {
            self.hull = 100.0;
            self.p = self.start.0;
            self.v = [0.0; 3];
            self.grace = t + 4.0;
            out.push(Ev::Down);
        }
    }
    /// ミサイルが自分に当たった
    pub fn missile_hit(&mut self, t: f64) -> Vec<Ev> {
        let mut out = vec![];
        self.hurt(7.0, t, &mut out);
        out
    }

    /// 1 ティック進める。keys：押しているキー（座っていなければ None）、look：見ている向き（ワールド）
    pub fn tick(&mut self, w: &mut World, dt: f64, keys: Option<&HashSet<String>>, look: V3) -> Vec<Ev> {
        let mut out = vec![];
        let t = w.time;
        let dir = v3::unit_or(dir_local(&self.f, look), [0.0, 0.0, 1.0]);
        self.piloted = keys.is_some();
        // --- 自分
        let on = |k: &str| keys.map_or(0.0, |s| if s.contains(k) { 1.0 } else { 0.0 });
        if keys.is_some() && dir[0].hypot(dir[2]) > 0.05 {
            let d = wrap(dir[0].atan2(dir[2]) - self.yaw);
            self.yaw = wrap(self.yaw + d * (self.spec.turn * dt).min(1.0));
        }
        let (fw, rt) = rot(self.yaw);
        let (a, b, c) = ((on("w") - on("s")) * self.spec.speed[0], (on("d") - on("a")) * self.spec.speed[1], (on("space") - on("left shift")) * self.spec.speed[2]);
        let want = [fw[0] * a + rt[0] * b, c, fw[1] * a + rt[1] * b];
        let g = (self.spec.grip * dt).min(1.0);
        for i in 0..3 {
            self.v[i] += (want[i] - self.v[i]) * g;
            self.p[i] += self.v[i] * dt;
            if self.p[i] < self.lo[i] || self.p[i] > self.hi[i] {
                self.p[i] = self.p[i].clamp(self.lo[i], self.hi[i]);
                self.v[i] = 0.0;
            }
        }
        if t - self.calm > 6.0 {
            self.hull = (self.hull + 4.0 * dt).min(100.0);
        }
        self.cool -= dt;
        let Some(mut wp) = w.addon::<WeaponsAddon>("weapons") else { return out };
        if self.weapons && self.cool <= 0.0 && on("q") > 0.0 {
            self.fire(&mut wp, dir, t, &mut out);
        }
        // --- 敵
        let n = self.foes.len();
        for k in 0..n {
            self.foe_move(k, t, dt);
            self.foe_fire(&mut wp, k, t, &mut out);
        }
        self.lance_tick(&mut wp, t, &mut out);
        drop(wp);
        self.carry(w);
        out
    }

    fn foe_move(&mut self, k: usize, t: f64, dt: f64) {
        let me = self.p;
        let guard = self.guard.map(|g| g.0);
        let (lo, hi) = (self.lo, self.hi);
        let f = &mut self.foes[k];
        let (goal, vmax, face): (V3, f64, Option<V3>) = match f.kind {
            Kind::Gun | Kind::Node => {
                f.yaw += if f.kind == Kind::Node { dt * 0.8 } else { 0.0 };
                if f.kind == Kind::Gun {
                    f.yaw = (me[0] - f.p[0]).atan2(me[2] - f.p[2]);
                }
                return;
            }
            Kind::Ship => {
                let a = f.phase + t * 0.055 * if f.phase > 3.1 { 1.0 } else { -1.0 };
                let r = 95.0 + 26.0 * (f.phase * 2.0).sin();
                ([a.sin() * r * 1.4, 14.0 + 26.0 * (f.phase * 3.0 + t * 0.06).sin(), 30.0 + a.cos() * r], 13.0, None)
            }
            Kind::Drone => {
                let c = if f.raid { guard.unwrap_or(me) } else { me };
                let a = f.phase + t * 0.45 * if f.phase > 3.1 { 1.0 } else { -1.0 };
                ([c[0] + a.sin() * 24.0, (c[1] + 7.0 + 5.0 * (t * 0.9 + f.phase).sin()).max(3.0), c[2] + a.cos() * 24.0], 12.0, Some(c))
            }
            Kind::Copy => {
                // 撃つ前に左（自分の左）へ寄る
                let a = f.phase + t * 0.25;
                let lean = if f.aim.is_some() || f.next - t < 0.9 { 9.0 } else { 0.0 };
                let (_, r) = rot(f.yaw);
                ([me[0] + a.sin() * 20.0 - r[0] * lean, (me[1] + 2.5 * (t * 1.3).sin()).max(0.3), me[2] + a.cos() * 20.0 - r[1] * lean], 17.0, Some(me))
            }
        };
        let to = sub(goal, f.p);
        let l = v3::norm(to);
        let want = if l > 1e-6 { v3::scl(to, vmax.min(l * 1.2) / l) } else { [0.0; 3] };
        let g = (1.6 * dt).min(1.0);
        for i in 0..3 {
            f.v[i] += (want[i] - f.v[i]) * g;
            f.p[i] += f.v[i] * dt;
        }
        if f.kind != Kind::Ship {
            for i in 0..3 {
                f.p[i] = f.p[i].clamp(lo[i], hi[i]);
            }
        }
        let d = face.map_or(f.v, |c| sub(c, f.p));
        if d[0].hypot(d[2]) > 0.3 {
            let da = wrap(d[0].atan2(d[2]) - f.yaw);
            f.yaw = wrap(f.yaw + da * (2.5 * dt).min(1.0));
        }
    }

    fn foe_fire(&mut self, wp: &mut WeaponsAddon, k: usize, t: f64, out: &mut Vec<Ev>) {
        let (me, guard) = (self.p, self.guard.map(|g| g.0));
        let wait = self.rng.uniform(0.0, 1.0);
        let armed = self.armed;
        let up = if self.spec.radius > 3.0 { 4.0 } else { 1.6 };
        let aim_at = [me[0], me[1] + up, me[2]];
        let f = &mut self.foes[k];
        let from = [f.p[0], f.p[1] + if f.kind == Kind::Gun { 1.0 } else { 0.0 }, f.p[2]];
        let world = to_world(&self.f, from);
        if f.kind == Kind::Node || !self.piloted {
            return; // 席を離れている間は撃たれない
        }
        if f.kind == Kind::Ship {
            if t < f.next || t < self.grace || v3::dist(from, me) > 320.0 {
                return;
            }
            f.next = t + 5.0 + 5.0 * wait;
            if !armed {
                // まだ当てる気がない：鼻先をかすめる
                let side = madd(aim_at, [14.0, 9.0, 0.0], if wait > 0.5 { 1.0 } else { -1.0 });
                wp.effects.push(("lance_e".into(), world, Some(to_world(&self.f, madd(side, sub(side, from), 0.6))), t));
                return;
            }
            let (q, v) = (to_world(&self.f, madd(from, [0.0, 1.0, 0.0], 6.0)), v3::scl(self.f.col(1), 14.0));
            if wp.missiles.iter().filter(|m| m.tag.as_str() == Some(TAG)).count() < 10 {
                wp.spawn_missile(t, q, v, MissileOpt { target: Some(self.craft.clone()), owner: Some(f.id.clone()), speed: Some(38.0), turn: 0.75, life: 11.0,
                                                       blast: 0.0, tag: json!(TAG), ..Default::default() });
            }
            return;
        }
        // 無人機・砲台：赤く光って、一拍おいて、光ったときに居た所を撃つ
        let reach = if f.kind == Kind::Gun { 120.0 } else { 90.0 };
        match f.aim {
            None => {
                if t < f.next || t < self.grace || v3::dist(from, me) > reach {
                    return;
                }
                let at_guard = f.raid && guard.is_some();
                let tgt = if at_guard { guard.unwrap_or(aim_at) } else { aim_at };
                f.aim = Some((t + if f.shots > 0 { 0.38 } else { 0.75 }, tgt, at_guard));
                wp.effects.push(("charge".into(), world, None, t));
            }
            Some((due, tgt, at_guard)) => {
                if t < due {
                    return;
                }
                f.aim = None;
                if f.kind == Kind::Copy && f.shots == 0 {
                    f.shots = 3;
                }
                f.shots = (f.shots - 1).max(0);
                f.next = if f.shots > 0 { t } else { t + 1.6 + 2.2 * wait };
                let end = madd(tgt, sub(tgt, from), 0.5);
                wp.effects.push(("beam_e".into(), world, Some(to_world(&self.f, if at_guard { tgt } else { end })), t));
                if at_guard {
                    wp.effects.push(("boom".into(), to_world(&self.f, tgt), None, t));
                    self.guard_hit(out);
                } else if seg_dist(aim_at, from, end) < self.spec.radius {
                    wp.effects.push(("boom".into(), to_world(&self.f, aim_at), None, t));
                    self.hurt(9.0, t, out);
                }
            }
        }
    }

    fn guard_hit(&mut self, out: &mut Vec<Ev>) {
        let Some(g) = self.guard.as_mut() else { return };
        g.1 -= 4.0;
        out.push(Ev::GuardHit);
        if g.1 <= 0.0 {
            g.1 = 60.0;
            out.push(Ev::GuardDown);
        }
    }

    /// 艦首砲：2.6 秒のあいだ細い線で知らせてから、太い光
    fn lance_tick(&mut self, wp: &mut WeaponsAddon, t: f64, out: &mut Vec<Ev>) {
        let me = [self.p[0], self.p[1] + 4.0, self.p[2]];
        let Some(l) = self.lance.as_mut() else { return };
        let a = to_world(&self.f, l.from);
        match l.fire {
            None if t >= l.next => {
                l.fire = Some((t + 2.6, madd(l.from, sub(me, l.from), 1.8)));
                out.push(Ev::Charge);
            }
            None => {}
            Some((due, end)) => {
                let e = to_world(&self.f, end);
                if t < due {
                    if wp.effects.iter().rev().take(20).all(|x| x.0 != "warn" || t - x.3 > 0.2) {
                        wp.effects.push(("warn".into(), a, Some(e), t));
                    }
                    return;
                }
                wp.effects.push(("lance_big".into(), a, Some(e), t));
                let from = l.from;
                l.fire = None;
                l.next = t + 8.0;
                out.push(Ev::Lance);
                if seg_dist(me, from, end) < 11.0 {
                    self.hurt(30.0, t, out);
                }
            }
        }
    }

    /// 構築物を今の位置へ（動かす基準は重心）
    fn carry(&self, w: &mut World) {
        let fv = |v: V3| v3::mv(&self.f.r, v);
        if let Some(c) = w.constructs.get_mut(&self.craft) {
            let r = self.f.frame(-self.yaw.to_degrees());
            c.move_with_frame(r, v3::add(to_world(&self.f, self.p), v3::mv(&r, self.off)), fv(self.v), [0.0; 3]);
        }
        for f in &self.foes {
            if let Some(c) = w.constructs.get_mut(&f.id) {
                let r = self.f.frame(-f.yaw.to_degrees());
                c.move_with_frame(r, v3::add(to_world(&self.f, f.p), v3::mv(&r, f.off)), fv(f.v), [0.0; 3]);
            }
        }
    }
}
