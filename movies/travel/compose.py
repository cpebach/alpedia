"""画面・立ち絵・字幕・地図・題字を重ねて、mp4 にする。

    python compose.py --still 秒,秒     確認用の PNG（work/check_<秒>.png）
    python compose.py --jobs 4 <出力.mp4>   全部
"""
import json, math, os, subprocess, sys
import cv2
import numpy as np
from PIL import Image, ImageDraw, ImageFont, ImageFilter
from build import WORK, RUN, SCENES, expand

cv2.setNumThreads(2)
W, H, FPS = 1920, 1080, 30
FB, FR = "C:/Windows/Fonts/BIZ-UDGothicB.ttc", "C:/Windows/Fonts/UDDigiKyokashoN-B.ttc"
COL = {"n": (54, 110, 222), "k": (150, 84, 34)}  # 字幕のふちの色
NAME = {"n": "ネムリ", "k": "ネコサ"}
CONF = {c["id"]: (s, c) for s in SCENES for c in s["shots"]}
PLAN = [{**p, "lines": expand(p["lines"])} for p in json.load(open(RUN + "/plan.json", encoding="utf8"))]
TOTAL = PLAN[-1]["t"] + PLAN[-1]["dur"]


def font(p, n): return ImageFont.truetype(p, n)


def arr(im):
    """RGBA → (色×α の BGR, 1-α)。重ねるのを速くする"""
    a = np.asarray(im.convert("RGBA"), "f4")
    al = a[:, :, 3:] / 255
    return a[:, :, 2::-1] * al, 1 - al


def blend(f, sp, x, y, k=1.0):
    c, ia = sp
    x, y = int(round(x)), int(round(y))
    h, w = c.shape[:2]
    x0, y0, x1, y1 = max(x, 0), max(y, 0), min(x + w, W), min(y + h, H)
    if x1 <= x0 or y1 <= y0:
        return
    c, ia = c[y0 - y:y1 - y, x0 - x:x1 - x], ia[y0 - y:y1 - y, x0 - x:x1 - x]
    if k < 1:
        c, ia = c * k, 1 - (1 - ia) * k
    r = f[y0:y1, x0:x1]
    r[:] = (r * ia + c).astype("u1")


def text(s, f, fill, edge=None, ew=0, glow=0):
    b = ImageDraw.Draw(Image.new("L", (1, 1))).textbbox((0, 0), s, font=f, stroke_width=ew)
    p = 6 + glow * 3
    im = Image.new("RGBA", (b[2] - b[0] + 2 * p, b[3] - b[1] + 2 * p))
    if glow:
        g = Image.new("L", im.size)
        ImageDraw.Draw(g).text((p - b[0], p - b[1]), s, font=f, fill=170, stroke_width=ew)
        im.paste((0, 0, 0, 255), mask=g.filter(ImageFilter.GaussianBlur(glow)))
        base = Image.new("RGBA", im.size)
        base.putalpha(g.filter(ImageFilter.GaussianBlur(glow)))
        im = base
    ImageDraw.Draw(im).text((p - b[0], p - b[1]), s, font=f, fill=fill, stroke_width=ew, stroke_fill=edge)
    return im


NOHEAD = "、。？！」）ーっゃゅょぁぃぅぇぉ"


def wrap(s, f, w):
    """幅に入る所で折る。できれば読点の後で"""
    if f.getlength(s) <= w:
        return [s]
    n = len(s)
    best = None
    for i in range(1, n):
        if s[i] in NOHEAD:
            continue
        a, b = f.getlength(s[:i]), f.getlength(s[i:])
        if a <= w and b <= w:
            c = abs(a - b) - (w * .5 if s[i - 1] in "、。" else 0)
            if best is None or c < best[0]:
                best = (c, i)
    assert best, s
    return [s[:best[1]], s[best[1]:]]


class Art:
    def __init__(self):
        self.face, self.sub, self.txt = {}, {}, {}
        x = Image.new("RGBA", (W, 250))
        g = np.zeros((250, W, 4), "u1")
        g[:, :, 3] = (np.clip((np.arange(250) - 0) / 110, 0, 1) ** 1.3 * 120).astype("u1")[:, None]
        self.shade = arr(Image.fromarray(g))
        self.mapimg()

    def head(self, who, fn, m, e, on):
        k = (who, fn, m, e, on)
        if k not in self.face:
            im = Image.open(f"{WORK}/face/{ {'n': 'nemuri', 'k': 'nekosa'}[who]}_{fn}_{m}_{e}.png").resize((372, 372), Image.LANCZOS)
            if not on:
                a = np.asarray(im).copy()
                a[:, :, :3] = (a[:, :, :3] * .72).astype("u1")
                im = Image.fromarray(a)
            self.face[k] = arr(im)
        return self.face[k]

    def subtitle(self, who, s):
        k = (who, s)
        if k not in self.sub:
            f = font(FB, 60)
            L = [text(x, f, (255, 255, 255, 255), COL[who] + (255,), 8, 6) for x in wrap(s, f, 1200)]
            h = 76
            im = Image.new("RGBA", (max(x.width for x in L), h * (len(L) - 1) + max(x.height for x in L)))
            for i, x in enumerate(L):
                y = i * h
                im.alpha_composite(x, ((im.width - x.width) // 2, y))
            self.sub[k] = arr(im), im.width, len(L)
        return self.sub[k]

    def label(self, key, make):
        if key not in self.txt:
            self.txt[key] = make()
        return self.txt[key]

    # ---- 地図 ----
    def mapimg(self):
        self.map = None
        if not os.path.exists(WORK + "/probe_map.json"):
            return
        q = json.load(open(WORK + "/probe_map.json"))
        n = q["n"]
        g, w = np.array(q["g"]).reshape(n, n), np.array(q["w"]).reshape(n, n)
        self.half, self.R = q["half"], np.array([q["r"], q["u"], q["f"]])
        sea = w > g + .1
        x = np.interp
        land = np.stack([x(g, [0, 40, 250, 600, 1100, 1800], c) for c in ([222, 178, 146, 176, 214, 250], [214, 206, 190, 160, 206, 250], [176, 150, 118, 122, 200, 252])], -1)
        dep = np.clip((w - g) / 90, 0, 1)[..., None]
        blue = np.array([140, 196, 232]) * (1 - dep) + np.array([70, 128, 196]) * dep
        gy, gx = np.gradient(g)
        sh = np.clip(1 + (gx * .6 - gy * .6) / 60, .72, 1.22)[..., None]
        im = np.where(sea[..., None], blue, land * sh).clip(0, 255).astype("u1")
        self.S, self.top, self.mh = 470, 84, 236  # 地図の幅と、切り出す所（上端・高さ）
        im = Image.fromarray(im).resize((self.S * 2, self.S * 2), Image.LANCZOS).convert("RGBA")
        d = ImageDraw.Draw(im)
        self.route = [(k, np.array(p)) for k, p in json.load(open(WORK + "/route.json"))]
        for k, p in self.route:
            P = [tuple(self.xy(v) * 2) for v in p]
            d.line(P, fill=(255, 255, 255, 255), width=11, joint="curve")
        for k, p in self.route:
            P = [tuple(self.xy(v) * 2) for v in p]
            d.line(P, fill=(226, 74, 60, 255) if k == "rail" else (34, 86, 190, 255), width=6, joint="curve")
        f = font(FB, 40)
        for nm, v, dx, dy in (("アキバ住宅地", self.route[0][1][0], -36, 30), ("東都", self.route[0][1][-1], -96, -40), ("ゼロ鉱山67", self.route[1][1][-1], -20, -64), ("ホタル島", self.route[5][1][-1], -90, -66)):
            x0, y0 = self.xy(v) * 2
            d.ellipse((x0 - 9, y0 - 9, x0 + 9, y0 + 9), fill="white", outline=(40, 40, 50), width=4)
            tx = min(max(x0 + dx, 24), self.S * 2 - f.getlength(nm) - 24)
            d.text((tx, y0 + dy), nm, font=f, fill="white", stroke_width=5, stroke_fill=(40, 44, 60))
        im = im.resize((self.S, self.S), Image.LANCZOS).crop((0, self.top, self.S, self.top + self.mh))
        m = Image.new("L", (self.S * 2, self.mh * 2))
        ImageDraw.Draw(m).rounded_rectangle((4, 4, self.S * 2 - 5, self.mh * 2 - 5), 36, fill=240)
        im.putalpha(m.resize(im.size, Image.LANCZOS))
        fr = Image.new("RGBA", (self.S + 12, self.mh + 12))
        ImageDraw.Draw(fr).rounded_rectangle((0, 0, self.S + 11, self.mh + 11), 23, fill=(255, 255, 255, 230))
        fr.paste(im, (6, 6), im)
        self.map = arr(fr)
        dot = Image.new("RGBA", (44, 44))
        e = ImageDraw.Draw(dot)
        e.ellipse((6, 6, 38, 38), fill=(255, 255, 255, 255)); e.ellipse((10, 10, 34, 34), fill=(255, 176, 0, 255)); e.ellipse((16, 16, 28, 28), fill=(200, 40, 30, 255))
        self.dot = arr(dot)

    def xy(self, v):
        """向き → 地図の画素（正距方位図法）"""
        a, u, b = self.R @ (np.array(v) / np.linalg.norm(v))
        r = math.acos(max(-1, min(1, u))) * 20000 / max(math.hypot(a, b), 1e-9)
        return np.array([.5 + a * r / self.half / 2, .5 - b * r / self.half / 2]) * self.S


def ease(x): x = max(0., min(1., x)); return 1 - (1 - x) ** 3


def plate(name, line2):
    f1, f2 = font(FB, 34), font(FB, 25)
    w = int(max(f1.getlength(name), f2.getlength(line2) if line2 else 0)) + 60
    h = 98 if line2 else 62
    im = Image.new("RGBA", (w, h))
    d = ImageDraw.Draw(im)
    d.rounded_rectangle((0, 0, w - 1, h - 1), 14, fill=(20, 28, 46, 178))
    d.rounded_rectangle((0, 0, 9, h - 1), 4, fill=(255, 176, 0, 255))
    d.text((28, 12), name, font=f1, fill="white")
    if line2:
        d.text((28, 58), line2, font=f2, fill=(196, 222, 255))
    return arr(im)


def card(ch, sub):
    no, nm = ch.split("　", 1)
    f0, f1, f2 = font(FR, 120), font(FR, 84), font(FB, 36)
    w = 1100
    im = Image.new("RGBA", (w, 230))
    g = np.zeros((230, w, 4), "u1")
    g[:, :, :3] = (24, 34, 58)
    g[:, :, 3] = (np.clip((w - np.arange(w)) / 420, 0, 1) * 215).astype("u1")
    im = Image.fromarray(g)
    d = ImageDraw.Draw(im)
    d.rectangle((0, 0, 14, 230), fill=(255, 176, 0))
    d.text((60, 46), no, font=f0, fill=(255, 196, 60))
    d.text((170, 34), nm, font=f1, fill="white")
    d.text((174, 146), sub, font=f2, fill=(200, 222, 255))
    return arr(im)


def title(A):
    im = Image.new("RGBA", (W, 520))
    a = text("ネムリとネコサの", font(FR, 76), (255, 255, 255, 255), (30, 60, 130, 255), 9, 9)
    b = text("ぐるっと アルペディア", font(FR, 156), (255, 226, 92, 255), (30, 60, 130, 255), 14, 14)
    c = text("列車とフェリーだけの旅", font(FR, 72), (255, 255, 255, 255), (178, 62, 40, 255), 9, 9)
    for x, y in ((a, 0), (b, 120), (c, 370)):
        im.alpha_composite(x, ((W - x.width) // 2, y))
    return arr(im)


CREDITS = [("旅した人", "ネムリ　　ネコサ"), ("舞台", "Alpedia（種 7 の星）"), ("声", "Microsoft Ayumi　Microsoft Haruka"), ("音楽・効果音", "この動画のために合成"),
           ("撮影", "ゲームの世界を、そのまま撮影"), ("通った道のり", "列車 およそ 46 km　フェリー およそ 24 km")]


def credits(A):
    im = Image.new("RGBA", (W, 720))
    f1, f2 = font(FB, 30), font(FB, 44)
    for i, (a, b) in enumerate(CREDITS):
        x, y = text(a, f1, (255, 214, 110, 255), (20, 28, 46, 255), 4, 4), text(b, f2, (255, 255, 255, 255), (20, 28, 46, 255), 5, 5)
        im.alpha_composite(x, ((W - x.width) // 2, i * 118)); im.alpha_composite(y, ((W - y.width) // 2, i * 118 + 38))
    return arr(im)


class Mixer:
    def __init__(self):
        self.A = Art()
        self.env = {}
        self.first = {}
        for p in PLAN:
            self.first.setdefault(p["scene"], p["t"])
        self.end = {p["scene"]: p["t"] + p["dur"] for p in PLAN}

    def mouth(self, key, t):
        if key not in self.env:
            x = np.abs(np.load(f"{RUN}/voice/{key}.npy"))
            k = 44100 // 30
            e = x[:len(x) // k * k].reshape(-1, k).max(1)
            self.env[key] = np.convolve(e, [.25, .5, .25], "same")
        e = self.env[key]
        i = int(t * 30)
        if not 0 <= i < len(e):
            return 0
        # 音のある間は、大きさに合わせて開け閉めする（1 コマごとにばたつかないよう 2 コマずつ）
        i -= i % 2
        return 2 if e[i] > .30 else 1 if e[i] > .09 else 0

    def frame(self, f, sh, t, tele):
        """f：画面（BGR）に、カット sh の t 秒の飾りを重ねる"""
        A = self.A
        s, c = CONF[sh["id"]]
        T = sh["t"] + t
        st = T - self.first[s["id"]]
        plain = c.get("title") or c.get("credits")
        if not plain:
            blend(f, A.shade, 0, H - 250)
            now = next((l for l in sh["lines"] if l["t"] <= t < l["t"] + l["dur"]), None)
            show = next((l for l in reversed(sh["lines"]) if l["t"] - .02 <= t), None)
            if show and t > show["t"] + show["dur"] + 1.1:
                show = None
            for w, x in (("n", 6), ("k", W - 378)):
                on = now is not None and now["who"] == w
                # 表情：話している間とそのあとは、その台詞の顔。聞いている間は前の顔のまま
                past = [l for q in PLAN if q["scene"] == sh["scene"] and q["t"] <= sh["t"] for l in q["lines"] if l["who"] == w and q["t"] + l["t"] <= T]
                fn = past[-1]["face"] if past else "normal"
                if not on and past and T - (0 if not past else 0) > 0 and fn in ("wow", "angry", "sad"):
                    fn = fn if show is past[-1] else "normal"
                m = self.mouth(now["key"], t - now["t"]) if on else 0
                bt = (T + (0 if w == "n" else 1.7)) % 3.9
                e = 1 if bt < .10 or 2.35 < bt < 2.43 else 0
                if fn == "joy":
                    e = 0
                y = H - 366 + 5 * math.sin(T * 1.9 + (0 if w == "n" else 2))
                if on:
                    y -= 14 * abs(math.sin(min((t - now["t"]) * 7, math.pi)))
                blend(f, A.head(w, fn, m, e, on or now is None), x, y)
            if show:
                sp, w, n = A.subtitle(show["who"], show["text"])
                blend(f, sp, (W - w) / 2, H - (132 if n == 1 else 190), min(1, (t - show["t"] + .05) / .08))
        if s["chapter"] and not plain:
            v = tele.get("v") if c.get("spd") else None
            k = ease((st - 3.4) / .5)
            if k > 0:
                key = "" if v is None else f"時速 {v * 3.6:3.0f} km　標高 {max(0, tele['alt']):.0f} m" if s["id"] != "ferry" and s["id"] != "back" else f"時速 {v * 3.6:3.0f} km"
                nm = s["name"].replace("線路で", "")
                if c.get("at"):
                    nm = c["at"].split("（")[0]
                blend(f, A.label((nm, key), lambda: plate(nm, key)), 36 - 60 * (1 - k), 32, k)
                if A.map is not None:
                    blend(f, A.map, W - A.S - 48, 30, k)
                    d = tele["d"]
                    x, y = A.xy(d)
                    blend(f, A.dot, W - A.S - 42 + x - 22, 36 + y - A.top - 22, k)
            if st < 3.7:
                q = ease(st / .5) * (1 - ease((st - 3.2) / .45) if st > 3.2 else 1)
                blend(f, A.label("card" + s["id"], lambda: card(s["chapter"], s["sub"])), -260 * (1 - q), 110, q)
        if c.get("title"):
            blend(f, A.label("title", lambda: title(A)), 0, 250 + 12 * (1 - ease(t / .7)), ease(t / .6))
        if c.get("credits"):
            f[:] = (f * (1 - .35 * ease(t / 1.2))).astype("u1")
            blend(f, A.label("cr", lambda: credits(A)), 0, 60, ease((t - .4) / .9) * (1 - ease((t - 9.2) / .6)))
            if t > 9.8:
                e = A.label("end", lambda: arr(text("ご視聴ありがとうございました", font(FR, 100), (255, 255, 255, 255), (30, 60, 130, 255), 10, 10)))
                blend(f, e, (W - e[0].shape[1]) / 2, 440, ease((t - 9.8) / .6))
        # 場面のつなぎ：暗くして切り替える
        z = min(1, st / .4) if s["id"] != "op" or T > .5 else min(1, T / .4)
        z = min(z, (self.end[s["id"]] - T) / (.4 if s["id"] != "back" else 1.6))
        if z < 1:
            f[:] = (f * max(0, z)).astype("u1")
        return f


def clip(i): return f"{RUN}/clips/{i}.mp4"


def tele_of(i): return json.load(open(f"{RUN}/clips/{i}.json"))


def part(ids, out, Mixer):
    M = Mixer()
    p = subprocess.Popen(["ffmpeg", "-y", "-v", "error", "-f", "rawvideo", "-pix_fmt", "bgr24", "-s", f"{W}x{H}", "-r", str(FPS), "-i", "-", "-c:v", "libx264", "-preset", "veryfast",
                          "-crf", "19", "-pix_fmt", "yuv420p", "-threads", "4", "-g", "60", out], stdin=subprocess.PIPE)
    for sh in PLAN:
        if sh["id"] not in ids:
            continue
        n = round(sh["dur"] * FPS)
        if CONF[sh["id"]][1]["make"] is None:  # 文字だけのカット
            for k in range(n):
                p.stdin.write(M.frame(np.zeros((H, W, 3), "u1"), sh, k / FPS, {}).tobytes())
            continue
        cap, te = cv2.VideoCapture(clip(sh["id"])), tele_of(sh["id"])
        last = None
        for k in range(n):
            ok, f = cap.read()
            if not ok:
                assert last is not None and k > n - 4, (sh["id"], k, n)
                f = last.copy()
            last = f.copy() if k > n - 6 else None
            p.stdin.write(M.frame(f, sh, k / FPS, te[min(k, len(te) - 1)]).tobytes())
        cap.release()
        print(sh["id"], flush=True)
    p.stdin.close()
    assert p.wait() == 0


def main(a, Mixer, me):
    if a[0] == "--still":
        M = Mixer()
        for x in map(float, a[1].split(",")):
            sh = next(p for p in PLAN if p["t"] <= x < p["t"] + p["dur"])
            t = x - sh["t"]
            if CONF[sh["id"]][1]["make"] is None:
                cv2.imwrite(f"{RUN}/check_{x:05.1f}.png", M.frame(np.zeros((H, W, 3), "u1"), sh, t, {}))
                continue
            i = sh["id"]
            cap = cv2.VideoCapture(clip(i) if os.path.exists(f"{RUN}/clips/{i}.json") else f"{WORK}/clips/{i}.mp4")  # まだ撮っていなければ、前の版の画で
            cap.set(cv2.CAP_PROP_POS_FRAMES, int(t * FPS))
            ok, f = cap.read()
            if not ok:
                f = np.full((H, W, 3), 90, "u1")
            te = tele_of(i) if ok and os.path.exists(f"{RUN}/clips/{i}.json") else [{"d": [.2, .7, -.66], "v": 30, "alt": 5}]
            cv2.imwrite(f"{RUN}/check_{x:05.1f}.png", M.frame(f, sh, t, te[min(int(t * FPS), len(te) - 1)]))
    elif a[0] == "--part":
        part(set(a[1].split(",")), a[2], Mixer)
    else:
        n, out = int(a[a.index("--jobs") + 1]), a[-1]
        # 続いたカットを n 個に分け、別々に作ってからつなぐ
        G, k = [[] for _ in range(n)], 0
        for sh in PLAN:
            G[min(n - 1, int((sh["t"] + sh["dur"] / 2) / TOTAL * n))].append(sh["id"])
        ps = [subprocess.Popen([sys.executable, me, "--part", ",".join(g), f"{RUN}/part{j}.mp4"], stdout=open(f"{RUN}/part{j}.log", "w")) for j, g in enumerate(G)]
        assert not any([p.wait() for p in ps])
        open(RUN + "/parts.txt", "w").write("\n".join(f"file 'part{j}.mp4'" for j in range(n)))
        subprocess.check_call(["ffmpeg", "-y", "-v", "error", "-f", "concat", "-i", RUN + "/parts.txt", "-i", RUN + "/mix.wav", "-map", "0:v", "-map", "1:a", "-c:v", "copy",
                               "-c:a", "libvo_aacenc", "-b:a", "192k", "-movflags", "+faststart", out])
        print("できました", out)


if __name__ == "__main__":
    main(sys.argv[1:], Mixer, os.path.abspath(__file__))
