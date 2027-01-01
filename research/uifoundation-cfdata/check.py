"""Rebuild N01-2-2-1-1 in temporary storage. No SDK or installed libobjc2."""
import argparse
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import re
import shlex
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
HEADERS = "bc1cb6b041f59a748579cf1de7df75968786b777"
R01 = "1a59ab4af7cd21aefbe66152e05b0999eb908bb0"
OBJC = dict(url="https://github.com/gnustep/libobjc2",
            revision="dd9128adfe983c31f9ebd8242717b4352d741fbf")
CF = json.loads((HERE / "core.json").read_text())
DATA = "CoreFoundation/CFData.h"
GET = "objc_getAssociatedObject"
SET = "objc_setAssociatedObject"
PROBE = "#import <AppKit/AppKitIvarLayout.h>\n"


def require(condition, message):
    if not condition:
        sys.exit(message)


def output(*args):
    return subprocess.check_output(args, text=True).strip()


def archive(repo, rev, dest, *paths):
    dest.mkdir(exist_ok=True)
    data = subprocess.check_output(["git", "-C", repo, "archive", rev, *paths])
    subprocess.run(["tar", "-xf", "-"], cwd=dest, input=data, check=True)


def stage(work, cache, repo):
    pin = work / "pin"
    archive(repo, HEADERS, pin, "research/uifoundation-headers", "policy/imports",
            "policy/provenance")
    spec = importlib.util.spec_from_file_location("headers", pin / "research/uifoundation-headers/check.py")
    h = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(h)
    # The predecessor expects a cache directory containing a repo named triol.
    local = work / "local"
    local.mkdir()
    (local / "triol").symlink_to(repo, target_is_directory=True)
    ui = h.predecessor(work, local)
    darling = h.objects(work, "darling", ui.SPEC, cache)
    baseline = json.loads((h.HERE / "report.json").read_text())
    h.verify(h.headers(work, ui, darling, cache), baseline["scans"])
    h.verify(ui.stage(work, darling), baseline["ui_sha256"])
    paths = ["cocotron-import/AppKit/include", "cocotron-import/QuartzCore/include",
             "foundation-import/include"]
    os.environ["CPATH"] = os.pathsep.join(paths)
    return h, baseline


def supply(work, h, cache):
    repo = h.objects(work, "core", CF, cache)
    raw = work / "raw"
    (raw / "CoreFoundation").mkdir(parents=True)
    for name in CF["files"]:
        source = "Sources/CoreFoundation/include/" + name
        data = h.git(repo, "show", CF["revision"] + ":" + source)
        require(b"Runtime Library Exception" in data, "unexpected grant " + name)
        (raw / "CoreFoundation" / name).write_bytes(data)
    (raw / "LICENSE").write_bytes(h.git(repo, "show", CF["revision"] + ":LICENSE"))
    scan = [sys.executable, h.ROOT / "policy/imports/imports.py", "--root", work]
    subprocess.run([*scan, "import", HERE / "core.json", "--source", raw, "--dest", "cf"], check=True)
    subprocess.run([*scan, "check", "cf"], check=True)
    manifest = json.loads((work / "cf/SPDX.json").read_text())
    require({f["path"] for f in manifest["files"]} ==
            {"CoreFoundation/" + n for n in CF["files"]} | {"LICENSE"}, "scan coverage")
    for row in manifest["files"]:
        require(row["license"] == "Apache-2.0", "unexpected scan licence")
        row.update(commit=CF["revision"], exception=CF["exception"])

    # Same licensed tree, changing only the scratch input's banner.
    bad = raw / DATA
    banner = "// Xcode and Apple " + "SDKs Agreement (SDK use only)\n"
    bad.write_bytes(banner.encode() + bad.read_bytes())
    control = subprocess.run([*scan, "scan", raw], capture_output=True, text=True)
    log = control.stdout + control.stderr
    require(control.returncode == 1 and "APPLE_NON_OPEN_TERMS" in log and DATA in log, log)
    os.environ["CPATH"] += os.pathsep + "cf"
    return manifest


def compile_one(work, flags, source):
    p = subprocess.run([*flags, "-c", source, "-o", "test.o"], cwd=work,
                       text=True, capture_output=True)
    if not p.returncode:
        return "pass"
    first = next((line for line in p.stderr.splitlines() if "error:" in line), "")
    require(first, p.stderr)
    return first.split("; ISO C99")[0]


def runtimes(work, h, cache, repo):
    src = work / "libobjc2"
    archive(h.objects(work, "objc", OBJC, cache), OBJC["revision"], src)
    build = work / "build"
    env = dict(os.environ, CC="clang", CXX="clang++")
    subprocess.run(["cmake", "-S", src, "-B", build, "-G", "Ninja", "-DTESTS=OFF"],
                   env=env, check=True)
    subprocess.run(["cmake", "--build", build, "-j4"], check=True)
    archive(repo, R01, work, "runtime/objc")
    r = work / "runtime/objc"
    subprocess.run([sys.executable, r / "tools/build.py"], cwd=work, check=True)

    def exports(lib):
        return {line.split()[-1] for line in
                output("nm", "-D", "--defined-only", lib).splitlines() if line.strip()}

    symbols = {"libobjc2": exports(build / "libobjc.so"),
               "libobjc4": exports(output("gcc", "-print-file-name=libobjc.so")),
               "R01": {s.removeprefix("_") for s in (r / "build/exports.txt").read_text().splitlines()}}
    for name, syms in symbols.items():
        require(syms.intersection({GET, SET}) == (set() if name == "libobjc4" else {GET, SET}),
                "unexpected exports " + name)
    return symbols


def calls(work, classes, symbols):
    files = {work / row["source"] for row in classes.values()}
    for folder in ("ui/include", "foundation-import", "cocotron-import"):
        files.update((work / folder).rglob("*.h"))
    sites = []
    for path in sorted(files):
        data = path.read_text()
        for match in re.finditer(r"\b(objc_(?:get|set)AssociatedObject)\s*\(", data):
            symbol = match[1]
            sites.append(dict(path=str(path.relative_to(work)), line=data.count("\n", 0, match.start()) + 1,
                              symbol=symbol, exports={k: symbol in v for k, v in symbols.items()}))
    require([s["symbol"] for s in sites] == [GET, GET, SET, GET], "unexpected call sites")
    return sites


def run(work, cache):
    repo = cache / "triol" if cache else ROOT
    h, baseline = stage(work, cache, repo)
    flags = ["clang", *shlex.split(output("gnustep-config", "--objc-flags")),
             "-I" + output("gcc", "-print-file-name=include"), "-Iui/include", "-ferror-limit=1"]
    (work / "one.m").write_text(PROBE)
    before = compile_one(work, flags, "one.m")
    require("fatal error: '" + DATA + "' file not found" in before, before)
    scan = supply(work, h, cache)
    after = compile_one(work, flags, "one.m")
    require("undeclared function '" + GET + "'" in after, after)
    pairs = []
    classes = {k: v for k, v in baseline["classes"].items() if k != "NSTextStorage"}
    for name, row in classes.items():
        diagnostic = compile_one(work, flags, row["source"])
        require(diagnostic == after, f"{name}: unexpected result {diagnostic}")
        for app in row["missing_apps"]:
            pairs.append(dict(app=app, classname=name, build="fail", first_error=diagnostic))
    require(len(classes) == 7 and len(pairs) == len({(p["app"], p["classname"]) for p in pairs}) == 41,
            "unexpected #357 matrix")
    (work / "cf" / DATA).rename(work / "withdrawn.h")
    removed = compile_one(work, flags, "one.m")
    require(removed == before, removed)
    del os.environ["CPATH"]
    sites = calls(work, classes, runtimes(work, h, cache, repo))
    return dict(v=0, headers=HEADERS, predecessor=h.PIN, ui_sha256=baseline["ui_sha256"],
                probe_sha256=hashlib.sha256(PROBE.encode()).hexdigest(), before=before, after=after,
                removed=removed, banner_rejection="APPLE_NON_OPEN_TERMS", scan=scan, pairs=pairs,
                libobjc2=OBJC, R01=R01, sites=sites)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--cache", type=Path)
    parser.add_argument("--record", action="store_true")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as directory:
        report = run(Path(directory), args.cache.resolve() if args.cache else None)
    path = HERE / "report.json"
    if args.record:
        path.write_text(json.dumps(report, indent=2, sort_keys=True) + "\n")
    require(report == json.loads(path.read_text()), "report mismatch")
    print("PASS: CFData supplied, withdrawn and banner rejected; 0/41 compile;", report["after"])
