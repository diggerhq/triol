"""Drive C06 with only the disclosed D01 primary corpus."""
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[3]
DYNAMIC = ROOT / "integration/dynamic"
sys.path.insert(0, str(DYNAMIC / "tools"))
from diag import LIBSYSTEM, diag, images, run

MANIFEST = ROOT / "qa/external/cases/jq-1.8.2-macos-arm64.json"
TARGET = "aarch64-unknown-none-softfloat"


def prepare(work):
    # C06's diagnostic seed currently has a fixed guest name. Preserve the
    # relative paths to all real dependencies in a disposable build tree.
    for name in ("runtime", "kernel"):
        (work / name).symlink_to(ROOT / name, target_is_directory=True)
    kernel = work / "integration/dynamic/kernel"
    shutil.copytree(DYNAMIC / "kernel", kernel, ignore=shutil.ignore_patterns("target"))
    guest = kernel / "src/guest.rs"
    source = guest.read_text()
    assert source.count('b"data.bin"') == 1, "review C06 seed interface"
    guest.write_text(source.replace('b"data.bin"', 'b"in.json"'))
    return kernel / "Cargo.toml"


def build(work, manifest, files):
    features = "stdin-fixture,neg-with-dylib"
    if files:
        features += ",file-fixture"
    subprocess.run(["rustup", "run", "1.90.0", "cargo", "build", "--quiet",
                    "--locked", "--offline", "--manifest-path", manifest,
                    "--target", TARGET, "--features", features], check=True)
    return work / "target" / TARGET / "debug/tirol-dynamic"


def outputs(lines):
    records = [line for line in lines if line.startswith("T0 ")]
    assert records.pop(0) == "T0 BOOT 14"
    assert len({images(lines, n)[0][LIBSYSTEM] for n in (1, 2)}) == 2
    result = []
    for n in (1, 2, 3):
        assert records.pop(0) == f"T0 START {n}"
        assert diag(lines, "FILES", n) == [dict(launch=str(n), open="0")]
        end, = diag(lines, "END", n)
        assert all(end[key] == "0" for key in ("left", "frames", "tables"))
        data = bytearray()
        prefix = f"T0 DATA {n} 1 "
        while records[0].startswith(prefix):
            data.extend(bytes.fromhex(records.pop(0)[len(prefix):]))
        assert records.pop(0) == f"T0 EXIT {n} {37 if n == 3 else 0}", lines[-20:]
        if n == 3:
            assert not data
        else:
            result.append(bytes(data))
    assert records == ["T0 START 4", "T0 FAULT 4 FIXUP_BOUNDS", "T0 CLEAN 0 0", "T0 END"]
    return result


def row(name, data):
    return f"{name} {len(data)} {hashlib.sha256(data).hexdigest()}\n".encode()


def compare(case, inputs, actual):
    rows = actual.splitlines(keepends=True)
    for name, data in inputs.items():
        expected = row(name, data)
        observed = rows.pop(0) if rows else b""
        if observed != expected:
            raise ValueError(f"{case}/{name} expected {expected!r}, got {observed!r}")
    assert not rows, rows


def boot(elf, label, log):
    challenge, lines = run(elf, log)
    results = outputs(lines)
    print(json.dumps(dict(v=0, case=label, challenge=challenge,
                          elf_sha256=hashlib.sha256(elf.read_bytes()).hexdigest(),
                          stdout=[data.decode("ascii") for data in results])), flush=True)
    return challenge, results


def check(work, manifest, case):
    label = case["id"]
    inputs = {"stdin": bytes.fromhex(case["stdin_hex"])}
    store = work / "images"
    (store / "stdin.bin").write_bytes(inputs["stdin"])
    files = case["fixtures"]
    if files:
        fixture, = files
        assert fixture["path"] == "in.json" and fixture["path"] in case["argv"]
        inputs["in.json"] = bytes.fromhex(fixture["hex"])
        packed = store / "data.bin"
        packed.write_bytes(inputs["in.json"])
    elf = build(work, manifest, files)
    challenges = set()
    for i in range(2):
        challenge, results = boot(elf, label, work / f"boot-{i}.log")
        challenges.add(challenge)
        for actual in results:
            compare(label, inputs, actual)
    assert len(challenges) == 2
    print(f"PASS {label} two boots, two slides", actual.decode().strip(), flush=True)

    if files:
        changed = bytearray(packed.read_bytes())
        changed[0] ^= 1
        packed.write_bytes(changed)
        mutant = build(work, manifest, files)
        _, results = boot(mutant, label + "-changed", work / "changed.log")
        for actual in results:
            compare(label, {**inputs, "in.json": changed}, actual)
            try:
                compare(label, inputs, actual)
            except ValueError as error:
                assert str(error).startswith(f"{label}/in.json expected ")
                print("REJECT", error, flush=True)
            else:
                raise AssertionError("corrupt fixture accepted")


def main(work):
    raw = MANIFEST.read_bytes()
    corpus = json.loads(raw)
    assert corpus["v"] == 0 and corpus["corpus"] == "primary"
    ids = [case["id"] for case in corpus["cases"]]
    assert len(ids) == len(set(ids)) and {"slurp-file", "fail-missing-file"} <= set(ids)
    digest = hashlib.sha256(raw).hexdigest()
    print("D01 SHA-256", digest, flush=True)
    assert digest == "5ef8dc5e70c4d5fd621a11dd50421c4622ff38f6c5905d86e3ebf537b43dc584", (
        "review updated public inputs and fixture names before running"
    )
    manifest = prepare(work)
    for case in corpus["cases"]:
        check(work, manifest, case)
    assert any(case["fixtures"] for case in corpus["cases"])
    print(f"PASS {len(ids)} cases plus one-byte control")


if __name__ == "__main__":
    main(Path(sys.argv[1]))
