//! ワールド：1 ティック（step）・物理のまとめ・自動削除・拡張の呼び出し。担当：ワールド。

use std::collections::{HashMap, HashSet};

use super::{NetRole, World};
use crate::core::construct::modes::ModeEnv;
use crate::core::construct::tick::{apply_tick_hits, BoxGroups};
use crate::core::construct::{Construct, Mode, CONTACT_SOFT, IMPACT_SPEED};
use crate::core::player::Player;
use crate::phys::{PlanetCtx, PushItem};
use crate::util::v3::{self, V3};
use crate::util::{Val, ValExt};

/// まとめて進めた物理の結果：(進めたサブステップの数, 起きた物, ちぎれた構築物)
type NativeOut = (usize, Vec<String>, HashSet<String>);

/// ids の順に、map の中の構築物を借りる（無い物は飛ばす）
fn borrow_in_order<'a>(map: &'a mut indexmap::IndexMap<String, Construct>, ids: &[String]) -> Vec<(String, &'a mut Construct)> {
    let rank: HashMap<&String, usize> = ids.iter().enumerate().map(|(k, id)| (id, k)).collect();
    let mut v: Vec<(usize, String, &'a mut Construct)> =
        map.iter_mut().filter_map(|(id, c)| rank.get(id).map(|&k| (k, id.clone(), c))).collect();
    v.sort_by_key(|x| x.0);
    v.into_iter().map(|x| (x.1, x.2)).collect()
}

impl World {
    /// 1 ティック進める。mv：地表に沿った歩く向き（世界座標）、jump：跳ぶ、thrust_dir：ジェットパックの向き
    pub fn step(&mut self, dt: f64, mv: V3, jump: bool, thrust_dir: V3) {
        self.time += dt;
        self.orbit_tick(true); // 公転（影響圏の中の物も一緒に動かす）
        let time = self.time;
        let mut seats: HashMap<String, HashSet<String>> = HashMap::new();
        for k in 0..self.players.len() {
            if let Some((cid, _)) = &self.players[k].seated {
                seats.entry(cid.clone()).or_default().extend(self.player_keys(k).iter().cloned());
            }
        }
        // 構築物の外側の球（問い合わせで使い回す）。全部の作り直しは 0.25 秒ごと
        if time - self.cache.bnd_t.unwrap_or(-1.0) >= 0.25 {
            self.cache.bnd_t = Some(time);
            self.cache.bnd = None;
        }
        // 機能処理の距離より遠い物は、機器・プログラム・物理を止める（遠いかどうかは 0.25 秒ごとに見直す）
        if time - self.cache.far_t.unwrap_or(-1.0) >= 0.25 || self.cache.far_n != Some(self.constructs.len()) {
            self.cache.far_t = Some(time);
            self.cache.far_n = Some(self.constructs.len());
            self.cache.far = self.far_ids();
        }
        let far = self.cache.far.clone();
        // 機器・プログラム
        let ids: Vec<String> = self.constructs.keys().cloned().collect();
        for cid in &ids {
            if far.contains(cid) {
                continue;
            }
            let air = match self.constructs.get(cid) {
                Some(c) if !c.pos.is_empty() => self.air_at(c.pos[0]), // ジェット用の空気の濃さ
                Some(_) => 0.0,
                None => continue,
            };
            let c = self.constructs.get_mut(cid).unwrap();
            let dirty = c.dirty;
            if (!c.has_devices() || c.is_quiet(false)) && !dirty {
                // 機器の無い物・固定されていて毎ティック処理する機器の無い物は機器・プログラムの処理を飛ばす
                c.clear_force();
                continue;
            }
            let mut cdt = dt;
            if !dirty && !seats.contains_key(cid) && c.is_quiet(true) {
                // 明かりだけの固定された建物：0.25 秒ごとにまとめて（点いているか・電気の消費）
                c.clear_force();
                c.slow_dt += dt;
                if c.slow_dt < 0.25 {
                    continue;
                }
                cdt = c.slow_dt;
                c.slow_dt = 0.0;
            }
            // 太陽光パネルの日の当たり方（発電する機器のある物だけ調べる）
            let sun = match self.constructs.get(cid) {
                Some(c) if !crate::core::devices::dev_ids(c, "generator").is_empty() => self.sunshine(c.pos[0]),
                _ => 1.0,
            };
            let Some(c) = self.constructs.get_mut(cid) else { continue };
            crate::core::devices::dev_update(c, cdt, air, sun);
            self.fire_decouplers(cid); // 切り離し（多段式）
            if let Some(c) = self.constructs.get_mut(cid) {
                let notes = std::mem::take(&mut c.notes);
                for m in notes {
                    self.message(&m);
                }
            }
            crate::script::ScriptRunner::tick(self, cid, cdt);
        }
        let actor = self.actor.min(self.players.len() - 1);
        Player::update(self, actor, dt, mv, jump, thrust_dir);
        for k in 0..self.players.len() {
            if k == 0 || k == actor {
                continue;
            }
            // 参加者の体は参加者の PC が動かす。ジェットパックの燃料と体重だけここで
            if self.players[k].flying && self.players[k].jetpack {
                let td = self.players[k].thrust;
                self.as_player(k, |w| w.jetpack(k, dt, td));
            }
            let Some((cid, cell)) = self.players[k].stand.clone() else { continue };
            let p = &self.players[k];
            let gn = v3::norm(self.gravity(p.pos));
            let add = v3::scl(p.up, -p.mass * gn / 8.0);
            if let Some(c) = self.constructs.get_mut(&cid) {
                if let Some(&i) = c.index.get(&cell) {
                    for q in 8 * i..(8 * i + 8).min(c.force.len()) {
                        c.force[q] = v3::add(c.force[q], add);
                    }
                }
            }
        }
        let substeps = self.substeps.max(1);
        let h = dt / substeps as f64;
        // 拡張（軌道上の街など）が位置を決める構築物は、物理計算しない
        let mut anchored: HashSet<String> = HashSet::new();
        self.each_addon(|a, w| anchored.extend(a.before_physics(w, dt)));
        self.visit_tick(dt); // マップ：訪れた場所（A-27）
        let mut moved: Vec<String> = anchored.iter().filter(|k| self.constructs.contains_key(*k)).cloned().collect();
        // 機能処理の距離より遠い物は止めておく（当たり判定の相手にはなる）。レールに乗っている物は軌道だけ進める
        for cid in &far {
            if let Some(c) = self.constructs.get(cid) {
                if c.mode != Mode::Rails {
                    anchored.insert(cid.clone());
                }
            }
        }
        // 分ける：動く物・眠っている物・レールの物
        let mut cons: Vec<String> = vec![];
        let mut sleeping: Vec<String> = vec![];
        let mut map = std::mem::take(&mut self.constructs);
        let ph = self.phys_cfg().clone();
        let planets_ctx: Vec<PlanetCtx> = self.planets.iter().map(|p| p.ctx()).collect();
        let gs = self.gscale();
        let pdist = |x: V3| self.player_distance(x);
        let alt = |x: V3| self.nearest_planet(x).map(|i| self.planets[i].sdf(&[x])[0]);
        let env = ModeEnv {
            full_rigid: self.settings.get("full_rigid").map_or(false, crate::util::val::truthy),
            rigid_enabled: ph.b("rigid_enabled", true),
            rails_enabled: ph.b("rails_enabled", true),
            rails_distance: ph.f("rails_distance", 400.0),
            player_distance: &pdist,
            altitude: &alt,
        };
        for (cid, c) in map.iter_mut() {
            if c.n() == 0 {
                continue;
            }
            if anchored.contains(cid) {
                sleeping.push(cid.clone());
                continue;
            }
            if c.mode == Mode::Rigid && c.anchored() && !c.actuator_busy() {
                // アンカーで固定されて止まっている物（建物など）：物理計算しない（ほかの物には当たる）
                c.phys.touch_moving = false;
                anchored.insert(cid.clone());
                c.settle_vel();
                sleeping.push(cid.clone());
                continue;
            }
            if c.asleep && c.force_nonzero() {
                c.wake(false);
            }
            c.phys.touch_moving = false;
            c.update_mode(dt, &env); // 軽量化：剛体化・レール（遠方）の切り替え
            if c.is_static() {
                // アンカーで固定（アクチュエーターが止まっている間）
                anchored.insert(cid.clone());
                c.settle_vel();
                sleeping.push(cid.clone());
            } else if c.asleep {
                sleeping.push(cid.clone());
            } else if c.mode == Mode::Rails {
                // レールに乗っている構築物は重心の軌道だけを進める
                c.rails_step(dt, &planets_ctx, gs, 4);
                moved.push(cid.clone());
            } else {
                cons.push(cid.clone());
            }
        }
        self.constructs = map;
        for cid in &cons {
            self.prep_ext(cid, dt);
        }
        sleeping = self.sleeping_near(&cons, sleeping, dt);
        let mut broken: HashSet<String> = HashSet::new();
        let mut fixed: HashMap<String, Vec<V3>> = HashMap::new();
        for cid in &sleeping {
            if let Some(c) = self.constructs.get(cid) {
                if c.is_static() {
                    // アンカーで固定：押されても戻す
                    fixed.insert(cid.clone(), c.pos.clone());
                }
            }
        }
        let settle_acc = self.phys_cfg().f("merge_settle_acc", 30.0);
        let mut done = 0usize;
        if let Some((d, woke, br)) = self.native_tick(&cons, &sleeping, h, &anchored, settle_acc, &fixed) {
            // Rust でまとめて進めた（途中で止まったら、残りはここで 1 サブステップずつ）
            done = d;
            broken.extend(br);
            if !woke.is_empty() {
                self.wake_in(&woke, dt);
                cons.extend(woke);
                sleeping = self.still_sleeping(sleeping, &anchored);
            }
        }
        let mut one_step = vec![];
        if done > 0 && done < substeps {
            // 当たりを調べない関節の物（レールの上の電車）は、ティック分まとめて進めてある（残りのサブステップでは進めない。A-55）
            let (skip, keep): (Vec<String>, Vec<String>) = cons.into_iter().partition(|id| {
                self.constructs.get(id).map_or(false, |c| c.no_contact && c.mode == Mode::Art)
            });
            one_step = skip;
            cons = keep;
        }
        for _ in done..substeps {
            self.substep_fallback(&mut cons, &mut sleeping, &anchored, &fixed, &mut broken, h, settle_acc, dt);
        }
        cons.extend(one_step);
        for cid in &cons {
            if let Some(c) = self.constructs.get_mut(cid) {
                c.update_sleep(dt, 0.05, 1.0);
                if c.settle > 0.0 {
                    c.settle = (c.settle - dt).max(0.0);
                }
            }
        }
        let mut cm = cons.clone();
        cm.extend(moved);
        self.patch_bounds(&cm, !broken.is_empty());
        self.each_addon(|a, w| a.after_physics(w, &cons));
        for cid in &cons {
            if let Some(c) = self.constructs.get_mut(cid) {
                c.ext_events.clear();
            }
        }
        let mut broken: Vec<String> = broken.into_iter().collect();
        broken.sort();
        for cid in broken {
            let Some(c) = self.constructs.get_mut(&cid) else { continue };
            let parts = c.split();
            let name = c.name.clone();
            let n = parts.len();
            for p in parts {
                self.add_part(&cid, p);
            }
            if n > 0 {
                log::info!(target: "world", "構築物 {name} が {} 個に分離", n + 1);
            }
        }
        self.constructs.retain(|_, c| c.n() > 0);
        self.cache.rebond_t += dt;
        if self.cache.rebond_t > 0.25 {
            self.cache.rebond_t = 0.0;
            for c in self.constructs.values_mut() {
                c.try_rebond();
            }
        }
        for pl in &mut self.planets {
            pl.update_water(dt); // 掘った穴に水が満ちる（水のある惑星）
        }
        self.cache.cleanup_t += dt;
        let every = self.settings.get("cleanup").map_or(5.0, |c| c.f("check_interval", 5.0));
        if self.cache.cleanup_t >= every {
            let e = self.cache.cleanup_t;
            self.cleanup(e);
            self.cache.cleanup_t = 0.0;
        }
    }

    /// このティックで当たりそうな、拡張の当たり判定の箱を集めておく
    pub fn prep_ext(&mut self, cid: &str, dt: f64) {
        let Some(c) = self.constructs.get_mut(cid) else { return };
        c.ext_events.clear();
        c.ext_colliders.clear();
        if self.addons.is_empty() || c.pos.is_empty() {
            return;
        }
        let vmax = c.vel.iter().flat_map(|v| v.iter()).fold(0.0f64, |a, b| a.max(b.abs()));
        let sp = vmax * dt + c.size * 2.0;
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for p in &c.pos {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        let mut cols = vec![];
        for a in self.addons.clone() {
            if let Ok(mut a) = a.try_borrow_mut() {
                cols.extend(a.colliders(self, lo, hi, sp));
            }
        }
        if let Some(c) = self.constructs.get_mut(cid) {
            c.ext_colliders = cols;
        }
    }

    /// 起きた物：前の位置をそろえて、拡張の箱を集める
    fn wake_in(&mut self, woke: &[String], dt: f64) {
        for cid in woke {
            if let Some(c) = self.constructs.get_mut(cid) {
                c.wake(false);
                c.phys.prev = c.pos.clone();
            }
            self.prep_ext(cid, dt);
        }
    }

    fn still_sleeping(&self, sleeping: Vec<String>, anchored: &HashSet<String>) -> Vec<String> {
        sleeping.into_iter().filter(|id| anchored.contains(id) || self.constructs.get(id).map_or(false, |c| c.asleep)).collect()
    }

    /// 1 ティックの物理（サブステップの繰り返し）を Rust でまとめて進める。
    /// まとめて進められないとき（動いている街に触れうる物がある・物理の形がまだ無い）は None
    fn native_tick(&mut self, cons: &[String], sleeping: &[String], h: f64, anchored: &HashSet<String>, settle_acc: f64,
                   fixed: &HashMap<String, Vec<V3>>) -> Option<NativeOut> {
        if cons.is_empty() {
            return None;
        }
        let planets: Vec<PlanetCtx> = self.planets.iter().map(|p| p.ctx()).collect();
        let substeps = self.substeps.max(1);
        let iters = self.iters as i64;
        let gs = self.gscale();
        let mut map = std::mem::take(&mut self.constructs);
        let mut groups = BoxGroups::default();
        let mut job_ids: Vec<String> = vec![];
        let mut sl_ids: Vec<String> = vec![];
        let res = {
            // 動く物は cons の順、眠っている物は sleeping の順（元と同じ並び）
            let mut all: Vec<String> = cons.to_vec();
            all.extend(sleeping.iter().cloned());
            let mut list = borrow_in_order(&mut map, &all);
            let nc = cons.len();
            let mut jobs = vec![];
            let mut sl = vec![];
            let mut ok = true;
            for (k, (cid, c)) in list.iter_mut().enumerate() {
                let rank = all.iter().position(|x| x == cid).unwrap_or(k);
                if rank < nc {
                    let cap = if c.settle > 0.0 && c.vel.len() == c.pos.len() { settle_acc * h } else { 0.0 };
                    match c.tick_job(&mut groups, &planets) {
                        Some(mut j) => {
                            j.settle_cap = cap;
                            jobs.push(j);
                            job_ids.push(cid.clone());
                        }
                        None => {
                            ok = false;
                            break;
                        }
                    }
                } else {
                    let fx = fixed.contains_key(cid.as_str());
                    if let Some(s) = c.sleeper_in(fx, !anchored.contains(cid.as_str())) {
                        sl.push(s);
                        sl_ids.push(cid.clone());
                    }
                }
            }
            if !ok {
                None
            } else {
                let gl = groups.inputs();
                match crate::phys::step_tick(jobs, sl, &gl, &planets, gs, h, substeps, iters, IMPACT_SPEED, CONTACT_SOFT) {
                    Ok(o) => Some(o),
                    Err(e) => {
                        log::error!(target: "world", "物理のまとめた計算に失敗: {e}");
                        None
                    }
                }
            }
        };
        let Some(out) = res else {
            self.constructs = map;
            return None;
        };
        let nj = job_ids.len();
        {
            let all: Vec<String> = job_ids.iter().chain(sl_ids.iter()).cloned().collect();
            let mut list = borrow_in_order(&mut map, &all);
            for (k, (_, c)) in list.iter_mut().enumerate() {
                if out.touch.get(k).copied().unwrap_or(false) {
                    c.phys.touch_moving = true;
                }
                if out.want_soft.get(k).copied().unwrap_or(false) {
                    c.phys.want_soft = true;
                }
            }
            let mut jobs: Vec<&mut Construct> = list.into_iter().take(nj).map(|x| x.1).collect();
            apply_tick_hits(&mut jobs, &groups, &out.hits);
        }
        let mut broke = HashSet::new();
        for (k, joints, rotors) in &out.broken {
            if let Some(id) = job_ids.get(*k) {
                if let Some(c) = map.get_mut(id) {
                    c.tick_broken(joints, rotors);
                }
                broke.insert(id.clone());
            }
        }
        for id in &job_ids {
            if let Some(c) = map.get_mut(id) {
                c.tick_done();
            }
        }
        self.constructs = map;
        let woke = out.woke.iter().filter_map(|&q| sl_ids.get(q).cloned()).collect();
        Some((out.done, woke, broke))
    }

    /// まとめて進められないとき：1 サブステップ（前半・構築物どうしの押し出し・後半）
    #[allow(clippy::too_many_arguments)]
    fn substep_fallback(&mut self, cons: &mut Vec<String>, sleeping: &mut Vec<String>, anchored: &HashSet<String>,
                        fixed: &HashMap<String, Vec<V3>>, broken: &mut HashSet<String>, h: f64, settle_acc: f64, dt: f64) {
        let planets: Vec<PlanetCtx> = if cons.is_empty() { vec![] } else { self.planets.iter().map(|p| p.ctx()).collect() };
        let gs = self.gscale();
        let iters = self.iters;
        // 結合した直後の物：速さの変化をおさえる
        let mut settling: Vec<(String, Vec<V3>, Option<(V3, V3)>)> = vec![];
        for cid in cons.iter() {
            let Some(c) = self.constructs.get_mut(cid) else { continue };
            if c.settle > 0.0 && c.vel.len() == c.pos.len() {
                settling.push((cid.clone(), c.vel.clone(), c.phys.rb.as_ref().map(|r| (r.v, r.w))));
            }
            if let Err(e) = c.substep_begin(h, iters, &planets, gs) {
                log::error!(target: "world", "物理の計算に失敗（{}）: {e}", c.name);
            }
        }
        // 構築物どうしの押し出し
        let mut wk = vec![];
        if !cons.is_empty() {
            let mut map = std::mem::take(&mut self.constructs);
            let order: Vec<String> = cons.iter().chain(sleeping.iter()).cloned().collect();
            let nc = cons.len();
            let mut ids: Vec<String> = vec![];
            let mut na = 0;
            let r = {
                let mut list: Vec<PushItem> = vec![];
                for (cid, c) in borrow_in_order(&mut map, &order) {
                    let active = order.iter().position(|x| *x == cid).map_or(false, |k| k < nc);
                    if let Some(mut it) = c.push_item() {
                        it.fixed = anchored.contains(&cid);
                        if active {
                            na += 1;
                        }
                        list.push(it);
                        ids.push(cid);
                    }
                }
                crate::phys::push_apart(&mut list, na)
            };
            if let Ok(crate::phys::PushOut { woke, touch, want_soft: want, push, with }) = r {
                for (k, id) in ids.iter().enumerate() {
                    if let Some(c) = map.get_mut(id) {
                        if k < na {
                            c.pushed(&push[k], with[k], h);
                        }
                        if touch.get(k) == Some(&true) {
                            c.phys.touch_moving = true;
                        }
                        if want.get(k) == Some(&true) {
                            c.phys.want_soft = true;
                        }
                    }
                }
                for q in woke {
                    if let Some(id) = ids.get(q) {
                        if q >= na && !anchored.contains(id) {
                            wk.push(id.clone());
                        }
                    }
                }
            }
            self.constructs = map;
        }
        for (cid, p0) in fixed {
            if let Some(c) = self.constructs.get_mut(cid) {
                if c.pos.len() == p0.len() {
                    c.pos.copy_from_slice(p0);
                }
            }
        }
        for cid in cons.iter() {
            if let Some(c) = self.constructs.get_mut(cid) {
                match c.substep_end(h) {
                    Ok(true) => {
                        broken.insert(cid.clone());
                    }
                    Ok(false) => {}
                    Err(e) => log::error!(target: "world", "物理の計算に失敗（{}）: {e}", c.name),
                }
            }
        }
        for (cid, v0, rb0) in &settling {
            if let Some(c) = self.constructs.get_mut(cid) {
                limit_dv(c, v0, *rb0, settle_acc * h);
            }
        }
        if !wk.is_empty() {
            self.wake_in(&wk, dt);
            cons.extend(wk);
            *sleeping = self.still_sleeping(std::mem::take(sleeping), anchored);
        }
    }

    /// 遠くに置きっぱなしの小さな物を消す（座っている物・アンカーで固定した建物は消さない）
    pub fn cleanup(&mut self, elapsed: f64) {
        let cl = self.settings.get("cleanup").cloned().unwrap_or(Val::Null);
        if !cl.b("enabled", true) {
            return;
        }
        let dist = cl.f("distance", 1500.0);
        let maxv = cl.i("max_vertices", 400).max(0) as usize;
        let secs = cl.f("seconds", 60.0);
        let ids: Vec<String> = self.constructs.keys().cloned().collect();
        for cid in ids {
            let seated = self.seated_in(&cid);
            let d = self.construct_distance(&cid);
            let c = self.constructs.get_mut(&cid).unwrap();
            if seated || c.anchored() {
                c.far_time = 0.0;
                continue;
            }
            if d > dist && !c.powered && c.n_vert() <= maxv {
                c.far_time += elapsed;
                if c.far_time >= secs {
                    log::info!(target: "world", "自動削除: {}（頂点 {}, 距離 {d:.0} m）", c.name, c.n_vert());
                    self.constructs.shift_remove(&cid);
                }
            } else {
                c.far_time = 0.0;
            }
        }
    }

    // ------------------------------------------------------------------ 拡張（hooks::Addon）
    /// クリエイティブ（資源を使わない）か。資源のルールを持つ MOD（サバイバルなど）が入っていれば false
    pub fn creative(&self) -> bool {
        !self.addons.iter().any(|a| a.try_borrow().map_or(false, |b| b.resource_rules()))
    }

    /// 拡張の名前で呼ぶ操作（街での売り買いなど）。参加者なら自分の PC でもすぐに行い、ホストへも送る
    pub fn call_addon(&mut self, name: &str, path: &str, args: &[Val]) -> Option<Val> {
        let a = self.addons.iter().find(|a| a.try_borrow().map_or(false, |b| b.name() == name))?.clone();
        let res = a.try_borrow_mut().ok()?.call(self, path, args);
        if let Some(n) = self.net.as_mut() {
            if n.role() == NetRole::Client {
                n.send(serde_json::json!({"t": "call", "addon": name, "path": path, "args": args}));
            }
        }
        res
    }

    /// ホスト：参加者 player からの call_addon を行う（`_` で始まる名前は呼ばない）
    pub fn run_addon_call(&mut self, player: usize, name: &str, path: &str, args: &[Val]) -> Option<Val> {
        if path.split('.').any(|p| p.starts_with('_')) {
            return None;
        }
        let a = self.addons.iter().find(|a| a.try_borrow().map_or(false, |b| b.name() == name))?.clone();
        self.as_player(player, |w| a.try_borrow_mut().ok()?.call(w, path, args))
    }
}

/// 結合した直後：1 サブステップの速さの変化を cap（m/s）までにする（全体で同じ割合に縮めるので剛体の動きは剛体のまま）
pub fn limit_dv(c: &mut Construct, v0: &[V3], rb0: Option<(V3, V3)>, cap: f64) {
    if c.vel.len() != v0.len() || v0.is_empty() {
        return;
    }
    let m = c.vel.iter().zip(v0).map(|(a, b)| v3::norm(v3::sub(*a, *b))).fold(0.0f64, f64::max);
    if m <= cap {
        return;
    }
    let k = cap / m;
    for (v, a) in c.vel.iter_mut().zip(v0) {
        *v = v3::add(*a, v3::scl(v3::sub(*v, *a), k));
    }
    if let (Some((v_0, w_0)), true) = (rb0, c.mode == Mode::Rigid) {
        if let Some(rb) = c.phys.rb.as_mut() {
            rb.v = v3::add(v_0, v3::scl(v3::sub(rb.v, v_0), k));
            rb.w = v3::add(w_0, v3::scl(v3::sub(rb.w, w_0), k));
        }
    }
}
