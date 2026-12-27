//! 描く：包む球・視錐台カリング・GPU への転送・描く順を決め、描画のスレッドへ渡す（または、ここで描く）。

use wgpu::util::DeviceExt;

use super::gfx::{bound_of, draw_sky, frustum_planes, outside, Gfx, Job, DrawCmd, PipeKey, MODEL_STRIDE};
use super::window::View;

impl View {
    /// 描く。戻り値：描いたメッシュの数（描画のスレッドに任せたときは、渡したメッシュの数）
    pub fn render(&mut self) -> usize {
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
        let View { app, meshes, textures, view_proj, clear, capture, target, dof, near, eye, fog, light, t0, rprof, .. } = self;
        let g = match app.gfx.as_mut() {
            Some(g) => g,
            None => return 0,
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
        let mut cam = [0f32; 64];
        cam[..16].copy_from_slice(view_proj);
        cam[16..19].copy_from_slice(eye);
        cam[19] = t0.elapsed().as_secs_f32();
        cam[20..24].copy_from_slice(fog);
        cam[24..27].copy_from_slice(&clear.map(|x| x as f32));
        if let Some(l) = light {
            cam[27] = l.dip as f32;
            cam[28..60].copy_from_slice(&l.pack());
        }
        g.queue.write_buffer(&g.cam_buf, 0, bytemuck::cast_slice(&cam));
        // 画面の上（overlay）：縦の高さが 1、真ん中が原点、x 右・y 上
        let (tw, th) = target.as_ref().map(|t| (t.w, t.h)).unwrap_or((g.config.width, g.config.height));
        let aspect = tw as f32 / th.max(1) as f32;
        let ui: [f32; 16] = [2.0 / aspect, 0.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.5, 1.0];
        let mut uic = [0f32; 64];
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
                sky: (g.sky.clone(), g.cam_bg.clone()),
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
            return n;
        }
        // 描く先：窓（surface）か、窓の外の画（set_target）
        let frame = if target.is_some() {
            None
        } else {
            match g.surface.get_current_texture() {
                Ok(f) => Some(f),
                Err(_) => {
                    g.surface.configure(&g.device, &g.config);
                    return 0;
                }
            }
        };
        let frame_view = frame.as_ref().map(|f| f.texture.create_view(&Default::default()));
        let (view, depth_view) = match (target.as_ref(), frame_view.as_ref()) {
            (Some(t), _) => (&t.color_view, &t.depth_view),
            (None, Some(v)) => (v, &g.depth),
            (None, None) => return 0,
        };
        let mut enc = g.device.create_command_encoder(&Default::default());
        {
            let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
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
            draw_sky(&mut rp, &g.sky, &g.cam_bg);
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
        draw.len()
    }
}
