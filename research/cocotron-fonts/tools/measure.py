#!/usr/bin/env python3
"""N01-2-3: compile the FreeType-blocked Cocotron AppKit TUs with N01-2's
profile and shim (read-only, from the pinned N01-2 tree) plus this
directory's include/ first on the include path.

Usage:
  measure.py N012_DIR SRC WORK OUT.tsv [--no-fonts]

N012_DIR  research/cocotron-appkit of the pinned N01-2 tree (tools/fetch.sh)
SRC       N01-2's fetched upstream inputs
--no-fonts  N01-2's command unchanged (the negative control): Cocotron's own
            <Onyx2D/O2Font_freetype.h> and with it <ft2build.h>.

The TUs are the rows of base/build-files.tsv whose first error is
ft2build.h not found. Per TU the table records N01-2's columns (status, first
error, defined classes, undefined shim hooks) and, for an object, the backend
symbols it leaves undefined and every header it read whose path mentions
freetype or ft2build (must be none), from clang -MD.
"""
import argparse, hashlib, json, os, re, subprocess, sys

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
INC = os.path.join(HERE, "include")
FT_ERROR = "error: 'ft2build.h' file not found"
BACKEND_RX = re.compile(r"_(TirolFontBackend\w+|Fc[A-Z]\w*)$")
FT_PATH_RX = re.compile(r"freetype|ft2build", re.I)
COLS = ["file", "subsystem", "status", "first_error", "classes", "shim_hooks_undefined",
        "backend_undefined", "freetype_headers_read"]


def blocked(base_tsv):
    rows = []
    with open(base_tsv) as f:
        for line in f:
            c = line.rstrip("\n").split("\t")
            if len(c) >= 4 and c[3] == FT_ERROR:
                rows.append((c[0], c[1]))
    return rows


def deps(path):
    with open(path) as f:
        text = f.read().replace("\\\n", " ")
    return text.split(":", 1)[1].split() if ":" in text else []


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("n012"); ap.add_argument("src"); ap.add_argument("work"); ap.add_argument("out")
    ap.add_argument("--no-fonts", action="store_true")
    a = ap.parse_args()
    sys.path.insert(0, os.path.join(a.n012, "tools"))
    import measure as m012  # N01-2's, read-only
    os.chdir(a.n012)  # m012.load() reads profile.json relative to its own tree
    prof = m012.load("profile.json")
    shim = os.path.join(a.n012, "shim", "tirol_appkit_shim.h")
    hooks = m012.shim_hooks(shim)
    cc, nm = os.environ.get("CC", "clang"), os.environ.get("NM", "llvm-nm")
    hmap = m012.header_map(a.src, a.work, prof)
    tus = blocked(os.path.join(HERE, "base", "build-files.tsv"))
    root = os.path.join(a.src, prof["appkit"]["repo"])
    out = []
    for rel, sub in tus:
        obj = os.path.join(a.work, "obj", hashlib.sha256(rel.encode()).hexdigest()[:16] + ".o")
        cmd = m012.command(a.src, a.work, prof, shim, cc, os.path.join(root, rel), obj, hmap)
        if not a.no_fonts:
            cmd = cmd[:1] + ["-I", INC] + cmd[1:]
        dep = obj + ".d"
        cmd += ["-MD", "-MF", dep]
        r = m012.run({"obj": obj, "cmd": cmd}, nm, hooks)
        backend, ft = [], []
        if r["ok"]:
            u = subprocess.run([nm, "-u", "-j", obj], check=True, capture_output=True, text=True).stdout.split()
            backend = sorted(s[1:] for s in u if BACKEND_RX.match(s))
            ft = sorted(d for d in deps(dep) if FT_PATH_RX.search(os.path.basename(d)) and not d.startswith(INC))
        out.append([rel, sub, "ok" if r["ok"] else "fail", r["error"], ",".join(r["classes"]) or "-",
                    ",".join(r["hooks"]) or "-", ",".join(backend) or "-", ",".join(ft) or "-"])
        if rel.endswith("NSFont.m"):
            with open(os.path.join(a.work, "example-cmd.txt"), "w") as f:
                f.write(" ".join(cmd) + "\n")
    clang_v = subprocess.run([cc, "--version"], capture_output=True, text=True).stdout.splitlines()[0]
    with open(a.out, "w") as f:
        f.write("# clang: %s; target: %s; n01-2 shim: %s; fonts include: %s\n" % (
            clang_v, m012.TARGET, os.path.basename(shim), "none" if a.no_fonts else "research/cocotron-fonts/include"))
        f.write("\t".join(COLS) + "\n")
        for row in sorted(out):
            f.write("\t".join(row) + "\n")
    print("compiled %d / %d" % (sum(r[2] == "ok" for r in out), len(out)))


if __name__ == "__main__":
    main()
