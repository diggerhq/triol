#!/usr/bin/env python3
"""A02 ARM64 ABI fact sheet checker (stdlib only).

  python3 spec/arm64/check.py            offline: schema, conflicts, vectors, call-site decoding,
                                         synthetic anchors against docs/contracts.md
  python3 spec/arm64/check.py --llvm     also cross-check call sites with llvm-mc / llvm-objdump
  python3 spec/arm64/check.py --online   also fetch every pinned source, check its SHA-256 and
                                         that each fact's anchor text is present
Exit status 0 only if every requested check passes.
"""
import hashlib
import html
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, HERE)
from decode import decode, DecodeError  # noqa: E402

LAYERS = {"raw_bsd", "mach_trap", "mach_msg", "machdep", "library", "entry", "stack", "errno", "image"}
BASES = {"published_source", "published_doc", "macos_observation", "synthetic_convention", "arch_manual"}
CONFIDENCE = {"high", "medium", "low"}
STATUS = {"settled", "unsettled", "blocked"}
KNOWN_TARGETS = {("macos", "arm64", "arm64_all", "0x0100000c")}
PROFILES = ("macos", "tirol-v0")


class SheetError(ValueError):
    pass


def load(name):
    with open(os.path.join(HERE, name), encoding="utf-8") as f:
        return json.load(f)


# ---------------------------------------------------------------- schema

def validate_sheet(sheet, sources):
    if sheet.get("v") != 0:
        raise SheetError("unversioned or unknown sheet version: %r" % sheet.get("v"))
    t = sheet.get("target") or {}
    key = (t.get("platform"), t.get("arch"), t.get("cpu_subtype"), t.get("cpu_type"))
    if key not in KNOWN_TARGETS:
        raise SheetError("unknown target %r" % (key,))
    for field in ("platform_availability", "target_min_os", "reference_os"):
        if field not in t:
            raise SheetError("target lacks %s" % field)
    if t["reference_os"] is None and not t.get("reference_os_status"):
        raise SheetError("reference_os is null without a recorded reason")
    if sources.get("v") != 0:
        raise SheetError("unversioned source list")
    docs = sources["sources"]
    seen, by_key = set(), {}
    for f in sheet.get("facts", []):
        fid = f.get("id")
        for field in ("id", "rev", "layer", "key", "claim", "basis", "source", "confidence", "status"):
            if field not in f:
                raise SheetError("%s: missing %s" % (fid, field))
        if fid in seen:
            raise SheetError("duplicate fact id %s" % fid)
        seen.add(fid)
        if not isinstance(f["rev"], int) or f["rev"] < 1:
            raise SheetError("%s: rev must be a positive integer" % fid)
        if f["layer"] not in LAYERS:
            raise SheetError("%s: unknown layer %r" % (fid, f["layer"]))
        if f["basis"] not in BASES:
            raise SheetError("%s: unknown basis %r" % (fid, f["basis"]))
        if f["confidence"] not in CONFIDENCE or f["status"] not in STATUS:
            raise SheetError("%s: bad confidence/status" % fid)
        if f["status"] != "settled" and not f.get("question"):
            raise SheetError("%s: unsettled fact without an open question" % fid)
        if f["basis"] == "macos_observation" and f["status"] == "settled" and not f.get("artifact"):
            raise SheetError("%s: macOS observation claimed without an artifact" % fid)
        doc = f["source"].get("doc")
        if f["basis"] != "macos_observation":
            name = doc.split(":", 1)[0]
            if name not in docs:
                raise SheetError("%s: unknown source %r" % (fid, doc))
            if name == "xnu" and doc.split(":", 1)[1] not in docs["xnu"]["files"]:
                raise SheetError("%s: file not pinned: %s" % (fid, doc))
            if not f["source"].get("anchor"):
                raise SheetError("%s: no anchor" % fid)
            for field in ("revision", "license"):
                if not docs[name].get(field) or f["source"].get(field) != docs[name][field]:
                    raise SheetError("%s: source %s %r does not match pinned %r"
                                     % (fid, field, f["source"].get(field), docs[name].get(field)))
        by_key.setdefault(f["key"], []).append(f)
    ids = {f["id"]: f for f in sheet["facts"]}
    for key, group in by_key.items():
        published = [f for f in group if f["basis"] in ("published_source", "published_doc", "macos_observation")]
        values = {json.dumps(f["value"], sort_keys=True) for f in published}
        if len(values) > 1:
            raise SheetError("conflicting published values for %s: %s" % (key, sorted(values)))
        for f in group:
            if f["basis"] != "synthetic_convention" or not published:
                continue
            same = json.dumps(f["value"], sort_keys=True) in values
            div = f.get("diverges_from")
            if not same and div not in {p["id"] for p in published}:
                raise SheetError("%s: synthetic value differs from %s without diverges_from" % (f["id"], key))
            if same and div:
                raise SheetError("%s: declares a divergence but matches %s" % (f["id"], key))
    for f in sheet["facts"]:
        if f.get("diverges_from") and f["diverges_from"] not in ids:
            raise SheetError("%s: diverges_from unknown fact" % f["id"])
    return ids, by_key


def check_synthetic_anchors(sheet, contracts_text):
    """Each synthetic fact must quote the contract it comes from."""
    flat = " ".join(contracts_text.split())
    bad = [f["id"] for f in sheet["facts"]
           if f["basis"] == "synthetic_convention" and " ".join(f["source"]["anchor"].split()) not in flat]
    if bad:
        raise SheetError("synthetic anchors not in docs/contracts.md: %s" % bad)


# ---------------------------------------------------------------- reference model

def value(by_key, key, profile):
    """Value of `key` under a profile: tirol-v0 prefers a synthetic fact, macos uses published ones."""
    group = by_key.get(key, [])
    if profile == "tirol-v0":
        syn = [f for f in group if f["basis"] == "synthetic_convention"]
        if syn:
            return syn[0]["value"]
    pub = [f for f in group if f["basis"] != "synthetic_convention"]
    if not pub:
        raise SheetError("no fact for %s" % key)
    return pub[0]["value"]


def model(by_key, profile, regs):
    """Outcome of one svc #0x80 with the given input registers, derived only from the sheet."""
    v = lambda k: value(by_key, k, profile)  # noqa: E731
    enosys = v("errno.ENOSYS")
    err = lambda e: {"kind": "return", "c": 1, "x0": e, "x1": 0}  # noqa: E731
    unsupported = {"kind": "unsupported", "c": 1, "x0": enosys, "x1": 0}
    x16 = regs.get("x16", 0)
    raw32 = x16 & 0xFFFFFFFF
    trap = raw32 - (1 << 32) if raw32 & 0x80000000 else raw32
    implemented = {v("bsd.nr.exit"): "exit", v("bsd.nr.write"): "write", v("bsd.nr.getpid"): "getpid"}
    args = [regs.get("x%d" % i, 0) for i in range(8)]

    if profile == "tirol-v0":
        if x16 not in implemented:  # strict 64-bit selector, v0 has only three calls
            return unsupported
        code = x16
    else:
        if trap == -(1 << 31):
            return {"kind": "machdep"}
        if trap < 0:
            index = -trap
            if v("mach.nr.slot30") == "kern_invalid" and index == 30:
                return {"kind": "exception", "exc": "EXC_SYSCALL", "code": index}
            return {"kind": "mach", "index": index}
        width = v("bsd.nr_width")
        code = x16 & ((1 << width) - 1)
        if code == 0:  # indirect
            code = args[0] & ((1 << width) - 1)
            args = args[1:] + [0]
        if code == v("bsd.nr.old_creat"):
            return err(enosys)
        if code == v("bsd.nr.reserved63"):
            return {"kind": "signal", "sig": "SIGSYS", "c": 1, "x0": enosys, "x1": 0}
        if code not in implemented:
            return {"kind": "other", "code": code}

    call = implemented[code]
    if call == "exit":
        return {"kind": "exit", "status": args[0] & 0xFF}
    if call == "getpid":
        return {"kind": "return", "c": 0, "x0": "$pid", "x1": 0}
    fd, buf, n = args[0], args[1], args[2]
    if fd not in (0, 1, 2):
        return err(v("errno.EBADF"))
    if buf == "@unmapped" and n:
        return err(v("bsd.write_unmapped"))
    return {"kind": "return", "c": 0, "x0": n, "x1": 0, "written": [fd, n]}


def check_vectors(sheet, ids, by_key, vectors):
    if vectors.get("v") != 0:
        raise SheetError("unversioned vector file")
    kinds = {"success": 0, "error": 0}
    for vec in vectors["vectors"]:
        for fid in vec["facts"]:
            if fid not in ids:
                raise SheetError("%s: cites unknown fact %s" % (vec["id"], fid))
        kinds[vec["kind"]] += 1
        for profile in PROFILES:
            got = model(by_key, profile, vec["in"])
            want = vec["expect"][profile]
            if got != want:
                raise SheetError("%s/%s: expected %s, model gives %s" % (vec["id"], profile, want, got))
    if kinds["success"] < 2 or kinds["error"] < 2:
        raise SheetError("need at least two success and two error vectors, have %s" % kinds)
    return kinds


# ---------------------------------------------------------------- call sites

def check_callsites(sheet, by_key, sites):
    nr = {value(by_key, k, "macos"): k.split(".")[-1] for k in ("bsd.nr.exit", "bsd.nr.write", "bsd.nr.getpid")}
    nr[value(by_key, "mach.nr.task_self_trap", "macos")] = "mach:task_self_trap"
    svc_imm = int(value(by_key, "bsd.svc_imm", "macos"), 16)
    # carry set on error: b.hs/b.cs takes the error path, b.lo/b.cc the success path
    for site in sites["sites"]:
        words = [int(w, 16) for w in site["words"]]
        decoded = [decode(w) for w in words]
        if decoded != site["expect"]:
            raise SheetError("%s: decode mismatch\n got  %s\n want %s" % (site["id"], decoded, site["expect"]))
        regs = {}
        found = []
        for i, d in enumerate(decoded):
            if d["op"] == "movz":
                regs[d["rd"]] = d["imm"]
            elif d["op"] == "movn":
                regs[d["rd"]] = d["value"]
            elif d["op"] == "svc":
                if d["imm"] != svc_imm:
                    raise SheetError("%s: svc #%#x is not the library convention" % (site["id"], d["imm"]))
                sel = regs.get(16)
                if sel not in nr:
                    raise SheetError("%s: unknown selector %r" % (site["id"], sel))
                found.append({"svc_at": site["base"] + 4 * i, "call": nr[sel],
                              "args": {"x%d" % r: regs[r] for r in sorted(regs) if r < 8}})
                regs[0] = regs[1] = "result"  # the kernel writes x0/x1 on every BSD return
                nxt = decoded[i + 1] if i + 1 < len(decoded) else None
                if nxt and nxt["op"] == "b.cond" and nxt["cond"] not in ("hs", "lo"):
                    raise SheetError("%s: branch after svc tests %s, not carry" % (site["id"], nxt["cond"]))
        want = [{k: a[k] for k in ("svc_at", "call", "args")} for a in site["abi"]]
        if found != want:
            raise SheetError("%s: ABI reading mismatch\n got  %s\n want %s" % (site["id"], found, want))
    return len(sites["sites"])


def check_llvm(sites):
    mc, od = shutil.which("llvm-mc"), shutil.which("llvm-objdump")
    if not (mc and od):
        raise SheetError("llvm-mc/llvm-objdump not on PATH")
    version = subprocess.run([mc, "--version"], capture_output=True, text=True).stdout
    version = re.search(r"LLVM version (\S+)", version).group(1)
    for site in sites["sites"]:
        with tempfile.TemporaryDirectory() as tmp:
            src = os.path.join(tmp, "s.s")
            obj = os.path.join(tmp, "s.o")
            with open(src, "w") as f:
                f.write("\n".join(site["source"]) + "\n")
            subprocess.run([mc, "-triple=arm64-apple-macos", "-filetype=obj", src, "-o", obj], check=True)
            out = subprocess.run([od, "-d", "--triple=arm64-apple-macos", obj],
                                 capture_output=True, text=True, check=True).stdout
        words = re.findall(r"^\s*[0-9a-f]+:\s+([0-9a-f]{8})\s+(\S+)", out, re.M)
        if [w for w, _ in words] != site["words"]:
            raise SheetError("%s: llvm-mc bytes %s != %s" % (site["id"], [w for w, _ in words], site["words"]))
        ops = [m for _, m in words]
        mine = [decode(int(w, 16)) for w in site["words"]]
        for m, d in zip(ops, mine):
            expect = {"movz": "mov", "movn": "mov"}.get(d["op"], d["op"])
            if expect == "b.cond":
                expect = "b." + d["cond"]
            if m != expect:
                raise SheetError("%s: llvm-objdump says %s, decode.py says %s" % (site["id"], m, d["op"]))
    return version


# ---------------------------------------------------------------- online anchors

def doc_text(fmt, raw):
    text = raw.decode("utf-8")
    if fmt == "html":
        text = html.unescape(re.sub(r"<[^>]+>", "", text))
    elif fmt == "json":
        parts = []

        def walk(o):
            if isinstance(o, dict):
                for k, val in o.items():
                    if k in ("text", "code") and isinstance(val, str):
                        parts.append(val)
                    else:
                        walk(val)
            elif isinstance(o, list):
                for x in o:
                    walk(x)
        walk(json.loads(text))
        text = "".join(parts)
    return " ".join(text.split())


def fetch(url):
    req = urllib.request.Request(url, headers={"User-Agent": "tirol-a02-check"})
    with urllib.request.urlopen(req, timeout=60) as r:
        return r.read()


def check_online(sheet, sources, log):
    docs = sources["sources"]
    xnu = docs["xnu"]
    cache, moved = {}, []
    for path, sha in xnu["files"].items():
        raw = fetch(xnu["raw_base"] + path)
        got = hashlib.sha256(raw).hexdigest()
        if got != sha:
            raise SheetError("xnu:%s sha256 %s != pinned %s" % (path, got, sha))
        cache["xnu:" + path] = raw.decode("utf-8")
    for name in ("apple-arm64-doc", "go-1.12-notes"):
        d = docs[name]
        raw = fetch(d["url"])
        if hashlib.sha256(raw).hexdigest() != d["sha256"]:
            moved.append(name)  # moving page: anchors still decide
        cache[name] = doc_text(d["format"], raw)
    checked = 0
    for f in sheet["facts"]:
        if f["basis"] not in ("published_source", "published_doc"):
            continue
        doc, anchor = f["source"]["doc"], f["source"]["anchor"]
        if anchor not in cache[doc] and " ".join(anchor.split()) not in cache[doc]:
            raise SheetError("%s: anchor not found in %s: %r" % (f["id"], doc, anchor))
        checked += 1
    log("online: %d xnu files match pinned sha256 at %s; %d anchors found; moved docs: %s"
        % (len(xnu["files"]), xnu["tag"], checked, moved or "none"))
    return checked


# ---------------------------------------------------------------- main

def main(argv):
    log = print
    sheet, sources = load("facts.json"), load("sources.json")
    ids, by_key = validate_sheet(sheet, sources)
    with open(os.path.join(ROOT, "docs", "contracts.md"), encoding="utf-8") as f:
        check_synthetic_anchors(sheet, f.read())
    kinds = check_vectors(sheet, ids, by_key, load("vectors.json"))
    n_sites = check_callsites(sheet, by_key, load("callsite.json"))
    counts = {}
    for f in sheet["facts"]:
        counts[f["status"]] = counts.get(f["status"], 0) + 1
    log("sheet v=%d rev %d target %s: %d facts %s" % (sheet["v"], sheet["sheet_rev"], sheet["target"]["source_revision"],
                                                   len(sheet["facts"]), counts))
    log("vectors: %d success, %d error, both profiles match the model" % (kinds["success"], kinds["error"]))
    log("call sites: %d decoded and read against the sheet" % n_sites)
    if "--llvm" in argv:
        log("llvm: LLVM %s assembles the same bytes and disassembles the same mnemonics" % check_llvm(load("callsite.json")))
    if "--online" in argv:
        check_online(sheet, sources, log)
    log("PASS")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main(sys.argv[1:]))
    except (SheetError, DecodeError) as e:
        print("FAIL:", e)
        sys.exit(1)
