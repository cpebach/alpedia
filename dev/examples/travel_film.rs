//! 旅の動画（movies/travel）を撮る：ゲームと同じ世界・物理・描画を、窓を出さずに 1 コマずつ進め、
//! 台本（JSON）のとおりにカメラと登場人物を動かして mp4（か PNG）にする。
//!
//! `travel_film <台本.json> <出力のフォルダ> [--only id,id] [--stills 秒,秒] [--scale 0.5] [--probe]`
//! 台本の書き方は movies/travel/README.md。
use std::collections::HashMap;
use std::io::Write;
use std::rc::Rc;

use alpedia::client::addon::{ClientAddon, ClientCx, PlayCtx};
use alpedia::client::gfx::{Gfx, ROOT};
use alpedia::client::play::view::WorldView;
use alpedia::client::ui::Overlay;
use alpedia::core::world::World;
use alpedia::land::megalopolis::{build, np, transit};
use alpedia::mods::skinmodel::{self, BodyState, VrmBody};
use alpedia::util::v3::{self, V3};
use alpedia::util::{Dict, Val, ValExt};
use serde_json::json;

const FPS: f64 = 30.0;
const TICK: f64 = 1.0 / 60.0;

/// 場所の枠：原点と (右, 上, 前)、動いていれば速度
#[derive(Clone, Copy, Debug)]
struct Frame {
    o: V3,
    r: V3,
    u: V3,
    f: V3,
    fixed: bool,
}

impl Frame {
    fn at(&self, p: V3) -> V3 {
        v3::madd(v3::madd(v3::madd(self.o, self.r, p[0]), self.u, p[1]), self.f, p[2])
    }
    fn dir(&self, p: V3) -> V3 {
        v3::madd(v3::madd(v3::scl(self.r, p[0]), self.u, p[1]), self.f, p[2])
    }
}

fn arr3(v: &Val) -> V3 {
    let a: Vec<f64> = v.as_array().map(|a| a.iter().filter_map(|x| x.as_f64()).collect()).unwrap_or_default();
    [a.first().copied().unwrap_or(0.0), a.get(1).copied().unwrap_or(0.0), a.get(2).copied().unwrap_or(0.0)]
}

/// 名所・町・大都市・港の名前（か [x,y,z]）→ 惑星の中心から見た向き
fn place_dir(w: &World, v: &Val) -> V3 {
    if v.is_array() {
        return v3::unit(arr3(v));
    }
    let n = v.as_str().unwrap_or("");
    let pl = &w.planets[0];
    if let Some(f) = pl.landmarks().iter().find(|f| f.name == n) {
        return f.dir;
    }
    let m = w.mega().unwrap();
    let p = m.plan().unwrap();
    if let Some(s) = p.sites.iter().find(|s| s.name == n || s.id == n) {
        return s.d;
    }
    if let Some(s) = p.ports.iter().find(|s| s.name == n || s.id == n) {
        return s.d;
    }
    if let Some(c) = w.city().unwrap().cities.cities.iter().find(|c| c.name == n || c.id == n) {
        return v3::unit(v3::sub(c.x, pl.center));
    }
    panic!("場所がありません: {n}");
}

fn frame_of(w: &World, s: &Val) -> Option<Frame> {
    let pl = &w.planets[0];
    if let Some(p) = s.get("place") {
        let mut d = place_dir(w, p);
        let up = d;
        let north = v3::unit_or(v3::sub([0.0, 1.0, 0.0], v3::scl(up, up[1])), [1.0, 0.0, 0.0]);
        let mut f = north;
        if let Some(t) = s.get("to") {
            let q = place_dir(w, t);
            f = v3::unit_or(v3::madd(q, up, -v3::dot(q, up)), north);
        }
        let a = s.f("yaw", 0.0).to_radians();
        let r0 = v3::cross(up, f);
        let f = v3::add(v3::scl(f, a.cos()), v3::scl(r0, a.sin()));
        let r = v3::cross(up, f);
        // off：(右, 前) m だけずらした所を原点にする
        if let Some(o) = s.get("off") {
            let o = arr3(o);
            d = v3::unit(v3::madd(v3::madd(v3::scl(d, pl.radius), r, o[0]), f, o[1]));
        }
        let q = pl.sample(&[d])[0];
        let h = q[0].max(q[1]);
        let r = v3::unit(v3::cross(d, v3::unit(v3::madd(f, d, -v3::dot(f, d)))));
        return Some(Frame { o: v3::madd(pl.center, d, h), r, u: d, f: v3::cross(r, d), fixed: true });
    }
    if let Some(a) = s.get("station") {
        let (li, si) = (a[0].as_u64()? as usize, a[1].as_u64()? as usize);
        let m = w.mega()?;
        let ln = &m.plan()?.lines[li];
        let cum = np::cumlen(&ln.p);
        let (p, t, u, r) = transit::frame_at(&ln.p, &ln.u, &cum, ln.stations[si].s);
        // 原点：ホームの上面の高さ
        return Some(Frame { o: v3::add(pl.center, v3::madd(p, u, 1.0)), r, u, f: t, fixed: true });
    }
    if let Some(a) = s.get("rail") {
        // 線路 li の始まりから s m の所
        let li = a[0].as_u64()? as usize;
        let m = w.mega()?;
        let ln = &m.plan()?.lines[li];
        let cum = np::cumlen(&ln.p);
        let (p, t, u, r) = transit::frame_at(&ln.p, &ln.u, &cum, a[1].as_f64()?);
        return Some(Frame { o: v3::add(pl.center, p), r, u, f: t, fixed: true });
    }
    if let Some(a) = s.get("port") {
        // 桟橋：原点は陸の側の端（床の上面）、前は沖
        let n = a.as_str()?;
        let m = w.mega()?;
        let po = m.plan()?.ports.iter().find(|p| p.name == n || p.id == n)?.clone();
        let wl = pl.sample(&[po.d])[0][1];
        let (org, rot) = build::pier_place(v3::madd(pl.center, po.d, wl), po.d, po.out);
        let c = |k: usize| [rot[0][k], rot[1][k], rot[2][k]];
        let o = v3::madd(v3::madd(org, c(0), 2.5), c(1), 0.5);
        return Some(Frame { o, r: c(0), u: c(1), f: c(2), fixed: true });
    }
    // 乗り物：原点は 車両 j の後ろの端・真ん中・床の上面（船は船尾・真ん中・甲板の上面）
    let (cid, cell, size, off) = if let Some(a) = s.get("train") {
        let (id, j) = (a[0].as_str()?.to_string(), a[1].as_i64()?);
        (id, [2, 1, j * build::CAR_STRIDE + 19], build::CAR_S, [0.25, 0.25, -(19.5 * build::CAR_S)])
    } else if let Some(a) = s.get("ferry") {
        (a.as_str()?.to_string(), [7, 2, 24], build::PORT_S, [-0.5, 0.5, -24.5])
    } else {
        return None;
    };
    let c = w.constructs.get(&cid)?;
    let i = *c.index.get(&cell).or_else(|| c.index.get(&[cell[0] + 1, cell[1], cell[2]]))?;
    let b = &c.pos[8 * i..8 * i + 8];
    let ctr = c.voxel_center(i);
    let ax = |hi: [usize; 4], lo: [usize; 4]| v3::unit((0..4).fold([0.0; 3], |s, k| v3::add(s, v3::sub(b[hi[k]], b[lo[k]]))));
    let (x, y, z) = (ax([1, 3, 5, 7], [0, 2, 4, 6]), ax([2, 3, 6, 7], [0, 1, 4, 5]), ax([4, 5, 6, 7], [0, 1, 2, 3]));
    let _ = size;
    let fr = Frame { o: ctr, r: x, u: y, f: z, fixed: false };
    Some(Frame { o: fr.at(off), ..fr })
}

fn smooth(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// [[秒, 値…], …] を時刻 t で補間（linear：等速、既定はなめらか）
fn keys(v: &Val, t: f64, linear: bool) -> Vec<f64> {
    let k: Vec<Vec<f64>> = v.as_array().map(|a| a.iter().map(|q| q.as_array().map(|q| q.iter().filter_map(|x| x.as_f64()).collect()).unwrap_or_default()).collect()).unwrap_or_default();
    if k.is_empty() {
        return vec![];
    }
    let mut i = 0;
    while i + 1 < k.len() && k[i + 1][0] <= t {
        i += 1;
    }
    if i + 1 >= k.len() || t <= k[i][0] {
        return k[i][1..].to_vec();
    }
    let x = (t - k[i][0]) / (k[i + 1][0] - k[i][0]).max(1e-9);
    let e = if linear { x } else { smooth(x) };
    k[i][1..].iter().zip(&k[i + 1][1..]).map(|(a, b)| a + (b - a) * e).collect()
}

fn add_val(base: &Val, amp: &Val, s: f64) -> Val {
    match (base, amp) {
        (Val::Array(b), Val::Array(a)) => Val::Array(b.iter().zip(a).map(|(b, a)| json!(b.as_f64().unwrap_or(0.0) + a.as_f64().unwrap_or(0.0) * s)).collect()),
        (b, a) => json!(b.as_f64().unwrap_or(0.0) + a.as_f64().unwrap_or(0.0) * s),
    }
}

/// 身ぶり：{"base": 骨の向き, "osc": {骨: [振れ幅, Hz, 位相]}}
fn register_poses(p: &Val) {
    for (name, d) in p.as_object().into_iter().flatten() {
        let d = d.clone();
        skinmodel::register_emote(name, Rc::new(move |t: f64| {
            let mut out = d.get("base").cloned().unwrap_or(json!({}));
            for (k, o) in d.get("osc").and_then(|o| o.as_object()).into_iter().flatten() {
                let hz = o[1].as_f64().unwrap_or(1.0);
                let s = (std::f64::consts::TAU * (hz * t + o[2].as_f64().unwrap_or(0.0))).sin();
                let b = out.get(k).cloned().unwrap_or_else(|| if o[0].is_array() { json!([0.0, 0.0, 0.0]) } else { json!(0.0) });
                out[k] = add_val(&b, &o[0], s);
            }
            out
        }));
    }
}

struct Who {
    body: VrmBody,
    last: Option<V3>,
    floor: Option<f64>,
}

struct Film {
    gfx: Gfx,
    play: PlayCtx,
    hud: Overlay,
    wv: WorldView,
    addons: Vec<Box<dyn ClientAddon>>,
    who: HashMap<String, Who>,
    size: (u32, u32),
    cam: (V3, V3, V3, f64),
}

impl Film {
    fn new(sc: &Val, size: (u32, u32), need: &std::collections::HashSet<String>) -> Film {
        let dir = std::path::PathBuf::from(sc.s("world", ""));
        if !dir.join("world.json").exists() {
            let mut s: Dict = alpedia::core::world::default_settings();
            for (k, v) in [("name", json!("travel")), ("format", json!(3)), ("mode", json!("creative")), ("towns", json!(true)), ("full_rigid", json!(true)),
                           ("seed", sc["seed"].clone()), ("planets", Val::Array(alpedia::core::world::default_bodies("earth", true, false)))] {
                s.insert(k.into(), v);
            }
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("world.json"), Val::Object(s).to_string()).unwrap();
            std::fs::write(dir.join("mods.json"), json!({"enabled": ["skinmodel(dummy)", "soredemo_cast", "cute_motions"]}).to_string()).unwrap();
        }
        let mut cfg = alpedia::util::config::defaults();
        for (k, v) in sc.get("graphics").and_then(|g| g.as_object()).into_iter().flatten() {
            cfg["graphics"][k] = v.clone();
        }
        let t0 = std::time::Instant::now();
        let world = World::load_dir("travel", dir, cfg.clone(), None).unwrap_or_else(|e| panic!("{:?}", e.errors));
        eprintln!("世界 {:.1} 秒", t0.elapsed().as_secs_f64());
        let mut gfx = Gfx::new(320, 180, "travel_film", false, false).unwrap();
        gfx.set_target(size.0, size.1).unwrap();
        gfx.font(None);
        let wv = WorldView::new(&mut gfx, &world, &cfg);
        let mut hud = Overlay::new(&mut gfx, 70_000);
        let mut play = PlayCtx { world, cfg, is_client: false, camera_mode: true, leave: None, ui_open: false, hold: false, extra: Box::new(()) };
        let mut reqs = vec![];
        let addons = {
            let mut cx = ClientCx { gfx: &mut gfx, play: &mut play, hud: &mut hud, origin: [0.0; 3], cam_fwd: [1.0, 0.0, 0.0], cam_up: [0.0, 1.0, 0.0], screen: size, reqs: &mut reqs };
            let mut v = alpedia::land::client_parts(&mut cx);
            v.extend(alpedia::mods::client_addons(&["cute_motions".to_string()], &mut cx));
            for a in v.iter_mut() {
                a.start(&mut cx);
            }
            v
        };
        hud.show_all(&mut gfx, false);
        register_poses(&sc["poses"]);
        let mut who = HashMap::new();
        for (k, id) in sc["cast"].as_object().unwrap() {
            if !need.contains(k) {
                continue;
            }
            // "名前" か {"id": 名前, "scale": 倍率}。モデルは道で覚えられるので、倍率ごとに道の書き方を変えて別の物にする
            let mut d = play.world.player_def(id.as_str().unwrap_or_else(|| id["id"].as_str().unwrap()));
            if let Some(k) = id["scale"].as_f64() {
                d["model_scale"] = json!(d.f("model_scale", 1.0) * k);
                let q = d.s("model", "").replace('\\', "/");
                let i = q.rfind('/').unwrap_or(0);
                d["model"] = json!(format!("{}{}{}", &q[..i], "/.".repeat(1 + (k * 10.0) as usize % 40), &q[i..]));
            }
            let m = skinmodel::model(&mut gfx, &d).unwrap().expect("vrm");
            who.insert(k.clone(), Who { body: VrmBody::new(&mut gfx, ROOT, m).unwrap(), last: None, floor: None });
        }
        Film { gfx, play, hud, wv, addons, who, size, cam: ([0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], 60.0) }
    }

    /// 1 ティック。anchors：まわりの物を置く中心
    fn tick(&mut self, anchors: &[V3]) {
        let w = &mut self.play.world;
        while w.players.len() < anchors.len() {
            let p = w.players[0].clone();
            w.players.push(p);
        }
        for (p, a) in w.players.iter_mut().zip(anchors) {
            p.pos = *a;
            p.vel = [0.0; 3];
            p.seated = None;
            p.stand = None;
        }
        w.step(TICK, [0.0; 3], false, [0.0; 3]);
        w.msgs.clear();
        for (p, a) in w.players.iter_mut().zip(anchors) {
            p.pos = *a;
        }
    }

    fn anchors(&self, sh: &Val, t: f64) -> Vec<V3> {
        let w = &self.play.world;
        let mut out = vec![];
        for a in sh.list("anchors") {
            // [枠, [x,y,z]]
            if let Some(f) = frame_of(w, &a[0]) {
                out.push(f.at(arr3(&a[1])));
            }
        }
        let cam = self.camera(sh, t).map(|c| c.0);
        if sh.b("anchor_cam", true) {
            if let Some(c) = cam {
                out.insert(0, c);
            }
        }
        if out.is_empty() {
            out.push(self.cam.0);
        }
        out
    }

    /// カメラ：(目, 前, 上, 横の視野角)
    fn camera(&self, sh: &Val, t: f64) -> Option<(V3, V3, V3, f64)> {
        let w = &self.play.world;
        let c = &sh["cam"];
        let f = frame_of(w, c.get("frame").unwrap_or(&sh["frame"]))?;
        let lin = c.b("linear", false);
        let mut p = f.at(arr3(&json!(keys(&c["pos"], t, lin))));
        let sway = c.f("sway", 0.0);
        let tgt = if let Some(q) = c.get("look") { f.at(arr3(&json!(keys(q, t, lin)))) } else { v3::add(p, f.f) };
        let tgt = match c.get("aim") {
            Some(a) => frame_of(w, &a[0]).map(|g| g.at(arr3(&a[1]))).unwrap_or(tgt),
            None => tgt,
        };
        let pl = &w.planets[0];
        if f.fixed && c.b("clear", true) {
            let d = v3::unit(v3::sub(p, pl.center));
            let q = pl.sample(&[d])[0];
            let lo = q[0].max(q[1]) + c.f("above", 1.2);
            if v3::norm(v3::sub(p, pl.center)) < lo {
                p = v3::madd(pl.center, d, lo);
            }
        }
        if sway > 0.0 {
            p = v3::madd(p, f.u, sway * (t * 1.7).sin() * 0.6);
            p = v3::madd(p, f.r, sway * (t * 1.1 + 0.7).sin());
        }
        let fwd = v3::unit(v3::sub(tgt, p));
        let up = if f.fixed { v3::unit(v3::sub(p, pl.center)) } else { f.u };
        let fov = keys(&c["fov"], t, lin).first().copied().unwrap_or(c.f("fov", 70.0));
        Some((p, fwd, up, fov))
    }

    /// 登場人物を置く
    fn act(&mut self, sh: &Val, t: f64, dt: f64) {
        let cam = self.cam;
        let names: Vec<String> = self.who.keys().cloned().collect();
        for n in names {
            let a = &sh["actors"][&n];
            let fr = if a.is_object() { frame_of(&self.play.world, a.get("frame").unwrap_or(&sh["frame"])) } else { None };
            let Some(fr) = fr else {
                let who = self.who.get_mut(&n).unwrap();
                who.body.update(&mut self.gfx, cam.0, &BodyState::default(), false, dt);
                who.last = None;
                who.floor = None;
                continue;
            };
            let at = |t: f64| -> V3 { arr3(&json!(keys(&a["path"], t, true))) };
            let (p, p1) = (at(t), at(t + 0.05));
            let vel = v3::scl(v3::sub(p1, p), 20.0);
            let sit = a.b("sit", false);
            // 足もと：真下の床（ブロック・地面）。sit・"floor": false のときは、書いた高さのまま
            let mut y = p[1];
            if a.b("floor", !sit) {
                let top = fr.at([p[0], p[1] + a.f("probe", 1.1), p[2]]);
                if let Some(h) = self.play.world.raycast(top, v3::neg(fr.u), 40.0) {
                    let want = p[1] + a.f("probe", 1.1) - h.t;
                    let who = self.who.get_mut(&n).unwrap();
                    let k = 1.0 - (-dt * 12.0).exp();
                    y = match who.floor {
                        Some(y0) if dt > 0.0 && (y0 - want).abs() < 3.0 => y0 + (want - y0) * k,
                        _ => want,
                    };
                    who.floor = Some(y);
                }
            }
            let speed = v3::norm([vel[0], 0.0, vel[2]]);
            let yaw = keys(&a["yaw"], t, false).first().copied().unwrap_or(a.f("yaw", 0.0)).to_radians();
            let mut face = [yaw.sin(), 0.0, yaw.cos()];
            if speed > 0.2 && !a.b("strafe", false) {
                face = [vel[0] / speed, 0.0, vel[2] / speed];
            }
            let mut emote = String::new();
            for e in a.list("emote") {
                if e[0].as_f64().unwrap_or(0.0) <= t && t < e[1].as_f64().unwrap_or(1e9) {
                    emote = e[2].as_str().unwrap_or("").to_string();
                }
            }
            let radius = 0.3;
            let pos = fr.at([p[0], y + radius, p[2]]);
            // 髪などの揺れは、乗り物の中の動きだけで決める（乗り物の速さで風が吹いたことにしない）
            let wind = a.f("wind", 0.0);
            let p0 = at(0.0); // 立ち位置ごと引く：曲がる車体の中の遠い席でも、横に動いたことにならない
            let shift = if fr.fixed { [0.0; 3] } else { v3::scl(fr.at([p0[0], y, p0[2]]), 1.0 - wind) };
            let st = BodyState { pos: v3::sub(pos, shift), up: fr.u, vel: fr.dir([vel[0], 0.0, vel[2]]), ground_vel: [0.0; 3], radius, on_ground: true, jetpack: false,
                                 in_water: 0.0, seated: sit, pitch: a.f("pitch", 0.0), look_fwd: fr.dir(face), face_dir: Some(fr.dir(face)),
                                 emote, emote_t0: skinmodel::mono() - t - a.f("phase", 0.0) };
            let who = self.who.get_mut(&n).unwrap();
            who.last = Some(pos);
            who.body.update(&mut self.gfx, v3::sub(cam.0, shift), &st, true, dt);
        }
    }

    fn draw(&mut self, sh: &Val, t: f64, dt: f64) {
        if let Some(c) = self.camera(sh, t) {
            self.cam = c;
        }
        let (o, f, u, fov) = self.cam;
        let near = sh.f("near", 0.08);
        let _ = self.gfx.pump();
        self.wv.update(&mut self.gfx, &mut self.play.world, &self.play.cfg, o);
        self.act(sh, t, dt);
        let asp = self.size.1 as f64 / self.size.0 as f64;
        let vfov = (2.0 * ((fov.to_radians() / 2.0).tan() * asp).atan()).to_degrees();
        self.gfx.camera([0.0; 3], f, u, vfov, near);
        let far = self.play.cfg["graphics"].f("view_distance", 3000.0);
        let mut reqs = vec![];
        {
            let mut cx = ClientCx { gfx: &mut self.gfx, play: &mut self.play, hud: &mut self.hud, origin: o, cam_fwd: f, cam_up: u, screen: self.size, reqs: &mut reqs };
            for a in self.addons.iter_mut() {
                a.update(&mut cx, dt, far);
            }
        }
        self.hud.show_all(&mut self.gfx, false);
        self.gfx.set_dof(sh.f("focus", 10.0) as f32, sh.f("aperture", 0.0) as f32, 14.0);
        self.gfx.render();
    }

    /// 台本の "when" に合う、これから先の時刻と、乗り物の ID
    fn when(&self, sh: &Val) -> (f64, Option<String>) {
        let w = &self.play.world;
        let warm = sh.f("warm", 12.0);
        let now = w.time + warm + 1.0;
        let q = &sh["when"];
        let m = w.mega().unwrap();
        if let Some(li) = q.get("train").and_then(|v| v.as_u64()) {
            // 路線 li の電車が、向き dir で、線路の s m（か駅 at に止まってから after 秒）に来る時刻
            let li = li as usize;
            let dir = q.i("dir", 1);
            let rt = &m.route_tracks[li];
            let s = q.get("s").and_then(|v| v.as_f64());
            let at = q.get("at").and_then(|v| v.as_u64()).map(|v| v as usize);
            let mut prev: HashMap<usize, (f64, Option<usize>)> = HashMap::new();
            let mut t = now;
            while t < now + rt.tl.period + 5.0 {
                for (k, &(l, off)) in m.trains.iter().enumerate() {
                    if l != li {
                        continue;
                    }
                    let st = rt.tl.state(t + off);
                    if let Some(p) = prev.get(&k) {
                        let hit = match (s, at) {
                            (Some(s), _) => st.dir == dir && (p.0 - s) * (st.s - s) <= 0.0 && p.0 != st.s,
                            (_, Some(a)) => st.dir == dir && st.at == Some(a) && p.1 != Some(a),
                            _ => false,
                        };
                        if hit {
                            return (t + q.f("after", 0.0), Some(format!("mt-{li}-{k}")));
                        }
                    }
                    prev.insert(k, (st.s, st.at));
                }
                t += 0.25;
            }
            panic!("電車が来ません {q}");
        }
        if let Some(fi) = q.get("ferry").and_then(|v| v.as_u64()) {
            let (dir, s) = (q.f("dir", 1.0), q.f("s", 0.0));
            let mut prev: HashMap<usize, f64> = HashMap::new();
            let mut t = now;
            while t < now + 20000.0 {
                for (n, &(k, _, j)) in m.ships.iter().enumerate() {
                    if m.ferries[k].0 != fi as usize {
                        continue;
                    }
                    let (x, v) = m.ferry_s(n, t);
                    let x = if x < 0.0 { m.ferries[k].1.length + x } else { x };
                    if let Some(p) = prev.get(&n) {
                        if (p - s) * (x - s) <= 0.0 && *p != x && v * dir >= 0.0 && (x - p) * dir > 0.0 {
                            return (t + q.f("after", 0.0), Some(format!("mf-{fi}-{j}")));
                        }
                    }
                    prev.insert(n, x);
                }
                t += 0.5;
            }
            panic!("船が来ません {q}");
        }
        (now, None)
    }

    fn info(&self, sh: &Val, t: f64) -> Val {
        let w = &self.play.world;
        let pl = &w.planets[0];
        let v = sh.get("ride").and_then(|r| r.as_str()).and_then(|r| w.constructs.get(r)).map(|c| v3::norm(c.velocity()));
        let p = self.who.values().find_map(|x| x.last).unwrap_or(self.cam.0);
        let d = v3::unit(v3::sub(p, pl.center));
        let sea = pl.radius;
        json!({"t": (t * 1000.0).round() / 1000.0, "v": v, "d": d, "alt": v3::norm(v3::sub(p, pl.center)) - sea, "time": w.time})
    }
}

/// 調べもの（台本を書くため）：{"city": 名前, "frame": 枠}・{"line": 番号, "marks": [名所…]}・{"grid": 枠, "half": m, "n": 点の数}
fn probe(w: &World, q: &Val) -> Val {
    let pl = &w.planets[0];
    let r1 = |v: V3| json!(v.map(|x| (x * 10.0).round() / 10.0));
    if let Some(n) = q.get("city").and_then(|v| v.as_str()) {
        let f = frame_of(w, &q["frame"]).unwrap();
        let loc = |p: V3| { let d = v3::sub(p, f.o); r1([v3::dot(d, f.r), v3::dot(d, f.u), v3::dot(d, f.f)]) };
        let city = w.city().unwrap();
        let c = city.cities.cities.iter().find(|c| c.name == n || c.id == n).unwrap();
        let at = |p: V3| v3::add(c.x, v3::mv(&c.r, p));
        let blocks: Vec<Val> = c.blocks.iter().filter_map(|b| {
            use alpedia::land::city::types::BlockKind as K;
            let k = match &b.kind {
                K::Boxes { kind, .. } => format!("boxes:{kind}"),
                K::Lazy { kind, .. } => kind.clone(),
                K::Voxels { name, .. } => name.clone(),
                K::Cliff { style, .. } => format!("cliff:{style}"),
                K::Under { .. } => "under".into(),
                K::Stack { .. } => "stack".into(),
            };
            Some(json!([k, b.origin.map(|o| loc(at(o))), b.radius]))
        }).collect();
        let bores: Vec<Val> = c.bores.iter().map(|b| json!([loc(v3::add(pl.center, b.0)), loc(v3::add(pl.center, b.1)), b.2])).collect();
        let npcs: Vec<Val> = c.npcs.iter().map(|n| json!([n.name, n.role, loc(at(n.pos))])).collect();
        return json!({"name": c.name, "radius": c.radius, "blocks": blocks, "bores": bores, "npcs": npcs});
    }
    if let Some(li) = q.get("line").and_then(|v| v.as_u64()) {
        // 100 m ごと：[s, 高さ, 地面からの高さ, 種類, 名所までの距離…]
        let m = w.mega().unwrap();
        let ln = &m.plan().unwrap().lines[li as usize];
        let cum = np::cumlen(&ln.p);
        let marks: Vec<V3> = q.list("marks").iter().map(|x| place_dir(w, x)).collect();
        let mut out = vec![];
        let mut next = 0.0;
        for i in 0..ln.p.len() {
            if cum[i] < next {
                continue;
            }
            next = cum[i] + q.f("step", 200.0);
            let d = v3::unit(ln.p[i]);
            let g = pl.sample(&[d])[0];
            let h = v3::norm(ln.p[i]);
            let md: Vec<f64> = marks.iter().map(|x| (v3::dot(*x, d).clamp(-1.0, 1.0).acos() * pl.radius).round()).collect();
            out.push(json!([cum[i].round(), (h - pl.radius).round(), (h - g[0]).round(), g[1] > g[0], ln.kinds.get(i).map(|k| k.to_string()), md, d]));
        }
        return Val::Array(out);
    }
    if q.get("grid").is_some() {
        let f = frame_of(w, &q["grid"]).unwrap();
        let (h, n) = (q.f("half", 1000.0), q.i("n", 64));
        let mut dirs = vec![];
        for j in 0..n {
            for i in 0..n {
                let (x, z) = ((i as f64 / (n - 1) as f64 * 2.0 - 1.0) * h, (1.0 - j as f64 / (n - 1) as f64 * 2.0) * h);
                // 正距方位図法：中心からの向きと距離が合う
                let a = (x * x + z * z).sqrt() / pl.radius;
                let t = v3::unit_or(v3::madd(v3::scl(f.r, x), f.f, z), f.f);
                dirs.push(v3::madd(v3::scl(f.u, a.cos()), t, a.sin()));
            }
        }
        let s = pl.sample(&dirs);
        return json!({"n": n, "half": h, "o": r1(v3::sub(f.o, pl.center)), "r": f.r, "u": f.u, "f": f.f,
                      "g": s.iter().map(|x| ((x[0] - pl.radius) * 10.0).round() / 10.0).collect::<Vec<f64>>(),
                      "w": s.iter().map(|x| ((x[1] - pl.radius) * 10.0).round() / 10.0).collect::<Vec<f64>>()});
    }
    if q.get("history").is_some() {
        // 町・大都市の年表と、来ている線路・船
        use alpedia::land::region::chronicle as ch;
        let m = w.mega().unwrap();
        let p = m.plan().unwrap();
        let mut out = serde_json::Map::new();
        for n in q.list("history").iter().filter_map(|x| x.as_str()) {
            if let Some(s) = p.sites.iter().find(|s| s.name == n) {
                let l = m.links(&s.id);
                let v = ch::of_site(&s.id, s.kind, s.origin, &l, s.dock.is_some(), s.town.as_ref());
                out.insert(n.into(), json!({"kind": s.kind, "links": format!("{l:?}"), "origin": s.origin, "events": v.iter().map(|e| e.line()).collect::<Vec<_>>()}));
            } else if let Some(c) = w.city().unwrap().cities.cities.iter().find(|c| c.name == n) {
                let l = m.links(&format!("t:{}", c.id));
                let v = ch::of(&c.id, if c.stype.is_empty() { &c.kind } else { &c.stype }, c.origin, &l);
                out.insert(n.into(), json!({"kind": c.stype, "region": c.region, "links": format!("{l:?}"), "origin": c.origin, "events": v.iter().map(|e| e.line()).collect::<Vec<_>>()}));
            }
        }
        return Val::Object(out);
    }
    if q.get("npcs").is_some() {
        // 枠のまわりの住民
        let f = frame_of(w, &q["npcs"]).unwrap();
        let mut out = vec![];
        for c in &w.city().unwrap().cities.cities {
            for n in &c.npcs {
                let d = v3::sub(alpedia::land::city::citylife::npc_pose(c, n, w.time).0, f.o);
                if v3::norm(d) < q.f("r", 300.0) {
                    out.push(json!([c.name, n.name, n.role, r1([v3::dot(d, f.r), v3::dot(d, f.u), v3::dot(d, f.f)])]));
                }
            }
        }
        return Val::Array(out);
    }
    if q.get("times").is_some() {
        // 路線ごと：1 周の秒・駅ごとの、次の電車までの秒と向き・編成の数
        let m = w.mega().unwrap();
        return Val::Array(q.list("times").iter().filter_map(|x| x.as_u64()).map(|li| {
            let li = li as usize;
            let tl = &m.route_tracks[li].tl;
            let off: Vec<f64> = m.trains.iter().filter(|t| t.0 == li).map(|t| t.1).collect();
            json!({"line": li, "name": m.plan().unwrap().lines[li].name, "period": tl.period, "trains": off.len(), "off": off,
                   "st": m.plan().unwrap().lines[li].stations.iter().map(|s| json!([s.name, s.s])).collect::<Vec<_>>()})
        }).collect());
    }
    if q.get("ground").is_some() {
        // その場所の重力・高さ・地表の色・掘ると出る物と、近くの名所
        return Val::Array(q.list("ground").iter().map(|x| {
            let f = frame_of(w, x).unwrap();
            let d = v3::unit(v3::sub(f.o, pl.center));
            let h = pl.sample(&[d])[0];
            let c = pl.surface_color(&[d], &[h[0]], &[d])[0];
            let at = |z: f64| pl.resource_at(v3::madd(pl.center, d, h[0] - z));
            let mut near: Vec<(f64, String)> = pl.landmarks().iter().map(|l| ((v3::dot(l.dir, d).clamp(-1.0, 1.0).acos() * pl.radius).round(), l.name.clone())).collect();
            near.sort_by(|a, b| a.0.total_cmp(&b.0));
            near.truncate(4);
            json!({"at": x, "lat": d[1].asin().to_degrees(), "h": h[0] - pl.radius, "sea": h[1] - pl.radius, "color": c, "dig": [at(0.3), at(2.0), at(6.0)], "near": near, "clim": pl.clim(&[d], &[h[0] - pl.radius])[0],
                   "g": v3::norm(w.gravity(f.o)), "radius": pl.radius})
        }).collect());
    }
    if q.get("tracks").is_some() {
        let m = w.mega().unwrap();
        let p = m.plan().unwrap();
        let ls: Vec<Val> = p.lines.iter().map(|l| json!({"id": l.id, "name": l.name, "p": l.p.iter().step_by(6).map(|x| v3::unit(*x)).collect::<Vec<_>>(),
                                                       "st": l.stations.iter().map(|s| json!([s.name, s.s, s.reverse])).collect::<Vec<_>>()})).collect();
        let fs: Vec<Val> = p.ferries.iter().map(|l| json!({"name": l.name, "p": l.p.iter().map(|x| v3::unit(*x)).collect::<Vec<_>>()})).collect();
        return json!({"lines": ls, "ferries": fs});
    }
    if q.get("buildings").is_some() {
        // 枠のまわりの大都市圏の建物：[種類, 位置, 幅, 高さ, 奥行き]
        let f = frame_of(w, &q["buildings"]).unwrap();
        let m = w.mega().unwrap();
        let r = q.f("r", 300.0);
        let mut out: Vec<(f64, Val)> = m.plan().unwrap().buildings.iter().filter_map(|b| {
            let d = v3::sub(v3::add(pl.center, v3::scl(b.dir, b.g)), f.o);
            let n = v3::norm(d);
            (n < r).then(|| (n, json!([b.style.to_string(), r1([v3::dot(d, f.r), v3::dot(d, f.u), v3::dot(d, f.f)]), b.w, b.h, b.d])))
        }).collect();
        out.sort_by(|a, b| a.0.total_cmp(&b.0));
        return Val::Array(out.into_iter().map(|x| x.1).collect());
    }
    Val::Null
}

/// 文字の中の $RIDE を乗り物の ID に
fn ride(v: &Val, id: &str) -> Val {
    serde_json::from_str(&v.to_string().replace("$RIDE", id)).unwrap()
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let opt = |k: &str| a.iter().position(|x| x == k).and_then(|i| a.get(i + 1).cloned());
    alpedia::util::log::setup("WARN", false);
    let sc: Val = serde_json::from_str(&std::fs::read_to_string(&a[0]).expect("台本")).expect("JSON");
    let out = std::path::PathBuf::from(&a[1]);
    std::fs::create_dir_all(&out).unwrap();
    let scale: f64 = opt("--scale").and_then(|v| v.parse().ok()).unwrap_or(1.0);
    let size = (((1920.0 * scale / 2.0) as u32) * 2, ((1080.0 * scale / 2.0) as u32) * 2);
    let only: Option<Vec<String>> = opt("--only").map(|s| s.split(',').map(String::from).collect());
    let stills: Option<Vec<f64>> = opt("--stills").map(|s| s.split(',').filter_map(|x| x.parse().ok()).collect());
    let ffmpeg = sc.s("ffmpeg", "ffmpeg").to_string();
    // 撮るカットに出る人だけを読む
    let need = sc.list("shots").iter().filter(|x| only.as_ref().map_or(true, |o| o.iter().any(|i| i == x.s("id", ""))))
        .filter_map(|x| x["actors"].as_object()).flat_map(|a| a.keys().cloned()).collect();
    let mut film = Film::new(&sc, size, &need);
    if !sc.list("probes").is_empty() {
        for (k, q) in sc.list("probes").iter().enumerate() {
            std::fs::write(out.join(format!("probe_{}.json", q.s("id", &k.to_string()))), probe(&film.play.world, q).to_string()).unwrap();
        }
    }
    let mut last = String::new();
    let mut rid = String::new();
    for sh0 in sc.list("shots") {
        let id = sh0.s("id", "?").to_string();
        if only.as_ref().map_or(false, |o| !o.contains(&id)) {
            continue;
        }
        let c0 = std::time::Instant::now();
        let dur = sh0.f("dur", 5.0);
        // 前のカットの続き（世界の時刻を飛ばさない）
        let cont = !sh0.s("cont", "").is_empty() && sh0.s("cont", "") == last;
        let mut sh;
        if cont {
            sh = ride(sh0, &rid);
        } else {
            let (t, r) = film.when(sh0);
            rid = r.unwrap_or_default();
            sh = ride(sh0, &rid);
            let warm = sh.f("warm", 12.0);
            // 時刻を飛ばす：乗り物は片付けて、置き直させる
            let w = &mut film.play.world;
            let ids: Vec<String> = w.constructs.keys().filter(|k| k.starts_with("mt-") || k.starts_with("mf-")).cloned().collect();
            for k in ids {
                w.constructs.shift_remove(&k);
            }
            w.time = t - warm;
            // 乗り物に付いて行くカットは、乗り物が置かれるまで、その予定の場所のまわりを用意する
            let n = (warm / TICK) as usize;
            let path = pre_anchor(&film.play.world, &rid);
            for k in 0..n {
                let mut an = vec![];
                if let Some(p) = &path {
                    an.push(p(&film.play.world, film.play.world.time));
                    an.push(p(&film.play.world, t));
                }
                let tt = 0.0;
                let own = film.anchors(&sh, tt);
                if path.is_none() || film.camera(&sh, tt).is_some() {
                    an.extend(own);
                }
                film.tick(&an);
                if k % 20 == 19 {
                    film.draw(&sh, 0.0, 0.0);
                }
            }
        }
        if !rid.is_empty() {
            sh["ride"] = json!(rid);
        }
        if film.camera(&sh, 0.0).is_none() {
            eprintln!("!! {id}: カメラの枠がありません（{rid}）");
            continue;
        }
        // 形ができるのを待つ
        for who in film.who.values_mut() {
            who.floor = None;
        }
        for _ in 0..sh.i("settle", if cont { 3 } else { 40 }) {
            film.draw(&sh, 0.0, 0.05);
            std::thread::sleep(std::time::Duration::from_millis(8));
        }
        let warm_t = c0.elapsed().as_secs_f64();
        let frames = (dur * FPS).round() as usize;
        let mut meta = vec![];
        let mut enc = if stills.is_none() {
            let mut ch = std::process::Command::new(&ffmpeg)
                .args(["-y", "-v", "error", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", &format!("{}x{}", size.0, size.1), "-r", "30", "-i", "-",
                       "-c:v", "libx264", "-preset", "veryfast", "-crf", "15", "-pix_fmt", "yuv420p"])
                .arg(out.join(format!("{id}.mp4"))).stdin(std::process::Stdio::piped()).spawn().expect("ffmpeg");
            let si = ch.stdin.take().unwrap();
            Some((ch, si))
        } else {
            None
        };
        for k in 0..frames {
            let t = k as f64 / FPS;
            let still = stills.as_ref().map(|s| s.iter().any(|x| (x * FPS).round() as usize == k || (*x < 0.0 && k + 1 == frames)));
            if still != Some(false) || k % 10 == 0 {
                film.draw(&sh, t, 1.0 / FPS);
            }
            meta.push(film.info(&sh, t));
            if let Some((_, si)) = &mut enc {
                let px = film.gfx.read_target().unwrap();
                si.write_all(&px).unwrap();
            } else if still == Some(true) {
                let px = film.gfx.read_target().unwrap();
                image::RgbImage::from_raw(size.0, size.1, px).unwrap().save(out.join(format!("{id}_{t:05.1}.png"))).unwrap();
            }
            let an = film.anchors(&sh, t);
            film.tick(&an);
            film.tick(&an);
        }
        if let Some((mut ch, si)) = enc {
            drop(si);
            ch.wait().unwrap();
            std::fs::write(out.join(format!("{id}.json")), Val::Array(meta).to_string()).unwrap();
        }
        last = id.clone();
        eprintln!("{id}: 用意 {warm_t:.1} 秒・撮影 {:.1} 秒（{frames} コマ）{rid} 構築物 {}", c0.elapsed().as_secs_f64() - warm_t, film.play.world.constructs.len());
    }
}

type PathFn = Box<dyn Fn(&World, f64) -> V3>;

/// 乗り物 id が時刻 t にいるはずの所
fn pre_anchor(w: &World, id: &str) -> Option<PathFn> {
    let p: Vec<String> = id.split('-').map(String::from).collect();
    let pc = w.planets[0].center;
    match p.first().map(|s| s.as_str()) {
        Some("mt") => {
            let k: usize = p[2].parse().ok()?;
            Some(Box::new(move |w, t| w.mega().unwrap().car_poses(w, k, t).0[1].1))
        }
        Some("mf") => {
            let (fi, j): (usize, i64) = (p[1].parse().ok()?, p[2].parse().ok()?);
            let n = { let m = w.mega()?; let n = m.ships.iter().position(|s| m.ferries[s.0].0 == fi && s.2 == j)?; n };
            Some(Box::new(move |w, t| w.mega().unwrap().ferry_pose(pc, n, t).1))
        }
        _ => None,
    }
}
