//! 絵を描く小さな道具。前の版の道具が使っていた Pillow（ImageDraw の線・多角形・だ円、LANCZOS の縮小、
//! GaussianBlur）と同じ計算をして、同じ画素ができるようにしたもの。
//!
//! 画素は Pillow と同じく 1 画素 4 バイト（RGBA）。1 色の絵（Pillow の "L"）は 0 番目のバイトだけ使う。

/// 4 バイトの画素の絵
#[derive(Clone)]
pub struct Img {
    pub w: usize,
    pub h: usize,
    pub px: Vec<[u8; 4]>,
}

/// Pillow の ROUND_UP（0.5 は 0 から遠い方へ）
fn round_up_f64(f: f64) -> i32 {
    if f >= 0.0 {
        (f + 0.5).floor() as i32
    } else {
        -((f.abs() + 0.5).floor()) as i32
    }
}

/// Pillow の ROUND_DOWN（0.5 は 0 に近い方へ）
fn round_down_f64(f: f64) -> i32 {
    if f >= 0.0 {
        (f - 0.5).ceil() as i32
    } else {
        -((f.abs() - 0.5).ceil()) as i32
    }
}

/// float の値に使う ROUND_UP（足し算は float でする。C の `floor(f + 0.5F)`）
fn round_up_f32(f: f32) -> i32 {
    if f >= 0.0 {
        ((f + 0.5f32) as f64).floor() as i32
    } else {
        -(((f.abs() + 0.5f32) as f64).floor()) as i32
    }
}

fn round_down_f32(f: f32) -> i32 {
    if f >= 0.0 {
        ((f - 0.5f32) as f64).ceil() as i32
    } else {
        -(((f.abs() - 0.5f32) as f64).ceil()) as i32
    }
}

/// 多角形の辺（Pillow の Edge）
#[derive(Clone, Copy)]
struct Edge {
    x0: i32,
    y0: i32,
    xmin: i32,
    ymin: i32,
    xmax: i32,
    ymax: i32,
    dx: f32,
}

fn edge(x0: i32, y0: i32, x1: i32, y1: i32) -> Edge {
    let (xmin, xmax) = if x0 <= x1 { (x0, x1) } else { (x1, x0) };
    let (ymin, ymax) = if y0 <= y1 { (y0, y1) } else { (y1, y0) };
    let dx = if y0 == y1 { 0.0 } else { (x1 - x0) as f32 / (y1 - y0) as f32 };
    Edge { x0, y0, xmin, ymin, xmax, ymax, dx }
}

impl Img {
    pub fn new(w: usize, h: usize, fill: [u8; 4]) -> Img {
        Img { w, h, px: vec![fill; w * h] }
    }

    pub fn get(&self, x: usize, y: usize) -> [u8; 4] {
        self.px[y * self.w + x]
    }

    fn point(&mut self, x: i32, y: i32, ink: [u8; 4]) {
        if x >= 0 && (x as usize) < self.w && y >= 0 && (y as usize) < self.h {
            self.px[y as usize * self.w + x as usize] = ink;
        }
    }

    /// 横の線（Pillow の hline32）
    fn hline(&mut self, mut x0: i32, y0: i32, mut x1: i32, ink: [u8; 4]) {
        if y0 < 0 || y0 as usize >= self.h {
            return;
        }
        if x0 < 0 {
            x0 = 0;
        } else if x0 as usize >= self.w {
            return;
        }
        if x1 < 0 {
            return;
        } else if x1 as usize >= self.w {
            x1 = self.w as i32 - 1;
        }
        let row = y0 as usize * self.w;
        while x0 <= x1 {
            self.px[row + x0 as usize] = ink;
            x0 += 1;
        }
    }

    /// 辺の並びで囲まれた所を塗る（Pillow の polygon_generic）
    fn fill_edges(&mut self, e: &[Edge], ink: [u8; 4]) {
        if e.is_empty() {
            return;
        }
        let mut ymin = self.h as i32 - 1;
        let mut ymax = 0;
        let mut table: Vec<Edge> = Vec::with_capacity(e.len());
        for ed in e {
            ymin = ymin.min(ed.ymin);
            ymax = ymax.max(ed.ymax);
            if ed.ymin == ed.ymax {
                self.hline(ed.xmin, ed.ymin, ed.xmax, ink);
                continue;
            }
            table.push(*ed);
        }
        if ymin < 0 {
            ymin = 0;
        }
        if ymax > self.h as i32 {
            ymax = self.h as i32;
        }
        let mut xx: Vec<f32> = Vec::with_capacity(table.len() * 2);
        let mut y = ymin;
        while y <= ymax {
            xx.clear();
            for i in 0..table.len() {
                let cur = table[i];
                if y >= cur.ymin && y <= cur.ymax {
                    let xv = (y - cur.y0) as f32 * cur.dx + cur.x0 as f32;
                    xx.push(xv);
                    if y == cur.ymax && y < ymax {
                        // 形がそろうように（Pillow と同じ）
                        xx.push(xv);
                    } else if cur.dx != 0.0 && xx.len() % 2 == 1 && xv.round() == xv {
                        // 離れた角をつなぐ（Pillow と同じ）
                        // （Pillow の C の元は手元に無いので、Pillow 11 の描いた画素と突き合わせて決めた形。
                        //   凸の四角形では 1 画素も違わない。自分と交わる四角形でまれに 1 画素違う）
                        for k in 0..table.len() {
                            if k == i {
                                continue;
                            }
                            let other = table[k];
                            if (cur.dx > 0.0 && other.dx <= 0.0) || (cur.dx < 0.0 && other.dx >= 0.0) {
                                continue;
                            }
                            let ox = (y - other.y0) as f32 * other.dx + other.x0 as f32;
                            let at_end = |e: &Edge| y == e.ymin || y == e.ymax;
                            if xv == ox && at_end(&cur) && at_end(&other) {
                                let offset = if y == cur.ymax { -1 } else { 1 };
                                let adj = (y + offset - cur.y0) as f32 * cur.dx + cur.x0 as f32;
                                if y + offset >= other.ymin && y + offset <= other.ymax {
                                    let adj_o = (y + offset - other.y0) as f32 * other.dx + other.x0 as f32;
                                    let last = xx.len() - 1;
                                    if xv > adj + 1.0 && xv > adj_o + 1.0 {
                                        xx[last] = (adj.max(adj_o)).round() + 0.5;
                                    } else if xv < adj - 1.0 && xv < adj_o - 1.0 {
                                        xx[last] = (adj.min(adj_o)).round() - 0.5;
                                    }
                                    break;
                                }
                            }
                        }
                    }
                }
            }
            xx.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            let mut i = 1;
            while i < xx.len() {
                self.hline(round_up_f32(xx[i - 1]), y, round_down_f32(xx[i]), ink);
                i += 2;
            }
            y += 1;
        }
    }

    /// 塗った多角形（`ImageDraw.polygon(xy, fill=ink)`）
    pub fn polygon(&mut self, pts: &[(f64, f64)], ink: [u8; 4]) {
        // 頂点は 0 に向けて切り捨てて整数にする（Pillow 11 と同じ）
        let xy: Vec<(i32, i32)> = pts.iter().map(|&(x, y)| (x as i32, y as i32)).collect();
        let n = xy.len();
        if n == 0 {
            return;
        }
        let mut e: Vec<Edge> = Vec::with_capacity(n);
        let mut i = 0;
        while i + 1 < n {
            let (x0, y0) = xy[i];
            let (x1, y1) = xy[i + 1];
            if y0 == y1 && i != 0 && y0 == xy[i - 1].1 {
                // 横の辺が続くときは 1 本にまとめる
                let px = xy[i - 1].0;
                if let Some(last) = e.last_mut() {
                    if x1 > x0 && x0 > px {
                        last.xmax = x1;
                        i += 1;
                        continue;
                    } else if x1 < x0 && x0 < px {
                        last.xmin = x1;
                        i += 1;
                        continue;
                    }
                }
            }
            e.push(edge(x0, y0, x1, y1));
            i += 1;
        }
        if xy[i] != xy[0] {
            e.push(edge(xy[i].0, xy[i].1, xy[0].0, xy[0].1));
        }
        self.fill_edges(&e, ink);
    }

    /// 太い線 1 本（Pillow の ImagingDrawWideLine）
    fn wide_line(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, ink: [u8; 4], width: i32) {
        let dx = x1 - x0;
        let dy = y1 - y0;
        if dx == 0 && dy == 0 {
            self.point(x0, y0, ink);
            return;
        }
        let big = (dx as f64).hypot(dy as f64);
        let small = (width - 1) as f64 / 2.0;
        let ratio_max = round_up_f64(small) as f64 / big;
        let ratio_min = round_down_f64(small) as f64 / big;
        let dxmin = round_down_f64(ratio_min * dy as f64);
        let dxmax = round_down_f64(ratio_max * dy as f64);
        let dymin = round_down_f64(ratio_min * dx as f64);
        let dymax = round_down_f64(ratio_max * dx as f64);
        let v = [(x0 - dxmin, y0 + dymax), (x1 - dxmin, y1 + dymax), (x1 + dxmax, y1 - dymin), (x0 + dxmax, y0 - dymin)];
        let e = [
            edge(v[0].0, v[0].1, v[1].0, v[1].1),
            edge(v[1].0, v[1].1, v[2].0, v[2].1),
            edge(v[2].0, v[2].1, v[3].0, v[3].1),
            edge(v[3].0, v[3].1, v[0].0, v[0].1),
        ];
        self.fill_edges(&e, ink);
    }

    /// 線（`ImageDraw.line(xy, fill=ink, width=width)`。幅は 2 以上で使う）
    pub fn line(&mut self, pts: &[(f64, f64)], ink: [u8; 4], width: i32) {
        for s in pts.windows(2) {
            let (a, b) = (s[0], s[1]);
            if width <= 1 {
                // 幅 1 の線はこの道具では使わない（太い線と同じ形で描いておく）
                self.wide_line(a.0 as i32, a.1 as i32, b.0 as i32, b.1 as i32, ink, 1);
            } else {
                self.wide_line(a.0 as i32, a.1 as i32, b.0 as i32, b.1 as i32, ink, width);
            }
        }
    }

    /// 塗っただ円（`ImageDraw.ellipse([x0, y0, x1, y1], fill=ink)`。Pillow の ellipseNew）
    pub fn ellipse(&mut self, b: [f64; 4], ink: [u8; 4]) {
        if b[2] < b[0] || b[3] < b[1] {
            return;
        }
        let (x0, y0, x1, y1) = (b[0] as i32, b[1] as i32, b[2] as i32, b[3] as i32);
        let a = x1 - x0;
        let bb = y1 - y0;
        if a < 0 || bb < 0 {
            return;
        }
        let mut st = EllipseState::new(a, bb, a + bb);
        while let Some((lx, y, rx)) = st.next() {
            self.hline(x0 + (lx + a) / 2, y0 + (y + bb) / 2, x0 + (rx + a) / 2, ink);
        }
    }

    /// 別の絵をそのまま貼る（`Image.paste(im, (x, y))`）
    pub fn paste(&mut self, src: &Img, x: usize, y: usize) {
        for yy in 0..src.h {
            if y + yy >= self.h {
                break;
            }
            for xx in 0..src.w {
                if x + xx < self.w {
                    self.px[(y + yy) * self.w + x + xx] = src.px[yy * src.w + xx];
                }
            }
        }
    }

    /// LANCZOS で大きさを変える（RGBA は Pillow と同じく、色にアルファを掛けてから変えて戻す）
    pub fn resize_lanczos_rgba(&self, w: usize, h: usize) -> Img {
        let mut pre = self.clone();
        for p in pre.px.iter_mut() {
            let a = p[3] as u32;
            for c in 0..3 {
                let t = p[c] as u32 * a + 128;
                p[c] = (((t >> 8) + t) >> 8) as u8;
            }
        }
        let mut out = pre.resize_lanczos(w, h);
        for p in out.px.iter_mut() {
            let a = p[3] as u32;
            if a != 255 && a != 0 {
                for c in 0..3 {
                    p[c] = ((255 * p[c] as u32) / a).min(255) as u8;
                }
            }
        }
        out
    }

    /// LANCZOS で大きさを変える（4 バイトをそれぞれ。Pillow の ImagingResample）
    pub fn resize_lanczos(&self, w: usize, h: usize) -> Img {
        let (bh, kh, ksh) = coeffs(self.w, w);
        let (bv, kv, ksv) = coeffs(self.h, h);
        let need_h = w != self.w;
        let need_v = h != self.h;
        let ybox_first = bv[0].0;
        let ybox_last = bv[h - 1].0 + bv[h - 1].1;
        let mut cur = self.clone();
        let mut bv = bv;
        if need_h {
            for b in bv.iter_mut() {
                b.0 -= ybox_first;
            }
            let th = ybox_last - ybox_first;
            let mut tmp = Img::new(w, th, [0; 4]);
            for yy in 0..th {
                let row = (yy + ybox_first) * self.w;
                for xx in 0..w {
                    let (xmin, xmax) = bh[xx];
                    let k = &kh[xx * ksh..xx * ksh + ksh];
                    let mut ss = [1i32 << (PRECISION_BITS - 1); 4];
                    for x in 0..xmax {
                        let p = self.px[row + x + xmin];
                        for c in 0..4 {
                            ss[c] = ss[c].wrapping_add((p[c] as i32).wrapping_mul(k[x]));
                        }
                    }
                    tmp.px[yy * w + xx] = [clip8(ss[0]), clip8(ss[1]), clip8(ss[2]), clip8(ss[3])];
                }
            }
            cur = tmp;
        }
        if need_v {
            let mut out = Img::new(cur.w, h, [0; 4]);
            for yy in 0..h {
                let (ymin, ymax) = bv[yy];
                let k = &kv[yy * ksv..yy * ksv + ksv];
                for xx in 0..cur.w {
                    let mut ss = [1i32 << (PRECISION_BITS - 1); 4];
                    for y in 0..ymax {
                        let p = cur.px[(y + ymin) * cur.w + xx];
                        for c in 0..4 {
                            ss[c] = ss[c].wrapping_add((p[c] as i32).wrapping_mul(k[y]));
                        }
                    }
                    out.px[yy * cur.w + xx] = [clip8(ss[0]), clip8(ss[1]), clip8(ss[2]), clip8(ss[3])];
                }
            }
            cur = out;
        }
        cur
    }

    /// ぼかし（`ImageFilter.GaussianBlur(radius)`。Pillow の 3 回の箱ぼかし）
    pub fn gaussian_blur(&self, radius: f32) -> Img {
        let r = gaussian_blur_radius(radius, 3);
        if r == 0.0 {
            return self.clone();
        }
        let mut out = self.clone();
        for _ in 0..3 {
            out = box_blur_h(&out, r);
        }
        let mut t = out.transpose();
        for _ in 0..3 {
            t = box_blur_h(&t, r);
        }
        t.transpose()
    }

    fn transpose(&self) -> Img {
        let mut o = Img::new(self.h, self.w, [0; 4]);
        for y in 0..self.h {
            for x in 0..self.w {
                o.px[x * self.h + y] = self.px[y * self.w + x];
            }
        }
        o
    }

    /// PNG で書く（4 バイトの RGBA）
    pub fn save_png(&self, path: &std::path::Path) -> Result<(), String> {
        let mut buf = Vec::with_capacity(self.w * self.h * 4);
        for p in &self.px {
            buf.extend_from_slice(p);
        }
        use image::codecs::png::{CompressionType, FilterType, PngEncoder};
        use image::ImageEncoder;
        let f = std::fs::File::create(path).map_err(|e| format!("{} を作れません：{e}", path.display()))?;
        // いちばん小さくなる圧縮（素材はリポジトリに入れるので）
        PngEncoder::new_with_quality(std::io::BufWriter::new(f), CompressionType::Best, FilterType::Adaptive)
            .write_image(&buf, self.w as u32, self.h as u32, image::ExtendedColorType::Rgba8)
            .map_err(|e| format!("{} を書けません：{e}", path.display()))
    }
}

// ---------------------------------------------------------------------------
// LANCZOS
// ---------------------------------------------------------------------------
const PRECISION_BITS: i32 = 32 - 8 - 2;

fn clip8(v: i32) -> u8 {
    if v >= (1 << PRECISION_BITS << 8) {
        255
    } else if v <= 0 {
        0
    } else {
        (v >> PRECISION_BITS) as u8
    }
}

fn sinc(x: f64) -> f64 {
    if x == 0.0 {
        return 1.0;
    }
    let x = x * std::f64::consts::PI;
    x.sin() / x
}

fn lanczos(x: f64) -> f64 {
    if (-3.0..3.0).contains(&x) {
        sinc(x) * sinc(x / 3.0)
    } else {
        0.0
    }
}

/// 1 方向の重み（Pillow の precompute_coeffs と normalize_coeffs_8bpc）。(始まりと数, 重み, 1 つ分の重みの数)
fn coeffs(in_size: usize, out_size: usize) -> (Vec<(usize, usize)>, Vec<i32>, usize) {
    let support_base = 3.0;
    let scale = (in_size as f32 - 0.0f32) as f64 / out_size as f64;
    let filterscale = scale.max(1.0);
    let support = support_base * filterscale;
    let ksize = support.ceil() as usize * 2 + 1;
    let mut bounds = Vec::with_capacity(out_size);
    let mut kk = vec![0f64; out_size * ksize];
    for xx in 0..out_size {
        let center = 0.0 + (xx as f64 + 0.5) * scale;
        let ss = 1.0 / filterscale;
        let mut xmin = (center - support + 0.5) as i64;
        if xmin < 0 {
            xmin = 0;
        }
        let mut xmax = (center + support + 0.5) as i64;
        if xmax > in_size as i64 {
            xmax = in_size as i64;
        }
        xmax -= xmin;
        let k = &mut kk[xx * ksize..xx * ksize + ksize];
        let mut ww = 0.0;
        for x in 0..xmax as usize {
            let w = lanczos((x as f64 + xmin as f64 - center + 0.5) * ss);
            k[x] = w;
            ww += w;
        }
        for v in k.iter_mut().take(xmax as usize) {
            if ww != 0.0 {
                *v /= ww;
            }
        }
        bounds.push((xmin as usize, xmax as usize));
    }
    let ki = kk
        .iter()
        .map(|&v| {
            if v < 0.0 {
                (-0.5 + v * (1 << PRECISION_BITS) as f64) as i32
            } else {
                (0.5 + v * (1 << PRECISION_BITS) as f64) as i32
            }
        })
        .collect();
    (bounds, ki, ksize)
}

// ---------------------------------------------------------------------------
// ぼかし
// ---------------------------------------------------------------------------
/// Pillow の _gaussian_blur_radius（float で計算する）
fn gaussian_blur_radius(radius: f32, passes: i32) -> f32 {
    let sigma2: f32 = radius * radius / passes as f32;
    let l_big: f32 = (sigma2 as f64 * 12.0 + 1.0).sqrt() as f32;
    let l: f32 = ((l_big as f64 - 1.0) / 2.0).floor() as f32;
    let mut a: f32 = (2.0 * l + 1.0) * (l * (l + 1.0) - 3.0 * sigma2);
    a /= 6.0 * (sigma2 - (l + 1.0) * (l + 1.0));
    l + a
}

/// 横の箱ぼかし（Pillow の ImagingHorizontalBoxBlur）
fn box_blur_h(im: &Img, float_radius: f32) -> Img {
    let radius = float_radius as i32;
    let ww: u32 = ((1u32 << 24) as f32 / (float_radius * 2.0 + 1.0)) as u32;
    let fw: u32 = ((1u32 << 24).wrapping_sub((radius as u32 * 2 + 1).wrapping_mul(ww))) / 2;
    let xsize = im.w as i32;
    let lastx = xsize - 1;
    let edge_a = (radius + 1).min(xsize);
    let edge_b = (xsize - radius - 1).max(0);
    let mut out = Img::new(im.w, im.h, [0; 4]);
    for y in 0..im.h {
        let line = &im.px[y * im.w..(y + 1) * im.w];
        let o = &mut out.px[y * im.w..(y + 1) * im.w];
        let px = |i: i32| line[i as usize];
        let mut acc = [0u32; 4];
        for c in 0..4 {
            acc[c] = (px(0)[c] as u32).wrapping_mul((radius + 1) as u32);
        }
        for x in 0..edge_a - 1 {
            for c in 0..4 {
                acc[c] = acc[c].wrapping_add(px(x)[c] as u32);
            }
        }
        for c in 0..4 {
            acc[c] = acc[c].wrapping_add((px(lastx)[c] as u32).wrapping_mul((radius - edge_a + 1) as u32));
        }
        let mut step = |acc: &mut [u32; 4], x: i32, sub: i32, add: i32, left: i32, right: i32| {
            let (ps, pa, pl, pr) = (px(sub), px(add), px(left), px(right));
            let mut v = [0u8; 4];
            for c in 0..4 {
                acc[c] = acc[c].wrapping_add(pa[c] as u32).wrapping_sub(ps[c] as u32);
                let bulk = acc[c].wrapping_mul(ww).wrapping_add((pl[c] as u32 + pr[c] as u32).wrapping_mul(fw));
                v[c] = (bulk.wrapping_add(1 << 23) >> 24) as u8;
            }
            o[x as usize] = v;
        };
        if edge_a <= edge_b {
            for x in 0..edge_a {
                step(&mut acc, x, 0, x + radius, 0, x + radius + 1);
            }
            for x in edge_a..edge_b {
                step(&mut acc, x, x - radius - 1, x + radius, x - radius - 1, x + radius + 1);
            }
            for x in edge_b..=lastx {
                step(&mut acc, x, x - radius - 1, lastx, x - radius - 1, lastx);
            }
        } else {
            for x in 0..edge_b {
                step(&mut acc, x, 0, x + radius, 0, x + radius + 1);
            }
            for x in edge_b..edge_a {
                step(&mut acc, x, 0, lastx, 0, lastx);
            }
            for x in edge_a..=lastx {
                step(&mut acc, x, x - radius - 1, lastx, x - radius - 1, lastx);
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// だ円（Pillow の quarter_state・ellipse_state。2 刻みの格子で 4 分の 1 ずつ）
// ---------------------------------------------------------------------------
struct Quarter {
    cx: i32,
    cy: i32,
    ex: i32,
    ey: i32,
    a2: i64,
    b2: i64,
    a2b2: i64,
    finished: bool,
}

impl Quarter {
    fn new(a: i32, b: i32) -> Quarter {
        if a < 0 || b < 0 {
            return Quarter { cx: 0, cy: 0, ex: 0, ey: 0, a2: 0, b2: 0, a2b2: 0, finished: true };
        }
        let a2 = (a as i64) * (a as i64);
        let b2 = (b as i64) * (b as i64);
        Quarter { cx: a, cy: b % 2, ex: a % 2, ey: b, a2, b2, a2b2: a2 * b2, finished: false }
    }
    fn delta(&self, x: i64, y: i64) -> i64 {
        (self.a2 * y * y + self.b2 * x * x - self.a2b2).abs()
    }
    fn next(&mut self) -> Option<(i32, i32)> {
        if self.finished {
            return None;
        }
        let ret = (self.cx, self.cy);
        if self.cx == self.ex && self.cy == self.ey {
            self.finished = true;
        } else {
            let mut nx = self.cx;
            let mut ny = self.cy + 2;
            let mut nd = self.delta(nx as i64, ny as i64);
            if nx > 1 {
                let d = self.delta(self.cx as i64 - 2, self.cy as i64 + 2);
                if nd > d {
                    nx = self.cx - 2;
                    ny = self.cy + 2;
                    nd = d;
                }
                let d = self.delta(self.cx as i64 - 2, self.cy as i64);
                if nd > d {
                    nx = self.cx - 2;
                    ny = self.cy;
                }
            }
            self.cx = nx;
            self.cy = ny;
        }
        Some(ret)
    }
}

struct EllipseState {
    st_o: Quarter,
    st_i: Quarter,
    py: i32,
    pl: i32,
    pr: i32,
    buf: Vec<(i32, i32, i32)>,
    finished: bool,
    leftmost: i32,
}

impl EllipseState {
    fn new(a: i32, b: i32, w: i32) -> EllipseState {
        let leftmost = a % 2;
        let mut st_o = Quarter::new(a, b);
        let mut s = EllipseState {
            st_i: Quarter::new(-1, -1),
            st_o: Quarter::new(-1, -1),
            py: 0,
            pl: 0,
            pr: 0,
            buf: vec![],
            finished: true,
            leftmost,
        };
        if w >= 1 {
            if let Some((pr, py)) = st_o.next() {
                s.pr = pr;
                s.py = py;
                s.finished = false;
                s.st_i = Quarter::new(a - 2 * (w - 1), b - 2 * (w - 1));
                s.pl = leftmost;
            }
        }
        s.st_o = st_o;
        s
    }

    /// 次の横の区間（左, y, 右）。2 刻みの格子の値
    fn next(&mut self) -> Option<(i32, i32, i32)> {
        if self.buf.is_empty() {
            if self.finished {
                return None;
            }
            let y = self.py;
            let mut l = self.pl;
            let r = self.pr;
            let mut got = None;
            while let Some((cx, cy)) = self.st_o.next() {
                if cy > y {
                    got = Some((cx, cy));
                    break;
                }
            }
            match got {
                None => self.finished = true,
                Some((cx, cy)) => {
                    self.pr = cx;
                    self.py = cy;
                }
            }
            let mut got_i = None;
            while let Some((cx, cy)) = self.st_i.next() {
                if cy > y {
                    got_i = Some(cx);
                    break;
                }
                l = cx;
            }
            self.pl = got_i.unwrap_or(self.leftmost);
            // C の版は後ろから取り出すので、積む順も同じにする
            if (l > 0 || l < r) && y > 0 {
                self.buf.push((if l == 0 { 2 } else { l }, y, r));
            }
            if y > 0 {
                self.buf.push((-r, y, -l));
            }
            if l > 0 || l < r {
                self.buf.push((if l == 0 { 2 } else { l }, -y, r));
            }
            self.buf.push((-r, -y, -l));
        }
        self.buf.pop()
    }
}
