"""vol.2 の 08 エピローグ：骨だけのアマツ。完成するころの話と、三つ目の番号。"""
from cinema.look import RED, T, WHITE
from cinema.show import C, Movie, near
from scenes import sets, sets2  # noqa: F401

M = m = Movie("v2_08_amatsu")
sets.use(m, "bones", "calc", "white", "cabin", "plain")
N, K, S, E = (dict(pos=(x, 0, z), yaw=0) for x, z in ((0, 17), (-3.2, 16), (3.0, 16.5), (5.6, 15)))
SLEEP = dict(pose="float", expr="closed", tilt=14, pos=(0, 0.1, 0))

m.card("星", 0.4, layout="full")
m.cut("bones", C((0, 3.0, -40), (0, 150, 1000), 46, pos2=(0, 3.0, -34)), dict(nemuri=N, kingi=K, sirotsu=S, nekosa=E), dur=2.8, text=T("ガイア高軌道", 0.06, 0.12, 30, WHITE, vertical=True))
m.cut("bones", C((-700, 330, 1100), (100, 330, 2100), 50, pos2=(-640, 340, 1160)), dur=2.0, sfx=[("zap", 0.5, 0.3), ("zap", 1.2, 0.3)])
m.cut("calc", near("rutero", 0.34, yaw=-22, x=-0.15, pitch=-8), dict(rutero=dict(pos=(0, 0, 0), yaw=180, pose="fist", expr="angry")), ("rutero", "動かせるのよ都市は！外側に推進ブロックを並べたんだから！"))
m.red("動く都市", 0.4)
m.cut("calc", near("rutero", 0.3, yaw=26, roll=10, x=0.14), dict(rutero=dict(pos=(0, 0, 0), yaw=180, pose="arms_up", expr="cry")), ("rutero", "笑ったのよ全員！いつか泣いて使うくせに！"))
m.cut("bones", near("sirotsu", 0.34, yaw=160, pitch=-8, x=0.16), dict(sirotsu=dict(S, yaw=180, pose="point", expr="joy")), dur=0.9)
m.cut("bones", near("sirotsu", 0.34, yaw=-22, pitch=-8, x=-0.15), dict(sirotsu=dict(S, yaw=180, expr="grin")), ("sirotsu", "あそこに八十万人も住むと？よかねえ。お祭りのごたる"))
m.cut("bones", near("kingi", 0.34, yaw=24, x=0.16), dict(kingi=dict(K, yaw=180, pose="smoke", expr="calm")), ("kingi", "できあがるころにゃあわしらもええ年じゃ"), after=0.5)
m.photo("cloud_b", 0.25)
m.cut("bones", near("nemuri", 0.32, yaw=-20, x=-0.15, pitch=-6), dict(nemuri=dict(N, yaw=180, expr="calm")), ("nemuri", "三十年だ。そのころには誰かがこの国を裁けるようになっている"))
m.card("三十年", 0.4)
m.cut("bones", C((-10, 1.3, 20.5), (0, 1.7, 16.2), 34), dict(nemuri=dict(N, yaw=-60), kingi=dict(K, yaw=-60), sirotsu=dict(S, yaw=-60)), ("kingi", "誰が来るんかのう"), after=0.5)
m.cut("bones", near("nemuri", 0.24, yaw=10, push=0.12, x=0.06), dict(nemuri=dict(N, yaw=180, expr="calm", expr2="smile", at=0.6)), ("nemuri", "知らない。だが席は一つ空けてある"), after=0.8)
m.cut("bones", C((0, 2.2, 6), (0, 170, 1000), 50), dict(nemuri=N, kingi=dict(K, pose="smoke"), sirotsu=dict(S, pose="wave"), nekosa=E), dur=1.6, still="oil", sfx=[("bell", 0, 0.7)])
m.card("", 0.7, sfx=[])
m.cut("white", C((60, 46, -60), (0, 0, 14), 16), dur=1.4, sfx=[("tick", 0, 0.8), ("tick", 0.7, 0.8)])
for s, d in (("一", 0.25), ("二", 0.25), ("三", 0.6)):
    m.white(s, d, layout="full")
m.cut("cabin", C((0, 0.9, 52), (0, 0.9, 0), 12, fov2=9), dict(towa=SLEEP), dur=2.0, sfx=[("rumble", 0, 0.5)])
m.cut("cabin", near("towa", 0.26, yaw=0, roll=14), dict(towa=dict(SLEEP)), dur=1.3, aspect=2.39, sfx=[("heart", 0.2, 1.0)])
m.cut("plain", C((0, 40, -900), (420, 640, 1800), 26), dur=1.6, hide=("pod",), t0=0.4, sfx=[("rumble", 0, 0.8)])
m.card("それでも", 1.0, fg=RED, sfx=[("clang", 0, 0.9)])
m.card("", 0.5, sfx=[])
