"""ベッドとエレベーターのブロック（A-31）。

- ベッド（behavior "bed"）：E で休むと、そこがリスポーンする所になる（構築物の上ならどこでも）。ワールドを保存する。
  覚えるのは world.settings["beds"]（遊ぶ人の名前 → 構築物の ID とセル）。構築物が今そこに無い（遠くて片付けられた街など）
  ときは、ほかの決め方（MOD の自宅・最初の出現地点）で戻る。ベッドが壊された・別のブロックになったら忘れる。
- エレベーター（behavior "elevator"）：P で名前を付け、同じ名前のエレベーターどうしを E で行き来する
  （RANGE m 以内。3 つ以上なら高さの順に次の物へ、いちばん上からはいちばん下へ）。出るのはブロックの向きの前の床の上。
どちらも MOD が先に断れる（interact_device。借りていない部屋のベッドなど）。
"""
import numpy as np

RANGE = 2000.0          # 同じ名前のエレベーターを探す範囲（m）
FLOOR_DROP = 4.0        # 出る所の床を、エレベーターの真ん中から下へこれだけ探す（m）


def behavior(reg, d):
    """機器 d の behavior（custom 以外は種類）"""
    dd = reg.device(d["def"]) if d else None
    if not dd:
        return None
    return dd.get("behavior") if dd.get("type") == "custom" else dd.get("type")


def _center(c, i):
    return np.asarray(c.pos, float)[8 * i:8 * i + 8].mean(0)


def _front(c, i, d):
    """機器 d の向き（ワールド）"""
    di = int(d.get("dir", 2))
    f = np.asarray(c.voxel_frames(), float)[i]
    return f[di // 2] * (1.0 if di % 2 == 0 else -1.0)


def _up(world, p, player):
    pl = world.nearest_planet(p)
    if pl is not None:
        u = np.asarray(pl.up(p), float).reshape(-1)[:3]
        n = float(np.linalg.norm(u))
        if n > 1e-9:
            return u / n
    u = np.asarray(player.up, float)
    return u / max(float(np.linalg.norm(u)), 1e-9)


def _key(player):
    return str(getattr(player, "name", "") or "player")


# --------------------------------------------------------------------------- ベッド
def use_bed(world, c, i, player):
    beds = world.settings.setdefault("beds", {})
    beds[_key(player)] = {"c": str(c.id), "cell": [int(x) for x in c.cells[i]]}
    name = c.devs[i].get("name") or "ベッド"
    if world.net is None or world.net.can_save():
        world.save()
        return f"{name} で休みました（保存しました）。ここからリスポーンします"
    return f"{name} で休みました。ここからリスポーンします（保存はホストが行います）"


def bed_point(world, player):
    """覚えたベッドの上（リスポーンする所）か None"""
    beds = world.settings.get("beds") or {}
    b = beds.get(_key(player))
    if not b:
        return None
    c = world.constructs.get(b.get("c"))
    if c is None:
        return None                                  # 今は無い（遠くの街など）。覚えたまま
    i = c.index.get(tuple(int(x) for x in b.get("cell", ())))
    if i is None or behavior(world.registry, c.devs[i]) != "bed":
        beds.pop(_key(player), None)                 # 壊された・別のブロックになった
        return None
    p = _center(c, i)
    return p + _up(world, p, player) * (float(c.size) / 2 + float(player.radius) + 0.3)


# --------------------------------------------------------------------------- エレベーター
def elevators(world, name, near, rng=RANGE):
    """near から rng m 以内の、名前が name のエレベーター：[(構築物, 番号)]"""
    out = []
    reg = world.registry
    for c in world.constructs.values():
        ids = c.dev_ids("custom")
        if not len(ids):
            continue
        for i in ids:
            i = int(i)
            d = c.devs[i]
            if d.get("name") != name or behavior(reg, d) != "elevator":
                continue
            if float(np.linalg.norm(_center(c, i) - near)) <= rng:
                out.append((c, i))
    return out


def use_elevator(world, c, i, player):
    d = c.devs[i]
    name = d.get("name") or ""
    here = _center(c, i)
    up = _up(world, here, player)
    all_ = elevators(world, name, here)
    if len(all_) < 2:
        return f"「{name}」と同じ名前のエレベーターがありません（P で名前を合わせると行き来できます）"
    # 高さの順（同じ高さなら近い順）に並べて、次の物へ
    all_.sort(key=lambda ci: (round(float(_center(*ci) @ up), 2), float(np.linalg.norm(_center(*ci) - here))))
    k = next(n for n, (cc, ii) in enumerate(all_) if cc is c and ii == i)
    tc, ti = all_[(k + 1) % len(all_)]
    tp = _center(tc, ti)
    tup = _up(world, tp, player)
    f = _front(tc, ti, tc.devs[ti])
    f = f - tup * float(f @ tup)
    if float(np.linalg.norm(f)) < 1e-6:
        f = np.zeros(3)                                  # 上下を向いている：真上に出る
        out = tp + tup * (float(tc.size) / 2 + 0.1)
    else:
        out = tp + f / np.linalg.norm(f) * (float(tc.size) / 2 + 0.45)
    # 床を探して、その上に立たせる（見つからなければその高さのまま）
    hit = world.raycast(out + tup * 0.4, -tup, FLOOR_DROP + 0.4)
    foot = np.asarray(hit["point"], float) if hit else out - tup * (float(tc.size) / 2)
    player.pos = foot + tup * (float(player.radius) + 0.05)
    player.vel = np.zeros(3)
    player.up = tup
    where = "上" if float(tp @ up) > float(here @ up) + 0.5 else ("下" if float(tp @ up) < float(here @ up) - 0.5 else "")
    return f"エレベーター「{name}」で{where + 'へ' if where else ''}移動しました"


def interact(world, c, i, player):
    """E：ベッド・エレベーターなら使ってメッセージを返す。それ以外は None"""
    b = behavior(world.registry, c.devs[i])
    if b == "bed":
        return use_bed(world, c, i, player)
    if b == "elevator":
        return use_elevator(world, c, i, player)
    return None
