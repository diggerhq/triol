"""QEMU transport tests and optional, separate Linux Swift control."""
import json
from pathlib import Path
import subprocess
import sys

from .. import draft
from qa.demos import demo

PIN = "2d242d8bc26ad7118ab46040f79bcc234b11c44b"
STUB = "TEST ONLY: PL011 transport, no Tirol or Swift"


def host(tmp):
    def read(name):
        return subprocess.check_output(["git", "show", f"{PIN}:integration/swift-async/{name}"])

    vector = json.loads(read("vector.json"))
    source = read("Async.swift")
    lines = json.loads(draft.EXPECT.read_bytes())
    expected = b"".join(bytes.fromhex(line.split()[-1]) for line in lines[3:6])
    assert expected == vector["stdout"].encode() and vector["exit"] == 0
    early = source.replace(b'print("done")', b'').replace(
        b'print(await value)', b'print("done")\n        print(await value)')
    for name, swift in [("ordered", source), ("early", early)]:
        path = tmp / "Async.swift"
        path.write_bytes(swift)
        exe = tmp / name
        subprocess.run(["swiftc", "-parse-as-library", path, "-o", exe], check=True)
        run = subprocess.run([exe], capture_output=True, timeout=5, check=True)
        assert not run.stderr and (run.stdout == expected) == (name == "ordered")
        if name == "early":
            assert run.stdout == b"start\ndone\nchild\n"
        print("Linux Swift", name, run.stdout, run.returncode)


def controls(tmp):
    elf = tmp / "ordered.elf"
    digest = demo.sha256_file(elf)
    ticket = draft.capture(tmp, elf, digest, stand_in=STUB)
    draft.verify(tmp, ticket, digest, stand_in=STUB)
    try:
        draft.verify(tmp, ticket, digest)
    except ValueError as exc:
        assert str(exc) == "wrong rung or stand-in"
    else:
        raise AssertionError("stand-in accepted as draft")

    fresh = reject_variant(tmp, "early", "646f6e650a")
    reject_variant(tmp, "status", "T0 EXIT 1 1")
    ledger = demo.read_ledger(tmp / "ledger.jsonl")
    replay = demo.verify(tmp / ticket, ledger, ticket=fresh, grade="pending")
    assert replay["reason"] == "stale_challenge", replay
    print("replay rejected:", replay["reason"])


def reject_variant(tmp, name, mismatch):
    elf = tmp / f"{name}.elf"
    other = demo.sha256_file(elf)
    fresh = draft.capture(tmp, elf, other, stand_in=STUB)
    try:
        draft.verify(tmp, fresh, other, stand_in=STUB)
    except ValueError as exc:
        assert "transcript mismatch" in str(exc) and mismatch in str(exc), exc
        print(name, "rejected:", exc)
        return fresh
    else:
        raise AssertionError(f"accepted {name}")


if __name__ == "__main__":
    work = Path(sys.argv[1])
    controls(work)
    if sys.argv[2:] == ["--swift"]:
        host(work)
