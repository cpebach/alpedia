//! テクスチャ（画像ファイル・画像ファイルの中身・RGBA の画素）と、文字（fontdue で文字の置き場に描き、四角を並べる）。

use std::collections::HashMap;

use super::gfx::{Font, Glyph, Tex, ATLAS, GPAD};
use super::window::View;
use super::ViewResult;

/// 上の行から並んだ RGBA を、下の行からに並べ替える（Panda3D と同じく v は下から上）
fn flip_rows(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
    let mut flipped = Vec::with_capacity(rgba.len());
    for y in (0..h as usize).rev() {
        flipped.extend_from_slice(&rgba[y * w as usize * 4..(y + 1) * w as usize * 4]);
    }
    flipped
}

impl View {
    // ---- テクスチャ ----
    /// 画像ファイル（PNG など）を読む。戻り値はテクスチャの番号（読めなければ None）。nearest：ドット絵のようにくっきり
    /// （もとの既定値は nearest=true）
    pub fn tex_load(&mut self, path: &str, nearest: bool) -> Option<usize> {
        let img = image::open(path).ok()?;
        // Panda3D と同じく v は下から上（画像の行を上下逆に）
        let rgba = image::imageops::flip_vertical(&img.to_rgba8());
        let (w, h) = rgba.dimensions();
        self.textures.push(Tex { w, h, rgba: rgba.into_raw(), gpu: None, nearest, dirty: false, enc: None, nomip: false });
        Some(self.textures.len() - 1)
    }

    /// 画像ファイルの中身（PNG・JPEG）からテクスチャ。読み解くのは初めて描くとき（使わない物は画素を持たない）。
    /// 読めなければ None（もとの既定値は nearest=false）
    pub fn tex_bytes(&mut self, data: Vec<u8>, nearest: bool) -> Option<usize> {
        let (w, h) = image::ImageReader::new(std::io::Cursor::new(&data)).with_guessed_format().ok()?.into_dimensions().ok()?;
        if w == 0 || h == 0 {
            return None;
        }
        self.textures.push(Tex { w, h, rgba: Vec::new(), gpu: None, nearest, dirty: false, enc: Some(data), nomip: false });
        Some(self.textures.len() - 1)
    }

    /// RGBA の画素（上の行から、w×h×4 バイト）からテクスチャを作る（もとの既定値は nearest=false）
    pub fn tex_rgba(&mut self, w: u32, h: u32, rgba: &[u8], nearest: bool) -> ViewResult<usize> {
        if w == 0 || h == 0 || rgba.len() != (w * h * 4) as usize {
            return Err("tex_rgba: 大きさが合いません".into());
        }
        self.textures.push(Tex { w, h, rgba: flip_rows(w, h, rgba), gpu: None, nearest, dirty: false, enc: None, nomip: false });
        Ok(self.textures.len() - 1)
    }

    /// テクスチャの画素を差し替える（動画の 1 コマなど。上の行から w×h×4 バイト）。大きさが変わってもよい
    pub fn tex_update(&mut self, id: usize, w: u32, h: u32, rgba: &[u8]) -> ViewResult<()> {
        if id >= self.textures.len() || w == 0 || h == 0 || rgba.len() != (w * h * 4) as usize {
            return Err("tex_update: 大きさが合いません".into());
        }
        let t = &mut self.textures[id];
        t.w = w;
        t.h = h;
        t.rgba = flip_rows(w, h, rgba);
        t.enc = None;
        t.nomip = true;
        t.dirty = true;
        Ok(())
    }

    /// テクスチャの大きさ（画素）
    pub fn tex_size(&self, id: usize) -> Option<(u32, u32)> {
        self.textures.get(id).map(|t| (t.w, t.h))
    }

    // ---- 文字 ----
    /// フォント（.ttf / .ttc。index は .ttc の中の番号）を読む（もとの既定値は index=0, px=40）
    pub fn font_load(&mut self, path: &str, index: u32, px: f32) -> ViewResult<()> {
        let data = std::fs::read(path).map_err(|e| format!("フォントを読めません: {e}"))?;
        self.font_bytes(data, index, px)
    }

    /// フォントをファイルの中身から読む
    pub fn font_bytes(&mut self, data: Vec<u8>, index: u32, px: f32) -> ViewResult<()> {
        let font = fontdue::Font::from_bytes(data, fontdue::FontSettings { collection_index: index, scale: px, ..Default::default() })
            .map_err(|e| format!("フォントを読めません: {e}"))?;
        let (ascent, line_h) = match font.horizontal_line_metrics(px) {
            Some(l) => (l.ascent, l.new_line_size),
            None => (px * 0.9, px * 1.25),
        };
        // 前のフォントの文字の置き場があれば使い回す（読み直すたびにテクスチャが増えないように）
        let tex = match &self.font {
            Some(f) => {
                let t = &mut self.textures[f.tex];
                t.rgba.iter_mut().for_each(|b| *b = 0);
                t.dirty = true;
                f.tex
            }
            None => {
                self.textures.push(Tex { w: ATLAS, h: ATLAS, rgba: vec![0; (ATLAS * ATLAS * 4) as usize], gpu: None, nearest: false, dirty: false,
                                         enc: None, nomip: false });
                self.textures.len() - 1
            }
        };
        self.font = Some(Font { font, px, tex, glyphs: HashMap::new(), cx: GPAD, cy: GPAD, row_h: 0, line_h, ascent });
        Ok(())
    }

    /// フォントがあるか
    pub fn has_font(&self) -> bool {
        self.font.is_some()
    }

    /// フォントの本来の行の送り（size を 1 行の高さとしたときの長さ）。フォントが無ければ None
    pub fn font_line_height(&self, size: f32) -> Option<f32> {
        self.font.as_ref().map(|f| f.line_h * size / f.px)
    }

    /// 1 行の文字の幅（size を 1 行の高さとしたとき。改行は数えない）。フォントが無ければ None
    pub fn text_width(&self, text: &str, size: f32) -> Option<f32> {
        let f = self.font.as_ref()?;
        let k = size / f.px;
        Some(text.chars().filter(|c| *c != '\n').map(|c| f.font.metrics(c, f.px).advance_width * k).sum())
    }

    /// 文字のメッシュを作る（メッシュ m の頂点・三角形・テクスチャを置きかえる）。座標は size が 1 行の高さになる単位で、
    /// 1 行目の上が y=0（下へ負）、x は右へ。align：0 左・1 中央・2 右。max_width > 0 なら折り返す。戻り値 (幅, 高さ)。
    /// もとの既定値は max_width=0, align=0, line_height=1.25
    pub fn text_mesh(&mut self, m: usize, text: &str, size: f32, color: [f32; 4], max_width: f32, align: i32, line_height: f32)
        -> ViewResult<(f32, f32)> {
        self.check_mesh(m)?;
        let View { font, textures, meshes, .. } = self;
        let f = font.as_mut().ok_or("フォントがありません（font_load）")?;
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
        let lh = size * line_height;
        let widths: Vec<f32> = lines.iter().map(|l| l.iter().map(|&c| f.font.metrics(c, f.px).advance_width * k).sum()).collect();
        let maxw = widths.iter().copied().fold(0.0f32, f32::max);
        let atlas = &mut textures[f.tex];
        let mut verts: Vec<f32> = Vec::new();
        let mut idx: Vec<u32> = Vec::new();
        // 置き場がいっぱいになって途中で消したら、それより前の文字の位置が無効になるので、最初から並べ直す（1 回だけ）
        'layout: for attempt in 0..2 {
            verts.clear();
            idx.clear();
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
                                if attempt == 0 && !verts.is_empty() {
                                    continue 'layout;
                                }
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
            break;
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
}
