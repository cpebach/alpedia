"""vol.3 の 01 序章：夜会。金の広間で、戦争の値段が静かに決まっていく。"""
from cinema.look import RED, T, WHITE  # noqa: F401
from cinema.show import C, Movie, near  # noqa: F401
from scenes import sets, sets2, sets3  # noqa: F401

M = m = Movie("v3_01_soiree")
sets.use(m, "salon", "house", "masks")
S, D = dict(pos=(0, 0, 0), yaw=180), dict(pos=(-4.2, 0, 2.0), yaw=0)
SH = dict(flat=(0.0, 0.0, 0.0), line=False)

m.card("夜会", 0.6, sfx=[("bell", 0, 0.7)])
m.cut("salon", C((0, 1.3, -46), (0, 9, 40), 40, pos2=(0, 1.3, -40)), dict(siyama=dict(path=lambda t: ((0, 0, -22 + t * 1.2), 0))), dur=2.6, text=T("停戦から四か月", 0.06, 0.12, 30, WHITE, vertical=True), sfx=[("step", k * 0.55, 0.7) for k in range(4)])
m.card("二十三", 0.3, layout="full")
m.cut("salon", near("siyama", 0.34, yaw=-24, x=-0.15), dict(siyama=dict(S, expr="half")), ("siyama", "縁談の席は三人。椅子は二十三。数が合わない夜は客のほうを疑え"))
m.cut("salon", C((16, 22, -14), (0, 0, 30), 46, roll=10), dur=1.3, sfx=[("tick", 0, 0.9)])
m.card("銀行", 0.25)
m.card("造船", 0.25)
m.card("議席", 0.25)
m.photo("wire", 0.3)
m.cut("salon", C((-7.4, 1.5, -1.2), (-4.0, 1.1, 4), 42), dict(donachi=dict(D, pos=(-4.2, 0, 1.7), pose="piano", expr="calm")), dur=1.6, sfx=[("bell", 0.2, 0.5), ("bell", 0.8, 0.5)])
m.cut("salon", near("donachi", 0.34, yaw=-28, x=-0.15), dict(donachi=dict(D, pose="piano", expr="closed")), ("donachi", "三つの机が同じ歌を歌っている。歌詞は「もう一度」だ"))
m.white("もう一度", 0.35)
m.cut("masks", C((0, 10, -260), (0, 0, 300), 40), dur=1.2, hide=("burst", "art"), sfx=[("rumble", 0, 0.5)])
m.card("戦争", 0.35, fg=RED, layout="full")
m.cut("salon", near("siyama", 0.3, yaw=22, x=0.15, pitch=-6), dict(siyama=dict(S, pose="think", expr="glare")), ("siyama", "停戦は四か月。軍債の償還は五か月目。わたしは数字だけは読めるように育てられた"))
m.cut("salon", C((0, 0.5, -9), (0, 7, 30), 50), dict(siyama=dict(S, yaw=0, **SH)), dur=1.1, sfx=[("step", 0.3, 0.8)])
m.photo("eye", 0.25, sfx=[("shutter", 0, 0.6)])
m.cut("salon", near("siyama", 0.13, yaw=0), dict(siyama=dict(S, expr="calm", expr2="half", at=0.5)), dur=1.0, aspect=2.39, sfx=[("heart", 0, 1.0)])
m.card("名簿", 0.4)
m.cut("house", C((0, 1.2, -26), (0, 5, 14), 36), dur=1.6, text=T("わたしの家", 0.06, 0.12, 30, WHITE, vertical=True), sfx=[("tick", 0, 0.9), ("tok", 0.8, 0.9)])
m.cut("salon", near("siyama", 0.34, yaw=-34, x=-0.16), dict(siyama=dict(S, pose="chest", expr="smirk")), ("siyama", "靴は走りやすい物を履いてきた。……逃げるためだと思うだろう。わたしもまだ迷っている"), after=0.5)
m.card("夜会", 0.9, fg=RED, sfx=[("clang", 0, 0.9)])
