"""Local-only C01 comparison. Never export images, transcripts or build directories."""

import argparse
import contextlib
import hashlib
import json
import os
import resource
import subprocess
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from grade import check, entry, grade, inputs, signing
from observe import instrument, replace

REPO = Path(__file__).resolve().parents[2]
SHARED = "f611ccee435f58467bc73b67c05532c97c60a4c3"
BASE = "b4dae4d50a2b45aaabbb84ebc4e250ca697287ef"
VERIFIER = "49a6036bf38cb617cd753d7ba3ebcb1deced2ed5"
LAB = "9368d5d0f0158d1dc64376f463a239426849f442"


def call(*args):
    subprocess.run(
        args, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL
    )


def extract(revision, *paths):
    call("git", "-C", REPO, "archive", "-o", Path.cwd() / "base.tar", revision, *paths)
    call("tar", "xf", "base.tar")


def compare(tmp, path, observed, shared):
    os.chdir(tmp)
    fixtures = tmp / "images"
    os.environ.update(
        TMPDIR=str(tmp),
        CARGO_INCREMENTAL="0",
        RUSTC_WRAPPER="",
        RUSTC_WORKSPACE_WRAPPER="",
        CARGO_TARGET_DIR=str(tmp / "target"),
        TIROL_C06_FIXTURES=str(fixtures),
    )
    tempfile.tempdir = str(tmp)
    extract(SHARED if shared else BASE)
    # Validate both frozen capture summaries before any build or private input.
    call(sys.executable, "fixtures/native/native.py", "verify")
    if not shared:
        extract(VERIFIER, "kernel/codesign/src", "kernel/codesign/Cargo.toml")
        extract(LAB, "integration/signature-lab/enforce.patch")
    sys.path.insert(0, str(tmp))
    from integration.dynamic.tools.diag import diag, images, run

    if shared:
        from reproduce import TARGET, adapt
    else:
        from integration.native.reproduce import TARGET, adapt

    kernel = Path("integration/dynamic/kernel")
    src = kernel / "src/guest.rs"
    if not shared:
        original = src.read_text()
        call("git", "apply", "integration/signature-lab/enforce.patch")
        # Omit all public injection and fixture selection logic.
        src.write_text(original)
    elf = tmp / "target" / TARGET / "debug/tirol-dynamic"

    def build(features="diag"):
        call(
            "cargo",
            "build",
            "--locked",
            "--offline",
            "--target",
            TARGET,
            "--manifest-path",
            kernel / "Cargo.toml",
            "--features",
            features,
        )

    call("sh", "integration/dynamic/fixtures/build.sh", fixtures)
    build()
    call(
        sys.executable,
        "integration/dynamic/tools/diag.py",
        "dynamic",
        elf,
        "--log",
        "public.log",
    )
    adapt(src)
    native = Path("fixtures/native")
    sha = json.loads((native / "manifest.json").read_text())["artifact"]["sha256"]
    probe = path.read_bytes()
    check(hashlib.sha256(probe).hexdigest() == sha, "artifact")
    (fixtures / "c06prog").write_bytes(probe)

    def replay():
        check(probe in elf.read_bytes(), "embedded bytes")
        with (
            open(os.devnull, "w") as out,
            contextlib.redirect_stderr(out),
            contextlib.redirect_stdout(out),
        ):
            _, lines = run(elf, os.devnull)
        check(lines[-2:] == ["T0 CLEAN 0 0", "T0 END"], "cleanup")
        for n, reason, detail in [
            (3, "MISSING_DYLIB", "MissingDylib"),
            (4, "IMAGE_OVERLAP", "ImageOverlap"),
        ]:
            errors = [
                l for l in lines if l.startswith(f"TIROL DIAG REFUSED launch={n} ")
            ]
            check(
                len(errors) == 1
                and detail in errors[0]
                and f"T0 FAULT {n} {reason}" in lines
                and not diag(lines, "SVC", n)
                and not diag(lines, "MAIN", n),
                "control",
            )
        return lines

    build()
    for _ in range(2):
        lines = replay()
        check(
            not diag(lines, "LAUNCH") and not diag(lines, "SVC"), "default publication"
        )
        for n in (1, 2):
            check(
                any(
                    l.startswith(f"TIROL DIAG REFUSED launch={n} ")
                    and 'UnsupportedCommand { image: "/bin/probe", cmd: 29 }' in l
                    for l in lines
                ),
                "default refusal",
            )
    if shared:
        template = src.read_text()
    else:
        template = replace(
            src.read_text(),
            "launch_protected(",
            "tirol_start::launch::launch_protected_enforced(",
        )
        template = replace(
            template,
            "seed_guard,\n            )",
            "seed_guard, &mut tirol_start::launch::Report::default(),\n            )",
        )
    if observed:
        template = instrument(template)
        call("sh", "runtime/start/guest/build.sh", fixtures)
    cases = json.loads((native / "cases.json").read_text())["cases"]
    check(len(cases) == len({c["id"] for c in cases}) == 20, "case count")
    comparisons = 0
    for index, case in enumerate(cases, 1):
        args, data = inputs(case)
        src.write_text(replace(template, 'let args = ["probe"];', args))
        stdin = bytes.fromhex(case["stdin_hex"])
        flags = ["diag", "enforce-main"] if shared else ["diag"]
        for payload, name, feature in [
            (data, "data.bin", "file-fixture"),
            (stdin or None, "stdin.bin", "stdin-fixture"),
        ]:
            (fixtures / name).unlink(missing_ok=True)
            if payload is not None:
                (fixtures / name).write_bytes(payload)
                flags.append(feature)
        build(",".join(flags))
        ref = json.loads((native / "expected" / (case["id"] + ".json")).read_text())
        check(
            ref["artifact"]["sha256"] == sha and ref["case_id"] == case["id"],
            "reference",
        )
        check(
            all(
                ref["input"][k] == case[k]
                for k in ("argv", "stdin_hex", "env", "fixtures")
            ),
            "input",
        )
        for _ in range(2):
            lines = replay()
            if observed:
                entry(lines, case, diag, images)
            grade(lines, ref["outcome"], diag, images, stdin, observed)
            if shared:
                signing(lines, diag, images, observed)
            comparisons += 2
    return comparisons


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--shared", action="store_true")
    parser.add_argument("--observe", action="store_true")
    parser.add_argument("probe", type=Path)
    options = parser.parse_args()
    if "CI" in os.environ or "GITHUB_ACTIONS" in os.environ:
        sys.exit("Local private runs only")
    os.umask(0o077)
    resource.setrlimit(resource.RLIMIT_CORE, (0, 0))
    try:
        with tempfile.TemporaryDirectory(dir=Path.home()) as directory:
            count = compare(
                Path(directory),
                options.probe.resolve(),
                options.observe,
                options.shared,
            )
    except (Exception, SystemExit) as error:
        sys.exit("Private comparison failed: " + type(error).__name__)
    print(
        "PASS",
        "shared" if options.shared else "isolated",
        "observed" if options.observe else "baseline",
        "20 cases",
        count,
        "guest comparisons",
    )
