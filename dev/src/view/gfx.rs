//! GPU の下まわり：wgpu の装置・パイプライン・描画のスレッド・窓の外の画（ムービーの道具）と、
//! 場面の入れ物（ノード・メッシュ・テクスチャ・フォント・骨で曲げる形）。

use std::collections::HashMap;
use std::sync::Arc;

use wgpu::util::DeviceExt;
use winit::window::Window;

pub(super) const IDENT: [f32; 16] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

pub(super) fn mat_mul(a: &[f32; 16], b: &[f32; 16]) -> [f32; 16] {
    // 列優先：(A B)[c][r] = Σ A[k][r] B[c][k]
    let mut o = [0.0; 16];
    for c in 0..4 {
        for r in 0..4 {
            let mut s = 0.0;
            for k in 0..4 {
                s += a[k * 4 + r] * b[c * 4 + k];
            }
            o[c * 4 + r] = s;
        }
    }
    o
}

pub(super) struct Node {
    pub(super) parent: Option<usize>,
    pub(super) local: [f32; 16],
    pub(super) visible: bool,
    pub(super) alive: bool,
    pub(super) tint: [f32; 4],
}

pub(super) struct Mesh {
    pub(super) node: usize,
    pub(super) verts: Vec<f32>,
    pub(super) idx: Vec<u32>,
    pub(super) dirty_v: bool,
    pub(super) dirty_i: bool,
    pub(super) vbuf: Option<(wgpu::Buffer, u64)>,
    pub(super) ibuf: Option<(wgpu::Buffer, u64)>,
    pub(super) n_idx: u32,
    pub(super) tex: [Option<usize>; 2],
    pub(super) blend: bool,
    pub(super) depth_write: bool,
    pub(super) two_sided: bool,
    pub(super) depth_offset: i32,
    pub(super) bin: i32,
    pub(super) alive: bool,
    pub(super) overlay: bool,
    pub(super) cutoff: f32,
    pub(super) add: bool,                // 足し算で重ねる（光る物）
    pub(super) extra: [f32; 4],          // x：立体映像（ホログラム）の描き方、y：時刻（ムービーの道具が使う）
    pub(super) fade: f32,                // 0 より大きいと、目からこの距離（m）より遠い所は不透明に近づける（ガラス。A-14）
    pub(super) bound: Option<[f32; 4]>,  // 包む球（ローカル座標の中心・半径）。頂点が変わったら作り直す（視錐台カリング。A-20）
}

/// 頂点（12 個ずつ。先頭 3 つが位置）を包む球：箱の真ん中と、そこから角までの距離
pub(super) fn bound_of(verts: &[f32]) -> Option<[f32; 4]> {
    if verts.len() < 12 {
        return None;
    }
    let span = |vs: &[f32]| {
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        for v in vs.chunks_exact(12) {
            for a in 0..3 {
                lo[a] = lo[a].min(v[a]);
                hi[a] = hi[a].max(v[a]);
            }
        }
        (lo, hi)
    };
    // 頂点の多いメッシュは分けて並べて計算する（A-22）
    let (lo, hi) = if verts.len() >= 12 * 20_000 {
        use rayon::prelude::*;
        verts.par_chunks(12 * 8192).map(span).reduce(
            || ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]),
            |a, b| ([a.0[0].min(b.0[0]), a.0[1].min(b.0[1]), a.0[2].min(b.0[2])], [a.1[0].max(b.1[0]), a.1[1].max(b.1[1]), a.1[2].max(b.1[2])]),
        )
    } else {
        span(verts)
    };
    let c = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5, (lo[2] + hi[2]) * 0.5];
    let r = ((hi[0] - c[0]).powi(2) + (hi[1] - c[1]).powi(2) + (hi[2] - c[2]).powi(2)).sqrt();
    Some([c[0], c[1], c[2], r])
}

/// 描く行列（列ごと）から、視野の左・右・下・上と目の前の面（法線は内向き）。
/// 奥行きは逆向きで遠くは無限遠なので、奥の面は無い
pub(super) fn frustum_planes(m: &[f32; 16]) -> [[f32; 4]; 5] {
    let row = |r: usize| [m[r], m[4 + r], m[8 + r], m[12 + r]];
    let (r0, r1, r3) = (row(0), row(1), row(3));
    let add = |a: [f32; 4], b: [f32; 4], s: f32| [a[0] + s * b[0], a[1] + s * b[1], a[2] + s * b[2], a[3] + s * b[3]];
    [add(r3, r0, 1.0), add(r3, r0, -1.0), add(r3, r1, 1.0), add(r3, r1, -1.0), r3]
}

/// 世界の行列 w（列ごと）で動かした球が、視野の外にあるか
pub(super) fn outside(planes: &[[f32; 4]; 5], w: &[f32; 16], b: &[f32; 4], margin: f32) -> bool {
    let c = [w[0] * b[0] + w[4] * b[1] + w[8] * b[2] + w[12],
             w[1] * b[0] + w[5] * b[1] + w[9] * b[2] + w[13],
             w[2] * b[0] + w[6] * b[1] + w[10] * b[2] + w[14]];
    let sc = (0..3).map(|k| (w[k * 4] * w[k * 4] + w[k * 4 + 1] * w[k * 4 + 1] + w[k * 4 + 2] * w[k * 4 + 2]).sqrt()).fold(0.0f32, f32::max);
    let r = b[3] * sc + margin;
    for p in planes {
        let n = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt().max(1e-12);
        if (p[0] * c[0] + p[1] * c[1] + p[2] * c[2] + p[3]) / n < -r {
            return true;
        }
    }
    false
}

/// 骨で曲げる形（VRM の人物など）：もとの頂点。体ごとの部品（SkinPart）がこれを共有する。
pub(super) struct SkinGeom {
    pub(super) pos: Vec<f32>,
    pub(super) nrm: Vec<f32>,
    pub(super) joints: Vec<u32>,
    pub(super) weights: Vec<f32>,
    pub(super) morph: Vec<f32>,
    pub(super) alive: bool,
}

/// 体の部品（材質ごと）：使う頂点だけを取り出したメッシュ。骨の行列を受け取ると CPU で曲げて書き込む。
pub(super) struct SkinPart {
    pub(super) geom: usize,
    pub(super) mesh: usize,
    pub(super) src: Vec<u32>,
    pub(super) color: [f32; 4],
    pub(super) shade: [f32; 3],
    pub(super) alive: bool,
}

pub(super) fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub(super) struct Tex {
    pub(super) w: u32,
    pub(super) h: u32,
    pub(super) rgba: Vec<u8>,
    pub(super) gpu: Option<wgpu::TextureView>,
    pub(super) nearest: bool,
    pub(super) dirty: bool,
    pub(super) enc: Option<Vec<u8>>,     // 画像ファイルの中身（初めて描くときに読み解き、GPU に送ったら画素は捨てる）
    pub(super) nomip: bool,              // 縮小した段を作らない（毎フレーム変わる動画）
}

/// 文字の形（文字の置き場の中の位置と、ずらし・送り。ラスタの画素単位）
#[derive(Clone, Copy)]
pub(super) struct Glyph {
    pub(super) x: u32,
    pub(super) y: u32,
    pub(super) w: u32,
    pub(super) h: u32,
    pub(super) xmin: f32,
    pub(super) ymin: f32,
    pub(super) adv: f32,
}

/// フォントと文字の置き場（テクスチャ）
pub(super) struct Font {
    pub(super) font: fontdue::Font,
    pub(super) px: f32,
    pub(super) tex: usize,
    pub(super) glyphs: HashMap<char, Glyph>,
    pub(super) cx: u32,
    pub(super) cy: u32,
    pub(super) row_h: u32,
    pub(super) line_h: f32,
    pub(super) ascent: f32,
}

pub(super) const ATLAS: u32 = 2048;
pub(super) const GPAD: u32 = 4;          // 文字と文字のすき間（縮小した段でにじまないように）

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
pub(super) struct PipeKey {
    pub(super) blend: bool,
    pub(super) add: bool,
    pub(super) depth_write: bool,
    pub(super) cull: bool,
    pub(super) offset: i32,
    pub(super) overlay: bool,
}

/// 1 フレーム分のカメラ・画面の上・行列の入れ物（描画のスレッドが前のフレームを描いている間に、もう 1 組に書く。A-22）
pub(super) struct Slot {
    pub(super) cam_buf: wgpu::Buffer,
    pub(super) cam_bg: wgpu::BindGroup,
    pub(super) ui_buf: wgpu::Buffer,
    pub(super) ui_bg: wgpu::BindGroup,
    pub(super) model_buf: Option<(wgpu::Buffer, u64, wgpu::BindGroup)>,
}

/// 描画のスレッドに渡す 1 回の描画（GPU の物はどれも中身を共有する複製）
pub(super) struct DrawCmd {
    pub(super) pipe: wgpu::RenderPipeline,
    pub(super) cam: wgpu::BindGroup,
    pub(super) off: u32,
    pub(super) tex: wgpu::BindGroup,
    pub(super) vb: wgpu::Buffer,
    pub(super) ib: wgpu::Buffer,
    pub(super) n: u32,
}

pub(super) struct Job {
    pub(super) surface: Arc<wgpu::Surface<'static>>,
    pub(super) device: wgpu::Device,
    pub(super) queue: wgpu::Queue,
    pub(super) config: wgpu::SurfaceConfiguration,
    pub(super) depth: wgpu::TextureView,
    pub(super) sky: (wgpu::RenderPipeline, wgpu::BindGroup),
    pub(super) model_bg: wgpu::BindGroup,
    pub(super) draws: Vec<DrawCmd>,
}

/// 描画のスレッド：窓の画を受け取り、描画の命令を作って GPU に出し、画面を入れ替える（A-22）。
/// メインのスレッドはその間に次のフレームの物理・場面の用意・MOD を進める
pub(super) struct RenderThread {
    pub(super) tx: Option<std::sync::mpsc::Sender<Job>>,
    pub(super) done: std::sync::mpsc::Receiver<()>,
    pub(super) inflight: usize,                 // 描いている途中・待っているフレームの数（最大 MAX_INFLIGHT）
    pub(super) handle: Option<std::thread::JoinHandle<()>>,
}

impl RenderThread {
    pub(super) fn start() -> Option<Self> {
        let (tx, rx) = std::sync::mpsc::channel::<Job>();
        let (dtx, done) = std::sync::mpsc::channel::<()>();
        let handle = std::thread::Builder::new().name("alpedia-render".into()).spawn(move || {
            while let Ok(j) = rx.recv() {
                run_job(j);
                if dtx.send(()).is_err() {
                    break;
                }
            }
        }).ok()?;
        Some(RenderThread { tx: Some(tx), done, inflight: 0, handle: Some(handle) })
    }
    /// 描いている途中のフレームがみな終わるまで待つ
    pub(super) fn wait(&mut self) {
        while self.inflight > 0 {
            if self.done.recv().is_err() {
                self.inflight = 0;
                break;
            }
            self.inflight -= 1;
        }
    }
    /// 終わったフレームを数える（待たない）
    pub(super) fn reap(&mut self) {
        while self.inflight > 0 && self.done.try_recv().is_ok() {
            self.inflight -= 1;
        }
    }
    pub(super) fn send(&mut self, j: Job) -> bool {
        self.reap();
        // 描いている途中が多すぎるときだけ、1 つ終わるのを待つ
        while self.inflight >= MAX_INFLIGHT {
            if self.done.recv().is_err() {
                return false;
            }
            self.inflight -= 1;
        }
        match self.tx.as_ref().map(|t| t.send(j)) {
            Some(Ok(())) => {
                self.inflight += 1;
                true
            }
            _ => false,
        }
    }
}

/// 描画のスレッドに渡したまま終わっていないフレームの数の上限（入れ物は 1 + この数の組を回す）
pub(super) const MAX_INFLIGHT: usize = 2;

impl Drop for RenderThread {
    fn drop(&mut self) {
        self.wait();
        self.tx = None;
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

pub(super) fn run_job(j: Job) {
    let frame = match j.surface.get_current_texture() {
        Ok(f) => f,
        Err(_) => {
            j.surface.configure(&j.device, &j.config);
            return;
        }
    };
    let view = frame.texture.create_view(&Default::default());
    let mut enc = j.device.create_command_encoder(&Default::default());
    {
        let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: None,
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &j.depth,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Store }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        draw_sky(&mut rp, &j.sky.0, &j.sky.1);
        for d in &j.draws {
            rp.set_pipeline(&d.pipe);
            rp.set_bind_group(0, &d.cam, &[]);
            rp.set_bind_group(1, &j.model_bg, &[d.off]);
            rp.set_bind_group(2, &d.tex, &[]);
            rp.set_vertex_buffer(0, d.vb.slice(..));
            rp.set_index_buffer(d.ib.slice(..), wgpu::IndexFormat::Uint32);
            rp.draw_indexed(0..d.n, 0, 0..1);
        }
    }
    j.queue.submit(Some(enc.finish()));
    frame.present();
}

/// 背景（空）を画面いっぱいの三角形で塗る。塗りつぶし（LoadOp::Clear）の色に頼らない：Intel の内蔵 GPU の全画面で、
/// 塗りつぶしただけの所（空）が黒く映ることがある（X-95）
pub(super) fn draw_sky(rp: &mut wgpu::RenderPass<'_>, pipe: &wgpu::RenderPipeline, cam: &wgpu::BindGroup) {
    rp.set_pipeline(pipe);
    rp.set_bind_group(0, cam, &[]);
    rp.draw(0..3, 0..1);
}

pub(super) struct Gfx {
    pub(super) window: Arc<Window>,
    pub(super) surface: Arc<wgpu::Surface<'static>>,
    pub(super) device: wgpu::Device,
    pub(super) queue: wgpu::Queue,
    pub(super) config: wgpu::SurfaceConfiguration,
    pub(super) depth: wgpu::TextureView,
    pub(super) shader: wgpu::ShaderModule,
    pub(super) layout: wgpu::PipelineLayout,
    pub(super) sky: wgpu::RenderPipeline,       // 背景（空）
    pub(super) pipes: HashMap<PipeKey, wgpu::RenderPipeline>,
    pub(super) cam_buf: wgpu::Buffer,
    pub(super) cam_bg: wgpu::BindGroup,
    pub(super) ui_buf: wgpu::Buffer,
    pub(super) ui_bg: wgpu::BindGroup,
    pub(super) model_bgl: wgpu::BindGroupLayout,
    pub(super) model_buf: Option<(wgpu::Buffer, u64, wgpu::BindGroup)>,
    pub(super) tex_bgl: wgpu::BindGroupLayout,
    pub(super) sampler_lin: wgpu::Sampler,
    pub(super) sampler_near: wgpu::Sampler,
    pub(super) sampler_clamp: wgpu::Sampler,
    pub(super) white: wgpu::TextureView,
    pub(super) tex_bg: HashMap<(i64, i64), wgpu::BindGroup>,
    pub(super) dof: Option<DofPipe>,
    pub(super) spare: Vec<Slot>,                // ほかの組の入れ物（描画のスレッドを使うとき、フレームごとに回す）
    pub(super) rt: Option<RenderThread>,        // 描画のスレッド（None ならメインのスレッドで描く）
}

/// 窓の代わりに描く先（ムービーの道具：窓の大きさに縛られずに描いて、画素を読み出す）
pub(super) struct Target {
    pub(super) w: u32,
    pub(super) h: u32,
    pub(super) color: wgpu::Texture,
    pub(super) color_view: wgpu::TextureView,
    pub(super) depth_view: wgpu::TextureView,
    pub(super) out: wgpu::Texture,          // ピントのぼかしをかけた画
    pub(super) out_view: wgpu::TextureView,
    pub(super) dof_bg: wgpu::BindGroup,
    pub(super) blurred: bool,               // 直前の render でぼかしをかけたか（読み出すのは out）
}

/// ピントのぼかし（被写界深度）の仕上げ
pub(super) struct DofPipe {
    pub(super) pipe: wgpu::RenderPipeline,
    pub(super) bgl: wgpu::BindGroupLayout,
    pub(super) buf: wgpu::Buffer,
}

// ピントの距離 focus（m）、絞り aperture（大きいほどぼける）。円形のぼけを、黄金角のらせん状の 64 点で集める。
// 手前のぼけた物が奥のくっきりした物ににじむように、集める点の重みはその点のぼけの大きさで決める。
// 奥行きは逆向きの無限遠の投影（d = near / z）。
pub(super) const DOF_WGSL: &str = r#"
struct Dof {
    p: vec4<f32>,     // focus, aperture, max_px, near
    s: vec4<f32>,     // 幅, 高さ
};
@group(0) @binding(0) var<uniform> dof: Dof;
@group(0) @binding(1) var ctex: texture_2d<f32>;
@group(0) @binding(2) var dtex: texture_depth_2d;
@group(0) @binding(3) var samp: sampler;

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let x = f32(i32(i & 1u) * 4 - 1);
    let y = f32(i32(i >> 1u) * 4 - 1);
    return vec4<f32>(x, y, 0.5, 1.0);
}

fn lin(d: f32) -> f32 {
    return dof.p.w / max(d, 1e-7);
}
fn coc(z: f32) -> f32 {
    return clamp(dof.p.y * abs(1.0 / z - 1.0 / dof.p.x) * dof.p.x, 0.0, dof.p.z);
}

@fragment
fn fs_main(@builtin(position) fc: vec4<f32>) -> @location(0) vec4<f32> {
    let size = dof.s.xy;
    let maxpx = dof.p.z;
    let p = fc.xy;
    let z0 = lin(textureLoad(dtex, vec2<i32>(p), 0));
    let c0 = coc(z0);
    var acc = textureSampleLevel(ctex, samp, p / size, 0.0).rgb;
    var wsum = 1.0;
    for (var i = 1; i < 64; i++) {
        let r = sqrt(f32(i) / 64.0);
        let a = f32(i) * 2.39996323;
        let sp = clamp(p + vec2<f32>(cos(a), sin(a)) * r * maxpx, vec2<f32>(0.5), size - vec2<f32>(0.5));
        let zs = lin(textureLoad(dtex, vec2<i32>(sp), 0));
        let cs = coc(zs);
        var reach = min(cs, c0);
        if (zs < z0) {
            reach = cs;
        }
        let w = smoothstep(r * maxpx - 1.5, r * maxpx + 0.5, reach);
        acc += textureSampleLevel(ctex, samp, sp / size, 0.0).rgb * w;
        wsum += w;
    }
    return vec4<f32>(acc / wsum, 1.0);
}
"#;

pub(super) const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
pub(super) const MODEL_STRIDE: u64 = 256;
/// カメラの uniform：view_proj (64) ＋ 目の位置と時刻 (16) ＋ 空気遠近 (16) ＋ 空の色 (16) ＋ 昼夜の光 (128)
pub(super) const CAM_SIZE: u64 = 256;

impl Gfx {
    pub(super) fn new(window: Arc<Window>, vsync: bool) -> Result<Gfx, String> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        let surface = instance.create_surface(window.clone()).map_err(|e| e.to_string())?;
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
        }))
        .ok_or("グラフィックの装置が見つかりません")?;
        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor { label: None, required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()), memory_hints: Default::default() },
            None,
        ))
        .map_err(|e| e.to_string())?;
        let size = window.inner_size();
        let caps = surface.get_capabilities(&adapter);
        // Panda3D と同じく色は変換しない（sRGB でない形式）
        let format = caps.formats.iter().copied().find(|f| !f.is_srgb()).unwrap_or(caps.formats[0].remove_srgb_suffix());
        let present_mode = if vsync { wgpu::PresentMode::AutoVsync } else { wgpu::PresentMode::AutoNoVsync };
        let config = wgpu::SurfaceConfiguration {
            usage: if caps.usages.contains(wgpu::TextureUsages::COPY_SRC) {
                wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC
            } else {
                wgpu::TextureUsages::RENDER_ATTACHMENT
            },
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);
        let depth = Self::make_depth(&device, &config);
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("alpedia"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
        });
        let ub = |b: u32, dynamic: bool, vis: wgpu::ShaderStages| wgpu::BindGroupLayoutEntry {
            binding: b,
            visibility: vis,
            ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: dynamic, min_binding_size: None },
            count: None,
        };
        let cam_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[ub(0, false, wgpu::ShaderStages::VERTEX_FRAGMENT)],      // 空気遠近はフラグメントでも使う
        });
        let model_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[ub(0, true, wgpu::ShaderStages::VERTEX_FRAGMENT)],
        });
        let texe = |b: u32| wgpu::BindGroupLayoutEntry {
            binding: b,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let tex_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[texe(0), texe(1), wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            }],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[&cam_bgl, &model_bgl, &tex_bgl],
            push_constant_ranges: &[],
        });
        let sky_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sky"),
            bind_group_layouts: &[&cam_bgl],
            push_constant_ranges: &[],
        });
        let sky = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sky"),
            layout: Some(&sky_layout),
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs_sky"), buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_sky"),
                targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: false,
                depth_compare: wgpu::CompareFunction::Always,
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            multiview: None,
            cache: None,
        });
        let cam_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: CAM_SIZE,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let cam_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &cam_bgl,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: cam_buf.as_entire_binding() }],
        });
        let ui_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: CAM_SIZE,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let ui_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &cam_bgl,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: ui_buf.as_entire_binding() }],
        });
        let mk_sampler = |f: wgpu::FilterMode| device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: f,
            min_filter: f,
            mipmap_filter: f,
            ..Default::default()
        });
        let sampler_lin = mk_sampler(wgpu::FilterMode::Linear);
        let sampler_near = mk_sampler(wgpu::FilterMode::Nearest);
        let sampler_clamp = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let white = Self::upload_tex(&device, &queue, 1, 1, &[255, 255, 255, 255], false);
        let mk_slot = || {
            let cb = device.create_buffer(&wgpu::BufferDescriptor { label: None, size: cam_buf.size(), usage: cam_buf.usage(), mapped_at_creation: false });
            let cbg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None, layout: &cam_bgl, entries: &[wgpu::BindGroupEntry { binding: 0, resource: cb.as_entire_binding() }] });
            let ub = device.create_buffer(&wgpu::BufferDescriptor { label: None, size: ui_buf.size(), usage: ui_buf.usage(), mapped_at_creation: false });
            let ubg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None, layout: &cam_bgl, entries: &[wgpu::BindGroupEntry { binding: 0, resource: ub.as_entire_binding() }] });
            Slot { cam_buf: cb, cam_bg: cbg, ui_buf: ub, ui_bg: ubg, model_buf: None }
        };
        let spare: Vec<Slot> = (0..MAX_INFLIGHT).map(|_| mk_slot()).collect();
        let rt = if std::env::var_os("ALPEDIA_NO_RENDER_THREAD").is_some() { None } else { RenderThread::start() };
        Ok(Gfx {
            window, surface: Arc::new(surface), device, queue, config, depth, shader, layout, sky, pipes: HashMap::new(), cam_buf, cam_bg, ui_buf, ui_bg, model_bgl,
            model_buf: None, tex_bgl, sampler_lin, sampler_near, sampler_clamp, white, tex_bg: HashMap::new(), dof: None, spare, rt,
        })
    }

    pub(super) fn make_depth(device: &wgpu::Device, config: &wgpu::SurfaceConfiguration) -> wgpu::TextureView {
        device
            .create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d { width: config.width, height: config.height, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: DEPTH,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .create_view(&Default::default())
    }

    /// 縮小した段（ミップマップ）：文字・アイコンを小さく描いても細い線が消えないように。
    /// 色は不透明さで重みを付けて平均する（透明な所の色がにじまないように）。
    pub(super) fn mip_chain(w: u32, h: u32, rgba: &[u8], levels: u32) -> Vec<u8> {
        let mut out = rgba.to_vec();
        let (mut cw, mut ch) = (w, h);
        let mut cur = rgba.to_vec();
        for _ in 1..levels {
            let (nw, nh) = ((cw / 2).max(1), (ch / 2).max(1));
            let mut nxt = vec![0u8; (nw * nh * 4) as usize];
            for y in 0..nh {
                for x in 0..nw {
                    let (mut r, mut g, mut b, mut a) = (0u32, 0u32, 0u32, 0u32);
                    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                        let sx = (x * 2 + dx).min(cw - 1);
                        let sy = (y * 2 + dy).min(ch - 1);
                        let o = ((sy * cw + sx) * 4) as usize;
                        let al = cur[o + 3] as u32;
                        r += cur[o] as u32 * al;
                        g += cur[o + 1] as u32 * al;
                        b += cur[o + 2] as u32 * al;
                        a += al;
                    }
                    let o = ((y * nw + x) * 4) as usize;
                    if a > 0 {
                        nxt[o] = (r / a) as u8;
                        nxt[o + 1] = (g / a) as u8;
                        nxt[o + 2] = (b / a) as u8;
                    }
                    nxt[o + 3] = ((a + 2) / 4) as u8;
                }
            }
            out.extend_from_slice(&nxt);
            cur = nxt;
            cw = nw;
            ch = nh;
        }
        out
    }

    pub(super) fn upload_tex(device: &wgpu::Device, queue: &wgpu::Queue, w: u32, h: u32, rgba: &[u8], mips: bool) -> wgpu::TextureView {
        let levels = if mips { (32 - w.min(h).max(1).leading_zeros()).min(4) } else { 1 };
        let data = if levels > 1 { Self::mip_chain(w, h, rgba, levels) } else { rgba.to_vec() };
        let t = device.create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                mip_level_count: levels,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &data,
        );
        t.create_view(&Default::default())
    }

    /// 今の入れ物ともう 1 組を入れ替える（描画のスレッドが描いている前のフレームの入れ物には書かない）
    pub(super) fn swap_slot(&mut self) {
        // 今の組を後ろに回し、いちばん前（いちばん前に使った組）を今の組にする
        let mut sp = self.spare.remove(0);
        std::mem::swap(&mut self.cam_buf, &mut sp.cam_buf);
        std::mem::swap(&mut self.cam_bg, &mut sp.cam_bg);
        std::mem::swap(&mut self.ui_buf, &mut sp.ui_buf);
        std::mem::swap(&mut self.ui_bg, &mut sp.ui_bg);
        std::mem::swap(&mut self.model_buf, &mut sp.model_buf);
        self.spare.push(sp);
    }

    pub(super) fn resize(&mut self, w: u32, h: u32) {
        if w == 0 || h == 0 {
            return;
        }
        self.config.width = w;
        self.config.height = h;
        if let Some(rt) = self.rt.as_mut() {
            rt.wait(); // 描いている途中に窓の大きさを変えない
        }
        self.surface.configure(&self.device, &self.config);
        self.depth = Self::make_depth(&self.device, &self.config);
    }

    pub(super) fn dof_pipe(&mut self) {
        if self.dof.is_some() {
            return;
        }
        let module = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("dof"),
            source: wgpu::ShaderSource::Wgsl(DOF_WGSL.into()),
        });
        let bgl = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[&bgl],
            push_constant_ranges: &[],
        });
        let pipe = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("dof"),
            layout: Some(&layout),
            vertex: wgpu::VertexState { module: &module, entry_point: Some("vs_main"), buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState { format: self.config.format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview: None,
            cache: None,
        });
        let buf = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 32,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.dof = Some(DofPipe { pipe, bgl, buf });
    }

    pub(super) fn make_target(&mut self, w: u32, h: u32) -> Target {
        let format = self.config.format;
        self.dof_pipe();
        let mk = |device: &wgpu::Device, format: wgpu::TextureFormat, usage: wgpu::TextureUsages| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let cu = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC;
        let color = mk(&self.device, format, cu);
        let out = mk(&self.device, format, cu);
        let depth = mk(&self.device, DEPTH, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING);
        let color_view = color.create_view(&Default::default());
        let out_view = out.create_view(&Default::default());
        let depth_view = depth.create_view(&Default::default());
        let depth_only = depth.create_view(&wgpu::TextureViewDescriptor { aspect: wgpu::TextureAspect::DepthOnly, ..Default::default() });
        let d = self.dof.as_ref().unwrap();
        let dof_bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &d.bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: d.buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&color_view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&depth_only) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&self.sampler_clamp) },
            ],
        });
        Target { w, h, color, color_view, depth_view, out, out_view, dof_bg, blurred: false }
    }

    pub(super) fn pipe(&mut self, k: PipeKey) -> &wgpu::RenderPipeline {
        if !self.pipes.contains_key(&k) {
            let attrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x3, 3 => Float32, 4 => Float32x2];
            let p = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: None,
                layout: Some(&self.layout),
                vertex: wgpu::VertexState {
                    module: &self.shader,
                    entry_point: Some("vs_main"),
                    buffers: &[wgpu::VertexBufferLayout { array_stride: 48, step_mode: wgpu::VertexStepMode::Vertex, attributes: &attrs }],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &self.shader,
                    entry_point: Some("fs_main"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: self.config.format,
                        blend: if k.add {
                            Some(wgpu::BlendState {
                                color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::SrcAlpha, dst_factor: wgpu::BlendFactor::One,
                                                             operation: wgpu::BlendOperation::Add },
                                alpha: wgpu::BlendComponent::OVER,
                            })
                        } else if k.blend {
                            Some(wgpu::BlendState::ALPHA_BLENDING)
                        } else {
                            None
                        },
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    cull_mode: if k.cull { Some(wgpu::Face::Back) } else { None },
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: k.depth_write && !k.overlay,
                    // 奥行きは逆向き（近い＝1）。画面の上の文字・板（overlay）は奥行きを見ない
                    depth_compare: if k.overlay { wgpu::CompareFunction::Always } else { wgpu::CompareFunction::GreaterEqual },
                    stencil: Default::default(),
                    bias: wgpu::DepthBiasState { constant: k.offset * 8, slope_scale: k.offset as f32 * 1.0, clamp: 0.0 },
                }),
                multisample: Default::default(),
                multiview: None,
                cache: None,
            });
            self.pipes.insert(k, p);
        }
        &self.pipes[&k]
    }
}
