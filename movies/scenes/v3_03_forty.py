"""vol.3 の 03 第3章：四千八十一人。連盟の側から見た四十隻の夜。"""
from cinema.look import RED, T, WHITE  # noqa: F401
from cinema.show import C, Movie, near  # noqa: F401
from scenes import sets, sets2, sets3  # noqa: F401

M = m = Movie("v3_03_forty")
sets.use(m, "court", "fleet", "orbit", "bridge_u", "chamber")
K = dict(pos=(0, 0, 0), yaw=180)

m.card("再審問", 0.5, sfx=[("tok", 0, 1.0)])
m.cut("court", C((0, 46, -62), (0, 0, 4), 42), dict(kensu=K), dur=2.0, text=T("三十年後", 0.06, 0.12, 30, WHITE, vertical=True), sfx=[("tok", 0.2, 0.9), ("tok", 0.9, 0.9)])
m.cut("court", near("kensu", 0.34, yaw=-22, x=-0.15), dict(kensu=dict(K, pose="hips", expr="smirk")), ("kensu", "箱が喋りてえってんなら喋らせてやんな"))
m.white("再生", 0.35, sfx=[("tick", 0, 1.0)])
m.cut("fleet", C((-620, 120, -360), (-200, 0, 200), 42, pos2=(-600, 110, -340)), dur=1.8, hide=("rain", "burst", "lumi"), text=T("三十年前", 0.06, 0.12, 30, WHITE, vertical=True), sfx=[("rumble", 0, 0.6)])
m.card("突入せよ", 0.35, fg=RED, layout="full")
m.card("確認は不要", 0.4)
m.cut("bridge_u", C((0, 1.1, -15), (0, 10, 20), 46), dict(kensu=dict(K, yaw=0)), dur=1.4, sfx=[("heart", 0.2, 0.9)])
m.cut("orbit", C((-30, 20, -120), (0, -900, 1600), 40), dur=1.3, sfx=[])
m.card("洗濯物", 0.45)
m.cut("bridge_u", near("kensu", 0.3, yaw=22, x=0.15), dict(kensu=dict(K, expr="calm")), ("kensu", "ありゃあ街だ。洗濯物が干してあらあ"), after=0.5)
for s in ("四十", "四千", "四千八十一"):
    m.card(s, 0.28, layout="full")
m.cut("bridge_u", near("kensu", 0.34, yaw=-20, pitch=-10, x=-0.15), dict(kensu=dict(K, pose="sweep", expr="shock")), ("kensu", "全艦降りろ！数を数えろ！一人でも足りねえうちは沈めるな！"))
m.red("弁を開け", 0.4)
m.cut("fleet", C((-560, 40, -120), (-240, 0, 160), 50, roll=14), dur=1.4, t0=1.0, hide=("rain", "lumi"), sfx=[("bigboom", 0.1, 0.9), ("boom", 0.7, 0.8, -0.4)])
m.photo("sea", 0.35)
m.cut("bridge_u", near("kensu", 0.12, yaw=0), dict(kensu=dict(K, expr="calm", expr2="closed", at=0.5)), dur=1.3, aspect=2.39, sfx=[("heart", 0, 1.0), ("heart", 0.9, 0.8)])
m.card("全員います", 0.9, sfx=[])
m.cut("court", C((3, 1.2, -8), (0, 12, 30), 50), dict(kensu=dict(K, yaw=0)), dur=1.6)
m.cut("court", near("kensu", 0.34, yaw=30, x=0.16), dict(kensu=dict(K, expr="half")), ("kensu", "俺があすこで助けたのは味方だけだ。褒められる筋じゃねえ"), after=0.5)
m.cut("court", near("kensu", 0.3, yaw=-12, x=-0.1), dict(kensu=dict(K, expr="smile")), ("kensu", "……街のほうは向こうが勝手に助かったのよ"), after=0.7)
m.card("四〇八一", 0.9, fg=RED, sfx=[("bell", 0, 0.8)])
