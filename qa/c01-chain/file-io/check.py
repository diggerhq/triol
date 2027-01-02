#!/usr/bin/env python3
"""Rebuild and replay each adapter independently, using only public C01 data."""
import csv
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
SHA = "f3a25aa93aa2fbba28d79260535bbd6a5eb0fc1c24a8b0f04e12b484c1dfe363"
MUTANTS = {
    "full-read": ("if n != 0 {\n            space", "buf[0] ^= 1;\n        if n != 0 {\n            space"),
    "closed-read": ("3 => self.read", "3 if matches!(self.proc.slot(fd), Slot::Free) => Ok(0),\n            3 => self.read"),
    "directory-read": ("Err(Failure::Vfs(Error::Errno(e))) =>", """Err(Failure::Vfs(Error::Errno(Errno::EISDIR))) => f.set_err(2),
            Err(Failure::Vfs(Error::Errno(e))) =>"""),
}


def require(test, message):
    if not test:
        raise ValueError(message)


def build(work, mutant, data):
    for dep in ("kernel/bsd", "kernel/memory", "kernel/vfs", "runtime/file-io"):
        dest = work / dep
        shutil.copytree(ROOT / dep / "src", dest / "src")
        shutil.copy(ROOT / dep / "Cargo.toml", dest)
    if mutant:
        src = work / "runtime/file-io/src/lib.rs"
        before, after = MUTANTS[mutant]
        code = src.read_text()
        require(code.count(before) == 1, f"{mutant}: stale mutation")
        src.write_text(code.replace(before, after))
    path = work / HERE.relative_to(ROOT)
    path.mkdir(parents=True)
    for name in ("Cargo.toml", "Cargo.lock", "runner.rs"):
        shutil.copy(HERE / name, path)
    (path / "data.bin").write_bytes(data)
    subprocess.run(["cargo", "build", "--quiet", "--offline", "--locked",
                    "--target-dir", "target"], cwd=path, check=True)
    return path / "target/debug/runner"


def run(binary, commands):
    return subprocess.run([binary], input=commands, text=True,
                          stdout=subprocess.PIPE, check=True, timeout=15).stdout.splitlines()


def verify(binary, rows, data):
    commands = "".join(" ".join(row[:5]) + "\n" for row in rows)
    *results, aborts = run(binary, commands)
    require(aborts == "abort []", aborts)
    offsets = {}
    for row, result in zip(rows, results, strict=True):
        name, op, fd, _, _, carry, value = row
        case, flag, actual, window = result.split()
        require(name == case, f"unexpected case {case}")
        if (flag, actual) != (carry, value):
            return name, f"carry/x0 expected {carry}/{value}, got {flag}/{actual}"
        expected = bytearray([0xa5]) * 1026
        if carry == "0":
            if op == "5":
                offsets[value] = 0
            elif op == "6":
                del offsets[fd]
            elif op == "3":
                start = offsets[fd]
                end = start + int(value)
                expected[1:1 + int(value)] = data[start:end]
                offsets[fd] = end
        observed = bytes.fromhex(window)
        if observed != expected:
            return name, "buffer mismatch"
        if name == "full-read":
            fnv = 2166136261
            for byte in observed[1:769]:
                fnv = ((fnv ^ byte) * 16777619) & 0xffffffff
            require(fnv == 0x6217cec5, "wrong FNV-1a")
    require(not offsets, "unclosed descriptor")
    return None, "pass"


def main():
    cases = json.loads((ROOT / "fixtures/native/cases.json").read_text())["cases"]
    fixture, = next(c["fixtures"] for c in cases if c["id"] == "normal-open-fixture")
    data = bytes.fromhex(fixture["hex"])
    require(fixture["path"] == "data.bin" and len(data) == 768 and
            hashlib.sha256(data).hexdigest() == SHA, "unexpected public fixture")
    with (HERE / "vectors.tsv").open() as table:
        header, *rows = csv.reader(table, delimiter="\t")
    require(header[0].startswith("# v=0 ") and len(set(r[0] for r in rows)) == len(rows) == 29,
            "wrong vector set")
    for mutant in [None, *MUTANTS]:
        with tempfile.TemporaryDirectory() as tmp:
            binary = build(Path(tmp), mutant, data)
            failed, detail = verify(binary, rows, data)
            require(failed == mutant, f"{mutant or 'baseline'}: {failed} {detail}")
            if mutant:
                print(f"REJECT {failed}: {detail}")
            else:
                require(run(binary, "fallback 20 0 0 0\n") == ['abort ["fallback"]'],
                        "abort recorder failed")
                print(f"PASS {len(rows)} vectors, 768 bytes FNV-1a 6217cec5, abort recorder")


if __name__ == "__main__":
    main()
