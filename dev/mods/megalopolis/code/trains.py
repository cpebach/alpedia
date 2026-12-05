"""電車の時刻表（A-25）：路線（何駅も通る）を、各駅に止まりながら終点まで行き、終点で隣の線路に移って折り返す。

- 線路 0（線の右側）は s が増える向き（a → b）、線路 1 は減る向き（b → a）。終点で止まっている間に隣の線路へ移る。
- 路線の長さに応じて何編成も走らせる（同じ時刻表を等しい間をあけて。向きごとに 1 本の線路なのでぶつからない）。
- 位置・次の駅・各駅に次の電車が来るまでの時間は、ワールドの時刻だけで決まる（保存しない）。
"""
import numpy as np

VMAX, ACC = 33.0, 0.7
DWELL_MID, DWELL_END = 20.0, 30.0     # 途中の駅・終点で止まる時間（秒）
SWITCH = 12.0                         # 終点で隣の線路へ移るのにかける時間（止まっている間の真ん中）
TRAIN_EVERY = 9000.0                  # 路線の長さこの m ごとに 1 編成（少なくとも 1）
CARS = 3


def run_time(d):
    """d m を止まった所から止まった所まで走る時間と、走り方 f(tt) → (進んだ m, 速さ)"""
    d_acc = VMAX * VMAX / (2 * ACC)
    if d < 2 * d_acc:
        t_acc = np.sqrt(d / ACC)
        t_run, vpk = 2 * t_acc, ACC * t_acc
    else:
        t_acc = VMAX / ACC
        t_run, vpk = 2 * t_acc + (d - 2 * d_acc) / VMAX, VMAX

    def f(tt):
        if tt < t_acc:
            return 0.5 * ACC * tt * tt, ACC * tt
        if tt > t_run - t_acc:
            r = t_run - tt
            return d - 0.5 * ACC * r * r, ACC * r
        return 0.5 * ACC * t_acc * t_acc + vpk * (tt - t_acc), vpk
    return t_run, f


class Timeline:
    """1 つの路線の 1 周（往復）の時刻表"""

    def __init__(self, stops, same=()):
        self.stops = list(stops)               # 駅の s（線路の真ん中に沿った長さ）
        self.same = set(same)                  # i：止まる所 i と i+1 は同じ駅（スイッチバックで折り返す。A-41）
        k = len(self.stops) - 1
        ev = []                                # (始まり, 長さ, 種類, …)
        t = 0.0
        order = [(i, +1) for i in range(k)] + [(i, -1) for i in range(k, 0, -1)]
        for i, d in order:
            term = i in (0, k)
            dwell = DWELL_END if term else DWELL_MID
            ev.append((t, dwell, "dwell", i, d))
            t += dwell
            j = i + d
            if min(i, j) in self.same:
                # 折り返し：その場で向きを変える（線路の上では折り返した後の同じ所へ移るだけ）
                sj = self.stops[j] - self.stops[i]
                tr, f = 0.0, (lambda tt, sj=sj: (abs(sj), 0.0))
            else:
                tr, f = run_time(abs(self.stops[j] - self.stops[i]))
            ev.append((t, tr, "run", i, d, j, f))
            t += tr
        self.ev = ev
        self.period = t

    def state(self, t):
        """時刻 t の (s, 速さ（符号つき）, 向き, 止まっている駅 or None, 次の駅, 線路の混ぜ具合 0〜1（0：向きの線路）)"""
        tt = t % self.period
        for e in self.ev:
            if e[0] <= tt < e[0] + e[1] or e is self.ev[-1]:
                break
        if e[2] == "dwell":
            _, dur, _, i, d = e
            k = len(self.stops) - 1
            blend = 0.0
            if i in (0, k):
                # 終点：着いた線路（逆向き）から出ていく線路へ、止まっている間の真ん中で移る
                a = (tt - e[0] - (dur - SWITCH) / 2) / SWITCH
                blend = 1.0 - float(np.clip(a, 0.0, 1.0))
            return self.stops[i], 0.0, d, i, i + d, blend
        _, dur, _, i, d, j, f = e
        x, v = f(tt - e[0])
        return self.stops[i] + d * x, d * v, d, None, j, 0.0

    def next_arrivals(self, i, d, t):
        """駅 i の向き d の線路のホームに、次に電車が着くまでの秒と、その電車が出ていく向き（近い順。1 周の中で）。
        終点では、着いて折り返す電車（出ていく向きが逆）も入る"""
        tt = t % self.period
        k = len(self.stops) - 1
        out = []
        for e in self.ev:
            if e[2] == "dwell" and e[3] == i and (i in (0, k) or e[4] == d):
                out.append(((e[0] - tt) % self.period, e[4]))
        return sorted(out)


def trains_for(length):
    return max(1, int(np.ceil(length / TRAIN_EVERY)))
