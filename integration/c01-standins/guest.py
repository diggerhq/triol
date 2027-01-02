"""Public C06 diagnostic boots. Adapted from F01-1 and L05-1 (Apache-2.0)."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

root = Path.cwd().parents[1]
sys.path.insert(0, str(root / "integration/dynamic/tools"))
from diag import LIBC06, images, run

work = Path(sys.argv[1]).resolve()
store = work / "images"
lib = store / "libtirol_c01_standin.dylib"
provider = store / "libSystem.B.dylib"
native = root / "fixtures/native"
target = "aarch64-unknown-none-softfloat"
os.environ.update(TIROL_C06_FIXTURES=str(store), CARGO_TARGET_DIR=str(work / "target"))
build = subprocess.check_call
cc = ["clang", "--target=arm64-apple-macos14", "-ffreestanding", "-O1",
      "-fstack-protector-all", "-c"]
ld = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14.0", "14.0",
      "-no_uuid", "-no_adhoc_codesign", "-no_function_starts", "-no_data_in_code_info"]


def prepare():
    store.mkdir()
    build(["sh", "../../runtime/start/guest/build.sh", store])
    # Assemble just the required C04 objects, even if stdio/abort are absent.
    objects = []
    for source in ("libsystem/src/libsystem.S", "stack-protector/protector.S",
                   "file-io/file.S", "c-strings/strings.c"):
        obj = work / (Path(source).stem + ".o")
        build([*cc, root / "runtime" / source, "-o", obj])
        objects.append(obj)
    dylib = [*ld, "-dylib", "-compatibility_version", "1.0.0", "-current_version", "1.0.0"]
    build([*dylib, "-install_name", "/usr/lib/libSystem.B.dylib", "-o", provider, *objects])
    # Keep C06's fourth launch as a refusal: libc06 lacks the requested exports.
    other = store / "libc06-noinit.dylib"
    build([*cc, "-fno-stack-protector", "-DC06_NO_INIT", "../dynamic/fixtures/libc06.c",
           "-o", work / "other.o"])
    build([*dylib, "-no_fixup_chains", "-install_name", LIBC06, "-o", other,
           work / "other.o", provider])
    build([sys.executable, "-I", "../../runtime/start/tools/round_linkedit.py", provider, other])
    build([sys.executable, "-I", "../dynamic/tools/malform.py", other, store / "libc06-badfixup.dylib"])
    build(["sh", "build.sh", store, provider])
    shutil.copyfile(lib, store / "libc06.dylib")
    build([*cc, "pid.c", "-o", work / "pid.o"])
    cases = json.loads((native / "cases.json").read_text())["cases"]
    fixture, = next(c["fixtures"] for c in cases if c["id"] == "normal-open-fixture")
    (store / "data.bin").write_bytes(bytes.fromhex(fixture["hex"]))

    # C06 has a fixed second store slot. Resolve only this literal in a
    # temporary A12 copy. Never rewrite the linked caller or library.
    for part in ("kernel", "runtime", "integration/dynamic"):
        (work / part).mkdir(parents=True, exist_ok=True)
    for part in ("kernel", "runtime"):
        for path in (root / part).iterdir():
            dest = work / part / path.name
            if path.name in ("plan", "start", "linker"):
                shutil.copytree(path, dest, ignore=shutil.ignore_patterns("target"))
            else:
                dest.symlink_to(path)
    shutil.copytree(root / "integration/dynamic/kernel", work / "integration/dynamic/kernel",
                    ignore=shutil.ignore_patterns("target"))


def adapt_store():
    parser = work / "runtime/plan/src/macho.rs"
    src = parser.read_text()
    key = 'let path = cstr(bytes, p + off, end, "dylib path")?;'
    assert src.count(key) == 1
    parser.write_text(src.replace(key, key + f'\nlet path = if path == "@rpath/{lib.name}" '
                                  f'{{ "{LIBC06}" }} else {{ path }};'))


def boot(source, case, stock=False):
    program = store / "c06prog"
    build([*cc, "-D" + case, source, "-o", work / "caller.o"])
    build([*ld, "-fixup_chains", "-pagezero_size", "0x4000", "-o", program,
           work / "caller.o", work / "pid.o", provider, lib])
    build([sys.executable, "-I", "../../runtime/start/tools/round_linkedit.py", program])
    build(["cargo", "build", "--quiet", "--offline", "--locked", "--manifest-path",
           work / "integration/dynamic/kernel/Cargo.toml", "--target", target,
           "--features", "file-fixture,neg-with-dylib"])
    log = work / ((Path(source).parent.name or "standin") + "-" + case + ".log")
    lines = run(work / "target" / target / "debug/tirol-dynamic", log)[1]
    if stock:
        refusal, = [s for s in lines if s.startswith("TIROL DIAG REFUSED launch=1 ")]
        print(refusal, flush=True)
        assert name in refusal and "T0 FAULT 1 RELATIVE_DYLIB_PATH" in lines
        assert lines[-2:] == ["T0 CLEAN 0 0", "T0 END"]
        return
    assert len({images(lines, n)[0][LIBC06] for n in (1, 2)}) == 2
    records = [s for s in lines if s.startswith("T0 ")]
    assert records.pop(0) == "T0 BOOT 14"
    results = []
    for n in (1, 2):
        assert records.pop(0) == f"T0 START {n}"
        streams = {"1": bytearray(), "2": bytearray()}
        while records[0].startswith("T0 DATA "):
            _, _, task, fd, chunk = records.pop(0).split()
            assert task == str(n)
            streams[fd].extend(bytes.fromhex(chunk))
        terminal = records.pop(0).split()
        assert terminal[0] == "T0" and terminal[2] == str(n) and len(terminal) == 4
        results.append((terminal[1], int(terminal[3]), bytes(streams["1"]), bytes(streams["2"])))
    assert records == ["T0 START 3", "T0 EXIT 3 37", "T0 START 4",
                       "T0 FAULT 4 UNRESOLVED_SYMBOL", "T0 CLEAN 0 0", "T0 END"], records
    assert results[0] == results[1]
    print(log.name, "both slides", results[0], flush=True)
    return results[0]


def reference(name):
    return json.loads((native / "expected" / (name + ".json")).read_text())["outcome"]


prepare()
name = "@rpath/" + lib.name
assert subprocess.check_output(["llvm-objdump", "--macho", "--dylib-id", lib],
                               text=True).splitlines()[-1] == name
symbols = subprocess.check_output(["llvm-nm", "-gjU", lib], text=True).split()
assert set(symbols) == set("___stdoutp ___stderrp _fputs _putchar _fwrite _fflush _fprintf _printf _abort".split())
boot("probe.c", "STOCK", stock=True)
adapt_store()
assert boot("probe.c", "PROBE") == (
    "EXIT", 0, b"ok -2147483648 4294967295 abcd Z %\nABC\x00DE", b"0")
files = "../../runtime/file-io/caller.c"
strings = "../../runtime/c-strings/caller.c"
for case, ref in [("MISSING", "fail-open-missing"), ("DIRECTORY", "fail-read-directory")]:
    outcome = reference(ref)
    stderr = bytes.fromhex(outcome["stderr_hex"])
    stdout = bytes.fromhex(outcome["stdout_hex"])
    # F01-1 ends before strerror. L05-1 supplies the complete public diagnostic.
    assert boot(files, case) == ("EXIT", outcome["exit"], stdout, stderr.rsplit(b": ", 1)[0] + b":")
    assert boot(strings, case) == ("EXIT", outcome["exit"], stdout, stderr)

observed = boot(files, "SIGNAL")
assert observed == ("EXIT", 86, b"", b"T0 STANDIN abort\n")
required = reference("fail-abort-signal")["signal"]
assert required == 6 and observed[:2] != ("SIGNAL", required)
print("PASS signal 6 required, stand-in rejected")
