"""交通網の計画（A-24）：大都市圏の場所と、街 MOD の街・村・農場・港・鉱山・工業地帯・住宅地を線路と道路で結び、
ほかの大陸とは港どうしをフェリーで結ぶ。惑星と seed から毎回同じ結果になる（セーブには入れない）。

- 計画の格子：惑星の表面にほぼ等間隔（GRID m）の点を並べ、となり合う点を結ぶ（本体の pairs_within）。
- 陸の道筋：格子の上で、坂・水・ほかの街の中を高くつけた一番安い道（A*）を探し、なめらかにして STEP m ごとの点にする（カーブ）。
  高さは地形をならして坂の上限で抑え、区間ごとに 地面・高架・橋（水の上）・切り通し・トンネル に分ける。
  切り通し・トンネルは地形をくり抜く（PlanetShape.set_bores）。
- 大陸：陸の点だけでつながったまとまり。違う大陸の間は線路を引かず、港どうしをフェリーでつなぐ（港の無い大陸は、
  いちばん大きな街の近くの海岸に港を作る）。海の道筋は、深さ FERRY_DEPTH m より深い所だけを通る。
"""
import heapq

import numpy as np

from . import plan as P

GRID = 420.0               # 計画の格子の間隔（m）
BRIDGE_MAX = 900.0         # 線路が続けて水の上を渡ってよい長さ（m）。それより長い海はフェリー
FERRY_DEPTH = 4.0          # フェリーが通る海の深さ（m）
SEA_STEP = 40.0            # フェリーの道筋の点の間隔（m）
TOWN_GAP = 35.0            # 街の縁から駅（線路の端）まで（m）
TOWN_COST = 25.0           # ほかの街の中を通る道の重み
CLIMB_COST = 22.0          # 1 m 上り下りするごとに足す長さ（m）
WATER_COST = 6.0           # 水の上を渡る道の重み（橋）
SMOOTH_ITERS = 80          # 道をなめらかにする回数（多いほどカーブがゆるい）
MAX_DEPTH = 260.0          # これより深い所を通るトンネルは作らない（線を引かない）

# 区間の種類
GROUND, VIADUCT, BRIDGE, CUT, TUNNEL = "ground", "viaduct", "bridge", "cut", "tunnel"
BORE_R = 5.2               # くり抜きの半径（m）
BORE_UP = 2.6              # くり抜きの中心：レールの上面から上へ（m）
VIADUCT_CLEAR = 3.0        # 床の下にこれより空きがあれば高架
TUNNEL_COVER = 7.5         # レールの上にこれより地面があればトンネル（内張りと出入口）
CUT_ABOVE = 0.3            # レールの上にこれより地面があれば切り通し（くり抜く）


def _core():
    from main import native
    return native.require()


# ---------------------------------------------------------------------------
# 計画の格子
# ---------------------------------------------------------------------------
class Grid:
    def __init__(self, pl):
        R = pl.radius
        n = int(np.clip(4 * np.pi * R * R / GRID ** 2, 2000, 90000))
        k = np.arange(n) + 0.5
        phi = np.arccos(1 - 2 * k / n)
        th = np.pi * (1 + 5 ** 0.5) * k
        D = np.stack([np.cos(th) * np.sin(phi), np.cos(phi), np.sin(th) * np.sin(phi)], 1)
        g, w = P.ground(pl, D)
        self.R = R
        self.D = D
        self.h = g - R
        self.wl = w - R
        wet = getattr(pl, "has_water", True)
        self.water = (self.wl > self.h + 0.2) if wet else np.zeros(n, bool)
        self.depth = np.where(self.water, self.wl - self.h, 0.0)
        # となり合う点（弦の長さで GRID の 1.75 倍まで）
        pa, pb = _core().pairs_within(np.ascontiguousarray(D * R), GRID * 1.75)
        pa, pb = np.asarray(pa, np.int64), np.asarray(pb, np.int64)
        a = np.concatenate([pa, pb])
        b = np.concatenate([pb, pa])
        order = np.argsort(a, kind="stable")
        self.nb_a, self.nb_b = a[order], b[order]
        self.start = np.searchsorted(self.nb_a, np.arange(n + 1))
        self.length = np.linalg.norm(D[self.nb_a] - D[self.nb_b], axis=1) * R
        self._land_labels = None
        # 道探しで 1 歩ずつ引くので、ふつうのリストでも持つ（numpy の 1 つずつの読み出しは遅い）
        self.start_l = self.start.tolist()
        self.nb_l = self.nb_b.tolist()
        self.len_l = self.length.tolist()
        self.h_l = self.h.tolist()
        self.water_l = self.water.tolist()
        self.depth_l = self.depth.tolist()

    def neighbors(self, i):
        s, e = self.start[i], self.start[i + 1]
        return self.nb_b[s:e], self.length[s:e]

    def nearest(self, d, mask=None):
        dots = self.D @ np.asarray(d, float)
        if mask is not None:
            dots = np.where(mask, dots, -2.0)
        return int(np.argmax(dots))

    def land_labels(self):
        """陸の点ごとの大陸の番号（水は -1）。陸の点だけでつながったまとまり"""
        if self._land_labels is not None:
            return self._land_labels
        n = len(self.D)
        parent = np.arange(n)

        def find(x):
            while parent[x] != x:
                parent[x] = parent[parent[x]]
                x = parent[x]
            return x
        land = ~self.water
        m = land[self.nb_a] & land[self.nb_b] & (self.nb_a < self.nb_b)
        for a, b in zip(self.nb_a[m], self.nb_b[m]):
            ra, rb = find(a), find(b)
            if ra != rb:
                parent[ra] = rb
        lab = np.full(n, -1)
        for i in np.nonzero(land)[0]:
            lab[i] = find(i)
        self._land_labels = lab
        return lab

    def astar(self, s, t, cost_fn, ok=None):
        """格子の点 s → t の一番安い道（点の番号のリスト）。届かなければ None"""
        hv = (np.arccos(np.clip(self.D @ self.D[t], -1, 1)) * self.R).tolist()     # 目的地までの見込み
        st, nbl, lnl = self.start_l, self.nb_l, self.len_l
        dist = {s: 0.0}
        prev = {}
        heap = [(0.0, s)]
        seen = set()
        inf = float("inf")
        while heap:
            _, i = heapq.heappop(heap)
            if i == t:
                break
            if i in seen:
                continue
            seen.add(i)
            di = dist[i]
            for e in range(st[i], st[i + 1]):
                j = nbl[e]
                if ok is not None and j != t and not ok(j):
                    continue
                c = di + cost_fn(i, j, lnl[e])
                if c < dist.get(j, inf):
                    dist[j] = c
                    prev[j] = i
                    heapq.heappush(heap, (c + hv[j], j))
            if len(seen) > 60000:
                return None
        if t not in dist:
            return None
        out = [t]
        while out[-1] != s:
            out.append(prev[out[-1]])
        return out[::-1]


# ---------------------------------------------------------------------------
# 道筋（なめらかにして、等間隔の点に）
# ---------------------------------------------------------------------------
def smooth_path(dirs, R, step, iters=SMOOTH_ITERS):
    """向きの折れ線 → なめらかな曲線（両端は動かさない）を step m ごとの向きに"""
    Dd = _densify(np.asarray(dirs, float), R, GRID / 4)
    Dd = _relax(Dd, iters)
    # 細かい間隔でもう一度（急なカーブを残さない）
    Dd = _relax(_resample(Dd, R, step), iters * 2)
    return _densify(_resample(Dd, R, step), R, step)


def _relax(Dd, iters):
    """となりの点の真ん中に寄せる（両端は動かさない）"""
    Dd = np.array(Dd, float)
    if len(Dd) < 3:
        return Dd
    for _ in range(iters):
        # 球面の上なので、となりの点の和の向きに寄せる（向きは最後にそろえる。長さは 1 に近いまま）
        Dd[1:-1] = Dd[1:-1] * 0.5 + (Dd[:-2] + Dd[2:]) * 0.25
        Dd /= np.sqrt(np.einsum("ij,ij->i", Dd, Dd))[:, None]
    return Dd


def _densify(D, R, step):
    """折れ線の区間を step m 以下の間隔に分ける（まとめて計算）"""
    D = np.asarray(D, float)
    if len(D) < 2:
        return D
    a, b = D[:-1], D[1:]
    ang = np.arccos(np.clip(np.sum(a * b, 1), -1, 1))
    n = np.maximum(np.ceil(ang * R / step).astype(int), 1)
    idx = np.repeat(np.arange(len(a)), n)
    k = np.arange(int(n.sum())) - np.repeat(np.cumsum(n) - n, n) + 1
    f = (k / n[idx])[:, None]
    return np.vstack([D[:1], P.unit(a[idx] * (1 - f) + b[idx] * f)])


def _resample(D, R, step):
    seg = np.arccos(np.clip(np.sum(D[:-1] * D[1:], 1), -1, 1)) * R
    S = np.concatenate([[0.0], np.cumsum(seg)])
    n = max(int(round(S[-1] / step)), 2)
    s = np.linspace(0, S[-1], n + 1)
    i = np.clip(np.searchsorted(S, s, side="right") - 1, 0, len(D) - 2)
    f = ((s - S[i]) / np.maximum(seg[i], 1e-9))[:, None]
    return P.unit(D[i] * (1 - f) + D[i + 1] * f)


# ---------------------------------------------------------------------------
# 線路の高さと区間の種類
# ---------------------------------------------------------------------------
def profile(pl, D):
    """道筋の向き D → (レールの真ん中の点 P（惑星ローカル）, 地表の半径 g, 水面の半径 w)。深すぎれば None"""
    R = pl.radius
    g, w = P.ground(pl, D)
    h = g - R
    wl = w - R
    wet = wl > h + 0.2
    tgt = np.where(wet, wl + 6.0, h + 0.6)
    k = 7
    pad = np.concatenate([np.full(k, tgt[0]), tgt, np.full(k, tgt[-1])])
    sm = np.convolve(pad, np.ones(2 * k + 1) / (2 * k + 1), mode="valid")
    sm = np.maximum(sm, np.where(wet, wl + 6.0, -1e9))
    ds = float(np.mean(np.arccos(np.clip(np.sum(D[:-1] * D[1:], 1), -1, 1)))) * R if len(D) > 1 else P.STEP
    for _ in range(2):
        for i in range(1, len(sm)):
            sm[i] = np.clip(sm[i], sm[i - 1] - P.GRADE * ds, sm[i - 1] + P.GRADE * ds)
        for i in range(len(sm) - 2, -1, -1):
            sm[i] = np.clip(sm[i], sm[i + 1] - P.GRADE * ds, sm[i + 1] + P.GRADE * ds)
    if float(np.max(h - sm)) > MAX_DEPTH:
        return None
    return D * (R + sm)[:, None], g, w


def kinds(P_, g, w, rail_top):
    """区間（点 i → i+1）ごとの種類"""
    r = np.linalg.norm(P_, axis=1)
    wet = w > g + 0.2
    out = []
    for i in range(len(P_) - 1):
        rr = min(r[i], r[i + 1])
        gg = max(g[i], g[i + 1])
        if wet[i] or wet[i + 1]:
            out.append(BRIDGE)
        elif gg - rr > TUNNEL_COVER:
            out.append(TUNNEL)
        elif gg - rr > CUT_ABOVE:
            out.append(CUT)                     # 地面がレールより上：掘る（床が少し埋まるのはふつうの地面の区間）
        elif rr - rail_top - min(g[i], g[i + 1]) > VIADUCT_CLEAR:
            out.append(VIADUCT)
        else:
            out.append(GROUND)
    return out


def water_runs_ok(kind):
    """続けて水の上を渡る長さが BRIDGE_MAX 以下か"""
    run = 0
    for k in kind:
        run = run + 1 if k == BRIDGE else 0
        if run * P.STEP > BRIDGE_MAX:
            return False
    return True


def bores_of(lines):
    """切り通し・トンネルのくり抜き：(a (N,3), b (N,3), r (N,))（惑星ローカル）"""
    A, B = [], []
    for ln in lines:
        Pm, U = ln["P"], ln["U"]
        for i, k in enumerate(ln["kinds"]):
            if k in (CUT, TUNNEL):
                A.append(Pm[i] + U[i] * BORE_UP)
                B.append(Pm[i + 1] + U[i + 1] * BORE_UP)
    if not A:
        return None
    return np.array(A), np.array(B), np.full(len(A), BORE_R)


# ---------------------------------------------------------------------------
# 線路の網
# ---------------------------------------------------------------------------
def nodes_of(pl, sites, towns):
    """結ぶ所：[{id, name, d, r, kind, mega}]（大都市圏の場所 と 街 MOD の街）"""
    out = []
    for s in sites:
        out.append({"id": s["id"], "name": s["name"], "d": np.asarray(s["d"], float), "r": float(s["R"]),
                    "kind": s["kind"], "mega": True})
    pc = np.asarray(pl.center, float)
    for c in towns:
        d = P.unit(np.asarray(c.x, float) - pc)
        out.append({"id": f"t:{c.id}", "name": c.name, "d": d, "r": float(getattr(c, "radius", 60.0) or 60.0),
                    "kind": getattr(c, "stype", "") or "city", "mega": False, "city": c})
    return out


def _endpoint(node, toward, R):
    """駅（線路の端）の向き：大都市圏の場所は中心から STATION_OFF、街は縁の外（TOWN_GAP）"""
    d = node["d"]
    t = P.unit(toward - d * (toward @ d))
    off = P.STATION_OFF if node["mega"] else node["r"] + TOWN_GAP
    return P.unit(d * R + t * off)


def network(pl, grid, nodes, seed):
    """線：[{id, a, b, name, P, U, ground, water, kinds, tracks, town}]"""
    R = grid.R
    lab = grid.land_labels()
    near = [grid.nearest(n["d"], ~grid.water) for n in nodes]
    cont = [int(lab[i]) for i in near]
    # 大陸ごとに、近い所から全部つなぐ（最小全域木）＋ 大きな街どうし
    edges = []
    for c in sorted(set(cont)):
        idx = [k for k, cc in enumerate(cont) if cc == c]
        if len(idx) < 2:
            continue
        Dn = np.array([nodes[k]["d"] for k in idx])
        A = np.arccos(np.clip(Dn @ Dn.T, -1, 1)) * R
        inside = {0}
        while len(inside) < len(idx):
            best = min((A[i, j], i, j) for i in inside for j in range(len(idx)) if j not in inside)
            edges.append((idx[best[1]], idx[best[2]]))
            inside.add(best[2])
        big = [k for k in idx if nodes[k]["kind"] in ("tokyo", "newyork")]
        for a in big:
            for b in big:
                if a < b and (a, b) not in edges and (b, a) not in edges:
                    edges.append((a, b))
    in_town = np.zeros(len(grid.D), bool)
    for n in nodes:
        in_town |= grid.D @ n["d"] > np.cos((n["r"] + 60.0) / R)
    in_town_l = in_town.tolist()
    lines = []
    for ia, ib in edges:
        a, b = nodes[ia], nodes[ib]
        p0, p1 = _endpoint(a, b["d"], R), _endpoint(b, a["d"], R)
        s, t = grid.nearest(p0), grid.nearest(p1)
        own = {s, t}

        hl, wl_, tl = grid.h_l, grid.water_l, in_town_l

        def cost(i, j, L):
            c = L + CLIMB_COST * abs(hl[j] - hl[i])
            if wl_[j] or wl_[i]:
                c += L * WATER_COST
            if tl[j] and j not in own:
                c += L * TOWN_COST
            return c
        path = grid.astar(s, t, cost)
        if path is None:
            continue
        dirs = [p0] + [grid.D[k] for k in path[1:-1]] + [p1]
        D = smooth_path(dirs, R, P.STEP)
        res = profile(pl, D)
        if res is None:
            continue
        Pm, g, w = res
        U = D
        from . import build
        kind = kinds(Pm, g, w, build.RAIL_TOP)
        if not water_runs_ok(kind):
            continue
        lid = f"L{len(lines)}"
        lines.append({"id": lid, "a": a["id"], "b": b["id"], "name": f"{a['name']}・{b['name']}線",
                      "P": Pm, "U": U, "ground": g, "water": w, "kinds": kind,
                      "town": not (a["mega"] and b["mega"]),
                      "tracks": [P.offset_track(Pm, U, P.TRACK_GAP), P.offset_track(Pm, U, -P.TRACK_GAP)]})
    return lines


# ---------------------------------------------------------------------------
# 港とフェリー
# ---------------------------------------------------------------------------
PIER_LEN = 70.0            # 桟橋の長さ（m）


def ports(pl, grid, nodes, towns):
    """港：[{id, name, d（海岸の向き）, out（沖の向き）, cont}]。港の集落と、港の無い大陸に作る港"""
    R = grid.R
    lab = grid.land_labels()
    land = ~grid.water
    # 海に面した陸の点
    coast = np.zeros(len(grid.D), bool)
    for i in np.nonzero(land)[0]:
        nb, _ = grid.neighbors(i)
        if grid.water[nb].any() and (grid.depth[nb] > FERRY_DEPTH).any():
            coast[i] = True
    out = []
    pc = np.asarray(pl.center, float)
    for c in towns:
        if (getattr(c, "stype", "") or "") != "port":
            continue
        d = P.unit(np.asarray(c.x, float) - pc)
        i = grid.nearest(d, coast)
        if not coast[i] or np.arccos(np.clip(grid.D[i] @ d, -1, 1)) * R > 1500.0:
            continue
        out.append(_port(pl, grid, i, c.name + "港", f"p:{c.id}", int(lab[i])))
    have = {p["cont"] for p in out}
    by_cont = {}
    for n in nodes:
        k = grid.nearest(n["d"], land)
        by_cont.setdefault(int(lab[k]), []).append(n)
    for cid, ns in sorted(by_cont.items()):
        if cid in have or cid < 0:
            continue
        big = max(ns, key=lambda n: (n["mega"], n["r"]))
        m = coast & (lab == cid)
        if not m.any():
            continue
        i = grid.nearest(big["d"], m)
        out.append(_port(pl, grid, i, big["name"] + "港", f"p:{big['id']}", cid))
    return out


def _port(pl, grid, i, name, pid, cont):
    """海岸の格子の点 i の港：沖（いちばん深いとなりの水の点）へ細かく進んで、本当の海岸線（水の深さ 0.5 m の所の
    少し手前）を桟橋の付け根にする（格子の点は海岸線から何百 m も離れていることがある）"""
    nb, _ = grid.neighbors(i)
    deep = nb[np.argmax(grid.depth[nb])]
    a, b = grid.D[i], grid.D[deep]
    t = np.linspace(0, 1, 160)[:, None]
    line = P.unit(a * (1 - t) + b * t)
    g, w = P.ground(pl, line)
    wet = np.nonzero(w - g > 0.5)[0]
    k = max(int(wet[0]) - 1, 0) if len(wet) else len(line) - 1
    d = line[k]
    out = P.unit(b - d * (b @ d))
    return {"id": pid, "name": name, "d": d, "out": out, "cont": cont, "deep": int(deep)}


def ferries(pl, grid, port_list):
    """フェリーの航路：[{id, a, b, name, P（海面の点）, U}]。大陸どうしを港の組で最小全域木につなぐ"""
    R = grid.R
    conts = sorted({p["cont"] for p in port_list})
    if len(conts) < 2:
        return []
    sea = grid.water & (grid.depth > FERRY_DEPTH)

    def tip(p):
        return P.unit(p["d"] * R + p["out"] * PIER_LEN)
    best = {}
    for a in port_list:
        for b in port_list:
            if a["cont"] < b["cont"]:
                dd = float(np.arccos(np.clip(a["d"] @ b["d"], -1, 1))) * R
                key = (a["cont"], b["cont"])
                if key not in best or dd < best[key][0]:
                    best[key] = (dd, a, b)
    inside = {conts[0]}
    routes = []
    tried = set()
    while len(inside) < len(conts):
        cand = sorted((v[0], k) for k, v in best.items()
                      if (k[0] in inside) != (k[1] in inside) and k not in tried)
        if not cand:
            break
        _, key = cand[0]
        tried.add(key)
        _, a, b = best[key]
        s, t = a["deep"], b["deep"]

        dl = grid.depth_l

        def cost(i, j, L):
            return L * (1.0 + 2.0 / max(dl[j], 1.0))
        sea_l = sea.tolist()
        path = grid.astar(s, t, cost, ok=lambda j: sea_l[j])
        if path is None:
            continue
        dirs = [tip(a)] + [grid.D[k] for k in path] + [tip(b)]
        D = smooth_path(dirs, R, SEA_STEP, iters=20)
        _, w = P.ground(pl, D)
        Pm = D * w[:, None]
        routes.append({"id": f"F{len(routes)}", "a": a["id"], "b": b["id"], "name": f"{a['name']}・{b['name']}フェリー",
                       "P": Pm, "U": D})
        inside.add(key[0])
        inside.add(key[1])
    return routes
