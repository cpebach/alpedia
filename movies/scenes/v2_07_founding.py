"""vol.2 の 07 第9章：建国の演説。怖い顔の練習と、本番。"""
from cinema.look import RED, T, WHITE
from cinema.show import C, Movie, near
from scenes import sets, sets2  # noqa: F401

M = m = Movie("v2_07_founding")
sets.use(m, "rally", "hq", "nocturne")
TOP = (0, 17, 48.4)
N = dict(pos=TOP, yaw=180)
B = dict(pos=(0, 0, 0), yaw=0)

m.card("建国", 0.5, sfx=[("bell", 0, 0.8)])
m.cut("rally", C((0, 6, -190), (0, 46, 80), 46, pos2=(0, 6, -176)), dict(nemuri=N), dur=2.4, text=T("月　建国の日", 0.06, 0.12, 30, WHITE, vertical=True))
m.cut("nocturne", near("sirotsu", 0.34, yaw=-22, x=-0.15), dict(sirotsu=dict(B, pose="lean_in", expr="grin")), ("sirotsu", "総統もっと怖か顔！もっと！それは眠か顔！"))
m.cut("nocturne", near("nemuri", 0.3, yaw=12, x=0.1), dict(nemuri=dict(B, expr="half", expr2="angry", at=0.6)), ("nemuri", "これでどうだ"), after=0.6)
m.cut("nocturne", near("kingi", 0.36, yaw=24, roll=10, x=0.15), dict(kingi=dict(B, pose="smoke", expr="smirk")), ("kingi", "腹の痛い顔じゃ。まあ遠目なら悪もんに見えるわ"))
m.red("悪", 0.35, layout="full")
m.cut("rally", C((1.6, 19.4, 52.5), (0, 6, -60), 56), dict(nemuri=N), dur=1.8, sfx=[("step", 0, 0.9), ("step", 0.6, 0.9)])
m.cut("rally", near("nemuri", 0.36, yaw=-24, pitch=-22, fov=42, x=-0.15), dict(nemuri=dict(N, pose="sweep", expr="glare")), ("nemuri", "雨の都。嵐の都。晴れの都。今日からこの月は一つの国だ"))
for s in ("雨", "嵐", "晴"):
    m.card(s, 0.22, layout="full")
m.cut("rally", near("nemuri", 0.3, yaw=22, pitch=-16, roll=-10, x=0.14), dict(nemuri=dict(N, pose="chest", expr="glare")), ("nemuri", "隣を憎む者は隣ではなくわたしを憎め。全員ぶん預かる"))
m.card("預かる", 0.35)
m.cut("rally", C((15, 20, 32), (0, 18.6, 48.4), 26, roll=-8), dict(nemuri=dict(N, pose="sweep")), dur=1.4, aspect=2.39)
m.cut("rally", near("nemuri", 0.12, yaw=0), dict(nemuri=dict(N, expr="glare", expr2="calm", at=0.5)), dur=1.0, aspect=2.39, sfx=[("heart", 0, 1.0)])
m.cut("rally", near("nemuri", 0.34, yaw=-12, pitch=-26, fov=46, x=-0.1), dict(nemuri=dict(N, pose="point_up", expr="calm")), ("nemuri", "議事を始める。最初の議題。この国の名前"), after=0.5)
m.card("帝国", 1.0, bg=RED, fg=(8, 8, 10), sfx=[("clang", 0, 1.0)])
m.cut("rally", C((0, 17.4, 36), (0, 30, 72), 56), dict(nemuri=dict(N, pose="arms_up")), dur=1.6, sfx=[("rumble", 0, 0.8)])
m.cut("rally", C((-7, 20.2, 39), (1, 23, 60), 52), dict(nemuri=N), dur=1.3, still="oil", sfx=[("shutter", 0, 0.7)])
m.cut("nocturne", near("nekosa", 0.32, yaw=-20, x=-0.14), dict(nekosa=dict(B, pose="chest", expr="worry")), ("nekosa", "憲章の最後の条は小さい字です。いつか総統なしで動くこと"))
m.white("いつか", 0.5, size=60)
m.cut("hq", C((0, 1.6, -60), (0, 30, 60), 44), dict(nemuri=dict(path=lambda t: ((0, 0, -20 + t * 1.2), 0))), dur=1.9, sfx=[("step", k * 0.55, 1.0) for k in range(4)])
m.cut("hq", near("nemuri", 0.34, yaw=30, x=0.17), dict(nemuri=dict(pos=(0, 24.0, 57.9), yaw=180, pose="throne", expr="calm")), ("nemuri", "硬い椅子だ。長く座るものじゃないな"), after=0.6)
m.cut("hq", C((0, 25, -10), (0, 36, 70), 46, fov2=40), dict(nemuri=dict(pos=(0, 24.5, 58.3), yaw=180, pose="throne")), dur=1.8)
m.card("長く", 0.5)
