//! ムービーの道具（movies/）の、描く側：ゲームと同じ画面（`view`）を窓なしで開き、標準入力の命令どおりに物を置いて描き、
//! 画素を標準出力へ返す。場面・カメラ・仕上げは Python（movies/cinema）が受け持つ。
//!
//! やりとり（どちらの向きも同じ形）：`u32 JSON の長さ`・`u32 バイト列の長さ`・JSON・バイト列。命令の JSON は配列で、
//! 頂点などの大きな物は後ろのバイト列の中の場所（"at"・"n"）で指す。1 つ送るごとに 1 つ返る。
//! 命令の一覧は `Host::op`。`cargo run --example movie_host` だけで動かしても何も起きない（入力を待つ）。
use std::collections::HashMap;
use std::io::{Read, Write};
use std::rc::Rc;

use alpedia::client::gfx::{Gfx, ROOT};
use alpedia::mods::skinmodel::motion::{Motion, State};
use alpedia::mods::skinmodel::spring::Spring;
use alpedia::mods::skinmodel::vrm::{Material, Vrm};
use alpedia::util::v3::{self, V3};
use alpedia::util::{Val, ValExt};
use serde_json::json;

fn arr3(v: &Val, d: V3) -> V3 {
    match v.as_array() {
        Some(a) if a.len() >= 3 => [0, 1, 2].map(|k| a[k].as_f64().unwrap_or(d[k])),
        _ => d,
    }
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// 形を変える所だけの表：(頂点の番号, ずれ)
type Morph = Vec<(u32, [f32; 3])>;

/// 1 つの VRM（同じ人物どうしで共有）
struct Model {
    v: Vrm,
    texs: HashMap<usize, usize>,
    /// メッシュごと：表情の名前 → ずれ
    morphs: Vec<HashMap<String, Morph>>,
    /// 顔のメッシュか（陰影をなだらかにする）
    face: Vec<bool>,
}

impl Model {
    fn load(gfx: &mut Gfx, path: &str) -> Result<Model, String> {
        let v = Vrm::load(path)?;
        let mut texs = HashMap::new();
        for m in &v.materials {
            if let Some(ti) = m.texture {
                if !texs.contains_key(&ti) {
                    let (data, _) = v.image_bytes(ti)?;
                    texs.insert(ti, gfx.view.tex_bytes(data, false).ok_or("テクスチャを読めません")?);
                }
            }
        }
        // 表情の形は、ゲームの読み込みではまばたき以外を捨てるので、ここで読み直す（メッシュの並びは Vrm::meshes と同じ）
        let (mut morphs, mut face) = (vec![], vec![]);
        for nd in v.js.list("nodes") {
            let Some(mi) = nd.get("mesh").and_then(|x| x.as_u64()) else { continue };
            let gm = &v.js["meshes"][mi as usize];
            let mut seen: HashMap<String, ()> = HashMap::new();
            for pr in gm.list("primitives") {
                if pr.i("mode", 4) != 4 || seen.insert(format!("{}|{}", pr["attributes"], pr["targets"]), ()).is_some() {
                    continue;
                }
                let names = [&gm["extras"]["targetNames"], &pr["extras"]["targetNames"]].into_iter().find(|n| n.is_array()).cloned().unwrap_or(Val::Null);
                let mut out = HashMap::new();
                for (k, t) in pr.list("targets").iter().enumerate() {
                    let (Some(a), Some(name)) = (t.get("POSITION").and_then(|x| x.as_u64()), names[k].as_str()) else { continue };
                    let d = v.accessor(a as usize)?.2;
                    let m: Morph = d.chunks(3).enumerate().filter(|(_, c)| c.iter().any(|x| x.abs() > 1e-7))
                        .map(|(i, c)| (i as u32, [c[0] as f32, c[1] as f32, c[2] as f32])).collect();
                    if !m.is_empty() {
                        out.insert(name.to_string(), m);
                    }
                }
                morphs.push(out);
                face.push(gm.s("name", "").starts_with("Face"));
            }
        }
        if morphs.len() != v.meshes.len() {
            return Err(format!("{path}: メッシュの数が合いません（{} と {}）", morphs.len(), v.meshes.len()));
        }
        Ok(Model { v, texs, morphs, face })
    }
}

struct Part {
    mesh: usize,
    src: Vec<u32>,
    mat: Material,
    body: usize,
    shadow: usize,
    line: Option<usize>,
    buf: Vec<f32>,
}

struct Actor {
    model: Rc<Model>,
    motion: Motion,
    spring: Spring,
    root: usize,
    shadow: usize,
    lines: usize,
    parts: Vec<Part>,
}

impl Actor {
    fn new(gfx: &mut Gfx, model: Rc<Model>) -> Actor {
        let (root, shadow, lines) = (gfx.node(ROOT), gfx.node(ROOT), gfx.node(ROOT));
        let v = &model.v;
        let mut parts = vec![];
        for (mi, mesh) in v.meshes.iter().enumerate() {
            for (idx, mat_i) in &mesh.parts {
                let mat = v.materials.get((*mat_i).max(0) as usize).cloned().unwrap_or_default();
                let mut map: HashMap<u32, u32> = HashMap::new();
                let mut src: Vec<u32> = vec![];
                let tri: Vec<u32> = idx.iter().map(|&i| *map.entry(i).or_insert_with(|| {
                    src.push(i);
                    src.len() as u32 - 1
                })).collect();
                let (o, s) = mat.uv;
                let mut buf = vec![0f32; src.len() * 12];
                for (k, &i) in src.iter().enumerate() {
                    let t = mesh.uv[i as usize];
                    buf[k * 12 + 9] = mat.color[3] as f32;
                    buf[k * 12 + 10] = (t[0] as f64 * s[0] + o[0]) as f32;
                    buf[k * 12 + 11] = (1.0 - (t[1] as f64 * s[1] + o[1])) as f32;
                }
                let blend = mat.alpha == "BLEND";
                let tex = mat.texture.and_then(|t| model.texs.get(&t)).copied();
                let mut mk = |gfx: &mut Gfx, node: usize, tri: &[u32], line: bool| {
                    let m = gfx.raw_mesh(node);
                    let _ = gfx.view.mesh_set(m, &buf, Some(tri));
                    let _ = gfx.view.mesh_props(m, blend && !line, !blend || line, mat.double && !line, 0, if blend { 10 } else { 0 });
                    let _ = gfx.view.mesh_tex(m, 0, tex);
                    let _ = gfx.view.mesh_cutoff(m, if mat.alpha == "MASK" { mat.cutoff as f32 } else if line || blend { 0.35 } else { 0.0 });
                    m
                };
                let body = mk(gfx, root, &tri, false);
                if blend {
                    let _ = gfx.view.mesh_cutoff(body, 0.0);
                }
                let sh = mk(gfx, shadow, &tri, true);
                let _ = gfx.view.mesh_props(sh, false, true, true, 0, 0);
                // 輪郭の線：法線の向きに少しふくらませた形を、裏の面だけ描く（顔の中の線・まつ毛などの半透明は無し）
                let line = (!blend && !model.face[mi]).then(|| {
                    let rev: Vec<u32> = tri.chunks(3).flat_map(|t| [t[0], t[2], t[1]]).collect();
                    mk(gfx, lines, &rev, true)
                });
                parts.push(Part { mesh: mi, src, mat, body, shadow: sh, line, buf });
            }
        }
        for n in [root, shadow, lines] {
            gfx.show(n, false);
        }
        let (motion, spring) = (Motion::new(v), Spring::new(v));
        Actor { model, motion, spring, root, shadow, lines, parts }
    }

    /// 姿勢を決めて頂点を曲げる。戻り値：骨の位置（ワールド）
    fn pose(&mut self, gfx: &mut Gfx, q: &Val) -> Val {
        let on = q.b("show", true);
        for n in [self.root, self.shadow, self.lines] {
            gfx.show(n, on);
        }
        if !on {
            return Val::Null;
        }
        let model = self.model.clone();
        let v = &model.v;
        let dt = q.f("dt", 1.0 / 30.0);
        let scale = q.f("scale", 1.0);
        let vel = arr3(&q["vel"], [0.0; 3]);
        let st = State { speed: v3::norm(vel), tang: vel, on_ground: q.b("ground", true), flying: q.b("flying", false), vup: q.f("vup", 0.0),
                         seated: q.b("seated", false), ..Default::default() };
        let pose = q["pose"].clone();
        let em = move |_t: f64| pose.clone();
        let basis = &q["basis"];
        let w = [arr3(&basis[0], [1.0, 0.0, 0.0]), arr3(&basis[1], [0.0, 1.0, 0.0]), arr3(&basis[2], [0.0, 0.0, 1.0])];
        let bm = [self.motion.r, self.motion.u, self.motion.f];
        let mut rows = [[0.0; 3]; 3];
        for (i, row) in rows.iter_mut().enumerate() {
            for (j, x) in row.iter_mut().enumerate() {
                *x = (0..3).map(|k| bm[k][i] * w[k][j]).sum::<f64>() * scale;
            }
        }
        let feet = arr3(&q["pos"], [0.0; 3]);
        let warm = q.i("warm", 0);
        if warm > 0 {
            self.spring.reset();
        }
        let mut bones = vec![];
        let mut place = feet;
        for _ in 0..=warm {
            let (rot, hips, _, seat, _) = self.motion.update(&st, dt, Some(&em), 10.0);
            place = v3::madd(feet, w[1], -(self.motion.hips_h * scale - 0.08) * seat);
            bones = v.pose(&rot, Some(hips), Some((&mut self.spring, v3::transpose(&rows), place, dt)));
        }
        // 光：明るい面の向き・色、影の面の色、縁の光
        let f3 = |k: &str, d: V3| arr3(&q[k], d).map(|x| x as f32);
        let (kd, kc, fc, rc) = (f3("key", [0.4, 0.7, -0.6]), f3("key_col", [1.0; 3]), f3("fill_col", [0.85, 0.88, 1.0]), f3("rim_col", [0.2; 3]));
        let cam = arr3(&q["cam"], [0.0; 3]);
        let head_f = w[2].map(|x| x as f32);
        let holo = q.get("holo").and_then(|x| x.as_f64());
        let ew: Vec<(&String, f32)> = q["expr"].as_object().map(|o| o.iter().map(|(k, x)| (k, x.as_f64().unwrap_or(0.0) as f32)).filter(|x| x.1.abs() > 1e-3).collect()).unwrap_or_default();
        // メッシュごとに曲げる（位置・法線・明るさ・縁）
        let rowf = rows.map(|r| r.map(|x| x as f32));
        let rel = v3::sub(place, cam).map(|x| x as f32);
        let width = q.f("line", 0.0) as f32;
        let skinned: Vec<Vec<[f32; 11]>> = std::thread::scope(|sc| {
            let hs: Vec<_> = v.meshes.iter().enumerate().map(|(mi, m)| {
                let (bones, ew, morphs, face) = (&bones, &ew, &model.morphs[mi], model.face[mi]);
                sc.spawn(move || {
                    let mut pos = m.pos.clone();
                    for (name, k) in ew {
                        for (i, d) in morphs.get(*name).into_iter().flatten() {
                            for c in 0..3 {
                                pos[*i as usize][c] += d[c] * k;
                            }
                        }
                    }
                    pos.iter().zip(&m.nrm).zip(m.joints.iter().zip(&m.weights)).map(|((p, n), (j, wt))| {
                        let mut mm = [0f32; 12];
                        for t in 0..4 {
                            if wt[t] != 0.0 {
                                let b = &bones[j[t] as usize * 12..][..12];
                                for q in 0..12 {
                                    mm[q] += b[q] * wt[t];
                                }
                            }
                        }
                        let mut o = [0f32; 11];
                        for r in 0..3 {
                            o[r] = mm[r * 4] * p[0] + mm[r * 4 + 1] * p[1] + mm[r * 4 + 2] * p[2] + mm[r * 4 + 3];
                            o[3 + r] = mm[r * 4] * n[0] + mm[r * 4 + 1] * n[1] + mm[r * 4 + 2] * n[2];
                        }
                        let nl = (o[3] * o[3] + o[4] * o[4] + o[5] * o[5]).sqrt().max(1e-9);
                        let mul = |a: [f32; 3]| [0, 1, 2].map(|c| a[0] * rowf[0][c] + a[1] * rowf[1][c] + a[2] * rowf[2][c]);
                        let unit = |a: [f32; 3]| {
                            let l = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt().max(1e-9);
                            a.map(|x| x / l)
                        };
                        let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
                        let nw = unit(mul([o[3] / nl, o[4] / nl, o[5] / nl]));
                        let pw = mul([o[0], o[1], o[2]]);
                        let view = unit([-(pw[0] + rel[0]), -(pw[1] + rel[1]), -(pw[2] + rel[2])]);
                        let ndv = dot(nw, view);
                        // 顔は、細かいでこぼこの影が出ないように、顔の向きに寄せた法線で明るさを決める
                        let ns = if face { unit([0, 1, 2].map(|c| nw[c] * 0.45 + head_f[c] * 0.55)) } else { nw };
                        let ndl = dot(ns, kd);
                        o[6] = smoothstep(-0.05, 0.12, ndl);
                        o[7] = (1.0 - ndv.max(0.0)).powi(3) * (0.4 + 0.6 * smoothstep(-0.3, 0.4, -dot(nw, kd)));
                        o[8] = (1.0 - ndv.abs()).powi(2);
                        // 線の太さは遠さに合わせる（画面の上でだいたい同じ太さに）
                        o[9] = (dot(pw.map(|x| x), pw) + 2.0 * dot(pw, rel) + dot(rel, rel)).max(0.0).sqrt();
                        o[10] = nl;
                        o
                    }).collect()
                })
            }).collect();
            hs.into_iter().map(|h| h.join().unwrap()).collect()
        });
        let flat = q.get("flat").filter(|x| x.is_array()).map(|x| arr3(x, [0.0; 3]).map(|c| c as f32));
        let line_col = f3("line_col", [0.05, 0.04, 0.08]);
        let shadow = q.get("shadow").filter(|x| x.is_object());
        for p in &mut self.parts {
            let sk = &skinned[p.mesh];
            let col = p.mat.color.map(|x| x as f32);
            // 影の面の色：VRM の色のままだと肌の影が赤すぎるので、同じ明るさの灰色へ半分寄せる
            let sh = p.mat.shade.map(|x| x as f32);
            let sl = (sh[0] * 0.3 + sh[1] * 0.59 + sh[2] * 0.11).max(0.62);
            let shade = sh.map(|x| x * 0.45 + sl * 0.55);
            for (k, &i) in p.src.iter().enumerate() {
                let (s, o) = (&sk[i as usize], &mut p.buf[k * 12..k * 12 + 12]);
                o[..6].copy_from_slice(&s[..6]);
                if holo.is_some() {
                    o[6] = s[8];
                    o[7] = s[1] * scale as f32;
                    o[8] = col[0] * 0.3 + col[1] * 0.59 + col[2] * 0.11;
                    o[9] = holo.unwrap() as f32;
                } else {
                    for c in 0..3 {
                        let lit = shade[c] * fc[c] * (1.0 - s[6]) + kc[c] * s[6] + rc[c] * s[7] * 1.5;
                        o[6 + c] = flat.map_or(lit * col[c], |f| f[c]);
                    }
                    o[9] = col[3];
                }
            }
            let gv = &mut gfx.view;
            let _ = gv.mesh_set(p.body, &p.buf, None);
            let blend = p.mat.alpha == "BLEND";
            if holo.is_some() {
                let _ = gv.mesh_props(p.body, false, false, p.mat.double, 0, 120);
                let _ = gv.mesh_add(p.body, true);
                let _ = gv.mesh_holo(p.body, true, q.f("t", 0.0) as f32);
            } else {
                let _ = gv.mesh_props(p.body, blend, !blend, p.mat.double, 0, if blend { 10 } else { 0 });
                let _ = gv.mesh_add(p.body, false);
                let _ = gv.mesh_holo(p.body, false, 0.0);
            }
            // べた塗りの影法師は、テクスチャの色を使わない
            let tex = p.mat.texture.and_then(|t| model.texs.get(&t)).copied();
            let _ = gv.mesh_tex(p.body, 0, if flat.is_some() && p.mat.alpha == "OPAQUE" { None } else { tex });
            if let Some(m) = p.line {
                if width > 0.0 && holo.is_none() {
                    let mut b = p.buf.clone();
                    for (k, &i) in p.src.iter().enumerate() {
                        let s = &sk[i as usize];
                        let d = width * s[9].clamp(0.4, 12.0) / s[10] / scale as f32;
                        for c in 0..3 {
                            b[k * 12 + c] += s[3 + c] * d;
                            b[k * 12 + 6 + c] = line_col[c];
                        }
                    }
                    let _ = gv.mesh_set(m, &b, None);
                }
            }
            if let Some(sh) = shadow {
                let c = arr3(&sh["col"], [0.0; 3]);
                let mut b = p.buf.clone();
                for o in b.chunks_mut(12) {
                    for k in 0..3 {
                        o[6 + k] = c[k] as f32;
                    }
                    o[9] = 1.0;
                }
                let _ = gv.mesh_set(p.shadow, &b, None);
                let _ = gv.mesh_tex(p.shadow, 0, None);
            }
        }
        let t = v3::sub(place, cam);
        let m = [rows[0][0], rows[0][1], rows[0][2], 0.0, rows[1][0], rows[1][1], rows[1][2], 0.0, rows[2][0], rows[2][1], rows[2][2], 0.0, t[0], t[1], t[2], 1.0];
        gfx.set_mat(self.root, &m);
        gfx.set_mat(self.lines, &m);
        gfx.show(self.lines, width > 0.0 && holo.is_none());
        gfx.show(self.shadow, shadow.is_some());
        if let Some(sh) = shadow {
            // 床 y = h へ、光の向き d に沿ってつぶす：p' = p - d (p.y - h) / d.y
            let d = arr3(&sh["dir"], [0.3, -1.0, 0.3]);
            let h = sh.f("y", 0.0) - cam[1] + 0.006;
            let sq = |p: V3, w1: f64| -> V3 {
                let k = (p[1] - h * w1) / d[1];
                [p[0] - d[0] * k, h * w1, p[2] - d[2] * k]
            };
            let r = rows.map(|r| sq(r, 0.0));
            let o = sq(t, 1.0);
            gfx.set_mat(self.shadow, &[r[0][0], r[0][1], r[0][2], 0.0, r[1][0], r[1][1], r[1][2], 0.0, r[2][0], r[2][1], r[2][2], 0.0, o[0], o[1], o[2], 1.0]);
        }
        // 骨の位置
        let mut out = serde_json::Map::new();
        for b in ["head", "neck", "chest", "hips", "leftHand", "rightHand", "leftEye", "rightEye", "leftFoot", "rightFoot"] {
            let Some(&nd) = v.human.get(b) else { continue };
            let Some(j) = v.joint_node.iter().position(|&x| x == nd) else { continue };
            let p = v.bone_pos(b);
            let bj = &bones[j * 12..j * 12 + 12];
            let q: V3 = [0, 1, 2].map(|r| bj[r * 4] as f64 * p[0] + bj[r * 4 + 1] as f64 * p[1] + bj[r * 4 + 2] as f64 * p[2] + bj[r * 4 + 3] as f64);
            out.insert(b.into(), json!([0, 1, 2].map(|c| q[0] * rows[0][c] + q[1] * rows[1][c] + q[2] * rows[2][c] + place[c])));
        }
        Val::Object(out)
    }
}

#[derive(Default)]
struct Host {
    gfx: Option<Gfx>,
    /// Python 側の番号 → (ノード, メッシュ)
    meshes: HashMap<u64, (usize, usize)>,
    texs: HashMap<u64, usize>,
    models: HashMap<String, Rc<Model>>,
    actors: HashMap<u64, Actor>,
}

fn floats(bin: &[u8], at: usize, n: usize) -> Vec<f32> {
    bin[at..at + n * 4].chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect()
}

impl Host {
    fn op(&mut self, q: &Val, bin: &[u8], out: &mut Vec<u8>) -> Result<Val, String> {
        let id = q["id"].as_u64().unwrap_or(0);
        let at = |k: &str| q.i(k, 0) as usize;
        if q.s("op", "") == "init" {
            let mut g = Gfx::new(320, 180, "Alpedia movies", false, false)?;
            g.set_target(at("w") as u32, at("h") as u32)?;
            self.gfx = Some(g);
            return Ok(Val::Null);
        }
        if q.s("op", "") == "voxels" {
            return voxels(q.s("name", ""));
        }
        let g = self.gfx.as_mut().ok_or("init がまだです")?;
        match q.s("op", "") {
            "tex" => {
                let (w, h) = (at("w"), at("h"));
                let t = g.tex_rgba(w as u32, h as u32, &bin[at("at")..at("at") + w * h * 4], q.b("nearest", false)).ok_or("テクスチャを作れません")?;
                self.texs.insert(id, t);
            }
            "mesh" => {
                let (_, m) = *self.meshes.entry(id).or_insert_with(|| {
                    let n = g.node(ROOT);
                    (n, g.raw_mesh(n))
                });
                let v = floats(bin, at("at"), at("n"));
                let tri: Option<Vec<u32>> = q.get("tn").map(|_| bin[at("ta")..at("ta") + at("tn") * 4].chunks_exact(4)
                    .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect());
                g.view.mesh_set(m, &v, tri.as_deref())?;
            }
            "props" => {
                let (_, m) = *self.meshes.get(&id).ok_or("メッシュがありません")?;
                g.view.mesh_props(m, q.b("blend", false), q.b("depth_write", true), q.b("two_sided", true), q.i("offset", 0) as i32, q.i("bin", 0) as i32)?;
                g.view.mesh_add(m, q.b("add", false))?;
                for (s, k) in ["tex0", "tex1"].iter().enumerate() {
                    let t = q.get(*k).and_then(|x| x.as_u64()).and_then(|t| self.texs.get(&t)).copied();
                    g.view.mesh_tex(m, s, t)?;
                }
            }
            "node" => {
                let (n, _) = *self.meshes.get(&id).ok_or("メッシュがありません")?;
                if let Some(a) = q["mat"].as_array() {
                    let mut m = [0.0; 16];
                    for (x, y) in m.iter_mut().zip(a) {
                        *x = y.as_f64().unwrap_or(0.0);
                    }
                    g.set_mat(n, &m);
                }
                if let Some(on) = q["show"].as_bool() {
                    g.show(n, on);
                }
                if let Some(t) = q["tint"].as_array() {
                    g.tint(n, [0, 1, 2, 3].map(|k| t[k].as_f64().unwrap_or(1.0) as f32));
                }
            }
            "actor" => {
                let path = q.s("path", "").to_string();
                if !self.models.contains_key(&path) {
                    let m = Model::load(g, &path)?;
                    self.models.insert(path.clone(), Rc::new(m));
                }
                self.actors.insert(id, Actor::new(g, self.models[&path].clone()));
                let m = &self.models[&path];
                let mut names: Vec<&String> = m.morphs.iter().flat_map(|x| x.keys()).collect();
                names.sort();
                names.dedup();
                let a = &self.actors[&id];
                return Ok(json!({"morphs": names, "hips": a.motion.hips_h, "head": v3::dot(v3::sub(m.v.bone_pos("head"), m.v.bounds().0), a.motion.u)}));
            }
            "pose" => return Ok(self.actors.get_mut(&id).ok_or("役者がいません")?.pose(g, q)),
            "camera" => {
                g.camera([0.0; 3], arr3(&q["fwd"], [0.0, 0.0, 1.0]), arr3(&q["up"], [0.0, 1.0, 0.0]), q.f("fov", 40.0), q.f("near", 0.1));
                g.set_dof(q.f("focus", 10.0) as f32, q.f("aperture", 0.0) as f32, q.f("max_blur", 14.0) as f32);
                let c = arr3(&q["clear"], [0.0; 3]);
                g.set_clear(c[0], c[1], c[2]);
                let f = arr3(&q["fog"], c);
                g.set_fog(f[0], f[1], f[2], q.f("density", 0.0));
            }
            "render" => {
                let _ = g.pump();
                g.render();
                out.extend(g.read_target()?);
            }
            o => return Err(format!("知らない命令: {o}")),
        }
        Ok(Val::Null)
    }
}

/// ゲームの構築物のブロック（物語の舞台と同じ形）：[[x, y, z, r, g, b, 光るか], …]
fn voxels(name: &str) -> Result<Val, String> {
    use alpedia::mods::story::{sites, space};
    let v = match name {
        "luminous" => sites::ship_voxels(false, false),
        "luminous_boosters" => sites::ship_voxels(false, true),
        "pod" => sites::pod_voxels(),
        "rocket" => sites::rocket_voxels(),
        "beacon" => sites::beacon_voxels(),
        "crane" => sites::crane_voxels(),
        "kdrone" => sites::kdrone_voxels(),
        "robot" => space::robot_voxels("aluminum", "steel", false, false),
        "krobot" => space::krobot_voxels(),
        "interceptor" => space::interceptor_voxels(),
        n => return Err(format!("構築物 {n} はありません")),
    };
    let reg = alpedia::core::registry::Registry::load(&["story".to_string()]);
    Ok(Val::Array(v.iter().map(|(c, m, d)| {
        let def = d.as_ref().and_then(|d| d["def"].as_str()).unwrap_or("");
        let col = reg.device(def).and_then(|x| x.v3("color")).unwrap_or_else(|| reg.material_color(m));
        json!([c[0], c[1], c[2], col[0], col[1], col[2], def])
    }).collect()))
}

fn main() {
    alpedia::util::log::setup("WARN", false);
    let mut h = Host::default();
    let (mut si, mut so) = (std::io::stdin().lock(), std::io::stdout().lock());
    loop {
        let mut head = [0u8; 8];
        if si.read_exact(&mut head).is_err() {
            return; // 相手が閉じた
        }
        let n = |k: usize| u32::from_le_bytes([head[k], head[k + 1], head[k + 2], head[k + 3]]) as usize;
        let (mut js, mut bin) = (vec![0u8; n(0)], vec![0u8; n(4)]);
        si.read_exact(&mut js).expect("命令");
        si.read_exact(&mut bin).expect("命令の中身");
        let ops: Val = serde_json::from_slice(&js).expect("命令の JSON");
        let mut out = vec![];
        let res: Vec<Val> = ops.as_array().into_iter().flatten().map(|q| h.op(q, &bin, &mut out).unwrap_or_else(|e| json!({"error": format!("{}: {e}", q.s("op", "?"))}))).collect();
        let js = Val::Array(res).to_string();
        for b in [&(js.len() as u32).to_le_bytes()[..], &(out.len() as u32).to_le_bytes()[..], js.as_bytes(), &out] {
            so.write_all(b).expect("返事");
        }
        so.flush().expect("返事");
    }
}
