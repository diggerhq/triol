# SPDX-License-Identifier: Apache-2.0
"""Audit the applied patches against original selectors and target method encodings."""
import ctypes as ct
from functools import cache
from pathlib import Path
import re
import struct
import subprocess
import sys

root, src = map(Path, sys.argv[1:])
pins = root / "research"
compat = pins / "gnustep-objc4-compat"
shim = pins / "gnustep-objc-encoding"
source = src / "libs-base/Source"
sys.path.insert(0, str(compat / "tools"))
import layer

env, flags = layer.base_cmd(str(pins / "gnustep-config"), str(src),
                            str(root / "work"), str(root / "out"))
cmd = [env.CC, *flags, *layer.layer_flags(str(compat / "include")),
       "-I", shim, "-iquote", source, "-ferror-limit=0"]
subprocess.run(["cc", "-shared", "-fPIC", shim / "encoding.c", "-o", root / "walk.so"],
               check=True)
walker = ct.CDLL(str(root / "walk.so"))
for fn in (walker.objc_skip_argspec, walker.objc_skip_typespec):
    fn.argtypes = [ct.c_char_p]
    fn.restype = ct.c_char_p


def tokens(encoding):
    rest = encoding.encode()
    parts = []
    while rest:
        tail = walker.objc_skip_typespec(rest)
        after = walker.objc_skip_argspec(rest)
        if tail is None or after is None or len(after) >= len(rest):
            raise ValueError(encoding)
        parts.append(rest[:len(rest)-len(tail)].decode())
        rest = after
    return parts


@cache
def encode(decl):
    # Use the target compiler for offsets, qualifiers and target-sized typedefs.
    probe = ("#import <Foundation/Foundation.h>\n@interface Probe @end\n"
             "@implementation Probe\n" + decl + " {}\n@end\n")
    ir = subprocess.check_output(cmd + ["-x", "objective-c", "-S", "-emit-llvm",
                                        "-o", "-", "-"], input=probe, text=True)
    value, = re.findall(r'c"([^"]+)\\00", section "__TEXT,__objc_methtype,', ir)
    return value


def declarations():
    methods = {}
    for header in ("NSData", "NSCoder", "NSDistantObject"):
        text = (source.parent / "Headers/Foundation" / (header + ".h")).read_text()
        for decl in re.findall(r"^[+-]\s*\([^;{}]+(?=;)", text, re.M):
            selector = "".join(re.findall(r"(\w+:)", decl))
            if selector:
                methods.setdefault(selector, []).append(decl)
    return methods


methods = declarations()
call = re.compile(r"\(\*(\w*[iI]mp)\)\s*\([^,]+,\s*(@selector\([\w:]+\)|\w+),")
cast = re.compile(r"\(\((([\w *]+) \(\*\)\(id, SEL, ([^()]+)\))\)(\w+)\)")
counts = {"NSArchiver.m": 73, "NSCoder.m": 8, "NSData.m": 10,
          "NSPortCoder.m": 103, "NSUnarchiver.m": 39}


def audit(name, original, fixed):
    lines = fixed.split("\n")
    restored = cast.sub(r"(*\4)", fixed)
    # Nil tags take one byte. The upstream trailing zero is a tag bit.
    expected_source = original.replace("_GSC_ID | _GSC_XREF, _GSC_X_0",
                                       "_GSC_ID | _GSC_XREF | _GSC_X_0")
    if restored != expected_source:
        raise ValueError(f"{name}: edits beyond fixed IMP prototypes")
    rows = []
    diagnostics = []
    for m in call.finditer(original):
        imp, sel = m.groups()
        if imp in ("_dTagImp", "tagImp"):  # already typed function pointers
            continue
        n = original.count("\n", 0, m.start()) + 1
        # Clang points at the argument list, which can start on the next line.
        opening = original.index("(", m.start() + 1)
        diagnostics.append(str(original.count("\n", 0, opening) + 1))
        if sel.startswith("@selector("):
            sel = sel[10:-1]
        else:
            assignments = re.findall(r"\b" + sel + r"\s*=\s*@selector\(([\w:]+)\)",
                                     original[:m.start()])
            sel = assignments[-1]
        where = f"{name}:{n} {sel}"
        match = cast.search(lines[n-1])
        if not match or match[4] != imp:
            raise ValueError(where)
        proto, result, args, _ = match.groups()
        decl, = methods[sel]
        expected = encode(decl)
        params = args.split(", ")
        synthetic = decl[0] + " (" + result + ") " + " ".join(
            f"arg{i}: ({t})v{i}" for i, t in enumerate(params))
        actual = encode(synthetic)
        if tokens(actual) != tokens(expected) or actual != expected:
            raise ValueError(f"{where} — {proto} encodes {actual}, expected {expected}")
        # Object encodings erase protocol/class names. Also compare the spelling
        # of these pinned declarations, ignoring whitespace and nullability.
        types = re.findall(r"\(([^()]+)\)", decl)
        normalize = lambda t: "".join(t.replace("_Nullable", "").split())
        if list(map(normalize, types)) != list(map(normalize, [result, *params])):
            raise ValueError(f"{where} — {proto} disagrees with {decl}")
        rows.append((name, str(n), imp, sel, proto, expected))
    if len(rows) != counts[name]:
        raise ValueError((name, len(rows)))
    return rows, diagnostics


def build(name, body, variant):
    path = root / variant / name
    path.parent.mkdir(exist_ok=True)
    path.write_text(body)
    obj = path.with_suffix(".o")
    r = subprocess.run(cmd + ["-c", path, "-o", obj], text=True, capture_output=True)
    path.with_suffix(".log").write_text(r.stderr)
    if variant == "archive":
        if r.returncode or struct.unpack("<4I", obj.read_bytes()[:16]) != layer.MH:
            raise ValueError(r.stderr[:1500] or str(obj))
        print("PASS", name, counts[name], "thin arm64 MH_OBJECT")
    return r


rows = []
for name in counts:
    original = (source / name).read_text()
    patch = Path("patches", name + ".patch").read_text()
    if layer.parse_patch(patch)[:2] != ("a/Source/" + name, "b/Source/" + name):
        raise ValueError(name)
    fixed = layer.apply_patch(patch, original)
    sites, diagnostics = audit(name, original, fixed)
    rows.extend(sites)
    # The diagnostics must cover exactly the lines in the audit.
    before = build(name, original, "uncast")
    errors = [s for s in before.stderr.splitlines() if "error:" in s]
    locations = [re.search(r":(\d+):\d+: error: too many arguments to function call, expected 0", s)
                 for s in errors]
    if before.returncode != 1 or [m[1] if m else None for m in locations] != diagnostics:
        raise ValueError((name, len(errors), errors[:2]))
    build(name, fixed, "archive")
    if name == "NSArchiver.m":
        _, line, imp, sel, proto, _ = sites[0]
        wrong = layer.apply_patch(patch.replace(proto, proto.replace("void", "int", 1), 1),
                                  original)
        try:
            audit(name, original, wrong)
        except ValueError as e:
            if not str(e).startswith(f"{name}:{line} {sel} —") or "encodes" not in str(e):
                raise
            print("REJECT", e)
        else:
            raise ValueError("wrong return passed")
        reverted = fixed.replace(f"(({proto}){imp})", f"(*{imp})", 1)
        r = build(name, reverted, "removed")
        error, = [s for s in r.stderr.splitlines() if "error:" in s]
        if r.returncode != 1 or not re.search(
                rf"{name}:{line}:\d+: error: too many arguments to function call, expected 0", error):
            raise ValueError(error)
        print("REJECT", error.split("/")[-1])

report = "source\tline\timp\tselector\tcast\tencoding\n" + "".join(
    "\t".join(row) + "\n" for row in rows)
(root / "archive.tsv").write_text(report)
if len(rows) != 233 or report != Path("audit.tsv").read_text():
    raise ValueError("audit mismatch")
print("PASS 233 casts", len({row[3] for row in rows}), "selectors")
