"""04 第9章：発進。聞こえていないと思って好きなことを言うサクラと、つながったままの無線。"""
from cinema.look import T, WHITE
from cinema.show import C, Movie, near
from scenes import sets

M = m = Movie("04_launch")
sets.use(m, "dock", "cockpit", "orbit", "tower")
S = dict(pos=(0, 0, 0), yaw=0)
T_ = dict(pos=(0, 0, -0.1), yaw=0, pose="helm")

for s, d in (("三", 0.3), ("二", 0.3), ("一", 0.3)):
    m.card(s, d, layout="full")
m.cut("dock", C((5, 0.8, 26), (0, 22, 54), 66), dur=1.6, t0=-0.4, sfx=[("bigboom", 0.2, 1.0)], shake=1)
m.photo("fire", 0.25, grade={}, sfx=[])
m.red("発進", 0.4)
m.cut("dock", C((-26, 0.7, -34), (4, 44, 54), 60), dict(sakura=dict(S, pose="look_up")), dur=1.5, t0=1.4)
m.cut("dock", near("sakura", 0.36, yaw=20, pitch=-24, fov=46, roll=10), dict(sakura=dict(S, pose="crane", expr="shock")), ("sakura", "ほんまに飛んどるやん！直したん知ってるけどほんまに飛んどるやん！"), t0=8)
m.cut("cockpit", near("towa", 0.4, yaw=-30, x=-0.16, pitch=4), dict(towa=dict(T_, expr="calm")), dur=1.0)
m.cut("dock", near("sakura", 0.8, yaw=-14, pitch=12, x=0.1), dict(sakura=dict(S, pose="wave_big", expr="joy")), ("sakura", "聞こえてへんなあれは！ほな好きなこと言うで！"), t0=8)
m.white("すきなこと", 0.4, vertical=True)
m.cut("dock", near("sakura", 0.34, yaw=30, pitch=-6, x=0.16), dict(sakura=dict(S, pose="hips", expr="grin")), ("sakura", "名前つけたんうちやからな！忘れたら承知せえへんで！"), t0=8)
m.cut("dock", near("sakura", 0.24, yaw=-20, roll=-8, x=-0.1), dict(sakura=dict(S, pose="fist", expr="cry")), ("sakura", "お腹すいたら帰ってきいや！すいてへんでも帰ってきいや！"), t0=8)
m.cut("dock", C((0, 420, -260), (0, 0, 0), 2.4), dict(sakura=dict(S, pose="arms_up")), ("sakura", "寂しいわアホー！！"), t0=8, after=0.6)
m.card("寂", 0.45, layout="full")
m.photo("cloud_a", 0.3, sfx=[])
m.cut("cockpit", C((0, 1.1, 8.6), (0, 1.1, 0), 24), dict(towa=dict(T_)), dur=1.2)
m.cut("cockpit", near("towa", 0.3, yaw=14, x=0.18, pitch=-4), dict(towa=dict(T_, expr="calm", expr2="smile", at=0.8)), ("towa", "聞こえた"), after=1.0)
m.cut("dock", near("sakura", 0.2, yaw=0, y=0.02), dict(sakura=dict(S, expr="shock")), dur=0.7, t0=8, sfx=[("static", 0, 0.6)], aspect=2.39)
m.red("聞こえていた", 0.5)
m.cut("tower", C((1.5, 0.5, -5.2), (-0.4, 2.3, 10), 40), dict(mikaga=dict(pos=(0, 0, -1.0), yaw=0, pose="shrug", flat=(0, 0, 0), line=False)), ("mikaga", "無線がつながったままって言うの忘れてた。忘れ物ってこれだね"))
m.cut("dock", C((-90, 1.4, -40), (0, 8, 0), 20), dict(sakura=dict(S, pose="hold_head")), ("sakura", "先に言うてえや！！"), t0=8, after=0.5)
m.cut("orbit", C((0, 14, 0), (6, 4, 300), 48, fov2=42), dur=2.4)
m.photo("sea", 0.3, sfx=[])
m.cut("cockpit", near("towa", 0.36, yaw=-72, pitch=-6, fov=30, x=-0.2), dict(towa=dict(T_)), ("towa", "行ってくる"), after=0.9)
m.cut("orbit", C((160, 120, -100), (60, 20, 420), 16, fov2=34), dur=2.4, t0=3, text=T("月まで", 0.9, 0.2, 90, WHITE, vertical=True))
m.card("", 0.3, sfx=[])
