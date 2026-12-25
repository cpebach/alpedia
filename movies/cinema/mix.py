"""カットの並びから音を作る：舞台ごとの環境音・カットに書いた効果音・文字カットの拍子木。
音楽はゲームが重ねる（dev/src/mods/story/script.json の BGM）ので、ここでは入れない。"""
import numpy as np

from . import sound as S


def tok(f=950, d=0.16):
    """拍子木。"""
    x = S.sine(f, d) * S.decay(d, 42) + S.sine(f * 2.41, d) * S.decay(d, 70) * 0.5
    return x + S.highpass(S.noise(d, 3), 3000) * S.decay(d, 160) * 0.5


def shutter():
    n = S.highpass(S.noise(0.14, 5), 1800)
    e = np.zeros(len(n))
    for a, k in ((0.0, 0.6), (0.055, 1.0)):
        i = int(a * S.SR)
        e[i:] += np.exp(-np.arange(len(n) - i) / S.SR * 150) * k
    return n * e * 0.7


def bell(f=520, d=3.0):
    return sum(S.sine(f * r, d) * S.decay(d, k) * g for r, k, g in ((1, 1.2, 0.5), (2.76, 2.2, 0.3), (5.4, 4, 0.15), (0.5, 0.9, 0.3)))


def step(seed=0):
    return S.bandpass(S.noise(0.12, seed), 200, 1800) * S.decay(0.12, 50) * 1.6


def heart():
    return np.concatenate([S.sine(np.linspace(75, 45, 7200), 0.15) * S.decay(0.15, 18), S.sine(np.linspace(60, 38, 14400), 0.3) * S.decay(0.3, 14) * 0.7])


def static(d=0.4, seed=1):
    r = np.random.default_rng(seed)
    g = np.repeat(r.random(int(d * 60) + 1) > 0.35, S.SR // 60)[:int(d * S.SR)]
    n = S.bandpass(S.noise(d, seed), 900, 5000)
    return n[:len(g)] * g[:len(n)] * 0.6


SFX = {
    "tok": tok, "shutter": shutter, "bell": bell, "step": step, "heart": heart, "static": static, "hit": lambda: S.hit(1.8),
    "boom": lambda: S.boom(2.6), "bigboom": lambda: S.boom(4.0, 1.8, 3), "whoosh": lambda: S.whoosh(0.9), "whip": lambda: S.whoosh(0.35, 900, 7000),
    "zap": lambda: S.zap(), "launch": lambda: S.launch(1.4), "alarm": lambda: S.alarm(2.0) * 0.5, "riser": lambda: S.riser(1.4),
    "shimmer": lambda: S.shimmer(1.2), "clang": lambda: bell(210, 1.6) + S.hit(1.6) * 0.5, "tick": lambda: tok(2600, 0.06) * 0.6,
    "rumble": lambda: S.lowpass(S.noise(5.0, 2), 90) * S.env(5.0, 1.0, 0.1, 1.0, 2.0) * 5, "piano": lambda: bell(262, 2.0) * 0.6,
    "burn": lambda: S.lowpass(S.noise(6.0, 4), 420) * S.env(6.0, 0.6, 0.1, 1.0, 2.0) * 3,
}


def ambience(kind, d, seed=0):
    n = S.noise(d, seed)
    t = S._t(d)
    if kind == "wind":
        return S.bandpass(n, 120, 700) * (0.6 + 0.4 * np.sin(t * 0.9) * np.sin(t * 0.37 + 1)) * 0.6
    if kind == "hum":
        return S.drone(58, d, seed) * 0.35
    if kind == "machine":
        return S.drone(41, d, seed) * 0.4 + S.bandpass(n, 300, 900) * 0.12
    if kind == "room":
        return S.lowpass(n, 260) * 0.7
    if kind == "deep":
        return S.sine(36, d) * 0.3 + S.lowpass(n, 110) * 1.6
    if kind == "alarm":
        return S.drone(46, d, seed) * 0.35 + S.alarm(d, (620, 520), 0.8) * 0.10
    if kind == "night":
        return S.bandpass(n, 3800, 5200) * (np.sin(t * 40) > 0.2) * (np.sin(t * 2.2) > -0.2) * 0.10 + S.lowpass(n, 300) * 0.3
    raise KeyError(kind)


def make(m, path):
    S.MUSIC = False
    mx = S.Mixer(m.duration)
    # 環境音：同じ舞台が続く間はひと続き。カットの変わり目で急に切りかわるのも演出のうち（重なりは 20 ms だけ）
    i = 0
    while i < len(m.cuts):
        amb = m.sets[m.cuts[i].scene][1].get("amb") if m.cuts[i].scene else None
        j = i
        while j + 1 < len(m.cuts) and (m.sets[m.cuts[j + 1].scene][1].get("amb") if m.cuts[j + 1].scene else None) == amb:
            j += 1
        d = m.cuts[j].start + m.cuts[j].dur - m.cuts[i].start + 0.02
        if amb and d > 0.05:
            x = ambience(amb, d, i)
            f = min(int(0.01 * S.SR), len(x) // 2)
            x[:f] *= np.linspace(0, 1, f)
            x[-f:] *= np.linspace(1, 0, f)
            mx.add(x, m.cuts[i].start, 0.5)
        i = j + 1
    cache = {}
    for c in m.cuts:
        for s in c.sfx:
            name, at, gain, pan = (*((s,) if isinstance(s, str) else s), *(0.0, 0.8, 0.0)[(0 if isinstance(s, str) else len(s) - 1):])
            if name not in cache:
                cache[name] = SFX[name]()
            mx.add(cache[name], c.start + at, gain, pan)
    mx.save(path, 0.4)
