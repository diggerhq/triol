"""L06-1 C06 guest run: the caller linked to C04's provider with libplatform_core.a
force-loaded into it, in a temporary build only. Adapted from runtime/c-strings/guest.py
(Apache-2.0): same fixture images, kernel features and grading.

usage: guest.py WORK CORE.a MUTANT_CORE.a
WORK holds images/ (integration/dynamic/fixtures/build.sh) and objects/
(runtime/libsystem/build-protected.sh). Prints PASS/FAIL lines; exits nonzero on FAIL."""
import json
import os
from pathlib import Path
import subprocess
import sys

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
sys.path.insert(0, str(ROOT / "integration/dynamic/tools"))
from diag import LIBSYSTEM, diag, images, run  # noqa: E402

work, core, mutant = Path(sys.argv[1]), Path(sys.argv[2]), Path(sys.argv[3])
kernel = ROOT / "integration/dynamic/kernel"
store = work / "images"
objects = work / "objects"
provider = store / "libSystem.B.dylib"
program = store / "c06prog"
target = "aarch64-unknown-none-softfloat"
failed = []
# The file-fixture kernel embeds data.bin; write it as runtime/c-strings/guest.py does.
native = ROOT / "fixtures/native"
cases = json.loads((native / "cases.json").read_text())["cases"]
fixture, = next(c["fixtures"] for c in cases if c["id"] == "normal-open-fixture")
assert fixture["path"] == "data.bin"
(store / "data.bin").write_bytes(bytes.fromhex(fixture["hex"]))


def step(name, ok, detail=""):
    print(("PASS " if ok else "FAIL ") + name + (": " + detail if detail else ""), flush=True)
    if not ok:
        failed.append(name)


def build(*args):
    subprocess.run([str(a) for a in args], check=True)


def link(dest, *args):
    build("ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14.0", "14.0",
          "-no_uuid", "-no_adhoc_codesign", "-no_function_starts", "-no_data_in_code_info",
          "-o", dest, *args)
    build(sys.executable, "-I", ROOT / "runtime/start/tools/round_linkedit.py", dest)


def provide(archive):
    base = sorted(objects.glob("*.o"))
    extra = ["-force_load", archive] if archive else []
    link(provider, "-dylib", "-compatibility_version", "1.0.0", "-current_version", "1.0.0",
         "-install_name", LIBSYSTEM, *base, *extra)


def caller():
    obj = work / "l06-1-caller.o"
    build("clang", "--target=arm64-apple-macos14", "-O1", "-ffreestanding", "-fno-builtin",
          "-fstack-protector-all", "-c", HERE / "caller.c", "-o", obj)
    link(program, "-fixup_chains", "-pagezero_size", "0x4000", obj, provider, store / "libc06.dylib")


def boot(case):
    os.environ["TIROL_C06_FIXTURES"] = str(store)
    build("cargo", "build", "--quiet", "--locked", "--offline", "--manifest-path", kernel / "Cargo.toml",
          "--target", target, "--features", "file-fixture,neg-with-dylib")
    lines = run(work / "target" / target / "debug/tirol-dynamic", work / (case + ".log"))[1]
    print("#", case, [s for s in lines if s.startswith(("T0 EXIT", "T0 SIGNAL", "T0 FAULT"))], flush=True)
    return lines


def graded(lines, terminal):
    """Same record shape as runtime/c-strings/guest.py grade(); returns a reason or None."""
    try:
        assert lines[-2:] == ["T0 CLEAN 0 0", "T0 END"], lines[-10:]
        assert len({images(lines, n)[0][LIBSYSTEM] for n in (1, 2)}) == 2, "slides"
        records = [s for s in lines if s.startswith("T0 ")]
        assert records.pop(0) == "T0 BOOT 14"
        for n in (1, 2, 3):
            assert records.pop(0) == f"T0 START {n}"
            end, = diag(lines, "END", n)
            assert all(end[key] == "0" for key in ("left", "frames", "tables"))
            while records[0].startswith("T0 DATA "):
                records.pop(0)
            got = records.pop(0)
            want = terminal.format(n=n) if n < 3 else "T0 EXIT 3 37"
            assert got == want, (got, want)
        assert records == ["T0 START 4", "T0 FAULT 4 FIXUP_BOUNDS", "T0 CLEAN 0 0", "T0 END"], records
    except AssertionError as e:
        return str(e)[:300] or "assertion"
    return None


lines_src = (HERE / "caller.c").read_text().splitlines()
overlap_line, = [i for i, t in enumerate(lines_src, 1) if "must copy backward" in t]
first_loop = overlap_line + 1

provide(core)
caller()
why = graded(boot("l06-1-normal"), "T0 EXIT {n} 0")
step("guest_memmove_memset_pattern16_both_slides", why is None, why or "")

# Negative: the forward-copying memmove core fails the overlap check at a named line.
provide(mutant)
caller()
why = graded(boot("l06-1-mutant"), "T0 EXIT {n} " + str(first_loop))
step("guest_mutant_memmove_forward_fails_line_%d" % first_loop, why is None, why or "")

# Negative: without the core the provider lacks the names and the launch is refused.
provide(None)
lines = boot("l06-1-absent")
refused = [s for s in lines if s.startswith("TIROL DIAG REFUSED launch=1 ")]
ok = bool(refused) and "T0 FAULT 1 UNRESOLVED_SYMBOL" in lines and " in " + LIBSYSTEM in refused[0]
step("guest_without_core_refused_unresolved", ok, refused[0][:160] if refused else "no refusal")
sys.exit(1 if failed else 0)
