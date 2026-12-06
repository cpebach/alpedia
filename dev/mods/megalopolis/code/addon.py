"""大都市圏（ワールド側）：計画（plan）を作り、近くの建物・線路・駅をブロックで置き、電車を時刻表どおりに走らせる。

- 建物（NEAR_B）・線路の区間と駅（NEAR_T）：プレイヤーが近づいたら少しずつ置き（固定。動かない）、離れたら片付ける。
  手を加えた物は残し、壊されて無くなった物は作り直さない（settings["megalopolis"] に保存）。
- 線路：各線は複線。2 本ともレールの機能（main.rail）に登録するので、車輪のある乗り物も走れる。
- 電車：大都市圏どうしの線は 2 本の線路に 1 編成ずつ、街・村などへの線は 1 編成（3 両）。端の駅の間を行ったり来たりする
  （駅で DWELL 秒止まる）。位置はワールドの時刻だけで決まる（保存しない）。プレイヤーの近く（NEAR_C）では車両をブロックで作って動かす（乗れる・座れる）。
- 交通網（A-24）：街 MOD の街・村・鉱山なども線路と道路で結ぶ。線路は地形に合わせて曲がり、高架・橋・切り通し・トンネルになる
  （切り通し・トンネルは地形をくり抜く）。ほかの大陸とは港どうしをフェリーが時刻表どおりに結ぶ（乗れる）。
"""
import numpy as np

from main import log
from main.construct import Construct
from main.hooks import Addon

from . import build, district, pave, plan, trains

L = log.get("megalopolis")

NEAR_B, FAR_B = 320.0, 450.0       # 建物
NEAR_T, FAR_T = 520.0, 680.0       # 線路の区間・駅
NEAR_C, FAR_C = 450.0, 600.0       # 電車（車輪で走る編成。線路の区間 NEAR_T・FAR_T の中だけ。A-55）
TRAIN_KP, TRAIN_CORR = 0.3, 4.0    # 編成の速さ：時刻表の位置との差（m）× KP を足す（± CORR m/s まで）
TRAIN_STOP_TOL = 0.5               # 駅で止まる：時刻表の位置との差がこれ（m）より小さければ止める
TRAIN_LOST_M, LOST_SEC = 60.0, 5.0 # 時刻表から LOST_M m 離れた・レールから外れたまま LOST_SEC 秒たてば作り直す
CHECK, CHECK_BUSY = 1.0, 0.15
PER_CHECK = 4
VOX_BUDGET = 4500                  # 1 回に置くブロックの数の目安（一度にたくさん置くと固まる）
VMAX, ACC, DWELL = 33.0, 0.7, 25.0
CARS = 3
STOP = 70.0                        # 線路の端から、止まる所（編成の真ん中）まで
NEAR_P, FAR_P = 700.0, 900.0       # 港の桟橋（A-24）
NEAR_F, FAR_F = 1500.0, 1800.0     # フェリー
FERRY = {"vmax": 14.0, "acc": 0.25, "dwell": 45.0, "stop": 1.0}   # stop：船尾から桟橋の先まで（m）


def schedule(length, t, phase, vmax=VMAX, acc=ACC, dwell=DWELL, stop=STOP):
    """線路の長さ length の端と端（stop）の間を行き来する編成の (真ん中の s, 速さ)"""
    VMAX, ACC, DWELL = vmax, acc, dwell
    sa, sb = stop, max(length - stop, stop + 1.0)
    Ln = sb - sa
    d_acc = VMAX * VMAX / (2 * ACC)
    if Ln < 2 * d_acc:
        t_acc = np.sqrt(Ln / ACC)
        t_run = 2 * t_acc
        vpk = ACC * t_acc
    else:
        t_acc = VMAX / ACC
        t_run = 2 * t_acc + (Ln - 2 * d_acc) / VMAX
        vpk = VMAX

    def run(tt):
        if tt < t_acc:
            return 0.5 * ACC * tt * tt, ACC * tt
        if tt > t_run - t_acc:
            r = t_run - tt
            return Ln - 0.5 * ACC * r * r, ACC * r
        return 0.5 * ACC * t_acc * t_acc + vpk * (tt - t_acc), vpk

    period = 2 * (t_run + DWELL)
    tt = (t + phase * period) % period
    if tt < DWELL:
        return sa, 0.0
    tt -= DWELL
    if tt < t_run:
        d, v = run(tt)
        return sa + d, v
    tt -= t_run
    if tt < DWELL:
        return sb, 0.0
    tt -= DWELL
    d, v = run(min(tt, t_run))
    return sb - d, -v


class MegaAddon(Addon):
    name = "megalopolis"
    settings_keys = ("megalopolis",)

    def __init__(self):
        self.world = None
        self.planet = None
        self.plan = None
        self.objs = []            # 置く物：{"id", "kind", "pos"（世界）, "near", "far", ...}
        self.pos = np.zeros((0, 3))
        self.made = {}            # ID → 作ったときの版（None：次の確認で覚える）
        self.kept, self.gone = set(), set()
        self.cars = {}            # 編成の構築物の ID → 編成の番号（A-55：編成は 1 つの構築物）
        self._lost = {}           # 編成の ID → 時刻表から離れている秒
        self._bats = {}           # 編成の ID → バッテリーの番号
        self._swap = set()        # 終点で、着いた線路に止まっている編成（折り返す線路へ置き直す）
        self.trains = []          # 編成：[(路線の番号, 時刻のずれ)]（A-25：路線を各駅に止まりながら往復する）
        self.route_tracks = []    # 路線ごと：(線路 0, 線路 1, Timeline, 真ん中の長さ)
        self._dt_disp = 0.0
        self.ferries = []         # [(航路の番号, Track)]（A-24）
        self.boats = {}           # フェリーの ID → 航路の番号
        self._ft = 0.0
        self.version = 0          # 置いた建物の組が変わったら増える（画面側の遠景を作り直す）
        self._last = None
        self._busy = False
        self._ct = 0.0
        self._inside = {}
        self._mt = 0.0
        self.districts = {}       # 街の暮らしに使う区画（district.py）
        self._dist_done = False

    # ------------------------------------------------------------------ 読み込み
    def on_load(self, world):
        self.world = world
        st = world.settings.get("megalopolis") or {}
        self.kept, self.gone = set(st.get("kept", [])), set(st.get("gone", []))
        pl = world.planets[0] if world.planets else None
        if pl is None or pl.radius < 8000 or float(pl.defn.get("atmosphere_pressure", 101.3) or 0.0) <= 0:
            L.info("大都市圏：主な惑星に空気が無い・小さいので作りません")
            return
        self.planet = pl
        avoid = []
        ca = world.addon("city")
        for c in getattr(getattr(ca, "cities", None), "cities", []) or []:
            if getattr(c, "host", None) is pl and getattr(c, "kind", "") == "surface":
                d = np.asarray(c.x, float) - np.asarray(pl.center, float)
                avoid.append((d / np.linalg.norm(d), float(getattr(c, "radius", 200.0))))
        seed = (pl.id, pl.seed, round(pl.radius))
        towns = [c for c in getattr(getattr(ca, "cities", None), "cities", []) or []
                 if getattr(c, "host", None) is pl and getattr(c, "kind", "") == "surface"]
        self.plan = self._cached_plan(world, pl, seed, avoid, towns)
        self._seed = seed
        pave.apply(pl, self.plan, seed)              # 街の道・区画・場所どうしの道路を舗装の色に
        # 切り通し・トンネルは地形をくり抜く（A-24）
        from . import transit
        b = transit.bores_of(self.plan["lines"])
        if hasattr(pl, "set_bores"):
            if b is None:
                pl.set_bores(np.zeros((0, 3)), np.zeros((0, 3)), np.zeros(0))
            else:
                pl.set_bores(*b)
        self.sites = {s["id"]: s for s in self.plan["sites"]}
        self._objects()
        # 電車の時刻表と、線路の真ん中の線（遠くの電車の位置。車輪が乗るのは区間のレールのブロック。A-55）
        from main.rail import Track
        for li, ln in enumerate(self.plan["lines"]):
            trs = [Track(f"mega:{ln['id']}:{ti}", pl, P, ln["U"], ln["name"]) for ti, P in enumerate(ln["tracks"])]
            Lc = float(np.sum(np.linalg.norm(np.diff(ln["P"], axis=0), axis=1)))
            tl = trains.Timeline([st["s"] for st in ln["stations"]],
                                 [k for k, st in enumerate(ln["stations"]) if st.get("reverse")])
            self.route_tracks.append((trs[0], trs[1], tl, Lc))
            n = trains.trains_for(Lc)
            for k in range(n):
                self.trains.append((li, tl.period * k / n + 37.0 * li))
        # 乗り換え：町ごとにそこを通る路線
        self.at_node = {}
        for li, ln in enumerate(self.plan["lines"]):
            for st in ln["stations"]:
                self.at_node.setdefault(st["node"], []).append(li)
        # フェリーの航路（A-24）
        from main.rail import Track
        for fi, fr in enumerate(self.plan.get("ferries", [])):
            self.ferries.append((fi, Track(f"mega:{fr['id']}", pl, fr["P"], fr["U"], fr["name"])))
        # 保存されていた車両・船は作り直す（位置は時刻で決まる）
        for cid in [k for k in world.constructs if str(k).startswith(("mt-", "mf-"))]:
            del world.constructs[cid]
        # 保存されていた建物・線路（手を加えていない物）：これからも出し入れする
        for cid, c in list(world.constructs.items()):
            if str(cid).startswith(("mb-", "ms-", "mst-", "mus-", "mp-")) and cid not in self.kept:
                if cid not in self.by_id or str(cid).startswith("mst-"):
                    del world.constructs[cid]        # 今は建てない物・駅（形が変わったかもしれないので、近づいたら作り直す）
                    continue
                self.made[cid] = c.version
        self._ensure_districts(world)
        L.info("大都市圏：%d か所・建物 %d・線 %d（街・村などへ %d）・港 %d・フェリー %d", len(self.plan["sites"]),
               len(self.plan["buildings"]), len(self.plan["lines"]), sum(1 for ln in self.plan["lines"] if ln.get("town")),
               len(self.plan.get("ports", [])), len(self.plan.get("ferries", [])))

    def _cached_plan(self, world, pl, seed, avoid, towns):
        """線路の計画はワールドのフォルダの cache/ に覚えておき、同じ条件なら作り直さない（A-29：読み込みのたびに約 3 秒）。
        条件：種・惑星（半径・定義）・結ぶ街の位置・計画のプログラム（plan.py・transit.py の中身）"""
        import hashlib
        import json
        import pickle
        from pathlib import Path
        h = hashlib.sha256()
        h.update(repr((seed, float(pl.radius))).encode())
        h.update(json.dumps(pl.defn, sort_keys=True, default=str).encode())
        for c in towns:
            h.update(repr((c.id, np.round(np.asarray(c.x, float), 2).tolist(), round(float(getattr(c, "radius", 0.0) or 0.0), 2),
                           getattr(c, "stype", ""))).encode())
        for a in avoid:
            h.update(repr((np.round(np.asarray(a[0], float), 6).tolist(), round(float(a[1]), 2))).encode())
        here = Path(__file__).resolve().parent
        for f in ("plan.py", "transit.py"):
            h.update((here / f).read_bytes())
        key = h.hexdigest()
        d = getattr(world, "dir", None)
        path = Path(d) / "cache" / "megalopolis_plan.pkl" if d is not None else None
        if path is not None and path.exists():
            try:
                with open(path, "rb") as fp:
                    k, pln = pickle.load(fp)
                if k == key:
                    L.info("大都市圏：線路の計画は覚えておいた物を使います")
                    return pln
            except Exception:  # noqa: BLE001
                L.warning("大都市圏：覚えておいた線路の計画が読めないので作り直します")
        pln = plan.generate(pl, seed, avoid, towns)
        if path is not None:
            try:
                path.parent.mkdir(parents=True, exist_ok=True)
                tmp = path.with_suffix(".tmp")
                with open(tmp, "wb") as fp:
                    pickle.dump((key, pln), fp, protocol=pickle.HIGHEST_PROTOCOL)
                tmp.replace(path)
            except Exception:  # noqa: BLE001
                L.warning("大都市圏：線路の計画を覚えておけませんでした")
        return pln

    def _objects(self):
        pl = self.planet
        pc = np.asarray(pl.center, float)
        objs = []
        for b in self.plan["buildings"]:
            p = pc + b["dir"] * (b["g"] + b["h"] / 2)
            objs.append({"id": b["id"], "kind": "b", "b": b, "near": NEAR_B + b["h"] * 0.3, "far": FAR_B + b["h"] * 0.3, "p": p})
        from . import transit
        for ln in self.plan["lines"]:
            P, U, g = ln["P"], ln["U"], ln["ground"]
            ks = ln.get("kinds") or ["ground"] * (len(P) - 1)
            for i in range(len(P) - 1):
                k = ks[i]
                if k == "shared":
                    continue                     # スイッチバックで来た線路を戻る所（もう作ってある。A-41）
                pier = float(np.linalg.norm(P[i]) - g[i]) - build.RAIL_TOP if k not in ("cut", "tunnel") else 0.0
                portal = (k == "tunnel" and (i == 0 or ks[i - 1] != "tunnel"),
                          k == "tunnel" and (i == len(ks) - 1 or ks[i + 1] != "tunnel"))
                shelf = None
                if k == "shelf" and ln.get("side") is not None:
                    # 張り出した線路（A-54）：谷側・床の縁の下の深さ・山側の擁壁の高さ（横 BENCH_SIDE の地面から、床の縁の所へ比例で）
                    gs = np.asarray(ln["side"][i], float)
                    rr = float(np.linalg.norm(P[i]))
                    down = 1 if gs[0] < gs[1] else -1
                    f_ = (build.SEG_W * build.SEG_S / 2) / transit.BENCH_SIDE
                    drop = (rr - float(gs.min())) * f_ - build.RAIL_TOP
                    wall = (float(gs.max()) - rr) * f_ + build.RAIL_TOP
                    shelf = (down, drop, wall)
                objs.append({"id": f"ms-{ln['id']}-{i}", "kind": "s", "i": i, "line": ln, "pier": pier, "seg": k,
                             "portal": portal, "shelf": shelf, "near": NEAR_T, "far": FAR_T, "p": pc + P[i]})
            # 駅：路線の各駅（A-25。両端と途中。地上の駅。A-54）
            S = np.concatenate([[0.0], np.cumsum(np.linalg.norm(np.diff(P, axis=0), axis=1))])
            li = self.plan["lines"].index(ln)
            for si, st in enumerate(ln["stations"]):
                if st.get("alias"):
                    continue                     # 折り返した後の同じ駅（建物は 1 つ）
                p, T, u, r = transit.frame_at(P, U, S, st["s"])
                big = st["node"] in self.sites and self.sites[st["node"]]["kind"] in ("tokyo", "newyork")   # 都心の駅は駅ビル
                objs.append({"id": f"mst-{ln['id']}-{si}", "kind": "st", "P": p, "U": u, "T": T, "big": big,
                             "line": li, "si": si, "near": NEAR_T, "far": FAR_T, "p": pc + p})
                # 地上・高架の駅：町の側の地面から上る階段（A-45）
                for side, run, legs in st.get("down", []):
                    base = p + r * side * (transit.STAIR_X + run) + u * (1.0 - transit.STAIR_RISE * run)
                    objs.append({"id": f"mus-{ln['id']}-{si}-d{'r' if side > 0 else 'l'}", "kind": "stair", "base": base,
                                 "U": u, "out": -r * side, "run": run, "legs": legs, "name": st["name"], "near": NEAR_T,
                                 "far": FAR_T, "p": pc + base})
        # 港の桟橋（A-24）
        for po in self.plan.get("ports", []):
            p = pc + po["d"] * (pl.radius + float(plan.ground(pl, po["d"][None])[1][0] - pl.radius))
            objs.append({"id": f"mp-{po['id']}", "kind": "port", "port": po, "near": NEAR_P, "far": FAR_P, "p": p})
        self.objs = objs
        self.pos = np.array([o["p"] for o in objs]) if objs else np.zeros((0, 3))
        self.by_id = {o["id"]: o for o in objs}
        self._idx = {o["id"]: i for i, o in enumerate(objs)}
        self._nears = np.array([o["near"] for o in objs])
        self._fars = np.array([o["far"] for o in objs])

    def on_save(self, world):
        world.settings["megalopolis"] = {"kept": sorted(self.kept), "gone": sorted(self.gone)}

    # ------------------------------------------------------------------ マップ（A-27）
    def _node_place(self, node):
        """線路の駅の所（transit の node の id）→ マップの場所の id（街 MOD の街は city:、大都市圏の場所は mega:）"""
        node = str(node)
        return f"city:{node[2:]}" if node.startswith("t:") else f"mega:{node}"

    def map_places(self, world):
        if self.plan is None:
            return None
        if getattr(self, "_map_places", None) is None:
            pl = self.planet
            pc = np.asarray(pl.center, float)
            out = []
            for s in self.plan["sites"]:
                kind = "industrial" if s["kind"] == "industrial" else "megacity"
                out.append({"id": f"mega:{s['id']}", "name": s["name"], "kind": kind, "planet": pl,
                            "pos": (pc + np.asarray(s["d"], float) * pl.radius).tolist(), "radius": float(s["R"]) + 150.0})
            for p in self.plan.get("ports", []):
                out.append({"id": f"port:{p['id']}", "name": p["name"], "kind": "port", "planet": pl,
                            "pos": (pc + np.asarray(p["d"], float) * pl.radius).tolist(), "radius": 200.0})
            self._map_places = out
        return self._map_places

    def map_routes(self, world):
        if self.plan is None:
            return None
        if getattr(self, "_map_routes", None) is None:
            pl = self.planet
            pc = np.asarray(pl.center, float)
            out = []
            for ln in self.plan["lines"]:
                P = np.asarray(ln["P"], float)
                S = np.concatenate([[0.0], np.cumsum(np.linalg.norm(np.diff(P, axis=0), axis=1))])
                sts = sorted(ln.get("stations", []), key=lambda st: st["s"])
                for k in range(len(sts) - 1):
                    a, b = sts[k], sts[k + 1]
                    if a["node"] == b["node"]:
                        continue                 # スイッチバックの折り返し
                    i0 = max(int(np.searchsorted(S, a["s"])) - 1, 0)
                    i1 = min(int(np.searchsorted(S, b["s"])) + 1, len(P))
                    pts = P[i0:i1]
                    if len(pts) > 300:
                        pts = pts[:: int(np.ceil(len(pts) / 300))]
                    out.append({"id": f"rail:{ln['id']}:{k}", "name": ln.get("name", ""), "kind": "rail", "planet": pl,
                                "a": self._node_place(a["node"]), "b": self._node_place(b["node"]),
                                "pts": (pc + pts).tolist()})
            for f in self.plan.get("ferries", []):
                pts = np.asarray(f["P"], float)
                if len(pts) > 300:
                    pts = pts[:: int(np.ceil(len(pts) / 300))]
                out.append({"id": f"ferry:{f['id']}", "name": f["name"], "kind": "ferry", "planet": pl,
                            "a": f"port:{f['a']}", "b": f"port:{f['b']}", "pts": (pc + pts).tolist()})
            self._map_routes = out
        return self._map_routes

    def map_detail(self, world, place_id):
        pid = str(place_id)
        if self.plan is None or not (pid.startswith("mega:") or pid.startswith("port:")):
            return None
        lines = []
        if pid.startswith("mega:"):
            node = pid[5:]
            names = sorted({ln.get("name", "") for ln in self.plan["lines"] if any(st["node"] == node for st in ln.get("stations", []))})
            if names:
                lines.append("駅のある路線：" + "、".join(n for n in names[:4] if n) + ("ほか" if len(names) > 4 else ""))
        else:
            fs = [f["name"] for f in self.plan.get("ferries", []) if f"port:{f['a']}" == pid or f"port:{f['b']}" == pid]
            if fs:
                lines.append("フェリー：" + "、".join(fs))
        return lines

    def save_skip(self, world):
        """保存しない構築物（A-25）：置いたまま手を加えていない建物・線路・駅と、電車・フェリー（近づけばまた作る。
        保存していたのは読み込みで消して作り直すので、ファイルが大きくなるだけだった）"""
        cons = world.constructs
        out = [cid for cid, ver in self.made.items() if cid in cons and ver in (None, cons[cid].version)]
        out += [cid for cid in cons if str(cid).startswith(("mt-", "mf-"))]
        return out

    # ------------------------------------------------------------------ 毎ティック
    def players(self):
        w = self.world
        ps = [w.player] + list(getattr(w, "remote", {}).values())
        return [np.asarray(p.pos, float) for p in ps if p is not None]

    def _ensure_districts(self, world):
        """街 MOD があれば、場所ごとの街（NPC・店・部屋・仕事場）を加える（街 MOD の読み込みの後で。A-10）"""
        if self._dist_done or self.plan is None:
            return
        ca = world.addon("city")
        if ca is None:
            self._dist_done = True
            return
        if getattr(ca, "economy", None) is None:
            return                                   # 街 MOD の読み込みがまだ（次のティックで）
        self._dist_done = True
        if not ca.cities.enabled:
            return
        pi = list(world.planets).index(self.planet)
        n = 0
        for s in self.plan["sites"]:
            try:
                c = district.build(ca, self.planet, pi, s, self.plan, self._seed)
                if c is None:
                    continue
                ca.cities.add_city(c)
                n += 1
            except Exception:  # noqa: BLE001
                L.exception("大都市圏：%s の街を作れませんでした", s["name"])
        L.info("大都市圏：街の暮らし %d か所", n)

    def before_physics(self, world, dt):
        if self.plan is None:
            return set()
        self._ensure_districts(world)
        self._dt = float(dt)
        self._where(world, float(dt))
        return self._trains_move(world) | self._ferries_move(world)

    def after_physics(self, world, cons):
        """置く・片付けるのは物理計算の後（ティックの途中で構築物を消さない）"""
        if self.plan is None:
            return
        if not (getattr(world, "net", None) is not None and getattr(world.net, "is_client", False)):
            self._stream(world)
            self._trains_make(world, getattr(self, "_dt", 1 / 60))
            self._ferries_make(world, getattr(self, "_dt", 1 / 60))
            self._displays(world, getattr(self, "_dt", 1 / 60))

    def _where(self, world, dt):
        """大きな街に入ったら名前を知らせる"""
        self._mt += dt
        if self._mt < 1.0:
            return
        self._mt = 0.0
        pc = np.asarray(self.planet.center, float)
        for p in [world.player] + list(getattr(world, "remote", {}).values()):
            if p is None:
                continue
            q = np.asarray(p.pos, float) - pc
            q /= max(np.linalg.norm(q), 1e-9)
            here = None
            for s in self.plan["sites"]:
                if plan.angdist(q, s["d"], self.planet.radius) < s["R"]:
                    here = s["name"]
                    break
            if here != self._inside.get(id(p)):
                self._inside[id(p)] = here
                if here and p is world.player:
                    world.message(f"{here}に入りました")

    def _stream(self, world):
        w = world
        if self._last is not None and w.time - self._last < (CHECK_BUSY if self._busy else CHECK):
            return
        self._last = w.time
        pp = self.players()
        if not pp or not len(self.pos):
            return
        cons = w.constructs
        changed = False
        for cid, ver in list(self.made.items()):
            c = cons.get(cid)
            if c is None:
                self.gone.add(cid)
                del self.made[cid]
                changed = True
            elif ver is None:
                self.made[cid] = c.version
            elif c.version != ver:
                self.kept.add(cid)
                del self.made[cid]
        dist = np.min(np.stack([np.linalg.norm(self.pos - p, axis=1) for p in pp]), axis=0)
        # 遠くなった物を片付ける（手を加えていない物だけ）
        for cid in list(self.made):
            i = self._idx.get(cid)
            if i is None:
                continue
            if dist[i] > self._fars[i] and cid in cons and self.made[cid] in (None, cons[cid].version):
                del cons[cid]
                del self.made[cid]
                changed = True
        # 近い物から少しずつ置く
        near = np.nonzero(dist < self._nears)[0]
        left = PER_CHECK
        budget = VOX_BUDGET
        busy = False
        for i in near[np.argsort(dist[near])]:
            o = self.objs[i]
            cid = o["id"]
            if cid in cons or cid in self.gone or cid in self.kept or o.get("skip"):
                continue
            if left <= 0 or budget <= 0:
                busy = True
                break
            c = self._make(w, o)
            if c is None:
                o["skip"] = True
                continue
            w.add_construct(c)
            self.made[cid] = None
            left -= 1
            budget -= c.n_vox
            changed = True
        self._busy = busy
        if changed:
            self.version += 1

    def _make(self, w, o):
        pl = self.planet
        pc = np.asarray(pl.center, float)
        if o["kind"] == "b":
            b = o["b"]
            r = build.realize(b, self.sites[b["site"]], pl)
            if r is None:
                return None
            V, org, rot, s, name = r
            return Construct.from_voxels(w.registry, V, org, rot, size=s, name=f"{self.sites[b['site']]['name']}の{name}",
                                         id_=o["id"])
        if o["kind"] == "s":
            ln, i = o["line"], o["i"]
            P0, P1 = pc + ln["P"][i], pc + ln["P"][i + 1]
            org, rot, n = build.segment_place(P0, P1, ln["U"][i])
            V = build.segment(n, o["pier"], kind=o.get("seg", "ground"), portal=o.get("portal", (False, False)),
                              shelf=o.get("shelf"))
            from main import buildkit
            V = buildkit.anchored(V, 4)
            return Construct.from_voxels(w.registry, V, org, rot, size=build.SEG_S, name=ln["name"] + "の線路", id_=o["id"])
        if o["kind"] == "st":
            org, rot = build.station_place(pc + o["P"], o["U"], o["T"])
            from main import buildkit
            V = buildkit.anchored(build.station(o.get("big", False)), 3)
            ln = self.plan["lines"][o["line"]]
            name = ln["stations"][o["si"]]["name"] + "駅"
            return Construct.from_voxels(w.registry, V, org, rot, size=1.0, name=name + ("ビル" if o.get("big") else ""),
                                         id_=o["id"])
        if o["kind"] == "stair":
            org, rot = build.stair_place(pc + o["base"], o["U"], o["out"])
            from main import buildkit
            V = buildkit.anchored(build.stair(o["run"], o.get("legs", ())), 2)
            return Construct.from_voxels(w.registry, V, org, rot, size=build.STAIR_S, name=o["name"] + "駅の階段", id_=o["id"])
        if o["kind"] == "port":
            po = o["port"]
            from . import transit
            n = int(transit.PIER_LEN / build.PORT_S)
            dirs = plan.unit(po["d"] * pl.radius + po["out"] * np.arange(0, n + 1, 6)[:, None] * build.PORT_S)
            g, wv = plan.ground(pl, dirs)
            depths = np.maximum(wv - g, 0.0) + build.PIER_TOP + 1.0
            org, rot = build.pier_place(o["p"], po["d"], po["out"])
            from main import buildkit
            V = buildkit.anchored(build.pier(n, depths), 3)
            return Construct.from_voxels(w.registry, V, org, rot, size=build.PORT_S, name=po["name"] + "の桟橋", id_=o["id"])
        return None

    # ------------------------------------------------------------------ 電車（A-25）
    def car_poses(self, k, t):
        """編成 k の車両ごとの (向き R, 点（世界）, 速度（世界）) と、編成の状態"""
        li, off = self.trains[k]
        tr0, tr1, tl, Lc = self.route_tracks[li]
        s, v, d, at, nxt, blend = tl.state(t + off)
        tr_d, tr_o = (tr0, tr1) if d > 0 else (tr1, tr0)
        step = build.CAR_LEN + build.CAR_GAP
        out = []
        for j in range(CARS):
            sc = s + (j - (CARS - 1) / 2) * step * d
            R, x, tv = tr_d.frame(sc * tr_d.length / Lc)
            if blend > 0.0:
                _, xo, _ = tr_o.frame(sc * tr_o.length / Lc)
                x = x * (1 - blend) + xo * blend
            out.append((R, x, tv * v))
        return out, (li, d, at, nxt)

    def _trains_make(self, world, dt):
        """プレイヤーの近く（NEAR_C。線路の区間がある所）の編成は、車輪で走る 1 つの構築物にする（A-55）。
        遠ければ消す（時刻表だけで進む）"""
        self._ct += dt
        if self._ct < 0.5:
            return
        self._ct = 0.0
        pp = self.players()
        cons = world.constructs
        t = world.time
        for k, (li, off) in enumerate(self.trains):
            cid = f"mt-{li}-{k}"
            c = cons.get(cid)
            if c is not None:
                d = min(float(np.linalg.norm(c.center_of_mass() - p)) for p in pp) if pp else 1e9
                if world.seated_in(c):
                    continue
                if cid in self._swap:
                    # 終点：折り返す線路に時刻表の位置が移ったら、そこへ置き直す（物理の電車は隣の線路へは移れない）
                    poses, (_, dd, _, _) = self.car_poses(k, t)
                    if self._poses_ok(world, li, poses, dd):
                        self._drop_train(cons, cid)
                        self._make_train(world, cid, li, poses if dd > 0 else poses[::-1])
                        self.cars[cid] = k
                    continue
                if d > FAR_C or self._lost.get(cid, 0.0) > LOST_SEC:
                    # 遠い・時刻表から遅れすぎた・レールから外れた：消す（近ければ時刻表の所に作り直す）
                    self._drop_train(cons, cid)
                continue
            tr0, tr1, tl, Lc = self.route_tracks[li]
            sc = tl.state(t + off)[0]
            _, xc, _ = tr0.frame(sc * tr0.length / Lc)
            if not pp or min(float(np.linalg.norm(xc - p)) for p in pp) > NEAR_C:
                continue
            poses, (_, d, _, _) = self.car_poses(k, t)
            if not self._poses_ok(world, li, poses, d):
                continue                         # 線路の区間（レールのブロック）がまだ無い・終点で隣の線路へ移っている途中
            self._make_train(world, cid, li, poses if d > 0 else poses[::-1])
            self.cars[cid] = k

    def _poses_ok(self, world, li, poses, d):
        """車両の姿勢がみな、時刻表の向きの線路の上（レールのブロックの区間がある所）にあるか"""
        ra = world.addon("rail")
        if ra is None:
            return False
        tr0, tr1, _, _ = self.route_tracks[li]
        tr = tr0 if d > 0 else tr1
        return all(tr.nearest(x)[2] < 0.5 and ra.rail_near(x) for _, x, _ in poses)

    def _drop_train(self, cons, cid):
        """編成を消す"""
        if cid in cons:
            del cons[cid]
        self.cars.pop(cid, None)
        self._lost.pop(cid, None)
        self._bats.pop(cid, None)
        self._swap.discard(cid)

    def _make_train(self, world, cid, li, poses):
        """編成を作る：まっすぐに作ってから、車両ごとに線路の上の姿勢へ置き直す（カーブでも車輪がレールに乗る）"""
        V = build.train(build.LINE_COLORS[li % len(build.LINE_COLORS)], CARS)
        mid = CARS // 2
        Rm, xm, _ = poses[mid]
        org = xm + Rm @ build.car_origin_local(mid)
        c = Construct.from_voxels(world.registry, V, org, Rm, size=build.CAR_S,
                                  name=f"{self.plan['lines'][li]['name']}の電車", id_=cid)
        pos = np.asarray(c.pos, float).reshape(-1, 3).copy()
        vel = np.zeros_like(pos)
        carj = np.array([build.car_of_z(z, CARS) for z in np.asarray(c.cells)[:, 2]])
        for j, (R, x, v) in enumerate(poses):
            vs = (np.nonzero(carj == j)[0][:, None] * 8 + np.arange(8)[None, :]).reshape(-1)
            cj = org - Rm @ build.car_origin_local(j)          # まっすぐに作ったときの車両 j の真ん中
            pos[vs] = x + ((pos[vs] - cj) @ Rm) @ np.asarray(R, float).T
            vel[vs] = v
        c.pos = pos
        c.vel = vel
        c.no_contact = True                      # 車輪とレールで支える（地面・線路のブロックとの当たりは調べない。速い）
        world.add_construct(c)
        return c

    def _trains_move(self, world):
        """編成を時刻表どおりに走らせる（A-55）：時刻表の位置との差を速さに足して、駆動輪のローターの回る速さを決める。
        物理計算はふつうにする（返す組には入れない）"""
        cons = world.constructs
        ra = world.addon("rail")
        t = world.time
        dt = getattr(self, "_dt", 1 / 60)
        for cid, k in list(self.cars.items()):
            c = cons.get(cid)
            if c is None:
                self._drop_train(cons, cid)
                continue
            li, off = self.trains[k]
            tr0, tr1, tl, Lc = self.route_tracks[li]
            s, v, d, at, _, _ = tl.state(t + off)
            bi = self._bats.get(cid)
            if bi is None or (bi and bi[-1] >= len(c.devs)):
                bi = self._bats[cid] = [i for i, dv in enumerate(c.devs) if dv and dv.get("def") == "battery"]
            for i in bi:                                  # 架線の代わり：ローターを回す電気を満たしておく
                dv = c.devs[i]
                if dv:
                    cap = float(((c.reg.device("battery") or {}).get("params") or {}).get("capacity", 2e7))
                    dv.setdefault("state", {})["charge"] = cap
            tr = tr0 if d > 0 else tr1
            xm = np.asarray(c.center_of_mass(), float)
            sa, h, side = tr.nearest(xm)
            e = s - sa * Lc / tr.length
            v_cmd = v + float(np.clip(TRAIN_KP * e, -TRAIN_CORR, TRAIN_CORR))
            if at is not None and abs(e) < TRAIN_STOP_TOL:
                v_cmd = 0.0                      # 駅で止まる
            _, _, tv = tr.frame(min(max(sa, 0.0), tr.length))
            if ra is not None:
                ra.cruise(c, tv, float(np.clip(v_cmd, -VMAX, VMAX)), t)
            # 終点では、着いた（隣の）線路にいる間もある
            side_o = (tr1 if d > 0 else tr0).nearest(xm)[2]
            if at is not None and side > 3.0 and side_o < 3.0:
                self._swap.add(cid)              # 終点で、着いた線路にいる（折り返す線路へ置き直す）
            else:
                self._swap.discard(cid)
            far = abs(e) > TRAIN_LOST_M or min(side, side_o) > 3.0 or h > 5.0 or h < -1.0
            self._lost[cid] = self._lost.get(cid, 0.0) + dt if far else 0.0
        return set()

    def train_positions(self):
        """画面・テスト用：[(路線の名前, 世界の点, 速さ)]（編成の真ん中）"""
        out = []
        t = self.world.time if self.world is not None else 0.0
        for k, (li, _) in enumerate(self.trains):
            poses, _ = self.car_poses(k, t)
            R, x, vel = poses[CARS // 2]
            out.append((self.plan["lines"][li]["name"], x, float(np.linalg.norm(vel))))
        return out

    # ------------------------------------------------------------------ 案内の表示（A-25）
    def transfers(self, li, si):
        """路線 li の si 番目の駅で乗り換えられる路線の名前"""
        node = self.plan["lines"][li]["stations"][si]["node"]
        return [self.plan["lines"][x]["name"] for x in self.at_node.get(node, []) if x != li]

    def dest(self, li, d):
        st = self.plan["lines"][li]["stations"]
        return (st[-1] if d > 0 else st[0])["name"]

    def car_text(self, k, t):
        """車内の案内：止まっている駅か次の駅・行き先・乗り換え"""
        _, (li, d, at, nxt) = self.car_poses(k, t)
        st = self.plan["lines"][li]["stations"]
        here = at if at is not None else nxt
        head = (f"{st[at]['name']}" if at is not None else f"次は {st[nxt]['name']}")
        k_end = len(st) - 1
        if at is not None and at in (0, k_end) and (at == k_end) == (d < 0):
            dest = f"{self.dest(li, d)}行き（折り返し）"
        else:
            dest = f"{self.dest(li, d)}行き"
        lines = [head, dest]
        tf = self.transfers(li, here)
        if tf:
            lines.append("乗り換え：" + "・".join(tf))
        return "\n".join(lines)

    def station_text(self, li, si, d, t):
        """駅のホーム（向き d の線路）の発車案内：次の電車が来るまでの時間と行き先"""
        tl = self.route_tracks[li][2]
        arr = []
        for k, (lk, off) in enumerate(self.trains):
            if lk != li:
                continue
            for w, out_d in tl.next_arrivals(si, d, t + off):
                arr.append((w, out_d))
        arr.sort()
        st = self.plan["lines"][li]["stations"]
        lines = [f"{st[si]['name']}駅　{self.dest(li, d)}方面"]
        for w, out_d in arr[:2]:
            m, sec = int(w // 60), int(w % 60)
            when = "まもなく" if w < 30 else f"{m}分{sec:02d}秒後"
            lines.append(f"{when}　{self.dest(li, out_d)}行き" + ("（当駅で折り返し）" if out_d != d else ""))
        tf = self.transfers(li, si)
        if tf:
            lines.append("乗り換え：" + "・".join(tf))
        return "\n".join(lines)

    def _displays(self, world, dt):
        """近くの車両・駅のコンピューターの表示を 1 秒ごとに書き換える"""
        self._dt_disp += dt
        if self._dt_disp < 1.0:
            return
        self._dt_disp = 0.0
        from main import native
        core = native.require()
        cons = world.constructs
        t = world.time

        def put(c, text, width):
            for i, dv in enumerate(c.devs):
                if dv and dv.get("def") == "computer":
                    dv["state"]["display"] = core.display_payload(int(dv.get("dir", 0)), text, None, width,
                                                                  [0.95, 0.85, 0.3], [0.05, 0.05, 0.08])
        done = {}
        for cid, k in self.cars.items():
            c = cons.get(cid)
            if c is not None:
                if k not in done:
                    done[k] = self.car_text(k, t)
                put(c, done[k], 1.6)
        for cid in self.made:
            if not str(cid).startswith("mst-") or cid not in cons:
                continue
            o = self.by_id.get(cid)
            if o is None:
                continue
            c = cons[cid]
            for i, dv in enumerate(c.devs):
                if dv and dv.get("def") == "computer":
                    d = 1 if c.cells[i][0] > 0 else -1           # 右のホームは線路 0（s が増える向き）
                    dv["state"]["display"] = core.display_payload(int(dv.get("dir", 0)), self.station_text(o["line"], o["si"], d, t),
                                                                  None, 3.2, [0.95, 0.85, 0.3], [0.05, 0.05, 0.08])

    # ------------------------------------------------------------------ フェリー（A-24）
    def ferry_s(self, k, t):
        """航路 k のフェリーの (船の真ん中の s, 速さ)"""
        fi, tr = self.ferries[k]
        return schedule(tr.length, t, 0.37 * fi, FERRY["vmax"], FERRY["acc"], FERRY["dwell"],
                        FERRY["stop"] + build.FERRY_LEN / 2)

    def _ferries_make(self, world, dt):
        self._ft += dt
        if self._ft < 0.5:
            return
        self._ft = 0.0
        pp = self.players()
        cons = world.constructs
        for k, (fi, tr) in enumerate(self.ferries):
            s, v = self.ferry_s(k, world.time)
            cid = f"mf-{fi}"
            R, x, t = tr.frame(s)
            d = min(float(np.linalg.norm(x - p)) for p in pp) if pp else 1e9
            if cid in cons:
                if d > FAR_F and not world.seated_in(cons[cid]):
                    del cons[cid]
                    self.boats.pop(cid, None)
                continue
            if d > NEAR_F:
                continue
            org = x + R @ build.ferry_origin_local()
            c = Construct.from_voxels(world.registry, build.ferry(), org, R, size=build.PORT_S,
                                      name=self.plan["ferries"][fi]["name"], id_=cid)
            world.add_construct(c)
            c.hold_in_frame(R, x, t * v, np.zeros(3))
            self.boats[cid] = k

    def _ferries_move(self, world):
        cons = world.constructs
        out = set()
        for cid, k in list(self.boats.items()):
            c = cons.get(cid)
            if c is None:
                del self.boats[cid]
                continue
            s, v = self.ferry_s(k, world.time)
            R, x, t = self.ferries[k][1].frame(s)
            c.move_with_frame(R, x, t * v, np.zeros(3))
            out.add(cid)
        return out

    def ferry_positions(self):
        """画面・テスト用：[(航路の名前, 世界の点, 速さ)]"""
        t = self.world.time if self.world is not None else 0.0
        return [(self.plan["ferries"][fi]["name"], tr.frame(self.ferry_s(k, t)[0])[1], self.ferry_s(k, t)[1])
                for k, (fi, tr) in enumerate(self.ferries)]
