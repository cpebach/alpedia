"""再々放送版の絵：雑コラ・アイキャッチ・偽の CM。字幕・立ち絵などは rerun_compose のものを使う。

    TRAVEL_SCRIPT=saisai python saisai_compose.py --still 秒,秒
    TRAVEL_SCRIPT=saisai python saisai_compose.py --jobs 4 <出力.mp4>
"""
import math, os, sys
import cv2
import numpy as np
from PIL import Image, ImageDraw, ImageFilter
import compose as C
import rerun_compose as R
from compose import W, H, PLAN, CONF, WORK, RUN, arr, blend, ease, text
from build import CAST
from rerun_compose import ft, GO, MI, PO, KY, rich, robot

TEX = os.path.dirname(os.path.abspath(__file__)) + "/../../dev/sauce/textures/"
EMPTY = (np.zeros((1, 1, 3), "f4"), np.ones((1, 1, 1), "f4"))
NM = {"n": "nemuri", "k": "nekosa", **{k: v[3] for k, v in CAST.items() if v[3]}, "z": "omiku", "x": "nemuri"}
INK = (24, 20, 26, 255)
TAU = math.tau


def sub(s, n, edge, font):
    """読点の無い字幕：2 行に収まるまで少しずつ小さくする"""
    w = 1230 if n < 100 else 1340
    for k in (1, .9, .8, .72):
        im = rich(s, int(n * k), edge, font, w)
        if im.height < int(n * k) * 3.3:
            return im
    return im


R.sub = sub


def head(who, fn="normal", m=0, size=300, flip=False):
    if who not in "nkx":
        fn = "wow" if fn == "wow" else "normal"
    im = Image.open(f"{WORK}/face/{NM[who]}_{fn}_{m}_0.png").resize((size, size), Image.LANCZOS)
    return im.transpose(Image.FLIP_LEFT_RIGHT) if flip else im


def cut(im, w=16, seed=0):
    """ハサミで切った跡：角ばった白いふちと影"""
    p = w * 2 + 6
    a = np.zeros((im.height + 2 * p, im.width + 2 * p), "u1")
    a[p:-p, p:-p] = np.asarray(im)[:, :, 3]
    g = cv2.dilate((a > 90).astype("u1") * 255, np.ones((w * 2 + 1,) * 2, "u1"))
    rng = np.random.default_rng(seed)
    o = Image.new("RGBA", (a.shape[1], a.shape[0]))
    sh, d = Image.new("L", o.size), ImageDraw.Draw(o)
    for c in cv2.findContours(g, cv2.RETR_EXTERNAL, cv2.CHAIN_APPROX_SIMPLE)[0]:
        q = cv2.approxPolyDP(c, w * .55, True)[:, 0].astype(float)
        if len(q) < 3:
            continue
        q += rng.normal(0, w * .16, q.shape)
        ImageDraw.Draw(sh).polygon([(x + 7, y + 9) for x, y in q], fill=120)
        d.polygon([tuple(x) for x in q], fill=(252, 252, 248, 255))
    b = Image.new("RGBA", o.size)
    b.putalpha(sh.filter(ImageFilter.GaussianBlur(5)))
    b.alpha_composite(o)
    b.alpha_composite(im, (p, p))
    return b


def T_(s, f, n, col=(255, 255, 255, 255), edge=INK, ew=6): return text(s, ft(f, n), col, edge, ew)


def put(im, x, xy, c=False):
    a, b = xy
    if c:
        a, b = a - x.width / 2, b - x.height / 2
    a, b = int(a), int(b)
    im.alpha_composite(x.crop((max(0, -a), max(0, -b), x.width, x.height)), (max(0, a), max(0, b)))


def canvas(w, h, col=(0, 0, 0, 0)): return Image.new("RGBA", (w, h), col)


TINT = {"wood": (150, 98, 56), "rock": (150, 142, 134)}  # ゲームの質感は灰色なので、色を付ける


def stuff(n):
    im = Image.open(TEX + n + ".png").convert("RGB")
    if n not in TINT:
        return im
    g = np.asarray(im.convert("L")).astype("f4")
    g = .55 + .6 * (g - g.min()) / max(1, g.max() - g.min())
    return Image.fromarray((g[..., None] * np.array(TINT[n])).clip(0, 255).astype("u1"))


def tex(n, k=8):
    im = stuff(n)
    im = im.resize((im.width * k, im.height * k), Image.NEAREST) if im.width < 100 else im
    o = Image.new("RGBA", (W, H))
    for x in range(0, W, im.width):
        for y in range(0, H, im.height):
            o.paste(im, (x, y))
    return o


def rays(c0, c1, n=18, a=0.0, at=(W / 2, H / 2)):
    im = Image.new("RGBA", (W, H), c0)
    d = ImageDraw.Draw(im)
    for i in range(n):
        q = [(at[0] + 2400 * math.cos(a + TAU * (i + s) / n), at[1] + 2400 * math.sin(a + TAU * (i + s) / n)) for s in (0, .5)]
        d.polygon([at, *q], fill=c1)
    return im


def rgb(im): return np.asarray(im.convert("RGB"))[:, :, ::-1].copy()


def worn(im, seed=1):
    """古い刷り物：網点とかすれ"""
    a = np.asarray(im.convert("RGB")).astype("f4")
    r = np.random.default_rng(seed)
    n = cv2.resize(r.random((H // 6, W // 6)).astype("f4"), (W, H))
    a = a * (.90 + .16 * n[..., None]) + r.normal(0, 5, a.shape)
    y, x = np.mgrid[:H, :W]
    a *= 1 - .07 * (((x // 3 + y // 3) % 2) == 0)[..., None]
    return Image.fromarray(a.clip(0, 255).astype("u1")).convert("RGBA")


def body(col=(52, 50, 58), w=420, h=360, tie=(150, 20, 30)):
    """雑な背広"""
    im = canvas(w, h)
    d = ImageDraw.Draw(im)
    d.polygon([(w * .5, 0), (w * .92, h * .22), (w, h), (0, h), (w * .08, h * .22)], fill=col, outline=INK, width=6)
    d.polygon([(w * .38, h * .04), (w * .62, h * .04), (w * .5, h * .6)], fill=(245, 245, 245), outline=INK, width=4)
    d.polygon([(w * .47, h * .1), (w * .53, h * .1), (w * .56, h * .5), (w * .5, h * .6), (w * .44, h * .5)], fill=tie)
    return im


def person(who, fn="normal", m=0, s=300, col=(52, 50, 58), seed=0):
    im = canvas(int(s * 1.4), int(s * 1.75))
    put(im, body(col, int(s * 1.1), int(s * .95)), (im.width / 2, s * 1.28), True)
    put(im, head(who, fn, m, s), (im.width / 2, s * .5), True)
    return cut(im, 12, seed)


def parcel(n=360):
    """風呂敷包み"""
    im = canvas(400, 340)
    d = ImageDraw.Draw(im)
    G, D = (46, 122, 82, 255), (26, 84, 54, 255)
    d.rounded_rectangle((30, 120, 370, 320), 34, fill=G, outline=INK, width=8)
    for a, b in ((90, 180), (170, 250), (260, 175), (320, 265), (110, 275), (230, 295)):
        d.ellipse((a - 14, b - 14, a + 14, b + 14), outline=(230, 240, 225, 255), width=6)
    d.polygon([(200, 140), (60, 30), (30, 90), (150, 150)], fill=G, outline=INK, width=8)
    d.polygon([(200, 140), (340, 30), (370, 90), (250, 150)], fill=G, outline=INK, width=8)
    d.ellipse((150, 96, 250, 172), fill=D, outline=INK, width=8)
    im = im.resize((n, int(n * .85)), Image.LANCZOS)
    return cut(im, max(5, n // 32), 5)


def bento(n=520):
    im = canvas(560, 400)
    d = ImageDraw.Draw(im)
    d.rounded_rectangle((10, 10, 550, 390), 40, fill=(30, 24, 28, 255), outline=(180, 40, 40, 255), width=12)
    d.rectangle((44, 44, 290, 356), fill=(250, 250, 246, 255))
    d.ellipse((140, 170, 196, 226), fill=(206, 40, 50, 255))
    for i in range(3):
        d.rounded_rectangle((314, 50 + i * 74, 420, 112 + i * 74), 18, fill=(255, 214, 80, 255), outline=(200, 140, 30, 255), width=5)
    d.ellipse((436, 60, 520, 144), fill=(214, 60, 50, 255)); d.ellipse((436, 160, 520, 244), fill=(86, 160, 70, 255))
    d.rounded_rectangle((314, 282, 520, 350), 20, fill=(150, 90, 50, 255))
    return im.resize((n, int(n * 400 / 560)), Image.LANCZOS)


def sign(s, bg=(206, 164, 108, 255), n=120, f=PO, col=INK):
    x = T_(s, f, n, col, None, 0)
    im = canvas(x.width + 70, x.height + 50, bg)
    ImageDraw.Draw(im).rectangle((0, 0, im.width - 1, im.height - 1), outline=(120, 86, 48, 255), width=6)
    put(im, x, (35, 25))
    return cut(im, 6, len(s))


def ironblock(n=520):
    im = Image.open(TEX + "metal.png").convert("RGBA").resize((n, n), Image.NEAREST)
    d = ImageDraw.Draw(im)
    d.rectangle((0, 0, n - 1, n - 1), outline=INK, width=14)
    put(im, T_("鉄", MI, int(n * .66), (255, 255, 255, 255), INK, 14), (n / 2, n / 2), True)
    return cut(im, 14, 2)


def stoneface(who, fn, n):
    im = head(who, fn, 0, n)
    a = np.asarray(im).astype("f4")
    g = a[:, :, :3].mean(2, keepdims=True) / 255
    t = np.asarray(Image.open(TEX + "rock.png").convert("L").resize((n, n))).astype("f4")[..., None] / 255
    a[:, :, :3] = np.array([206, 164, 124]) * (.35 + .75 * g) * (.7 + .5 * t)
    return cut(Image.fromarray(a.clip(0, 255).astype("u1")), 9, n)


def afro(im):
    """アフロ：髪をかくす"""
    n = im.width
    o = canvas(n, n)
    d = ImageDraw.Draw(o)
    r = np.random.default_rng(2)
    a = np.asarray(im)[int(n * .12):int(n * .34)]
    q = a[a[:, :, 3] > 200][:, :3].astype("f4")
    dark = np.maximum(np.median(q, 0) * .95, 52)
    for k in range(420):
        q, R_ = r.random() * TAU, .33 * math.sqrt(r.random())
        x, y, e = n * (.5 + R_ * math.cos(q) * 1.25), n * (.36 + R_ * math.sin(q)), n * (.026 + .022 * r.random())
        b = .7 + .5 * r.random()
        d.ellipse((x - e, y - e, x + e, y + e), fill=(*[min(255, int(v * b)) for v in dark], 255))
    f = im.resize((int(n * .70),) * 2, Image.LANCZOS)
    m = Image.new("L", f.size)  # 顔の所だけ
    k = f.width
    ImageDraw.Draw(m).ellipse((k * .2, k * .30, k * .8, k * .98), fill=255)
    fa = np.asarray(f).copy()
    fa[:, :, 3] = np.minimum(fa[:, :, 3], np.asarray(m.filter(ImageFilter.GaussianBlur(3))))
    put(o, Image.fromarray(fa), (n * .15, n * .29))
    d = ImageDraw.Draw(o)
    for x, y in ((.36, .72), (.66, .66), (.6, .82)):  # すす
        d.ellipse((n * x - 14, n * y - 8, n * x + 14, n * y + 8), fill=(40, 34, 34, 170))
    return o


def jetpack(n=300):
    im = canvas(300, 340)
    d = ImageDraw.Draw(im)
    for x in (40, 170):
        d.rounded_rectangle((x, 30, x + 90, 240), 40, fill=(214, 60, 50, 255), outline=INK, width=8)
        d.polygon([(x + 20, 240), (x + 70, 240), (x + 45, 330)], fill=(255, 200, 40, 255), outline=INK, width=5)
    d.rectangle((120, 90, 180, 180), fill=(120, 124, 134, 255), outline=INK, width=7)
    return im.resize((n, int(n * 340 / 300)), Image.LANCZOS)


def wheel(n=420):
    im = canvas(420, 420)
    d = ImageDraw.Draw(im)
    for k in range(8):
        q = TAU * k / 8
        d.line((210, 210, 210 + 200 * math.cos(q), 210 + 200 * math.sin(q)), fill=(120, 72, 36, 255), width=24)
    d.ellipse((70, 70, 350, 350), outline=(150, 92, 46, 255), width=36)
    d.ellipse((165, 165, 255, 255), fill=(210, 170, 60, 255), outline=INK, width=8)
    return cut(im.resize((n, n), Image.LANCZOS), 9, 8)


def clock(n=460, face=True):
    im = canvas(500, 500)
    d = ImageDraw.Draw(im)
    d.ellipse((10, 10, 490, 490), fill=(250, 248, 238, 255), outline=INK, width=16)
    for k in range(12):
        q = TAU * k / 12 - math.pi / 2
        x = T_(str(k or 12), GO, 46, INK, None, 0)
        put(im, x, (250 + 190 * math.cos(q), 250 + 190 * math.sin(q)), True)
    if face:
        put(im, head("n", "sad", 0, 240), (250, 250), True)
    d = ImageDraw.Draw(im)
    d.line((250, 250, 250, 90), fill=(200, 30, 30, 255), width=12)
    q = TAU * 4 / 12 - math.pi / 2
    d.line((250, 250, 250 + 120 * math.cos(q), 250 + 120 * math.sin(q)), fill=INK, width=20)
    return cut(im.resize((n, n), Image.LANCZOS), 8, 4)


def rice():
    im = canvas(420, 480)
    d = ImageDraw.Draw(im)
    d.rounded_rectangle((40, 40, 380, 450), 40, fill=(244, 236, 214, 255), outline=INK, width=8)
    put(im, T_("米", MI, 220, (200, 30, 36, 255), None, 0), (210, 220), True)
    put(im, T_("帝国産 10 kg", GO, 44, INK, None, 0), (210, 380), True)
    return cut(im, 10, 6)


def trainface():
    im = canvas(760, 700)
    d = ImageDraw.Draw(im)
    d.rounded_rectangle((60, 60, 700, 600), 90, fill=(44, 92, 190, 255), outline=INK, width=12)
    d.rounded_rectangle((130, 110, 630, 230), 30, fill=(150, 200, 230, 255), outline=INK, width=8)
    d.ellipse((190, 150, 570, 530), fill=(176, 180, 190, 255), outline=INK, width=12)
    for x in (120, 640):
        d.ellipse((x - 44, 480, x + 44, 568), fill=(255, 240, 150, 255), outline=INK, width=8)
    d.rectangle((40, 600, 720, 660), fill=(60, 60, 68, 255), outline=INK, width=8)
    f = head("n", "smug", 0, 420)
    a = np.asarray(f).copy()
    m = Image.new("L", f.size); ImageDraw.Draw(m).ellipse((60, 90, 360, 400), fill=255)
    a[:, :, 3] = np.minimum(a[:, :, 3], np.asarray(m))
    put(im, Image.fromarray(a), (380, 330), True)
    put(im, T_("総統号", MI, 70, (255, 226, 60, 255), INK, 8), (380, 575), True)
    return cut(im, 14, 9)


def paper(big, small, who=None):
    """号外"""
    im = canvas(760, 560, (238, 232, 214, 255))
    d = ImageDraw.Draw(im)
    put(im, T_("号外", MI, 96, (200, 24, 30, 255), None, 0), (26, 16))
    put(im, T_("週刊トウト", MI, 44, INK, None, 0), (520, 40))
    d.line((20, 134, 740, 134), fill=INK, width=5)
    put(im, T_(big, GO, int(min(118, 700 / len(big))), INK, None, 0), (380, 210), True)
    d.rectangle((30, 290, 400, 530), fill=(150, 150, 150, 255))
    for x in range(40, 400, 60):
        d.rectangle((x, 420 - (x * 37) % 90, x + 44, 530), fill=(90, 90, 96, 255))
    if who:
        q = head(who, "joy", 0, 250); put(im, Image.merge("RGBA", (*[q.convert("L")] * 3, q.split()[3])), (215, 400), True)
    for i, s in enumerate(small):
        put(im, T_(s, MI, 34, INK, None, 0), (430, 300 + i * 56))
    return cut(im.rotate(-5, Image.BICUBIC, expand=True), 5, 3)


def evidence():
    im = canvas(1180, 480)
    for i, (a, x) in enumerate((("証拠A　米", rice().resize((210, 240))), ("証拠B　箸の音", sign("カタカタ", n=48)), ("証拠C　匂い", sign("甘い", (255, 226, 120, 255), 90)))):
        c = canvas(360, 440, (250, 248, 240, 255))
        ImageDraw.Draw(c).rectangle((0, 0, 359, 70), fill=(150, 24, 30, 255))
        put(c, T_(a, GO, 40, (255, 255, 255, 255), None, 0), (180, 36), True)
        put(c, x, (180, 255), True)
        put(im, cut(c, 5, i).rotate((4, -3, 5)[i], Image.BICUBIC, expand=True), (190 + i * 390, 235), True)
    return im


def choices():
    im = canvas(980, 330)
    d = ImageDraw.Draw(im)
    for i, (s, c) in enumerate((("① 米", (214, 52, 52)), ("② 米", (44, 110, 210)), ("③ 愛国心", (40, 150, 80)))):
        d.rounded_rectangle((0, i * 110, 979, i * 110 + 98), 24, fill=(*c, 240), outline=(255, 255, 255, 255), width=6)
        put(im, T_(s, GO, 66, (255, 255, 255, 255), INK, 5), (40, i * 110 + 8))
    return im


def globe():
    im = canvas(520, 520)
    d = ImageDraw.Draw(im)
    d.ellipse((60, 60, 460, 460), fill=(60, 130, 210, 255), outline=INK, width=10)
    for q in ([(140, 160), (240, 120), (300, 200), (220, 280), (150, 240)], [(300, 300), (400, 290), (380, 390), (310, 400)]):
        d.polygon(q, fill=(96, 170, 80, 255), outline=INK, width=6)
    return cut(im, 10, 1)


def bag(m=0):
    """効果音さん：紙袋をかぶっている"""
    im = canvas(480, 480)
    d = ImageDraw.Draw(im)
    d.polygon([(90, 40), (390, 40), (420, 440), (60, 440)], fill=(206, 164, 108, 255), outline=INK, width=9)
    for x in (170, 310):
        d.ellipse((x - 26, 150, x + 26, 214), fill=INK)
    h = (10, 34, 60)[m]
    d.ellipse((240 - 46, 300 - h, 240 + 46, 300 + h), fill=(150, 30, 36, 255), outline=INK, width=6)
    put(im, T_("効果音", PO, 62, (200, 30, 30, 255), None, 0), (240, 90), True)
    return im


def title():
    im = canvas(W, 640)
    for s, f, n, col, e, y in (("ネムリとネコサの", GO, 78, (255, 255, 255, 255), (30, 60, 130, 255), 0), ("ぐるっと アルペディア", GO, 158, (255, 226, 60, 255), (30, 60, 130, 255), 116),
                               ("〜 弁当ではない 〜", GO, 74, (255, 255, 255, 255), (30, 110, 70, 255), 380)):
        x = text(s, ft(f, n), col, e, max(9, n // 10), 10)
        put(im, x, ((W - x.width) // 2, y))
    st = canvas(560, 180)
    d = ImageDraw.Draw(st)
    d.rectangle((6, 6, 553, 173), outline=(222, 30, 40, 255), width=12, fill=(255, 255, 255, 240))
    d.text((280, 92), "再々放送", font=ft(MI, 122), fill=(222, 30, 40, 255), anchor="mm")
    put(im, cut(st.rotate(7, Image.BICUBIC, expand=True).resize((380, 154), Image.LANCZOS), 8, 3), (1290, -26))
    put(im, person("k", "angry", 2, 210, seed=2), (60, 240)); put(im, person("n", "smug", 0, 210, seed=4), (1560, 240))
    return im


ROLL = [("包みを抱えた人", "ネムリ"), ("気づいていた人", "ネコサ"), ("別人のみなさん", "駅員　記者　設計士　売店の人　鉱夫　切符売り　船長"), ("人ではない", "ミカガ"), ("本物の住民", "ハル-22"), ("うしろの人", "だれ"),
        ("声", "Microsoft Ayumi　Haruka　Ichiro"), ("効果音", "紙袋の人　と　合成"), ("流れるコメント", "すべて演出です（自作自演）"), ("CM の商品", "すべて架空です　鉄も売っていません"), ("舞台", "Alpedia（種 7 の星）")]


def roll():
    im = canvas(900, len(ROLL) * 118)
    for i, (a, b) in enumerate(ROLL):
        for s, n, y, col in ((a, 28, 0, (255, 214, 110, 255)), (b, 40 if len(b) < 20 else 32, 36, (255, 255, 255, 255))):
            x = T_(s, GO, n, col, (20, 28, 46, 255), 5)
            put(im, x, ((900 - x.width) // 2, i * 118 + y))
    return im


# 雑コラ：名前 → (作り方, 位置（中心）, 動き)
PICS = {
    "clock": (clock, (960, 420), "pop"), "kome": (rice, (960, 400), "drop"), "parcel": (lambda: parcel(620), (960, 400), "pop"), "hand": (lambda: sign("ドン", n=200), (960, 380), "pop"),
    "iron": (ironblock, (960, 400), "drop"), "globe": (globe, (1380, 520), "globe"), "trainface": (trainface, (980, 440), "slide"),
    "shinbun": (lambda: paper("総統 足もと見えず", ["身長 およそ 57 m", "支持率と混同か", "駅「重い」"], "n"), (560, 420), "spin"),
    "rushmore": (None, (0, 0), "rush"), "wheel": (wheel, (960, 420), "roll"), "pass": (lambda: parcel(420), (0, 0), "pass"),
    "evidence": (evidence, (960, 400), "drop"), "q1": (choices, (960, 440), "pop"),
}
TAG = {"home": "※荷物", "st": "※荷物", "l76": "※枕", "tokyo": "※弁当ではない", "pil": "※お茶は常温", "miss": "※どうでもいい物", "wrong": "※四角", "l52": "※情緒の量", "mine": "※山の匂い", "afro": "※無傷", "sea": "※荷物です", "isle": "※カタカタ", "back": "※あたたかい"}


class Mixer(R.Mixer):
    def __init__(self):
        super().__init__()
        self.hide = self.af = self.court = self.nolab = False
        self._head = self.A.head
        self.A.head = self.head2
        self.F["title"] = arr(title())
        self.F["re"] = arr(text("再々放送", ft(MI, 46), (255, 255, 255, 255), (190, 24, 34, 255), 7, 3))
        for n in range(1, 9):
            self.F["miss", n] = arr(text(f"やらかし 通算 {n + 5} 回", ft(GO, 44), (255, 236, 60, 255), (170, 20, 30, 255), 8, 4))
        q = [(p["t"] + l["t"], l["opt"]["pic"]) for p in PLAN for l in p["lines"] if "pic" in l["opt"]]
        self.t_parcel, self.t_pass = (next(t for t, x in q if x == k) for k in ("parcel", "pass"))

    def mouth(self, key, t):
        k, _, o = key.partition("@")
        return super().mouth(k, t + float(o or 0))

    def head2(self, w, fn, m, e, on):
        if self.hide:
            return EMPTY
        if self.af:
            def f():
                im = afro(Image.open(f"{WORK}/face/{NM[w]}_{fn}_{m}_{e}.png")).resize((372, 372), Image.LANCZOS)
                if not on:
                    a = np.asarray(im).copy(); a[:, :, :3] = (a[:, :, :3] * .72).astype("u1"); im = Image.fromarray(a)
                return im
            return self.get(("afro", w, fn, m, e, on), f)
        return self._head(w, fn, m, e, on)

    def get(self, k, f):
        if self.nolab and (k == "re" or k[0] == "miss"):
            return EMPTY
        if k[0] == "nm" and (self.hide or not k[1] or self.court and "ハル" not in k[1]):
            return EMPTY
        return super().get(k, f)

    def guest(self, who, fn, m, e, size):
        if self.hide or who not in "exh" and not CAST[who][3] or self.court and who not in "h":
            return EMPTY
        if who == "e":
            return self.get(("bag", m), lambda: bag(m).resize((size, size), Image.LANCZOS))
        if who == "x":
            def f():
                im = head("n", "angry" if m else "normal", m, size)
                put(im, T_("4", GO, 90, (255, 60, 60, 255), (255, 255, 255, 255), 9), (size * .5, size * .28), True)
                return im
            return self.get(("x", m), f)
        return super().guest(who, fn, m, e, size)

    def spr(self, k, f): return self.get(("spr", k), f)

    def rot(self, k, im, a, z=1.0):
        """回した絵（6 度・0.05 倍きざみで覚える）"""
        a, z = int(a // 6 * 6) % 360, max(.05, round(z * 20) / 20)
        def f():
            x = im()
            x = x.resize((max(1, int(x.width * z)), max(1, int(x.height * z))), Image.LANCZOS) if z != 1 else x
            return x.rotate(a, Image.BICUBIC, expand=True) if a else x
        return self.get(("rot", k, a, z), f)

    def mid(self, f, sp, x, y, k=1.0): blend(f, sp, x - sp[0].shape[1] / 2, y - sp[0].shape[0] / 2, k)

    def talk(self, sh, t, who):
        """いま話しているか・口"""
        l = next((l for l in sh["lines"] if l["t"] <= t < l["t"] + l["dur"] and l["who"] == who), None)
        return (l, self.mouth(l["key"], t - l["t"])) if l else (None, 0)

    # ---- 雑コラ ----
    def pic(self, f, nm, v, d, T):
        mk, (x, y), mo = PICS[nm]
        if mo == "rush":
            for i, (w, fn, n, a, b) in enumerate((("n", "smug", 330, 560, 470), ("c", "normal", 250, 830, 380), ("g", "normal", 230, 1060, 420), ("k", "sad", 270, 1320, 450))):
                if v > i * .12:
                    self.mid(f, self.spr("st" + w, lambda: stoneface(w, fn, n)), a, b)
            return
        if mo == "pass":
            if v < 1.0:
                k = ease(v)
                self.mid(f, self.spr(nm, mk), 200 + 1300 * k, 620 - 330 * math.sin(k * math.pi))
            return
        out = d - v
        if out < .2:
            y += (1 - out / .2) * 900
        w = 7 * (int(T * 6) % 2 * 2 - 1)  # かくかく揺らす
        if mo == "pop":
            z = min(1, .3 + v * 5) if v < .14 else 1 + .15 * max(0, 1 - (v - .14) / .1)
            self.mid(f, self.rot(nm, mk, 0, z), x, y + w * .5)
        elif mo == "drop":
            self.mid(f, self.spr(nm, mk), x, y - 900 * max(0, 1 - v / .16) + (14 * math.sin(v * 40) * math.exp(-v * 9)))
        elif mo == "slide":
            self.mid(f, self.spr(nm, mk), x + 1500 * (1 - ease(v / .35)), y + w)
        elif mo == "spin":
            k = ease(v / .45)
            self.mid(f, self.rot(nm, mk, (1 - k) * 1080, max(.1, k)), x, y)
        elif mo == "roll":
            self.mid(f, self.rot(nm, mk, v * 200), x - 200 + 260 * v, y - 200 * max(0, 1 - v / .2) + min(0, -120 * abs(math.sin(v * 5)) * math.exp(-v * .5)))
        elif mo == "globe":
            self.mid(f, self.rot(nm, mk, -T * 40), x, y)
            for i, q in enumerate("nk"):
                a = T * 1.6 - i * .5
                self.mid(f, self.spr("o" + q, lambda: cut(head(q, "smile", 0, 130), 6, i)), x + 270 * math.cos(a), y + 270 * math.sin(a))

    # ---- 絵だけのカット ----
    def logo(self, f, t, x=1500, y=900):
        self.mid(f, self.rot("logo", lambda: T_("アルペディア", PO, 92, (255, 226, 60, 255), (190, 30, 90, 255), 12), 0, min(1, .4 + t * 4)), x, y)

    def fn_bars(self, sh, t):
        def mk():
            im = canvas(W, H, (0, 0, 0, 255))
            d = ImageDraw.Draw(im)
            for i, c in enumerate(((200, 200, 200), (200, 200, 0), (0, 200, 200), (0, 200, 0), (200, 0, 200), (200, 0, 0), (0, 0, 200))):
                d.rectangle((i * W / 7, 0, (i + 1) * W / 7, 800), fill=c)
            put(im, sign("しばらくお待ちください", (250, 250, 246, 255), 110, MI), (W / 2, 330), True)
            put(im, person("k", "sad", 0, 300), (W / 2 - 260, 640), True); put(im, person("n", "smug", 0, 300, seed=3), (W / 2 + 260, 640), True)
            return rgb(im)
        return self.get("bars", mk).copy()

    def fn_black(self, sh, t): return np.zeros((H, W, 3), "u1")

    def fn_stone(self, sh, t):
        def mk():
            im = canvas(W, H, (134, 190, 236, 255))
            ImageDraw.Draw(im).rectangle((0, 760, W, H), fill=(92, 150, 70, 255))
            return rgb(im)
        def rock():
            t_ = stuff("rock").convert("RGBA").resize((820, 560))
            m = Image.new("L", t_.size); ImageDraw.Draw(m).polygon([(40, 540), (20, 330), (170, 130), (400, 30), (640, 110), (790, 330), (800, 540)], fill=255)
            t_.putalpha(m)
            return cut(t_, 14, 1)
        f = self.get("stbg", mk).copy()
        self.mid(f, self.spr("rock", rock), W / 2, 560 - 700 * max(0, 1 - t / .15))
        if t > .7:
            self.mid(f, self.spr("isi", lambda: T_("石", MI, 200, (255, 255, 255, 255), INK, 14)), 330, 330)
        self.logo(f, t)
        return f

    def fn_weather(self, sh, t):
        def mk():
            c, a = self.A.map
            m = Image.fromarray((c[8:-8, 8:-8, ::-1]).clip(0, 255).astype("u1")).resize((W, 960), Image.BICUBIC)
            im = canvas(W, H, (30, 60, 120, 255))
            im.paste(m, (0, 120))
            ImageDraw.Draw(im).rectangle((0, 0, W, 120), fill=(20, 50, 110, 255))
            put(im, T_("あしたの天気　全国的に ネムリ", GO, 72, (255, 255, 255, 255), None, 0), (60, 22))
            return rgb(im)
        f = self.get("wx", mk).copy()
        for i, (x, y, q, w, fn) in enumerate(((330, 700, "ネムリ 時々 ネムリ", "n", "smile"), (760, 460, "ネムリ のち 四時", "n", "sad"), (420, 330, "硫黄がとても安い", "n", "wow"), (1130, 620, "ところにより ネコサ", "k", "normal"), (1600, 460, "雪（三回目）", "n", "angry"))):
            if t > .12 + i * .13:
                self.mid(f, self.spr(f"w{i}", lambda: cut(head(w, fn, 0, 230), 9, i)), x, y + 10 * math.sin(t * 6 + i))
                self.mid(f, self.spr(f"wt{i}", lambda: T_(q, GO, 42, (255, 255, 255, 255), INK, 7)), x, y + 150)
        return f

    def fn_spin(self, sh, t):
        f = self.get("spbg", lambda: rgb(rays((255, 120, 170, 255), (255, 226, 90, 255), 14))).copy()
        self.mid(f, self.rot("spk", lambda: cut(head("k", "normal", 0, 560), 16, 3), t * 420, min(1.0, .3 + t)), W / 2, 500)
        self.mid(f, self.spr("spt", lambda: T_("ネコサ", MI, 90, (255, 255, 255, 255), INK, 9)), 1560, 540)
        self.logo(f, t, 400, 150)
        return f

    def fn_quiz(self, sh, t):
        def mk():
            im = canvas(W, H, (240, 240, 232, 255))
            put(im, T_("Q．この中に一人だけ弁当がいます", GO, 70, INK, None, 0), (W / 2, 90), True)
            for i in range(15):
                x, y = 300 + i % 5 * 330, 300 + i // 5 * 270
                if i == 8:
                    b = bento(240); put(im, b, (x, y), True)
                    d = ImageDraw.Draw(im); d.ellipse((x - 60, y - 30, x - 36, y - 6), fill=INK); d.ellipse((x + 10, y - 30, x + 34, y - 6), fill=INK)
                else:
                    put(im, head("nkdcgusrm"[i % 9] if i % 9 != 8 else "m", "normal", 0, 250), (x, y), True)
            return rgb(im)
        f = self.get("qz", mk).copy()
        if t > 2.3:
            self.mid(f, self.spr("qa", lambda: T_("正解は この番組のあとで", MI, 110, (255, 60, 60, 255), (255, 255, 255, 255), 12)), W / 2, H / 2)
        return f

    def fn_bounce(self, sh, t):
        f = np.zeros((H, W, 3), "u1")
        n, X, Y, E_ = 300, W - 300, H - 300, 2.55  # E_ 秒に、ちょうど右下の角
        tri = lambda v, m: abs((v + m) % (2 * m) - m)
        k = min(t, E_)
        x, y = X - tri((E_ - k) * 900, X), Y - tri((E_ - k) * 620, Y)
        c = int((E_ - k) * 900 // X + (E_ - k) * 620 // Y)
        def tint():
            a = np.asarray(head("n", "joy" if c == 0 else "normal", 0, n)).astype("f4").copy()
            q = np.array([(255, 255, 255), (255, 110, 110), (110, 255, 130), (120, 160, 255), (255, 240, 100)][c % 5]) / 255
            a[:, :, :3] *= q
            return Image.fromarray(a.astype("u1"))
        blend(f, self.spr(f"bn{c}", tint), x, y)
        if t > E_:
            if t < E_ + .12:
                f[:] = 255 - f
            self.mid(f, self.spr("kado", lambda: T_("角！！！", GO, 260, (255, 236, 60, 255), (210, 20, 30, 255), 26)), W / 2, 460)
        return f

    def fn_omiku(self, sh, t):
        f = np.zeros((H, W, 3), "u1")
        k = min(1, max(0, t - .25) / .9)
        blend(f, self.spr("omk", lambda: head("z", "normal", 0, 900)), W / 2 - 450 + (int(t * 30) % 3 - 1) * 4, 90, k * .75)
        r = np.random.default_rng(int(t * 30))
        f = np.clip(f.astype("f4") + cv2.resize(r.normal(0, 22, (H // 4, W // 4, 1)).astype("f4"), (W, H))[..., None], 0, 255).astype("u1")
        return f

    def fn_off(self, sh, t):
        f = np.zeros((H, W, 3), "u1")
        if t < .16:
            h = int(H / 2 * (1 - t / .16)) + 3
            f[H // 2 - h:H // 2 + h] = 235
        elif t < .42:
            w = int(W / 2 * (1 - (t - .16) / .26)) + 4
            f[H // 2 - 3:H // 2 + 3, W // 2 - w:W // 2 + w] = 255
        elif t > .8:
            self.mid(f, self.spr("off", lambda: T_("放送時間が足りませんでした", MI, 60, (190, 190, 190, 255), None, 0)), W / 2, H / 2)
        return f

    def fn_boom(self, sh, t):
        if t < .1:
            return np.full((H, W, 3), 255, "u1")
        if t < 1.5:
            f = self.get("bmbg", lambda: rgb(rays((255, 200, 40, 255), (240, 80, 20, 255), 22))).copy()
            def star(n, c, s):
                r = np.random.default_rng(s)
                im = canvas(1400, 1400)
                ImageDraw.Draw(im).polygon([(700 + (690 if k % 2 else 420) * (.8 + .2 * r.random()) * math.cos(TAU * k / n), 700 + (690 if k % 2 else 420) * (.8 + .2 * r.random()) * math.sin(TAU * k / n)) for k in range(n)], fill=c)
                return im
            j = 22 * math.sin(t * 90) * math.exp(-t * 2)
            for i, c in enumerate(((60, 40, 40, 255), (230, 60, 20, 255), (255, 170, 30, 255), (255, 250, 200, 255))):
                self.mid(f, self.rot(f"sx{i}", lambda: star(26, c, i), 0, min(1.15, .2 + t * 3) * (1 - i * .2)), W / 2 + j, 500)
            self.mid(f, self.rot("dk", lambda: T_("どかーん", PO, 330, (255, 255, 255, 255), (190, 20, 20, 255), 30), 0, min(1, .3 + t * 5)), W / 2 + j, 520)
            return f
        def mk():
            v = cv2.VideoCapture(C.clip("d7")); ok, x = v.read()
            im = Image.fromarray(x[:, :, ::-1]).convert("RGBA") if ok else canvas(W, H, (120, 170, 210, 255))
            put(im, sign("しばらくお待ちください", (250, 250, 246, 255), 110, MI), (W / 2, 470), True)
            put(im, T_("※鉱山は無事です", GO, 46, (255, 255, 255, 255), INK, 7), (W / 2, 640), True)
            return rgb(im)
        return self.get("wait", mk).copy()

    def fn_cm_clone(self, sh, t):
        f = self.get("clbg", lambda: rgb(rays((255, 196, 220, 255), (255, 226, 238, 255), 16))).copy()
        L = sh["lines"]
        t1 = next(l["t"] for l in L if "fanfare" == l["opt"].get("se"))
        t2 = next(l["t"] for l in L if l["who"] == "Q")
        if t < t1:  # 朝がつらい
            self.mid(f, self.spr("bed", lambda: person("n", "sad", 0, 420, (120, 140, 200))), 960, 440 + 6 * math.sin(t * 5))
            self.mid(f, self.spr("asa", lambda: T_("朝が つらい", PO, 110, (230, 60, 130, 255), (255, 255, 255, 255), 12)), 420, 160)
        elif t < t2:
            for i in range(9):
                v = t - t1 - i * .09
                if v > 0:
                    x, y = 420 + (i % 5) * 270 + (135 if i > 4 else 0), 330 + (i // 5) * 290
                    self.mid(f, self.rot(f"c{i % 3}", lambda: cut(head("n", ("joy", "smug", "smile")[i % 3], 0, 270), 10, i), 0, min(1, .3 + v * 6)), x, y + 14 * math.sin(t * 7 + i))
            self.mid(f, self.spr("p9", lambda: T_("クローン 九体パック", PO, 120, (255, 236, 60, 255), (220, 30, 110, 255), 16)), 960, 110)
            self.mid(f, self.rot("yen", lambda: sign("9 体で 1 人分", (255, 80, 80, 255), 70, GO, (255, 255, 255, 255)), 12), 1560, 730)
            self.mid(f, self.spr("chu", lambda: T_("※どれが本物かは 保証しません　※この商品はありません", GO, 34, INK, (255, 255, 255, 255), 4)), 960, 800)
        else:
            f[:] = (30, 22, 20)
            self.mid(f, self.spr("nz", lambda: T_("N財団", MI, 240, (255, 255, 255, 255), None, 0)), 960, 400)
            self.mid(f, self.spr("nz2", lambda: T_("現状維持を あなたに", MI, 70, (200, 200, 210, 255), None, 0)), 960, 620)
        return f

    def slogan(self, f, s, t, x=960, y=400, n=300, col=(150, 16, 22, 255)):
        z = 1 + 1.2 * max(0, 1 - t / .12)
        self.mid(f, self.rot("sl" + s, lambda: T_(s, MI, min(n, 1700 // len(s)), col, (250, 238, 206, 255), 16), 0, z), x, y)

    def fn_cm_line(self, sh, t):
        f = self.get(("ln", int(t * 5) % 6), lambda: rgb(worn(rays((238, 220, 178, 255), (196, 40, 34, 255), 20, (int(t * 5) % 6) * TAU / 120, (960, 640))))).copy()
        for i in range(12):  # 行列
            x = (i * 210 - t * 60) % 2520 - 300
            w = "nkdcgusrmnkc"[i]
            self.mid(f, self.spr(f"ln{i}", lambda: person(w, "normal", 0, 170, (70, 60, 50), i)), x, 800 + 8 * abs(math.sin(t * 5 + i)))
        cur = [l for l in sh["lines"] if l["t"] <= t]
        if cur:
            s = cur[-1]["text"].replace("*", "").strip("。")
            v = t - cur[-1]["t"]
            if s in ("並べ", "待て", "腹を減らせ", "そこに街ができる"):
                self.slogan(f, s, v)
            elif cur[-1]["who"] == "A":
                self.slogan(f, "待ち時間省", v, n=260)
            else:
                self.slogan(f, "列は できているか", 9, n=170)
        self.mid(f, self.spr("lnc", lambda: T_("帝国広報　※実在の省庁ではありません", MI, 38, (60, 20, 20, 255), (240, 226, 190, 255), 4)), 420, 50)
        return f

    def fn_cm_four(self, sh, t):
        f = self.get("fr", lambda: rgb(worn(rays((244, 214, 140, 255), (222, 96, 50, 255), 24, 0, (960, 700)), 2))).copy()
        self.mid(f, self.spr("frs", lambda: cut(head("n", "smug", 0, 560), 14, 7)), 960, 800 - 330 * ease(t / 3.5))
        blend(f, self.get("frg", lambda: worn(canvas(W, H, (52, 70, 60, 255)), 3).crop((0, 0, W, 330))), 0, 750)
        self.mid(f, self.spr("frc", lambda: clock(300, False)), 1600, 420)
        self.mid(f, self.spr("frt", lambda: T_("布告", MI, 150, (150, 16, 22, 255), (250, 238, 206, 255), 10)), 250, 160)
        if any(l["who"] == "A" and l["t"] <= t for l in sh["lines"]):
            self.slogan(f, "四時は朝", t - next(l["t"] for l in sh["lines"] if l["who"] == "A"), n=330)
        return f

    def fn_cm_iron(self, sh, t):
        f = self.get("ir", lambda: rgb(tex("metal"))).copy()
        L = sh["lines"]
        f[:] = (f * .55).astype("u1")
        self.mid(f, self.rot("irt", lambda: T_("鉄", MI, 760, (255, 255, 255, 255), INK, 30), 0, 1 + .15 * max(0, 1 - (t - L[0]["t"]) / .1)), 960, 430, .0 if t < L[0]["t"] else 1)
        if t > L[-1]["t"]:
            self.mid(f, self.spr("irs", lambda: sign("帝国製鉄弁当部", (250, 250, 246, 255), 110, MI)), 960, 620)
            self.mid(f, self.spr("irn", lambda: T_("※食べられません", GO, 44, (255, 255, 255, 255), INK, 6)), 960, 780)
        return f

    def fn_cm_shop(self, sh, t):
        f = self.get(("sh", int(t * 6) % 4), lambda: rgb(rays((255, 236, 60, 255), (255, 150, 30, 255), 20, (int(t * 6) % 4) * TAU / 80))).copy()
        q = lambda s: next((l["t"] for l in sh["lines"] if s in l["text"]), 1e9)
        a, b, z = q("いまならもう一台"), q("気づいたら"), q("これ全部")
        n = 1 if t < a else min(40, 1 + int((t - a) / max(.1, b - a + .5) * 40))
        if t < z:
            for i in range(n):
                x, y = 760 + (i * 263) % 1080, 230 + (i * 157) % 500
                self.mid(f, self.spr("jp", lambda: cut(jetpack(210), 7, 1)), x if n > 1 else 1200, (y if n > 1 else 400) + 8 * math.sin(t * 9 + i))
            self.mid(f, self.spr(f"x{n}", lambda: T_(f"× {n}", GO, 170, (255, 60, 40, 255), (255, 255, 255, 255), 16)), 1560, 180)
        else:
            if t < z + .25:
                f[:] = 255
            self.mid(f, self.spr("zero", lambda: T_("在庫 0", GO, 260, (255, 60, 40, 255), (255, 255, 255, 255), 22)), 1250, 400)
        l, m = self.talk(sh, t, "u")
        self.mid(f, self.spr(f"kn{m}", lambda: cut(head("u", "wow" if m else "normal", m, 600), 16, 2)), 380, 420 + (12 * math.sin(t * 22) if l else 0))
        l, m = self.talk(sh, t, "n")
        if l:
            self.mid(f, self.spr(f"cu{m}", lambda: cut(head("n", "angry", m, 330), 10, 2)), 1640, 620)
        self.mid(f, self.spr("tuhan", lambda: T_("帝国通販", PO, 100, (255, 255, 255, 255), (220, 30, 40, 255), 14)), 300, 80)
        if t > q("お電話は"):
            self.mid(f, self.spr("tel", lambda: sign("0120-電話はありません", (255, 255, 255, 255), 80, GO, (200, 20, 30, 255))), 1200, 700)
        return f

    def fn_cm_betsu(self, sh, t):
        f = self.get("bt", lambda: rgb(worn(rays((30, 110, 116, 255), (22, 84, 92, 255), 18), 4))).copy()
        cur = [l for l in sh["lines"] if l["t"] <= t]
        l = cur[-1] if cur else None
        if l and l["who"] in "dsrguc":
            v, w = t - l["t"], l["who"]
            m = self.mouth(l["key"], v)
            def mk():
                im = head(w, "wow" if m else "normal", m, 700)
                ImageDraw.Draw(im).rectangle((130, 372, 570, 452), fill=(0, 0, 0, 255))
                return cut(im, 16, 3)
            self.mid(f, self.spr(f"bt{w}{m}", mk), 960, 430)
        else:
            self.mid(f, self.spr("btq", lambda: cut(Image.composite(canvas(620, 620, (20, 20, 26, 255)), canvas(620, 620), head("d", "normal", 0, 620).split()[3]), 16, 1)), 960, 430)
            self.mid(f, self.spr("btq2", lambda: T_("？", GO, 300, (255, 255, 255, 255), None, 0)), 960, 430)
        self.mid(f, self.rot("btp", lambda: sign("別人 急募", (230, 40, 40, 255), 130, MI, (255, 255, 255, 255)), 8), 420, 200)
        self.mid(f, self.rot("btp2", lambda: sign("経験不問", (255, 226, 80, 255), 80, GO), -10 % 360), 1540, 650)
        self.mid(f, self.spr("btc", lambda: T_("帝国広報　※顔はそのままでかまいません", MI, 40, (240, 230, 200, 255), INK, 4)), 1420, 60)
        return f

    def fn_cm_donachi(self, sh, t):
        f = np.full((H, W, 3), (150, 146, 140), "u1")
        self.mid(f, self.spr("dn", lambda: head("o", "normal", 0, 420)), 960, 420)
        self.mid(f, self.spr("dn2", lambda: T_("地球連盟", MI, 60, (40, 44, 60, 255), None, 0)), 960, 720)
        return f

    def fn_letter(self, sh, t):
        L = [l for l in sh["lines"] if l["t"] <= t]
        n = sum("お便り" in l["text"] or "ラジオネーム別人" in l["text"] for l in L) - 1
        def bg():
            im = tex("wood")
            put(im, T_("お便りのコーナー", PO, 90, (255, 255, 255, 255), (200, 60, 90, 255), 12), (W / 2, 80), True)
            return rgb(im)
        f = self.get("lt", bg).copy()
        def mail(i):
            im = canvas(900, 560, (252, 250, 238, 255))
            d = ImageDraw.Draw(im)
            for y in range(150, 540, 62):
                d.line((40, y, 860, y), fill=(170, 190, 220, 255), width=3)
            S = (("ラジオネーム　別人さん", ["毎日 働いています", "別人です", "", "（クマの絵）"]), ("ラジオネーム　艦王さん", ["四十隻は 言いすぎ", "三十九隻です", "いま のこりの一隻に", "　乗っ　　　　〜〜〜"]), ("ラジオネーム　（無記名）", ["", "", "", ""]))[i]
            put(im, T_(S[0], KY, 58, INK, None, 0), (40, 44))
            for j, s in enumerate(S[1]):
                put(im, T_(s or " ", KY, 50, INK, None, 0), (60, 160 + j * 62)) if s else None
            if i == 0:
                put(im, head("d", "normal", 0, 220), (740, 420), True)
            if i == 2:
                r = np.random.default_rng(4)
                for _ in range(46):
                    x = 200 + 480 * r.random()
                    d.line([(x + 26 * math.sin(k * .5 + x), 130 + k * 26) for k in range(17)], fill=(10, 8, 12, 255), width=4)
            return cut(im, 6, i).rotate((-3, 4, -2)[i], Image.BICUBIC, expand=True)
        if n >= 1:
            i = min(2, n - 1)
            t0 = [l["t"] for l in L if "ラジオネーム" in l["text"]][-1]
            self.mid(f, self.spr(f"ml{i}", lambda: mail(i)), 900, 440 + 900 * (1 - ease((t - t0) / .3)))
        return f

    def fn_court(self, sh, t):
        def bg():
            im = tex("wood")
            im = Image.blend(im, canvas(W, H, (40, 24, 16, 255)), .45)
            d = ImageDraw.Draw(im)
            d.rectangle((560, 470, 1360, 800), fill=(104, 62, 34, 255), outline=INK, width=10)
            for x in (300, 1620):
                d.rectangle((x - 230, 640, x + 230, 800), fill=(124, 78, 44, 255), outline=INK, width=8)
            put(im, T_("帝国 仮設 裁判所", MI, 70, (255, 236, 190, 255), INK, 8), (W / 2, 70), True)
            put(im, sign("被告人", (250, 250, 246, 255), 50, MI), (300, 720), True); put(im, sign("検察側", (250, 250, 246, 255), 50, MI), (1620, 720), True)
            put(im, sign("裁判長（サクラではない）", (250, 250, 246, 255), 50, MI), (W / 2, 640), True)
            return rgb(im)
        f = self.get("ct", bg).copy()
        l, m = self.talk(sh, t, "s")
        self.mid(f, self.spr(f"jd{m}", lambda: person("s", "wow" if m else "normal", m, 300, (20, 20, 26), 1)), W / 2, 330 + (6 * math.sin(t * 20) if l else 0))
        blend(f, self.get("ctd", lambda: Image.fromarray(self.F["ct"][470:800, 560:1360, ::-1]).convert("RGBA")), 560, 470)
        self.mid(f, self.spr("cn", lambda: person("n", "sad", 0, 200, seed=2)), 300, 510)
        if not any(l["who"] == "h" and l["t"] - .15 <= t for l in sh["lines"]):  # 証人が来たら、検察は席をゆずる
            self.mid(f, self.spr("ck", lambda: person("k", "smug", 0, 200, (240, 240, 244), 2)), 1620, 510)
        g = [x["t"] for x in sh["lines"] if x["opt"].get("se") == "gavel" and x["t"] <= t]
        v = t - g[-1] if g else 9
        def ham():
            im = canvas(260, 260); d = ImageDraw.Draw(im)
            d.line((130, 130, 130, 250), fill=(150, 100, 50, 255), width=22); d.rounded_rectangle((40, 60, 220, 140), 16, fill=(170, 110, 60, 255), outline=INK, width=8)
            return cut(im, 6, 1)
        self.mid(f, self.rot("ham", ham, 60 if .0 < v < .12 else 0), 1230, 430)
        l = next((l for l in sh["lines"] if "無罪" in l["text"]), None)
        if l and t > l["t"] + .8:
            self.mid(f, self.rot("muzai", lambda: sign("無 罪（別人）", (255, 255, 255, 255), 150, MI, (200, 20, 30, 255)), 6), W / 2, 420)
        return f

    def fn_quizshow(self, sh, t):
        f = self.get(("qs", int(t * 4) % 4), lambda: rgb(rays((60, 30, 130, 255), (110, 50, 190, 255), 20, (int(t * 4) % 4) * TAU / 80))).copy()
        self.mid(f, self.spr("qst", lambda: T_("アルペディア横断クイズ", PO, 110, (255, 236, 60, 255), (220, 30, 110, 255), 14)), W / 2, 100)
        L = [l for l in sh["lines"] if l["t"] <= t and "問" in l["text"]]
        if L:
            s = L[-1]["text"].split("。")[0]
            self.mid(f, self.spr("qn" + s, lambda: sign(s, (255, 255, 255, 255), 80, GO)), 300, 250)
            if "最終" in s:
                self.mid(f, self.spr("qb", lambda: cut(bento(420), 12, 1)), W / 2, 430)
                self.mid(f, self.spr("qb2", lambda: T_("※写真はイメージであり包みの中身ではありません", GO, 36, (255, 255, 255, 255), INK, 6)), W / 2, 640)
        return f

    # ---- 1 コマ ----
    def frame(self, f, sh, t, tele):
        s, c = CONF[sh["id"]]
        T, st = sh["t"] + t, sh["t"] + t - self.first[s["id"]]
        L = sh["lines"]
        self.hide = bool(c.get("fn")) and not (c["fn"] in ("letter", "court", "quizshow") or c["fn"] == "cm_four" and any(l["who"] in "nk" and l["t"] <= t < l["t"] + l["dur"] + .6 for l in L))
        self.af, self.court = bool(c.get("afro")), c.get("fn") == "court"
        self.nolab = sh["id"] == "f7"  # 札が、巨大な人の顔にかぶる
        if c.get("fn") == "off":
            return self.fn_off(sh, t)
        if c.get("fn"):
            f = getattr(self, "fn_" + c["fn"])(sh, t)
        if c.get("roll"):
            sp = self.get("roll", roll)
            low = f[740:].copy()  # 字幕の所には出さない
            blend(f, sp, 530 - 450, 760 - t * (sp[0].shape[0] + 300) / sh["dur"])
            f[740:] = low
        P_ = [l for l in L if "pic" in l["opt"] and l["t"] <= t]
        if P_:
            l = P_[-1]
            d = max(2.4, l["dur"] + .9)
            nx = [x["t"] for x in L if x["t"] > l["t"] and "pic" in x["opt"]]
            d = min([d, *[x - l["t"] for x in nx]])
            if t - l["t"] < d:
                self.pic(f, l["opt"]["pic"], t - l["t"], d, T)
        # 包み：認めないまま、ずっと画面にいる
        if T > self.t_parcel + 2.4 and s["id"] in TAG and not c.get("fn") and not (self.t_pass < T < self.t_pass + 1.0):
            x, y = (104, H - 462) if T < self.t_pass else (W - 480, H - 330)
            hop = -26 * abs(math.sin(T * 2.4)) * (1 if any(l["t"] <= t < l["t"] + 1.6 and l["opt"].get("se") in ("gan", "tin") for l in L) else 0)
            self.mid(f, self.spr("pc", lambda: parcel(170)), x, y + hop)
            self.mid(f, self.spr("tag" + s["id"], lambda: T_(TAG[s["id"]], GO, 30, (255, 255, 255, 255), (26, 84, 54, 255), 6)), x + 6, y - 92 + hop)
        return super().frame(f, sh, t, tele)


if __name__ == "__main__":
    C.main(sys.argv[1:], Mixer, os.path.abspath(__file__))
