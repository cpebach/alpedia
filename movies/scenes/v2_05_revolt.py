"""vol.2 の 05 第6章：身内から撃たれた夜。撃ち落とすが、撃ち返さない。"""
from cinema.look import RED, T, WHITE
from cinema.show import C, Movie, near
from scenes import sets, sets2  # noqa: F401

M = m = Movie("v2_05_revolt")
sets.use(m, "volley", "bridge_e", "moon", "nocturne")
N, S = dict(pos=(-2, 0, 0), yaw=180), dict(pos=(2, 0, 0), yaw=180)
NE = dict(pos=(0, 0, 0), yaw=0)

m.card("内紛", 0.45)
m.cut("volley", C((0, 3, -120), (0, 60, 60), 52), dict(nemuri=N, sirotsu=S), dur=1.8, t0=0.4, sfx=[("zap", 0.1, 0.6, -0.4), ("boom", 0.4, 0.8, 0.3), ("boom", 1.0, 0.8, -0.3)], text=T("議場", 0.06, 0.12, 30, WHITE, vertical=True))
m.cut("volley", near("sirotsu", 0.34, yaw=-22, x=-0.15, pitch=-8), dict(sirotsu=dict(S, pose="point", expr="shock")), ("sirotsu", "まだ来る！あれ撃ちよるとは第三艦隊ばい！"), hide=("rain",))
m.red("身内", 0.4, layout="full")
m.cut("volley", C((-150, 90, -90), (0, 40, 30), 46, roll=12), dur=1.5, t0=2.0, sfx=[("zap", 0, 0.7), ("boom", 0.3, 0.8, -0.4), ("boom", 0.8, 0.8, 0.4)])
m.cut("nocturne", near("nekosa", 0.32, yaw=20, x=0.15), dict(nekosa=dict(NE, pose="think", expr="worry")), ("nekosa", "残り四十！三十！計算は合っています合っていてほしいです！"))
for s in ("四〇", "三〇", "一〇"):
    m.card(s, 0.22, layout="full")
m.cut("volley", C((10, 2, -10), (-30, 90, 90), 62), dur=1.3, t0=4.2, aspect=2.39, sfx=[("zap", 0.1, 0.7), ("bigboom", 0.5, 0.9)])
m.card("", 0.6, sfx=[])
m.cut("volley", C((0, 1.2, -16), (0, 12, 60), 50), dict(nemuri=N, sirotsu=S), dur=1.5, hide=("rain",), sfx=[("step", 0.8, 0.5)])
m.cut("volley", near("sirotsu", 0.3, yaw=26, x=0.16), dict(sirotsu=dict(S, expr="glare")), ("sirotsu", "止まった。いまなら当たる。うち外さんよ"), hide=("rain",), after=0.5)
m.card("報復", 0.35)
m.cut("volley", near("nemuri", 0.12, yaw=0), dict(nemuri=dict(N, expr="half")), dur=0.9, aspect=2.39, hide=("rain",), sfx=[("heart", 0, 1.0)])
m.photo("fire", 0.2, grade={}, sfx=[])
m.photo("eye", 0.25, sfx=[("shutter", 0, 0.6)])
m.cut("volley", near("nemuri", 0.34, yaw=-24, pitch=-10, x=-0.15), dict(nemuri=dict(N, expr="calm")), ("nemuri", "撃ち返せば勝つ。勝てばあの都市は地図から消える"), hide=("rain",))
m.cut("moon", C((-260, 20, -380), (40, 60, 300), 22), dur=1.2, sfx=[("rumble", 0, 0.4)])
m.card("百回め", 0.45, fg=RED)
m.cut("volley", near("sirotsu", 0.26, yaw=-10, x=-0.1), dict(sirotsu=dict(S, pose="look_down", expr="sad")), ("sirotsu", "じゃあどげんすると"), hide=("rain",), after=0.5)
m.cut("volley", near("nemuri", 0.3, yaw=18, x=0.14), dict(nemuri=dict(N, pose="crossed", expr="calm")), ("nemuri", "ばらす。人は残して艦だけだ"), hide=("rain",), after=0.5)
m.cut("volley", near("kingi", 0.38, yaw=-28, pitch=-14, fov=36, x=-0.14), dict(kingi=dict(pos=(0, 0, 6), yaw=180, pose="smoke", expr="smirk")), ("kingi", "呼んだかいのう"), hide=("rain",), after=0.5)
m.cut("volley", C((0, 1, -20), (0, 12, 50), 46), dict(nemuri=dict(N, yaw=180), sirotsu=dict(S, yaw=180), kingi=dict(path=lambda t: ((0, 0, 4 - t * 1.3), 180))), dur=1.6, hide=("rain",), sfx=[("step", k * 0.5, 0.9) for k in range(3)])
m.card("解体者", 0.9, sfx=[("clang", 0, 1.0)])
