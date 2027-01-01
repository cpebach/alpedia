"""vol.3 の 04 第4章：百一票。通った三分後に、戦争が戻ってくる。"""
from cinema.look import RED, T, WHITE  # noqa: F401
from cinema.show import C, Movie, near  # noqa: F401
from scenes import sets, sets2, sets3  # noqa: F401

M = m = Movie("v3_04_vote")
sets.use(m, "chamber", "masks", "salon")
S, K = dict(pos=(0, 0, 0), yaw=180), dict(pos=(3, 0, 1), yaw=180)

m.card("採決", 0.5, sfx=[("tok", 0, 1.0)])
m.cut("chamber", C((0, 34, -44), (0, 2, 6), 48, pos2=(0, 30, -40)), dict(siyama=S), dur=2.2, text=T("定数二百", 0.06, 0.12, 30, WHITE, vertical=True))
for s in ("九十八", "九十九", "百"):
    m.card(s, 0.3, layout="full", sfx=[("tick", 0, 1.0)])
m.cut("chamber", near("siyama", 0.13, yaw=0), dict(siyama=dict(S, expr="worry")), dur=1.0, aspect=2.39, sfx=[("heart", 0, 1.0), ("heart", 0.6, 1.0)])
m.white("百一", 0.9, sfx=[("bell", 0, 1.0)])
m.cut("chamber", C((9, 1.2, -12), (0, 12, 30), 52, roll=8), dict(siyama=S, kensu=K), dur=1.3)
m.cut("chamber", near("siyama", 0.32, yaw=-22, x=-0.15), dict(siyama=dict(S, expr="smile")), ("siyama", "通った。人を数えて初めて良かったと思えた"), after=0.3)
m.card("一分", 0.35)
m.card("二分", 0.35)
m.card("三分", 0.35, fg=RED)
m.cut("chamber", C((0, 0.4, -8), (0, 24, 40), 60), dur=0.9, sfx=[("bigboom", 0, 1.0), ("zap", 0.3, 0.7)])
m.red("警報", 0.35, layout="full")
m.cut("masks", C((60, -30, -240), (-40, 20, 300), 44, roll=-10), dur=1.7, hide=("burst", "art"), text=T("帝国艦隊", 0.06, 0.12, 30, WHITE, vertical=True), sfx=[("rumble", 0, 0.9)])
m.cut("chamber", near("kensu", 0.34, yaw=24, x=0.16), dict(kensu=dict(K, pose="fist", expr="glare")), ("kensu", "三分だあ？仕出しの弁当より早えじゃねえか"))
m.photo("eye", 0.2, sfx=[("shutter", 0, 0.6)])
m.cut("chamber", near("siyama", 0.28, yaw=18, x=0.14), dict(siyama=dict(S, pose="think", expr="glare")), ("siyama", "早すぎる。票を数えながら待っていた者がいる"))
m.cut("salon", C((0, 24, 10), (0, 0, 40), 48, roll=12), dur=1.0, sfx=[("bell", 0.2, 0.4)])
m.card("乾杯", 0.4)
m.cut("chamber", near("kensu", 0.3, yaw=-26, pitch=-8, x=-0.16), dict(kensu=dict(K, expr="smirk")), ("kensu", "俺は上へ行く。おめえさんは下を頼まあ"))
m.cut("chamber", C((-4, 1.3, -10), (1, 5, 20), 52), dict(siyama=dict(S, yaw=0), kensu=dict(path=lambda t: ((3, 0, 1 - t * 1.6), 180))), dur=1.6, sfx=[("step", k * 0.45, 0.9) for k in range(4)])
m.card("一票が三分", 0.9, fg=RED, sfx=[("clang", 0, 0.9)])
