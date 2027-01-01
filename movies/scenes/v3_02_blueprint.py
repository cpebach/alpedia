"""vol.3 の 02 第2章：片道。自分の設計した物の使い道を、設計者が知る。"""
from cinema.look import RED, T, WHITE  # noqa: F401
from cinema.show import C, Movie, near  # noqa: F401
from scenes import sets, sets2, sets3  # noqa: F401

M = m = Movie("v3_02_blueprint")
sets.use(m, "atelier", "white", "plain", "house")
D, S = dict(pos=(0, 0, 2), yaw=180), dict(pos=(3, 0, 1), yaw=200)

m.card("発注書", 0.5)
m.cut("atelier", C((0, 1.4, -24), (0, 9, 30), 44, pos2=(0, 1.4, -20)), dict(dabai=D), dur=2.2, text=T("工房", 0.06, 0.12, 30, WHITE, vertical=True), sfx=[("clang", 0.4, 0.5), ("clang", 1.3, 0.4)])
m.cut("atelier", near("dabai", 0.34, yaw=-22, x=-0.15), dict(dabai=dict(D, pose="look_down", expr="worry")), ("dabai", "品名、救命艇。数量一。体重四十二キロ"))
m.card("備考", 0.3)
m.white("片道", 0.8, sfx=[("hit", 0, 0.9)])
m.cut("plain", C((-60, 30, -160), (0, 40, 400), 40), dur=1.2, hide=("pod",), sfx=[("rumble", 0, 0.6)])
m.photo("fire", 0.25, sfx=[])
m.cut("plain", C((7, 1.2, -9), (0, 1, 0), 34, roll=12), dur=1.1, hide=("fall",))
m.cut("atelier", near("dabai", 0.28, yaw=24, x=0.15), dict(dabai=dict(D, expr="sad")), ("dabai", "救命艇に片道って書いてあったんです。読んだはずなのに"), after=0.5)
m.card("一回目の質問", 0.4)
m.cut("white", C((-8, 1.3, -9), (0, 1.4, 2), 32), dict(dabai=dict(pos=(0, 0, 0), yaw=180, pose="stand"), omiku=dict(pos=(0, 0, -5), yaw=0)), dur=1.0, sfx=[("tick", 0, 0.9)])
m.cut("white", near("omiku", 0.3, yaw=-20, x=-0.14), dict(omiku=dict(pos=(0, 0, 0), yaw=180, expr="smile")), ("omiku", "救命です。とても軽い人が乗ります"))
m.card("二回目の質問", 0.5)
m.card("", 0.8, sfx=[])
m.cut("atelier", near("dabai", 0.12, yaw=0), dict(dabai=dict(D, expr="sad", expr2="closed", at=0.6)), dur=1.3, aspect=2.39, sfx=[("heart", 0, 1.0), ("heart", 0.8, 1.0)])
m.cut("atelier", near("dabai", 0.32, yaw=-28, pitch=-6, x=-0.16), dict(dabai=dict(D, expr="calm")), ("dabai", "僕は運が悪いです。でもこれは運じゃないです。聞かなかったんです"), after=0.6)
m.cut("atelier", C((0, 24, -4), (0, 0, 6), 46, roll2=18), dict(dabai=D, siyama=S), dur=1.3)
m.card("印", 0.3, layout="full")
m.cut("atelier", near("siyama", 0.32, yaw=20, x=0.15), dict(siyama=dict(S, yaw=180, pose="chest", expr="sad")), ("siyama", "艦と鶴。毎朝この印を踏んで学校へ行った"))
m.cut("house", C((0, 0.3, -18), (0, 3, 14), 42), dur=1.3, sfx=[("tok", 0.2, 1.0), ("tok", 0.9, 1.0)])
m.red("頼んだのは", 0.4)
m.cut("atelier", near("siyama", 0.26, yaw=-8, x=-0.06), dict(siyama=dict(S, yaw=180, expr="glare")), ("siyama", "わたしの家だ"), after=0.9)
m.cut("atelier", near("dabai", 0.34, yaw=30, x=0.17), dict(dabai=dict(D, pose="shrug", expr="half")), ("dabai", "……お茶いれますね。たぶんこぼしますけど"), after=0.5)
m.card("二回聞け", 0.8, fg=RED, sfx=[("bell", 0, 0.7)])
