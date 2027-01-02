"""Extend an existing pinned build in its own scratch subdirectory."""
import argparse
import hashlib
import os
from pathlib import Path
import re
import subprocess as sp
import sys

here = Path(__file__).resolve().parent
parser = argparse.ArgumentParser()
parser.add_argument("work", type=Path)
parser.add_argument("indium", type=Path)
parser.add_argument("-j", type=int, choices=(1, 2, 3), default=2)
parser.add_argument("--pass-frontier", action="store_true")
args = parser.parse_args()
root = args.work.resolve()
out = root/"air"
out.mkdir(exist_ok=True)
build = root/"build"


def output(*cmd):
    return sp.check_output(cmd, text=True).strip()


def require(ok, why):
    if not ok:
        raise SystemExit(why)


def write(name, symbols):
    path = out/name
    path.write_text("".join(s+"\n" for s in sorted(symbols)))
    return path


header = (args.indium/"private-include/iridium/dynamic-llvm.hpp").read_bytes()
require(hashlib.sha256(header).hexdigest() ==
        "b95fc9e91f264095d0bb2d95155c8f5d6d8a063b5c83e9642566098611fc3223",
        "expected Indium 27ca5c6c dynamic-llvm.hpp")
desired = {"_"+s for s in re.findall(r"_macro\((LLVM\w+)\)", header.decode())}
desired.add("_LLVMGetVersion")
base = desired.intersection(output("llvm-nm", "-gjU", root/"reader.a").splitlines())
layout = {"_LLVMGetModuleDataLayout", "_LLVMOffsetOfElement", "_LLVMABISizeOfType"}
passes = {"_LLVMCreatePassBuilderOptions", "_LLVMDisposePassBuilderOptions", "_LLVMRunPasses"}
require(len(desired) == 195 and desired-base == layout | passes | {
    "_LLVMLinkModules2", "_LLVMWriteBitcodeToMemoryBuffer"}, "unexpected API coverage")
write("exports.txt", desired-passes)

objects = (here/"objects.txt").read_text().splitlines()
frontier = ["lib/Passes/CMakeFiles/LLVMPasses.dir/"+s+".cpp.o"
            for s in ("PassBuilderBindings", "PassBuilder")]
sp.run(["ninja", "-C", build, "-j", str(args.j), *objects,
        *(frontier if args.pass_frontier else [])], check=True)
archive = out/"new.a"
require(not archive.exists(), "use a fresh scratch tree after an interrupted archive build")
sp.run(["llvm-ar", "rcsD", archive, *objects], cwd=build, check=True)
archive.replace(out/"extra.a")

require(output("llvm-config", "--version") == "21.1.8", "require LLVM 21.1.8")
lib = output("llvm-config", "--libdir")
flags = ["-Wall", "-Wextra", "-Werror", "-I", root, here/"probe.c"]
for extra in ([], ["-DWITH_PASSES"]):
    sp.run(["clang", *flags, *extra, "-I", output("llvm-config", "--includedir"),
            f"-L{lib}", f"-Wl,-rpath,{lib}", "-lLLVM", "-o", out/"native"], check=True)
    require(sp.run([out/"native"]).returncode == 37, f"native failure {extra}")
    print("native exit 37", extra)
cc = os.getenv("CC", "clang")
resource = os.getenv("RESOURCE_DIR") or output(cc, "-print-resource-dir")
sp.run([cc, "--target=arm64-apple-macos14", "-isysroot", root/"sysroot",
        f"-resource-dir={resource}", "-Oz", "-ffreestanding", "-fno-stack-protector",
        "-I", build/"include", "-I", root/"src/llvm/include", *flags,
        "-c", "-o", out/"probe.o"], check=True)


def measure(label, wanted, extra, unresolved=False):
    exports = write(label+".txt", wanted)
    common = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
              "-adhoc_codesign", "-no_uuid", "-Z", "-ignore_auto_link", "--error-limit=0",
              "-no_fixup_chains", "-dylib", "-install_name", "/usr/lib/libLLVM-21.dylib",
              "-compatibility_version", "1", "-current_version", "21.1.8", "-dead_strip",
              "-x", "-exported_symbols_list", exports]
    for symbol in sorted(wanted):
        common.extend(["-u", symbol])
    common.extend([root/"reader.a", *extra])
    bad = sp.run([*common, "-undefined", "error", "-o", out/"absent"],
                 text=True, stderr=sp.PIPE)
    (out/(label+".log")).write_text(bad.stderr)
    missing = set(re.findall(r"error: undefined symbol: (\S+)", bad.stderr))
    require(bad.returncode and missing and bad.stderr.count("error:") == len(missing),
            "unexpected linker result")
    write(label+".missing", missing)
    if unresolved:
        require(len(missing) == 958, "pass frontier changed")
        print(label, len(missing), "unresolved, no image produced")
        return
    expected = set((here.parent/"undefined.txt").read_text().splitlines()) | {"_strdup"}
    require(missing == expected, f"unexpected {label} imports")
    path = out/(label+".sizing-only.dylib")
    sp.run([*common, "-undefined", "dynamic_lookup", "-o", path], check=True)
    trie = output("llvm-objdump", "--macho", "--exports-trie", path)
    require(set(re.findall(r"^0x\w+\s+(\S+)$", trie, re.M)) == wanted, "export drift")
    headers = output("llvm-objdump", "--macho", "--private-headers", path)
    sizes = re.findall(r"sectname __mod_init_func\s+segname \S+\s+addr \S+\s+size (0x\w+)", headers)
    require([int(x, 16) for x in sizes] == [21*8], "initializer drift")
    print(label, len(wanted), "exports", path.stat().st_size, "bytes", len(missing), "imports", 21, "inits")
    return path.stat().st_size


before = measure("core", base, [])
after = measure("target", base | layout, [build/"lib/Target/CMakeFiles/LLVMTarget.dir/Target.cpp.o"])
require(after-before == 192, "unexpected Target.cpp delta")
if args.pass_frontier:
    measure("passes", desired, [out/"extra.a", *(build/f for f in frontier)], unresolved=True)
sp.run([sys.executable, "-IB", here.parent/"link.py", root, "--air", "--measure"], check=True)
