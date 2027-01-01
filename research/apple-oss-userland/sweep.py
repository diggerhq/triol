#!/usr/bin/env python3
"""I03: build Apple's open-source userland releases as arm64 Mach-O with clang/lld.

Original code for Tirol. Standard library only. Runs inside debian:trixie (run.sh)
or any host with clang-19, ld64.lld-19 and llvm-19 on PATH.

  build.py OUT [--only NAME ...] [--jobs N]

Steps per library (sweep.json):
  1. fetch the pinned tarball, check its sha256, unpack to OUT/src/<name>
  2. I01 scan (policy/imports/imports.py scan) with a spec that lends the repo's own
     licence file to files that carry no header; every denied or unknown-licence file
     is left out of OUT/clean/<name> (xnu-style OSREFERENCE headers included)
  3. list the units: the release's own Xcode target sources, or the recorded glob
  4. compile each unit for arm64-apple-macos14 against OUT/sdk (headers from the clean
     trees only; no host /usr/include, no Apple SDK)
  5. link a dylib when every unit compiled, against L04's libsystem_kernel.dylib
Writes OUT/inventory.json (every unit, object sha256, first error) and OUT/logs/.
"""
import argparse
import concurrent.futures
import fnmatch
import glob
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tarfile
import urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.abspath(os.path.join(HERE, "..", ".."))
sys.path.insert(0, HERE)
import pbx  # noqa: E402

TARGET = "arm64-apple-macos14.0"
SUF = os.environ.get("LLVM_SUFFIX", "-19")
CC = "clang" + SUF
LD = "ld64.lld" + SUF
LANG = {".c": [], ".m": ["-x", "objective-c", "-fobjc-runtime=macosx-14.0"],
        ".cc": ["-x", "c++", "-std=c++20"], ".cpp": ["-x", "c++", "-std=c++20"],
        ".cxx": ["-x", "c++", "-std=c++20"], ".mm": ["-x", "objective-c++", "-std=c++20", "-fobjc-runtime=macosx-14.0"],
        ".s": ["-x", "assembler-with-cpp"], ".S": ["-x", "assembler-with-cpp"]}
CFLAGS = ["-O2", "-fno-common", "-fno-builtin-malloc", "-D__DARWIN_UNIX03=1", "-DPRIVATE=1",
          "-D__APPLE_API_PRIVATE=1", "-Wno-everything", "-ferror-limit=1"]
MISSING = re.compile(r"fatal error: '([^']+)' file not found")
# Reproducible objects: clang 18+ takes __DATE__/__TIME__/__TIMESTAMP__ from SOURCE_DATE_EPOCH
# (CF's CFVersion.c embeds them). Pinned, not inherited, so two sweeps give the same objects_sha256.
SOURCE_DATE_EPOCH = "1735689600"  # 2025-01-01T00:00:00Z
ERROR = re.compile(r"(?:^|\n)[^\n]*?(?:error|fatal error): [^\n]*")


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for b in iter(lambda: f.read(1 << 20), b""):
            h.update(b)
    return h.hexdigest()


def fetch(lib, out):
    tgz = os.path.join(out, "tar", lib["tag"] + ".tar.gz")
    os.makedirs(os.path.dirname(tgz), exist_ok=True)
    if not os.path.exists(tgz) or sha256(tgz) != lib["sha256"]:
        url = "https://codeload.github.com/apple-oss-distributions/%s/tar.gz/%s" % (lib["repo"], lib["commit"])
        for attempt in range(5):
            try:
                with urllib.request.urlopen(url, timeout=300) as r, open(tgz + ".part", "wb") as f:
                    shutil.copyfileobj(r, f)
                break
            except OSError:
                if attempt == 4:
                    raise
        os.replace(tgz + ".part", tgz)
    got = sha256(tgz)
    if got != lib["sha256"]:
        raise SystemExit("%s: tarball sha256 %s, pinned %s" % (lib["name"], got, lib["sha256"]))
    src = os.path.join(out, "src", lib["name"])
    shutil.rmtree(src, ignore_errors=True)
    os.makedirs(src)
    with tarfile.open(tgz) as t:
        for m in t.getmembers():
            parts = m.name.split("/", 1)
            if len(parts) < 2 or not parts[1] or m.issym() or m.islnk() or m.isdev():
                continue
            if ".." in parts[1].split("/") or parts[1].startswith("/"):
                raise SystemExit("%s: unsafe path %s" % (lib["name"], m.name))
            m.name = parts[1]
            t.extract(m, src, filter="data") if hasattr(tarfile, "data_filter") else t.extract(m, src)
    return src


def scan(lib, src, out):
    """I01 scan; returns (allowed set, {file: code}) for excluded files."""
    spec = {"name": "apple-" + lib["name"].lower(), "type": "tarball", "url": "https://github.com/apple-oss-distributions/" + lib["repo"],
            "revision": lib["sha256"], "exclude": [], "overrides": [], "modifications": []}
    lf = lib.get("licence_file")
    if lf:
        d = os.path.dirname(lf)
        spec["overrides"].append({"glob": (d + "/**") if d else "**", "license": detect_licence(os.path.join(src, lf)),
                                  "evidence": "repo licence file %s sha256 %s" % (lf, sha256(os.path.join(src, lf)))})
    sp = os.path.join(out, "specs", lib["name"] + ".json")
    os.makedirs(os.path.dirname(sp), exist_ok=True)
    with open(sp, "w") as f:
        json.dump(spec, f, indent=1)
    r = subprocess.run([sys.executable, "-I", os.path.join(REPO, "policy/imports/imports.py"), "--json", "scan", src, "--spec", sp],
                       capture_output=True, text=True)
    if r.returncode not in (0, 1):
        raise SystemExit("%s: I01 scan failed: %s" % (lib["name"], r.stderr[-2000:]))
    rep = json.loads(r.stdout)
    with open(os.path.join(out, "logs", "scan-%s.json" % lib["name"]), "w") as f:
        json.dump(rep, f, indent=1, sort_keys=True)
    bad = {}
    for e in rep.get("deny", []) + rep.get("errors", []):
        bad.setdefault(e["file"], e["code"])
        if e["code"].startswith("APPLE_"):
            bad[e["file"]] = e["code"]
    allowed = set()
    for dp, _, fns in os.walk(src):
        for fn in fns:
            rel = os.path.relpath(os.path.join(dp, fn), src)
            if rel not in bad:
                allowed.add(rel)
    return allowed, bad


def detect_licence(path):
    with open(path, encoding="utf-8", errors="replace") as f:
        t = " ".join(f.read(4000).lower().split())
    if "apple public source license version 2.0" in t:
        return "APSL-2.0"
    if "apache license version 2.0" in t:
        return "Apache-2.0"
    raise SystemExit("unrecognised licence file %s" % path)


def units(lib, src):
    rec = lib["recipe"]
    out = []
    if "xcode" in rec:
        pr = pbx.Project(os.path.join(src, rec["xcode"], "project.pbxproj"))
        for t in rec["targets"]:
            out += pr.sources(pr.target(t))
    for g in rec.get("glob", []):
        out += sorted(os.path.relpath(p, src) for p in glob.glob(os.path.join(src, g), recursive=True))
    skip = rec.get("skip", [])
    seen, res = set(), []
    for u in out:
        if u in seen or any(fnmatch.fnmatch(u, s) for s in skip):
            continue
        seen.add(u)
        res.append(u)
    return res


def make_sdk(libs, out):
    """OUT/sdk/usr/include from the clean trees' header directories (sweep.json 'headers')."""
    inc = os.path.join(out, "sdk", "usr", "include")
    shutil.rmtree(os.path.join(out, "sdk"), ignore_errors=True)
    os.makedirs(inc)
    placed = {}
    for lib in libs:
        clean = os.path.join(out, "clean", lib["name"])
        for sub, dest in lib.get("headers", {}).items():
            base = os.path.join(clean, sub)
            if os.path.isfile(base):
                dst = os.path.normpath(os.path.join(inc, dest or os.path.basename(sub)))
                if dst not in placed:
                    placed[dst] = lib["name"]
                    os.makedirs(os.path.dirname(dst), exist_ok=True)
                    shutil.copyfile(base, dst)
                continue
            if not os.path.isdir(base):
                continue
            for dp, dns, fns in os.walk(base):
                dns[:] = sorted(d for d in dns if not d.lower().startswith(("test", "exclave")))
                for fn in fns:
                    if not fn.endswith(".h"):
                        continue
                    rel = os.path.relpath(os.path.join(dp, fn), base)
                    dst = os.path.normpath(os.path.join(inc, dest, rel))
                    if dst in placed:
                        continue
                    placed[dst] = lib["name"]
                    os.makedirs(os.path.dirname(dst), exist_ok=True)
                    shutil.copyfile(os.path.join(dp, fn), dst)
    return {os.path.relpath(k, inc): v for k, v in sorted(placed.items())}


SKIP_DIRS = ("test", "tests", "unit-tests", "exclave", "exclavekit", "exclaves", "i386", "x86_64", "arm", "ppc", "win32", "linux")


def include_dirs(clean):
    """The library root, then every directory of the clean tree that holds headers,
    shallowest first (stands in for the Xcode HEADER_SEARCH_PATHS, which name them)."""
    dirs = []
    for dp, dns, fns in os.walk(clean):
        dns[:] = sorted(d for d in dns if d.lower() not in SKIP_DIRS and not d.lower().startswith(("test", "exclave")))
        if dp == clean or any(f.endswith((".h", ".hpp")) for f in fns):
            dirs.append(dp)
    return sorted(dirs, key=lambda d: (d.count(os.sep), d))


def compile_one(args):
    name, clean, rel, objdir, sdk, incs, excluded = args
    ext = os.path.splitext(rel)[1]
    res = {"unit": rel, "status": "fail"}
    if rel in excluded:
        res.update(status="excluded", reason=excluded[rel])
        return res
    if ext == ".defs":
        res.update(status="unsupported", reason="MIG interface (.defs): no open MIG in the toolchain")
        return res
    if ext not in LANG:
        res.update(status="unsupported", reason="unit kind %s" % ext)
        return res
    if not os.path.exists(os.path.join(clean, rel)):
        res.update(status="fail", error="source listed by the recipe is not in the release")
        return res
    obj = os.path.join(objdir, rel + ".o")
    os.makedirs(os.path.dirname(obj), exist_ok=True)
    out = os.path.dirname(os.path.dirname(clean))
    cmd = [CC, "--target=" + TARGET, "-isysroot", sdk, "-nostdlibinc", "-isystem", os.path.join(sdk, "usr", "include")] + CFLAGS
    cmd += ["-ffile-prefix-map=%s=." % out]
    for d in incs + [os.path.dirname(os.path.join(clean, rel))]:
        cmd += ["-I", d]
    cmd += LANG[ext] + ["-c", os.path.join(clean, rel), "-o", obj]
    try:
        r = subprocess.run(cmd, capture_output=True, text=True, timeout=300)
    except subprocess.TimeoutExpired:
        res.update(error="timeout 300 s")
        return res
    if r.returncode == 0 and os.path.exists(obj):
        res.update(status="ok", object=os.path.relpath(obj, os.path.dirname(os.path.dirname(objdir))), sha256=sha256(obj))
        return res
    if os.path.exists(obj):
        os.unlink(obj)
    text = r.stderr.replace(clean + "/", "").replace(sdk + "/", "SDK/")
    e = ERROR.search(text)
    m = MISSING.search(e.group(0)) if e else None
    if m:  # only when the first error is the missing header
        res["missing_header"] = m.group(1)
        # include_next from a header the set itself ships (e.g. Libc's sys/cdefs.h wrapping xnu's)
        res["include_next"] = e.group(0).lstrip().startswith("SDK/usr/include/" + m.group(1) + ":")
    res["error"] = (e.group(0).strip() if e else text.strip()[-300:])[:300]
    return res


def link(lib, res, out, kernel):
    objs = [os.path.join(out, u["object"]) for u in res if u["status"] == "ok"]
    dy = os.path.join(out, "lib", lib["name"] + ".dylib")
    os.makedirs(os.path.dirname(dy), exist_ok=True)
    cmd = [LD, "-arch", "arm64", "-platform_version", "macos", "14.0", "14.0", "-dylib", "-install_name", lib["dylib"],
           "-o", dy] + objs + [kernel]
    r = subprocess.run(cmd, capture_output=True, text=True, timeout=600)
    undef = sorted(set(re.findall(r"undefined symbol: (\S+)", r.stderr)))
    if r.returncode == 0:
        return {"status": "ok", "dylib": os.path.relpath(dy, out), "sha256": sha256(dy)}
    return {"status": "fail", "undefined": len(undef), "undefined_sample": undef[:20], "error": r.stderr.strip()[:400]}


def kernel_dylib(out):
    """Build L04's libsystem_kernel.dylib through its own tool."""
    kd = os.path.join(out, "l04")
    r = subprocess.run([sys.executable, "-I", os.path.join(REPO, "runtime/libsystem_kernel/tools/run.py"), "--out", kd, "--no-pin"],
                       capture_output=True, text=True)
    with open(os.path.join(out, "logs", "l04.log"), "w") as f:
        f.write(r.stdout + r.stderr)
    lib = os.path.join(kd, "libsystem_kernel.dylib")
    if not os.path.exists(lib):
        raise SystemExit("L04 libsystem_kernel.dylib was not built; see logs/l04.log")
    return lib


XNU = "ac9718fb1af618d5ce8678d0dc6e8a58f252216f"  # xnu-12377.121.6, the tag L04 records


def xnu_headers(out):
    """Header paths (names only, no content) of the xnu tag L04 records, to attribute
    missing headers. xnu code itself is excluded from I03."""
    path = os.path.join(out, "logs", "xnu-headers.json")
    if not os.path.exists(path):
        url = "https://api.github.com/repos/apple-oss-distributions/xnu/git/trees/%s?recursive=1" % XNU
        req = urllib.request.Request(url, headers={"Accept": "application/vnd.github+json", "User-Agent": "tirol-i03"})
        with urllib.request.urlopen(req, timeout=120) as r:
            tree = json.load(r)
        names = sorted(e["path"] for e in tree["tree"] if e["type"] == "blob" and e["path"].endswith(".h"))
        with open(path, "w") as f:
            json.dump({"xnu": XNU, "truncated": tree.get("truncated", False), "headers": names}, f, indent=0)
    with open(path) as f:
        return json.load(f)


def attribute(h, sdk_map, set_headers, xnu, include_next=False, generated=()):
    """Where a header that was not found lives: in the set but excluded, in the set but
    not exported, only in xnu, generated by a build-phase script, or outside every pinned source."""
    suffix = "/" + h
    if include_next and any(p.endswith(suffix) for p in xnu):
        return "xnu-only"
    if os.path.basename(h) in generated:
        return "build-phase-generated"
    hits = [(p, v) for p, v in set_headers.items() if p == h or p.endswith(suffix)]
    excl = [v for _, v in hits if v[1]]
    if excl:
        return "set-excluded:%s:%s" % (excl[0][0], excl[0][1])
    if hits:
        return "set-not-exported:%s" % hits[0][1][0]
    if any(p.endswith(suffix) for p in xnu):
        return "xnu-only"
    return "outside-set"


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("out")
    ap.add_argument("--only", nargs="*")
    ap.add_argument("--jobs", type=int, default=os.cpu_count())
    a = ap.parse_args()
    os.environ["SOURCE_DATE_EPOCH"] = SOURCE_DATE_EPOCH
    out = os.path.abspath(a.out)
    os.makedirs(os.path.join(out, "logs"), exist_ok=True)
    with open(os.path.join(HERE, "sweep.json")) as f:
        conf = json.load(f)
    libs = [l for l in conf["libraries"] if not a.only or l["name"] in a.only]
    kernel = kernel_dylib(out)
    inv = {"v": 0, "target": TARGET, "tools": {}, "kernel": {"path": os.path.relpath(kernel, out), "sha256": sha256(kernel)}, "libraries": [],
           "source_date_epoch": SOURCE_DATE_EPOCH}
    for t in (CC, LD):
        inv["tools"][t] = subprocess.run([t, "--version"], capture_output=True, text=True).stdout.splitlines()[0]
    scans = {}
    for lib in libs:
        src = fetch(lib, out)
        allowed, bad = scan(lib, src, out)
        clean = os.path.join(out, "clean", lib["name"])
        shutil.rmtree(clean, ignore_errors=True)
        for rel in sorted(allowed):
            os.makedirs(os.path.dirname(os.path.join(clean, rel)), exist_ok=True)
            shutil.copyfile(os.path.join(src, rel), os.path.join(clean, rel))
        scans[lib["name"]] = (src, allowed, bad)
        print("%s: %d files, %d excluded by the I01 scan" % (lib["name"], len(allowed) + len(bad), len(bad)), flush=True)
    sdk_map = make_sdk(conf["libraries"] if not a.only else libs, out)
    with open(os.path.join(out, "logs", "sdk-headers.json"), "w") as f:
        json.dump(sdk_map, f, indent=0, sort_keys=True)
    sdk = os.path.join(out, "sdk")
    set_headers = {}
    for name, (src, allowed, bad) in scans.items():
        for rel in sorted(allowed | set(bad)):
            if rel.endswith(".h"):
                set_headers.setdefault(rel, (name, bad.get(rel)))
    xnu = set(xnu_headers(out)["headers"])
    # Header names a build-phase script writes (named in xcodescripts/*, *.pl, *.sh) and no source ships.
    shipped = {os.path.basename(h) for h in set_headers}
    generated = set()
    for name, (src, allowed, bad) in scans.items():
        for rel in allowed | set(bad):
            if "xcodescripts/" in rel or rel.endswith((".pl", ".sh")):
                with open(os.path.join(src, rel), errors="replace") as f:
                    generated |= set(re.findall(r"[A-Za-z0-9_-]+\.h\b", f.read())) - shipped
    for lib in libs:
        src, allowed, bad = scans[lib["name"]]
        clean = os.path.join(out, "clean", lib["name"])
        us = units(lib, src)
        objdir = os.path.join(out, "obj", lib["name"])
        shutil.rmtree(objdir, ignore_errors=True)
        incs = include_dirs(clean)
        jobs = [(lib["name"], clean, u, objdir, sdk, incs, bad) for u in us]
        with concurrent.futures.ThreadPoolExecutor(a.jobs) as ex:
            res = list(ex.map(compile_one, jobs))
        for r in res:
            if r.get("missing_header"):
                r["missing_owner"] = attribute(r["missing_header"], sdk_map, set_headers, xnu,
                                               r.pop("include_next", False), generated)
        ok = sum(1 for r in res if r["status"] == "ok")
        row = {"name": lib["name"], "tag": lib["tag"], "commit": lib["commit"], "sha256": lib["sha256"], "dylib": lib["dylib"],
               "scan": {"files": len(allowed) + len(bad), "excluded": dict(sorted(bad.items()))},
               "units": res, "link": {"status": "not attempted", "why": "%d of %d units did not compile" % (len(res) - ok, len(res))}}
        if res and ok == len(res):
            row["link"] = link(lib, res, out, kernel)
        inv["libraries"].append(row)
        print("%s: %d/%d units compiled, link %s" % (lib["name"], ok, len(res), row["link"]["status"]), flush=True)
    with open(os.path.join(out, "inventory.json"), "w") as f:
        json.dump(inv, f, indent=1, sort_keys=True)
    return 0


if __name__ == "__main__":
    sys.exit(main())
