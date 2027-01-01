"""B04 mutation sweep against A05: copy kernel/image to a scratch directory, break one check at
a time (removed checks and off-by-one boundaries, chosen by B04), rebuild the adapter and
require the B04 catalogue plus a short fuzz run to report a failure. Never touches the tree.

    python3 -m images.mutants [--seeds N]      # from qa/
"""

import argparse
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile

from . import run

ROOT = pathlib.Path(__file__).resolve().parents[2]

# Equivalent mutants: no input can tell them apart from the original. va-low: VAs must be
# 16 KiB aligned, so "va < PAGE" and "va < 1" both mean va == 0.
EQUIVALENT = {"va-low"}

# (name, exact text in kernel/image/src/lib.rs, replacement)
MUTANTS = [
    ("magic", "!= MAGIC", "== 0"),
    ("cpu", "word(bytes, 4)? != ARM64", "false"),
    ("subtype", "|| word(bytes, 8)? != 0", ""),
    ("filetype", "word(bytes, 12)? != EXECUTE ||", ""),
    ("flags", "word(bytes, 24)? & !1 != 0", "false"),
    ("reserved", "|| word(bytes, 28)? != 0", ""),
    ("ncmds-max", "!(2..=MAX_SEGMENTS + 1).contains(&n)", "!(2..=MAX_SEGMENTS + 2).contains(&n)"),
    ("cmdsize-min", "len < 8 ||", ""),
    ("cmdsize-8", "|| len % 8 != 0", ""),
    ("cmdsize-end", "|| len > cmds.len()", "|| len > cmds.len() + 8"),
    ("trailing", "if !cmds.is_empty() {", "if false {"),
    ("seg-cmdsize", "cmd.len() != 72 ||", "cmd.len() < 72 ||"),
    ("seg-nsects", "|| word(cmd, 64)? != 0", ""),
    ("seg-flags", "|| word(cmd, 68)? != 0", ""),
    ("align-va", "s.va % PAGE != 0 ||", ""),
    ("align-fileoff", "|| s.file_offset % PAGE != 0", ""),
    ("align-mem", "|| s.memory_size % PAGE != 0", ""),
    ("va-low", "s.va < PAGE\n", "s.va < 1\n"),
    ("va-top-boundary", "|| end > 1 << 47", "|| end > (1 << 47) + PAGE"),
    ("mem-zero", "|| s.memory_size == 0", ""),
    ("file>mem", "|| s.file_size > s.memory_size", ""),
    ("eof-boundary", "|| last > file_len", "|| last > file_len + 1"),
    ("perm-bits", "s.maximum & !7 != 0 ||", ""),
    ("perm-subset", "|| s.initial & !s.maximum != 0", ""),
    ("perm-wx", "|| s.maximum & (W | X) == (W | X)", ""),
    ("limit-bytes", "mapped > MAX_MAPPED_BYTES", "mapped > MAX_MAPPED_BYTES + PAGE"),
    ("limit-count", "|| plan.count == MAX_SEGMENTS", "|| false"),
    ("overlap-edge", "if s.va < old.va + old.memory_size && old.va < s.va + s.memory_size {",
     "if s.va + PAGE < old.va + old.memory_size && old.va + PAGE < s.va + s.memory_size {"),
    ("thread-dup", "entry.is_some()\n                    ||", ""),
    ("thread-size", "|| len != 16 + 4 * STATE_WORDS as usize", ""),
    ("thread-flavor", "|| word(cmd, 8)? != ARM_THREAD_STATE64", ""),
    ("thread-count", "|| word(cmd, 12)? != STATE_WORDS", ""),
    ("unknown-cmd", "other => return Err(Error::UnsupportedCommand(other)),", "_ => {}"),
    ("entry-align", "pc % 4 != 0\n        ||", ""),
    ("entry-x", "s.initial & X != 0\n                &&", "s.maximum & X != 0\n                &&"),
    ("entry-initialized", "&& pc - s.va < s.file_size", "&& pc - s.va < s.memory_size"),
    ("entry-4-bytes", "&& s.file_size - (pc - s.va) >= 4", ""),
    ("entry-header", "&& s.file_offset + (pc - s.va) >= end as u64", ""),
]


def main(argv=None):
    ap = argparse.ArgumentParser()
    ap.add_argument("--seeds", type=int, default=2)
    ap.add_argument("--per-seed", type=int, default=500)
    a = ap.parse_args(argv)
    tmp = tempfile.mkdtemp(prefix="tirol-b04-mut-")
    crate = pathlib.Path(tmp, "image")
    shutil.copytree(ROOT / "kernel/image", crate, ignore=shutil.ignore_patterns("target"))
    src = crate / "src/lib.rs"
    orig = src.read_text()
    body, tests = orig.split("#[cfg(test)]", 1)
    target = os.path.join(tmp, "target")
    results = []
    try:
        for name, old, new in MUTANTS:
            if body.count(old) != 1:
                results.append((name, "MISSING", f"pattern not found once: {old!r}"))
                continue
            src.write_text(body.replace(old, new, 1) + "#[cfg(test)]" + tests)
            b = subprocess.run(["cargo", "build", "-q", "--offline", "--example", "plan", "--target-dir", target],
                               cwd=crate, capture_output=True, text=True)
            if b.returncode:
                results.append((name, "BUILD-ERROR", b.stderr.strip().splitlines()[-1]))
                continue
            adapter = os.path.join(target, "debug/examples/plan")
            log = run.Log()
            with tempfile.TemporaryDirectory() as w:
                run.check_catalogue(adapter, w, log, [])
                if a.seeds:
                    run.fuzz(adapter, w, log, a.seeds, a.per_seed, w)
            first = log.failures[0] if log.failures else ""
            results.append((name, "killed" if log.failures else "SURVIVED", f"{len(log.failures)} failures; {first[:140]}"))
            print(f"{name:18} {results[-1][1]:9} {results[-1][2]}", flush=True)
    finally:
        shutil.rmtree(tmp)
    bad = [r for r in results if r[1] != "killed" and not (r[1] == "SURVIVED" and r[0] in EQUIVALENT)]
    for r in bad:
        if r[1] != "SURVIVED":
            print(f"{r[0]:18} {r[1]:9} {r[2]}")
    print(f"mutants: {len(results)}, killed: {sum(r[1] == 'killed' for r in results)}, "
          f"equivalent: {sorted(EQUIVALENT)}, not killed otherwise: {len(bad)}")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
