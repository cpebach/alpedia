"""立ち絵：VRM を直接読み、顔まわりだけを numpy で描いて、表情・口・まばたきの差分（透過 PNG）を作る。

    python portrait.py <出力のフォルダ> [--size 720] [--who 人,人] [--faces 表情,表情] [--test]

出力：<人>_<表情>_<口0〜2>_<目0〜1>.png（同じ大きさ・同じ位置）
"""
import json, struct, sys, io, os
import numpy as np
from PIL import Image, ImageFilter
from concurrent.futures import ProcessPoolExecutor

HERE = os.path.dirname(os.path.abspath(__file__))
VRM = os.path.join(HERE, "..", "..", "dev", "mods", "skinmodel(dummy)")
SS = 2  # 何倍で描いて縮めるか

# 表情：モーフの重み（目を閉じる・口は別に足す）
FACES = {
    "normal": {},
    "smile": {"Fcl_BRW_Fun": 0.9, "Fcl_MTH_Fun": 0.9, "Fcl_EYE_Fun": 0.35},
    "joy": {"Fcl_BRW_Joy": 1.0, "Fcl_EYE_Joy": 1.0, "Fcl_MTH_Fun": 1.0},
    "angry": {"Fcl_BRW_Angry": 1.0, "Fcl_EYE_Angry": 0.6, "Fcl_MTH_Angry": 0.5},
    "sad": {"Fcl_BRW_Sorrow": 1.0, "Fcl_EYE_Sorrow": 0.8, "Fcl_MTH_Sorrow": 0.6},
    "wow": {"Fcl_BRW_Surprised": 1.0, "Fcl_EYE_Surprised": 0.8, "Fcl_EYE_Spread": 0.5},
    "smug": {"Fcl_BRW_Angry": 0.6, "Fcl_EYE_Fun": 0.5, "Fcl_MTH_Up": 0.8, "Fcl_MTH_Fun": 0.4},
}
MOUTH = [{}, {"Fcl_MTH_A": 0.35}, {"Fcl_MTH_A": 0.85}]
CT = {5120: "i1", 5121: "u1", 5122: "<i2", 5123: "<u2", 5125: "<u4", 5126: "<f4"}
NC = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4, "MAT4": 16}


class Vrm:
    def __init__(self, path):
        b = open(path, "rb").read()
        n = struct.unpack("<I", b[12:16])[0]
        self.g, self.bin = json.loads(b[20:20 + n]), b[28 + n:]
        g = self.g
        self.names = next(m["extras"]["targetNames"] if "extras" in m and "targetNames" in m["extras"] else m["primitives"][0]["extras"]["targetNames"]
                          for m in g["meshes"] if m["primitives"][0].get("targets"))
        par = {c: i for i, x in enumerate(g["nodes"]) for c in x.get("children", [])}
        self.world = [None] * len(g["nodes"])

        def wm(i):
            if self.world[i] is None:
                x = g["nodes"][i]
                m = np.eye(4)
                qx, qy, qz, qw = x.get("rotation", [0, 0, 0, 1])
                m[:3, :3] = np.array([[1 - 2 * (qy * qy + qz * qz), 2 * (qx * qy - qz * qw), 2 * (qx * qz + qy * qw)],
                                      [2 * (qx * qy + qz * qw), 1 - 2 * (qx * qx + qz * qz), 2 * (qy * qz - qx * qw)],
                                      [2 * (qx * qz - qy * qw), 2 * (qy * qz + qx * qw), 1 - 2 * (qx * qx + qy * qy)]]) * np.array(x.get("scale", [1, 1, 1]))
                m[:3, 3] = x.get("translation", [0, 0, 0])
                self.world[i] = (wm(par[i]) @ m) if i in par else m
            return self.world[i]
        for i in range(len(g["nodes"])):
            wm(i)
        self.head = self.world[g["extensions"]["VRMC_vrm"]["humanoid"]["humanBones"]["head"]["node"]][:3, 3]
        self.tex = {}

    def acc(self, i):
        a = self.g["accessors"][i]
        n, dt = NC[a["type"]], np.dtype(CT[a["componentType"]])

        def view(bv, off, cnt, k, d):
            v = self.g["bufferViews"][bv]
            o = v.get("byteOffset", 0) + off
            st = v.get("byteStride", k * d.itemsize)
            raw = np.frombuffer(self.bin, "u1", st * (cnt - 1) + k * d.itemsize, o)
            ix = np.arange(cnt)[:, None] * st + np.arange(k * d.itemsize)
            return np.frombuffer(raw[ix].tobytes(), d).reshape(cnt, k)
        out = view(a["bufferView"], a.get("byteOffset", 0), a["count"], n, dt).astype("f8") if "bufferView" in a else np.zeros((a["count"], n))
        if "sparse" in a:
            s = a["sparse"]
            ix = view(s["indices"]["bufferView"], s["indices"].get("byteOffset", 0), s["count"], 1, np.dtype(CT[s["indices"]["componentType"]]))[:, 0]
            out[ix] = view(s["values"]["bufferView"], s["values"].get("byteOffset", 0), s["count"], n, dt)
        if a.get("normalized"):
            out /= np.iinfo(dt).max
        return out

    def texture(self, m):
        t = self.g["materials"][m]["pbrMetallicRoughness"].get("baseColorTexture")
        if t is None:
            return np.full((1, 1, 4), 255.0)
        i = self.g["textures"][t["index"]]["source"]
        if i not in self.tex:
            v = self.g["bufferViews"][self.g["images"][i]["bufferView"]]
            o = v.get("byteOffset", 0)
            self.tex[i] = np.asarray(Image.open(io.BytesIO(self.bin[o:o + v["byteLength"]])).convert("RGBA"), "f8")
        return self.tex[i]

    def prims(self, morph, face):
        """(材質, 頂点, 法線, uv, 三角形)。face：顔の面か、それ以外か"""
        g = self.g
        for nd in g["nodes"]:
            if "mesh" not in nd:
                continue
            me = g["meshes"][nd["mesh"]]
            if me["name"].startswith("Face") != face:
                continue
            if "skin" in nd:
                sk = g["skins"][nd["skin"]]
                ibm = self.acc(sk["inverseBindMatrices"]).reshape(-1, 4, 4).transpose(0, 2, 1)
                jm = np.array([self.world[j] for j in sk["joints"]]) @ ibm
            else:  # 骨に付けた小物（帽子・めがね）
                jm = self.world[g["nodes"].index(nd)][None]
            for p in me["primitives"]:
                at = p["attributes"]
                pos, nor = self.acc(at["POSITION"]), self.acc(at["NORMAL"])
                for k, w in morph.items():
                    if w and p.get("targets"):
                        pos = pos + w * self.acc(p["targets"][self.names.index(k)]["POSITION"])
                if "skin" in nd:
                    j, w = self.acc(at["JOINTS_0"]).astype(int), self.acc(at["WEIGHTS_0"])
                else:
                    j, w = np.zeros((len(pos), 1), int), np.ones((len(pos), 1))
                M = (jm[j] * w[:, :, None, None]).sum(1) / w.sum(1)[:, None, None]
                q = np.einsum("nij,nj->ni", M[:, :3, :3], pos) + M[:, :3, 3]
                r = np.einsum("nij,nj->ni", M[:, :3, :3], nor)
                yield p["material"], q, r / np.linalg.norm(r, axis=1, keepdims=True).clip(1e-9), self.acc(at["TEXCOORD_0"]), self.acc(p["indices"]).astype(int).reshape(-1, 3)


class Raster:
    def __init__(self, n):
        self.n = n
        self.rgb, self.a, self.z = np.zeros((n, n, 3)), np.zeros((n, n)), np.full((n, n), -1e9)

    def copy(self):
        r = Raster.__new__(Raster)
        r.n, r.rgb, r.a, r.z = self.n, self.rgb.copy(), self.a.copy(), self.z.copy()
        return r

    def draw(self, P, N, uv, tri, tex, blend, light, bias=0.0):
        """P：画面の座標（x 右・y 下・z 手前）"""
        th, tw = tex.shape[:2]
        n = self.n
        t = P[tri]
        lo, hi = np.floor(t[:, :, :2].min(1)).astype(int), np.ceil(t[:, :, :2].max(1)).astype(int) + 1
        lo, hi = lo.clip(0, n), hi.clip(0, n)
        a, b, c = t[:, 0], t[:, 1], t[:, 2]
        det = (b[:, 0] - a[:, 0]) * (c[:, 1] - a[:, 1]) - (c[:, 0] - a[:, 0]) * (b[:, 1] - a[:, 1])
        for k in np.nonzero((hi > lo).all(1) & (np.abs(det) > 1e-9))[0]:
            (x0, y0), (x1, y1) = lo[k], hi[k]
            X, Y = np.arange(x0, x1) + 0.5, (np.arange(y0, y1) + 0.5)[:, None]
            A, B, C, d = a[k], b[k], c[k], det[k]
            v = ((X - A[0]) * (C[1] - A[1]) - (C[0] - A[0]) * (Y - A[1])) / d
            w = ((B[0] - A[0]) * (Y - A[1]) - (X - A[0]) * (B[1] - A[1])) / d
            u = 1 - v - w
            z = u * A[2] + v * B[2] + w * C[2] + bias
            m = (u >= -1e-6) & (v >= -1e-6) & (w >= -1e-6) & (z > self.z[y0:y1, x0:x1])
            if not m.any():
                continue
            u, v, w, z = u[m], v[m], w[m], z[m]
            i, j, l = tri[k]
            q = u[:, None] * uv[i] + v[:, None] * uv[j] + w[:, None] * uv[l]
            s = tex[(q[:, 1] * th).astype(int) % th, (q[:, 0] * tw).astype(int) % tw]
            al = s[:, 3] / 255
            nn = u[:, None] * N[i] + v[:, None] * N[j] + w[:, None] * N[l]
            sh = np.clip((nn @ light) * 4 + 0.6, 0, 1)[:, None]
            col = s[:, :3] * (np.array([0.80, 0.76, 0.86]) * (1 - sh) + sh)
            iy, ix = np.nonzero(m)
            iy, ix = iy + y0, ix + x0
            if blend:
                self.rgb[iy, ix] = self.rgb[iy, ix] * (1 - al[:, None]) + col * al[:, None]
                self.a[iy, ix] = np.maximum(self.a[iy, ix], al)
            else:
                ok = al > 0.5
                iy, ix = iy[ok], ix[ok]
                self.rgb[iy, ix], self.a[iy, ix], self.z[iy, ix] = col[ok], 1.0, z[ok]


SETUP = {
    # half：映す半分の幅（m）、cy：頭の骨からの高さ、yaw：向き（度）。首から下は描かない（ゆっくりの頭）
    "nemuri": {"half": 0.205, "cy": 0.085, "yaw": -12},
    "nekosa": {"half": 0.205, "cy": 0.075, "yaw": 12},
}
# 旅先で会う人（再放送版）
for _w in ("dabai", "sakura", "kingi", "sirotsu", "kensu", "rutero", "donachi", "mikaga", "omiku"):
    SETUP[_w] = {"half": 0.215, "cy": 0.08, "yaw": 8}


def view(v, who, size):
    c = SETUP[who]
    a = np.radians(c["yaw"])
    R = np.array([[np.cos(a), 0, np.sin(a)], [0, 1, 0], [-np.sin(a), 0, np.cos(a)]])
    k = size / 2 / c["half"]

    def f(p, n):
        q = (p - v.head) @ R.T
        # VRM 1.0 は +z が顔の向き。画面の右は -x… ではなく、正面から見ると +x が右
        s = 1 / (1 - q[:, 2:3] * 0.45)
        return np.hstack([size / 2 + q[:, :1] * k * s * 1.06, size / 2 - (q[:, 1:2] - c["cy"]) * k * s * 0.95, q[:, 2:3] * k]), n @ R.T
    return f


def base(v, who, size):
    """顔以外（髪）"""
    r = Raster(size)
    f = view(v, who, size)
    light = np.array([0.35, 0.45, 0.82])
    for m, p, n, uv, tri in v.prims({}, False):
        nm = v.g["materials"][m]["name"]
        if "HAIR" not in nm and "Accessory" not in nm and "Glass" not in nm:
            continue
        q, nn = f(p, n)
        r.draw(q, nn, uv, tri, v.texture(m), False, light)
    return r


def finish(r, size):
    al = Image.fromarray((r.a.clip(0, 1) * 255).astype("u1"))
    im = Image.fromarray(np.dstack([r.rgb.clip(0, 255), r.a.clip(0, 1) * 255]).astype("u1"), "RGBA")
    # 奥行きの段差と、外側のふちに線
    z = np.where(r.a > 0, r.z, -1e4)
    e = np.zeros_like(z)
    for ax in (0, 1):
        for s in (-SS, SS):
            e = np.maximum(e, np.roll(z, s, ax) - z)
    e = ((e > size * SS * 0.03) & (r.a > 0)).astype("f8") * 90
    im = Image.composite(Image.new("RGBA", im.size, (40, 34, 52, 255)), im, Image.fromarray(e.astype("u1")).filter(ImageFilter.GaussianBlur(1)))
    im.putalpha(al)
    big = al.filter(ImageFilter.MaxFilter(2 * (size // 180) * SS + 1)).filter(ImageFilter.GaussianBlur(1.2 * SS))
    out = Image.new("RGBA", im.size, (255, 255, 255, 0))
    out.putalpha(big)
    out.alpha_composite(im)
    return out.resize((size, size), Image.LANCZOS)


def one(who, size, faces, out):
    v = Vrm(os.path.join(VRM, who + ".vrm"))
    n = size * SS
    b = base(v, who, n)
    f = view(v, who, n)
    light = np.array([0.1, 0.25, 0.96])
    for fn in faces:
        for mi, mo in enumerate(MOUTH):
            for ei in (0, 1):
                w = dict(FACES[fn])
                for k, x in mo.items():
                    w[k] = w.get(k, 0) + x
                if ei:
                    w = {k: x for k, x in w.items() if not k.startswith("Fcl_EYE")}
                    w["Fcl_EYE_Close"] = 1.0
                r = b.copy()
                ps = sorted(v.prims(w, True), key=lambda x: v.g["materials"][x[0]]["alphaMode"] == "BLEND")
                for m, p, nn, uv, tri in ps:
                    mt = v.g["materials"][m]
                    bl = mt["alphaMode"] == "BLEND"
                    q, nr = f(p, nn)
                    r.draw(q, nr, uv, tri, v.texture(m), bl, light, (0.12 * n if "Brow" in mt["name"] else 0.0015 * n) if bl else 0.0)
                finish(r, size).save(os.path.join(out, f"{who}_{fn}_{mi}_{ei}.png"))
    return who


if __name__ == "__main__":
    out = sys.argv[1]
    size = int(sys.argv[sys.argv.index("--size") + 1]) if "--size" in sys.argv else 720
    os.makedirs(out, exist_ok=True)
    if "--test" in sys.argv:
        MOUTH[:] = [MOUTH[0]]
        jobs = [(w, size, ["normal"], out) for w in SETUP]
    else:
        who = sys.argv[sys.argv.index("--who") + 1].split(",") if "--who" in sys.argv else list(SETUP)
        fs = sys.argv[sys.argv.index("--faces") + 1].split(",") if "--faces" in sys.argv else list(FACES)
        jobs = [(w, size, [f], out) for w in who for f in fs]
    with ProcessPoolExecutor(5) as ex:
        for x in ex.map(one, *zip(*jobs)):
            print(x, flush=True)
