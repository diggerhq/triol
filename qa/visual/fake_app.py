"""Test configuration only: a fake of the demo app behind the replay Backend.

It stands in for the Mac capture runner and the Tirol guest runner so the
script format, waits and grading can be tested on a host. It is not evidence
of either. Time is virtual; the OK action lands 120 ms after the click so that
scripts must wait on the AX tree instead of assuming it is instant.
"""
from __future__ import annotations

from . import demo, raster
from .inputscript import Backend


class FakeDemo(Backend):
    def __init__(self, aa: str = "grid4", perturb: dict | None = None, ok_delay_ms: int = 120):
        self.aa, self.perturb = aa, perturb or {}
        self.st = demo.initial_state()
        self.t, self.pending, self.ok_delay = 0, [], ok_delay_ms
        self.log: list = []

    def describe(self):
        return {"backend": "FakeDemo", "test_configuration": True, "aa": self.aa}

    def _state(self):
        st = dict(self.st)
        st.update(self.perturb)
        return st

    def _tick(self):
        due = [p for p in self.pending if p[0] <= self.t]
        self.pending = [p for p in self.pending if p[0] > self.t]
        for _, fn in due:
            fn()

    def now_ms(self):
        return self.t

    def sleep_ms(self, ms):
        self.t += ms
        self._tick()

    def ax(self):
        self._tick()
        return demo.build(self._state())["ax"]

    def capture(self):
        self._tick()
        return raster.render(demo.build(self._state())["scene"], self.aa)

    def _activate_ok(self):
        self.pending.append((self.t + self.ok_delay, lambda: self.st.update(clicked=True)))

    def key(self, key, mods):
        self.log.append(("key", key, tuple(mods)))
        if key == "Return":
            self._activate_ok()
        elif key == "Tab":
            self.st["focus"] = None if self.st["focus"] == "name.field" else "name.field"
        elif key == "Backspace" and self.st["focus"] == "name.field":
            self.st["text"] = self.st["text"][:-1]
        elif key == "Space" and self.st["focus"] == "name.field":
            self.st["text"] += " "
        elif key == "Escape":
            self.st.update(text="", focus=None)
        elif len(key) == 1 and self.st["focus"] == "name.field":
            self.st["text"] += key.upper() if "shift" in mods or key.isalpha() else key
        self.t += 1

    def text(self, text):
        self.log.append(("text", text))
        if self.st["focus"] == "name.field":
            self.st["text"] += "".join(ch for ch in text.upper() if ch in raster.FONT)
        self.t += 1

    def pointer(self, action, x, y, button, count):
        self.log.append(("pointer", action, x, y, button, count))
        self.t += 1
        if action not in ("click", "up") or button != "left":
            return
        for node in self.ax()["children"]:
            fx, fy, fw, fh = node["frame"]
            if fx <= x < fx + fw and fy <= y < fy + fh:
                cid = node["id"]
                if cid == "name.field":
                    self.st["focus"] = cid
                elif cid == "save":
                    self.st["checked"] = not self.st["checked"]
                elif cid == "ok":
                    self._activate_ok()
                return
        self.st["focus"] = None

    def scroll(self, x, y, dx, dy, unit):
        self.log.append(("scroll", x, y, dx, dy, unit))
        step = 0.1 if unit == "line" else 0.01
        self.st["progress"] = round(min(1.0, max(0.0, self.st["progress"] - dy * step)), 4)
        self.t += 1
