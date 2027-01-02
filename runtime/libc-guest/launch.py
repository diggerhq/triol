"""Specialize a disposable C06 kernel for one fixed-address, dependency-free image."""
import json
import os
from pathlib import Path
import struct
import subprocess
import sys

if Path(".git").exists() or not Path(".l056-stage").exists():
    raise SystemExit("run check.sh in a disposable staging directory")
image = Path(sys.argv[1]).resolve()
kernel = Path("integration/dynamic/kernel")
src = kernel / "src/guest.rs"
original = src.read_text()
build = (kernel / "build.rs").read_text()
data = image.read_bytes()
meta = json.loads(image.with_suffix(".json").read_text())
assert struct.unpack_from("<3I", data) == (0xfeedfacf, 0x100000c, 0)
assert struct.unpack_from("<I", data, 12)[0] == 2
maps = []
off = 32
for _ in range(struct.unpack_from("<I", data, 16)[0]):
    cmd, size = struct.unpack_from("<II", data, off)
    assert size >= 8 and off + size <= len(data)
    if cmd == 0x19:
        name, va, length, pos, count, _, perm = struct.unpack_from("<16s4QII", data, off+8)
        if name.rstrip(b"\0") not in (b"__PAGEZERO", b"__LINKEDIT", b"__MISSING"):
            assert perm in (1, 3, 5) and count <= length and pos+count <= len(data)
            assert va % 16384 == length % 16384 == 0
            maps.append((va, length, pos, pos+count, perm))
    assert cmd not in (0xc, 0x80000018, 0x8000001f, 0x80000023)
    off += size
assert any(v <= meta["entry"] < v+b-a and p == 5 for v, _, a, b, p in maps)
table = ", ".join(map(str, maps))
traps = "".join(f'{pc} => out!("T0 UNSUPPORTED 1 {sym}"),\n'
                for pc, sym in meta["traps"].items())
s = original

def splice(begin, end, replacement):
    global s
    i = s.index(begin)
    s = s[:i] + replacement + s[s.index(end, i):]

splice("static PROG:", "const SLOTS:", 'static PROG: &[u8] = include_bytes!(env!("IMAGE"));\n')
splice("const MAIN:", "fn hex(", "")
splice("/// A refusal reason", "struct Kernel", "")
splice("struct Rndr;", "impl Kernel", "")
splice("    /// C05 prepares", "        let asid = n", """
    fn prepare(&mut self, n: u32) -> Task<SLOTS> {
""")
splice("        let s = &set", "        let mut space", "")
splice("        Prepared::Task(task)", "        let pid = Pid", """
        task
    }
    fn run(&mut self, n: u32, mut task: Task<SLOTS>) -> usize {
        out!("T0 START {n}");
""")
splice("use tirol_mmu::Mmu;", "use tirol_mmu::{", "")
splice("use tirol_start::", "use tirol_tasks::", "")
s = s.replace("use tirol_launch::{from_prepared, Task};", "use tirol_launch::Task;")

splice("        let slides =", "        let mut be = self.b01();", f"""
        use tirol_memory::Perm;
        let mut hw = Tabled {{cell:self.cell, tables:&mut self.tables}};
        let mut mem = Phys(self.cell);
        for (va,len,a,b,bits) in [{table}] {{
            let perm = Perm::from_bits(bits).unwrap();
            space.map_zeroed(&mut self.frames,&mut mem,&mut hw,va,len,perm,perm).unwrap();
            space.kernel_write(&mut mem,&mut hw,va,&PROG[a..b]).unwrap();
        }}
        let top = 0x700000000u64;
        space.map_guard(top-0x44000,PAGE).unwrap();
        space.map_zeroed(&mut self.frames,&mut mem,&mut hw,top-0x40000,0x40000,
                         Perm::RW,Perm::RW).unwrap();
        assert!(self.cell.borrow().error.is_none());
        let mut frame = TrapFrame::new_user({meta['entry']},top-16);
        frame.x[0] = u64::from_str_radix(&self.arg[..4],16).unwrap();
""")
s = s.replace("from_prepared(n as i32, space, frame, &mut be)",
              "tirol_launch::launch(n as i32, space, frame, 0x600000000, &mut be)")
s = s.replace("let outcome = unsafe { traps::run_user", """
        // B07 mapped this task's TSD. One CPU, one task, no context switch.
        unsafe { tirol_launch::arch::install(&task.el0_regs()) };
        let outcome = unsafe { traps::run_user""")
s = s.replace("r.fault = fault_name", f"""
    // Stub slots are deliberately unmapped, including reads of imported data.
    let address = match info.esr_el1 >> 26 {{
        0x3c => frame.elr_el1,
        0x20 | 0x24 => info.far_el1 & !4095,
        _ => 0,
    }};
    match address {{ {traps} _ => () }}
    if info.esr_el1 & 0xffff == 0x4c06 && info.esr_el1 >> 26 == 0x3c {{
        out!("T0 UNSUPPORTED 1 l06_{{}}", frame.x[16]);
    }}
    r.fault = fault_name""")
splice("    let second = if cfg!", "    let frames = k.live()", """
    let p = k.prepare(1);
    let descriptors = k.run(1, p);
""")
src.write_text(s)
(kernel / "build.rs").write_text(build[:build.index("    // Guest images")] +
    '    println!("cargo:rerun-if-env-changed=IMAGE");\n}\n')
target = "aarch64-unknown-none-softfloat"
try:
    subprocess.run(["cargo", "+1.90.0", "build", "--offline", "--locked", "--target", target,
                    "--manifest-path", kernel/"Cargo.toml", "--target-dir", "target"],
                   env=dict(os.environ, IMAGE=str(image)), check=True)
finally:
    src.write_text(original)
    (kernel / "build.rs").write_text(build)
