#!/usr/bin/env python3
"""N01-2: compile every translation unit of Darling's Cocotron AppKit for
arm64-apple-macosx11 with the Tirol shim, and record per file: subsystem,
status, first error, defined classes and undefined shim hooks.

Usage:
  measure.py SRC WORK OUT.tsv [--shim FILE] [--only REGEX] [--jobs N]

SRC is the scratch tree from tools/fetch.sh. The compile profile (flags,
include order, prefix headers) is N01's darling-cocotron-appkit profile
(profile.json); the only addition is `-include <shim>`.
"""
import argparse, concurrent.futures as cf, glob, hashlib, json, os, re, struct, subprocess, sys

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SRC_EXT = {".m": "objective-c", ".mm": "objective-c++", ".c": "c", ".cc": "c++", ".cpp": "c++"}
SKIP_DIRS = {".git", "submodules", "Tests", "tests", "test", "Examples", "examples", "Tools", "tools", "services"}
TARGET = "arm64-apple-macosx11"
CLASS_PREFIX = "_OBJC_CLASS_$_"


def load(name):
    with open(os.path.join(HERE, name)) as f:
        return json.load(f)


def shim_hooks(path):
    """Names declared by the shim, one `/* hook: NAME */` marker per line."""
    with open(path) as f:
        return sorted(set(re.findall(r"/\* hook: (\S+) \*/", f.read())))


def classify_class(name, rules):
    for sub in rules["order"]:
        if re.fullmatch(rules["class_rules"][sub], name):
            return sub
    return "other"


def classify_file(rel, rules):
    for rx, sub in rules["path_rules"]:
        if re.search(rx, rel):
            return sub
    return classify_class(os.path.splitext(os.path.basename(rel))[0], rules)


def walk(base):
    for dp, dn, fn in os.walk(base):
        dn[:] = sorted(d for d in dn if d not in SKIP_DIRS)
        for n in sorted(fn):
            yield dp, n


def header_map(src, work, prof):
    """N01's flat AppKit header map (<work>/hdr/AppKit/<name>.h, first match
    wins) plus the companion Foundation's include dirs."""
    ak, fd = prof["appkit"], prof["foundation"]
    top = os.path.join(work, "hdr")
    for fw, dirs in sorted(ak["frameworks"].items()):
        d = os.path.join(top, fw)
        os.makedirs(d, exist_ok=True)
        for sd in dirs:
            for dp, n in walk(os.path.normpath(os.path.join(src, ak["repo"], ak["root"], sd))):
                t = os.path.join(d, n)
                if n.endswith(".h") and not os.path.lexists(t):
                    os.symlink(os.path.join(dp, n), t)
    incs = ["-I", top]
    r = os.path.join(src, fd["repo"], fd.get("root", "."))
    for d in fd["includes"]:
        if not d.startswith("$DARLING"):
            incs += ["-I", os.path.normpath(os.path.join(r, d))]
    return incs


def command(src, work, prof, shim, cc, path, obj, hmap):
    ak = prof["appkit"]
    dar = os.path.join(src, "darling")
    root = os.path.join(src, ak["repo"], ak["root"])
    objinc = os.path.join(work, "objc4-include")
    os.makedirs(objinc, exist_ok=True)
    if not os.path.islink(os.path.join(objinc, "objc")):
        os.symlink(os.path.join(src, "objc4", "runtime"), os.path.join(objinc, "objc"))
    incs = []
    for d in ak["includes"]:
        d = d.replace("$DARLING", dar)
        for g in sorted(glob.glob(os.path.join(root, d))) or [os.path.join(root, d)]:
            incs += ["-I", os.path.normpath(g)]
    for h in ak["prefix"]:
        incs += ["-include", h]
    if shim:
        incs += ["-include", shim]
    defs = ["-D" + d for d in ak["defines"]]
    res = os.environ.get("CLANG_RESOURCE_DIR") or subprocess.check_output([cc, "-print-resource-dir"], text=True).strip()
    sdk = os.path.join(dar, "Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk")
    env = ["-target", TARGET, "-resource-dir", res, "-nostdinc", "-fblocks", "-fexceptions",
           "-isystem", res + "/include", "-isystem", sdk + "/usr/include",
           "-isystem", dar + "/src/include", "-isystem", dar + "/framework-include",
           "-isystem", dar + "/framework-private-include"]
    return ([cc, "-I", objinc] + hmap + incs + defs + env +
            ["-O0", "-w", "-ferror-limit=3", "-x", SRC_EXT[os.path.splitext(path)[1]], "-c", path, "-o", obj])


def first_error(err):
    line = next((l for l in err.splitlines() if "error:" in l), "error: (no message)")
    return re.sub(r"^.*?error:", "error:", line)[:200]


def run(job, nm, hooks):
    os.makedirs(os.path.dirname(job["obj"]), exist_ok=True)
    if os.path.exists(job["obj"]):
        os.unlink(job["obj"])
    try:
        r = subprocess.run(job["cmd"], capture_output=True, text=True, timeout=300)
        ok, err = r.returncode == 0 and os.path.exists(job["obj"]), r.stderr
    except subprocess.TimeoutExpired:
        ok, err = False, "error: timeout after 300 s"
    classes, undef = [], []
    if ok:
        with open(job["obj"], "rb") as s:
            if struct.unpack("<4I", s.read(16)) != (0xfeedfacf, 0x100000c, 0, 1):
                raise ValueError("expected thin arm64 MH_OBJECT: " + job["obj"])
        d = subprocess.run([nm, "-g", "--defined-only", "-j", job["obj"]], check=True, capture_output=True, text=True).stdout.split()
        u = subprocess.run([nm, "-u", "-j", job["obj"]], check=True, capture_output=True, text=True).stdout.split()
        classes = sorted({s[len(CLASS_PREFIX):] for s in d if s.startswith(CLASS_PREFIX)})
        undef = sorted({s[1:] for s in u if s[1:] in hooks})
    return {"ok": ok, "error": "" if ok else first_error(err), "classes": classes, "hooks": undef}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("src"); ap.add_argument("work"); ap.add_argument("out")
    ap.add_argument("--shim", default=os.path.join(HERE, "shim", "tirol_appkit_shim.h"))
    ap.add_argument("--only")
    ap.add_argument("--jobs", type=int, default=os.cpu_count())
    a = ap.parse_args()
    prof, rules = load("profile.json"), load("subsystems.json")
    cc, nm = os.environ.get("CC", "clang"), os.environ.get("NM", "llvm-nm")
    shim = os.path.abspath(a.shim) if a.shim != "none" else None
    hooks = shim_hooks(shim) if shim else []
    ak = prof["appkit"]
    root = os.path.join(a.src, ak["repo"])
    hmap = header_map(a.src, a.work, prof)
    jobs = []
    for sd in ak["sources"]:
        for dp, n in walk(os.path.normpath(os.path.join(root, ak["root"], sd))):
            if os.path.splitext(n)[1] not in SRC_EXT:
                continue
            p = os.path.join(dp, n)
            rel = os.path.relpath(p, root)
            if a.only and not re.search(a.only, rel):
                continue
            obj = os.path.join(a.work, "obj", hashlib.sha256(rel.encode()).hexdigest()[:16] + ".o")
            jobs.append({"rel": rel, "obj": obj, "cmd": command(a.src, a.work, prof, shim, cc, p, obj, hmap)})
    with cf.ThreadPoolExecutor(a.jobs) as ex:
        res = list(ex.map(lambda j: run(j, nm, hooks), jobs))
    clang_v = subprocess.run([cc, "--version"], capture_output=True, text=True).stdout.splitlines()[0]
    with open(a.out, "w") as f:
        f.write("# clang: %s; target: %s; shim: %s\n" % (clang_v, TARGET, os.path.basename(shim) if shim else "none"))
        f.write("file\tsubsystem\tstatus\tfirst_error\tclasses\tshim_hooks_undefined\n")
        for j, r in sorted(zip(jobs, res), key=lambda x: x[0]["rel"]):
            f.write("\t".join([j["rel"], classify_file(j["rel"], rules), "ok" if r["ok"] else "fail",
                               r["error"], ",".join(r["classes"]) or "-", ",".join(r["hooks"]) or "-"]) + "\n")
    ok = sum(r["ok"] for r in res)
    print("compiled %d / %d" % (ok, len(res)))
    if jobs:
        with open(os.path.join(a.work, "example-cmd.txt"), "w") as f:
            f.write(" ".join(jobs[0]["cmd"]) + "\n")


if __name__ == "__main__":
    main()
