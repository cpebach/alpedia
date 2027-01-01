"""vol.3（連盟の四人と夜会）の舞台。色は金・紺・黒。まっすぐすぎる列と、同じ形の椅子が夜会のしるし。書き方は sets.py と同じ。

    from scenes import sets, sets3   （読みこむと、舞台が sets.SETS に足される）
"""
import math

import numpy as np

from cinema import anim, fx, shapes
from cinema.stage import Geo
from scenes.sets import CONC, INK, VERMILION, WHITE, amatsu, geo, scene, ship
from scenes.sets2 import _burst

GOLD, NAVY, WOOD = (0.86, 0.64, 0.24), (0.07, 0.1, 0.24), (0.2, 0.11, 0.07)
SPACE = dict(floor=None, sky=(0.0, 0.0, 0.01), amb="deep")
SUN = (-0.65, 0.45, -0.55)


def piano(g, x=0.0, z=0.0, s=1.0, body=INK):
    """グランドピアノ（鍵盤は -Z）。s：大きさ"""
    for k in range(12):                                   # 右へすぼむ曲線
        w = 1.5 - 1.1 * (k / 11) ** 2
        g.box(x - 0.75 * s, x + (w - 0.75) * s, 0.72 * s, 1.0 * s, z + k * 0.19 * s, z + (k + 1) * 0.19 * s, body)
    g.box(x - 0.75 * s, x + 0.75 * s, 0.7 * s, 0.76 * s, z - 0.28 * s, z, WHITE)
    for k in range(17):
        if k % 7 not in (2, 6):
            g.box(x + (-0.7 + k * 0.084) * s, x + (-0.66 + k * 0.084) * s, 0.76 * s, 0.79 * s, z - 0.17 * s, z, INK)
    for dx, dz in ((-0.65, 0.1), (0.65, 0.1), (-0.5, 2.0)):
        g.box(x + (dx - 0.05) * s, x + (dx + 0.05) * s, 0, 0.72 * s, z + (dz - 0.05) * s, z + (dz + 0.05) * s, body)
    g.bar((x - 0.75 * s, 1.0 * s, z + 1.0 * s), (x - 0.35 * s, 2.0 * s, z + 1.0 * s), 0.04 * s, GOLD)


@scene("salon", sun=(0.3, 0.85, -0.45), sky=(0.05, 0.025, 0.02), fog=(0.05, 0.025, 0.02), density=0.006, shadow_col=(0.03, 0.01, 0.01),
       key_col=(1.0, 0.9, 0.72), fill_col=(0.55, 0.42, 0.44), rim_col=(1.0, 0.7, 0.3), amb="room")
def salon(st):
    """夜会：どこまでも続く柱とシャンデリア。同じ円卓が格子に並び、二十三脚の椅子だけが向き合う。"""
    g = geo(st, "salon", shade=(0.16, 0.09, 0.08), side=(0.48, 0.34, 0.26), floor=0.0)
    g.box(-300, 300, -1, 0, -200, 400, (0.15, 0.08, 0.08))
    g.grid(-120, 120, -60, 240, 6, 0.06, GOLD)
    g.boxes([(0, 0.02, 60)], (5, 0.03, 300), (0.5, 0.04, 0.06), glow=True)
    for s in (-1, 1):
        for k in range(24):
            x, z = s * (22 + 0 * k), -40 + k * 12
            g.column((x, 0, z), 1.3, 60, (0.84, 0.78, 0.66), n=20)
            g.box(x - 2, x + 2, 0, 1.2, z - 2, z + 2, GOLD)
            g.column((s * 12, 0, z + 6), 1.6, 0.8, WHITE, n=24)
            g.box(s * 12 - 0.12, s * 12 + 0.12, 0.8, 1.5, z + 5.9, z + 6.1, GOLD)
            g.box(s * 12 - 0.06, s * 12 + 0.06, 1.5, 1.75, z + 5.94, z + 6.06, (1.0, 0.85, 0.5), glow=True)
    for k in range(14):
        z = -20 + k * 18
        for j, r in enumerate((5.5, 3.6, 1.8)):
            g.ring((0, 17 + j * 1.6, z), r, 0.25, 0.25, GOLD, n=40, cast=False)
            for a in range(0, 360, 20 + j * 10):
                t = math.radians(a)
                g.boxes((r * math.cos(t), 17.5 + j * 1.6, z + r * math.sin(t)), (0.14, 0.6, 0.14), (1.0, 0.86, 0.52), glow=True, cast=False)
        g.bar((0, 20, z), (0, 60, z), 0.12, GOLD, cast=False)
    piano(g, -4.2, 3.0)
    g.done()


@scene("house", sun=(-0.55, 0.5, 0.55), sky=(0.008, 0.01, 0.03), fog=(0.008, 0.01, 0.03), density=0.008, shadow_col=(0.0, 0.0, 0.01),
       key_col=(0.8, 0.86, 1.0), fill_col=(0.22, 0.25, 0.42), rim_col=(0.9, 0.62, 0.25), amb="room")
def house(st):
    """灯りのない広間：十二枚の敷石の先に、背を向けた椅子が一つ。壁は時計だけ。"""
    g = geo(st, "house", shade=(0.05, 0.06, 0.13), side=(0.2, 0.22, 0.36))
    g.box(-120, 120, -1, 0, -60, 120, (0.1, 0.1, 0.15))
    for k in range(12):
        g.box(-1.2, 1.2, 0, 0.05, -12 + k * 2.0, -12 + k * 2.0 + 1.7, (0.72, 0.72, 0.78))
    g.box(-1.1, 1.1, 0, 0.5, 13.6, 15.4, WOOD)
    g.box(-1.2, 1.2, 0, 4.6, 13.3, 13.6, (0.26, 0.05, 0.06))
    g.box(-0.5, 0.5, 3.4, 4.1, 13.26, 13.3, GOLD, glow=True)
    for s in (-1, 1):
        for k in range(18):
            z = -40 + k * 8
            g.box(s * 13, s * 13.6, 0, 50, z - 3.4, z + 3.4, (0.15, 0.1, 0.1))
            for y in (5, 13, 21, 29):
                g.ring((s * 12.9, y, z), 2.2, 0.25, 0.25, GOLD, n=40, axis=(1, 0, 0), cast=False)
                a = math.radians(k * 47 + y * 13)
                g.bar((s * 12.8, y, z), (s * 12.8, y + 1.7 * math.cos(a), z + 1.7 * math.sin(a)), 0.14, WHITE, cast=False)
    for k in range(5):
        g.box(-9 + k * 4, -6.4 + k * 4, 2, 44, 40, 41, (0.45, 0.55, 0.85), glow=True)
    g.done()


@scene("atelier", sun=(0.5, 0.6, -0.5), sky=(0.9, 0.5, 0.2), fog=(0.9, 0.5, 0.2), density=0.006, shadow_col=(0.16, 0.06, 0.08),
       key_col=(1.0, 0.95, 0.86), fill_col=(0.72, 0.58, 0.62), rim_col=(0.5, 0.2, 0.1), amb="machine")
def atelier(st):
    """工房：同じポッドの骨組みが、天井のクレーンの格子から何十個もつり下がる。真ん中に割れた一つ。"""
    g = geo(st, "atelier", shade=(0.22, 0.12, 0.16), side=(0.66, 0.48, 0.42))
    g.box(-400, 400, -1, 0, -200, 400, (0.8, 0.68, 0.56))
    g.grid(-90, 90, -40, 160, 6, 0.08, INK)
    for i in range(-5, 6):
        for k in range(11):
            x, z = i * 13, 4 + k * 13
            if i == 0 and k < 2:
                continue
            y = 9 + (i * i + k * 5) % 7
            g.bar((x, y + 2, z), (x, 60, z), 0.1, INK, cast=False)
            for a in range(3):
                g.ring((x, y, z), 1.9, 0.3, 0.3, VERMILION if (i + k) % 5 == 0 else WHITE, n=28, axis=[(1, 0, 0), (0, 1, 0), (0, 0, 1)][a])
    for k in range(12):
        g.box(-80, 80, 40, 41, -10 + k * 13, -9 + k * 13, GOLD)
    for s in (-1, 1):
        for y in range(9):
            g.box(s * 9, s * 11, y * 1.3, y * 1.3 + 0.1, -6, 30, WOOD)
            for k in range(18):
                if (k * 7 + y * 3) % 4:
                    g.box(s * 9.2, s * 10.6, y * 1.3 + 0.1, y * 1.3 + 0.5 + (k % 3) * 0.25, -5.6 + k * 2, -4.4 + k * 2, (CONC, VERMILION, NAVY, GOLD)[(k + y) % 4])
    for a in range(3):                                    # 割れたポッド
        g.ring((0, 1.5, 5.5), 1.7, 0.32, 0.32, WHITE, n=40, axis=[(1, 0, 0.3), (0, 1, 0), (0.3, 0, 1)][a], a0=20, a1=300 - a * 40)
    g.box(-0.5, 0.5, 0, 0.5, 5, 6, INK)
    g.box(-0.5, 0.5, 0.5, 1.6, 5.9, 6.1, VERMILION)
    g.done()


@scene("chamber", sun=(0.35, 0.85, -0.4), sky=(0.05, 0.08, 0.2), fog=(0.05, 0.08, 0.2), density=0.003, shadow_col=(0.02, 0.03, 0.09),
       key_col=(1.0, 0.98, 0.92), fill_col=(0.52, 0.56, 0.78), rim_col=(0.95, 0.75, 0.35), amb="room")
def chamber(st):
    """議場：二百の席が半円に積み上がる。灯りのついた席は百一。"""
    g = geo(st, "chamber", shade=(0.1, 0.13, 0.28), side=(0.42, 0.46, 0.64), floor=0.0)
    g.column((0, -0.5, 0), 11, 0.5, (0.82, 0.8, 0.76), n=90)
    n = 0
    for k in range(8):
        r, y, m = 13 + k * 4, 0.6 + k * 2.2, 18 + k * 2
        g.ring((0, y / 2 - 0.2, 0), r + 1.6, 4, y + 1.0, NAVY if k % 2 else (0.3, 0.2, 0.15), n=120, a0=12, a1=348, cast=False)
        for a in np.radians(np.linspace(22, 338, m)):
            p = (math.sin(a) * (r + 1.4), y + 1.0, math.cos(a) * (r + 1.4))
            on = (n * 101) % 200 < 101
            g.boxes(p, (1.1, 1.3, 1.1), INK, cast=False)
            g.boxes((p[0] * 0.95, p[1] + 0.8, p[2] * 0.95), (0.5, 0.3, 0.5), (1.0, 0.82, 0.4) if on else (0.12, 0.16, 0.3), glow=True, cast=False)
            n += 1
    for k in range(36):
        a = math.radians(k * 10)
        g.boxes((52 * math.sin(a), 30, 52 * math.cos(a)), (2, 76, 2), WHITE, cast=False)
    for y in (24, 46):
        g.ring((0, y, 0), 52, 3, 2, GOLD, n=96, cast=False)
    for s in (-1, 1):
        g.box(s * 0.75, s * 0.82, 0, 1.0, 0.6, 1.1, INK)
    g.box(-0.82, 0.82, 1.0, 1.07, 0.55, 1.15, GOLD)
    g.done()


@scene("masks", sun=SUN, **SPACE)
def masks(st):
    """偽の艦隊：黒い艦が、少しのずれもなく格子に並ぶ。白い一隻だけが斜めに入っていく。"""
    st.render.SUN = anim.unit(SUN)
    fx.Stars(st, n=2200, seed=51)
    fx.Planet(st, (-1800, -7800, 7400), 7000, spin=0.2)
    blk = shapes.kurogane_cruiser().voxels()
    for i in range(-3, 4):
        for j in range(-1, 2):
            for k in range(3):
                s = ship(st, blk, size=1.2, pos=(i * 105, j * 80, 150 + k * 190), yaw=180, sun=SUN)
                s.tag = "foe"
    a = ship(st, shapes.artemis().voxels(), size=1.6, sun=SUN)
    a.tag = "art"
    a.motion = lambda t: ((-150 + 20 * t, 26, -70 + 16 * t), anim.yaw_pitch_roll(38, 0))
    _burst(st, "burst", [(6 + k * 0.17, (k * 5 % 7 - 3) * 105, (k % 3 - 1) * 80, 150 + (k % 2) * 190, 60 + k * 7 % 40) for k in range(21)])
    b = fx.Sprites(st, "beam", order=30)
    b.tag = "burst"

    def f(t, pts, lines):
        for k in range(21):
            if 0 <= t - 5.85 - k * 0.17 < 0.2:
                lines.append(("line", np.array([-40.0, 40, 30]), np.array([(k * 5 % 7 - 3) * 105.0, (k % 3 - 1) * 80, 150 + (k % 2) * 190]), 3.0, (0.6, 0.9, 1.0, 1.0)))
    b.add(fx.Func(f))


def nocturne_ship(st, pos, s=34.0, yaw=0.0, sun=SUN):
    """無人艦ノクターン：街ほどもある黒いグランドピアノ。鍵盤が艦首"""
    g = Geo(st, sun=sun, shade=(0.03, 0.03, 0.06), side=(0.2, 0.2, 0.28))
    body = (0.1, 0.1, 0.13)
    for k in range(30):
        w = 1.5 - 1.1 * (max(0, k - 9) / 20) ** 2
        g.box(-0.75 * s, (w - 0.75) * s, -0.3 * s, 0.3 * s, k * 0.1 * s, (k + 1) * 0.1 * s, body)
        g.box((w - 0.75) * s, (w - 0.735) * s, 0.26 * s, 0.31 * s, k * 0.1 * s, (k + 1) * 0.1 * s, GOLD)
    for k in range(28):
        g.box((-0.74 + k * 0.053) * s, (-0.692 + k * 0.053) * s, -0.02 * s, 0.06 * s, -0.42 * s, 0, WHITE)
        if k % 7 not in (2, 6):
            g.box((-0.705 + k * 0.053) * s, (-0.675 + k * 0.053) * s, 0.06 * s, 0.1 * s, -0.26 * s, 0, INK)
    for k in range(40):                                   # 開いた屋根
        g.box((-0.75 - 0.012 * k) * s, (-0.72 - 0.012 * k) * s, (0.3 + 0.03 * k) * s, (0.33 + 0.03 * k) * s, (0.1 + 0.012 * k) * s, (2.9 - 0.02 * k) * s, body)
    for k in range(-6, 7):                                # 弦
        g.box((k * 0.085) * s, (k * 0.085 + 0.008) * s, 0.302 * s, 0.308 * s, 0.25 * s, (1.5 + 0.09 * (6 - k)) * s, (1.0, 0.72, 0.35), glow=True)
    for z in (0.5, 1.0, 1.5, 2.0):
        g.boxes((-0.45 * s, 0.38 * s, z * s), (0.07 * s, 0.16 * s, 0.07 * s), (0.3, 0.8, 1.0), glow=True)
    o = g.done()
    R = anim.yaw_pitch_roll(yaw)
    o.motion = lambda t: (np.asarray(pos, float), R)
    return o


@scene("grand", sun=SUN, **SPACE)
def grand(st):
    """ノクターンと、両側から寄る白と黒の艦隊。時刻 4 から撃ち合い、時刻 10 から艦首の砲。"""
    st.render.SUN = anim.unit(SUN)
    fx.Stars(st, n=2400, seed=62)
    fx.Planet(st, (2100, -7600, 7600), 7000, spin=0.2)
    amatsu(st, SUN, (-900, 560, 3000))
    nocturne_ship(st, (0, 40, 420), s=210)
    w, b = shapes.luna_cruiser().voxels(), shapes.kurogane_cruiser().voxels()
    for k in range(7):                                    # まっすぐな白い列と、少し曲がった黒い列
        for s, v in ((-1, w), (1, b)):
            y = 10 if s < 0 else 10 + 22 * math.sin(k * 1.3)
            a = ship(st, v, size=1.3, sun=SUN)
            a.tag = "ally"
            a.motion = lambda t, s=s, k=k, y=y: ((s * (110 + k * 74), y + (k % 2) * 46, -130 - k * 26 + 7 * t), anim.yaw_pitch_roll(-s * 9))
    f = ship(st, shapes.artemis().voxels(), size=1.9, sun=SUN)
    f.tag = "ally"
    f.motion = lambda t: ((-46, 6, -170 + 9 * t), anim.yaw_pitch_roll(6))
    f = ship(st, shapes.kurogane_flagship().voxels(), size=1.9, sun=SUN)
    f.tag = "ally"
    f.motion = lambda t: ((52, 2, -160 + 9 * t), anim.yaw_pitch_roll(-6))
    r = np.random.default_rng(12)
    H = [(4 + k * 0.1, r.uniform(-260, 260), r.uniform(-30, 190), r.uniform(330, 600), r.uniform(20, 60)) for k in range(60)]
    _burst(st, "fire", H)
    beam = fx.Sprites(st, "beam", order=30)
    beam.tag = "fire"

    def shots(t, pts, lines):
        for k, (t0, x, y, z, _) in enumerate(H):
            if 0 <= t - t0 + 0.12 < 0.22:
                s = -1 if k % 2 else 1
                lines.append(("line", np.array([s * (110 + k % 7 * 74.0), 24, -90.0]), np.array([x, y, z]), 2.6, (0.55, 0.88, 1.0, 1.0) if s < 0 else (1.0, 0.4, 0.25, 1.0)))
        if 10 <= t < 11.2:
            lines.append(("line", np.array([0.0, 20, 330]), np.array([30.0, 0, -900]), 46 * (1 - (t - 10) / 1.3), (1.0, 0.5, 0.35, 1.0)))
    beam.add(fx.Func(shots))


@scene("strings", sun=SUN, sky=(0.0, 0.0, 0.0), fog=(0.0, 0.0, 0.0), density=0.0, shadow_col=(0.0, 0.0, 0.02), key_col=(1.0, 0.95, 0.88),
       fill_col=(0.36, 0.36, 0.52), rim_col=(1.0, 0.65, 0.3), amb="deep")
def strings(st):
    """ノクターンの背：黒い鏡の平原に、光る弦と青い柱。時刻 0 から爆発が後ろから追ってくる。"""
    g = geo(st, "strings", shade=(0.03, 0.03, 0.07), side=(0.2, 0.2, 0.28))
    g.box(-260, 260, -1, 0, -500, 900, (0.1, 0.1, 0.14))
    for k in range(-20, 21):
        g.box(k * 9 - 0.25, k * 9 + 0.25, 0, 0.5, -500, 900, (1.0, 0.68, 0.3), glow=True)
    for k in range(18):
        g.box(-260, 260, 0, 1.4, -400 + k * 70, -397 + k * 70, GOLD)
        for s in (-1, 1):
            g.column((s * 40, 0, -380 + k * 70), 5, 26, (0.25, 0.72, 1.0), n=20, glow=True)
            g.box(s * 40 - 7, s * 40 + 7, 0, 4, -387 + k * 70, -373 + k * 70, INK)
    g.done()
    fx.Stars(st, n=2200, seed=70)
    st.render.SUN = anim.unit(SUN)
    r = np.random.default_rng(3)
    _burst(st, "burst", [(k * 0.09, r.uniform(-120, 120), r.uniform(4, 30), -260 + k * 7.5, r.uniform(18, 44)) for k in range(90)])
    from cinema.stage import game_voxels
    h = ship(st, game_voxels(st, "robot"), 16, sun=SUN)
    h.tag = "heron"
    h.motion = lambda t: ((6 * math.sin(t * 2), 12 + 3 * math.sin(t * 1.3), -120 + 85 * t), anim.yaw_pitch_roll(0, 20))
    b = fx.Sprites(st, "beam", order=31)
    b.tag = "heron"
    b.add(fx.Beam(lambda t: ((6 * math.sin(t * 2), 18, -128 + 85 * t), (6 * math.sin(t * 2 - 0.3), 15, -165 + 85 * t), 6, (0.6, 0.85, 1.0, 1.0))))
