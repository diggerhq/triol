"""Test configuration only: a fake GuiProbe serving a model of the stand-in app.

It speaks the probe's JSON-lines socket protocol, so the harness's client,
coordinate mapping, AX conversion, cropping, settling, stream and file-effect
recording are exercised on Linux. It is not evidence of a Mac: records made
with it carry the host they ran on and are never `native`.
"""
from __future__ import annotations

import json
import os
import socket
import threading

WIN = [80.0, 105.0, 320.0, 228.0]  # screen points; 28-point title bar above a 320 x 200 content area
TITLE = 28
CONTROLS = {  # content-area frames, as the real app lays them out
    "name.label": ("AXStaticText", [20, 22, 60, 17]),
    "name.field": ("AXTextField", [90, 20, 210, 22]),
    "save": ("AXCheckBox", [18, 60, 100, 18]),
    "progress": ("AXProgressIndicator", [20, 100, 280, 20]),
    "progress.value": ("AXStaticText", [20, 126, 100, 17]),
    "status": ("AXStaticText", [20, 160, 180, 17]),
    "ok": ("AXButton", [220, 154, 80, 32]),
}


class Model:
    def __init__(self, ok_delay_polls=2, animate=True, activate_works=True, unicode_works=True):
        # activate_works=False: activation requests are ignored (macOS 14+ cooperative activation from a
        # background app); a click in the window still activates it, as the window server does.
        # unicode_works=False: text events carrying only a unicode payload are dropped.
        self.activate_works, self.unicode_works, self.active = activate_works, unicode_works, False
        self.text, self.focus, self.save, self.progress = "", False, False, 40
        self.status = "Ready"
        self.pending = None  # polls left before OK lands
        self.ok_delay, self.animate, self.dirty = ok_delay_polls, animate, False
        self.env, self.out, self.running = {}, None, False

    # ---- geometry
    def _content(self, gx, gy):
        return gx - WIN[0], gy - WIN[1] - TITLE

    def _hit(self, x, y):
        for cid, (_, (fx, fy, fw, fh)) in CONTROLS.items():
            if fx <= x < fx + fw and fy <= y < fy + fh:
                return cid
        return None

    # ---- behaviour
    def _tick(self):
        if self.pending is not None:
            self.pending -= 1
            if self.pending <= 0:
                self.pending = None
                self._ok()

    def _ok(self):
        self.focus = False
        self.status = f"Hello, {self.text}"
        self._stdout(f"ok name={self.text} save={int(self.save)} progress={self.progress}\n")
        if self.save:
            with open(os.path.join(self.env["TIROL_GUI_OUT"], "result.txt"), "w") as f:
                f.write(f"name={self.text}\nprogress={self.progress}\n")

    def _stdout(self, s):
        with open(self.out, "a") as f:
            f.write(s)

    def click(self, gx, gy):
        if WIN[0] <= gx < WIN[0] + WIN[2] and WIN[1] <= gy < WIN[1] + WIN[3]:
            self.active = True
            if gy < WIN[1] + TITLE:
                return
        cid = self._hit(*self._content(gx, gy))
        self.dirty = True
        if cid == "name.field":
            self.focus = True
        elif cid == "save":
            self.save = not self.save
            self.focus = False
        elif cid == "ok":
            self.pending = self.ok_delay

    def type(self, s):
        if self.focus and self.active:
            self.text += s
            self.dirty = True

    def scroll(self, dy, unit):
        if unit == "line":
            self.progress = max(0, min(100, self.progress + 10 * int(round(dy))))
            self.dirty = True

    # ---- observation
    def ax(self):
        self._tick()
        x0, y0 = WIN[0], WIN[1] + TITLE
        kids = [{"role": "AXButton", "subrole": "AXCloseButton", "frame": [WIN[0] + 8, WIN[1] + 6, 14, 16],
                 "enabled": True}]
        for cid, (role, (fx, fy, fw, fh)) in CONTROLS.items():
            n = {"role": role, "identifier": cid, "frame": [x0 + fx, y0 + fy, fw, fh], "enabled": True}
            if cid == "name.label":
                n["value"] = "Name"
            elif cid == "name.field":
                n["value"], n["focused"] = self.text, self.focus
            elif cid == "save":
                n["title"], n["value"] = "Save", int(self.save)
            elif cid == "progress":
                n["value"] = float(self.progress)
            elif cid == "progress.value":
                n["value"] = f"{self.progress} %"
            elif cid == "status":
                n["value"] = self.status
            elif cid == "ok":
                n["title"] = "OK"
            kids.append(n)
        return [{"role": "AXWindow", "identifier": "main", "title": "Tirol Stand-in",
                 "frame": list(WIN), "focused": True, "children": kids}]

    def pixels(self):
        w, h = int(WIN[2]), int(WIN[3])
        px = bytearray(bytes((236, 236, 236, 255)) * (w * h))

        def rect(x, y, rw, rh, c):
            for yy in range(max(0, y), min(h, y + rh)):
                o = (yy * w + max(0, x)) * 4
                n = max(0, min(w, x + rw) - max(0, x))
                px[o:o + n * 4] = bytes((*c, 255)) * n

        def blocks(x, y, s):
            for i, ch in enumerate(s):
                v = 40 + (ord(ch) * 37) % 160
                rect(x + 7 * i, y, 5, 9, (v, v, v))

        rect(0, 0, w, TITLE, (210, 210, 210))
        T = TITLE
        ring = (40, 110, 230) if self.focus else (170, 170, 170)
        if self.animate and self.dirty:  # one in-between frame, as a focus ring fading in
            ring = tuple((a + b) // 2 for a, b in zip(ring, (200, 200, 200)))
            self.dirty = False
        rect(90, T + 20, 210, 22, ring)
        rect(92, T + 22, 206, 18, (255, 255, 255))
        blocks(96, T + 26, self.text)
        blocks(20, T + 26, "Name")
        rect(18, T + 61, 14, 14, (120, 120, 120))
        rect(20, T + 63, 10, 10, (40, 110, 230) if self.save else (255, 255, 255))
        blocks(38, T + 64, "Save")
        rect(20, T + 105, 280, 8, (200, 200, 205))
        rect(20, T + 105, int(280 * self.progress / 100), 8, (40, 110, 230))
        blocks(20, T + 130, f"{self.progress} %")
        blocks(20, T + 164, self.status)
        rect(226, T + 160, 68, 20, (40, 110, 230))
        blocks(252, T + 165, "OK")
        return bytes(px)


class FakeProbe:
    """Serves one client on a Unix socket in a thread, like GuiProbe.app."""

    PID = 4242

    def __init__(self, path, **model_kw):
        self.path, self.model = path, Model(**model_kw)
        self.log = []
        self.srv = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self.srv.bind(path)
        self.srv.listen(1)
        self.thread = threading.Thread(target=self._serve, daemon=True)
        self.thread.start()

    def _serve(self):
        c, _ = self.srv.accept()
        with c, c.makefile("rb") as rf:
            for line in rf:
                req = json.loads(line)
                self.log.append(req)
                try:
                    rsp = self.handle(req)
                except Exception as e:  # reported to the client like the real probe
                    rsp = {"ok": False, "error": f"{type(e).__name__}: {e}"}
                c.sendall(json.dumps(rsp).encode() + b"\n")
                if req["op"] == "bye":
                    break
        self.srv.close()
        os.unlink(self.path)

    def handle(self, r):
        m, op = self.model, r["op"]
        if op == "hello":
            return {"ok": True, "probe_version": 0, "pid": 1, "accessibility": True, "screen_recording": True,
                    "screen": {"w": 1024, "h": 768, "backing_scale": 1}, "os_version": "fake",
                    "appearance": "Light", "test_configuration": True}
        if op == "launch":
            m.env, m.out, m.running = r["env"], r["stdout"], True
            open(r["stderr"], "w").close()
            open(m.out, "w").close()
            m._stdout("ready\n")
            return {"ok": True, "pid": self.PID}
        if op == "status":
            return {"ok": True, "running": m.running, **({} if m.running else {"exit": 0, "signal": None})}
        if op == "quit":
            if m.running:
                m._stdout("bye\n")
            m.running = False
            return {"ok": True, "sent": True}
        if op == "activate":
            if not r.get("check_only") and m.activate_works:
                m.active = True
            return {"ok": True, "activated": not r.get("check_only"), "active": m.active}
        if op == "front":
            return {"ok": True, "front_pid": self.PID if m.active else 1, "front_bundle":
                    "dev.tirol.e02.standin" if m.active else "com.example.terminal",
                    "target_active": m.active,
                    "target_focused": {"role": "AXTextField", "identifier": "name.field", "value": m.text}
                    if m.focus else None}
        if op == "windows":
            return {"ok": True, "windows": [{"id": 77, "layer": 0, "bounds": list(WIN)}] if m.running else []}
        if op == "ax":
            return {"ok": True, "windows": m.ax()}
        if op == "pointer":
            if r["action"] == "click":
                m.click(r["x"], r["y"])
            return {"ok": True}
        if op == "text":
            if r.get("mode", "unicode") == "keys" or m.unicode_works:
                m.type(r["text"])
            return {"ok": True}
        if op == "key":
            if r["key"] == "Space":
                m.type(" ")
            return {"ok": True}
        if op == "scroll":
            m.scroll(r["dy"], r["unit"])
            return {"ok": True}
        if op == "capture":
            data = m.pixels()
            with open(r["path"], "wb") as f:
                f.write(data)
            return {"ok": True, "w": int(WIN[2]), "h": int(WIN[3]), "api": "fake"}
        if op == "bye":
            return {"ok": True}
        return {"ok": False, "error": f"unknown op {op}"}
