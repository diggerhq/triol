#!/usr/bin/env python3
"""K05 host-share run (opt-in). Usage: check_share.py <guest-elf> --out <dir> [--writable]

The normal runner (check.py) never attaches a host mount. This run does, on purpose and
only here: it builds a small fixture tree in a fresh temporary directory, exports it with
`virtiofsd --sandbox=none --readonly --xattr` (unprivileged, no network), and boots the
same guest with the TWV1 input volume plus one `vhost-user-fs-device` (tag `host`). The
guest mounts it at /Volumes/host and runs vectors/share.txt; its `K5 OUT share` lines are
graded against vectors/share.expect.

--writable exports the fixture read-write instead (negative control: the read-only lines
of share.expect must then fail).

Prints `PASS|FAIL share <detail>` lines like check.py; exits 1 if any check failed.
Needs virtiofsd (VIRTIOFSD, PATH, or /usr/libexec/virtiofsd).
"""
import argparse
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import check  # noqa: E402

TAG = "host"
QUARANTINE = b"0081;00000000;Tirol;"


def virtiofsd():
    for c in (os.environ.get("VIRTIOFSD"), shutil.which("virtiofsd"), "/usr/libexec/virtiofsd"):
        if c and os.access(c, os.X_OK):
            return c
    raise SystemExit("FAIL share virtiofsd not found (set VIRTIOFSD)")


def fixture(root):
    """The host tree share.txt expects. Modes are set explicitly (umask-independent)."""
    def put(rel, data, mode):
        p = os.path.join(root, rel)
        with open(p, "wb") as f:
            f.write(data)
        os.chmod(p, mode)
    put("Hello.txt", b"hello from the host\n", 0o644)
    os.setxattr(os.path.join(root, "Hello.txt"), "user.com.apple.quarantine", QUARANTINE)
    os.mkdir(os.path.join(root, "Docs"))
    os.chmod(os.path.join(root, "Docs"), 0o755)
    put("Docs/Notes.md", b"notes\n", 0o600)
    put("caf\u00e9", b"nfc\n", 0o644)
    os.chmod(root, 0o755)


def tree(root):
    """Every path under root, to show the read-only run left the host untouched."""
    out = []
    for d, dirs, files in os.walk(root):
        for n in sorted(dirs + files):
            p = os.path.join(d, n)
            out.append((os.path.relpath(p, root), os.lstat(p).st_mode, sorted(os.listxattr(p))))
    return sorted(out)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("elf")
    ap.add_argument("--out", required=True)
    ap.add_argument("--writable", action="store_true")
    a = ap.parse_args()
    os.makedirs(a.out, exist_ok=True)
    results = []

    def verdict(state, name, detail=""):
        results.append({"check": name, "state": state, "detail": detail})
        print(f"{state} {name} {detail}".rstrip())

    with tempfile.TemporaryDirectory() as t:
        share = os.path.join(t, "share")
        os.mkdir(share)
        fixture(share)
        before = tree(share)
        src = os.path.join(t, "v")
        os.mkdir(src)
        for name in [n for n, _ in check.SCENARIOS] + ["share"]:
            with open(os.path.join(src, f"{name}.txt"), "wb") as f:
                f.write(check.read(f"{name}.txt"))
        img = os.path.join(t, "input.img")
        with open(img, "wb") as f:
            f.write(check.twv.stage("input", src))
        sock = os.path.join(t, "fs.sock")
        dargv = [virtiofsd(), f"--socket-path={sock}", f"--shared-dir={share}",
                 "--sandbox=none", "--xattr", "--cache=never", "--log-level=error"]
        if not a.writable:
            dargv.append("--readonly")
        daemon = subprocess.Popen(dargv, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                                  stderr=open(os.path.join(a.out, "virtiofsd.log"), "wb"))
        try:
            for _ in range(200):
                if os.path.exists(sock) or daemon.poll() is not None:
                    break
                time.sleep(0.05)
            if not os.path.exists(sock):
                raise SystemExit("FAIL share virtiofsd did not start (see virtiofsd.log)")
            base = check.qemu_argv(a.elf, img)
            mi = base.index("-machine") + 1
            base[mi] += ",memory-backend=mem"
            argv = base[:-2] + [
                "-object", "memory-backend-memfd,id=mem,size=256M,share=on",
                "-chardev", f"socket,id=fs0,path={sock}",
                "-device", f"vhost-user-fs-device,chardev=fs0,tag={TAG}",
            ] + base[-2:]
            p = subprocess.run(argv, stdin=subprocess.DEVNULL, capture_output=True, timeout=300)
        finally:
            daemon.terminate()
            try:
                daemon.wait(10)
            except subprocess.TimeoutExpired:
                daemon.kill()
        after = tree(share)

    serial = p.stdout.decode("latin-1")
    with open(os.path.join(a.out, "serial-share.txt"), "w") as f:
        f.write(serial)
    k5 = [l.rstrip("\r") for l in serial.splitlines() if l.startswith("K5 ")]
    ok_boot = p.returncode == 0 and k5[:1] == ["K5 BOOT"] and k5[-1:] == ["K5 OFF"]
    bad = [l for l in k5 if l.startswith(("K5 PANIC", "K5 ERR"))]
    verdict("PASS" if ok_boot and not bad else "FAIL", "share-boot",
            f"rc={p.returncode} " + (bad[0] if bad else "clean power-off"))
    got_lines = [l[len("K5 OUT share "):] for l in k5 if l.startswith("K5 OUT share ")]
    got = "".join(x + "\n" for x in got_lines)
    want = check.read("share.expect").decode()
    if got == want:
        verdict("PASS", "share", f"{len(got_lines)} lines = share.expect")
    else:
        gl, wl = got.splitlines(), want.splitlines()
        i = next((i for i in range(max(len(gl), len(wl)))
                  if i >= len(gl) or i >= len(wl) or gl[i] != wl[i]), 0)
        verdict("FAIL", "share", f"first difference: got {gl[i] if i < len(gl) else '<end>'!r}"
                f" want {wl[i] if i < len(wl) else '<end>'!r}")
    if not a.writable:
        verdict("PASS" if before == after else "FAIL", "share-host-untouched",
                f"{len(after)} paths")
    with open(os.path.join(a.out, "results-share.json"), "w") as f:
        json.dump({"argv": argv[1:], "virtiofsd": dargv[1:], "results": results}, f, indent=1)
    return 1 if any(r["state"] == "FAIL" for r in results) else 0


if __name__ == "__main__":
    sys.exit(main())
