"""旅の動画の音：BGM（ここで作曲・合成）と、列車・船・波・足音などを、撮影の記録に合わせて作る。

    python sound.py          work/mix.wav（声・BGM・効果音を混ぜたもの）
"""
import json, os, sys, wave
import numpy as np
from scipy.signal import butter, sosfilt, fftconvolve
from concurrent.futures import ProcessPoolExecutor
from build import RUN, SR, SCENES, SCRIPT, expand

rng = np.random.default_rng(7)


def lp(x, f, o=2): return sosfilt(butter(o, f, "low", fs=SR, output="sos"), x)
def hp(x, f, o=2): return sosfilt(butter(o, f, "high", fs=SR, output="sos"), x)
def bp(x, a, b, o=2): return sosfilt(butter(o, [a, b], "band", fs=SR, output="sos"), x)
def tt(d): return np.arange(int(d * SR)) / SR
def hz(m): return 440 * 2 ** ((m - 69) / 12)


# ---- 楽器 ----
def bell(m, d, v=1):
    t, f = tt(d + 1.2), hz(m)
    return v * (np.sin(2 * np.pi * f * t + 1.6 * np.exp(-t * 5) * np.sin(2 * np.pi * f * 3 * t)) * np.exp(-t * 2.6)) * np.minimum(1, t / .004)


def pluck(m, d, v=1):
    t, f = tt(d + .9), hz(m)
    x = sum(np.sin(2 * np.pi * f * k * t * (1 + .0002 * k * k)) / k ** 1.25 * np.exp(-t * (2.2 + 1.1 * k)) for k in range(1, 9))
    return v * x * np.minimum(1, t / .003)


def flute(m, d, v=1):
    t, f = tt(d + .16), hz(m)
    ph = 2 * np.pi * f * t + .06 * np.sin(2 * np.pi * 5.2 * t) * np.minimum(1, t / .3) * f / 90
    e = np.minimum(1, t / .05) * np.clip((d + .16 - t) / .16, 0, 1)
    return v * e * (np.sin(ph) + .25 * np.sin(2 * ph) + .08 * np.sin(3 * ph) + .02 * lp(rng.standard_normal(len(t)), 4000))


def pad(m, d, v=1):
    t, f = tt(d + .8), hz(m)
    e = np.minimum(1, t / .5) * np.clip((d + .8 - t) / .8, 0, 1)
    return v * e * sum(np.sin(2 * np.pi * f * k * t * q + p) / k ** 1.7 for k in (1, 2, 3) for q, p in ((.9975, 0), (1.0025, 1.3)))


def bass(m, d, v=1):
    t, f = tt(d + .1), hz(m)
    return v * (np.sin(2 * np.pi * f * t) + .35 * np.sin(4 * np.pi * f * t)) * np.exp(-t * 1.6) * np.minimum(1, t / .008) * np.clip((d + .1 - t) / .08, 0, 1)


def shaker(v=1):
    t = tt(.07); return v * hp(rng.standard_normal(len(t)), 6000) * np.exp(-t * 60)
def kick(v=1):
    t = tt(.22); return v * np.sin(2 * np.pi * (48 * t + 5 * (1 - np.exp(-t * 28)))) * np.exp(-t * 16)
def snare(v=1):
    t = tt(.13); return v * (bp(rng.standard_normal(len(t)), 900, 5200) * np.exp(-t * 34) + .3 * np.sin(2 * np.pi * 190 * t) * np.exp(-t * 40))


INS = {"bell": bell, "pluck": pluck, "flute": flute}
MAJ, MIN = [0, 2, 4, 5, 7, 9, 11], [0, 2, 3, 5, 7, 8, 10]


def deg(key, sc, d, o=0):
    return key + 12 * (o + d // 7) + sc[d % 7]


# 主題：(音の度数, 拍)。None は休み。8 小節（32 拍 か 24 拍）
THEMES = {
    # 旅のテーマ（開幕・自宅・帰り道で同じ旋律を使う）
    "open": dict(bpm=112, key=62, sc=MAJ, ch=[0, 4, 5, 3, 0, 4, 3, 4], lead="flute", drum=1, arp=1,
                 mel=[(4, 1), (2, .5), (4, .5), (7, 2), (8, 1), (7, .5), (6, .5), (4, 2), (5, 1), (4, .5), (5, .5), (9, 1.5), (7, .5), (5, 1), (4, 1), (5, 2),
                      (4, 1), (2, .5), (4, .5), (7, 2), (8, 1), (9, 1), (11, 2), (10, 1), (9, .5), (7, .5), (5, 1), (7, 1), (8, 3), (None, 1)]),
    "walk": dict(bpm=96, key=65, sc=MAJ, ch=[0, 5, 3, 4, 0, 5, 1, 4], lead="bell", drum=.6, arp=1,
                 mel=[(4, 1), (5, .5), (4, .5), (2, 1), (None, 1), (4, 1), (5, .5), (7, .5), (9, 1), (None, 1), (7, 1), (5, .5), (4, .5), (5, 2), (4, 1), (2, 1), (1, 2),
                      (4, 1), (5, .5), (4, .5), (2, 1), (None, 1), (7, 1), (9, .5), (7, .5), (5, 2), (3, 1), (5, 1), (8, 1), (7, 1), (6, 1), (4, 1), (None, 2)]),
    "ride": dict(bpm=126, key=67, sc=MAJ, ch=[0, 0, 3, 3, 1, 4, 0, 4], lead="pluck", drum=1, arp=2,
                 mel=[(7, 1.5), (6, .5), (4, 1), (2, 1), (4, 3), (None, 1), (5, 1.5), (7, .5), (9, 1), (7, 1), (5, 3), (None, 1),
                      (8, 1.5), (7, .5), (5, 1), (3, 1), (6, 1.5), (5, .5), (4, 1), (1, 1), (2, 1), (4, 1), (7, 2), (6, 2), (None, 2)]),
    "ride2": dict(bpm=104, key=60, sc=MAJ, ch=[3, 4, 2, 5, 3, 4, 0, 0], lead="flute", drum=.8, arp=2,
                  mel=[(9, 2), (7, 1), (5, 1), (8, 2), (6, 1), (4, 1), (6, 2), (8, 1), (6, 1), (7, 3), (None, 1),
                       (9, 2), (10, 1), (9, 1), (8, 2), (11, 2), (9, 1), (7, 1), (4, 2), (None, 4)]),
    "city": dict(bpm=108, key=64, sc=MAJ, ch=[3, 2, 1, 4, 3, 2, 5, 4], lead="bell", drum=1.1, arp=1,
                 mel=[(9, .5), (7, .5), (5, 1), (None, .5), (7, .5), (9, 1), (8, .5), (6, .5), (4, 1), (None, 2), (8, .5), (5, .5), (3, 1), (None, .5), (5, .5), (8, 1), (6, 1), (7, 1), (8, 2),
                      (9, .5), (7, .5), (5, 1), (None, .5), (7, .5), (9, 1), (11, .5), (9, .5), (8, 1), (None, 2), (9, 1), (7, 1), (5, 1), (4, 1), (4, 1), (6, 1), (8, 2)]),
    "mine": dict(bpm=84, key=57, sc=MIN, ch=[0, 5, 3, 4, 0, 5, 6, 0], lead="pluck", drum=.45, arp=1,
                 mel=[(4, 1.5), (3, .5), (2, 1), (0, 1), (2, 3), (None, 1), (5, 1.5), (4, .5), (3, 1), (2, 1), (4, 3), (None, 1),
                      (7, 1.5), (6, .5), (4, 1), (2, 1), (5, 2), (4, 1), (2, 1), (3, 1), (1, 1), (-1, 2), (0, 3), (None, 1)]),
    "sea": dict(bpm=88, key=62, sc=MAJ, beats=3, ch=[0, 4, 5, 2, 3, 0, 3, 4], lead="flute", drum=.5, arp=1,
                mel=[(4, 2), (7, 1), (8, 2), (6, 1), (7, 2), (4, 1), (6, 3), (5, 2), (7, 1), (4, 2), (2, 1), (3, 1), (4, 1), (5, 1), (4, 3)]),
    "isle": dict(bpm=66, key=69, sc=MAJ, ch=[0, 3, 0, 4, 5, 3, 1, 4], lead="bell", drum=0, arp=.5,
                 mel=[(4, 2), (2, 2), (5, 3), (None, 1), (7, 2), (4, 2), (8, 3), (None, 1), (9, 2), (7, 2), (5, 2), (4, 2), (3, 2), (5, 2), (4, 3), (None, 1)]),
}
THEMES["sorry"] = dict(THEMES["mine"], bpm=72, key=60, lead="bell", drum=0, arp=.5)
THEMES["chase"] = dict(bpm=158, key=64, sc=MIN, ch=[0, 0, 5, 5, 3, 3, 4, 4], lead="pluck", drum=1.3, arp=2,
                       mel=[(7, .5), (7, .5), (None, .5), (7, .5), (9, 1), (7, 1), (4, .5), (4, .5), (None, .5), (4, .5), (5, 1), (4, 1), (9, .5), (9, .5), (None, .5), (9, .5), (11, 1), (9, 1), (7, 1), (5, 1), (4, 1), (2, 1),
                            (5, .5), (5, .5), (None, .5), (5, .5), (7, 1), (5, 1), (3, .5), (5, .5), (7, .5), (9, .5), (10, 2), (8, .5), (8, .5), (None, .5), (8, .5), (10, 1), (8, 1), (11, 1), (8, 1), (6, 1), (4, 1)])
THEMES["end"] = dict(THEMES["open"], bpm=92, lead="bell", drum=.6)
# CM：通販と、偽の広報（行進曲）
THEMES["shop"] = dict(THEMES["city"], bpm=150, key=67, drum=1.3, arp=2)
THEMES["march"] = dict(bpm=116, key=57, sc=MIN, ch=[0, 0, 3, 0, 5, 3, 4, 0], lead="flute", drum=1.6, arp=1,
                       mel=[(0, 1.5), (0, .5), (4, 2), (3, 1), (2, 1), (0, 2), (3, 1.5), (3, .5), (5, 2), (4, 3), (None, 1),
                            (7, 1.5), (7, .5), (5, 2), (5, 1), (4, 1), (3, 2), (4, 1), (3, 1), (2, 1), (1, 1), (0, 3), (None, 1)])
GAIN = {"open": 1.1, "isle": .95, "mine": 1.0}


def add(buf, i, x, pan=0.0):
    i = int(i)
    n = min(len(x), buf.shape[1] - i)
    if n > 0 and i >= 0:
        buf[0, i:i + n] += x[:n] * np.sqrt(.5 - pan / 2) * 1.414
        buf[1, i:i + n] += x[:n] * np.sqrt(.5 + pan / 2) * 1.414


def music(name, dur):
    T = THEMES[name]
    b = 60 / T["bpm"]
    nb = T.get("beats", 4)
    key, sc = T["key"], T["sc"]
    out = np.zeros((2, int((dur + 3) * SR)))
    bars = int(np.ceil(dur / (nb * b)))
    for i in range(bars):
        t0, r = i * nb * b, T["ch"][i % 8]
        tri = [deg(key - 12, sc, r + k) for k in (0, 2, 4)]
        rnd = i // 8  # 何回り目か：旋律と厚みを変える
        for k, m in enumerate(tri):
            add(out, t0 * SR, pad(m, nb * b, .030), (k - 1) * .5)
        root = deg(key - 24, sc, r)
        root += 12 if root < 36 else 0
        add(out, t0 * SR, bass(root, b * 1.4, .20))
        if nb == 4:
            add(out, (t0 + 2 * b) * SR, bass(root + (7 if i % 2 else 0), b * 1.2, .15))
        n = int(nb * 2 * min(T["arp"], 1)) if T["arp"] < 2 else nb * 4
        pat = [0, 1, 2, 1, 3, 2, 1, 2]
        for q in range(n):
            j = pat[q % 8]
            m = deg(key, sc, r + (0, 2, 4, 7)[j]) - (12 if T["arp"] == 2 else 0)
            add(out, (t0 + q * nb * b / n) * SR, pluck(m, .2, .045 * (1.2 if q % 4 == 0 else .85)), .45 if q % 2 else -.45)
        if T["drum"] and not (rnd == 0 and i < 2):
            d = T["drum"]
            for q in range(nb * 2):
                add(out, (t0 + q * b / 2 + (.012 if q % 2 else 0)) * SR, shaker(.030 * d * (1 if q % 2 else .6)), .3)
            for q in range(nb):
                if q % 2 == 0 and (nb == 4 or q == 0):
                    add(out, (t0 + q * b) * SR, kick(.20 * d))
                elif nb == 4 or q == 2:
                    add(out, (t0 + q * b) * SR, snare(.055 * d), -.1)
    # 旋律：1 回り目は前半を休み、3 回に 1 回は楽器を替える
    L, t0, k = T["mel"], 0.0, 0
    tot = sum(x[1] for x in L) * b
    while t0 < dur:
        ins = INS[T["lead"]] if k % 3 != 2 else INS[{"flute": "bell", "bell": "flute", "pluck": "bell"}[T["lead"]]]
        if k % 4 != 3:
            t = t0
            for d, n in L:
                if d is not None and t < dur:
                    add(out, t * SR, ins(deg(key, sc, d), n * b * .95, .085 if ins is not flute else .055), .08)
                t += n * b
        t0 += tot
        k += 1
    ir = rng.standard_normal((2, int(1.6 * SR))) * np.exp(-tt(1.6) * 4.2)
    ir = np.array([lp(x, 5200) for x in ir])
    wet = np.array([fftconvolve(out[c], ir[c])[:out.shape[1]] for c in (0, 1)])
    out = out + wet * .018
    return out[:, :int(dur * SR)] * GAIN.get(name, 1)


# ---- まわりの音 ----
def fade(x, a=.35, b=.35):
    n = x.shape[-1]
    e = np.minimum(1, np.arange(n) / (a * SR)) * np.minimum(1, (n - np.arange(n)) / (b * SR))
    return x * e


def train(v, dur, outside):
    """v：コマごとの速さ（m/s）"""
    n = int(dur * SR)
    vv = np.interp(np.arange(n) / SR, np.arange(len(v)) / 30, v)
    w = np.clip(vv / 30, 0, 1.4)
    lo = lp(rng.standard_normal(n), 130) * 5 + bp(rng.standard_normal(n), 180, 700) * (.5 if not outside else .9)
    x = lo * w * .10 + np.sin(2 * np.pi * np.cumsum(60 + 9 * vv) / SR) * w * .008
    s = np.cumsum(vv) / SR
    for k in range(int(s[-1] // 12.5) + 1):
        for o in (0, 2.3):  # 継ぎ目：台車の 2 軸
            i = np.searchsorted(s, k * 12.5 + o)
            if i < n - 4000:
                t = tt(.09)
                c = (np.sin(2 * np.pi * 92 * t) * np.exp(-t * 45) + .5 * bp(rng.standard_normal(len(t)), 500, 2200) * np.exp(-t * 80)) * .16 * min(1, w[i] + .2)
                x[i:i + len(c)] += c
    return fade(x)


def waves(dur, g=1):
    n = int(dur * SR)
    t = np.arange(n) / SR
    a = lp(rng.standard_normal(n), 900) * (.55 + .45 * np.sin(2 * np.pi * t / 6.3 + rng.random() * 6)) ** 2
    b = hp(lp(rng.standard_normal(n), 5000), 900) * np.clip(np.sin(2 * np.pi * t / 7.7 + rng.random() * 6), 0, 1) ** 2 * .35
    return fade((a + b) * .13 * g)


def engine(dur):
    t = tt(dur)
    return fade((np.sin(2 * np.pi * 38 * t) + .6 * np.sin(2 * np.pi * 57.2 * t) + .3 * np.sin(2 * np.pi * 76 * t)) * .035 * (1 + .25 * np.sin(2 * np.pi * 6.3 * t)))


def wind(dur, g=1):
    n = int(dur * SR)
    t = np.arange(n) / SR
    return fade(bp(rng.standard_normal(n), 250, 900) * (.6 + .4 * np.sin(2 * np.pi * t / 5.1)) * .07 * g)


def birds(dur, k=.25):
    x = np.zeros(int(dur * SR))
    for t0 in np.sort(rng.random(int(dur * k)) * max(dur - 1, .1)):
        f = 2600 + rng.random() * 1500
        for j in range(rng.integers(2, 5)):
            t = tt(.09)
            c = np.sin(2 * np.pi * (f * t + 260 * np.sin(np.pi * t / .09))) * np.sin(np.pi * t / .09) ** 2 * .018
            i = int((t0 + j * .14) * SR)
            if i + len(c) < len(x):
                x[i:i + len(c)] += c
    return x


def drips(dur):
    x = np.zeros(int(dur * SR))
    for t0 in rng.random(int(dur * .55)) * max(dur - 1, .1):
        t = tt(.5)
        c = np.sin(2 * np.pi * (900 + rng.random() * 700) * t * (1 + .5 * np.exp(-t * 60))) * np.exp(-t * 16) * .03
        x[int(t0 * SR):int(t0 * SR) + len(c)] += c[:len(x) - int(t0 * SR)]
    return x + lp(rng.standard_normal(len(x)), 160) * .05


def steps(t0, t1, dur, hard=1):
    x = np.zeros(int(dur * SR))
    t = t0
    while t < min(t1, dur - .2):
        for o, g in ((0, 1), (.21, .8)):
            q = tt(.08)
            c = (lp(rng.standard_normal(len(q)), 1500 if hard else 700) * np.exp(-q * 55)) * .11 * g
            i = int((t + o) * SR)
            x[i:i + len(c)] += c[:max(0, len(x) - i)]
        t += .52
    return x


def horn(fs, d, g):
    t = tt(d)
    e = np.minimum(1, t / .06) * np.clip((d - t) / .25, 0, 1)
    return lp(sum(np.sign(np.sin(2 * np.pi * f * t)) * .5 + np.sin(2 * np.pi * f * t) for f in fs), 1300) * e * g


def chime(ms, g=.10, step=.16):
    x = np.zeros(int((len(ms) * step + 2) * SR))
    for i, m in enumerate(ms):
        c = bell(m, .5, g)
        x[int(i * step * SR):int(i * step * SR) + len(c)] += c
    return x


# ---- 笑いの効果音（再放送版。台詞の飾り se=） ----
def se(k):
    n = lambda d: rng.standard_normal(int(d * SR))
    if k == "don":  # どどん
        t = tt(.9)
        d = np.sin(2 * np.pi * (52 * t + 6 * (1 - np.exp(-t * 22)))) * np.exp(-t * 6) + .25 * lp(n(.9), 900) * np.exp(-t * 26)
        x = np.zeros(int(1.1 * SR)); x[:len(t)] += d * .55; i = int(.13 * SR); x[i:i + len(t)] += d[:len(x) - i]
        return x * .42
    if k == "gan":  # がーん（下がる和音）
        t = tt(1.3)
        return lp(sum(np.sign(np.sin(2 * np.pi * f * (t - .05 * t * t))) for f in (196, 233, 277)), 1500) * np.exp(-t * 2.4) * np.minimum(1, t / .01) * .075
    if k == "tukkomi":  # はたく音
        t = tt(.22)
        return (hp(n(.22), 1500) * np.exp(-t * 70) + bp(n(.22), 400, 1500) * np.exp(-t * 38) * 1.3) * .30
    if k == "tin":  # ちーん
        t = tt(1.6)
        return sum(np.sin(2 * np.pi * 1180 * q * t) * np.exp(-t * (2.2 + q)) * g for q, g in ((1, 1), (2.76, .45), (5.4, .2))) * .11
    if k == "pon":
        t = tt(.35)
        return np.sin(2 * np.pi * (420 * t + 26 * (1 - np.exp(-t * 30)))) * np.exp(-t * 13) * .24
    if k == "pinpon":
        return chime([83, 79, 83, 79], .12, .11)
    if k == "chime":
        return chime([72, 76, 79, 84], .11, .2)
    if k in ("beep", "beep2"):
        t = tt(.9 if k == "beep" else .55)
        return (np.sin(2 * np.pi * 1000 * t) if k == "beep" else lp(np.sign(np.sin(2 * np.pi * 150 * t)), 1200)) * np.clip((t[-1] - t) / .02, 0, 1) * .10
    if k == "moo":  # 牛
        t = tt(1.2)
        f = 130 + 45 * np.sin(np.pi * np.minimum(1, t / 1.0)) ** .7
        return bp(np.sign(np.sin(2 * np.pi * np.cumsum(f) / SR)), 180, 900) * np.sin(np.pi * t / 1.2) ** .5 * .22
    if k == "boyon":
        t = tt(.75)
        f = 190 + 120 * np.sin(2 * np.pi * 9 * t) * np.exp(-t * 3) + 90 * t
        return np.sin(2 * np.pi * np.cumsum(f) / SR) * np.exp(-t * 4.2) * .30
    if k == "kane":  # 銅鑼
        t = tt(3.0)
        return sum(np.sin(2 * np.pi * 92 * q * t + q) * np.exp(-t * (.9 + .35 * q)) / (1 + .25 * i) for i, q in enumerate((1, 1.52, 2.13, 2.71, 3.6, 4.9, 6.3, 8.1))) * np.minimum(1, t / .02) * .085
    if k == "laugh":  # 録音ふうの笑い（合成）
        x = np.zeros(int(1.9 * SR))
        for _ in range(9):
            f, r, s = 150 + 190 * rng.random(), 5 + 1.6 * rng.random(), .25 * rng.random()
            t = tt(1.5)
            v = np.sign(np.sin(2 * np.pi * f * (1 - .06 * t) * t)) + .5 * n(1.5)
            v = (bp(v, 650, 1150) + .5 * bp(v, 1500, 2600)) * np.clip(np.sin(2 * np.pi * r * t), 0, 1) ** .7 * np.exp(-t * 1.5)
            add1(x, s, v * .055)
        return x
    if k == "clap":
        x = np.zeros(int(1.9 * SR))
        for t0 in np.sort(rng.random(150)) * 1.5:
            t = tt(.05)
            add1(x, t0, bp(n(.05), 900, 2600 + 900 * rng.random()) * np.exp(-t * 90) * .10 * (1 - t0 / 2))
        return x
    if k == "doka":
        t = tt(2.4)
        x = lp(n(2.4), 420) * np.exp(-t * 2.2) * 1.5 + lp(n(2.4), 3500) * np.exp(-t * 9) + np.sin(2 * np.pi * (34 * t + 9 * (1 - np.exp(-t * 9)))) * np.exp(-t * 2.6)
        return np.tanh(x * 1.6) * .42
    if k == "horn":
        return horn((311, 370, 466), 1.1, .05)
    if k == "keiho":
        t = tt(1.4)
        return lp(np.sign(np.sin(2 * np.pi * np.where((t * 5).astype(int) % 2, 880, 660) * t)), 2600) * np.clip((1.4 - t) / .1, 0, 1) * .055
    if k == "taiko":
        x = np.zeros(int(1.6 * SR))
        t = tt(.7)
        for t0, g in ((0, 1), (.32, .7), (.48, .7), (.64, 1)):
            add1(x, t0, (np.sin(2 * np.pi * (74 * t + 5 * (1 - np.exp(-t * 26)))) * np.exp(-t * 8) + .2 * lp(n(.7), 1600) * np.exp(-t * 50)) * .36 * g)
        return x
    if k == "gavel":
        x = np.zeros(int(.8 * SR))
        t = tt(.2)
        for t0 in (0, .2):
            add1(x, t0, (np.sin(2 * np.pi * 410 * t) + .5 * np.sin(2 * np.pi * 1030 * t) + .5 * bp(n(.2), 800, 3000)) * np.exp(-t * 38) * .30)
        return x
    if k == "hyu":  # 落ちていく笛
        t = tt(1.3)
        return np.sin(2 * np.pi * np.cumsum(1900 - 1150 * t / 1.3 + 14 * np.sin(2 * np.pi * 7 * t)) / SR) * np.minimum(1, t / .05) * np.clip((1.3 - t) / .1, 0, 1) * .08
    if k == "kira":
        return chime([96, 91, 98, 103, 108], .05, .06)
    if k == "drum":  # ドラムロール
        x = np.zeros(int(1.7 * SR))
        for i in range(34):
            add1(x, i * .034, snare(.05 + .10 * i / 34))
        add1(x, 1.2, kick(.6)); add1(x, 1.2, hp(n(.5), 4000) * np.exp(-tt(.5) * 9) * .12)
        return x
    if k in ("fanfare", "jingle", "jingle2"):
        x = np.zeros(int(2.6 * SR))
        for t0, m, d in {"fanfare": ((0, 67, .10), (.12, 67, .10), (.24, 67, .10), (.36, 72, .5), (.36, 76, .5), (.36, 79, .5)),
                         "jingle": ((0, 72, .1), (.11, 76, .1), (.22, 79, .1), (.33, 84, .5), (.33, 88, .5)),
                         "jingle2": ((0, 84, .1), (.13, 79, .1), (.26, 81, .1), (.39, 77, .1), (.52, 84, .5))}[k]:
            add1(x, t0, horn((hz(m),), d + .2, .045) if k == "fanfare" else bell(m, d, .13) + 0)
        return x
    raise KeyError(k)


def add1(x, t0, y):
    i = int(t0 * SR)
    y = y[:len(x) - i]
    x[i:i + len(y)] += y


def giant(x):
    """巨大な人の声：低い所を足して、街にひびかせる"""
    y = np.zeros(len(x) + int(1.2 * SR))
    y[:len(x)] += x + 1.1 * lp(x, 420)
    for d, g in ((.13, .42), (.29, .30), (.47, .20), (.70, .13)):
        add1(y, d, lp(x, 1700) * g)
    return np.tanh(y * 1.2)


INSIDE = {"a3", "a6", "c2", "c4", "c5", "e2"}
# カットごとの音：(種類, 引数)。無いカットは場面の既定
AMB = {"op3": "wood", "title": "city", "h": "home", "a1": "home", "a2": "home", "b1": "city", "b2": "city", "b3": "city", "b4": "city", "b5": "city", "b6": "wood", "b7": "wood", "b8": "wood",
       "d1": "snow", "d2": "snow", "d3": "cave", "d4": "cave", "d5": "cave", "d6": "cave", "d7": "snow", "e3": "shore", "e4": "shore", "e5": "city", "f1": "shore", "f2": "shore",
       "g": "shore", "i3": "home", "i4": "home"}


if SCRIPT == "rerun":
    INSIDE = {"a6", "e2", "c4", "c5"}
    AMB = {"title": "city", "a1": "home", "a2": "home", "b1": "city", "b2": "city", "b3": "city", "b4": "city", "b5": "wood", "b6": "wood", "b7": "wood", "m1": "city", "m2": "city", "m3": "city", "m4": "city",
           "e5": "city", "e3": "shore", "e4": "shore", "d1": "snow", "d2": "snow", "d7": "snow", "d4": "cave", "d5": "cave", "d6": "cave", "f1": "shore", "f2": "shore", "f2b": "shore",
           "z1": "home", "z2": "shore", "h": "home", "g": "shore", "i3": "home", "i4": "home"}


# 絵だけのカットの音（saisai）：(秒, 効果音)
CARD = {"bom": [(0, "doka"), (1.5, "pinpon")], "y4": [(2.55, "fanfare"), (2.55, "clap")], "y5": [(.25, "gan")], "y1": [(.12, "don")], "cm3": [(0, "kane")]}


def main():
    plan = json.load(open(RUN + "/plan.json", encoding="utf8"))
    total = plan[-1]["t"] + plan[-1]["dur"]
    N = int(total * SR) + 1
    vo, mu, fx = np.zeros((2, N)), np.zeros((2, N)), np.zeros((2, N))
    conf = {c["id"]: (s, c) for s in SCENES for c in s["shots"]}
    # 人力の効果音：本人の声を使い回す
    hand = {}
    for l in (l for sh in plan for l in sh["lines"] if l["who"] == "e"):
        for k, s in (("e_don", "ドン"), ("e_tin", "チーン")):
            if l["text"].startswith(s):
                hand[k] = np.load(f"{RUN}/voice/{l['key']}.npy").astype("f8")
    for sh in plan:
        for l in sh["lines"]:
            x = np.load(f"{RUN}/voice/{l['key']}.npy").astype("f8")
            pg = l["opt"].get("pages")
            add(vo, (sh["t"] + l["t"]) * SR, giant(x) if pg and "vx" in pg[0][2] else x, {"n": -.14, "k": .14}.get(l["who"], 0))
        i, d, at = sh["id"], sh["dur"], sh["t"] * SR
        s, c = conf[i]
        for l in expand(sh["lines"]):
            o = l.get("opt", {})
            if "se" in o:
                x = hand[o["se"]] if o["se"] in hand else se(o["se"]) * 1.5
                add(fx, at + max(0, l["t"] - (.05 if o["se"] != "tin" else 0)) * SR, x)
        for t0, q in CARD.get(i, []) if SCRIPT == "saisai" else []:
            add(fx, at + t0 * SR, se(q) * 1.6)
        if c["make"] is None:
            continue
        k = c["amb"] if "amb" in c else AMB.get(i) or AMB.get(i[0]) if i != "op1" and i != "op2" and i != "ed" else None
        tele = RUN + f"/clips/{i}.json"
        v = [x["v"] or 0 for x in json.load(open(tele))] if os.path.exists(tele) else [25] * int(d * 30)
        if k in ("ferry", "train", "train_in"):
            add(fx, at, waves(d, .8) + engine(d) * .7 if k == "ferry" else train(v, d, k == "train") + (wind(d, .8) if k == "train" else 0))
        elif "amb" in c and k not in ("home", "wood", "city", "snow", "cave", "shore"):
            raise KeyError(k)
        elif "amb" not in c and i[0] in "f" and i not in ("f1", "f2", "f2b") or i in ("op2", "i1", "i2"):
            add(fx, at, waves(d, .8) + engine(d) * (1.3 if i in ("f4", "f5") else .7))
        elif "amb" not in c and i[0] in "ace" and i not in ("a1", "a2", "e3", "e4", "e5") or "amb" not in c and i in ("op1", "ed"):
            add(fx, at, train(v, d, i not in INSIDE) + (0 if i in INSIDE else wind(d, .8)))
        elif k == "home":
            add(fx, at, birds(d) + wind(d, .4))
        elif k == "wood":
            add(fx, at, birds(d, .5) + wind(d, .6))
        elif k == "city":
            add(fx, at, fade(lp(rng.standard_normal(int(d * SR)), 260) * .10) + wind(d, .2))
        elif k == "snow":
            add(fx, at, wind(d, 1.6))
        elif k == "cave":
            add(fx, at, drips(d))
        elif k == "shore":
            add(fx, at, waves(d))
        if SCRIPT == "saisai":  # 足音などは、カットの名前が前の版とちがうので付けない
            if sh is next(p for p in plan if p["scene"] == sh["scene"]) and s["chapter"]:
                add(fx, at + .1 * SR, chime([69, 74, 78], .06, .11))
            continue
        if i in (("h4", "b4", "b5") if SCRIPT == "script" else ("h4", "m1", "b5")):
            add(fx, at, steps(0, d, d, i != "h4"))
        if i in ("f2", "f5"):
            add(fx, at, steps(0, d, d) * .8)
        if i in ("d3", "d6") or i == "d5" and SCRIPT == "script":
            add(fx, at, steps(.3, d, d, 0) * .8)
        if i in ("a2", "m4"):
            add(fx, at, np.r_[np.zeros(int(.2 * SR)), chime([74, 78, 81, 86], .07)])
            add(fx, at + 1.8 * SR, horn((311, 370, 466), 1.0, .020))
            n = int(9 * SR)  # 入ってきて、止まる
            e = np.clip(np.arange(n) / SR / 3, 0, 1) * np.clip((9 - np.arange(n) / SR) / 4, 0, 1)
            add(fx, at, (lp(rng.standard_normal(n), 200) * .35 + bp(rng.standard_normal(n), 1800, 3200) * .02) * e)
        if i == "op1":
            add(fx, at + .1 * SR, horn((311, 370, 466), .8, .014))
        if i in ("f3", "i2"):
            add(fx, at + .15 * SR, horn((98, 147), 2.2, .05))
        if i in ("c4", "f4") and SCRIPT == "script":
            add(fx, at + .1 * SR, chime([79, 84], .06))
        if sh is next(p for p in plan if p["scene"] == sh["scene"]) and s["chapter"]:
            add(fx, at + .1 * SR, chime([69, 74, 78], .06, .11))
    Q = [(s, [p for p in plan if p["scene"] == s["id"]]) for s in SCENES if s["bgm"] != "none"]
    span = [(q[0]["t"], q[-1]["t"] + q[-1]["dur"]) for _, q in Q]
    with ProcessPoolExecutor(4) as ex:
        X = list(ex.map(music, [s["bgm"] for s, _ in Q], [b - a for a, b in span]))
    for (s, _), (t0, t1), x in zip(Q, span, X):
        x = fade(x * (.040 / np.sqrt((x ** 2).mean())), .5, 3.5 if s["id"] == "back" else 1.2)
        add(mu, t0 * SR, x[0], -1); add(mu, t0 * SR, x[1], 1)
    if plan[-1]["id"] == "zz":  # 放送事故：しゃべっている途中で、全部切れる
        i = int(plan[-1]["t"] * SR)
        for x in (vo, mu, fx):
            x[:, i:] = 0
        t = tt(.5)
        add(fx, i, (np.sin(2 * np.pi * np.cumsum(2400 * np.exp(-t * 12)) / SR) * np.exp(-t * 9) * .25 + hp(rng.standard_normal(len(t)), 2500) * np.exp(-t * 40) * .3))
    # 声の間は、BGM とまわりの音を下げる
    e = np.abs(vo).max(0)
    k = SR // 100
    e = e[:len(e) // k * k].reshape(-1, k).max(1) > .02
    g, y = np.ones(len(e)), 1.0
    for j in range(len(e)):
        on = e[j:j + 12].any()
        y += ((.50 if on else 1.0) - y) * (.18 if on else .035)
        g[j] = y
    g = np.interp(np.arange(N), np.arange(len(g)) * k, g)
    m = vo * 1.0 + mu * 1.05 * g + fx * .75 * (.35 + .65 * g)
    pk = np.abs(m).max()
    m = np.tanh(m * 1.15) / 1.15
    m *= .89 / max(np.abs(m).max(), 1e-9)
    w = wave.open(RUN + "/mix.wav", "w")
    w.setnchannels(2); w.setsampwidth(2); w.setframerate(SR)
    w.writeframes((m.T * 32767).astype("<i2").tobytes())
    r = lambda x: 20 * np.log10(np.sqrt((x ** 2).mean()) + 1e-9)
    print(f"音 {total / 60:.2f} 分　最大 {pk:.2f}　実効値 声 {r(vo):.1f} / BGM {r(mu * g):.1f} / 効果音 {r(fx):.1f} dB")


if __name__ == "__main__":
    main()
