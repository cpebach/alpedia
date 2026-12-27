//! VRM のモデルを描く：骨の行列を画面（`View::skin_pose`）に渡し、画面が頂点を曲げる（陰影はトゥーン調）。
//!
//! ワールドを始めるときに、形（頂点・骨の重み）とテクスチャを全部渡しておく（プレイ中にファイルを読まない。
//! テクスチャは画像ファイルの中身のまま渡し、初めて描くときに読み解く）。
//! 毎フレームの仕事は、モーションから骨の行列を求めて渡すことと、置く位置を決めることだけ。

use std::collections::HashMap;
use std::rc::Rc;

use super::motion::{Motion, State};
use super::spring::Spring;
use super::vrm::{Material, Vrm};
use crate::client::gfx::Gfx;
use crate::util::v3::{self, V3};
use crate::util::{Val, ValExt};

/// 1 つの VRM の、描くための形とテクスチャ（画面に 1 回だけ渡す。体ごとに材質ごとの部品を作る）
pub struct VrmModel {
    pub v: Vrm,
    pub scale: f64,
    pub sun: V3,
    /// 画像の番号 → テクスチャ
    texs: HashMap<usize, usize>,
    /// (形の番号, self.v.meshes の番号)
    geoms: Vec<(usize, usize)>,
}

impl VrmModel {
    pub fn new(gfx: &mut Gfx, defn: &Val, vrm: Vrm, sun: V3) -> Result<VrmModel, String> {
        let mut texs = HashMap::new();
        for m in &vrm.materials {
            if let Some(ti) = m.texture {
                if texs.contains_key(&ti) {
                    continue;
                }
                let (data, _) = vrm.image_bytes(ti)?;
                let tid = gfx.view.tex_bytes(data, false).ok_or_else(|| format!("テクスチャ {ti} を読めません"))?;
                texs.insert(ti, tid);
            }
        }
        let mut geoms = vec![];
        for (k, mesh) in vrm.meshes.iter().enumerate() {
            let pos: Vec<f32> = mesh.pos.iter().flatten().copied().collect();
            let nrm: Vec<f32> = mesh.nrm.iter().flatten().copied().collect();
            let joints: Vec<u32> = mesh.joints.iter().flatten().copied().collect();
            let weights: Vec<f32> = mesh.weights.iter().flatten().copied().collect();
            let morph: Vec<f32> = mesh.morph.iter().flatten().copied().collect();
            let gid = gfx.view.skin_geom(&pos, &nrm, &joints, &weights, &morph)?;
            geoms.push((gid, k));
        }
        Ok(VrmModel { v: vrm, scale: defn.f("model_scale", 1.0), sun, texs, geoms })
    }
}

/// 体の状態（プレイヤーと、登場人物の MOD の人物（NPC）の両方から作る）
#[derive(Clone, Debug, Default)]
pub struct BodyState {
    pub pos: V3,
    pub up: V3,
    pub vel: V3,
    pub ground_vel: V3,
    pub radius: f64,
    pub on_ground: bool,
    pub jetpack: bool,
    pub in_water: f64,
    pub seated: bool,
    pub pitch: f64,
    /// 見ている向き
    pub look_fwd: V3,
    /// カメラモードで決めた体の向き（あれば）
    pub face_dir: Option<V3>,
    /// モーションの名前（空なら無し）と、始めた時刻（`super::mono()`）
    pub emote: String,
    pub emote_t0: f64,
}

impl BodyState {
    pub fn of_player(p: &crate::core::player::Player) -> BodyState {
        BodyState {
            pos: p.pos, up: p.up, vel: p.vel, ground_vel: p.ground_vel, radius: p.radius(), on_ground: p.on_ground, jetpack: p.jetpack,
            in_water: p.in_water, seated: p.seated.is_some(), pitch: p.pitch, look_fwd: p.look_fwd, face_dir: p.face_dir,
            emote: p.emote.clone(), emote_t0: p.emote_t0,
        }
    }
}

/// 1 人の体（VRM）
pub struct VrmBody {
    pub model: Rc<VrmModel>,
    motion: Motion,
    spring: Spring,
    shown: bool,
    face: Option<V3>,
    pub root: usize,
    parts: Vec<usize>,
}

fn default_material() -> Material {
    Material::default()
}

impl VrmBody {
    pub fn new(gfx: &mut Gfx, parent: usize, model: Rc<VrmModel>) -> Result<VrmBody, String> {
        let v = &model.v;
        let root = gfx.node(parent);
        let mut parts = vec![];
        for &(gid, mi) in &model.geoms {
            let mesh = &v.meshes[mi];
            let mut uvs: HashMap<[u64; 4], Vec<f32>> = HashMap::new();
            for (idx, mat_i) in &mesh.parts {
                let mt = if *mat_i >= 0 { v.materials.get(*mat_i as usize).cloned() } else { None }.unwrap_or_else(default_material);
                let ((ox, oy), (sx, sy)) = ((mt.uv.0[0], mt.uv.0[1]), (mt.uv.1[0], mt.uv.1[1]));
                let key = [ox.to_bits(), oy.to_bits(), sx.to_bits(), sy.to_bits()];
                let uv = uvs.entry(key).or_insert_with(|| {
                    let mut out = Vec::with_capacity(mesh.uv.len() * 2);
                    for t in &mesh.uv {
                        out.push((t[0] as f64 * sx + ox) as f32);
                        out.push((1.0 - (t[1] as f64 * sy + oy)) as f32); // 今までの画面と同じ向き（テクスチャは上下を返して渡す）
                    }
                    out
                });
                let m = gfx.raw_mesh(root);
                let col = mt.color.map(|x| x as f32);
                let shade = mt.shade.map(|x| x as f32);
                let pid = gfx.view.skin_part(gid, m, idx, uv, col, shade)?;
                let blend = mt.alpha == "BLEND";
                let _ = gfx.view.mesh_props(m, blend, !blend, mt.double, 0, if blend { 10 } else { 0 });
                if let Some(t) = mt.texture.and_then(|t| model.texs.get(&t)) {
                    let _ = gfx.view.mesh_tex(m, 0, Some(*t));
                }
                if mt.alpha == "MASK" {
                    let _ = gfx.view.mesh_cutoff(m, mt.cutoff as f32);
                }
                parts.push(pid);
            }
        }
        gfx.show(root, false);
        let motion = Motion::new(v);
        let spring = Spring::new(v);
        Ok(VrmBody { model, motion, spring, shown: false, face: None, root, parts })
    }

    fn state(st: &BodyState) -> State {
        let up = st.up;
        let rel = v3::sub(st.vel, st.ground_vel);
        let vup = v3::dot(rel, up);
        let tang = v3::madd(rel, up, -vup);
        State { speed: v3::norm(tang), vup, tang, on_ground: st.on_ground, flying: st.jetpack && !st.on_ground, water: st.in_water,
                seated: st.seated, pitch: st.pitch }
    }

    /// 体の向きを want（地面に沿った方向）へなめらかに回す
    fn turn(&mut self, up: V3, want: V3, dt: f64) {
        let face = self.face.unwrap_or(want);
        let mut f = v3::madd(face, up, -v3::dot(face, up));
        if v3::norm(f) < 1e-6 {
            f = want;
        }
        f = v3::scl(f, 1.0 / v3::norm(f).max(1e-12));
        let r = v3::cross(up, f);
        let ang = v3::dot(want, r).atan2(v3::dot(want, f));
        let step = ang * (1.0 - (-dt * 10.0).exp());
        self.face = Some(v3::add(v3::scl(f, step.cos()), v3::scl(r, step.sin())));
    }

    /// 毎フレーム：origin は浮動原点（カメラの位置）
    pub fn update(&mut self, gfx: &mut Gfx, origin: V3, st: &BodyState, shown: bool, dt: f64) {
        if !shown {
            if self.shown {
                gfx.show(self.root, false);
                self.shown = false;
            }
            return;
        }
        if !self.shown {
            self.spring.reset(); // 見えていなかった間の動きで髪が跳ねないように
            self.shown = true;
        }
        let up = v3::unit_or(st.up, [0.0, 1.0, 0.0]);
        let cam_f = st.look_fwd;
        let ms = Self::state(st);
        if self.face.is_none() {
            self.face = Some(cam_f);
        }
        let want = if let Some(fd) = st.face_dir {
            fd // カメラモードで決めた体の向き
        } else if ms.seated {
            cam_f
        } else if ms.speed > 0.6 {
            v3::scl(ms.tang, 1.0 / ms.speed)
        } else {
            self.face.unwrap_or(cam_f)
        };
        let want = v3::madd(want, up, -v3::dot(want, up));
        if v3::norm(want) > 1e-6 {
            self.turn(up, v3::scl(want, 1.0 / v3::norm(want)), dt);
        }
        let emote = if st.emote.is_empty() { None } else { super::emote(&st.emote) };
        let et = super::mono() - st.emote_t0;
        let (rot, hips, blink, seat, face_off) = self.motion.update(&ms, dt, emote.as_deref(), et);
        // 置き方：モデルの (右, 上, 前) → ワールドの (右, 上, 体の向き)
        let mut f = self.face.unwrap_or(cam_f);
        if face_off != 0.0 {
            f = v3::sub(v3::scl(f, face_off.cos()), v3::scl(v3::cross(up, f), face_off.sin())); // 左回り +
        }
        let right = v3::cross(up, f); // ゲームの「右」（コアの look_vectors と同じ）
        let bm = [self.motion.r, self.motion.u, self.motion.f];
        let w = [right, up, f];
        let sc = self.model.scale;
        // rows = Bm^T W * scale（行ベクトルにかける形）
        let mut rows = [[0.0; 3]; 3];
        for (i, row) in rows.iter_mut().enumerate() {
            for (j, x) in row.iter_mut().enumerate() {
                *x = (0..3).map(|k| bm[k][i] * w[k][j]).sum::<f64>() * sc;
            }
        }
        let feet = v3::madd(st.pos, up, -st.radius);
        let drop = (self.motion.hips_h * sc - 0.08) * seat;
        let place = v3::madd(feet, up, -drop); // ワールドでの足もと（座ると下げる）
        let a = v3::transpose(&rows);
        let m = self.model.v.pose(&rot, Some(hips), Some((&mut self.spring, a, place, dt)));
        // 光の向きを形の座標へ（行ベクトルにかける形の逆）
        let sun = super::vrm::m3v(&rows, gfx.view.figure_light().unwrap_or(self.model.sun));
        gfx.view.skin_pose(&self.parts, &m, blink as f32, sun.map(|x| x as f32));
        let t = v3::sub(place, origin);
        gfx.set_mat(self.root, &[rows[0][0], rows[0][1], rows[0][2], 0.0, rows[1][0], rows[1][1], rows[1][2], 0.0, rows[2][0], rows[2][1],
                                 rows[2][2], 0.0, t[0], t[1], t[2], 1.0]);
        gfx.show(self.root, true);
    }

    pub fn destroy(&mut self, gfx: &mut Gfx) {
        for pid in self.parts.drain(..) {
            gfx.view.skin_part_remove(pid);
        }
        gfx.remove(self.root);
    }
}
