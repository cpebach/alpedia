"""06 幕間：シヤマの頼みを断るトワ／資料室でアマツの落下に気づくサクラ。"""
from cinema.look import RED, T, WHITE
from cinema.show import C, Movie, near
from scenes import sets

M = m = Movie("06_interlude")
sets.use(m, "port", "archive", "orbit")
Y, TW = dict(pos=(-3, 0, 20), yaw=90), dict(pos=(3, 0, 20), yaw=-90)
S = dict(pos=(0, 0, 0), yaw=180)

m.card("誘惑", 0.4)
m.cut("port", C((0, 1.4, -14), (0, 11, 20), 50), dict(siyama=Y, towa=TW), dur=1.6)
m.cut("port", near("siyama", 0.36, yaw=-26, pitch=-10, fov=32, x=-0.16), dict(siyama=dict(Y, pose="chest", expr="smile")), ("siyama", "きみに護衛を頼みたい。行き先は問わない。家でなければどこでも"))
m.cut("port", near("towa", 0.34, yaw=20, x=0.18), dict(towa=dict(TW, expr="half")), ("towa", "断る"), after=0.45)
m.card("断", 0.3, layout="full")
m.cut("port", near("siyama", 0.3, yaw=30, roll=12, x=0.16), dict(siyama=dict(Y, pose="shrug", expr="worry")), ("siyama", "早いな。理由くらい考えてくれてもいいのに"))
m.cut("port", near("towa", 0.4, yaw=-34, pitch=-18, fov=40, x=-0.16), dict(towa=dict(TW, pose="crane", expr="calm")), ("towa", "やることがある。自分で決めたい"), after=0.4)
m.cut("port", C((24, 24, 20), (0, 0, 20), 24, roll=-12), dict(siyama=Y, towa=TW), ("siyama", "「私の個人主義」だね。漱石の講演だよ"))
m.photo("cloud_b", 0.3)
m.cut("port", near("siyama", 0.32, yaw=66, x=0.24), dict(siyama=dict(Y, pose="look_down", expr="sad")), ("siyama", "わたしも本当は逃げるより行くほうをやってみたいんだ"))
m.cut("port", C((0, 1.0, 50), (0, 8, 10), 40), dict(siyama=Y, towa=dict(path=lambda t: ((3 + 0 * t, 0, 20 + t * 1.4), 0))), dur=1.4, sfx=[("step", k * 0.5, 0.8) for k in range(3)])
m.red("証拠", 0.45)
m.cut("archive", C((0, 1.0, -24), (0, 14, 20), 56), dict(sakura=dict(pos=(0, 0, -11), yaw=0)), dur=1.5, sfx=[("step", 0.3, 0.8), ("step", 0.8, 0.8)])
m.cut("archive", C((1.6, 27, -5), (-1.3, 14, 2.4), 40, roll=20), dict(sakura=dict(pos=(-1.5, 15, 1.4), yaw=0, pose="reach", shadow=False)), dur=1.0)
m.cut("archive", near("sakura", 0.34, yaw=-16, pitch=-20, fov=44, roll=-12), dict(sakura=dict(S, pose="arms_up", expr="joy")), ("sakura", "あったーー！！うわ痛っ！"), sfx=[("hit", 1.2, 0.8)])
m.photo("moon", 0.2)
m.cut("archive", near("sakura", 0.3, yaw=22, x=0.18, pitch=0), dict(sakura=dict(S, pose="crossed", expr="wide")), ("sakura", "アマツの軌道がな毎日ちょっとずつ下がっとる"))
for k, h in enumerate((412, 398, 371, 329)):
    m.card(f"{h} km", 0.32, sfx=[("tok", 0, 0.8)], bg=(4, 4, 6) if k < 3 else RED, face="gothic", size=220 + k * 34)
m.cut("archive", near("sakura", 0.28, yaw=-24, x=-0.14), dict(sakura=dict(S, pose="think", expr="glare")), ("sakura", "故障やない。推進ブロックを誰かが止めとる"))
m.cut("archive", near("sakura", 0.16, yaw=0, y=0.02), dict(sakura=dict(S, expr="wide")), dur=0.6, aspect=2.39, sfx=[("heart", 0, 1.0)])
m.card("八〇〇〇〇〇人", 0.7, sfx=[("hit", 0, 1.0)])
m.white("八十万人", 0.35, layout="tile", size=48)
m.cut("archive", C((0, 1.4, 62), (0, 8, 0), 22), dict(sakura=S), ("sakura", "これ特ダネやない"), after=0.9)
m.cut("archive", near("sakura", 0.3, yaw=12, pitch=-14, fov=36, x=0.12), dict(sakura=dict(S, pose="lean_in", expr="glare")), ("sakura", "間に合わせなあかんやつや！"), after=0.4)
m.cut("archive", C((0, 0.5, -24), (0, 9, 20), 62), dict(sakura=dict(path=lambda t: ((0, 0, -6 - t * 8), 180))), dur=1.3, sfx=[("step", k * 0.16, 0.8) for k in range(8)])
m.card("落ちる", 0.6, vertical=True, sfx=[("clang", 0, 0.9)])
