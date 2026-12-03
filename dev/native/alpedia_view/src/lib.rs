//! alpedia_view：Alpedia の画面（Rust・wgpu・winit）。Python からは `import alpedia_view` で使う。
//!
//! Python が「ノード（親子の行列）」「メッシュ（頂点 (n,12) float32：位置・法線・色・不透明度・UV）」「テクスチャ」
//! 「カメラ」を作って動かし、`pump()` で入力を受け取り、`render()` で描く。陰影は頂点の色に焼き込み済み
//! （Panda3D 版と同じ頂点をそのまま使える）。行列は Panda3D と同じ行ベクトル形式（p' = p M、平行移動は 4 行目）。

mod audio;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use numpy::{PyReadonlyArrayDyn, PyUntypedArrayMethods};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use wgpu::util::DeviceExt;
use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::platform::pump_events::EventLoopExtPumpEvents;
use winit::window::{CursorGrabMode, Window, WindowId};

const IDENT: [f32; 16] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

fn mat_mul(a: &[f32; 16], b: &[f32; 16]) -> [f32; 16] {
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

struct Node {
    parent: Option<usize>,
    local: [f32; 16],
    visible: bool,
    alive: bool,
    tint: [f32; 4],
}

struct Mesh {
    node: usize,
    verts: Vec<f32>,
    idx: Vec<u32>,
    dirty_v: bool,
    dirty_i: bool,
    vbuf: Option<(wgpu::Buffer, u64)>,
    ibuf: Option<(wgpu::Buffer, u64)>,
    n_idx: u32,
    tex: [Option<usize>; 2],
    blend: bool,
    depth_write: bool,
    two_sided: bool,
    depth_offset: i32,
    bin: i32,
    alive: bool,
    overlay: bool,
    cutoff: f32,
    add: bool,                // 足し算で重ねる（光る物）
    extra: [f32; 4],          // x：立体映像（ホログラム）の描き方、y：時刻（ムービーの道具が使う）
    fade: f32,                // 0 より大きいと、目からこの距離（m）より遠い所は不透明に近づける（ガラス。A-14）
    bound: Option<[f32; 4]>,  // 包む球（ローカル座標の中心・半径）。頂点が変わったら作り直す（視錐台カリング。A-20）
}

/// 頂点（12 個ずつ。先頭 3 つが位置）を包む球：箱の真ん中と、そこから角までの距離
fn bound_of(verts: &[f32]) -> Option<[f32; 4]> {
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
fn frustum_planes(m: &[f32; 16]) -> [[f32; 4]; 5] {
    let row = |r: usize| [m[r], m[4 + r], m[8 + r], m[12 + r]];
    let (r0, r1, r3) = (row(0), row(1), row(3));
    let add = |a: [f32; 4], b: [f32; 4], s: f32| [a[0] + s * b[0], a[1] + s * b[1], a[2] + s * b[2], a[3] + s * b[3]];
    [add(r3, r0, 1.0), add(r3, r0, -1.0), add(r3, r1, 1.0), add(r3, r1, -1.0), r3]
}

/// 世界の行列 w（列ごと）で動かした球が、視野の外にあるか
fn outside(planes: &[[f32; 4]; 5], w: &[f32; 16], b: &[f32; 4], margin: f32) -> bool {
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
struct SkinGeom {
    pos: Vec<f32>,
    nrm: Vec<f32>,
    joints: Vec<u32>,
    weights: Vec<f32>,
    morph: Vec<f32>,
    alive: bool,
}

/// 体の部品（材質ごと）：使う頂点だけを取り出したメッシュ。骨の行列を受け取ると CPU で曲げて書き込む。
struct SkinPart {
    geom: usize,
    mesh: usize,
    src: Vec<u32>,
    color: [f32; 4],
    shade: [f32; 3],
    alive: bool,
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

struct Tex {
    w: u32,
    h: u32,
    rgba: Vec<u8>,
    gpu: Option<wgpu::TextureView>,
    nearest: bool,
    dirty: bool,
    enc: Option<Vec<u8>>,     // 画像ファイルの中身（初めて描くときに読み解き、GPU に送ったら画素は捨てる）
    nomip: bool,              // 縮小した段を作らない（毎フレーム変わる動画）
}

/// 文字の形（文字の置き場の中の位置と、ずらし・送り。ラスタの画素単位）
#[derive(Clone, Copy)]
struct Glyph {
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    xmin: f32,
    ymin: f32,
    adv: f32,
}

/// フォントと文字の置き場（テクスチャ）
struct Font {
    font: fontdue::Font,
    px: f32,
    tex: usize,
    glyphs: HashMap<char, Glyph>,
    cx: u32,
    cy: u32,
    row_h: u32,
    line_h: f32,
    ascent: f32,
}

const ATLAS: u32 = 2048;
const GPAD: u32 = 4;          // 文字と文字のすき間（縮小した段でにじまないように）

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
struct PipeKey {
    blend: bool,
    add: bool,
    depth_write: bool,
    cull: bool,
    offset: i32,
    overlay: bool,
}

/// 1 フレーム分のカメラ・画面の上・行列の入れ物（描画のスレッドが前のフレームを描いている間に、もう 1 組に書く。A-22）
struct Slot {
    cam_buf: wgpu::Buffer,
    cam_bg: wgpu::BindGroup,
    ui_buf: wgpu::Buffer,
    ui_bg: wgpu::BindGroup,
    model_buf: Option<(wgpu::Buffer, u64, wgpu::BindGroup)>,
}

/// 描画のスレッドに渡す 1 回の描画（GPU の物はどれも中身を共有する複製）
struct DrawCmd {
    pipe: wgpu::RenderPipeline,
    cam: wgpu::BindGroup,
    off: u32,
    tex: wgpu::BindGroup,
    vb: wgpu::Buffer,
    ib: wgpu::Buffer,
    n: u32,
}

struct Job {
    surface: Arc<wgpu::Surface<'static>>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    depth: wgpu::TextureView,
    clear: [f64; 3],
    model_bg: wgpu::BindGroup,
    draws: Vec<DrawCmd>,
}

/// 描画のスレッド：窓の画を受け取り、描画の命令を作って GPU に出し、画面を入れ替える（A-22）。
/// メインのスレッドはその間に次のフレームの物理・場面の用意・MOD を進める
struct RenderThread {
    tx: Option<std::sync::mpsc::Sender<Job>>,
    done: std::sync::mpsc::Receiver<()>,
    inflight: usize,                 // 描いている途中・待っているフレームの数（最大 MAX_INFLIGHT）
    handle: Option<std::thread::JoinHandle<()>>,
}

impl RenderThread {
    fn start() -> Option<Self> {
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
    fn wait(&mut self) {
        while self.inflight > 0 {
            if self.done.recv().is_err() {
                self.inflight = 0;
                break;
            }
            self.inflight -= 1;
        }
    }
    /// 終わったフレームを数える（待たない）
    fn reap(&mut self) {
        while self.inflight > 0 && self.done.try_recv().is_ok() {
            self.inflight -= 1;
        }
    }
    fn send(&mut self, j: Job) -> bool {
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
const MAX_INFLIGHT: usize = 2;

impl Drop for RenderThread {
    fn drop(&mut self) {
        self.wait();
        self.tx = None;
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn run_job(j: Job) {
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
                    load: wgpu::LoadOp::Clear(wgpu::Color { r: j.clear[0], g: j.clear[1], b: j.clear[2], a: 1.0 }),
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

struct Gfx {
    window: Arc<Window>,
    surface: Arc<wgpu::Surface<'static>>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    depth: wgpu::TextureView,
    shader: wgpu::ShaderModule,
    layout: wgpu::PipelineLayout,
    pipes: HashMap<PipeKey, wgpu::RenderPipeline>,
    cam_buf: wgpu::Buffer,
    cam_bg: wgpu::BindGroup,
    ui_buf: wgpu::Buffer,
    ui_bg: wgpu::BindGroup,
    model_bgl: wgpu::BindGroupLayout,
    model_buf: Option<(wgpu::Buffer, u64, wgpu::BindGroup)>,
    tex_bgl: wgpu::BindGroupLayout,
    sampler_lin: wgpu::Sampler,
    sampler_near: wgpu::Sampler,
    sampler_clamp: wgpu::Sampler,
    white: wgpu::TextureView,
    tex_bg: HashMap<(i64, i64), wgpu::BindGroup>,
    dof: Option<DofPipe>,
    spare: Vec<Slot>,                // ほかの組の入れ物（描画のスレッドを使うとき、フレームごとに回す）
    rt: Option<RenderThread>,        // 描画のスレッド（None ならメインのスレッドで描く）
}

/// 窓の代わりに描く先（ムービーの道具：窓の大きさに縛られずに描いて、画素を読み出す）
struct Target {
    w: u32,
    h: u32,
    color: wgpu::Texture,
    color_view: wgpu::TextureView,
    depth_view: wgpu::TextureView,
    out: wgpu::Texture,          // ピントのぼかしをかけた画
    out_view: wgpu::TextureView,
    dof_bg: wgpu::BindGroup,
    blurred: bool,               // 直前の render でぼかしをかけたか（読み出すのは out）
}

/// ピントのぼかし（被写界深度）の仕上げ
struct DofPipe {
    pipe: wgpu::RenderPipeline,
    bgl: wgpu::BindGroupLayout,
    buf: wgpu::Buffer,
}

// ピントの距離 focus（m）、絞り aperture（大きいほどぼける）。円形のぼけを、黄金角のらせん状の 64 点で集める。
// 手前のぼけた物が奥のくっきりした物ににじむように、集める点の重みはその点のぼけの大きさで決める。
// 奥行きは逆向きの無限遠の投影（d = near / z）。
const DOF_WGSL: &str = r#"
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

const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const MODEL_STRIDE: u64 = 256;

impl Gfx {
    fn new(window: Arc<Window>, vsync: bool) -> Result<Gfx, String> {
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
            window, surface: Arc::new(surface), device, queue, config, depth, shader, layout, pipes: HashMap::new(), cam_buf, cam_bg, ui_buf, ui_bg, model_bgl,
            model_buf: None, tex_bgl, sampler_lin, sampler_near, sampler_clamp, white, tex_bg: HashMap::new(), dof: None, spare, rt,
        })
    }

    fn make_depth(device: &wgpu::Device, config: &wgpu::SurfaceConfiguration) -> wgpu::TextureView {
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
    fn mip_chain(w: u32, h: u32, rgba: &[u8], levels: u32) -> Vec<u8> {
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

    fn upload_tex(device: &wgpu::Device, queue: &wgpu::Queue, w: u32, h: u32, rgba: &[u8], mips: bool) -> wgpu::TextureView {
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
    fn swap_slot(&mut self) {
        // 今の組を後ろに回し、いちばん前（いちばん前に使った組）を今の組にする
        let mut sp = self.spare.remove(0);
        std::mem::swap(&mut self.cam_buf, &mut sp.cam_buf);
        std::mem::swap(&mut self.cam_bg, &mut sp.cam_bg);
        std::mem::swap(&mut self.ui_buf, &mut sp.ui_buf);
        std::mem::swap(&mut self.ui_bg, &mut sp.ui_bg);
        std::mem::swap(&mut self.model_buf, &mut sp.model_buf);
        self.spare.push(sp);
    }

    fn resize(&mut self, w: u32, h: u32) {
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

    fn dof_pipe(&mut self) {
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

    fn make_target(&mut self, w: u32, h: u32) -> Target {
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

    fn pipe(&mut self, k: PipeKey) -> &wgpu::RenderPipeline {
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

#[derive(Default)]
struct App {
    gfx: Option<Gfx>,
    err: Option<String>,
    events: Vec<(String, f64, f64, i64)>,
    title: String,
    size: (u32, u32),
    vsync: bool,
    grab: bool,
    hidden: bool,
}

fn key_name(k: &Key) -> String {
    match k {
        Key::Character(c) => c.to_lowercase(),
        Key::Named(n) => match n {
            NamedKey::Space => "space".into(),
            NamedKey::Escape => "escape".into(),
            NamedKey::Enter => "enter".into(),
            NamedKey::Shift => "shift".into(),
            NamedKey::Control => "control".into(),
            NamedKey::Alt => "alt".into(),
            NamedKey::Tab => "tab".into(),
            NamedKey::Backspace => "backspace".into(),
            NamedKey::ArrowUp => "up arrow".into(),
            NamedKey::ArrowDown => "down arrow".into(),
            NamedKey::ArrowLeft => "left arrow".into(),
            NamedKey::ArrowRight => "right arrow".into(),
            other => format!("{other:?}").to_lowercase(),
        },
        _ => String::new(),
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.gfx.is_some() || self.err.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title(self.title.clone())
            .with_inner_size(winit::dpi::LogicalSize::new(self.size.0, self.size.1))
            .with_visible(!self.hidden);
        match el.create_window(attrs) {
            Ok(w) => match Gfx::new(Arc::new({ w.set_ime_allowed(true); w }), self.vsync) {
                Ok(g) => self.gfx = Some(g),
                Err(e) => self.err = Some(e),
            },
            Err(e) => self.err = Some(e.to_string()),
        }
    }

    fn window_event(&mut self, _el: &ActiveEventLoop, _id: WindowId, ev: WindowEvent) {
        match ev {
            WindowEvent::CloseRequested => self.events.push(("close".into(), 0.0, 0.0, 0)),
            WindowEvent::Resized(s) => {
                if let Some(g) = self.gfx.as_mut() {
                    g.resize(s.width, s.height);
                }
                self.events.push(("resize".into(), s.width as f64, s.height as f64, 0));
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.events.push(("cursor".into(), position.x, position.y, 0));
            }
            WindowEvent::Touch(t) => {
                // 指：touch:start / touch:move / touch:end（位置は窓の画素、n は指の番号）
                let ph = match t.phase {
                    winit::event::TouchPhase::Started => "touch:start",
                    winit::event::TouchPhase::Moved => "touch:move",
                    _ => "touch:end",
                };
                self.events.push((ph.into(), t.location.x, t.location.y, t.id as i64));
            }
            WindowEvent::KeyboardInput { event, .. } => {
                // 文字の入力（名前・プログラムなど）
                if event.state == ElementState::Pressed {
                    if let Some(t) = &event.text {
                        let t = t.as_str();
                        if !t.chars().any(|c| c.is_control()) {
                            self.events.push((format!("text:{t}"), 0.0, 0.0, 0));
                        }
                    }
                }
                let name = key_name(&event.logical_key);
                if !name.is_empty() {
                    let down = event.state == ElementState::Pressed;
                    self.events.push((format!("key:{name}"), if down { 1.0 } else { 0.0 }, 0.0, event.repeat as i64));
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let b = match button {
                    MouseButton::Left => 0,
                    MouseButton::Right => 1,
                    MouseButton::Middle => 2,
                    _ => 3,
                };
                self.events.push(("button".into(), if state == ElementState::Pressed { 1.0 } else { 0.0 }, 0.0, b));
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let dy = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y as f64,
                    MouseScrollDelta::PixelDelta(p) => p.y / 40.0,
                };
                self.events.push(("wheel".into(), dy, 0.0, 0));
            }
            WindowEvent::Ime(winit::event::Ime::Commit(t)) => self.events.push((format!("text:{t}"), 0.0, 0.0, 0)),
            WindowEvent::Focused(f) => self.events.push(("focus".into(), if f { 1.0 } else { 0.0 }, 0.0, 0)),
            _ => {}
        }
    }

    fn device_event(&mut self, _el: &ActiveEventLoop, _id: winit::event::DeviceId, ev: DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta } = ev {
            if self.grab {
                self.events.push(("mouse".into(), delta.0, delta.1, 0));
            }
        }
    }
}

#[pyclass(unsendable)]
struct View {
    el: EventLoop<()>,
    app: App,
    nodes: Vec<Node>,
    free_nodes: Vec<usize>,
    meshes: Vec<Mesh>,
    free_meshes: Vec<usize>,
    textures: Vec<Tex>,
    view_proj: [f32; 16],
    culled: usize,            // 前のフレームで視野の外だったので描かなかったメッシュの数（A-20）
    rprof: [f64; 5],          // render の内訳（秒の合計：包む球・カリング・転送・命令の用意・待ち）。render_prof で読む
    cull_on: bool,            // 視錐台カリングをするか（比べるとき用。ふつうは true）
    clear: [f64; 3],
    capture: Option<String>,
    font: Option<Font>,
    skins: Vec<SkinGeom>,
    parts: Vec<SkinPart>,
    target: Option<Target>,
    dof: [f32; 3],            // ピントの距離・絞り・ぼけの最大の半径（px）
    near: f32,
    /// 目の位置（描く座標）・空気遠近の色と濃さ（1 m あたり）・起動してからの時刻（風で草木を揺らす）
    eye: [f32; 3],
    fog: [f32; 4],
    t0: std::time::Instant,
}

/// カメラの uniform：view_proj (64) ＋ 目の位置と時刻 (16) ＋ 空気遠近 (16) ＋ 予備 (32)
const CAM_SIZE: u64 = 128;

fn ro<'a, T: numpy::Element>(a: &'a PyReadonlyArrayDyn<'_, T>, name: &str) -> PyResult<&'a [T]> {
    a.as_slice().map_err(|_| PyValueError::new_err(format!("{name}: 連続した配列ではありません")))
}

impl View {
    fn world(&self, n: usize, cache: &mut Vec<Option<([f32; 16], bool)>>) -> ([f32; 16], bool) {
        if let Some(v) = cache[n] {
            return v;
        }
        let nd = &self.nodes[n];
        let r = match nd.parent {
            Some(p) if p < self.nodes.len() && self.nodes[p].alive => {
                let (pm, pv) = self.world(p, cache);
                (mat_mul(&pm, &nd.local), pv && nd.visible)
            }
            _ => (nd.local, nd.visible),
        };
        cache[n] = Some(r);
        r
    }

    fn check_node(&self, n: usize) -> PyResult<()> {
        if n < self.nodes.len() && self.nodes[n].alive {
            Ok(())
        } else {
            Err(PyValueError::new_err("ノードがありません"))
        }
    }

    fn check_mesh(&self, m: usize) -> PyResult<()> {
        if m < self.meshes.len() && self.meshes[m].alive {
            Ok(())
        } else {
            Err(PyValueError::new_err("メッシュがありません"))
        }
    }
}

#[pymethods]
impl View {
    #[new]
    #[pyo3(signature = (width=1280, height=720, title="Alpedia".to_string(), vsync=true, visible=true))]
    fn new(width: u32, height: u32, title: String, vsync: bool, visible: bool) -> PyResult<Self> {
        let el = EventLoop::new().map_err(|e| PyValueError::new_err(e.to_string()))?;
        let mut v = View {
            el,
            app: App { title, size: (width, height), vsync, hidden: !visible, ..Default::default() },
            nodes: vec![Node { parent: None, local: IDENT, visible: true, alive: true, tint: [1.0; 4] }],
            free_nodes: vec![],
            meshes: vec![],
            free_meshes: vec![],
            textures: vec![],
            view_proj: IDENT,
            culled: 0,
            cull_on: true,
            rprof: [0.0; 5],
            clear: [0.45, 0.65, 0.9],
            capture: None,
            font: None,
            skins: vec![],
            parts: vec![],
            target: None,
            dof: [10.0, 0.0, 0.0],
            eye: [0.0; 3],
            fog: [0.0; 4],
            t0: std::time::Instant::now(),
            near: 0.1,
        };
        // 窓ができるまで回す
        for _ in 0..200 {
            let _ = v.el.pump_app_events(Some(Duration::from_millis(5)), &mut v.app);
            if v.app.gfx.is_some() {
                break;
            }
            if let Some(e) = &v.app.err {
                return Err(PyValueError::new_err(format!("画面を作れません: {e}")));
            }
        }
        if v.app.gfx.is_none() {
            return Err(PyValueError::new_err("画面を作れません（窓が開きません）"));
        }
        Ok(v)
    }

    /// 入力を受け取る：[(種類, a, b, n)]。種類："key:<名前>"（a=1 押した/0 離した、n=くり返し）・"mouse"（a,b=動き）・
    /// "button"（a=押した、n=ボタン）・"wheel"（a）・"resize"（a,b）・"focus"（a）・"close"
    fn pump(&mut self) -> Vec<(String, f64, f64, i64)> {
        let _ = self.el.pump_app_events(Some(Duration::ZERO), &mut self.app);
        std::mem::take(&mut self.app.events)
    }

    /// 前のフレームで視野の外だったので描かなかったメッシュの数（視錐台カリング。A-20）
    fn culled_count(&self) -> usize {
        self.culled
    }

    /// 視錐台カリングを入り切りする（比べるとき用）
    /// 描画のスレッドを使うか（比べるとき用。ふつうは使う。A-22）
    fn set_render_thread(&mut self, on: bool) {
        if let Some(g) = self.app.gfx.as_mut() {
            if on && g.rt.is_none() {
                g.rt = RenderThread::start();
            } else if !on {
                g.rt = None;
            }
        }
    }

    /// render の内訳（ms の合計：包む球・カリング・転送・命令の用意・待ち）。読むと 0 に戻す
    fn render_prof(&mut self) -> Vec<f64> {
        let v = self.rprof.iter().map(|x| x * 1000.0).collect();
        self.rprof = [0.0; 5];
        v
    }

    fn render_thread(&self) -> bool {
        self.app.gfx.as_ref().map(|g| g.rt.is_some()).unwrap_or(false)
    }

    fn set_culling(&mut self, on: bool) {
        self.cull_on = on;
    }

    fn size(&self) -> (u32, u32) {
        if let Some(t) = &self.target {
            return (t.w, t.h);
        }
        self.app.gfx.as_ref().map(|g| (g.config.width, g.config.height)).unwrap_or(self.app.size)
    }

    fn set_title(&mut self, t: &str) {
        if let Some(g) = &self.app.gfx {
            g.window.set_title(t);
        }
    }

    /// 窓のアイコン（PNG・ICO の画像ファイル）。読めなければ False
    fn set_icon(&mut self, path: &str) -> bool {
        let Some(g) = &self.app.gfx else { return false };
        match image::open(path) {
            Ok(img) => {
                let rgba = img.to_rgba8();
                let (w, h) = rgba.dimensions();
                match winit::window::Icon::from_rgba(rgba.into_raw(), w, h) {
                    Ok(icon) => {
                        g.window.set_window_icon(Some(icon));
                        true
                    }
                    Err(_) => false,
                }
            }
            Err(_) => false,
        }
    }

    /// 全画面（枠なし、今のモニター）にするか、窓に戻す
    fn set_fullscreen(&mut self, on: bool) {
        if let Some(g) = &self.app.gfx {
            g.window.set_fullscreen(if on { Some(winit::window::Fullscreen::Borderless(None)) } else { None });
        }
    }

    fn fullscreen(&self) -> bool {
        self.app.gfx.as_ref().map(|g| g.window.fullscreen().is_some()).unwrap_or(false)
    }

    /// 窓の大きさ（画素）を変える（全画面のときは窓に戻したときの大きさ）
    fn set_size(&mut self, width: u32, height: u32) {
        if let Some(g) = &self.app.gfx {
            let _ = g.window.request_inner_size(winit::dpi::PhysicalSize::new(width.max(64), height.max(64)));
        }
    }

    /// マウスを窓の中に閉じ込めて隠す（視点を回す）か、戻す
    fn grab(&mut self, on: bool) {
        self.app.grab = on;
        if let Some(g) = &self.app.gfx {
            if on {
                let _ = g.window.set_cursor_grab(CursorGrabMode::Locked).or_else(|_| g.window.set_cursor_grab(CursorGrabMode::Confined));
            } else {
                let _ = g.window.set_cursor_grab(CursorGrabMode::None);
            }
            g.window.set_cursor_visible(!on);
        }
    }

    fn set_clear(&mut self, r: f64, g: f64, b: f64) {
        self.clear = [r, g, b];
    }

    /// カメラ：目の位置・前・上（ワールド）、縦の視野角（度）、近い面
    fn camera(&mut self, eye: [f64; 3], fwd: [f64; 3], up: [f64; 3], fov: f64, near: f64) {
        let n = |v: [f64; 3]| {
            let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-12);
            [v[0] / l, v[1] / l, v[2] / l]
        };
        let f = n(fwd);
        let cross = |a: [f64; 3], b: [f64; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
        let r = n(cross(up, f));
        let u = cross(f, r);
        let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let (w, h) = self.size();
        let aspect = w as f64 / h.max(1) as f64;
        let fy = 1.0 / (fov.to_radians() * 0.5).tan();
        let fx = fy / aspect;
        // ビュー（行：右・上・前）と、逆向きの奥行きの無限遠の透視投影（近い＝1、遠い→0）
        let rows = [
            [fx * r[0], fx * r[1], fx * r[2], -fx * dot(r, eye)],
            [fy * u[0], fy * u[1], fy * u[2], -fy * dot(u, eye)],
            [0.0, 0.0, 0.0, near],
            [f[0], f[1], f[2], -dot(f, eye)],
        ];
        let mut m = [0f32; 16];
        for c in 0..4 {
            for rr in 0..4 {
                m[c * 4 + rr] = rows[rr][c] as f32;
            }
        }
        self.view_proj = m;
        self.near = near as f32;
        self.eye = [eye[0] as f32, eye[1] as f32, eye[2] as f32];
    }

    /// 空気遠近：遠くの物を色 (r, g, b) に寄せる。density は 1 m あたりの濃さ（0 で無し）
    fn set_fog(&mut self, r: f64, g: f64, b: f64, density: f64) {
        self.fog = [r as f32, g as f32, b as f32, density.max(0.0) as f32];
    }

    /// 遠くを不透明に（ガラス）：目からこの距離（m）より遠い所は不透明（近づくと急に透ける）。0 で切る（A-14・A-16）
    fn mesh_fade(&mut self, m: usize, dist: f32) -> PyResult<()> {
        self.check_mesh(m)?;
        self.meshes[m].fade = dist.max(0.0);
        Ok(())
    }

    /// 草木の揺れ：メッシュを風で揺らす強さ（m。頂点の法線の長さ − 1 が揺れる割合）
    fn mesh_wind(&mut self, m: usize, strength: f32) -> PyResult<()> {
        self.check_mesh(m)?;
        self.meshes[m].extra[2] = strength;
        Ok(())
    }

    /// 地形の描き方（A-35）：頂点の不透明さの所が高さ（m）。急な所に地層の縞を描き、テクスチャを高さに沿って貼る
    fn mesh_terrain(&mut self, m: usize, on: bool) -> PyResult<()> {
        self.check_mesh(m)?;
        self.meshes[m].extra[0] = if on { -1.0 } else { 0.0 };
        Ok(())
    }

    /// 絵を流す速さ（1 秒に絵の何枚分、下へ。滝の水）
    fn mesh_flow(&mut self, m: usize, speed: f32) -> PyResult<()> {
        self.check_mesh(m)?;
        self.meshes[m].extra[3] = speed;
        Ok(())
    }

    /// 描く先を、窓の代わりに width×height の画（窓の外）にする（0 で窓に戻す）。ムービーの道具が使う。
    /// このあと size() はこの大きさを返し、render() はここへ描く（窓には出さない）。画素は read_target() で読む
    fn set_target(&mut self, width: u32, height: u32) -> PyResult<()> {
        if width == 0 || height == 0 {
            self.target = None;
            return Ok(());
        }
        let g = self.app.gfx.as_mut().ok_or_else(|| PyValueError::new_err("画面がありません"))?;
        let lim = g.device.limits().max_texture_dimension_2d;
        if width > lim || height > lim {
            return Err(PyValueError::new_err(format!("大きすぎます（{lim} まで）")));
        }
        self.target = Some(g.make_target(width, height));
        Ok(())
    }

    /// ピントのぼかし（set_target で描くときだけ）：ピントの距離（m）・絞り（0 でぼかさない）・ぼけの最大の半径（px）
    fn set_dof(&mut self, focus: f32, aperture: f32, max_px: f32) {
        self.dof = [focus.max(0.05), aperture, max_px];
    }

    /// set_target の画の画素（RGB、上の行から、幅×高さ×3 バイト）。直前の render() で描いた物
    fn read_target<'py>(&mut self, py: Python<'py>) -> PyResult<Bound<'py, pyo3::types::PyBytes>> {
        let t = self.target.as_ref().ok_or_else(|| PyValueError::new_err("set_target をしていません"))?;
        let g = self.app.gfx.as_ref().ok_or_else(|| PyValueError::new_err("画面がありません"))?;
        let (w, h) = (t.w, t.h);
        let row = (w * 4).div_ceil(256) * 256;
        let buf = g.device.create_buffer(&wgpu::BufferDescriptor {
            label: None, size: (row * h) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false });
        let mut enc = g.device.create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            (if t.blurred { &t.out } else { &t.color }).as_image_copy(),
            wgpu::TexelCopyBufferInfo { buffer: &buf, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(h) } },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        g.queue.submit(Some(enc.finish()));
        let sl = buf.slice(..);
        sl.map_async(wgpu::MapMode::Read, |_| {});
        let _ = g.device.poll(wgpu::Maintain::Wait);
        let data = sl.get_mapped_range();
        let bgr = matches!(g.config.format, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb);
        let mut px = vec![0u8; (w * h * 3) as usize];
        for y in 0..h as usize {
            let src = &data[y * row as usize..y * row as usize + w as usize * 4];
            let dst = &mut px[y * w as usize * 3..(y + 1) * w as usize * 3];
            for x in 0..w as usize {
                let (a, b, c) = (src[x * 4], src[x * 4 + 1], src[x * 4 + 2]);
                let (r, gg, bb) = if bgr { (c, b, a) } else { (a, b, c) };
                dst[x * 3] = r;
                dst[x * 3 + 1] = gg;
                dst[x * 3 + 2] = bb;
            }
        }
        drop(data);
        buf.unmap();
        Ok(pyo3::types::PyBytes::new_bound(py, &px))
    }

    // ---- ノード ----
    #[pyo3(signature = (parent=0))]
    fn node_new(&mut self, parent: usize) -> PyResult<usize> {
        self.check_node(parent)?;
        let n = Node { parent: Some(parent), local: IDENT, visible: true, alive: true, tint: [1.0; 4] };
        Ok(if let Some(k) = self.free_nodes.pop() {
            self.nodes[k] = n;
            k
        } else {
            self.nodes.push(n);
            self.nodes.len() - 1
        })
    }

    /// 行ベクトル形式の 4x4（16 個、行の順）
    fn node_mat(&mut self, n: usize, m: Vec<f64>) -> PyResult<()> {
        self.check_node(n)?;
        if m.len() != 16 {
            return Err(PyValueError::new_err("行列は 16 個"));
        }
        let mut a = [0f32; 16];
        for (k, x) in m.iter().enumerate() {
            a[k] = *x as f32;
        }
        self.nodes[n].local = a;
        Ok(())
    }

    fn node_pos(&mut self, n: usize, x: f64, y: f64, z: f64) -> PyResult<()> {
        self.check_node(n)?;
        let l = &mut self.nodes[n].local;
        l[12] = x as f32;
        l[13] = y as f32;
        l[14] = z as f32;
        Ok(())
    }

    fn node_show(&mut self, n: usize, on: bool) -> PyResult<()> {
        self.check_node(n)?;
        self.nodes[n].visible = on;
        Ok(())
    }

    fn node_tint(&mut self, n: usize, r: f32, g: f32, b: f32, a: f32) -> PyResult<()> {
        self.check_node(n)?;
        self.nodes[n].tint = [r, g, b, a];
        Ok(())
    }

    fn node_parent(&mut self, n: usize, p: usize) -> PyResult<()> {
        self.check_node(n)?;
        self.check_node(p)?;
        self.nodes[n].parent = Some(p);
        Ok(())
    }

    /// ノードとその子・メッシュを消す
    fn node_remove(&mut self, n: usize) -> PyResult<()> {
        if n == 0 || n >= self.nodes.len() || !self.nodes[n].alive {
            return Ok(());
        }
        let mut gone = vec![false; self.nodes.len()];
        gone[n] = true;
        loop {
            let mut changed = false;
            for k in 0..self.nodes.len() {
                if !gone[k] && self.nodes[k].alive {
                    if let Some(p) = self.nodes[k].parent {
                        if gone[p] {
                            gone[k] = true;
                            changed = true;
                        }
                    }
                }
            }
            if !changed {
                break;
            }
        }
        for k in 0..self.nodes.len() {
            if gone[k] {
                self.nodes[k].alive = false;
                self.free_nodes.push(k);
            }
        }
        for (m, mesh) in self.meshes.iter_mut().enumerate() {
            if mesh.alive && gone[mesh.node] {
                mesh.alive = false;
                mesh.vbuf = None;
                mesh.ibuf = None;
                mesh.verts = Vec::new();
                mesh.idx = Vec::new();
                self.free_meshes.push(m);
            }
        }
        Ok(())
    }

    // ---- メッシュ ----
    fn mesh_new(&mut self, node: usize) -> PyResult<usize> {
        self.check_node(node)?;
        let m = Mesh {
            node, verts: vec![], idx: vec![], dirty_v: false, dirty_i: false, vbuf: None, ibuf: None, n_idx: 0, tex: [None, None],
            blend: false, depth_write: true, two_sided: true, depth_offset: 0, bin: 0, alive: true, overlay: false, cutoff: 0.0, add: false, extra: [0.0; 4], fade: 0.0, bound: None,
        };
        Ok(if let Some(k) = self.free_meshes.pop() {
            self.meshes[k] = m;
            k
        } else {
            self.meshes.push(m);
            self.meshes.len() - 1
        })
    }

    /// 頂点 (n,12) float32 と、三角形 (m,3)（None なら前と同じ）
    #[pyo3(signature = (m, verts, tris=None))]
    fn mesh_set(&mut self, m: usize, verts: PyReadonlyArrayDyn<'_, f32>, tris: Option<PyReadonlyArrayDyn<'_, i64>>) -> PyResult<()> {
        self.check_mesh(m)?;
        let v = ro(&verts, "verts")?;
        if v.len() % 12 != 0 {
            return Err(PyValueError::new_err("頂点は (n,12)"));
        }
        let nv = v.len() / 12;
        let mesh = &mut self.meshes[m];
        if let Some(t) = &tris {
            let t = ro(t, "tris")?;
            if t.iter().any(|&i| i < 0 || i as usize >= nv) {
                return Err(PyValueError::new_err("三角形の頂点の番号が範囲外"));
            }
            mesh.idx = t.iter().map(|&i| i as u32).collect();
            mesh.dirty_i = true;
        } else if mesh.idx.iter().any(|&i| i as usize >= nv) {
            return Err(PyValueError::new_err("頂点の数が変わるときは三角形も渡す"));
        }
        mesh.verts.clear();
        mesh.verts.extend_from_slice(v);
        mesh.dirty_v = true;
        mesh.bound = None; // 包む球は頂点を入れたときだけ作り直す（A-22）
        let _ = verts.shape();
        Ok(())
    }

    /// 見え方：半透明・奥行きを書く・両面・手前に寄せる量・描く順（大きいほど後）
    #[pyo3(signature = (m, blend=false, depth_write=true, two_sided=true, depth_offset=0, bin=0))]
    fn mesh_props(&mut self, m: usize, blend: bool, depth_write: bool, two_sided: bool, depth_offset: i32, bin: i32) -> PyResult<()> {
        self.check_mesh(m)?;
        let x = &mut self.meshes[m];
        x.blend = blend;
        x.depth_write = depth_write;
        x.two_sided = two_sided;
        x.depth_offset = depth_offset.clamp(0, 8);
        x.bin = bin;
        Ok(())
    }

    /// 足し算で重ねるか（光る物。半透明として後で描く）
    fn mesh_add(&mut self, m: usize, on: bool) -> PyResult<()> {
        self.check_mesh(m)?;
        self.meshes[m].add = on;
        Ok(())
    }

    /// テクスチャ：slot 0（本来のテクスチャ）・1（掛け合わせる2枚目）。tex < 0 で外す
    fn mesh_tex(&mut self, m: usize, slot: usize, tex: i64) -> PyResult<()> {
        self.check_mesh(m)?;
        if slot > 1 || (tex >= 0 && tex as usize >= self.textures.len()) {
            return Err(PyValueError::new_err("mesh_tex"));
        }
        self.meshes[m].tex[slot] = if tex < 0 { None } else { Some(tex as usize) };
        Ok(())
    }

    /// 不透明さがこれより小さい所は描かない（VRM の MASK）
    /// 立体映像（ホログラム）の描き方にする（on）・その時刻（走査線が流れる）。頂点の色は (縁の光り方, 高さ m, 明るさの倍率)、
    /// 不透明度は濃さ、ノードの色（tint）が光の色。ムービーの道具が使う
    fn mesh_holo(&mut self, m: usize, on: bool, time: f32) -> PyResult<()> {
        self.check_mesh(m)?;
        self.meshes[m].extra = [if on { 1.0 } else { 0.0 }, time, 0.0, 0.0];
        Ok(())
    }

    fn mesh_cutoff(&mut self, m: usize, cutoff: f32) -> PyResult<()> {
        self.check_mesh(m)?;
        self.meshes[m].cutoff = cutoff;
        Ok(())
    }

    // ---- 骨で曲げる形（VRM） ----
    /// もとの頂点：位置 (n,3)・法線 (n,3)・骨の番号 (n,4)・重み (n,4)・まばたきのずれ (n,3)。戻り値は形の番号。
    fn skin_geom(&mut self, pos: PyReadonlyArrayDyn<'_, f32>, nrm: PyReadonlyArrayDyn<'_, f32>, joints: PyReadonlyArrayDyn<'_, f32>,
                 weights: PyReadonlyArrayDyn<'_, f32>, morph: PyReadonlyArrayDyn<'_, f32>) -> PyResult<usize> {
        let (p, n, j, w, mo) = (ro(&pos, "pos")?, ro(&nrm, "nrm")?, ro(&joints, "joints")?, ro(&weights, "weights")?, ro(&morph, "morph")?);
        let nv = p.len() / 3;
        if n.len() != nv * 3 || j.len() != nv * 4 || w.len() != nv * 4 || mo.len() != nv * 3 {
            return Err(PyValueError::new_err("skin_geom: 配列の大きさが合いません"));
        }
        self.skins.push(SkinGeom {
            pos: p.to_vec(), nrm: n.to_vec(), joints: j.iter().map(|&x| x.max(0.0).round() as u32).collect(),
            weights: w.to_vec(), morph: mo.to_vec(), alive: true,
        });
        Ok(self.skins.len() - 1)
    }

    /// 体の部品：形 geom の三角形 idx（頂点の番号、平らな配列）を mesh に描く。uv (n,2) は形の頂点ごと。戻り値は部品の番号。
    fn skin_part(&mut self, geom: usize, mesh: usize, idx: PyReadonlyArrayDyn<'_, i64>, uv: PyReadonlyArrayDyn<'_, f32>,
                 color: [f32; 4], shade: [f32; 3]) -> PyResult<usize> {
        self.check_mesh(mesh)?;
        if geom >= self.skins.len() || !self.skins[geom].alive {
            return Err(PyValueError::new_err("形がありません"));
        }
        let (ix, uvs) = (ro(&idx, "idx")?, ro(&uv, "uv")?);
        let nv = self.skins[geom].pos.len() / 3;
        if uvs.len() != nv * 2 {
            return Err(PyValueError::new_err("skin_part: uv の大きさが合いません"));
        }
        let mut map: HashMap<u32, u32> = HashMap::new();
        let mut src: Vec<u32> = Vec::new();
        let mut tri: Vec<u32> = Vec::with_capacity(ix.len());
        for &i in ix {
            if i < 0 || i as usize >= nv {
                return Err(PyValueError::new_err("skin_part: 頂点の番号が範囲の外です"));
            }
            let k = *map.entry(i as u32).or_insert_with(|| {
                src.push(i as u32);
                (src.len() - 1) as u32
            });
            tri.push(k);
        }
        let mut verts = vec![0f32; src.len() * 12];
        for (k, &i) in src.iter().enumerate() {
            verts[k * 12 + 9] = color[3];
            verts[k * 12 + 10] = uvs[i as usize * 2];
            verts[k * 12 + 11] = uvs[i as usize * 2 + 1];
        }
        let m = &mut self.meshes[mesh];
        m.verts = verts;
        m.idx = tri;
        m.dirty_v = true;
        m.bound = None; // 包む球は頂点を入れたときだけ作り直す（A-22）
        m.dirty_i = true;
        self.parts.push(SkinPart { geom, mesh, src, color, shade, alive: true });
        Ok(self.parts.len() - 1)
    }

    /// 骨の行列 bones（(J,3,4) を平らに：p' = M[:, :3] p + M[:, 3]）で部品を曲げる。blink：まばたき（0〜1）、
    /// sun：光の向き（形の座標）。陰影はトゥーン調（明るい面と影の面）で頂点の色に焼き込む。
    fn skin_pose(&mut self, parts: Vec<usize>, bones: PyReadonlyArrayDyn<'_, f32>, blink: f32, sun: [f32; 3]) -> PyResult<()> {
        let b = ro(&bones, "bones")?;
        let nb = b.len() / 12;
        let sl = (sun[0] * sun[0] + sun[1] * sun[1] + sun[2] * sun[2]).sqrt().max(1e-9);
        let sd = [sun[0] / sl, sun[1] / sl, sun[2] / sl];
        for &pi in &parts {
            if pi >= self.parts.len() || !self.parts[pi].alive {
                continue;
            }
            let part = &self.parts[pi];
            let g = &self.skins[part.geom];
            if part.mesh >= self.meshes.len() || !self.meshes[part.mesh].alive {
                continue;
            }
            let mesh = &mut self.meshes[part.mesh];
            if mesh.verts.len() != part.src.len() * 12 {
                continue;
            }
            for (k, &i) in part.src.iter().enumerate() {
                let i = i as usize;
                let mut m = [0f32; 12];
                for t in 0..4 {
                    let w = g.weights[i * 4 + t];
                    if w == 0.0 {
                        continue;
                    }
                    let j = (g.joints[i * 4 + t] as usize).min(nb.saturating_sub(1));
                    let bj = &b[j * 12..j * 12 + 12];
                    for q in 0..12 {
                        m[q] += bj[q] * w;
                    }
                }
                let p = [g.pos[i * 3] + g.morph[i * 3] * blink, g.pos[i * 3 + 1] + g.morph[i * 3 + 1] * blink,
                         g.pos[i * 3 + 2] + g.morph[i * 3 + 2] * blink];
                let n = [g.nrm[i * 3], g.nrm[i * 3 + 1], g.nrm[i * 3 + 2]];
                let o = &mut mesh.verts[k * 12..k * 12 + 12];
                for r in 0..3 {
                    o[r] = m[r * 4] * p[0] + m[r * 4 + 1] * p[1] + m[r * 4 + 2] * p[2] + m[r * 4 + 3];
                    o[3 + r] = m[r * 4] * n[0] + m[r * 4 + 1] * n[1] + m[r * 4 + 2] * n[2];
                }
                let nl = (o[3] * o[3] + o[4] * o[4] + o[5] * o[5]).sqrt();
                let ndl = if nl > 1e-6 { (o[3] * sd[0] + o[4] * sd[1] + o[5] * sd[2]) / nl } else { 1.0 };
                let kk = smoothstep(-0.1, 0.2, ndl);
                for c in 0..3 {
                    o[6 + c] = part.color[c] * (part.shade[c] + (1.0 - part.shade[c]) * kk);
                }
            }
            mesh.dirty_v = true;
        }
        Ok(())
    }

    fn skin_part_remove(&mut self, part: usize) {
        if part < self.parts.len() && self.parts[part].alive {
            self.parts[part].alive = false;
            self.parts[part].src = Vec::new();
        }
    }

    fn skin_geom_remove(&mut self, geom: usize) {
        if geom < self.skins.len() {
            let g = &mut self.skins[geom];
            g.alive = false;
            g.pos = Vec::new();
            g.nrm = Vec::new();
            g.joints = Vec::new();
            g.weights = Vec::new();
            g.morph = Vec::new();
        }
    }

    fn mesh_remove(&mut self, m: usize) -> PyResult<()> {
        if m < self.meshes.len() && self.meshes[m].alive {
            let x = &mut self.meshes[m];
            x.alive = false;
            x.vbuf = None;
            x.ibuf = None;
            x.verts = Vec::new();
            x.idx = Vec::new();
            self.free_meshes.push(m);
        }
        Ok(())
    }

    // ---- テクスチャ ----
    /// 画像ファイル（PNG）を読む。戻り値はテクスチャの番号（読めなければ -1）。nearest：ドット絵のようにくっきり
    #[pyo3(signature = (path, nearest=true))]
    fn tex_load(&mut self, path: &str, nearest: bool) -> i64 {
        match image::open(path) {
            Ok(img) => {
                // Panda3D と同じく v は下から上（画像の行を上下逆に）
                let rgba = image::imageops::flip_vertical(&img.to_rgba8());
                let (w, h) = rgba.dimensions();
                self.textures.push(Tex { w, h, rgba: rgba.into_raw(), gpu: None, nearest, dirty: false, enc: None, nomip: false });
                self.textures.len() as i64 - 1
            }
            Err(_) => -1,
        }
    }

    /// 画像ファイルの中身（PNG・JPEG）からテクスチャ。読み解くのは初めて描くとき（使わない物は画素を持たない）。
    #[pyo3(signature = (data, nearest=false))]
    fn tex_bytes(&mut self, data: Vec<u8>, nearest: bool) -> i64 {
        match image::ImageReader::new(std::io::Cursor::new(&data)).with_guessed_format().ok().and_then(|r| r.into_dimensions().ok()) {
            Some((w, h)) if w > 0 && h > 0 => {
                self.textures.push(Tex { w, h, rgba: Vec::new(), gpu: None, nearest, dirty: false, enc: Some(data), nomip: false });
                self.textures.len() as i64 - 1
            }
            _ => -1,
        }
    }

    /// 画面の上（2D、奥行きなし・最後に描く）に置くか。座標は縦の高さが 1、真ん中が原点、x 右・y 上
    fn mesh_overlay(&mut self, m: usize, on: bool) -> PyResult<()> {
        self.check_mesh(m)?;
        self.meshes[m].overlay = on;
        Ok(())
    }

    /// フォント（.ttf / .ttc。index は .ttc の中の番号）を読む
    #[pyo3(signature = (path, index=0, px=40.0))]
    fn font_load(&mut self, path: &str, index: u32, px: f32) -> PyResult<()> {
        let data = std::fs::read(path).map_err(|e| PyValueError::new_err(format!("フォントを読めません: {e}")))?;
        let font = fontdue::Font::from_bytes(data, fontdue::FontSettings { collection_index: index, scale: px, ..Default::default() })
            .map_err(|e| PyValueError::new_err(format!("フォントを読めません: {e}")))?;
        let lm = font.horizontal_line_metrics(px);
        let (ascent, line_h) = match lm {
            Some(l) => (l.ascent, l.new_line_size),
            None => (px * 0.9, px * 1.25),
        };
        self.textures.push(Tex { w: ATLAS, h: ATLAS, rgba: vec![0; (ATLAS * ATLAS * 4) as usize], gpu: None, nearest: false, dirty: false, enc: None, nomip: false });
        let tex = self.textures.len() - 1;
        self.font = Some(Font { font, px, tex, glyphs: HashMap::new(), cx: GPAD, cy: GPAD, row_h: 0, line_h, ascent });
        Ok(())
    }

    /// 文字のメッシュを作る（メッシュ m の頂点・三角形・テクスチャを置きかえる）。座標は size が1行の高さになる単位で、
    /// 1行目の上が y=0（下へ負）、x は右へ。align：0 左・1 中央・2 右。max_width > 0 なら折り返す。戻り値 (幅, 高さ)
    #[pyo3(signature = (m, text, size, color, max_width=0.0, align=0, line_height=1.25))]
    fn text_mesh(&mut self, m: usize, text: &str, size: f32, color: [f32; 4], max_width: f32, align: i32, line_height: f32)
        -> PyResult<(f32, f32)> {
        self.check_mesh(m)?;
        let View { font, textures, meshes, .. } = self;
        let f = font.as_mut().ok_or_else(|| PyValueError::new_err("フォントがありません（font_load）"))?;
        let k = size / f.px;
        // 行に分ける（折り返し）
        let mut lines: Vec<Vec<char>> = vec![vec![]];
        let mut wline = 0.0f32;
        for ch in text.chars() {
            if ch == '\n' {
                lines.push(vec![]);
                wline = 0.0;
                continue;
            }
            let adv = f.font.metrics(ch, f.px).advance_width * k;
            if max_width > 0.0 && wline + adv > max_width && !lines.last().unwrap().is_empty() {
                lines.push(vec![]);
                wline = 0.0;
            }
            lines.last_mut().unwrap().push(ch);
            wline += adv;
        }
        let mut verts: Vec<f32> = Vec::new();
        let mut idx: Vec<u32> = Vec::new();
        let lh = size * line_height;
        let mut maxw = 0.0f32;
        let widths: Vec<f32> = lines.iter().map(|l| l.iter().map(|&c| f.font.metrics(c, f.px).advance_width * k).sum()).collect();
        for w in &widths {
            maxw = maxw.max(*w);
        }
        let atlas = &mut textures[f.tex];
        for (li, line) in lines.iter().enumerate() {
            let mut x = match align {
                1 => (maxw - widths[li]) * 0.5,
                2 => maxw - widths[li],
                _ => 0.0,
            };
            let base = -(li as f32) * lh - f.ascent * k;
            for &ch in line {
                let g = match f.glyphs.get(&ch) {
                    Some(g) => *g,
                    None => {
                        let (mt, bmp) = f.font.rasterize(ch, f.px);
                        let (w, h) = (mt.width as u32, mt.height as u32);
                        if f.cx + w + GPAD >= ATLAS {
                            f.cx = GPAD;
                            f.cy += f.row_h + GPAD;
                            f.row_h = 0;
                        }
                        if f.cy + h + GPAD >= ATLAS {
                            // 置き場がいっぱい：最初から（前の文字は次に使うとき描き直す）
                            f.glyphs.clear();
                            atlas.rgba.iter_mut().for_each(|b| *b = 0);
                            f.cx = GPAD;
                            f.cy = GPAD;
                            f.row_h = 0;
                        }
                        for yy in 0..h {
                            for xx in 0..w {
                                let a = bmp[(yy * w + xx) as usize];
                                let o = (((f.cy + yy) * ATLAS + f.cx + xx) * 4) as usize;
                                atlas.rgba[o..o + 4].copy_from_slice(&[255, 255, 255, a]);
                            }
                        }
                        atlas.dirty = true;
                        let g = Glyph { x: f.cx, y: f.cy, w, h, xmin: mt.xmin as f32, ymin: mt.ymin as f32, adv: mt.advance_width };
                        f.cx += w + GPAD;
                        f.row_h = f.row_h.max(h);
                        f.glyphs.insert(ch, g);
                        g
                    }
                };
                if g.w > 0 && g.h > 0 {
                    let x0 = x + g.xmin * k;
                    let y0 = base + g.ymin * k;
                    let (x1, y1) = (x0 + g.w as f32 * k, y0 + g.h as f32 * k);
                    let (u0, v0) = (g.x as f32 / ATLAS as f32, g.y as f32 / ATLAS as f32);
                    let (u1, v1) = ((g.x + g.w) as f32 / ATLAS as f32, (g.y + g.h) as f32 / ATLAS as f32);
                    let n = (verts.len() / 12) as u32;
                    for (px, py, u, v) in [(x0, y0, u0, v1), (x1, y0, u1, v1), (x1, y1, u1, v0), (x0, y1, u0, v0)] {
                        verts.extend_from_slice(&[px, py, 0.0, 0.0, 0.0, -1.0, color[0], color[1], color[2], color[3], u, v]);
                    }
                    idx.extend_from_slice(&[n, n + 1, n + 2, n, n + 2, n + 3]);
                }
                x += g.adv * k;
            }
        }
        let mesh = &mut meshes[m];
        mesh.verts = verts;
        mesh.idx = idx;
        mesh.dirty_v = true;
        mesh.bound = None; // 包む球は頂点を入れたときだけ作り直す（A-22）
        mesh.dirty_i = true;
        mesh.tex = [Some(f.tex), None];
        mesh.blend = true;
        Ok((maxw, lines.len() as f32 * lh))
    }

    /// 調べる用：生きているメッシュ (番号, ノード, overlay, 半透明, 描く順, 三角形の数, 見えるか)
    fn debug_meshes(&self) -> Vec<(usize, usize, bool, bool, i32, usize, bool)> {
        let mut cache: Vec<Option<([f32; 16], bool)>> = vec![None; self.nodes.len()];
        self.meshes.iter().enumerate().filter(|(_, m)| m.alive).map(|(k, m)| {
            let vis = m.node < self.nodes.len() && self.nodes[m.node].alive && self.world(m.node, &mut cache).1;
            (k, m.node, m.overlay, m.blend, m.bin, m.idx.len() / 3, vis)
        }).collect()
    }

    /// 次に描く画面を PNG に保存する
    fn screenshot(&mut self, path: String) {
        self.capture = Some(path);
    }

    /// RGBA の画素（上の行から、w×h×4 バイト）からテクスチャを作る
    #[pyo3(signature = (w, h, rgba, nearest=false))]
    fn tex_rgba(&mut self, w: u32, h: u32, rgba: Vec<u8>, nearest: bool) -> PyResult<i64> {
        if rgba.len() != (w * h * 4) as usize || w == 0 || h == 0 {
            return Err(PyValueError::new_err("tex_rgba: 大きさが合いません"));
        }
        let mut flipped = Vec::with_capacity(rgba.len());
        for y in (0..h as usize).rev() {
            flipped.extend_from_slice(&rgba[y * w as usize * 4..(y + 1) * w as usize * 4]);
        }
        self.textures.push(Tex { w, h, rgba: flipped, gpu: None, nearest, dirty: false, enc: None, nomip: false });
        Ok(self.textures.len() as i64 - 1)
    }

    /// テクスチャの画素を差し替える（動画の1コマなど。上下は返して持つ）。大きさが変わってもよい
    fn tex_update(&mut self, id: usize, w: u32, h: u32, rgba: &[u8]) -> PyResult<()> {
        if id >= self.textures.len() || rgba.len() != (w * h * 4) as usize || w == 0 || h == 0 {
            return Err(PyValueError::new_err("tex_update: 大きさが合いません"));
        }
        let mut flipped = Vec::with_capacity(rgba.len());
        for y in (0..h as usize).rev() {
            flipped.extend_from_slice(&rgba[y * w as usize * 4..(y + 1) * w as usize * 4]);
        }
        let t = &mut self.textures[id];
        t.w = w;
        t.h = h;
        t.rgba = flipped;
        t.enc = None;
        t.nomip = true;
        t.dirty = true;
        Ok(())
    }

    /// 描く。戻り値：描いたメッシュの数
    fn render(&mut self) -> PyResult<usize> {
        let mut tp = std::time::Instant::now();
        let mut lap = |i: usize, pr: &mut [f64; 5]| {
            let now = std::time::Instant::now();
            pr[i] += (now - tp).as_secs_f64();
            tp = now;
        };
        // 包む球（頂点が変わったメッシュだけ作り直す。A-20）
        // 画面の上の板は要らない。頂点の多いメッシュは並べて計算する（A-22）
        {
            use rayon::prelude::*;
            self.meshes.par_iter_mut().with_min_len(8).for_each(|m| {
                if m.alive && !m.overlay && m.bound.is_none() {
                    m.bound = bound_of(&m.verts);
                }
            });
        }
        lap(0, &mut self.rprof);
        let planes = frustum_planes(&self.view_proj);
        // 行列（親子）を計算
        let mut cache: Vec<Option<([f32; 16], bool)>> = vec![None; self.nodes.len()];
        let mut draw: Vec<(usize, [f32; 16], [f32; 4])> = Vec::new();
        let mut culled = 0usize;
        for (k, m) in self.meshes.iter().enumerate() {
            if !m.alive || m.idx.is_empty() || m.verts.is_empty() || m.node >= self.nodes.len() || !self.nodes[m.node].alive {
                continue;
            }
            let (w, vis) = self.world(m.node, &mut cache);
            if vis {
                // 視野の外は描かない（画面の上の板は別。風で揺れる草木は揺れる分だけ余裕を見る）
                if !m.overlay && self.cull_on {
                    if let Some(b) = &m.bound {
                        if outside(&planes, &w, b, m.extra[2].max(0.0) * 2.0 + 0.5) {
                            culled += 1;
                            continue;
                        }
                    }
                }
                draw.push((k, w, self.nodes[m.node].tint));
            }
        }
        self.culled = culled;
        lap(1, &mut self.rprof);
        // 半透明は後に（描く順 bin で）
        draw.sort_by_key(|&(k, _, _)| (self.meshes[k].overlay, self.meshes[k].blend || self.meshes[k].add, self.meshes[k].bin));
        let View { app, meshes, textures, view_proj, clear, capture, target, dof, near, eye, fog, t0, rprof, .. } = self;
        let g = match app.gfx.as_mut() {
            Some(g) => g,
            None => return Ok(0),
        };
        // 窓に描く・写真を撮らないときは描画のスレッドに任せる（A-22）。それ以外は前のフレームが終わるのを待ってここで描く
        let use_rt = g.rt.is_some() && target.is_none() && capture.is_none();
        if use_rt {
            g.swap_slot();
        } else if let Some(rt) = g.rt.as_mut() {
            rt.wait();
        }
        // テクスチャ・頂点を GPU へ（描くメッシュが使う物だけ）
        let mut used = vec![false; textures.len()];
        for &(k, _, _) in &draw {
            for t in meshes[k].tex.iter().flatten() {
                if *t < used.len() {
                    used[*t] = true;
                }
            }
        }
        for (ti, t) in textures.iter_mut().enumerate() {
            if t.dirty {
                t.dirty = false;
                t.gpu = None;
                g.tex_bg.clear();
            }
            if t.gpu.is_none() && used[ti] {
                if t.rgba.is_empty() {
                    if let Some(img) = t.enc.as_ref().and_then(|e| image::load_from_memory(e).ok()) {
                        t.rgba = image::imageops::flip_vertical(&img.to_rgba8()).into_raw();
                    } else {
                        t.rgba = vec![255; (t.w * t.h * 4) as usize];
                    }
                }
                t.gpu = Some(Gfx::upload_tex(&g.device, &g.queue, t.w, t.h, &t.rgba, !t.nearest && !t.nomip));
                if t.enc.is_some() {
                    t.rgba = Vec::new();
                }
            }
        }
        for &(k, _, _) in &draw {
            let m = &mut meshes[k];
            if m.dirty_v {
                let bytes: &[u8] = bytemuck::cast_slice(&m.verts);
                let need = bytes.len() as u64;
                match &m.vbuf {
                    Some((b, cap)) if *cap >= need => g.queue.write_buffer(b, 0, bytes),
                    _ => {
                        let b = g.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                            label: None, contents: bytes, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST });
                        m.vbuf = Some((b, need));
                    }
                }
                m.dirty_v = false;
            }
            if m.dirty_i {
                let bytes: &[u8] = bytemuck::cast_slice(&m.idx);
                let need = bytes.len() as u64;
                match &m.ibuf {
                    Some((b, cap)) if *cap >= need => g.queue.write_buffer(b, 0, bytes),
                    _ => {
                        let b = g.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                            label: None, contents: bytes, usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST });
                        m.ibuf = Some((b, need));
                    }
                }
                m.n_idx = m.idx.len() as u32;
                m.dirty_i = false;
            }
        }
        lap(2, rprof);
        // 行列などをまとめて1つの uniform に
        let need = (draw.len().max(1) as u64) * MODEL_STRIDE;
        if g.model_buf.as_ref().map(|x| x.1 < need).unwrap_or(true) {
            let cap = need.next_power_of_two().max(MODEL_STRIDE * 64);
            let b = g.device.create_buffer(&wgpu::BufferDescriptor {
                label: None, size: cap, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
            let bg = g.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &g.model_bgl,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: &b, offset: 0, size: wgpu::BufferSize::new(112) }),
                }],
            });
            g.model_buf = Some((b, cap, bg));
        }
        let mut data = vec![0u8; need as usize];
        for (q, &(k, w, tint)) in draw.iter().enumerate() {
            let m = &meshes[k];
            let flags = [if m.tex[1].is_some() { 1.0f32 } else { 0.0 }, if m.tex[0].is_some() { 1.0 } else { 0.0 }, m.cutoff, m.fade];
            let o = q * MODEL_STRIDE as usize;
            data[o..o + 64].copy_from_slice(bytemuck::cast_slice(&w));
            data[o + 64..o + 80].copy_from_slice(bytemuck::cast_slice(&tint));
            data[o + 80..o + 96].copy_from_slice(bytemuck::cast_slice(&flags));
            data[o + 96..o + 112].copy_from_slice(bytemuck::cast_slice(&m.extra));
        }
        g.queue.write_buffer(&g.model_buf.as_ref().unwrap().0, 0, &data);
        let mut cam = [0f32; 32];
        cam[..16].copy_from_slice(view_proj);
        cam[16..19].copy_from_slice(eye);
        cam[19] = t0.elapsed().as_secs_f32();
        cam[20..24].copy_from_slice(fog);
        g.queue.write_buffer(&g.cam_buf, 0, bytemuck::cast_slice(&cam));
        // 画面の上（overlay）：縦の高さが 1、真ん中が原点、x 右・y 上
        let (tw, th) = target.as_ref().map(|t| (t.w, t.h)).unwrap_or((g.config.width, g.config.height));
        let aspect = tw as f32 / th.max(1) as f32;
        let ui: [f32; 16] = [2.0 / aspect, 0.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.5, 1.0];
        let mut uic = [0f32; 32];
        uic[..16].copy_from_slice(&ui);
        g.queue.write_buffer(&g.ui_buf, 0, bytemuck::cast_slice(&uic));
        // テクスチャの組の bind group
        for &(k, _, _) in &draw {
            let key = (meshes[k].tex[0].map(|x| x as i64).unwrap_or(-1), meshes[k].tex[1].map(|x| x as i64).unwrap_or(-1));
            if !g.tex_bg.contains_key(&key) {
                let v0 = if key.0 >= 0 { textures[key.0 as usize].gpu.as_ref().unwrap() } else { &g.white };
                let v1 = if key.1 >= 0 { textures[key.1 as usize].gpu.as_ref().unwrap() } else { &g.white };
                let near = key.0 < 0 || textures[key.0 as usize].nearest;
                let bg = g.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: None,
                    layout: &g.tex_bgl,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(v0) },
                        wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(v1) },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::Sampler(if near { &g.sampler_near } else { &g.sampler_lin }),
                        },
                    ],
                });
                g.tex_bg.insert(key, bg);
            }
        }
        for &(k, _, _) in &draw {
            let m = &meshes[k];
            let pk = PipeKey { blend: m.blend, add: m.add, depth_write: m.depth_write, cull: !m.two_sided, offset: m.depth_offset, overlay: m.overlay };
            g.pipe(pk);
        }
        if use_rt {
            let mbg = g.model_buf.as_ref().unwrap().2.clone();
            let mut draws = Vec::with_capacity(draw.len());
            for (q, &(k, _, _)) in draw.iter().enumerate() {
                let m = &meshes[k];
                let (vb, ib) = match (&m.vbuf, &m.ibuf) {
                    (Some(v), Some(i)) => (v.0.clone(), i.0.clone()),
                    _ => continue,
                };
                let pk = PipeKey { blend: m.blend, add: m.add, depth_write: m.depth_write, cull: !m.two_sided, offset: m.depth_offset, overlay: m.overlay };
                let key = (m.tex[0].map(|x| x as i64).unwrap_or(-1), m.tex[1].map(|x| x as i64).unwrap_or(-1));
                draws.push(DrawCmd {
                    pipe: g.pipes[&pk].clone(),
                    cam: if m.overlay { g.ui_bg.clone() } else { g.cam_bg.clone() },
                    off: (q as u64 * MODEL_STRIDE) as u32,
                    tex: g.tex_bg[&key].clone(),
                    vb,
                    ib,
                    n: m.n_idx,
                });
            }
            let job = Job {
                surface: g.surface.clone(),
                device: g.device.clone(),
                queue: g.queue.clone(),
                config: g.config.clone(),
                depth: g.depth.clone(),
                clear: [clear[0], clear[1], clear[2]],
                model_bg: mbg,
                draws,
            };
            let n = draw.len();
            lap(3, rprof);
            if let Some(rt) = g.rt.as_mut() {
                if !rt.send(job) {
                    g.rt = None; // スレッドが止まっていたら、次からメインのスレッドで描く
                }
            }
            lap(4, rprof);
            return Ok(n);
        }
        // 描く先：窓（surface）か、窓の外の画（set_target）
        let frame = if target.is_some() {
            None
        } else {
            match g.surface.get_current_texture() {
                Ok(f) => Some(f),
                Err(_) => {
                    g.surface.configure(&g.device, &g.config);
                    return Ok(0);
                }
            }
        };
        let frame_view = frame.as_ref().map(|f| f.texture.create_view(&Default::default()));
        let (view, depth_view) = match (target.as_ref(), frame_view.as_ref()) {
            (Some(t), _) => (&t.color_view, &t.depth_view),
            (None, Some(v)) => (v, &g.depth),
            (None, None) => return Ok(0),
        };
        let mut enc = g.device.create_command_encoder(&Default::default());
        {
            let lin = |x: f64| x;
            let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r: lin(clear[0]), g: lin(clear[1]), b: lin(clear[2]), a: 1.0 }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: depth_view,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            rp.set_bind_group(0, &g.cam_bg, &[]);
            let mbg = &g.model_buf.as_ref().unwrap().2;
            for (q, &(k, _, _)) in draw.iter().enumerate() {
                let m = &meshes[k];
                let (vb, ib) = match (&m.vbuf, &m.ibuf) {
                    (Some(v), Some(i)) => (&v.0, &i.0),
                    _ => continue,
                };
                let pk = PipeKey { blend: m.blend, add: m.add, depth_write: m.depth_write, cull: !m.two_sided, offset: m.depth_offset, overlay: m.overlay };
                rp.set_pipeline(&g.pipes[&pk]);
                rp.set_bind_group(0, if m.overlay { &g.ui_bg } else { &g.cam_bg }, &[]);
                rp.set_bind_group(1, mbg, &[(q as u64 * MODEL_STRIDE) as u32]);
                let key = (m.tex[0].map(|x| x as i64).unwrap_or(-1), m.tex[1].map(|x| x as i64).unwrap_or(-1));
                rp.set_bind_group(2, &g.tex_bg[&key], &[]);
                rp.set_vertex_buffer(0, vb.slice(..));
                rp.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                rp.draw_indexed(0..m.n_idx, 0, 0..1);
            }
        }
        // ピントのぼかし（窓の外の画に描いたときだけ）
        let blur = target.is_some() && dof[1] > 0.0 && dof[2] >= 0.5;
        if blur {
            let t = target.as_ref().unwrap();
            let d = g.dof.as_ref().unwrap();
            let u: [f32; 8] = [dof[0], dof[1], dof[2], *near, t.w as f32, t.h as f32, 0.0, 0.0];
            g.queue.write_buffer(&d.buf, 0, bytemuck::cast_slice(&u));
            let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &t.out_view,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            rp.set_pipeline(&d.pipe);
            rp.set_bind_group(0, &t.dof_bg, &[]);
            rp.draw(0..3, 0..1);
        }
        let shot = capture.take().and_then(|path| {
            let frame = frame.as_ref()?;
            if !g.config.usage.contains(wgpu::TextureUsages::COPY_SRC) {
                return None;
            }
            let (w, h) = (g.config.width, g.config.height);
            let row = (w * 4).div_ceil(256) * 256;
            let buf = g.device.create_buffer(&wgpu::BufferDescriptor {
                label: None, size: (row * h) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false });
            enc.copy_texture_to_buffer(
                frame.texture.as_image_copy(),
                wgpu::TexelCopyBufferInfo { buffer: &buf, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(h) } },
                wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            );
            Some((path, buf, row, w, h))
        });
        g.queue.submit(Some(enc.finish()));
        if let Some((path, buf, row, w, h)) = shot {
            let sl = buf.slice(..);
            sl.map_async(wgpu::MapMode::Read, |_| {});
            let _ = g.device.poll(wgpu::Maintain::Wait);
            let data = sl.get_mapped_range();
            let bgr = matches!(g.config.format, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb);
            let mut px = Vec::with_capacity((w * h * 4) as usize);
            for y in 0..h {
                for x in 0..w {
                    let o = (y * row + x * 4) as usize;
                    let (r, gg, b) = if bgr { (data[o + 2], data[o + 1], data[o]) } else { (data[o], data[o + 1], data[o + 2]) };
                    px.extend_from_slice(&[r, gg, b, 255]);
                }
            }
            drop(data);
            buf.unmap();
            let _ = image::save_buffer(&path, &px, w, h, image::ColorType::Rgba8);
        }
        if let Some(t) = target.as_mut() {
            t.blurred = blur;
        }
        if let Some(frame) = frame {
            frame.present();
        }
        Ok(draw.len())
    }
}

#[pymodule]
fn alpedia_view(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<View>()?;
    m.add_class::<audio::Audio>()?;
    m.add("VERSION", env!("CARGO_PKG_VERSION"))?;
    Ok(())
}
