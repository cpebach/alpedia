"""vol.2 の 02 第1章：解体屋キンギが、番号に名前をつける。"""
from cinema.look import RED, T, WHITE
from cinema.show import C, Movie, near
from scenes import sets, sets2  # noqa: F401

M = m = Movie("v2_02_breaker")
m.names["nemuri"] = "二号"
sets.use(m, "yard", "white", "moon")
K, N = dict(pos=(-2.4, 0, 8), yaw=100), dict(pos=(2.4, 0, 8), yaw=-100)

m.photo("fire", 0.35, grade={}, sfx=[("burn", 0, 0.7)])
m.card("解体", 0.4)
m.cut("yard", C((0, 2, -46), (0, 16, 80), 46, pos2=(0, 2, -40)), dict(kingi=K, nemuri=N), dur=2.2, text=T("月　解体場", 0.06, 0.12, 30, WHITE, vertical=True), sfx=[("clang", 0.4, 0.5)])
m.cut("yard", near("kingi", 0.36, yaw=-24, pitch=-12, fov=34, x=-0.15), dict(kingi=dict(K, pose="smoke", expr="smirk")), ("kingi", "ええ仕事じゃ。壊さずにばらす奴は十年ぶりに見たわ"))
m.cut("yard", near("nemuri", 0.34, yaw=20, x=0.17), dict(nemuri=dict(N, expr="half")), ("nemuri", "言われたとおりにしただけだ"))
m.cut("yard", near("kingi", 0.3, yaw=26, roll=10, x=0.14), dict(kingi=dict(K, pose="hips", expr="grin")), ("kingi", "それができん奴が月を九十九回こわしたんじゃろうが"))
m.red("九十九", 0.35)
m.cut("yard", C((50, 60, -30), (0, 4, 50), 34, roll=-12), dict(kingi=K, nemuri=N), ("kingi", "ほいで名前は。番号じゃのうて"))
m.card("名前", 0.35)
m.cut("white", C((-7, 1.3, -10), (0, 1.4, 1), 34), dict(nemuri=dict(pos=(0, 0, 0), yaw=180)), dur=0.5, sfx=[("tick", 0, 0.9)])
m.cut("yard", near("nemuri", 0.28, yaw=-16, x=-0.14), dict(nemuri=dict(N, pose="look_down", expr="calm")), ("nemuri", "ない。議事録にも空欄で載っている"), after=0.5)
m.cut("yard", near("kingi", 0.12, yaw=0), dict(kingi=dict(K, expr="calm", expr2="wide", at=0.4)), dur=0.8, aspect=2.39, sfx=[("heart", 0, 0.9)])
m.cut("yard", near("nemuri", 0.13, yaw=0), dict(nemuri=dict(N, expr="half")), dur=0.8, aspect=2.39)
m.cut("yard", near("kingi", 0.4, yaw=-50, x=-0.22, pitch=-6), dict(kingi=dict(K, pose="think", expr="smirk")), ("kingi", "眠そうな目ぇしとるのう。ほいならネムリじゃ"), after=0.5)
m.card("眠", 0.25, layout="full")
m.card("ネムリ", 0.7, sfx=[("bell", 0, 0.8)])
m.names["nemuri"] = "ネムリ"
m.cut("yard", near("nemuri", 0.36, yaw=30, pitch=-18, fov=38, x=0.16), dict(nemuri=dict(N, pose="crane_l", expr="wide")), ("nemuri", "理由が雑だ"), after=0.5)
m.cut("yard", near("kingi", 0.32, yaw=14, x=0.1), dict(kingi=dict(K, pose="shrug", expr="grin")), ("kingi", "名前なんぞ雑でええ。呼ばれとるうちに中身が付いてくる"))
m.cut("yard", C((-22, 1.2, -6), (0, 8, 16), 44), dict(kingi=dict(K, pose="smoke"), nemuri=N), dur=1.4, still="ink", sfx=[("shutter", 0, 0.7)])
m.cut("yard", near("nemuri", 0.24, yaw=-6, push=0.14), dict(nemuri=dict(N, expr="calm", expr2="smile", at=0.5)), ("nemuri", "ネムリ。採決する。賛成一"), after=0.5)
m.cut("yard", near("kingi", 0.34, yaw=-20, roll=-12, x=-0.15), dict(kingi=dict(K, pose="point_up", expr="joy")), ("kingi", "賛成二じゃ！"), after=0.3)
m.white("可決", 0.5, sfx=[("clang", 0, 0.8)])
m.cut("moon", C((-8, 0.8, -26), (8, 22, 50), 46, fov2=42), dict(nemuri=dict(pos=(1, 0, -4), yaw=160), kingi=dict(pos=(-1, 0, -4), yaw=200)), dur=2.0)
m.card("二人", 0.6, fg=RED)
