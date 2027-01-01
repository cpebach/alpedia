"""vol.2 の 01 序章：白い部屋で、二号が起こされる。名前はまだ無い。"""
from cinema.look import T, WHITE
from cinema.show import C, Movie, near
from scenes import sets, sets2  # noqa: F401

M = m = Movie("v2_01_number")
m.names["nemuri"] = "二号"
sets.use(m, "white", "moon", "cabin")
N, O = dict(pos=(0, 0, 0), yaw=180), dict(pos=(0, 0, -6), yaw=0)

m.photo("moon", 0.5, sfx=[("rumble", 0, 0.6)])
m.card("二", 0.35, layout="full")
m.cut("white", C((0, 90, -70), (0, 0, 30), 30, pos2=(0, 80, -62)), dict(nemuri=N), dur=2.0, text=T("N 財団　培養棟", 0.06, 0.12, 30, (20, 20, 24), vertical=True))
m.cut("white", near("nemuri", 0.14, yaw=0), dict(nemuri=dict(N, expr="closed", expr2="half", at=0.5)), dur=1.3, aspect=2.39, sfx=[("heart", 0.2, 1.0)])
m.cut("white", near("omiku", 0.34, yaw=-24, pitch=-12, fov=32, x=-0.15), dict(omiku=dict(O, expr="smile")), ("omiku", "おはよう二号。よく眠れたかい。初めてだろう眠るのも起きるのも"))
m.cut("white", near("nemuri", 0.36, yaw=22, x=0.16), dict(nemuri=dict(N, expr="half")), ("nemuri", "一号は"), after=0.5)
m.white("一号", 0.35, layout="full")
m.cut("white", C((2.6, 1.5, -13), (-0.5, 1.4, -1), 34), dict(omiku=dict(O, pose="sweep"), nemuri=N), ("omiku", "逃げたよ。笑いながらね"))
m.photo("cloud_b", 0.25)
m.cut("white", near("omiku", 0.3, yaw=30, roll=10, x=0.16), dict(omiku=dict(O, pose="chest", expr="calm")), ("omiku", "きみには月を一つあげよう。好きに組み立てて国にしなさい"))
m.card("国", 0.35, layout="full")
m.cut("white", near("nemuri", 0.4, yaw=-34, pitch=-16, fov=38, x=-0.16), dict(nemuri=dict(N, pose="crane", expr="calm")), ("nemuri", "作ったあとはどうする"), after=0.45)
m.cut("white", near("omiku", 0.12, yaw=0, y=0.02), dict(omiku=dict(O, expr="calm", expr2="smirk", at=0.4)), dur=1.0, aspect=2.39, sfx=[("tick", 0, 0.8), ("tick", 0.5, 0.8)])
m.cut("white", C((-8, 0.5, -16), (0, 3, 10), 46, roll=-10), dict(omiku=dict(O, yaw=180), nemuri=N), ("omiku", "それは記録に残さなくていい。どうせ誰かが覚えている"))
m.white("二号二号二号", 0.35, layout="tile", size=90)
m.photo("wire", 0.2, sfx=[])
m.cut("cabin", C((0, 0.9, 44), (0, 0.9, 0), 14, fov2=10), dict(nemuri=dict(pose="stand", pos=(0, 0, 0), yaw=0)), dur=1.3, sfx=[("rumble", 0, 0.8)])
m.cut("moon", C((-160, 30, -300), (40, 110, 400), 40, pos2=(-140, 24, -280)), dur=2.4, text=T("月　海と呼ばれる砂漠", 0.06, 0.12, 30, WHITE, vertical=True))
m.cut("moon", C((0, 0.6, -26), (4, 24, 60), 54), dict(nemuri=dict(path=lambda t: ((0.8, 0, -14 + t * 1.2), 0)), omiku=dict(path=lambda t: ((-1.4, 0, -12 + t * 1.2), 0))), dur=1.8, sfx=[("step", k * 0.5, 0.8) for k in range(4)])
m.cut("moon", near("nemuri", 0.34, yaw=-20, pitch=-14, fov=34, x=-0.15), dict(nemuri=dict(pos=(0, 0, 0), yaw=180, expr="calm")), ("nemuri", "ばらばらだ"), after=0.6)
m.cut("moon", C((-9, 1.0, -24), (6, 16, 40), 44), dict(nemuri=dict(pos=(0, 0, 0), yaw=180), omiku=dict(pos=(-3, 0, 1), yaw=180)), ("omiku", "だから仕事があるんだよ。採決は要らない"), off=True)
m.card("ALPEDIA", 1.2, sfx=[("bell", 0, 0.8)])
m.red("二号", 1.2, sfx=[("clang", 0, 0.9)])
m.card("", 0.4, sfx=[])
