"""撮影所：物（箱で作る舞台・ブロックの船・光・役者）を置いて、1 コマずつ描く。

位置はすべてワールド座標（m）で書く。描くときはゲームと同じ「浮動原点」で、カメラの位置を原点にしてから
渡す（遠くても精度が落ちない）。描くのはゲームと同じ Rust の画面（host.py → dev/examples/movie_host.rs）。
"""
import math

import numpy as np

from . import anim
from .host import DEV, Host  # noqa: F401  （DEV は場面のファイルから使う）

# ブロックの船・小道具の素材（色だけ。1 より大きい値は光って見える）
MATERIALS = {
    "m_white": [0.92, 0.93, 0.95], "m_gray": [0.55, 0.58, 0.63], "m_dark": [0.22, 0.23, 0.27],
    "m_black": [0.10, 0.105, 0.125], "m_red": [0.82, 0.12, 0.1], "m_navy": [0.13, 0.2, 0.42],
    "m_gold": [0.86, 0.66, 0.25], "m_panel": [0.42, 0.46, 0.52], "m_wine": [0.42, 0.04, 0.06],
    "m_wood": [0.5, 0.33, 0.2], "m_cream": [0.86, 0.82, 0.74],
    "g_cyan": [0.9, 2.4, 2.8], "g_blue": [0.7, 1.4, 3.2], "g_red": [3.0, 0.35, 0.25], "g_amber": [3.0, 1.8, 0.5],
    "g_white": [2.6, 2.6, 2.7], "g_screen": [0.3, 1.0, 1.35], "g_dim": [0.3, 0.75, 0.95],
}


def quad_tris(n):
    k = np.arange(n, dtype=np.uint32)[:, None] * 4
    return np.concatenate([k, k + 1, k + 2, k, k + 2, k + 3], 1).reshape(-1, 3)


class Node:
    """描く物 1 つの、置き方と描き方（fx.py が使う形）。"""

    def __init__(self, st):
        self.h, self.id = st.host, st.host.new_id()
        self.p = {"two_sided": True, "depth_write": True}
        self._dirty, self._shown = True, None
        self.h.send({"op": "mesh", "id": self.id, "at": 0, "n": 0})

    def _set(self, **kw):
        self.p.update(kw)
        self.h.send({"op": "props", "id": self.id, **self.p})

    def setTexture(self, tex, _pri=0):
        self._set(tex0=tex)

    def setDepthWrite(self, on):
        self._set(depth_write=on)

    def setBin(self, _kind, order):
        self._set(bin=order)

    def setBlendAdd(self, on):
        self._set(add=on, depth_write=not on)

    def setTransparency(self, on):
        self._set(blend=on)

    def setTwoSided(self, on):
        self._set(two_sided=on)

    def setMat(self, m):
        self.h.send({"op": "node", "id": self.id, "mat": [float(x) for x in m]})

    def setPos(self, x, y, z):
        self.setMat([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, x, y, z, 1])

    def tint(self, r, g, b, a=1.0):
        self.h.send({"op": "node", "id": self.id, "tint": [r, g, b, a]})

    def show(self, on=True):
        if on != self._shown:
            self._shown = on
            self.h.send({"op": "node", "id": self.id, "show": bool(on)})


class DynamicMesh:
    def __init__(self, st, _name=""):
        self.st, self.np = st, Node(st)

    def set(self, v, tris=None):
        h = self.st.host
        v = np.asarray(v, np.float32)
        op = {"op": "mesh", "id": self.np.id, "at": h.put(v), "n": int(v.size)}
        if tris is not None:
            tris = np.asarray(tris, np.uint32)
            op["ta"], op["tn"] = h.put(tris), int(tris.size)
        elif not len(v):
            op["ta"], op["tn"] = 0, 0
        h.send(op)


class _Render:
    """fx.py が使う入口（光の向き・メッシュ）。"""
    DynamicMesh = DynamicMesh
    quad_tris = staticmethod(quad_tris)
    SUN = anim.unit((0.5, 0.6, -0.6))


class Stage:
    def __init__(self, w, h, fps=30, far=60000.0):
        self.host = Host(w, h)
        self.w, self.h, self.fps, self.far = w, h, fps, far
        self.render = _Render()
        self.root = self
        self.scene = None             # いま組み立てている舞台（足した物はここに入る）
        self.items = []               # [(物, 舞台)]
        self.cam_pos, self.cam_basis, self.vfov = np.zeros(3), np.eye(3), 35.0
        self._sprite_tex = {}

    def add(self, it):
        self.items.append((it, self.scene))
        return it

    # --- カメラ -----------------------------------------------------------
    def camera(self, c, clear=(0, 0, 0), fog=None, density=0.0):
        pos = np.asarray(c.pos, float)
        d = np.asarray(c.target, float) - pos
        self.cam_basis = B = anim.look_basis(d, c.up, c.roll)
        self.cam_pos, self.vfov = pos, float(c.fov)
        focus = float(np.linalg.norm(d)) if c.focus is None else c.focus
        self.host.send({"op": "camera", "fwd": B[2].tolist(), "up": B[1].tolist(), "fov": self.vfov, "near": 0.05,
                        "focus": max(focus, 0.05), "aperture": float(c.aperture), "max_blur": 28.0 if c.aperture else 0.0,
                        "clear": list(clear), "fog": list(fog if fog is not None else clear), "density": density})

    def draw(self, scene, t, hide=()):
        """舞台 scene の物だけを出して、時刻 t の画（高さ×幅×3 の uint8）を返す。"""
        for it, sc in self.items:
            on = (sc is scene or sc is None) and getattr(it, "tag", None) not in hide
            for n in nodes_of(it):
                n.show(on)
            if on:
                it.update(t, self.cam_pos)
        self.host.send({"op": "render"})
        _, px = self.host.flush()
        return np.frombuffer(px, np.uint8).reshape(self.h, self.w, 3)

    # --- テクスチャ --------------------------------------------------------
    def texture(self, rgba, nearest=False):
        rgba = np.asarray(rgba, np.uint8)
        i = self.host.new_id()
        h, w = rgba.shape[:2]
        self.host.send({"op": "tex", "id": i, "w": w, "h": h, "at": self.host.put(rgba[::-1]), "nearest": nearest})
        return i

    def sprite_texture(self, kind="glow"):
        """光の玉・煙・火花のテクスチャ（作ったものを使い回す）。"""
        if kind not in self._sprite_tex:
            n = 128
            yy, xx = np.mgrid[0:n, 0:n]
            r = np.hypot(xx - n / 2 + 0.5, yy - n / 2 + 0.5) / (n / 2)
            if kind == "glow":
                a = np.clip(1 - r, 0, 1) ** 2.2 + np.clip(1 - r * 3.0, 0, 1) * 0.6
            elif kind == "disc":
                a = np.clip((0.97 - r) * n / 3, 0, 1)
            elif kind == "smoke":
                import cv2
                nz = cv2.resize(np.random.default_rng(3).standard_normal((16, 16)), (n, n), interpolation=cv2.INTER_CUBIC)
                a = np.clip(1 - r, 0, 1) ** 1.5 * (0.8 + 0.25 * nz)
            elif kind == "beam":
                u, v = np.abs(xx - n / 2 + 0.5) / (n / 2), np.abs(yy - n / 2 + 0.5) / (n / 2)
                a = (np.clip(1 - u, 0, 1) ** 1.6 + np.clip(1 - u * 3, 0, 1) * 0.8) * np.clip((1 - v) * 8, 0, 1)
            elif kind == "line":
                a = np.ones((n, n))
            elif kind == "ring":
                a = np.exp(-((r - 0.82) / 0.07) ** 2)
            else:
                a = np.clip(1 - r, 0, 1) ** 4
            img = np.full((n, n, 4), 255, np.uint8)
            img[..., 3] = (np.clip(a, 0, 1) * 255).astype(np.uint8)
            self._sprite_tex[kind] = self.texture(img)
        return self._sprite_tex[kind]


def nodes_of(it):
    return [x.np for x in vars(it).values() if isinstance(x, DynamicMesh)]


# ---------------------------------------------------------------------------
# 舞台：箱・柱・階段・輪を並べた、色の面だけの幾何学の空間
# ---------------------------------------------------------------------------
_F = [((1, 0, 0), (0, 1, 0), (0, 0, 1)), ((-1, 0, 0), (0, 0, 1), (0, 1, 0)), ((0, 1, 0), (0, 0, 1), (1, 0, 0)),
      ((0, -1, 0), (1, 0, 0), (0, 0, 1)), ((0, 0, 1), (1, 0, 0), (0, 1, 0)), ((0, 0, -1), (0, 1, 0), (1, 0, 0))]
_FN = np.array([f[0] for f in _F], float)
_FV = np.array([[np.array(n) + np.array(u) * a + np.array(w) * b for a, b in ((-1, -1), (1, -1), (1, 1), (-1, 1))]
                for n, u, w in _F], float) * 0.5


class Geo:
    """箱の集まり。面は「日の当たる面」「横の面」「影の面」の 3 段の色で塗り分ける（なだらかな陰影は付けない）。
    floor を渡すと、箱の影をその高さの床に落とす（影も 1 色のべた塗り）。"""

    def __init__(self, st, sun=(0.5, 0.7, -0.5), shade=(0.36, 0.38, 0.5), side=None, floor=None, shadow=(0.1, 0.1, 0.16)):
        self.st, self.sun, self.shade = st, anim.unit(sun), np.asarray(shade, float)
        self.side = np.asarray(side, float) if side is not None else (self.shade + 1) / 2
        self.floor, self.shadow = floor, shadow
        self.V, self.T, self.n, self.casters = [], [], 0, []
        self.mesh = None
        self.motion = None                 # t → (位置, 回転行列)。全体を動かすとき
        self.origin = np.zeros(3)

    def lit(self, nrm):
        d = np.asarray(nrm) @ self.sun
        return np.where((d > 0.45)[..., None], 1.0, np.where((d > 0.02)[..., None], self.side, self.shade))

    def _push(self, P, N, C, T, glow=False):
        v = np.zeros((len(P), 12), np.float32)
        v[:, :3], v[:, 3:6] = P, N
        v[:, 6:9] = np.asarray(C) * (1.0 if glow else self.lit(N))
        v[:, 9] = 1
        self.V.append(v)
        self.T.append(np.asarray(T, np.uint32) + self.n)
        self.n += len(P)

    def boxes(self, c, s, col, R=None, glow=False, cast=True):
        """c：中心 (n,3)、s：大きさ (3,) か (n,3)、col：色 (3,) か (n,3)、R：回転（全部に共通か (n,3,3)）。"""
        c = np.atleast_2d(np.asarray(c, float))
        n = len(c)
        s = np.broadcast_to(np.asarray(s, float), (n, 3))
        R = np.broadcast_to(np.eye(3) if R is None else np.asarray(R, float), (n, 3, 3))
        P = np.einsum("nij,nfkj->nfki", R, _FV[None] * s[:, None, None]) + c[:, None, None]
        N = np.broadcast_to(np.einsum("nij,fj->nfi", R, _FN)[:, :, None], P.shape)
        C = np.broadcast_to(np.broadcast_to(np.asarray(col, float), (n, 3))[:, None, None], P.shape)
        self._push(P.reshape(-1, 3), N.reshape(-1, 3), C.reshape(-1, 3), quad_tris(n * 6), glow)
        if cast and self.floor is not None and not glow:
            self.casters += list(P.reshape(n, -1, 3))
        return self

    def box(self, x0, x1, y0, y1, z0, z1, col, **k):
        return self.boxes([(x0 + x1) / 2, (y0 + y1) / 2, (z0 + z1) / 2], [abs(x1 - x0), abs(y1 - y0), abs(z1 - z0)], col, **k)

    def bar(self, a, b, w, col, h=None, **k):
        """a から b への棒（太さ w × h）。"""
        a, b = np.asarray(a, float), np.asarray(b, float)
        B = anim.look_basis(b - a)
        return self.boxes((a + b) / 2, [w, h or w, np.linalg.norm(b - a)], col, R=B.T, **k)

    def ring(self, c, r, w, h, col, n=96, axis=(0, 1, 0), a0=0.0, a1=360.0, **k):
        """輪（半径 r、幅 w、厚さ h。軸は axis）。a0〜a1 度だけなら弧。"""
        B = anim.look_basis(axis, (0, 0, 1) if abs(axis[1]) > 0.9 else (0, 1, 0))
        th = np.radians(np.linspace(a0, a1, n, endpoint=False) + (a1 - a0) / n / 2)
        rad = np.cos(th)[:, None] * B[0] + np.sin(th)[:, None] * B[1]
        tan = -np.sin(th)[:, None] * B[0] + np.cos(th)[:, None] * B[1]
        R = np.stack([rad, np.broadcast_to(B[2], rad.shape), tan], 2)
        seg = 2 * math.pi * (r + w / 2) * abs(a1 - a0) / 360 / n * 1.02
        return self.boxes(np.asarray(c, float) + rad * r, [w, h, seg], col, R=R, **k)

    def column(self, c, r, h, col, n=40, r1=None, glow=False):
        """丸い柱（上の半径 r1）。c は底の中心。"""
        r1 = r if r1 is None else r1
        th = np.linspace(0, 2 * math.pi, n, endpoint=False)
        e = np.stack([np.cos(th), np.zeros(n), np.sin(th)], 1)
        c = np.asarray(c, float)
        a, b = c + e * r, c + e * r1 + [0, h, 0]
        q = np.stack([a, b, np.roll(b, -1, 0), np.roll(a, -1, 0)], 1).reshape(-1, 3)
        m = e + np.roll(e, -1, 0)
        N = np.repeat(m / np.linalg.norm(m, axis=1, keepdims=True), 4, 0)
        self._push(q, N, np.broadcast_to(col, q.shape), quad_tris(n), glow)
        i = np.arange(n)
        for p, y in ((b, 1.0), (a, -1.0)):
            P = np.vstack([p, p.mean(0)])
            self._push(P, np.tile([0, y, 0], (n + 1, 1)), np.broadcast_to(col, P.shape),
                       np.stack([i, np.roll(i, -1), np.full(n, n)], 1), glow)
        if self.floor is not None and not glow:
            self.casters.append(np.vstack([a, b]))
        return self

    def poly(self, pts, col, y=0.02, glow=True):
        """床に置く平らな多角形（凸）。"""
        p = np.array([[a, y, b] for a, b in pts], float)
        i = np.arange(1, len(p) - 1)
        self._push(p, np.tile([0, 1, 0], (len(p), 1)), np.broadcast_to(col, p.shape), np.stack([i * 0, i, i + 1], 1), glow)
        return self

    def disc(self, c, r, col, n=72, y=0.02, glow=True):
        th = np.linspace(0, 2 * math.pi, n, endpoint=False)
        return self.poly([(c[0] + r * math.cos(a), c[1] + r * math.sin(a)) for a in th], col, y, glow)

    def grid(self, x0, x1, z0, z1, step, w, col, y=0.015):
        """床の格子の線。"""
        xs, zs = np.arange(x0, x1 + 1e-6, step), np.arange(z0, z1 + 1e-6, step)
        self.boxes([(x, y, (z0 + z1) / 2) for x in xs], [w, 0.01, z1 - z0], col, glow=True)
        return self.boxes([((x0 + x1) / 2, y, z) for z in zs], [x1 - x0, 0.01, w], col, glow=True)

    def stairs(self, p, n, w, rise, run, col, yaw=0.0, solid=True, rail=None):
        """階段：p は 1 段目の手前の真ん中、yaw の向きへ上る。rail：手すりの色。"""
        f = np.array([math.sin(math.radians(yaw)), 0, math.cos(math.radians(yaw))])
        r = np.cross([0, 1, 0], f)
        R = np.stack([r, [0, 1, 0], f], 1)
        i = np.arange(n)[:, None]
        hs = (i + 1) * rise if solid else np.full((n, 1), rise)
        c = np.asarray(p, float) + f * run * (i + 0.5) + np.array([0, 1, 0]) * ((i + 1) * rise - hs / 2)
        self.boxes(c, np.hstack([np.full((n, 1), w), hs, np.full((n, 1), run)]), col, R=R, cast=False)
        if rail is not None:
            for s in (-1, 1):
                o = np.asarray(p, float) + r * s * (w / 2 - 0.05)
                top = o + f * run * n + np.array([0, rise * n, 0])
                self.bar(o + [0, 0.95, 0], top + [0, 0.95, 0], 0.05, rail, cast=False)
                self.boxes(o + f * run * (i + 0.5) + np.array([0, 1, 0]) * ((i + 1) * rise + 0.45), [0.03, 0.95, 0.03], rail, cast=False)
        return self

    def done(self):
        if self.casters:
            d = self.sun
            Q = []
            import cv2
            for P in self.casters:
                if P[:, 1].max() <= self.floor + 0.05:           # 床そのものは影を落とさない
                    continue
                p = P[P[:, 1] >= self.floor - 1e-3]
                if len(p) < 3 or np.ptp(P[:, 1]) < 0.02:
                    continue
                q = p - d * ((p[:, 1:2] - self.floor) / d[1])
                hull = cv2.convexHull(q[:, [0, 2]].astype(np.float32))[:, 0]
                if len(hull) >= 3:
                    Q.append(hull)
            for k, h in enumerate(Q):
                self.poly(h, self.shadow, self.floor + 0.01)
        self.mesh = DynamicMesh(self.st)
        self.mesh.set(np.vstack(self.V), np.vstack(self.T))
        self.V = self.T = self.casters = None
        return self.st.add(self)

    def update(self, t, origin):
        p, R = self.motion(t) if self.motion else (self.origin, np.eye(3))
        R, c = np.asarray(R, float).T, np.asarray(p, float) - origin
        self.mesh.np.setMat([*R[0], 0, *R[1], 0, *R[2], 0, *c, 1])


class Ship(Geo):
    """ブロックの構築物（船・ロケットなど）。voxels：[(格子, 素材の名前か色, …)]。前 = +Z。ブロックごとに細い縁の線が付く。"""

    def __init__(self, st, voxels, size=1.0, pivot=None, sun=(0.5, 0.7, -0.5), shade=(0.3, 0.32, 0.45), side=None):
        super().__init__(st, sun, shade, side)
        cells = {tuple(int(x) for x in v[0]): v[1] for v in voxels}
        P = np.array(list(cells))
        col = np.array([MATERIALS[m] if isinstance(m, str) else m for m in cells.values()], float)
        self.size = size
        self.pivot = (P.min(0) + P.max(0)) / 2 if pivot is None else np.asarray(pivot, float)
        self.lo, self.hi = ((P.min(0) - 0.5 - self.pivot) * size, (P.max(0) + 0.5 - self.pivot) * size)
        lo = P.min(0) - 1
        occ = np.zeros(P.max(0) - lo + 2, bool)
        occ[tuple((P - lo).T)] = True
        for f in range(6):
            n = _FN[f]
            q = P - lo + n.astype(int)
            open_ = ~occ[tuple(q.T)]
            p, c = P[open_], col[open_]
            if not len(p):
                continue
            v = np.zeros((len(p) * 4, 12), np.float32)
            v[:, :3] = ((p[:, None] - self.pivot + _FV[f][None]) * size).reshape(-1, 3)
            v[:, 3:6] = n
            glow = (c.max(1) > 1.0)[:, None]
            v[:, 6:9] = np.repeat(np.where(glow, c, c * self.lit(n[None])), 4, 0)
            v[:, 9] = 1
            v[:, 10:12] = np.tile([(0, 0), (1, 0), (1, 1), (0, 1)], (len(p), 1))
            self.V.append(v)
            self.T.append(quad_tris(len(p)) + self.n)
            self.n += len(v)
        self.done()
        if not hasattr(st, "_edge"):
            e = np.full((64, 64, 4), 255, np.uint8)
            for k, b in ((0, 205), (1, 230)):
                e[k, :, :3] = e[-1 - k, :, :3] = e[:, k, :3] = e[:, -1 - k, :3] = b
            st._edge = st.texture(e)
        self.mesh.np.setTexture(st._edge)
        self.visible = None                       # t → bool

    def update(self, t, origin):
        if self.visible is not None:
            self.mesh.np.show(bool(self.visible(t)))
        super().update(t, origin)

    def world(self, t, local):
        """形の中の位置（m、pivot から）→ ワールド。"""
        p, R = self.motion(t) if self.motion else (self.origin, np.eye(3))
        return np.asarray(p, float) + np.asarray(R, float) @ np.asarray(local, float)


def game_voxels(st, name, recolor=None):
    """ゲームの構築物（物語の舞台と同じ形）のブロック。recolor(def, 色) で色を差しかえられる。"""
    out = []
    for x, y, z, r, g, b, d in st.host.call({"op": "voxels", "name": name}):
        c = (r, g, b)
        out.append(((x, y, z), recolor(d, c) if recolor else c))
    return out


class Picture:
    """空間に立てる 1 枚の画（画面・写真・看板）。c は中心、yaw の向きを向く。glow：光って見える。"""

    def __init__(self, st, rgba, c, w, yaw=0.0, pitch=0.0, add=False):
        h = w * rgba.shape[0] / rgba.shape[1]
        self.mesh = DynamicMesh(st)
        v = np.zeros((4, 12), np.float32)
        v[:, :2] = [(-w / 2, -h / 2), (w / 2, -h / 2), (w / 2, h / 2), (-w / 2, h / 2)]
        v[:, 5], v[:, 6:10] = 1, 1
        v[:, 10:12] = [(1, 1), (0, 1), (0, 0), (1, 0)]          # 表（+Z の側）から見て左右が正しい向き
        self.mesh.set(v, quad_tris(1))
        self.mesh.np._set(tex0=st.texture(rgba), blend=not add, add=add, depth_write=not add, bin=5)
        self.c, self.R = np.asarray(c, float), anim.yaw_pitch_roll(yaw, pitch)
        self.motion = None
        st.add(self)

    def update(self, t, origin):
        p, R = self.motion(t) if self.motion else (self.c, self.R)
        R, c = np.asarray(R).T, np.asarray(p, float) - origin
        self.mesh.np.setMat([*R[0], 0, *R[1], 0, *R[2], 0, *c, 1])
