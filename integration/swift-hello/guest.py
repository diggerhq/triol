# SPDX-License-Identifier: Apache-2.0
"""Stage one Swift launch in a disposable C06 kernel and preserve serial bytes."""
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(ROOT))
from qa.runner.t0 import PLACEHOLDER, qemu_command

TARGET = "aarch64-unknown-none-softfloat"
CORE_PA = 0x50000000


def stage(out, core_size=None):
    kernel = out / "integration/dynamic/kernel"
    shutil.copytree(ROOT / "integration/dynamic/kernel", kernel)
    for name in ("kernel", "runtime"):
        (out / name).symlink_to(ROOT / name, target_is_directory=True)
    guest = kernel / "src/guest.rs"
    source = guest.read_text()
    # Preserve C06's store, memory limits, protected startup and trap handling.
    for old, new in [
        ('"/usr/lib/libc06.dylib"', '"/usr/lib/swift/libswiftCore.dylib"'),
        ('"/bin/c06prog"', '"/bin/hello"'),
        ("            (2, good, second),\n", ""),
        ("            (3, source(missing), &SET_A),\n", ""),
        ("            (4, source(malformed), &SET_A),\n", ""),
    ]:
        if source.count(old) != 1:
            sys.exit(f"C06 adapter needs review at {old!r}")
        source = source.replace(old, new)
    if core_size is not None:
        if not 0 < core_size <= 16 << 20:
            sys.exit("Core exceeds C05 store capacity")
        old = 'static LIBC06: &[u8] = include_bytes!(env!("TIROL_C06_LIBC06"));'
        if source.count(old) != 1 or source.count("        LIBC06\n") != 1:
            sys.exit("C06 fixture slot changed")
        source = source.replace(old, f"""
const CORE_PA: u64 = {CORE_PA};
const CORE_LEN: usize = {core_size};

fn swift_core() -> &'static [u8] {{
    // SAFETY: kmain checked the linear KOFF mapping and disjoint frame pools.
    // QEMU populated this range before boot. No CPU or device writes it again.
    unsafe {{ core::slice::from_raw_parts((KOFF + CORE_PA) as *const u8, CORE_LEN) }}
}}""").replace("        LIBC06\n", "        swift_core()\n")
        anchor = "    let uf = USER_FRAMES as u64 * PAGE;"
        if source.count(anchor) != 1:
            sys.exit("review C06 frame pools")
        source = source.replace(anchor, anchor + """
    assert!(free + uf + TABLE_FRAMES as u64 * PAGE <= CORE_PA);
    assert!(CORE_PA + CORE_LEN as u64 <= info.free.end);""")
    guest.write_text(source)
    return kernel


def build(out, size):
    kernel = stage(out, size)
    subprocess.run(["rustup", "run", "1.90.0", "cargo", "build", "--locked",
                    "--offline", "--release", "--features", "diag", "--target", TARGET],
                   cwd=kernel, check=True,
                   env=dict(os.environ, TIROL_C06_FIXTURES=str(out / "images")))
    return kernel / "target" / TARGET / "release/tirol-dynamic"


def verify(serial, vector):
    if not serial.endswith(b"\n"):
        return False
    records = []
    stdout = bytearray()
    for line in serial.decode("ascii").splitlines():
        if not records and (line in ("TIROL BOOT", "TIROL READY")
                            or line.startswith("TIROL RAM_MIB ")):
            continue
        if line.startswith("TIROL DIAG ") and "T0 END" not in records:
            continue
        if line.startswith("T0 DATA ") and records == ["T0 BOOT 14", "T0 START 1"]:
            match = re.fullmatch(r"T0 DATA 1 1 ((?:[0-9a-f]{2})+)", line)
            if match:
                stdout.extend(bytes.fromhex(match[1]))
                continue
        records.append(line)
    return (records == ["T0 BOOT 14", "T0 START 1", f"T0 EXIT 1 {vector['exit']}",
                        "T0 CLEAN 0 0", "T0 END"]
            and stdout == vector["stdout"].encode() and vector["stderr"] == "")


def main(out):
    core = out / "images/libc06.dylib"
    embedded = os.environ.get("EMBED_CORE") == "1"
    elf = build(out, None if embedded else core.stat().st_size)
    vector = json.loads((HERE / "vector.json").read_text())
    command, profile = qemu_command(elf, 0x41000000)
    if not embedded:
        command += ["-device", f"loader,file={core},addr={CORE_PA:#x},force-raw=on"]
        profile["core_pa"] = hex(CORE_PA)
    (out / "profile.json").write_text(json.dumps(profile, indent=2))
    for n in range(1, vector["boots"] + 1):
        challenge = out / f"challenge-{n}"
        challenge.write_bytes(os.urandom(16))
        args = [arg.replace(PLACEHOLDER, str(challenge)) for arg in command]
        try:
            run = subprocess.run(args, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                                 timeout=15)
            serial, status = run.stdout, run.returncode
        except subprocess.TimeoutExpired as exc:
            serial, status = exc.stdout or b"", "timeout"
        (out / f"boot-{n}.log").write_bytes(serial)
        print(serial.decode("ascii", "replace"), flush=True)
        if status != 0 or not verify(serial, vector):
            sys.exit(f"STOP boot {n}, QEMU {status}, see {out}/boot-{n}.log")
    print("PASS: three guest boots against provisional vector")


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
