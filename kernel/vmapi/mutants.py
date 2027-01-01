#!/usr/bin/env python3
"""Negative controls: plant one bug at a time in a scratch copy and require a test to fail.
Usage: python3 kernel/vmapi/mutants.py   (exits 1 if any mutant survives)"""
import os, shutil, subprocess, sys, tempfile
src = os.path.dirname(os.path.abspath(__file__))
work = tempfile.mkdtemp(prefix="f02-mutants-")
os.makedirs(os.path.join(work, "kernel"))
for dep in ("memory", "mmu", "boot"):  # A06, B01 and the A01 crate B01 needs
    os.symlink(os.path.join(src, "..", dep), os.path.join(work, "kernel", dep))
muts = [
 ("W+X silently drops write", "src/vm.rs", "    Perm::from_bits(bits)", "    Perm::from_bits(if bits == 7 { 5 } else { bits })"),
 ("write does not imply read", "src/vm.rs", "    if bits & 6 != 0 {\n        bits |= 1;", "    if false {\n        bits |= 1;"),
 ("MAP_SHARED silently private", "src/vm.rs", "        if flags & MAP_SHARED != 0 {\n            return Err(unsup(\"vm_map_shared\"));\n        }\n", ""),
 ("unknown flags accepted", "src/vm.rs", "if flags & !KNOWN != 0 || ", "if "),
 ("fixed may cover commpage", "src/vm.rs", "                || self.profile.hits_commpage(addr, end)\n", ""),
 ("fixed replaces loader pages", "src/vm.rs", "            if t.kind != Kind::Anon {\n                return Err(unsup(\"vm_fixed_overlap\"));\n            }\n", ""),
 ("fixed replace without capacity check", "src/vm.rs", "        if P - self.used() + existing < pages || frames.available() + existing < pages {", "        if false {"),
 ("first fit ignores commpage", "src/vm.rs", "            if self.profile.hits_commpage(at, end) {\n                at = self.profile.commpage.1;\n                continue;\n            }\n", ""),
 ("munmap frees loader pages", "src/vm.rs", "        if self.tagged_in(addr, end).any(|t| t.kind != Kind::Anon) {\n            return Err(unsup(\"vm_unmap_fixed\"));\n        }\n", ""),
 ("mprotect W<->X flip reported as EACCES", "src/vm.rs", "                Some(t) if t.kind == Kind::Anon => return Err(unsup(\"vm_protect_wx\")),\n", ""),
 ("munmap leaves stale page tags", "src/vm.rs", "            if r.is_ok() {\n                self.clear_tag(page);", "            if r.is_ok() {\n"),
 ("zero length mmap maps a page", "src/vm.rs", "        if len == 0 {\n            // The reference", "        if len == u64::MAX {\n            // The reference"),
 ("clock clamps backwards counter", "src/clock.rs", "        if t < self.last {\n            return Err(", "        if t < self.last {\n            return Ok(self.last);\n            #[allow(unreachable_code)]\n            return Err("),
 ("hard-coded Apple timebase", "src/clock.rs", "    let g = gcd(NS_PER_S, hz);\n    let (n, d) = (NS_PER_S / g, hz / g);", "    let (n, d) = (125u64, 3u64 + 0 * hz);"),
 ("invented wall clock", "src/clock.rs", "let a = self.wall.ok_or(unsup(\"clock_wall\"))?;", "let a = self.wall.unwrap_or(WallAnchor { unix_secs: 0, at: 0 });"),
 ("tv_sec not narrowed", "src/clock.rs", "sec: secs as u32 as i64,", "sec: secs as i64,"),
 ("fake hw.model", "src/sysctl.rs", "        Src::No(\"sysctl_hw_model\"),", "        Src::Machine,"),
 ("MIB pagesize answers quad", "src/sysctl.rs", "        if by_mib && e.mib_int {", "        if false {"),
 ("short buffer truncates instead of ENOMEM", "src/sysctl.rs", "    if has_old && oldlen < enc.len {", "    if false {"),
 ("write to read-only accepted", "src/sysctl.rs", "    if has_new {\n        // Every value", "    if false {\n        // Every value"),
 ("unknown names silently zero", "src/sysctl.rs", "    let e = TABLE.iter().find(|e| e.name == name).ok_or(UNKNOWN)?;\n    resolve(e, p, false)", "    match TABLE.iter().find(|e| e.name == name) { Some(e) => resolve(e, p, false), None => Ok(Value::Int(0)) }"),
 ("mprotect skips the page tables", "src/vm.rs", "Mmu::protect(mmu, &mut self.space, addr, alen, perm)", "self.space.protect(&mut Nothing, addr, alen, perm)"),
 ("munmap skips the page tables and TLB", "src/vm.rs", "Mmu::unmap(env.mmu, &mut self.space, env.frames, page, size)", "self.space.unmap(env.frames, &mut Nothing, page, size)"),
 ("destroy leaks page tables", "src/vm.rs", "Mmu::destroy(env.mmu, self.space, env.frames, env.tables)", "self.space.destroy(env.frames, &mut Nothing)"),
 ("table granule not checked", "src/vm.rs", "            || env.tables.granule().shift() != profile.page_shift\n", ""),
 ("granule from profile, not register", "src/platform.rs", "                if !tgran16_supported(raw.id_aa64mmfr0_el1) {", "                if false {"),
]
missed = 0
for name, f, a, b in muts:
    d = os.path.join(work, "kernel", "vmapi")
    shutil.rmtree(d, ignore_errors=True)
    shutil.copytree(src, d, ignore=shutil.ignore_patterns("target", "qemu", "evidence"))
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
