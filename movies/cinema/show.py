"""1 本のムービー＝カットの並び。演出の決まり（アップは話している 1 人だけ・2 人以上は遠景・文字カットや静止画の差し込み）を、
カットの種類として持つ。場面のファイルの書き方は movies/README.md を参照。

カットごとに、舞台・出す人・カメラ・画面の形・色を丸ごと切りかえる。前のカットの状態は引きつがないので、どのカットからでも描ける。
"""
import math
from dataclasses import dataclass

import cv2
import numpy as np

from . import anim, look
from .actor import Actor, Spec
from .look import H, W

SS = 2                                  # 描く大きさ（出す画の何倍か。縮めて縁をなめらかにする）
CPS = 8.4                               # セリフの速さ（1 秒の文字数）。会話はかなり速い


@dataclass
class Cam:
    pos: tuple
    target: tuple
    fov: float = 35.0
    roll: float = 0.0
    up: tuple = (0.0, 1.0, 0.0)
    focus: float = None
    aperture: float = 0.0


def C(pos, target, fov=35.0, roll=0.0, pos2=None, target2=None, fov2=None, roll2=None, ease="linear", shake=0.0, aperture=0.0, focus=None):
    """決めた所に置くカメラ。pos2 などがあれば、カットの間にそこへ動く。"""
    e = anim.EASE[ease]

    def f(ctx, t, u):
        k = e(u)
        L = lambda a, b: a if b is None else tuple(np.asarray(a, float) * (1 - k) + np.asarray(b, float) * k)  # noqa: E731
        o = anim.shake(t, shake) if shake else np.zeros(3)
        fv = fov if fov2 is None else fov * (fov2 / fov) ** k
        return Cam(tuple(np.asarray(L(pos, pos2)) + o), tuple(np.asarray(L(target, target2)) + o * 0.6), fv,
                   roll if roll2 is None else roll + (roll2 - roll) * k, aperture=aperture, focus=focus)
    f.kind = "wide"
    return f


def near(key, size=0.36, yaw=20.0, pitch=0.0, roll=0.0, fov=20.0, x=0.0, y=0.0, bone="head", push=0.0, pan=0.0, lift=0.03, aperture=0.0, orbit=0.0):
    """key のアップ。size：画面の縦に入る長さ（m。0.12 で目だけ、0.36 で顔、0.9 で胸から上）、yaw：顔の正面から回りこむ角度、
    pitch：＋で見下ろす・−であおる、x・y：顔を画面の真ん中からずらす（画面の幅・高さを 1 として）、push：カットの間に近づく割合"""
    def f(ctx, t, u):
        c = np.asarray(ctx.bones[key][bone], float) + [0, lift, 0]
        s = size * (1 - push * u)
        a, p = math.radians(ctx.yaw[key] + yaw + orbit * u), math.radians(pitch)
        d = np.array([math.sin(a) * math.cos(p), math.sin(p), math.cos(a) * math.cos(p)])
        r = np.cross(-d, [0, 1, 0])
        r /= np.linalg.norm(r)
        up = np.cross(r, -d)
        o = c + r * (x + pan * u) * s * W / H * 1.0 - up * y * s
        dist = s / 2 / math.tan(math.radians(fov) / 2)
        return Cam(tuple(o + d * dist), tuple(o), fov, roll, aperture=aperture)
    f.kind, f.key = "near", key
    return f


class Cut:
    n = 0


class Ctx:
    """カメラが使う、カットの頭での役者の骨の位置と向き。"""

    def __init__(self):
        self.bones, self.yaw = {}, {}


class Movie:
    """場面のファイルは、これに舞台（sets）とカット（cut・card・photo・title）を足していく。"""

    def __init__(self, name, bgm=""):
        self.name, self.sets, self.cuts = name, {}, []
        self.default = {}
        self._said = set()
        self.names = {}                                     # 字幕の名前の差しかえ（vol.2 の「二号」など）。カットを足すときに見る

    def set(self, name, **light):
        """舞台を作る関数の目印。light：sun, key_col, fill_col, rim_col, shadow_col, floor, sky, fog, density, amb（環境音）"""
        def deco(fn):
            self.sets[name] = (fn, light)
            return fn
        return deco

    # --- カット ------------------------------------------------------------
    def cut(self, scene, cam, cast=None, say=None, dur=None, aspect=None, grade=None, text=(), sfx=(), still=None, hide=(), matte=(0, 0, 0),
            slide=0.0, off=False, after=0.25, more=None, t0=0.0, flash=None, shake=0.0):
        """say：(話す人, セリフ)。dur を書かなければ、セリフの長さから決まる。still：絵画のような静止画（oil・ink・wash）。
        off：画面の外からの声（アップの人と話す人が違ってよい）。t0：舞台の時刻の始まり。"""
        c = Cut()
        cast = dict(cast or {})
        cast = {k: (v if isinstance(v, Spec) else Spec(**v)) for k, v in cast.items()}
        c.kind, c.scene, c.cam, c.cast, c.say, c.aspect = "3d", scene, cam, cast, say, aspect
        c.grade = {**(grade or {})}
        c.text = [text] if isinstance(text, look.T) else list(text)
        c.sfx, c.still, c.hide, c.matte, c.slide, c.off, c.t0, c.flash = list(sfx), still, hide, matte, slide, off, t0, flash
        c.dur = dur or (len(say[1]) / CPS + 0.35 + after if say else 1.0)
        return self._add(c)

    def card(self, text, dur=0.5, bg=look.BLACK, fg=look.WHITE, sfx=None, say=None, **k):
        """文字カット（黒コマ・赤コマ・白コマ）。"""
        c = Cut()
        c.kind, c.img, c.say, c.text, c.dur = "img", (look.card, (text, bg, fg), k), say, [], dur
        if say and dur == 0.5:
            c.dur = len(say[1]) / CPS + 0.4
        c.sfx = [("tok", 0.0, 0.8)] if sfx is None else list(sfx)
        return self._add(c)

    def red(self, text, dur=0.5, **k):
        return self.card(text, dur, bg=look.RED, fg=look.BLACK, **k)

    def white(self, text, dur=0.5, **k):
        return self.card(text, dur, bg=look.WHITE, fg=look.BLACK, **k)

    def photo(self, name, dur=0.4, grade=None, text=(), sfx=None, say=None, zoom=(1.0, 1.0), aspect=None, roll=0):
        c = Cut()
        c.kind, c.img, c.say, c.dur, c.grade = "img", (look.photo, (name,), {}), say, dur, {"mono": True, "contrast": 1.35} if grade is None else grade
        c.text = [text] if isinstance(text, look.T) else list(text)
        c.sfx, c.zoom, c.aspect = [("shutter", 0.0, 0.5)] if sfx is None else list(sfx), zoom, aspect
        return self._add(c)

    def _add(self, c):
        for k, v in dict(aspect=None, grade=None, still=None, zoom=(1.0, 1.0), matte=(0, 0, 0), slide=0.0, off=False, cast={}, cam=None,
                         scene=None, flash=None).items():
            if not hasattr(c, k):
                setattr(c, k, v)
        c.i, c.names = len(self.cuts), dict(self.names)
        c.start = self.cuts[-1].start + self.cuts[-1].dur if self.cuts else 0.0
        c.dur = max(1, round(c.dur * 30)) / 30
        self.cuts.append(c)
        return c

    @property
    def duration(self):
        return self.cuts[-1].start + self.cuts[-1].dur

    # --- 決まりを守っているか ----------------------------------------------
    def check(self):
        out = []
        for c in self.cuts:
            who = c.say[0] if c.say else None
            if c.kind != "3d":
                continue
            real = [k for k, s in c.cast.items() if s.holo is None]
            if c.cam.kind == "near":
                if len(c.cast) != 1:
                    out.append(f"{self.name} カット {c.i}: アップなのに {len(c.cast)} 人いる {list(c.cast)}")
                if who and who != c.cam.key and not c.off:
                    out.append(f"{self.name} カット {c.i}: アップは {c.cam.key} なのに話すのは {who}")
            if len(real) > 1 and c.cam.kind == "near":
                out.append(f"{self.name} カット {c.i}: 2 人以上は遠景に")
            if who and c.dur < len(c.say[1]) / 14:
                out.append(f"{self.name} カット {c.i}: 字幕が読めない速さ（{len(c.say[1])} 文字に {c.dur:.1f} 秒）")
        said = [c for c in self.cuts if c.say]
        for a, b in zip(said, said[1:]):
            if a.say[0] != b.say[0] and a.i == b.i:
                out.append("同じカットで話す人が替わった")
        return out


LIGHT = dict(sun=(0.5, 0.7, -0.5), key_col=(1.0, 0.98, 0.94), fill_col=(0.82, 0.84, 0.98), rim_col=(0.15, 0.18, 0.25), shadow_col=(0.1, 0.1, 0.16),
             floor=0.0, sky=(0.0, 0.0, 0.0), fog=None, density=0.0, amb=None, line_col=(0.05, 0.04, 0.08), grade=None)


class Player:
    """ムービーを描く。舞台と役者は、使うカットが来たときに 1 回だけ作る。"""

    def __init__(self, movie, ss=SS):
        from .stage import Stage
        self.m, self.st = movie, Stage(W * ss, H * ss)
        self.built, self.actors = {}, {}

    def light(self, scene):
        return {**LIGHT, **self.m.sets[scene][1]}

    def frames(self, c, only=None):
        """カット c のコマを順に返す（仕上げ・文字・字幕込み）。only：この番号のコマだけ（確かめ用）。"""
        n = round(c.dur * 30)
        pick = range(n) if only is None else sorted({min(int(i), n - 1) for i in only})
        src = self._img(c) if c.kind == "img" else self._scene(c, n, pick)
        L = self.light(c.scene) if c.scene else LIGHT
        g = {**(L["grade"] or {}), **(c.grade or {})}
        plain = c.kind == "img" and c.grade is None
        for i in pick:
            t = i / 30
            img, key = next(src)
            if not plain:
                img = look.grade(img, 0 if c.still else i + c.i * 7, **g)
            if c.flash and i < c.flash[1]:
                a = 1 - i / c.flash[1]
                img = (img * (1 - a) + np.asarray(c.flash[0], float) * a).astype(np.uint8)
            img = look.matte(img, c.aspect, c.matte, c.slide)
            for x in c.text:
                img = x.draw(img, t)
            if c.say:
                from scenes.cast import CAST
                name, col = CAST.get(c.say[0], (c.say[0], (220, 220, 220)))
                name = c.names.get(c.say[0], name)
                img = look.subtitle(img, name, col, c.say[1])
            yield img

    def _img(self, c):
        fn, a, k = c.img
        base, n = fn(*a, **k), round(c.dur * 30)
        i = 0
        while True:
            z = c.zoom[0] + (c.zoom[1] - c.zoom[0]) * i / max(n - 1, 1)
            if z != 1.0:
                M = np.array([[z, 0, W / 2 * (1 - z)], [0, z, H / 2 * (1 - z)]], np.float32)
                yield cv2.warpAffine(base, M, (W, H), flags=cv2.INTER_LINEAR), i
            else:
                yield base, i
            i += 1

    def _scene(self, c, n, pick):
        st, m = self.st, self.m
        fn, _ = m.sets[c.scene]
        if c.scene not in self.built:
            st.scene = c.scene
            self.built[c.scene] = fn(st) or True
        L = self.light(c.scene)
        for k in c.cast:
            if k not in self.actors:
                self.actors[k] = Actor(st, k)
        for k, a in self.actors.items():
            if k not in c.cast:
                a.hide()
        col = {k: L[k] for k in ("key_col", "fill_col", "rim_col", "shadow_col", "line_col")}
        sun = anim.unit(L["sun"])
        col["key_col"] = [x * 0.9 for x in L["key_col"]]            # 肌が白く飛ばないように
        ctx = Ctx()
        for k, sp in c.cast.items():
            a = self.actors[k]
            a.bones = None
            pos, yaw = sp.path(0.0) if sp.path else (sp.pos, sp.yaw)
            ctx.bones[k] = a.pose(sp, col, 0.0, 0.0, False, (0, 0, 0), None, warm=24, get=True, floor=L["floor"], sun=sun)
            ctx.yaw[k] = yaw
        held = None
        for i in pick:
            if held is not None:
                yield held, i
                continue
            t, u = i / 30, i / max(n - 1, 1)
            cam = c.cam(ctx, t, u)
            for j, (k, sp) in enumerate(c.cast.items()):
                talk = bool(c.say and c.say[0] == k and 0.05 < t < c.dur - 0.25)
                self.actors[k].pose(sp, col, t, u, talk, cam.pos, cam.pos, seed=c.i + j, floor=L["floor"], sun=sun)
            st.camera(cam, L["sky"], L["fog"], L["density"])
            img = st.draw(c.scene, c.t0 + t, c.hide)
            if img.shape[1] != W:
                img = cv2.resize(img, (W, H), interpolation=cv2.INTER_AREA)
            if c.still:
                img = held = look.paint(img, c.still)
            yield img, i
