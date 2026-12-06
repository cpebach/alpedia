"""交通網の計画（A-24）：大都市圏の場所と、街 MOD の街・村・農場・港・鉱山・工業地帯・住宅地を線路と道路で結び、
ほかの大陸とは港どうしをフェリーで結ぶ。惑星と seed から毎回同じ結果になる（セーブには入れない）。

- 計画の格子：惑星の表面にほぼ等間隔（GRID m）の点を並べ、となり合う点を結ぶ（本体の pairs_within）。
- 陸の道筋：格子の上で、建設費の一番安い道（A*）を探し、なめらかにして STEP m ごとの点にする（カーブ）。
  建設費：長さ・上り下り・水（橋）・ほかの街の中に加えて、格子の辺の途中の地面を調べた盛り土・切り土の量（尾根を越える・谷を
  渡ると高い）と標高（低い所ほど安い）。実際の鉄道のように、谷・川沿い・海沿いの低く平らな所を通る（A-35）。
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
TOWN_GAP = 14.0            # 街の縁から駅（線路の真ん中）まで（m。駅は町にくっつける。A-54：35 m で町から遠かった）
TOWN_COST = 25.0           # ほかの街の中を通る道の重み
CLIMB_COST = 22.0          # 1 m 上り下りするごとに足す長さ（m）
WATER_COST = 6.0           # 水の上を渡る道の重み（橋）
SMOOTH_ITERS = 80          # 道をなめらかにする回数（多いほどカーブがゆるい）
BENCH_SIDE = 7.0           # 横の傾きを調べる所：線路の真ん中から両側へ（m）
HIGH_SPAN = 600.0          # 地面から VIADUCT_MAX より高い所が続いてよい長さ（m）：似た高さの土地の間の谷を渡る橋（A-41）
HIGH_MAX = 220.0           # 橋の高さの上限（m）
VIADUCT_MAX = 50.0         # 線路が地面（水面）からこれより高くなる線は作らない（A-39：高さ 400 m の高架ができていた）
MAX_DEPTH = 260.0          # これより深い所を通るトンネルは作らない（線を引かない）
EDGE_SAMPLES = (0.5,)      # 格子の辺の途中で地面を調べる所（A-35。真ん中だけ：尾根越え・谷渡りは分かる。点を増やすと読み込みが遅い）
EARTH_SCALE = 14.0         # 辺の真ん中の地面が、両端を結ぶ線からこれだけ（m）ずれると、その辺の長さの重みが 2 倍（盛り土・切り土・高架・トンネル）
STEEP_COST = 150.0         # 坂の上限を越える上り下り 1 m ごとに足す長さ（m）（A-39：山の上の町から谷へまっすぐ下りて、高さ 400 m の高架になっていた）
GRADE_SLACK = 1.3          # 格子の辺の上り下りが（坂の上限 × 長さ）のこの倍までは高くしない（辺の途中でならせる分）
ALT_COST = 1.0 / 500.0     # 標高 1 m ごとに足す長さの割合（低い所ほど安い：谷・海沿いを通る）

# 区間の種類。SHELF は斜面に張り出した線路（山側を削って擁壁、谷側は床を張り出して斜めの支え。A-54）
GROUND, VIADUCT, BRIDGE, CUT, TUNNEL, SHELF = "ground", "viaduct", "bridge", "cut", "tunnel", "shelf"
SHELF_SLOPE = 0.12         # 横の傾き（両側 BENCH_SIDE の地面の差 ÷ 幅）がこれより急なら張り出した線路（平らでない所。A-54）
SHELF_DEV = 9.0            # 粗い道で、平らでない所のレールが地面からこれ（m）より離れれば、斜面に沿う細かい道にする
BRIDGE_REACH = 600.0       # 線が来ない台地の上の町：谷を渡ってこの長さ（m）までの、似た高さの土地へ橋をかける（A-56）
BRIDGE_MIN = 60.0          # その橋の長さの下限（m）
BRIDGE_STEP = 10.0         # 橋の候補を調べる間隔（m）
BRIDGE_GAP = 20.0          # 橋の下が地面からこれ（m）より空く所があること（谷を渡る。同じ台地の上へは渡さない）
BRIDGE_GRADE = 0.7         # 橋の両端の高さの差は（坂の上限 × 長さ）のこの割合まで
BRIDGE_LAND = 60.0         # 渡った先は、この長さ（m）まで似た高さの土地が続くこと（細い岩の上に渡さない）
BRIDGE_BEARINGS = 48       # 橋の向きを調べる数（町のまわり）
BRIDGE_APART = 30.0        # 試す橋の向きどうしの違いの下限（度）
BRIDGE_TRIES = 4           # 町ごとに試す橋の数
BRIDGE_TARGETS = 3         # 橋ごとに試す相手（線のある近い所）の数
DESC_STEP = 12.0           # 崖に沿って下る道：1 歩の長さ（m。A-56）
DESC_TURN = 6.0            # 1 歩で曲がってよい角度（度。半径 約 115 m。線路の点（24 m）ごとに 12 度：MERGE_BEND まで）
DESC_TURNS = 9             # 1 歩で調べる向きの数（-TURN〜+TURN）
DESC_PURSUE = 250.0        # 崖の面に沿ってこれ（m）先の所へ向かう
DESC_GRADE = 0.9           # 坂の上限のこの割合で下る
DESC_RIM = 15.0            # 崖の面：レールよりこれ（m）低い高さの地面との境（台地の上のでこぼこと分ける）
DESC_IN = 4.0              # レールは崖の面から岩の側へこれ（m）の所（山側を少し削った棚）
DESC_AIR = 40.0            # 崖の面から空中へこれ（m）、
DESC_DEEP = 90.0           # 岩の中へこれ（m）より離れた歩（崖の角を渡る高架・トンネル）が
DESC_BAD = 30              # この数続けば、下れない
DESC_FIND = 1200.0         # 崖の面を探して台地の上を進む長さの上限（m）
DESC_MAX = 30000.0         # 下る道の長さの上限（m）
DESC_LAND = 4.0            # 下りきった所：レールと地面の差がこれ（m）より小さい（地面に着いた）
DESC_BELOW = 40.0          # 地面に着かなければ、下りきる高さよりこれ（m）低くなるまで下る
DESC_DONE = 12.0           # 下りきる高さ（相手の駅の地面・まわりの低い土地）とレールの差がこれ（m）より小さくなれば、下りきった
DESC_GRID = 1500.0         # 崖の面までの離れを求める格子：中心から ±（m）
DESC_WIN = 60               # 崖の面までの離れを求める所：今の所のまわり ±（ます）
DESC_WIN_USE = 30          # 求めてある所の真ん中からこれ（ます）までなら、それを使う
DESC_GRIDS = 16           # 覚えておく格子の数
DESC_GRID_SNAP = 1000.0    # 格子の中心はこの間隔（m）にそろえる（近い町・橋で使い回す）
DESC_CELL = 12.0           # 格子の間隔（m）
DESC_BIN = 10.0            # 崖の面を求める高さの間隔（m）
DESC_REACH = 150.0         # 崖の面までの離れを求める上限（m）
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
        # 辺の途中の地面（A-35）：両端を結ぶ線からのずれの平均（m）、途中に水（川・湖）があるか、途中のいちばん浅い水深（m。陸は 0）
        self.earth_l, self.wet_mid_l, self.depth_mid_l = self._edge_terrain(pl)
        self.h_l = self.h.tolist()
        self.water_l = self.water.tolist()
        self.depth_l = self.depth.tolist()

    def _edge_terrain(self, pl):
        a, b = self.nb_a, self.nb_b
        half = a < b                                        # 向きの違う 2 本は同じなので片方だけ調べる
        ua, ub = a[half], b[half]
        ts = np.array(EDGE_SAMPLES)
        D = P.unit(self.D[ua][:, None, :] * (1.0 - ts)[None, :, None] + self.D[ub][:, None, :] * ts[None, :, None]).reshape(-1, 3)
        g, w = P.ground(pl, D)
        G = (g - self.R).reshape(-1, len(ts))
        line = self.h[ua][:, None] * (1.0 - ts)[None] + self.h[ub][:, None] * ts[None]
        dev = np.abs(G - line).mean(1)
        if getattr(pl, "has_water", True):
            wet = (w > g + 0.2).reshape(-1, len(ts)).any(1)
            dep = np.maximum(w - g, 0.0).reshape(-1, len(ts)).min(1)
        else:
            wet = np.zeros(len(ua), bool)
            dep = np.zeros(len(ua))
        # 向きのある辺の並び（nb_a, nb_b）へ戻す
        key = np.minimum(a, b) * len(self.D) + np.maximum(a, b)
        ukey = ua * len(self.D) + ub
        order = np.argsort(ukey)
        pos = order[np.searchsorted(ukey[order], key)]
        return dev[pos].tolist(), wet[pos].tolist(), dep[pos].tolist()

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
                c = di + cost_fn(i, j, lnl[e], e)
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


FINE = 30.0                # 細かい道探しの格子の間隔の下限（m。A-39）
FINE_MAX = 30000           # 細かい道探しの格子の点の数の上限（多ければ間隔を広げる。A-54：細かい道を使うことが増えたので減らした）
FINE_GREED = 1.2           # 見込みに掛ける倍率（1 より大きいと探す点が減る。道は少しだけ最短から外れる）
FINE_MARGIN = 1500.0       # 細かい道探しの範囲：2 つの駅を結ぶ向きの前後の余り（m）
FINE_SIDE = 2500.0         # 細かい道探しの範囲：横の半幅の下限（m）
FINE_STEEP = 400.0         # 坂の上限を越える上り下り 1 m ごとに足す長さ（m）
FINE_GRADE = 0.85          # 坂の上限のこの割合までは高くしない（あとでならす分を残す）
FINE_REACH = 120.0         # 長い 1 歩の長さ（m）：斜面を斜めに少しずつ下る向きを表す（A-41）
FINE_RELAX = 12            # 細かい道をならす回数（多いと斜面に沿う曲がりが消えて、また崖から離れる）


UNKINK_BEND = 4.5          # 細かい道の角を丸める：点ごとの向きの変わりがこれ（度）より大きい所だけならす（A-41）
UNKINK_ITERS = 300


def _length(D, R):
    """向きの並びの長さ（m）"""
    D = np.asarray(D, float)
    return float(np.sum(np.arccos(np.clip(np.sum(D[1:] * D[:-1], 1), -1, 1)))) * R if len(D) > 1 else 0.0


def _unkink(D, R, step, max_deg=UNKINK_BEND, iters=UNKINK_ITERS):
    """急に折れる所（細かい道と駅の前後のつなぎ目・格子の角）だけをならす。斜面に沿うゆるい曲がりは残す（両端は動かさない。
    A-41：つなぎ目で 85〜130 度折れて、2 本を直通にできず終点が 2 つ並んでいた）"""
    Dd = _resample(np.asarray(D, float), R, step)
    cmax = np.cos(np.radians(max_deg))
    for it in range(iters):
        if len(Dd) < 3:
            break
        T = np.diff(Dd, axis=0)
        T /= np.maximum(np.linalg.norm(T, axis=1), 1e-15)[:, None]
        bad = np.sum(T[:-1] * T[1:], 1) < cmax              # 点 1..n-2
        if not bad.any():
            break
        m = np.zeros(len(Dd), bool)
        m[1:-1] = bad
        m[1:-1] |= m[:-2] | m[2:]                            # となりも一緒に
        m[0] = m[-1] = False
        Dd[m] = Dd[m] * 0.5 + (np.roll(Dd, 1, 0)[m] + np.roll(Dd, -1, 0)[m]) * 0.25
        Dd /= np.sqrt(np.einsum("ij,ij->i", Dd, Dd))[:, None]
        if it % 4 == 3:
            Dd = _resample(Dd, R, step)                      # 間隔をそろえ直すのは時々（毎回だと遅い。A-54）
    return _densify(_resample(Dd, R, step), R, step)


def _hermite(pts, tans, R, step, scale=1.0):
    """点 pts を向き tans で通る、なめらかな曲線（区間ごとの 3 次エルミート。向きが続くので折れない）→ step m ごとの向き。
    smooth_path よりずっと速い（2 本をつなぎ直す所をたくさん試す。A-41）"""
    out = [P.unit(np.asarray(pts[0], float))]
    for p0, p1, t0, t1 in zip(pts[:-1], pts[1:], tans[:-1], tans[1:]):
        a, b = np.asarray(p0, float) * R, np.asarray(p1, float) * R
        L = float(np.linalg.norm(b - a))
        n = max(int(np.ceil(L / (step / 3))), 2)
        u = np.linspace(0.0, 1.0, n + 1)[1:, None]
        h00, h10, h01, h11 = 2 * u ** 3 - 3 * u ** 2 + 1, u ** 3 - 2 * u ** 2 + u, -2 * u ** 3 + 3 * u ** 2, u ** 3 - u ** 2
        q = h00 * a + h10 * (np.asarray(t0) * L * scale) + h01 * b + h11 * (np.asarray(t1) * L * scale)
        out.extend(P.unit(q))
    return _densify(_resample(np.array(out), R, step), R, step)


def fine_path(pl, p0, p1, avoid=()):
    """p0 → p1 の、坂の上限（3.5%）を守って地面に沿う道（向きの並び）。山の上の町と谷の町の間などで、
    遠回りでも斜面・崖に沿って少しずつ上り下りする（A-39：まっすぐ下りて高さ 400 m の高架になっていた）。
    道探しは本体（grade_path）。avoid：[(向き, 半径 m)]（ほかの街。中を通ると高い）。届かなければ None"""
    R = pl.radius
    L = float(np.arccos(np.clip(p0 @ p1, -1, 1))) * R
    gab = P.ground(pl, np.array([p0, p1]))[0] - R
    need = abs(float(gab[0] - gab[1])) / (P.GRADE * FINE_GRADE)
    # 範囲：高低差を坂の上限で下るのに要る長さが入る広さ（山のまわりを何周もして下れるように。A-41）
    D = _grade_leg(pl, p0, p1, avoid, L / 2 + max(FINE_MARGIN, need / 5), max(FINE_SIDE, 0.6 * L, need / 5), FINE)
    if D is None:
        return None
    D = _relax(_resample(_densify(D, R, P.STEP), R, P.STEP), FINE_RELAX)
    return _densify(_resample(D, R, P.STEP), R, P.STEP)


def _grade_leg(pl, p0, p1, avoid, U, W, sp_min):
    """p0 → p1 の坂の上限を守る道を、p0・p1 を結ぶ向きの長さ 2U・幅 2W の格子（間隔 sp_min 以上。点の数は FINE_MAX まで）で探す。
    向きの並び（格子の点。ならす前）か None"""
    R = pl.radius
    m = P.unit(p0 + p1)
    e1 = p1 - p0
    e1 = P.unit(e1 - m * (e1 @ m))
    e2 = np.cross(m, e1)
    sp = max(sp_min, float(np.sqrt(4 * U * W / FINE_MAX)))
    nu, nv = int(2 * U / sp) + 1, int(2 * W / sp) + 1
    uu = -U + np.arange(nu) * sp
    vv = -W + np.arange(nv) * sp
    Dg = P.unit(m[None, None] * R + e1[None, None] * uu[:, None, None] + e2[None, None] * vv[None, :, None]).reshape(-1, 3)
    g, w = P.ground(pl, Dg)
    extra = np.ones(len(Dg))
    if getattr(pl, "has_water", True):
        extra += (w > g + 0.2) * WATER_COST
    town = np.zeros(len(Dg), bool)
    for d_, r_ in avoid:
        town |= Dg @ d_ > np.cos(r_ / R)

    def idx(p):
        q = p * R - m * R * (p @ m)
        i = int(round((float(q @ e1) + U) / sp))
        j = int(round((float(q @ e2) + W) / sp))
        return min(max(i, 0), nu - 1) * nv + min(max(j, 0), nv - 1)
    s0, t0 = idx(p0), idx(p1)
    town[[s0, t0]] = False
    extra += town * TOWN_COST
    path = _core().grade_path(np.ascontiguousarray(g - R), extra, nu, nv, float(sp), s0, t0,
                              CLIMB_COST, FINE_STEEP, P.GRADE * FINE_GRADE, FINE_GREED,
                              max(3, int(round(FINE_REACH / sp))), EARTH_SCALE)
    if not len(path):
        return None
    return np.vstack([p0[None], Dg[path[1:-1]], p1[None]]) if len(path) > 2 else np.vstack([p0[None], p1[None]])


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
def landmark_mask(pl, D):
    """向き D の点が地形の名所（惑星の定義の "features"）の範囲の中か (N,) bool"""
    feats = pl.defn.get("features") or []
    D = np.asarray(D, float).reshape(-1, 3)
    out = np.zeros(len(D), bool)
    for f in feats:
        x, z = (list(f["at"]) + [0.0])[:2]
        dist = float(np.hypot(x, z))
        a = dist / pl.radius
        c = np.array([0.0, 1.0, 0.0]) if dist < 1e-9 else np.array([np.sin(a) * x / dist, np.cos(a), np.sin(a) * z / dist])
        out |= D @ c > np.cos(float(f["radius"]) / pl.radius)
    return out


LANDMARK_MIN = 3            # 名所の中：前後この数の点のいちばん低い地面を目標に（石柱・岩の塔の上へ線路を上げない。A-27）


TALL_FROM = 30.0           # 2 つの高さの案を比べるとき、地面からこれ（m）より高い所は
TALL_COST = 5.0            # 掘る深さのこの倍の悪さに数える


def profile(pl, D, fixed_h=None):
    """道筋の向き D → (レールの真ん中の点 P（惑星ローカル）, 地表の半径 g, 水面の半径 w)。深すぎれば None。
    fixed_h：高さの決まった所（谷を渡る橋・崖に沿って下る棚）のレールの高さ（標高 m。ほかは nan。A-56）"""
    R = pl.radius
    g, w = P.ground(pl, D)
    h = g - R
    wl = w - R
    wet = wl > h + 0.2
    # 線路の真ん中の地面に沿う：斜面では山側を削り、谷側へ張り出す（A-54：山側の高さにそろえて、高架ばかりになっていた）
    tgt = np.where(wet, wl + 6.0, h + 0.6)
    inside = landmark_mask(pl, D)
    if inside.any():
        m = LANDMARK_MIN
        pad = np.concatenate([np.full(m, np.inf), tgt, np.full(m, np.inf)])
        low = np.min(np.stack([pad[j:j + len(tgt)] for j in range(2 * m + 1)]), axis=0)
        tgt = np.where(inside & ~wet, low, tgt)
    k = 3
    pad = np.concatenate([np.full(k, tgt[0]), tgt, np.full(k, tgt[-1])])
    sm = np.convolve(pad, np.ones(2 * k + 1) / (2 * k + 1), mode="valid")
    sm = np.maximum(sm, np.where(wet, wl + 6.0, -1e9))
    span = None
    if fixed_h is not None:
        span = ~np.isnan(fixed_h)
        sm = np.where(span, fixed_h, sm)             # 橋・崖の棚：決まった高さ（谷の底・崖の上へならさない）
    ds = float(np.mean(np.arccos(np.clip(np.sum(D[:-1] * D[1:], 1), -1, 1)))) * R if len(D) > 1 else P.STEP
    # 勾配の制限（Python の数で。np.clip を点ごとに呼ぶと遅い。A-27）
    lim = P.GRADE * ds
    top = np.maximum(h, np.where(wet, wl, h))

    def clamp(v, back_first):
        """勾配の制限：前から・後ろからの順に寄せる（順で結果が変わる）"""
        v = v.tolist()
        n_ = len(v)
        for _ in range(2):
            for rng, o in ((range(n_ - 2, -1, -1), 1), (range(1, n_), -1)) if back_first else                           ((range(1, n_), -1), (range(n_ - 2, -1, -1), 1)):
                for i in rng:
                    lo, hi = v[i + o] - lim, v[i + o] + lim
                    v[i] = lo if v[i] < lo else (hi if v[i] > hi else v[i])
        return np.asarray(v)

    def why(sm_):
        """作れない理由（作れれば None）と、悪さ（掘る深さの和 ＋ 高い高架の高さの和。小さい方を選ぶ：
        切り通し・トンネルより崖に張り出す高架に。ただし高すぎる高架は避ける）"""
        dep = float(np.max(h - sm_))
        clr = sm_ - top
        bad = float(np.sum(np.maximum(h - sm_, 0.0)) + TALL_COST * np.sum(np.maximum(clr - TALL_FROM, 0.0)))
        if dep > MAX_DEPTH:
            return "depth %d" % dep, bad
        # 高い所（地面・水面から VIADUCT_MAX より上）は、谷を渡る橋（HIGH_SPAN まで続く）だけ。長く続けば下りきれない坂の高架（A-39）
        hi_ = clr > VIADUCT_MAX
        if span is not None:
            hi_ = hi_ & ~span                        # 谷を渡る橋・崖の棚は高くてよい（作るときに調べてある）
        if hi_.any():
            run = best = 0
            for x in hi_.tolist():
                run = run + 1 if x else 0
                best = max(best, run)
            if best * ds > HIGH_SPAN or float(clr.max()) > HIGH_MAX:
                return "viaduct %d span %d" % (float(clr.max()), best * ds), bad
        return None, bad
    # 前から寄せる・後ろから寄せるの両方を作り、作れて悪さの小さい方（路線の向きで結果が変わらない。A-41：
    # 逆向きにすると作れない路線があり、2 本をつなぎ直せなかった）
    c1, c2 = clamp(sm, False), clamp(sm, True)
    (y1, b1), (y2, b2) = why(c1), why(c2)
    if y1 is not None and y2 is not None:
        return None                                        # 坂の上限で下りきれず、高すぎる高架・深すぎる切り通しになる
    if y1 is None and y2 is None:
        sm = c1 if b1 < b2 - 1e-6 else (c2 if b2 < b1 - 1e-6 else (c1 + c2) / 2)
    else:
        sm = c1 if y1 is None else c2
    return D * (R + sm)[:, None], g, w


def side_ground(pl, D):
    """線路の右・左 BENCH_SIDE m の地面の半径 (N, 2)（右 = 上 × 前。build.segment_place と同じ）"""
    D = np.asarray(D, float)
    R = pl.radius
    if len(D) < 2:
        g, _ = P.ground(pl, D)
        return np.stack([g, g], 1)
    T_ = np.gradient(D, axis=0)
    sd = np.cross(D, T_)
    sd /= np.maximum(np.linalg.norm(sd, axis=1), 1e-12)[:, None]
    gs, _ = P.ground(pl, np.concatenate([P.unit(D * R + sd * BENCH_SIDE), P.unit(D * R - sd * BENCH_SIDE)]))
    return np.stack([gs[:len(D)], gs[len(D):]], 1)


def steep_mask(gs):
    """点ごとに、横に傾いた（平らでない）所か"""
    gs = np.asarray(gs, float)
    return np.abs(gs[:, 0] - gs[:, 1]) / (2 * BENCH_SIDE) > SHELF_SLOPE


def kinds(P_, g, w, rail_top, gs=None, span=None, ledge=None):
    """区間（点 i → i+1）ごとの種類。gs（side_ground）があれば、平らでない所は張り出した線路（SHELF）：
    トンネル・高架にしない（A-54）。span：谷を渡る橋の点（高架）・ledge：崖に沿って下る棚の点（張り出した線路。A-56）"""
    r = np.linalg.norm(P_, axis=1)
    wet = w > g + 0.2
    st = steep_mask(gs) if gs is not None else np.zeros(len(P_), bool)
    sp = np.asarray(span, bool) if span is not None else np.zeros(len(P_), bool)
    lg = np.asarray(ledge, bool) if ledge is not None else np.zeros(len(P_), bool)
    out = []
    for i in range(len(P_) - 1):
        rr = min(r[i], r[i + 1])
        gg = max(g[i], g[i + 1])
        if wet[i] or wet[i + 1]:
            out.append(BRIDGE)
        elif sp[i] and sp[i + 1]:
            out.append(VIADUCT if rr - rail_top - min(g[i], g[i + 1]) > VIADUCT_CLEAR else GROUND)
        elif lg[i] and lg[i + 1] and (st[i] or st[i + 1] or abs(gg - rr) > CUT_ABOVE + 1.0):
            # 崖に沿って下る所：岩の中ならトンネル、崖から離れた空中なら高架、ほかは崖の面に切り込んだ棚
            # （山側は削る・谷側は張り出す）
            sg = gs[i:i + 2] if gs is not None else np.array([[g[i]] * 2, [g[i + 1]] * 2])
            if min(g[i], g[i + 1], float(sg.min())) - rr > TUNNEL_COVER:
                out.append(TUNNEL)
            elif rr - rail_top - max(g[i], g[i + 1], float(sg.max())) > VIADUCT_CLEAR:
                out.append(VIADUCT)
            else:
                out.append(SHELF)
        elif st[i] or st[i + 1]:
            out.append(SHELF)
        elif gg - rr > TUNNEL_COVER:
            out.append(TUNNEL)
        elif gg - rr > CUT_ABOVE:
            out.append(CUT)                     # 地面がレールより上：掘る（床が少し埋まるのはふつうの地面の区間）
        elif rr - rail_top - min(g[i], g[i + 1]) > VIADUCT_CLEAR:
            out.append(VIADUCT)
        else:
            out.append(GROUND)
    return out


SHARED = "shared"          # スイッチバックで来た線路を戻る所（線路・高架は前の区間と同じ。作らない。A-41）
SW_JUNC = 60.0             # スイッチバック：駅のホームの端から分かれ目までの長さ（m）
SW_BEND = 14.0             # スイッチバックの分かれ目からほかの線へ渡る線路の、点ごとの向きの変わりの上限（度）
SW_MAX = 900.0             # 渡る線路の長さの上限（m）
SPLICE_REACH = 600.0       # 町のまわりだけつなぎ直すとき、今の終点からどこまで離れた所で分かれるか（m）
SPLICE_STEP = 120.0        # その所を試す間隔（m）
SPLICE_TRIES = 4           # 2 本を町のまわりだけつなぎ直すとき、駅を置く所ごとに高さを調べる数（A-41）
SW_REACH = 800.0           # 渡る線路を rb のどこまで先へつないでよいか（分かれ目から。m）


def restation(pl, sts, Pm, U, g):
    """つなぎ直した路線の駅のくり抜きを、新しい線路の高さで決め直す（A-41）。折り返した後の同じ駅（alias）は建てない"""
    S = np.concatenate([[0.0], np.cumsum(np.linalg.norm(np.diff(Pm, axis=0), axis=1))])
    for st in sts:
        st.pop("cavern", None)
        if not st.get("alias"):
            _station_cut(pl, st, Pm, U, S, g)


def rev_route(r):
    """路線を逆向きに（a と b、駅の並び、線路 0 と 1 を入れ替える）"""
    P_ = np.asarray(r["P"])[::-1].copy()
    S = np.concatenate([[0.0], np.cumsum(np.linalg.norm(np.diff(P_, axis=0), axis=1))])
    L = float(S[-1])
    out = dict(r)
    out.update({"a": r["b"], "b": r["a"], "nodes": list(r["nodes"])[::-1], "P": P_, "U": np.asarray(r["U"])[::-1].copy(),
                "ground": np.asarray(r["ground"])[::-1].copy(), "water": np.asarray(r["water"])[::-1].copy(),
                "side": np.asarray(r["side"])[::-1, ::-1].copy(),                 # 逆向きでは右と左が入れ替わる
                "kinds": list(r["kinds"])[::-1],
                "stations": [dict(st, s=L - st["s"]) for st in r["stations"][::-1]],
                "tracks": [np.asarray(r["tracks"][1])[::-1].copy(), np.asarray(r["tracks"][0])[::-1].copy()]})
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
        gs = ln.get("side")
        r = np.linalg.norm(Pm, axis=1)
        for i, k in enumerate(ln["kinds"]):
            # 張り出した線路は、山側の地面がレールより上の所だけ削る（谷側は空いている）
            if k in (CUT, TUNNEL) or (k == SHELF and gs is not None
                                      and float(max(gs[i].max(), gs[i + 1].max()) - min(r[i], r[i + 1])) > CUT_ABOVE):
                A.append(Pm[i] + U[i] * BORE_UP)
                B.append(Pm[i + 1] + U[i + 1] * BORE_UP)
    Rr = [BORE_R] * len(A)
    for ln in lines:
        for st in ln.get("stations", []):
            for a_, b_, r_ in st.get("cavern", []):
                A.append(a_)
                B.append(b_)
                Rr.append(r_)
    if not A:
        return None
    return np.array(A), np.array(B), np.array(Rr)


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


def _endpoint(node, toward, R, extra=0.0):
    """駅（線路の端）の向き：大都市圏の場所は中心から STATION_OFF、街は縁の外（TOWN_GAP）。
    extra：さらに相手の方へ離す（m。山の上の町の駅をふもとに置く。A-29）"""
    d = node["d"]
    t = P.unit(toward - d * (toward @ d))
    off = (P.STATION_OFF if node["mega"] else node["r"] + TOWN_GAP) + extra
    return P.unit(d * R + t * off)


def bridge_anchors(pl, node):
    """線が来ない台地の上の町（A-56）：町のまわりの向きごとに、駅の所から谷を渡って最も近い、似た高さの土地（橋の先）を探す。
    [(駅の点の向き, 橋の先の向き, 町の地面の標高, 橋の先の地面の標高)]（短い順。向きが BRIDGE_APART 度より離れた物を BRIDGE_TRIES まで）"""
    R = pl.radius
    d = node["d"]
    e1 = P.unit(np.cross(d, [0.0, 0.0, 1.0] if abs(d[2]) < 0.9 else [1.0, 0.0, 0.0]))
    e2 = np.cross(d, e1)
    base = node["r"] + TOWN_GAP
    ang = np.arange(BRIDGE_BEARINGS) * (2 * np.pi / BRIDGE_BEARINGS)
    T = np.cos(ang)[:, None] * e1[None] + np.sin(ang)[:, None] * e2[None]          # (B, 3)
    s_ = np.arange(0.0, BRIDGE_REACH + BRIDGE_LAND + BRIDGE_STEP, BRIDGE_STEP)        # 駅の所からの長さ
    X = P.unit(d[None, None] * R + T[:, None] * (base + s_)[None, :, None])           # (B, n, 3)
    g, w = P.ground(pl, X.reshape(-1, 3))
    h = (g - R).reshape(len(ang), -1)
    wet = (w > g + 0.2).reshape(len(ang), -1)
    h_town = float(P.ground(pl, d[None])[0][0] - R)
    out = []
    nl = int(round(BRIDGE_LAND / BRIDGE_STEP))
    for b in range(len(ang)):
        if wet[b, 0]:
            continue
        for J in range(int(BRIDGE_MIN / BRIDGE_STEP), len(s_) - nl):
            L = s_[J] + 1e-9
            hq = h[b, J]
            if wet[b, J] or abs(hq - h_town) > P.GRADE * L * BRIDGE_GRADE:
                continue
            rail = h_town + (hq - h_town) * s_[:J + 1] / L
            clr = rail - h[b, :J + 1]
            if clr.min() < -2.0 or clr.max() < BRIDGE_GAP or clr.max() > HIGH_MAX or wet[b, :J + 1].any():
                continue
            land = h[b, J:J + nl + 1]
            if np.abs(land - hq).max() > P.GRADE * BRIDGE_LAND * 2 or wet[b, J:J + nl + 1].any():
                continue
            out.append((float(L), b, J, float(hq)))
            break
    out.sort()
    chosen = []
    for L, b, J, hq in out:
        if all(abs((ang[b] - ang[c] + np.pi) % (2 * np.pi) - np.pi) > np.radians(BRIDGE_APART) for _, c, _, _ in chosen):
            chosen.append((L, b, J, hq))
        if len(chosen) >= BRIDGE_TRIES:
            break
    return [(P.unit(d * R + T[b] * base), X[b, J], h_town, hq) for _, b, J, hq in chosen]


class _FaceGrid:
    """崖の面までの離れ（A-56）：c（向き）のまわり ±DESC_GRID m の格子（DESC_CELL m ごと）の地面の高さと、
    高さ DESC_BIN m ごとの「地面がその高さより上（岩）か」の境までの離れ（岩の外 +・中 -。DESC_REACH m まで）"""

    def __init__(self, pl, c):
        R = pl.radius
        self.R = R
        self.c = np.asarray(c, float)
        F = P.frame(self.c)
        self.e1, self.e2 = F[0], F[2]
        self.n = int(2 * DESC_GRID / DESC_CELL) + 1
        xs = (np.arange(self.n) - (self.n - 1) / 2) * DESC_CELL
        G = P.unit(self.c[None, None] * R + self.e1[None, None] * xs[None, :, None] + self.e2[None, None] * xs[:, None, None])
        g, w = P.ground(pl, G.reshape(-1, 3))
        self.g = (g - R).reshape(self.n, self.n)
        self.wet = (w > g + 0.2).reshape(self.n, self.n)
        self.sd = {}
        self.hand = 1.0 if float(np.cross(self.c, self.e1) @ self.e2) > 0 else -1.0     # 上 × 列の向き = ±行の向き

    def _field(self, b, i, j):
        """高さの段 b の、(行 i, 列 j) のまわり ±DESC_WIN ますの離れ：(離れ, 始まりの行, 列)。
        近い所（DESC_WIN_USE ます）で求めてあればそれを使う（崖に沿って下る道の近くだけ求める。速さのため）"""
        wins = self.sd.setdefault(b, [])
        for ci, cj, f, r0, c0 in wins:
            if abs(i - ci) <= DESC_WIN_USE and abs(j - cj) <= DESC_WIN_USE:
                return f, r0, c0
        ci = min(max(int(round(i)), 0), self.n - 1)
        cj = min(max(int(round(j)), 0), self.n - 1)
        r0, c0 = max(ci - DESC_WIN, 0), max(cj - DESC_WIN, 0)
        rock = self.g[r0:ci + DESC_WIN + 1, c0:cj + DESC_WIN + 1] > b * DESC_BIN
        # 境：岩と岩でない所が隣り合うます（そこは半ます）からの離れ（岩の中は -）
        edge = np.zeros_like(rock)
        for ax in (0, 1):
            dif = np.diff(rock, axis=ax)
            if ax == 0:
                edge[:-1] |= dif
                edge[1:] |= dif
            else:
                edge[:, :-1] |= dif
                edge[:, 1:] |= dif
        d = np.maximum(_spread(edge), DESC_CELL / 2)
        f = np.where(rock, -d, d).astype(np.float32)
        wins.append((ci, cj, f, r0, c0))
        return f, r0, c0

    def point(self, i, j):
        """格子の (行, 列) の向き"""
        o = (self.n - 1) / 2
        return P.unit(self.c * self.R + self.e1 * ((j - o) * DESC_CELL) + self.e2 * ((i - o) * DESC_CELL))

    def ij(self, X):
        """X（…, 3）の格子の (行, 列)（小数）"""
        d = X @ self.c
        x = (X @ self.e1) * self.R / d
        y = (X @ self.e2) * self.R / d
        o = (self.n - 1) / 2
        return y / DESC_CELL + o, x / DESC_CELL + o

    def at(self, X, h):
        """X（…, 3）の、高さ h（標高 m。ひとつ）の崖の面までの離れ（m）。格子の外は +DESC_REACH"""
        i, j = self.ij(X)
        f, r0, c0 = self._field(int(np.floor(h / DESC_BIN)), float(np.mean(i)), float(np.mean(j)))
        i, j = i - r0, j - c0
        i0 = np.clip(np.floor(i).astype(int), 0, f.shape[0] - 2)
        j0 = np.clip(np.floor(j).astype(int), 0, f.shape[1] - 2)
        di = np.clip(i - i0, 0, 1)
        dj = np.clip(j - j0, 0, 1)
        v = (f[i0, j0] * (1 - di) * (1 - dj) + f[i0 + 1, j0] * di * (1 - dj)
             + f[i0, j0 + 1] * (1 - di) * dj + f[i0 + 1, j0 + 1] * di * dj)
        inside = (i + r0 >= 0) & (i + r0 <= self.n - 1) & (j + c0 >= 0) & (j + c0 <= self.n - 1)
        return np.where(inside, v, DESC_REACH)


def _spread(src):
    """格子の各点から src（真の所）までの離れ（m。DESC_REACH まで。8 方向に 1 ますずつ広げる）"""
    d = np.where(src, 0.0, DESC_REACH)
    n0, n1 = d.shape
    steps = [(di, dj, DESC_CELL * float(np.hypot(di, dj))) for di in (-1, 0, 1) for dj in (-1, 0, 1) if di or dj]
    for _ in range(int(DESC_REACH / DESC_CELL) + 1):
        e = d.copy()
        for di, dj, c in steps:
            dst = e[max(di, 0):n0 + min(di, 0), max(dj, 0):n1 + min(dj, 0)]
            np.minimum(dst, d[max(-di, 0):n0 + min(-di, 0), max(-dj, 0):n1 + min(-dj, 0)] + c, out=dst)
        if np.array_equal(e, d):
            break
        d = e
    return d


_FACE_CACHE = {}


def _face_grid(pl, p0):
    R = pl.radius
    key = (id(pl),) + tuple(np.round(np.asarray(p0) * R / DESC_GRID_SNAP).astype(int))
    fg = _FACE_CACHE.get(key)
    if fg is None:
        if len(_FACE_CACHE) >= DESC_GRIDS:
            _FACE_CACHE.pop(next(iter(_FACE_CACHE)))       # いちばん古い格子を捨てる
        fg = _FaceGrid(pl, P.unit(np.round(np.asarray(p0) * R / DESC_GRID_SNAP) * DESC_GRID_SNAP))
        _FACE_CACHE[key] = fg
    return fg


def _face_ahead(fg, p, lev, side, R):
    """崖の面（高さ lev の岩との境から岩の側へ DESC_IN m の線）に沿って、p から DESC_PURSUE m 先の所。
    面から遠ければ面へ向かう。岩を左（side +1）・右（-1）に見て進む（格子の上で。速さのため）"""
    i, j = (float(v) for v in fg.ij(p))
    f, r0, c0 = fg._field(int(np.floor(lev / DESC_BIN)), i, j)
    i, j = i - r0, j - c0
    m0, m1 = f.shape[0] - 1, f.shape[1] - 1

    def val(a, b):
        a = min(max(a, 0.0), m0 - 1e-6)
        b = min(max(b, 0.0), m1 - 1e-6)
        a0, b0 = int(a), int(b)
        da, db = a - a0, b - b0
        return (f[a0, b0] * (1 - da) * (1 - db) + f[a0 + 1, b0] * da * (1 - db)
                + f[a0, b0 + 1] * (1 - da) * db + f[a0 + 1, b0 + 1] * da * db)

    rot = side * fg.hand
    for _ in range(int(DESC_PURSUE / DESC_CELL)):
        gi = val(i + 0.5, j) - val(i - 0.5, j)               # 空中の側へ（行・列）
        gj = val(i, j + 0.5) - val(i, j - 0.5)
        gn = float(np.hypot(gi, gj))
        if gn < 1e-6:
            break
        gi, gj = gi / gn, gj / gn
        e = float(val(i, j)) + DESC_IN
        if abs(e) > DESC_AIR:
            i, j = i - np.sign(e) * gi, j - np.sign(e) * gj                     # 崖の面へ
        else:
            c = min(max(e / DESC_CELL, -1.0), 1.0)
            i, j = i + rot * gj - c * gi, j - rot * gi - c * gj               # 面に沿って（面からのずれを直しながら）
    return fg.point(i + r0, j + c0)


_DESC_CACHE = {}


def _descend(pl, p0, t0, h0, side, floor):
    """cliff_descent の片側（岩を左 side=+1・右 -1 に見る）：floor（標高 m）より下で地面に着くまで、
    または崖の面から外れるまでの (向きの並び, レールの標高, 地面に着いた点か)。同じ所から何度も呼ばれるので覚えておく"""
    R = pl.radius
    key = (id(pl), side, round(floor), round(float(h0))) + tuple(np.round(p0 * R).astype(int)) + tuple(np.round(t0 * 100).astype(int))
    hit = _DESC_CACHE.get(key)
    if hit is not None:
        return hit
    if len(_DESC_CACHE) > 256:
        _DESC_CACHE.clear()
    fg = _face_grid(pl, p0)
    drop = P.GRADE * DESC_GRADE * DESC_STEP
    turns = np.radians(np.linspace(-DESC_TURN, DESC_TURN, DESC_TURNS))
    p, t, h = p0, t0, float(h0)
    out, hs = [p], [h]
    on, bad = False, 0
    for _ in range(int(DESC_MAX / DESC_STEP)):
        if h <= floor - DESC_BELOW:
            break
        n = np.cross(p, t)
        H = np.cos(turns)[:, None] * t[None] + np.sin(turns)[:, None] * n[None]          # (k, 3)
        hl = h - (drop if on else 0.0)
        i_, j_ = fg.ij(p)
        if min(i_, j_, fg.n - 1 - i_, fg.n - 1 - j_) * DESC_CELL < DESC_PURSUE + DESC_REACH + 200.0:
            fg = _face_grid(pl, p)                           # 格子の端に近い：今の所のまわりの格子にする
        # 崖の面に沿って先の所へ向かう（曲がりの上限まで。崖の角は短いトンネル・高架で近道）
        q = _face_ahead(fg, p, hl - DESC_RIM, side, R)
        k = int(np.argmax(H @ q))
        X = P.unit(p * R + H[k] * DESC_STEP)
        s0 = float(fg.at(X[None], hl - DESC_RIM)[0])
        if not on and abs(s0 + DESC_IN) < DESC_AIR:
            on = True                                        # 崖の面に着いた：ここから下る
        off = s0 > DESC_AIR or s0 < -DESC_DEEP
        bad = bad + 1 if (off or not on) else 0
        if bad >= (DESC_BAD if on else int(DESC_FIND / DESC_STEP)):
            break
        p = X
        t = P.unit(H[k] - p * (H[k] @ p))
        h = hl
        out.append(p)
        hs.append(h)
        if h <= floor:
            gp, wp = P.ground(pl, p[None])
            if abs(float(gp[0]) - R - h) < DESC_LAND and wp[0] <= gp[0] + 0.2:
                break                                        # 下りきって地面に着いた
    out = np.array(out)
    hs = np.array(hs)
    g_, w_ = P.ground(pl, out)
    res = (out, hs, (np.abs(g_ - R - hs) < DESC_LAND) & (w_ <= g_ + 0.2))
    _DESC_CACHE[key] = res
    return res


def cliff_descent(pl, p0, t0, h0, goal, h_goal):
    """崖に沿って少しずつ下る道（A-56）：p0（向き）から、高さ h0（標高 m）から坂の上限で下りながら、
    レールの高さの崖の面（地面がレールより DESC_RIM m 低い所との境）から岩の側へ DESC_IN m の所をたどる。
    崖の面までの離れは格子で求めておき、崖の面に沿って DESC_PURSUE m 先の所へ向かう（曲がりは 1 歩 DESC_TURN 度まで。
    崖の角は短いトンネル・高架で近道）。崖の面に着くまでは台地の上を崖の面へ向かう。
    崖の面から離れた歩（岩の中 DESC_DEEP m・空中 DESC_AIR m より先）が DESC_BAD 続けば、そこまで。
    岩を左に見る道・右に見る道のうち、下りきった所が相手の駅 goal へ近い方。
    下りきる所：相手の駅の地面 h_goal か、まわりの低い土地の高さより低く、地面に着いた所。
    (向きの並び（p0 から）, レールの標高) か None（下れない）"""
    R = pl.radius
    p0 = np.asarray(p0, float)
    t0 = P.unit(t0 - p0 * (t0 @ p0))
    goal = np.asarray(goal, float)
    fg = _face_grid(pl, p0)
    # まわりの低い土地（崖の下）
    base = float(np.percentile(np.where(fg.wet, np.maximum(fg.g, 0.0), fg.g), 10)) + DESC_DONE
    stop = max(float(h_goal) + DESC_DONE, base)
    if h0 <= stop:
        return np.array([p0]), np.array([float(h0)])
    best = None
    for side in (1.0, -1.0):
        out, hs, land = _descend(pl, p0, t0, h0, side, base)
        j = np.nonzero((hs <= stop) & land)[0]
        if not len(j):
            continue
        j = int(j[0])
        d = float(np.arccos(np.clip(out[j] @ goal, -1, 1)))
        if best is None or d < best[0]:
            best = (d, out[:j + 1], hs[:j + 1])
    return None if best is None else best[1:]


RETRY_TRIES = 6            # 線が来なかった所を、ほかの所とつなぎ直す数
PLATFORM_GAP = 45.0        # 同じ町のほかの路線の駅とこれより近ければ横へずらす（m）   # 山の上の町へ線路が届かないとき、駅を相手の方へ離す長さ（m）を順に試す


STATION_GUIDE = 70.0       # 途中の駅：前後この長さ（m）は線路が駅の向きにまっすぐ来るように道しるべを置く
STATION_CUT_R = 7.0        # 地上の駅のまわりの地面を掘るくり抜きの半径（m。線路の左右 STATION_CUT_X に 2 本。A-54）
STATION_CUT_UP = 4.0       # その中心：レールの上面から上へ（m）
STATION_CUT_X = 4.0
STAIR_W = 3.0              # 駅の階段の幅（m）


def _edges(nodes, grid, R):
    """大陸ごとに、近い所から全部つなぐ（最小全域木）＋ 大きな街どうし"""
    lab = grid.land_labels()
    cont = [int(lab[grid.nearest(n["d"], ~grid.water)]) for n in nodes]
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
        for x in big:
            for y in big:
                if x < y and (x, y) not in edges and (y, x) not in edges:
                    edges.append((x, y))
    return edges


def _chains(nodes, edges):
    """一つなぎにできる所はつなぐ（A-25）：町ごとに、いちばんまっすぐ続く線どうしを組にし、組をたどって路線（町の並び）にする。
    組にならない線はその町で終わる（乗り換え）"""
    inc = {}
    for e, (x, y) in enumerate(edges):
        inc.setdefault(x, []).append((e, y))
        inc.setdefault(y, []).append((e, x))
    pair = {}
    for n, lst in inc.items():
        if len(lst) < 2:
            continue
        d = nodes[n]["d"]

        def tdir(o):
            v = nodes[o]["d"] - d * (nodes[o]["d"] @ d)
            return v / max(np.linalg.norm(v), 1e-12)
        cands = sorted((float(tdir(oa) @ tdir(ob)), ea, eb) for i, (ea, oa) in enumerate(lst) for (eb, ob) in lst[i + 1:])
        used = set()
        for dv, ea, eb in cands:
            if dv > -0.2:                           # 100° より曲がる所ではつながない
                break
            if ea in used or eb in used:
                continue
            pair[(ea, n)], pair[(eb, n)] = eb, ea
            used |= {ea, eb}

    def other(e, n):
        x, y = edges[e]
        return y if n == x else x
    done, out = set(), []
    for e0 in range(len(edges)):
        if e0 in done:
            continue
        # 組をさかのぼって端（組になっていない所）を探す
        e, n, seen = e0, edges[e0][0], set()
        while (e, n) in pair and pair[(e, n)] not in seen and pair[(e, n)] not in done:
            seen.add(e)
            pe = pair[(e, n)]
            n = other(pe, n)
            e = pe
        seq = [n]
        while True:
            done.add(e)
            n = other(e, n)
            seq.append(n)
            ne = pair.get((e, n))
            if ne is None or ne in done:
                break
            e = ne
        out.append(seq)
    return out


def _through(node, prev_d, next_d, R):
    """途中の駅の線路の点（町の横）と、駅の向き"""
    d = node["d"]
    t = next_d - prev_d
    t = P.unit(t - d * (t @ d))
    side = P.unit(np.cross(d, t))
    # 駅は前後の町のある側に（反対側だと線路が町をぐるりと回る。A-38）
    u = P.unit(prev_d - d * (prev_d @ d)) + P.unit(next_d - d * (next_d @ d))
    if float(side @ u) < 0.0:
        side = -side
    off = P.STATION_OFF if node["mega"] else node["r"] + TOWN_GAP
    return P.unit(d * R + side * off), t


def network(pl, grid, nodes, seed):
    """路線：[{id, a, b, name, nodes, stations, P, U, ground, water, kinds, tracks, town}]。
    stations：[{node, name, s（線路の真ん中に沿った長さ）, terminal, cavern（掘る所）}]"""
    from . import build
    R = grid.R
    in_town = np.zeros(len(grid.D), bool)
    for n in nodes:
        in_town |= grid.D @ n["d"] > np.cos((n["r"] + 60.0) / R)
    in_town_l = in_town.tolist()
    hl, wl_ = grid.h_l, grid.water_l
    earth_l, wm_ = grid.earth_l, grid.wet_mid_l

    def leg(p0, p1, g0=None, g1=None):
        """駅の点 p0 → p1 の道（向きの並び）。g0・g1 は駅の向きの道しるべ"""
        s, t = grid.nearest(p0), grid.nearest(p1)
        own = {s, t}

        def cost(i, j, L, e):
            # 建設費（A-35）：長さ × (1 + 盛り土・切り土 + 標高) ＋ 上り下り ＋ 水（橋）＋ ほかの街の中
            dh = abs(hl[j] - hl[i])
            c = L * (1.0 + earth_l[e] / EARTH_SCALE + ALT_COST * max(0.5 * (hl[i] + hl[j]), 0.0)) + CLIMB_COST * dh
            # 坂の上限より急な辺（線路が地面から離れて高い高架・深いトンネルになる）はとても高く：遠回りでも斜面を少しずつ下る（A-39）
            ex = dh - P.GRADE * L * GRADE_SLACK
            if ex > 0.0:
                c += STEEP_COST * ex
            if wl_[j] or wl_[i] or wm_[e]:
                c += L * WATER_COST
            if in_town_l[j] and j not in own:
                c += L * TOWN_COST
            return c
        path = grid.astar(s, t, cost)
        if path is None:
            return None
        return [p0] + ([g0] if g0 is not None else []) + [grid.D[k] for k in path[1:-1]] + ([g1] if g1 is not None else []) + [p1]

    avoid_towns = [(n["d"], n["r"] + 60.0) for n in nodes]
    fine_memo = {}                 # 細かい道（同じ区間を、分ける・つなぐ試しでまた探さない）

    def fine_leg(a_, b_, own):
        key = (tuple(np.round(a_, 7)), tuple(np.round(b_, 7)), tuple(sorted(own)))
        if key not in fine_memo:
            fine_memo[key] = fine_path(pl, a_, b_, [x for k, x in enumerate(avoid_towns) if k not in own])
        return fine_memo[key]

    def build_route(seq, pts, tans, rename=None, bend_at=None, via=None):
        """via：(駅の点, 橋の先, 町の標高, 橋の先の標高)：はじめの駅から谷を渡る橋をかけ、その先から道を探す（A-56）"""
        raw, parts, fine_any = [], [], False
        span_seg, ledge_seg, via_done = None, None, False
        for i in range(len(seq) - 1):
            g0 = P.unit(pts[i] * R + tans[i] * STATION_GUIDE) if tans[i] is not None else None
            g1 = P.unit(pts[i + 1] * R - tans[i + 1] * STATION_GUIDE) if tans[i + 1] is not None else None
            if via is not None and i == 0:
                # 橋（まっすぐ。無ければ駅から）＋ 崖に沿って少しずつ下る道 ＋ 下りた所から相手への道
                # （区間ごとにつなぐだけ。ならすと橋が曲がり、崖から離れる）
                q = via[1] if via[1] is not None else pts[0]
                br = _densify(np.array([pts[0], q]), R, P.STEP) if via[1] is not None else np.array([pts[0]])
                t0 = (q - pts[0]) if via[1] is not None else (pts[1] - pts[0])
                hb = float(P.ground(pl, pts[1][None])[0][0] - R)
                res_d = cliff_descent(pl, q, t0, via[3], pts[1], hb)
                if res_d is None:
                    return None
                dd, dh = res_d
                b = dd[-1]
                d_ = leg(b, pts[1], None, g1)
                if d_ is None:
                    return None
                sm_ = smooth_path(d_, R, P.STEP)
                if not shelf_ok(pl, sm_):
                    fp = fine_leg(b, g1 if g1 is not None else pts[1], {seq[0], seq[1]})
                    if fp is None:
                        return None
                    tail = [pts[1]] if g1 is not None else []
                    sm_ = _densify(np.vstack([fp, np.array(tail).reshape(-1, 3)]), R, P.STEP)
                # 崖に沿って下る道は 1 点おき（ほかの線路と同じ間隔）。そのまま使う（ならすと崖から離れる）。
                # 下りた所から相手への道とのつなぎ目だけならす
                keep = np.unique(np.r_[np.arange(0, len(dd), 2), len(dd) - 1])
                head = np.vstack([br, dd[keep][1:]])
                k_ = min(3, len(head) - 1)
                tail = _unkink(np.vstack([head[-k_ - 1:], sm_[1:]]), R, P.STEP)
                parts.append(np.vstack([head[:-k_ - 1], tail]))
                via_done = True
                # 橋・崖の棚の所は、はじめからの長さで分かる
                L_br = _length(br, R)
                span_seg = (L_br, via[2], via[3]) if via[1] is not None else None
                ledge_seg = (L_br + np.concatenate([[0.0], np.cumsum(np.arccos(np.clip(np.sum(dd[1:] * dd[:-1], 1), -1, 1)) * R)]),
                             dh + 0.6)
                fine_any = True
                continue
            d_ = leg(pts[i], pts[i + 1], g0, g1)
            if d_ is None:
                return None
            raw += d_ if i == 0 else d_[1:]
            # 粗い道で下りきれない区間（山の上の町と谷の町の間）は、細かい格子で斜面・崖に沿って少しずつ下る道にする（A-39）
            sm_ = smooth_path(d_, R, P.STEP)
            if not shelf_ok(pl, sm_):
                a_, b_ = (g0 if g0 is not None else pts[i]), (g1 if g1 is not None else pts[i + 1])
                own = {seq[i], seq[i + 1]}
                fp = fine_leg(a_, b_, own)
                if fp is None:
                    return None
                head = [pts[i]] if g0 is not None else []
                tail = [pts[i + 1]] if g1 is not None else []
                sm_ = _densify(np.vstack([np.array(head).reshape(-1, 3), fp, np.array(tail).reshape(-1, 3)]), R, P.STEP)
                fine_any = True
            parts.append(sm_)
        if via_done:
            D = np.vstack([parts[0]] + [q[1:] for q in parts[1:]])     # 橋・崖に沿って下る道はならさない（A-56）
        elif fine_any:
            # 細かい道はならし直さない（斜面に沿う曲がりが消える）。区間をつなぐだけ
            D = np.vstack([parts[0]] + [q[1:] for q in parts[1:]])
            D = _unkink(D, R, P.STEP)
        else:
            # 路線全体をまとめてなめらかにする（区間ごとだと途中の駅で向きがそろわない）
            D = smooth_path(raw, R, P.STEP)
        span, ledge, fixed_h = None, None, None
        if span_seg is not None or ledge_seg is not None:
            fixed_h = np.full(len(D), np.nan)
            span = np.zeros(len(D), bool)
            ledge = np.zeros(len(D), bool)
            S_ = np.concatenate([[0.0], np.cumsum(np.arccos(np.clip(np.sum(D[1:] * D[:-1], 1), -1, 1)) * R)])
        if span_seg is not None:
            # 橋の所：高さは町から橋の先へまっすぐ
            L_, ha, hb = span_seg
            span = S_ <= L_ + 1.0
            fixed_h = np.where(span, ha + 0.6 + (hb - ha) * np.clip(S_ / max(L_, 1e-9), 0.0, 1.0), fixed_h)
        if ledge_seg is not None and len(ledge_seg[0]) > 1:
            # 崖に沿って下る所：その高さ
            Ls, Lh = ledge_seg
            ledge = (S_ > Ls[0]) & (S_ <= Ls[-1]) & ~span
            fixed_h = np.where(ledge, np.interp(S_, Ls, Lh), fixed_h)
        res = profile(pl, D, fixed_h)
        if res is None:
            return None
        Pm, g, w = res
        gs = side_ground(pl, D)
        if via is not None:
            # 崖の町の線（ほかに来る線が無い）：下りた先の平らでない所で地面から離れる所も、崖の棚と同じに
            # トンネル・高架・張り出した線路にする（線を作らないよりよい。A-56）
            st_ = steep_mask(gs) | (np.abs(np.gradient(g)) / P.STEP > SHELF_SLOPE)
            dev_ = np.abs(np.linalg.norm(Pm, axis=1) - g) * (w <= g + 0.2)
            ledge = ledge | (st_ & (dev_ > SHELF_DEV) & ~span)
        elif not shelf_fits(Pm, g, w, gs, None if span is None else span | ledge):
            return None                          # 平らでない所でトンネル・高架になる線は作らない（A-54）
        kind = kinds(Pm, g, w, build.RAIL_TOP, gs, span, ledge)
        if not water_runs_ok(kind):
            return None
        S = np.concatenate([[0.0], np.cumsum(np.linalg.norm(np.diff(Pm, axis=0), axis=1))])
        # 途中の駅のまわりで道が折り返す（急なカーブ）なら、その駅で分ける（乗り換えにする）
        T_ = np.diff(Pm, axis=0)
        T_ /= np.maximum(np.linalg.norm(T_, axis=1), 1e-9)[:, None]
        bend = np.degrees(np.arccos(np.clip(np.sum(T_[:-1] * T_[1:], 1), -1, 1)))
        if bend_at is not None and len(bend):
            # 2 本をつないだ路線：前からあった区間のカーブはそのまま。つないだ町の駅のまわりだけ調べる（A-38）
            sb_ = float(S[int(np.argmax(D @ pts[bend_at]))])
            bend = np.where(np.abs(S[1:-1] - sb_) < BEND_WINDOW, bend, 0.0) * (MAX_BEND / MERGE_BEND)
        if len(seq) > 2 and len(bend) and float(bend.max()) > MAX_BEND:
            sb = S[int(np.argmax(bend)) + 1]
            mids = range(1, len(seq) - 1)
            k_ = min(mids, key=lambda i: abs(float(S[int(np.argmax(D @ pts[i]))]) - sb))
            return ("split", k_)
        sts = []
        for i, ni in enumerate(seq):
            if i == 0:
                s_ = STOP_END
            elif i == len(seq) - 1:
                s_ = S[-1] - STOP_END
            else:
                s_ = float(S[int(np.argmax(D @ pts[i]))])
            sts.append({"node": nodes[ni]["id"], "name": (rename or {}).get(i, nodes[ni]["name"]), "s": float(s_),
                        "terminal": i in (0, len(seq) - 1)})
        for st in sts:
            _station_cut(pl, st, Pm, D, S, g)
        # 駅どうしが近すぎれば（ホームが重なる）この路線は作らない
        ss = [x["s"] for x in sts]
        if any(b_ - a_ < build.STATION_LEN + 20.0 for a_, b_ in zip(ss[:-1], ss[1:])):
            return None
        a, b = nodes[seq[0]], nodes[seq[-1]]
        return {"a": a["id"], "b": b["id"], "name": f"{a['name']}・{b['name']}線", "nodes": [nodes[k]["id"] for k in seq],
                "stations": sts, "P": Pm, "U": D, "ground": g, "water": w, "kinds": kind, "side": gs,
                "fine": fine_any, "town": not all(nodes[k]["mega"] for k in seq),
                "span": span if span is not None else np.zeros(len(Pm), bool),
                "ledge": ledge if ledge is not None else np.zeros(len(Pm), bool),
                "bridge": bool(span is not None and span.any()), "via": via is not None,
                "tracks": [P.offset_track(Pm, D, P.TRACK_GAP), P.offset_track(Pm, D, -P.TRACK_GAP)]}

    used = {}                      # 町 → ほかの路線の駅の真ん中（向き）のリスト
    shift = {}                     # 町 → 駅を横へずらす長さ（m）

    def apart(ni, p_, t_):
        """同じ町にほかの路線の駅があってホームが重なったら、横へずらして並べる（A-29：25 m で重なっていた）"""
        k = shift.get(ni, 0.0)
        if k == 0.0:
            return p_
        d = nodes[ni]["d"]
        t = t_ if t_ is not None else P.unit(p_ - d * (p_ @ d))
        return P.unit(p_ * R + P.unit(np.cross(p_, t)) * k)

    def overlaps(r, seq):
        """作った路線の駅のうち、同じ町のほかの路線の駅と近すぎる物の町（無ければ None）"""
        S_ = np.concatenate([[0.0], np.cumsum(np.linalg.norm(np.diff(r["P"], axis=0), axis=1))])
        for st, ni in zip(r["stations"], seq):
            u = np.asarray(r["U"][min(int(np.searchsorted(S_, st["s"])), len(r["U"]) - 1)], float)
            if any(float(np.arccos(np.clip(u @ v, -1, 1))) * R < PLATFORM_GAP for v in used.get(ni, [])):
                return ni
        return None

    def stations_of(seq):
        pts, tans = [], []
        for i, ni in enumerate(seq):
            n = nodes[ni]
            if i == 0:
                pts.append(apart(ni, _endpoint(n, nodes[seq[1]]["d"], R), None))
                tans.append(None)
            elif i == len(seq) - 1:
                pts.append(apart(ni, _endpoint(n, nodes[seq[-2]]["d"], R), None))
                tans.append(None)
            else:
                p_, t_ = _through(n, nodes[seq[i - 1]]["d"], nodes[seq[i + 1]]["d"], R)
                pts.append(apart(ni, p_, t_))
                tans.append(t_)
        return pts, tans

    retried = set()

    def retry():
        """線が 1 本も来なかった所：同じ大陸の、線のある所へ近い順に RETRY_TRIES か所まで試す（A-29：最初の相手との間が
        水・急なカーブなどで引けないと、その町には線路が来なかった）"""
        lab = grid.land_labels()
        cont = [int(lab[grid.nearest(n["d"], ~grid.water)]) for n in nodes]
        served = {nodes.index(n) for n in nodes if n["id"] in {st["node"] for r_ in routes for st in r_["stations"]}}
        out = []
        for k in range(len(nodes)):
            if k in served or k in retried:
                continue
            retried.add(k)
            cands = sorted((float(np.arccos(np.clip(nodes[k]["d"] @ nodes[j]["d"], -1, 1))), j) for j in served if cont[j] == cont[k])
            out += [[k, j] for _, j in cands[:RETRY_TRIES]]
        return out

    def bridge_retry():
        """つなぎ直しても線が来なかった町（A-56）：谷を渡って似た高さの土地へ最小限の橋をかけ、そこから斜面に沿って下る線を、
        橋の候補ごとに、線のある近い所 BRIDGE_TARGETS か所まで試す"""
        lab = grid.land_labels()
        cont = [int(lab[grid.nearest(n["d"], ~grid.water)]) for n in nodes]
        served = {nodes.index(n) for n in nodes if n["id"] in {st["node"] for r_ in routes for st in r_["stations"]}}
        out = []
        for k in range(len(nodes)):
            if k in served or k in bridged or nodes[k]["mega"]:
                continue
            bridged.add(k)
            cands = sorted((float(np.arccos(np.clip(nodes[k]["d"] @ nodes[j]["d"], -1, 1))), j) for j in served if cont[j] == cont[k])
            h_town = float(P.ground(pl, nodes[k]["d"][None])[0][0] - R)
            for a in bridge_anchors(pl, nodes[k]):
                out += [{"seq": [k, j], "via": a} for _, j in cands[:BRIDGE_TARGETS]]
            for _, j in cands[:BRIDGE_TARGETS]:
                p_ = _endpoint(nodes[k], nodes[j]["d"], R)
                out.append({"seq": [k, j], "via": (p_, None, h_town, h_town)})
        return out

    def add_used(r, seq):
        S_ = np.concatenate([[0.0], np.cumsum(np.linalg.norm(np.diff(r["P"], axis=0), axis=1))])
        for st, ni in zip(r["stations"], seq):
            k_ = min(int(np.searchsorted(S_, st["s"])), len(r["U"]) - 1)
            used.setdefault(ni, []).append(np.asarray(r["U"][k_], float))

    def switchback(ra, rb):
        """ra（町で終わる）と rb（同じ町から始まる）を、町の駅で折り返す 1 本の路線にする（A-41：同じ向きから来る 2 本・
        急に曲がる 2 本は直通にできず、終点が 2 つ並んでいた）。電車は ra の終点の駅に着いて折り返し、来た線路を戻って
        分かれ目から rb へ渡る（rb の終点の駅は無くす）。引けなければ None"""
        from . import build
        PA, UA = np.asarray(ra["P"]), np.asarray(ra["U"])
        PB, UB = np.asarray(rb["P"]), np.asarray(rb["U"])
        SA = np.concatenate([[0.0], np.cumsum(np.linalg.norm(np.diff(PA, axis=0), axis=1))])
        SB = np.concatenate([[0.0], np.cumsum(np.linalg.norm(np.diff(PB, axis=0), axis=1))])
        back = STOP_END + build.STATION_LEN / 2 + SW_JUNC
        if SA[-1] < back + 200.0 or SB[-1] < back + 200.0 or len(ra["stations"]) < 2 or len(rb["stations"]) < 2:
            return None
        if rb["stations"][1]["s"] < back + build.STATION_LEN:
            return None                                  # rb の次の駅が分かれ目より手前
        c = len(UA) - 1
        iJ = int(np.searchsorted(SA, SA[-1] - back))
        ret = UA[iJ:][::-1]                              # 折り返して戻る所（終点 → 分かれ目）
        tA = P.unit(UA[iJ - 1] - UA[iJ + 1])             # 戻る向き
        J = UA[iJ]
        j0 = c + len(ret) - 1
        # 渡る線路：rb のどこへつなぐか（近い所から）と、曲がり始めの長さを試し、急なカーブにならない最初の物
        D = con = iK = None
        s_next = rb["stations"][1]["s"] - build.STATION_LEN / 2 - 20.0     # rb の次の駅のホームより手前でつなぐ
        for sk in np.arange(back, min(back + SW_REACH, SB[-1] - 100.0, s_next), 50.0):
            k_ = int(np.searchsorted(SB, sk))
            if k_ < 1 or k_ >= len(UB) - 2:
                continue
            tB = P.unit(UB[k_ + 1] - UB[k_ - 1])
            K = UB[k_]
            gap = float(np.arccos(np.clip(J @ K, -1, 1))) * R
            for fr in (0.3, 0.45, 0.7):
                lead = max(30.0, fr * gap)
                ctrl = [J, P.unit(J * R + tA * lead), P.unit(K * R - tB * lead), K]
                cn = smooth_path(ctrl, R, P.STEP, iters=30)
                Lc = float(np.arccos(np.clip(np.sum(cn[:-1] * cn[1:], 1), -1, 1)).sum()) * R
                if Lc > SW_MAX:
                    continue
                Dc = np.vstack([UA, ret[1:], cn[1:], UB[k_ + 1:]])
                seg = Dc[max(j0 - 3, c + 1):min(j0 + len(cn) + 3, len(Dc))]
                T_ = np.diff(seg, axis=0)
                T_ /= np.maximum(np.linalg.norm(T_, axis=1), 1e-12)[:, None]
                bend = np.degrees(np.arccos(np.clip(np.sum(T_[:-1] * T_[1:], 1), -1, 1)))
                if not len(bend) or float(bend.max()) <= SW_BEND:
                    D, con, iK = Dc, cn, k_
                    break
            if D is not None:
                break
        if D is None:
            return None
        res = profile(pl, D)
        if res is None:
            return None
        Pm, g, w = res
        gs = side_ground(pl, D)
        if not shelf_fits(Pm, g, w, gs):
            return None
        kind = kinds(Pm, g, w, build.RAIL_TOP, gs)
        nret = len(ret) - 1
        for i in range(c, c + nret):
            kind[i] = SHARED
        if not water_runs_ok(kind):
            return None
        S = np.concatenate([[0.0], np.cumsum(np.linalg.norm(np.diff(Pm, axis=0), axis=1))])

        def at(i_f):
            i0 = int(np.floor(i_f))
            i0 = min(max(i0, 0), len(S) - 2)
            return float(S[i0] + (S[i0 + 1] - S[i0]) * (i_f - i0))

        def idx(Sx, s_):
            i0 = min(max(int(np.searchsorted(Sx, s_)) - 1, 0), len(Sx) - 2)
            return i0 + (s_ - Sx[i0]) / max(Sx[i0 + 1] - Sx[i0], 1e-9)
        sts = []
        for k, st in enumerate(ra["stations"]):
            ix = idx(SA, st["s"])
            if k == len(ra["stations"]) - 1:
                sts.append(dict(st, s=at(ix), terminal=False, reverse=True))
                sts.append(dict(st, s=at(2 * c - ix), terminal=False, alias=True))     # 折り返した後の同じ駅
            else:
                sts.append(dict(st, s=at(ix)))
        off = c + nret + len(con) - 1 - iK
        for st in rb["stations"][1:]:
            sts.append(dict(st, s=at(idx(SB, st["s"]) + off)))
        sts[0]["terminal"] = sts[-1]["terminal"] = True
        restation(pl, sts, Pm, D, g)
        # 線路：折り返した後は左右が入れ替わる（同じ線路を走り続ける）
        tr0 = np.vstack([P.offset_track(Pm[:c + 1], D[:c + 1], P.TRACK_GAP), P.offset_track(Pm[c:], D[c:], -P.TRACK_GAP)[1:]])
        tr1 = np.vstack([P.offset_track(Pm[:c + 1], D[:c + 1], -P.TRACK_GAP), P.offset_track(Pm[c:], D[c:], P.TRACK_GAP)[1:]])
        na, nb = ra["nodes"], rb["nodes"]
        return {"a": ra["a"], "b": rb["b"], "name": f"{nodes_by[na[0]]['name']}・{nodes_by[nb[-1]]['name']}線",
                "nodes": list(na) + list(nb[1:]), "stations": sts, "P": Pm, "U": D, "ground": g, "water": w, "kinds": kind,
                "side": gs, "town": ra["town"] or rb["town"], "tracks": [tr0, tr1], "switchback": [int(c)]}

    def splice(ra, rb, ni, prev_d, next_d):
        """ra（町で終わる）と rb（同じ町から始まる）を、今の線路をそのまま使って町の横の駅でつなぐ（A-41：2 本を最初から
        引き直すと、斜面に沿って下る細かい道が引き直しで変わって高架が高くなりすぎ、終点が 2 つ並んだままだった）。
        変えるのは町のまわりだけ：ra の終点の手前 J から、町の横の駅（_through）を通って rb の終点の先 K まで。引けなければ None"""
        from . import build
        n = nodes[ni]
        PA, UA = np.asarray(ra["P"]), np.asarray(ra["U"])
        PB, UB = np.asarray(rb["P"]), np.asarray(rb["U"])
        SA = np.concatenate([[0.0], np.cumsum(np.linalg.norm(np.diff(PA, axis=0), axis=1))])
        SB = np.concatenate([[0.0], np.cumsum(np.linalg.norm(np.diff(PB, axis=0), axis=1))])
        if len(ra["stations"]) < 2 or len(rb["stations"]) < 2:
            return None
        Sp, t = _through(n, prev_d, next_d, R)
        half = build.STATION_LEN / 2 + 20.0
        a_lim = SA[-1] - (ra["stations"][-2]["s"] + half)          # ra の前の駅のホームより後ろで分かれる
        b_lim = rb["stations"][1]["s"] - half

        def pt(U_, S_, s_):
            i_ = min(max(int(np.searchsorted(S_, s_)), 1), len(U_) - 2)
            return U_[i_], P.unit(U_[i_ + 1] - U_[i_ - 1])
        # 駅を置く所：町の横（前後の町の側・反対側）、今の 2 つの終点の駅のどちらか（崖の町では横が崖のことがある）
        d = n["d"]
        Sq = P.unit(d * R - (Sp * R - d * R))
        vias = [(Sp, t), (Sq, t), pt(UA, SA, ra["stations"][-1]["s"]), pt(UB, SB, rb["stations"][0]["s"])]
        cands_ = []
        for vi, (Sv, tv) in enumerate(vias):
            for sj in np.arange(STOP_END, min(STOP_END + SPLICE_REACH, a_lim), SPLICE_STEP):
                iJ = int(np.searchsorted(SA, SA[-1] - sj))
                if iJ < 1 or iJ >= len(UA) - 1:
                    continue
                J, tA = UA[iJ], P.unit(UA[iJ + 1] - UA[iJ - 1])
                for sk in np.arange(STOP_END, min(STOP_END + SPLICE_REACH, b_lim), SPLICE_STEP):
                    k_ = int(np.searchsorted(SB, sk))
                    if k_ < 1 or k_ >= len(UB) - 2:
                        continue
                    K, tB = UB[k_], P.unit(UB[k_ + 1] - UB[k_ - 1])
                    g1 = float(np.arccos(np.clip(J @ Sv, -1, 1))) * R
                    g2 = float(np.arccos(np.clip(Sv @ K, -1, 1))) * R
                    if g1 < half or g2 < half or float(tv @ (Sv - J)) <= 0 or float(tv @ (K - Sv)) <= 0:
                        continue
                    for fr in (0.8, 1.2):
                        cn = _hermite([J, Sv, K], [tA, tv, tB], R, P.STEP, fr)
                        Lc = float(np.arccos(np.clip(np.sum(cn[:-1] * cn[1:], 1), -1, 1)).sum()) * R
                        if Lc > SW_MAX + 2 * (n["r"] + TOWN_GAP):
                            continue
                        Dc = np.vstack([UA[:iJ + 1], cn[1:], UB[k_ + 1:]])
                        seg = Dc[max(iJ - 3, 0):min(iJ + len(cn) + 3, len(Dc))]
                        T_ = np.diff(seg, axis=0)
                        T_ /= np.maximum(np.linalg.norm(T_, axis=1), 1e-12)[:, None]
                        bend = np.degrees(np.arccos(np.clip(np.sum(T_[:-1] * T_[1:], 1), -1, 1)))
                        if len(bend) and float(bend.max()) > MERGE_BEND:
                            continue
                        cands_.append((Lc, vi, Dc, cn, iJ, k_, Sv))
        if not cands_:
            return None
        # 置く所ごとに短い物から、高さが作れる（高すぎる高架・深すぎる切り通しにならない）最初の物
        cands_.sort(key=lambda x: x[0])
        res = None
        for vi in range(len(vias)):
            for c_ in [x for x in cands_ if x[1] == vi][:SPLICE_TRIES]:
                res = profile(pl, c_[2])
                if res is not None and not shelf_fits(res[0], res[1], res[2], side_ground(pl, c_[2])):
                    res = None
                if res is not None:
                    break
            if res is not None:
                break
        if res is None:
            return None
        _, _, D, cn, iJ, iK, Sp = c_
        Pm, g, w = res
        gs = side_ground(pl, D)
        kind = kinds(Pm, g, w, build.RAIL_TOP, gs)
        if not water_runs_ok(kind):
            return None
        S = np.concatenate([[0.0], np.cumsum(np.linalg.norm(np.diff(Pm, axis=0), axis=1))])
        off = iJ + len(cn) - 1 - iK

        def at(i_f):
            i0 = min(max(int(np.floor(i_f)), 0), len(S) - 2)
            return float(S[i0] + (S[i0 + 1] - S[i0]) * (i_f - i0))

        def idx(Sx, s_):
            i0 = min(max(int(np.searchsorted(Sx, s_)) - 1, 0), len(Sx) - 2)
            return i0 + (s_ - Sx[i0]) / max(Sx[i0 + 1] - Sx[i0], 1e-9)
        s_mid = float(S[iJ + int(np.argmax(cn @ Sp))])
        mid = dict(ra["stations"][-1], s=s_mid, terminal=False)
        sts = [dict(st, s=at(idx(SA, st["s"]))) for st in ra["stations"][:-1]] + [mid]
        sts += [dict(st, s=at(idx(SB, st["s"]) + off)) for st in rb["stations"][1:]]
        sts[0]["terminal"] = sts[-1]["terminal"] = True
        ss = [x["s"] for x in sts]
        if any(b_ - a_ < build.STATION_LEN + 20.0 for a_, b_ in zip(ss[:-1], ss[1:])):
            return None
        restation(pl, sts, Pm, D, g)
        na, nb = ra["nodes"], rb["nodes"]
        return {"a": ra["a"], "b": rb["b"], "name": f"{nodes_by[na[0]]['name']}・{nodes_by[nb[-1]]['name']}線",
                "nodes": list(na) + list(nb[1:]), "stations": sts, "P": Pm, "U": D, "ground": g, "water": w, "kinds": kind,
                "side": gs, "town": ra["town"] or rb["town"],
                "tracks": [P.offset_track(Pm, D, P.TRACK_GAP), P.offset_track(Pm, D, -P.TRACK_GAP)]}

    def merge_ends():
        """同じ町で終わる路線が 2 本以上あれば、2 本ずつ 1 本の直通の路線にする（A-38：町に終点の駅が 2 つ並んでいた）。
        まっすぐ続く組から試し、引けた（急なカーブ・ホームの重なりが無い）ときだけ置き換える。奇数なら 1 本は終点のまま"""
        done = set()
        while True:
            ends = {}
            for k, sq in enumerate(seqs):
                ends.setdefault(sq[0], []).append((k, True))
                ends.setdefault(sq[-1], []).append((k, False))
            cands = []
            for ni, lst in ends.items():
                d = nodes[ni]["d"]

                def tdir(o):
                    v = nodes[o]["d"] - d * (nodes[o]["d"] @ d)
                    return v / max(np.linalg.norm(v), 1e-12)
                for i, (ka, sa) in enumerate(lst):
                    for kb, sb in lst[i + 1:]:
                        if ka == kb or routes[ka].get("via") or routes[kb].get("via"):
                            continue
                        A = seqs[ka][::-1] if sa else seqs[ka]           # ni で終わる
                        B = seqs[kb] if sb else seqs[kb][::-1]           # ni から始まる
                        if len(set(A + B[1:])) != len(A) + len(B) - 1 or tuple(A + B[1:]) in done:
                            continue
                        dv = float(tdir(A[-2]) @ tdir(B[1]))
                        cands.append((dv, ni, ka, kb, A + B[1:], sa, sb))
            if not cands:
                return
            cands.sort(key=lambda c: c[0])
            merged = False
            for dv, ni, ka, kb, seq, sa, sb in cands:
                done.add(tuple(seq))
                # ほかの路線の駅だけでホームの重なりを調べる
                used.clear()
                for k, (r_, sq) in enumerate(zip(routes, seqs)):
                    if k not in (ka, kb):
                        add_used(r_, sq)
                r = None
                if dv <= MERGE_DOT:                      # 同じ向きから来る 2 本は直通にすると行って戻るだけ
                    pts, tans = stations_of(seq)
                    r = build_route(seq, pts, tans, bend_at=seq.index(ni))
                    if not (isinstance(r, dict) and overlaps(r, seq) is None):
                        r = None
                sq_new = seq
                if r is None:
                    ra = rev_route(routes[ka]) if sa else routes[ka]
                    rb = routes[kb] if sb else rev_route(routes[kb])
                    A_ = seqs[ka][::-1] if sa else seqs[ka]
                    B_ = seqs[kb] if sb else seqs[kb][::-1]
                    if dv <= MERGE_DOT:
                        # 引き直せなければ、今の線路のまま町のまわりだけつなぎ直す（A-41）
                        r = splice(ra, rb, ni, nodes[A_[-2]]["d"], nodes[B_[1]]["d"])
                        if r is not None and overlaps(r, seq) is not None:
                            r = None
                    if r is None:
                        # 直通にできなければ、町の駅で折り返す（スイッチバック。A-41）
                        r = switchback(ra, rb)
                        sq_new = A_ + B_                 # 駅の並び（折り返しの駅は 2 回）
                    if r is not None and overlaps(r, sq_new) is not None:
                        r = None
                if r is not None:
                    for k in sorted((ka, kb), reverse=True):
                        routes.pop(k)
                        seqs.pop(k)
                    routes.append(r)
                    seqs.append(sq_new)
                    merged = True
                    break
            used.clear()
            for r_, sq in zip(routes, seqs):
                add_used(r_, sq)
            if not merged:
                return

    routes = []
    seqs = []
    nodes_by = {n["id"]: n for n in nodes}
    todo = _chains(nodes, _edges(nodes, grid, R))
    bridged = set()
    while True:
        if not todo:
            todo = retry()               # 線が来なかった所をつなぎ直す（無ければ終わり）
            if not todo:
                todo = bridge_retry()    # それでも来なかった台地の上の町：谷を渡る橋をかけてから下る（A-56）
            if not todo:
                break
        item = todo.pop(0)
        via = None
        if isinstance(item, dict):
            seq, via = item["seq"], item["via"]
            if any(r_["a"] == nodes[seq[0]]["id"] or r_["b"] == nodes[seq[0]]["id"] for r_ in routes if r_.get("via")):
                continue                 # この町には橋・崖に沿って下る線がもうある
            pts, tans = stations_of(seq)
            pts[0] = apart(seq[0], via[0], None)
            r = build_route(seq, pts, tans, via=via)
        else:
            seq = item
            pts, tans = stations_of(seq)
            r = build_route(seq, pts, tans)
        if isinstance(r, tuple):
            k_ = r[1]
            todo = [seq[:k_ + 1], seq[k_:]] + todo
            continue
        if r is not None and len(seq) == 2 and seq[0] in retried:
            todo = [x for x in todo if (x["seq"] if isinstance(x, dict) else x)[0] != seq[0]]     # つながったら残りの相手は試さない
        if r is None:
            if len(seq) > 2:
                # つながらない所があれば分ける（町ごとの短い線にする）
                todo = [list(x) for x in zip(seq[:-1], seq[1:])] + todo
            continue
        bad = overlaps(r, seq)
        if bad is not None and shift.get(bad, 0.0) < PLATFORM_GAP * 3:
            shift[bad] = shift.get(bad, 0.0) + PLATFORM_GAP      # 横へずらして作り直す
            todo.insert(0, item)
            continue
        for ni in seq:
            shift.pop(ni, None)
        r["id"] = f"L{len(routes)}"
        routes.append(r)
        seqs.append(list(seq))
        add_used(r, seq)
    merge_ends()
    for k, r in enumerate(routes):
        r["id"] = f"L{k}"
    return routes


STOP_END = 62.0            # 終点：線路の端から駅の真ん中まで（m。ホームの半分 ＋ 車止め。A-54）
MAX_BEND = 6.0             # 路線の点ごとの向きの変わり（度）の上限。越えたら途中の駅で分ける
BEND_WINDOW = 250.0        # 2 本をつないだ路線は、つないだ駅の前後この長さ（m）だけカーブを調べる（A-38）
MERGE_BEND = 14.0          # そのカーブの上限（度。ふつうの MAX_BEND より少しゆるい）
MERGE_DOT = 0.5            # 町から見た 2 本の向きの cos がこれより大きい（同じ向きから来る）組はつながない


def frame_at(Pm, U, S, s_):
    """線路の真ん中の s_ m の所の (点, 前, 上, 右)（惑星ローカル）"""
    i = int(np.clip(np.searchsorted(S, s_) - 1, 0, len(Pm) - 2))
    f = (s_ - S[i]) / max(S[i + 1] - S[i], 1e-9)
    p = Pm[i] * (1 - f) + Pm[i + 1] * f
    t = P.unit(Pm[i + 1] - Pm[i])
    u = P.unit(U[i] - t * (U[i] @ t))
    return p, t, u, np.cross(u, t)


ACCESS_MIN = 40.0          # 駅の出口から町の縁までこれより離れていれば、駅までの道を作る（m。A-39）
ACCESS_GRID = 500.0        # これより遠ければ、格子の上で上り下りの少ない道を探す（近ければまっすぐ）
ACCESS_STEP = 6.0          # 駅までの道の点の間隔（m）
ACCESS_OUT = 11.0          # 道の始まり：線路の真ん中から町の側へ（m。ホームの外）
DOWN_MIN = 2.0             # 地上・高架の駅：ホームから地面まで下りる階段がこれより長ければ作る（m。A-45）
DOWN_MAX = 200.0           # その階段の長さの上限（m）
DOWN_LEG = 16              # 階段の柱の間隔（セル。8 m）


def _down_stair(pl, p, u, out):
    """地上・高架の駅のホームの外の縁から、町の側の地面まで下りる階段（A-45：高架の駅には下りる所が無く、
    駅までの道は駅の下で終わっていた）。(長さ m, 柱 [(セル j, 下へのセルの数)]) か None（低い・水の上）"""
    from . import build
    x = np.arange(0.0, DOWN_MAX, 1.0)
    pts = p[None] + out[None] * (STAIR_X + x[:, None]) + u[None] * (1.0 - STAIR_RISE * x[:, None])
    g, wl = P.ground(pl, P.unit(pts))
    top = np.linalg.norm(pts, axis=1)
    hit = np.nonzero(top <= g + 0.3)[0]
    if not len(hit):
        return None                                      # 深い谷の上など（下りきれない）
    run = float(x[hit[0]])
    if run < DOWN_MIN:
        return None
    k = min(int(run), len(x) - 1)
    if wl[k] > g[k] + 0.2:
        return None                                      # 下りた所が水の上
    # 柱：下の端（地面）から駅へ j セル（0.5 m）の所。段の下から地面まで
    legs = []
    n = int(np.ceil(run / build.STAIR_S)) + 2
    for j in range(DOWN_LEG // 2, n - 4, DOWN_LEG):
        xi = min(max(int(round(run - j * build.STAIR_S)), 0), len(x) - 1)
        y_bot = (1.0 - STAIR_RISE * run) + (j // 2 - 1) * build.STAIR_S     # 段の下の面（u の向きの高さ）
        depth = float(np.linalg.norm(p + u * y_bot) - g[xi])
        if depth > build.STAIR_S:
            legs.append((j, int(np.ceil(depth / build.STAIR_S))))
    return run, legs


def access_roads(pl, grid, nodes, lines):
    """駅から町の縁までの道：[{node, line, P（向きの並び）}]（A-39：駅が町から離れていると、駅の入口が分かりにくかった）"""
    R = grid.R
    by = {n["id"]: n for n in nodes}
    hl, wl_ = grid.h_l, grid.water_l
    out = []
    for ln in lines:
        S = np.concatenate([[0.0], np.cumsum(np.linalg.norm(np.diff(ln["P"], axis=0), axis=1))])
        for st in ln["stations"]:
            n = by.get(st["node"])
            if n is None or st.get("alias"):
                continue
            p, t, u, right = frame_at(ln["P"], ln["U"], S, st["s"])
            pd = P.unit(p)
            side = 1.0 if float(right @ (n["d"] - pd)) >= 0.0 else -1.0
            # 道の始まりは、地上へ出る・下りる階段の端（A-45：前はホームのすぐ外で、地下駅の出口や高架の駅から離れていた）
            out_x = ACCESS_OUT
            st.pop("down", None)
            dn = _down_stair(pl, p, u, right * side)
            if dn is None and _down_stair(pl, p, u, -right * side) is not None:
                side = -side                             # 町の側が谷の上なら、反対の側へ下りる
                dn = _down_stair(pl, p, u, right * side)
            if dn is not None:
                st["down"] = [(side, dn[0], dn[1])]
                out_x = STAIR_X + dn[0] + 1.5
            a = P.unit(p + right * side * out_x)
            # 町の縁（町の真ん中から駅の方へ半径の所）
            v = a - n["d"] * (a @ n["d"])
            if np.linalg.norm(v) < 1e-12:
                continue
            v = P.unit(v)
            ang = n["r"] / R
            b = P.unit(n["d"] * np.cos(ang) + v * np.sin(ang))
            gap = float(np.arccos(np.clip(a @ n["d"], -1, 1))) * R - n["r"]
            if gap < ACCESS_MIN:
                continue
            pts = [a, b]
            if gap > ACCESS_GRID:
                s_, t_ = grid.nearest(a), grid.nearest(b)

                def cost(i, j, L, e):
                    c = L + 10.0 * abs(hl[j] - hl[i])
                    if wl_[j] or wl_[i]:
                        c += 50.0 * L
                    return c
                path = grid.astar(s_, t_, cost)
                if path is not None:
                    pts = [a] + [grid.D[k] for k in path[1:-1]] + [b]
            D = smooth_path(pts, R, ACCESS_STEP, iters=20) if len(pts) > 2 else _densify(np.array(pts), R, ACCESS_STEP)
            out.append({"node": n["id"], "line": ln.get("id"), "P": np.asarray(D, float)})
    return out


def _station_cut(pl, st, Pm, U, S, g):
    """地上の駅（A-54：地下駅はやめた）：ホームのまわりで地面がレールより高ければ、そこを掘る（切り通しの駅。cavern）"""
    from . import build
    half = build.STATION_LEN / 2 + 2.0
    r = np.linalg.norm(Pm, axis=1)
    m = np.abs(S - st["s"]) < half
    if not m.any():
        return
    p, _, u, rr = frame_at(Pm, U, S, st["s"])
    gs = side_ground(pl, P.unit(np.array([p - rr * 1.0, p, p + rr * 1.0])))[1]
    if float(max(np.max(g[m] - r[m]), np.max(gs) - np.linalg.norm(p))) <= CUT_ABOVE:
        return
    cav = []
    ks = np.linspace(st["s"] - half, st["s"] + half, 7)
    for a_, b_ in zip(ks[:-1], ks[1:]):
        pa, _, ua, ra_ = frame_at(Pm, U, S, a_)
        pb, _, ub, rb_ = frame_at(Pm, U, S, b_)
        for x in (-STATION_CUT_X, STATION_CUT_X):
            cav.append((pa + ua * STATION_CUT_UP + ra_ * x, pb + ub * STATION_CUT_UP + rb_ * x, STATION_CUT_R))
    st["cavern"] = cav


def shelf_ok(pl, D):
    """道 D で線路の高さが作れ、平らでない所でレールが地面から SHELF_DEV m より離れない（張り出した線路にできる）か（A-54）"""
    res = profile(pl, D)
    return res is not None and shelf_fits(res[0], res[1], res[2], side_ground(pl, D))


def shelf_fits(Pm, g, w, gs, span=None):
    """平らでない所（横か前後に SHELF_SLOPE より傾いた所）でレールが地面から SHELF_DEV m より離れないか。
    平らでない所はトンネル・高架にせず、張り出した線路にする（A-54）。水の上（橋）・谷を渡る橋と崖に沿って下る所（span。A-56）は数えない"""
    g = np.asarray(g, float)
    st = steep_mask(gs)
    if len(g) > 2:
        along = np.abs(np.gradient(g)) / P.STEP > SHELF_SLOPE
        st = st | along
    if span is not None:
        st = st & ~np.asarray(span, bool)
    dev = np.abs(np.linalg.norm(Pm, axis=1) - g) * (np.asarray(w, float) <= g + 0.2)
    return not bool(np.any(st & (dev > SHELF_DEV)))


STAIR_X = 9.0              # 駅の階段の始まり：線路の真ん中から横へ（m。ホームの外の縁）
STAIR_RISE = 0.5           # 階段：1 m 進むごとに上がる高さ（m）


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
        tp = _town_port(pl, grid, c, c.name + "港", f"p:{c.id}", int(lab[i]))
        out.append(tp if tp is not None else _port(pl, grid, i, c.name + "港", f"p:{c.id}", int(lab[i])))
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


TOWN_PIER_Z = 30.0         # 街 MOD の港町の桟橋：町の真ん中から前（F[2]）へ（settlements.py の _layout と同じ）


def _town_port(pl, grid, c, name, pid, cont):
    """街 MOD の港町：町の桟橋の所から沖へ、本当の海岸線を桟橋の付け根にする（A-29：町の桟橋と 200〜980 m 離れた所に
    もう 1 つ港を作っていた）。町の向き（F）が無い・沖が浅いなら None"""
    F = getattr(c, "F", None)
    if F is None:
        return None
    R = pl.radius
    pc = np.asarray(pl.center, float)
    root = np.asarray(c.x, float) + np.asarray(F[2], float) * TOWN_PIER_Z
    d0 = P.unit(root - pc)
    out = P.unit(np.asarray(F[2], float) - d0 * (np.asarray(F[2], float) @ d0))
    t = np.linspace(-40.0, 400.0, 221)[:, None]
    line = P.unit(d0[None] * R + out[None] * t)
    g, w = P.ground(pl, line)
    wet = np.nonzero(w - g > 0.5)[0]
    if not len(wet):
        return None
    k = max(int(wet[0]) - 1, 0)
    d = line[k]
    far = P.unit(d * R + out * (PIER_LEN + 120.0))
    sea = grid.water & (grid.depth > FERRY_DEPTH)
    if not sea.any():
        return None
    deep = grid.nearest(far, sea)
    if float(np.arccos(np.clip(grid.D[deep] @ far, -1, 1))) * R > 1500.0:
        return None
    # 桟橋の先から沖の深い所まで、ずっと海でなければ使わない（町の桟橋が入り江・川を向いているなど）
    tip = P.unit(d * R + out * PIER_LEN)
    t = np.linspace(0, 1, 60)[:, None]
    seg = np.concatenate([P.unit(d[None] * R + out[None] * np.linspace(20.0, PIER_LEN, 12)[:, None]),
                          P.unit(tip[None] * (1 - t) + grid.D[deep][None] * t)])
    g2, w2 = P.ground(pl, seg)
    if not (w2 - g2 > 1.0).all():
        return None
    return {"id": pid, "name": name, "d": d, "out": out, "cont": cont, "deep": int(deep), "town": True}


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
    # 大陸の組ごとの港の組（近い順）。いちばん近い組で航路が引けなければ（浅瀬を越えないと外海へ出られない入り江など）次の組（A-35）
    pairs = {}
    for a in port_list:
        for b in port_list:
            if a["cont"] < b["cont"]:
                dd = float(np.arccos(np.clip(a["d"] @ b["d"], -1, 1))) * R
                pairs.setdefault((a["cont"], b["cont"]), []).append((dd, a["id"], a, b))
    for v in pairs.values():
        v.sort(key=lambda x: (x[0], x[1]))
        del v[6:]                              # 試すのは近い 6 組まで（届かない道探しは重い）
    best = {k: (v[0][0], v[0][2], v[0][3]) for k, v in pairs.items()}
    inside = {conts[0]}
    routes = []
    tried = set()
    while len(inside) < len(conts):
        cand = sorted((v[0], k) for k, v in best.items()
                      if (k[0] in inside) != (k[1] in inside) and k not in tried)
        if not cand:
            break
        _, key = cand[0]
        _, a, b = best[key]
        pairs[key].pop(0)
        if pairs[key]:
            best[key] = (pairs[key][0][0], pairs[key][0][2], pairs[key][0][3])     # 次に試す組（つながったら使わない）
        else:
            tried.add(key)
        s, t = a["deep"], b["deep"]

        dl, dm = grid.depth_l, grid.depth_mid_l

        def cost(i, j, L, e):
            if dm[e] <= FERRY_DEPTH:
                return float("inf")             # 格子の点の間が浅瀬・陸（A-35）
            return L * (1.0 + 2.0 / max(dl[j], 1.0))
        sea_l = sea.tolist()
        path = grid.astar(s, t, cost, ok=lambda j: sea_l[j])
        if path is None:
            continue
        dirs = [tip(a)] + [grid.D[k] for k in path] + [tip(b)]
        D = smooth_path(dirs, R, SEA_STEP, iters=20)
        g, w = P.ground(pl, D)
        if len(D) > 10 and float((w - g)[5:-5].min()) <= 1.0:
            continue                            # 桟橋のそば（両端 5 点）のほかに浅瀬・陸を横切る：次の港の組を試す（A-35）
        Pm = D * w[:, None]
        routes.append({"id": f"F{len(routes)}", "a": a["id"], "b": b["id"], "name": f"{a['name']}・{b['name']}フェリー",
                       "P": Pm, "U": D})
        inside.add(key[0])
        inside.add(key[1])
    return routes
