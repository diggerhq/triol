#!/usr/bin/env python3
"""Negative controls: plant one bug at a time in a scratch copy and require a test to fail.
Usage: python3 kernel/machvm/mutants.py   (exits 1 if any mutant survives)"""
import os, shutil, subprocess, sys, tempfile
src = os.path.dirname(os.path.abspath(__file__))
work = tempfile.mkdtemp(prefix="k02-mutants-")
os.makedirs(os.path.join(work, "kernel"))
for dep in ("memory", "mmu", "boot", "mach"):  # A06, B01 (+ the A01 crate it needs), F04
    os.symlink(os.path.join(src, "..", dep), os.path.join(work, "kernel", dep))
muts = [
 ("read-only write resolves", "src/vm.rs", "        if !ok {\n            return bad(KERN_PROTECTION_FAILURE);", "        if false {\n            return bad(KERN_PROTECTION_FAILURE);"),
 ("bad access code is not the fault kr", "src/vm.rs", "            return bad(KERN_PROTECTION_FAILURE);", "            return bad(KERN_INVALID_ADDRESS);"),
 ("unmapped fault resolves", "src/vm.rs", "            return bad(KERN_INVALID_ADDRESS);\n        };\n        let ok", "            return Ok(Fault::Resolved);\n        };\n        let ok"),
 ("COW frame mapped writable", "src/vm.rs", "    if cow {\n        b &= !2;", "    if false {\n        b &= !2;"),
 ("write to shared frame does not copy", "src/vm.rs", "            if !write || self.shares(old) == 1 {", "            if true {"),
 ("COW break leaves stale mappings", "src/vm.rs", "            self.unmap_all(env, obj, idx)?;\n            self.pages[i]", "            self.pages[i]"),
 ("freed frame keeps read-only kernel alias", "src/vm.rs", "            env.apply(Action::FrameReleased { pa: p.pa })?;\n", ""),
 ("protect above max allowed", "src/vm.rs", "            if new & e.max != new {\n                return kern(KERN_PROTECTION_FAILURE);", "            if false {\n                return kern(KERN_PROTECTION_FAILURE);"),
 ("set_max leaves cur above max", "src/vm.rs", "                e.max = new;\n                e.prot &= new;", "                e.max = new;"),
 ("memory entry grants more than its rights", "src/vm.rs", "        if (n.prot & max) != max || (n.prot & cur) != cur {", "        if false {"),
 ("W+X accepted", "src/vm.rs", "        return Err(Fail::Unsupported(\"vm_prot_wx\"));", "        return Ok(());"),
 ("user tag dropped", "src/vm.rs", "            tag: (flags >> 24) as u8,", "            tag: 0,"),
 ("region share mode lies", "src/vm.rs", "            shared: share_mode == SM_SHARED,", "            shared: false,"),
 ("entry cap back to K02's 32", "src/vm.rs", "pub const MAX_ENTRIES: usize = 256;", "pub const MAX_ENTRIES: usize = 32;"),
 ("vm_map/allocate skip the entry bound", "src/vm.rs", "        if self.free_entries() < need {", "        if false {"),
 ("clip skips the entry bound", "src/vm.rs", "        if self.clips_needed(m, start, end) > self.free_entries() {", "        if false {"),
 ("kernelrpc acts on foreign task", "src/trap.rs", "    if ipc.task_of_name(task, a[0] as u32) != Some(task) {", "    if ipc.task_of_name(task, a[0] as u32).is_none() {"),
]
missed = 0
for name, f, a, b in muts:
    d = os.path.join(work, "kernel", "machvm")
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
