#!/usr/bin/env python3
"""Negative controls: plant one bug at a time in a scratch copy and require a test to fail.
Usage: python3 kernel/signals/mutants.py   (exits 1 if any mutant survives)"""
import os, shutil, subprocess, sys, tempfile
src = os.path.dirname(os.path.abspath(__file__))
work = tempfile.mkdtemp(prefix="k03-mutants-")
muts = [
 ("deliver highest signal first", "src/proc.rs", "(d != 0).then(|| d.trailing_zeros() + 1)", "(d != 0).then(|| 32 - d.leading_zeros())"),
 ("sigprocmask can block SIGKILL", "src/proc.rs", "            let s = s & !CANTMASK;", "            let s = s;"),
 ("handler runs with its signal unblocked", "src/proc.rs", "            if act.flags & SA_NODEFER == 0 {\n                th.mask |= sigbit(sig);", "            if false {\n                th.mask |= sigbit(sig);"),
 ("SA_RESETHAND ignored", "src/proc.rs", "            if act.flags & SA_RESETHAND != 0 {", "            if false {"),
 ("ignored signal still posted", "src/proc.rs", "if !valid_sig(sig) || !self.live(t) || self.ignored(sig) {", "if !valid_sig(sig) || !self.live(t) {"),
 ("frame not on the alternate stack", "src/proc.rs", "            th.onstack = true;\n", ""),
 ("sigreturn accepts any token", "src/proc.rs", "        if token != uctx ^ self.salt {", "        if false {"),
 ("sigreturn restores SIGKILL mask", "src/proc.rs", "        th.mask = get32(&u, UC_SIGMASK) & !CANTMASK;", "        th.mask = get32(&u, UC_SIGMASK);"),
 ("exception ports skip the thread level", "src/exc.rs", "            level: THREAD,", "            level: TASK,"),
 ("invalid exception mask accepted", "src/exc.rs", "    if mask & !EXC_MASK_VALID != 0 {", "    if false {"),
 ("bad access always SIGBUS", "src/exc.rs", "EXC_BAD_ACCESS if code == i64::from(KERN_INVALID_ADDRESS) => (SIGSEGV, SEGV_MAPERR),", "EXC_BAD_ACCESS if false => (SIGSEGV, SEGV_MAPERR),"),
 ("si_addr from the wrong field", "src/exc.rs", "        addr: subcode as u64,", "        addr: code as u64,"),
]
missed = 0
for name, f, a, b in muts:
    d = os.path.join(work, "signals")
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
