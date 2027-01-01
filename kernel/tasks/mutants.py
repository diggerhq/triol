#!/usr/bin/env python3
"""Negative controls: plant one bug at a time in a scratch copy and require a test to fail.
Usage: A04_DIR=<dir> python3 kernel/tasks/mutants.py   (exits 1 if any mutant survives)"""
import os, shutil, subprocess, sys, tempfile
src = os.path.dirname(os.path.abspath(__file__))
L, C, H = "src/launch.rs", "src/check.rs", "src/handles.rs"
muts = [
 ("no rollback on failure", L, "        return match space.destroy(frames, hw) {", "        return match Ok::<(), tirol_memory::Error>(()) {"),
 ("plan checks skipped", L, "    check(plan, image.len() as u64, cfg, g, P).map_err(Error::Rejected)?;\n", ""),
 ("x1 not 16", L, "    frame.x[1] = CHALLENGE_LEN as u64;", "    frame.x[1] = 15;"),
 ("x0 not the challenge", L, "    frame.x[0] = chal;", "    frame.x[0] = chal + 16;"),
 ("SP misaligned", L, "TrapFrame::new_user(plan.pc(), cfg.stack_top)", "TrapFrame::new_user(plan.pc(), cfg.stack_top - 8)"),
 ("user SPSR not kernel-owned", L, "    frame.x[1] = CHALLENGE_LEN as u64;", "    frame.x[1] = CHALLENGE_LEN as u64;\n    frame.spsr_el1 = 0x3c5;"),
 ("mapped at final permission before load", L, "            let stage = if max.read() { Perm::R } else { Perm::NONE };\n            space\n                .map_zeroed", "            let stage = perms(s).unwrap().0;\n            space\n                .map_zeroed"),
 ("final protection skipped", L, "            if init != stage {", "            if false && init != stage {"),
 ("no guard page", L, "        space.map_guard(guard, page).map_err(|e| (Step::Guard, e))?;\n", "        let _ = guard;\n"),
 ("challenge not copied", L, "            .kernel_write(mem, hw, chal, challenge)", "            .kernel_write(mem, hw, chal, &[])"),
 ("challenge writable", L, "            .map_zeroed(frames, mem, hw, chal, page, Perm::R, Perm::R)", "            .map_zeroed(frames, mem, hw, chal, page, Perm::RW, Perm::RW)"),
 ("file bytes not loaded", L, "                .kernel_write(mem, hw, s.va, bytes)", "                .kernel_write(mem, hw, s.va, &bytes[..0])"),
 ("reserved overlap unchecked", C, "            || reserved.iter().any(|&r| s.va < r + page && r < end);", ";"),
 ("image length unchecked", C, "        if file_end > image_len || s.file_size > s.memory_size {", "        if s.file_size > s.memory_size {"),
 ("entry permission unchecked", C, "            s.initial & 4 != 0\n", "            true\n"),
 ("budget off by one", C, "    if pages > cfg.max_pages as u64", "    if pages > cfg.max_pages as u64 + 1"),
 ("window unchecked", C, "        if s.va < cfg.window.lo || end > cfg.window.hi {", "        if s.va < cfg.window.lo {"),
 ("challenge may share the stack", C, " || chal == stack || chal == guard", ""),
 ("close order not ascending", H, "        for (i, s) in self.slots.iter_mut().enumerate() {", "        for (i, s) in self.slots.iter_mut().enumerate().rev() {"),
 ("exit keeps descriptors open", H, "                *s = Handle::Closed;\n                out[n]", "                out[n]"),
]
work = tempfile.mkdtemp(prefix="b05-mutants-")
for dep in ("image", "memory", "traps"):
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
