//! ミサイル・砲塔のビーム・爆発を描く。毎フレーム頂点を作り直す（数は多くても数十）。

use crate::client::addon::{ClientAddon, ClientCx};
use crate::client::gfx::{DynMesh, Gfx, ROOT};
use crate::client::play::render::quad_tris;
use crate::client::ui::Overlay;
use crate::client_any;
use crate::util::v3::{self, V3};

use super::WeaponsAddon;

const FACES: [(usize, f64); 6] = [(0, 1.0), (0, -1.0), (1, 1.0), (1, -1.0), (2, 1.0), (2, -1.0)];

/// 箱 1 つの頂点（24 個 × 12）を out に足す。a は行が軸
fn push_box(out: &mut Vec<f32>, c: V3, a: &[V3; 3], e: V3, col: V3, alpha: f64) {
    for &(ax, sg) in &FACES {
        let (a1, a2) = ((ax + 1) % 3, (ax + 2) % 3);
        let n = v3::scl(a[ax], sg);
        let u = v3::scl(a[a1], e[a1]);
        let v = v3::scl(a[a2], e[a2]);
        let cc = v3::add(c, v3::scl(n, e[ax]));
        let corners = [
            v3::sub(v3::sub(cc, u), v),
            v3::sub(v3::add(cc, u), v),
            v3::add(v3::add(cc, u), v),
            v3::add(v3::sub(cc, u), v),
        ];
        for p in corners {
            out.extend_from_slice(&[
                p[0] as f32, p[1] as f32, p[2] as f32,
                n[0] as f32, n[1] as f32, n[2] as f32,
                col[0] as f32, col[1] as f32, col[2] as f32,
                alpha as f32, 0.0, 0.0,
            ]);
        }
    }
}

/// 向き d を前（3 行目）にする行列（行が軸）
fn frame(d: V3) -> [V3; 3] {
    let n = v3::norm(d);
    let f = if n > 1e-9 { v3::scl(d, 1.0 / n) } else { [0.0, 0.0, 1.0] };
    let rf = if f[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
    let r = v3::unit(v3::cross(rf, f));
    let u = v3::cross(f, r);
    [r, u, f]
}

const EYE: [V3; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

pub struct WeaponsClient {
    solid: DynMesh,
    glow: DynMesh,
    /// 今入っている四角の数（solid, glow）
    n: [usize; 2],
}

pub fn client_addon(cx: &mut ClientCx<'_>) -> Result<Box<dyn ClientAddon>, String> {
    let solid = cx.gfx.dyn_mesh(ROOT);
    let glow = cx.gfx.dyn_mesh(ROOT);
    cx.gfx.set_blend(glow.node, true);
    cx.gfx.set_add(glow.node, true); // 光：足し算で重ねる
    cx.gfx.set_depth_write(glow.node, false);
    cx.gfx.set_bin(glow.node, 20);
    Ok(Box::new(WeaponsClient { solid, glow, n: [usize::MAX; 2] }))
}

impl WeaponsClient {
    fn set(&mut self, gfx: &mut Gfx, slot: usize, v: &[f32]) {
        let mesh = if slot == 0 { &mut self.solid } else { &mut self.glow };
        let nq = v.len() / 48;
        let r = if nq != self.n[slot] { mesh.set(gfx, v, Some(&quad_tris(nq))) } else if nq > 0 { mesh.set(gfx, v, None) } else { Ok(()) };
        if let Err(e) = r {
            log::warn!(target: "weapons", "{e}");
        }
        self.n[slot] = nq;
    }
}

impl ClientAddon for WeaponsClient {
    client_any!();
    fn name(&self) -> &str {
        "weapons"
    }
    fn update(&mut self, cx: &mut ClientCx<'_>, _dt: f64, _far: f64) {
        let origin = cx.origin;
        let (mut solid, mut glow) = (vec![], vec![]);
        {
            let w = &cx.play.world;
            let Some(pack) = w.addon_ref::<WeaponsAddon>("weapons") else { return };
            let t = w.time;
            for m in &pack.missiles {
                let c = v3::sub(m.p, origin);
                let a = frame(m.v);
                push_box(&mut solid, c, &a, [0.22, 0.22, 0.9], [0.78, 0.78, 0.82], 1.0);
                // 噴射の光（後ろ）
                let back = v3::sub(c, v3::scl(a[2], 1.3));
                push_box(&mut glow, back, &a, [0.35, 0.35, 0.6], [1.0, 0.55, 0.15], 0.9);
                push_box(&mut glow, v3::sub(back, v3::scl(a[2], 1.2)), &a, [0.6, 0.6, 1.2], [1.0, 0.35, 0.1], 0.35);
            }
            for (kind, p, q, t0) in &pack.effects {
                let age = t - t0;
                if age < 0.0 {
                    continue;
                }
                match (kind.as_str(), q) {
                    ("beam" | "beam_e" | "lance" | "lance_e" | "lance_big" | "warn", Some(q)) => {
                        // (芯の半分の太さ, まわりの光の太さ, 消えるまでの秒, 芯の色, 光の色)
                        let (r0, r1, life, c0, c1) = match kind.as_str() {
                            "beam" => (0.12, 0.35, 0.25, [0.4, 0.95, 1.0], [0.2, 0.6, 1.0]),
                            "beam_e" => (0.1, 0.3, 0.3, [1.0, 0.45, 0.3], [1.0, 0.2, 0.1]),
                            "lance" => (0.35, 1.0, 0.35, [0.6, 0.95, 1.0], [0.2, 0.55, 1.0]),
                            "lance_e" => (0.35, 1.0, 0.4, [1.0, 0.5, 0.35], [1.0, 0.18, 0.1]),
                            "lance_big" => (3.0, 8.0, 0.9, [1.0, 0.75, 0.65], [1.0, 0.16, 0.12]),
                            _ => (0.15, 0.6, 0.45, [1.0, 0.15, 0.1], [1.0, 0.1, 0.08]), // warn：これから撃つ線
                        };
                        let a = (1.0 - age / life).max(0.0);
                        if a <= 0.0 {
                            continue;
                        }
                        let mid = v3::sub(v3::scl(v3::add(*p, *q), 0.5), origin);
                        let f = frame(v3::sub(*q, *p));
                        let l = v3::norm(v3::sub(*q, *p)) / 2.0;
                        push_box(&mut glow, mid, &f, [r0, r0, l], c0, a);
                        push_box(&mut glow, mid, &f, [r1, r1, l], c1, a * 0.35);
                    }
                    ("boom" | "burst" | "blast" | "spark" | "launch" | "charge", _) => {
                        // (消えるまでの秒, 始めの大きさ, 広がる大きさ)
                        let (life, s0, s1) = match kind.as_str() {
                            "boom" => (1.2, 1.0, 7.0),
                            "burst" => (1.4, 2.0, 11.0),
                            "blast" => (1.6, 6.0, 42.0),
                            "spark" => (0.6, 0.5, 2.0),
                            "charge" => (0.75, 0.3, 2.2),
                            _ => (0.5, 0.6, 2.5),
                        };
                        if age > life {
                            continue;
                        }
                        let k = age / life;
                        let size = s0 + s1 * if matches!(kind.as_str(), "boom" | "burst" | "blast") { k.sqrt() } else { k };
                        let (col, a) = match kind.as_str() {
                            "launch" => ([0.9, 0.9, 0.95], (1.0 - k) * 0.55),
                            "charge" => ([1.0, 0.12, 0.08], 0.35 + 0.6 * k), // だんだん強く光る
                            _ => ([1.0, 0.55 * (1.0 - k) + 0.25, 0.15], (1.0 - k) * 0.55),
                        };
                        let c = v3::sub(*p, origin);
                        for rot in [EYE, frame([1.0, 1.0, 0.3])] {
                            push_box(&mut glow, c, &rot, [size * 0.5; 3], col, a);
                        }
                    }
                    _ => {}
                }
            }
        }
        self.set(cx.gfx, 0, &solid);
        for r in glow.chunks_exact_mut(12) {
            r[3..6].fill(0.0); // 光：夜も同じ明るさ
        }
        self.set(cx.gfx, 1, &glow);
    }
    fn destroy(&mut self, gfx: &mut Gfx, _hud: &mut Overlay) {
        self.solid.remove(gfx);
        self.glow.remove(gfx);
    }
}
