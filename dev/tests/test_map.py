"""A-27 のテスト：操縦席のホットバー（キーだけでは推進機が動かない）・マップの訪れた場所と路線・軌道マップ。

    python -m unittest discover -s tests -p test_map.py -v      （dev フォルダで）
"""
import unittest

import numpy as np

from test_core import CoreCase, DT
from main.hooks import Addon


def thruster_rig():
    """操縦席・バッテリー・タンク・バルブ・推進機 2 つ（上向き）・切り離し"""
    tank = {"def": "tank", "dir": 2, "state": {"contents": {"fuel": 800.0}}}
    return [((0, 0, 0), "steel", {"def": "seat", "dir": 4}), ((1, 0, 0), "steel", {"def": "battery", "dir": 2}),
            ((2, 0, 0), "steel", tank), ((3, 0, 0), "steel", {"def": "valve", "dir": 2}),
            ((3, -1, 0), "steel", {"def": "thruster", "dir": 2, "name": "左"}),
            ((4, 0, 0), "steel", {"def": "thruster", "dir": 2, "name": "右"}),
            ((0, -1, 0), "steel", {"def": "decoupler", "dir": 3}), ((0, -2, 0), "steel", None)]


class TestSeatBar(CoreCase):
    def sit(self, w, c):
        i = next(k for k, d in enumerate(c.devs) if d and d["def"] == "seat")
        w.player.seated = (c.id, tuple(int(v) for v in c.cells[i]))

    def lit(self, c):
        return sum(1 for d in c.devs if d and d["def"] == "thruster" and d["state"].get("lit"))

    def test_keys_alone_do_not_fire_thrusters(self):
        w = self.world(gravity_scale=0.0)
        c = self.put(w, thruster_rig(), extra=40.0)
        self.sit(w, c)
        w.input_keys = {"space"}
        w.msgs.clear()
        w.key_pressed("space")
        self.run_for(w, 0.5)
        self.assertEqual(self.lit(c), 0, "キーだけでは点かない")
        self.assertTrue(any("動作が設定されていません" in m for _, m in w.msgs))

    def test_hotbar_group_toggles_thrusters(self):
        w = self.world(gravity_scale=0.0)
        c = self.put(w, thruster_rig(), extra=40.0)
        self.sit(w, c)
        items = w.seat_bar_items()
        grp = next(e for e in items if e["kind"] == "group" and e["type"] == "thruster")
        self.assertEqual(grp["count"], 2)
        self.assertIn("上へ押す", grp["label"])
        self.assertTrue(any(e["kind"] == "stage" for e in items))
        self.assertFalse(any(e["type"] in ("seat", "tank", "battery") for e in items), "動かせない物は出さない")
        self.assertTrue(w.seat_bar_set(0, grp))
        w.key_pressed("1")
        self.run_for(w, 0.5)
        self.assertEqual(self.lit(c), 2)
        self.assertEqual(w.seat_bar_state(w.seat_bar()[0]), "ON")
        v_up = float(c.velocity()[1])
        self.assertGreater(v_up, 0.1, "上へ押す")
        w.key_pressed("1")
        self.run_for(w, 0.5)
        self.assertEqual(self.lit(c), 0)
        # 保存して読み直しても欄は残る（操縦席の state）
        w2 = self.reload(w)
        c2 = w2.constructs[c.id]
        self.sit(w2, c2)
        self.assertEqual(w2.seat_bar()[0]["label"], grp["label"])

    def test_hotbar_stage_fires_decoupler(self):
        w = self.world(gravity_scale=0.0)
        c = self.put(w, thruster_rig(), extra=40.0)
        self.sit(w, c)
        stage = next(e for e in w.seat_bar_items() if e["kind"] == "stage")
        w.seat_bar_set(2, stage)
        n0 = len(w.constructs)
        w.key_pressed("3")
        w.step(DT)
        self.assertEqual(len(w.constructs), n0 + 1, "次の段を切り離す")

    def test_program_key_is_bound(self):
        w = self.world(gravity_scale=0.0)
        V = thruster_rig() + [((1, 1, 0), "steel", {"def": "computer", "dir": 2, "state": {"script": "k.py", "running": True}})]
        self.script(w, "k.py", "def tick(api, dt):\n    if 'space' in api.input:\n        pass\n")
        c = self.put(w, V, extra=40.0)
        self.sit(w, c)
        self.assertIn("space", w.bound_keys(c))
        w.msgs.clear()
        w.key_pressed("space")
        self.assertFalse(any("動作が設定されていません" in m for _, m in w.msgs))
        w.key_pressed("w")
        self.assertTrue(any("W: このキーには" in m for _, m in w.msgs))


class Places(Addon):
    name = "places_test"

    def __init__(self, a, b):
        self.a, self.b = a, b

    def map_places(self, world):
        return [{"id": "t:a", "name": "A村", "kind": "village", "planet": 0, "pos": self.a.tolist(), "radius": 50.0},
                {"id": "t:b", "name": "B港", "kind": "port", "planet": world.planets[0], "pos": self.b.tolist(), "radius": 50.0}]

    def map_routes(self, world):
        return [{"id": "r:ab", "name": "AB線", "kind": "rail", "a": "t:a", "b": "t:b", "planet": 0,
                 "pts": [self.a.tolist(), self.b.tolist()]}]

    def map_detail(self, world, pid):
        return ["テストの場所"] if str(pid).startswith("t:") else None


class TestMapPlaces(CoreCase):
    def test_visit_marks_places(self):
        w0 = self.world()
        p, up = self.ground(w0, 2.0)
        side = np.cross(up, [1.0, 0, 0])
        a, b = p, p + side * 500.0
        w = self.world(addons=[Places(a, b)])
        w.player.pos = a.copy()
        w.player.vel = np.zeros(3)
        w.msgs.clear()
        self.run_for(w, 1.2)
        vis = w.settings.get("visited") or {}
        self.assertIn("t:a", vis)
        self.assertNotIn("t:b", vis)
        self.assertTrue(any("A村" in m for _, m in w.msgs))
        self.assertEqual([p_["planet"] for p_ in w.map_places()], [0, 0])
        self.assertEqual(list(w.map_detail("t:a")), ["テストの場所"])
        w.player.pos = b.copy()
        self.run_for(w, 1.2)
        self.assertIn("t:b", w.settings["visited"])
        w2 = self.reload(w, addons=[Places(a, b)])
        self.assertTrue(w2.is_visited("t:a") and w2.is_visited("t:b"), "保存される")


class TestOrbitMap(CoreCase):
    def test_orbit_values(self):
        w = self.world(gravity_scale=1.0, planets=[{"def": "terra", "position": [0, 0, 0], "craters": []},
                                                   {"def": "luna", "position": [0, 0, 60000], "craters": []}])
        pl = w.planets[0]
        p, up = self.ground(w, 2.0)
        w.player.pos = p
        w.player.vel = np.zeros(3)
        d = w.orbit_map()
        self.assertEqual(len(d["bodies"]), 2)
        self.assertEqual(d["bodies"][1]["parent"], 0)
        self.assertGreater(len(d["bodies"][1]["path"]), 100)
        cr = d["craft"]
        self.assertEqual(cr["frame"], 0)
        self.assertTrue(cr["impact"], "止まっていれば落ちる")
        # 円軌道の速さを与えると Ap ≒ Pe
        r = float(np.linalg.norm(p - pl.center)) + 500.0
        mu = pl.gm * w.settings.get("gravity_scale", 1.0)
        w.player.pos = pl.center + up * r
        side = np.cross(up, [1.0, 0, 0])
        w.player.vel = side / np.linalg.norm(side) * np.sqrt(mu / r)
        cr = w.orbit_map()["craft"]
        self.assertLess(cr["e"], 0.01)
        self.assertAlmostEqual(cr["ap"], cr["pe"], delta=r * 0.02)
        self.assertFalse(cr["impact"])
        self.assertIsNotNone(cr["period"])


if __name__ == "__main__":
    unittest.main()
