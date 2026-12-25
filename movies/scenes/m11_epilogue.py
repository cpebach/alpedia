"""11 エピローグ：法廷のネムリ、まだ残っている者たち、そして見送り。"""
from cinema.look import RED, T, WHITE
from cinema.show import C, Movie, near
from scenes import sets

M = m = Movie("11_epilogue")
sets.use(m, "court", "nocturne", "pad", "white")
N, D = dict(pos=(0, 0, 0), yaw=0), dict(pos=(0, 0, 4), yaw=0)
INK = (12, 10, 14)

m.card("三か月後", 0.7, size=90)
m.cut("court", C((0, 46, 58), (0, 2, 0), 24, fov2=20), dict(nemuri=N), dur=1.8)
m.cut("court", near("nemuri", 0.4, yaw=24, pitch=-16, fov=40, x=0.16), dict(nemuri=dict(N, pose="back", expr="calm")), ("nemuri", "わたしは生きて裁かれる。議事録は全部残してある"))
m.cut("court", C((0, 0.7, 14), (0, 9, -10), 46), dict(nemuri=dict(N, pose="stand")), ("nemuri", "長い会議になる。水を多めに頼む"))
m.white("水", 0.3, layout="full")
m.cut("court", near("nemuri", 0.3, yaw=-14, roll=-8, x=-0.12), dict(nemuri=dict(N, pose="crane_l", expr="smile")), ("nemuri", "それでも出席する。これがわたしの三つ目だ"))
m.card("", 0.4, sfx=[])
m.cut("nocturne", C((9, 5.5, -13), (0, 0.6, 5), 36), None, ("？？？", "まだ終わってはいない"), sfx=[("clang", 0, 0.5)], after=0.6)
m.card("N", 0.35, layout="full", bg=(4, 4, 6), fg=(40, 40, 44), sfx=[("hit", 0, 0.8)])
m.photo("cloud_a", 0.4, grade=dict(duo=((190, 70, 90), (255, 232, 214))), sfx=[])
m.cut("pad", C((-10, 0.6, -26), (6, 46, 50), 62), dict(towa=D, sakura=dict(pos=(-3, 0, -4), yaw=30)), dur=1.8, text=T("旅立ちの日", 0.07, 0.14, 44, INK, vertical=True))
B = dict(pos=(0, 0, -4), yaw=0)
m.cut("pad", near("sakura", 0.34, yaw=18, pitch=-8, x=0.14), dict(sakura=dict(B, pose="hips", expr="grin")), ("sakura", "その名前つけたんうちやからな！ちゃんと持って帰ってきいや！"))
m.cut("pad", near("sakura", 0.22, yaw=-14, roll=8), dict(sakura=dict(B, expr="cry")), ("sakura", "返品はもう受け付けてへんで！"), after=0.5)
m.cut("pad", near("kingi", 0.36, yaw=-34, x=-0.18, pitch=4), dict(kingi=dict(B, pose="smoke", expr="half")), ("kingi", "火ぃつけられんのよ。まあ煙は空に任せるわ"))
m.cut("pad", C((-6, 1.2, -78), (-8, 9.5, -5), 17), {k: dict(pos=(x, 0, z), yaw=10, pose=p) for k, x, z, p in (
    ("sakura", -3, -5, "wave_big"), ("kingi", -5, -6, "smoke"), ("mikaga", -1.4, -5.6, "back"), ("kensu", -7, -5, "hips"), ("sirotsu", -8.6, -5.6, "salute"),
    ("rutero", -10.4, -5, "wave"), ("nekosa", -12, -5.4, "think"), ("dabai", -13.6, -5, "stand"), ("siyama", -15.4, -5.6, "chest"), ("donachi", -17.2, -5, "crossed"))}, dur=1.6)
m.cut("pad", near("mikaga", 0.34, yaw=26, x=0.18, pitch=-6), dict(mikaga=dict(B, pose="crane", expr="smile")), ("mikaga", "行っておいで。詩を引こうと思ったけどやめておくね"))
m.cut("pad", near("mikaga", 0.26, yaw=-12, x=-0.08), dict(mikaga=dict(B, expr="smile")), ("mikaga", "今日はわたしの言葉で足りるから"), after=0.7)
m.cut("pad", near("towa", 0.36, yaw=150, pitch=-18, fov=44, x=0.2), dict(towa=dict(D, look=(0, 60, 50))), dur=1.0)
m.white("作られた理由", 0.35)
m.card("自分で選んだ道", 0.45)
m.cut("pad", near("towa", 0.32, yaw=-20, x=-0.14, pitch=-8), dict(towa=dict(D, yaw=180, pose="crane_l", expr="calm", expr2="smile", at=0.7)), ("towa", "それでも行く"), after=1.0)
for s in "三二一":
    m.card(s, 0.3, layout="full")
m.cut("pad", C((-24, 1.0, 14), (4, 50, 50), 70), dur=1.7, t0=19.4, sfx=[("bigboom", 0.3, 1.0), ("rumble", 0.2, 1.0)])
m.cut("pad", C((-700, 20, -420), (0, 190, 50), 32), dur=2.6, t0=22.2, sfx=[("rumble", 0, 0.8)])
m.photo("wire", 0.35, sfx=[])
m.cut("pad", C((0, 1.0, -160), (0, 330, 50), 58), dict(sakura=dict(pos=(-1.6, 0, -140), pose="wave_big"), mikaga=dict(pos=(0, 0, -140), pose="look_up"), kingi=dict(pos=(1.6, 0, -140), pose="look_up")), dur=2.0, t0=25.0)
m.card("ALPEDIA", 1.3, sfx=[("bell", 0, 0.9)])
m.red("それでも", 1.6, sfx=[("clang", 0, 1.0)])
m.card("", 0.5, sfx=[])
