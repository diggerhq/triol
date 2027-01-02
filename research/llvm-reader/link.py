"""Measure the retained Darwin reader or strictly link it to real guest inputs."""
import argparse
import hashlib
from pathlib import Path
import re
import struct
import subprocess as sp

here = Path(__file__).resolve().parent
parser = argparse.ArgumentParser()
parser.add_argument("work", type=Path)
parser.add_argument("--air", action="store_true", help="use isolated 192-export AIR experiment")
mode = parser.add_mutually_exclusive_group(required=True)
mode.add_argument("--measure", action="store_true")
mode.add_argument("--sdk", type=Path)
mode.add_argument("--test-imports", action="store_true")
args = parser.parse_args()
work = args.work.resolve()
if args.air:
    work = work/"air"
out = work/("sizing-only" if args.measure else "strict")
out.mkdir(exist_ok=True)
install = "/usr/lib/libLLVM-21.dylib"
export_file = (work if args.air else here)/"exports.txt"
exports = export_file.read_text().splitlines()
client_names = (here/"air/client.txt").read_text().splitlines() if args.air else exports
constructors = (here/"constructors.txt").read_text().splitlines()
imports = (here/"undefined.txt").read_text().splitlines()
if args.air:
    imports = sorted(imports + (here/"air/extra-imports.txt").read_text().splitlines())
    constructors += (here/"air/extra-inits.txt").read_text().splitlines()
    if hashlib.sha256(export_file.read_bytes()).hexdigest() != "b5c61845515441f8fa3262a73a8152a40ebf7713254550fe21d7cdde1d6afebd":
        raise SystemExit("AIR export list changed")
common = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
          "-adhoc_codesign", "-no_uuid", "-Z", "-ignore_auto_link", "--error-limit=0"]
client = common + ["-fixup_chains", "-undefined", "error", work/"probe.o"]
provider = common + ["-no_fixup_chains", "-dylib", "-install_name", install,
                     "-compatibility_version", "1", "-current_version", "21.1.8",
                     "-dead_strip", "-x", "-exported_symbols_list", export_file]
for name in exports:
    provider.extend(["-u", name])
if args.air:
    provider.extend([work.parent/"reader.a", work/"extra.a"])
else:
    provider.append(work/"reader.a")


def check(ok, why):
    if not ok:
        raise SystemExit(why)


def dump(path, flag):
    return sp.check_output(["llvm-objdump", "--macho", flag, path], text=True)


def headers(path, expected):
    with path.open("rb") as f:
        check(f.read(8) == bytes.fromhex("cffaedfe0c000001"), f"expected thin arm64 {path}")
    text = dump(path, "--private-headers")
    check("cmd LC_CODE_SIGNATURE" in text, f"missing signature command {path}")
    check("initprot rwx" not in text, f"writable executable segment {path}")
    match = re.search(r"cmd LC_ID_DYLIB\s+cmdsize \d+\s+name (\S+)", text)
    check(match and match[1] == expected, f"wrong install name {path}")
    return text


def run(cmd, label, expected=None):
    result = sp.run(cmd, text=True, stdout=sp.PIPE, stderr=sp.STDOUT)
    log = result.stdout
    (out/(label+".log")).write_text(log)
    names = sorted(set(re.findall(r"error: undefined symbol: (\S+)", log)))
    (out/(label+".txt")).write_text("".join(n+"\n" for n in names))
    if expected is None:
        check(result.returncode == 0, f"{label} failed, {len(names)} undefined, see {out}/{label}.log")
    else:
        errors = [s for s in log.splitlines() if "error:" in s]
        check(result.returncode != 0 and names == expected and len(errors) == len(names),
              f"unexpected omission result {out}/{label}.log")
        print(label, len(names), "exact undefined symbols")


def validate_imports(names, bindings, strict):
    # LLD emits a GOT bind in both modes, but only strict nm lists it.
    # It must never become an allowed extra in the object omission report.
    binder = "dyld_stub_binder"
    expected = sorted(imports + [binder]) if strict else imports
    check(names == expected, "unexpected provider imports")
    rows = [line.split() for line in bindings.splitlines() if binder in line.split()]
    owner = "libSystem" if strict else "flat-namespace"
    check(len(rows) == 1 and len(rows[0]) == 7 and rows[0][1] == "__got" and
          rows[0][3:] == ["pointer", "0", owner, binder],
          f"expected exactly one {owner} GOT binding for {binder}")


if args.test_imports:
    strict_names = sorted(imports + ["dyld_stub_binder"])
    got = "__DATA_CONST __got 0x001C0030 pointer 0 libSystem dyld_stub_binder"
    flat = got.replace("libSystem", "flat-namespace")
    validate_imports(imports, flat, False)
    validate_imports(strict_names, got, True)
    for case in [(strict_names, flat, False), (imports, got, True),
                 (strict_names, flat, True), (imports, got, False),
                 (strict_names, "", True), (strict_names, got+"\n"+got, True),
                 (strict_names, got.replace("libSystem", "libc++"), True),
                 (strict_names, got.replace("__got", "__data"), True),
                 (sorted(strict_names + ["_extra"]), got, True)]:
        try:
            validate_imports(*case)
        except SystemExit:
            continue
        raise SystemExit(f"accepted invalid import case {case[1:]}")
    print("PASS sizing and strict imports, nine negative controls")
    raise SystemExit(0)


if not args.air:
    check((work/"exports.txt").read_bytes() == (here/"exports.txt").read_bytes(), "client changed")
run(client + ["-o", out/"absent-client"], "omit-reader", client_names)
run(provider + ["-undefined", "error", "-o", out/"absent-provider"], "omit-sdk", imports)
image = out/Path(install).name
if args.measure:
    # Only this diagnostic permits flat imports. Never supply it to the guest.
    inputs = ["-undefined", "dynamic_lookup"]
else:
    sdk = args.sdk.resolve()
    check(sdk.is_dir() and not any(sdk.rglob("*.tbd")), "require a dylib-only guest tree without text stubs")
    inputs = ["-undefined", "error", "-syslibroot", sdk]
    for name in ("libc++.1.dylib", "libc++abi.dylib", "libSystem.B.dylib"):
        path = sdk/"usr/lib"/name
        check(path.resolve().is_relative_to(sdk), f"outside SDK {path}")
        headers(path, "/usr/lib/"+name)
        inputs.append(path)
run(provider + inputs + ["-map", out/"link.map", "-o", image], "provider")
text = headers(image, install)
direct = sorted(re.findall(r"^0x[0-9A-Fa-f]+\s+(\S+)$", dump(image, "--exports-trie"), re.M))
check(direct == exports, "unexpected direct exports")
names = sorted(sp.check_output(["llvm-nm", "-ju", image], text=True).splitlines())
bindings = dump(image, "--bind")
(out/"bindings.txt").write_text(bindings)
validate_imports(names, bindings, strict=not args.measure)
check("__init_offsets" not in text, "unsupported initializer format")
sizes = [int(x, 16) for x in re.findall(r"\bvmsize (0x\w+)", text)]
# Classic rebases retain the unslid pointers in the file. Resolve each to
# its original constructor using LLD's map even when local symbols are stripped.
symbols = {int(addr, 16): name for addr, name in re.findall(
    r"^(0x\w+)\s+0x\w+\s+\[ *\d+\] (__GLOBAL__sub_I_\S+)$",
    (out/"link.map").read_text(), re.M)}
rows = []
data = image.read_bytes()
for size, offset in re.findall(
        r"sectname __mod_init_func\s+segname \S+\s+addr \S+\s+size (0x\w+)\s+offset (\d+)", text):
    size, offset = int(size, 16), int(offset)
    check(size % 8 == 0 and offset + size <= len(data), "bad initializer section")
    for (address,) in struct.iter_unpack("<Q", data[offset:offset+size]):
        check(address in symbols, f"unidentified initializer {address:#x}")
        rows.append(f"{address:#x} {symbols[address]}\n")
inits = len(rows)
sources = [row.strip().split("__GLOBAL__sub_I_")[1] for row in rows]
(out/"initializers.txt").write_text("".join(rows))
check(sources == constructors, "initializer order changed")
check(inits == (28 if args.air else 21) and len(sizes) == 4, "unexpected initializer or segment layout")
run(client + [image, "-o", out/"probe"], "client")
print(out.name, "bytes", image.stat().st_size, "VM", sum(sizes),
      "pages", sum((s+16383)//16384 for s in sizes), "initializers", inits,
      "direct", len(direct), "imports", len(names))
print(hashlib.sha256(image.read_bytes()).hexdigest(), image)
print(dump(image, "--dylibs-used"))
if args.measure:
    unstripped = out/"without-dead-strip.dylib"
    run([flag for flag in provider if flag != "-dead_strip"] + inputs + ["-o", unstripped],
        "without-dead-strip")
    before = headers(unstripped, install)
    init_bytes = sum(int(x, 16) for x in re.findall(
        r"sectname __mod_init_func\s+segname \S+\s+addr \S+\s+size (0x\w+)", before))
    print("without dead stripping", unstripped.stat().st_size, "bytes", init_bytes//8, "initializers")
    check(init_bytes == inits*8, "dead stripping changed initializer count")
