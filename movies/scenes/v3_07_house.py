"""vol.3 の 07 第7章：十二歩。灯りのない広間を、椅子まで歩く。"""
from cinema.look import RED, T, WHITE  # noqa: F401
from cinema.show import C, Movie, near  # noqa: F401
from scenes import sets, sets2, sets3  # noqa: F401

M = m = Movie("v3_07_house")
sets.use(m, "house", "salon", "orbit", "grand")
S = dict(pos=(0, 0, -11), yaw=180)
SW = dict(pos=(0, 0, 8), yaw=180)
SH = dict(flat=(0.0, 0.0, 0.0), line=False)

m.card("十二歩", 0.6, sfx=[("tok", 0, 1.0)])
m.cut("house", C((0, 1.3, -24), (0, 5, 14), 38, pos2=(0, 1.3, -21)), dict(siyama=dict(path=lambda t: ((0, 0, -11 + t * 1.1), 0))), dur=2.6, sfx=[("step", k * 0.6, 1.0) for k in range(4)])
for s in ("一", "二", "三"):
    m.card(s, 0.25, layout="full", sfx=[("step", 0, 1.0)])
m.cut("house", near("siyama", 0.32, yaw=-22, x=-0.15), dict(siyama=dict(S, expr="calm")), ("siyama", "子どものころこの床は海だと思っていた。落ちたら叱られるから"))
m.photo("sea", 0.35)
m.cut("house", C((12, 20, -10), (0, 0, 6), 42, roll=12), dict(siyama=dict(pos=(0, 0, 0), yaw=0)), dur=1.3, sfx=[("tick", 0, 0.9), ("tok", 0.7, 0.9)])
for s in ("七", "八", "九"):
    m.card(s, 0.22, layout="full", sfx=[("step", 0, 1.0)])
m.cut("house", C((-5, 1.0, 3), (1, 3, 14), 44), dict(siyama=dict(SW, yaw=0, **SH)), dur=1.3)
m.card("父さん", 0.5)
m.cut("house", near("siyama", 0.28, yaw=18, x=0.14), dict(siyama=dict(SW, expr="sad")), ("siyama", "補償金の積立は開戦の二年前からだった。父さんの字で"), after=0.5)
m.cut("house", C((0, 2.4, 9.5), (0, 3.2, 13.5), 30), dur=1.2, sfx=[("tok", 0.1, 1.0), ("tok", 0.8, 1.0)])
m.card("四パーセント", 0.5)
m.card("誤差", 0.35, fg=RED, layout="full")
m.cut("salon", C((0, 20, -20), (0, 0, 40), 44), dur=1.0, sfx=[("bell", 0.2, 0.4)])
m.cut("house", near("siyama", 0.12, yaw=0), dict(siyama=dict(SW, expr="sad", expr2="glare", at=0.6)), dur=1.3, aspect=2.39, sfx=[("heart", 0, 1.0), ("heart", 0.8, 1.0)])
m.cut("house", near("siyama", 0.34, yaw=-28, x=-0.16), dict(siyama=dict(SW, pose="chest", expr="calm")), ("siyama", "本の言葉はもう借りない。うちの名前から読むよ"), after=0.7)
m.white("十二", 0.5, sfx=[("bell", 0, 0.9)])
m.cut("house", C((0, 1.3, 11), (0, 3, -14), 42), dict(siyama=dict(path=lambda t: ((0, 0, 7 - t * 1.5), 180))), dur=1.9, sfx=[("step", k * 0.45, 0.9) for k in range(4)])
m.card("もう半分は", 0.4)
m.cut("grand", C((-380, 200, -260), (20, 40, 640), 44, pos2=(-350, 190, -230)), dur=1.9, hide=("ally", "fire"), text=T("夜想曲", 0.9, 0.12, 30, WHITE, vertical=True), sfx=[("rumble", 0, 1.0)])
m.card("ノクターン", 0.9, fg=RED, sfx=[("bigboom", 0, 0.8)])
