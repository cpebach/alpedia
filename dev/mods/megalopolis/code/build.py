"""大都市圏のブロックの形：建物・線路の区間・駅・電車の車両。

どれも (セル, 素材, 機器) のリスト。建物のセルは足もとの真ん中が (0, 0, 0)（x：横、y：上、z：前）。
"""
import numpy as np

from main import buildkit

# 様式ごと：(壁, 窓, 屋根)
TOWER_SKINS = [("glass", "steel", "hull_dark"), ("glass", "hull_navy", "hull_black"), ("glass", "aluminum", "hull_dark"),
               ("glass", "hull_teal", "steel")]
OFFICE_WALLS = ["concrete", "hull_cream", "aluminum", "hull_white", "clay"]
APT_WALLS = ["hull_cream", "concrete", "clay", "hull_white", "hull_orange"]
LINE_COLORS = ["hull_teal", "hull_red", "hull_yellow", "hull_green", "hull_blue", "hull_orange"]
DOOR = {"def": "door", "dir": 4}            # 入り口の扉（A-14）


def _cell(style, h):
    if style == "tower":
        return 2.0 if h <= 80 else (3.0 if h <= 200 else 4.0)
    if style in ("tank", "chimney"):
        return 1.0 if h < 80 else 2.0
    return 2.0


def _shell(nx, ny, nz):
    """箱の殻のセル：(x, y, z) の配列（足もとの真ん中が 0）と、面の種類（側面か・角か・床か・屋根か）"""
    x0, z0 = -(nx // 2), -(nz // 2)
    X, Y, Z = np.meshgrid(np.arange(nx), np.arange(ny), np.arange(nz), indexing="ij")
    side_x = (X == 0) | (X == nx - 1)
    side_z = (Z == 0) | (Z == nz - 1)
    floor, roof = Y == 0, Y == ny - 1
    keep = side_x | side_z | floor | roof
    X, Y, Z = X[keep], Y[keep], Z[keep]
    sx, sz = side_x[keep], side_z[keep]
    return X + x0, Y, Z + z0, sx, sz, Y == 0, Y == ny - 1, X, Z


def building(b):
    """建物 b → (ボクセル, セルの大きさ, 名前)"""
    r = np.random.default_rng(b["seed"])
    st, h = b["style"], float(b["h"])
    s = _cell(st, h)
    nx, nz, ny = max(3, int(round(b["w"] / s))), max(3, int(round(b["d"] / s))), max(2, int(round(h / s)))
    if st in ("tank", "chimney"):
        k = buildkit.Kit()
        if st == "tank":
            rad = max(2, nx // 2)
            k.cylinder(0, 0, 0, rad, ny, "hull_white", True)
            k.dome(0, ny, 0, rad, "hull_white")
            return k.voxels(), s, "タンク"
        rad = max(1, nx // 2)
        k.cylinder(0, 0, 0, rad, ny, "concrete", True)
        k.paint("hull_red", -rad - 1, ny - 6, -rad - 1, rad + 1, ny - 4, rad + 1)
        return k.voxels(), s, "煙突"
    x, y, z, sx, sz, floor, roof, ix, iz = _shell(nx, ny, nz)
    wall_ = sx | sz
    corner = sx & sz
    mat = np.empty(len(x), object)
    if st == "tower":
        wall, frame_, rf = TOWER_SKINS[int(r.integers(len(TOWER_SKINS)))]
        mat[:] = wall
        col = (sz & (ix % 4 == 0)) | (sx & (iz % 4 == 0)) | corner
        mat[wall_ & (col | (y % 4 == 0))] = frame_
        name = "高層ビル"
    elif st in ("office", "apartment"):
        wall = (OFFICE_WALLS if st == "office" else APT_WALLS)[int(r.integers(5))]
        rf = "concrete" if st == "office" else "hull_dark"
        mat[:] = wall
        if st == "office":
            win = wall_ & ~corner & (y % 2 == 1) & (y < ny - 1)
        else:
            win = wall_ & ~corner & (y % 2 == 1) & (y < ny - 1) & (((ix % 2) == 1) & sz | ((iz % 2) == 1) & sx)
        mat[win] = "glass"
        name = "ビル" if st == "office" else "集合住宅"
    elif st == "factory":
        mat[:] = "steel"
        rf = "hull_dark"
        mat[wall_ & ~corner & (y == ny - 2) & (((ix % 3) == 1) & sz | ((iz % 3) == 1) & sx)] = "glass"
        name = "工場"
    else:
        mat[:] = ["hull_navy", "hull_dark", "aluminum"][int(r.integers(3))]
        rf = "hull_dark"
        name = "倉庫"
    mat[floor] = "concrete"
    mat[roof] = rf
    # 入り口・搬入口（前の面の真ん中）
    dw, door_h = door_cells(st, s, ny)
    hole = (z == z.max()) & (np.abs(x) <= dw) & (y >= 1) & (y <= door_h) & ~roof
    # 入り口は扉（閉じている。E かコンピューターで開ける。A-14）
    V = [((int(a), int(b_), int(c)), "steel" if hh else m, dict(DOOR) if hh else None) for a, b_, c, m, hh in zip(x, y, z, mat, hole)]
    if st == "tower" and nx > 6 and nz > 6:
        V += [((i, j, k_), "steel", None) for i in (-1, 0, 1) for j in (ny, ny + 1) for k_ in (-1, 0, 1)]
    if st == "factory":
        for cx in (x.min() + 3, x.max() - 3):
            hgt = int(r.integers(4, 10))
            V += [((int(cx), ny + j, int(z.min()) + 3), "concrete", None) for j in range(hgt)]
    return V, s, name


def dims(b):
    """建物 b の (セルの大きさ, セルの数 nx, ny, nz)。building と同じ"""
    st, h = b["style"], float(b["h"])
    s = _cell(st, h)
    return s, max(3, int(round(b["w"] / s))), max(2, int(round(h / s))), max(3, int(round(b["d"] / s)))


def place(b, site, pl):
    """建物 b の置き場所：{foot（世界。足もとの真ん中の地面の上）, right, up, front, top, low} か None（水の中・急すぎる坂）。
    セル (i, j, k) の真ん中 = foot + right·i·s + up·(j + 0.5)·s + front·k·s（s はセルの大きさ）"""
    from .plan import frame, ground, unit
    up = np.asarray(b["dir"], float)
    F = frame(up, site["F"][2])
    right, front = F[0], F[2]
    hw, hd = b["w"] / 2, b["d"] / 2
    pc = np.asarray(pl.center, float)
    R = pl.radius
    offs = [(dx, dz) for dx in (-hw, 0, hw) for dz in (-hd, 0, hd)]
    D = unit(np.array([up * R + right * dx + front * dz for dx, dz in offs]))
    g, w = ground(pl, D)
    if float(w[4]) > float(g[4]) + 0.3:
        return None
    top, low = float(g.max()), float(g.min())
    if top - low > 30.0:
        return None
    return {"foot": pc + up * top, "right": right, "up": up, "front": front, "top": top, "low": low}


def door_cells(st, s, ny):
    """入口の (半幅のセル数, 高さのセル数)。building と同じ"""
    door_h = 1 if s >= 2 else 2
    if st in ("factory", "warehouse"):
        door_h = min(2, ny - 2)
    return (1 if st != "warehouse" else 3), door_h


def realize(b, site, pl):
    """建物 b を建てる：(ボクセル, 原点（世界）, 回転, セルの大きさ, 名前)。水の中・急すぎる坂なら None"""
    V, s, name = building(b)
    pp = place(b, site, pl)
    if pp is None:
        return None
    right, up, front, top, low = pp["right"], pp["up"], pp["front"], pp["top"], pp["low"]
    # 土台：足もとの外周の下を、坂の低い所まで埋める（中は空ける）
    depth = int(np.ceil((top - low) / s)) + 1
    cells = {v[0] for v in V}
    xs = [c[0] for c in cells]
    zs = [c[2] for c in cells]
    xa, xb, za, zb = min(xs), max(xs), min(zs), max(zs)
    found = []
    for i in range(xa, xb + 1):
        for k in range(za, zb + 1):
            if i in (xa, xb) or k in (za, zb):
                found += [((i, -j, k), "concrete", None) for j in range(1, depth + 1)]
    V = buildkit.anchored(found + list(V), 3)
    rot = np.stack([right, up, front], axis=1)
    foot = pp["foot"]
    org = foot - right * (0.5 * s) - front * (0.5 * s)
    return V, org, rot, s, name


# ---------------------------------------------------------------------------
# 線路の区間（複線。セル 0.5 m）
# ---------------------------------------------------------------------------
SEG_S = 0.5
SEG_W = 18                 # 幅 9 m
RAIL_X = (3, 6, 11, 14)    # レールのセル（真ん中から ±2.0 m の線路の左右 ±0.75 m。軌間 1.5 m。A-55）
RAIL_TOP = 1.5             # 区間の原点からレールの上面まで（m）


# トンネル（A-24）：くり抜きの中心はレールの上面から BORE_UP 上・半径 BORE_R（transit.py と同じ）。
# 内張りはその内側の環、出入口は環の外側の壁
TUN_IN = 4.55                         # 出入口の壁の穴の半径（m）
PORTAL_R = 8.5                        # 出入口の壁の大きさ（m）


RAIL = {"def": "rail", "dir": 4}        # レールのブロック（区間の前の向き。車輪はこの上を優先して通る。A-55）
SHELF_BRACKET = 6                       # 張り出した線路：谷側の斜めの支えの間隔（セル）
SHELF_WALL_MAX = 16                     # 山側の擁壁の高さの上限（セル）
SHELF_DROP_MAX = 24                     # 谷側の支えの長さの上限（セル）


def segment(n_len, pier_depth=0.0, ballast="rock", kind="ground", portal=(False, False), shelf=None):
    """長さ n_len セルの区間。pier_depth > 0 なら始まりに橋脚（m）。
    kind：ground（地面）・viaduct（高架：欄干）・bridge（橋：鉄の欄干と桁・太い橋脚）・cut（切り通し）・tunnel（掘ったまま）・
    shelf（斜面に張り出した線路。A-54）。shelf = (谷側 +1 右・-1 左, 谷側の床の縁から地面まで m, 山側の擁壁の高さ m)。
    portal：(始まり, 終わり) にトンネルの出入口の壁を付けるか（A-24）。
    レールはレールのブロック（車輪が乗る。枕木は作らない。A-55）"""
    from .transit import BORE_UP
    V = {}
    for i in range(n_len):
        for x in range(SEG_W):
            V[(x, 0, i)] = ballast
        for x in RAIL_X:
            V[(x, 2, i)] = "rail"
    if kind == "shelf" and shelf is not None:
        down, drop, wall = shelf
        xe, xw = (SEG_W - 1, 0) if down > 0 else (0, SEG_W - 1)
        inward = -1 if down > 0 else 1
        nw = min(int(np.ceil(max(wall, 0.0) / SEG_S)), SHELF_WALL_MAX)
        nd = min(int(np.ceil(max(drop, 0.0) / SEG_S)), SHELF_DROP_MAX)
        for i in range(n_len):
            for y in (1, 2):
                V[(xe, y, i)] = "concrete"              # 谷側の欄干
            for y in range(1, nw + 1):
                V[(xw, y, i)] = "concrete"              # 山側の擁壁
            V[(xe, -1, i)] = "concrete"                 # 張り出した床の縁の梁
            if i % SHELF_BRACKET < 2:
                # 斜めの支え：床の谷側の縁から、下へ・山側へ斜めに斜面まで
                for j in range(nd):
                    V[(xe + inward * j, -1 - j, i)] = "concrete"
                    V[(xe + inward * (j + 1), -1 - j, i)] = "concrete"
    if kind in ("viaduct", "bridge"):
        rail = "steel" if kind == "bridge" else "concrete"
        for i in range(n_len):
            for x in (0, SEG_W - 1):
                for y in (1, 2, 3) if kind == "bridge" else (1, 2):
                    V[(x, y, i)] = rail
            if kind == "bridge":
                for x in (0, 1, SEG_W - 2, SEG_W - 1):
                    V[(x, -1, i)] = "steel"            # 箱桁の縁
    if kind == "tunnel":
        # 中は掘ったまま（内張りはブロックが多くて重いので作らない。A-25）。出入口の壁だけ
        yc = RAIL_TOP + BORE_UP
        for end, on in zip((0, n_len - 1), portal):
            if not on:
                continue
            for x in range(-int(PORTAL_R / SEG_S) + SEG_W // 2, int(PORTAL_R / SEG_S) + SEG_W // 2):
                for y in range(0, int((yc + PORTAL_R) / SEG_S)):
                    xm = (x + 0.5) * SEG_S - SEG_W * SEG_S / 2
                    ym = (y + 0.5) * SEG_S
                    if np.hypot(xm, ym - yc) >= TUN_IN and (ym >= 0.5 or abs(xm) > SEG_W * SEG_S / 2):
                        V[(x, y, end)] = "concrete"
    if pier_depth > 0.5:
        n = int(np.ceil(pier_depth / SEG_S))
        xs = range(5, 13) if kind == "bridge" else range(6, 12)
        for j in range(1, n + 1):
            for x in xs:
                for i in range(0, 3):
                    V[(x, -j, i)] = "concrete"
    return [(c, "steel", dict(RAIL)) if m == "rail" else (c, m, None) for c, m in V.items()]


def segment_place(P0, P1, U0):
    """世界の点 P0 → P1（真ん中・レールの上面）の区間の (原点, 回転, 長さのセル数)"""
    from .plan import unit
    fwd = unit(P1 - P0)
    up = unit(U0 - fwd * (U0 @ fwd))
    right = np.cross(up, fwd)
    n = int(np.ceil(np.linalg.norm(P1 - P0) / SEG_S)) + 1
    org = P0 - up * RAIL_TOP - right * (SEG_W * SEG_S / 2)
    return org, np.stack([right, up, fwd], axis=1), n


# ---------------------------------------------------------------------------
# 駅（線路の両側のホームと屋根。セル 1 m）
# ---------------------------------------------------------------------------
STATION_LEN = 120


def station(enclosed=False):
    """ホームの上面がレールの上面より 1 m 上（車両の床の高さ）。
    enclosed：都心の駅ビル（ホームを壁と屋根で囲み、真ん中の上に何階もの駅ビル。両端は電車が通れるように開ける）"""
    k = buildkit.Kit()
    L = STATION_LEN
    for side in (-1, 1):
        xa, xb = (4, 8) if side > 0 else (-8, -4)
        edge = xa if side > 0 else xb
        k.fill(xa, 0, 0, xb, 0, L - 1, "concrete")                        # ホーム
        k.paint("hull_yellow", edge, 0, 0, edge, 0, L - 1)                 # 点字ブロックの線
        x = (xb - 1) if side > 0 else (xa + 1)
        for z in range(4, L, 12):
            k.fill(x, 1, z, x, 4, z, "steel")                                 # 柱
        k.fill(xa, 5, 0, xb, 5, L - 1, "hull_dark")                           # 屋根
    # 線路の上をまたぐ通路
    m = L // 2
    k.fill(-8, 7, m - 2, 8, 7, m + 2, "concrete")
    k.fill(-8, 8, m - 2, 8, 8, m - 2, "glass")
    k.fill(-8, 8, m + 2, 8, 8, m + 2, "glass")
    for x in (-7, 7):
        k.fill(x, 1, m + 3, x, 6, m + 3, "steel")
    if enclosed:
        _station_building(k, L, m)
    V = [v for v in k.voxels() if v[0] not in (SIGN_CELLS[1], SIGN_CELLS[-1])]
    for side, cell in SIGN_CELLS.items():
        V.append((cell, "steel", {"def": "computer", "dir": 1 if side > 0 else 0, "name": "発車案内"}))
    return V


# 発車案内：ホームの上（線路の側を向く）。右（+x）のホームは線路 0（s が増える向き）、左は線路 1
SIGN_CELLS = {1: (5, 3, STATION_LEN // 2 + 6), -1: (-5, 3, STATION_LEN // 2 + 6)}


STATION_TOWER = (25, 26)    # 駅ビルの上の階：真ん中から前後の長さ・高さ（m）


def _station_building(k, L, m):
    """駅ビル：ホームの外側の壁（入口つき）・屋根・真ん中の上の何階もの建物"""
    W, H = 9, 10
    for x in (-W, W):
        k.fill(x, 0, 0, x, H - 1, L - 1, "concrete")
        k.paint("glass", x, 4, 2, x, 7, L - 3)                          # 窓の帯
        for zc in (20, m, L - 21):                                      # 入口（ホームの高さ）
            k.door(x, 1, zc - 3, x, 3, zc + 3)
            k.paint("hull_yellow", x, 4, zc - 3, x, 4, zc + 3)          # 入口の上の帯
    k.fill(-W, H, 0, W, H, L - 1, "hull_dark")                          # 屋根
    hz, th = STATION_TOWER
    z0, z1 = max(m - hz, 1), min(m + hz, L - 2)
    k.shell(-W, H + 1, z0, W, H + th, z1, "hull_cream", "concrete", "hull_dark")
    for y in range(H + 2, H + th, 2):
        k.paint("glass", -W, y, z0 + 1, -W, y, z1 - 1)
        k.paint("glass", W, y, z0 + 1, W, y, z1 - 1)
        k.paint("glass", -W + 1, y, z0, W - 1, y, z0)
        k.paint("glass", -W + 1, y, z1, W - 1, y, z1)
    k.paint("hull_teal", -W, H + th - 2, z0, W, H + th - 2, z1)         # 屋上の下の色の帯（駅の目印）


def station_place(P, U, T):
    """駅の真ん中の点 P（線路の真ん中・レールの上面）・上 U・線路の向き T → (原点, 回転)。セル (0,0,0) の下面がレールの上面"""
    from .plan import unit
    up = unit(U - T * (U @ T))
    right = np.cross(up, T)
    org = P - T * (STATION_LEN / 2) - right * 0.5 + up * 0.0
    return org, np.stack([right, up, T], axis=1)


# ---------------------------------------------------------------------------
# 電車の車両（セル 0.5 m。長さ 19 m・幅 3 m・高さ 4 m）
# ---------------------------------------------------------------------------
CAR_S = 0.5
CAR_N = (6, 9, 38)          # 幅・高さ（車輪の段を含む）・長さのセル数
CAR_LEN = CAR_N[2] * CAR_S
CAR_SIGNS = {0: (0, CAR_N[1] - 3, CAR_N[2] // 2), 1: (CAR_N[0] - 1, CAR_N[1] - 3, CAR_N[2] // 2 + 1)}   # 向き → セル
CAR_GAP = 1.0
GAP_N = int(round(CAR_GAP / CAR_S))         # 車両の間のセルの数（連結器：トルク 0 のヒンジと受け。A-55）
CAR_STRIDE = CAR_N[2] + GAP_N               # 車両ごとのセルのずれ（前へ）
WHEEL_X = (1, 4)                            # 車輪のセル（軌間 1.5 m：車両の真ん中から ±0.75 m）
AXLE_Z = (3, CAR_N[2] - 4)                   # 車軸（車両の前後に 1 本ずつ。軽くするため）
COUPLER_X = 2
BATTERY_CELL = (2, 1, CAR_N[2] // 2)        # 床の中
WHEEL_LIFT = 0.25                           # 車輪の真ん中はセルの真ん中：レールの上面から車輪の半径（0.5 m）上になるように浮かせる


def car(color, lead=False, tail=False):
    """車両。y=0 は車輪の段、床が y=1。車輪はローターの先（駆動輪。A-55）：
    車軸ごとに、真ん中の 2 つのローター（外向き）の先に車輪"""
    nx, ny, nz = CAR_N
    V = {}
    doors = set()
    for zc in (8, nz - 10):
        for dz in range(2):
            doors.add(zc + dz)
    for z in range(nz):
        for x in range(nx):
            V[(x, 1, z)] = "steel"                      # 床
            V[(x, ny - 1, z)] = "hull_white"            # 屋根
        for y in range(2, ny - 1):
            for x in (0, nx - 1):
                if z in doors and y < ny - 2:
                    continue                            # 扉（あいている）
                if 4 <= y <= 5:
                    m = "glass"
                elif y <= 3:
                    m = color
                else:
                    m = "hull_white"
                V[(x, y, z)] = m
    for z in (0, nz - 1):
        for x in range(1, nx - 1):
            for y in range(2, ny - 1):
                front = (z == 0 and tail) or (z == nz - 1 and lead)
                V[(x, y, z)] = "glass" if (front and 4 <= y <= 6) else ("aluminum" if 1 < x < nx - 2 or y > 3 else color)
    # 座席（壁ぎわ。座れる）と車内の案内（コンピューターの表示。A-25）
    for cell in CAR_SIGNS.values():
        V.pop(cell, None)
    out = [(c, m, None) for c, m in V.items()]
    for d, cell in CAR_SIGNS.items():
        out.append((cell, "steel", {"def": "computer", "dir": d, "name": "車内の案内"}))
    for z in range(12, nz - 12, 3):
        for x, d in ((1, 0), (nx - 2, 1)):
            out = [v for v in out if v[0] != (x, 2, z)]
            out.append(((x, 2, z), "steel", {"def": "seat", "dir": 4}))
    # 台車：車軸ごとに 2 つのローター（左は -x、右は +x 向き）と、その先の車輪（大きな円盤。レールの上を走る）
    a, b = WHEEL_X
    holes = {(x, 1, z) for x in WHEEL_X for z in AXLE_Z}       # 車輪の上の床は空ける（車輪が車体とつながらないように）
    out = [v for v in out if v[0] not in holes]
    # 床の中のバッテリー（ローターを回す電気。走っている間は大都市圏の MOD が満たしておく：架線の代わり）
    out = [v for v in out if v[0] != BATTERY_CELL]
    out.append((BATTERY_CELL, "steel", {"def": "battery", "dir": 2, "name": "電車のバッテリー"}))
    for z in AXLE_Z:
        out.append(((a + 1, 0, z), "steel", {"def": "actuator", "dir": 1}))
        out.append(((b - 1, 0, z), "steel", {"def": "actuator", "dir": 0}))
        out.append(((a, 0, z), "steel", {"def": "wheel", "dir": 1}))
        out.append(((b, 0, z), "steel", {"def": "wheel", "dir": 0}))
    return out


def train(color, n):
    """n 両の編成（1 つの構築物。A-55）：車両 j はセル z を CAR_STRIDE·j ずらす（0 が後ろ、n-1 が先頭）。
    車両の間は、トルク 0（自由に曲がる）の縦の軸のヒンジと連結器でつなぐ（ヒンジは前の車両、受けは後ろの車両。car_of_z）"""
    out = []
    for j in range(n):
        z0 = j * CAR_STRIDE
        for c, m, d in car(color, lead=(j == n - 1), tail=(j == 0)):
            out.append(((c[0], c[1], c[2] + z0), m, d))
        if j < n - 1:
            ze = z0 + CAR_N[2]
            out.append(((COUPLER_X, 1, ze), "steel", {"def": "hinge", "dir": 4, "name": "連結器",
                                                      "state": {"hinge": 0, "torque": 0.0}}))
            for k in range(1, GAP_N):
                out.append(((COUPLER_X, 1, ze + k), "steel", None))
    return out


def car_of_z(z, n):
    """編成のセル z が何両目の物か（ヒンジは前の車両、その先の受けは後ろの車両）"""
    return min(n - 1, max(0, (int(z) + GAP_N - 1) // CAR_STRIDE))


def car_origin_local(j=0):
    """編成の原点（セル (0,0,0) の角）の、車両 j の真ん中・レールの上面からのずれ（右・上・前）"""
    nx, _, nz = CAR_N
    return np.array([-nx * CAR_S / 2, WHEEL_LIFT, -(j * CAR_STRIDE + nz / 2) * CAR_S])


# ---------------------------------------------------------------------------
# 港の桟橋とフェリー（A-24。セル 1 m）
# ---------------------------------------------------------------------------
PORT_S = 1.0
PIER_W = 6
PIER_TOP = 1.6              # 桟橋の床の上面：海面から（m）


def pier(n_len, depths):
    """桟橋：幅 PIER_W・長さ n_len セル。原点（セル (0,0,0) の角）は岸の真ん中の左、床の上面が y=1。
    depths：杭の所（6 m ごと）の、床から海底までの深さ（m）。先に待合所の屋根、先端に係船柱"""
    V = {}
    for z in range(n_len):
        for x in range(PIER_W):
            V[(x, 0, z)] = "wood"
        if z % 2 == 0:
            for x in (0, PIER_W - 1):
                V[(x, 1, z)] = "steel"                  # 手すり
    for k, d in enumerate(depths):
        z = min(k * 6, n_len - 1)
        for x in (0, PIER_W - 1):
            for y in range(1, int(np.ceil(d)) + 1):
                V[(x, -y, z)] = "concrete"              # 杭
    # 待合所（岸の近く）：柱と屋根
    for z in range(2, 10):
        for x in range(PIER_W):
            V[(x, 4, z)] = "hull_white"
    for z in (2, 9):
        for x in (0, PIER_W - 1):
            for y in (1, 2, 3):
                V[(x, y, z)] = "steel"
    # 先端の係船柱
    for x in (1, PIER_W - 2):
        V[(x, 1, n_len - 1)] = "hull_black"
    out = [(c, m, None) for c, m in V.items()]
    for z in (4, 7):
        out = [v for v in out if v[0] != (1, 1, z)]
        out.append(((1, 1, z), "wood", {"def": "seat", "dir": 0}))
    return out


def pier_place(P_land, U, out_dir):
    """桟橋の (原点, 回転)：P_land は岸の海面の点（世界）、out_dir は沖の向き"""
    from .plan import unit
    up = unit(U)
    fwd = unit(out_dir - up * (out_dir @ up))
    right = np.cross(up, fwd)
    org = P_land + up * (PIER_TOP - PORT_S) - right * (PIER_W * PORT_S / 2)
    return org, np.stack([right, up, fwd], axis=1)


FERRY_N = (10, 7, 32)       # 幅・高さ・長さのセル数
FERRY_LEN = FERRY_N[2] * PORT_S


def ferry():
    """フェリー（船体・甲板・客室）。甲板の上面が y=3（海面から PIER_TOP）"""
    nx, ny, nz = FERRY_N
    V = {}
    for z in range(nz):
        bow = max(0, z - (nz - 6))                     # 舳先は細く
        x0, x1 = bow // 2, nx - 1 - bow // 2
        for x in range(x0 + 1, x1):
            V[(x, 0, z)] = "hull_black"                # 船底
        for y in (0, 1):
            V[(x0, y, z)] = "hull_red" if y == 1 else "hull_black"
            V[(x1, y, z)] = "hull_red" if y == 1 else "hull_black"
        for x in range(x0, x1 + 1):
            V[(x, 2, z)] = "wood"                      # 甲板
        if z % 2 == 0 and z > 1:
            V[(x0, 3, z)] = "steel"
            V[(x1, 3, z)] = "steel"                    # 手すり（船尾はあけて乗り降りする）
    for z in range(0, 2):
        V[(0, 1, z)] = "hull_red"
        V[(nx - 1, 1, z)] = "hull_red"
    # 客室（真ん中）：ガラスの窓・白い屋根・両側に入口
    for z in range(10, 20):
        for x in range(2, nx - 2):
            V[(x, 6, z)] = "hull_white"
        for y in (3, 4, 5):
            for x in (2, nx - 3):
                if z in (14, 15) and y < 5:
                    continue
                V[(x, y, z)] = "glass" if y == 4 else "hull_white"
        if z in (10, 19):
            for x in range(3, nx - 3):
                for y in (3, 4, 5):
                    V[(x, y, z)] = "glass" if y == 4 else "hull_white"
    out = [(c, m, None) for c, m in V.items()]
    for z in (12, 17):
        for x in (3, nx - 4):
            out.append(((x, 3, z), "steel", {"def": "seat", "dir": 4}))
    return out


def ferry_origin_local():
    """フェリーの原点（セル (0,0,0) の角）の、船の真ん中・海面からのずれ（右・上・前）"""
    nx, _, nz = FERRY_N
    return np.array([-nx * PORT_S / 2, PIER_TOP - 3 * PORT_S, -nz * PORT_S / 2])


# ---------------------------------------------------------------------------
# 地下駅の階段（A-25。セル 0.5 m）
# ---------------------------------------------------------------------------
STAIR_S = 0.5


def stair(run, legs=()):
    """ホームの外の縁から地上までの階段（長さ run m。1 m 進むと 0.5 m 上がる）。原点はホームの上面の 1 段下、幅の真ん中の左。
    legs：柱 [(セル j, 段の下から下へのセルの数)]（高架の駅から下りる階段。A-45）"""
    from .transit import STAIR_W
    W = int(round(STAIR_W / STAIR_S))
    n = int(np.ceil(run / STAIR_S)) + 2
    V = {}
    for j in range(n):
        y = j // 2
        for x in range(W):
            V[(x, y, j)] = "concrete"
            if y > 0:
                V[(x, y - 1, j)] = "concrete"
        if j % 2 == 0:
            for x in (0, W - 1):
                V[(x, y + 2, j)] = "steel"          # 手すり
    for j, k in legs:
        y0 = j // 2 - 2
        for y in range(y0 - k, y0 + 1):
            for x in (W // 2 - 1, W // 2):
                for z in (j, j + 1):
                    V.setdefault((x, y, z), "concrete")
    return [(c, m, None) for c, m in V.items()]


def stair_place(p, u, out_dir):
    """階段の (原点, 回転)：p はホームの外の縁（世界・ホームの上面）、out_dir は外向き"""
    from .plan import unit
    from .transit import STAIR_W
    up = unit(u)
    fwd = unit(out_dir - up * (out_dir @ up))
    right = np.cross(up, fwd)
    org = p - up * STAIR_S - right * (STAIR_W / 2)
    return org, np.stack([right, up, fwd], axis=1)
