#!/usr/bin/env python3
"""L03 host checks: build the tree, bind every corpus app against it with the model
loader, and run the negative controls. Original code, Apache-2.0.

  python3 -I tests/check_layout.py WORKDIR [--quick]

Prints PASS/FAIL per step and a JSON result line; exits 1 on any FAIL.
These are host checks with a test-only loader (tests/loader.py). They do not
satisfy the guest-run evidence the ticket requires (PENDING on L02 + kernel).
"""
import json
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(HERE / "tools"))
sys.path.insert(0, str(HERE / "tests"))
import layout as L  # noqa: E402
import loader as LD  # noqa: E402

INVENTORY = L.REPO / "research" / "v2-targets" / "inventory"
results = []


def step(name, ok, detail=""):
    results.append({"step": name, "ok": bool(ok), "detail": detail})
    print("%s %s%s" % ("PASS" if ok else "FAIL", name, (": " + detail) if detail else ""), flush=True)
    return ok


# ---- demand model --------------------------------------------------------------

def demand():
    versions = json.loads(L.VERSIONS.read_text())["libraries"]
    weak = {}
    with open(L.HERE / "vectors" / "weak.tsv") as f:
        f.readline()
        for line in f:
            lib, sym, apps = line.rstrip("\n").split("\t")
            weak[(lib, sym)] = set(apps.split(","))
    apps = {}
    rows = L.read_matrix()
    for r in rows:
        if r["lib"].startswith("@"):
            continue
        for a in r["apps"]:
            apps.setdefault(a, {"loads": {}, "binds": []})["binds"].append(
                (r["lib"], r["symbol"], a in weak.get((r["lib"], r["symbol"]), ())))
    for lib, v in versions.items():
        for a in v["apps"]:
            apps.setdefault(a, {"loads": {}, "binds": []})["loads"][lib] = (
                v["compat_by_app"].get(a, "0.0.0"), a in v["weak_only_apps"])
    return apps, rows, weak, versions


def bind_all(root, apps):
    lay = LD.Layout(root)
    return {a: LD.bind_app(lay, d["loads"], d["binds"]) for a, d in sorted(apps.items())}


def failing(res):
    return {a for a, f in res.items() if f}


def gates():
    g = {}
    for inv in sorted(INVENTORY.glob("*.json")):
        d = json.loads(inv.read_text())
        for x in d["eligible_gates"]:
            g.setdefault(x, []).append(d["id"])
    return g


# ---- independent reader and stub shape -----------------------------------------

def objdump(*args):
    return subprocess.run(["llvm-objdump", "--macho", *args], capture_output=True, text=True, check=True).stdout


def images_in(root):
    for f in sorted(Path(root).rglob("*")):
        if f.is_file() and not f.is_symlink() and f.name != "Info.plist":
            yield f


def second_reader(root):
    bad = []
    n = 0
    for f in images_in(root):
        im = LD.Image(f)
        out = objdump("--exports-trie", str(f))
        theirs = {line.split()[-1] for line in out.splitlines()[3:] if line.strip()}
        ours = set(im.exports)
        ident = objdump("--dylib-id", str(f)).splitlines()[-1].strip()
        used = objdump("--dylibs-used", str(f))
        rex = [l.split(" (")[0].strip() for l in used.splitlines() if l.rstrip().endswith("reexport)")]
        if theirs != ours or ident != im.install_name or rex != [n_ for k, n_ in im.deps if k == "reexport"]:
            bad.append(str(f.relative_to(root)))
        n += 1
    return n, bad


TRAP_NEED = ["mov\tx16, #0x209", "svc\t#0x80", "mov\tx16, #0x1", "brk\t#0x1"]


def stub_shape(path, plan_image):
    """Every code stub is adrp/add/b to the image's trap block, the trap block calls
    abort_with_payload then loops on exit, and no export begins with a return."""
    dis = objdump("-d", "--no-show-raw-insn", str(path))
    funcs, cur = {}, None
    insns = []
    for line in dis.splitlines()[2:]:
        if line.endswith(":") and not line.startswith(" "):
            cur = line[:-1].strip('"')
            funcs[cur] = []
            continue
        m = re.match(r"\s*([0-9a-f]+):\t(.*?)(?:\s*;.*)?$", line)
        if m:
            insns.append((int(m.group(1), 16), m.group(2).strip()))
            if cur is not None:
                funcs[cur].append((int(m.group(1), 16), m.group(2).strip()))
    bad = []
    traps = set()
    for sym, kind in plan_image["exports"].items():
        if kind != "code" or sym in plan_image.get("provided", ()):
            continue
        body = funcs.get(sym, [])[:3]
        ops = [i[1].split("\t")[0] for i in body]
        if ops != ["adrp", "add", "b"]:
            bad.append(sym)
            continue
        traps.add(int(body[2][1].split("\t")[1], 16))
    if len(traps) > 1:
        bad.append("multiple trap targets")
    for t in traps:
        block = [i for a, i in insns if a >= t][:40]
        text = "\n".join(block)
        if not all(x in text for x in TRAP_NEED) or "ret" in block[:block.index("brk\t#0x1")] if "brk\t#0x1" in block else True:
            bad.append("trap block at 0x%x" % t)
    return bad


# ---- controls ------------------------------------------------------------------

def pick_drops(rows, weak, p):
    holder = {}
    for im in p["images"]:
        for s in im["exports"]:
            holder[s] = im["install_name"]
    strong = [r for r in rows if not r["lib"].startswith("@") and not weak.get((r["lib"], r["symbol"]))]

    def first(pred):
        for r in strong:
            if pred(r):
                return r
        raise SystemExit("no drop candidate")
    return [
        ("umbrella libSystem -> libsystem_malloc, all apps", first(lambda r: r["symbol"] == "_malloc")),
        ("nested umbrella Accelerate -> vecLib -> libvDSP", first(lambda r: "libvDSP" in holder.get(r["symbol"], "") and r["lib"].endswith("Accelerate"))),
        ("libc++ -> libc++abi", first(lambda r: r["symbol"] == "___cxa_throw")),
        ("CoreServices -> LaunchServices", first(lambda r: "LaunchServices" in holder.get(r["symbol"], "") and r["lib"].endswith("CoreServices"))),
        ("Foundation Swift overlay, few apps", first(lambda r: r["lib"].endswith("Foundation") and r["kind"] == "swift" and 2 <= len(r["apps"]) <= 5)),
        ("G6-only symbol", first(lambda r: set(r["apps"]) <= set(gates()["G6"]) and len(r["apps"]) >= 2)),
        ("single-app private framework", first(lambda r: "PrivateFrameworks" in r["lib"] and len(r["apps"]) == 1)),
        ("ObjC class, AppKit", first(lambda r: r["kind"] == "objc_class" and r["lib"].endswith("AppKit") and len(r["apps"]) < 34)),
    ]


def main(argv):
    work = Path(argv[0])
    quick = "--quick" in argv
    work.mkdir(parents=True, exist_ok=True)
    apps, rows, weak, versions = demand()
    g = gates()

    base = work / "base"
    p = L.build(base)
    step("build", (base / "MANIFEST.tsv").is_file(), "%d images, %d exports" % (len(p["images"]), sum(len(i["exports"]) for i in p["images"])))
    root = base / "root"

    # Positive: every corpus app binds every symbol before main.
    res = bind_all(root, apps)
    bad = {a: f[:3] for a, f in res.items() if f}
    step("positive_all_apps_bind", not bad, "%d apps, %d binds%s" % (len(res), sum(len(d["binds"]) for d in apps.values()),
                                                                    (" FAILING " + json.dumps(bad)[:800]) if bad else ""))
    step("positive_g6_bind", all(not res[a] for a in g["G6"]), "G6: " + ",".join(g["G6"]))
    print("BLOCKED g8_bind: no G8 target app exists yet (project-owned AppKit app needs a Mac build)", flush=True)

    n, rb = second_reader(root)
    step("second_reader_llvm_objdump", not rb, "%d images, exports/id/re-exports equal%s" % (n, (" MISMATCH " + ",".join(rb[:5])) if rb else ""))

    shape_bad = []
    by = {i["install_name"]: i for i in p["images"]}
    for im in p["images"]:
        f = root / im["install_name"].lstrip("/")
        if any(k == "code" for k in im["exports"].values()):
            shape_bad += [im["install_name"] + ":" + x for x in stub_shape(f, im)]
    step("every_code_export_traps", not shape_bad, ",".join(shape_bad[:5]))

    # Negative: a stub that returns is caught by the shape check.
    with tempfile.TemporaryDirectory() as td:
        im = dict(by["/usr/lib/system/libsystem_notify.dylib"])
        text = L.asm(im, p["trap"], set()).replace("\tb Ltrap", "\tret", 1)
        (Path(td) / "m.s").write_text(text)
        L.run(["clang", "--target=" + L.TARGET, "-c", str(Path(td) / "m.s"), "-o", str(Path(td) / "m.o")])
        L.run(["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14.0", "14.0", "-dylib", "-install_name",
               im["install_name"], "-o", str(Path(td) / "m.dylib"), str(Path(td) / "m.o")])
        caught = stub_shape(Path(td) / "m.dylib", im)
        step("negative_returning_stub_caught", caught == [next(s for s, k in im["exports"].items() if k == "code")], ",".join(caught))

    # Drop controls: removing one demanded export fails exactly the apps E04 names.
    drops = pick_drops(rows, weak, p)
    if quick:
        drops = drops[:2]
    for label, r in drops:
        out = work / "drop"
        L.build(out, drop=["%s:%s" % (r["lib"], r["symbol"])])
        got = bind_all(out / "root", apps)
        fail = failing(got)
        want = set(r["apps"])
        only = all(len(f) == 1 and r["symbol"] in f[0] for a, f in got.items() if a in fail)
        step("negative_drop " + label, fail == want and only,
             "%s %s: E04 %d apps, failed %d%s" % (r["lib"].rsplit("/", 1)[-1], r["symbol"], len(want), len(fail),
                                                  "" if fail == want else " DIFF +%s -%s" % (sorted(fail - want), sorted(want - fail))))

    # Weak control: dropping a name some app imports only weakly does not fail that app.
    wrow = next(r for r in rows if weak.get((r["lib"], r["symbol"])) and not r["lib"].startswith("@"))
    out = work / "weak"
    L.build(out, drop=["%s:%s" % (wrow["lib"], wrow["symbol"])])
    fail = failing(bind_all(out / "root", apps))
    want = set(wrow["apps"]) - weak[(wrow["lib"], wrow["symbol"])]
    step("weak_import_tolerated", fail == want, "%s: %d apps bind it, %d only weakly, failed %d" % (
        wrow["symbol"], len(wrow["apps"]), len(weak[(wrow["lib"], wrow["symbol"])]), len(fail)))

    # Structural negatives on copies of the tree.
    fnd = "/System/Library/Frameworks/Foundation.framework/Versions/C/Foundation"
    t = work / "nocurrent"
    shutil.rmtree(t, ignore_errors=True)
    shutil.copytree(base, t, symlinks=True)
    # Point the install-name path through Versions/Current by removing the real version dir
    # and leaving only Current: a missing Versions/Current link breaks top-level links.
    (t / "root/System/Library/Frameworks/Foundation.framework/Versions/Current").unlink()
    top = t / "root/System/Library/Frameworks/Foundation.framework/Foundation"
    lay_ok = not top.exists()
    step("negative_versions_current_removed", lay_ok, "Foundation.framework/Foundation dangles without Versions/Current")

    t = work / "noreexport"
    q = json.loads(json.dumps(p))
    for im in q["images"]:
        if im["install_name"] == "/usr/lib/libSystem.B.dylib":
            im["reexports"] = [x for x in im["reexports"] if not x.endswith("libsystem_malloc.dylib")]
    L.build(t, p=q)
    fail = failing(bind_all(t / "root", apps))
    malloc_syms = set(by["/usr/lib/system/libsystem_malloc.dylib"]["exports"])
    want = {a for a, d in apps.items() if any(l == "/usr/lib/libSystem.B.dylib" and s in malloc_syms and not w for l, s, w in d["binds"])}
    step("negative_umbrella_reexport_removed", fail == want and want, "libSystem without libsystem_malloc: %d apps fail, %d expected" % (len(fail), len(want)))

    t = work / "compat"
    cf = "/System/Library/Frameworks/CoreFoundation.framework/Versions/A/CoreFoundation"
    q = json.loads(json.dumps(p))
    for im in q["images"]:
        if im["install_name"] == cf:
            im["compat"] = "1.0.0"
    L.build(t, p=q)
    got = bind_all(t / "root", apps)
    fail = failing(got)
    want = {a for a, c in versions[cf]["compat_by_app"].items() if LD.vparse(c) > LD.vparse("1.0.0") and a not in versions[cf]["weak_only_apps"]}
    step("negative_compat_version_too_low", fail == want and want and all("Incompatible library version" in got[a][0] for a in fail),
         "CoreFoundation compat 1.0.0 (demanded up to %s): %d apps fail, %d expected" % (versions[cf]["compat_min"], len(fail), len(want)))

    t = work / "wrongid"
    q = json.loads(json.dumps(p))
    z = "/usr/lib/libz.1.dylib"
    for im in q["images"]:
        if im["install_name"] == z:
            im["id"] = "/usr/lib/libz.dylib"
    L.build(t, p=q)
    fail = failing(bind_all(t / "root", apps))
    want = {a for a in versions[z]["apps"] if a not in versions[z]["weak_only_apps"]}
    step("negative_install_name_mismatch", fail == want and want, "libz.1.dylib with LC_ID_DYLIB libz.dylib: %d apps fail, %d expected" % (len(fail), len(want)))

    # Provider: real code replaces the stub for the names it defines.
    with tempfile.TemporaryDirectory() as td:
        s = Path(td) / "getpid.s"
        s.write_text("\t.text\n\t.globl _getpid\n\t.p2align 2\n_getpid:\tmov x16, #20\n\tsvc #0x80\n\tret\n")
        L.run(["clang", "--target=" + L.TARGET, "-c", str(s), "-o", str(Path(td) / "getpid.o")])
        t = work / "provider"
        pp = L.build(t, providers=["/usr/lib/system/libsystem_kernel.dylib=" + str(Path(td) / "getpid.o")])
    kim = next(i for i in pp["images"] if i["install_name"] == "/usr/lib/system/libsystem_kernel.dylib")
    dis = objdump("-d", "--no-show-raw-insn", str(t / "root/usr/lib/system/libsystem_kernel.dylib"))
    body = dis.split("_getpid:\n", 1)[1].splitlines()[:3] if "_getpid:\n" in dis else []
    real = any("mov\tx16, #0x14" in x for x in body)
    still = not failing(bind_all(t / "root", apps))
    step("provider_replaces_stub", kim.get("provided") == ["_getpid"] and real and still and not stub_shape(t / "root/usr/lib/system/libsystem_kernel.dylib", kim),
         "_getpid from provider object, other %d names stay stubs, all apps bind" % (len(kim["exports"]) - 1))

    # Reproducible: a second build is identical.
    again = work / "again"
    L.build(again)
    step("reproducible_build", (again / "MANIFEST.tsv").read_bytes() == (base / "MANIFEST.tsv").read_bytes(),
         "MANIFEST.tsv sha256 " + __import__("hashlib").sha256((base / "MANIFEST.tsv").read_bytes()).hexdigest())

    ok = all(r["ok"] for r in results)
    print(json.dumps({"v": 0, "ticket": "L03", "host_checks": "pass" if ok else "fail", "guest_run": "pending",
                      "g8": "blocked", "steps": len(results), "failed": [r["step"] for r in results if not r["ok"]]}))
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
