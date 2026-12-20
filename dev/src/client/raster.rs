//! 小さな絵を RGBA の画素に描く道具（前の PIL の ImageDraw の代わり：多角形・四角・円・弧・扇形・線・角の丸い四角・文字）。
//! 描いた所は色をそのまま置く（PIL と同じく、下の色と混ぜない）。文字だけは形のふちを混ぜる。
//! 座標は画素（左上が 0、y は下へ）。四角・円の (x0, y0, x1, y1) は PIL と同じく両端を含む。

/// 色（0〜255 の RGBA）
pub type C4 = [u8; 4];

/// RGBA の画（上の行から）
#[derive(Clone)]
pub struct Canvas {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
}

fn in_arc(a: f64, start: f64, end: f64) -> bool {
    let span = end - start;
    if span >= 360.0 {
        return true;
    }
    (a - start).rem_euclid(360.0) <= span
}

impl Canvas {
    pub fn new(w: usize, h: usize, fill: C4) -> Canvas {
        let mut px = vec![0u8; w * h * 4];
        for p in px.chunks_exact_mut(4) {
            p.copy_from_slice(&fill);
        }
        Canvas { w, h, px }
    }

    /// RGBA の画素から
    pub fn from_rgba(w: usize, h: usize, px: Vec<u8>) -> Canvas {
        Canvas { w, h, px }
    }

    #[inline]
    pub fn set(&mut self, x: i64, y: i64, c: C4) {
        if x >= 0 && y >= 0 && (x as usize) < self.w && (y as usize) < self.h {
            let o = (y as usize * self.w + x as usize) * 4;
            self.px[o..o + 4].copy_from_slice(&c);
        }
    }

    #[inline]
    pub fn get(&self, x: usize, y: usize) -> C4 {
        let o = (y * self.w + x) * 4;
        [self.px[o], self.px[o + 1], self.px[o + 2], self.px[o + 3]]
    }

    /// 画素の真ん中が条件を満たす所を塗る（範囲 x0..=x1, y0..=y1 の中だけ調べる）
    fn fill_where(&mut self, x0: f64, y0: f64, x1: f64, y1: f64, c: C4, f: impl Fn(f64, f64) -> bool) {
        let xa = (x0.floor() as i64 - 1).max(0);
        let ya = (y0.floor() as i64 - 1).max(0);
        let xb = (x1.ceil() as i64 + 1).min(self.w as i64 - 1);
        let yb = (y1.ceil() as i64 + 1).min(self.h as i64 - 1);
        for y in ya..=yb {
            for x in xa..=xb {
                if f(x as f64 + 0.5, y as f64 + 0.5) {
                    self.set(x, y, c);
                }
            }
        }
    }

    /// 塗った多角形
    pub fn polygon(&mut self, pts: &[(f64, f64)], c: C4) {
        if pts.len() < 3 {
            return;
        }
        let (mut y0, mut y1) = (f64::MAX, f64::MIN);
        for p in pts {
            y0 = y0.min(p.1);
            y1 = y1.max(p.1);
        }
        let ya = (y0.floor() as i64).max(0);
        let yb = (y1.ceil() as i64).min(self.h as i64 - 1);
        for y in ya..=yb {
            let sy = y as f64 + 0.5;
            let mut xs: Vec<f64> = vec![];
            for k in 0..pts.len() {
                let (a, b) = (pts[k], pts[(k + 1) % pts.len()]);
                if (a.1 <= sy && b.1 > sy) || (b.1 <= sy && a.1 > sy) {
                    xs.push(a.0 + (sy - a.1) / (b.1 - a.1) * (b.0 - a.0));
                }
            }
            xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            for s in xs.chunks_exact(2) {
                // PIL と同じく、ふちの画素も入れる
                let xa = (s[0] - 0.5).round() as i64;
                let xb = (s[1] - 0.5).round() as i64;
                for x in xa..=xb {
                    self.set(x, y, c);
                }
            }
        }
        // 細い所が消えないように、ふちも描く
        for k in 0..pts.len() {
            self.thin_line(pts[k], pts[(k + 1) % pts.len()], c);
        }
    }

    fn thin_line(&mut self, a: (f64, f64), b: (f64, f64), c: C4) {
        let n = ((b.0 - a.0).abs().max((b.1 - a.1).abs()).ceil() as i64).max(1);
        for k in 0..=n {
            let t = k as f64 / n as f64;
            self.set((a.0 + (b.0 - a.0) * t).floor() as i64, (a.1 + (b.1 - a.1) * t).floor() as i64, c);
        }
    }

    /// 四角（fill・outline（内側へ width））
    pub fn rect(&mut self, x0: f64, y0: f64, x1: f64, y1: f64, fill: Option<C4>, outline: Option<C4>, width: i64) {
        let (xa, xb) = (x0.min(x1).round() as i64, x0.max(x1).round() as i64);
        let (ya, yb) = (y0.min(y1).round() as i64, y0.max(y1).round() as i64);
        if let Some(c) = fill {
            for y in ya..=yb {
                for x in xa..=xb {
                    self.set(x, y, c);
                }
            }
        }
        if let Some(c) = outline {
            let w = width.max(1);
            for y in ya..=yb {
                for x in xa..=xb {
                    if x < xa + w || x > xb - w || y < ya + w || y > yb - w {
                        self.set(x, y, c);
                    }
                }
            }
        }
    }

    fn ell(x0: f64, y0: f64, x1: f64, y1: f64) -> (f64, f64, f64, f64) {
        let (xa, xb) = (x0.min(x1), x0.max(x1));
        let (ya, yb) = (y0.min(y1), y0.max(y1));
        ((xa + xb + 1.0) / 2.0, (ya + yb + 1.0) / 2.0, ((xb - xa + 1.0) / 2.0).max(0.5), ((yb - ya + 1.0) / 2.0).max(0.5))
    }

    /// 円（楕円）。fill・outline（内側へ width）
    pub fn ellipse(&mut self, x0: f64, y0: f64, x1: f64, y1: f64, fill: Option<C4>, outline: Option<C4>, width: i64) {
        let (cx, cy, rx, ry) = Self::ell(x0, y0, x1, y1);
        let inside = |x: f64, y: f64, rx: f64, ry: f64| {
            let (dx, dy) = ((x - cx) / rx, (y - cy) / ry);
            dx * dx + dy * dy <= 1.0
        };
        if let Some(c) = fill {
            self.fill_where(cx - rx, cy - ry, cx + rx, cy + ry, c, |x, y| inside(x, y, rx, ry));
        }
        if let Some(c) = outline {
            let w = width.max(1) as f64;
            self.fill_where(cx - rx, cy - ry, cx + rx, cy + ry, c, |x, y| {
                inside(x, y, rx, ry) && !(rx > w && ry > w && inside(x, y, rx - w, ry - w))
            });
        }
    }

    fn angle(cx: f64, cy: f64, rx: f64, ry: f64, x: f64, y: f64) -> f64 {
        ((y - cy) / ry).atan2((x - cx) / rx).to_degrees().rem_euclid(360.0)
    }

    /// 弧（角度は 3 時から時計回り、度）
    #[allow(clippy::too_many_arguments)]
    pub fn arc(&mut self, x0: f64, y0: f64, x1: f64, y1: f64, start: f64, end: f64, c: C4, width: i64) {
        let (cx, cy, rx, ry) = Self::ell(x0, y0, x1, y1);
        let w = width.max(1) as f64;
        self.fill_where(cx - rx, cy - ry, cx + rx, cy + ry, c, |x, y| {
            let (dx, dy) = ((x - cx) / rx, (y - cy) / ry);
            let r = dx * dx + dy * dy;
            let (ix, iy) = ((x - cx) / (rx - w).max(0.01), (y - cy) / (ry - w).max(0.01));
            r <= 1.0 && ix * ix + iy * iy > 1.0 && in_arc(Self::angle(cx, cy, rx, ry, x, y), start, end)
        });
    }

    /// 扇形
    #[allow(clippy::too_many_arguments)]
    pub fn pieslice(&mut self, x0: f64, y0: f64, x1: f64, y1: f64, start: f64, end: f64, c: C4) {
        let (cx, cy, rx, ry) = Self::ell(x0, y0, x1, y1);
        self.fill_where(cx - rx, cy - ry, cx + rx, cy + ry, c, |x, y| {
            let (dx, dy) = ((x - cx) / rx, (y - cy) / ry);
            dx * dx + dy * dy <= 1.0 && in_arc(Self::angle(cx, cy, rx, ry, x, y), start, end)
        });
    }

    /// 線（太さ width）。round：つなぎ目を丸く（PIL の joint="curve"）
    pub fn line(&mut self, pts: &[(f64, f64)], c: C4, width: i64, round: bool) {
        let w = width.max(1) as f64;
        for s in pts.windows(2) {
            let (a, b) = (s[0], s[1]);
            if w <= 1.0 {
                self.thin_line(a, b, c);
                continue;
            }
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let n = (dx * dx + dy * dy).sqrt();
            if n < 1e-9 {
                continue;
            }
            let (nx, ny) = (-dy / n * w / 2.0, dx / n * w / 2.0);
            self.polygon(&[(a.0 + nx, a.1 + ny), (b.0 + nx, b.1 + ny), (b.0 - nx, b.1 - ny), (a.0 - nx, a.1 - ny)], c);
        }
        if round && w > 2.0 && pts.len() > 2 {
            for p in &pts[1..pts.len() - 1] {
                let r = w / 2.0;
                self.fill_where(p.0 - r, p.1 - r, p.0 + r, p.1 + r, c, |x, y| (x - p.0).powi(2) + (y - p.1).powi(2) <= r * r);
            }
        }
    }

    /// 角の丸い四角
    #[allow(clippy::too_many_arguments)]
    pub fn rounded_rect(&mut self, x0: f64, y0: f64, x1: f64, y1: f64, radius: f64, fill: Option<C4>, outline: Option<C4>, width: i64) {
        let (xa, xb) = (x0.min(x1), x0.max(x1) + 1.0);
        let (ya, yb) = (y0.min(y1), y0.max(y1) + 1.0);
        let r = radius.min((xb - xa) / 2.0).min((yb - ya) / 2.0).max(0.0);
        let inside = move |x: f64, y: f64, k: f64| {
            let (xa, xb, ya, yb, r) = (xa + k, xb - k, ya + k, yb - k, (r - k).max(0.0));
            if x < xa || x > xb || y < ya || y > yb {
                return false;
            }
            let qx = if x < xa + r { xa + r } else if x > xb - r { xb - r } else { x };
            let qy = if y < ya + r { ya + r } else if y > yb - r { yb - r } else { y };
            (x - qx).powi(2) + (y - qy).powi(2) <= r * r + 1e-9
        };
        if let Some(c) = fill {
            self.fill_where(xa, ya, xb, yb, c, |x, y| inside(x, y, 0.0));
        }
        if let Some(c) = outline {
            let w = width.max(1) as f64;
            self.fill_where(xa, ya, xb, yb, c, |x, y| inside(x, y, 0.0) && !inside(x, y, w));
        }
    }

    /// 文字を (cx, cy) の真ん中に（PIL の anchor="mm"）。px：文字の大きさ（画素）
    pub fn text_mm(&mut self, font: &fontdue::Font, cx: f64, cy: f64, s: &str, px: f32, c: C4) {
        let glyphs: Vec<(fontdue::Metrics, Vec<u8>)> = s.chars().map(|ch| font.rasterize(ch, px)).collect();
        let total: f32 = glyphs.iter().map(|(m, _)| m.advance_width).sum();
        let (asc, desc) = font.horizontal_line_metrics(px).map(|l| (l.ascent, l.descent)).unwrap_or((px * 0.8, -px * 0.2));
        let base = cy as f32 + (asc + desc) / 2.0;
        let mut x = cx as f32 - total / 2.0;
        for (m, bmp) in glyphs {
            let gx = (x + m.xmin as f32).round() as i64;
            let gy = (base - m.ymin as f32 - m.height as f32).round() as i64;
            for yy in 0..m.height {
                for xx in 0..m.width {
                    let a = bmp[yy * m.width + xx] as f32 / 255.0 * c[3] as f32 / 255.0;
                    if a <= 0.0 {
                        continue;
                    }
                    let (px_, py_) = (gx + xx as i64, gy + yy as i64);
                    if px_ < 0 || py_ < 0 || px_ as usize >= self.w || py_ as usize >= self.h {
                        continue;
                    }
                    let old = self.get(px_ as usize, py_ as usize);
                    let mix = |o: u8, n: u8| (o as f32 * (1.0 - a) + n as f32 * a).round() as u8;
                    let na = (old[3] as f32 + (255.0 - old[3] as f32) * a).round() as u8;
                    self.set(px_, py_, [mix(old[0], c[0]), mix(old[1], c[1]), mix(old[2], c[2]), na]);
                }
            }
            x += m.advance_width;
        }
    }

    /// 別の画を (x, y) に置く（そのまま上書き）
    pub fn paste(&mut self, o: &Canvas, x: usize, y: usize) {
        for yy in 0..o.h {
            if y + yy >= self.h {
                break;
            }
            let n = o.w.min(self.w.saturating_sub(x));
            let src = &o.px[yy * o.w * 4..yy * o.w * 4 + n * 4];
            let d = ((y + yy) * self.w + x) * 4;
            self.px[d..d + n * 4].copy_from_slice(src);
        }
    }

    /// 半分の大きさにする（2×2 の平均。ふちをなめらかに）
    pub fn half(&self) -> Canvas {
        let (w, h) = (self.w / 2, self.h / 2);
        let mut out = Canvas::new(w, h, [0, 0, 0, 0]);
        for y in 0..h {
            for x in 0..w {
                let mut acc = [0f32; 4];
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let p = self.get(2 * x + dx, 2 * y + dy);
                    let a = p[3] as f32;
                    for k in 0..3 {
                        acc[k] += p[k] as f32 * a;
                    }
                    acc[3] += a;
                }
                let o = if acc[3] > 0.0 {
                    [(acc[0] / acc[3]) as u8, (acc[1] / acc[3]) as u8, (acc[2] / acc[3]) as u8, (acc[3] / 4.0).round() as u8]
                } else {
                    [0, 0, 0, 0]
                };
                out.set(x as i64, y as i64, o);
            }
        }
        out
    }

    /// 大きさを変える（near：近い画素を使う。縮めるときは区画の平均）
    pub fn resize(&self, w: usize, h: usize) -> Canvas {
        let mut out = Canvas::new(w, h, [0, 0, 0, 0]);
        let (sx, sy) = (self.w as f64 / w as f64, self.h as f64 / h as f64);
        for y in 0..h {
            for x in 0..w {
                let (x0, x1) = ((x as f64 * sx) as usize, (((x + 1) as f64 * sx).ceil() as usize).min(self.w).max(1));
                let (y0, y1) = ((y as f64 * sy) as usize, (((y + 1) as f64 * sy).ceil() as usize).min(self.h).max(1));
                let mut acc = [0f32; 4];
                let mut n = 0.0;
                for yy in y0..y1.max(y0 + 1) {
                    for xx in x0..x1.max(x0 + 1) {
                        let p = self.get(xx.min(self.w - 1), yy.min(self.h - 1));
                        let a = p[3] as f32;
                        for k in 0..3 {
                            acc[k] += p[k] as f32 * a;
                        }
                        acc[3] += a;
                        n += 1.0;
                    }
                }
                let o = if acc[3] > 0.0 {
                    [(acc[0] / acc[3]) as u8, (acc[1] / acc[3]) as u8, (acc[2] / acc[3]) as u8, (acc[3] / n).round() as u8]
                } else {
                    [0, 0, 0, 0]
                };
                out.set(x as i64, y as i64, o);
            }
        }
        out
    }

    /// PNG に保存する（調べる用）
    pub fn save_png(&self, path: &str) -> Result<(), String> {
        image::save_buffer(path, &self.px, self.w as u32, self.h as u32, image::ColorType::Rgba8).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shapes() {
        let mut c = Canvas::new(32, 32, [0, 0, 0, 0]);
        c.ellipse(4.0, 4.0, 27.0, 27.0, Some([255, 0, 0, 255]), None, 1);
        assert_eq!(c.get(16, 16), [255, 0, 0, 255]);
        assert_eq!(c.get(1, 1)[3], 0);
        c.rect(0.0, 0.0, 3.0, 3.0, None, Some([0, 255, 0, 255]), 1);
        assert_eq!(c.get(0, 2), [0, 255, 0, 255]);
        assert_eq!(c.get(1, 1)[3], 0);
        c.polygon(&[(10.0, 10.0), (20.0, 10.0), (15.0, 20.0)], [0, 0, 255, 255]);
        assert_eq!(c.get(15, 13), [0, 0, 255, 255]);
        let h = c.half();
        assert_eq!((h.w, h.h), (16, 16));
        assert!(in_arc(10.0, 200.0, 500.0));
        assert!(!in_arc(150.0, 200.0, 500.0));
    }
}
