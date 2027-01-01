"""vol.3 の 05 第5章：無人。黒い艦の窓は、どれも曇っていなかった。"""
from cinema.look import RED, T, WHITE  # noqa: F401
from cinema.show import C, Movie, near  # noqa: F401
from scenes import sets, sets2, sets3  # noqa: F401

M = m = Movie("v3_05_mask")
sets.use(m, "masks", "bridge_u", "bridge_e", "nocturne")
K, R = dict(pos=(0, 0, 0), yaw=180), dict(pos=(0, 0, 0), yaw=180)

m.card("偽旗", 0.5)
m.cut("masks", C((-260, 50, -210), (40, 10, 260), 44), dur=2.0, t0=1.0, hide=("burst",), text=T("高軌道", 0.06, 0.12, 30, WHITE, vertical=True), sfx=[("rumble", 0, 0.8)])
m.card("窓", 0.3, layout="full")
m.cut("masks", C((30, 14, 92), (0, 8, 150), 30, roll=8), dur=1.2, hide=("burst", "art"), sfx=[("tick", 0, 0.9)])
m.cut("bridge_u", near("kensu", 0.34, yaw=-24, x=-0.15), dict(kensu=dict(K, pose="lean_in", expr="glare")), ("kensu", "曇ってねえ。息をしてるやつが一人もいねえ艦だ"))
m.card("無人", 0.5, fg=RED, layout="full")
m.cut("masks", C((0, 320, 120), (0, 0, 330), 46, roll2=14), dur=1.3, hide=("burst", "art"))
m.cut("bridge_u", near("kensu", 0.3, yaw=20, x=0.15, pitch=-8), dict(kensu=dict(K, pose="point", expr="smirk")), ("kensu", "遠慮はいらねえ！皿あ割る気でいけ！"))
m.cut("masks", C((-300, 90, -160), (60, 0, 260), 52, roll=-10), dur=2.0, t0=6.0, sfx=[("zap", 0, 0.7), ("boom", 0.2, 0.9, -0.3), ("boom", 0.8, 0.9, 0.4), ("bigboom", 1.4, 1.0)])
m.photo("fire", 0.2, sfx=[])
m.cut("masks", C((340, -40, 20), (0, 20, 240), 50, roll=12), dur=1.5, t0=8.0, sfx=[("boom", 0.1, 0.9, 0.4), ("boom", 0.6, 0.9, -0.4), ("boom", 1.0, 0.8)])
m.card("", 0.5, sfx=[])
m.cut("bridge_e", near("sirotsu", 0.34, yaw=24, x=0.15), dict(sirotsu=dict(R, pose="hips", expr="glare")), ("sirotsu", "うちの旗ば勝手に使うたとは誰ね。洗うて返させるけんね"))
m.cut("bridge_u", near("kensu", 0.28, yaw=-16, x=-0.12), dict(kensu=dict(K, expr="half")), ("kensu", "撃ち返しゃあ条約は紙くず。よくできた絵だ"), after=0.4)
m.card("額縁", 0.35)
m.cut("nocturne", C((0, 6, -14), (0, 1, 14), 36), dur=1.6, sfx=[("bell", 0.3, 0.5)])
m.card("二十三脚", 0.4)
m.cut("bridge_u", near("kensu", 0.12, yaw=0), dict(kensu=dict(K, expr="glare")), dur=1.0, aspect=2.39, sfx=[("heart", 0, 1.0)])
m.cut("bridge_u", near("kensu", 0.34, yaw=30, x=0.17), dict(kensu=dict(K, pose="crossed", expr="calm")), ("kensu", "描いたやつの面あ拝みに行こうじゃねえか"), after=0.5)
m.card("破片は証拠", 0.9, fg=RED, sfx=[("clang", 0, 0.9)])
