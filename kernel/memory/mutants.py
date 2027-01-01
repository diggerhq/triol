#!/usr/bin/env python3
"""Negative controls: plant one bug at a time in a scratch copy and require a test to fail.
Usage: python3 kernel/memory/mutants.py   (exits 1 if any mutant survives)"""
import shutil, subprocess, sys, os, tempfile
src = os.path.dirname(os.path.abspath(__file__))
work = tempfile.mkdtemp(prefix="a06-mutants-")
muts = [
 ("no rollback on alloc failure", "src/space.rs", "                        let r = frames.free(self.asid, pa);\n                        debug_assert!(r.is_ok());\n", ""),
 ("no zero-fill", "src/space.rs", "            if let Err(e) = mem.zero(pa, size) {", "            if let Err(e) = mem.zero(pa, 0) {"),
 ("release before invalidation (unmap)", "src/space.rs", "        let mut any = false;\n", "        for page in self.pages(va, end) { if let Some(Slot::Page { pa, .. }) = self.find(page).map(|i| self.slots[i]) { hw.push(Action::FrameReleased { pa }); } }\n        let mut any = false;\n"),
 ("copy before permission check", "src/space.rs", "        self.check(va, data.len() as u64, Access::Write)?;\n        self.pieces(va, data.len(), |pa, r| mem.write(pa, &data[r]))", "        let _ = self.pieces(va, data.len(), |pa, r| mem.write(pa, &data[r]));\n        self.check(va, data.len() as u64, Access::Write)"),
 ("W+X allowed", "src/lib.rs", "        if self.write() && self.exec() {", "        if false {"),
 ("reserved span not rounded outward", "src/frames.rs", "        let start = self.granule.align_down(base);", "        let start = self.granule.align_up(base)?;"),
 ("free by non-owner allowed", "src/frames.rs", "        if self.slots[i] != Slot::Owned(owner) {", "        if self.slots[i] == Slot::Free {"),
 ("destroy leaks frames", "src/space.rs", "                result = result.and(self.release(frames, hw, pa));\n            }\n            self.slots[i] = Slot::Empty;", "                let _ = pa;\n            }\n            self.slots[i] = Slot::Empty;"),
 ("wrapping add in copy check", "src/space.rs", "        let end = va.checked_add(len).ok_or(Error::Range)?;\n        if va < self.layout.lo || end > self.layout.hi {\n            return Err(Error::Range);\n        }\n        let mut page", "        let end = va.wrapping_add(len);\n        let mut page"),
 ("guard mappable", "src/space.rs", "        self.vacant(va, end)?;\n        let count", "        let count"),
]
missed = 0
for name, f, a, b in muts:
    d = os.path.join(work, "w")
    shutil.rmtree(d, ignore_errors=True)
    shutil.copytree(src, d, ignore=shutil.ignore_patterns("target"))
    p = os.path.join(d, f); s = open(p).read()
    assert s.count(a) >= 1, name
    open(p, "w").write(s.replace(a, b, 1))
    r = subprocess.run(["cargo", "+1.90.0", "test", "--locked", "--no-fail-fast"], cwd=d, capture_output=True, text=True,
                       env={**os.environ, "CARGO_TARGET_DIR": os.path.join(work, "target")})
    failed = [l.split()[1] for l in r.stdout.splitlines() if l.startswith("test ") and l.endswith("FAILED")]
    print(f"{'CAUGHT' if r.returncode else 'MISSED'} | {name} | {', '.join(failed) or r.stderr[-300:]}")
    missed += r.returncode == 0
shutil.rmtree(work, ignore_errors=True)
sys.exit(1 if missed else 0)
