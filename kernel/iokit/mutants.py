#!/usr/bin/env python3
"""Negative controls: plant one bug at a time in a scratch copy and require a test to fail.
Usage: python3 kernel/iokit/mutants.py   (exits 1 if any mutant survives)"""
import os, shutil, subprocess, sys, tempfile
src = os.path.dirname(os.path.abspath(__file__))
work = tempfile.mkdtemp(prefix="k07-mutants-")
os.makedirs(os.path.join(work, "kernel"))
os.makedirs(os.path.join(work, "runtime"))
os.symlink(os.path.join(src, "..", "..", "runtime", "mig"), os.path.join(work, "runtime", "mig"))  # F05
muts = [
 ("unsupported selector reports success", "src/server.rs", "        self.what = Some(w);\n        Out::Error(KIO_RETURN_UNSUPPORTED)", "        self.what = Some(w);\n        Out::Error(KIO_RETURN_SUCCESS)"),
 ("unsupported path not logged", "src/server.rs", "        self.what = Some(w);\n", ""),
 ("matching ignores class", "src/matching.rs", "        n.conforms_to(class)\n", "        true\n"),
 ("serial becomes OSData", "src/registry.rs", "(\"IOPlatformSerialNumber\", Value::Str(SERIAL))", "(\"IOPlatformSerialNumber\", Value::Data(SERIAL.as_bytes()))"),
 ("model becomes OSString", "src/registry.rs", "(\"model\", Value::Data(MODEL))", "(\"model\", Value::Str(\"Tirol1,1\"))"),
 ("main routines on any port", "src/server.rs", "                if kind != Kind::Main {\n                    return cx.error(KIO_RETURN_NOT_PRIVILEGED);", "                if false {\n                    return cx.error(KIO_RETURN_NOT_PRIVILEGED);"),
 ("open for a foreign task", "src/server.rs", "let result = if !env.is_own_task_port(task_name) {", "let result = if false {"),
 ("closed connection still callable", "src/server.rs", "    if closed {\n        return cx.error(KIO_RETURN_NOT_OPEN);", "    if false {\n        return cx.error(KIO_RETURN_NOT_OPEN);"),
 ("freed name keeps its generation", "src/server.rs", "            o.kind = Kind::Free;\n            o.gen = o.gen.wrapping_add(GEN_STEP);", "            o.kind = Kind::Free;"),
]
missed = 0
for name, f, a, b in muts:
    d = os.path.join(work, "kernel", "iokit")
    shutil.rmtree(d, ignore_errors=True)
    shutil.copytree(src, d, ignore=shutil.ignore_patterns("target", "build", "qemu"))
    p = os.path.join(d, f); s = open(p).read()
    assert s.count(a) >= 1, name
    open(p, "w").write(s.replace(a, b, 1))
    r = subprocess.run(["cargo", "test", "--locked", "--no-fail-fast"], cwd=d, capture_output=True, text=True,
                       env={**os.environ, "CARGO_TARGET_DIR": os.path.join(work, "target")})
    failed = [l.split()[1] for l in r.stdout.splitlines() if l.startswith("test ") and l.endswith("FAILED")]
    print(f"{'CAUGHT' if r.returncode else 'MISSED'} | {name} | {', '.join(failed) or r.stderr[-300:]}")
    missed += r.returncode == 0
shutil.rmtree(work, ignore_errors=True)
sys.exit(1 if missed else 0)
