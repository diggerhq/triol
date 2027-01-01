#!/usr/bin/env python3
"""Compile individual translation units against the pinned Darling header tree.
Usage: compile.py candidates.json sources darling scratch build.json [jobs]
"""
import concurrent.futures as cf, glob, hashlib, json, os, re, struct, subprocess, sys

SRC_EXT = {".m": "objective-c", ".mm": "objective-c++", ".c": "c", ".cc": "c++", ".cpp": "c++"}
SKIP_DIRS = {".git", "submodules", "Tests", "tests", "test", "Examples", "examples", "Tools", "tools", "services"}
ONLY = os.environ.get("N01_ONLY")  # debugging: regex on repo-relative path
NM = os.environ.get("NM", "llvm-nm")


def sources(root, subdirs):
    for sd in subdirs:
        base = os.path.normpath(os.path.join(root, sd))
        for dp, dn, fn in os.walk(base):
            dn[:] = sorted(d for d in dn if d not in SKIP_DIRS)
            for n in sorted(fn):
                p = os.path.join(dp, n)
                if os.path.splitext(n)[1] in SRC_EXT and os.path.isfile(p):
                    yield p


def header_map(conf, cand, srcdir, work):
    """Install the candidate's (and its "with" Foundation's) headers flat as
    <work>/hdr/<id>/<Framework>/<name>.h symlinks; return the -I list."""
    byid = {c["id"]: c for c in conf["candidates"]}
    top = os.path.join(work, "hdr", cand["id"])
    chain = [cand] + ([byid[cand["with"]]] if cand.get("with") else [])
    incs = []
    for c in chain:
        for part in [c] + c.get("stack", []):
            root = os.path.join(srcdir, part["repo"], part.get("root", "."))
            for fw, dirs in sorted(part.get("frameworks", {}).items()):
                d = os.path.join(top, fw)
                os.makedirs(d, exist_ok=True)
                for sd in dirs:
                    for dp, dn, fn in os.walk(os.path.normpath(os.path.join(root, sd))):
                        dn[:] = sorted(x for x in dn if x not in SKIP_DIRS)
                        for n in sorted(fn):
                            t = os.path.join(d, n)
                            if n.endswith(".h") and not os.path.lexists(t):
                                os.symlink(os.path.join(dp, n), t)
        if c is not cand:  # the Foundation an AppKit candidate builds on: its include dirs too
            r = os.path.join(srcdir, c["repo"], c.get("root", "."))
            incs += [x for d in c.get("includes", []) if not d.startswith("$DARLING") for x in ("-I", os.path.normpath(os.path.join(r, d)))]
    return ["-I", top] + incs


def run(job):
    cmd, obj = job["cmd"], job["obj"]
    os.makedirs(os.path.dirname(obj), exist_ok=True)
    try:
        r = subprocess.run(cmd, capture_output=True, text=True, timeout=300)
        ok, err = r.returncode == 0 and os.path.exists(obj), r.stderr
    except subprocess.TimeoutExpired:
        ok, err = False, "error: timeout after 300 s"
    first = next((l for l in err.splitlines() if "error:" in l), "" if ok else "error: (no message)")
    first = re.sub(r"^.*?error:", "error:", first)[:200]
    syms = []
    if ok:
        with open(obj, "rb") as stream:
            if struct.unpack("<4I", stream.read(16)) != (0xfeedfacf, 0x100000c, 0, 1):
                raise ValueError("expected thin arm64 MH_OBJECT: " + obj)
        nm = subprocess.run([NM, "-g", "--defined-only", "-j", obj], check=True, capture_output=True, text=True)
        syms = sorted(set(nm.stdout.split()))
    return {"file": job["rel"], "ok": ok, "error": "" if ok else first, "syms": syms}


def main():
    cj, srcdir, dout, work, outp = sys.argv[1:6]
    jobs_n = int(sys.argv[6]) if len(sys.argv) > 6 else os.cpu_count()
    conf = json.load(open(cj))
    objinc = os.path.join(work, "objc4-include")
    os.makedirs(objinc, exist_ok=True)
    link = os.path.join(objinc, "objc")
    if not os.path.islink(link):
        os.symlink(os.path.join(srcdir, "objc4", "runtime"), link)
    cc = os.environ.get("CC", "clang")
    sdk = os.path.join(dout, "Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk")
    res = subprocess.check_output([cc, "-print-resource-dir"], text=True).strip()
    env = ["-target", "arm64-apple-macosx11", "-nostdinc", "-fblocks", "-fexceptions",
           "-isystem", res + "/include", "-isystem", sdk + "/usr/include",
           "-isystem", dout + "/src/include", "-isystem", dout + "/framework-include", "-isystem", dout + "/framework-private-include"]
    jobs = []
    for cand in conf["candidates"]:
        hmap = header_map(conf, cand, srcdir, work)
        for pi, part in enumerate([cand] + cand.get("stack", [])):
            root = os.path.join(srcdir, part["repo"], part.get("root", "."))
            incs = []
            for d in part.get("includes", cand.get("includes", []) if pi == 0 else []):
                d = d.replace("$DARLING", dout)
                for g in sorted(glob.glob(os.path.join(root, d))) or [os.path.join(root, d)]:
                    incs += ["-I", os.path.normpath(g)]
            for h in part.get("prefix", []):
                hp = os.path.normpath(os.path.join(root, h))
                incs += ["-include", hp if os.path.exists(hp) else h]
            defs = ["-D" + d for d in (cand.get("defines", []) if pi == 0 else part.get("defines", []))]
            for p in sources(root, part["sources"]):
                repo_root = os.path.join(srcdir, part["repo"])
                rel = part["repo"] + "/" + os.path.relpath(p, repo_root)
                obj = os.path.join(work, "obj", cand["id"], hashlib.sha256(rel.encode()).hexdigest()[:16] + ".o")
                cmd = [cc, "-I", objinc] + hmap + incs + defs + env + ["-O0", "-w", "-ferror-limit=3", "-x", SRC_EXT[os.path.splitext(p)[1]], "-c", p, "-o", obj]
                if ONLY and not re.search(ONLY, rel):
                    continue
                jobs.append({"cand": cand["id"], "rel": rel, "cmd": cmd, "obj": obj})
    res = {}
    with cf.ThreadPoolExecutor(jobs_n) as ex:
        for job, r in zip(jobs, ex.map(run, jobs)):
            res.setdefault(job["cand"], []).append(r)
            n = sum(len(v) for v in res.values())
            if n % 250 == 0:
                print(n, "/", len(jobs), flush=True)
    clang_v = subprocess.run([cc, "--version"], capture_output=True, text=True).stdout.splitlines()[0]
    out = {"v": 0, "clang": clang_v, "target": "arm64-apple-macosx11",
           "objc4_headers": os.path.join(srcdir, "objc4", "runtime"), "env_from": "Darling open headers", "files": res}
    with open(outp, "w") as f:
        json.dump(out, f, sort_keys=True)
    for k, v in res.items():
        print(k, sum(r["ok"] for r in v), "/", len(v))


if __name__ == "__main__":
    main()
