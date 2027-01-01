"""Boot only public fixtures in a shared C06 kernel."""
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


def library(*defines, source="file.S"):
    build("clang", "--target=arm64-apple-macos14", *defines, "-c", source, "-o", work / "file.o")
    link(provider, "-dylib", "-compatibility_version", "1.0.0", "-current_version", "1.0.0",
         "-install_name", LIBSYSTEM, *(p for p in sorted(objects.glob("*.o")) if p.name != "file.o"), work / "file.o")


def caller(case):
    obj = work / "caller.o"
    build("clang", "--target=arm64-apple-macos14", "-O1", "-ffreestanding", "-fstack-protector-all",
          "-D" + case, "-c", "caller.c", "-o", obj)
    link(program, "-fixup_chains", "-pagezero_size", "0x4000", obj, provider, store / "libc06.dylib")


def boot(case, stdin=None):
    features = "file-fixture,neg-with-dylib"
    if stdin is not None:
        (store / "stdin.bin").write_bytes(stdin)
        features += ",stdin-fixture"
    os.environ["TIROL_C06_FIXTURES"] = str(store)
    build("cargo", "build", "--quiet", "--locked", "--offline", "--manifest-path", kernel / "Cargo.toml",
          "--target", target, "--features", features)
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
    if err:
        # Stop at the colon preceding strerror, owned by L05.
        err = err.rsplit(b": ", 1)[0] + b":"
    return "T0 EXIT {n} " + str(ref["exit"]), bytes.fromhex(ref["stdout_hex"]), err


def check_delivery(lines, expected):
    for n in (1, 2, 3):
        event = dict(launch=str(n), len=str(len(expected)), bytes="x" + expected.hex())
        if diag(lines, "STDIN", n) != [event]:
            raise ValueError(f"stdin mismatch on launch {n}")


# The ignored input is invisible in stdout. Compare live fd 0 before EL0
# entry, then exercise the same backing through another compiled caller.
ignored = "empty-stdin-ignored"
stdin = bytes.fromhex(next(c["stdin_hex"] for c in cases if c["id"] == ignored))
assert len(stdin) == 8
caller("STDIN_IGNORE")
for name, supplied in (("ignored", stdin), ("dropped", b""), ("altered", bytes([stdin[0] ^ 1]) + stdin[1:])):
    lines = boot(name, supplied)
    grade(lines, *reference(ignored))
    check_delivery(lines, supplied)
    if name != "ignored":
        try:
            check_delivery(lines, stdin)
        except ValueError:
            print(f"PASS {name} stdin rejected despite identical output")
        else:
            sys.exit(f"accepted {name} stdin")

caller("STDIN_READER")
lines = boot("reader", stdin)
check_delivery(lines, stdin)
grade(lines, "T0 EXIT {n} 0", stdin)
print("PASS stdin reset, partial reads, EFAULT, EOF and descriptor reuse at both slides")

# Use the shared provider unchanged for all positive file outcomes.
caller("EXACT")
grade(boot("exact"), "T0 EXIT {n} 0", payload)
for case, name in [("MISSING", "fail-open-missing"), ("DIRECTORY", "fail-read-directory"),
                   ("BADFD", "fail-badfd"), ("NORMAL", "normal-open-fixture")]:
    caller(case)
    grade(boot(case), *reference(name))

# Reuse the unchanged normal caller for every corruption.
data.write_bytes(payload[:-1] + bytes([payload[-1] ^ 1]))
changed = boot("changed")
for n in (1, 2):
    assert f"T0 EXIT {n} 0" in changed
    actual = b"".join(bytes.fromhex(s.split()[-1]) for s in changed if s.startswith(f"T0 DATA {n} 1 "))
    assert actual == b"size 768 fnv1a32 6117cd32\n" and actual != reference("normal-open-fixture")[1]
data.write_bytes(payload)

# Change only the provider. Both mutations must trip the closed-read check.
source = Path("file.S").read_text()
line, = [n for n, s in enumerate(Path("caller.c").read_text().splitlines(), 1)
         if "CHECK(read(fd, buf, 1) == -1" in s]
for case, code in [("false-success", "mov x0, #0\n    ret"), ("wrong-errno", "mov x0, #2")]:
    mutant = work / "mutant.S"
    mutant.write_text(source.replace("Lerror:", f"""Lerror:
    cmp x16, #3
    b.ne 1f
    cmp x0, #9
    b.ne 1f
    {code}
1:"""))
    library(source=mutant)
    grade(boot(case), "T0 EXIT {n} " + str(line))

library("-DOMIT_CLOSE")
lines = boot("no-close")
for n in (1, 2):
    refusal = [s for s in lines if s.startswith(f"TIROL DIAG REFUSED launch={n} ")]
    assert len(refusal) == 1 and "_close in " + LIBSYSTEM in refusal[0]
    assert f"T0 FAULT {n} UNRESOLVED_SYMBOL" in lines
assert not diag(lines, "LAUNCH") and not diag(lines, "SVC")

library()
for case, terminal in [("SIGNAL", "T0 SIGNAL {n} 6"), ("FAULT", "T0 FAULT {n} BREAKPOINT")]:
    caller(case)
    grade(boot(case), terminal)

print("PASS F01-1 public guest checks at both slides")
