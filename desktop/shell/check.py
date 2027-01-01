#!/usr/bin/env python3
"""X03 grader and runner.

Runs the shell on a replayed input script, once as a host simulation
(`x03-sim`) and, with --guest, as a Tirol guest under QEMU virt (A01 boot
path, V01 ramfb). It then grades the T0 records and checkpoint frames against
the reference profile in expect/.

Written independently of the Rust code. It shares only the numbers in
vectors/layout.json and the replay scripts.

Ground truth for which apps run comes from the host side of the record
stream, not from the shell: `T0 START n`, each app's own hello record
`T0 DATA n 1 "app=NAME"` and `T0 EXIT n s`. At each checkpoint the grader
compares that truth with the shell's state line (`T0 DATA 1 1 "X03 CK ..."`)
and with the pixels on screen (rail running bars, menu-bar chip, focused
title bar), and then with the hand-written reference profile.
"""

import argparse
import json
import os
import re
import select
import socket
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
TIMEOUT = float(os.environ.get("X03_TIMEOUT", "240"))
INPUT_ADDR = 0x41000000
KEYS = {"super": 1, "tab": 2, "q": 3, "n": 4, "esc": 5}


def load(name):
    with open(os.path.join(HERE, name)) as f:
        return json.load(f)


# ---------------------------------------------------------------- input page

def encode_script(events):
    """Input wire format v0 (see src/input.rs; re-implemented here)."""
    recs = []
    for e in events:
        op = e[0]
        if op == "click":
            recs.append((1, 0, e[1], e[2]))
        elif op == "down":
            recs.append((2, KEYS[e[1]], 0, 0))
        elif op == "up":
            recs.append((3, KEYS[e[1]], 0, 0))
        elif op == "ck":
            recs.append((4, 0, e[1], 0))
        elif op == "end":
            recs.append((5, 0, 0, 0))
        else:
            raise ValueError(f"unknown op {op}")
    out = bytearray(b"X3IN") + (0).to_bytes(2, "little") + len(recs).to_bytes(2, "little")
    for kind, code, x, y in recs:
        out += bytes([kind, code]) + x.to_bytes(2, "little") + y.to_bytes(2, "little") + b"\0\0"
    return bytes(out)


def input_page(script, challenge):
    assert len(challenge) == 16
    page = challenge + encode_script(script["events"])
    assert len(page) <= 16384, "input page is 16 KiB"
    return page


# ---------------------------------------------------------------- frames

def read_ppm(path):
    with open(path, "rb") as f:
        data = f.read()
    parts = data.split(maxsplit=4)
    if parts[0] != b"P6" or parts[3] != b"255":
        raise ValueError(f"{path}: not a P6/255 PPM")
    w, h = int(parts[1]), int(parts[2])
    px = parts[4]
    if len(px) < w * h * 3:
        raise ValueError(f"{path}: short PPM")
    return {"w": w, "h": h, "px": px}


def pixel(frame, x, y):
    o = (y * frame["w"] + x) * 3
    p = frame["px"]
    return "%02x%02x%02x" % (p[o], p[o + 1], p[o + 2])


def write_png(ppm_path, png_path):
    import struct
    import zlib
    fr = read_ppm(ppm_path)
    w, h, px = fr["w"], fr["h"], fr["px"]
    raw = b"".join(b"\0" + px[y * w * 3:(y + 1) * w * 3] for y in range(h))

    def chunk(t, d):
        c = struct.pack(">I", len(d)) + t + d
        return c + struct.pack(">I", zlib.crc32(t + d) & 0xFFFFFFFF)
    png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
    png += chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b"")
    with open(png_path, "wb") as f:
        f.write(png)


def frame_diff(a, b):
    if (a["w"], a["h"]) != (b["w"], b["h"]):
        return -1
    n = 0
    pa, pb = a["px"], b["px"]
    for i in range(0, a["w"] * a["h"] * 3, 3):
        if pa[i:i + 3] != pb[i:i + 3]:
            n += 1
    return n


# ---------------------------------------------------------------- records

REC = [
    ("BOOT", re.compile(r"^T0 BOOT (\d+)$")),
    ("START", re.compile(r"^T0 START (\d+)$")),
    ("DATA", re.compile(r"^T0 DATA (\d+) (\d+) ((?:[0-9a-f]{2})+)$")),
    ("EXIT", re.compile(r"^T0 EXIT (\d+) (-?\d+)$")),
    ("UNSUPPORTED", re.compile(r"^T0 UNSUPPORTED (\d+) ([0-9a-z_]{1,32})$")),
    ("PANIC", re.compile(r"^T0 PANIC ([\x20-\x7e]{0,120})$")),
    ("CLEAN", re.compile(r"^T0 CLEAN (-?\d+) (-?\d+)$")),
    ("END", re.compile(r"^T0 END$")),
]


def parse_records(lines):
    """Returns (records, errors). Chatter before the first T0 line is ignored."""
    recs, errs = [], []
    started = False
    for raw in lines:
        line = raw.rstrip("\r")
        if not started:
            if not line.startswith("T0 "):
                continue
            started = True
        for kind, rx in REC:
            m = rx.match(line)
            if m:
                recs.append((kind, m.groups(), line))
                break
        else:
            errs.append(f"untyped serial output after BOOT: {line[:80]!r}")
    return recs, errs


def parse_state(s):
    """'X03 CK 5 focus=.. running=..' -> (5, 'focus=..', dict)."""
    m = re.match(r"^X03 CK (\d+) (.*)\n$", s)
    if not m:
        return None
    fields = dict(kv.split("=", 1) for kv in m.group(2).split(" "))
    return int(m.group(1)), m.group(2), fields


def running_list(v):
    return [] if v == "-" else [tuple(x.rsplit(":", 1)) for x in v.split(",")]


# ---------------------------------------------------------------- pixel model

def hexs(v):
    return v.lower()


class Layout:
    def __init__(self, L):
        self.L = L
        self.pal = {k: hexs(v) for k, v in L["palette"].items()}
        self.apps = [a["name"] for a in L["apps"]]
        self.accent = {a["name"]: hexs(a["accent"]) for a in L["apps"]}

    def run_probe(self, i):
        r = self.L["rail"]
        y = r["tile_y0"] + i * r["step"] + (r["tile"] - r["run_h"]) // 2 + r["run_h"] // 2
        return r["run_x"] + r["run_w"] // 2, y

    def window(self, launch):
        w = self.L["window"]
        slot = launch - 2
        return w["x0"] + w["dx"] * slot, w["y0"] + w["dy"] * slot, w["w"], w["h"]

    def chip_probe(self):
        c = self.L["chip"]
        return c["x"] + 1, c["y"] + 1

    def switcher(self, n):
        s = self.L["switcher"]
        w = s["gap"] + n * (s["tile"] + s["gap"])
        px = (self.L["width"] - w) // 2
        tiles = [(px + s["gap"] + i * (s["tile"] + s["gap"]), s["y"] + 16) for i in range(n)]
        return (px, s["y"]), tiles


def check_pixels(lay, fr, ck, truth, want, reasons):
    """Pixel checks for one checkpoint. `truth`: launch -> app actually running.
    `want`: the profile's expected state fields (None when there is no profile)."""
    P = lay.pal
    running_apps = set(truth.values())
    # Rail: a running bar for every running app and for no other.
    for i, name in enumerate(lay.apps[:3]):
        x, y = lay.run_probe(i)
        lit = pixel(fr, x, y) == P["RUNNING"]
        if lit and name not in running_apps:
            reasons.append(f"quit app still shown as running: {name} (ck {ck}, rail pixel {x},{y})")
        if not lit and name in running_apps:
            reasons.append(f"running app not shown on the rail: {name} (ck {ck}, rail pixel {x},{y})")
    if want is None:
        return
    # Menu bar chip in the focused app's accent, bare bar when nothing has focus.
    x, y = lay.chip_probe()
    focus = want["focus"]
    fname = None if focus == "-" else focus.rsplit(":", 1)[0]
    exp = lay.accent[fname] if fname else P["BAR"]
    if pixel(fr, x, y) != exp:
        reasons.append(f"ck {ck}: menu bar chip {pixel(fr, x, y)} != {exp} ({fname or 'no focus'})")
    # The focused window's title bar is in its accent (it is on top).
    if fname:
        wx, wy, ww, _ = lay.window(int(focus.rsplit(":", 1)[1]))
        px, py = wx + ww - 6, wy + 3
        if pixel(fr, px, py) != lay.accent[fname]:
            reasons.append(f"ck {ck}: focused title bar at {px},{py} is {pixel(fr, px, py)}, not {fname}'s accent")
    # Switcher: panel present, exactly one ring, around the expected app.
    n = len(truth)
    if want["switcher"] != "-":
        (sx, sy), tiles = lay.switcher(n)
        if pixel(fr, sx + 2, sy + 2) != P["SWITCHER"]:
            reasons.append(f"ck {ck}: switcher panel missing")
        rings = [i for i, (tx, ty) in enumerate(tiles) if pixel(fr, tx - 4, ty - 4) == P["RUNNING"]]
        sel_ok = len(rings) == 1 and pixel(fr, tiles[rings[0]][0] + 2, tiles[rings[0]][1] + 2) == lay.accent[want["switcher"]]
        if not sel_ok:
            reasons.append(f"ck {ck}: switcher selection is not {want['switcher']} (rings at {rings})")
    # App menu dropdown.
    if want["menu"] != "-":
        x = lay.L["chip"]["x"] + 2
        if pixel(fr, x, lay.L["bar_h"] + 2) != P["PANEL"]:
            reasons.append(f"ck {ck}: menu dropdown missing")
    # File panel and its rail bar.
    F = lay.L["files"]
    files_open = pixel(fr, F["x"] + 3, F["y"] + F["h"] - 4) == P["PANEL"]
    if files_open != (want["files"] != "-"):
        reasons.append(f"ck {ck}: file panel shown={files_open}, expected {want['files']}")
    # Bell badge and notifications centre.
    B = lay.L["bell"]
    badge = pixel(fr, B["x"] + 2, B["y"] + 2)
    if (badge == P["BADGE"]) != (want["unread"] != "0"):
        reasons.append(f"ck {ck}: bell badge {badge} but unread={want['unread']}")
    C = lay.L["center"]
    center = pixel(fr, C["x"] + 2, C["y"] + C["h"] - 6) == P["TOAST"]
    if center != (want["center"] == "1"):
        reasons.append(f"ck {ck}: notifications centre shown={center}, expected {want['center']}")


def grade(lines, frames, profile, layout, challenge, allow_unsupported=False):
    """Returns {"verdict": "PASS"|"FAIL", "reasons": [...], ...}.
    `frames`: ck id -> frame dict, or None to skip pixel checks (tests)."""
    lay = Layout(layout)
    recs, reasons = parse_records(lines)
    skeleton = []
    started, names, exited = [], {}, set()
    seen_ck = []
    unsupported = []
    challenge_seen = False
    for kind, g, line in recs:
        if kind == "DATA":
            launch, fd, payload = int(g[0]), int(g[1]), bytes.fromhex(g[2])
            if launch == 1 and not challenge_seen:
                challenge_seen = True
                skeleton.append("T0 DATA 1 1 CHALLENGE" if payload == challenge else "T0 DATA 1 1 STALE")
                if payload != challenge:
                    reasons.append("challenge mismatch: stale or replayed run")
                continue
            text = payload.decode("ascii", "replace")
            if launch == 1 and fd == 1:
                st = parse_state(text)
                if st is None:
                    reasons.append(f"malformed shell state record: {text[:60]!r}")
                    continue
                ck, body, fields = st
                skeleton.append(f"CK {ck}")
                seen_ck.append(ck)
                truth = {l: names.get(l, "?") for l in started if l != 1 and l not in exited}
                # Shell's own claim vs ground truth.
                claimed = {int(n): a for a, n in running_list(fields.get("running", "-"))}
                for l, a in sorted(claimed.items()):
                    if l not in truth:
                        why = "quit app still shown as running" if l in exited else "never-started app shown as running"
                        reasons.append(f"{why}: {a}:{l} (ck {ck}, shell state)")
                for l, a in sorted(truth.items()):
                    if l not in claimed:
                        reasons.append(f"running app missing from shell state: {a}:{l} (ck {ck})")
                f = fields.get("focus", "-")
                if f != "-" and int(f.rsplit(":", 1)[1]) not in truth:
                    reasons.append(f"focus on an app that is not running: {f} (ck {ck})")
                want = profile["states"].get(str(ck))
                if want is None:
                    reasons.append(f"ck {ck} not in the reference profile")
                elif body != want:
                    reasons.append(f"ck {ck} state differs from the profile: got {body!r}")
                if frames is not None:
                    fr = frames.get(ck)
                    if fr is None:
                        reasons.append(f"ck {ck}: no frame captured")
                    else:
                        wf = dict(kv.split("=", 1) for kv in want.split(" ")) if want else None
                        check_pixels(lay, fr, ck, truth, wf, reasons)
            elif fd == 1 and re.fullmatch(r"app=[A-Z]+\n", text):
                names[launch] = text[4:-1]
                skeleton.append(f"APP {launch} {names[launch]}")
            else:
                skeleton.append(f"T0 DATA {launch} {fd} ...")
            continue
        if kind == "START":
            started.append(int(g[0]))
        elif kind == "EXIT":
            exited.add(int(g[0]))
        elif kind == "UNSUPPORTED":
            unsupported.append(line)
        elif kind == "PANIC":
            reasons.append(f"panic: {line}")
        elif kind == "CLEAN" and (g[0], g[1]) != ("0", "0"):
            reasons.append(f"resources left behind: {line}")
        skeleton.append(line)
    if skeleton != profile["records"]:
        n = next((i for i, (a, b) in enumerate(zip(skeleton, profile["records"])) if a != b),
                 min(len(skeleton), len(profile["records"])))
        got = skeleton[n] if n < len(skeleton) else "<missing>"
        want = profile["records"][n] if n < len(profile["records"]) else "<extra>"
        reasons.append(f"record {n} differs from the profile: got {got!r}, want {want!r}")
    if not allow_unsupported:
        for u in unsupported:
            reasons.append(f"unsupported: {u}")
    if not recs or recs[-1][0] != "END":
        reasons.append("no T0 END")
    return {
        "verdict": "FAIL" if reasons else "PASS",
        "reasons": reasons,
        "checkpoints": seen_ck,
        "records": len(recs),
    }


# ---------------------------------------------------------------- runners

def run_sim(sim, page, work):
    inp = os.path.join(work, "input.bin")
    with open(inp, "wb") as f:
        f.write(page)
    subprocess.run([sim, inp, work], check=True, timeout=TIMEOUT)
    with open(os.path.join(work, "records.txt")) as f:
        lines = f.read().splitlines()
    frames = {}
    for name in os.listdir(work):
        m = re.fullmatch(r"ck-(\d+)\.ppm", name)
        if m:
            frames[int(m.group(1))] = os.path.join(work, name)
    return lines, frames


def qmp_connect(path, deadline):
    while True:
        try:
            s = socket.socket(socket.AF_UNIX)
            s.connect(path)
            break
        except OSError:
            if time.monotonic() > deadline:
                raise RuntimeError("QMP socket never came up")
            time.sleep(0.05)
    f = s.makefile("rw")

    def recv():
        while True:
            line = f.readline()
            if not line:
                raise RuntimeError("QMP closed")
            m = json.loads(line)
            if "event" not in m:
                return m

    def cmd(name, **args):
        f.write(json.dumps({"execute": name, "arguments": args} if args else {"execute": name}) + "\n")
        f.flush()
        m = recv()
        if "error" in m:
            raise RuntimeError(f"QMP {name}: {m['error'].get('desc')}")
        return m
    recv()  # greeting
    cmd("qmp_capabilities")
    return cmd, s


def run_guest(elf, page, work, log):
    """Boots the guest with the input page loaded at 0x41000000. At each
    checkpoint record the guest waits for one byte on its serial input; we
    take a QMP screendump of ramfb first."""
    inp = os.path.join(work, "input.bin")
    with open(inp, "wb") as f:
        f.write(page)
    qmp_path = os.path.join(work, "qmp.sock")
    argv = [os.environ.get("QEMU", "qemu-system-aarch64"),
            "-machine", "virt-8.2,gic-version=3,virtualization=off,secure=off",
            "-cpu", "max", "-smp", "1", "-m", "512M",
            "-display", "none", "-monitor", "none", "-serial", "stdio",
            "-qmp", f"unix:{qmp_path},server=on,wait=off",
            "-device", "ramfb", "-nic", "none", "-no-reboot",
            "-device", f"loader,file={inp},addr=0x{INPUT_ADDR:x},force-raw=on",
            "-kernel", elf]
    log.append("$ " + " ".join(argv))
    p = subprocess.Popen(argv, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                         stderr=subprocess.STDOUT)
    deadline = time.monotonic() + TIMEOUT
    lines, frames, buf = [], {}, b""
    try:
        cmd, sock = qmp_connect(qmp_path, deadline)
        done = False
        while not done:
            left = deadline - time.monotonic()
            if left <= 0:
                raise RuntimeError("guest timeout")
            r, _, _ = select.select([p.stdout], [], [], min(left, 1.0))
            if not r:
                continue
            chunk = os.read(p.stdout.fileno(), 65536)
            if not chunk:
                raise RuntimeError("QEMU exited")
            buf += chunk
            while b"\n" in buf:
                raw, buf = buf.split(b"\n", 1)
                line = raw.decode("ascii", "replace").rstrip("\r")
                lines.append(line)
                log.append(line)
                m = re.match(r"^T0 DATA 1 1 ((?:[0-9a-f]{2})+)$", line)
                st = parse_state(bytes.fromhex(m.group(1)).decode("ascii", "replace")) if m else None
                if st:
                    ppm = os.path.join(work, f"ck-{st[0]}.ppm")
                    cmd("screendump", filename=ppm)
                    frames[st[0]] = ppm
                    p.stdin.write(b"c")
                    p.stdin.flush()
                if line in ("T0 END",) or line.startswith("T0 PANIC") or line.startswith("TIROL FAIL") or line == "TIROL PANIC":
                    done = True
        try:
            cmd("quit")
        except RuntimeError:
            pass
        sock.close()
        log.append("host: stopped QEMU via QMP quit after the last record")
    finally:
        try:
            p.wait(timeout=10)
        except subprocess.TimeoutExpired:
            p.kill()
            p.wait()
    return lines, frames


def load_frames(paths):
    return {ck: read_ppm(p) for ck, p in paths.items()}


# ---------------------------------------------------------------- cases

def case(name, runner, page, challenge, profile, layout, out, allow_unsupported=False):
    work = os.path.join(out, name)
    os.makedirs(work, exist_ok=True)
    for f in os.listdir(work):
        os.remove(os.path.join(work, f))
    log = []
    try:
        lines, paths = runner(page, work, log)
    except Exception as e:  # noqa: BLE001 - reported as the case's failure
        lines, paths = [], {}
        log.append(f"runner error: {e}")
    frames = load_frames(paths)
    res = grade(lines, frames, profile, layout, challenge, allow_unsupported)
    with open(os.path.join(out, f"records-{name}.txt"), "w") as f:
        f.write("\n".join(lines) + "\n")
    if log:
        with open(os.path.join(out, f"log-{name}.txt"), "w") as f:
            f.write("\n".join(log) + "\n")
    res["case"] = name
    res["frames"] = sorted(paths)
    return res, paths


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--sim", required=True)
    ap.add_argument("--sim-stale", required=True)
    ap.add_argument("--guest")
    ap.add_argument("--guest-stale")
    ap.add_argument("--out", required=True)
    a = ap.parse_args()
    os.makedirs(a.out, exist_ok=True)
    layout = load("vectors/layout.json")
    replay, profile = load("vectors/replay.json"), load("expect/profile.json")
    replay_u, profile_u = load("vectors/replay-unsupported.json"), load("expect/profile-unsupported.json")

    def sim(binary):
        return lambda page, work, log: run_sim(binary, page, work)

    def guest(elf):
        return lambda page, work, log: run_guest(elf, page, work, log)

    runs = [("clean", sim(a.sim)), ("stale-running", sim(a.sim_stale))]
    if a.guest:
        runs += [("guest-clean", guest(a.guest)), ("guest-stale-running", guest(a.guest_stale))]
    results, frames = {}, {}
    for name, runner in runs:
        ch = os.urandom(16)
        results[name], frames[name] = case(name, runner, input_page(replay, ch), ch, profile, layout, a.out)
    for name, runner in [("unsupported", sim(a.sim))] + ([("guest-unsupported", guest(a.guest))] if a.guest else []):
        ch = os.urandom(16)
        results[name], frames[name] = case(name, runner, input_page(replay_u, ch), ch, profile_u, layout, a.out)
        # The same run graded as a success case must fail on the trap alone.
        results[name]["as_success"] = results[name].pop("verdict")
        results[name]["trap_reasons"] = results[name].pop("reasons")
    # Replay of a previous run's records under a fresh challenge must fail.
    with open(os.path.join(a.out, "records-clean.txt")) as f:
        old = f.read().splitlines()
    rp = grade(old, load_frames(frames["clean"]), profile, layout, os.urandom(16))
    results["replayed-records"] = {"verdict": rp["verdict"], "reasons": rp["reasons"]}
    if a.guest:
        diffs = {}
        for ck in sorted(frames["clean"]):
            g = frames["guest-clean"].get(ck)
            diffs[ck] = frame_diff(read_ppm(frames["clean"][ck]), read_ppm(g)) if g else None
        results["guest-vs-sim-pixels"] = diffs

    checks = []

    def must(cond, what):
        checks.append(("ok  " if cond else "FAIL") + " " + what)

    def stale_caught(r):
        rs = r["reasons"]
        state = any(x.startswith("quit app still shown as running: SKETCH:3 (ck 11, shell state)") for x in rs)
        pix = any(x.startswith("quit app still shown as running: SKETCH (ck 11, rail pixel") for x in rs)
        return r["verdict"] == "FAIL" and state and pix

    for pre in [""] + (["guest-"] if a.guest else []):
        r = results[pre + "clean"]
        must(r["verdict"] == "PASS" and r["checkpoints"] == list(range(1, 14)),
             f"{pre}clean: PASS with 13 checkpoints {r['reasons'][:3]}")
        must(stale_caught(results[pre + "stale-running"]),
             f"{pre}stale-running: FAIL, caught by shell state and rail pixels at ck 11")
        u = results[pre + "unsupported"]
        must(u["as_success"] == "FAIL" and u["trap_reasons"] == ["unsupported: T0 UNSUPPORTED 1 shell_settings"],
             f"{pre}unsupported: fails only on T0 UNSUPPORTED 1 shell_settings {u['trap_reasons']}")
    must(results["replayed-records"]["verdict"] == "FAIL"
         and "challenge mismatch: stale or replayed run" in results["replayed-records"]["reasons"],
         "replayed records fail the challenge check")
    if a.guest:
        d = results["guest-vs-sim-pixels"]
        must(all(v == 0 for v in d.values()) and len(d) == 13, f"guest frames equal host-sim frames {d}")

    results["checks"] = checks
    with open(os.path.join(a.out, "results.json"), "w") as f:
        json.dump(results, f, indent=1, sort_keys=True)
    for name in ("clean", "stale-running", "guest-clean", "guest-stale-running"):
        if name in frames:
            for ck in (2, 3, 8, 9, 10, 11, 13):
                if ck in frames[name]:
                    write_png(frames[name][ck], os.path.join(a.out, f"{name}-ck{ck}.png"))
    for c in checks:
        print(c)
    if any(c.startswith("FAIL") for c in checks):
        print("X03 CHECK FAIL")
        return 1
    print("X03 CHECK PASS")
    return 0


if __name__ == "__main__":
    sys.exit(main())
