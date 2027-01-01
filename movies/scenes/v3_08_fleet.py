"""vol.3 の 08 第8章の始め：曲がった列。三十年前に撃たなかった二人が、同じ方を向く。"""
from cinema.look import RED, T, WHITE  # noqa: F401
from cinema.show import C, Movie, near  # noqa: F401
from scenes import sets, sets2, sets3  # noqa: F401

M = m = Movie("v3_08_fleet")
sets.use(m, "grand", "bridge_u", "bridge_e", "forty")
K, R = dict(pos=(0, 0, 0), yaw=180), dict(pos=(0, 0, 0), yaw=180)

m.card("合同艦隊", 0.5, sfx=[("bell", 0, 0.8)])
m.cut("grand", C((0, 60, -420), (0, 60, 500), 48, pos2=(0, 54, -390)), dur=2.4, hide=("fire",), text=T("アマツの宙域", 0.06, 0.12, 30, WHITE, vertical=True), sfx=[("rumble", 0, 0.9)])
m.cut("grand", C((460, 60, -260), (150, 20, -60), 44, roll=-8), dur=1.3, t0=1.0, hide=("fire",))
m.cut("bridge_e", near("sirotsu", 0.34, yaw=-22, x=-0.15), dict(sirotsu=dict(R, pose="hips", expr="smirk")), ("sirotsu", "列の曲がっとう言うたら帰るけんね"))
m.cut("bridge_u", near("kensu", 0.34, yaw=22, x=0.15), dict(kensu=dict(K, pose="crossed", expr="smile")), ("kensu", "曲がってるからいいのよ。人が乗ってる列だ"))
m.card("三十年前", 0.4)
m.cut("forty", C((-420, 90, -300), (0, 0, 0), 44), dur=1.3, t0=1.5, hide=("burst",), sfx=[("rumble", 0, 0.5)])
m.card("すれちがい", 0.35)
m.white("今日", 0.35)
m.cut("grand", C((-10, 30, -260), (0, 30, 400), 40), dur=1.5, t0=2.0, hide=("fire",), sfx=[("heart", 0.2, 1.0)])
m.cut("bridge_u", near("kensu", 0.3, yaw=-18, pitch=-10, x=-0.14), dict(kensu=dict(K, pose="sweep", expr="glare")), ("kensu", "一人も死ぬな！命令はそんだけだ！"))
m.cut("bridge_e", near("sirotsu", 0.3, yaw=20, pitch=-8, x=0.14), dict(sirotsu=dict(R, pose="point", expr="glare")), ("sirotsu", "黒鉄艦隊！全艦、前へ！"))
m.red("開戦", 0.35, layout="full")
m.cut("grand", C((-360, 120, -260), (40, 40, 420), 54, roll=10), dur=1.8, t0=4.0, sfx=[("zap", 0, 0.8), ("boom", 0.3, 0.9, -0.4), ("boom", 0.8, 0.9, 0.4), ("bigboom", 1.3, 1.0)])
m.cut("grand", C((380, 10, -200), (-60, 80, 440), 50, roll=-12), dur=1.6, t0=6.0, sfx=[("boom", 0.1, 0.9, 0.4), ("zap", 0.5, 0.8), ("boom", 1.0, 0.9, -0.3)])
m.photo("fire", 0.2, sfx=[])
m.cut("grand", C((60, 24, -380), (0, 30, 400), 44), dur=1.5, t0=9.7, sfx=[("zap", 0.1, 1.0), ("bigboom", 0.4, 1.0)])
m.card("艦首砲", 0.4, fg=RED)
m.cut("bridge_u", near("kensu", 0.13, yaw=0), dict(kensu=dict(K, expr="shock", expr2="smirk", at=0.6)), dur=1.1, aspect=2.39, sfx=[("heart", 0, 1.0)])
m.cut("bridge_u", near("kensu", 0.34, yaw=26, x=0.16), dict(kensu=dict(K, pose="helm", expr="smirk")), ("kensu", "でけえピアノだ。弾くやつがいねえなら片付けるぜ"), after=0.4)
m.card("曲がった列", 0.9, sfx=[("clang", 0, 1.0)])
