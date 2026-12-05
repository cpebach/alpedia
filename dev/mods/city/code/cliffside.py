"""A-38：崖の町（サントリーニ・クエンカのような）。崖の縁を探し、地形に沿って町を育て、等高線の通りと坂を下る階段の路地に小さな家を並べる。

1. 縁を探す（find_sites）：惑星の表面の候補地のうち、すぐ横（160 m）で地面が大きく落ちる高い側。細かく調べ直して、
   片側が 30 m 以上落ち、自分の所はそこそこ平らな点を選ぶ。落ちた先が水なら海の崖の町（サントリーニ型：白い家が崖を流れ落ちる）、
   海でなければ谷・峡谷の縁の町（クエンカ型：崖っぷちに背の高い家が並び、谷へ張り出す）。名所の中には作らないが、峡谷の名所の縁は選ぶ。
2. 育てる（_grow）：縁の点から 5 m の区画を 1 つずつ足す（一番安い区画から。ダイクストラ法）。サントリーニ型は下りが安く崖の面にも建てる、
   どちらも崖っぷちの区画を安くする。水の上・縁から高すぎる／低すぎる所は足さない。円ではなく、崖や谷に沿って這う形になる。
   3 回育てて、実物の特徴の点（scenic）がいちばん高い配置を使う（MIN_SCENIC に届かなければ作らない）。
3. 並べる（_layout）：標高の帯（8〜10 m ごと）の下の縁の区画を等高線の通り、坂を下る向きに 7 区画ごとの列を階段の路地、
   縁の点のまわりを広場にし、残りの区画に家（壁の殻・平らな屋根・窓・扉。教会は青い丸屋根）。家の下は坂の低い所まで土台で埋める。
   家は 5×5 区画ごとにまとめて 1 つのブロックの構築物にし、近くに来たときに作る（realize）。通り・階段・広場は箱。
"""
import numpy as np

from main import buildkit

from . import blockify, citylife

MAX_TOWNS = 12           # 1 つの惑星の崖の町の上限
MIN_SEP = 1500.0         # 崖の町どうしの間（m）
AVOID = 600.0            # ほかの街・集落・出現地点からこれより離す（m）
LOT = 5.0                # 区画の大きさ（m）
SAMP = 2.5               # 地面を調べる間隔（m）
HALF = 150.0             # 育てる範囲の半幅（m）
CLUSTER = 5              # 何区画ごとに 1 つの構築物にするか
GORGE_KINDS = ("canyon",)  # 縁に崖の町を作ってよい名所（峡谷）
GORGE_TOWNS = 2          # 1 つの峡谷の縁の崖の町の数
TRIES = 3                # 1 つの縁で育ててみる配置の数（いちばん点の高いものを使う）
MIN_SCENIC = 50.0        # これより点の低い配置しかできない縁には作らない
PATH_C = {"santorini": np.array([0.86, 0.84, 0.80]), "cuenca": np.array([0.58, 0.53, 0.46])}
STYLE = {
    # 縁から下・上へどこまで育てるか（m）、区画の数、標高の帯、家の階数、壁の色
    "santorini": {"down": 60.0, "up": 14.0, "lots": (150, 230), "band": 8.0, "stories": (1, 2),
                  "walls": ["hull_white"] * 8 + ["hull_cream", "bar_white"],
                  "max_slope": 6.0, "k_down": 0.0, "k_up": 0.6, "k_edge": 0.2},
    "cuenca": {"down": 14.0, "up": 22.0, "lots": (100, 160), "band": 10.0, "stories": (2, 4),
               "walls": ["hull_cream", "hull_white", "hull_yellow", "hull_blue", "clay", "hull_cream", "hull_pink"],
               "max_slope": 1.5, "k_down": 0.1, "k_edge": 0.35},
}


def _ring(D, R, rr, n):
    """向き D (k, 3) のまわり rr m の n 点 (k, n, 3)"""
    D = np.atleast_2d(D)
    ref = np.where(np.abs(D[:, 2:3]) < 0.95, np.array([[0.0, 0.0, 1.0]]), np.array([[1.0, 0.0, 0.0]]))
    e1 = np.cross(D, ref)
    e1 /= np.linalg.norm(e1, axis=1)[:, None]
    e2 = np.cross(D, e1)
    a = np.linspace(0, 2 * np.pi, n, endpoint=False)
    P = D[:, None] + (e1[:, None] * np.cos(a)[None, :, None] + e2[:, None] * np.sin(a)[None, :, None]) * (rr / R)
    return P / np.linalg.norm(P, axis=2)[:, :, None]


def _sea(pl):
    for k in ("sea", "sea_level"):
        v = getattr(pl, k, None)
        if isinstance(v, (int, float)):
            return float(v)
    return 0.0


def find_sites(pl, ground_fn, avoid_dirs, rng):
    """崖の縁の候補 [{d, out, style, drop}]（よい順。間は MIN_SEP 以上）"""
    R = pl.radius
    sea = _sea(pl)
    n = int(min(40000, 4 * np.pi * R * R / 480.0 ** 2))
    k = np.arange(n) + 0.5
    phi = np.arccos(1 - 2 * k / n)
    th = np.pi * (1 + 5 ** 0.5) * k + rng.uniform(0, 2 * np.pi)
    D = np.stack([np.cos(th) * np.sin(phi), np.cos(phi), np.sin(th) * np.sin(phi)], 1)
    r, w = ground_fn(pl, D)
    h = r - R
    land = (r > w + 0.05) & (h > sea + 10.0) & (h < 700.0)
    if avoid_dirs is not None and len(avoid_dirs):
        A = np.asarray(avoid_dirs, float)
        land &= (D @ A.T).max(1) < np.cos(AVOID / R)
    D1, h1 = D[land], h[land]
    if not len(D1):
        return []
    # 160 m のまわり 8 点の一番低い所までの落差。先に 4 点だけ調べ、少しでも落ちる候補だけ残りの 4 点を調べる（読み込みを軽く）
    P = _ring(D1, R, 160.0, 8)
    rr, ww = ground_fn(pl, P[:, ::2].reshape(-1, 3))
    rr, ww = rr.reshape(-1, 4), ww.reshape(-1, 4)
    drop = h1 - (rr - R).min(1)
    wet_ring = ((ww > rr + 0.05) & (ww - R < sea + 2.0)).any(1)       # 落ちた先が海
    more = np.nonzero(drop > 18.0)[0]
    if len(more):
        r2, w2 = ground_fn(pl, P[more, 1::2].reshape(-1, 3))
        r2, w2 = r2.reshape(-1, 4), w2.reshape(-1, 4)
        drop[more] = np.maximum(drop[more], h1[more] - (r2 - R).min(1))
        wet_ring[more] |= ((w2 > r2 + 0.05) & (w2 - R < sea + 2.0)).any(1)
    # 落ちた先が水の候補（海の崖）と、そうでない候補（谷の縁）を別々に、落差の大きい順に調べる
    # （まとめると高い山ばかりが先に来て、海の崖（25〜70 m）まで届かなかった）
    out, taken = _gorge_sites(pl, ground_fn, sea, avoid_dirs), []
    for wet_side, min_drop in ((True, 25.0), (False, 35.0)):
        idx = np.nonzero((wet_ring == wet_side) & (drop > min_drop))[0]
        idx = idx[np.argsort(-drop[idx])][:250]
        found = sum(1 for q in out if q["style"] == ("santorini" if wet_side else "cuenca"))
        for i in idx:
            d0 = D1[i]
            if any(float(d0 @ q) > np.cos(MIN_SEP / R) for q in taken):
                continue
            s = _refine(pl, ground_fn, d0, sea, wet_side)
            taken.append(d0)
            if s is None or any(float(s["d"] @ q["d"]) > np.cos(MIN_SEP / R) for q in out):
                continue
            out.append(s)
            found += 1
            if found >= MAX_TOWNS * 3 // 4:
                break
    out.sort(key=lambda s: -s["score"])
    return out


def _feature_dir(pl, f):
    """名所の真ん中の向き（"at" は出現地点（北極）からの平面の位置 m）"""
    R = pl.radius
    x, z = f["at"]
    dist = float(np.hypot(x, z))
    if dist < 1e-6:
        return np.array([0.0, 1.0, 0.0])
    a = dist / R
    return np.array([np.sin(a) * x / dist, np.cos(a), np.sin(a) * z / dist])


def _gorge_sites(pl, ground_fn, sea, avoid_dirs):
    """峡谷の名所の縁のクエンカ型の候補（A-38：ふつうの谷の縁は山の肩ばかりで、峡谷の上に張り付く町にならない）"""
    R = pl.radius
    out = []
    for f in (pl.defn or {}).get("features", []) if isinstance(getattr(pl, "defn", None), dict) else []:
        if f.get("kind") not in GORGE_KINDS:
            continue
        c = _feature_dir(pl, f)
        from .cities import _frame
        F = _frame(c)
        rad = float(f.get("radius", 2000.0))
        g = np.linspace(-rad, rad, 41)
        P = np.array([c * R + F[0] * a + F[2] * b for a in g for b in g if a * a + b * b < (0.95 * rad) ** 2])
        D = P / np.linalg.norm(P, axis=1)[:, None]
        r, w = ground_fn(pl, D)
        ok = r > w + 0.05
        if avoid_dirs is not None and len(avoid_dirs):
            ok &= (D @ np.asarray(avoid_dirs, float).T).max(1) < np.cos(AVOID / R)
        D = D[ok]
        if not len(D):
            continue
        Q = _ring(D, R, 160.0, 8)
        rr, _ = ground_fn(pl, Q.reshape(-1, 3))
        drop = (r[ok] - R) - (rr.reshape(-1, 8) - R).min(1)
        found = 0
        for i in np.argsort(-drop)[:120]:
            if drop[i] < 40.0 or found >= GORGE_TOWNS:
                break
            if any(float(D[i] @ q["d"]) > np.cos(MIN_SEP / R) for q in out):
                continue
            s = _refine(pl, ground_fn, D[i], sea, False, allow_inside=True)
            if s is None or any(float(s["d"] @ q["d"]) > np.cos(MIN_SEP / R) for q in out):
                continue
            s["score"] += 100.0                       # 峡谷の縁を先に
            out.append(s)
            found += 1
    return out


def _refine(pl, ground_fn, d0, sea, want_wet=False, allow_inside=False):
    """候補 d0 のまわり（9×9 点、30 m おき）で、いちばんよい縁の点"""
    from .cities import _frame
    R = pl.radius
    F = _frame(d0)
    g = np.arange(-4, 5) * 30.0
    C = np.array([d0 * R + F[0] * a + F[2] * b for a in g for b in g])
    C /= np.linalg.norm(C, axis=1)[:, None]
    P120, P60, P12 = _ring(C, R, 120.0, 8), _ring(C, R, 60.0, 8), _ring(C, R, 12.0, 4)
    allp = np.concatenate([C, P120.reshape(-1, 3), P60.reshape(-1, 3), P12.reshape(-1, 3)])
    r, w = ground_fn(pl, allp)
    m = len(C)
    h0, w0 = r[:m] - R, w[:m] - R
    o = m
    h120, w120 = (r[o:o + m * 8] - R).reshape(m, 8), (w[o:o + m * 8] - R).reshape(m, 8)
    o += m * 8
    h60 = (r[o:o + m * 8] - R).reshape(m, 8)
    o += m * 8
    h12 = (r[o:o + m * 4] - R).reshape(m, 4)
    drop = h0 - np.minimum(h120.min(1), h60.min(1))
    flat = np.maximum(h12.max(1), h0) - np.minimum(h12.min(1), h0)
    sea120 = (w120 > h120 + 0.05) & (w120 < sea + 2.0)          # 海（湖・川の水面は海より高い）
    wet_any = sea120.any(1)
    ok = (h0 > sea + 12.0) & (h0 > w0 + 0.05) & (drop >= 30.0) & (flat <= 6.0) & (wet_any == want_wet)
    if not ok.any():
        return None
    score = np.minimum(drop, 150.0) - 5.0 * flat
    score[~ok] = -1e9
    b = int(np.argmax(score))
    d = C[b]
    try:
        inside = np.asarray(pl._nat().features_at(d[None], np.array([h0[b]]), np.zeros(1)))[0, 7]
    except Exception:  # noqa: BLE001  地球型でない惑星
        inside = 0.0
    if inside > 0 and not allow_inside:
        return None                                   # 名所の中には作らない
    # 外向き：海の崖なら海のほう（水の点の中でいちばん低い点）、谷の縁なら谷底のほう
    hb = np.where(sea120[b], h120[b], 1e9) if want_wet else h120[b]
    j = int(np.argmin(hb))
    out = P120[b, j] - d
    out -= d * (out @ d)
    out /= np.linalg.norm(out)
    return {"d": d, "out": out, "style": "santorini" if want_wet else "cuenca", "drop": float(drop[b]), "score": float(score[b])}


def _grow(pl, ground_fn, site, rng):
    """町を育てる：区画 (I, J) → {h: 真ん中の高さ, hi, lo: 区画の中の最高・最低（町の真ん中の地面から m）} と、地形の格子"""
    R = pl.radius
    st = STYLE[site["style"]]
    d = site["d"]
    up = d
    z = site["out"]
    x = np.cross(up, z)
    F = np.stack([x, up, z])
    xs = np.arange(-HALF, HALF + 1e-9, SAMP)
    nx = len(xs)
    P = d[None, None] * R + F[0][None, None] * xs[:, None, None] + F[2][None, None] * xs[None, :, None]
    P = P.reshape(-1, 3)
    D = P / np.linalg.norm(P, axis=1)[:, None]
    r, w = ground_fn(pl, D)
    r0 = float(ground_fn(pl, d[None])[0][0])
    H = (r - r0).reshape(nx, nx)
    W = (w > r + 0.05).reshape(nx, nx)
    nl = (nx - 1) // 2
    hi = np.full((nl, nl), -1e9)
    lo = np.full((nl, nl), 1e9)
    wet = np.zeros((nl, nl), bool)
    for a in range(3):
        for b in range(3):
            sub = H[a:a + 2 * nl:2, b:b + 2 * nl:2][:nl, :nl]
            hi = np.maximum(hi, sub)
            lo = np.minimum(lo, sub)
            wet |= W[a:a + 2 * nl:2, b:b + 2 * nl:2][:nl, :nl]
    hc = H[1:2 * nl:2, 1:2 * nl:2][:nl, :nl]
    # 区画の坂の向き（区画の中の +x・+z へ上る高さ m）：階段の向きに使う
    gx = (H[2:2 * nl + 1:2, 0:2 * nl:2][:nl, :nl] + H[2:2 * nl + 1:2, 2:2 * nl + 1:2][:nl, :nl]
          - H[0:2 * nl:2, 0:2 * nl:2][:nl, :nl] - H[0:2 * nl:2, 2:2 * nl + 1:2][:nl, :nl]) / 2
    gz = (H[0:2 * nl:2, 2:2 * nl + 1:2][:nl, :nl] + H[2:2 * nl + 1:2, 2:2 * nl + 1:2][:nl, :nl]
          - H[0:2 * nl:2, 0:2 * nl:2][:nl, :nl] - H[2:2 * nl + 1:2, 0:2 * nl:2][:nl, :nl]) / 2
    c0 = nl // 2
    noise = rng.uniform(0.0, 1.0, (nl, nl))
    # 崖っぷち：外向き（+J）3 区画以内に 8 m 以上低い所がある
    edge = np.zeros((nl, nl), bool)
    for k in range(1, 4):
        sh = np.full((nl, nl), 1e9)
        sh[:, :-k] = lo[:, k:]
        edge |= (hc - sh) > 8.0
    target = int(rng.integers(*st["lots"]))
    import heapq
    best = {(c0, c0): 0.0}
    heap = [(0.0, c0, c0)]
    grown = {}
    while heap and len(grown) < target:
        cst, i, j = heapq.heappop(heap)
        if (i, j) in grown:
            continue
        grown[(i, j)] = {"h": float(hc[i, j]), "hi": float(hi[i, j]), "lo": float(lo[i, j]), "edge": bool(edge[i, j]),
                         "gx": float(gx[i, j]), "gz": float(gz[i, j])}
        for di, dj in ((1, 0), (-1, 0), (0, 1), (0, -1)):
            a, b = i + di, j + dj
            if not (0 <= a < nl and 0 <= b < nl) or (a, b) in grown:
                continue
            if wet[a, b] or (hi[a, b] - lo[a, b]) / LOT > st["max_slope"] or hc[a, b] < -st["down"] or hc[a, b] > st["up"]:
                continue
            dh = hc[a, b] - hc[i, j]
            c = 1.0 + st.get("k_up", 0.3) * max(dh, 0.0) + st.get("k_down", 0.3) * max(-dh, 0.0) + 0.8 * noise[a, b]
            c *= st.get("k_side", 1.0) if di else 1.0          # 縁に沿う向き（x）
            if edge[a, b]:
                c *= st.get("k_edge", 1.0)
            nc = cst + c
            if nc < best.get((a, b), 1e18):
                best[(a, b)] = nc
                heapq.heappush(heap, (nc, a, b))
    return F, r0, nl, grown


def scenic(site, grown, role):
    """配置の点数 0〜100（A-38）。実物の特徴にどれだけ近いか：サントリーニ型は家が崖の上下に広がり（35 m）、半分が縁より下、
    クエンカ型は 3 分の 1 が崖っぷち。どちらも崖に沿って這う形（外周が長い）で、家が詰まっているほど高い"""
    hs = [grown[k] for k, r in role.items() if r == "house"]
    if len(hs) < 10:
        return 0.0
    base = np.array([v["hi"] for v in hs])
    spread = float(np.percentile(base, 90) - np.percentile(base, 10))
    per = sum(1 for (i, j) in grown for di, dj in ((1, 0), (-1, 0), (0, 1), (0, -1)) if (i + di, j + dj) not in grown)
    s_o = float(np.clip((per / (4 * np.sqrt(len(grown))) - 1.0) / 0.8, 0, 1))
    s_d = float(np.clip((len(hs) / len(grown) - 0.4) / 0.3, 0, 1))
    if site["style"] == "santorini":
        s_v = min(spread / 35.0, 1.0)
        s_e = min(float(np.mean(base < -6.0)) / 0.5, 1.0)
    else:
        s_v = min(spread / 12.0, 1.0)
        s_e = min(float(np.mean([v["edge"] for v in hs])) / 0.35, 1.0)
    return 100.0 * (0.35 * s_v + 0.3 * s_e + 0.15 * s_o + 0.2 * s_d)


def _layout(site, grown, nl, rng):
    """区画ごとの役：'plaza'・'street'・'stair'・'house'"""
    st = STYLE[site["style"]]
    c0 = nl // 2
    band = {k: int(np.floor((v["h"] + 1000.0) / st["band"])) for k, v in grown.items()}
    role = {}
    for (i, j), v in grown.items():
        if abs(i - c0) <= 1 and abs(j - c0) <= 1:
            role[(i, j)] = "plaza"
            continue
        slope = (v["hi"] - v["lo"]) / LOT
        nb = [(i + di, j + dj) for di, dj in ((1, 0), (-1, 0), (0, 1), (0, -1)) if (i + di, j + dj) in grown]
        if slope > 1.0:
            role[(i, j)] = "stair" if i % 7 == 3 else "house"   # 崖の面：段々の家と、ところどころ下る階段
        elif any(band[q] < band[(i, j)] for q in nb) and (i * 7 + j) % 3:
            role[(i, j)] = "street"                    # 等高線の通り（帯の下の縁）
        elif slope > 0.2 and i % 7 == 3:
            role[(i, j)] = "stair"                     # 坂を下る階段の路地
        elif slope <= 0.2 and (j - c0) % 5 == 0:
            role[(i, j)] = "street"                    # 平らな所：縁に沿う通り
        else:
            role[(i, j)] = "house"
    return role


def _paths(city, pl, F, r0, grown, role, style):
    """通り・階段・広場の箱（区画の坂に沿って段にする）"""
    col = PATH_C[style]
    pc = np.asarray(pl.center, float)
    for (i, j), rl in role.items():
        if rl == "house":
            continue
        v = grown[(i, j)]
        lx = (i + 0.5) * LOT - HALF
        lz = (j + 0.5) * LOT - HALF
        dh = v["hi"] - v["lo"]
        n = int(np.clip(np.ceil(dh / 0.45), 1, 10))
        # 段は区画の坂を上る向きに並べる（上る側の縁がいちばん高い段。A-39：外向きを下り坂と決めていて、逆向きの階段があった）
        along_x = abs(v["gx"]) > abs(v["gz"])
        up_s = 1.0 if (v["gx"] if along_x else v["gz"]) >= 0.0 else -1.0
        for s in range(n):
            top = v["hi"] - dh * s / n
            u = up_s * LOT * (0.5 - (s + 0.5) / n)        # 区画の真ん中から、上る向きへの位置
            p = city.x + F[0] * (lx + (u if along_x else 0.0)) + F[2] * (lz + (0.0 if along_x else u))
            dd = (p - pc) / np.linalg.norm(p - pc)
            bot = max(v["lo"] - 0.6, top - dh / n - 1.2)    # 段の板（崖の面で縁まで埋めると白い刃のようになる）
            mid = (top + bot) / 2
            e_ = (LOT / n / 2 + 0.05, (top - bot) / 2, LOT / 2 + 0.05) if along_x else (LOT / 2 + 0.05, (top - bot) / 2, LOT / n / 2 + 0.05)
            city.add(pc + dd * (r0 + mid) - city.x, F, e_, col * (1.0 if rl != "stair" else 0.94), None, True, -1, "ground")


def _house_voxels(k, ox, oz, base, low, stories, wall, rng, style, door_side, balcony, church):
    """家 1 軒（Kit のセル）。ox, oz：区画の角（クラスターの原点から）、base：床の高さ、low：土台の下"""
    s = int(LOT)
    x0, x1 = ox, ox + s - 1
    z0, z1 = oz, oz + s - 1
    if low < base:
        k.fill(x0, low, z0, x1, base - 1, z1, wall)                 # 土台（坂の低い所まで）
    top = base + 3 * stories
    k.shell(x0, base, z0, x1, top - 1, z1, wall, wall, None)
    roof = wall if style == "santorini" else "clay"
    k.fill(x0, top, z0, x1, top, z1, roof)
    if style == "cuenca":
        k.fill(x0 + 1, top + 1, z0 + 1, x1 - 1, top + 1, z1 - 1, roof)
    # 窓（階ごと）と扉
    accent = "hull_blue" if style == "santorini" else "wood"
    for f in range(stories):
        y = base + 1 + 3 * f
        for xx in (x0 + 1, x1 - 1):
            k.paint("glass", xx, y, z0, xx, y, z0)
            k.paint("glass", xx, y, z1, xx, y, z1)
    dx, dz = door_side
    if dz:
        zz = z1 if dz > 0 else z0
        k.clear(x0 + 2, base, zz, x0 + 2, base + 1, zz)
        k.fill(x0 + 1, base + 2, zz, x0 + 3, base + 2, zz, accent)
    else:
        xx = x1 if dx > 0 else x0
        k.clear(xx, base, z0 + 2, xx, base + 1, z0 + 2)
        k.fill(xx, base + 2, z0 + 1, xx, base + 2, z0 + 3, accent)
    if balcony:
        # 谷へ張り出すバルコニー（クエンカの宙づりの家）：上の階の外向き（+z）に木の床と手すり
        y = top - 3
        k.fill(x0, y, z1 + 1, x1, y, z1 + 1, "wood")
        k.fill(x0, y + 1, z1 + 1, x0, y + 1, z1 + 1, "wood")
        k.fill(x1, y + 1, z1 + 1, x1, y + 1, z1 + 1, "wood")
    if church:
        cx, cz = x0 + 2, z0 + 2
        k.dome(cx, top + 1, cz, 2, "hull_blue")
        k.fill(cx, top + 4, cz, cx, top + 5, cz, "hull_white")
    if rng.random() < 0.3:
        k.light(x0 + 2, base + 2, z0 + 2, None, None, None, None, "家の明かり")


def generate(manager, pl, pi, seed, spawn, used_names, ground_fn, rng_fn, City):
    """惑星 pl の崖の町（City のリスト）"""
    if pl.radius < 3000 or not (float(pl.defn.get("atmosphere_pressure", 101.3) or 0.0) > 0):
        return []
    from .cities import _frame
    pc = np.asarray(pl.center, float)
    avoid = [(c.x - pc) / np.linalg.norm(c.x - pc) for c in manager.cities if c.host is pl and c.kind == "surface"]
    up_s = spawn - pc
    if np.linalg.norm(up_s) > 1e-6:
        avoid.append(up_s / np.linalg.norm(up_s))
    rng = rng_fn("cliff", *seed)
    sites = find_sites(pl, ground_fn, avoid, rng)
    # 海の崖と谷の縁を交互に（どちらかが無ければある方から）
    sea_s = [s for s in sites if s["style"] == "santorini"]
    gorge = [s for s in sites if s["style"] == "cuenca"]
    order = []
    while sea_s or gorge:
        for lst in (sea_s, gorge):
            if lst:
                order.append(lst.pop(0))
    out = []
    for n_, site in enumerate(order):
        if len(out) >= MAX_TOWNS:
            break
        srng = rng_fn("cliff", *seed, n_)
        c = City(f"{pl.id}{pi}-c{n_}", "", "surface", pl)
        try:
            ok = build(c, pl, site, srng, ground_fn)
        except Exception:  # noqa: BLE001
            from main import log
            log.get("city").warning("崖の町を作れませんでした", exc_info=True)
            continue
        if not ok:
            continue
        base = manager._name(srng, used_names, outpost=False).split("・")[-1].rstrip("0123456789区")
        name = base + ("白浜" if site["style"] == "santorini" else "崖町")
        if name in used_names:
            name += str(int(srng.integers(2, 99)))
        used_names.add(name)
        c.name = name
        c.region = "coast" if site["style"] == "santorini" else manager._region(c, pl)
        c.home = pi
        out.append(c)
    return out


def build(city, pl, site, rng, ground_fn):
    """崖の町を組み立てる。区画が少なすぎれば False"""
    from .cities import _frame
    # いくつか育てて、いちばん実物らしい配置を使う。どれも低ければ作らない
    best = None
    for _ in range(TRIES):
        F, r0, nl, grown = _grow(pl, ground_fn, site, rng)
        if len(grown) < 40:
            continue
        role = _layout(site, grown, nl, rng)
        sc = scenic(site, grown, role)
        if best is None or sc > best[0]:
            best = (sc, F, r0, nl, grown, role)
    if best is None or best[0] < MIN_SCENIC:
        return False
    sc, F, r0, nl, grown, role = best
    city.scenic = sc
    style = site["style"]
    st = STYLE[style]
    city.stype = "cliff"
    city.style = style
    pc = np.asarray(pl.center, float)
    city.x = pc + site["d"] * r0
    city.R = np.eye(3)
    city.F = F
    city.blocks = []
    city.links, city.stairs = [], []
    _paths(city, pl, F, r0, grown, role, style)
    # 家：5×5 区画ごとにまとめる
    clusters = {}
    houses = [(k, v) for k, v in grown.items() if role[k] == "house"]
    n_church = max(1, len(houses) // 60)
    church_at = set(rng.choice(len(houses), size=min(n_church, len(houses)), replace=False).tolist()) if houses else set()
    for hn, ((i, j), v) in enumerate(houses):
        nb = {(di, dj): role.get((i + di, j + dj)) for di, dj in ((1, 0), (-1, 0), (0, 1), (0, -1))}
        # 扉は通り・階段・広場に面した側（無ければ下り坂の側 +z）
        door = next((q for q, rl in nb.items() if rl in ("street", "stair", "plaza")), (0, 1))
        lo_ = int(np.floor(v["lo"])) - 1
        base = int(np.ceil(v["hi"] + 0.1))
        if v["hi"] - v["lo"] > LOT:
            base = int(np.ceil(v["lo"] + 1.5))          # 崖の面：低い側に建て、背中は崖に埋める（段々に重なる。土台の柱にしない）
        stories = int(rng.integers(st["stories"][0], st["stories"][1] + 1))
        if style == "cuenca" and v["edge"]:
            stories += 1
        if v["hi"] - v["lo"] > LOT:
            stories = max(stories, min(4, int(np.ceil((v["hi"] - base) / 3.0))))   # 区画の上の縁まで届く（家の列の間に崖が見えない）
        balcony = style == "cuenca" and v["edge"] and nb.get((0, 1)) is None
        clusters.setdefault((i // CLUSTER, j // CLUSTER), []).append(
            (i, j, base, lo_, stories, st["walls"][int(rng.integers(len(st["walls"])))], door, balcony, hn in church_at,
             int(rng.integers(1 << 30))))
    for (ci, cj), hs in sorted(clusters.items()):
        ox = ci * CLUSTER * LOT - HALF
        oz = cj * CLUSTER * LOT - HALF
        y0 = min(h[3] for h in hs)
        city.blocks.append({"bld": -1, "cliff": {"houses": hs, "ox": ox, "oz": oz, "y0": y0, "style": style},
                            "origin": F[0] * (ox + CLUSTER * LOT / 2) + F[2] * (oz + CLUSTER * LOT / 2),
                            "radius": CLUSTER * LOT * 0.75 + 10.0})
    # 広場に店と住民
    p = city.x + F[0] * (-4.0) + F[2] * (-4.0)
    d = (p - pc) / np.linalg.norm(p - pc)
    g = float(ground_fn(pl, d[None])[0][0])
    citylife.build_shop(city, rng, pc + d * (g + 0.05) - city.x, _frame(d, F[2]), 6.0, 5.0, 0, "trader")
    for (i, j), rl in list(role.items())[::9]:
        if rl in ("street", "plaza"):
            v = grown[(i, j)]
            q = city.x + F[0] * ((i + 0.5) * LOT - HALF) + F[2] * ((j + 0.5) * LOT - HALF)
            dq = (q - pc) / np.linalg.norm(q - pc)
            citylife.add_npc(city, rng, "citizen", pc + dq * (r0 + v["hi"]) - city.x, F[0], dq, -1,
                             wander=float(rng.uniform(1.5, 3.0)))
    blockify.extract(city)
    city.finish()
    city.radius = max(city.radius, blockify.extent(city) + 1.0)
    city.lots = len(grown)
    return True


def realize(city, entry):
    """5×5 区画の家並み → (ボクセル, 原点（街ローカル）, 回転, セルの大きさ, 名前)"""
    cl = entry["cliff"]
    F = city.F
    k = buildkit.Kit()
    for (i, j, base, lo_, stories, wall, door, balcony, church, sd) in cl["houses"]:
        ox = int(round((i * LOT - HALF) - cl["ox"]))
        oz = int(round((j * LOT - HALF) - cl["oz"]))
        _house_voxels(k, ox, oz, base - cl["y0"], lo_ - cl["y0"], stories, wall, np.random.default_rng(sd),
                      cl["style"], door, balcony, church)
    V = k.voxels()
    if not V:
        return None
    V = buildkit.anchored(V, 3)
    rot = np.stack([F[0], F[1], F[2]], axis=1)
    org = F[0] * cl["ox"] + F[1] * cl["y0"] + F[2] * cl["oz"]
    return V, org, rot, 1.0, "家並み"
