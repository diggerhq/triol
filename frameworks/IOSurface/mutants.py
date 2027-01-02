#!/usr/bin/env python3
"""Negative controls: plant one bug at a time in a scratch copy and require a test to fail.
Usage: python3 frameworks/IOSurface/mutants.py   (exits 1 if any mutant survives)"""
import os, shutil, subprocess, sys, tempfile
src = os.path.dirname(os.path.abspath(__file__))
work = tempfile.mkdtemp(prefix="q06-mutants-")
os.makedirs(os.path.join(work, "frameworks"))
os.symlink(os.path.join(src, "..", "..", "kernel"), os.path.join(work, "kernel"))
muts = [
 ("write allowed under a read-only lock", "src/root.rs", "        if self.read_only_locked(s) {\n            return io(K_IO_RETURN_NOT_PERMITTED);", "        if false {\n            return io(K_IO_RETURN_NOT_PERMITTED);"),
 ("read-only lock refusal has the wrong code", "src/root.rs", "            return io(K_IO_RETURN_NOT_PERMITTED);", "            return io(K_IO_RETURN_BAD_ARGUMENT);"),
 ("read-only lock counted as read-write", "src/root.rs", "        let n = if options & K_IOSURFACE_LOCK_READ_ONLY != 0 {\n            &mut hd.ro", "        let n = if false {\n            &mut hd.ro"),
 ("non-global surface found by id", "src/root.rs", "        if !self.surf(s).global && self.handle(c.task, id).is_none() {", "        if false {"),
 ("rw unlock does not bump the seed", "src/root.rs", "            sf.seed = sf.seed.wrapping_add(1);", "            sf.seed = sf.seed.wrapping_add(0);"),
 ("unlock without a lock accepted", "src/root.rs", "        if *n == 0 {\n            return io(K_IO_RETURN_BAD_ARGUMENT);", "        if false {\n            return io(K_IO_RETURN_BAD_ARGUMENT);"),
 ("mapping copied, not shared", "src/root.rs", "            Some(sf.entry),\n            0,\n            false,", "            Some(sf.entry),\n            0,\n            true,"),
 ("mapping not tagged", "src/root.rs", "VM_FLAGS_ANYWHERE | vm_make_tag(VM_MEMORY_IOSURFACE)", "VM_FLAGS_ANYWHERE"),
 ("any port resolves to a surface", "src/root.rs", ".position(|s| s.is_some_and(|s| s.port == Some(mine)));", ".position(|s| s.is_some_and(|s| s.port.is_some() || mine == 0));"),
 ("lookup_port leaks a right in the service space", "src/root.rs", "        ipc.deallocate(self.server, mine);\n", ""),
 ("port does not pin the surface", "src/root.rs", "        if used || sf.port.is_some() {", "        if used {"),
 ("last release leaks the memory entry", "src/root.rs", "        self.surfaces[s] = None;\n        vm.entry_release(env, sf.entry)?;\n        Ok(())", "        self.surfaces[s] = None;\n        Ok(())"),
 ("range check off by one", "src/root.rs", "            Some(end) if end <= size => Ok(()),", "            Some(end) if end <= size + 1 => Ok(()),"),
 # Plane offsets are aligned too, but aligned rows already make every plane size a
 # multiple of ROW_ALIGN, so dropping that alignment is an equivalent mutant.
 ("rows not aligned", "src/format.rs", "                align(min, ROW_ALIGN).ok_or(LayoutErr::Bad)?", "                min"),
 ("chroma plane not subsampled", "src/format.rs", "            let h = height.div_ceil(1 << pf.vshift);", "            let h = height;"),
]
missed = 0
for name, f, a, b in muts:
    d = os.path.join(work, "frameworks", "IOSurface")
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
