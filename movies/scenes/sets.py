"""舞台。どれも現実の大きさを無視した巨大な空間で、直線・円・格子・階段のくり返しだけでできている。

    sets.use(m, "plain", "hq")   ムービー m に舞台を登録する（光・空の色・環境音もここで決める）
床の高さは y = 0、人の正面は +Z（yaw 0）。
"""
import math

import numpy as np

from cinema import anim, fx, shapes
from cinema.look import RED, card  # noqa: F401
from cinema.stage import Geo, Picture, Ship, game_voxels

SETS = {}
WHITE, INK, VERMILION = (0.93, 0.92, 0.88), (0.05, 0.05, 0.07), (0.78, 0.1, 0.07)
CONC, CONC2 = (0.72, 0.71, 0.68), (0.55, 0.55, 0.55)


def scene(name, **light):
    def deco(fn):
        SETS[name] = (fn, light)
        return fn
    return deco


def use(m, *names):
    for n in names:
        m.sets[n] = SETS[n]


def geo(st, name, **k):
    L = SETS[name][1]
    sun = L.get("sun", (0.5, 0.7, -0.5))
    st.render.SUN = anim.unit(sun)
    return Geo(st, sun=sun, floor=k.pop("floor", 0.0), shadow=L.get("shadow_col", (0.1, 0.1, 0.16)), **k)


def ship(st, vox, height=None, size=1.0, pos=(0, 0, 0), yaw=0.0, pitch=0.0, sun=(0.5, 0.7, -0.5), pivot=None, axis=1, **k):
    """ブロックの物を、高さ（axis の長さ）が height m になる大きさで、底を pos に置く。"""
    P = np.array([v[0] for v in vox])
    if height:
        size = height / (np.ptp(P[:, axis]) + 1)
    piv = (P.min(0) + P.max(0)) / 2
    piv[1] = P[:, 1].min() - 0.5
    s = Ship(st, vox, size, pivot if pivot is not None else piv, sun=sun, **k)
    R = anim.yaw_pitch_roll(yaw, pitch)
    s.motion = lambda t: (pos, R)
    return s


# ---------------------------------------------------------------------------
# 荒れ地：朱色の空・白い太陽の円・同心円の落下跡・地平線まで並ぶ傾いた門
# ---------------------------------------------------------------------------
@scene("plain", sun=(-0.35, 0.42, 0.8), sky=(0.8, 0.13, 0.07), fog=(0.8, 0.13, 0.07), density=0.00045, shadow_col=(0.05, 0.03, 0.05),
       key_col=(1.0, 0.93, 0.86), fill_col=(0.72, 0.6, 0.66), rim_col=(0.7, 0.25, 0.12), amb="wind")
def plain(st):
    g = geo(st, "plain", shade=(0.16, 0.1, 0.13), side=(0.5, 0.4, 0.4))
    g.box(-3000, 3000, -1, 0, -3000, 3000, (0.86, 0.8, 0.72))
    for k in range(20, 0, -1):                            # 落下跡：十の輪
        g.disc((0, 0), 2.2 + k * 1.3, INK if k % 2 == 0 else (0.86, 0.8, 0.72), y=0.02 + 0.004 * (20 - k))
    for k in range(26):                                   # 門の列
        z, x = 60 + k * 46, 30 + k * 7
        t = 8 + (k % 5) * 5
        for s in (-1, 1):
            g.bar((x - 60 + s * 16, 0, z), (x - 60 + s * 16 + t, 90, z), 5, WHITE)
        g.bar((x - 86 + t, 90, z), (x - 34 + t, 90, z), 5, WHITE)
    g.done()
    s = Geo(st)
    s.disc((0, 0), 380, (1.0, 0.95, 0.86), n=120, y=0)
    s.done().motion = lambda t: ((900, 360, 2600), anim.axis_angle((1, 0, 0), -90))
    pod = game_voxels(st, "pod")
    ship(st, pod, 2.7, pos=(0, -0.5, 0), yaw=28, pitch=16, sun=(-0.35, 0.42, 0.8)).tag = "pod"
    smoke = fx.Sprites(st, "smoke", blend="alpha", order=40)
    smoke.tag = "pod"
    smoke.add(fx.Trail(lambda t: (0.2, 2.2 + 0 * t, 0), -8, 60, rate=5, life=9, size=(1.0, 9), color=(0.07, 0.05, 0.07, 0.6), drift=0.12, seed=4))
    # 落ちてくるポッド（空の線）
    b = fx.Sprites(st, "beam", order=30)
    b.tag = "fall"
    p = lambda t: np.array([900 - 210 * t, 1050 - 300 * t, 1800.0])  # noqa: E731
    b.add(fx.Beam(lambda t: (p(t) + [420, 600, 0], p(t), 16, (1.0, 0.95, 0.85, 1.0))))
    gl = fx.Sprites(st, "glow", order=31)
    gl.tag = "fall"
    gl.add(fx.Glow(p, 90, (1.0, 0.95, 0.8, 1.0)))


# ---------------------------------------------------------------------------
# ポッドの中：どこまでも続く輪の筒（人が 1 人だけ浮かんでいる）
# ---------------------------------------------------------------------------
@scene("cabin", sun=(0.3, 0.5, 0.8), floor=None, sky=(0.02, 0.01, 0.03), fog=(0.02, 0.01, 0.03), density=0.004, key_col=(1.0, 0.9, 0.92),
       fill_col=(0.6, 0.48, 0.72), rim_col=(0.9, 0.12, 0.1), amb="deep")
def cabin(st):
    g = geo(st, "cabin", floor=None, shade=(0.12, 0.1, 0.2), side=(0.42, 0.36, 0.5))
    for k in range(-14, 40):
        r = 7 + 2.4 * math.sin(k * 0.55)
        g.ring((0, 0.8, k * 3.4), r, 0.5, 0.5, VERMILION if k % 6 == 0 else (0.62, 0.6, 0.66), n=64, axis=(0, 0, 1))
        if k % 2:
            for a in range(4):
                th = math.radians(a * 90 + k * 13)
                e = np.array([math.cos(th), math.sin(th), 0])
                g.bar(e * r + [0, 0.8, k * 3.4], e * r + [0, 0.8, k * 3.4 + 6.8], 0.18, (0.62, 0.6, 0.66))
    o = g.done()
    o.motion = lambda t: (np.zeros(3), anim.axis_angle((0, 0, 1), t * 9))


# ---------------------------------------------------------------------------
# 白い部屋（記憶）：白い格子だけの空間に、番号の付いた寝台が並ぶ
# ---------------------------------------------------------------------------
@scene("white", sun=(0.2, 0.9, -0.3), sky=(0.95, 0.95, 0.95), fog=(0.95, 0.95, 0.95), density=0.006, shadow_col=(0.6, 0.6, 0.66),
       key_col=(1.0, 1.0, 1.0), fill_col=(0.8, 0.8, 0.86), rim_col=(0.1, 0.1, 0.1), grade=dict(sat=0.35, contrast=1.15), amb="hum")
def white(st):
    g = geo(st, "white", shade=(0.62, 0.62, 0.68), side=(0.84, 0.84, 0.88))
    g.box(-400, 400, -1, 0, -400, 400, (0.86, 0.86, 0.87))
    g.grid(-90, 90, -60, 160, 5, 0.05, (0.1, 0.1, 0.12))
    i, k = np.meshgrid(np.arange(-14, 15), np.arange(-10, 30))
    c = np.stack([i.ravel() * 6.0 + 3, np.full(i.size, 0.3), k.ravel() * 5.0 + 2.5], 1)
    c = c[~((np.abs(c[:, 0]) < 4) & (np.abs(c[:, 2] - 2.5) < 1))]
    g.boxes(c, (0.95, 0.6, 2.1), (0.9, 0.9, 0.92))
    g.boxes(c + [0, 0.36, 0.8], (0.7, 0.14, 0.4), (0.99, 0.99, 0.99))
    g.boxes(c + [0, 0.7, 1.08], (0.95, 1.4, 0.06), (0.75, 0.75, 0.8))
    g.done()


# ---------------------------------------------------------------------------
# 谷：二枚の絶壁のすき間と、壁に刻まれた階段（黄色い空）
# ---------------------------------------------------------------------------
@scene("valley", sun=(0.55, 0.62, -0.5), sky=(0.97, 0.78, 0.2), fog=(0.97, 0.78, 0.2), density=0.0016, shadow_col=(0.16, 0.08, 0.16),
       key_col=(1.0, 0.97, 0.9), fill_col=(0.74, 0.66, 0.82), rim_col=(0.4, 0.3, 0.1), amb="wind")
def valley(st):
    g = geo(st, "valley", shade=(0.2, 0.12, 0.26), side=(0.62, 0.5, 0.56))
    g.box(-900, 900, -1, 0, -900, 900, (0.93, 0.88, 0.8))
    for k in range(20, 0, -1):                            # 十の輪（黒い輪が十本）
        g.disc((0, 0), 1.4 + k * 0.95, INK if k % 2 == 0 else (0.93, 0.88, 0.8), y=0.02 + 0.004 * (20 - k))
    for s in (-1, 1):                                     # 絶壁（段々の板）
        for k in range(14):
            w = 26 + (k * 7) % 17
            g.box(s * w, s * (w + 160), 0, 190 - (k * 23) % 60, 50 + k * 22, 50 + k * 22 + 21, (0.85, 0.45, 0.3) if k % 2 else (0.9, 0.86, 0.78))
    for k in range(9):                                    # 壁の階段
        g.stairs((-24 + (k % 2) * 4, k * 12, 66 + k * 20), 30, 5, 0.4, 0.62, WHITE, yaw=0, rail=INK)
    for k in range(7):                                    # 谷をまたぐ細い橋
        g.box(-60, 60, 34 + k * 17, 35 + k * 17, 90 + k * 40, 93 + k * 40, INK)
    g.done()
    ship(st, game_voxels(st, "pod"), 2.7, pos=(-0.8, -0.4, 3.4), yaw=-30, pitch=14, sun=(0.55, 0.62, -0.5))


# ---------------------------------------------------------------------------
# 総統府：黒い床・赤い大円・上りきれない大階段の上の椅子 1 つ
# ---------------------------------------------------------------------------
HQ_TOP = (0, 24.0, 58.0)                                   # 椅子のある段


@scene("hq", sun=(-0.45, 0.62, -0.6), sky=(0.04, 0.02, 0.03), fog=(0.04, 0.02, 0.03), density=0.0016, shadow_col=(0.015, 0.01, 0.015),
       key_col=(1.0, 0.93, 0.9), fill_col=(0.5, 0.4, 0.5), rim_col=(1.0, 0.1, 0.08), floor=0.0, amb="room")
def hq(st):
    g = geo(st, "hq", shade=(0.18, 0.14, 0.2), side=(0.5, 0.44, 0.5), floor=0.0)
    g.box(-400, 400, -1, 0, -300, 400, (0.09, 0.08, 0.1))
    g.boxes([(0, 0.02, -100)], (7, 0.03, 300), (0.62, 0.05, 0.05), glow=True)
    g.stairs((0, 0, 10), 60, 90, 0.4, 0.75, (0.24, 0.21, 0.25))
    g.stairs((0, 0.01, 9.97), 60, 7, 0.4, 0.75, (0.72, 0.06, 0.06))
    g.box(-45, 45, 0, 24, 55, 75, (0.24, 0.21, 0.25))
    g.box(-1.0, 1.0, 24, 24.5, 57.7, 58.9, (0.1, 0.09, 0.11))
    g.box(-0.8, 0.8, 24, 32.5, 58.9, 59.3, (0.86, 0.83, 0.8))
    for s in (-1, 1):
        g.box(s * 0.8, s * 1.0, 24.5, 24.85, 57.7, 58.9, (0.72, 0.06, 0.06))
        for k in range(12):
            g.box(s * 60, s * 72, 0, 220, -120 + k * 26, -108 + k * 26, (0.16, 0.14, 0.17))
            g.box(s * 59.6, s * 60, 20, 200, -115 + k * 26, -113 + k * 26, (0.95, 0.1, 0.08), glow=True)
    g.done()
    d = Geo(st)
    d.disc((0, 0), 46, (0.86, 0.06, 0.05), n=120, y=0)
    d.done().motion = lambda t: ((0, 62, 110), anim.axis_angle((1, 0, 0), -90))


# ---------------------------------------------------------------------------
# 発進場：船を真下から見上げる足場の格子（青と白）
# ---------------------------------------------------------------------------
@scene("dock", sun=(0.6, 0.55, -0.55), sky=(0.32, 0.62, 0.86), fog=(0.45, 0.7, 0.9), density=0.0007, shadow_col=(0.1, 0.16, 0.36),
       key_col=(1.0, 0.98, 0.93), fill_col=(0.68, 0.74, 0.95), rim_col=(0.3, 0.35, 0.4), amb="wind")
def dock(st):
    g = geo(st, "dock", shade=(0.2, 0.28, 0.5), side=(0.62, 0.7, 0.86))
    g.box(-1500, 1500, -1, 0, -1500, 1500, (0.9, 0.9, 0.86))
    g.grid(-120, 120, -120, 120, 12, 0.12, (0.3, 0.36, 0.5))
    for s in (-1, 1):
        for a in range(9):
            for z in (0, 26):
                g.box(s * 52, s * 54, a * 22, a * 22 + 22, 40 + z, 42 + z, VERMILION if a % 2 else WHITE)
            g.box(s * 40, s * 54, a * 22 + 20, a * 22 + 21, 40, 68, WHITE)
            g.bar((s * 53, a * 22, 41), (s * 53, a * 22 + 22, 67), 0.7, INK)
    for k in range(30):
        g.box(-200 + k * 14, -196 + k * 14, 0, 30 + 26 * (k * 7 % 5), 420, 430, (0.8, 0.82, 0.86))
    g.done()
    S = ship(st, game_voxels(st, "luminous"), 34, pos=(0, 0, 54), yaw=180, sun=(0.6, 0.55, -0.55), axis=1)
    y = lambda t: 3 + max(0, t) ** 2 * 7  # noqa: E731
    S.motion = lambda t: ((0, y(t), 54), anim.yaw_pitch_roll(180))
    fl, sm = fx.Sprites(st, "beam", order=31), fx.Sprites(st, "smoke", blend="alpha", order=29)
    for x in (-6, 6):
        for z in (-6, 6):
            fl.add(fx.Beam(lambda t, x=x, z=z: ((x, y(t) + 1, 54 + z), (x, y(t) - 22 - 2 * math.sin(t * 37 + x), 54 + z), 6, (1.0, 0.75, 0.4, 1.0))
                           if t > -0.5 else None))
    rng = np.random.default_rng(2)
    J = rng.uniform(0, 1, (120, 3))

    def dust(t, pts, lines):
        for i, (a, b, c) in enumerate(J):
            age = t - c * 5 + 0.6
            if 0 < age < 5:
                r = 8 + 26 * anim.expo_out(min(age / 4, 1)) * (0.6 + b)
                th = a * 2 * math.pi
                pts.append(((r * math.cos(th), 2 + 5 * b + age, 54 + r * math.sin(th)), 9 + age * 5, (0.95, 0.95, 0.97, 0.5 * (1 - age / 5)), a * 6))
    sm.add(fx.Func(dust))


# ---------------------------------------------------------------------------
# 操縦席：黒い空間に窓の枠だけ
# ---------------------------------------------------------------------------
@scene("cockpit", sun=(-0.5, 0.45, 0.7), floor=None, sky=(0.12, 0.25, 0.5), key_col=(1.0, 0.97, 0.92), fill_col=(0.5, 0.56, 0.8), rim_col=(0.3, 0.5, 0.8), amb="machine")
def cockpit(st):
    g = geo(st, "cockpit", floor=None, shade=(0.1, 0.12, 0.2), side=(0.35, 0.4, 0.55))
    for z in range(-8, 9):
        g.ring((0, 0.9, z * 1.1), 2.6, 0.16, 0.16, (0.75, 0.78, 0.85), n=6, axis=(0, 0, 1))
        for a in range(6):
            th = math.radians(a * 60 + 30)
            if z < 8:
                e = np.array([math.cos(th), math.sin(th), 0]) * 2.5
                g.bar(e + [0, 0.9, z * 1.1], e + [0, 0.9, z * 1.1 + 1.1], 0.1, (0.75, 0.78, 0.85))
    g.box(-0.4, 0.4, 0.0, 0.42, -0.35, 0.3, (0.2, 0.22, 0.3))
    g.box(-0.4, 0.4, 0.4, 1.35, -0.5, -0.35, VERMILION)
    g.box(-0.9, 0.9, 0.55, 0.65, 0.75, 1.2, (0.2, 0.22, 0.3))
    g.done()
    d = Geo(st)
    d.disc((0, 0), 60, (0.95, 0.97, 1.0), n=90, y=0)
    d.done().motion = lambda t: ((-50, 20, 160), anim.axis_angle((1, 0, 0), -90))


# ---------------------------------------------------------------------------
# 星の海：惑星・月・遠くの円筒
# ---------------------------------------------------------------------------
@scene("orbit", sun=(-0.75, 0.3, -0.55), floor=None, sky=(0.0, 0.0, 0.0), amb="deep")
def orbit(st):
    st.render.SUN = anim.unit((-0.75, 0.3, -0.55))
    fx.Stars(st, n=2200)
    fx.Planet(st, (0, -7300, 6000), 7000, spin=0.3)
    s = ship(st, game_voxels(st, "luminous"), 14, sun=(-0.75, 0.3, -0.55), pivot=None)
    s.motion = lambda t: ((-40 + 16 * t, 10 + 1.5 * t, 120 + 46 * t), anim.look_basis((16, 2, 46)).T @ anim.axis_angle((1, 0, 0), 90))
    b = fx.Sprites(st, "beam", order=30)
    b.add(fx.Beam(lambda t: ((-40 + 16 * t, 10 + 1.5 * t, 120 + 46 * t), (-44 + 16 * t, 9.6 + 1.5 * t, 108 + 46 * t), 3.5, (0.6, 0.85, 1.0, 1.0))))


# ---------------------------------------------------------------------------
# ルナ・ポート：白い弧の回廊・白黒の床・天井まで届く地球
# ---------------------------------------------------------------------------
@scene("port", sun=(0.5, 0.75, -0.45), sky=(0.05, 0.11, 0.3), fog=(0.1, 0.16, 0.36), density=0.0003, shadow_col=(0.1, 0.12, 0.24),
       key_col=(1.0, 0.99, 0.97), fill_col=(0.68, 0.72, 0.95), rim_col=(0.2, 0.3, 0.5), amb="hum")
def port(st):
    g = geo(st, "port", shade=(0.26, 0.3, 0.46), side=(0.68, 0.72, 0.84))
    i, k = np.meshgrid(np.arange(-24, 24), np.arange(-14, 60))
    c = np.stack([i.ravel() * 4.0 + 2, np.full(i.size, -0.5), k.ravel() * 4.0 + 2], 1)
    g.boxes(c, (4, 1, 4), np.where(((i + k) % 2).ravel()[:, None] == 0, WHITE, (0.16, 0.17, 0.24)), cast=False)
    for k in range(15):
        g.ring((0, 0, -30 + k * 16), 44, 5, 5, WHITE, n=60, axis=(0, 0, 1), a0=0, a1=180, cast=False)
    for s in (-1, 1):
        for k in range(40):
            g.box(s * 36, s * 36.4, 0, 1.1, -40 + k * 6, -40 + k * 6 + 0.3, INK)
        g.box(s * 36, s * 36.4, 1.1, 1.25, -40, 200, INK)
        g.stairs((s * 30, 0, 60), 40, 8, 0.3, 0.6, WHITE, rail=INK)
    g.done()
    fx.Stars(st, n=1500, seed=9)
    st.render.SUN = anim.unit((-0.6, 0.35, -0.7))
    fx.Planet(st, (26, 84, 900), 120, spin=0.5)


# ---------------------------------------------------------------------------
# 広場の立体映像（ルナ・ポートの別の向き）：何も無い暗い円形広場
# ---------------------------------------------------------------------------
@scene("plaza", sun=(-0.4, 0.8, 0.45), sky=(0.05, 0.01, 0.03), fog=(0.05, 0.01, 0.03), density=0.002, shadow_col=(0.02, 0.01, 0.02),
       key_col=(1.0, 0.62, 0.58), fill_col=(0.42, 0.3, 0.45), rim_col=(1.0, 0.15, 0.12), amb="alarm")
def plaza(st):
    g = geo(st, "plaza", shade=(0.2, 0.12, 0.18), side=(0.45, 0.32, 0.38), floor=None)
    g.box(-500, 500, -1, 0, -500, 500, (0.2, 0.12, 0.16))
    for k in range(1, 22):
        g.ring((0, 0.02, 60), k * 6, 0.35, 0.03, (0.95, 0.12, 0.1), n=120, glow=True)
    for k in range(48):
        a = math.radians(k * 7.5)
        g.box(136 * math.cos(a) - 2, 136 * math.cos(a) + 2, 0, 60 + 30 * (k % 3), 60 + 136 * math.sin(a) - 2, 60 + 136 * math.sin(a) + 2, (0.5, 0.42, 0.46))
    g.done()


# ---------------------------------------------------------------------------
# 資料室：どこまでも続く棚の格子
# ---------------------------------------------------------------------------
@scene("archive", sun=(0.35, 0.8, -0.5), sky=(0.01, 0.05, 0.06), fog=(0.01, 0.05, 0.06), density=0.008, shadow_col=(0.01, 0.03, 0.04),
       key_col=(1.0, 0.94, 0.8), fill_col=(0.36, 0.5, 0.54), rim_col=(0.1, 0.4, 0.4), amb="room")
def archive(st):
    g = geo(st, "archive", shade=(0.1, 0.2, 0.22), side=(0.35, 0.5, 0.5), floor=0.0)
    g.box(-200, 200, -1, 0, -100, 300, (0.32, 0.42, 0.4))
    rng = np.random.default_rng(4)
    for s in (-1, 1):
        z, y = np.meshgrid(np.arange(-16, 60), np.arange(0, 26))
        z, y = z.ravel() * 1.6, y.ravel() * 1.5
        n = len(z)
        g.boxes(np.stack([np.full(n, s * 3.6), y + 0.72, z], 1), (0.9, 1.25, 1.3),
                np.where(rng.random(n)[:, None] < 0.08, (0.85, 0.14, 0.1), np.where(rng.random(n)[:, None] < 0.5, (0.72, 0.7, 0.58), (0.5, 0.6, 0.55))), cast=False)
        g.boxes(np.stack([np.full(26, s * 3.55), np.arange(26) * 1.5, np.full(26, 36.0)], 1), (1.1, 0.08, 124), (0.1, 0.14, 0.15), cast=False)
    for x in (-2.6, -1.9):                                # はしご
        g.bar((x, 0, 3), (x - 0.3, 38, 3.9), 0.07, WHITE, cast=False)
    g.boxes([(-2.25 - 0.3 * k / 95, k * 0.4, 3 + 0.9 * k / 95) for k in range(95)], (0.7, 0.05, 0.05), WHITE, cast=False)
    g.done()


# ---------------------------------------------------------------------------
# 艦隊：黒い宇宙に格子のように整列した艦（白＝連盟、黒と赤＝帝国）と、アマツの円筒
# ---------------------------------------------------------------------------
def amatsu(st, sun, c=(0, 0, 0), r=300, L=1500, axis=(1, 0.12, 0.25), glow=0.0):
    """軌道都市アマツ：輪を重ねた巨大な円筒（全長 1.5 km）。"""
    g = Geo(st, sun=sun, shade=(0.07, 0.07, 0.12), side=(0.4, 0.4, 0.48))
    B = anim.look_basis(axis)
    n = 40
    for k in range(n):
        z = (k / (n - 1) - 0.5) * L
        g.ring(B[2] * z, r * (1.12 if k % 8 == 0 else 1.0), 26, L / n * (0.86 if k % 8 else 1.1), VERMILION if k % 8 == 0 else WHITE, n=72, axis=B[2])
        if k % 2:
            g.ring(B[2] * z, r + 14, 3, 4, (1.0, 0.8, 0.45), n=72, axis=B[2], glow=True)
    for a in range(12):
        th = math.radians(a * 30)
        e = (B[0] * math.cos(th) + B[1] * math.sin(th))
        g.bar(e * r - B[2] * L * 0.5, e * r + B[2] * L * 0.5, 14, CONC2)
        for z in (-0.5, 0.5):
            g.bar(B[2] * L * z, e * r + B[2] * L * z, 10, CONC2)
    g.bar(-B[2] * L * 0.62, B[2] * L * 0.62, 40, CONC)
    o = g.done()
    o.origin = np.asarray(c, float)
    return o


def missiles(t, n=240, seed=1):
    """ミサイルの雨：n 本の (頭, 尾) の位置。まっすぐな線が、そろって斜めに降る。"""
    rng = np.random.default_rng(seed)
    p = np.stack([rng.uniform(-420, 420, n), rng.uniform(0, 700, n), rng.uniform(-300, 900, n)], 1)
    d = anim.unit((-0.5, -1.0, -0.25))
    s = (p[:, 1] + 190 * t) % 700
    h = p + d * (s - p[:, 1])[:, None] * 1.0
    h[:, 1] = 380 - s
    return h, h - d * 46


@scene("fleet", sun=(-0.7, 0.45, -0.55), floor=None, sky=(0.0, 0.0, 0.01), amb="deep")
def fleet(st):
    sun = (-0.7, 0.45, -0.55)
    st.render.SUN = anim.unit(sun)
    fx.Stars(st, n=2000, seed=3)
    fx.Planet(st, (-2500, -7600, 9000), 7000, spin=0.2)
    amatsu(st, sun, (0, 420, 2600))
    white_, black = shapes.luna_cruiser().voxels(), shapes.kurogane_cruiser().voxels()
    for i in range(5):
        for j in range(3):
            ship(st, white_, size=1.3, pos=(-420 + i * 90, -60 + j * 62, 40 + j * 40 + i * 70), yaw=70, sun=sun)
            ship(st, black, size=1.4, pos=(420 - i * 95, -40 + j * 66, 60 + j * 50 + i * 80), yaw=-70, sun=sun)
    ship(st, shapes.artemis().voxels(), size=2.0, pos=(-210, 10, -40), yaw=60, sun=sun)
    ship(st, shapes.kurogane_flagship().voxels(), size=2.0, pos=(230, 20, -60), yaw=-60, sun=sun)
    rain = fx.Sprites(st, "beam", order=30)
    rain.tag = "rain"

    def fall(t, pts, lines):
        for i, (h, q) in enumerate(zip(*missiles(t))):
            lines.append(("line", q, h, 1.6, (1.0, 0.25, 0.16, 0.95)))
    rain.add(fx.Func(fall))
    disc = fx.Sprites(st, "disc", blend="alpha", order=33)
    disc.tag = "burst"
    ring = fx.Sprites(st, "ring", order=34)
    ring.tag = "burst"
    r = np.random.default_rng(8)
    B = [(k * 0.085, r.uniform(-300, 300), r.uniform(-110, 200), r.uniform(-40, 420), r.uniform(18, 60)) for k in range(120)]

    def burst(t, pts, lines):
        for t0, x, y, z, s in B:
            a = t - t0
            if 0 <= a < 0.4:
                pts.append(((x, y, z), s * (0.6 + a), (1.0, 0.94, 0.8, 1.0) if a < 0.13 else (0.93, 0.14, 0.08, 1.0)))

    def rings(t, pts, lines):
        for t0, x, y, z, s in B:
            a = t - t0
            if 0 <= a < 0.9:
                pts.append(((x, y, z), s * (1 + a * 4), (1.0, 0.6, 0.4, (1 - a / 0.9))))
    disc.add(fx.Func(burst))
    ring.add(fx.Func(rings))
    L = ship(st, game_voxels(st, "luminous"), 13, sun=sun)
    path = lambda t: np.array([-6 + 5 * math.sin(t * 1.7), 18 + 7 * math.sin(t * 1.1 + 1), -150 + 95 * t])  # noqa: E731
    L.motion = lambda t: (path(t), anim.look_basis(path(t + 0.05) - path(t)).T @ anim.axis_angle((1, 0, 0), 90))
    L.tag = "lumi"
    b = fx.Sprites(st, "beam", order=31)
    b.tag = "lumi"
    b.add(fx.Beam(lambda t: (path(t), path(t - 0.22), 4, (0.55, 0.85, 1.0, 1.0))))


# 艦橋：連盟は白い円盤の甲板と柱の輪、帝国は赤い格子
@scene("bridge_u", sun=(0.5, 0.7, -0.5), sky=(0.05, 0.1, 0.3), fog=(0.05, 0.1, 0.3), density=0.003, shadow_col=(0.14, 0.2, 0.44),
       key_col=(1.0, 0.99, 0.96), fill_col=(0.62, 0.68, 0.95), rim_col=(0.2, 0.35, 0.7), amb="machine")
def bridge_u(st):
    g = geo(st, "bridge_u", shade=(0.16, 0.22, 0.46), side=(0.6, 0.68, 0.88))
    for k in range(7):
        g.ring((0, -0.25 - k * 0.5, 0), 6 + k * 5, 5, 0.5, WHITE if k % 2 == 0 else (0.3, 0.4, 0.72), n=90, cast=False)
    g.column((0, -0.5, 0), 6, 0.5, WHITE, n=72)
    for k in range(48):
        a = math.radians(k * 7.5)
        g.boxes((44 * math.cos(a), 30, 44 * math.sin(a)), (1.2, 70, 1.2), WHITE, cast=False)
    for y in (6, 14, 26, 42):
        g.ring((0, y, 0), 45, 0.8, 0.6, WHITE, n=96, cast=False)
    for k in range(24):
        a = math.radians(k * 15)
        g.boxes((5.6 * math.cos(a), 0.5, 5.6 * math.sin(a)), (0.05, 1.0, 0.05), INK, cast=False)
    g.ring((0, 1.02, 0), 5.6, 0.08, 0.06, INK, n=72, cast=False)
    g.done()


@scene("bridge_e", sun=(-0.5, 0.65, -0.55), sky=(0.13, 0.0, 0.01), fog=(0.13, 0.0, 0.01), density=0.006, shadow_col=(0.03, 0.0, 0.01),
       key_col=(1.0, 0.9, 0.85), fill_col=(0.5, 0.34, 0.42), rim_col=(1.0, 0.12, 0.08), amb="machine")
def bridge_e(st):
    g = geo(st, "bridge_e", shade=(0.14, 0.04, 0.06), side=(0.45, 0.22, 0.24))
    g.box(-80, 80, -1, 0, -60, 120, (0.16, 0.11, 0.13))
    g.grid(-60, 60, -40, 100, 4, 0.08, (0.95, 0.1, 0.07))
    for k in range(-8, 9):                                # 赤い格子の壁
        g.box(k * 7 - 0.4, k * 7 + 0.4, 0, 90, 50, 51, (0.9, 0.12, 0.08), cast=False)
    for y in range(0, 13):
        g.box(-60, 60, y * 7, y * 7 + 0.7, 50.1, 50.9, (0.9, 0.12, 0.08), cast=False)
    for s in (-1, 1):
        g.stairs((s * 14, 0, 8), 34, 8, 0.45, 0.8, (0.3, 0.2, 0.23), rail=(0.9, 0.12, 0.08))
        g.box(s * 24, s * 30, 0, 80, 0, 40, (0.2, 0.13, 0.16))
    g.done()


# ---------------------------------------------------------------------------
# アマツの外壁：地平線まで続く白い板の平原と、2 体の巨大なロボット
# ---------------------------------------------------------------------------
@scene("hull", sun=(-0.62, 0.42, -0.5), sky=(0.0, 0.0, 0.0), fog=(0.0, 0.0, 0.0), density=0.0, shadow_col=(0.03, 0.03, 0.06),
       key_col=(1.0, 0.98, 0.95), fill_col=(0.45, 0.48, 0.66), rim_col=(0.4, 0.4, 0.5), amb="deep")
def hull(st):
    sun = (-0.62, 0.42, -0.5)
    g = geo(st, "hull", shade=(0.07, 0.07, 0.13), side=(0.42, 0.42, 0.5))
    g.box(-900, 900, -1, 0, -900, 900, (0.86, 0.85, 0.82))
    g.grid(-300, 300, -300, 300, 20, 0.35, (0.35, 0.35, 0.4))
    r = np.random.default_rng(3)
    for k in range(150):
        x, z = r.uniform(-420, 420), r.uniform(-300, 600)
        if abs(x) < 80 and -150 < z < 70:
            continue
        w, d, h = r.choice([4, 8, 14]), r.choice([4, 8, 24]), r.choice([1, 2, 3, 26, 60], p=[0.4, 0.25, 0.2, 0.1, 0.05])
        g.box(x, x + w, 0, h, z, z + d, VERMILION if h > 20 and k % 3 == 0 else (0.8, 0.8, 0.8))
    g.done()
    fx.Stars(st, n=2200, seed=7)
    fx.Planet(st, (2400, -900, 5200), 2600, spin=0.3)
    A = ship(st, game_voxels(st, "robot"), 18, sun=sun)
    B = ship(st, game_voxels(st, "krobot"), 21, sun=sun)
    dash = lambda t, a, b: anim.expo_out(anim.remap(t, a, b))  # noqa: E731
    # 時刻：0〜 向かい合う／20〜 横へかわす／40〜 突っこむ／50〜 組み合ったまま
    A.motion = lambda t: ((-34 if t < 20 else -34 if t < 40 else -34 + 25 * dash(t, 40, 40.5) if t < 50 else -9.0, 0,
                           0 if t < 20 or t >= 40 else 16 * dash(t, 20, 20.35) - 32 * dash(t, 21.0, 21.35)), anim.yaw_pitch_roll(90, 14 if t >= 40 else 0))
    B.motion = lambda t: ((34 if t < 40 else 34 - 25 * dash(t, 40, 40.5) if t < 50 else 9.0, 0, 0), anim.yaw_pitch_roll(-90, 14 if t >= 40 else 0))
    A.tag, B.tag = "tsubame", "kaitai"
    m, rg = fx.Sprites(st, "beam", order=30), fx.Sprites(st, "disc", blend="alpha", order=32)
    m.tag = rg.tag = "shots"

    def shots(t, pts, lines):
        for k in range(10):
            a = (t - 20.0 - k * 0.16) / 0.55
            if 0 < a < 1.35:
                z = 16 if k < 5 else -16
                p0, p1 = np.array([30.0, 17, (k % 3 - 1) * 4]), np.array([-46.0, 4 + k % 4 * 3, (0 if k < 5 else 16) + (k % 3 - 1) * 5])
                p = p0 + (p1 - p0) * a + [0, 10 * math.sin(min(a, 1) * math.pi), 0]
                lines.append(("line", p + [9, 0.5, 0], p, 1.3, (1.0, 0.35, 0.15, 1.0)))
    m.add(fx.Func(shots))

    def hits(t, pts, lines):
        for k in range(10):
            a = t - 20.0 - k * 0.16 - 0.6
            if 0 <= a < 0.45:
                pts.append(((-48, 5 + k % 4 * 3, (0 if k < 5 else 16) + (k % 3 - 1) * 5), 7 + 26 * a, (1, 0.95, 0.85, 1) if a < 0.13 else (0.93, 0.16, 0.08, 1)))
    rg.add(fx.Func(hits))


# ---------------------------------------------------------------------------
# アマツの中心：回る巨大な輪の奥に地球。細い橋の上に椅子 1 つ
# ---------------------------------------------------------------------------
@scene("core", sun=(-0.62, 0.62, -0.12), sky=(0.10, 0.0, 0.0), fog=(0.16, 0.01, 0.01), density=0.0004, shadow_col=(0.05, 0.0, 0.01),
       key_col=(1.0, 0.8, 0.72), fill_col=(0.5, 0.3, 0.38), rim_col=(1.0, 0.25, 0.15), amb="alarm")
def core(st):
    g = geo(st, "core", shade=(0.16, 0.05, 0.07), side=(0.5, 0.24, 0.24))
    g.box(-2.2, 2.2, -0.5, 0, -160, 26, (0.75, 0.62, 0.58))
    g.box(-9, 9, -0.5, 0, 8, 26, (0.75, 0.62, 0.58))
    for s in (-1, 1):
        g.box(s * 2.1, s * 2.16, 1.0, 1.07, -160, 8, INK, cast=False)
        g.boxes([(s * 2.13, 0.5, -160 + k * 1.5) for k in range(112)], (0.04, 1.0, 0.04), INK, cast=False)
    g.box(-0.5, 0.5, 0, 0.42, 18.7, 19.5, INK)
    g.box(-0.5, 0.5, 0, 3.4, 19.5, 19.7, INK)
    g.done()
    for i, (n, sp) in enumerate(((9, 5.0), (8, -3.2))):     # 逆向きに回る輪
        h = Geo(st, sun=(-0.45, 0.6, 0.6), shade=(0.2, 0.05, 0.06), side=(0.55, 0.22, 0.2))
        for k in range(n):
            z = -150 + (k * 2 + i) * 26
            h.ring((0, 0, z), 70, 9, 9, (0.8, 0.7, 0.66) if k % 3 else (0.9, 0.12, 0.08), n=48, axis=(0, 0, 1))
            for a in range(0, 360, 30):
                e = np.array([math.cos(math.radians(a)), math.sin(math.radians(a)), 0])
                h.bar(e * 66 + [0, 0, z], e * 40 + [0, 0, z], 2.5, (0.8, 0.7, 0.66))
        h.done().motion = lambda t, sp=sp: (np.zeros(3), anim.axis_angle((0, 0, 1), sp * t))
    st.render.SUN = anim.unit((-0.45, 0.6, -0.3))
    fx.Planet(st, (0, -30, 700), 330, spin=0.6, seed=4)


# ---------------------------------------------------------------------------
# 計算室：軌道の輪が何重にも浮かぶ白い空間と、数字の床
# ---------------------------------------------------------------------------
@scene("calc", sun=(0.4, 0.8, -0.45), sky=(0.86, 0.93, 0.9), fog=(0.86, 0.93, 0.9), density=0.004, shadow_col=(0.42, 0.56, 0.56),
       key_col=(1.0, 1.0, 0.97), fill_col=(0.72, 0.84, 0.86), rim_col=(0.1, 0.15, 0.15), amb="hum")
def calc(st):
    g = geo(st, "calc", shade=(0.42, 0.56, 0.58), side=(0.76, 0.86, 0.86))
    g.box(-300, 300, -1, 0, -300, 300, (0.93, 0.96, 0.94))
    g.grid(-80, 80, -40, 160, 4, 0.05, (0.25, 0.45, 0.45))
    for k in range(16):                                   # らせんの階段
        for j in range(8):
            a = math.radians(k * 45 + j * 5.6)
            g.boxes((13 * math.cos(a), k * 2.4 + j * 0.3, 46 + 13 * math.sin(a)), (5, 0.25, 1.6), WHITE,
                    R=np.array([[math.cos(a), 0, -math.sin(a)], [0, 1, 0], [math.sin(a), 0, math.cos(a)]]), cast=False)
    g.column((0, 0, 46), 1.2, 60, VERMILION)
    g.done()
    for k in range(5):
        h = Geo(st, sun=(0.4, 0.8, -0.45), shade=(0.1, 0.25, 0.28), side=(0.2, 0.4, 0.42))
        h.ring((0, 0, 0), 22 + k * 7, 0.35, 0.35, (0.1, 0.34, 0.38) if k != 2 else VERMILION, n=140)
        h.done().motion = lambda t, k=k: ((0, 26, 46), anim.axis_angle((1, 0, 0), 20 + k * 25) @ anim.axis_angle((0, 0, 1), k * 40 + t * (12 - 5 * k)))
    img = card("0123456789\n3141592653\n5897932384\n6264338327\n9502884197\n1693993751", (235, 243, 239), (40, 110, 112), size=112, face="gothic")
    a = np.dstack([img, np.full(img.shape[:2], 255, np.uint8)])
    Picture(st, a, (0, 34, 120), 190, yaw=180)


# ---------------------------------------------------------------------------
# 法廷：空席だけの円形の階段が何十段も。底に証言台と 1 人
# ---------------------------------------------------------------------------
@scene("court", sun=(0.3, 0.9, -0.3), sky=(0.9, 0.86, 0.76), fog=(0.9, 0.86, 0.76), density=0.0022, shadow_col=(0.36, 0.26, 0.24),
       key_col=(1.0, 0.98, 0.93), fill_col=(0.76, 0.7, 0.76), rim_col=(0.2, 0.15, 0.1), amb="room")
def court(st):
    g = geo(st, "court", shade=(0.4, 0.3, 0.3), side=(0.74, 0.64, 0.58))
    g.column((0, -0.5, 0), 14, 0.5, (0.93, 0.9, 0.84), n=90)
    for k in range(34):
        r, y = 14 + k * 3, k * 1.6
        g.ring((0, y / 2 + 0.6, 0), r + 1.5, 3, y + 1.2, (0.86, 0.8, 0.7) if k % 2 else (0.72, 0.3, 0.22), n=120, a0=25, a1=335, cast=False)
        n = 24 + k * 5
        a = np.radians(np.linspace(30, 330, n))
        g.boxes(np.stack([np.sin(a) * (r + 1.6), np.full(n, y + 1.75), np.cos(a) * (r + 1.6)], 1), (0.7, 0.9, 0.7), INK, cast=False)
    for k in range(5):
        g.disc((0, 0), 5 - k, INK if k % 2 == 0 else (0.93, 0.9, 0.84), y=0.02 + k * 0.004)
    for x in (-1, 1):
        g.box(x * 0.8, x * 0.86, 0, 1.0, 0.6, 1.2, INK)
    g.box(-0.86, 0.86, 1.0, 1.06, 0.6, 1.2, INK)
    g.done()


# ---------------------------------------------------------------------------
# 残党の部屋：真っ暗な中の長い机と、1 つの灯り
# ---------------------------------------------------------------------------
@scene("nocturne", sun=(0.2, 0.95, 0.25), sky=(0.0, 0.0, 0.0), fog=(0.0, 0.0, 0.0), density=0.012, shadow_col=(0.0, 0.0, 0.0),
       key_col=(0.9, 0.85, 0.7), fill_col=(0.12, 0.12, 0.16), rim_col=(0.05, 0.05, 0.05), amb="deep")
def nocturne(st):
    g = geo(st, "nocturne", shade=(0.05, 0.05, 0.06), side=(0.12, 0.12, 0.13))
    g.disc((0, 0), 9, (0.62, 0.6, 0.54), n=90, y=0.0)
    g.box(-0.9, 0.9, 0.72, 0.8, -3, 30, (0.8, 0.78, 0.7))
    for k in range(12):
        for s in (-1, 1):
            g.box(s * 1.4, s * 1.9, 0, 0.45, k * 2.6 - 2, k * 2.6 - 1.4, (0.6, 0.58, 0.52))
            g.box(s * 1.85, s * 1.95, 0.45, 1.05, k * 2.6 - 2, k * 2.6 - 1.4, (0.6, 0.58, 0.52))
    g.done()


# ---------------------------------------------------------------------------
# 発射台：夜明けの水平な縞の空と、天を突くロケット
# ---------------------------------------------------------------------------
LIFT = 20.0                                                 # 舞台の時刻がこれを過ぎると上がりはじめる


def lift(t):
    return max(0.0, t - LIFT) ** 2 * 6.5


@scene("pad", sun=(0.72, 0.36, -0.5), sky=(0.98, 0.74, 0.66), fog=(0.98, 0.74, 0.66), density=0.0009, shadow_col=(0.34, 0.18, 0.34),
       key_col=(1.0, 0.95, 0.88), fill_col=(0.76, 0.66, 0.86), rim_col=(0.5, 0.25, 0.2), amb="wind")
def pad(st):
    sun = (0.72, 0.36, -0.5)
    g = geo(st, "pad", shade=(0.36, 0.22, 0.42), side=(0.78, 0.62, 0.68))
    g.box(-2500, 2500, -1, 0, -2500, 2500, (0.95, 0.88, 0.82))
    g.grid(-160, 160, -160, 160, 16, 0.14, (0.72, 0.5, 0.52))
    for k in range(24):                                   # 水平線まで並ぶ電柱と輪
        for s in (-1, 1):
            g.box(s * (40 + k * 4) - 0.5, s * (40 + k * 4) + 0.5, 0, 46, 60 + k * 44, 61 + k * 44, INK)
            for y in (36, 41):
                g.box(s * (40 + k * 4) - 6, s * (40 + k * 4) + 6, y, y + 0.6, 60 + k * 44, 61 + k * 44, INK)
    g.column((0, 0, 50), 16, 2.2, WHITE, n=72)
    for y in range(12):                                   # 塔
        g.box(17, 18, 2 + y * 9, 11 + y * 9, 45, 46, VERMILION)
        g.box(17, 18, 2 + y * 9, 11 + y * 9, 54, 55, VERMILION)
        g.box(17, 27, 10.4 + y * 9, 11 + y * 9, 45, 55, VERMILION)
        g.bar((17.5, 2 + y * 9, 45.5), (17.5, 11 + y * 9, 54.5), 0.5, WHITE)
    g.stairs((0, 0, 28), 8, 6, 0.28, 0.75, WHITE, rail=INK)
    g.done()
    for k in range(9):                                    # 空の縞
        d = Geo(st)
        d.boxes((0, 0, 0), (5200, 26 + k * 6, 2), [(1.0, 0.9, 0.78), (0.93, 0.46, 0.42)][k % 2], glow=True)
        d.done().origin = np.array([0, 90 + k * k * 12 + k * 30, 2600.0 + k])
    R = ship(st, game_voxels(st, "rocket"), 96, sun=sun)
    R.motion = lambda t: ((0, 2.2 + lift(t), 50), np.eye(3))
    fl, gl, sm = fx.Sprites(st, "beam", order=31), fx.Sprites(st, "glow", order=32), fx.Sprites(st, "smoke", blend="alpha", order=29)
    on = lambda t: t > LIFT - 0.6  # noqa: E731
    fl.add(fx.Beam(lambda t: ((0, 4 + lift(t), 50), (0, 2 + lift(t) - 46 - 3 * math.sin(t * 40), 50), 13, (1.0, 0.8, 0.5, 1.0)) if on(t) else None))
    gl.add(fx.Glow(lambda t: (0, 2 + lift(t), 48) if on(t) else None, 60, (1.0, 0.7, 0.4, 0.9)))
    J = np.random.default_rng(6).uniform(0, 1, (170, 3))

    def dust(t, pts, lines):
        for a, b, c in J:
            age = t - LIFT + 0.6 - c * 5
            if 0 < age < 6:
                r = 10 + 46 * anim.expo_out(min(age / 5, 1)) * (0.5 + b)
                th = a * 2 * math.pi
                pts.append(((r * math.cos(th), 3 + 9 * b + age * 1.5, 50 + r * math.sin(th)), 14 + age * 8, (1.0, 0.95, 0.93, 0.55 * (1 - age / 6)), a * 6))
    sm.add(fx.Func(dust))


# 誰もいない暗い空間（ミカガの管制室）：円い窓と地球
@scene("tower", sun=(0.6, 0.5, 0.6), sky=(0.01, 0.02, 0.06), fog=(0.01, 0.02, 0.06), density=0.0004, shadow_col=(0.01, 0.01, 0.03),
       key_col=(0.9, 0.92, 1.0), fill_col=(0.3, 0.34, 0.6), rim_col=(0.3, 0.45, 0.9), amb="room")
def tower(st):
    g = geo(st, "tower", shade=(0.08, 0.1, 0.24), side=(0.3, 0.36, 0.6))
    g.box(-60, 60, -1, 0, -60, 40, (0.2, 0.23, 0.36))
    for k in range(1, 9):
        g.ring((0, 0.02, 0), k * 4, 0.12, 0.02, (0.5, 0.6, 0.95), n=100, glow=True)
    for k in range(6):
        g.ring((0, 14, 34 + k * 5), 24 + k * 2.5, 2.5, 2, (0.62, 0.66, 0.82), n=96, axis=(0, 0, 1), cast=False)
    g.box(-0.45, 0.45, 0, 0.42, -0.6, 0.1, INK)
    g.box(-2.2, 2.2, 0.78, 0.84, 0.95, 1.7, (0.62, 0.66, 0.82))
    for x in (-2.0, 2.0):
        g.box(x - 0.05, x + 0.05, 0, 0.78, 1.2, 1.4, INK)
    g.done()
    st.render.SUN = anim.unit((-0.7, 0.4, -0.5))
    fx.Stars(st, n=1500, seed=2)
    fx.Planet(st, (0, 60, 900), 170, spin=0.6)


# ---------------------------------------------------------------------------
# 再加速：アマツを両軍の艦が下から押す。24 本の噴射の柱
# ---------------------------------------------------------------------------
@scene("push", sun=(-0.6, 0.5, -0.6), floor=None, sky=(0.0, 0.0, 0.01), amb="deep")
def push(st):
    sun = (-0.6, 0.5, -0.6)
    st.render.SUN = anim.unit(sun)
    fx.Stars(st, n=2000, seed=11)
    fx.Planet(st, (0, -8600, 3000), 7000, spin=0.2)
    up = lambda t: 1.2 * max(0.0, t - 2) ** 2  # noqa: E731
    A = amatsu(st, sun, axis=(1, 0, 0))
    A.motion = lambda t: ((0, up(t), 0), np.eye(3))
    a, b = shapes.luna_cruiser().voxels(), shapes.kurogane_cruiser().voxels()
    R = anim.axis_angle((1, 0, 0), -90)
    beam, glow = fx.Sprites(st, "beam", order=30), fx.Sprites(st, "glow", order=31)
    for k in range(24):                                   # 白と黒の艦が交互に 2 列
        x, z = -660 + (k // 2) * 120, -110 if k % 2 else 110
        y = -338 - 25 * (abs(z) > 0)
        s = ship(st, a if (k // 2 + k) % 2 else b, size=2.0, sun=sun, pivot=(0, 3, 52))
        s.motion = lambda t, x=x, y=y, z=z: ((x, y + up(t), z), R)
        t0 = 2.0 + (k % 7) * 0.05
        beam.add(fx.Beam(lambda t, x=x, y=y, z=z, t0=t0: ((x, y - 100 + up(t), z), (x, y - 100 + up(t) - 330 - 14 * math.sin(t * 31 + x), z), 40, (0.65, 0.88, 1.0, 1.0)) if t > t0 else None))
        glow.add(fx.Glow(lambda t, x=x, y=y, z=z, t0=t0: (x, y - 108 + up(t), z) if t > t0 else None, 130, (0.6, 0.8, 1.0, 0.8)))
