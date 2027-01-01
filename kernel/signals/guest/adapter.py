"""Adapt a disposable copy of the pinned K03 QEMU harness to C05's launch.bin."""
import struct
import sys
from pathlib import Path

out = Path(sys.argv[1])
src = out / "kernel/signals/qemu/src"
page = 16384


def server_pc(image):
    # Mach-O LC_SYMTAB, nlist_64. build.sh requests a 4 GiB slide.
    off = 32
    for _ in range(struct.unpack_from("<I", image, 16)[0]):
        cmd, size = struct.unpack_from("<II", image, off)
        if cmd == 2:
            sym, count, strings, length = struct.unpack_from("<4I", image, off+8)
            names = image[strings:strings+length]
            for i in range(count):
                name, kind, _, _, value = struct.unpack_from("<IBBHQ", image, sym+16*i)
                if kind == 0xf and names[name:].split(b"\0", 1)[0] == b"_server":
                    return value + 0x100000000
        off += size
    raise ValueError("missing server")


desc = (out / "launch.bin").read_bytes()
ram = (out / "ram.bin").read_bytes()
magic, pc, sp, x0, spsr, count, fp, lo, hi, _, _, _, base, length, _, _ = \
    struct.unpack_from("<16Q", desc)
if (desc[:8] != b"TLAUNCH0" or len(desc) != 128+24*count or spsr or fp
        or len(ram) != length or not lo < hi):
    raise ValueError("unexpected C05 descriptor")
server = server_pc((out / "probe").read_bytes())
pages = []
for va, pa, perm in struct.iter_unpack("<3Q", desc[128:]):
    if (va % page or pa % page or not base <= pa <= base+length-page
            or perm not in (1, 3, 5)):
        raise ValueError("invalid C05 mapping")
    name = f"{va:x}.bin"
    (src / name).write_bytes(ram[pa-base:pa-base+page])
    pages.append(f'({va}, {perm}, include_bytes!("{name}"))')
(src / "launch.rs").write_text(f"""
const LIBSYSTEM: core::ops::Range<u64> = {lo}..{hi};
const PAGES: &[(u64, u32, &[u8])] = &[{','.join(pages)}];
fn scenario() {{
    let s = st();
    for &(va, perm, bytes) in PAGES {{
        let addr = kr("fixed", s.vm.allocate(env!(s), s.map, va, PAGE, 0));
        assert_eq!(addr, va);
        kr("load", s.vm.copy_out(env!(s), s.map, va, bytes));
        kr("protect", s.vm.protect(env!(s), s.map, va, PAGE, false, perm));
    }}
    out!("K03Q C05 pages={{}}", PAGES.len());
    let mut m = Regs::default();
    m.pc = {pc};
    m.sp = {sp};
    m.x[0] = {x0};
    let mut v = Regs::default();
    v.pc = {server};
    v.sp = kr("server stack", s.vm.allocate(env!(s), s.map, 0, PAGE, VM_FLAGS_ANYWHERE)) + PAGE;
    s.th[0] = Th {{ regs: m, run: Run::Ready }};
    s.th[1] = Th {{ regs: v, run: Run::Ready }};
    assert_eq!(s.proc.add_thread(0), Some(1));
    schedule();
    let s = st();
    assert!(s.exiting.is_none() && matches!(s.th[1].run, Run::Recv(..)));
    kr("destroy", s.vm.map_destroy(env!(s), s.map));
}}
""")

# Keep the trap path, scheduler and IPC from #214. Replace only probe setup,
# expose the timer code, and end on C05's return through libSystem.
guest = src / "guest.rs"
code = guest.read_text()


def replace(old, new):
    global code
    if code.count(old) != 1:
        raise ValueError(f"unexpected K03 harness: {old}")
    code = code.replace(old, new)


replace(code[code.index("fn alloc(pages:"):code.index("#[no_mangle]\nextern \"C\" fn kmain")],
        'include!("launch.rs");\n')
replace('global_asm!(include_str!("probe.S"));', '')
replace(code[code.index("    static k03_probe_start"):code.index("    fn mmu_on")], "")
replace("use tirol_machvm::abi::{VM_FLAGS_ANYWHERE, VM_PROT_EXECUTE, VM_PROT_READ};",
        "use tirol_machvm::abi::VM_FLAGS_ANYWHERE;")
replace(" ss_flags={z}", "")
replace("const MIG_REPLY_PORT: u32 = 0x603;", "")
replace("sigalrm signo={a}", "sigalrm signo={a} si_code={x}")
replace("            Outcome::Exit(0) => svc(t),", """
            Outcome::Exit(0) if s.th[t].regs.x[16] == 1 => {
                let r = &s.th[t].regs;
                assert!(t == 0 && LIBSYSTEM.contains(&(r.pc - 4)));
                out!("K03Q EXIT status={}", r.x[0]);
                return;
            }
            Outcome::Exit(0) => svc(t),""")
if "--mutant" in sys.argv:
    # Post BSD immediately, defer Mach until sigreturn, avoid a duplicate
    # BSD fallback after the server declines. Both handlers really run.
    replace("    let mut last = 1;", "    let mut last = 1; let mut deferred = None;")
    replace("                triage(Raise {\n                    t,", """
                let mut f = exc::to_signal(e, i64::from(c), sub as i64);
                f.far = far;
                f.esr = esr;
                s.proc.fault(t, f);
                deferred = Some(Raise {
                    t,""")
    replace("            Outcome::Exit(0) => svc(t),", """
            Outcome::Exit(0) if s.th[t].regs.x[16] == SYS_SIGRETURN && deferred.is_some() => {
                svc(t);
                triage(deferred.take().unwrap());
            }
            Outcome::Exit(0) => svc(t),""")
    replace("                triage(r);", "                s.th[r.t].run = Run::Ready;")
guest.write_text(code)
