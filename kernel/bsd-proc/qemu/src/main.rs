//! Trusted EL0 programs only. A07 returns the captured registers to EL1
//! after each SVC so the scheduler and all process state can stay local.
#![no_std]
#![no_main]
use core::arch::{asm, global_asm};
use core::fmt::{self, Write};
use core::ptr::{read_volatile, write_volatile};
use tirol_bsd::frame::{ELR_EL1, SPSR_EL1, SP_EL0};
use tirol_bsd::{Outcome, TrapFrame};
use tirol_bsd_proc::*;
use tirol_process::{self as f06, Pid, Procs};
use tirol_spawn::{Cred, Spawner};
use tirol_threads::sched::{Pick, Scheduler};
use tirol_threads::state::{ThreadContext, TlsState};
use tirol_traps::{arch, Callbacks, Outcome as Trap};
use tirol_vfs::{consts::*, Vfs};

global_asm!(include_str!("fixture.S"));
extern "C" {
    fn parent();
    fn child();
}
global_asm!(
    ".section .text.start, \"ax\"",
    ".global _start",
    "_start:",
    "    msr daifset, #0xf",
    "    ldr x0, =__stack_top",
    "    mov sp, x0",
    "    ldr x0, =__bss_start",
    "    ldr x1, =__bss_end",
    "1:  cmp x0, x1",
    "    b.hs 2f",
    "    stp xzr, xzr, [x0], #16",
    "    b 1b",
    "2:  b kmain",
    ".ltorg",
);
// ---- console ---------------------------------------------------------------

const UART: usize = 0x0900_0000;
struct Console;
impl Write for Console {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for b in s.bytes() {
            // SAFETY: QEMU virt PL011; MMU off, device memory. Kernel only.
            unsafe {
                while read_volatile((UART + 0x18) as *const u32) & (1 << 5) != 0 {}
                write_volatile(UART as *mut u32, u32::from(b));
            }
        }
        Ok(())
    }
}
macro_rules! out {
    ($($t:tt)*) => {{ let _ = writeln!(Console, $($t)*); }};
}

fn halt() -> ! {
    loop {
        // SAFETY: park the CPU with interrupts masked.
        unsafe { asm!("msr daifset, #0xf", "wfe") };
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    out!("T0 PANIC fixture");
    halt()
}

const BASE: u64 = 0x44000000;
struct Window;
impl UserMem for Window {
    fn writable(&mut self, _: Pid, a: u64, n: usize) -> bool {
        a >= BASE
            && a.checked_add(n as u64)
                .is_some_and(|end| end <= BASE + 16384)
    }
    fn read(&mut self, p: Pid, a: u64, b: &mut [u8]) -> bool {
        if !self.writable(p, a, b.len()) {
            return false;
        }
        // SAFETY: reserved RAM outside the ELF and kernel stack. EL0 is stopped,
        // no DMA or other CPU, and b is kernel-owned.
        unsafe { core::ptr::copy_nonoverlapping(a as *const u8, b.as_mut_ptr(), b.len()) }
        true
    }
    fn write(&mut self, p: Pid, a: u64, b: &[u8]) -> bool {
        if !self.writable(p, a, b.len()) {
            return false;
        }
        // SAFETY: same exclusive window and disjoint kernel buffer as read.
        unsafe { core::ptr::copy_nonoverlapping(b.as_ptr(), a as *mut u8, b.len()) }
        true
    }
}
struct Linked;
impl f06::Exec for Linked {
    type Image = u64;
    fn load(&mut self, _: Pid, path: &[u8], _: &f06::Args) -> f06::Result<u64> {
        match path {
            b"/parent" => Ok(parent as *const () as u64),
            b"/child" => Ok(child as *const () as u64),
            _ => Err(f06::Errno::ENOENT.into()),
        }
    }
    fn release(&mut self, _: Pid, _: u64) {}
}
impl Loader for Linked {
    fn entry(&mut self, p: Pid, pc: &u64, _: &f06::Args) -> Entry {
        Entry {
            pc: *pc,
            sp: BASE + 0x1000 * p as u64,
            x: [0; 3],
        }
    }
}

// Encode diagnostic text separately from the parent's stdout.
struct Trace;
impl Write for Trace {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for b in s.bytes() {
            write!(Console, "{b:02x}")?
        }
        Ok(())
    }
}
fn trace(msg: fmt::Arguments) {
    write!(Console, "T0 DATA 1 2 ").unwrap();
    Trace.write_fmt(msg).unwrap();
    out!();
}

static CALLBACKS: Callbacks = Callbacks {
    // Exit here only unwinds A07 to the EL1 loop. F06 owns process exit.
    user_svc: |_, imm| Trap::Exit(imm.into()),
    user_fault: |_, _, fault| Trap::Fault(fault),
    kernel_panic: |_, _| {
        out!("T0 PANIC trap");
        halt()
    },
};

#[no_mangle]
extern "C" fn kmain() -> ! {
    // SAFETY: one EL1 CPU, interrupts masked on entry, A07 aligned vectors.
    unsafe { arch::install_vectors() }
    arch::set_supervisor(&CALLBACKS);
    let mmfr: u64;
    // SAFETY: EL1 feature register, TGran16 zero means unsupported.
    unsafe { asm!("mrs {}, ID_AA64MMFR0_EL1",out(reg)mmfr) }
    assert_ne!((mmfr >> 20) & 15, 0);
    out!("T0 BOOT 14");
    let mut vfs = Vfs::new();
    let mut procs = Procs::new(&mut vfs);
    let mut reader = vfs.new_proc();
    let mut header = [0; 32];
    header[..4].copy_from_slice(&0xfeed_facfu32.to_le_bytes());
    header[4..8].copy_from_slice(&0x0100_000cu32.to_le_bytes());
    header[12] = 2;
    for path in [b"/parent".as_slice(), b"/child"] {
        let fd = vfs
            .open(&mut reader, AT_FDCWD, path, O_CREAT | O_WRONLY, 0o755)
            .unwrap();
        vfs.write(&mut reader, fd, &header).unwrap();
        vfs.close(&mut reader, fd).unwrap();
    }
    let mut sys = Sys {
        vfs: &mut vfs,
        procs: &mut procs,
        reader: &mut reader,
        spawner: &mut Spawner::new(Cred::of(0, 0), b"/sbin/launchd"),
        sched: &mut Scheduler::new(ThreadContext::new_user(0, 0, TlsState::default()), 1),
        loader: &mut Linked,
        mem: &mut Window,
        clock: (0, 0),
    };
    let mut router = Router::<4>::new();
    let parent_pid = router
        .launch(&mut sys, b"/parent", &[b"parent"], &[])
        .unwrap();
    assert!(sys.mem.write(parent_pid, BASE + 48, b"/child\0"));
    assert!(sys
        .mem
        .write(parent_pid, BASE + 64, &(BASE + 48).to_le_bytes()));
    assert!(sys.mem.write(parent_pid, BASE + 72, &[0; 8]));
    out!("T0 START 1");
    loop {
        let slot = match router.next(&mut sys) {
            Pick::Same(s) | Pick::Switch { load: s, .. } => s,
            Pick::Deadlock => {
                trace(format_args!("F03 deadlock"));
                halt()
            }
            Pick::ProcessExit => panic!(),
        };
        let pid = router.pid_of(slot).unwrap();
        let c = &mut sys.sched.ctx_mut(slot).frame;
        // SAFETY: fixed trusted integer-only fixture, no user stack accesses,
        // addresses inside the shared window. A07 checks EL0t before eret.
        assert_eq!(unsafe { arch::run_user(c) }, Ok(Trap::Exit(0x80)));
        let esr: u64;
        // SAFETY: EL1, no intervening exceptions since the synchronous SVC.
        unsafe { asm!("mrs {}, ESR_EL1",out(reg)esr) }
        let mut f = TrapFrame::default();
        f.w[..31].copy_from_slice(&c.x);
        f.w[SP_EL0] = c.sp_el0;
        f.w[ELR_EL1] = c.elr_el1;
        f.w[SPSR_EL1] = c.spsr_el1;
        let nr = f.x(16);
        let result = router.route(&mut sys, esr, &mut f);
        match result {
            None if nr == 4 && f.x(0) == 1 && f.x(2) == 16 && pid == parent_pid => {
                let mut bytes = [0; 16];
                assert!(sys.mem.read(pid, f.x(1), &mut bytes));
                write!(Console, "T0 DATA 1 1 ").unwrap();
                for b in bytes {
                    write!(Console, "{b:02x}").unwrap()
                }
                out!();
                f.set_ok(16);
            }
            Some(Outcome::Resume) => trace(format_args!(
                "pid={pid} svc={nr} x0={} C={}",
                f.x(0),
                f.carry() as u8
            )),
            Some(Outcome::Exit { code, .. }) => {
                trace(format_args!("pid={pid} svc={nr} exit={code}"));
                if pid == parent_pid {
                    assert_eq!(router.counts.of(7), 3);
                    assert_eq!((router.counts.blocks, router.counts.wakes), (1, 1));
                    assert_eq!(router.next(&mut sys), Pick::ProcessExit);
                    out!("T0 EXIT 1 {code}");
                    out!("T0 END");
                    halt()
                }
            }
            _ => panic!(),
        }
        while let Some(event) = router.take_event() {
            trace(format_args!("{event:?}"))
        }
        let c = &mut sys.sched.ctx_mut(slot).frame;
        c.x.copy_from_slice(&f.w[..31]);
        c.sp_el0 = f.w[SP_EL0];
        c.elr_el1 = f.w[ELR_EL1];
        c.spsr_el1 = f.w[SPSR_EL1];
        router.check(&mut sys).unwrap();
    }
}
