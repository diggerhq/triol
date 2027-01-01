"""Host-side link evidence. A failed link only counts with the exact expected diagnostics."""
from pathlib import Path
import hashlib
import json
import re
import shutil
import subprocess
import sys
import tempfile

from owners import inventory, images


def require(condition, detail):
    if not condition:
        sys.exit(str(detail))


def compare(actual, expected):
    if actual != expected:
        delta = sorted(set(actual) ^ set(expected))
        raise ValueError("owners.tsv mismatch: " + (" | ".join(delta[:4]) or "duplicate/order"))


def link(directory, minimal):
    cmd = [sys.executable, directory / ("relink.py" if minimal else "replay.py"), swift]
    if minimal:
        cmd.append("--minimal")
    result = subprocess.run(cmd, text=True, capture_output=True)
    errors = [line for line in result.stderr.splitlines() if "error:" in line]
    prefix = "ld64.lld: error: undefined symbol: "
    require(result.returncode == 1 and result.stdout.count("Linking ") == 2
            and errors and all(line.startswith((prefix, "clang++: error: linker command failed"))
                               for line in errors), result.stdout + result.stderr)
    # The clang driver enables demangling, removing the Mach-O prefix.
    return {("_" if minimal else "") + line[len(prefix):]
            for line in errors if line.startswith(prefix)}


def with_math(directory, names):
    """Separate augmented control. Keep the original Swift object unmodified."""
    probe = directory / "math.o"
    asm = ".data\n" + "".join(f".quad {name}\n" for name in sorted(names))
    subprocess.run(["clang", "-target", "arm64-apple-macos14", "-x", "assembler",
                    "-c", "-", "-o", probe], input=asm, text=True, check=True)
    result = subprocess.run(["ld64.lld", "-arch", "arm64", "-platform_version", "macos",
                             "27", "27", "-Z", "-dylib", "--error-limit=0", "-L" + str(directory),
                             obj, probe, "-lSystem", "-lc++", "-lobjc", "-o", directory / "test.dylib"],
                            text=True, capture_output=True)
    errors = [line for line in result.stderr.splitlines() if "error:" in line]
    prefix = "ld64.lld: error: undefined symbol: "
    require(result.returncode == 1 and all(e.startswith(prefix) for e in errors), result.stderr)
    return {e[len(prefix):] for e in errors}


def umbrella(directory, libraries):
    out = directory / "umbrella.dylib"
    args = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
            "-dylib", "-install_name", "/usr/lib/libSystem.B.dylib", "-compatibility_version",
            "1", "-current_version", "1", build / "system.o", "-o", out]
    for path in libraries:
        image = Path(path)
        args.extend(["-reexport_library", build / images[image.stem] / image.name])
    subprocess.run(args, check=True)
    commands = subprocess.check_output(["llvm-otool", "-l", out], text=True)
    require(re.findall(r"cmd LC_REEXPORT_DYLIB\s+cmdsize \d+\s+name (\S+)", commands)
            == libraries, "LC_REEXPORT_DYLIB mismatch")
    stub = directory / "libSystem.B.tbd"
    subprocess.run([tbd / "generate.py", out, stub], check=True)
    return stub.read_bytes()


root, swift = map(lambda p: Path(p).resolve(), sys.argv[1:])
build = root / "build"
tbd = root / "runtime/tbd"
vectors = json.loads((tbd / "vectors.json").read_text())
rows = list(inventory(root))
for name, digest in vectors["image_sha256"].items():
    image = build / images[Path(name).stem] / name
    require(hashlib.sha256(image.read_bytes()).hexdigest() == digest, "pin mismatch: " + name)
try:
    compare(Path("owners.tsv").read_text().splitlines(), rows)
except ValueError as error:
    sys.exit(str(error))
bad = [r.replace("\t-\t", "\tlibsystem_m\t", 1) if r.startswith("_getline\t") else r for r in rows]
try:
    compare(bad, rows)
except ValueError as error:
    require("_getline" in str(error), error)
    print("PASS false libsystem_m export rejected by name: _getline")
else:
    sys.exit("accepted false export")
data = {r[0]: r for r in (line.split("\t") for line in rows[1:])}
print("PASS", len(data), "names,", sum(r[5] != "-" for r in data.values()), "exported, 9 pinned images")
libraries = Path("reexports.txt").read_text().splitlines()
replay = set(vectors["missing_in_replay"])
minimal = set("___stderrp ___stdinp ___stdoutp _flockfile _funlockfile _getline _putc _strlen "
              "_strtold_l _pthread_get_stackaddr_np _pthread_get_stacksize_np _pthread_self".split())
obj = swift / "work/build-core/stubs/CMakeFiles/swiftStdlibStubs.dir/Stubs.cpp.o"
imports = set(subprocess.check_output(["llvm-nm", "-uj", obj], text=True).splitlines())
require(minimal <= imports, imports)
math = {n for n in replay if "libsystem_m" in data[n][5].split(",")}
require(len(math) == 18 and not math & imports, "unexpected math imports")
with tempfile.TemporaryDirectory() as temp:
    directory = shutil.copytree(tbd, Path(temp) / "test", symlinks=True)
    require(link(directory, True) == minimal and link(directory, False) == replay, "baseline drift")
    for drop in (None, "libsystem_m", "libsystem_pthread"):
        active = [p for p in libraries if Path(p).stem != drop]
        stub = umbrella(directory, active)
        if drop is None:
            require(stub == Path("reexports.tbd").read_bytes(), "TBD drift")
        resolved = {n for n in replay if set(data[n][5].split(",")) & {Path(p).stem for p in active}}
        small, full = link(directory, True), link(directory, False)
        require(small == minimal - resolved, small ^ (minimal - resolved))
        require(full == replay - resolved, full ^ (replay - resolved))
        print("drop", drop, "minimal 12 ->", len(small), "replay 94 ->", len(full))
        if drop != "libsystem_pthread":
            augmented = with_math(directory, math)
            require(augmented == (small | math if drop else small), augmented)
            print("Stubs.cpp.o plus 18 math references:", len(augmented), "undefined")
        if drop is None:
            require(len(small) == 9 and len(full) == 61, "unexpected link counts")
            remaining, missing = small, full
            for lib in sorted({data[n][2] for n in small}):
                print(lib, *sorted(n for n in small if data[n][2] == lib))
        elif drop == "libsystem_m":
            require(len(full - missing) == 18 and not (imports & (full - missing))
                    and small == remaining, "math control failed")
            print("math restored in replay:", *sorted(full - missing))
        else:
            require(small == minimal, "pthread control failed")
