"""A-40：地下都市。地球型の惑星の洞窟の一部は大空洞（平らな床の、横に広い空洞。本体の EarthPlanet.caverns）になっていて、
そのうち SHARE の割合に、石の家並み・広場・天井を支える塔・街灯の町を作る。

- 街（City）の種類は "under"（地表の街ではないので、大都市圏の線路・道路は結ばない）。街のローカル座標は
  x・z が床の面、+y が上、+z が入口（洞窟のトンネルが大空洞に出る所）の向き。原点は床の真ん中。
- 5 m の区画に分け、真ん中の 3×3 区画を広場（天井まで届く石の塔）、4 区画ごとの列を通り、残りを家にする。
  天井が低い縁の区画には建てない。家の階数は天井の高さに合わせる。窓の奥に明かり、通りに街灯。
- 家・塔・街灯は崖の町と同じく 5×5 区画ごとに 1 つのブロックの構築物にまとめ、近くに来たときに置く（blockify.Streamer）。
  通り・広場は箱。広場の角に店（商人）、通りに住民。
"""
import numpy as np

from main import buildkit

from . import citylife

SHARE = 0.6              # 大空洞のうち地下都市にする割合
MAX_TOWNS = 10           # 1 つの惑星の地下都市の上限
LOT = 5                  # 区画の大きさ（m）
CLUSTER = 5              # 何区画ごとに 1 つの構築物にするか
WALLS = ["rock", "rock", "concrete", "clay", "hull_cream", "hull_dark"]
STREET_C = np.array([0.40, 0.38, 0.35])
PLAZA_C = np.array([0.52, 0.48, 0.42])
LAMP_C = (1.0, 0.78, 0.45)


def _frame(u, toward):
    """行が x, y(=u), z(=toward を床の面に写した向き) の直交フレーム"""
    u = u / np.linalg.norm(u)
    z = toward - u * (toward @ u)
    if np.linalg.norm(z) < 1e-6:
        z = np.array([1.0, 0.0, 0.0]) - u * u[0]
    z /= np.linalg.norm(z)
    return np.stack([np.cross(u, z), u, z])


def ceiling(cv, x, z):
    """床から天井までの高さ（床の上 (x, z) m。大空洞の楕円体から）"""
    a, b, fo = cv["a"], cv["b"], cv["fo"]
    h = float(np.hypot(x, z))
    if h >= a:
        return 0.0
    return fo + b * float(np.sqrt(1.0 - (h / a) ** 2))


def caverns_of(pl):
    """惑星の大空洞 [{c（惑星ローカル）, a, b, fo, entry, rt}]"""
    out = []
    for v in getattr(pl, "caverns", None) or []:
        v = list(v)
        out.append({"c": np.array(v[0:3], float), "a": v[3], "b": v[4], "fo": v[5], "entry": np.array(v[6:9], float), "rt": v[9]})
    return out


def generate(manager, pl, pi, seed, used_names, rng_fn, City):
    """惑星 pl の地下都市（City のリスト）"""
    cvs = caverns_of(pl)
    if not cvs:
        return []
    rng = rng_fn("under", *seed)
    out = []
    for n_, cv in enumerate(cvs):
        if len(out) >= MAX_TOWNS:
            break
        if rng.random() >= SHARE:
            continue
        srng = rng_fn("under", *seed, n_)
        c = City(f"{pl.id}{pi}-u{n_}", "", "under", pl)
        try:
            ok = build(c, pl, cv, srng)
        except Exception:  # noqa: BLE001
            from main import log
            log.get("city").warning("地下都市を作れませんでした", exc_info=True)
            continue
        if not ok:
            continue
        base = manager._name(srng, used_names, outpost=False).split("・")[-1].rstrip("0123456789区")
        name = base + "地下街"
        if name in used_names:
            name += str(int(srng.integers(2, 99)))
        used_names.add(name)
        c.name = name
        c.region = "frontier"         # 洞窟の奥の星鉱石が安い
        c.home = pi
        out.append(c)
    return out


def build(city, pl, cv, rng):
    """地下都市を組み立てる。区画が少なすぎれば False"""
    pc = np.asarray(pl.center, float)
    u = cv["c"] / np.linalg.norm(cv["c"])
    F = _frame(u, cv["entry"] - cv["c"])
    city.stype = "under"
    city.F = F
    city.x = pc + cv["c"] - u * cv["fo"]           # 床の真ん中
    city.R = F.T.copy()                             # ローカル (x, y, z) → 世界
    city.cavern = cv
    floor_r = cv["a"] * np.sqrt(max(0.0, 1.0 - (cv["fo"] / cv["b"]) ** 2))
    n = int(floor_r // LOT)
    lots = {}
    for i in range(-n, n + 1):
        for j in range(-n, n + 1):
            x, z = i * LOT, j * LOT
            far = float(np.hypot(abs(x) + LOT / 2, abs(z) + LOT / 2))
            if far > floor_r * 0.96:
                continue
            top = min(ceiling(cv, abs(x) + LOT / 2, abs(z) + LOT / 2), ceiling(cv, x, z))
            if top < 4.5:
                continue
            if abs(i) <= 1 and abs(j) <= 1:
                role = "plaza"
            elif i % 4 == 0 or j % 4 == 0:
                role = "street"
            else:
                role = "house"
            lots[(i, j)] = {"role": role, "top": top}
    houses = [k for k, v in lots.items() if v["role"] == "house"]
    if len(houses) < 6:
        return False
    city.blocks = []
    city.links, city.stairs = [], []
    eye = np.eye(3)
    # 通り・広場（箱。床から少し上）
    for (i, j), v in lots.items():
        if v["role"] == "house":
            continue
        col = PLAZA_C if v["role"] == "plaza" else STREET_C * (0.96 + 0.08 * ((i + j) % 2))
        city.add(np.array([i * LOT, 0.06, j * LOT]), eye, (LOT / 2 + 0.02, 0.08, LOT / 2 + 0.02), col, None, True, -1, "ground")
    # 構築物：5×5 区画ごと。家・街灯・広場の塔
    clusters = {}
    for (i, j) in houses:
        v = lots[(i, j)]
        nb = {(di, dj): lots.get((i + di, j + dj), {}).get("role") for di, dj in ((1, 0), (-1, 0), (0, 1), (0, -1))}
        door = next((q for q, rl in nb.items() if rl in ("street", "plaza")), (0, 1))
        st_max = int(np.clip((v["top"] - 2.0) // 3, 1, 4))
        stories = int(rng.integers(1, st_max + 1))
        clusters.setdefault((i // CLUSTER, j // CLUSTER), {"houses": [], "lamps": [], "tower": None})["houses"].append(
            (i, j, stories, WALLS[int(rng.integers(len(WALLS)))], door, int(rng.integers(1 << 30))))
    for (i, j), v in lots.items():
        if v["role"] == "street" and (i * 3 + j) % 2 == 0:
            clusters.setdefault((i // CLUSTER, j // CLUSTER), {"houses": [], "lamps": [], "tower": None})["lamps"].append((i, j))
    top0 = ceiling(cv, 0.0, 0.0)
    clusters.setdefault((0, 0), {"houses": [], "lamps": [], "tower": None})["tower"] = int(np.floor(top0)) + 1
    for (ci, cj), cl in sorted(clusters.items()):
        ox = ci * CLUSTER * LOT - LOT // 2
        oz = cj * CLUSTER * LOT - LOT // 2
        cl.update(ox=ox, oz=oz)
        city.blocks.append({"bld": -1, "under": cl, "origin": [ox + CLUSTER * LOT / 2, 0.0, oz + CLUSTER * LOT / 2],
                            "radius": CLUSTER * LOT * 0.75 + 10.0})
    # 広場の角に店、通り・広場に住民
    citylife.build_shop(city, rng, np.array([-LOT * 1.0, 0.14, -LOT * 1.0]), eye, 6.0, 5.0, 0, "trader")
    for (i, j), v in list(lots.items())[::5]:
        if v["role"] in ("street", "plaza"):
            citylife.add_npc(city, rng, "citizen", np.array([i * LOT + 1.0, 0.15, j * LOT + 1.0]), np.array([0.0, 0.0, 1.0]),
                             np.array([0.0, 1.0, 0.0]), -1, wander=float(rng.uniform(1.5, 3.0)))
    city.finish()
    from . import blockify
    city.radius = max(city.radius, blockify.extent(city) + 1.0)
    city.lots = len(lots)
    return True


def _house(k, x0, z0, stories, wall, door, rng):
    """家 1 軒（区画の角 x0, z0 のセルから 5×5）"""
    x1, z1 = x0 + LOT - 1, z0 + LOT - 1
    top = 3 * stories
    k.shell(x0, 0, z0, x1, top - 1, z1, wall, wall, None)
    k.fill(x0, top, z0, x1, top, z1, wall)
    k.fill(x0 + 1, top + 1, z0 + 1, x1 - 1, top + 1, z1 - 1, "hull_dark" if wall != "hull_dark" else "rock")
    for f in range(stories):
        y = 1 + 3 * f
        for xx in (x0 + 1, x1 - 1):
            k.paint("glass", xx, y, z0, xx, y, z0)
            k.paint("glass", xx, y, z1, xx, y, z1)
        for zz in (z0 + 2,):
            k.paint("glass", x0, y, zz, x0, y, zz)
            k.paint("glass", x1, y, zz, x1, y, zz)
        k.light(x0 + 2, y + 1, z0 + 2, LAMP_C, None, None, None, "家の明かり")       # 窓の奥の明かり（洞窟の中で光る）
    dx, dz = door
    if dz:
        zz = z1 if dz > 0 else z0
        k.clear(x0 + 2, 0, zz, x0 + 2, 1, zz)
        k.fill(x0 + 1, 2, zz, x0 + 3, 2, zz, "wood")
    else:
        xx = x1 if dx > 0 else x0
        k.clear(xx, 0, z0 + 2, xx, 1, z0 + 2)
        k.fill(xx, 2, z0 + 1, xx, 2, z0 + 3, "wood")


def realize(city, entry):
    """5×5 区画の家並み → (ボクセル, 原点（街ローカル）, 回転, セルの大きさ, 名前)"""
    cl = entry["under"]
    k = buildkit.Kit()
    ox, oz = cl["ox"], cl["oz"]
    for (i, j, stories, wall, door, sd) in cl["houses"]:
        _house(k, i * LOT - LOT // 2 - ox, j * LOT - LOT // 2 - oz, stories, wall, tuple(door), np.random.default_rng(sd))
    for (i, j) in cl["lamps"]:
        x, z = i * LOT - ox + 2, j * LOT - oz + 2        # 通りの区画の角寄り（真ん中は通れるように）
        k.fill(x, 0, z, x, 2, z, "hull_dark")
        k.light(x, 3, z, LAMP_C, None, None, None, "街灯")
    if cl.get("tower"):
        # 広場の真ん中の、天井まで届く石の塔（明かりの輪つき）
        h = int(cl["tower"])
        cx, cz = -ox, -oz
        k.cylinder(cx, 0, cz, 2.2, h, "rock")
        for y in range(3, h - 1, 4):
            for dx, dz in ((3, 0), (-3, 0), (0, 3), (0, -3)):
                k.light(cx + dx, y, cz + dz, LAMP_C, None, None, None, "塔の明かり")
        k.clear(cx - 2, 0, cz + 1, cx - 2, 1, cz + 1)
    V = k.voxels()
    if not V:
        return None
    V = buildkit.anchored(V, 3)
    return V, np.array([float(ox), 0.0, float(oz)]), np.eye(3), 1.0, "地下の家並み"
