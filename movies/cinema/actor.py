"""VRM のキャラクター（役者）。骨の動き・揺れもの・陰影は描く側（movie_host.rs）が受け持ち、
ここではカットごとに「どこに・どの向きで・どんなポーズと表情で立つか」を決めて送る。"""
import math

import numpy as np

from . import anim
from .stage import DEV

SKINS = DEV / "mods" / "skinmodel(dummy)"

# 表情：VRoid の形の名前 → 重み
EXPR = {
    "calm": {},
    "smile": {"Fcl_MTH_Fun": 0.6, "Fcl_EYE_Fun": 0.35, "Fcl_BRW_Fun": 0.5},
    "joy": {"Fcl_ALL_Joy": 0.9},
    "grin": {"Fcl_MTH_Joy": 0.7, "Fcl_EYE_Fun": 0.3, "Fcl_BRW_Fun": 0.6},
    "angry": {"Fcl_ALL_Angry": 0.8},
    "glare": {"Fcl_BRW_Angry": 0.8, "Fcl_EYE_Angry": 0.6, "Fcl_MTH_Neutral": 0.4},
    "sad": {"Fcl_ALL_Sorrow": 0.8},
    "worry": {"Fcl_BRW_Sorrow": 0.8, "Fcl_EYE_Sorrow": 0.3},
    "wide": {"Fcl_EYE_Surprised": 0.7, "Fcl_BRW_Surprised": 0.6},
    "shock": {"Fcl_ALL_Surprised": 0.9},
    "half": {"Fcl_EYE_Close": 0.38},                       # 半目
    "closed": {"Fcl_EYE_Close": 1.0},
    "smirk": {"Fcl_MTH_Fun": 0.5, "Fcl_EYE_Close": 0.25, "Fcl_BRW_Angry": 0.3},
    "cry": {"Fcl_BRW_Sorrow": 1.0, "Fcl_EYE_Joy": 0.9, "Fcl_MTH_Sorrow": 0.6},
}
MOUTH = [("Fcl_MTH_A", 0.75), ("Fcl_MTH_O", 0.5), ("Fcl_MTH_I", 0.6), ("", 0), ("Fcl_MTH_E", 0.55), ("Fcl_MTH_A", 0.45),
         ("Fcl_MTH_U", 0.6), ("", 0)]


class Spec:
    """1 つのカットの中での、役者の居方。"""

    def __init__(self, pos=(0, 0, 0), yaw=0.0, pose=None, expr="calm", look=None, tilt=0.0, scale=1.0, flat=None, holo=None,
                 path=None, pose2=None, expr2=None, at=0.5, line=True, light=None, shadow=True, vel=None, basis=None,
                 wind=0.0, flying=False, speed=None):
        self.__dict__.update({k: v for k, v in locals().items() if k != "self"})

    def with_(self, **kw):
        d = {k: v for k, v in self.__dict__.items()}
        d.update(kw)
        return Spec(**d)


class Actor:
    def __init__(self, st, key):
        self.st, self.key = st, key
        self.id = st.host.new_id()
        info = st.host.call({"op": "actor", "id": self.id, "path": str(SKINS / f"{key}.vrm")})
        self.morphs = set(info["morphs"])
        self.height = info["head"]
        self.bones = None

    def hide(self):
        self.st.host.send({"op": "pose", "id": self.id, "show": False})

    def pose(self, sp, light, t, u, talk, cam, eye, warm=0, dt=1 / 30, seed=0, get=False, floor=0.0, sun=(0.4, 0.7, -0.5)):
        """t：カットの頭からの秒、u：0〜1、talk：口を動かすか、eye：カメラの位置（look="cam" のとき）。"""
        from scenes.cast import POSES
        P = lambda p: dict(POSES[p]) if isinstance(p, str) else dict(p or {})  # noqa: E731
        k = anim.smoother(anim.remap(t, sp.at, sp.at + 0.35)) if sp.pose2 is not None or sp.expr2 else 0.0
        ps = P(sp.pose)
        if sp.pose2 is not None:
            ps = blend(ps, P(sp.pose2), k)
        pos, yaw = (sp.path(t) if sp.path else (sp.pos, sp.yaw))
        pos = np.asarray(pos, float)
        vel = np.zeros(3)
        if sp.path:
            vel = (pos - np.asarray(sp.path(t - dt)[0], float)) / dt
        if sp.speed:
            vel = np.array([math.sin(math.radians(yaw)), 0, math.cos(math.radians(yaw))]) * sp.speed
        a = math.radians(yaw)
        face = np.array([math.sin(a), 0.0, math.cos(a)])
        B = np.stack([np.cross([0, 1, 0], face), [0.0, 1.0, 0.0], face])
        if sp.basis is not None:                          # 体ごと傾ける（宙に浮く・横になる）
            B = B @ np.asarray(sp.basis, float).T
        look = eye if isinstance(sp.look, str) else sp.look
        if look is not None:
            head = np.asarray(self.bones["head"]) if self.bones else pos + B[1] * self.height * sp.scale
            d = B @ anim.unit(np.asarray(look, float) - head)
            hy, hp = np.clip(math.atan2(d[0], d[2]), -1.15, 1.15), np.clip(math.atan2(d[1], math.hypot(d[0], d[2])), -0.6, 0.6)
            ps["head"] = (math.sin(hy) * math.cos(hp), math.sin(hp), math.cos(hy) * math.cos(hp))
        ps["tilt"] = ps.get("tilt", 0.0) + math.radians(sp.tilt)
        ex = {}
        E = lambda e: EXPR[e] if isinstance(e, str) else (e or {})  # noqa: E731
        for e, w in ((sp.expr, 1 - k if sp.expr2 else 1.0), (sp.expr2, k)):
            for n, v in E(e).items():
                ex[n] = ex.get(n, 0) + v * w
        # まばたき（カットの頭の 0.5 秒はしない）。口は 1 秒 8 回、形を切りかえる
        b = (t + seed * 0.73) % 3.3 - 2.6
        if t > 0.5 and 0 <= b < 0.17 and ex.get("Fcl_EYE_Close", 0) < 0.8 and not ex.get("Fcl_EYE_Joy"):
            ex["Fcl_EYE_Close"] = 1 - abs(b - 0.07) / 0.1
        if talk:
            n, w = MOUTH[(int(t * 9) * 5 + seed * 3) % 8]
            for m in [m for m in ex if m.startswith("Fcl_MTH")]:
                ex[m] *= 0.35
            if n:
                ex[n] = max(ex.get(n, 0), w)
        L = {**light, **(sp.light or {})}
        op = {"op": "pose", "id": self.id, "pos": pos.tolist(), "basis": B.tolist(), "scale": sp.scale, "cam": list(map(float, cam)),
              "pose": {n: (list(map(float, v)) if isinstance(v, (tuple, list, np.ndarray)) else v) for n, v in ps.items() if n != "seated"},
              "seated": bool(ps.get("seated")), "flying": sp.flying, "vel": vel.tolist(), "dt": dt, "warm": warm, "t": t,
              "expr": {n: float(v) for n, v in ex.items() if n in self.morphs}, "line": 0.0011 if sp.line else 0.0,
              "key": list(map(float, sun)), **L}
        if sp.flat is not None:
            op["flat"] = list(sp.flat)
        if sp.holo is not None:
            op["holo"] = sp.holo(t) if callable(sp.holo) else sp.holo
        elif sp.shadow and floor is not None:
            op["shadow"] = {"y": floor, "dir": [-float(x) for x in sun], "col": L.get("shadow_col", (0.1, 0.1, 0.16))}
        if get:
            self.bones = self.st.host.call(op)
            return self.bones
        self.st.host.send(op)


STAND = {"arm_l": (0.25, -1.0, 0.05), "arm_r": (0.25, -1.0, 0.05), "fore_l": (0.15, -1.0, 0.15), "fore_r": (0.15, -1.0, 0.15),
         "head": (0.0, 0.0, 1.0), "chest": (0.0, 1.0, 0.0), "spine": (0.0, 1.0, 0.0), "tilt": 0.0, "twist": 0.0, "bob": 0.0}


def blend(a, b, k):
    out = {}
    for key in set(a) | set(b):
        va, vb = a.get(key, STAND.get(key)), b.get(key, STAND.get(key))
        if va is None or vb is None or isinstance(va, (str, bool)):
            out[key] = (vb if k > 0.5 else va) if va is not None and vb is not None else (va if vb is None else vb)
        elif isinstance(va, (tuple, list, np.ndarray)):
            va, vb = anim.unit(va), anim.unit(vb)
            out[key] = tuple(va + (vb - va) * k)
        else:
            out[key] = va + (vb - va) * k
    return out
