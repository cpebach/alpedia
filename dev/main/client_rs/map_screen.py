"""K：マップ（A-27）。上のタブで「地図」と「軌道」を切り替える。

- 地図：訪れた場所（MOD の map_places：大都市・街・村・港・名所など）と、両端の場所を訪れた路線（map_routes）。
  惑星を、見ている所を真ん中にした正距方位図法で描く（ホイール・＋／－で拡大縮小。いちばん縮めると惑星全体）
- 軌道：KSP の軌道図のように、今の軌道（予測の線）・遠点 Ap と近点 Pe・惑星の今の位置と公転の円（World.orbit_map）

値（訪れた場所・軌道の計算）は Rust（World.map_places / map_routes / orbit_map）。ここは並べて描くだけ。
"""
import math
import time

import numpy as np

from .. import native

_c = native.require()
Screen = _c.Screen

WHITE = (1, 1, 1, 1)
GREY = (0.75, 0.75, 0.75, 1)
DIM = (0.55, 0.58, 0.62, 1)
TAB_ON, TAB_OFF = (0.3, 0.45, 0.65, 1), (0.18, 0.2, 0.25, 1)

# 場所の種類：名前・色
KINDS = {
    "megacity": ("大都市", (1.0, 0.85, 0.3)),
    "industrial": ("工業地帯", (0.85, 0.55, 0.35)),
    "city": ("街", (0.95, 0.5, 0.95)),
    "orbit": ("軌道都市", (0.85, 0.45, 1.0)),
    "village": ("村", (0.6, 0.95, 0.55)),
    "farm": ("農場", (0.75, 0.9, 0.4)),
    "residential": ("住宅地", (0.7, 0.8, 0.95)),
    "mine": ("鉱山", (0.75, 0.65, 0.55)),
    "port": ("港", (0.35, 0.75, 1.0)),
    "landmark": ("名所", (1.0, 0.45, 0.4)),
    "base": ("基地", (0.8, 0.8, 0.85)),
}
ROUTE_COL = {"rail": (1.0, 0.62, 0.25, 0.95), "ferry": (0.35, 0.8, 1.0, 0.9), "road": (0.75, 0.75, 0.75, 0.8)}
BIG = ("megacity", "city", "orbit", "landmark", "port")

# 地図の枠
MX, MY, MH = -0.2, -0.03, 0.39          # 真ん中と半分の大きさ


def fmt_dist(m):
    m = float(m)
    if abs(m) < 1000:
        return f"{m:.0f} m"
    if abs(m) < 1e6:
        return f"{m / 1000:.1f} km"
    return f"{m / 1000:,.0f} km"


def fmt_time(s):
    if s is None:
        return "-"
    s = int(max(0, s))
    h, r = divmod(s, 3600)
    mi, se = divmod(r, 60)
    if h:
        return f"{h}時間{mi:02d}分{se:02d}秒"
    if mi:
        return f"{mi}分{se:02d}秒"
    return f"{se}秒"


def _unit(v):
    v = np.asarray(v, float)
    n = float(np.linalg.norm(v))
    return v / n if n > 1e-12 else v


def _clip_lines(pts, box):
    """点の列を枠 box=(x0, y0, x1, y1) の中だけの折れ線に分ける"""
    x0, y0, x1, y1 = box
    out, cur = [], []
    for x, y in pts:
        if x0 <= x <= x1 and y0 <= y <= y1 and math.isfinite(x) and math.isfinite(y):
            cur.append((x, y))
        else:
            if len(cur) > 1:
                out.append(cur)
            cur = []
    if len(cur) > 1:
        out.append(cur)
    return out


class MapScreen(Screen):
    def __init__(self, ui, viewer):
        super().__init__(ui)
        self.v = viewer
        self.w = viewer.w
        self.tab = "map"
        self.sel = None              # 選んだ場所の id
        # 地図
        self.planet = None           # 惑星の番号
        self.center = None           # 真ん中の向き（惑星の中心から。単位ベクトル）
        self.view = math.pi          # 枠の半分に映る角度（ラジアン）
        # 軌道
        self.focus = None            # 真ん中の天体の番号（None は今いる天体）
        self.yaw, self.pitch = 0.0, 0.0
        self.ozoom = 1.0
        self._t = 0.0
        self._data = None
        p = self.w.player.pos
        self.planet = self.w.nearest_planet_index(np.asarray(p, float).tolist())

    # ================================================================ 共通
    def build(self):
        self.clear()
        self.button("", 0, 0, 3, 2, lambda: None, color=(0, 0, 0, 0.55))
        self.panel(-0.70, 0.47, 0.70, -0.47)
        self.text("マップ", -0.67, 0.455, 0.03, WHITE)
        for k, (tid, name) in enumerate((("map", "地図"), ("orbit", "軌道"))):
            self.button(name, -0.42 + k * 0.13, 0.43, 0.12, 0.042, lambda t=tid: self.set_tab(t),
                        color=TAB_ON if self.tab == tid else TAB_OFF, size=0.019)
        self.button("閉じる（Esc / K）", 0.56, 0.43, 0.24, 0.042, self.close, color=(0.2, 0.45, 0.3, 1), size=0.017)
        if self.tab == "map":
            self._build_map()
        else:
            self._data = self.w.orbit_map()
            self._t = time.monotonic()
            self._build_orbit()

    def set_tab(self, t):
        self.tab = t
        self.build()

    def update(self, dt):
        if self.tab == "orbit" and time.monotonic() - self._t > 0.5:
            self.build()            # 軌道は動くので 0.5 秒ごとに描き直す

    def on_wheel(self, a):
        zoom_in = float(a) > 0
        if self.tab == "map":
            self.view = min(math.pi, max(self._min_view(), self.view * (0.7 if zoom_in else 1.43)))
        else:
            self.ozoom = min(2000.0, max(0.05, self.ozoom * (1.43 if zoom_in else 0.7)))
        self.build()

    def on_key(self, key):
        c = self.v.cfg.get("controls", {})
        if key in ("escape", c.get("map", "k")):
            self.close()
        elif key == "tab":
            self.set_tab("orbit" if self.tab == "map" else "map")
        return True

    def close(self):
        super().close()
        self.v.screen_closed()

    # ================================================================ 地図
    def _planets(self):
        return list(self.w.planets)

    def _min_view(self):
        pls = self._planets()
        if self.planet is None or self.planet >= len(pls):
            return 1e-4
        return 300.0 / max(pls[self.planet].radius, 1.0)

    def _basis(self):
        d = _unit(self.center)
        ref = np.array([0.0, 1.0, 0.0]) if abs(d[1]) < 0.99 else np.array([1.0, 0.0, 0.0])
        east = _unit(np.cross(ref, d))          # 左手系：右 = 上 × 前 の向きに合わせる
        north = _unit(np.cross(d, east))
        return d, east, north

    def _proj(self, dirs):
        """惑星の中心からの向き (N,3) → 枠の上の (x, y)（正距方位図法）"""
        d, e, n = self._basis()
        U = np.asarray(dirs, float).reshape(-1, 3)
        U = U / np.maximum(np.linalg.norm(U, axis=1, keepdims=True), 1e-12)
        c = np.clip(U @ d, -1, 1)
        ang = np.arccos(c)
        tx, ty = U @ e, U @ n
        tn = np.maximum(np.hypot(tx, ty), 1e-12)
        k = MH / self.view
        return np.stack([MX + ang * tx / tn * k, MY + ang * ty / tn * k], 1)

    def _build_map(self):
        w = self.w
        pls = self._planets()
        visited = w.settings.get("visited") or {}
        places = [p for p in w.map_places() if p["id"] in visited]
        byid = {p["id"]: p for p in w.map_places()}
        routes = [r for r in w.map_routes() if r.get("a") in visited and r.get("b") in visited]
        pos = np.asarray(w.player.pos, float)
        here = w.nearest_planet_index(pos.tolist())
        # 惑星のタブ（訪れた場所のある惑星と今の惑星）
        tabs = sorted({p["planet"] for p in places} | ({here} if here is not None else set()))
        if self.planet is None and tabs:
            self.planet = tabs[0]
        for k, i in enumerate(tabs[:7]):
            self.button(pls[i].name, -0.62 + k * 0.125, 0.385, 0.115, 0.036, lambda i=i: self._set_planet(i),
                        color=TAB_ON if i == self.planet else TAB_OFF, size=0.016)
        if self.planet is None:
            self.text("まだどこも訪れていません", -0.6, 0.2, 0.022, GREY)
            return
        pl = pls[self.planet]
        pc = np.asarray(pl.center, float)
        if self.center is None:
            self.center = (pos - pc) if here == self.planet else np.array([0.0, 1.0, 0.0])
        box = (MX - MH, MY - MH, MX + MH, MY + MH)
        base = np.asarray(pl.defn.get("color", [0.3, 0.4, 0.3]), float)[:3]
        land = tuple(base * 0.45 + 0.05) + (1.0,)
        self.panel(*[box[0], box[3], box[2], box[1]], (0.03, 0.04, 0.06, 1))
        r_disc = math.pi * MH / self.view
        if r_disc < MH:
            self.disc(MX, MY, r_disc, land, n=64, layer=0)
        else:
            self.panel(box[0], box[3], box[2], box[1], land)
        # 緯線・経線（30 度ごと）
        grid = []
        for lat in range(-60, 90, 30):
            a = math.radians(lat)
            pts = [(math.cos(a) * math.cos(t), math.sin(a), math.cos(a) * math.sin(t)) for t in np.linspace(0, 2 * math.pi, 73)]
            grid += _clip_lines([tuple(q) for q in self._proj(pts)], box)
        for lon in range(0, 360, 30):
            t = math.radians(lon)
            pts = [(math.cos(a) * math.cos(t), math.sin(a), math.cos(a) * math.sin(t)) for a in np.linspace(-1.5, 1.5, 61)]
            grid += _clip_lines([tuple(q) for q in self._proj(pts)], box)
        if grid:
            self.lines(grid, 0.0015, (1, 1, 1, 0.12), layer=0)
        # 路線
        for kind in ("road", "rail", "ferry"):
            ls = []
            for r in routes:
                if r.get("kind", "rail") != kind or r.get("planet", self.planet) != self.planet:
                    continue
                P = np.asarray(r["pts"], float).reshape(-1, 3)
                if len(P) > 400:
                    P = P[:: int(math.ceil(len(P) / 400))]
                ls += _clip_lines([tuple(q) for q in self._proj(P - pc)], box)
            if ls:
                self.lines(ls, 0.004 if kind == "rail" else 0.003, ROUTE_COL.get(kind, WHITE), layer=1)
        # 場所
        shown = [p for p in places if p["planet"] == self.planet]
        if shown:
            XY = self._proj([np.asarray(p["pos"], float) - pc for p in shown])
            many = len(shown) > 40 and self.view > 0.3
            for p, (x, y) in zip(shown, XY):
                if not (box[0] <= x <= box[2] and box[1] <= y <= box[3]):
                    continue
                name, col = KINDS.get(p.get("kind"), (p.get("kind", ""), (0.9, 0.9, 0.9)))
                s = 0.022 if p["id"] == self.sel else 0.014
                if p["id"] == self.sel:
                    self.disc(x, y, 0.017, (1, 1, 1, 0.9), n=20, layer=1)
                self.button("", x, y, s, s, lambda p=p: self._select(p["id"]), color=tuple(col) + (1.0,))
                if not many or p.get("kind") in BIG or p["id"] == self.sel:
                    self.text(p["name"], x + 0.012, y, 0.0135, (0.92, 0.92, 0.92, 1), anchor=(0, 0.5))
        # 現在地
        if here == self.planet:
            x, y = self._proj([pos - pc])[0]
            if box[0] <= x <= box[2] and box[1] <= y <= box[3]:
                self.disc(x, y, 0.009, (1, 1, 1, 1), n=4, layer=2)
                self.text("現在地", x, y - 0.012, 0.013, WHITE, anchor=(0.5, 0))
        # 目盛り
        m_per = self.view * pl.radius / MH         # 枠の 1 あたりの m
        target = m_per * 0.15
        step = 10 ** math.floor(math.log10(max(target, 1e-9)))
        for f in (5, 2, 1):
            if step * f <= target:
                step *= f
                break
        L = step / m_per
        self.lines([[(box[0] + 0.02, box[1] + 0.02), (box[0] + 0.02 + L, box[1] + 0.02)]], 0.003, WHITE, layer=2)
        self.text(fmt_dist(step), box[0] + 0.02 + L / 2, box[1] + 0.028, 0.013, WHITE, anchor=(0.5, 1))
        # 操作
        bx = box[0] + 0.03
        self.button("＋", bx, box[3] - 0.03, 0.04, 0.04, lambda: self.on_wheel(1), size=0.02)
        self.button("－", bx + 0.045, box[3] - 0.03, 0.04, 0.04, lambda: self.on_wheel(-1), size=0.02)
        self.button("全体", bx + 0.105, box[3] - 0.03, 0.07, 0.04, self._whole, size=0.015)
        if here == self.planet:
            self.button("現在地へ", bx + 0.2, box[3] - 0.03, 0.11, 0.04, self._recenter, size=0.015)
        # 凡例
        used = []
        for p in shown:
            k = p.get("kind")
            if k in KINDS and k not in used:
                used.append(k)
        for k, kind in enumerate(used[:10]):
            x = -0.58 + (k % 5) * 0.11
            y = -0.445 + (1 - k // 5) * 0.0 - (k // 5) * 0.0
            if k >= 5:
                break
            self.disc(x, y, 0.006, tuple(KINDS[kind][1]) + (1,), n=12, layer=2)
            self.text(KINDS[kind][0], x + 0.01, y, 0.013, GREY, anchor=(0, 0.5))
        legend_x = -0.02
        for k, (kind, nm) in enumerate((("rail", "線路"), ("ferry", "フェリー"))):
            x = legend_x + k * 0.1
            self.lines([[(x, -0.445), (x + 0.025, -0.445)]], 0.004, ROUTE_COL[kind], layer=2)
            self.text(nm, x + 0.03, -0.445, 0.013, GREY, anchor=(0, 0.5))
        self._side(byid, visited, pos, here)

    def _side(self, byid, visited, pos, here):
        w = self.w
        x0 = 0.24
        self.text(f"訪れた場所 {len([i for i in visited if i in byid])}（近づくとマップに載ります）", x0, 0.385, 0.015, GREY)
        p = byid.get(self.sel) if self.sel else None
        if p is None:
            self.text("地図の場所をクリックすると、\nくわしく見られます。\n\n路線は両端の場所を訪れると載ります。\n\n"
                      "ホイール・＋／－：拡大・縮小\nTab：軌道マップ", x0, 0.32, 0.017, GREY)
            return
        pls = self._planets()
        name, _ = KINDS.get(p.get("kind"), (p.get("kind", ""), None))
        lines = [p["name"], f"{name}（{pls[p['planet']].name}）"]
        if here == p["planet"]:
            d = float(np.linalg.norm(np.asarray(p["pos"], float) - pos))
            lines.append(f"ここから {fmt_dist(d)}")
        t = visited.get(p["id"])
        if t is not None:
            ago = (w.time - float(t)) / 60
            lines.append(f"初めて訪れた：{ago:.0f} 分前" if ago >= 1 else "初めて訪れた：いま")
        lines += [str(s) for s in w.map_detail(p["id"])]
        self.text("\n".join(lines[:1]), x0, 0.33, 0.022, WHITE)
        self.text("\n".join(lines[1:]), x0, 0.29, 0.016, GREY, max_width=0.44)
        # MOD の画面（街の様子・助言など）
        for a in getattr(self.v, "addons", []) or []:
            f = getattr(a, "map_open", None)
            if f is not None and getattr(a, "map_can_open", lambda pid: False)(p["id"]):
                self.button("くわしい画面を開く", x0 + 0.13, -0.05, 0.26, 0.042, lambda f=f, pid=p["id"]: self._open_mod(f, pid),
                            color=(0.25, 0.4, 0.55, 1), size=0.016)
                break
        self.button("ここを真ん中に", x0 + 0.13, -0.1, 0.26, 0.042, lambda: self._center_on(p), size=0.016)

    def _open_mod(self, f, pid):
        self.close()
        f(pid)

    def _set_planet(self, i):
        self.planet = i
        self.center = None
        self.view = math.pi
        self.build()

    def _select(self, pid):
        self.sel = pid
        self.build()

    def _whole(self):
        self.view = math.pi
        self.build()

    def _recenter(self):
        pl = self._planets()[self.planet]
        self.center = np.asarray(self.w.player.pos, float) - np.asarray(pl.center, float)
        self.build()

    def _center_on(self, p):
        pl = self._planets()[p["planet"]]
        self.center = np.asarray(p["pos"], float) - np.asarray(pl.center, float)
        self.view = min(self.view, max(self._min_view(), 3000.0 / max(pl.radius, 1.0)))
        self.build()

    # ================================================================ 軌道
    def _obasis(self, refn):
        N = _unit(refn)
        ref = np.array([1.0, 0.0, 0.0]) if abs(N[0]) < 0.9 else np.array([0.0, 0.0, 1.0])
        e1 = _unit(np.cross(N, ref))
        e2 = np.cross(N, e1)
        cy, sy = math.cos(self.yaw), math.sin(self.yaw)
        a = e1 * cy + e2 * sy
        b0 = -e1 * sy + e2 * cy
        cp, sp = math.cos(self.pitch), math.sin(self.pitch)
        b = b0 * cp + N * sp
        return a, b

    def _build_orbit(self):
        d = self._data
        bodies = d["bodies"]
        cr = d["craft"]
        if not bodies:
            self.text("天体がありません", -0.6, 0.2, 0.022, GREY)
            return
        fi = self.focus if self.focus is not None else (cr["frame"] if cr else 0)
        fi = min(fi, len(bodies) - 1)
        fb = bodies[fi]
        fc = np.asarray(fb["center"], float)
        # 天体のタブ
        for k, b in enumerate(bodies[:7]):
            self.button(b["name"], -0.62 + k * 0.125, 0.385, 0.115, 0.036, lambda i=b["i"]: self._set_focus(i),
                        color=TAB_ON if b["i"] == fi else TAB_OFF, size=0.016)
        a, bv = self._obasis(d["ref_normal"])
        # 大きさ：乗り物の軌道（同じ天体なら）か、子の公転、無ければ天体の 4 倍
        ext = fb["radius"] * 3.0
        if cr and cr["frame"] == fi and cr["pts"]:
            P = np.asarray(cr["pts"], float)
            ext = max(fb["radius"] * 1.3, float(np.linalg.norm(P, axis=1).max()) * 1.1)
        else:
            kids = [b["orbit_r"] for b in bodies if b["parent"] == fi]
            if kids:
                ext = max(kids) * 1.15
        k = MH / ext * self.ozoom
        box = (MX - MH, MY - MH, MX + MH, MY + MH)

        def proj(Q):
            Q = np.asarray(Q, float).reshape(-1, 3) - fc
            return [(MX + float(q @ a) * k, MY + float(q @ bv) * k) for q in Q]

        self.panel(box[0], box[3], box[2], box[1], (0.01, 0.015, 0.03, 1))
        # 公転の円と天体
        orbit_lines = []
        for b in bodies:
            if b["path"]:
                orbit_lines += _clip_lines(proj(b["path"]), box)
        if orbit_lines:
            self.lines(orbit_lines, 0.002, (0.6, 0.7, 0.9, 0.55), layer=0)
        for b in bodies:
            x, y = proj([b["center"]])[0]
            r = max(b["radius"] * k, 0.004)
            if box[0] - r <= x <= box[2] + r and box[1] - r <= y <= box[3] + r and r < MH * 3:
                col = tuple(np.asarray(b["color"], float)[:3] * 0.8 + 0.1) + (1.0,)
                if r <= MH * 1.2:
                    self.disc(x, y, r, col, n=48, layer=0)
                if b["soi"] > 0 and b["i"] == fi:
                    ring = [(x + b["soi"] * k * math.cos(t), y + b["soi"] * k * math.sin(t)) for t in np.linspace(0, 2 * math.pi, 97)]
                    self.lines(_clip_lines(ring, box), 0.0015, (1, 1, 1, 0.18), layer=0)
                if box[0] <= x <= box[2] and box[1] <= y <= box[3]:
                    self.text(b["name"], x + r + 0.006, y + r * 0.7, 0.014, (0.85, 0.9, 1, 1))
        # 乗り物の予測の軌道
        x0 = 0.24
        if cr is None:
            self.text("軌道の値がありません", x0, 0.3, 0.018, GREY)
            return
        frame_c = np.asarray(bodies[cr["frame"]]["center"], float)
        P = np.asarray(cr["pts"], float).reshape(-1, 3) + frame_c
        if len(P) > 1:
            self.lines(_clip_lines(proj(P), box), 0.004, (0.35, 1.0, 0.45, 0.95), layer=1)
        cx, cy = proj([frame_c + np.asarray(cr["pos"], float)])[0]
        if box[0] <= cx <= box[2] and box[1] <= cy <= box[3]:
            self.disc(cx, cy, 0.008, (1, 1, 1, 1), n=4, layer=2)
            self.text(cr["name"] or "自分", cx + 0.01, cy - 0.004, 0.013, WHITE)
        fr = bodies[cr["frame"]]["radius"]
        pe_dir = np.asarray(cr["pe_dir"], float)
        marks = []
        if cr["e"] < 0.999 and cr["ap"] is not None and np.linalg.norm(pe_dir) > 0.5:
            marks.append(("Ap", frame_c - pe_dir * (cr["ap"] + fr), cr["ap"], (0.4, 0.75, 1, 1)))
        if np.linalg.norm(pe_dir) > 0.5 and cr["pe"] + fr > 1.0:
            marks.append(("Pe", frame_c + pe_dir * (cr["pe"] + fr), cr["pe"], (1, 0.75, 0.3, 1)))
        for nm, q, alt, col in marks:
            x, y = proj([q])[0]
            if box[0] <= x <= box[2] and box[1] <= y <= box[3]:
                self.disc(x, y, 0.0065, col, n=16, layer=2)
                self.text(f"{nm} {fmt_dist(alt)}", x + 0.009, y + 0.009, 0.013, col)
        if cr["impact"] and len(P):
            x, y = proj([P[-1]])[0]
            if box[0] <= x <= box[2] and box[1] <= y <= box[3]:
                self.disc(x, y, 0.007, (1, 0.3, 0.3, 1), n=4, layer=2)
                self.text("地表", x + 0.009, y - 0.004, 0.013, (1, 0.5, 0.5, 1))
        # 値
        lines = [f"中心の天体  {bodies[cr['frame']]['name']}",
                 f"高度  {fmt_dist(cr['alt'])}",
                 f"速さ  {cr['speed']:.1f} m/s（{bodies[cr['frame']]['name']}に対して）",
                 f"Ap（遠点）  {fmt_dist(cr['ap']) if cr['ap'] is not None else 'なし（脱出）'}"
                 + (f"  あと {fmt_time(cr['t_ap'])}" if cr["t_ap"] is not None else ""),
                 f"Pe（近点）  {fmt_dist(cr['pe'])}" + (f"  あと {fmt_time(cr['t_pe'])}" if cr["t_pe"] is not None else ""),
                 f"離心率  {cr['e']:.3f}",
                 f"周期  {fmt_time(cr['period']) if cr['period'] else '-'}",
                 f"軌道傾斜角  {cr['inc']:.1f}°"]
        if cr["impact"]:
            lines.append("このままだと地表に落ちます（Pe が地面より下）")
        elif cr["escape"]:
            lines.append("このままだと影響圏の外へ出ます")
        elif cr["pe"] > 0:
            lines.append("周回軌道です")
        self.text("\n".join(lines), x0, 0.33, 0.0165, WHITE, max_width=0.44)
        # 見る向き・大きさ
        y = -0.18
        self.text("見る向き", x0, y + 0.04, 0.015, GREY)
        self.button("◀", x0 + 0.03, y, 0.05, 0.04, lambda: self._rot(-15, 0))
        self.button("▶", x0 + 0.09, y, 0.05, 0.04, lambda: self._rot(15, 0))
        self.button("▲", x0 + 0.15, y, 0.05, 0.04, lambda: self._rot(0, 15))
        self.button("▼", x0 + 0.21, y, 0.05, 0.04, lambda: self._rot(0, -15))
        self.button("＋", x0 + 0.29, y, 0.05, 0.04, lambda: self.on_wheel(1))
        self.button("－", x0 + 0.35, y, 0.05, 0.04, lambda: self.on_wheel(-1))
        self.button("元に戻す", x0 + 0.13, y - 0.055, 0.26, 0.04, self._oreset, size=0.016)
        self.text("緑の線：今の軌道（エンジンを止めたときの予測）\n青い円：天体の公転　白い円：影響圏\nホイール：拡大・縮小　Tab：地図",
                  x0, -0.28, 0.0135, DIM)

    def _set_focus(self, i):
        self.focus = i
        self.ozoom = 1.0
        self.build()

    def _rot(self, dy, dp):
        self.yaw += math.radians(dy)
        self.pitch = max(-math.pi / 2, min(math.pi / 2, self.pitch + math.radians(dp)))
        self.build()

    def _oreset(self):
        self.yaw = self.pitch = 0.0
        self.ozoom = 1.0
        self.focus = None
        self.build()
