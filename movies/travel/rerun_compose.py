"""再放送版の字幕と演出：話すたびに出る太い字幕、大きなテロップ、流れるコメント、考察の黒板、顔の大写し、やらかしの数。

    TRAVEL_SCRIPT=rerun python rerun_compose.py --still 秒,秒
    TRAVEL_SCRIPT=rerun python rerun_compose.py --jobs 4 <出力.mp4>
"""
import math, os, sys, zlib
import cv2
import numpy as np
from PIL import Image, ImageDraw, ImageFilter, ImageFont
import compose as C
from compose import W, H, PLAN, CONF, WORK, arr, blend, ease, text
from build import CAST

FD = "C:/Windows/Fonts/"
GO, MI, PO, KY = (FD + "HGRSGU.TTC", 2), (FD + "HGRME.TTC", 2), (FD + "HGRPP1.TTC", 2), (FD + "UDDigiKyokashoN-B.ttc", 0)
EDGE = {"n": (24, 84, 214), "k": (170, 74, 12), **{k: v[4] for k, v in CAST.items()}}
_f = {}


def ft(f, n):
    if (f, n) not in _f:
        _f[f, n] = ImageFont.truetype(f[0], n, index=f[1])
    return _f[f, n]


NOHEAD = "、。？！」）ーっゃゅょァィゥェォャュョぁぃぅぇぉ…!?"


def rich(s, size, edge, font=GO, maxw=1230, soft=0):
    """*…* を黄色く大きくした字幕。幅に合わせて折り、三重のふちを付ける"""
    ch, em = [], False
    for c in s:
        if c == "*":
            em = not em
            continue
        f = ft(font, int(size * (1.2 if em else 1)))
        ch.append((c, em, f, f.getlength(c)))
    n = len(ch)
    cum = np.r_[0, np.cumsum([x[3] for x in ch])]
    k = 3 if soft == 3 else max(1, math.ceil(cum[-1] / maxw))
    while True:  # k 行に、なるべくそろえて分ける（読点・強調の切れ目を優先）
        best = {0: (0, [])}
        for _ in range(k):
            nb = {}
            for i, (c0, br) in best.items():
                for j in range(i + 1, n + 1):
                    w = cum[j] - cum[i]
                    if w > maxw:
                        break
                    if j < n and ch[j][0] in NOHEAD:
                        continue
                    c = c0 + (w - cum[-1] / k) ** 2 + (120000 if j < n and not (ch[j - 1][0] in "はがをにでともの、。！？" and not "ぁ" <= ch[j][0] <= "ん" or ch[j - 1][0] in "はがを、。！？") else 0) - (400000 if j < n and ch[j - 1][0] in "。！？" else 160000 if j < n and ch[j - 1][0] == "、" else -400000 if j < n and ch[j][1] and ch[j - 1][1] else 0)
                    if j not in nb or c < nb[j][0]:
                        nb[j] = (c, br + [j])
            best = nb
        if n in best:
            br = best[n][1]
            if soft and (k > soft or any(ch[j - 1][0] not in "、。！？" for j in br[:-1])):
                return None
            break
        k += 1
        assert k < 7, s
    lh = int(size * 1.24)
    e1, e2 = max(5, size // 8), max(9, size // 5)
    im = Image.new("RGBA", (int(max(cum[b] - cum[a] for a, b in zip([0] + br, br))) + 2 * e2 + 20, lh * k + 2 * e2 + int(size * .3)))
    P = []
    for r, (a, b) in enumerate(zip([0] + br, br)):
        x = (im.width - (cum[b] - cum[a])) / 2
        y = e2 + int(size * 1.08) + r * lh
        for q in ch[a:b]:
            P.append((x, y, *q))
            x += q[3]
    d = ImageDraw.Draw(im)
    for x, y, c, em, f, _ in P:
        d.text((x, y), c, font=f, anchor="ls", fill=(0, 0, 0, 255), stroke_width=e2, stroke_fill=(12, 12, 18, 255))
    for x, y, c, em, f, _ in P:
        d.text((x, y), c, font=f, anchor="ls", fill=edge, stroke_width=e1, stroke_fill=tuple(edge) + (255,))
    for x, y, c, em, f, _ in P:
        d.text((x, y), c, font=f, anchor="ls", fill=(255, 236, 60, 255) if em else (255, 255, 255, 255))
    return im


def sub(s, n, edge, font):
    """読点の所できれいに折れるまで、少しずつ小さくする"""
    w = 1230 if n < 100 else 1300
    return next((x for k in (1, .92, .85, .78) if (x := rich(s, int(n * k), edge, font, w, 2))), None) or n < 80 and rich(s, 62, edge, font, w, 3) or rich(s, int(n * .82), edge, font, w)


def telop(s):
    """ななめの大きなテロップ"""
    n = min(150, int(1240 / max(4, len(s))))
    a = text(s, ft(MI, n), (255, 255, 255, 255), (196, 18, 28, 255), max(8, n // 9), 10)
    return a.rotate(4, Image.BICUBIC, expand=True)


def banner(s):
    f0, f1 = ft(PO, 34), ft(PO, 44)
    a, b = s.split("　", 1)
    w = int(f0.getlength(a) + f1.getlength(b)) + 96
    im = Image.new("RGBA", (w, 70))
    d = ImageDraw.Draw(im)
    d.rounded_rectangle((0, 0, w - 1, 69), 12, fill=(18, 78, 58, 235), outline=(255, 255, 255, 255), width=3)
    x = int(f0.getlength(a)) + 40
    d.rounded_rectangle((6, 6, x, 63), 8, fill=(255, 214, 60, 255))
    d.text((24, 35), a, font=f0, fill=(20, 50, 40), anchor="lm")
    d.text((x + 22, 35), b, font=f1, fill="white", anchor="lm")
    return im


# ---- 考察の黒板（1360×780 で描いて半分にする） ----
WH, YE, RE, BL, GR = (244, 244, 236), (255, 226, 90), (255, 140, 120), (140, 206, 255), (150, 176, 160)


def tline(d, rows, st, note=None):
    """年表：(段, 年, 文字)"""
    d.line((330, 70, 330, 720), fill=GR, width=6)
    y = 110
    dy = 600 / max(1, len(rows) - 1)
    for i, (s, a, b) in enumerate(rows):
        if s <= st:
            new = s == st
            d.ellipse((314, y - 16, 346, y + 16), fill=YE if new else WH)
            d.text((290, y), a, font=ft(KY, 68), fill=YE if new else WH, anchor="rm")
            d.text((380, y), b, font=ft(KY, 90), fill=YE if new else WH, anchor="lm")
        y += dy


def b_akiba(d, st):
    tline(d, [(1, "111年前", "畑が売られる"), (2, "107年前", "駅が開く"), (3, "", "（65年 空き地）"), (3, "42年前", "団地が建つ")], st)


def b_tokyo(d, st):
    tline(d, [(1, "902年前", "川の渡し場"), (2, "251年前", "橋と、街道"), (2, "211年前", "市が立つ"), (3, "174年前", "大火 → 格子の道"), (4, "42年前", "駅前に高いビル")], st)


def b_horizon(d, st):
    d.arc((-420, 330, 1780, 2530), 238, 302, fill=WH, width=8)
    d.line((560, 338, 560, 232), fill=YE, width=10); d.ellipse((538, 190, 582, 234), fill=YE)
    d.line((560, 214, 1220, 420), fill=BL, width=6)
    d.text((400, 230), "1.6 m", font=ft(KY, 50), fill=YE, anchor="mm")
    d.text((960, 230), "地平線まで 253 m", font=ft(KY, 78), fill=BL, anchor="mm")
    if st >= 2:
        d.text((680, 530), "1周 126 km ＝ 列車で 1時間24分", font=ft(KY, 80), fill=YE if st == 2 else WH, anchor="mm")
    if st >= 3:
        d.text((680, 640), "密度は、地球の 318 倍", font=ft(KY, 84), fill=YE, anchor="mm")


def b_pillar(d, st):
    for i, nm in enumerate(("砂が固まる", "ひびが入る", "周りが崩れる")):
        if i >= st:
            break
        x = 60 + i * 430
        if i < 2:
            d.rectangle((x, 220, x + 370, 600), fill=(196, 150, 104))
            for y in (300, 380, 470, 540):
                d.line((x, y, x + 370, y), fill=(160, 112, 76), width=8)
        if i == 1:
            for q in (80, 160, 215, 300):
                d.line([(x + q, 220), (x + q + 12, 340), (x + q - 8, 470), (x + q + 4, 600)], fill=(30, 40, 36), width=12)
        if i == 2:
            for q, h, w in ((14, 60, 50), (100, 0, 56), (190, 110, 40), (262, 30, 72)):
                d.polygon([(x + q, 600), (x + q + 6, 220 + h), (x + q + w - 8, 220 + h), (x + q + w, 600)], fill=(196, 150, 104))
                for y in (380, 470, 540):
                    d.line((x + q + 2, y, x + q + w - 2, y), fill=(160, 112, 76), width=8)
            d.line((x, 604, x + 370, 604), fill=WH, width=6)
        d.text((x + 185, 670), nm, font=ft(KY, 66), fill=YE if i == st - 1 else WH, anchor="mm")
        d.text((x + 185, 150), "①②③"[i], font=ft(KY, 86), fill=YE if i == st - 1 else WH, anchor="mm")


def hexp(x, y, r): return [(x + r * math.cos(math.pi / 3 * k), y + r * math.sin(math.pi / 3 * k)) for k in range(6)]


def b_hexa(d, st):
    d.rectangle((60, 220, 430, 580), outline=RE, width=8)
    for a, b, u, v in ((90, 400, 170, 400), (400, 400, 320, 400), (245, 245, 245, 325), (245, 555, 245, 475)):
        d.line((a, b, u, v), fill=RE, width=10)
        e = math.atan2(v - b, u - a)
        d.polygon([(u + 26 * math.cos(e), v + 26 * math.sin(e))] + [(u + 20 * math.cos(e + s), v + 20 * math.sin(e + s)) for s in (2, -2)], fill=RE)
    d.text((245, 660), "冷えて縮む", font=ft(KY, 66), fill=YE if st == 1 else WH, anchor="mm")
    if st >= 2:
        for k in range(3):
            e = math.pi / 2 + k * math.tau / 3
            d.line((680, 400, 680 + 170 * math.cos(e), 400 + 170 * math.sin(e)), fill=WH, width=12)
        d.arc((620, 340, 740, 460), 210, 330, fill=YE, width=6)
        d.text((680, 290), "120°", font=ft(KY, 71), fill=YE, anchor="mm")
        d.text((680, 660), "三本で出会う", font=ft(KY, 66), fill=YE if st == 2 else WH, anchor="mm")
    if st >= 3:
        r = 62
        for i in range(-2, 3):
            for j in range(-2, 3):
                x, y = 1120 + i * r * 1.5, 400 + (j + (i % 2) / 2) * r * math.sqrt(3)
                if abs(x - 1120) < 160 and abs(y - 400) < 170:
                    d.polygon(hexp(x, y, r - 4), outline=WH, fill=(58, 70, 84), width=6)
        d.text((1120, 660), "六角形！", font=ft(KY, 76), fill=YE, anchor="mm")


def b_sulfur(d, st):
    d.text((680, 190), "火山のガス", font=ft(KY, 66), fill=GR, anchor="mm")
    d.text((400, 290), "硫化水素 H₂S".replace("₂", "2"), font=ft(KY, 76), fill=BL, anchor="mm")
    d.text((980, 290), "二酸化硫黄 SO2", font=ft(KY, 76), fill=RE, anchor="mm")
    if st >= 2:
        d.text((680, 450), "2H2S ＋ SO2 → 3S ＋ 2H2O", font=ft(KY, 91), fill=WH, anchor="mm")
        d.text((690, 540), "　　　　　　　硫黄　水", font=ft(KY, 62), fill=YE, anchor="mm")
    if st >= 3:
        d.text((680, 660), "火薬・薬・ゴム　＋　よく燃える", font=ft(KY, 76), fill=YE, anchor="mm")


def board(nm, st):
    im = Image.new("RGBA", (1400, 820))
    d = ImageDraw.Draw(im)
    d.rounded_rectangle((0, 0, 1399, 819), 26, fill=(150, 104, 62, 255))
    d.rounded_rectangle((20, 20, 1379, 799), 12, fill=(28, 66, 54, 246))
    q = Image.new("RGBA", (1360, 780))
    globals()["b_" + nm](ImageDraw.Draw(q), st)
    im.alpha_composite(q, (20, 20))
    return im.resize((700, 410), Image.LANCZOS)


def robot():
    """本物の住民（四角い）の顔"""
    im = Image.new("RGBA", (640, 640))
    d = ImageDraw.Draw(im)
    d.rounded_rectangle((130, 120, 510, 540), 16, fill=(54, 98, 104), outline="white", width=12)
    d.polygon([(142, 132), (498, 132), (470, 176), (170, 176)], fill=(86, 142, 148))
    d.rectangle((170, 260, 470, 350), fill=(26, 242, 255))
    d.rectangle((170, 260, 470, 282), fill=(190, 255, 255))
    return im


def streaks():
    """集中線"""
    r = np.random.default_rng(3)
    im = Image.new("L", (W, H))
    d = ImageDraw.Draw(im)
    for _ in range(130):
        a, w, q = r.random() * math.tau, .004 + r.random() * .012, 430 + r.random() * 260
        c = (W / 2, H / 2)
        d.polygon([(c[0] + q * math.cos(a) * 1.5, c[1] + q * math.sin(a))] + [(c[0] + 1500 * math.cos(a + s * w), c[1] + 1500 * math.sin(a + s * w)) for s in (-1, 1)], fill=210)
    o = Image.new("RGBA", (W, H), (0, 0, 0, 255))
    o.putalpha(im)
    return o


def paper(body):
    """お詫びの紙"""
    im = Image.new("RGB", (W, H), (244, 243, 238))
    d = ImageDraw.Draw(im)
    d.text((W / 2, 130), body[0], font=ft(MI, 104), fill=(20, 20, 24), anchor="mm")
    d.line((560, 205, 1360, 205), fill=(20, 20, 24), width=3)
    for i, s in enumerate(body[1:]):
        d.text((W / 2, 285 + i * 92), s, font=ft(MI, 46), fill=(190, 30, 30) if s[0] == "×" else (30, 30, 36), anchor="mm")
    return np.asarray(im)[:, :, ::-1].copy()


def black(body):
    im = Image.new("RGB", (W, H), (0, 0, 0))
    d = ImageDraw.Draw(im)
    n = [min(130, int(1500 / max(1, len(s)))) for s in body]
    y = H * .42 - (sum(n) + 50 * (len(n) - 1)) / 2
    for s, k in zip(body, n):
        d.text((W / 2, y + k / 2), s, font=ft(MI, k), fill="white", anchor="mm")
        y += k + 50
    return np.asarray(im)[:, :, ::-1].copy()


def title():
    im = Image.new("RGBA", (W, 620))
    for s, f, n, col, e, y in (("ネムリとネコサの", GO, 78, (255, 255, 255, 255), (30, 60, 130, 255), 0), ("ぐるっと アルペディア", GO, 158, (255, 226, 60, 255), (30, 60, 130, 255), 116),
                               ("〜 乗り遅れ、乗り間違い、寝過ごし 〜", GO, 66, (255, 255, 255, 255), (150, 40, 30, 255), 372)):
        x = text(s, ft(f, n), col, e, max(9, n // 10), 10)
        im.alpha_composite(x, ((W - x.width) // 2, y))
    st = Image.new("RGBA", (420, 170))
    d = ImageDraw.Draw(st)
    d.rectangle((6, 6, 413, 163), outline=(222, 30, 40, 255), width=12, fill=(255, 255, 255, 235))
    d.text((210, 88), "再放送", font=ft(MI, 118), fill=(222, 30, 40, 255), anchor="mm")
    st = st.rotate(9, Image.BICUBIC, expand=True)
    im.alpha_composite(st, (1390, 0))
    return arr(im)


CREDITS = [("乗り遅れた人", "ネムリ　　ネコサ"), ("別人のみなさん", "駅員　記者　設計士　売店の人　鉱夫　切符売り　船長"), ("本人", "ミカガ"), ("本物の住民", "ハル-22"),
           ("声", "Microsoft Ayumi　Haruka　Ichiro"), ("舞台と考察の数字", "Alpedia（種 7 の星）の年表・時刻表・線路から"), ("音楽・効果音", "この動画のために合成"),
           ("流れるコメント", "すべて演出です（自作自演）"), ("通った道のり", "列車 およそ 50 km　フェリー およそ 24 km　徒歩 多すぎ")]


def credits():
    im = Image.new("RGBA", (W, 960))
    for i, (a, b) in enumerate(CREDITS):
        x, y = text(a, ft(GO, 28), (255, 214, 110, 255), (20, 28, 46, 255), 4, 4), text(b, ft(GO, 42), (255, 255, 255, 255), (20, 28, 46, 255), 5, 5)
        im.alpha_composite(x, ((W - x.width) // 2, i * 104)); im.alpha_composite(y, ((W - y.width) // 2, i * 104 + 34))
    return arr(im)


class Mixer(C.Mixer):
    def __init__(self):
        super().__init__()
        A = self.A
        self.nico, self.miss, self.tl = [], [], []
        lane = {}
        for p in PLAN:
            for l in p["lines"]:
                o, T = l["opt"], p["t"] + l["t"]
                if "miss" in o:
                    self.miss.append(T + .1)
                for j, s in enumerate(o.get("n", "").split("/") if o.get("n") else []):
                    t0 = T + .25 + j * .33
                    w = ft(GO, 54).getlength(s)
                    # 前のコメントに追い付かない段を選ぶ
                    k = next((k for k in range(9) if lane.get(k, -9) < t0), 0)
                    lane[k] = t0 + 4.4 * (w + 160) / (W + w)
                    self.nico.append((t0, k, s, w))
        self.F = {}

    def get(self, k, f):
        if k not in self.F:
            v = f()
            self.F[k] = arr(v) if isinstance(v, Image.Image) else v
        return self.F[k]

    def guest(self, who, fn, m, e, size):
        def f():
            if who == "h":
                im = robot()
            else:
                im = Image.open(f"{WORK}/face/{CAST[who][3]}_{fn if fn == 'wow' else 'normal'}_{m}_{e}.png")
            return im.resize((size, size), Image.LANCZOS)
        return self.get(("g", who, fn, m, e, size), f)

    def big(self, who, fn, m):
        def f():
            if who in "nk":
                return Image.open(f"{WORK}/face/{ {'n': 'nemuri', 'k': 'nekosa'}[who]}_{fn}_{m}_0.png").resize((860, 860), Image.LANCZOS)
            return Image.open(f"{WORK}/face/{CAST[who][3]}_wow_{m}_0.png").resize((860, 860), Image.LANCZOS)
        return self.get(("big", who, fn, m), f)

    def frame(self, f, sh, t, tele):
        A, L = self.A, sh["lines"]
        s, c = CONF[sh["id"]]
        T, st = sh["t"] + t, sh["t"] + t - self.first[s["id"]]
        plain = c.get("title") or c.get("credits")
        crd = c.get("card")
        if crd:
            f = self.get(("card", sh["id"]), lambda: paper(crd) if c["style"] == "sorry" else black(crd)).copy()
        now = next((l for l in L if l["t"] <= t < l["t"] + l["dur"]), None)
        cur = next((l for l in reversed(L) if l["t"] - .02 <= t), None)
        fx, u = (cur["opt"].get("fx"), t - cur["t"]) if cur else (None, 9)
        bg = int(cur["opt"].get("big", 0)) if cur else 0
        # ---- 画面そのもの ----
        if not crd and cur:
            z, dx, dy = 1.0, 0.0, 0.0
            if fx in ("shake", "zoom") or bg == 2:
                z = 1.10 + .06 * math.exp(-u * 9)
            if fx == "shake" and u < .7:
                a = 26 * (1 - u / .7)
                dx, dy = a * math.sin(u * 71), a * math.cos(u * 83)
            if z != 1:
                f = cv2.warpAffine(f, np.float32([[z, 0, W / 2 * (1 - z) + dx], [0, z, H * .45 * (1 - z) + dy]]), (W, H), borderMode=cv2.BORDER_REPLICATE)
            if fx == "mono":
                g = cv2.cvtColor(f, cv2.COLOR_BGR2GRAY)
                f = cv2.cvtColor((g * .72).astype("u1"), cv2.COLOR_GRAY2BGR)
            if fx == "flash" and u < .22:
                f = (f + (255 - f.astype("f4")) * (1 - u / .22) * .85).astype("u1")
        if not plain:
            if not crd:
                blend(f, A.shade, 0, H - 250)
            # ---- 考察の黒板 ----
            if c.get("board") and not (s["chapter"] and st < 2.9):
                b = c.get("bs0", 0)
                tb = 0
                for l in L:
                    if "bs" in l["opt"] and l["t"] <= t:
                        b, tb = int(l["opt"]["bs"]), l["t"]
                if b:
                    k = 1 if c.get("bs0") else ease((t - next((l["t"] for l in L if "bs" in l["opt"]), 0)) / .3)
                    blend(f, self.get(("board", c["board"], b), lambda: board(c["board"], b)), W - 744 + 80 * (1 - k) if c["board"] == "horizon" else 44 - 80 * (1 - k), 290 if c["board"] == "horizon" else 214, k)
            face = fx == "face" and u < cur["dur"] + .1
            if face:
                f[:] = (f * .55).astype("u1")
                blend(f, self.get("streaks", streaks), 0, 0)
                m = self.mouth(cur["key"], t - cur["t"])
                k = ease(u / .16)
                sp = self.big(cur["who"], cur["face"], m)
                blend(f, sp, W / 2 - 430 + (1 - k) * (-500 if cur["who"] == "n" else 500) + 5 * math.sin(u * 60) * (u < .5), 70, k)
            # ---- 立ち絵 ----
            hy = H - 366
            for w, x in (("n", 6), ("k", W - 378)):
                if crd and c["style"] == "black" and not any(l["who"] in "nk" for l in L):
                    break
                on = now is not None and now["who"] == w
                if face and cur["who"] == w:
                    continue
                past = [l for l in L if l["who"] == w and l["t"] <= t]
                fn = past[-1]["face"] if past else "normal"
                m = self.mouth(now["key"], t - now["t"]) if on else 0
                bt = (T + (0 if w == "n" else 1.7)) % 3.9
                e = 1 if (bt < .10 or 2.35 < bt < 2.43) and fn != "joy" else 0
                y = hy + 5 * math.sin(T * 1.9 + (0 if w == "n" else 2))
                if on:
                    v = t - now["t"]
                    y -= 30 * abs(math.sin(min(v * 9, math.pi))) + (12 * abs(math.sin(v * 14)) if now["opt"].get("big") else 0)
                    if now["opt"].get("se") == "tukkomi" and v < .3:  # つっこみは、相手のほうへ飛び出す
                        x += (150 if w == "n" else -150) * math.sin(v / .3 * math.pi)
                blend(f, A.head(w, fn, m, e, on or now is None), x, y)
            g = [l for l in L if l["who"] in CAST and l["who"] not in "aq" and l["t"] - .15 <= t]
            if g and not (face and cur["who"] == g[-1]["who"]):
                q = g[-1]
                k = ease((t - g[0]["t"] + .15) / .22)
                on = now is not None and now["who"] == q["who"]
                m = self.mouth(now["key"], t - now["t"]) if on else 0
                e = 1 if (T + .8) % 3.3 < .1 else 0
                y = 318 - (18 * abs(math.sin(min((t - now["t"]) * 9, math.pi))) if on else 0)
                blend(f, self.guest(q["who"], q["face"], m, e, 330), W - 356 + 380 * (1 - k), y)
                nm = CAST[q["who"]][0]
                sp = self.get(("nm", nm), lambda: text(nm, ft(GO, 30), (255, 255, 255, 255), tuple(EDGE[q["who"]]) + (255,), 6, 3))
                blend(f, sp, W - 24 - sp[0].shape[1] + 380 * (1 - k), 636)
        if s["chapter"] and not plain and not crd:
            v = tele.get("v") if c.get("spd") else None
            k = ease((st - 2.6) / .4)
            if k > 0:
                key = "" if v is None else f"時速 {v * 3.6:3.0f} km" + (f"　標高 {max(0, tele['alt']):.0f} m" if s["id"] in ("l76", "l52") else "")
                nm = c.get("at", s["name"])
                blend(f, A.label((nm, key), lambda: C.plate(nm, key)), 36 - 60 * (1 - k), 32, k)
                if A.map is not None:
                    blend(f, A.map, W - A.S - 48, 30, k)
                    x, y = A.xy(tele["d"])
                    blend(f, A.dot, W - A.S - 42 + x - 22, 36 + y - A.top - 22, k)
            if st < 2.9:
                q = ease(st / .3) * (1 - ease((st - 2.5) / .35) if st > 2.5 else 1)
                blend(f, A.label("card" + s["id"], lambda: C.card(s["chapter"], s["sub"])), -260 * (1 - q), 110, q)
        # ---- テロップ ----
        if not plain:
            for l in L:
                v, o = t - l["t"], l["opt"]
                if v < 0:
                    continue
                if "t" in o:
                    if o["t"].startswith("考察"):
                        if st > 2.9:
                            blend(f, self.get(("ban", o["t"]), lambda: banner(o["t"])), 44 - 60 * (1 - ease(v / .25)), 138, ease(v / .25))
                    elif v < max(l["dur"] + .9, 2.0):
                        sp = self.get(("tel", o["t"]), lambda: telop(o["t"]))
                        z = 1 + 1.2 * max(0, 1 - v / .13)
                        if z > 1:
                            sp = tuple(cv2.resize(x, None, fx=z, fy=z) if x.shape[2] == 3 else cv2.resize(x, None, fx=z, fy=z)[..., None] for x in sp)
                        blend(f, sp, (W - sp[0].shape[1]) / 2, (330 if o.get("fx") != "face" else 120) - (sp[0].shape[0] / 2 - 90), min(1, v / .08))
                if "c" in o and v < l["dur"] + 1.6:
                    sp = self.get(("c", o["c"]), lambda: text(o["c"], ft(GO, 34), (255, 255, 255, 255), (20, 20, 26, 255), 6, 3))
                    blend(f, sp, (W - sp[0].shape[1]) / 2, H - 300, ease(v / .15))
            show = cur if cur and t < cur["t"] + cur["dur"] + .9 else None
            if show and show["who"] != "q" or show and not crd:
                n = {0: 78, 1: 92, 2: 128}[bg]
                w = show["who"]
                sp = self.get(("s", w, show["text"], n), lambda: sub(show["text"], n, EDGE[w], MI if w in "qa" else GO))
                hh, ww = sp[0].shape[:2]
                z = 1 + (.16 if bg else .07) * max(0, 1 - u / .09)
                if z > 1:
                    sp = tuple(cv2.resize(x, None, fx=z, fy=z) if x.shape[2] == 3 else cv2.resize(x, None, fx=z, fy=z)[..., None] for x in sp)
                j = 7 * math.exp(-u * 3) if bg == 2 else 0
                blend(f, sp, (W - sp[0].shape[1]) / 2 + j * math.sin(u * 90), H - 26 - hh - (sp[0].shape[0] - hh) / 2 + j * math.cos(u * 77), min(1, (u + .05) / .06))
        # ---- やらかしの数・再放送の印 ----
        if s["chapter"] and not plain and not crd:
            n = sum(x <= T for x in self.miss)
            if n:
                v = T - self.miss[n - 1]
                sp = self.get(("miss", n), lambda: text(f"やらかし {n} 回", ft(GO, 44), (255, 236, 60, 255), (170, 20, 30, 255), 8, 4))
                blend(f, sp, W - A.S - 60 - sp[0].shape[1], 96 - 26 * abs(math.sin(min(v * 8, math.pi * 3))) * math.exp(-v))
            sp = self.get("re", lambda: text("再放送", ft(MI, 46), (255, 255, 255, 255), (190, 24, 34, 255), 7, 3))
            blend(f, sp, W - A.S - 60 - sp[0].shape[1], 28, .92)
        for t0, k, x, w in self.nico:
            v = (T - t0) / 4.4
            if 0 <= v < 1 and not plain:
                sp = self.get(("nico", x), lambda: text(x, ft(GO, 54), (255, 255, 255, 255), (30, 30, 34, 255), 4))
                blend(f, sp, W - v * (W + w + 20), 250 + k % 6 * 64, .93)
        if c.get("title"):
            k = ease(t / .25)
            blend(f, self.get("title", title), 0, 210 - 60 * (1 - k), k)
        if c.get("credits"):
            f[:] = (f * (1 - .45 * ease(t / .8))).astype("u1")
            blend(f, self.get("cr", credits), 0, 60, ease((t - .3) / .6) * (1 - ease((t - 9.6) / .4)))
            if t > 10:
                blend(f, self.get("end", lambda: text("再々放送は、ありません", ft(MI, 104), (255, 255, 255, 255), (150, 24, 34, 255), 11, 10)), 330, 440, ease((t - 10) / .3))
        z = min(1, st / .15) if s["id"] != "op" else 1
        z = min(z, (self.end[s["id"]] - T) / (.15 if s["id"] != "back" else 1.4))
        if z < 1:
            f[:] = (f * max(0, z)).astype("u1")
        return f


if __name__ == "__main__":
    C.main(sys.argv[1:], Mixer, os.path.abspath(__file__))
