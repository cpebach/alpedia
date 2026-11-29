"""操縦席のホットバーの画面（座っている間に I。A-27）。

その構築物の機能ブロック（と、同じ向きの推進機のまとめ・次の段の切り離し）を、下の 9 個の欄に入れる。
座っている間は数字キーで欄の機能ブロックを動かす（Space Engineers のツールバーのように）。
中身の一覧・欄の読み書き・動かす処理は Rust（World.seat_bar_items / seat_bar / seat_bar_set / seat_bar_use）。
"""
from .. import native

_c = native.require()
Screen = _c.Screen

WHITE = (1, 1, 1, 1)
GREY = (0.75, 0.75, 0.75, 1)
SLOTS = 9
COLS, ROWS = 3, 9


def _icon(reg, entry):
    return _c.ui_item_tex(reg, ("device", entry["def"]))


def _short(s, n):
    return s if len(s) <= n else s[:n - 1] + "…"


class SeatBarScreen(Screen):
    def __init__(self, ui, viewer):
        super().__init__(ui)
        self.v = viewer
        self.w = viewer.w
        self.reg = self.w.registry
        self.held = None          # 持ち上げている欄の中身（dict）
        self.page = 0

    # ---------------------------------------------------------------- 作る
    def build(self):
        w = self.w
        self.clear()
        self.button("", 0, 0, 3, 2, self.drop, color=(0, 0, 0, 0.55), on_right=self.drop)
        self.panel(-0.68, 0.46, 0.68, -0.46)
        seat = w.player.seated
        c = w.constructs.get(seat[0]) if seat else None
        self.text(f"操縦席のホットバー  {c.name if c is not None else ''}", -0.65, 0.44, 0.03, WHITE)
        self.text("機能ブロックをクリックで持ち上げ → 下の欄をクリックで入れる（マウスを合わせて 1〜9 キーでも）。右クリックで外す。\n"
                  "座っている間は数字キーで動かす：推進機は噴射の ON/OFF、アクチュエーターは設定した動作、ほかは E と同じ",
                  -0.65, 0.395, 0.0155, GREY)
        items = list(w.seat_bar_items())
        bar = w.seat_bar()
        if bar is None:
            self.text("操縦席に座っていません", -0.65, 0.2, 0.024, WHITE)
            self._buttons()
            return
        per = COLS * ROWS
        pages = max(1, (len(items) + per - 1) // per)
        self.page = min(self.page, pages - 1)
        cw, ch = 0.43, 0.052
        x0, y0 = -0.65 + cw / 2, 0.30
        if not items:
            self.text("この構築物には、ホットバーで動かせる機能ブロックがありません", -0.65, 0.25, 0.022, GREY)
        for k, e in enumerate(items[self.page * per:(self.page + 1) * per]):
            x = x0 + (k % COLS) * (cw + 0.01)
            y = y0 - (k // COLS) * (ch + 0.008)
            held = self.held is not None and self.held.get("cells") == e.get("cells") and self.held.get("kind") == e.get("kind")
            col = (0.55, 0.45, 0.15, 1) if held else ((0.2, 0.3, 0.42, 1) if e["kind"] != "dev" else (0.15, 0.17, 0.22, 1))
            self.button("", x, y, cw, ch, lambda e=e: self.pick(e), color=col, info=e)
            self.image(_icon(self.reg, e), x - cw / 2 + 0.03, y, 0.042)
            self.text(_short(e["label"], 22), x - cw / 2 + 0.06, y, 0.017, WHITE, anchor=(0, 0.5))
        if pages > 1:
            self.button("◀", 0.44, 0.44, 0.05, 0.04, lambda: self.set_page(-1), color=(0.22, 0.32, 0.45, 1))
            self.text(f"{self.page + 1}/{pages}", 0.51, 0.44, 0.018, WHITE, anchor=(0.5, 0.5))
            self.button("▶", 0.58, 0.44, 0.05, 0.04, lambda: self.set_page(1), color=(0.22, 0.32, 0.45, 1))
        # 欄
        sw = 0.11
        for k in range(SLOTS):
            x = (k - (SLOTS - 1) / 2) * (sw + 0.012)
            y = -0.355
            e = bar[k]
            self.button("", x, y, sw, sw, lambda k=k: self.click_slot(k), color=(0.16, 0.18, 0.23, 1),
                        on_right=lambda k=k: self.unset(k), info=e)
            self.text(str(k + 1), x - sw / 2 + 0.006, y + sw / 2 - 0.004, 0.015, WHITE)
            if e is not None:
                self.image(_icon(self.reg, e), x, y + 0.012, sw * 0.6)
                self.text(_short(e["label"], 8), x, y - sw / 2 + 0.016, 0.0125, WHITE, anchor=(0.5, 0.5))
                st = w.seat_bar_state(e)
                if st:
                    self.text(st, x + sw / 2 - 0.006, y + sw / 2 - 0.004, 0.0125, (0.6, 1, 0.6, 1), anchor=(1, 0))
        if self.held is not None:
            self.text(f"持ち上げ中：{self.held['label']}", -0.65, -0.275, 0.017, (1, 0.85, 0.4, 1))
        self._buttons()

    def _buttons(self):
        self.button("全部外す", -0.2, -0.435, 0.2, 0.038, self.clear_all, color=(0.3, 0.3, 0.33, 1), size=0.017)
        self.button("閉じる（Esc / I）", 0.2, -0.435, 0.26, 0.038, self.close, color=(0.2, 0.45, 0.3, 1), size=0.017)

    # ---------------------------------------------------------------- 操作
    def pick(self, e):
        self.held = dict(e)
        self.build()

    def drop(self):
        if self.held is not None:
            self.held = None
            self.build()

    def set_page(self, d):
        self.page = max(0, self.page + d)
        self.build()

    def click_slot(self, k):
        bar = self.w.seat_bar()
        if bar is None:
            return
        if self.held is None:
            if bar[k] is not None:
                self.held = dict(bar[k])          # 持ち上げて動かす
                self.w.seat_bar_set(k, None)
            self.build()
            return
        self.w.seat_bar_set(k, self.held)
        self.held = None
        self.build()

    def unset(self, k):
        self.w.seat_bar_set(k, None)
        self.build()

    def clear_all(self):
        for k in range(SLOTS):
            self.w.seat_bar_set(k, None)
        self.held = None
        self.build()

    def on_key(self, key):
        c = self.v.cfg.get("controls", {})
        if key in ("escape", c.get("inventory", "i")):
            self.close()
        elif len(key) == 1 and key in "123456789":
            h = self.hover
            e = h.get("info") if isinstance(h, dict) else None
            if e is None:
                e = self.held
            if e is not None and "label" in e:
                self.w.seat_bar_set(int(key) - 1, dict(e))
                self.held = None
                self.build()
        return True

    def close(self):
        super().close()
        self.v.screen_closed()
