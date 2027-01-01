"""vol.2 の 04 第5章：寄せ集めの艦に黒を塗って、黒鉄艦隊が発つ。"""
from cinema.look import RED, T, WHITE
from cinema.show import C, Movie, near
from scenes import sets, sets2  # noqa: F401

M = m = Movie("v2_04_fleet")
sets.use(m, "rise", "yard", "bridge_e")
Y = 3.4
N, K, S, E = (dict(pos=(x, Y, -30), yaw=180) for x in (0, -3, 3, 5.5))
G = dict(pos=(0, 0, 0), yaw=180)

m.card("黒", 0.35, layout="full")
m.cut("rise", C((0, 30, -330), (0, 40, 300), 44, pos2=(0, 30, -300)), dur=2.2, text=T("月　静かの海", 0.06, 0.12, 30, WHITE, vertical=True))
m.cut("yard", near("kingi", 0.36, yaw=-24, pitch=-12, fov=34, x=-0.15), dict(kingi=dict(G, pose="smoke", expr="smirk")), ("kingi", "胴は雨の都。腹は嵐の都。尻は晴れの都の払い下げじゃ"))
for a in ("雨", "嵐", "晴"):
    m.card(a, 0.22, layout="full")
m.cut("yard", near("nekosa", 0.34, yaw=22, x=0.16), dict(nekosa=dict(G, pose="think", expr="worry")), ("nekosa", "寸法が全部違います！前代未聞の千差万別です！でも飛びます！"))
m.red("飛ぶ", 0.4)
m.cut("rise", C((-3, 4.5, -40), (3, 12, 40), 48), dict(nemuri=N, kingi=K, sirotsu=S, nekosa=E), dur=1.5)
m.cut("rise", near("sirotsu", 0.34, yaw=-20, pitch=-10, x=-0.15), dict(sirotsu=dict(S, pose="salute", expr="grin")), ("sirotsu", "全艦お互いの位置ば三回ずつ確認！四回でもよか！"))
m.white("右よし左よし上よし", 0.35, layout="tile", size=60)
m.cut("rise", near("nemuri", 0.3, yaw=16, x=0.14), dict(nemuri=dict(N, expr="calm")), ("nemuri", "議題。発進。反対は"), after=0.6)
m.cut("rise", near("nemuri", 0.12, yaw=0), dict(nemuri=dict(N, expr="calm", expr2="glare", at=0.5)), dur=0.9, aspect=2.39, sfx=[("heart", 0, 1.0)])
m.cut("rise", C((0, 3, -60), (0, 60, 150), 46, shake=0.1), dur=2.0, t0=1.4, sfx=[("rumble", 0, 1.0), ("launch", 0.3, 0.9)])
m.cut("rise", C((-240, 8, 40), (60, 90, 220), 48), dur=1.7, t0=3.4, sfx=[("rumble", 0, 1.0), ("launch", 0, 0.7, -0.4)])
m.cut("rise", C((0, 5, 150), (0, 200, 152), 64, roll2=14), dur=1.4, t0=3.6, aspect=2.39, sfx=[("rumble", 0, 1.0)])
m.cut("rise", near("kingi", 0.3, yaw=26, roll=12, x=0.14), dict(kingi=dict(K, pose="look_up", expr="wide")), ("kingi", "沈んだ都市が飛びよる。七つともじゃ"), after=0.4)
m.card("七つの都市", 0.4)
m.cut("rise", C((-3, 3.9, -23.5), (0.6, 7.5, -36), 44), dict(nemuri=dict(N, yaw=0, pose="look_up"), kingi=dict(K, yaw=0, pose="look_up"), sirotsu=dict(S, yaw=0, pose="arms_up")), dur=1.3, still="oil", sfx=[("bell", 0, 0.7)])
m.cut("rise", near("sirotsu", 0.32, yaw=24, pitch=-14, fov=36, x=0.15), dict(sirotsu=dict(S, pose="arms_up", expr="joy")), ("sirotsu", "ぶつからん！一隻もぶつからん！"), after=0.4)
m.cut("rise", C((0, 220, -420), (0, 330, 300), 46, fov2=40), dur=2.2, t0=8.4, sfx=[("rumble", 0, 0.8)])
m.cut("rise", near("nemuri", 0.34, yaw=-24, pitch=-16, fov=36, x=-0.15), dict(nemuri=dict(N, pose="crane", expr="smile")), ("nemuri", "可決だ"), after=0.6)
m.card("黒鉄艦隊", 1.0, bg=RED, fg=(8, 8, 10), sfx=[("clang", 0, 1.0)])
