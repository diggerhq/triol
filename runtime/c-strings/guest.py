"""Public C06 guest checks adapted from runtime/file-io/guest.py (Apache-2.0)."""
import json
import os
from pathlib import Path
import subprocess
import sys

sys.path.insert(0, str(Path("../../integration/dynamic/tools").resolve()))
from diag import LIBSYSTEM, diag, images, run

work = Path(sys.argv[1])
kernel = Path("../../integration/dynamic/kernel")
store = work / "images"
objects = work / "objects"
provider = store / "libSystem.B.dylib"
program = store / "c06prog"
native = Path("../../fixtures/native")
target = "aarch64-unknown-none-softfloat"
cases = json.loads((native / "cases.json").read_text())["cases"]
fixture, = next(c["fixtures"] for c in cases if c["id"] == "normal-open-fixture")
payload = bytes.fromhex(fixture["hex"])
assert fixture["path"] == "data.bin" and len(payload) == 768
data = store / "data.bin"
data.write_bytes(payload)


def build(*args):
    subprocess.run(args, check=True)


def link(dest, *args):
    build("ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14.0", "14.0",
          "-no_uuid", "-no_adhoc_codesign", "-no_function_starts", "-no_data_in_code_info",
          "-o", dest, *args)
    build(sys.executable, "-I", "../start/tools/round_linkedit.py", dest)


def caller(case):
    obj = work / "caller.o"
    build("clang", "--target=arm64-apple-macos14", "-O1", "-ffreestanding", "-fstack-protector-all",
          "-D" + case, "-c", "caller.c", "-o", obj)
    link(program, "-fixup_chains", "-pagezero_size", "0x4000", obj, provider, store / "libc06.dylib")


def boot(case):
    os.environ["TIROL_C06_FIXTURES"] = str(store)
    build("cargo", "build", "--quiet", "--locked", "--offline", "--manifest-path", kernel / "Cargo.toml",
          "--target", target, "--features", "file-fixture,neg-with-dylib")
    lines = run(work / "target" / target / "debug/tirol-dynamic", work / (case + ".log"))[1]
    print(case, [s for s in lines if s.startswith(("T0 EXIT", "T0 SIGNAL", "T0 FAULT"))], flush=True)
    assert lines[-2:] == ["T0 CLEAN 0 0", "T0 END"], lines[-10:]
    return lines


def grade(lines, terminal, stdout=b"", stderr=b""):
    assert len({images(lines, n)[0][LIBSYSTEM] for n in (1, 2)}) == 2
    records = [s for s in lines if s.startswith("T0 ")]
    assert records.pop(0) == "T0 BOOT 14"
    for n in (1, 2, 3):
        assert records.pop(0) == f"T0 START {n}"
        assert diag(lines, "FILES", n) == [dict(launch=str(n), open="0")]
        end, = diag(lines, "END", n)
        assert all(end[key] == "0" for key in ("left", "frames", "tables"))
        streams = {"1": bytearray(), "2": bytearray()}
        while records[0].startswith("T0 DATA "):
            _, _, task, fd, chunk = records.pop(0).split()
            assert task == str(n)
            streams[fd].extend(bytes.fromhex(chunk))
        assert records.pop(0) == (terminal.format(n=n) if n < 3 else "T0 EXIT 3 37")
        assert (streams["1"], streams["2"]) == ((stdout, stderr) if n < 3 else (b"", b""))
    assert records == ["T0 START 4", "T0 FAULT 4 FIXUP_BOUNDS", "T0 CLEAN 0 0", "T0 END"]


def reference(name):
    ref = json.loads((native / "expected" / (name + ".json")).read_text())["outcome"]
    err = bytes.fromhex(ref["stderr_hex"])
    return "T0 EXIT {n} " + str(ref["exit"]), bytes.fromhex(ref["stdout_hex"]), err


def library(name, old=None, new=None):
    source = Path("strings.c").read_text()
    if old:
        assert source.count(old) == 1
        source = source.replace(old, new)
    unit = work / (name + ".c")
    unit.write_text(source)
    obj = work / "strings.o"
    build("clang", "--target=arm64-apple-macos14", "-O2", "-ffreestanding",
          "-fstack-protector-strong", "-Wall", "-Wextra", "-c", unit, "-o", obj)
    link(provider, "-dylib", "-compatibility_version", "1.0.0", "-current_version", "1.0.0",
         "-install_name", LIBSYSTEM, *(p for p in sorted(objects.glob("*.o")) if p.name != "strings.o"), obj)


original = provider.read_bytes()
caller("NORMAL")
grade(boot("strings"), "T0 EXIT {n} 0")
for case, name in [("MISSING", "fail-open-missing"), ("DIRECTORY", "fail-read-directory")]:
    caller(case)
    grade(boot(case), *reference(name))
for case in ("BASE", "ERROR"):
    caller(case)
    lines = boot(case)
    for n in (1, 2):
        assert f"T0 UNSUPPORTED {n} svc_4177" in lines, lines[-25:]
        assert f"T0 FAULT {n} BREAKPOINT" in lines

# Keep the executable fixed while replacing only its provider.
caller("MISSING")
library("wrong-text", "No such file", "No such FILE")
terminal, out, err = reference("fail-open-missing")
changed = err.replace(b"file", b"FILE")
assert changed != err
wrong = boot("wrong-text")
grade(wrong, terminal, out, changed)
try:
    grade(wrong, terminal, out, err)
except AssertionError:
    pass
else:
    raise AssertionError("reference accepted mutated stderr")

provider.write_bytes(original)
caller("NORMAL")
checks = Path("caller.c").read_text().splitlines()
for case, old, new, check in [
    ("signed-byte", "*p - *q", "(signed char)*p - (signed char)*q", 'CHECK(strcmp("\\xff"'),
    ("wrong-size", "return n;", "return n + 1;", "CHECK(strlen(\"\""),
    ("overflow", "*__error() = 34", "*__error() = 0", "922337203685477580899"),
    ("end", "first ? s : p", "first ? s : first", r'NUMBER(strtol, " \t'),
]:
    line, = [i for i, text in enumerate(checks, 1) if check in text]
    library(case, old, new)
    grade(boot(case), "T0 EXIT {n} " + str(line))

library("absent", "int strcmp(", "int absent(")
lines = boot("absent")
for n in (1, 2):
    refusal, = [s for s in lines if s.startswith(f"TIROL DIAG REFUSED launch={n} ")]
    assert "_strcmp in " + LIBSYSTEM in refusal
    assert f"T0 FAULT {n} UNRESOLVED_SYMBOL" in lines
assert not diag(lines, "LAUNCH") and not diag(lines, "SVC")
print("PASS L05-1 public guest checks at both slides")
