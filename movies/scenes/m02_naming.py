"""02 第1章：サクラが「三号」にトワという名前を付ける。落下跡の輪が十だから、十と輪でトワ。"""
from cinema.look import T, WHITE
from cinema.show import C, Movie, near
from scenes import sets

M = m = Movie("02_naming")
sets.use(m, "valley", "cabin", "white")
TP, SP = dict(pos=(1.2, 0, -1.5), yaw=180), dict(pos=(-1.4, 0, -5.4), yaw=8)
INK = (12, 10, 14)

m.card("生", 0.25, layout="full")
m.cut("valley", C((7, 0.7, -30), (-4, 34, 60), 56), dict(sakura=dict(path=lambda t: ((-4 + t * 1.5, 0, -22 + t * 7.5), 12), pose=None)), dur=1.2, sfx=[("step", k * 0.17, 0.7) for k in range(7)])
m.cut("valley", near("sakura", 0.3, yaw=6, pitch=-18, fov=52, roll=-10), dict(sakura=dict(SP, pose="lean_in", expr="shock")), ("sakura", "生きてる！？生きてるやんな！？死んでたら死んでるて言うて！"))
m.cut("valley", near("towa", 0.34, yaw=24, x=0.2, fov=24, pitch=4), dict(towa=dict(TP, pose="stand", expr="half")), ("towa", "死んでない"), after=0.45)
m.photo("wire", 0.25)
m.cut("valley", near("sakura", 0.62, yaw=-30, pitch=-26, fov=44, x=-0.1), dict(sakura=dict(SP, pose="arms_up", expr="joy")), ("sakura", "よかったあ！ほな特ダネや！空から人！第一発見者うち！"))
m.red("特ダネ", 0.45)
m.cut("valley", C((40, 74, -70), (0, 0, 0), 14), dict(towa=TP, sakura=SP), ("sakura", "名前は？何て書いたらええの？"))
m.cut("valley", near("towa", 0.14, yaw=0, y=0.03), dict(towa=dict(TP, expr="calm")), dur=0.8, aspect=2.39)
m.cut("valley", near("towa", 0.36, yaw=-40, pitch=8, x=-0.2), dict(towa=dict(TP, pose="look_down", expr="half")), ("towa", "三号"), after=0.4)
m.card("三号", 0.4)
m.cut("valley", near("sakura", 0.34, yaw=22, roll=16, x=0.12), dict(sakura=dict(SP, pose="crane", expr="wide")), ("sakura", "サンゴウ？それ番号やん。電車やん"))
m.cut("valley", near("sakura", 0.4, yaw=-18, pitch=-10, x=-0.12), dict(sakura=dict(SP, pose="think", expr="worry")), ("sakura", "ほな一号と二号はどこ行ったん"))
# 答えられない間に、紫の目が二つ（別々のカットで数コマずつ）
m.cut("cabin", near("mikaga", 0.11, yaw=0), dict(mikaga=dict(expr="half")), dur=0.24, sfx=[("tick", 0, 0.9)], aspect=2.39)
m.cut("cabin", near("nemuri", 0.11, yaw=0), dict(nemuri=dict(expr="glare")), dur=0.24, sfx=[("tick", 0, 0.9)], aspect=2.39)
m.cut("valley", C((1.2, 1.0, -420), (1.2, 14, 40), 5.5), dict(towa=TP), ("towa", "知らない"), after=0.6)
m.cut("valley", near("sakura", 0.7, yaw=20, pitch=-30, fov=48, roll=-6), dict(sakura=dict(SP, pose="hips", expr="grin")), ("sakura", "うちがつけたる！えーとな！えーとな！"))
m.photo("cloud_a", 0.2, sfx=[("tick", 0, 0.8)])
m.photo("moon", 0.2, sfx=[("tick", 0, 0.8)])
m.white("えーと", 0.35, layout="corner")
m.cut("valley", C((0, 96, -1.0), (0, 0, 0), 24, roll2=28), dict(towa=TP, sakura=SP), ("sakura", "落ちた跡の輪っかが十個！十と輪でトワ！"), text=T("十", 0.12, 0.3, 200, (190, 12, 20)))
m.card("十輪", 0.3)
m.red("トワ", 0.7, sfx=[("clang", 0, 0.7)])
m.cut("valley", near("sakura", 0.3, yaw=8, pitch=-6, roll=10, x=0.16), dict(sakura=dict(SP, pose="crane_l", expr="smile")), ("sakura", "永遠いう意味もあんねんで。今思いついてんけど"))
m.cut("valley", near("towa", 0.32, yaw=16, x=0.1, pitch=-6), dict(towa=dict(TP, pose="crane", expr="wide")), dur=0.9, still="oil", sfx=[("bell", 0, 0.7)])
m.cut("valley", near("towa", 0.3, yaw=-12, x=-0.14, pitch=-6, push=0.12), dict(towa=dict(TP, pose="look_up", expr="calm")), ("towa", "トワ"), after=0.8)
m.cut("valley", near("sakura", 0.5, yaw=-34, pitch=6, x=-0.15), dict(sakura=dict(SP, pose="shrug", expr="worry")), ("sakura", "気に入らんかったら返品きくで！三日以内やけど！"))
m.cut("valley", near("towa", 0.4, yaw=30, pitch=-20, fov=40, x=0.16), dict(towa=dict(TP, pose="chest", expr="smile")), ("towa", "返さない"), after=0.6)
m.cut("valley", C((-9, 0.8, -15), (0, 1.3, -3), 32), dict(towa=TP, sakura=dict(pos=(0.1, 0, -1.2), yaw=184, pose="wave", expr="joy")), ("sakura", "ほな記念写真や！笑うて！もっと！それ笑うてるん！？"))
m.photo("cloud_b", 0.1, grade=dict(bleach=0.9), sfx=[("shutter", 0, 1.0)])
m.cut("valley", C((0.5, 1.4, -8), (0.5, 1.6, 0), 30), dict(towa=dict(TP, look="cam"), sakura=dict(pos=(-0.1, 0, -1.4), yaw=178, pose="wave", expr="joy", tilt=16)), dur=2.6, still="wash", matte=(236, 230, 216), aspect=1.33,
      text=T("撮影　サクラ（指が写っている）", 0.9, 0.24, 26, INK, vertical=True))
m.card("", 0.3, sfx=[])
