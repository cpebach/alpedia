//! View 本体：窓を開く・入力を受け取る・窓の設定・カメラ・空気遠近・窓の外の画（ムービーの道具）。

use std::time::Duration;

use winit::event_loop::EventLoop;
use winit::platform::pump_events::EventLoopExtPumpEvents;
use winit::window::CursorGrabMode;

use super::app::{App, Event};
use super::gfx::{Font, Mesh, Node, RenderThread, SkinGeom, SkinPart, Target, Tex, IDENT};
use super::light::Light;
use super::ViewResult;

/// 画面（窓 1 つと、その中の場面）。もとの Python の `alpedia_view.View`。
///
/// 作ったスレッドでだけ使う（Send ではない）。winit の決まりで、1 つのプロセスで作れるのは 1 つだけ
/// （閉じてもう一度作ることもできない）。描くのは `render()`、入力は `pump()` で受け取る。
pub struct View {
    pub(super) el: EventLoop<()>,
    pub(super) app: App,
    pub(super) nodes: Vec<Node>,
    pub(super) free_nodes: Vec<usize>,
    pub(super) meshes: Vec<Mesh>,
    pub(super) free_meshes: Vec<usize>,
    pub(super) textures: Vec<Tex>,
    pub(super) view_proj: [f32; 16],
    pub(super) culled: usize,            // 前のフレームで視野の外だったので描かなかったメッシュの数（A-20）
    pub(super) rprof: [f64; 5],          // render の内訳（秒の合計：包む球・カリング・転送・命令の用意・待ち）。render_prof で読む
    pub(super) cull_on: bool,            // 視錐台カリングをするか（比べるとき用。ふつうは true）
    pub(super) clear: [f64; 3],
    pub(super) capture: Option<String>,
    pub(super) font: Option<Font>,
    pub(super) skins: Vec<SkinGeom>,
    pub(super) parts: Vec<SkinPart>,
    pub(super) target: Option<Target>,
    pub(super) dof: [f32; 3],            // ピントの距離・絞り・ぼけの最大の半径（px）
    pub(super) near: f32,
    /// 目の位置（描く座標）・空気遠近の色と濃さ（1 m あたり）・起動してからの時刻（風で草木を揺らす）
    pub(super) eye: [f32; 3],
    pub(super) light: Option<Light>,     // 昼夜の光（無ければ焼き込んだ陰影のまま）
    pub(super) fog: [f32; 4],
    pub(super) t0: crate::util::clock::Moment,
    /// 自動プレイの入力（Some の間は、窓の入力を捨ててこれだけを受け取り、本物のマウスには触らない）
    pub(super) feed: Option<Vec<Event>>,
}

impl View {
    /// 窓を開く（もとの既定値は 1280, 720, "Alpedia", vsync=true, visible=true）。
    /// visible=false なら見えない窓（ムービーの道具が set_target で描くとき）
    pub fn new(width: u32, height: u32, title: &str, vsync: bool, visible: bool) -> ViewResult<Self> {
        let mut b = EventLoop::builder();
        // メインでないスレッドからでも開けるように（Windows。ムービーの道具・試しのため）
        #[cfg(windows)]
        {
            use winit::platform::windows::EventLoopBuilderExtWindows;
            b.with_any_thread(true);
        }
        let el = b.build().map_err(|e| format!("画面を作れません: {e}"))?;
        let mut v = View {
            el,
            app: App { title: title.to_string(), size: (width, height), vsync, hidden: !visible, ..Default::default() },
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
            light: None,
            t0: crate::util::clock::Moment::now(),
            feed: None,
            near: 0.1,
        };
        // 窓ができるまで回す
        for _ in 0..200 {
            let _ = v.el.pump_app_events(Some(Duration::from_millis(5)), &mut v.app);
            if v.app.gfx.is_some() {
                break;
            }
            if let Some(e) = &v.app.err {
                return Err(format!("画面を作れません: {e}"));
            }
        }
        if v.app.gfx.is_none() {
            return Err("画面を作れません（窓が開きません）".into());
        }
        Ok(v)
    }

    /// 入力を受け取る（待たない）。種類は Event を見る
    pub fn pump(&mut self) -> Vec<Event> {
        let _ = self.el.pump_app_events(Some(Duration::ZERO), &mut self.app);
        if let Some(f) = self.feed.as_mut() {
            self.app.events.clear();
            return std::mem::take(f);
        }
        std::mem::take(&mut self.app.events)
    }

    /// 自動プレイ：次の pump で返す入力を足す（1 度呼ぶと、窓の入力は使わなくなる）
    pub fn feed(&mut self, evs: Vec<Event>) {
        self.feed.get_or_insert_with(Vec::new).extend(evs);
    }

    /// 前のフレームで視野の外だったので描かなかったメッシュの数（視錐台カリング。A-20）
    pub fn culled_count(&self) -> usize {
        self.culled
    }

    /// 描画のスレッドを使うか（比べるとき用。ふつうは使う。A-22）
    pub fn set_render_thread(&mut self, on: bool) {
        if let Some(g) = self.app.gfx.as_mut() {
            if on && g.rt.is_none() {
                g.rt = RenderThread::start();
            } else if !on {
                g.rt = None;
            }
        }
    }

    /// 描画のスレッドを使っているか
    pub fn render_thread(&self) -> bool {
        self.app.gfx.as_ref().map(|g| g.rt.is_some()).unwrap_or(false)
    }

    /// render の内訳（ms の合計：包む球・カリング・転送・命令の用意・待ち）。読むと 0 に戻す
    pub fn render_prof(&mut self) -> [f64; 5] {
        let v = self.rprof.map(|x| x * 1000.0);
        self.rprof = [0.0; 5];
        v
    }

    /// 視錐台カリングを入り切りする（比べるとき用）
    pub fn set_culling(&mut self, on: bool) {
        self.cull_on = on;
    }

    /// 描く先の大きさ（画素）。set_target をしていればその大きさ
    pub fn size(&self) -> (u32, u32) {
        if let Some(t) = &self.target {
            return (t.w, t.h);
        }
        self.app.gfx.as_ref().map(|g| (g.config.width, g.config.height)).unwrap_or(self.app.size)
    }

    pub fn set_title(&mut self, t: &str) {
        if let Some(g) = &self.app.gfx {
            g.window.set_title(t);
        }
    }

    /// 窓のアイコン（PNG・ICO の画像ファイル）。読めなければ false
    pub fn set_icon(&mut self, path: &str) -> bool {
        match image::open(path) {
            Ok(img) => {
                let rgba = img.to_rgba8();
                let (w, h) = rgba.dimensions();
                self.set_icon_rgba(w, h, rgba.into_raw())
            }
            Err(_) => false,
        }
    }

    /// 窓のアイコンを RGBA の画素（上の行から、w×h×4 バイト）で。うまくいかなければ false
    pub fn set_icon_rgba(&mut self, w: u32, h: u32, rgba: Vec<u8>) -> bool {
        let Some(g) = &self.app.gfx else { return false };
        match winit::window::Icon::from_rgba(rgba, w, h) {
            Ok(icon) => {
                g.window.set_window_icon(Some(icon));
                true
            }
            Err(_) => false,
        }
    }

    /// 全画面（枠なし、今のモニター）にするか、窓に戻す
    pub fn set_fullscreen(&mut self, on: bool) {
        if let Some(g) = &self.app.gfx {
            g.window.set_fullscreen(if on { Some(winit::window::Fullscreen::Borderless(None)) } else { None });
        }
    }

    pub fn fullscreen(&self) -> bool {
        self.app.gfx.as_ref().map(|g| g.window.fullscreen().is_some()).unwrap_or(false)
    }

    /// 窓の大きさ（画素）を変える（全画面のときは窓に戻したときの大きさ）
    pub fn set_size(&mut self, width: u32, height: u32) {
        if let Some(g) = &self.app.gfx {
            let _ = g.window.request_inner_size(winit::dpi::PhysicalSize::new(width.max(64), height.max(64)));
        }
    }

    /// マウスを窓の中に閉じ込めて隠す（視点を回す）か、戻す
    pub fn grab(&mut self, on: bool) {
        self.app.grab = on;
        if self.feed.is_some() {
            return;
        }
        if let Some(g) = &self.app.gfx {
            if on {
                let _ = g.window.set_cursor_grab(CursorGrabMode::Locked).or_else(|_| g.window.set_cursor_grab(CursorGrabMode::Confined));
            } else {
                let _ = g.window.set_cursor_grab(CursorGrabMode::None);
            }
            g.window.set_cursor_visible(!on);
        }
    }

    /// 背景の色（0〜1）
    pub fn set_clear(&mut self, r: f64, g: f64, b: f64) {
        self.clear = [r, g, b];
    }

    /// カメラ：目の位置・前・上（ワールド）、縦の視野角（度）、近い面
    pub fn camera(&mut self, eye: [f64; 3], fwd: [f64; 3], up: [f64; 3], fov: f64, near: f64) {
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
    pub fn set_fog(&mut self, r: f64, g: f64, b: f64, density: f64) {
        self.fog = [r as f32, g as f32, b as f32, density.max(0.0) as f32];
    }

    /// 昼夜の光（None なら頂点の色に焼き込んだ陰影のまま。ムービーの道具・太陽の無いワールド）
    pub fn set_light(&mut self, l: Option<Light>) {
        self.light = l;
    }

    /// 人物の陰影（トゥーン調）の光の向き（世界の向き。昼夜の光が無ければ None）
    pub fn figure_light(&self) -> Option<[f64; 3]> {
        self.light.map(|l| l.figure)
    }

    /// 描く先を、窓の代わりに width×height の画（窓の外）にする（0 で窓に戻す）。ムービーの道具が使う。
    /// このあと size() はこの大きさを返し、render() はここへ描く（窓には出さない）。画素は read_target() で読む
    pub fn set_target(&mut self, width: u32, height: u32) -> ViewResult<()> {
        if width == 0 || height == 0 {
            self.target = None;
            return Ok(());
        }
        let g = self.app.gfx.as_mut().ok_or("画面がありません")?;
        let lim = g.device.limits().max_texture_dimension_2d;
        if width > lim || height > lim {
            return Err(format!("大きすぎます（{lim} まで）"));
        }
        self.target = Some(g.make_target(width, height));
        Ok(())
    }

    /// ピントのぼかし（set_target で描くときだけ）：ピントの距離（m）・絞り（0 でぼかさない）・ぼけの最大の半径（px）
    pub fn set_dof(&mut self, focus: f32, aperture: f32, max_px: f32) {
        self.dof = [focus.max(0.05), aperture, max_px];
    }

    /// set_target の画の画素（RGB、上の行から、幅×高さ×3 バイト）。直前の render() で描いた物
    pub fn read_target(&mut self) -> ViewResult<Vec<u8>> {
        let t = self.target.as_ref().ok_or("set_target をしていません")?;
        let g = self.app.gfx.as_ref().ok_or("画面がありません")?;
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
        Ok(px)
    }

    /// 次に描く画面を PNG に保存する（窓に描くときだけ）
    pub fn screenshot(&mut self, path: &str) {
        self.capture = Some(path.to_string());
    }
}
