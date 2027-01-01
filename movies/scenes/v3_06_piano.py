"""vol.3 の 06 第6章：左肩。敵だった人の癖を、いちばんよく知っている。"""
from cinema.look import RED, T, WHITE  # noqa: F401
from cinema.show import C, Movie, near  # noqa: F401
from scenes import sets, sets2, sets3  # noqa: F401

M = m = Movie("v3_06_piano")
sets.use(m, "hull", "white", "tower", "cockpit")
D, K = dict(pos=(0, 0, 0), yaw=180), dict(pos=(0, 0, 0), yaw=180)

m.card("写し", 0.5)
m.cut("hull", C((-70, 8, -70), (10, 12, 10), 42), dur=1.9, t0=2.0, hide=("shots",), text=T("アマツの甲板", 0.06, 0.12, 30, WHITE, vertical=True), sfx=[("rumble", 0, 0.7)])
m.cut("cockpit", near("donachi", 0.34, yaw=-20, x=-0.14), dict(donachi=dict(D, yaw=0, pose="helm", expr="worry")), ("donachi", "その左肩。きみの左肩だ。でもきみは病院にいる"))
m.card("左へ", 0.25)
m.card("半拍", 0.3)
m.cut("hull", C((-52, 20, -36), (20, 10, 4), 48, roll=10), dur=1.5, t0=20.0, sfx=[("zap", 0.1, 0.7), ("boom", 0.6, 0.8, -0.4), ("boom", 1.1, 0.8, 0.3)])
m.cut("tower", near("kingi", 0.34, yaw=22, x=0.15), dict(kingi=dict(K, pose="sit", expr="smirk")), ("kingi", "わしゃあ点滴つけて寝とるわ。そりゃあ偽もんじゃ"))
m.card("遅れない", 0.4, layout="full")
m.cut("cockpit", near("donachi", 0.13, yaw=0), dict(donachi=dict(D, yaw=0, pose="helm", expr="calm", expr2="closed", at=0.5)), dur=1.3, aspect=2.39, sfx=[("heart", 0, 1.0), ("heart", 0.7, 1.0)])
m.photo("wire", 0.25)
m.cut("white", C((-6, 1.2, -9), (0, 1.3, 2), 32), dict(donachi=dict(D), kingi=dict(pos=(1.8, 0, 2.5), yaw=200, pose="sit")), dur=1.2, sfx=[("tick", 0, 0.8)])
m.cut("cockpit", near("donachi", 0.3, yaw=24, x=0.15), dict(donachi=dict(D, yaw=0, pose="helm", expr="glare")), ("donachi", "本物は煙草のぶんだけ左が遅れる。これは楽譜だ。演奏じゃない"))
m.cut("hull", C((0, 30, -60), (0, 9, 0), 40, roll=-12), dur=1.5, t0=40.0, hide=("shots",), sfx=[("clang", 0.4, 1.0), ("bigboom", 0.6, 0.9)])
m.white("", 0.4, sfx=[("hit", 0, 1.0)])
m.card("", 0.6, sfx=[])
m.cut("tower", C((5, 1.4, -9), (0, 8, 30), 44), dict(kingi=dict(K, yaw=0, pose="sit")), dur=1.6)
m.cut("tower", near("kingi", 0.3, yaw=-24, x=-0.15), dict(kingi=dict(K, pose="sit", expr="half")), ("kingi", "よう聴き分けたのう。気色悪いわ"), after=0.5)
m.cut("cockpit", near("donachi", 0.34, yaw=-30, x=-0.16), dict(donachi=dict(D, yaw=0, pose="helm", expr="smile")), ("donachi", "三年も撃ち合ったからね。友達の足音と同じだよ"), after=0.6)
m.card("花瓶", 0.35)
m.card("来週も", 0.9, fg=RED, sfx=[("bell", 0, 0.8)])
