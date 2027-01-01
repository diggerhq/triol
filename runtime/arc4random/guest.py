"""K10-1 guest checks on C06. Harness adapted from runtime/c-strings/guest.py (Apache-2.0)."""
import json
import os
from pathlib import Path
import subprocess
import sys

sys.path.insert(0, str(Path("../../integration/dynamic/tools").resolve()))
sys.path.insert(0, str(Path(".").resolve()))
import diag
from diag import LIBSYSTEM, images
import ref

work = Path(sys.argv[1])
store = work / "images"
objects = work / "objects"
provider = store / "libSystem.B.dylib"
program = store / "c06prog"
target = "aarch64-unknown-none-softfloat"
native = Path("../../fixtures/native")
cases = json.loads((native / "cases.json").read_text())["cases"]
fixture, = next(c["fixtures"] for c in cases if c["id"] == "normal-open-fixture")
(store / "data.bin").write_bytes(bytes.fromhex(fixture["hex"]))
kernel = work / "kernel"
subprocess.run([sys.executable, "-I", "stubs/c06_entropy.py", kernel], check=True, stdout=subprocess.DEVNULL)
expected = list(ref.segments())
assert expected[0][1][:16] == ref.RFC8439_232
cpu = "max"
qemu_command = diag.qemu_command


def on_cpu(*args, **kwargs):
    command, profile = qemu_command(*args, **kwargs)
    at = command.index("-cpu") + 1
    assert command[at] == "max"
    command[at] = cpu
    return command, dict(profile, cpu=cpu)


diag.qemu_command = on_cpu


def build(*args):
    subprocess.run(args, check=True)


def link(dest, *args):
    build("ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14.0", "14.0",
          "-no_uuid", "-no_adhoc_codesign", "-no_function_starts", "-no_data_in_code_info",
          "-o", dest, *args)
    build(sys.executable, "-I", "../start/tools/round_linkedit.py", dest)


def library(name, old=None, new=None):
    """C04's protected objects plus the getentropy stub and this provider."""
    source = Path("arc4random.c").read_text()
    if old:
        assert source.count(old) == 1, old
        source = source.replace(old, new)
    unit = work / (name + ".c")
    unit.write_text(source)
    build("clang", "--target=arm64-apple-macos14", "-O2", "-ffreestanding",
          "-fstack-protector-strong", "-Wall", "-Wextra", "-Werror", "-c", unit, "-o", work / "arc4random.o")
    build("clang", "--target=arm64-apple-macos14", "-c", "stubs/getentropy.S", "-o", work / "getentropy.o")
    link(provider, "-dylib", "-compatibility_version", "1.0.0", "-current_version", "1.0.0",
         "-install_name", LIBSYSTEM, *sorted(objects.glob("*.o")), work / "getentropy.o", work / "arc4random.o")


def caller():
    obj = work / "caller.o"
    build("clang", "--target=arm64-apple-macos14", "-O1", "-ffreestanding", "-fstack-protector-all",
          "-c", "caller.c", "-o", obj)
    link(program, "-fixup_chains", "-pagezero_size", "0x4000", obj, provider, store / "libc06.dylib")


def boot(case, *features):
    os.environ["TIROL_C06_FIXTURES"] = str(store)
    build("cargo", "build", "--quiet", "--locked", "--offline", "--manifest-path", kernel / "Cargo.toml",
          "--target", target, "--features", ",".join(("file-fixture", "neg-with-dylib") + features))
    lines = diag.run(work / "target" / target / "debug/tirol-dynamic", work / (case + ".log"))[1]
    print(case, cpu, [s for s in lines if s.startswith(("T0 EXIT", "T0 SIGNAL", "T0 FAULT", "T0 UNSUP"))],
          flush=True)
    assert lines[-2:] == ["T0 CLEAN 0 0", "T0 END"], lines[-10:]
    return lines


def launches(lines):
    """T0 records per launch: {n: (records other than DATA, stdout, stderr)}."""
    records = [s for s in lines if s.startswith("T0 ")]
    assert records.pop(0) == "T0 BOOT 14" and records[-2:] == ["T0 CLEAN 0 0", "T0 END"]
    out = {}
    for s in records[:-2]:
        f = s.split()
        if f[1] == "START":
            n = int(f[2])
            out[n] = ([], bytearray(), bytearray())
        elif f[1] == "DATA":
            assert int(f[2]) == n
            out[n][int(f[3])].extend(bytes.fromhex(f[4]))
        else:
            assert int(f[2]) == n, s
            out[n][0].append(s)
    return out


def positive(lines):
    """Launches 1 and 2 at different slides exit 0; 3 exits 37; 4 is refused."""
    assert len({images(lines, n)[0][LIBSYSTEM] for n in (1, 2)}) == 2
    got = launches(lines)
    assert sorted(got) == [1, 2, 3, 4]
    for n in (1, 2):
        end, = diag.diag(lines, "END", n)
        assert all(end[key] == "0" for key in ("left", "frames", "tables"))
        assert got[n][0] == [f"T0 EXIT {n} 0"], got[n][0]
        assert got[n][2] == b""
    assert got[3] == (["T0 EXIT 3 37"], b"", b"")
    assert got[4][0] == ["T0 FAULT 4 FIXUP_BOUNDS"]
    return got[1][1], got[2][1]


def first_difference(stdout):
    at = 0
    for name, want in expected:
        if stdout[at:at + len(want)] != want:
            return name
        at += len(want)
    return None if at == len(stdout) else "trailing"


library("arc4random")
caller()
original = provider.read_bytes()

# Positive: K10's test seed reproduces RFC 8439 2.3.2, then every modelled segment.
for stdout in positive(boot("seeded", "k10-1-test-seed")):
    assert stdout[:16] == ref.RFC8439_232, stdout[:16].hex()
    assert first_difference(stdout) is None, first_difference(stdout)

# Real RNDR: both launches complete with fresh, different bytes.
one, two = positive(boot("rndr"))
assert len(one) == len(two) == sum(len(w) for _, w in expected)
assert one[:64] != two[:64] and ref.RFC8439_232 not in (one[:16], two[:16])

# No source: the call is refused as unsupported and the caller aborts with no output.
lines = boot("absent", "k10-1-absent")
got = launches(lines)
for n in (1, 2):
    assert got[n] == ([f"T0 UNSUPPORTED {n} entropy_source", f"T0 SIGNAL {n} 6"], b"", b""), got[n]

# Negative controls: each mutated provider fails the named vector first.
for name, old, new, vector in [
    ("never-rekey", "if (rs.refills == 0) stir(rs.pid);", "if (0) stir(rs.pid);", "rekey_after_reseed"),
    ("modulo", "if (r >= min) return r % n;", "return (void)min, r % n;", "uniform_rejection"),
]:
    library(name, old, new)
    for stdout in positive(boot(name, "k10-1-test-seed")):
        assert first_difference(stdout) == vector, (name, first_difference(stdout))

library("absent-export", "u32 arc4random(void) {", "static u32 arc4random(void) {")
lines = boot("absent-export", "k10-1-test-seed")
for n in (1, 2):
    refusal, = [s for s in lines if s.startswith(f"TIROL DIAG REFUSED launch={n} ")]
    assert "_arc4random in " + LIBSYSTEM in refusal, refusal
    assert f"T0 FAULT {n} UNRESOLVED_SYMBOL" in lines
assert not diag.diag(lines, "LAUNCH")

# cortex-a76 has no FEAT_RNG: entropy is unsupported and no launch writes a byte.
provider.write_bytes(original)
cpu = "cortex-a76"
lines = boot("a76")
got = launches(lines)
for n in (1, 2):
    assert f"T0 UNSUPPORTED {n} entropy_source" in got[n][0], got[n]
assert all(o == b"" and e == b"" for _, o, e in got.values())
print("PASS K10-1 arc4random guest checks (seeded, rndr, absent, a76, 3 negatives)")
