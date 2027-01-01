"""vol.2（月の前日譚）の舞台。色は黒い空・白い砂・朱の 3 色が中心。書き方は sets.py と同じ。

    from scenes import sets, sets2   （読みこむと、舞台が sets.SETS に足される）
"""
import math

import numpy as np

from cinema import anim, fx, shapes
from cinema.look import card
from cinema.stage import Geo, Picture
from scenes.sets import CONC, CONC2, INK, VERMILION, WHITE, geo, scene, ship

SAND = (0.8, 0.79, 0.76)
RED = (0.9, 0.1, 0.07)
MOON = dict(sky=(0.0, 0.0, 0.01), fog=(0.0, 0.0, 0.01), density=0.0004, shadow_col=(0.03, 0.03, 0.05), key_col=(1.0, 0.99, 0.96),
            fill_col=(0.5, 0.5, 0.62), rim_col=(0.6, 0.6, 0.7), amb="deep")
SUN = (-0.5, 0.5, -0.6)


def ground(g, size=3000, col=SAND, step=0):
    g.box(-size, size, -1, 0, -size, size, col)
    if step:
        g.grid(-200, 200, -200, 200, step, 0.12, (0.45, 0.45, 0.45))


def gaia(st, pos, r, spin=0.3):
    st.render.SUN = anim.unit((-0.7, 0.35, -0.5))
    fx.Planet(st, pos, r, spin=spin)


@scene("moon", sun=SUN, **MOON)
def moon(st):
    """月：白い砂漠に、同じ形の折れた塔が地平線まで並ぶ。空にガイア。"""
    g = geo(st, "moon", shade=(0.1, 0.1, 0.14), side=(0.42, 0.42, 0.48))
    ground(g)
    for k in range(12, 0, -1):
        g.disc((0, 0), 2 + k * 2.2, INK if k % 2 else SAND, y=0.02 + 0.004 * (13 - k))
    r = np.random.default_rng(21)
    for i in range(-7, 8):
        for j in range(12):
            x, z = i * 46 + (j % 2) * 23, 70 + j * 52
            h, t = r.uniform(26, 120), r.uniform(-9, 9)
            g.bar((x, 0, z), (x + t, h, z + r.uniform(-5, 5)), 11, CONC2 if (i + j) % 3 else CONC)
            if (i * 5 + j) % 11 == 0:
                g.box(x - 1.5, x + 1.5, 8, 11, z - 6.2, z - 5.6, RED, glow=True)
    g.done()
    fx.Stars(st, n=2000, seed=31)
    gaia(st, (420, 520, 2600), 260)


@scene("yard", sun=(0.55, 0.5, -0.55), **MOON)
def yard(st):
    """解体場：船の肋骨だけが並ぶ長い回廊と、同じ形のクレーン。"""
    sun = (0.55, 0.5, -0.55)
    g = geo(st, "yard", shade=(0.1, 0.09, 0.13), side=(0.44, 0.4, 0.44))
    ground(g)
    for k in range(26):
        g.ring((0, 2, -20 + k * 15), 30, 3, 2.4, VERMILION if k % 5 == 2 else CONC, n=56, axis=(0, 0, 1), a0=-4, a1=184)
    for s in (-1, 1):
        for k in range(9):
            x, z = s * 78, 10 + k * 52
            g.box(x - 3, x + 3, 0, 96, z - 3, z + 3, INK if k % 2 else WHITE)
            g.box(min(x, x - s * 62), max(x, x - s * 62), 92, 97, z - 2, z + 2, (0.93, 0.7, 0.12))
            g.bar((x - s * 56, 92, z), (x - s * 56, 58 - (k % 3) * 9, z), 0.5, INK)
            g.box(x - s * 56 - 4, x - s * 56 + 4, 50 - (k % 3) * 9, 58 - (k % 3) * 9, z - 4, z + 4, CONC2)
    r = np.random.default_rng(5)
    for k in range(70):                                   # 仕分けた鉄の山（大きさごとに積んである）
        s, w = r.choice([-1, 1]), r.choice([2, 3, 4])
        x, z = s * r.uniform(14, 24), 8 + k * 4
        for h in range(int(r.integers(1, 5))):
            g.box(x - w / 2, x + w / 2, h * w * 0.5, h * w * 0.5 + w * 0.46, z - w / 2, z + w / 2, [CONC, CONC2, INK, VERMILION][k % 4])
    g.done()
    fx.Stars(st, n=1500, seed=12)
    st.render.SUN = anim.unit(sun)


def _burst(st, tag, items):
    """(時刻, x, y, z, 大きさ) の所で、朱と白の円がはじける。"""
    disc, ring = fx.Sprites(st, "disc", blend="alpha", order=33), fx.Sprites(st, "ring", order=34)
    disc.tag = ring.tag = tag

    def f(t, pts, lines):
        for t0, x, y, z, s in items:
            a = t - t0
            if 0 <= a < 0.45:
                pts.append(((x, y, z), s * (0.6 + a), (1.0, 0.95, 0.85, 1.0) if a < 0.13 else (0.93, 0.14, 0.08, 1.0)))

    def q(t, pts, lines):
        for t0, x, y, z, s in items:
            a = t - t0
            if 0 <= a < 1.0:
                pts.append(((x, y, z), s * (1 + a * 4), (1.0, 0.6, 0.4, 1 - a)))
    disc.add(fx.Func(f))
    ring.add(fx.Func(q))


@scene("forty", sun=(-0.7, 0.45, -0.55), floor=None, sky=(0.0, 0.0, 0.01), amb="deep")
def forty(st):
    """四十隻の黒い艦が輪になって、白い一隻を囲む。時刻 4 から互いにぶつかっていく。"""
    sun = (-0.7, 0.45, -0.55)
    st.render.SUN = anim.unit(sun)
    fx.Stars(st, n=2200, seed=40)
    fx.Planet(st, (-1500, -7700, 7000), 7000, spin=0.2)
    black, white_ = shapes.kurogane_cruiser().voxels(), shapes.luna_cruiser().voxels()
    items = []
    for k in range(40):
        a, ly = math.radians(k * 18), (k // 20) * 90 - 45
        R0 = 330 if k < 20 else 270
        s = ship(st, black, size=1.0, sun=sun)
        s.tag = "last" if k == 0 else "ring"
        p = np.array([R0 * math.cos(a), ly, R0 * math.sin(a)])
        t0 = 4 + (k * 7 % 20) * 0.14
        face = anim.look_basis(-p + [0, ly, 0]).T

        def mo(t, p=p, t0=t0, face=face, k=k):
            u = 0.0 if k == 0 else min(max(t - t0 + 1.0, 0), 1.3)
            side = np.array([-p[2], 0, p[0]]) / 330 * (1 if k % 2 else -1)
            return p + side * 46 * u * u, face @ anim.axis_angle((0, 0, 1), 60 * u * (1 if k % 2 else -1))
        s.motion = mo
        if k:
            q = mo(t0 + 0.2)[0]
            items.append((t0, *q, 46 + (k * 13) % 30))
    _burst(st, "burst", items)
    w = ship(st, white_, size=1.7, sun=sun)
    w.motion = lambda t: ((-130 + 42 * t, 0, 0), anim.look_basis((1, 0, 0)).T)


@scene("rise", sun=SUN, **MOON)
def rise(st):
    """黒鉄艦隊：砂漠に並んだ黒い艦が、時刻 2 からいっせいに浮く。"""
    g = geo(st, "rise", shade=(0.1, 0.1, 0.14), side=(0.4, 0.4, 0.46))
    ground(g, step=25)
    for k in range(30):
        x = -900 + k * 62
        g.box(x, x + 22, 0, 60 + (k * 37) % 150, 900, 930, CONC2)
    g.box(-9, 9, 0, 3.4, -34, -22, WHITE)                  # 見送る台
    g.box(-9, 9, 0, 1.7, -37, -34, WHITE)
    g.done()
    fx.Stars(st, n=2000, seed=8)
    gaia(st, (-600, 760, 2800), 330)
    st.render.SUN = anim.unit(SUN)
    up = lambda t, d: 5 * max(0.0, t - 2 - d) ** 2  # noqa: E731
    cru, flag = shapes.kurogane_cruiser().voxels(), shapes.kurogane_flagship().voxels()
    beam, glow = fx.Sprites(st, "beam", order=30), fx.Sprites(st, "glow", order=31)
    spots = [(0, 150, 1.9, 0.0, flag)] + [(s * (95 + 74 * j), 150 + 95 * i + 30 * j, 1.1, 0.3 + 0.12 * (i + j), cru) for s in (-1, 1) for i in range(3) for j in range(3)]
    for x, z, size, d, v in spots:
        s = ship(st, v, size=size, sun=SUN)
        y0 = 7 * size
        s.motion = lambda t, x=x, z=z, d=d, y0=y0: ((x, y0 + up(t, d), z), anim.yaw_pitch_roll(180))
        for q in (-1, 1):
            beam.add(fx.Beam(lambda t, x=x + q * 7 * size, z=z, d=d, y0=y0, w=size: ((x, y0 + up(t, d), z), (x, max(0.5, y0 + up(t, d) - 46 * w), z), 7 * w, (1.0, 0.35, 0.18, 1.0)) if t > 1.6 + d else None))
        glow.add(fx.Glow(lambda t, x=x, z=z, d=d, y0=y0: (x, y0 + up(t, d), z) if t > 1.6 + d else None, 60 * size, (1.0, 0.3, 0.15, 0.7)))


@scene("volley", sun=(0.4, 0.6, -0.6), **{**MOON, "amb": "alarm"})
def volley(st):
    """議場：柱の輪の中の四つの砲塔へ、朱の線が降ってくる。"""
    g = geo(st, "volley", shade=(0.1, 0.09, 0.14), side=(0.44, 0.4, 0.46))
    ground(g, col=(0.62, 0.6, 0.6))
    for k in range(10, 0, -1):
        g.disc((0, 0), k * 5, INK if k % 2 else (0.7, 0.68, 0.66), y=0.02 + 0.004 * (11 - k))
    for k in range(36):
        a = math.radians(k * 10)
        if 250 < k * 10 < 290:
            continue
        g.box(64 * math.cos(a) - 2, 64 * math.cos(a) + 2, 0, 52, 64 * math.sin(a) - 2, 64 * math.sin(a) + 2, WHITE)
    g.ring((0, 54, 0), 64, 6, 4, WHITE, n=90)
    for x in (-1, 1):
        for z in (-1, 1):
            g.column((x * 22, 0, z * 22), 4, 5, INK, n=24)
            g.box(x * 22 - 2.5, x * 22 + 2.5, 5, 9, z * 22 - 2.5, z * 22 + 2.5, VERMILION)
            g.bar((x * 22, 8, z * 22), (x * 22 - 9, 18, z * 22 + 5), 1.2, INK)
    g.done()
    fx.Stars(st, n=1500, seed=17)
    st.render.SUN = anim.unit((0.4, 0.6, -0.6))
    r = np.random.default_rng(6)
    M = [(k * 0.09, r.uniform(-130, 130), r.uniform(60, 130), r.uniform(-60, 160), 22 * r.choice([-1, 1]), 22 * r.choice([-1, 1])) for k in range(70)]
    rain, las = fx.Sprites(st, "beam", order=30), fx.Sprites(st, "beam", order=31)
    rain.tag = las.tag = "rain"
    d = anim.unit((0.55, -0.6, -0.3))

    def fall(t, pts, lines):
        for t0, x, y, z, gx, gz in M:                     # t0 に (x, y, z) で落とされる
            a = t0 - t
            if 0 < a < 3:
                h = np.array([x, y, z]) - d * a * 130
                lines.append(("line", h - d * 26, h, 1.5, (1.0, 0.3, 0.16, 0.95)))

    def shot(t, pts, lines):
        for t0, x, y, z, gx, gz in M:
            if 0 <= t - t0 < 0.12:
                lines.append(("line", np.array([gx - 9, 18, gz + 5.0]), np.array([x, y, z]), 1.0, (0.7, 0.95, 1.0, 1.0)))
    rain.add(fx.Func(fall))
    las.add(fx.Func(shot))
    _burst(st, "rain", [(m[0], m[1], m[2], m[3], 16) for m in M])


@scene("quay", sun=(-0.13, 0.5, 0.85), **{**MOON, "density": 0.0016, "amb": "wind"})
def quay(st):
    """廃港：同じ大きさの箱が壁のように積まれた谷。箱には N の字。奥に低い太陽。"""
    g = geo(st, "quay", shade=(0.05, 0.05, 0.08), side=(0.3, 0.3, 0.36), floor=0.0)
    ground(g, col=(0.7, 0.69, 0.67))
    g.boxes([(0, 0.02, 60)], (0.5, 0.03, 400), RED, glow=True)
    r = np.random.default_rng(9)
    for s in (-1, 1):
        j, k = np.meshgrid(np.arange(0, 9), np.arange(-6, 30))
        j, k = j.ravel(), k.ravel()
        keep = j < 5 + (k * 5 % 4)
        j, k = j[keep], k[keep]
        g.boxes(np.stack([s * (17 + r.uniform(-0.8, 0.8, len(j))), j * 6.2 + 3, k * 9.0], 1), (10, 5.9, 8.6),
                np.where((r.random(len(j)) < 0.12)[:, None], VERMILION, np.where((r.random(len(j)) < 0.5)[:, None], CONC, CONC2)))
    g.done()
    fx.Stars(st, n=1500, seed=14)
    s = Geo(st)
    s.disc((0, 0), 120, (1.0, 0.98, 0.94), n=100, y=0)
    s.done().motion = lambda t: ((-90, 120, 1900), anim.axis_angle((1, 0, 0), -90))
    a = card("N", (30, 30, 34), (220, 218, 210), size=560, face="gothic")
    a = np.dstack([a, np.full(a.shape[:2], 255, np.uint8)])
    for z in (18, 54, 90):
        for q in (-1, 1):
            Picture(st, a, (q * 11.0, 9.2, z), 8.4, yaw=-90 * q)


@scene("rally", sun=(0.35, 0.75, -0.55), **{**MOON, "density": 0.0009, "amb": "room"})
def rally(st):
    """建国の広場：大階段の上の演壇、垂れ幕、格子に並んだ人（箱）。"""
    g = geo(st, "rally", shade=(0.1, 0.07, 0.1), side=(0.46, 0.38, 0.42))
    ground(g, col=(0.72, 0.7, 0.68))
    g.boxes([(0, 0.03, -90)], (9, 0.04, 200), RED, glow=True)
    g.stairs((0, 0, 10), 50, 110, 0.34, 0.7, CONC2)
    g.box(-55, 55, 0, 17, 45, 80, CONC2)
    g.box(-1.0, 1.0, 17, 18.05, 46.2, 46.9, INK)
    for k in range(-5, 6):
        x = k * 22
        g.box(x - 6, x + 6, 20, 130, 84, 85, RED if k % 2 == 0 else INK)
        g.box(x - 8.4, x - 7.2, 0, 140, 84, 86, WHITE)
        if k % 2 == 0:
            g.box(x - 3, x + 3, 84, 90, 83.6, 84, WHITE)
    i, k = np.meshgrid(np.arange(-46, 47), np.arange(0, 70))
    c = np.stack([i.ravel() * 2.3, np.full(i.size, 0.8), -6 - k.ravel() * 2.6], 1)
    c = c[np.abs(c[:, 0]) > 6]
    g.boxes(c, (0.55, 1.6, 0.4), INK, cast=False)
    g.boxes(c + [0, 0.98, 0], (0.3, 0.34, 0.3), WHITE, cast=False)
    g.done()
    fx.Stars(st, n=1200, seed=3)


@scene("bones", sun=(-0.65, 0.4, -0.55), floor=0.0, sky=(0.0, 0.0, 0.01), shadow_col=(0.03, 0.02, 0.04), key_col=(1.0, 0.98, 0.95),
       fill_col=(0.45, 0.46, 0.62), rim_col=(0.9, 0.25, 0.18), amb="deep")
def bones(st):
    """旗艦の甲板の先に、骨だけのアマツとガイア。溶接の火花がゆっくり光る。"""
    sun = (-0.65, 0.4, -0.55)
    d = geo(st, "bones", shade=(0.05, 0.05, 0.08), side=(0.26, 0.22, 0.26))
    d.box(-16, 16, -1, 0, -60, 24, (0.13, 0.12, 0.14))
    d.boxes([(0, 0.02, -18)], (1.2, 0.03, 84), RED, glow=True)
    for s in (-1, 1):
        d.box(s * 15.6, s * 16, 0, 0.9, -60, 24, INK)
    d.box(-16, 16, 0, 0.5, 23.6, 24, INK)
    d.done()
    st.render.SUN = anim.unit(sun)
    fx.Stars(st, n=2400, seed=80)
    fx.Planet(st, (900, -7900, 5200), 7000, spin=0.2)
    B = anim.look_basis((1, 0.1, 0.35))
    g = Geo(st, sun=sun, shade=(0.07, 0.07, 0.12), side=(0.4, 0.4, 0.48))
    L, R = 1500, 290
    for k in range(25):
        z = (k / 24 - 0.5) * L
        g.ring(B[2] * z, R, 9, 9, VERMILION if k % 6 == 0 else WHITE, n=60, axis=B[2], a1=360 if k < 15 else 360 - (k - 14) * 27)
    r = np.random.default_rng(11)
    for a in range(24):
        th = math.radians(a * 15)
        e = B[0] * math.cos(th) + B[1] * math.sin(th)
        g.bar(e * R - B[2] * L * 0.5, e * R + B[2] * L * (0.5 if a % 3 == 0 else r.uniform(-0.1, 0.4)), 7, CONC2)
        for j in range(8):                                # はり終えた外板（手前の端から）
            if r.random() < 0.8 - 0.13 * j:
                t = np.cross(B[2], e)
                g.boxes(e * (R + 6) + B[2] * ((j + 0.5) / 24 - 0.5) * L, (72, 4, L / 24 * 0.9), (0.9, 0.9, 0.88), R=np.stack([t, e, B[2]], 1))
    o = g.done()
    o.origin = np.array([0, 330.0, 2100])
    gl = fx.Sprites(st, "glow", order=31)
    for k in range(26):
        th, z = r.uniform(0, 6.28), r.uniform(-0.3, 0.5) * L
        p = o.origin + (B[0] * math.cos(th) + B[1] * math.sin(th)) * R + B[2] * z
        ph, sp = r.uniform(0, 6.28), r.uniform(2.0, 4.0)
        gl.add(fx.Glow(lambda t, p=p, ph=ph, sp=sp: p if math.sin(t * sp + ph) > -0.2 else None, r.uniform(26, 60), (0.75, 0.9, 1.0, 1.0)))
    blk = shapes.kurogane_cruiser().voxels()
    for k in range(6):
        ship(st, blk, size=1.2, pos=((-1) ** k * (130 + 70 * (k // 2)), -40 + 14 * k, 260 + 110 * (k // 2)), yaw=0, sun=sun)
