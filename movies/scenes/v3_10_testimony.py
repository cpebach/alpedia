"""vol.3 の 10 終章：名簿。自分の家の名前から読む。"""
from cinema.look import RED, T, WHITE  # noqa: F401
from cinema.show import C, Movie, near  # noqa: F401
from scenes import sets, sets2, sets3  # noqa: F401

M = m = Movie("v3_10_testimony")
sets.use(m, "chamber", "house", "orbit", "salon", "nocturne")
S = dict(pos=(0, 0, 0), yaw=180)
SH = dict(flat=(0.0, 0.0, 0.0), line=False)

m.card("証言", 0.5, sfx=[("tok", 0, 1.0)])
m.cut("chamber", C((2, 1.4, -11), (0, 7, 24), 50, pos2=(2, 1.4, -9.5)), dict(siyama=dict(S, yaw=0)), dur=2.2, text=T("臨時会", 0.06, 0.12, 30, WHITE, vertical=True))
m.cut("chamber", near("siyama", 0.34, yaw=-20, x=-0.15), dict(siyama=dict(S, expr="calm")), ("siyama", "一つ目。ヤマシナ。わたしの家です"), after=0.6)
m.card("一", 0.3, layout="full", sfx=[("tok", 0, 1.0)])
m.cut("house", C((0, 1.3, -24), (0, 5, 14), 38), dur=1.1, sfx=[("tick", 0, 0.8)])
m.cut("salon", C((0, 18, -20), (0, 0, 40), 46), dur=0.9)
for s in ("五", "十一", "十七"):
    m.card(s, 0.25, layout="full", sfx=[("tok", 0, 1.0)])
m.cut("chamber", C((18, 24, -24), (0, 0, 4), 44, roll=10), dict(siyama=S), dur=1.3)
m.photo("eye", 0.25, sfx=[("shutter", 0, 0.6)])
m.card("二十三", 0.5, fg=RED, layout="full", sfx=[("tok", 0, 1.0)])
m.cut("chamber", near("siyama", 0.12, yaw=0), dict(siyama=dict(S, expr="calm", expr2="closed", at=0.7)), dur=1.3, aspect=2.39, sfx=[("heart", 0, 1.0), ("heart", 0.8, 0.8)])
m.cut("chamber", near("siyama", 0.3, yaw=22, x=0.15), dict(siyama=dict(S, pose="chest", expr="glare")), ("siyama", "これで終わりにはならない。名前を変えてまた集まるだろう"))
m.cut("nocturne", C((0, 5, -14), (0, 1, 14), 38), dur=1.4, sfx=[("bell", 0.3, 0.4)])
m.card("空席", 0.4)
m.cut("chamber", near("siyama", 0.34, yaw=-28, x=-0.16), dict(siyama=dict(S, expr="calm")), ("siyama", "それでも今日の議事録には残る。消すには二百人の記憶が要る"), after=0.5)
m.white("賛成　百六十四", 1.0, sfx=[("bell", 0, 1.0)])
m.cut("chamber", C((-5, 1.3, -9), (1, 4, 20), 50), dict(siyama=dict(S), kensu=dict(pos=(3, 0, 2), yaw=200), dabai=dict(pos=(5, 0, 3), yaw=205), donachi=dict(pos=(-3, 0, 2), yaw=160)), dur=1.9)
m.cut("chamber", near("kensu", 0.34, yaw=20, x=0.15), dict(kensu=dict(S, expr="smile")), ("kensu", "いい声だったぜ。腹から出てた"))
m.cut("chamber", near("donachi", 0.32, yaw=-20, x=-0.14), dict(donachi=dict(S, expr="closed")), ("donachi", "ペダルを踏まない音だ"))
m.cut("chamber", near("dabai", 0.32, yaw=24, x=0.15), dict(dabai=dict(S, pose="shrug", expr="half")), ("dabai", "マイク壊れませんでしたね。……逆に怖いです"), after=0.3)
m.cut("orbit", C((0, 30, -200), (0, -400, 1600), 42), dur=2.0, sfx=[])
m.cut("chamber", C((0, 1.3, 10.5), (0, 4, -30), 48), dict(siyama=dict(path=lambda t: ((0, 0, 2 - t * 1.5), 180))), dur=2.0, sfx=[("step", k * 0.45, 0.9) for k in range(4)])
m.cut("chamber", near("siyama", 0.3, yaw=30, x=0.17), dict(siyama=dict(S, expr="smile")), ("siyama", "歩いて帰ろう。今日は走らなくていい"), after=0.9)
m.card("それでも", 1.4, fg=RED, sfx=[("bell", 0, 1.0)])
