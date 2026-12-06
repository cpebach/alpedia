"""レールと車輪（本体）・大都市圏 MOD（megalopolis）のテスト。

    python -m unittest discover -s tests -p test_rail.py -v      （dev フォルダで）
"""
import json
import unittest

import numpy as np

from test_core import CoreCase, DT
from main import paths
from main.construct import Construct

import sys  # noqa: E402
sys.path.insert(0, str(paths.MODS))


def rail_line(n0, n1, y=0, anchor=True):
    V = [((i, y, 0), "steel", {"def": "rail", "dir": 0}) for i in range(n0, n1)]
    if anchor:
        V.append(((0, y - 1, 0), "steel", {"def": "anchor", "dir": 2}))
    return V


def cart():
    """車輪 2 つ・操縦席（+x 向き）・バッテリーの小さな台車"""
    return [((0, 0, 0), "steel", {"def": "wheel", "dir": 4}), ((1, 0, 0), "steel", None), ((2, 0, 0), "steel", None),
            ((3, 0, 0), "steel", {"def": "wheel", "dir": 4}), ((1, 1, 0), "steel", {"def": "seat", "dir": 0}),
            ((2, 1, 0), "steel", {"def": "battery", "dir": 2})]


def _lifts(M, hid):
    """部屋 hid のエレベーターのブロックの箱の真ん中（街ローカル）"""
    return [np.asarray(bx[0], float) for bl in M.blocks if "boxes" in bl for bx in bl["boxes"]
            if bx[5] and bx[5]["def"] == "elevator" and bx[5]["state"]["data"]["home"] == hid]


class TestRail(CoreCase):
    def setup_track(self, n1=60):
        w = self.world()
        p, up = self.ground(w, 0.6)
        tr = Construct.from_voxels(w.registry, rail_line(-4, n1), p, np.eye(3), size=0.5, name="線路")
        w.add_construct(tr)
        c = Construct.from_voxels(w.registry, cart(), p + up * 0.5, np.eye(3), size=0.5, name="台車")
        w.add_construct(c)
        return w, tr, c

    def test_track_from_rail_blocks(self):
        w, tr, c = self.setup_track()
        self.run_for(w, 0.6)
        ra = w.addon("rail")
        mine = [t for k, t in ra.vox.items() if k.startswith(f"v:{tr.id}:")]
        self.assertEqual(len(mine), 1)
        self.assertAlmostEqual(mine[0].length, 64 * 0.5, delta=0.6)
        self.assertIn(c.id, ra.riding, "車輪の下に線路があれば乗る")

    def test_drive_with_keys_and_stop_at_the_end(self):
        w, tr, c = self.setup_track(40)
        self.run_for(w, 0.6)
        ra = w.addon("rail")
        self.assertIn(c.id, ra.riding)
        x0 = c.center_of_mass().copy()
        seat = next(i for i, d in enumerate(c.devs) if d and d["def"] == "seat")
        w.player.seated = (c.id, tuple(c.cells[seat]))
        w.input_keys = {"w"}
        bat = next(d for d in c.devs if d and d["def"] == "battery")
        ch0 = float(bat["state"]["charge"])
        self.run_for(w, 2.0)
        x1 = c.center_of_mass().copy()
        self.assertGreater(float(x1[0] - x0[0]), 2.0, "W で前（操縦席の向き）へ走る")
        self.assertLess(float(bat["state"]["charge"]), ch0, "電気を使う")
        self.run_for(w, 8.0)
        st = ra.riding[c.id]
        trk = ra.track(st["key"])
        # 端の車止めで止まる（記録は後ろの車輪の位置。前の車輪が端にある）
        self.assertGreater(st["s"], trk.length - 2.5, "端まで走る")
        self.assertLessEqual(st["s"], trk.length + 0.3, "端から落ちない")
        self.assertLess(abs(st["v"]), 0.1)
        # 離すと止まっている（ブレーキ）
        w.input_keys = {"s"}
        self.run_for(w, 1.0)
        w.input_keys = set()
        self.run_for(w, 3.0)
        x2 = c.center_of_mass().copy()
        self.run_for(w, 1.0)
        self.assertLess(float(np.linalg.norm(c.center_of_mass() - x2)), 0.05)

    def test_wheel_e_detaches(self):
        w, tr, c = self.setup_track()
        self.run_for(w, 0.6)
        i = next(k for k, d in enumerate(c.devs) if d and d["def"] == "wheel")
        w.interact({"kind": "voxel", "construct": c, "index": i, "face": 2})
        self.assertNotIn(c.id, w.addon("rail").riding)
        self.run_for(w, 1.0)
        self.assertNotIn(c.id, w.addon("rail").riding, "降ろした車輪はひとりでに乗らない")
        w.interact({"kind": "voxel", "construct": c, "index": i, "face": 2})
        self.run_for(w, 1.0)
        self.assertIn(c.id, w.addon("rail").riding)


def rotor_car(tq=-1.0):
    """ローターの先に車輪が 4 つの車（+x 向きの操縦席。A-53）。tq はローターのトルク（-1 は上限なし・0 は自由に回る）"""
    V = [((x, 1, 0), "steel", None) for x in range(4)]
    V += [((x, 1, z), "steel", None) for x in (1, 2) for z in (-1, 1)]
    for x in (0, 3):
        V += [((x, 1, 1), "steel", {"def": "actuator", "dir": 4, "state": {"torque": tq}}),
              ((x, 1, 2), "steel", {"def": "wheel", "dir": 4})]
        V += [((x, 1, -1), "steel", {"def": "actuator", "dir": 5, "state": {"torque": tq}}),
              ((x, 1, -2), "steel", {"def": "wheel", "dir": 4})]
    V += [((1, 2, 0), "steel", {"def": "seat", "dir": 0}), ((2, 2, 0), "steel", {"def": "battery", "dir": 2})]
    return V


class TestWheels(CoreCase):
    """車輪は大きな円盤。ローターの先に付けると駆動輪（A-53）"""

    def car(self, tq):
        w = self.world()
        p, up = self.ground(w, 1.0)
        c = Construct.from_voxels(w.registry, rotor_car(tq), p + up * 0.5, np.eye(3), size=0.5, name="車")
        w.add_construct(c)
        w.player.pos = c.pos.mean(0) + np.array([5.0, 0, 0])
        self.run_for(w, 1.0)
        return w, c

    def test_rotor_wheels_drive(self):
        w, c = self.car(-1.0)
        ra = w.addon("rail")
        self.assertEqual(len(ra._wheels(c)), 4)
        self.assertTrue(all(r[2] is not None for r in ra._wheels(c)), "ローターの先の車輪")
        seat = next(i for i, d in enumerate(c.devs) if d and d["def"] == "seat")
        x0 = c.center_of_mass().copy()
        w.player.seated = (c.id, tuple(c.cells[seat]))
        w.input_keys = {"w"}
        self.run_for(w, 3.0)
        x1 = c.center_of_mass().copy()
        self.assertGreater(float(x1[0] - x0[0]), 1.0, "W でローターが回り、前（操縦席の向き）へ走る")
        self.assertLess(abs(float(x1[2] - x0[2])), 0.5, "まっすぐ")
        w.input_keys = set()
        self.run_for(w, 2.0)
        x2 = c.center_of_mass().copy()
        self.run_for(w, 1.0)
        self.assertLess(float(np.linalg.norm(c.center_of_mass() - x2)), 0.1, "離すとローターが止まり、車も止まる")

    def test_torque_zero_rolls_free(self):
        out = {}
        for tq in (0.0, -1.0):
            w, c = self.car(tq)
            c.wake(True)
            c.vel = np.asarray(c.vel, float) + np.array([2.0, 0.0, 0.0])
            x0 = c.center_of_mass().copy()
            self.run_for(w, 1.0)
            out[tq] = float(c.center_of_mass()[0] - x0[0])
        self.assertGreater(out[0.0], 1.0, "トルク 0 の車輪は自由に転がる")
        self.assertLess(out[-1.0], 0.6, "止まったローターの車輪は転がらない")


class TestMegalopolis(CoreCase):
    """大都市圏 MOD：大きな街 2 つ・工業地帯・複線の線路・電車"""

    def mega(self):
        import sys
        sys.path.insert(0, str(paths.MODS))
        from megalopolis.code.addon import MegaAddon
        from main.world import World, default_bodies
        from test_core import CFG
        self.world(planets=default_bodies("terra", False, False), full_rigid=True)   # 新しいワールドと同じ（電車は関節つき剛体。A-55）
        w = World("t", CFG, addons=[MegaAddon()]).load()
        return w, w.addon("megalopolis")

    def test_plan(self):
        from megalopolis.code import plan
        w, m = self.mega()
        kinds = [s["kind"] for s in m.plan["sites"]]
        for k in ("tokyo", "newyork", "industrial"):
            self.assertIn(k, kinds)
        self.assertGreater(len(m.plan["buildings"]), 1000)
        self.assertGreaterEqual(len(m.plan["lines"]), 2)       # 3 本のうち 2 本はスイッチバックで 1 本になることがある（A-41）
        # 場所はみなつながっている
        conn = {m.plan["sites"][0]["id"]}
        for _ in range(5):
            for ln in m.plan["lines"]:
                if conn & set(ln["nodes"]):
                    conn |= set(ln["nodes"])
        self.assertEqual(conn, {s["id"] for s in m.plan["sites"]})
        # 線路の真ん中の線はレールの機能に登録しない（車輪は区間のレールのブロックに乗る。A-55）
        ra = w.addon("rail")
        self.assertFalse([k for k in ra.ext if k.startswith("mega:")])
        self.assertEqual(len(m.route_tracks), len(m.plan["lines"]))
        # 線路のそばに建物は無い・高い塔がある
        pl = w.planets[0]
        LP = plan.unit(np.concatenate([ln["P"] for ln in m.plan["lines"]]))
        bd = np.array([b["dir"] for b in m.plan["buildings"]])
        near = np.arccos(np.clip(bd @ LP.T, -1, 1)).min(1) * pl.radius
        self.assertGreater(float(near.min()), plan.CLEAR)
        self.assertGreater(max(b["h"] for b in m.plan["buildings"]), 200)
        # 同じ惑星なら毎回同じ
        w2, m2 = self.mega()
        self.assertEqual([b["id"] for b in m2.plan["buildings"]][:50], [b["id"] for b in m.plan["buildings"]][:50])

    def test_segment_and_train_blocks(self):
        """A-54・A-55：線路の区間のレールはレールのブロック（枕木なし）。張り出した線路は谷側に斜めの支え・山側に擁壁。
        編成は 1 つの構築物：車輪はローターの先、車両の間はトルク 0 のヒンジ"""
        from megalopolis.code import build
        V = build.segment(10)
        self.assertEqual(sum(1 for v in V if v[2] and v[2]["def"] == "rail"), 4 * 10)
        self.assertFalse(any(m == "wood" for _, m, _ in V), "枕木は作らない")
        V = build.segment(12, kind="shelf", shelf=(1, 4.0, 3.0))
        cells = {v[0] for v in V}
        self.assertTrue(any(c[1] < -2 and c[0] > build.SEG_W // 2 for c in cells), "谷側（右）の下に支え")
        self.assertTrue(any(c[1] > 3 and c[0] == 0 for c in cells), "山側（左）に擁壁")
        V = build.train("hull_red", 3)
        hinges = [v for v in V if v[2] and v[2]["def"] == "hinge"]
        self.assertEqual(len(hinges), 2)
        self.assertTrue(all(v[2]["state"]["torque"] == 0.0 for v in hinges))
        wheels = [v for v in V if v[2] and v[2]["def"] == "wheel"]
        self.assertEqual(len(wheels), 3 * 2 * len(build.AXLE_Z))
        at = {v[0]: v for v in V}
        for (x, y, z), _, d in wheels:
            nb = at.get((x + (1 if d["dir"] == 1 else -1), y, z))
            self.assertTrue(nb and nb[2] and nb[2]["def"] == "actuator", "車輪の横にローター")
            self.assertNotIn((x, y + 1, z), at, "車輪は車体とつながらない")

    def test_lines_follow_terrain(self):
        """A-24：線路は地形に合わせて曲がり、高架・橋・切り通し・トンネルになる。地面にめり込まない。掘った所は通れる。
        A-54：平らでない所はトンネル・高架にせず、斜面に張り出した線路（レールは地面から SHELF_DEV m の中）。
        A-56：谷を渡る橋・崖に沿って下る所は除く"""
        from megalopolis.code import transit
        w, m = self.mega()
        pl = w.planets[0]
        bends, carved = [], []
        for ln in m.plan["lines"]:
            r = np.linalg.norm(ln["P"], axis=1)
            g = ln["ground"]
            self.assertEqual(len(ln["kinds"]), len(ln["P"]) - 1)
            # 谷を渡る橋・崖に沿って下る所（A-56）は高さが決まっている（高架・トンネルもある）
            fixed = np.zeros(len(r), bool)
            for kk in ("span", "ledge"):
                if len(ln.get(kk, ())) == len(r):
                    fixed |= np.asarray(ln[kk], bool)
            self.assertTrue(transit.shelf_fits(ln["P"], g, ln["water"], ln["side"], fixed), "平らでない所でトンネル・高架にならない")
            st = transit.steep_mask(ln["side"]) & ~fixed
            for i, k in enumerate(ln["kinds"]):
                if st[i] and st[i + 1] and k not in (transit.BRIDGE, transit.SHARED):
                    self.assertEqual(k, transit.SHELF, "横に傾いた所は張り出した線路")
                if k in (transit.GROUND, transit.VIADUCT):
                    self.assertLessEqual(max(g[i], g[i + 1]), min(r[i], r[i + 1]) + transit.CUT_ABOVE + 0.05, "地面にめり込まない")
                if k in (transit.CUT, transit.TUNNEL):
                    carved.append(pl.center + ln["P"][i] + ln["U"][i] * 1.8)
            T = np.diff(ln["P"], axis=0)
            T /= np.linalg.norm(T, axis=1)[:, None]
            bd = np.degrees(np.arccos(np.clip(np.sum(T[:-1] * T[1:], 1), -1, 1)))
            for c in ln.get("switchback", []):
                bd[max(c - 2, 0):c + 1] = 0.0                    # スイッチバックの折り返し（その場で向きを変える。A-41）
            bends += bd.tolist()
        # 2 本をつないだ町のまわり・スイッチバックの渡り線だけは少し急（MERGE_BEND まで）
        self.assertLess(max(bends), transit.MERGE_BEND + 0.5, "急なカーブが無い")
        self.assertGreater(max(bends), 0.3, "まっすぐではなく地形に合わせて曲がる")
        if carved:
            d = np.asarray(pl.sdf(np.array(carved)))
            self.assertTrue((d > 0).all(), "切り通し・トンネルは掘ってあって通れる")

    def test_paving(self):
        """街の道はアスファルト・区画はコンクリート・公園は草地のまま。場所どうしの道路も舗装。地表の色に出る"""
        from megalopolis.code import pave, plan
        w, m = self.mega()
        pl = w.planets[0]
        nat = pl._nat()
        T = next(s for s in m.plan["sites"] if s["kind"] == "tokyo")
        # 東京型：区画は 70 m ごと（真ん中 56 m が区画、まわり 14 m が道）
        lot = next(b for b in T["blocks"] if b[4] == "lot")
        x, z = lot[0], lot[1]
        # 街の外：縁から 600 m・どの線からも離れた所
        LP = plan.unit(np.concatenate([ln["P"] for ln in m.plan["lines"]]))
        outs = [(np.cos(a) * (T["R"] + 600.0), np.sin(a) * (T["R"] + 600.0)) for a in np.linspace(0, 2 * np.pi, 16, endpoint=False)]
        ox, oz = max(outs, key=lambda o: float(np.arccos(np.clip(LP @ plan.along(T["d"], T["F"], o[0], o[1], pl.radius), -1, 1)).min()))
        dirs = plan.along(T["d"], T["F"], np.array([x, x + 35.0, ox]), np.array([z, z, oz]), pl.radius)
        pv = nat.pave_at(dirs)
        self.assertGreater(pv[0, 0], 0.4, "区画はコンクリート（明るい灰色）")
        self.assertLess(pv[1, 0], 0.25, "道はアスファルト（暗い灰色）")
        self.assertEqual(pv[2, 3], 0.0, "街の外は塗らない")
        self.assertTrue((pv[:2, 3] > 0.99).all())
        parks = [b for s in m.plan["sites"] for b in s["blocks"] if b[4] == "park"]
        if parks:
            s = next(s for s in m.plan["sites"] if parks[0] in s["blocks"])
            self.assertEqual(nat.pave_at(plan.along(s["d"], s["F"], np.array([parks[0][0]]), np.array([parks[0][1]]), pl.radius))[0, 3], 0.0,
                             "公園は草地のまま")
        # 線路の横の道路
        # 真ん中に近く、場所（街）から離れた所（2 本の路線を直通にすると、真ん中が途中の駅の街の中になることがある：A-38）
        ln = m.plan["lines"][0]
        offs = plan.unit(plan.offset_track(ln["P"], ln["U"], pave.ROAD_SIDE + 30.0))
        far = lambda q: min(float(np.arccos(np.clip(s["d"] @ q, -1, 1))) * pl.radius - s["R"] for s in m.plan["sites"])
        i = min((k for k in range(len(offs)) if far(offs[k]) > 150.0), key=lambda k: abs(k - len(offs) // 2))
        road = plan.unit(plan.offset_track(ln["P"], ln["U"], pave.ROAD_SIDE))[i:i + 1]
        off = offs[i:i + 1]
        self.assertGreater(nat.pave_at(road)[0, 3], 0.99)
        self.assertEqual(nat.pave_at(off)[0, 3], 0.0)
        # 地表の色（近く・遠景）にも出る
        q = np.concatenate([dirs[1:2], road])
        col = pl.surface_color(q, pl.surface_radius(q), q)
        self.assertTrue((np.abs(np.asarray(col) - pave.ASPHALT[0]).max(1) < 0.06).all(), col)
        _, col = pl.far_samples(dirs[1:2])
        self.assertLess(float(np.abs(np.asarray(col)[0] - pave.ASPHALT[0]).max()), 0.06)
        # 遠景のメッシュ（点の間隔が道より広い）では、細い道は薄く広がる（ぎざぎざにしない）
        a, b = plan.offset_track(ln["P"], ln["U"], pave.ROAD_SIDE)[i], ln["P"][i + 1] - ln["P"][i]
        side = plan.unit(np.cross(ln["U"][i], b))
        row = plan.unit(np.array([a + side * k for k in np.arange(-120, 121, 40.0)]))
        _, col = pl.far_samples(row)
        mid = np.asarray(col)[3]
        self.assertGreater(float(np.abs(mid - pave.ASPHALT[0]).max()), 0.05, "40 m 間隔では道の色だけにはならない")

    def test_timeline(self):
        """A-25：路線の時刻表。各駅に止まりながら終点まで行き、折り返す。次の電車が来るまでの時間"""
        from megalopolis.code import trains as T
        tl = T.Timeline([70.0, 3000.0, 8000.0])
        ss = np.array([tl.state(t)[0] for t in np.arange(0, tl.period, 1.0)])
        self.assertAlmostEqual(ss.min(), 70.0)
        self.assertAlmostEqual(ss.max(), 8000.0)
        stopped = {tl.state(t)[3] for t in np.arange(0, tl.period, 1.0)} - {None}
        self.assertEqual(stopped, {0, 1, 2}, "どの駅にも止まる")
        self.assertLess(np.abs(np.diff(ss)).max(), T.VMAX + 0.5, "なめらかに動く")
        w0, d0 = tl.next_arrivals(1, +1, 0.0)[0]
        self.assertEqual(tl.state(w0 + 0.5)[3], 1, "言った時間に来る")
        self.assertEqual(tl.state(w0 + 0.5)[2], +1)

    def test_schedule(self):
        from megalopolis.code import addon as A
        Ln = 4000.0
        ts = np.arange(0, 1200, 0.5)
        sv = np.array([A.schedule(Ln, t, 0.0) for t in ts])
        s, v = sv[:, 0], sv[:, 1]
        self.assertGreaterEqual(s.min(), A.STOP - 1e-6)
        self.assertLessEqual(s.max(), Ln - A.STOP + 1e-6)
        self.assertLessEqual(np.abs(v).max(), A.VMAX + 1e-6)
        self.assertLess(np.abs(np.diff(s)).max(), A.VMAX * 0.5 + 0.1, "なめらかに動く")
        self.assertTrue((s == A.STOP).sum() >= int(A.DWELL / 0.5) - 1, "駅で止まる")
        self.assertTrue(np.isclose(s, Ln - A.STOP).any(), "向こうの駅まで行く")

    def test_streaming_and_trains(self):
        w, m = self.mega()
        pl = w.planets[0]
        site = next(s for s in m.plan["sites"] if s["kind"] == "tokyo")
        w.player.flying = True

        def hold(p, sec):
            for _ in range(int(sec / DT)):
                w.player.pos[:] = p
                w.player.vel[:] = 0
                w.step(DT)

        hold(pl.center + site["d"] * (pl.radius + 80), 6.0)
        mine = [cid for cid in w.constructs if str(cid).startswith(f"mb-{site['id']}-")]
        self.assertGreater(len(mine), 10, "近くの建物をブロックで置く")
        self.assertTrue(all(w.constructs[c].anchored for c in mine))
        self.assertTrue(any(str(c).startswith("ms-") for c in w.constructs), "線路の区間")
        # 電車：線路の端の駅のそばで待つと、車両が来て動く
        R, x, _ = m.route_tracks[0][0].frame(200.0)
        hold(x + R[:, 1] * 30, 1.0)
        cars = [c for c in w.constructs if str(c).startswith("mt-")]
        self.assertGreater(len(cars), 0, "近くの電車は車両を作る")
        moving = False
        for _ in range(16):
            here = {c: w.constructs[c].center_of_mass().copy() for c in w.constructs if str(c).startswith("mt-")}
            hold(x + R[:, 1] * 30, 4.0)
            if any(c in w.constructs and np.linalg.norm(w.constructs[c].center_of_mass() - p0) > 20 for c, p0 in here.items()):
                moving = True
                break
        self.assertTrue(moving, "電車が走る")
        # 保存：置いたまま手を加えていない建物・線路と電車は保存しない（近づけばまた作る）。一覧用の要約を world.json に（A-25）
        import json
        from main import native
        w.save()
        saved = json.loads((w.dir / "constructs.json").read_text(encoding="utf-8"))
        self.assertFalse(any(str(c["id"]).startswith(("mb-", "ms-", "mst-", "mt-")) for c in saved))
        s = json.loads((w.dir / "world.json").read_text(encoding="utf-8"))
        self.assertEqual(s["summary"]["constructs"], len(saved))
        # ワールドの一覧は constructs.json を開かない（大きくても速い）
        (w.dir / "constructs.json").write_text("壊れたファイル", encoding="utf-8")
        info = next(i for i in native.require().menu_list_worlds() if i["name"] == w.dir.name)
        self.assertEqual(info["constructs"], len(saved))
        self.assertFalse(info.get("broken"))
        # 離れると片付く
        hold(pl.center + site["d"] * (pl.radius + 80) + site["F"][0] * 4000.0, 3.0)
        self.assertLess(len([c for c in w.constructs if str(c).startswith(f"mb-{site['id']}-")]), len(mine))


class TestMegaLife(CoreCase):
    """A-10：大都市圏の街の暮らし（街 MOD と一緒に）。NPC・百貨店と値下げ・高い部屋・収益物件・工場の仕事"""

    def setUp(self):
        super().setUp()
        from city.code.addon import CityAddon
        from megalopolis.code.addon import MegaAddon
        from main.world import World, default_bodies
        from test_core import CFG
        self.world(planets=default_bodies("terra", False, False), mode="survival")
        self.w = World("t", CFG, addons=[CityAddon(), MegaAddon()]).load()
        self.w.step(DT)
        self.ca = self.w.addon("city")
        self.mc = [c for c in self.ca.cities.cities if "-metro-" in c.id]

    def city(self, stype):
        return next(c for c in self.mc if c.stype == stype)

    def test_districts(self):
        """店・不動産屋・部屋は大都市圏の建物の中に点在する。高層階は街でいちばん高いビルの上の階"""
        from city.code import citylife
        m = self.w.addon("megalopolis")
        self.assertEqual(sorted(c.stype for c in self.mc).count("metro"), 2)
        self.assertGreaterEqual(sorted(c.stype for c in self.mc).count("works"), 1)
        M = self.city("metro")
        self.assertTrue({"dept", "estate", "trader", "citizen"} <= {n["role"] for n in M.npcs})
        self.assertTrue(any(n.get("gossip") for n in M.npcs), "情報通がいる")
        self.assertTrue({"foreman", "worker"} <= {n["role"] for n in self.city("works").npcs})
        by = {b["id"]: b for b in m.plan["buildings"]}
        site = next(s for s in m.plan["sites"] if M.id.endswith(s["id"]))
        R = self.w.planets[0].radius
        depts = [n for n in M.npcs if n["role"] == "dept"]
        self.assertEqual(len(depts), 2)
        for n in [x for x in M.npcs if x["role"] in ("dept", "estate", "trader")]:
            b = by[n["inside"]]
            self.assertIn(b["style"], ("office", "tower", "apartment"), "既にある建物の中")
            # NPC は建物の足もとの範囲の中
            q = M.x + n["pos"] - self.w.planets[0].center
            q /= np.linalg.norm(q)
            loc = np.array([q @ site["F"][0], q @ site["F"][2]]) * R / max(q @ site["d"], 1e-9)
            self.assertLess(abs(loc[0] - b["x"]), b["w"] / 2 + 1.0)
            self.assertLess(abs(loc[1] - b["z"]), b["d"] / 2 + 1.0)
        a, b2 = (by[n["inside"]] for n in depts)
        self.assertGreater(np.hypot(a["x"] - b2["x"], a["z"] - b2["z"]), 200.0, "都心と郊外に点在")
        # 高層階：いちばん高いビル（入口が道に面している物）の上の方
        views = [h for h in M.homes if h.get("grade") == "view"]
        self.assertGreaterEqual(len(views), 2)
        tower = by[views[0]["inside"]]
        tall = sorted((b for b in m.plan["buildings"] if b["site"] == site["id"]), key=lambda b: -b["h"])[:6]
        self.assertIn(tower["id"], [b["id"] for b in tall])
        up = (M.x - self.w.planets[0].center) / np.linalg.norm(M.x - self.w.planets[0].center)
        lf = _lifts(M, views[0]["id"])
        self.assertGreater(abs(float((lf[0] - lf[1]) @ up)), tower["h"] * 0.7, "上の方の階")
        # 部屋：ふつう < 駅近 < 高層階
        price = {g: np.mean([citylife.home_price(M, h) for h in M.homes if h.get("grade") == g]) for g in ("normal", "station", "view")}
        self.assertLess(price["normal"], price["station"])
        self.assertLess(price["station"], price["view"])
        self.assertTrue(all(h.get("inside") in by for h in M.homes))

    def test_town_lines_and_street_people(self):
        """A-24：街・村なども線路でつながる（駅は街の外）。大都市の地区は道を歩く人がいる（お店の前だけでない）"""
        m = self.w.addon("megalopolis")
        towns = [ln for ln in m.plan["lines"] if ln.get("town")]
        self.assertTrue(towns, "街・村への線")
        ends = {ln[e] for ln in towns for e in ("a", "b")}
        self.assertTrue(any(str(e).startswith("t:") for e in ends))
        metro = [c for c in self.ca.cities.cities if getattr(c, "stype", "") == "metro"]
        walkers = [n for c in metro for n in c.npcs if n["role"] == "citizen"]
        self.assertGreater(len(walkers), 30, "道を歩く人")
        shops = sum(1 for c in metro for n in c.npcs if n["role"] in ("trader", "estate", "dept"))
        self.assertGreater(len(walkers), 2 * shops)

    def test_routes_signs_and_stations(self):
        """A-25：一つなぎにできる線は 1 本の路線（途中の駅に止まる）。車内・駅の案内。駅は地上（A-54：地下駅はやめた）"""
        m = self.w.addon("megalopolis")
        L = m.plan["lines"]
        self.assertTrue(any(len(ln["stations"]) >= 3 for ln in L), "何駅も通る路線")
        li = max(range(len(L)), key=lambda i: len(L[i]["stations"]))
        k = next(k for k, (lk, _) in enumerate(m.trains) if lk == li)
        texts = [m.car_text(k, t) for t in np.arange(0, 2000, 37.0)]
        self.assertTrue(any(t.startswith("次は ") for t in texts), "走っている間は次の駅")
        self.assertTrue(all("行き" in t for t in texts))
        st = m.station_text(li, 1, +1, 0.0)
        self.assertIn(L[li]["stations"][-1]["name"], st)
        self.assertTrue("後" in st or "まもなく" in st)
        # 乗り換え：同じ町を通るほかの路線の名前
        node_lines = {}
        for i, ln in enumerate(L):
            for s_ in ln["stations"]:
                node_lines.setdefault(s_["node"], set()).add(i)
        hub = next(((i, j) for i, ln in enumerate(L) for j, s_ in enumerate(ln["stations"]) if len(node_lines[s_["node"]]) > 1), None)
        if hub is not None:
            self.assertTrue(m.transfers(*hub))
            self.assertIn("乗り換え", m.station_text(hub[0], hub[1], +1, 0.0))
        # 駅は地上：ホームの上は空いている（地面が高ければ掘ってある）。地下駅の階段は無い
        pl = self.w.planets[0]
        from megalopolis.code import transit
        for ln in L:
            S = np.concatenate([[0.0], np.cumsum(np.linalg.norm(np.diff(ln["P"], axis=0), axis=1))])
            for s_ in ln["stations"]:
                self.assertNotIn("stairs", s_)
                if s_.get("alias"):
                    continue                             # alias：スイッチバックで折り返した後の同じ駅（建てない）
                p, t, u, r = transit.frame_at(ln["P"], ln["U"], S, s_["s"])
                for x in (-6.0, 6.0):
                    self.assertGreater(float(pl.sdf((pl.center + p + r * x + u * 2.0)[None])[0]), 0.0, "ホームの上は空いている")
        # 地上・高架の駅は地面まで下りる階段があり、駅までの道は階段の地面の端から始まる（A-45）
        acc = {(a_["node"], a_["line"]): a_ for a_ in m.plan["access"]}
        for ln in L:
            S = np.concatenate([[0.0], np.cumsum(np.linalg.norm(np.diff(ln["P"], axis=0), axis=1))])
            for s_ in ln["stations"]:
                for side, run, legs in s_.get("down", []):
                    p, t, u, r = transit.frame_at(ln["P"], ln["U"], S, s_["s"])
                    foot = p + r * side * (transit.STAIR_X + run) + u * (1.0 - transit.STAIR_RISE * run)
                    self.assertLess(float(pl.sdf((pl.center + foot + u * 0.3)[None])[0]), 1.0, "階段の下は地面")
                    a_ = acc.get((s_["node"], ln.get("id")))
                    if a_ is not None:
                        gap = float(np.arccos(np.clip(a_["P"][0] @ (foot / np.linalg.norm(foot)), -1, 1))) * pl.radius
                        self.assertLess(gap, 3.0, "道は階段の端から")

    def test_station_building(self):
        """都心の駅は駅ビル（壁・屋根・上の階）。工業地帯の駅はそのまま"""
        from megalopolis.code import build
        m = self.w.addon("megalopolis")
        sts = [o for o in m.objs if o["kind"] == "st"]
        self.assertTrue(any(o["big"] for o in sts) and not all(o["big"] for o in sts))
        plain, big = build.station(False), build.station(True)
        self.assertGreater(len(big), len(plain) + 3000)
        ys = [c[1] for c, _, _ in big]
        self.assertGreaterEqual(max(ys), 10 + build.STATION_TOWER[1])
        # 両端は電車が通れる（線路の上の真ん中が空いている）
        cells = {c for c, _, _ in big}
        for z in (0, build.STATION_LEN - 1):
            self.assertFalse(any((x, y, z) in cells for x in range(-3, 4) for y in range(1, 5)))

    def test_dept_sales_and_tips(self):
        from city.code import citylife, metro
        M = self.city("metro")
        p = metro.dept_prices(M, 0.0)
        quiet = next(t for t in np.arange(0, 7200, 20.0) if not metro.sale_now(M, t))
        pq = metro.dept_prices(M, quiet)
        self.assertGreater(pq["fuel"][0], citylife.prices(M)["fuel"][0], "ふだんは商人より高い")
        big = [x for s in range(12) for x in metro.sales(M, s) if x[1] >= metro.BIG_SALE]
        self.assertTrue(big, "ときどき大きな値下げ")
        res, off, a, b = big[0]
        mid = (a + b) / 2
        self.assertAlmostEqual(metro.dept_prices(M, mid)[res][0], round(metro.dept_prices(M, quiet)[res][2] * (1 - off), 2), places=1)
        # うわさ：始まる前に、情報通が教えてくれる
        gossip = next(n for n in M.npcs if n.get("gossip"))
        line = citylife.talk_line(M, gossip, self.ca, a - 60.0)
        self.assertIn("割引", line)
        self.assertEqual(metro.sales(M, 3), metro.sales(M, 3), "毎回同じ")
        # 買う
        w = self.w
        w.player.inventory["credits"] = 1000.0
        msg = self.ca.economy.dept_buy(M, "electronics", 2)
        self.assertIn("買いました", msg)
        self.assertEqual(w.player.inventory["electronics"], 2.0)
        del p

    def test_properties_pay(self):
        from city.code import metro
        eco, w = self.ca.economy, self.w
        props = metro.properties(self.ca)
        self.assertTrue({"factory", "mine", "farm"} <= {p["kind"] for p in props})
        fac = next(p for p in props if p["kind"] == "factory")
        w.player.inventory["credits"] = fac["price"] - 1
        self.assertIn("足りません", eco.buy_property(fac["id"]))
        w.player.inventory["credits"] = fac["price"] + 10
        self.assertIn("買いました", eco.buy_property(fac["id"]))
        w.time += metro.PROP_PERIOD * 2 + 5
        eco.update(5.0)
        self.assertEqual(w.player.inventory.get("electronics"), 6.0)
        self.assertAlmostEqual(w.player.inventory["credits"], 10 + 240.0, places=1)
        w2 = self.reload(w, addons=[type(self.ca)(), type(w.addon("megalopolis"))()])
        self.assertIn(fac["id"], w2.settings["economy"]["props"], "保存される")

    def test_factory_job(self):
        from city.code import metro
        eco, w = self.ca.economy, self.w
        Wk = self.city("works")
        fore = next(n for n in Wk.npcs if n["role"] == "foreman")
        self.assertTrue(any(p.get("tag", (None,))[0] == "pad" for p in Wk.parts))
        self.assertEqual(sum(1 for p in Wk.parts if p.get("tag", (None,))[0] == "machine"), len(metro.MACHINES))
        w.player.inventory["credits"] = 0.0
        eco.job_talk(Wk, fore)
        job = eco.state["job"]
        wrong = ("pad", (job["target"] + 1) % metro.N_PADS) if job["type"] == "pad" else ("machine", (job["target"] + 1) % 3)
        eco.job_act(Wk, *wrong)
        self.assertEqual(w.player.inventory["credits"], 0.0, "違う所では払われない")
        self.assertIsNotNone(metro.job_target(self.ca))
        eco.job_act(Wk, job["type"], job["target"])
        self.assertGreaterEqual(w.player.inventory["credits"], metro.JOB_PAY)
        self.assertIn("お疲れ", eco.job_talk(Wk, fore))
        self.assertIsNone(eco.state["job"])

    def test_view_room(self):
        M = self.city("metro")
        h = next(x for x in M.homes if x.get("grade") == "view")
        up = (M.x - self.w.planets[0].center) / np.linalg.norm(M.x - self.w.planets[0].center)
        lf = _lifts(M, h["id"])
        self.assertEqual(len(lf), 2, "1 階と部屋の階に 1 つずつ（同じ名前のエレベーターのブロック）")
        self.assertGreater(abs(float((lf[0] - lf[1]) @ up)), 60.0, "最上階は高い")
        # ベッドもブロック（A-31）。E で使う物の印は収納箱だけ
        beds = [bx for bl in M.blocks if "boxes" in bl for bx in bl["boxes"] if bx[5] and bx[5]["def"] == "bed"
                and bx[5]["state"]["data"]["home"] == h["id"]]
        self.assertEqual(len(beds), 1)
        self.assertEqual({p["tag"][0] for p in M.parts if p.get("tag") and p["tag"][1] == h["id"]}, {"chest"})
        self.w.player.inventory["credits"] = 1e6
        self.assertFalse(self.ca.can_use_home(h["id"]))
        d = {"state": {"data": {"home": h["id"]}}}
        self.assertIn("不動産屋", self.ca.interact_device(self.w, None, 0, d, {"behavior": "elevator"}), "借りるまで使えない")
        self.ca.economy.rent_home(M, h)
        self.assertTrue(self.ca.can_use_home(h["id"]))
        self.assertIsNone(self.ca.interact_device(self.w, None, 0, d, {"behavior": "bed"}), "借りたら本体のベッドとして使える")
        self.assertEqual(self.ca.home_id(), h["id"], "休むとその部屋が自宅")
        # 入口の階段・家具はブロック（A-31）。箱で残る家具は E で使う物（収納箱・装置）だけ
        self.assertFalse([p for p in M.parts if p["kind"] == "stair" or (p["kind"] == "furn" and not p.get("tag"))])
        st = [bl for bl in M.blocks if bl.get("kind") == "stair"]
        self.assertTrue(st)
        for bl in st:
            for c_, A, e, *_ in bl["boxes"]:
                self.assertAlmostEqual(float(e[2]) * 2, 0.5, msg="1 段 0.5 m（歩いて上れる）")


if __name__ == "__main__":
    unittest.main()


class TestFerry(CoreCase):
    """A-24：港とフェリー（海のある惑星ガイア。違う大陸の港どうしを結ぶ）"""

    def test_ports_and_ferry(self):
        from city.code.addon import CityAddon
        from megalopolis.code.addon import MegaAddon
        from megalopolis.code import build, plan
        from main.world import World, default_bodies
        from test_core import CFG
        self.world(planets=default_bodies("gaia", False, False))
        w = World("t", CFG, addons=[CityAddon(), MegaAddon()]).load()
        m = w.addon("megalopolis")
        pl = w.planets[0]
        conts = {p["cont"] for p in m.plan["ports"]}
        self.assertGreaterEqual(len(conts), 2, "大陸ごとに港")
        self.assertTrue(m.plan["ferries"], "大陸どうしをフェリーで結ぶ")
        fr = m.plan["ferries"][0]
        # 航路は海の上だけ（深さ 1 m より深い。両端の桟橋の近くは浅くてよい）
        g, wv = plan.ground(pl, plan.unit(fr["P"][5:-5]))
        self.assertTrue((wv - g > 1.0).all(), "航路は海の上")
        # 港に止まっている時刻：船尾が桟橋の先に着く
        k = 0
        tt = next(t for t in np.arange(0, 6000, 2.0) if m.ferry_s(k, t)[1] == 0.0)
        s, v = m.ferry_s(k, tt)
        self.assertAlmostEqual(s, 1.0 + build.FERRY_LEN / 2, delta=0.01)
        # 近くにいると船を作り、動かす
        R, x, t = m.ferries[k][1].frame(m.ferry_s(k, w.time)[0])
        w.player.flying = True
        for _ in range(int(1.0 / DT)):
            w.player.pos[:] = x + R[:, 1] * 30
            w.player.vel[:] = 0
            w.step(DT)
        self.assertIn("mf-0", w.constructs, "近くのフェリーは船を作る")
