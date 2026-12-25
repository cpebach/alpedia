"""画の仕上げ：文字カット・大きな文字・字幕・色（単色・2 色刷り・版画）・絵画風・網点・画面の形（黒帯）。"""
import functools
import math
from pathlib import Path

import cv2
import numpy as np
from PIL import Image, ImageDraw, ImageFont

W, H = 1280, 720
FONTS = Path("C:/Windows/Fonts")
FACE = {"mincho": ["HGRME.TTC", "yumindb.ttf", "BIZ-UDMinchoM.ttc"], "gothic": ["HGRSGU.TTC", "BIZ-UDGothicB.ttc", "YuGothB.ttc"],
        "sub": ["BIZ-UDGothicB.ttc", "YuGothB.ttc", "meiryob.ttc"], "round": ["HGRPP1.TTC", "BIZ-UDGothicB.ttc"]}
RED, BLACK, WHITE = (190, 12, 20), (4, 4, 6), (240, 238, 232)
PHOTOS = Path(__file__).resolve().parents[1] / "photos"


@functools.lru_cache(None)
def font(face, size):
    for f in FACE[face]:
        if (FONTS / f).exists():
            return ImageFont.truetype(str(FONTS / f), int(size))
    raise SystemExit("日本語のフォントが見つかりません（cinema/look.py の FACE）")


# 縦書きで向きや場所の変わる文字
_ROT = "ー―〜～…（）「」『』-—＝=:：→"
_CORNER = "、。，．"
_SMALL = "ぁぃぅぇぉっゃゅょァィゥェォッャュョ"


def vtext(d, img, x, y, s, f, fill):
    """縦書き 1 列。(x, y) は列の真ん中の上。戻り値：下の端。"""
    sz = f.size
    for ch in s:
        if ch == " " or ch == "　":
            y += sz * 0.5
        elif ch in _ROT:
            g = Image.new("L", (sz * 2, sz * 2), 0)
            ImageDraw.Draw(g).text((sz, sz), ch, font=f, fill=255, anchor="mm")
            g = g.rotate(-90)
            img.paste(Image.new("RGB", g.size, fill), (int(x - sz), int(y - sz / 2)), g)
            y += sz
        else:
            dx, dy = (0.6, -0.55) if ch in _CORNER else (0.1, -0.08) if ch in _SMALL else (0, 0)
            d.text((x + dx * sz, y + sz / 2 + dy * sz), ch, font=f, fill=fill, anchor="mm")
            y += sz * 1.02
    return y


def card(text, bg=BLACK, fg=WHITE, size=None, vertical=False, face="mincho", pos=None, layout="center", small=None):
    """文字カット：背景色だけに大きな文字。layout：center／tile（同じ言葉で埋める）／corner（隅に小さく）／full（1 文字で画面いっぱい）"""
    img = Image.new("RGB", (W, H), tuple(bg))
    d = ImageDraw.Draw(img)
    lines = text.split("\n")
    n = max(1, *(len(s) for s in lines))
    if layout == "tile":
        f = font(face, size or 64)
        step = int(f.size * 1.15)
        s = text.replace("\n", "　") + "　"
        for k, y in enumerate(range(0, H + step, step)):
            d.text((-(k * 97) % (len(s) * f.size) - len(s) * f.size, y), s * (3 + 2 * W // (len(s) * f.size)), font=f, fill=tuple(fg), anchor="lm")
    elif layout == "full":
        f = font(face, size or int(min(W * 0.98 / n, H * 1.05)))
        d.text((W / 2, H / 2), text, font=f, fill=tuple(fg), anchor="mm")
    elif layout == "corner":
        f = font(face, size or 44)
        for k, s in enumerate(lines):
            d.text((W - 90, H - 80 - (len(lines) - 1 - k) * f.size * 1.4), s, font=f, fill=tuple(fg), anchor="rs")
    elif vertical:
        f = font(face, size or int(min(H * 0.84 / (n * 1.02), W * 0.8 / (len(lines) * 1.35))))
        gap = f.size * 1.35
        x0 = (pos[0] * W if pos else W / 2) + gap * (len(lines) - 1) / 2
        for k, s in enumerate(lines):
            y0 = pos[1] * H if pos else (H - n * f.size * 1.02) / 2
            vtext(d, img, x0 - k * gap, y0, s, f, tuple(fg))
    else:
        f = font(face, size or int(min(W * 0.86 / n, H * 0.78 / (len(lines) * 1.25), 330)))
        for k, s in enumerate(lines):
            y = H / 2 + (k - (len(lines) - 1) / 2) * f.size * 1.25
            d.text((W / 2, y), s, font=f, fill=tuple(fg), anchor="mm")
    if small:
        d.text((W / 2, H * 0.9), small, font=font("sub", 24), fill=tuple(fg), anchor="mm")
    return np.asarray(img)


class T:
    """画の上に重ねる大きな文字。x, y は 0〜1（文字のまとまりの真ん中。縦書きは列の真ん中の上）。"""

    def __init__(self, s, x=0.5, y=0.5, size=120, col=WHITE, vertical=False, face="mincho", t0=0.0, t1=99.0, alpha=1.0, typed=0.0):
        self.__dict__.update({k: v for k, v in locals().items() if k != "self"})

    def draw(self, img, t):
        if not self.t0 <= t < self.t1:
            return img
        s = self.s
        if self.typed:                            # 1 文字ずつ出る（1 秒に typed 文字）
            s = s[:max(1, int((t - self.t0) * self.typed))]
        im = Image.fromarray(img)
        d = ImageDraw.Draw(im)
        f = font(self.face, self.size)
        x, y = self.x * W, self.y * H
        lines = s.split("\n")
        for k, ln in enumerate(lines):
            if self.vertical:
                vtext(d, im, x - k * f.size * 1.35, y, ln, f, tuple(self.col))
            else:
                d.text((x, y + (k - (self.s.count(chr(10))) / 2) * f.size * 1.25), ln, font=f, fill=tuple(self.col), anchor="mm")
        out = np.asarray(im)
        return out if self.alpha >= 1 else cv2.addWeighted(out, self.alpha, img, 1 - self.alpha, 0)


def split_sub(s, n=30):
    """字幕を 2 行までに分ける（切れ目のよい所で）。"""
    if len(s) <= n:
        return [s]
    m = len(s) / 2
    good = [i for i in range(4, len(s) - 3) if s[i] not in "、。！？ー〜っゃゅょッャュョ」』）んンぁぃぅぇぉァィゥェォ…々" and s[i - 1] not in "「『（"]
    def cost(i):
        a, b = s[i - 1], s[i]
        bonus = 9 if a in "！？。　」』" else 5 if a in "はがをにでともへてばかしのだなよねや" and not ("ぁ" <= b <= "ん") else 0
        if a.isascii() and b.isascii():
            bonus -= 30
        if ("ァ" <= a <= "ヶ" or a == "ー") and ("ァ" <= b <= "ヶ") or ("一" <= a <= "鿿" and "一" <= b <= "鿿"):
            bonus -= 8
        return abs(i - m) - bonus
    i = min(good, key=cost)
    return [s[:i].strip("　"), s[i:].strip("　")]


@functools.lru_cache(8)
def _sub(who, col, text):
    im = Image.new("RGBA", (W, 170), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    lines = split_sub(text)
    f = font("sub", 34)
    y = 150 - 44 * (len(lines) - 1)
    k = dict(stroke_width=4, stroke_fill=(0, 0, 0, 235))
    if who:
        d.text((W / 2, y - 45), who, font=font("sub", 20), fill=(*col, 255), anchor="mm", stroke_width=3, stroke_fill=(0, 0, 0, 235))
    for i, s in enumerate(lines):
        d.text((W / 2, y + 44 * i - 8), s, font=f, fill=(255, 255, 255, 255), anchor="mm", **k)
    return np.asarray(im).astype(np.float32)


def subtitle(img, who, col, text):
    s = _sub(who, tuple(col), text)
    y = H - 170 - 6
    a = s[..., 3:] / 255
    img = img.copy()
    img[y:y + 170] = (img[y:y + 170] * (1 - a) + s[..., :3] * a).astype(np.uint8)
    return img


# ---------------------------------------------------------------------------
_vig = None


def _noise(seed, sigma):
    r = np.random.default_rng(seed).standard_normal((H, W)).astype(np.float32)
    r = cv2.GaussianBlur(r, (0, 0), sigma) if sigma else r
    return r / (r.std() + 1e-9)


@functools.lru_cache(None)
def noise(seed, sigma=0):
    return _noise(seed, sigma)


def grade(img, frame=0, mono=False, duo=None, sat=1.0, contrast=1.04, tint=None, bloom=0.24, thr=0.86, vig=0.18, grain=0.012, exposure=1.0,
          poster=0, invert=False, halftone=0, scan=0.0, ca=0, bleach=0.0):
    """img：uint8。mono：白黒、duo：(暗い色, 明るい色) の 2 色刷り、poster：段の数、halftone：網点の大きさ、scan：走査線、ca：色ずれ px"""
    global _vig
    x = img.astype(np.float32) * (exposure / 255)
    if ca:
        x[..., 0], x[..., 2] = np.roll(x[..., 0], ca, 1), np.roll(x[..., 2], -ca, 1)
    if bloom:
        sm = cv2.resize(x, (W // 4, H // 4), interpolation=cv2.INTER_AREA)
        hi = np.clip((sm - thr) / (1 - thr), 0, 2)
        x += cv2.resize(cv2.GaussianBlur(hi, (0, 0), 4) * 0.5 + cv2.GaussianBlur(hi, (0, 0), 14) * 0.6, (W, H)) * bloom
    if tint is not None:
        x = x * np.asarray(tint, np.float32)
    lum = x @ np.array([0.3, 0.59, 0.11], np.float32)
    if poster:
        q = np.clip(lum, 0, 0.999)
        k = (np.floor(q * poster) + 0.5) / poster
        x = x * (k / np.maximum(lum, 0.02))[..., None] if not (mono or duo) else x
        lum = k
    if halftone:
        c, s = math.cos(0.5), math.sin(0.5)
        yy, xx = np.mgrid[0:H, 0:W].astype(np.float32)
        u, v = (xx * c + yy * s) * math.pi / halftone, (-xx * s + yy * c) * math.pi / halftone
        lum = np.clip((lum - 0.5 + 0.5 * np.cos(u) * np.cos(v)) * 6 + 0.5, 0, 1)
    if duo:
        a, b = (np.asarray(c, np.float32) / 255 for c in duo)
        l = np.clip((lum - 0.5) * contrast + 0.5, 0, 1)[..., None]
        x = a * (1 - l) + b * l
    elif mono or halftone:
        x = np.repeat(((lum - 0.5) * contrast + 0.5)[..., None], 3, 2)
    else:
        x = lum[..., None] + (x - lum[..., None]) * sat
        x = (x - 0.5) * contrast + 0.5
    if invert:
        x = 1 - np.clip(x, 0, 1)
    if bleach:
        x = x * (1 - bleach) + bleach
    if scan:
        x *= 1 - scan * (0.5 + 0.5 * np.sin(np.arange(H, dtype=np.float32) * math.pi / 2 + frame))[:, None, None]
    if _vig is None:
        yy, xx = np.mgrid[-1:1:H * 1j, -1:1:W * 1j].astype(np.float32)
        _vig = np.clip(np.hypot(xx, yy * 0.8) - 0.55, 0, 1)[..., None]
    if vig:
        x *= 1 - _vig * vig * 1.6
    if grain:
        x += np.roll(noise(1), (frame * 131, frame * 277), (0, 1))[..., None] * grain
    return (np.clip(x, 0, 1) * 255).astype(np.uint8)


def paint(img, kind="oil"):
    """描いた画を、絵画のような静止画にする。oil：油絵、ink：木版・線画、wash：にじんだ水彩"""
    if kind == "ink":
        g = cv2.cvtColor(cv2.bilateralFilter(img, 9, 60, 9), cv2.COLOR_RGB2GRAY).astype(np.float32)
        e = cv2.GaussianBlur(g, (0, 0), 1.0) - 0.96 * cv2.GaussianBlur(g, (0, 0), 2.4)
        line = np.clip((e - 1.0) / 6 + 0.5, 0, 1)
        l = g / 255
        yy, xx = np.mgrid[0:H, 0:W].astype(np.float32)
        h1 = (np.sin((xx + yy) * 0.9 + noise(3, 9) * 0.8) * 0.5 + 0.5)
        h2 = (np.sin((xx - yy) * 0.9 + noise(4, 9) * 0.8) * 0.5 + 0.5)
        tone = np.where(l < 0.18, 0.0, np.where(l < 0.36, np.minimum(h1, h2) > 0.45, np.where(l < 0.6, h1 > 0.35, 1.0)))
        ink = np.minimum(line, cv2.GaussianBlur(tone.astype(np.float32), (0, 0), 0.7))
        paper = np.array([236, 226, 204], np.float32) * (1 + 0.02 * noise(5, 1.2))[..., None]
        col = cv2.GaussianBlur(img, (0, 0), 6).astype(np.float32)
        paper = paper * (0.72 + 0.28 * col / 255)
        return np.clip(paper * (0.1 + 0.9 * ink[..., None]), 0, 255).astype(np.uint8)
    # 筆あと：明るさの向きに沿って雑音を流す（線積分）＋ 色を面にまとめる
    r = 7 if kind == "oil" else 11
    base = cv2.pyrMeanShiftFiltering(cv2.cvtColor(img, cv2.COLOR_RGB2BGR), r, 26 if kind == "oil" else 34)[..., ::-1].astype(np.float32)
    g = cv2.GaussianBlur(cv2.cvtColor(img, cv2.COLOR_RGB2GRAY).astype(np.float32), (0, 0), 5)
    gx, gy = cv2.Sobel(g, cv2.CV_32F, 1, 0), cv2.Sobel(g, cv2.CV_32F, 0, 1)
    tx, ty = -gy + noise(8, 40) * 3, gx + noise(9, 40) * 3
    m = np.hypot(tx, ty) + 1e-6
    tx, ty = tx / m, ty / m
    yy, xx = np.mgrid[0:H, 0:W].astype(np.float32)
    st, src = np.zeros((H, W), np.float32), noise(10, 1.3)
    acc = np.zeros_like(base)
    for k in range(-7, 8):
        mx, my = xx + tx * k * 1.6, yy + ty * k * 1.6
        st += cv2.remap(src, mx, my, cv2.INTER_LINEAR, borderMode=cv2.BORDER_REFLECT)
        acc += cv2.remap(base, mx, my, cv2.INTER_LINEAR, borderMode=cv2.BORDER_REFLECT)
    st /= st.std() + 1e-6
    acc /= 15
    if kind == "oil":
        relief = np.clip(cv2.Sobel(st, cv2.CV_32F, 1, 1), -4, 4)
        out = acc * (1 + 0.075 * st + 0.03 * relief)[..., None] * 1.05
        l = out.mean(2, keepdims=True)
        out = l + (out - l) * 1.35
    else:
        edge = np.clip(cv2.GaussianBlur(np.hypot(gx, gy), (0, 0), 2) / 60, 0, 1)
        paper = 244 + 5 * noise(6, 1.0)
        out = (acc * 0.72 + 0.28 * 255) * (1 - 0.35 * edge[..., None]) * (1 + 0.05 * noise(7, 22))[..., None]
        out = out * (paper / 255)[..., None]
    return np.clip(out, 0, 255).astype(np.uint8)


# ---------------------------------------------------------------------------
# 写真のカット：movies/photos/<名前>.jpg（png）があれば、それを使う。無ければ、写真に似せた画を計算で作る
# ---------------------------------------------------------------------------
def _fractal(seed, oct_=7, base=180, asp=1.0):
    out = np.zeros((H, W), np.float32)
    for k in range(oct_):
        s = max(base / 2 ** k, 0.6)
        n = np.random.default_rng(seed * 31 + k).standard_normal((int(H / s * asp) + 4, int(W / s) + 4)).astype(np.float32)
        out += cv2.resize(n, (W, H), interpolation=cv2.INTER_CUBIC) * 0.56 ** k
    return out / out.std()


@functools.lru_cache(16)
def photo(name):
    for ext in (".jpg", ".jpeg", ".png"):
        p = PHOTOS / (name + ext)
        if p.exists():
            im = Image.open(p).convert("RGB")
            k = max(W / im.width, H / im.height)
            im = im.resize((math.ceil(im.width * k), math.ceil(im.height * k)), Image.LANCZOS)
            x, y = (im.width - W) // 2, (im.height - H) // 2
            return np.asarray(im)[y:y + H, x:x + W]
    yy, xx = np.mgrid[0:H, 0:W].astype(np.float32)
    seed = sum(map(ord, name))
    if name.startswith("cloud"):                 # 曇り空
        n = _fractal(seed, 8, 330, 1.5)
        lit = n - cv2.warpAffine(cv2.GaussianBlur(n, (0, 0), 9), np.float32([[1, 0, 10], [0, 1, 16]]), (W, H), borderMode=cv2.BORDER_REPLICATE)
        g = 0.5 + 0.17 * n + 0.2 * lit - 0.15 * (yy / H - 0.5)
    elif name.startswith("sea"):                 # 海面
        p = 1 / (yy / H + 0.12)
        g = np.zeros((H, W), np.float32)
        r = np.random.default_rng(seed)
        for k in range(46):
            f = 1.32 ** (k % 12) * 5
            a = r.normal(0, 0.5)
            g += np.sin(((xx / W - 0.5) * p * math.sin(a) + p * math.cos(a) * 1.5) * f + r.uniform(0, 7)) / (1.15 ** (k % 12))
        g = 0.32 + 0.24 * np.clip(g / 5, -1, 1) ** 3 + 0.05 * g / 5 + 0.02 * noise(seed, 1)
        g += 0.5 * np.exp(-((xx / W - 0.6) / 0.09) ** 2) * (g > 0.36)
    elif name.startswith("moon"):                # 月面の写真
        g = 0.55 + 0.05 * _fractal(seed, 8, 160)
        r = np.random.default_rng(seed)
        for _ in range(420):
            R = 4 * (1 - r.random()) ** -0.62
            if R > 170:
                continue
            cx, cy = r.uniform(0, W), r.uniform(0, H)
            x0, x1, y0, y1 = int(max(cx - 2 * R, 0)), int(min(cx + 2 * R, W)), int(max(cy - 2 * R, 0)), int(min(cy + 2 * R, H))
            dx, dy = (xx[y0:y1, x0:x1] - cx) / R, (yy[y0:y1, x0:x1] - cy) / R
            d = np.hypot(dx, dy)
            g[y0:y1, x0:x1] += np.where(d < 1, (dx + dy * 0.4) * 0.3 * d, -(dx + dy * 0.4) * 0.22 * np.exp(-((d - 1) / 0.22) ** 2))
        d = np.hypot(xx - W * 0.62, yy - H * 0.9) / (H * 0.95)
        g = np.where(d < 1, g * np.clip((xx / W + 0.35 - d * 0.3), 0.02, 1.2), 0.01)
    elif name.startswith("wire"):                # 空を横切る電線
        g = 0.72 + 0.05 * _fractal(seed, 7, 320, 1.6) - 0.15 * yy / H
        for k in range(7):
            c = H * (0.12 + 0.11 * k) + (xx / W - 0.3) ** 2 * (120 - 14 * k) + xx * (0.10 - 0.02 * k)
            g = np.where(np.abs(yy - c) < 1.6 + (k % 3) * 0.5, 0.05, g)
        g = np.where((xx > W * 0.77) & (xx < W * 0.795), 0.04, g)
        for y in (0.2, 0.29, 0.38):
            g = np.where((np.abs(yy - H * y) < 5) & (np.abs(xx - W * 0.782) < 120), 0.04, g)
    elif name.startswith("fire"):                # 炎
        n = _fractal(seed, 7, 150, 0.45)
        t = np.clip(1.25 - yy / H * -0.2 - (1 - yy / H) * 1.3 + 0.35 * n, 0, 2)
        img = np.stack([np.clip(t * 1.3, 0, 1), np.clip(t * t * 0.62, 0, 1), np.clip(t ** 4 * 0.18, 0, 1)], 2)
        return (np.clip(img + 0.02 * noise(2)[..., None], 0, 1) * 255).astype(np.uint8)
    elif name.startswith("eye"):                 # 虹彩
        cx, cy = W * 0.5, H * 0.5
        r_, a = np.hypot(xx - cx, yy - cy) / (H * 0.46), np.arctan2(yy - cy, xx - cx)
        rays = _fractal(seed, 6, 90)
        w = cv2.remap(rays, ((a + math.pi) / (2 * math.pi) * (W - 1)).astype(np.float32), (r_ * 60).astype(np.float32), cv2.INTER_LINEAR,
                      borderMode=cv2.BORDER_REFLECT)
        v = np.clip(0.42 + 0.16 * w + 0.25 * (r_ - 0.5), 0, 1) * np.clip((r_ - 0.36) * 20, 0, 1) * np.clip((1 - r_) * 9, 0, 1)
        img = np.stack([v * 0.62, v * 0.3, v * 1.05], 2) + (np.clip((r_ - 1) * 5, 0, 1) * 0.05)[..., None]
        img += (np.exp(-(((xx - cx + 70) / 34) ** 2 + ((yy - cy + 95) / 50) ** 2) ** 3) * 0.95)[..., None]
        return (np.clip(img + 0.015 * noise(2)[..., None], 0, 1) * 255).astype(np.uint8)
    else:                                        # 紙・壁
        g = 0.6 + 0.06 * _fractal(seed, 8, 200) + 0.05 * noise(seed, 1)
    g = np.clip(g + 0.045 * noise(2, 0.6), 0, 1)
    return (np.repeat(g[..., None], 3, 2) * np.array([1.0, 0.985, 0.95]) * 255).astype(np.uint8)


def matte(img, aspect, col=(0, 0, 0), slide=0.0):
    """画面の形：2.39 などの横長は上下、1 や 0.56 などは左右を塗りつぶす。"""
    if not aspect or abs(aspect - W / H) < 0.01:
        return img
    img = img.copy()
    if aspect > W / H:
        b = int((H - W / aspect) / 2)
        img[:b], img[H - b:] = col, col
    else:
        b = int((W - H * aspect) / 2)
        o = int(slide * b)
        img[:, :b + o], img[:, W - b + o:] = col, col
    return img
