"""Alpedia パッケージ版（Windows 64bit）を組み立てる。

  python build_package.py              → ../Alpedia/ にゲーム一式（Alpedia.exe をダブルクリックで起動）
  python build_package.py --zip        → さらに ../dist/Alpedia-win64.zip（配布用）も作る
  python build_package.py --test       → Windows 上なら組み立て後に起動テスト（描画なし）もする

必要なもの：Python 3.8 以上（OS は問わない）と、PyPI（pypi.org）につながるネット。
Windows 用の部品はすべてダウンロードして組み立てるので、組み立てる PC 自体が Windows でなくてよい。

何をしているか
1. Python 本体（runtime/）
   - python.org の「埋め込み用 Python 3.12」が取れればそれを使う（いちばん素直）
   - 取れなければ、Panda3D の Windows 用 wheel（部品を取り出すだけ。ゲームでは使わない）に入っている python312.dll・
     拡張モジュールと、このフォルダの runtime_fallback/python312.zip（標準ライブラリ、make_stdlib.py で作ったもの）を組み合わせる
2. ライブラリ（runtime/Lib/site-packages/）：requirements-windows.txt の版を Windows 用 wheel で入れる
3. ゲーム本体（game/）：このフォルダの2つ上（alpedia フォルダ）からコピーする。元のフォルダは一切変更しない
   - game/saves・game/logs・game/config/settings.json・game/mods に後から足したものは、作り直しても消さない
4. 起動用の boot.py、ランチャー（Alpedia.exe / Alpedia-console.exe）
物理コアと画面は Rust（game/lib/alpedia_core.pyd・alpedia_view.pyd。開発版と同じ abi3 の物。native/build_windows.bat が作る）。
"""
import argparse
import io
import json
import os
import shutil
import stat
import subprocess
import sys
import time
import urllib.request
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent                 # packages/windows/build
PKG = HERE.parent                                      # packages/windows
SRC = PKG.parent.parent / "dev"                        # alpedia/dev（開発版のゲーム）
OUT = PKG / "Alpedia"
CACHE = HERE / "cache"

PY_VER = "3.12.10"
PARTS_WHEEL = "panda3d==1.10.16"        # python312.dll（予備）・MSVCP140.dll を取り出すだけ（ゲームでは使わない）
PY_TAG = "312"
EMBED_URL = f"https://www.python.org/ftp/python/{PY_VER}/python-{PY_VER}-embed-amd64.zip"

GAME_ITEMS = ["main", "sauce", "run.py", "README.md"]          # 毎回入れ替える
GAME_KEEP = ["mods"]                                           # 足りないものだけ足す（本体の MOD は入れ替える）
SKIP_NAMES = {"__pycache__", ".trash", ".git"}
TRIM_TESTS = ("numpy", "PIL", "av")


def log(*a):
    print("[build]", *a, flush=True)


# ---------------------------------------------------------------------------
# ダウンロード
# ---------------------------------------------------------------------------
def fetch(url, dest):
    dest = Path(dest)
    if dest.exists() and dest.stat().st_size > 0:
        return dest
    dest.parent.mkdir(parents=True, exist_ok=True)
    log("ダウンロード:", url)
    with urllib.request.urlopen(url, timeout=60) as r:
        data = r.read()
    dest.write_bytes(data)
    return dest


def download_wheels():
    # 毎回、空のフォルダに「今の requirements に要る物だけ」を集める（前に取った物は --find-links で使い回す）。
    # 置き場をそのまま使うと、requirements から外したライブラリ（前の版の Panda3D・numba など）の wheel が残っていて、
    # それも同梱されてしまう
    wh, new = CACHE / "wheels", CACHE / "wheels.new"
    wh.mkdir(parents=True, exist_ok=True)
    if new.exists():
        shutil.rmtree(new)
    new.mkdir(parents=True)
    cmd = [sys.executable, "-m", "pip", "download", "-r", str(HERE / "requirements-windows.txt"),
           "--only-binary=:all:", "--platform", "win_amd64", "--python-version", PY_VER.rsplit(".", 1)[0],
           "--implementation", "cp", "--abi", f"cp{PY_TAG}", "-d", str(new), "--find-links", str(wh),
           "--disable-pip-version-check", "-q"]
    log("Windows 用ライブラリを取得中（初回は数百 MB）")
    subprocess.run(cmd, check=True)
    _retry(shutil.rmtree, wh)
    _retry(os.rename, new, wh)
    return sorted(wh.glob("*.whl"))


def download_parts():
    """Python 本体の部品（python312.dll の予備・C++ ランタイム）を取り出す wheel。"""
    d = CACHE / "parts"
    d.mkdir(parents=True, exist_ok=True)
    cmd = [sys.executable, "-m", "pip", "download", PARTS_WHEEL, "--no-deps",
           "--only-binary=:all:", "--platform", "win_amd64", "--python-version", PY_VER.rsplit(".", 1)[0],
           "--implementation", "cp", "--abi", f"cp{PY_TAG}", "-d", str(d), "--disable-pip-version-check", "-q"]
    subprocess.run(cmd, check=True)
    return next(w for w in d.glob("*.whl") if "gltf" not in w.name)


# ---------------------------------------------------------------------------
# Python 本体
# ---------------------------------------------------------------------------
PTH = f"""python{PY_TAG}.zip
.
Lib\\site-packages
import site
"""


def build_runtime(rt, parts):
    if rt.exists():
        _clear(rt)
    rt.mkdir(parents=True, exist_ok=True)
    how = None
    try:
        z = fetch(EMBED_URL, CACHE / Path(EMBED_URL).name)
        with zipfile.ZipFile(z) as zf:
            zf.extractall(rt)
        how = f"python.org 埋め込み用 Python {PY_VER}"
    except Exception as e:  # noqa: BLE001
        log("python.org から取得できませんでした（予備の組み合わせを使います）:", e)
    with zipfile.ZipFile(parts) as zf:
        names = zf.namelist()
        if how is None:
            for n in names:
                if n.startswith("deploy_libs/") and not n.endswith("/"):
                    (rt / Path(n).name).write_bytes(zf.read(n))
            fb = HERE / "runtime_fallback" / f"python{PY_TAG}.zip"
            if not fb.exists():
                sys.exit(f"{fb} がありません（make_stdlib.py を Python 3.12 で実行して作ってください）")
            shutil.copy2(fb, rt / f"python{PY_TAG}.zip")
            how = "部品の wheel の python312.dll ＋ 予備の標準ライブラリ（runtime_fallback）"
        # C++ ランタイム（ライブラリが使う）
        for n in names:
            if Path(n).name.lower() == "msvcp140.dll" and not (rt / "MSVCP140.dll").exists():
                (rt / "MSVCP140.dll").write_bytes(zf.read(n))
    for p in rt.glob("python*._pth"):
        p.unlink()
    (rt / f"python{PY_TAG}._pth").write_text(PTH, encoding="utf-8")
    (rt / "RUNTIME.txt").write_text(how + "\n", encoding="utf-8")
    log("Python 本体:", how)
    return how


def install_wheels(site, wheels):
    site.mkdir(parents=True, exist_ok=True)
    for w in wheels:
        with zipfile.ZipFile(w) as zf:
            for info in zf.infolist():
                n = info.filename
                if n.endswith("/"):
                    continue
                parts = n.split("/")
                if parts[0].endswith(".data"):
                    if len(parts) > 2 and parts[1] in ("purelib", "platlib"):
                        parts = parts[2:]
                    else:
                        continue                         # scripts / headers / data は使わない
                if parts[0] in TRIM_TESTS and "tests" in parts[1:-1]:
                    continue                             # ライブラリ自身のテスト
                dest = site.joinpath(*parts)
                dest.parent.mkdir(parents=True, exist_ok=True)
                with zf.open(info) as src, open(dest, "wb") as dst:
                    shutil.copyfileobj(src, dst)
        log("  入れた:", w.name)


# ---------------------------------------------------------------------------
# ゲーム本体と起動まわり
# ---------------------------------------------------------------------------
def _ignore(_d, names):
    return [n for n in names if n in SKIP_NAMES or n.endswith(".pyc")]


def _retry(fn, *a, tries=8):
    """OneDrive の同期・エクスプローラー・ウイルス対策が一瞬ファイルをつかんでいると「アクセスが拒否されました」になるので、
    読み取り専用を外して少し待ちながら何度かやり直す。"""
    for k in range(tries):
        try:
            return fn(*a)
        except PermissionError:
            if k == tries - 1:
                raise
            for x in a:
                try:
                    if isinstance(x, (str, Path)) and Path(x).exists():
                        os.chmod(x, stat.S_IWRITE | stat.S_IREAD)
                except OSError:
                    pass
            time.sleep(0.3 * (k + 1))


def _clear(path):
    """フォルダの中身を消す（ファイルは消せるまでやり直す。フォルダ自体は消せなければ残す）。
    Windows ではエクスプローラーや OneDrive が開いているだけでフォルダを消せないことがあるため。"""
    path = Path(path)
    for t in sorted(path.rglob("*"), key=lambda x: len(x.parts), reverse=True):
        if t.is_dir() and not t.is_symlink():
            try:
                os.rmdir(t)
            except OSError:
                pass                        # 開かれている空のフォルダは残る（中身は消えている）
        else:
            _retry(os.unlink, t)
    # 1回目で消せなかった空のフォルダ（同期が一瞬つかんでいた物）を、もう一度消してみる
    for t in sorted((x for x in path.rglob("*") if x.is_dir()), key=lambda x: len(x.parts), reverse=True):
        try:
            os.rmdir(t)
        except OSError:
            pass
    try:
        os.rmdir(path)
    except OSError:
        pass


def sync_tree(s, d):
    """s の中身を d にそろえる（フォルダは消さずに、ファイルを上書き・足す・余分なファイルを消す）。
    フォルダごと消して作り直すと、OneDrive やエクスプローラーがフォルダを開いているだけで失敗するため。"""
    if s.is_file():
        if d.is_dir():
            _clear(d)
        d.parent.mkdir(parents=True, exist_ok=True)
        _retry(shutil.copy2, s, d)
        return
    want = set()
    for p in s.rglob("*"):
        rel = p.relative_to(s)
        if any(x in SKIP_NAMES for x in rel.parts):
            continue
        want.add(rel)
        t = d / rel
        if p.is_dir():
            t.mkdir(parents=True, exist_ok=True)
            continue
        if t.is_file():
            ss, ts = p.stat(), t.stat()
            if ss.st_size == ts.st_size and int(ss.st_mtime) == int(ts.st_mtime):
                continue                    # 同じファイル（コピー済み）
        t.parent.mkdir(parents=True, exist_ok=True)
        _retry(shutil.copy2, p, t)
    if not d.is_dir():
        return
    stale = 0
    for t in sorted(d.rglob("*"), key=lambda x: len(x.parts), reverse=True):
        rel = t.relative_to(d)
        if rel in want or any(x in SKIP_NAMES for x in rel.parts):
            continue
        try:
            if t.is_dir():
                if not any(t.iterdir()):
                    _retry(os.rmdir, t)
            else:
                _retry(os.unlink, t)
        except OSError as e:
            stale += 1
            log("消せないファイルを残しました（動作には影響しません）:", t, e)
    if stale:
        log(f"  残したもの {stale} 個")


def copy_game(game):
    game.mkdir(parents=True, exist_ok=True)
    for item in GAME_ITEMS:
        s, d = SRC / item, game / item
        if s.exists():
            sync_tree(s, d)
    # 本体に入っている MOD（mod.json の "builtin": true。サバイバル・街）は毎回入れ替える
    for mj in sorted((SRC / "mods").glob("*/mod.json")):
        try:
            builtin = json.loads(mj.read_text(encoding="utf-8")).get("builtin")
        except Exception:  # noqa: BLE001
            builtin = False
        if builtin:
            sync_tree(mj.parent, game / "mods" / mj.parent.name)
    # 前は本体に入っていたが今は無い MOD（"builtin": true なのに dev/mods に無い。前の版のサバイバルの MOD など）は消す
    for mj in sorted((game / "mods").glob("*/mod.json")):
        try:
            builtin = json.loads(mj.read_text(encoding="utf-8")).get("builtin")
        except Exception:  # noqa: BLE001
            builtin = False
        if builtin and not (SRC / "mods" / mj.parent.name).exists():
            _clear(mj.parent)
            log("今は無い本体の MOD を消しました:", mj.parent.name)
    # そのほかの MOD（VRM の見た目・モーション・BGM・例）：後から足したファイルは残し、足りないものを足す。
    # 元（dev）のほうが新しいファイルは入れ替える（足すだけだと、前の版のプログラムが残って動かなくなる）
    for item in GAME_KEEP:
        s = SRC / item
        if not s.exists():
            continue
        for p in s.rglob("*"):
            if p.is_dir() or any(x in SKIP_NAMES for x in p.parts):
                continue
            d = game / item / p.relative_to(s)
            if not d.exists() or int(p.stat().st_mtime) > int(d.stat().st_mtime):
                d.parent.mkdir(parents=True, exist_ok=True)
                _retry(shutil.copy2, p, d)
    # Rust の物理コアと画面（native/build_windows.bat で作った lib/alpedia_core.pyd・alpedia_view.pyd。どちらも必要）
    #   開発版と同じ abi3 の物を使う（同梱の Python の python3.dll で読める）。前は Python 3.12 専用の *.cp312-win_amd64.pyd を
    #   別に作っていたが、作り直し忘れの古い物が優先して読まれ、起動で落ちた（A-32）。名前に版の付いた物は入れず、残っていれば消す
    if not (game.parent / "runtime" / "python3.dll").exists():
        sys.exit("同梱の Python に python3.dll がありません（Rust の abi3 の物を読めません）。python.org の埋め込み用 Python で作り直してください")
    (game / "lib").mkdir(exist_ok=True)
    for mod, what in (("alpedia_core", "物理コア"), ("alpedia_view", "画面")):
        pyd = SRC / "lib" / f"{mod}.pyd"
        if not pyd.exists():
            sys.exit(f"Rust の{what}（lib/{mod}.pyd）がありません。native/build_windows.bat で作ってください")
        for old in (game / "lib").glob(f"{mod}.*.pyd"):
            _retry(old.unlink)
            log("古い Rust のモジュールを消しました:", old.name)
        _retry(shutil.copy2, pyd, game / "lib" / pyd.name)
        log(f"Rust の{what}を入れました:", pyd.name)
    for d in ("saves", "logs", "config"):
        (game / d).mkdir(exist_ok=True)
    cfg_path = game / "config" / "settings.json"
    if not cfg_path.exists():                            # 設定はパッケージ版で変えたものを優先（初回だけ元からコピー）
        cfg = {}
        try:
            cfg = json.loads((SRC / "config" / "settings.json").read_text(encoding="utf-8"))
        except Exception:  # noqa: BLE001
            pass
        cfg_path.write_text(json.dumps(cfg, indent=2, ensure_ascii=False), encoding="utf-8")
    log("ゲーム本体をコピー:", SRC)


def copy_boot(out):
    overlay = HERE / "overlay"
    _retry(shutil.copy2, overlay / "boot.py", out / "boot.py")
    for bat in overlay.glob("*.bat"):                    # LANで公開できるようにする.bat など
        _retry(shutil.copy2, bat, out / bat.name)
    old = out / "alpedia_gpu"                            # 前の版の GPU 高速化（Panda3D 用）は消す
    if old.exists():
        shutil.rmtree(old, ignore_errors=True)
    launcher = HERE / "launcher"
    exes = [launcher / "Alpedia.exe", launcher / "Alpedia-console.exe"]
    try:                                                 # ziglang があれば作り直す（なければ同梱の exe を使う）
        import ziglang  # noqa: F401
        sys.path.insert(0, str(launcher))
        import build_launcher
        exes = build_launcher.build(launcher)
    except ImportError:
        pass
    except Exception as e:  # noqa: BLE001
        log("ランチャーの作り直しに失敗（同梱の exe を使います）:", e)
    for e in exes:
        _retry(shutil.copy2, e, out / e.name)


def make_zip(out):
    dist = PKG / "dist"
    dist.mkdir(exist_ok=True)
    zp = dist / "Alpedia-win64.zip"
    log("配布用 zip を作成:", zp)
    with zipfile.ZipFile(zp, "w", zipfile.ZIP_DEFLATED, compresslevel=6) as z:
        for p in sorted(out.rglob("*")):
            rel = p.relative_to(out)
            top = rel.parts[0]
            if p.is_dir() or top == "cache" or "__pycache__" in rel.parts:
                continue
            if len(rel.parts) == 1 and p.suffix.lower() == ".zip":
                continue            # Alpedia フォルダに置いてある古い zip などは入れない
            if top == "game" and len(rel.parts) > 1 and rel.parts[1] in ("saves", "logs"):
                continue
            z.write(p, Path("Alpedia") / rel)
    log(f"  {zp.stat().st_size / 1e6:.0f} MB")


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--zip", action="store_true", help="配布用 zip も作る")
    ap.add_argument("--test", action="store_true", help="組み立て後に起動テスト（Windows のみ）")
    ap.add_argument("--skip-runtime", action="store_true", help="Python 本体とライブラリは作り直さない（ゲームだけ更新）")
    args = ap.parse_args()
    if not (SRC / "run.py").exists():
        sys.exit(f"元のゲームが見つかりません: {SRC}")
    OUT.mkdir(parents=True, exist_ok=True)
    rt = OUT / "runtime"
    if not args.skip_runtime or not rt.exists():
        wheels = download_wheels()
        build_runtime(rt, download_parts())
        install_wheels(rt / "Lib" / "site-packages", wheels)
    copy_game(OUT / "game")
    copy_boot(OUT)
    (OUT / "cache").mkdir(exist_ok=True)
    if args.zip:
        make_zip(OUT)
    if args.test:
        if os.name != "nt":
            log("起動テストは Windows でだけできます（スキップ）")
        else:
            r = subprocess.run([str(OUT / "Alpedia-console.exe"), "--headless", "--steps", "120"], cwd=OUT)
            log("起動テスト:", "成功" if r.returncode == 0 else f"失敗（{r.returncode}）")
            if r.returncode:
                sys.exit(r.returncode)
    log("完了:", OUT / "Alpedia.exe")


if __name__ == "__main__":
    main()
