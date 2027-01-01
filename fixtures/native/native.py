"""Tirol C01 native probe: build record, capture, inspection and verification.

Reuses the A09 harness (qa/reference/harness.py) unchanged for execution, record
shape, normalization, validation and comparison. Only the artifact block differs:
it names the C01 probe and its exact build. Standard library only.

  python3 fixtures/native/native.py host
  python3 fixtures/native/native.py build   --out DIR
  python3 fixtures/native/native.py capture --exe DIR/probe --build DIR/build-record.json --out OUT [--repeat 3]
  python3 fixtures/native/native.py inspect --exe DIR/probe --out DIR/inspect
  python3 fixtures/native/native.py compare EXPECTED_DIR OBSERVED_DIR
  python3 fixtures/native/native.py facts --from OUT  > fixtures/native/evidence/facts.json
  python3 fixtures/native/native.py verify                  # committed evidence, runs on Linux
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent.parent))
from qa.reference import harness as A09  # noqa: E402

V = 0
SRC = HERE / "src" / "probe.c"
CASES = HERE / "cases.json"
MANIFEST = HERE / "manifest.json"
EXPECTED = HERE / "expected"
EVIDENCE = HERE / "evidence"
CFLAGS = ["-std=c11", "-D_POSIX_C_SOURCE=200809L", "-O1", "-Wall", "-Wextra", "-Werror"]
BUILD_ARGV = ["cc", *CFLAGS, "-o", "probe", "src/probe.c"]
PROVENANCE = "original Tirol C01 probe (fixtures/native/src/probe.c), normal cc link, built on the capture host"
INSPECT = {
    "file": ["/usr/bin/file", "{exe}"],
    "lipo-info": ["/usr/bin/lipo", "-info", "{exe}"],
    "otool-header": ["/usr/bin/otool", "-hv", "{exe}"],
    "otool-loadcmds": ["/usr/bin/otool", "-l", "{exe}"],
    "otool-dylibs": ["/usr/bin/otool", "-L", "{exe}"],
    "nm-m": ["/usr/bin/nm", "-m", "{exe}"],
    "nm-um": ["/usr/bin/nm", "-um", "{exe}"],
    "codesign": ["/usr/bin/codesign", "-dv", "--verbose=2", "{exe}"],
    "dyld_info-fixups": ["/usr/bin/dyld_info", "-fixups", "{exe}"],
}


class NativeError(Exception):
    pass


def sha256(b):
    return hashlib.sha256(b).hexdigest()


def tool(argv, cwd=None):
    """Run a host tool; return (exit, combined text). Never raises for a missing tool."""
    try:
        p = subprocess.run(argv, capture_output=True, timeout=60, cwd=cwd)
    except (OSError, subprocess.TimeoutExpired) as e:
        return None, f"{type(e).__name__}: {e}"
    return p.returncode, (p.stdout + p.stderr).decode("utf-8", "replace")


def one_line(argv):
    rc, text = tool(argv)
    return text.strip() if rc == 0 else None


def host():
    info = A09.host_info()
    extra = {}
    if sys.platform == "darwin":
        for key in ("hw.optional.arm64", "hw.optional.arm.FEAT_PAuth", "hw.ncpu", "kern.version"):
            extra[key] = one_line(["/usr/sbin/sysctl", "-n", key])
        extra["product_name"] = one_line(["/usr/bin/sw_vers", "-productName"])
        extra["xcode_select"] = one_line(["/usr/bin/xcode-select", "-p"])
        extra["sdk_version"] = one_line(["/usr/bin/xcrun", "--show-sdk-version"])
        extra["sdk_build_version"] = one_line(["/usr/bin/xcrun", "--show-sdk-build-version"])
        extra["clt_pkg"] = one_line(["/usr/sbin/pkgutil", "--pkg-info=com.apple.pkg.CLTools_Executables"])
        extra["xcodebuild"] = one_line(["/usr/bin/xcodebuild", "-version"])
        extra["ld"] = one_line(["/usr/bin/ld", "-v"])
    extra["cc"] = one_line(["cc", "--version"])
    return {"v": V, "host": info, "native_status": A09.native_status(info), "extra": extra}


def build(out):
    """Compile with BUILD_ARGV from this directory, keep the exact log and a build record."""
    out = Path(out).resolve()
    out.mkdir(parents=True, exist_ok=True)
    exe = out / "probe"
    argv = [*BUILD_ARGV[:-2], str(exe), BUILD_ARGV[-1]]
    env = {"PATH": "/usr/bin:/bin:/usr/sbin:/sbin"}
    dry_rc, dry = tool([*argv[:1], "-###", *argv[1:]], cwd=HERE)
    p = subprocess.run(argv, cwd=HERE, env=env, capture_output=True)
    log = (f"$ cd fixtures/native && {' '.join(BUILD_ARGV)}\n"
           f"exit {p.returncode}\n--- stdout\n{p.stdout.decode(errors='replace')}"
           f"--- stderr\n{p.stderr.decode(errors='replace')}--- cc -### (driver plan, exit {dry_rc})\n{dry}")
    (out / "build.log").write_text(log)
    if p.returncode != 0:
        raise NativeError(f"build failed, see {out / 'build.log'}")
    data = exe.read_bytes()
    rec = {"v": V, "argv": BUILD_ARGV, "cwd": "fixtures/native", "env": env,
           "source": "src/probe.c", "source_sha256": sha256(SRC.read_bytes()),
           "probe_sha256": sha256(data), "probe_size": len(data),
           "build_log_sha256": sha256(log.encode()), "host": host()}
    (out / "build-record.json").write_text(json.dumps(rec, indent=1, sort_keys=True) + "\n")
    return rec


def artifact_block(exe, build_rec):
    data = Path(exe).read_bytes()
    if sha256(data) != build_rec["probe_sha256"]:
        raise NativeError("executable does not match its build record (rebuilt substitute?)")
    return {"probe": "probe", "sha256": build_rec["probe_sha256"], "source_sha256": build_rec["source_sha256"],
            "build_argv": build_rec["argv"], "provenance": PROVENANCE}


def capture(exe, build_rec, out, repeat=3, cases=None):
    out = Path(out)
    (out / "raw").mkdir(parents=True, exist_ok=True)
    (out / "records").mkdir(parents=True, exist_ok=True)
    cases = A09.load_cases(CASES) if cases is None else cases
    exe = str(Path(exe).resolve())
    art = artifact_block(exe, build_rec)
    info = A09.host_info()
    ccv = A09.compiler_version("cc")
    probe = {"sha256": art["sha256"], "source_sha256": art["source_sha256"], "build_argv": art["build_argv"]}
    summary = {"v": V, "host": info, "native_status": A09.native_status(info), "cc": ccv,
               "repeat": repeat, "cases": {}}
    for case in cases:
        runs = []
        for _ in range(repeat):
            outcome, raw, pids = A09.execute(exe, case)
            rec = A09.make_record(case, probe, outcome, raw, pids, info, ccv)
            rec["artifact"] = art
            runs.append((rec, raw, pids))
        first, raw, pids = runs[0]
        flaky = [d for r, _, _ in runs[1:] for d in A09.compare(first, r)]
        cid = case["id"]
        (out / "raw" / f"{cid}.stdout").write_bytes(raw["stdout"])
        (out / "raw" / f"{cid}.stderr").write_bytes(raw["stderr"])
        (out / "raw" / f"{cid}.pids.json").write_text(json.dumps(pids, indent=1) + "\n")
        (out / "records" / f"{cid}.json").write_text(json.dumps(first, indent=1, sort_keys=True) + "\n")
        o = first["outcome"]
        summary["cases"][cid] = {"result": "flaky" if flaky else "captured", "divergence": flaky[:1],
                                 "exit": o["exit"], "signal": o["signal"],
                                 "record_sha256": sha256(json.dumps(first, sort_keys=True).encode())}
    (out / "summary.json").write_text(json.dumps(summary, indent=1, sort_keys=True) + "\n")
    return summary


def inspect(exe, out):
    out = Path(out)
    out.mkdir(parents=True, exist_ok=True)
    results = {}
    for name, argv in INSPECT.items():
        cmd = ["probe" if a == "{exe}" else a for a in argv]
        rc, text = tool(cmd, cwd=Path(exe).resolve().parent)
        (out / f"{name}.txt").write_text(f"$ {' '.join(cmd)}\nexit {rc}\n{text}")
        results[name] = rc
    return results


def load_records(d):
    d = Path(d)
    return {p.stem: json.loads(p.read_text()) for p in sorted(d.glob("*.json"))}


def compare_dirs(expected, observed):
    e, o = load_records(expected), load_records(observed)
    div = []
    for cid in sorted(set(e) | set(o)):
        if cid not in o:
            div.append(f"{cid}: missing observed record")
        elif cid not in e:
            div.append(f"{cid}: extra observed record")
        else:
            d = A09.compare(e[cid], o[cid])
            if d:
                div.append(f"{cid}: {d[0]}")
    return div


# --- Derived facts. Raw Apple tool listings stay outside Git (A11 decision, docs/decisions.md);
# only the facts derived from them are committed, in evidence/facts.json. ---

def first_line(text):
    return text.strip().splitlines()[0] if text and text.strip() else None


def derive_layout(inspect_dir):
    """Parse the raw inspect listings of one capture (out of Git) into layout facts."""
    ev = Path(inspect_dir)
    text = {n: (ev / f"{n}.txt").read_text() for n in ("otool-header", "otool-loadcmds", "otool-dylibs", "nm-um", "lipo-info")}
    facts = {}
    m = re.search(r"^\s*MH_MAGIC_64\s+(\S+)\s+(\S+)\s+\S+\s+(\S+)\s+\d+\s+\d+\s+(.*)$", text["otool-header"], re.M)
    if m:
        facts.update(cputype=m.group(1), cpusubtype=m.group(2), filetype=m.group(3), flags=m.group(4).split())
    facts["thin"] = "Non-fat file" in text["lipo-info"]
    lc = text["otool-loadcmds"]
    facts["load_commands"] = re.findall(r"^\s+cmd (LC_\S+)$", lc, re.M)
    facts["segments"] = [
        {"name": m[0], "vmaddr": f"{int(m[1], 16):x}", "vmsize": f"{int(m[2], 16):x}",
         "fileoff": int(m[3]), "filesize": int(m[4]), "maxprot": int(m[5], 16), "initprot": int(m[6], 16)}
        for m in re.findall(r"cmd LC_SEGMENT_64\n\s+cmdsize \d+\n\s+segname (\S+)\n\s+vmaddr 0x([0-9a-f]+)\n"
                            r"\s+vmsize 0x([0-9a-f]+)\n\s+fileoff (\d+)\n\s+filesize (\d+)\n"
                            r"\s+maxprot 0x([0-9a-f]+)\n\s+initprot 0x([0-9a-f]+)", lc)]
    facts["sections"] = [f"{m[1]},{m[0]}" for m in re.findall(r"Section\n\s+sectname (\S+)\n\s+segname (\S+)", lc)]
    facts["dylinker"] = re.findall(r"cmd LC_LOAD_DYLINKER\n\s+cmdsize \d+\n\s+name (\S+) \(offset", lc)
    bv = re.search(r"cmd LC_BUILD_VERSION\n\s+cmdsize \d+\n\s+platform (\d+)\n\s+minos (\S+)\n\s+sdk (\S+)", lc)
    facts["build_version"] = {"platform": int(bv[1]), "minos": bv[2], "sdk": bv[3]} if bv else None
    em = re.search(r"cmd LC_MAIN\n\s+cmdsize \d+\n\s+entryoff (\d+)", lc)
    facts["entryoff"] = int(em[1]) if em else None
    facts["dylibs"] = [l.split(" (")[0].strip() for l in text["otool-dylibs"].splitlines()[3:] if l.startswith("\t")]
    facts["undefined"] = sorted(set(re.findall(r"external (_\S+)", text["nm-um"])))
    return facts


def derive_facts(out):
    """Build the committable facts document from one Mac capture directory (out of Git)."""
    out = Path(out)
    ev = out / "inspect"
    br = json.loads((out / "build" / "build-record.json").read_text())
    hx = br["host"]["extra"]
    h = br["host"]["host"]
    log = (out / "build" / "build.log").read_text()
    link = next((l for l in log.splitlines() if re.search(r'/ld" ', l)), "")
    words = re.findall(r'"([^"]*)"', link)
    pv = words.index("-platform_version") if "-platform_version" in words else None
    binds = re.findall(r"^\s+(\S+)\s+(\S+)\s+0x[0-9A-Fa-f]+\s+bind\s+(\S+)/(\S+)$",
                       (ev / "dyld_info-fixups.txt").read_text(), re.M)
    cs = (ev / "codesign.txt").read_text()
    csflags = re.search(r"flags=0x[0-9a-f]+\(([^)]*)\)", cs)
    pkg = re.search(r"^version: (\S+)$", hx.get("clt_pkg") or "", re.M)
    ld = re.search(r"PROJECT:(ld-\S+)", hx.get("ld") or "")
    return {
        "v": V,
        "os": {"product_name": hx.get("product_name"), "product_version": h.get("product_version"),
               "build_version": h.get("build_version"), "kernel_release": h.get("kernel"),
               "hw_model": h.get("hw_model"), "cpu_brand": h.get("cpu_brand"), "page_size": h.get("page_size"),
               "translated": h.get("translated"), "hw_optional_arm64": hx.get("hw.optional.arm64"),
               "feat_pauth": hx.get("hw.optional.arm.FEAT_PAuth"), "ncpu": hx.get("hw.ncpu")},
        "toolchain": {"clang": first_line(hx.get("cc")), "ld": ld[1] if ld else None,
                      "xcode": " ".join((hx.get("xcodebuild") or "").split()), "sdk_version": hx.get("sdk_version"),
                      "sdk_build_version": hx.get("sdk_build_version"), "clt_pkg_version": pkg[1] if pkg else None,
                      "python": h.get("python")},
        "build": {k: br[k] for k in ("argv", "cwd", "env", "source_sha256", "probe_sha256", "probe_size", "build_log_sha256")},
        "link_plan": {"dynamic": "-dynamic" in words, "arch": words[words.index("-arch") + 1] if "-arch" in words else None,
                      "platform_version": words[pv + 1:pv + 4] if pv is not None else None,
                      "libs": [w for w in words if w.startswith("-l") and w != "-lto_library"],
                      "compiler_rt_archive": any(w.endswith("libclang_rt.osx.a") for w in words),
                      "custom_entry": any(w in ("-e", "-nostdlib", "-static", "-nostartfiles") for w in words)},
        "layout": derive_layout(ev),
        "binds": [{"section": f"{a},{b}", "library": c, "symbol": d} for a, b, c, d in binds],
        "signature": {"flags": csflags[1].split(",") if csflags else [],
                      "format": first_line(re.search(r"Format=(.*)", cs)[1]) if "Format=" in cs else None},
    }


def load_facts():
    return json.loads((EVIDENCE / "facts.json").read_text())


def layout_facts():
    return load_facts()["layout"]


def check_layout(f):
    """Profile C01 claims: thin non-arm64e arm64 PIE executable, normal dyld startup via LC_MAIN, libSystem only."""
    errs = []
    if f.get("cputype") != "ARM64":
        errs.append(f"cputype {f.get('cputype')!r} is not ARM64")
    if f.get("cpusubtype") != "ALL":
        errs.append(f"cpusubtype {f.get('cpusubtype')!r} is not ALL (arm64e or other)")
    if f.get("filetype") != "EXECUTE":
        errs.append("not MH_EXECUTE")
    if "PIE" not in f.get("flags", []):
        errs.append("not PIE")
    if not f.get("thin"):
        errs.append("not a thin file")
    lcs = f.get("load_commands", [])
    if "LC_MAIN" not in lcs or "LC_UNIXTHREAD" in lcs:
        errs.append("startup is not a normal LC_MAIN entry")
    if f.get("dylinker") != ["/usr/lib/dyld"]:
        errs.append(f"dylinker {f.get('dylinker')!r}")
    if f.get("dylibs") != ["/usr/lib/libSystem.B.dylib"]:
        errs.append(f"dependencies {f.get('dylibs')!r} are not exactly libSystem")
    if "_main" in f.get("undefined", []):
        errs.append("_main undefined")
    if (f.get("build_version") or {}).get("platform") != 1:
        errs.append("LC_BUILD_VERSION platform is not macOS (1)")
    text = next((g for g in f.get("segments", []) if g["name"] == "__TEXT"), None)
    if text is None or f.get("entryoff") is None or not 0 < f["entryoff"] < text["filesize"]:
        errs.append("LC_MAIN entry is not inside __TEXT")
    for g in f.get("segments", []):
        if g["name"] != "__PAGEZERO" and (int(g["vmaddr"], 16) % 16384 or int(g["vmsize"], 16) % 16384):
            errs.append(f"segment {g['name']} is not 16 KiB aligned")
    return errs


def verify():
    """Check the committed native evidence against source, cases, manifest and layout claims."""
    errs = []
    man = json.loads(MANIFEST.read_text())
    art = man["artifact"]
    if art["source_sha256"] != sha256(SRC.read_bytes()):
        errs.append("src/probe.c no longer matches the captured source (recapture required)")
    if art["build_argv"] != BUILD_ARGV:
        errs.append("build argv differs from the recorded build")
    cases = {c["id"]: c for c in A09.load_cases(CASES)}
    recs = load_records(EXPECTED)
    for cid in sorted(set(cases) - set(recs)):
        errs.append(f"{cid}: no native record")
    for cid in sorted(set(recs) - set(cases)):
        errs.append(f"{cid}: record without a case")
    for cid, r in recs.items():
        errs += [f"{cid}: {e}" for e in A09.validate(r)]
        if r["capture"].get("native_status") != "native":
            errs.append(f"{cid}: not a native record")
        if r["artifact"].get("sha256") != art["sha256"]:
            errs.append(f"{cid}: artifact sha256 is not the frozen probe")
        if r["artifact"].get("source_sha256") != art["source_sha256"]:
            errs.append(f"{cid}: source sha256 differs")
        c = cases.get(cid)
        if c and r["input"]["argv"] != c["argv"]:
            errs.append(f"{cid}: argv differs from cases.json")
        if c and r["input"]["stdin_hex"] != c["stdin_hex"]:
            errs.append(f"{cid}: stdin differs from cases.json")
        if c and r["input"]["fixtures"] != c["fixtures"]:
            errs.append(f"{cid}: fixtures differ from cases.json")
    sums = {}
    for side in ("a", "b"):
        path = EVIDENCE / f"summary-{side}.json"
        raw = path.read_bytes()
        if sha256(raw) != man.get("capture", {}).get("summary_sha256", {}).get(side):
            errs.append(f"summary-{side}.json does not match its sha256 in manifest.json")
        sums[side] = json.loads(raw)
        if sums[side].get("native_status") != "native":
            errs.append(f"summary-{side}.json is not native")
    digests = {side: {k: v.get("record_sha256") for k, v in s["cases"].items()} for side, s in sums.items()}
    if digests["a"] != digests["b"]:
        errs.append("the two capture sessions' summaries disagree")
    for cid, r in recs.items():
        if sha256(json.dumps(r, sort_keys=True).encode()) != digests["a"].get(cid):
            errs.append(f"{cid}: record differs from the captured record (sha256 not in summaries)")
    if sha256((EVIDENCE / "facts.json").read_bytes()) != man.get("capture", {}).get("facts_sha256"):
        errs.append("facts.json does not match its sha256 in manifest.json")
    doc = load_facts()
    facts = doc["layout"]
    errs += [f"layout: {e}" for e in check_layout(facts)]
    if facts != man.get("layout"):
        errs.append("layout facts in manifest differ from evidence/facts.json")
    lp = doc.get("link_plan", {})
    if not lp.get("dynamic") or lp.get("custom_entry") or lp.get("libs") != ["-lSystem"] or lp.get("arch") != "arm64":
        errs.append("link plan is not a normal dynamic arm64 link against libSystem")
    if doc.get("build", {}).get("probe_sha256") != art["sha256"] or doc["build"].get("argv") != BUILD_ARGV:
        errs.append("facts.json build differs from the frozen artifact")
    libs = {b["library"] for b in doc.get("binds", [])}
    if libs != {"libSystem"} or sorted(b["symbol"] for b in doc["binds"]) != facts.get("undefined"):
        errs.append("binds are not exactly the undefined symbols, all from libSystem")
    if doc.get("os", {}).get("translated") != "0" or doc["os"].get("page_size") != "16384":
        errs.append("facts.json host is not untranslated with 16 KiB pages")
    return errs


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    sub.add_parser("host")
    b = sub.add_parser("build")
    b.add_argument("--out", required=True)
    c = sub.add_parser("capture")
    c.add_argument("--exe", required=True)
    c.add_argument("--build", required=True)
    c.add_argument("--out", required=True)
    c.add_argument("--repeat", type=int, default=3)
    i = sub.add_parser("inspect")
    i.add_argument("--exe", required=True)
    i.add_argument("--out", required=True)
    k = sub.add_parser("compare")
    k.add_argument("expected")
    k.add_argument("observed")
    sub.add_parser("verify")
    f = sub.add_parser("facts", help="derive evidence/facts.json content from a Mac capture dir (out of Git)")
    f.add_argument("--from", dest="src", required=True)
    a = ap.parse_args(argv)
    try:
        if a.cmd == "host":
            print(json.dumps(host(), indent=1, sort_keys=True))
        elif a.cmd == "build":
            r = build(a.out)
            print(json.dumps({k: r[k] for k in ("probe_sha256", "probe_size", "source_sha256")}, indent=1))
        elif a.cmd == "capture":
            s = capture(a.exe, json.loads(Path(a.build).read_text()), a.out, a.repeat)
            flaky = [k for k, v in s["cases"].items() if v["result"] != "captured"]
            print(f"native_status {s['native_status']} cases {len(s['cases'])} flaky {flaky}")
            return 1 if flaky else 0
        elif a.cmd == "inspect":
            print(json.dumps(inspect(a.exe, a.out), indent=1))
        elif a.cmd == "compare":
            div = compare_dirs(a.expected, a.observed)
            print("\n".join(div) if div else "identical")
            return 1 if div else 0
        elif a.cmd == "verify":
            errs = verify()
            print("\n".join(errs) if errs else "OK native evidence consistent")
            return 1 if errs else 0
        elif a.cmd == "facts":
            doc = derive_facts(a.src)
            errs = check_layout(doc["layout"])
            print(json.dumps(doc, indent=1, sort_keys=True))
            return 1 if errs else 0
    except (NativeError, A09.HarnessError) as e:
        print(f"error: {e}", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
