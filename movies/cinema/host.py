"""描く側（dev/examples/movie_host.rs）とのやりとり。

ゲームと同じ画面（Rust）を窓なしで開くプログラムを子プロセスで動かし、標準入出力で命令を送る。
命令は 1 コマぶんためておき、答えが要るときにまとめて送る（やりとりの形は movie_host.rs の頭を参照）。
"""
import json
import struct
import subprocess
from pathlib import Path

import numpy as np

DEV = Path(__file__).resolve().parents[2] / "dev"


def exe():
    """ビルドした movie_host（いちばん新しい物）。"""
    c = [p for d in ("ci", "release", "debug") for p in (DEV / "target" / d / "examples").glob("movie_host*")
         if p.name in ("movie_host", "movie_host.exe")]
    if not c:
        raise SystemExit("描くプログラムがありません。dev で次を実行してください：\n  cargo build --profile ci --example movie_host")
    return max(c, key=lambda p: p.stat().st_mtime)


class Host:
    def __init__(self, w, h):
        self.p = subprocess.Popen([str(exe())], stdin=subprocess.PIPE, stdout=subprocess.PIPE, cwd=str(DEV))
        self.w, self.h = w, h
        self.ops, self.bin, self.at, self._id = [], [], 0, 0
        self.call({"op": "init", "w": w, "h": h})

    def new_id(self):
        self._id += 1
        return self._id

    def put(self, arr):
        """大きな物（頂点・画素）を後ろのバイト列に足して、その場所を返す。"""
        b = np.ascontiguousarray(arr).tobytes()
        at = self.at
        self.bin.append(b)
        self.at += len(b)
        return at

    def send(self, op):
        self.ops.append(op)

    def flush(self):
        js, bn = json.dumps(self.ops).encode(), b"".join(self.bin)
        self.ops, self.bin, self.at = [], [], 0
        f = self.p.stdin
        f.write(struct.pack("<II", len(js), len(bn)))
        f.write(js)
        f.write(bn)
        f.flush()
        head = self.p.stdout.read(8)
        if len(head) < 8:
            raise RuntimeError("描くプログラムが止まりました")
        a, b = struct.unpack("<II", head)
        res, out = json.loads(self.p.stdout.read(a)), self.p.stdout.read(b)
        for r in res:
            if isinstance(r, dict) and "error" in r:
                raise RuntimeError(r["error"])
        return res, out

    def call(self, op):
        self.send(op)
        return self.flush()[0][-1]

    def close(self):
        self.p.stdin.close()
        self.p.wait()
