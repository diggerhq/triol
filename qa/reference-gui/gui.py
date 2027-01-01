"""Tirol E02 GUI reference capture harness.

Extends A09 (qa/reference) to GUI apps. On the reference Mac it launches a target
app through GuiProbe.app, replays a tirol-input v0 script (E03, qa/visual) and
records, per run: a screenshot and accessibility tree at every named checkpoint,
the app's stdout/stderr, its exit, and the files it wrote. Two runs are graded
with the E03 comparator plus a byte comparison of the streams and file effects.

Screenshots contain AppKit-drawn controls, so they never go into Git (A11):
`publish` writes the Git-safe part (records, AX trees, streams, hashes) and a
manifest of the PNGs for the private store `tirol-reference` at `E02/<sha256>`.

Only a capture on an untranslated Darwin arm64 host is labelled native (the A09
rule). Standard library only. Run from anywhere: `python3 qa/reference-gui/gui.py`.
"""
from __future__ import annotations

import argparse
import copy
import hashlib
import json
import os
from pathlib import Path
import shutil
import socket
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
REPO = HERE.parent.parent
if str(REPO) not in sys.path:
    sys.path.insert(0, str(REPO))

from qa.reference import harness as a09  # noqa: E402
from qa.visual import inputscript, png  # noqa: E402

V = 0
KIND = "tirol-gui-capture"
STORE = "tirol-reference"
STORE_PREFIX = "E02"
CFLAGS = ["-fobjc-arc", "-O1", "-Wall", "-Werror", "-mmacosx-version-min=12.0"]
BUNDLES = {
    # name: (source, Info.plist, executable, frameworks)
    "standin": ("standin/standin.m", "standin/Info.plist", "standin", ["-framework", "AppKit"]),
    "guiprobe": ("probe/guiprobe.m", "probe/Info.plist", "guiprobe",
                 ["-framework", "AppKit", "-framework", "ApplicationServices",
                  "-weak_framework", "ScreenCaptureKit"]),
}
APP_NAMES = {"standin": "TirolStandin.app", "guiprobe": "GuiProbe.app"}
# Title-bar controls are window chrome drawn by the system, not the app's content.
CHROME_SUBROLES = {"AXCloseButton", "AXMinimizeButton", "AXZoomButton", "AXFullScreenButton"}
MAX_STREAM = 1 << 20
SETTLE_MS = 3000
TEXT_MODES = ("unicode", "keys")


class HarnessError(Exception):
    pass


def sha256(b: bytes) -> str:
    return hashlib.sha256(b).hexdigest()


def _dump(path, obj):
    with open(path, "w") as f:
        json.dump(obj, f, indent=1, sort_keys=True)
        f.write("\n")


def _load(path):
    with open(path) as f:
        return json.load(f)


# ----------------------------------------------------------------- build (Mac)

def build(out_dir, cc="clang"):
    """Build TirolStandin.app and GuiProbe.app into out_dir, ad hoc signed."""
    if sys.platform != "darwin":
        raise HarnessError("build needs macOS with the Command Line Tools")
    out = Path(out_dir)
    out.mkdir(parents=True, exist_ok=True)
    built = {}
    for name, (src, plist, exe, fw) in BUNDLES.items():
        app = out / APP_NAMES[name]
        if app.exists():
            shutil.rmtree(app)
        (app / "Contents" / "MacOS").mkdir(parents=True)
        shutil.copyfile(HERE / plist, app / "Contents" / "Info.plist")
        binary = app / "Contents" / "MacOS" / exe
        argv = [cc, *CFLAGS, "-arch", "arm64", "-o", str(binary), str(HERE / src), *fw]
        p = subprocess.run(argv, capture_output=True)
        if p.returncode:
            raise HarnessError(f"build failed for {name}: {p.stderr.decode(errors='replace')}")
        s = subprocess.run(["/usr/bin/codesign", "--force", "-s", "-", str(app)], capture_output=True)
        if s.returncode:
            raise HarnessError(f"codesign failed for {name}: {s.stderr.decode(errors='replace')}")
        built[name] = {
            "app": str(app),
            "executable": str(binary),
            "sha256": sha256(binary.read_bytes()),
            "source_sha256": sha256((HERE / src).read_bytes()),
            "plist_sha256": sha256((HERE / plist).read_bytes()),
            "build_argv": [Path(cc).name, *CFLAGS, "-arch", "arm64", "-o", f"{APP_NAMES[name]}/Contents/MacOS/{exe}",
                           f"qa/reference-gui/{src}", *fw],
            "sign_argv": ["codesign", "--force", "-s", "-", APP_NAMES[name]],
        }
    built["cc_version"] = a09.compiler_version(cc)
    _dump(out / "build.json", built)
    return built


# ----------------------------------------------------------------- AX conversion

def _role(ax_role: str) -> str:
    r = ax_role[2:] if ax_role.startswith("AX") else ax_role
    return r.lower()


def to_e03(node: dict, origin) -> dict | None:
    """Raw probe AX node -> E03 axdiff node; frames move into viewport points.

    Window chrome (title-bar buttons) is dropped. Values that are not strings or
    numbers are never in the raw tree. Numbers that are whole become ints.
    """
    if node.get("subrole") in CHROME_SUBROLES:
        return None
    out = {"role": _role(node.get("role", "unknown"))}
    if node.get("identifier"):
        out["id"] = node["identifier"]
    for k in ("title", "value"):
        v = node.get(k)
        if isinstance(v, bool):
            v = int(v)
        if isinstance(v, float) and v.is_integer():
            v = int(v)
        if v is not None and v != "":
            out[k] = v
    if "frame" in node:
        x, y, w, h = node["frame"]
        out["frame"] = [round(x - origin[0], 2), round(y - origin[1], 2), round(w, 2), round(h, 2)]
    for k in ("enabled", "focused"):
        if k in node:
            out[k] = bool(node[k])
    kids = [c for c in (to_e03(k, origin) for k in node.get("children", [])) if c]
    if kids:
        out["children"] = kids
    return out


def main_window(raw_windows: list, origin) -> dict:
    """The E03 tree is rooted at the app's main window (identifier "main", else the first)."""
    if not raw_windows:
        return {"role": "none"}
    pick = next((w for w in raw_windows if w.get("identifier") == "main"), raw_windows[0])
    return to_e03(pick, origin)


# ----------------------------------------------------------------- probe client

class Probe:
    """JSON-lines client of GuiProbe.app (or of the test fake)."""

    def __init__(self, path: str, timeout_s: float = 15.0):
        deadline = time.monotonic() + timeout_s
        while True:
            try:
                self.sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
                self.sock.connect(path)
                break
            except OSError:
                self.sock.close()
                if time.monotonic() > deadline:
                    raise HarnessError(f"no GUI probe on {path}")
                time.sleep(0.1)
        self.sock.settimeout(60)
        self.rf = self.sock.makefile("rb")

    def call(self, op: str, **kw) -> dict:
        self.sock.sendall(json.dumps({"op": op, **kw}).encode() + b"\n")
        line = self.rf.readline()
        if not line:
            raise HarnessError(f"probe closed during {op}")
        rsp = json.loads(line)
        if not rsp.get("ok"):
            raise HarnessError(f"probe {op}: {rsp.get('error')}")
        return rsp

    def close(self):
        try:
            self.call("bye")
        except (HarnessError, OSError, ValueError):
            pass
        self.sock.close()


def start_probe(probe_app: str, sock_path: str) -> None:
    """Launch GuiProbe.app through LaunchServices, so it runs in the GUI session as its own app."""
    subprocess.run(["/usr/bin/open", "-n", "-g", probe_app, "--args", "serve", sock_path], check=True)


# ----------------------------------------------------------------- backend

class ProbeBackend(inputscript.Backend):
    """Replays a tirol-input script on a real macOS window through the probe."""

    def __init__(self, probe: Probe, pid: int, window: dict, viewport: dict, hello: dict, text_mode="unicode"):
        self.p, self.pid, self.win, self.hello = probe, pid, window, hello
        if text_mode not in TEXT_MODES:
            raise HarnessError(f"text mode must be one of {TEXT_MODES}")
        self.text_mode = text_mode
        bx, by, bw, bh = window["bounds"]
        vw, vh = viewport["w"], viewport["h"]
        if viewport.get("scale", 1) != 1:
            raise HarnessError("captures are at nominal (point) resolution: script viewport scale must be 1")
        if int(bw) != vw or int(bh) < vh:
            raise HarnessError(f"window {bw}x{bh} cannot hold viewport {vw}x{vh} (content width must equal it)")
        # The content area is the bottom of a titled window: the title bar sits above it.
        self.crop_y = int(bh) - vh
        self.origin = (bx, by + self.crop_y)
        self.vw, self.vh = vw, vh
        self.settle = []
        self.t0 = time.monotonic()

    def describe(self):
        return {"backend": "GuiProbe", "probe_version": self.hello.get("probe_version"),
                "window_bounds": self.win["bounds"], "viewport_origin": list(self.origin),
                "screen": self.hello.get("screen"), "text_mode": self.text_mode, "settle": self.settle}

    def _pt(self, x, y):
        return self.origin[0] + x, self.origin[1] + y

    def key(self, key, mods):
        self.p.call("key", key=key, mods=mods)

    def text(self, text):
        self.p.call("text", text=text, mode=self.text_mode)

    def pointer(self, action, x, y, button, count):
        gx, gy = self._pt(x, y)
        self.p.call("pointer", action=action, x=gx, y=gy, button=button, count=count)

    def scroll(self, x, y, dx, dy, unit):
        gx, gy = self._pt(x, y)
        self.p.call("scroll", x=gx, y=gy, dx=dx, dy=dy, unit=unit)

    def ax(self):
        return main_window(self.p.call("ax", pid=self.pid)["windows"], self.origin)

    def _grab(self) -> png.Image:
        fd, path = tempfile.mkstemp(prefix="tirol-e02-", suffix=".rgba")
        os.close(fd)
        try:
            r = self.p.call("capture", window=self.win["id"], bounds=self.win["bounds"], path=path)
            data = Path(path).read_bytes()
        finally:
            os.unlink(path)
        w, h = r["w"], r["h"]
        if len(data) != w * h * 4 or w != self.vw or h < self.vh:
            raise HarnessError(f"capture is {w}x{h} ({len(data)} bytes), viewport {self.vw}x{self.vh}")
        top = h - self.vh
        rows = bytearray()
        for y in range(top, h):
            rows += data[y * w * 4:(y + 1) * w * 4]
        return png.Image(self.vw, self.vh, rows)

    def capture(self):
        """First frame equal to the one before it: animations (focus rings, bars) must have settled."""
        start = self.now_ms()
        prev, n = self._grab(), 1
        while True:
            self.sleep_ms(50)
            cur = self._grab()
            n += 1
            if cur.px == prev.px:
                self.settle.append({"frames": n, "ms": self.now_ms() - start})
                return cur
            if self.now_ms() - start > SETTLE_MS:
                raise HarnessError(f"window did not settle within {SETTLE_MS} ms ({n} frames)")
            prev = cur

    def now_ms(self):
        return int((time.monotonic() - self.t0) * 1000)

    def sleep_ms(self, ms):
        time.sleep(ms / 1000)


# ----------------------------------------------------------------- scripts

def activate(probe: Probe, backend: "ProbeBackend") -> dict:
    """Make the target the active app, so key events reach it. Since macOS 14 an activation request
    from a background app (the probe) can be ignored; then click the middle of the title bar, which
    the window server honours and which changes nothing in the app. Fails loudly if neither works."""
    r = probe.call("activate", pid=backend.pid)
    if r.get("active"):
        return {"method": "request", "active": True}
    bx, by, bw, _ = backend.win["bounds"]
    probe.call("pointer", action="click", x=bx + bw / 2, y=by + max(backend.crop_y, 2) / 2, button="left", count=1)
    r = probe.call("activate", pid=backend.pid, check_only=True)
    if r.get("active"):
        return {"method": "title-click", "active": True}
    front = probe.call("front", pid=backend.pid)
    raise HarnessError(f"target app is not active after a request and a title-bar click; front: {front}")


def diagnose(probe: Probe, pid: int) -> dict:
    """What a failed run needs explained: who has keyboard focus, and the target's full AX tree."""
    out = {}
    for op in ("front", "ax"):
        try:
            out[op] = probe.call(op, pid=pid)
        except HarnessError as e:
            out[op] = {"error": str(e)}
    return out


def skip_click(script: dict, k: int) -> tuple[dict, dict]:
    """Negative control: drop the k-th (1-based) pointer click and the wait that guards it."""
    s = copy.deepcopy(script)
    clicks = [i for i, st in enumerate(s["steps"]) if st["op"] == "pointer" and st["action"] == "click"]
    if not 1 <= k <= len(clicks):
        raise HarnessError(f"script has {len(clicks)} clicks, cannot skip click {k}")
    i = clicks[k - 1]
    dropped = [i]
    if i + 1 < len(s["steps"]) and s["steps"][i + 1]["op"] == "wait":
        dropped.append(i + 1)
    nxt = next((st["name"] for st in s["steps"][i + 1:] if st["op"] == "capture"), None)
    s["steps"] = [st for j, st in enumerate(s["steps"]) if j not in dropped]
    s["name"] = f"{script.get('name', '')} [skip click {k}]"
    return s, {"click": k, "dropped_steps": dropped, "next_checkpoint": nxt,
               "base_script_sha256": inputscript.script_sha256(script)}


# ----------------------------------------------------------------- capture

def _read_capped(path):
    b = Path(path).read_bytes()
    if len(b) > MAX_STREAM:
        raise HarnessError(f"{path} exceeded {MAX_STREAM} bytes")
    return b


def capture(script_path, app, out_dir, *, probe_app=None, probe_socket=None, skip=None,
            launch_timeout_s=20.0, host=None, text_mode="unicode"):
    """One fresh launch of `app`, one replay, one record. Returns the record."""
    out = Path(out_dir)
    if out.exists() and any(out.iterdir()):
        raise HarnessError(f"refusing to reuse non-empty run directory {out}")
    script = _load(script_path)
    inputscript.check(script)
    skipped = None
    if skip:
        script, skipped = skip_click(script, skip)
    app = Path(app)
    exe_name = _plist_value(app / "Contents" / "Info.plist", "CFBundleExecutable")
    exe = app / "Contents" / "MacOS" / exe_name
    bundle_id = _plist_value(app / "Contents" / "Info.plist", "CFBundleIdentifier")
    work = Path(tempfile.mkdtemp(prefix="tirol-e02-"))
    case_dir = work / "case"
    case_dir.mkdir()
    streams = {"stdout": work / "stdout", "stderr": work / "stderr"}
    own_probe = probe_socket is None
    sock_path = probe_socket or str(work / "probe.sock")
    if own_probe:
        if not probe_app:
            raise HarnessError("need --probe-app (GuiProbe.app) or --probe-socket")
        start_probe(probe_app, sock_path)
    probe = Probe(sock_path)
    try:
        hello = probe.call("hello")
        missing = [k for k in ("accessibility", "screen_recording") if not hello.get(k)]
        if missing:
            raise HarnessError(f"GuiProbe.app lacks {', '.join(missing)}; grant with: lim macos grant "
                               f"{probe_app or 'GuiProbe.app'} accessibility post-events screen-recording")
        env = {"HOME": os.environ.get("HOME", "/tmp"), "PATH": "/usr/bin:/bin",
               "TMPDIR": str(work), "TIROL_GUI_OUT": str(case_dir)}
        # No arguments: AppKit NSLogs every `-Key Value` argument default to stderr with a timestamp
        # and pid, which would make the streams differ between runs. The stand-in turns window
        # restoration off in its own code.
        args = []
        before = a09.snapshot(case_dir)
        pid = probe.call("launch", exe=str(exe), args=args, env=env, cwd=str(case_dir),
                         stdout=str(streams["stdout"]), stderr=str(streams["stderr"]))["pid"]
        try:
            win = _wait_window(probe, pid, script["viewport"], launch_timeout_s)
            backend = ProbeBackend(probe, pid, win, script["viewport"], hello, text_mode)
            activation = activate(probe, backend)
            transcript = inputscript.replay(script, backend, str(out))
            if transcript["status"] != "pass":
                _dump(out / "diagnosis.json", diagnose(probe, pid))
        finally:
            ended = _quit(probe, pid)
        after = a09.snapshot(case_dir)
        raw = {k: _read_capped(p) for k, p in streams.items()}
        effects = a09.file_effects(before, after)
        kept = {}
        for e in effects:  # our app's own small outputs are observations; keep their bytes
            f = case_dir / e["path"]
            if e["op"] != "deleted" and e["kind"] == "file" and f.stat().st_size <= 4096:
                kept[e["path"]] = f.read_bytes().hex()
    finally:
        probe.close()
        shutil.rmtree(work, ignore_errors=True)
    (out / "raw").mkdir()
    for k, b in raw.items():
        (out / "raw" / k).write_bytes(b)
    info = host or a09.host_info()
    caps = []
    for st in transcript["steps"]:
        if st["op"] == "capture" and st["status"] == "ok":
            ax = (out / "captures" / f"{st['name']}.ax.json").read_bytes()
            caps.append({"name": st["name"], "png_sha256": st["png_sha256"], "ax_sha256": sha256(ax)})
    rec = {
        "v": V, "kind": KIND,
        "artifact": {"bundle_id": bundle_id, "executable": exe_name, "sha256": sha256(exe.read_bytes()),
                     "args": args, "env_keys": sorted(env)},
        "script": {"name": script.get("name"), "sha256": inputscript.script_sha256(script),
                   "source": Path(script_path).name, "skipped": skipped},
        "transcript": {"status": transcript["status"],
                       "sha256": sha256((out / "transcript.json").read_bytes())},
        "captures": caps,
        "outcome": {"stdout_hex": raw["stdout"].hex(), "stderr_hex": raw["stderr"].hex(),
                    "exit": ended.get("exit"), "signal": ended.get("signal"),
                    "timed_out": ended.get("timed_out", False), "quit": ended.get("how"),
                    "file_effects": effects, "file_bytes_hex": kept},
        "capture": {"host": info, "native_status": a09.native_status(info), "kind": "gui-reference",
                    "probe": {k: hello.get(k) for k in ("probe_version", "os_version", "appearance", "screen",
                                                        "accessibility", "screen_recording")},
                    "activation": activation, "text_mode": text_mode},
    }
    validate(rec)
    _dump(out / "record.json", rec)
    return rec


def _plist_value(path: Path, key: str) -> str:
    import plistlib
    with open(path, "rb") as f:
        v = plistlib.load(f).get(key)
    if not isinstance(v, str):
        raise HarnessError(f"{path} has no {key}")
    return v


def _wait_window(probe, pid, viewport, timeout_s):
    deadline = time.monotonic() + timeout_s
    seen = []
    while time.monotonic() < deadline:
        seen = [w for w in probe.call("windows", pid=pid)["windows"] if w.get("layer") == 0]
        for w in seen:
            if int(w["bounds"][2]) == viewport["w"] and int(w["bounds"][3]) >= viewport["h"]:
                return w
        st = probe.call("status", pid=pid)
        if not st.get("running"):
            raise HarnessError(f"app exited before showing a window: {st}")
        time.sleep(0.1)
    raise HarnessError(f"no {viewport['w']}x{viewport['h']} window within {timeout_s}s; saw {seen}")


def _quit(probe, pid, timeout_s=10.0):
    """Ask the app to quit (Apple event), then force it. Returns exit/signal and how it ended."""
    for how in ("quit", "force"):
        probe.call("quit", pid=pid, force=how == "force")
        deadline = time.monotonic() + timeout_s
        while time.monotonic() < deadline:
            st = probe.call("status", pid=pid)
            if not st["running"]:
                return {"exit": st.get("exit"), "signal": st.get("signal"), "how": how,
                        "timed_out": how == "force"}
            time.sleep(0.05)
    raise HarnessError(f"app {pid} did not end")


# ----------------------------------------------------------------- records

def validate(rec: dict) -> None:
    def need(cond, msg):
        if not cond:
            raise HarnessError(f"invalid record: {msg}")
    need(rec.get("v") == V and rec.get("kind") == KIND, "version/kind")
    for k in ("artifact", "script", "transcript", "captures", "outcome", "capture"):
        need(k in rec, f"missing {k}")
    hexd = set("0123456789abcdef")
    for k in ("stdout_hex", "stderr_hex"):
        need(set(rec["outcome"][k]) <= hexd, f"{k} not lower-case hex")
    for c in rec["captures"]:
        need(len(c["png_sha256"]) == 64 and len(c["ax_sha256"]) == 64, "capture hashes")
    cap = rec["capture"]
    need(cap["native_status"] in ("native", "pending"), "native_status")
    # Never trust a label: recompute it from the host fields (A09 rule).
    need(cap["native_status"] == a09.native_status(cap["host"]), "native_status does not follow from host fields")
    if cap["native_status"] == "native":
        h = cap["host"]
        need(h.get("product_version") and h.get("build_version") and h.get("hw_model"),
             "native capture without product/build version and hw model")


def compare(run_a, run_b, regions=None) -> dict:
    """Grade two runs: every checkpoint (E03 pixels + AX), then streams, exit and file effects."""
    ra, rb = _load(Path(run_a) / "record.json"), _load(Path(run_b) / "record.json")
    validate(ra)
    validate(rb)
    g = inputscript.grade(str(run_a), str(run_b), regions)
    order = [c["name"] for c in ra["captures"]]
    bad = {p["capture"] for p in g["problems"] if p["kind"] in ("capture_differs", "capture_missing")}
    first = next((n for n in order if n in bad), None)
    outcome = []
    for k in ("stdout_hex", "stderr_hex", "exit", "signal", "timed_out", "file_effects", "file_bytes_hex"):
        if ra["outcome"].get(k) != rb["outcome"].get(k):
            outcome.append(k)
    if ra["artifact"]["sha256"] != rb["artifact"]["sha256"]:
        outcome.append("artifact")
    status = "pass" if g["status"] == "pass" and not outcome else "fail"
    return {"v": V, "status": status, "first_divergent_checkpoint": first, "outcome_differs": outcome,
            "grade": g, "skipped": [ra["script"]["skipped"], rb["script"]["skipped"]]}


def publish(run_dir, out_dir) -> dict:
    """Copy the Git-safe part of a run; list its screenshots for the private store. No PNG is copied."""
    run, out = Path(run_dir), Path(out_dir)
    rec = _load(run / "record.json")
    validate(rec)
    if out.exists() and any(out.iterdir()):
        raise HarnessError(f"refusing to overwrite {out}")
    (out / "captures").mkdir(parents=True)
    for name in ("record.json", "transcript.json", "diagnosis.json"):
        if name != "diagnosis.json" or (run / name).exists():
            shutil.copyfile(run / name, out / name)
    private = []
    for c in rec["captures"]:
        shutil.copyfile(run / "captures" / f"{c['name']}.ax.json", out / "captures" / f"{c['name']}.ax.json")
        p = run / "captures" / f"{c['name']}.png"
        b = p.read_bytes()
        if sha256(b) != c["png_sha256"]:
            raise HarnessError(f"{p} does not match its record")
        private.append({"name": c["name"], "sha256": c["png_sha256"], "size": len(b),
                        "store": STORE, "key": f"{STORE_PREFIX}/{c['png_sha256']}"})
    manifest = {"v": V, "note": "screenshots live only in the private store (A11); Git keeps their hashes",
                "files": private}
    _dump(out / "private.json", manifest)
    leaked = [str(p) for p in out.rglob("*") if p.suffix.lower() in (".png", ".jpg", ".jpeg", ".rgba")]
    if leaked:
        raise HarnessError(f"image files in the public output: {leaked}")
    return manifest


# ----------------------------------------------------------------- CLI

def main(argv=None) -> int:
    ap = argparse.ArgumentParser(prog="python3 qa/reference-gui/gui.py")
    sub = ap.add_subparsers(dest="cmd", required=True)
    sub.add_parser("host")
    b = sub.add_parser("build")
    b.add_argument("--out", required=True)
    b.add_argument("--cc", default="clang")
    c = sub.add_parser("capture")
    c.add_argument("script")
    c.add_argument("--app", required=True)
    c.add_argument("--out", required=True)
    g = c.add_mutually_exclusive_group(required=True)
    g.add_argument("--probe-app")
    g.add_argument("--probe-socket")
    c.add_argument("--skip-click", type=int, help="negative control: drop the k-th click and its wait")
    c.add_argument("--text-mode", choices=TEXT_MODES, default="unicode",
                   help="unicode: text as key-event payloads (layout independent); keys: ANSI key codes")
    m = sub.add_parser("compare")
    m.add_argument("a")
    m.add_argument("b")
    m.add_argument("--regions")
    m.add_argument("--out")
    p = sub.add_parser("publish")
    p.add_argument("run")
    p.add_argument("--out", required=True)
    v = sub.add_parser("validate")
    v.add_argument("record")
    a = ap.parse_args(argv)
    try:
        if a.cmd == "host":
            info = a09.host_info()
            print(json.dumps({"host": info, "native_status": a09.native_status(info)}, indent=1, sort_keys=True))
            return 0
        if a.cmd == "build":
            print(json.dumps(build(a.out, a.cc), indent=1, sort_keys=True))
            return 0
        if a.cmd == "capture":
            rec = capture(a.script, a.app, a.out, probe_app=a.probe_app, probe_socket=a.probe_socket,
                          skip=a.skip_click, text_mode=a.text_mode)
            print(f"{rec['transcript']['status'].upper()} {len(rec['captures'])} checkpoint(s), "
                  f"native_status {rec['capture']['native_status']}")
            return 0 if rec["transcript"]["status"] == "pass" else 1
        if a.cmd == "compare":
            res = compare(a.a, a.b, _load(a.regions) if a.regions else None)
            if a.out:
                _dump(a.out, res)
            for cap in res["grade"]["captures"]:
                print(f"{cap['capture']}: pixels {cap['summary']}; ax {cap['ax'].upper()}"
                      + "".join(f"\n  {d['kind'].upper()} {d['path']}" for d in cap["ax_diffs"]))
            for pr in res["grade"]["problems"]:
                if pr["kind"] != "capture_differs":
                    print(f"PROBLEM {json.dumps(pr, sort_keys=True)}")
            if res["outcome_differs"]:
                print("OUTCOME DIFFERS " + " ".join(res["outcome_differs"]))
            print(f"first divergent checkpoint: {res['first_divergent_checkpoint']}")
            print(res["status"].upper())
            return 0 if res["status"] == "pass" else 1
        if a.cmd == "publish":
            man = publish(a.run, a.out)
            for f in man["files"]:
                print(f"{f['name']} {f['sha256']} {f['size']} -> {f['store']}:{f['key']}")
            return 0
        validate(_load(a.record))
        print("OK")
        return 0
    except (HarnessError, OSError, ValueError) as e:
        print(f"error: {e}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
