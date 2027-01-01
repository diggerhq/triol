"""Time the starter kernel, including the cost of seeing a new serial marker."""
import argparse
import json
import os
from pathlib import Path
import platform
import shutil
import statistics
import subprocess
import tempfile
from time import perf_counter

from qa.runner.boot import run_boot

ROOT = Path(__file__).resolve().parents[1]
TARGET = "aarch64-unknown-none-softfloat"


def version(exe):
    return subprocess.check_output([exe, "--version"], text=True, cwd=ROOT).splitlines()[0]


def sample(count):
    with tempfile.TemporaryDirectory(prefix="tirol-bench-") as tmp:
        crate = Path(tmp) / "boot"
        shutil.copytree(ROOT / "kernel/boot", crate, ignore=shutil.ignore_patterns("target"))
        source = crate / "src/main.rs"
        original = source.read_text()
        sentinel = r'"TIROL READY\n"'
        if original.count(sentinel) != 1:
            raise SystemExit("Update the benchmark's READY marker for this revision")
        output = Path(tmp) / "target"
        elf = output / TARGET / "debug/tirol-boot"
        command = ["cargo", "build", "--quiet", "--locked", "--offline", "--target", TARGET,
                   "--target-dir", str(output), "--manifest-path", str(crate / "Cargo.toml")]

        def build():
            subprocess.run(command, cwd=ROOT, check=True)

        start = perf_counter()
        build()
        clean = perf_counter() - start
        run_boot(elf)
        edits = []
        noops = []
        totals = []
        for index in range(1, count + 1):
            start = perf_counter()
            build()
            noops.append(perf_counter() - start)
            end = f"TIROL READY {index:04d}"
            changed = original.replace(sentinel, '"' + end + r'\n"')
            start = perf_counter()
            source.write_text(changed)
            build()
            edits.append(perf_counter() - start)
            run_boot(elf, terminal=end)
            totals.append(perf_counter() - start)
        return {
            "host": platform.system() + " " + platform.machine(),
            "rustc": version("rustc"), "cargo": version("cargo"),
            "qemu": version(os.environ.get("QEMU", "qemu-system-aarch64")),
            "machine": os.environ.get("TIROL_MACHINE", "virt-8.2"),
            "samples": count, "clean_dev_build_ms": round(clean * 1000, 2),
            **{key + "_median_ms": round(statistics.median(values) * 1000, 2)
               for key, values in (("noop", noops), ("edit_build", edits),
                                   ("edit_through_boot", totals))},
            "series_ms": {key: [round(v * 1000, 2) for v in values]
                          for key, values in (("noop", noops), ("edit_build", edits),
                                              ("edit_through_boot", totals))},
        }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--runs", type=int, default=10)
    args = parser.parse_args()
    if args.runs < 1:
        parser.error("--runs must be positive")
    print(json.dumps(sample(args.runs), indent=2))
