"""ムービーを描いて mp4 にする。

    python render.py 01_prologue                  → output/01_prologue.mp4（1280×720、30 コマ/秒、音つき）
    python render.py all --jobs 4 --install       全部描いて、ゲームのフォルダ（dev/mods/story/movies/）へ入れる
    python render.py 01_prologue --sheet          カットごとの真ん中のコマを並べた一覧（output/stills/）だけ作る
    python render.py 01_prologue --cuts 3-6       そのカットだけの一覧
    python render.py vol2 --jobs 4 --install      vol.2 の全部（名前の頭が v2_ の物）を、dev/mods/story2/movies/ へ（vol.3 は vol3）
    python render.py all --check                  演出の決まり（アップは 1 人など）を守っているか
    python render.py all --audio                  絵はそのままで、音だけ作り直す
"""
import argparse
import importlib
import subprocess
import sys
import time
from pathlib import Path

import numpy as np

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
OUT, MODS = HERE / "output", HERE.parent / "dev" / "mods"
VOL2, VOL3 = (sorted(p.stem for p in (HERE / "scenes").glob(f"v{k}_[0-9]*.py")) for k in (2, 3))
NAMES = sorted(p.stem[1:] for p in (HERE / "scenes").glob("m[0-9]*.py")) + VOL2 + VOL3


def game(name):
    """ゲームの中の置き場所。v2_01_number → dev/mods/story2/movies/01_number.mp4"""
    vol = name[1] if name.startswith(("v2_", "v3_")) else ""
    return MODS / f"story{vol}" / "movies" / f"{name[3:] if vol else name}.mp4"


def load(name):
    return importlib.import_module(f"scenes.{name}" if name.startswith(("v2_", "v3_")) else f"scenes.m{name}").M


def parse(s, n):
    if not s:
        return list(range(n))
    out = []
    for p in s.split(","):
        a, _, b = p.partition("-")
        out += range(int(a), int(b or a) + 1)
    return [i for i in out if i < n]


def sheet(name, cuts, per=1, cols=5):
    import cv2
    from cinema.show import Player
    m = load(name)
    ids = parse(cuts, len(m.cuts))
    pl, tiles = Player(m, 1), []
    for i in ids:
        c = m.cuts[i]
        n = round(c.dur * 30)
        for f in pl.frames(c, [n // 2] if per == 1 else np.linspace(0, n - 1, per)):
            im = cv2.resize(f, (480, 270), interpolation=cv2.INTER_AREA)
            cv2.putText(im, f"{i} {c.start:.1f}+{c.dur:.1f}", (5, 14), 0, 0.42, (0, 0, 0), 3)
            cv2.putText(im, f"{i} {c.start:.1f}+{c.dur:.1f}", (5, 14), 0, 0.42, (0, 255, 120), 1)
            tiles.append(im)
    while len(tiles) % cols:
        tiles.append(np.zeros((270, 480, 3), np.uint8))
    (OUT / "stills").mkdir(parents=True, exist_ok=True)
    for k in range(0, len(tiles), cols * 6):
        t = tiles[k:k + cols * 6]
        img = np.vstack([np.hstack(t[j:j + cols]) for j in range(0, len(t), cols)])
        p = OUT / "stills" / f"{name}_{k // (cols * 6)}.jpg"
        cv2.imwrite(str(p), img[..., ::-1], [cv2.IMWRITE_JPEG_QUALITY, 88])
        print(p)


def part(name, k, jobs):
    """カットを jobs 個に分けたうちの k 番めを描く（別プロセスで動かす）。"""
    from cinema.show import Player
    m = load(name)
    edges = np.linspace(0, m.duration, jobs + 1)
    cuts = [c for c in m.cuts if edges[k] <= c.start + 1e-6 < edges[k + 1]]
    p = OUT / "parts" / f"{name}_{k}.mkv"
    enc = subprocess.Popen(["ffmpeg", "-y", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", "1280x720", "-r", "30", "-i", "-",
                            "-c:v", "libx264", "-preset", "ultrafast", "-qp", "8", "-pix_fmt", "yuv444p", str(p)], stdin=subprocess.PIPE)
    pl, lum = Player(m), []
    for c in cuts:
        for f in pl.frames(c):
            enc.stdin.write(np.ascontiguousarray(f).tobytes())
            lum.append(f[::8, ::8].astype(np.float32).mean(axis=2) / 255)
    enc.stdin.close()
    enc.wait()
    np.save(OUT / "parts" / f"{name}_{k}.npy", np.array(lum, np.float16))


def flashes(lum):
    """光の点滅（明るさが画面の 1/4 以上で 1 割より大きく上下する）の、1 秒の中での最大の回数。3 回までなら安全とされる。"""
    d = np.diff(lum.astype(np.float32), axis=0)
    up, dn = ((d > 0.1).mean((1, 2)) > 0.25), ((d < -0.1).mean((1, 2)) > 0.25)
    ev, last = [], 0
    for i in range(len(d)):
        s = 1 if up[i] and not dn[i] else -1 if dn[i] and not up[i] else 0
        if s and s != last:
            ev.append(i)
            last = s
    return max((sum(1 for e in ev if a <= e < a + 30) // 2, a / 30) for a in ([0] + ev))


def movie(name, jobs, audio_only=False):
    from cinema import mix
    m = load(name)
    out, wav = OUT / f"{name}.mp4", OUT / f"{name}.wav"
    (OUT / "parts").mkdir(parents=True, exist_ok=True)
    mix.make(m, wav)
    T = time.time()
    if audio_only:
        src = ["-i", str(game(name))]
        enc = ["-c:v", "copy"]
    else:
        ps = [subprocess.Popen([sys.executable, __file__, name, "--part", f"{k}/{jobs}"]) for k in range(jobs)]
        if any([p.wait() for p in ps]):
            raise SystemExit(f"{name}: 描けませんでした")
        n, t = flashes(np.concatenate([np.load(OUT / "parts" / f"{name}_{k}.npy") for k in range(jobs)]))
        if n > 3:
            print(f"  注意：{name} は {t:.1f} 秒から 1 秒に {n} 回の点滅")
        lst = OUT / "parts" / f"{name}.txt"
        lst.write_text("".join(f"file '{name}_{k}.mkv'\n" for k in range(jobs)))
        src = ["-f", "concat", "-i", lst.as_posix()]        # 古い ffmpeg は \ の道だと隣のファイルを探せない
        enc = ["-c:v", "libx264", "-preset", "slow", "-crf", "21", "-pix_fmt", "yuv420p", "-r", "30", "-g", "150"]
    subprocess.run(["ffmpeg", "-y", "-loglevel", "error", *src, "-i", str(wav), "-map", "0:v:0", "-map", "1:a:0", *enc, "-c:a", "aac", "-strict", "-2", "-b:a", "160k",
                    "-shortest", "-movflags", "+faststart", str(out)], check=True)
    wav.unlink()
    print(f"{name}: {m.duration:.1f} 秒・{len(m.cuts)} カット（{time.time() - T:.0f} 秒で完成、{out.stat().st_size / 1e6:.1f} MB）", flush=True)
    return out


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("names", nargs="+")
    ap.add_argument("--sheet", action="store_true")
    ap.add_argument("--per", type=int, default=1)
    ap.add_argument("--cuts", default="")
    ap.add_argument("--check", action="store_true")
    ap.add_argument("--audio", action="store_true")
    ap.add_argument("--install", action="store_true")
    ap.add_argument("--jobs", type=int, default=4)
    ap.add_argument("--part", default="")
    a = ap.parse_args()
    names = {"all": NAMES, "vol2": VOL2, "vol3": VOL3}.get(a.names[0], a.names)
    if a.part:
        k, n = map(int, a.part.split("/"))
        return part(names[0], k, n)
    bad = [x for n in names for x in load(n).check()]
    print("\n".join(bad) if bad else "演出の決まり：問題なし")
    if a.check:
        for n in names:
            m = load(n)
            print(f"  {n}: {m.duration:.1f} 秒・{len(m.cuts)} カット（平均 {m.duration / len(m.cuts):.2f} 秒）")
        return sys.exit(bool(bad))
    for n in names:
        if a.sheet or a.cuts:
            sheet(n, a.cuts, a.per)
            continue
        out = movie(n, a.jobs, a.audio)
        if a.install:
            game(n).write_bytes(out.read_bytes())


if __name__ == "__main__":
    main()
