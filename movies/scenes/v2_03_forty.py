"""vol.2 の 03 第3章：四十隻が互いにぶつかって沈んだ日と、撃たなかった艦。"""
from cinema.look import RED, T, WHITE
from cinema.show import C, Movie, near
from scenes import sets, sets2  # noqa: F401

M = m = Movie("v2_03_forty")
sets.use(m, "forty", "cockpit", "moon", "bridge_u")
S = dict(pos=(0, 0, -0.1), yaw=0, pose="helm")
W = dict(pos=(1.6, 0, 0), yaw=-110)
N = dict(pos=(-1.6, 0, 0), yaw=110)
BLACK = dict(flat=(0.0, 0.0, 0.0), line=False)

m.card("四十", 0.35, layout="full")
m.cut("forty", C((0, 330, -760), (0, 0, 0), 46, pos2=(0, 300, -700)), dur=2.2, hide=("burst",), text=T("三日前　ガイアと月のあいだ", 0.06, 0.12, 30, WHITE, vertical=True))
m.cut("cockpit", near("sirotsu", 0.28, yaw=-18, x=-0.12, pitch=6), dict(sirotsu=dict(S, expr="grin")), ("sirotsu", "四十隻で一隻ば囲んだ！勝ったばい！少尉三日目で勝ったばい！"))
m.card("一隻", 0.35)
m.cut("forty", C((-250, 26, -120), (20, 0, 20), 34), dur=1.4, hide=("burst",), sfx=[("whoosh", 0, 0.8)])
m.cut("bridge_u", C((0.8, 1.0, -9), (0, 5, 20), 40), dict(kensu=dict(pos=(0, 0, 0), yaw=180, pose="hips", **BLACK)), dur=1.1, sfx=[("heart", 0, 0.9)])
m.cut("cockpit", near("sirotsu", 0.28, yaw=18, roll=12, x=0.14), dict(sirotsu=dict(S, expr="wide")), ("sirotsu", "避けんと？撃たんと？なんで真ん中ば通ると？"))
m.red("近い", 0.35, layout="full")
m.cut("forty", C((420, 60, -420), (200, 0, 60), 40), dur=1.6, t0=3.6, sfx=[("boom", 0.4, 1.0, 0.4), ("boom", 0.9, 0.8, -0.3)])
m.cut("forty", C((0, 620, -10), (0, 0, 0), 44, roll2=16), dur=2.2, t0=4.6, sfx=[("bigboom", 0, 1.0), ("boom", 0.6, 0.8, -0.5), ("boom", 1.2, 0.8, 0.5)])
for s in ("三十", "二十", "十"):
    m.card(s, 0.25, layout="full")
m.cut("cockpit", near("sirotsu", 0.34, yaw=-30, pitch=8, roll=-14, x=-0.16), dict(sirotsu=dict(S, expr="shock")), ("sirotsu", "待って！味方！そっちは味方！！"), sfx=[("alarm", 0, 0.5)])
m.photo("fire", 0.3, grade={}, sfx=[("burn", 0, 0.7)])
m.card("一", 0.6, layout="full", sfx=[])
m.cut("forty", C((395, 14, -46), (-60, 0, 10), 40), dur=2.0, t0=9.0, hide=("ring", "burst"), sfx=[("rumble", 0, 0.5)])
m.cut("bridge_u", near("kensu", 0.5, yaw=34, pitch=-10, x=0.16), dict(kensu=dict(pos=(0, 0, 0), yaw=180, pose="crane", **BLACK)), ("kensu", "おうチビ。帰れ帰れ。弾がもったいねえ"), after=0.4)
m.cut("cockpit", near("sirotsu", 0.13, yaw=0), dict(sirotsu=dict(S, expr="wide", expr2="worry", at=0.5)), dur=1.1, aspect=2.39, sfx=[("heart", 0, 1.0), ("heart", 0.7, 0.8)])
m.photo("sea", 0.3)
m.cut("moon", C((0, 1.1, -11), (0, 9, 40), 46), dict(sirotsu=W, nemuri=N), dur=1.2)
m.cut("moon", near("sirotsu", 0.32, yaw=20, x=0.16), dict(sirotsu=dict(W, pose="look_down", expr="sad")), ("sirotsu", "撃てたとに撃たんで笑いよった。なんでやろか"), after=0.5)
m.cut("moon", near("nemuri", 0.34, yaw=-22, pitch=-8, x=-0.16), dict(nemuri=dict(N, expr="calm")), ("nemuri", "三十九隻は敵にやられたんじゃない。互いの位置を知らなかった"))
m.card("三十九隻", 0.45, fg=RED)
m.cut("moon", near("nemuri", 0.26, yaw=12, x=0.1), dict(nemuri=dict(N, expr="glare")), ("nemuri", "ぶつからない艦隊が要る"), after=0.6)
m.cut("moon", near("sirotsu", 0.34, yaw=-26, roll=8, x=-0.14), dict(sirotsu=dict(W, pose="salute", expr="cry")), ("sirotsu", "うちが作るばい。ぜったい作るばい"), after=0.5)
m.card("零から", 0.6)
