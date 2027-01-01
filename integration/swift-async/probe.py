"""Host fixture and Darwin arm64 link controls. Never grade these as guest runs."""
import hashlib
import json
from pathlib import Path
import runpy
import shutil
import subprocess as sp
import sys

stage = Path(sys.argv[1])
vector = json.loads(Path("vector.json").read_text())
(stage / "vector.json").write_text(json.dumps(vector))
spi = vector["spi"]
pins = vector["pins"]
root = Path.cwd().parents[1]


def require(ok, message):
    if not ok:
        sys.exit(message)


def run(*args, **kw):
    return sp.run(args, check=True, **kw)


for pr, sha in pins.items():
    if sp.run(["git", "cat-file", "-e", sha + "^{commit}"], stderr=sp.DEVNULL).returncode:
        run("git", "fetch", "--depth=1", "origin", sha)


def unpack(pr, path):
    data = sp.check_output(["git", "-C", root, "archive", pins[pr], path])
    run("tar", "-xC", stage, input=data)
    return stage / path


# Run both variants through the same bounded harness. Require evidence
# that the child reached suspension before accepting the timeout control.
if shutil.which("swiftc") is None:
    print("SKIP host async and timeout controls: swiftc absent. Running arm64 checks.")
else:
    run("swiftc", "--version")
    for never in (False, True):
        exe = stage / ("never" if never else "positive")
        flags = ["-DNEVER"] if never else []
        run("swiftc", "-parse-as-library", "-module-cache-path", stage / "modules",
            *flags, "Async.swift", "-o", exe)
        try:
            result = sp.run(["stdbuf", "-o0", exe], capture_output=True, timeout=3)
        except sp.TimeoutExpired as exc:
            require(never and exc.stdout == vector["never"].encode() and not exc.stderr,
                    f"unexpected timeout: {exc.stdout!r} {exc.stderr!r}")
            print("HOST never: TIMEOUT after waiting (killed)")
        else:
            require(not never and result.returncode == vector["exit"] and not result.stderr
                    and result.stdout == vector["stdout"].encode(), str(result))
            print("HOST positive:", result.stdout, result.returncode)

dispatch = unpack("388", "runtime/dispatch")
overlay = unpack("268", "runtime/swift-overlays")
concurrency = unpack("358", "runtime/swift-concurrency")
tools = runpy.run_path(str(dispatch / "tools/run.py"))
lib, exports, _, _ = tools["build_dylib"](str(stage))
require(exports == sorted(json.loads((dispatch / "vectors/interfaces.json").read_text())["exports"])
        and spi in exports, "unexpected dispatch exports")
base = json.loads(sp.check_output(["git", "show",
    pins["235"] + ":runtime/dispatch/vectors/interfaces.json"]))
require(spi not in base["exports"], "R02 baseline already has the SPI")

cc = ["clang", *tools["RES"], "-target", "arm64-apple-macos14", "-ffreestanding", "-O2",
      "-I", dispatch / "include", "-c"]
run(*cc, overlay / "executor.c", "-o", stage / "executor.o")
imports = sp.check_output(["llvm-nm", "-u", stage / "executor.o"]).decode().split()
require(spi not in imports and "_dispatch_async_f" in imports, "review L16 executor")
print("L16 executor.o imports dispatch_async_f only for job submission")

# A strict consumer isolates the ABI from Swift's fallback selection.
run(*cc, "-x", "c", "-", "-o", stage / "job.o", input=b"""
#include <dispatch/dispatch.h>
void submit(dispatch_queue_t q, void *job, dispatch_qos_class_t qos) {
    dispatch_async_swift_job(q, job, qos);
}
""")
ld = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
      "-dylib", "-fixup_chains"]
link = [*ld, stage / "job.o", "-o", stage / "consumer.dylib"]
run(*link, lib)
print("ARM64 strict SPI link against #388 succeeded")
keep = stage / "keep"
keep.write_text("".join(name + "\n" for name in exports if name != spi))
mutant = stage / "missing.dylib"
run(*ld, "-undefined", "dynamic_lookup", "-exported_symbols_list", keep,
    *sorted(stage.glob("macho-*.o")), "-o", mutant)
remaining = sp.check_output(["llvm-nm", "-gUj", mutant], text=True).splitlines()
require(sorted(remaining) == sorted(set(exports) - {spi}), "unexpected mutant exports")
bad = sp.run([*link, mutant], capture_output=True, text=True)
require(bad.returncode != 0 and "undefined symbol: " + spi in bad.stderr, bad.stderr)
print(bad.stderr.strip())

# Inspect Swift as data. Apply the exact VFS transformation used by #358.
pins15 = unpack("270", "runtime/swift/pins.tsv")
rev, = [row.split()[-1] for row in pins15.read_text().splitlines() if row.startswith("swift\t")]
name = "DispatchGlobalExecutor.cpp"
source = stage / name
run("curl", "-fsSL", "--max-time", "60", "-o", source,
    f"https://raw.githubusercontent.com/swiftlang/swift/{rev}/stdlib/public/Concurrency/{name}")
require(hashlib.sha256(source.read_bytes()).hexdigest() ==
        "a29c0bf396aa5fd0fb48fce17ec2a8799a654ac9868392d016ba894f3d498a0c", "source drift")
out = stage / "vfs"
out.mkdir()
run(sys.executable, "-I", concurrency / "tools/executor.py", stage, out)
recipe = (concurrency / "tools/build.sh").read_text()
require("-ivfsoverlay $B/executor.json" in recipe and "$here/executor.py" in recipe,
        "review #358 build recipe")
adapted = (out / name).read_text()
require("dispatch_async_swift_job(queue, job, qos);" not in adapted and
        "dispatch_async_f(queue, job, __swift_run_job);" in adapted, "review #358 fallback")
print("BLOCKED L16-1: Swift 6.4.4 executor overlay removes the SPI call")
