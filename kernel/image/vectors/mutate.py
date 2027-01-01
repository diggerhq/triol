#!/usr/bin/env python3
"""Mutation sweep: disable each parser check in a scratch copy of the crate and
require the independent vectors to fail. Never touches the checked-out tree.

    python3 mutate.py [TARGET_DIR]
"""
import pathlib, shutil, subprocess, sys, tempfile
HERE = pathlib.Path(__file__).resolve().parent.parent
tmp = tempfile.mkdtemp(prefix="tirol-image-mut-")
root = pathlib.Path(tmp, "image")
shutil.copytree(HERE, root, ignore=shutil.ignore_patterns("target"))
target = sys.argv[1] + "-mut" if len(sys.argv) > 1 else str(pathlib.Path(tmp, "target"))
src = root/"src/lib.rs"; orig = src.read_text()
body, tests = orig.split("#[cfg(test)]", 1)
M = [
 ("magic",       "!= MAGIC", "== 0"),
 ("cpu",         "word(bytes, 4)? != ARM64", "false"),
 ("subtype",     "|| word(bytes, 8)? != 0", ""),
 ("flags",       "word(bytes, 24)? & !1 != 0", "false"),
 ("filetype",    "word(bytes, 12)? != EXECUTE ||", ""),
 ("ncmds",       "!(2..=MAX_SEGMENTS + 1).contains(&n)", "n == 0"),
 ("cmdsize8",    "|| len % 8 != 0", ""),
 ("trailing",    "if !cmds.is_empty() {", "if false {"),
 ("sections",    "|| word(cmd, 64)? != 0", ""),
 ("align",       "s.va % PAGE != 0 ||", ""),
 ("va_low",      "s.va < PAGE\n        ||", ""),
 ("va_top",      "|| end > 1 << 47", ""),
 ("memzero",     "|| s.memory_size == 0", ""),
 ("file>mem",    "|| s.file_size > s.memory_size", ""),
 ("eof",         "|| last > file_len", ""),
 ("wx",          "|| s.maximum & (W | X) == (W | X)", ""),
 ("subset",      "|| s.initial & !s.maximum != 0", ""),
 ("permbits",    "s.maximum & !7 != 0 ||", ""),
 ("limit",       "mapped > MAX_MAPPED_BYTES ||", ""),
 ("overlap",     "return Err(Error::Overlap);", "{}"),
 ("thread_dup",  "entry.is_some()\n                    ||", ""),
 ("flavor",      "|| word(cmd, 8)? != ARM_THREAD_STATE64", ""),
 ("unknown_cmd", "other => return Err(Error::UnsupportedCommand(other)),", "_ => {}"),
 ("entry_x",     "s.initial & X != 0\n                &&", ""),
 ("entry_align", "pc % 4 != 0\n        ||", ""),
 ("entry_hdr",   "&& s.file_offset + (pc - s.va) >= end as u64", ""),
 ("entry_init",  "&& s.file_size - (pc - s.va) >= 4", ""),
]
survived = 0
for name, a, b in M:
    assert a in body, name
    src.write_text(body.replace(a, b, 1) + "#[cfg(test)]" + tests)
    r = subprocess.run(["cargo","test","-q","--offline","--lib","--target-dir",target,"tests::vectors"],
                       cwd=root, capture_output=True, text=True)
    out = r.stdout + r.stderr
    line = next((l for l in out.splitlines() if " failed:" in l and " of " in l), "")
    status = "killed" if r.returncode else "SURVIVED"
    if "error[" in out: status = "build-error"
    print(f"{name:12} {status:9} {line.strip()}")
    survived += status != "killed"
shutil.rmtree(tmp)
print(f"mutations: {len(M)}, not killed: {survived}")
sys.exit(1 if survived else 0)
