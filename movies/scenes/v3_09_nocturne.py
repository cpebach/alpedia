"""vol.3 の 09 第9章：夜想曲。沈めずに、黙らせる。"""
from cinema.look import RED, T, WHITE  # noqa: F401
from cinema.show import C, Movie, near  # noqa: F401
from scenes import sets, sets2, sets3  # noqa: F401

M = m = Movie("v3_09_nocturne")
sets.use(m, "strings", "cockpit", "grand", "bridge_u")
D = dict(pos=(0, 0, 0), yaw=180)

m.card("自爆まで", 0.4, fg=RED)
m.cut("strings", C((-40, 30, -60), (0, 12, 60), 52, pos2=(-30, 26, 30)), dur=2.0, t0=0.6, sfx=[("bigboom", 0, 1.0), ("boom", 0.6, 0.9, -0.4), ("boom", 1.3, 0.9, 0.4)])
m.cut("cockpit", near("dabai", 0.34, yaw=-22, x=-0.15), dict(dabai=dict(D, pose="hold_head", expr="shock")), ("dabai", "僕の設計です！止め方は僕が知ってます！思い出せれば！"))
for s in ("九", "八", "七"):
    m.card(s, 0.25, layout="full", sfx=[("tick", 0, 1.0)])
m.cut("strings", C((20, 8, 190), (0, 16, 60), 46, roll=10), dur=1.5, t0=1.6, sfx=[("boom", 0.2, 0.9), ("bigboom", 0.9, 1.0)])
m.cut("cockpit", near("donachi", 0.34, yaw=20, x=0.15), dict(donachi=dict(D, yaw=0, pose="helm", expr="calm")), ("donachi", "急がなくていい。終楽章はいつも長く感じるものだよ"))
m.photo("wire", 0.25)
m.cut("cockpit", near("dabai", 0.28, yaw=14, x=0.1), dict(dabai=dict(D, pose="think", expr="worry")), ("dabai", "三重の折り返し。無駄に丈夫。中の人が死なないように"))
m.card("ここだ", 0.4, layout="full")
for s in ("四", "三"):
    m.card(s, 0.3, layout="full", sfx=[("tick", 0, 1.0)])
m.cut("cockpit", near("dabai", 0.12, yaw=0), dict(dabai=dict(D, expr="glare", expr2="closed", at=0.7)), dur=1.1, aspect=2.39, sfx=[("heart", 0, 1.0), ("heart", 0.6, 1.0)])
m.white("二", 0.8, sfx=[("hit", 0, 0.9)])
m.card("", 1.2, sfx=[])
m.cut("grand", C((-380, 200, -260), (20, 40, 640), 44), dur=2.2, hide=("fire",), sfx=[])
m.card("沈んでいない", 0.6)
m.cut("cockpit", near("dabai", 0.34, yaw=-26, x=-0.16), dict(dabai=dict(D, expr="half")), ("dabai", "二秒も余りました。……使い道がわかりません"), after=0.5)
m.cut("cockpit", near("donachi", 0.3, yaw=-14, x=-0.1), dict(donachi=dict(D, pose="float", expr="closed")), ("donachi", "聴いて。静かだ。誰も落ちなかった静けさだよ"), after=0.9)
m.cut("bridge_u", near("kensu", 0.34, yaw=24, x=0.16), dict(kensu=dict(D, pose="hips", expr="smile")), ("kensu", "証拠がまるごと一隻だ！引っ張って帰るぞ！"))
m.photo("moon", 0.35)
m.card("全休符", 0.9, fg=RED, sfx=[("bell", 0, 0.8)])
