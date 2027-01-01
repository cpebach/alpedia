//! プレイヤー（歩く・泳ぐ・ジェットパック・座る）。担当：ワールド。
//!
//! 毎ティックの動き（重力・水・ジェットパック・歩く・地面や建物・ブロックとの当たり）は `Player::update`。
//! プレイヤーはワールドの中（`world.players`）にいるので、update はワールドと番号を受け取る。

use crate::core::hooks::Item;
use crate::core::construct::build::mean_pts as mean8;
use crate::core::world::World;
use crate::util::v3::{self, V3};
use crate::util::val::{as_f64, as_i3, v3_val};
use crate::util::{Dict, Val, ValExt};

/// プレイヤー
#[derive(Clone, Debug)]
pub struct Player {
    /// 定義（registry の players）
    pub defn: Val,
    /// 足の球の中心
    pub pos: V3,
    pub vel: V3,
    /// 公転する天体の影響圏の番号（-2 = まだ、-1 = 無し）
    pub frame: i64,
    pub up: V3,
    pub on_ground: bool,
    /// 物の間に挟まって、足が着かないまま落ちずに止まっている秒数
    pub wedged: f64,
    /// 触れている物から見た上下の速さ（ならした値）
    pub sink: f64,
    pub ground_vel: V3,
    /// 座っている操縦席（構築物の id, セル）
    pub seated: Option<(String, [i64; 3])>,
    /// 持ち物（資源 → 量）
    pub inventory: indexmap::IndexMap<String, f64>,
    /// アイテムバー（9 枠）
    pub hotbar: Option<Vec<Option<Item>>>,
    pub jetpack: bool,
    pub mass: f64,
    /// 水に浸かっている割合
    pub in_water: f64,
    pub starter_given: bool,
    pub credits_given: bool,
    pub out_of_fuel: bool,
    // ---- マルチプレイ ----
    pub name: String,
    /// 参加者の番号（ローカルは 0）
    pub pid: u32,
    /// この人に出すメッセージ（参加者へ送る）
    pub msgs: Vec<String>,
    /// 座っている間に押しているキー
    pub input_keys: std::collections::HashSet<String>,
    pub flying: bool,
    pub thrust: V3,
    pub look_fwd: V3,
    pub pitch: f64,
    /// 立っている構築物（id, セル）
    pub stand: Option<(String, [i64; 3])>,
    /// 身ぶり（カメラモード・NPC）
    pub emote: String,
    pub emote_t0: f64,
    pub face_dir: Option<V3>,
    /// MOD の地面に立っている（持ち主の名前）
    pub ext_ground: Option<String>,
    /// MOD が足す値
    pub extra: Dict,
}

/// 低い段差（この高さまで）は歩くだけで上れる
const STEP_UPS: [f64; 5] = [0.15, 0.3, 0.45, 0.6, 0.72];

impl Player {
    pub fn new(defn: Val, pos: V3) -> Player {
        Player {
            defn,
            pos,
            vel: [0.0; 3],
            frame: -2,
            up: [0.0, 1.0, 0.0],
            on_ground: false,
            wedged: 0.0,
            sink: 0.0,
            ground_vel: [0.0; 3],
            seated: None,
            inventory: indexmap::IndexMap::new(),
            hotbar: None,
            jetpack: false,
            mass: 80.0,
            in_water: 0.0,
            starter_given: false,
            credits_given: false,
            out_of_fuel: false,
            name: String::new(),
            pid: 0,
            msgs: vec![],
            input_keys: Default::default(),
            flying: false,
            thrust: [0.0; 3],
            look_fwd: [0.0, 0.0, 1.0],
            pitch: 0.0,
            stand: None,
            emote: String::new(),
            emote_t0: 0.0,
            face_dir: None,
            ext_ground: None,
            extra: Dict::new(),
        }
    }

    /// 体の半径（足・頭の球）
    pub fn radius(&self) -> f64 {
        self.defn.f("radius", 0.35)
    }
    pub fn height(&self) -> f64 {
        self.defn.f("height", 1.8)
    }
    /// 目の位置
    pub fn eye(&self) -> V3 {
        v3::madd(self.pos, self.up, self.height() - self.radius() - 0.15)
    }

    /// player.json の中身
    pub fn to_save(&self) -> Val {
        let seated = match &self.seated {
            Some((c, cell)) => serde_json::json!([c, cell]),
            None => Val::Null,
        };
        let hotbar = match &self.hotbar {
            Some(hb) => Val::Array(hb.iter().map(|x| match x {
                Some(it) => serde_json::json!([it.kind(), it.id()]),
                None => Val::Null,
            }).collect()),
            None => Val::Null,
        };
        let inv: Dict = self.inventory.iter().map(|(k, v)| (k.clone(), crate::util::val::num(*v))).collect();
        serde_json::json!({
            "position": v3_val(self.pos), "velocity": v3_val(self.vel), "inventory": inv, "seated": seated, "jetpack": self.jetpack,
            "def": self.defn.s("id", "default"), "starter_given": self.starter_given, "credits_given": self.credits_given, "hotbar": hotbar,
            "look": v3_val(self.look_fwd), "pitch": self.pitch,
        })
    }

    /// player.json を読む
    pub fn load_save(&mut self, d: &Val) {
        if let Some(p) = d.v3("position") {
            self.pos = p;
        }
        self.vel = d.v3("velocity").unwrap_or([0.0; 3]);
        self.look_fwd = d.v3("look").unwrap_or([0.0, 0.0, 1.0]);
        self.pitch = d.f("pitch", 0.0);
        self.inventory = match d.get("inventory") {
            Some(Val::Object(o)) => o.iter().filter_map(|(k, v)| Some((k.clone(), as_f64(v)?))).collect(),
            _ => Default::default(),
        };
        self.seated = d.get("seated").and_then(|s| {
            let a = s.as_array()?;
            Some((a.first()?.as_str()?.to_string(), as_i3(a.get(1)?)?))
        });
        self.jetpack = d.b("jetpack", false);
        self.starter_given = d.b("starter_given", false);
        self.credits_given = d.b("credits_given", false);
        self.hotbar = d.get("hotbar").and_then(|h| h.as_array()).map(|a| {
            a.iter().map(|x| {
                let x = x.as_array()?;
                let (k, id) = (x.first()?.as_str()?, x.get(1)?.as_str()?.to_string());
                match k {
                    "material" => Some(Item::Material(id)),
                    "device" => Some(Item::Device(id)),
                    _ => None,
                }
            }).collect()
        });
    }

    /// 1 ティックの動き。k：world.players の番号、mv：地表に沿った希望速度（世界座標）、thrust_dir：ジェットパックの向き
    pub fn update(world: &mut World, k: usize, dt: f64, mv: V3, jump: bool, thrust_dir: V3) {
        let me = &world.players[k];
        let (radius, height, mass) = (me.radius(), me.height(), me.mass.max(1.0));
        let (walk, jump_v, jet_acc) = (me.defn.f("walk_speed", 5.0), me.defn.f("jump_speed", 5.0), me.defn.f("jetpack_accel", 15.0));
        let mut pos = me.pos;
        let mut up = me.up;
        let pl = world.nearest_planet(pos);
        if let Some(pi) = pl {
            let tu = world.planets[pi].up(pos);
            up = v3::unit_or(v3::add(up, v3::scl(v3::sub(tu, up), (dt * 5.0).min(1.0))), tu);
            world.players[k].up = up;
        }
        // 座っている：操縦席のボクセルに付いていく
        if let Some((cid, cell)) = world.players[k].seated.clone() {
            let follow = world.constructs.get(&cid).and_then(|c| {
                let i = *c.index.get(&cell)?;
                if c.pos.len() < 8 * i + 8 || c.vel.len() < 8 * i + 8 {
                    return None;
                }
                let ctr = mean8(&c.pos[8 * i..8 * i + 8]);
                let vv = mean8(&c.vel[8 * i..8 * i + 8]);
                let f1 = crate::core::devices::vox_frame(c, i)[1];
                Some((v3::madd(ctr, f1, c.size * 0.5 + radius), vv, f1))
            });
            let p = &mut world.players[k];
            match follow {
                Some((ps, vv, f1)) => {
                    p.pos = ps;
                    p.vel = vv;
                    p.up = f1;
                    return;
                }
                None => p.seated = None,
            }
        }
        // ジェットパック（燃料などの決まりは MOD が決める。サバイバルでは手持ちの燃料が要る）
        let (flying, td) = world.jetpack(k, dt, thrust_dir);
        world.players[k].flying = flying;
        world.players[k].thrust = td;
        let g = world.gravity(pos);
        let mut vel = v3::madd(world.players[k].vel, g, dt);
        // 水中：浮力と抵抗、泳ぐ
        let mut in_water = 0.0;
        let on_ground_prev = world.players[k].on_ground;
        if let Some(pi) = pl.filter(|&i| world.planets[i].has_water()) {
            let wd = world.planets[pi].water_depth(&[pos])[0];
            let frac = ((wd + radius) / (height * 0.8)).clamp(0.0, 1.0);
            in_water = frac;
            if frac > 0.0 {
                vel = v3::madd(vel, g, -dt * frac * 0.97);
                vel = v3::scl(vel, (1.0 - dt * 2.5 * frac).max(0.0));
                if !flying {
                    let vert = v3::dot(td, up);
                    vel = v3::madd(vel, up, vert * 9.0 * dt * (frac * 1.5).min(1.0));
                    if !on_ground_prev {
                        vel = v3::madd(vel, mv, 6.0 * dt * frac);
                    }
                }
            }
        }
        world.players[k].in_water = in_water;
        if let Some(pi) = pl {
            if !on_ground_prev && in_water <= 0.0 {
                // 空気の抵抗（構築物と同じ大気：気圧に比例、高さとともに薄くなる）。人の Cd × 面積 ≒ 0.7 m²（終端速度 約 55 m/s）
                let p = &world.planets[pi];
                let kpa = p.defn.get("atmosphere_pressure").and_then(as_f64).unwrap_or(101.3);
                let alt = (v3::dist(pos, p.center) - p.radius).max(0.0);
                let rho = 1.225 * (kpa / 101.3).max(0.0) * crate::phys::body::air_frac(alt, (p.radius * 0.25).max(30.0));
                let f = (0.5 * rho * 0.7 * v3::norm(vel) / mass * dt).min(0.9);
                vel = v3::scl(vel, 1.0 - f);
            }
        }
        if flying && v3::norm(td) > 0.0 {
            vel = v3::madd(vel, td, jet_acc * dt);
        }
        if on_ground_prev {
            let rel = v3::sub(vel, world.players[k].ground_vel);
            let rel_t = v3::madd(rel, up, -v3::dot(rel, up));
            let change = v3::sub(v3::scl(mv, walk), rel_t);
            vel = v3::madd(vel, change, (dt * 12.0).min(1.0));
            if jump {
                vel = v3::madd(vel, up, jump_v);
            }
        } else if !flying && v3::norm(mv) > 0.0 {
            vel = v3::madd(vel, mv, 2.0 * dt); // 空中での僅かな制御
        }
        let from = pos;
        let mut touch: Option<V3> = None; // 触れている物の速度
        pos = v3::madd(pos, vel, dt);
        let mut on_ground = false;
        let mut ground_vel = [0.0; 3];
        world.players[k].stand = None;
        let r = radius;
        // 惑星
        for p in &world.planets {
            let (d, n) = p.sdf_grad(&[pos], crate::phys::shape_api::SDF_EPS);
            let (dd, n) = (d[0], n[0]);
            if dd < r {
                pos = v3::madd(pos, n, r - dd);
                let vn = v3::dot(vel, n);
                if vn < 0.0 {
                    vel = v3::madd(vel, n, -vn);
                }
                if v3::dot(n, up) > 0.5 {
                    on_ground = true;
                    vel = v3::scl(vel, (1.0 - dt * 2.0).max(0.0));
                }
            }
        }
        // 拡張の物体（街の建物など。動いているステーションの上では、足元の建物と一緒に動く）
        if !world.addons.is_empty() {
            let was_ground = world.players[k].ext_ground.is_some();
            let mut ext_ground: Option<String> = None;
            let mut blocked = false;
            for off in [0.0, height - 2.0 * r] {
                let center = v3::madd(pos, up, off);
                for it in world.push_sphere(center, r) {
                    pos = v3::add(pos, it.push);
                    let n = it.normal;
                    let vb = if it.owner.is_moving() { it.owner.point_velocity(pos) } else { [0.0; 3] };
                    touch = Some(vb);
                    let vn = v3::dot(v3::sub(vel, vb), n);
                    if vn < 0.0 {
                        vel = v3::madd(vel, n, -vn);
                    }
                    // 段の角に乗ったとき（法線が斜め）も足場とみなす
                    if off == 0.0 && v3::dot(n, up) > 0.3 {
                        on_ground = true;
                        ext_ground = Some(it.owner.addon.clone());
                        ground_vel = vb;
                    }
                    if off == 0.0 && v3::dot(n, up).abs() < 0.6 && v3::dot(n, mv) < -0.3 {
                        blocked = true;
                    }
                }
            }
            // 低い段差は歩くだけで上れる
            if blocked && (was_ground || on_ground || in_water > 0.0) && v3::norm(mv) > 0.0 {
                let m = v3::unit(mv);
                for h in STEP_UPS {
                    let probe = v3::madd(v3::madd(pos, up, h), m, 0.12);
                    let mut clear = true;
                    'probe: for off in [0.0, height - 2.0 * r] {
                        for it in world.push_sphere(v3::madd(probe, up, off), r * 0.98) {
                            if v3::dot(it.normal, up) < 0.5 || off > 0.0 {
                                clear = false;
                                break 'probe;
                            }
                        }
                    }
                    if clear {
                        pos = v3::madd(v3::madd(pos, up, h), m, 0.08);
                        on_ground = true;
                        let vu = v3::dot(vel, up);
                        if vu < 0.0 {
                            vel = v3::madd(vel, up, -vu);
                        }
                        break;
                    }
                }
            }
            world.players[k].ext_ground = ext_ground;
        }
        // ボクセル（足元と頭の 2 球）
        let pmass = world.players[k].mass;
        for off in [0.0, height - 2.0 * r] {
            let center = v3::madd(pos, up, off);
            for (cid, i, push, n) in world.voxel_contacts(center, r) {
                pos = v3::add(pos, push);
                let gn = v3::norm(world.gravity(center));
                let Some(c) = world.constructs.get_mut(&cid) else { continue };
                let vv = if c.vel.len() >= 8 * i + 8 { mean8(&c.vel[8 * i..8 * i + 8]) } else { [0.0; 3] };
                touch = Some(vv);
                let vn = v3::dot(v3::sub(vel, vv), n);
                if vn < 0.0 {
                    vel = v3::madd(vel, n, -vn);
                }
                if off == 0.0 && v3::dot(n, up) > 0.5 {
                    on_ground = true;
                    ground_vel = vv;
                    let cell = c.cells[i];
                    // 体重を構築物に伝える
                    let add = v3::scl(n, -pmass * gn / 8.0);
                    for q in 8 * i..(8 * i + 8).min(c.force.len()) {
                        c.force[q] = v3::add(c.force[q], add);
                    }
                    world.players[k].stand = Some((cid.clone(), cell));
                }
            }
        }
        // 物の間に挟まって足が着かない：そのままでは歩くことも跳ぶこともできないので、立っているのと同じに扱う（X-116）
        let mut wedged = world.players[k].wedged;
        match touch.filter(|_| !on_ground && !flying && in_water <= 0.0 && v3::norm(g) > 0.1) {
            Some(tv) => {
                let sink = v3::dot(v3::sub(v3::scl(v3::sub(pos, from), 1.0 / dt.max(1e-6)), tv), up);
                let me = &mut world.players[k];
                me.sink += (sink - me.sink) * (dt * 6.0).min(1.0);
                wedged = if me.sink.abs() < 0.25 { (wedged + dt).min(0.6) } else { (wedged - 2.0 * dt).max(0.0) };
                if wedged > 0.3 {
                    on_ground = true;
                    ground_vel = tv;
                }
            }
            None => wedged = if on_ground { 0.0 } else { (wedged - dt).max(0.0) },
        }
        let p = &mut world.players[k];
        p.wedged = wedged;
        p.pos = pos;
        p.vel = vel;
        p.on_ground = on_ground;
        p.ground_vel = ground_vel;
    }
}
