#!/usr/bin/env python3
"""Build a disposable B02 guest from the pinned K04-1 fixtures."""
from pathlib import Path
import shutil
import subprocess as sp
import tempfile

HERE = Path(__file__).resolve().parent
KERNEL = HERE.parents[1]
TARGET = "aarch64-unknown-none-softfloat"
PINS = {
    "kevent-ext": "14d7bd104273da0bfe53b419dee03b9b90ccf46e",
    "kevent-syscalls": "36fa49711edbd1dc91e8fe09f7b5cda70a70c606",
}


def check(kernel):
    for name, pin in PINS.items():
        print(name, pin, flush=True)
        archive = sp.check_output(["git", "archive", pin, "kernel/" + name], cwd=KERNEL.parent)
        sp.run(["tar", "xf", "-"], cwd=kernel.parent, input=archive, check=True)
    for name in ("bsd", "events", "mach", "memory", "threads", "traps", "vfs"):
        shutil.copytree(KERNEL / name, kernel / name, ignore=shutil.ignore_patterns("target"))

    adapter = kernel / "bsd/kevent"
    guest = kernel / "bsd/qemu"
    shutil.copytree(kernel / "kevent-syscalls/qemu", guest)
    sp.run(["git", "apply", HERE / "guest.patch"], cwd=guest, check=True)
    expect = kernel / "kevent-ext/qemu/expect/pass.txt"
    if expect.read_bytes() != (guest / "expect/pass.txt").read_bytes():
        raise SystemExit("K04-1 transcript differs from K04")

    def cargo(*args, cwd=guest):
        sp.run(["cargo", *args], cwd=cwd, check=True)

    for crate in (adapter, guest):
        cargo("generate-lockfile", "--offline", cwd=crate)
        cargo("fmt", "--check", cwd=crate)
        cargo("clippy", "--locked", "--offline", "--target", TARGET, "--", "-D", "warnings", cwd=crate)
    cargo("clippy", "--locked", "--offline", "--all-targets", "--", "-D", "warnings", cwd=adapter)
    cargo("test", "--locked", "--offline", cwd=adapter)

    def build(*features):
        cargo("build", "--locked", "--offline", "--target", TARGET, *features)

    def run(name, failures=None, *args):
        elf = f"target/{TARGET}/debug/tirol-kevent-syscalls-qemu"
        result = sp.run(["python3", "-I", "run.py", elf, "--expect", expect, *args],
                        cwd=guest, text=True, capture_output=True)
        lines = result.stdout.splitlines()
        if failures is None:
            ok = result.returncode == 0
        else:
            cases = [s for s in lines if s.startswith("K04Q CASE ")]
            want = [f"K04Q CASE {s.split()[2]} {failures.get(s.split()[2], 'PASS')}"
                    for s in expect.read_text().splitlines() if s.startswith("K04Q CASE ")]
            ok = result.returncode == 1 and cases == want and lines[-1:] == ["K04Q FAIL"]
        if not ok:
            raise SystemExit(f"{name} unexpected result\n{result.stdout}\n{result.stderr}")
        print(name, failures or "6 PASS, transcript matched", flush=True)

    build()
    for n in range(5):
        run(f"run {n+1}")
    run("icount", None, "--icount")
    for feature, failures in {
        "neg-374-as-369": {"dispatch_after": "FAIL exit=1", "read_source": "FAIL exit=2",
                           "user": "FAIL timeout", "unsupported": "FAIL exit=11"},
        "neg-stale-resume": {"mach_source": "FAIL exit=12", "user": "FAIL exit=80"},
        "drop-machport-wake": {"mach_source": "FAIL timeout"},
    }.items():
        build("--features", feature)
        run(feature, failures, "--icount")

    # Mutate only the scratch B02 adapter. Return success with zero events
    # immediately, before the sender or trigger thread can run.
    src = adapter / "src/lib.rs"
    original = src.read_text()
    needle = "router::route(esr, f, cx).map(outcome)"
    if original.count(needle) != 1:
        raise SystemExit("immediate-return mutant no longer applies")
    src.write_text(original.replace(needle, """router::route(esr, f, cx).map(|r| match r {
        router::Outcome::Block(_) => { f.set_ok(0); Outcome::Resume }
        _ => outcome(r),
    })"""))
    build()
    run("immediate-return", {"mach_source": "FAIL exit=11", "user": "FAIL exit=80"}, "--icount")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        check(Path(tmp) / "kernel")
