#!/usr/bin/env python3
"""Negative controls: plant one bug at a time in a scratch copy and require a test to fail.
Usage: A04_DIR=<dir> python3 kernel/tasks/mutants.py   (exits 1 if any mutant survives)"""
import os, shutil, subprocess, sys, tempfile
src = os.path.dirname(os.path.abspath(__file__))
L, C, H, B = "src/launch.rs", "src/check.rs", "src/handles.rs", "src/backend.rs"
muts = [
 ("no rollback on failure", L, "        return match be.destroy(space) {", "        return match Ok::<(), tirol_memory::Error>(()) {"),
 ("plan checks skipped", L, "    check(plan, image.len() as u64, cfg, g, P).map_err(Error::Rejected)?;\n", ""),
 ("x1 not 16", L, "    frame.x[1] = CHALLENGE_LEN as u64;", "    frame.x[1] = 15;"),
 ("x0 not the challenge", L, "    frame.x[0] = chal;", "    frame.x[0] = chal + 16;"),
 ("SP misaligned", L, "TrapFrame::new_user(plan.pc(), cfg.stack_top)", "TrapFrame::new_user(plan.pc(), cfg.stack_top - 8)"),
 ("user SPSR not kernel-owned", L, "    frame.x[1] = CHALLENGE_LEN as u64;", "    frame.x[1] = CHALLENGE_LEN as u64;\n    frame.spsr_el1 = 0x3c5;"),
 ("mapped at final permission before load", L, "            let stage = if max.read() { Perm::R } else { Perm::NONE };\n            be.map_zeroed", "            let stage = perms(s).unwrap().0;\n            be.map_zeroed"),
 ("final protection skipped", L, "            if init != stage {", "            if false && init != stage {"),
 ("no guard page", L, "        space.map_guard(guard, page).map_err(|e| (Step::Guard, e))?;\n", "        let _ = guard;\n"),
 ("challenge not copied", L, "        be.kernel_write(&space, chal, challenge)", "        be.kernel_write(&space, chal, &[])"),
 ("challenge writable", L, "        be.map_zeroed(&mut space, chal, page, Perm::R, Perm::R)", "        be.map_zeroed(&mut space, chal, page, Perm::RW, Perm::RW)"),
 ("file bytes not loaded", L, "            be.kernel_write(&space, s.va, bytes)", "            be.kernel_write(&space, s.va, &bytes[..0])"),
 ("reserved overlap unchecked", C, "            || reserved.iter().any(|&r| s.va < r + page && r < end);", ";"),
 ("image length unchecked", C, "        if file_end > image_len || s.file_size > s.memory_size {", "        if s.file_size > s.memory_size {"),
 ("entry permission unchecked", C, "            s.initial & 4 != 0\n", "            true\n"),
 ("budget off by one", C, "    if pages > cfg.max_pages as u64", "    if pages > cfg.max_pages as u64 + 1"),
 ("window unchecked", C, "        if s.va < cfg.window.lo || end > cfg.window.hi {", "        if s.va < cfg.window.lo {"),
 ("challenge may share the stack", C, " || chal == stack || chal == guard", ""),
 ("close order not ascending", H, "        for (i, s) in self.slots.iter_mut().enumerate() {", "        for (i, s) in self.slots.iter_mut().enumerate().rev() {"),
 ("exit keeps descriptors open", H, "                *s = Handle::Closed;\n                out[n]", "                out[n]"),
 ("B01: failed create leaks the space", B, "            let r = space.destroy(self.frames, &mut Hw(self.machine));", "            let r: Result<()> = { core::mem::forget(space); Ok(()) };"),
 ("B01: destroy leaves tables", B, "        Mmu::destroy(self.machine, space, self.frames, self.tables)", "        space.destroy(self.frames, &mut Hw(self.machine))"),
 ("B05-1 B01: unmap leaks one frame", B, "        Mmu::unmap(self.machine, space, self.frames, va, len)", "        Mmu::unmap(self.machine, space, self.frames, va, len - self.frames.granule().size())"),
 ("B05-1 A06: unmap does nothing", B, "        space.unmap(self.frames, self.hw, va, len)", "        { let _ = (space, va, len); Ok(()) }"),
 ("B01: map without building tables", B, "        Mmu::map_zeroed(\n            self.machine,\n            space,\n            self.frames,\n            self.tables,\n            va,\n            len,\n            perm,\n            max,\n        )", "        space.map_zeroed(self.frames, &mut tirol_mmu::Phys(self.machine), &mut Hw(self.machine), va, len, perm, max)"),
]
work = tempfile.mkdtemp(prefix="b05-mutants-")
for dep in ("image", "memory", "traps", "mmu", "boot"):
    os.symlink(os.path.join(src, "..", dep), os.path.join(work, dep))
missed = 0
for name, f, a, b in muts:
    d = os.path.join(work, "tasks")
    shutil.rmtree(d, ignore_errors=True)
    shutil.copytree(src, d, ignore=shutil.ignore_patterns("target"))
    p = os.path.join(d, f); s = open(p).read()
    assert s.count(a) == 1, name
    open(p, "w").write(s.replace(a, b, 1))
    r = subprocess.run(["cargo", "test", "--locked", "--no-fail-fast"], cwd=d, capture_output=True, text=True,
                       env={**os.environ, "CARGO_TARGET_DIR": os.path.join(work, "target")})
    failed = [l.split()[1] for l in r.stdout.splitlines() if l.startswith("test ") and l.endswith("FAILED")]
    print(f"{'CAUGHT' if r.returncode else 'MISSED'} | {name} | {', '.join(failed) or r.stderr[-300:]}", flush=True)
    missed += r.returncode == 0
shutil.rmtree(work, ignore_errors=True)
print(f"{len(muts) - missed}/{len(muts)} mutants caught")
sys.exit(1 if missed else 0)
