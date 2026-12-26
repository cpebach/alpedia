"""旅の動画を組み立てる。

    python build.py voice   声を作り、台詞の時刻とカットの長さを決める（work/plan.json）
    python build.py shots   travel_film に渡す台本を書く（work/shots.json）
    python build.py map     地図のデータを作る（work/route.json・probe_map.json）
    python build.py render  画面を撮る（work/clips/<id>.mp4）。--only id,id --stills --jobs 3
"""
import importlib, json, os, re, subprocess, sys, wave
import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
WORK = os.environ.get("TRAVEL_WORK", os.path.join(HERE, "work")).replace("\\", "/")
sys.path.insert(0, HERE)
# 台本：TRAVEL_SCRIPT=rerun で再放送版。世界・立ち絵・地図は WORK で共通、声・カット・途中の物は台本ごとに RUN へ
SCRIPT = os.environ.get("TRAVEL_SCRIPT", "script")
ST = importlib.import_module(SCRIPT)
SCENES, YOMI, CAST = ST.SCENES, ST.YOMI, getattr(ST, "CAST", {})
RUN = WORK if SCRIPT == "script" else f"{WORK}/{SCRIPT}"

SR = 44100
VOICE = {"n": ("Microsoft Ayumi", "pitch='+34%' range='-62%' rate='+14%'"), "k": ("Microsoft Haruka", "pitch='-4%' range='-62%' rate='+10%'")}
LEAD, GAP, TAIL = (0.45, 0.36, 0.85) if SCRIPT == "script" else (0.16, 0.07, 0.40)
if SCRIPT != "script":  # 掛け合いは速く
    VOICE = {"n": ("Microsoft Ayumi", "pitch='+34%' range='-50%' rate='+36%'"), "k": ("Microsoft Haruka", "pitch='-2%' range='-50%' rate='+34%'"),
             **{k: v[1:3] for k, v in CAST.items()}, **getattr(ST, "VOICE", {})}


def opt(l): return l[4] if len(l) > 4 else {}


def yomi(l):
    t = l[3] if len(l) > 3 else l[2]
    for a, b in YOMI:
        t = t.replace(a, b)
    return t


def ssml(l):
    """読み。頁（saisai の ／）の切れ目には時刻の印を入れる"""
    pg = opt(l).get("pages")
    if not pg:
        return yomi(l)
    return "".join((f"<mark name='{i}'/>" if i else "") + yomi((0, 0, 0, p[1])) for i, p in enumerate(pg))


def expand(L):
    """頁のある台詞を、頁ごとの台詞に分ける（口の動きの声は「鍵@始まりの秒」で指す）"""
    out = []
    for l in L:
        pg = l["opt"].get("pages")
        if not pg:
            out.append(l)
            continue
        f, T = l["face"], [*l["pt"], l["dur"]]
        for i, (s, _, o) in enumerate(pg):
            f = o.get("f", f)
            out.append({**l, "key": f"{l['key']}@{T[i]:.3f}", "face": f, "text": s, "t": l["t"] + T[i], "dur": T[i + 1] - T[i], "opt": o, "page": i})
    return out


def lines():
    for s in SCENES:
        for c in s["shots"]:
            for i, l in enumerate(c["lines"]):
                yield f"{c['id']}_{i}", s, c, l


def load_wav(p):
    w = wave.open(p)
    x = np.frombuffer(w.readframes(-1), "<i2").astype("f8") / 32768
    return x.reshape(-1, w.getnchannels()).mean(1), w.getframerate()


def voice():
    from scipy.signal import resample_poly, butter, sosfilt
    d = RUN + "/voice"
    os.makedirs(d, exist_ok=True)
    old = json.load(open(d + "/done.json", encoding="utf8")) if os.path.exists(d + "/done.json") else {}
    new, todo = {}, []
    for k, s, c, l in lines():
        v, p = VOICE[l[0]]
        ss = f"<speak version='1.0' xmlns='http://www.w3.org/2001/10/synthesis' xml:lang='ja-JP'><prosody {p}>{ssml(l)}</prosody></speak>"
        if v is None or not re.search("[ぁ-んァ-ヶ一-龥0-9]", re.sub("（.*?）", "", l[3] if len(l) > 3 else l[2])):
            continue  # 声の無い台詞（……）
        new[k] = v + ss
        if old.get(k) != new[k] or not os.path.exists(f"{d}/{k}.wav"):
            todo.append(f"{d}/{k}.wav\t{v}\t{ss}")
    dll = WORK + "/mark.dll"
    if todo and not os.path.exists(dll):  # 時刻の印を読む補助。Windows に入っている C# で作る
        w, f = os.environ["windir"] + "/System32/WinMetadata/", os.environ["windir"] + "/Microsoft.NET/Framework64/v4.0.30319/"
        subprocess.check_call([f + "csc.exe", "/nologo", "/t:library", "/out:" + dll.replace("/", "\\"), *[f"/r:{w}Windows.{x}.winmd" for x in ("Media", "Foundation", "Storage")],
                               *[f"/r:{f}System.Runtime{x}.dll" for x in ("", ".WindowsRuntime", ".InteropServices.WindowsRuntime")], (HERE + "/mark.cs").replace("/", "\\")])
    if todo:
        ps = []
        for j in range(3):
            q = f"{d}/list{j}.tsv"
            open(q, "w", encoding="utf8").write("\n".join(todo[j::3]))
            ps.append(subprocess.Popen(["powershell.exe", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", HERE + "/tts.ps1", q, dll]))
        assert not any(p.wait() for p in ps)
    json.dump(new, open(d + "/done.json", "w", encoding="utf8"), ensure_ascii=False)
    plan, t = [], 0.0
    hp = butter(2, 110, "high", fs=SR, output="sos")
    for s in SCENES:
        for ci, c in enumerate(s["shots"]):
            sh = {"id": c["id"], "scene": s["id"], "t": t, "lines": []}
            u = LEAD + ((1.6 if SCRIPT == "script" else 1.3) if ci == 0 and s["chapter"] else 0)
            for i, l in enumerate(c["lines"]):
                o = opt(l)
                u += float(o.get("g", 0))
                if f"{c['id']}_{i}" not in new:
                    n = float(o.get("dur", 1.0))
                    np.save(f"{d}/{c['id']}_{i}.npy", np.zeros(int(n * SR), "f4"))
                    sh["lines"].append({"key": f"{c['id']}_{i}", "who": l[0], "face": l[1], "text": l[2], "t": u, "dur": n, "opt": o, "pt": [0.0]})
                    u += n + GAP
                    continue
                x, r = load_wav(f"{d}/{c['id']}_{i}.wav")
                on = np.nonzero(np.abs(x) > 0.012)[0]
                assert len(on), (c["id"], i, l)
                i0 = max(0, on[0] - 200)
                x = x[i0:on[-1] + 900]
                pt = [0.0]
                if len(o.get("pages", ())) > 1:
                    pt += [max(0.0, float(v) - i0 / r - .04) for v in open(f"{d}/{c['id']}_{i}.wav.mk", encoding="utf8").read().split()[1::2]]
                    assert len(pt) == len(o["pages"]), (c["id"], i, pt)
                x = sosfilt(hp, resample_poly(x, 441, r // 100))
                x *= 0.115 / np.sqrt(np.mean(x[np.abs(x) > 0.02] ** 2))
                x = np.tanh(x * 1.25) / 1.25
                np.save(f"{d}/{c['id']}_{i}.npy", x.astype("f4"))
                n = len(x) / SR
                sh["lines"].append({"pt": pt, "key": f"{c['id']}_{i}", "who": l[0], "face": l[1], "text": l[2], "t": u, "dur": n, "opt": o})
                u += n + GAP
            sh["dur"] = round(max(u - (GAP if c["lines"] else 0) + c.get("tail", TAIL), c.get("min", 0)) * 30) / 30
            t += sh["dur"]
            plan.append(sh)
    json.dump(plan, open(RUN + "/plan.json", "w", encoding="utf8"), ensure_ascii=False, indent=1)
    print(f"台詞 {len(new)}（新しく {len(todo)}）・カット {len(plan)}・全体 {t / 60:.2f} 分")


def shots():
    plan = {p["id"]: p for p in json.load(open(RUN + "/plan.json", encoding="utf8"))}
    out = []
    for s in SCENES:
        for c in s["shots"]:
            if c["make"] is None:
                continue
            D = plan[c["id"]]["dur"]
            out.append({"id": c["id"], "dur": D, **c["make"](D)})
    sc = {"world": WORK + "/world", "seed": 7, "cast": getattr(ST, "BODY", {"n": "nemuri", "k": "nekosa"}), "poses": getattr(ST, "POSES", {}),
          "graphics": {"view_distance": 9000, "city_view_distance": 9000, "city_detail_distance": 450, "load_distance": 450, "terrain_patch_cells": 64,
                       "terrain_patch_step": 0.75, "terrain_far_detail": 900}, "shots": out}
    json.dump(sc, open(RUN + "/shots.json", "w", encoding="utf8"), ensure_ascii=False)
    return [x["id"] for x in out]


def render(argv):
    opt = lambda k, d=None: argv[argv.index(k) + 1] if k in argv else d
    ids = shots()
    if opt("--only"):
        ids = [i for i in ids if i in opt("--only").split(",")]
    exe = os.environ.get("TRAVEL_EXE", HERE + "/../../dev/target/debug/examples/tf.exe")
    n = int(opt("--jobs", "3"))
    still = "--stills" in argv
    dst = RUN + ("/stills" if still else "/clips")
    plan = {p["id"]: p["dur"] for p in json.load(open(RUN + "/plan.json", encoding="utf8"))}
    # 長さがそろうように分ける
    G = [[] for _ in range(n)]
    for i in sorted(ids, key=lambda i: -(plan[i] + 10)):
        min(G, key=lambda g: sum(plan[x] + 10 for x in g)).append(i)
    ps = []
    for j, g in enumerate(x for x in G if x):
        a = [exe, RUN + "/shots.json", dst, "--only", ",".join(g)] + (["--stills", opt("--stills"), "--scale", "0.4"] if still else [])
        ps.append(subprocess.Popen(a, stderr=open(f"{RUN}/render{j}.log", "w", encoding="utf8")))
    r = [p.wait() for p in ps]
    print("撮影", r)
    assert not any(r)


def mapdata():
    """右上の地図：線路・航路の形（work/route.json）と、まわりの地形（work/probe_map.json）"""
    exe = os.environ.get("TRAVEL_EXE", HERE + "/../../dev/target/debug/examples/tf.exe")
    sc = {"world": WORK + "/world", "seed": 7, "cast": {"n": "nemuri"}, "graphics": {}, "shots": []}

    def probe(q):
        json.dump({**sc, "probes": [q]}, open(WORK + "/probe.json", "w", encoding="utf8"), ensure_ascii=False)
        subprocess.check_call([exe, WORK + "/probe.json", WORK, "--scale", "0.2"])
        return json.load(open(f"{WORK}/probe_{q['id']}.json", encoding="utf8"))
    T = probe({"id": "tracks", "tracks": 1})
    R = []
    # 通る順：("rail", 線路の番号, 始まり m, 終わり m)・("sea", 航路の番号, 向き)
    for k, i, *a in (("rail", 76, 5733, 1343), ("rail", 52, 16079, 62), ("rail", 0, 62, 4444), ("rail", 69, 19154, 17966), ("rail", 29, 3142, 62), ("sea", 8, 1), ("sea", 6, -1), ("rail", 27, 0, 99999)):
        p = np.array((T["lines"] if k == "rail" else T["ferries"])[i]["p"])
        if k == "sea":
            p = p[::a[0]]
        else:
            s = np.r_[0, np.cumsum(np.linalg.norm(np.diff(p, axis=0), axis=1))] * 20000
            p = p[(s >= min(a) - 20) & (s <= max(a) + 20)][::1 if a[0] < a[1] else -1]
        R.append((k, p))
    A = np.concatenate([p for _, p in R])
    c = A.mean(0)
    c /= np.linalg.norm(c)
    json.dump([[k, p.tolist()] for k, p in R], open(WORK + "/route.json", "w"))
    probe({"id": "map", "grid": {"place": c.tolist()}, "half": float(np.arccos(A @ c).max() * 20000 * 1.18), "n": 420})


if __name__ == "__main__":
    os.makedirs(RUN, exist_ok=True)
    a = sys.argv[1]
    if a == "voice":
        voice()
    elif a == "shots":
        shots()
    elif a == "map":
        mapdata()
    elif a == "render":
        render(sys.argv[2:])
