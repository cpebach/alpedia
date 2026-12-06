"""レールと車輪（本体の機能。MOD ではない）。

- 線路（Track）：惑星ローカルの点の並び（レールの上面）。長さ s で位置・向きを引ける。
  プレイヤーが置いたレールのブロック（機器 "rail"）からも作るし、MOD（大都市圏など）が add_track で足すこともできる。
- 車輪（機器 "wheel"）は大きな円盤。物理で地面・レールの上を転がる（RailAddon の説明。A-53）。
  ローターの出力面の先に付けると駆動輪。レールの上ではレールに沿って走る（端と端がつながっている線路へは乗り継ぐ）。
- ローターの無い車輪のモーターの駆動には電気を使う（構築物のバッテリーから。力 × 速さ）。
"""
import math

import numpy as np

from main import log
from main.hooks import Addon

L = log.get("rail")

WHEEL_R = 1.0           # 車輪の円盤の半径（ブロック。A-53）
K_N, C_N = (2 * np.pi * 3.0) ** 2, 2 * 0.7 * (2 * np.pi * 3.0)     # 地面・レールが支えるばね・減衰（1 kg あたり。3 Hz）
MU_GROUND, MU_RAIL = 0.9, 0.35                                    # すべりの摩擦（地面・レール）
TAU = 0.06              # すべりを止める速さ（秒）
K_RAIL, C_RAIL = (2 * np.pi * 4.0) ** 2, 2 * 0.8 * (2 * np.pi * 4.0)  # レールの真上へ引き寄せる（フランジ。4 Hz）
K_ALIGN, C_ALIGN = (2 * np.pi * 2.0) ** 2, 6.0                     # 車軸をレールと直角にそろえる
RAIL_CATCH_UP = 0.6     # 車輪の下がレールの上面からこの高さ（m）までならレールに乗る
RAIL_CATCH_SIDE = 0.45  # 横のずれ（m）
BUF, K_BUF, C_BUF = 0.3, 400.0, 45.0                              # 車止め（端から m・ばね・減衰）
ROLL = 0.003            # 転がり抵抗（重さ × 重力 × これ）
BRAKE_A = 3.0           # 何も押さずに走っているときのブレーキ（m/s²）
HOLD_V = 0.4            # 何も押していないとき、これより遅ければ止める（m/s）
LINK = 1.2              # 端と端がこれより近い線路は、つながっているとみなす（m）
SCAN = 0.5              # 乗れる構築物・レールのブロックを調べる間隔（秒）
SPREAD_MAX = 512        # 剛体の部分へ力を配る頂点の数の上限（A-55）


def _cx(a, b):
    """3 次元の外積（1 組。np.cross より速い）"""
    return np.array([a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]])


def _unit(v):
    if getattr(v, "ndim", 0) == 1 and len(v) == 3:
        return v / max(math.sqrt(float(v @ v)), 1e-12)
    n = np.linalg.norm(v, axis=-1, keepdims=True)
    return v / np.maximum(n, 1e-12)


class Track:
    """線路 1 本。pts：惑星ローカルのレールの上面の点 (n,3)、ups：上向き（無ければ惑星の中心から外向き）"""

    def __init__(self, key, planet, pts, ups=None, name=""):
        P = np.asarray(pts, float)
        if len(P) < 2:
            raise ValueError("線路には 2 点以上が要ります")
        self.key = key
        self.planet = planet
        self.name = name
        self.P = P
        self.U = _unit(np.asarray(ups, float) if ups is not None else P)
        seg = np.linalg.norm(np.diff(P, axis=0), axis=1)
        self.S = np.concatenate([[0.0], np.cumsum(seg)])
        self.length = float(self.S[-1])
        self.T = _unit(np.diff(P, axis=0))          # 区間ごとの向き

    def _seg(self, s):
        s = float(np.clip(s, 0.0, self.length))
        i = int(np.clip(np.searchsorted(self.S, s, side="right") - 1, 0, len(self.P) - 2))
        L_ = max(self.S[i + 1] - self.S[i], 1e-9)
        return i, (s - self.S[i]) / L_

    def at(self, s):
        """長さ s の所の (点, 向き, 上向き)（惑星ローカル）"""
        i, f = self._seg(s)
        p = self.P[i] * (1 - f) + self.P[i + 1] * f
        u = self.U[i] * (1 - f) + self.U[i + 1] * f
        # 向き：区間のつなぎ目の近く（前後 3 m）はなめらかに
        t = self.T[i]
        L_ = self.S[i + 1] - self.S[i]
        d0, d1 = f * L_, (1 - f) * L_
        if d0 < 3.0 and i > 0:
            k = 0.5 + 0.5 * d0 / 3.0
            t = _unit(self.T[i - 1] * (1 - k) + t * k)
        elif d1 < 3.0 and i < len(self.T) - 1:
            k = 0.5 + 0.5 * d1 / 3.0
            t = _unit(self.T[i + 1] * (1 - k) + t * k)
        u = _unit(u - t * (u @ t))
        return p, t, u

    def frame(self, s):
        """長さ s の所の (向き R（列が 右・上・前）, 点（世界）, 向き t（世界）)"""
        p, t, u = self.at(s)
        r = _unit(np.cross(u, t))
        R = np.stack([r, u, t], axis=1)
        return R, np.asarray(self.planet.center, float) + p, t

    def nearest(self, q):
        """世界の点 q にいちばん近い所の (s, 上へのずれ, 横のずれ)"""
        ql = np.asarray(q, float) - np.asarray(self.planet.center, float)
        A, B = self.P[:-1], self.P[1:]
        AB = B - A
        t = np.clip(np.einsum("ij,ij->i", ql - A, AB) / np.maximum(np.einsum("ij,ij->i", AB, AB), 1e-12), 0.0, 1.0)
        C = A + AB * t[:, None]
        d = np.linalg.norm(ql - C, axis=1)
        i = int(np.argmin(d))
        s = float(self.S[i] + t[i] * (self.S[i + 1] - self.S[i]))
        _, tt, u = self.at(s)
        off = ql - C[i]
        up = float(off @ u)
        side = float(np.linalg.norm(off - u * up - tt * (off @ tt)))
        return s, up, side

    def ends(self):
        c = np.asarray(self.planet.center, float)
        return c + self.P[0], c + self.P[-1]


def tracks_from_voxels(c, reg, planet, rail_ids):
    """構築物 c のレールのブロック（番号 rail_ids）→ 線路の点の並び（世界）のリスト。

    隣り合うレール（26 近傍）は、どちらかのレールの向きの軸に沿ってずれていればつながる（曲がり角・段もつながる）。
    枝分かれ（3 本以上）の所で切る。"""
    cells = [tuple(int(v) for v in c.cells[i]) for i in rail_ids]
    if not cells:
        return []
    cen = np.asarray(c.voxel_centers(), float)[rail_ids]
    fr = np.asarray(c.voxel_frames(), float)[rail_ids]
    s = float(c.size)
    axis = [int(c.devs[i].get("dir", 0)) // 2 for i in rail_ids]
    at = {cell: k for k, cell in enumerate(cells)}
    nb = [[] for _ in cells]
    for k, cell in enumerate(cells):
        for dx in (-1, 0, 1):
            for dy in (-1, 0, 1):
                for dz in (-1, 0, 1):
                    if dx == dy == dz == 0:
                        continue
                    j = at.get((cell[0] + dx, cell[1] + dy, cell[2] + dz))
                    if j is None or j <= k:
                        continue
                    dd = (dx, dy, dz)
                    if dd[axis[k]] != 0 or dd[axis[j]] != 0:
                        # 同じ軸の真横に並んだ 2 本（複線）はつながない
                        if sum(abs(v) for v in dd) > 1 and dd[axis[k]] == 0 and dd[axis[j]] == 0:
                            continue
                        nb[k].append(j)
                        nb[j].append(k)
    pc = np.asarray(planet.center, float)

    def top(k):
        return cen[k] + _unit(cen[k] - pc) * (s / 2)

    seen_e = set()
    out = []

    def walk(a, b):
        path = [a, b]
        seen_e.add((min(a, b), max(a, b)))
        while len(nb[path[-1]]) == 2:
            nxt = [x for x in nb[path[-1]] if x != path[-2]][0]
            e = (min(path[-1], nxt), max(path[-1], nxt))
            if e in seen_e:
                break
            seen_e.add(e)
            path.append(nxt)
        return path

    starts = [k for k in range(len(cells)) if len(nb[k]) != 2] + list(range(len(cells)))
    for a in starts:
        for b in nb[a]:
            if (min(a, b), max(a, b)) in seen_e:
                continue
            path = walk(a, b)
            pts = [top(k) for k in path]
            # 端のブロックの外側の面まで延ばす
            d0 = _unit(pts[0] - pts[1])
            d1 = _unit(pts[-1] - pts[-2])
            pts = [pts[0] + d0 * (s / 2)] + pts + [pts[-1] + d1 * (s / 2)]
            out.append(np.array(pts))
    for k in range(len(cells)):
        if not nb[k]:
            a = fr[k][axis[k]]
            p = top(k)
            out.append(np.array([p - a * (s / 2), p + a * (s / 2)]))
    return out


class RailAddon(Addon):
    """車輪の物理（A-53）：車輪のブロックは大きな円盤（半径 WHEEL_R ブロック）。毎ティック、車輪ごとに地面かレールとの
    当たりを調べ、支える力（ばね）・前後の力（駆動・ブレーキ・転がり）・横すべりを止める力を、車輪のブロックにかける。
    - ローターの出力面の先の車輪は駆動輪：ローターが回る速さで回り、地面（レール）との間のすべりで車を押す（トルクの上限まで）。
      座って W/S を押すと、駆動輪のローターを前（操縦席の向き）へ回す。離すとローターが止まり、車輪も止まる（ブレーキ）。
    - ローターの無い車輪は、パラメーター drive の力のモーターつき（座って W/S）か、自由に転がる。
    - レールのブロック（と MOD の線路）の上では、レールを優先して通る：車輪をレールの真上に引き寄せ、車軸をレールと直角に保つ。
      端がつながっていないレールの端では止まる（車止め）。車輪を E で触ると、レールに乗らない／また乗る。"""
    name = "rail"

    def __init__(self):
        self.world = None
        self.ext = {}            # MOD が足した線路：key → Track
        self.vox = {}            # レールのブロックから作った線路：key → Track
        self._vox_ver = {}       # 構築物 ID → 版（作り直すかどうか）
        self.riding = {}         # レールに乗っている車輪のある構築物 ID → {"key", "s", "v"}（いちばん前の車輪の線路）
        self.t = 0.0
        self._cache = {}         # 構築物 ID → (版, 車輪の情報)
        self._gcache = {}        # 構築物 ID → (版, ボクセルごとの部分の番号)
        self._vcache = {}        # 構築物 ID → (版, 頂点の重さ, 部分 → 頂点の番号)
        self._bxcache = None     # 線路の箱（_near_tracks）
        self._scache = {}        # 線路の組 → 線分をまとめた配列（_on_rails）
        self._links = {}         # (線路の key, 端) → _next の答え（線路を作り直すまで覚えておく）
        self._prev = {}          # (構築物 ID, ローターの番号) → 前のティックの角度（度）
        self._scanned = False
        self._driving = set()    # W/S で回している駆動輪のローター (構築物 ID, 番号)
        self._cruise = {}        # 構築物 ID → (前の向き（世界）, 速さ m/s（符号つき）, 時刻)：MOD が決める走り方（電車。A-55）

    # ------------------------------------------------------------------ 線路
    def add_track(self, key, planet, pts, ups=None, name=""):
        """線路を足す（pts は惑星ローカル）。同じ key は置き換える"""
        tr = Track(key, planet, pts, ups, name)
        self.ext[key] = tr
        self._links.clear()
        self._scache.clear()
        return tr

    def remove_track(self, key):
        self.ext.pop(key, None)
        self._links.clear()
        self._scache.clear()

    def tracks(self):
        return list(self.ext.values()) + list(self.vox.values())

    def track(self, key):
        return self.ext.get(key) or self.vox.get(key)

    def on_load(self, world):
        self.world = world

    def _scan_rails(self, world):
        """レールのブロックのある構築物から線路を作り直す（形が変わった物だけ）"""
        seen = set()
        for cid, c in world.constructs.items():
            try:
                ids = list(c.dev_ids("rail"))
            except Exception:  # noqa: BLE001
                continue
            if not ids:
                continue
            seen.add(cid)
            if self._vox_ver.get(cid) == c.version:
                continue
            self._vox_ver[cid] = c.version
            self._links.clear()
            self._scache.clear()
            for k in [k for k in self.vox if k.startswith(f"v:{cid}:")]:
                del self.vox[k]
            pl = world.nearest_planet(np.asarray(c.voxel_centers(), float)[ids[0]])
            if pl is None:
                continue
            for n, pts in enumerate(tracks_from_voxels(c, world.registry, pl, ids)):
                key = f"v:{cid}:{n}"
                self.vox[key] = Track(key, pl, pts - np.asarray(pl.center, float))
        for cid in [k for k in self._vox_ver if k not in seen]:
            del self._vox_ver[cid]
            self._links.clear()
            self._scache.clear()
            for k in [k for k in self.vox if k.startswith(f"v:{cid}:")]:
                del self.vox[k]

    def _wheels(self, c):
        """車輪の情報 [(番号, 向き dir, ローターの番号か None, ローターの軸の向き dir か None, drive, max_speed, power)]。
        形が変わったときだけ作り直す"""
        e = self._cache.get(c.id)
        if e is not None and e[0] == c.version:
            return e[1]
        try:
            ids = list(c.dev_ids("wheel"))
        except Exception:  # noqa: BLE001
            ids = []
        by_b = {}
        for r in (getattr(c, "rotors", None) or []):
            try:
                by_b[int(r["b"])] = (int(r["a"]), int(r["d"]))
            except Exception:  # noqa: BLE001
                continue
        out = []
        for i in ids:
            p = (c.reg.device(c.devs[i]["def"]) or {}).get("params", {})
            ra = by_b.get(i)
            # ローターの先の車輪の軸はローターの軸（見た目の円盤も同じ）
            wd = ra[1] if ra else int(c.devs[i].get("dir", 4))
            out.append((i, wd, ra[0] if ra else None, ra[1] if ra else None,
                        float(p.get("drive", 30000.0)), float(p.get("max_speed", 30.0)), float(p.get("power", 120000.0))))
        self._cache[c.id] = (c.version, out)
        return out

    # ------------------------------------------------------------------ 機器
    def interact_device(self, world, c, i, d, dd):
        t = (dd or {}).get("type")
        if t == "rail":
            for k, tr in self.vox.items():
                if k.startswith(f"v:{c.id}:"):
                    s, up, side = tr.nearest(np.asarray(c.voxel_centers(), float)[i])
                    if side < 1.0 and abs(up) < 1.0:
                        return f"{d.get('name') or 'レール'}: 線路 {tr.length:.0f} m"
            return f"{d.get('name') or 'レール'}: つながっていません（向きの矢印の方へ並べてください）"
        if t != "wheel":
            return None
        # 構築物の車輪をまとめて切り替える（1 つだけ乗っていても車はレールから外れないので）
        on = bool((d.get("state") or {}).get("off"))
        for j in c.dev_ids("wheel"):
            sj = c.devs[j].setdefault("state", {})
            if on:
                sj.pop("off", None)
            else:
                sj["off"] = True
        try:
            c.wake(True)                                    # 止まって眠っていても、すぐ乗る
        except Exception:  # noqa: BLE001
            pass
        if on:
            return "車輪: レールに乗ります（レールの上ではレールに沿って走る）"
        self.riding.pop(c.id, None)
        return "車輪: レールに乗りません（E でまた乗る）"

    # ------------------------------------------------------------------ 毎ティック
    def before_physics(self, world, dt):
        dt = float(dt)
        self.t += dt
        if self.t >= SCAN or not self._scanned:
            self.t = 0.0
            self._scanned = True
            self._scan_rails(world)
        riding = {}
        for cid, c in list(world.constructs.items()):
            if c.anchored:
                continue
            info = self._wheels(c)
            if not info:
                continue
            try:
                self._step(world, c, info, dt, riding)
            except Exception as e:  # noqa: BLE001
                L.warning(f"車輪の計算に失敗しました（{c.name}）: {e}")
        self.riding = riding
        return set()

    def _seat_input(self, world, c):
        """(座っているか, 前後の入力 -1〜1, 操縦席の前の向き（世界）か None)"""
        if not world.seated_in(c):
            return False, 0.0, None
        keys = set(world.keys_for(c))
        thr = (1.0 if "w" in keys else 0.0) - (1.0 if "s" in keys else 0.0)
        fwd = None
        try:
            seats = list(c.dev_ids("seat"))
        except Exception:  # noqa: BLE001
            seats = []
        if seats:
            i = seats[0]
            d = int(c.devs[i].get("dir", 4))
            fwd = np.asarray(c.voxel_frames(), float)[i][d // 2] * (1 if d % 2 == 0 else -1)
        return True, thr, fwd

    def _step(self, world, c, info, dt, riding):
        seated, thr, sfwd = self._seat_input(world, c)
        cr = self._cruise.get(c.id)
        if cr is not None and abs(world.time - cr[2]) > 1.0:
            self._cruise.pop(c.id, None)                    # 決めてもらえなくなった
            cr = None
        if cr is not None and abs(cr[1]) > 0.05 and getattr(c, "asleep", False):
            c.wake(True)
        busy = any(r is not None and act_busy(c, r) for _, _, r, *_ in info)
        if getattr(c, "asleep", False) and not thr and not busy:
            return                                          # 止まって眠っている（起こさない）
        pos = np.asarray(c.pos, float)
        vel = np.asarray(c.vel, float)
        frames = np.asarray(c.voxel_frames(), float)
        ids = [w[0] for w in info]
        cen = np.stack([pos[8 * i:8 * i + 8].mean(0) for i in ids])
        vw = np.stack([vel[8 * i:8 * i + 8].mean(0) for i in ids])
        pl = world.nearest_planet(cen[0])
        if pl is None:
            return
        R = WHEEL_R * float(c.size)
        g = np.asarray(world.gravity(cen), float)
        up = -_unit(g)
        m_w = max(float(c.total_mass()), 1.0) / len(info)
        # 地面：真ん中と横 2 か所の距離から、面の向きを出す
        ref = np.where(np.abs(up[:, :1]) < 0.9, np.array([[1.0, 0.0, 0.0]]), np.array([[0.0, 0.0, 1.0]]))
        t1 = _unit(np.cross(up, ref))
        t2 = np.cross(up, t1)
        hh = 0.3
        try:
            sd = np.asarray(pl.sdf(np.concatenate([cen, cen + t1 * hh, cen + t2 * hh])), float).reshape(3, len(ids))
        except Exception:  # noqa: BLE001
            sd = np.full((3, len(ids)), 1e9)
        tracks = [] if all((c.devs[i].get("state") or {}).get("off") for i in ids) else self._near_tracks(c, cen)
        rails = self._on_rails(tracks, cen, R)
        groups = self._groups(c)
        loads = {}                                          # 部分 → [(点, 力)] と回す力
        used_j = 0.0
        has_power = None
        for k, (i, wdir, rot, rdir, drive, vmax, power) in enumerate(info):
            ax = _unit(frames[i][wdir // 2])
            st = c.devs[i].get("state") or {}
            # ---- 当たり：レールか地面 ----
            rail = None if st.get("off") else rails[k]
            if rail is not None:
                tr, s, h, side, tt, n, rr = rail
                pen = R - h
                mu = MU_RAIL
            else:
                d0, d1, d2 = sd[0, k], sd[1, k], sd[2, k]
                n = _unit(up[k] - t1[k] * (d1 - d0) / hh - t2[k] * (d2 - d0) / hh)
                pen = R - d0
                mu = MU_GROUND
            if rot is not None and cr is not None:
                self._cruise_rotor(c, rot, c.devs[rot].setdefault("state", {}), ax, n, cr[0], cr[1], rdir, frames, R)
            elif rot is not None and seated and sfwd is not None:
                self._drive_rotor(c, rot, c.devs[rot].setdefault("state", {}), thr, ax, n, sfwd, rdir, frames)
            if pen <= 0.0 or pen > 2.5 * R:
                continue
            part = int(groups[rot if rot is not None else i]) if groups is not None else 0
            ld = loads.setdefault(part, [[], np.zeros(3), None])
            F = np.zeros(3)
            vn = float(vw[k] @ n)
            fn = max(m_w * (K_N * pen - C_N * vn), 0.0)
            F += n * fn
            fw = _cx(ax, n)
            if float(fw @ fw) < 1e-12:
                ld[0].append((cen[k], F))
                continue
            fw = _unit(fw)                                  # 前（車軸と面に直角）
            lat = _unit(ax - n * float(ax @ n))             # 横（車軸の向き）
            v_f = float(vw[k] @ fw)
            v_l = float(vw[k] @ lat)
            fmax = mu * fn
            # ---- 前後の力 ----
            if rot is not None:
                rs = c.devs[rot].get("state") or {}
                tq = _torque(rs)
                if tq == 0.0:
                    f_long = -float(np.sign(v_f)) * ROLL * fn       # トルク 0：自由に転がる
                else:
                    w_rot = self._rotor_rate(c, rot, rs, dt)        # rad/s（ローターの軸のまわり）
                    m_ax = frames[rot][rdir // 2] * (1 if rdir % 2 == 0 else -1)
                    w_w = w_rot * (1.0 if float(m_ax @ ax) >= 0 else -1.0)   # 車輪の軸のまわり
                    slip = v_f - w_w * R                            # 接地点のすべり（ω×(-Rn) = -ωR (ax×n)）
                    lim = fmax if not np.isfinite(tq) else min(fmax, tq / R)
                    f_long = float(np.clip(-slip * m_w / TAU, -lim, lim))
            else:
                f_long = -float(np.sign(v_f)) * ROLL * fn
                if thr and sfwd is not None:
                    if has_power is None:
                        has_power = self._has_power(c)
                    if has_power:
                        sg = 1.0 if float(fw @ sfwd) >= 0 else -1.0
                        f = thr * sg * drive
                        if abs(v_f) > 0.5 and f * v_f > 0:
                            f = float(np.sign(f)) * min(abs(f), power / abs(v_f))
                        if abs(v_f) >= vmax and f * v_f > 0:
                            f = 0.0
                        f = float(np.clip(f, -fmax, fmax))
                        f_long += f
                        used_j += abs(f * v_f) * dt + 50.0 * dt / len(info)
                elif not thr and (not seated or abs(v_f) < HOLD_V):
                    # 止める（降りている・何も押さずにゆっくり）：止まっている車は坂でも動かない
                    f_long = float(np.clip(-v_f * m_w / TAU - float(g[k] @ fw) * m_w, -fmax, fmax))
                elif not thr:
                    # 何も押さずに走っている：ゆっくりブレーキ（BRAKE_A m/s² まで）
                    lim = min(fmax, BRAKE_A * m_w)
                    f_long = float(np.clip(-v_f * m_w / TAU, -lim, lim))
            F += fw * f_long
            # ---- 横 ----
            if rail is not None:
                # レールに引き寄せる（フランジ）・車軸をレールと直角に・つながっていない端の車止め
                F += rr * (-K_RAIL * side - C_RAIL * float(vw[k] @ rr)) * m_w
                tgt = rr * (1.0 if float(ax @ rr) >= 0 else -1.0)
                ld[1] += _cx(ax, tgt) * (K_ALIGN * m_w * R * R)
                ld[2] = ax
                F += tt * self._buffer(tr, s, float(vw[k] @ tt)) * m_w
                if c.id not in riding or k == 0:
                    riding[c.id] = {"key": tr.key, "s": s, "v": float(vw[k] @ tt)}
            else:
                F += lat * float(np.clip(-v_l * m_w / TAU, -fmax, fmax))
            ld[0].append((cen[k], F))
        if used_j > 0.0:
            self._use_power(c, used_j)
        if loads:
            self._apply(c, pos, vel, groups, loads)

    def _groups(self, c):
        """ボクセルごとの部分の番号（アクチュエーターで分かれる）か None（1 つ）"""
        if not getattr(c, "rotors", None):
            return None
        e = self._gcache.get(c.id)
        if e is not None and e[0] == c.version:
            return e[1]
        try:
            g = np.asarray(c._art_groups(), int)
        except Exception:  # noqa: BLE001
            g = None
        self._gcache[c.id] = (c.version, g)
        return g

    def _apply(self, c, pos, vel, groups, loads):
        """部分ごとに、点にかかる力と回す力を、その部分の頂点へ剛体と同じように分けてかける（推進機と同じ。A-53）。
        車軸をそろえる回す力には、その部分の回り（車輪の軸のまわり以外）を止める減衰も入れる"""
        e = self._vcache.get(c.id)
        if e is None or e[0] != c.version or e[3] != getattr(c, "mode", ""):
            e = self._vcache[c.id] = (c.version, np.asarray(c.mass, float).reshape(-1), {}, getattr(c, "mode", ""))
        mass, parts = e[1], e[2]
        f0 = c.force
        force = f0.reshape(-1, 3) if isinstance(f0, np.ndarray) and f0.dtype == np.float64 else np.asarray(f0, float).copy().reshape(-1, 3)
        nvox = len(pos) // 8
        for part, (pts, tau_al, axle) in loads.items():
            vs = parts.get(part)
            if vs is None:
                if groups is None:
                    vs = np.arange(len(pos))
                else:
                    vox = np.nonzero(groups[:nvox] == part)[0]
                    vs = (vox[:, None] * 8 + np.arange(8)[None, :]).reshape(-1)
                if getattr(c, "mode", "") in ("art", "rigid") and len(vs) > SPREAD_MAX:
                    # 剛体の部分は、同じ合力と回す力なら どの頂点に配っても同じ（大きな車体で重かった。A-55）
                    vs = vs[np.linspace(0, len(vs) - 1, SPREAD_MAX).astype(int)]
                parts[part] = vs
            if len(vs) == 0:
                continue
            m = mass[vs]
            M = float(m.sum())
            X = pos[vs]
            com = (X * m[:, None]).sum(0) / M
            r = X - com
            Sm = (r * m[:, None]).T @ r
            I = np.eye(3) * (np.trace(Sm) + 1e-6) - Sm
            Iinv = np.linalg.pinv(I)
            Fs = np.zeros(3)
            tau = np.array(tau_al, float)
            if axle is not None:
                L = (np.cross(r, vel[vs]) * m[:, None]).sum(0)
                w = Iinv @ L
                w = w - axle * float(w @ axle)              # 車輪の軸のまわり（坂の上り下り）は止めない
                tau = tau - I @ w * C_ALIGN                 # 回りの減衰
            for p, F in pts:
                Fs += F
                tau += _cx(np.asarray(p, float) - com, F)
            alpha = Iinv @ tau
            ar = np.empty_like(r)                           # α × r
            ar[:, 0] = alpha[1] * r[:, 2] - alpha[2] * r[:, 1]
            ar[:, 1] = alpha[2] * r[:, 0] - alpha[0] * r[:, 2]
            ar[:, 2] = alpha[0] * r[:, 1] - alpha[1] * r[:, 0]
            force[vs] += m[:, None] * (Fs / M + ar)
        if not np.shares_memory(force, f0):
            c.force = force                                 # 構築物の配列をそのまま変えられないときだけ入れ直す

    # ------------------------------------------------------------------ レール
    def rail_near(self, x, side=1.0, up=1.0):
        """点 x（世界。線路の真ん中・レールの上面）の横 side m・上下 up m の中にレールのブロックの線路があるか（A-55）"""
        x = np.asarray(x, float)
        for tr in self.vox.values():
            bb = getattr(tr, "_bb", None)
            if bb is None:
                P = np.asarray(tr.planet.center, float) + tr.P
                bb = tr._bb = (P.min(0) - 2.0, P.max(0) + 2.0)
            if (x < bb[0]).any() or (x > bb[1]).any():
                continue
            s, h, sd = tr.nearest(x)
            if sd < side and abs(h) < up and -0.2 <= s <= tr.length + 0.2:
                return True
        return False

    @staticmethod
    def _arrays(tr):
        """線路の計算用の配列（惑星ローカル。作ったら覚えておく）"""
        a = getattr(tr, "_arr", None)
        if a is None:
            A = tr.P[:-1]
            AB = np.diff(tr.P, axis=0)
            L2 = np.maximum(np.einsum("ij,ij->i", AB, AB), 1e-12)
            a = tr._arr = (A, AB, L2, tr.P.min(0), tr.P.max(0))
        return a

    def _near_tracks(self, c, cen):
        """車輪のまわり（8 m）に箱が重なる線路（自分のレールは除く）。線路の箱はまとめて覚えておく"""
        trs = self.tracks()
        key = tuple(id(t) for t in trs)
        bx = self._bxcache
        if bx is None or bx[0] != key:
            lo = np.array([self._arrays(t)[3] for t in trs]).reshape(-1, 3)
            hi = np.array([self._arrays(t)[4] for t in trs]).reshape(-1, 3)
            bx = self._bxcache = (key, trs, lo, hi)
        _, trs, lo, hi = bx
        if not trs:
            return []
        C = np.array([t.planet.center for t in trs], float)
        q0 = cen.min(0)[None] - C
        q1 = cen.max(0)[None] - C
        hit = ~((q1 + 8.0 < lo).any(1) | (q0 - 8.0 > hi).any(1))
        mine = f"v:{c.id}:"
        return [trs[i] for i in np.nonzero(hit)[0] if not trs[i].key.startswith(mine)]

    def _stack(self, tracks):
        """線路の線分をまとめた配列（線路の組ごとに覚えておく）"""
        key = tuple(id(t) for t in tracks)
        e = self._scache.get(key)
        if e is not None:
            return e
        if len(self._scache) > 64:
            self._scache.clear()
        cols = [[] for _ in range(9)]
        for j, tr in enumerate(tracks):
            A, AB, L2, _, _ = self._arrays(tr)
            n = len(A)
            for col, v in zip(cols, (A, AB, L2, tr.S[:-1], np.diff(tr.S), tr.T[:n], tr.U[:-1], tr.U[1:], np.full(n, j))):
                col.append(v)
        e = self._scache[key] = tuple(np.concatenate(col) for col in cols)
        return e

    def _on_rails(self, tracks, X, R):
        """車輪の真ん中 X (K,3) ごとの下のレール：(線路, s, レールの上からの高さ, 横のずれ（符号つき）, 前, 上, 右) か None。
        近くの線路の線分をまとめて、全部の車輪を一度に計算する（A-55：電車の車輪がたくさんあると遅かった）。
        当てはまる線分のうち、一番近い物"""
        X = np.asarray(X, float)
        K = len(X)
        if not tracks or K == 0:
            return [None] * K
        A, AB, L2, S0, dS, T, U0, U1, J = self._stack(tracks)
        C = np.array([t.planet.center for t in tracks], float)[J]
        # 車輪ごとに、真ん中が近い線分だけ（車輪と線分の組）
        Mw = A + AB * 0.5 + C
        reach = (np.sqrt(L2) * 0.5 + 3.0) ** 2
        D = X[:, None, :] - Mw[None]
        kk, jj = np.nonzero(np.einsum("kij,kij->ki", D, D) < reach[None])
        best = [None] * K
        if len(kk) == 0:
            return best
        q = X[kk] - C[jj]                                   # 惑星ローカル
        rel = q - A[jj]
        ab = AB[jj]
        t = np.clip(np.einsum("ij,ij->i", rel, ab) / L2[jj], 0.0, 1.0)
        off = rel - ab * t[:, None]
        s = S0[jj] + t * dS[jj]
        Tj = T[jj]
        u = U0[jj] * (1 - t)[:, None] + U1[jj] * t[:, None]
        u = u - Tj * np.einsum("ij,ij->i", u, Tj)[:, None]
        u /= np.maximum(np.linalg.norm(u, axis=1), 1e-12)[:, None]
        h = np.einsum("ij,ij->i", off, u)
        lat = off - u * h[:, None] - Tj * np.einsum("ij,ij->i", off, Tj)[:, None]
        side = np.linalg.norm(lat, axis=1)
        Ln = np.array([t_.length for t_ in tracks], float)[J[jj]]
        ok = ((-0.3 * R < h) & (h < R + RAIL_CATCH_UP) & (side <= RAIL_CATCH_SIDE)
              & (s >= -0.2) & (s <= Ln + 0.2))
        if not ok.any():
            return best
        sc = np.where(ok, np.einsum("ij,ij->i", off, off), np.inf)
        order = np.lexsort((sc, kk))
        first = order[np.r_[True, kk[order][1:] != kk[order][:-1]]]
        for p_ in first:
            if not np.isfinite(sc[p_]):
                continue
            k = int(kk[p_])
            uk, Tk = u[p_], Tj[p_]
            rv = _cx(uk, Tk)
            rv /= max(float(np.sqrt(rv @ rv)), 1e-12)
            best[k] = (tracks[J[jj[p_]]], float(s[p_]), float(h[p_]), float(off[p_] @ rv), Tk, uk, rv)
        return best

    def _on_rail(self, tracks, x, R):
        """車輪の真ん中 x の下のレール（_on_rails の 1 つ分）"""
        return self._on_rails(tracks, np.asarray(x, float)[None], R)[0]

    def _buffer(self, tr, s, v):
        """つながっていない端の車止め：端から BUF m より先へ出ようとすると押し戻す（加速度）"""
        a = 0.0
        # 減衰は両向き（跳ね返らない）
        if s < BUF and self._next(tr, 0) is None:
            a += K_BUF * (BUF - s) - C_BUF * v
        if s > tr.length - BUF and self._next(tr, 1) is None:
            a -= K_BUF * (s - (tr.length - BUF)) + C_BUF * v
        return a

    def _next(self, tr, end):
        """線路 tr の端（0：始まり・1：終わり）につながる線路：(線路, 乗る所の s, 向きが逆か) か None。
        線路が変わるまで覚えておく"""
        key = (tr.key, end, id(tr))
        if key in self._links:
            return self._links[key]
        self._links[key] = r = self._next_find(tr, end)
        return r

    def _next_find(self, tr, end):
        p = tr.ends()[end]
        for o in self.tracks():
            if o is tr:
                continue
            a, b = o.ends()
            if np.linalg.norm(a - p) < LINK:
                return o, 0.0, end == 0
            if np.linalg.norm(b - p) < LINK:
                return o, o.length, end == 1
        return None

    # ------------------------------------------------------------------ ローター
    def _rotor_rate(self, c, rot, rs, dt):
        """ローターの回る速さ（rad/s。前のティックからの角度の変化）"""
        a = float(rs.get("angle", 0.0))
        key = (c.id, rot)
        a0 = self._prev.get(key, a)
        self._prev[key] = a
        return np.radians(a - a0) / max(dt, 1e-6)

    def cruise(self, c, fwd, v, t):
        """MOD が構築物 c の駆動輪で走らせる（電車。A-55）：前の向き fwd（世界）へ速さ v m/s（負なら後ろへ。0 は止める）。
        時刻 t（ワールドの時刻）。1 秒より古い指示は使わない（毎ティック呼ぶ）"""
        self._cruise[c.id] = (np.asarray(fwd, float), float(v), float(t))

    def _cruise_rotor(self, c, rot, rs, ax, n, fwd, v, rdir, frames, R):
        """cruise の指示：駆動輪のローターを、速さ v で fwd へ進む回り方で回し続ける（0 なら止める）"""
        key = (c.id, rot)
        if abs(v) < 0.05:
            if key in self._driving:
                rs["angle_target"] = float(rs.get("angle", 0.0))
                self._driving.discard(key)
            return
        fw = _cx(ax, n)
        m = frames[rot][rdir // 2] * (1 if rdir % 2 == 0 else -1)
        sg = (1.0 if float(fw @ fwd) >= 0 else -1.0) * (1.0 if float(m @ ax) >= 0 else -1.0)
        spd = float(np.degrees(abs(v) / max(R, 1e-6)))
        rs["rot_speed"] = spd
        rs["angle_target"] = float(rs.get("angle", 0.0)) + float(np.sign(v)) * sg * max(spd * 0.25, 10.0)
        self._driving.add(key)

    def _drive_rotor(self, c, rot, rs, thr, ax, n, sfwd, rdir, frames):
        """座って W/S：駆動輪のローターを、車が操縦席の前（後ろ）へ進む向きに回し続ける。離すと止める"""
        key = (c.id, rot)
        if not thr:
            if key in self._driving:
                rs["angle_target"] = float(rs.get("angle", 0.0))
                self._driving.discard(key)
            return
        fw = _cx(ax, n)
        # 車が前へ進むには、車輪は軸のまわりに (ax×n)·前 の符号で回る。ローターの軸と車輪の軸の向きの違いも入れる
        m = frames[rot][rdir // 2] * (1 if rdir % 2 == 0 else -1)
        sg = (1.0 if float(fw @ sfwd) >= 0 else -1.0) * (1.0 if float(m @ ax) >= 0 else -1.0)
        spd = float(rs.get("rot_speed", 90.0))
        rs["angle_target"] = float(rs.get("angle", 0.0)) + thr * sg * max(spd * 0.25, 10.0)
        self._driving.add(key)
        c.wake()

    # ------------------------------------------------------------------ 電気
    @staticmethod
    def _batteries(c):
        out = []
        for d in c.devs:
            if d and (c.reg.device(d["def"]) or {}).get("type") == "battery":
                out.append(d.setdefault("state", {}))
        return out

    def _has_power(self, c):
        bats = self._batteries(c)
        if bats:
            return any(float(s.get("charge", 0.0)) > 1.0 for s in bats)
        return bool(getattr(c, "powered", False))

    def _use_power(self, c, joules):
        for s in self._batteries(c):
            ch = float(s.get("charge", 0.0))
            take = min(ch, joules)
            s["charge"] = ch - take
            joules -= take
            if joules <= 0:
                break

    def on_save(self, world):
        pass


def _torque(rs):
    """ローターのトルクの上限（N·m。上限なしは inf。A-52）"""
    try:
        t = float(rs.get("torque", -1.0))
    except (TypeError, ValueError):
        t = -1.0
    return float("inf") if t < 0 else t


def act_busy(c, rot):
    st = c.devs[rot].get("state") or {}
    return abs(float(st.get("angle_target", 0.0)) - float(st.get("angle", 0.0))) > 1e-6
