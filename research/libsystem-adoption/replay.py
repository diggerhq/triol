"""L15-4-1-1. Host-only arm64 link experiment, Apache-2.0."""
import hashlib
import json
from pathlib import Path
import re
import runpy
import subprocess
import sys

root = Path(sys.argv[1])
runtime = root / "runtime"
tbd = runtime / "tbd"
owners = root / "research/libsystem-owners"
swift = runtime / "swift"
system = "/usr/lib/libSystem.B.dylib"


def require(ok, detail):
    if not ok:
        raise SystemExit(str(detail))


def run(*cmd):
    return subprocess.check_output(cmd, text=True)


def exports(path):
    lines = run("llvm-nm", "-gjU", path).splitlines()
    # TAPI image headings and ld version directives aren't callable exports.
    return {s for s in lines if s and not s.endswith(":") and not s.startswith("$ld$")}


def conflicts(direct, protected, providers):
    yield "name\tdirect\tprovider\trecommendation\tprofile"
    for name in sorted(direct | protected):
        for lib, names in providers.items():
            if name in names:
                profile = "both" if name in direct & protected else (
                    "protected" if name in protected else "standard")
                yield "\t".join((name, system, lib, lib, profile))


def validate(rows, expected):
    if rows != expected:
        raise ValueError("conflicts.tsv mismatch: " +
                         (" | ".join(sorted(set(rows) ^ set(expected))) or "order/duplicate"))


def umbrella(libs, hidden, objects):
    image = root / "umbrella.dylib"
    cmd = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
           "-dylib", "-install_name", system, "-compatibility_version", "1",
           "-current_version", "1", "-o", image, *objects]
    for name in sorted(hidden):
        cmd.extend(["-unexported_symbol", name])
    for lib in libs:
        cmd.extend(["-reexport_library", interface(lib)])
    run(*cmd)
    commands = run("llvm-otool", "-l", image)
    require(re.findall(r"cmd LC_REEXPORT_DYLIB\s+cmdsize \d+\s+name (\S+)", commands)
            == libs, commands)
    run(tbd / "generate.py", image, stub)
    return exports(image)


def probe(hidden):
    """A consumer linking only -lSystem must still see each reassigned name."""
    source = root / "duplicates.s"
    source.write_text(".data\n" + "".join(f".quad {name}\n" for name in sorted(hidden)))
    run("clang", "-target", "arm64-apple-macos14", "-c", source, "-o", root / "probe.o")
    run("ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
        "-Z", "-dylib", "-L" + str(tbd), root / "probe.o", "-lSystem",
        "-o", root / "probe.dylib")
    print("PASS via -lSystem", *sorted(hidden))


def link(minimal):
    cmd = [sys.executable, tbd / ("relink.py" if minimal else "replay.py"), swift]
    if minimal:
        cmd.append("--minimal")
    p = subprocess.run(cmd, text=True, capture_output=True)
    prefix = "ld64.lld: error: undefined symbol: "
    errors = [line for line in p.stderr.splitlines() if "error:" in line]
    require(p.returncode == 1 and p.stdout.count("Linking ") == 2 and errors
            and all(e.startswith((prefix, "clang++: error: linker command failed"))
                    for e in errors), p.stdout + p.stderr)
    return {("_" if minimal else "") + e[len(prefix):] for e in errors if e.startswith(prefix)}


def measure(label, resolved):
    actual = link(True), link(False)
    for names, original in zip(actual, baseline):
        require(names == original - resolved, (label, names ^ (original - resolved)))
    print(label, "minimal", len(actual[0]), "replay", len(actual[1]))
    return actual


def interface(lib):
    return tbd / (Path(lib).stem + ".tbd")


stub = interface(system)
obj = root / "system.o"
base = root / "libSystem.B.dylib"
runpy.run_path(str(runtime / "libsystem/tools/run.py"))["link_lib"](
    str(runtime / "libsystem/src/libsystem.S"), str(base), str(obj))
run("llvm-readtapi", "--compare", stub, base)
direct = exports(base)
protected_dir = root / "protected"
run("sh", runtime / "libsystem/build-protected.sh", protected_dir)
protected = exports(protected_dir / base.name)
pthread = runpy.run_path(str(runtime / "libpthread/tools/run.py"))["build"](str(root / "l06"), None)
run("llvm-readtapi", "--compare", tbd / "libsystem_pthread.tbd", pthread)
platform, _ = runpy.run_path(str(runtime / "libplatform/tools/check.py"))["build_macho"](
    str(root / "platform"), str(tbd / "libsystem_kernel.tbd"))
run(tbd / "generate.py", platform, tbd / "libsystem_platform.tbd")

five = (owners / "reexports.txt").read_text().splitlines()
libs = five + ["/usr/lib/system/libsystem_platform.dylib"]
providers = {lib: exports(interface(lib)) for lib in libs}
# Preserve order and encode the same MIG identifier as #342 for A11.
proposal = json.dumps({"v": 0, "libraries": {k: sorted(v) for k, v in providers.items()}},
                      indent=2).replace("shared_cache_image_info", r"shared_cache\u005fimage_info") + "\n"
rows = list(conflicts(direct, protected, providers))
if sys.argv[2:] == ["--record"]:
    Path("reexports.json").write_text(proposal)
    Path("conflicts.tsv").write_text("\n".join(rows) + "\n")
require(Path("reexports.json").read_text() == proposal, "reexports.json drift")
saved = Path("conflicts.tsv").read_text().splitlines()
validate(saved, rows)
fake = "_fabricated_conflict"
try:
    validate(saved + [saved[1].replace(saved[1].split("\t")[0], fake, 1)], rows)
except ValueError as error:
    require(fake in str(error), error)
    print("PASS rejected", fake)
else:
    sys.exit("accepted fabricated conflict")

minimal = set("___stderrp ___stdinp ___stdoutp _flockfile _funlockfile _getline _putc _strlen "
              "_strtold_l _pthread_get_stackaddr_np _pthread_get_stacksize_np _pthread_self".split())
baseline = minimal, set(json.loads((tbd / "vectors.json").read_text())["missing_in_replay"])
print("Stubs.cpp.o sha256", hashlib.sha256((swift / "work/build-core/stubs/CMakeFiles/"
      "swiftStdlibStubs.dir/Stubs.cpp.o").read_bytes()).hexdigest())
measure("#342", set())
require(umbrella(five, set(), [obj]) == direct and
        stub.read_bytes() == (owners / "reexports.tbd").read_bytes(), "#379 umbrella drift")
prior = measure("#379", set().union(*(providers[k] for k in five)))
require(tuple(map(len, prior)) == (9, 61), "predecessor counts changed")

all_names = set().union(*providers.values())
for profile, names, objects in [("standard", direct, [obj]),
                                ("protected", protected, sorted(protected_dir.glob("*.o")))]:
    hidden = names & all_names
    require(umbrella(libs, hidden, objects) == names - hidden, "direct export drift")
    probe(hidden)
    result = measure(profile, all_names | names)
    for label, remaining in zip(("minimal", "replay"), result):
        print(label, *sorted(remaining))
    if profile == "standard":
        adopted = result

require(umbrella(five, direct & all_names, [obj]) == direct - all_names, "drop drift")
drop = measure("drop platform", set().union(*(providers[k] for k in five)))
delta = set("_bzero _memchr _memcmp _memcpy _memmove _memset".split())
require(drop == prior and drop[0] == adopted[0] and drop[1] == adopted[1] | delta
        and not delta & adopted[1], "platform control failed")
print("PASS restored", *sorted(delta))
