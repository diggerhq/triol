"""L03-1 standalone guest and mutation checks. Run from check.sh."""
import hashlib
import os
from pathlib import Path
import selectors
import shutil
import subprocess
import tempfile
import time

ROOT = Path.cwd()
TARGET = "aarch64-unknown-none-softfloat"
EXPECTED = Path("qemu/expected.txt").read_bytes()
CASES = ["boot", "stub", "missing-symbol", "bad-reason", "self",
         "non-dyld", "bad-payload", "fresh"]
QEMU = os.environ.get("QEMU", "qemu-system-aarch64")


def boot(elf, icount=False):
    cmd = [QEMU, "-machine", "virt-8.2", "-cpu", "max", "-accel", "tcg",
           "-smp", "1", "-m", "512", "-display", "none", "-monitor", "none",
           "-serial", "stdio", "-nic", "none", "-kernel", elf]
    if icount:
        cmd.extend(["-icount", "shift=0,align=off,sleep=off"])
    data = b""
    deadline = time.monotonic() + 10
    with subprocess.Popen(cmd, stdout=subprocess.PIPE) as proc, selectors.DefaultSelector() as sel:
        sel.register(proc.stdout, selectors.EVENT_READ)
        try:
            while not data.endswith(b"T0 END\n"):
                if not sel.select(deadline - time.monotonic()):
                    raise RuntimeError(f"timeout: {data!r}")
                chunk = os.read(proc.stdout.fileno(), 4096)
                data += chunk
                if not chunk or len(data) > 16384 or b"T0 PANIC" in data:
                    raise RuntimeError(f"bad guest: {data!r}")
        finally:
            proc.terminate()
            try:
                proc.wait(timeout=2)
            except subprocess.TimeoutExpired:
                proc.kill()
                raise
    return data


def mismatch(data):
    if data == EXPECTED:
        return None
    for i, (got, want) in enumerate(zip(data.splitlines(), EXPECTED.splitlines())):
        if got != want:
            index = sum(line.startswith(b"T0 START ") for line in EXPECTED.splitlines()[:i])
            print(f"FAIL {CASES[index]} expected {want!r}, saw {got!r}")
            return CASES[index]
    return "length"


def build(root, target):
    subprocess.run(["cargo", "build", "--release", "--locked", "--offline",
                    "--target", TARGET, "--target-dir", target], cwd=root / "qemu", check=True)
    return target / TARGET / "release/payload-guest"


def mutant(tmp, name, old, new):
    # Isolate both sources and Cargo fingerprints from the passing build.
    folder = tmp / name
    folder.mkdir()
    for dep in ("bsd", "memory", "traps"):
        (folder / dep).symlink_to(ROOT.parent / dep)
    src = folder / ROOT.name
    for crate in (Path("."), Path("qemu")):
        for file in ("Cargo.toml", "Cargo.lock", "src"):
            path = crate / file
            if file == "src":
                shutil.copytree(path, src / path)
            else:
                (src / crate).mkdir(parents=True, exist_ok=True)
                shutil.copy(path, src / path)
    for file in ("qemu/build.rs", "qemu/link.ld"):
        shutil.copy(file, src / file)
    path = src / "src/lib.rs"
    original = path.read_text()
    if original.count(old) != 1:
        raise RuntimeError(f"stale mutant: {name}")
    path.write_text(original.replace(old, new))
    return src


with tempfile.TemporaryDirectory() as work:
    tmp = Path(work)
    subprocess.run(["rustc", "--version"], check=True)
    subprocess.run([QEMU, "--version"], check=True)
    subprocess.run(["cargo", "test", "--locked", "--offline", "--target-dir", tmp / "good"], check=True)
    elf = build(ROOT, tmp / "good")
    print("ELF sha256", hashlib.sha256(elf.read_bytes()).hexdigest())
    for n in range(6):
        data = boot(elf, icount=n == 5)
        if mismatch(data):
            raise RuntimeError(data)
        if n == 0:
            print(data.decode(), end="")
        print("PASS", "icount" if n == 5 else n + 1, "host stop after END",
              hashlib.sha256(data).hexdigest())

    for case, old, new, evidence in [
        ("stub", "Some(Outcome::Terminate { signal })",
         "Some(if signal == SIGABRT { Outcome::Resume } else { Outcome::Terminate {signal} })",
         b"T0 EXIT 1 134"),
        ("non-dyld", "a.namespace == 6 && ", "", b"T0 UNSUPPORTED 5 dyld_stub"),
    ]:
        folder = tmp / case
        src = mutant(tmp, case, old, new)
        data = boot(build(src, folder / "target"))
        if mismatch(data) != case or evidence not in data.splitlines():
            raise RuntimeError(f"{case} control failed: {data!r}")
        print("REJECTED", case, evidence.decode())

    src = mutant(tmp, "bounds", "(self.size as usize).min(PAYLOAD_MAX)", "PAYLOAD_MAX + 1")
    result = subprocess.run(["cargo", "test", "--locked", "--offline", "--target-dir",
                             tmp / "bounds/target", "tests::bounds"], cwd=src,
                            stdout=subprocess.PIPE, text=True)
    if not result.returncode or "payload overread at 2049" not in result.stdout:
        raise RuntimeError(result.stdout)
    print("REJECTED bounds", next(s for s in result.stdout.splitlines() if "payload overread" in s))
