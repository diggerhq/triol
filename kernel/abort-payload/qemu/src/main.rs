#![no_std]
#![no_main]

use core::arch::{asm, global_asm};
use core::fmt::{self, Write};
use core::ptr::{read_volatile, write_volatile};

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
    "2:  b probe_main",
    ".ltorg",
);

const UART: usize = 0x0900_0000;

struct Console;

impl Write for Console {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for b in s.bytes() {
            // SAFETY: QEMU virt PL011 at 0x09000000; MMU off, so device memory.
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

use core::sync::atomic::{AtomicPtr, Ordering};
use tirol_abort_payload::{route, Context, Outcome};
use tirol_bsd::{
    self as bsd,
    serial::{ByteOut, T0},
    Pid, Task,
};
use tirol_memory::*;
use tirol_traps::{arch, Callbacks, Outcome as ActionResult, TrapFrame};

global_asm!(include_str!("probes.S"));
extern "C" {
    fn stub();
    fn missing();
    fn bad_reason();
    fn bad_payload();
    fn non_dyld();
    fn kill_self();
    fn fresh();
}

impl ByteOut for Console {
    fn put(&mut self, bytes: &[u8]) {
        self.write_str(core::str::from_utf8(bytes).unwrap())
            .unwrap();
    }
}

struct NoMmu;
impl HwSink for NoMmu {
    fn push(&mut self, _: Action) {}
}

const PAGE: u64 = 16384;
#[repr(align(16384))]
struct Page([u8; PAGE as usize]);
static mut RAM: Page = Page([0; PAGE as usize]);

struct Run {
    launch: u32,
    task: Option<Task>,
    space: AddressSpace<1>,
    mem: SliceMemory<'static>,
}
static ACTIVE: AtomicPtr<Run> = AtomicPtr::new(core::ptr::null_mut());

fn svc(regs: &mut TrapFrame, imm: u16) -> ActionResult {
    // SAFETY: one CPU, synchronous EL0 traps only. probe_main lends this
    // run exclusively to the supervisor until run_user returns.
    let r = unsafe { ACTIVE.load(Ordering::Acquire).as_mut().unwrap() };
    let task = r.task.as_mut().unwrap();
    let mut f = bsd::TrapFrame { w: regs.words() };
    let esr = 0x56000000 | u64::from(imm);
    let cx = Context {
        caller: task.pid(),
        launch: r.launch,
        space: &r.space,
        mem: &r.mem,
    };
    match route(esr, &mut f, cx, |_| false, &mut Console) {
        Some(Outcome::Terminate { signal }) => {
            r.task.take();
            // A07 Exit is only the unwind tag. No T0 EXIT for signal death.
            return ActionResult::Exit(-i32::from(signal));
        }
        Some(Outcome::Resume) => {}
        None => {
            let mut uart = Console;
            let mut output = T0::new(&mut uart, r.launch, 512, 512);
            match bsd::handle_svc(
                task,
                &r.space,
                &r.mem,
                &mut output,
                &mut f,
                bsd::Diagnostics { esr, far: 0 },
            ) {
                bsd::Outcome::Resume => {}
                bsd::Outcome::Exit { code, .. } => {
                    bsd::serial::exit_record(&mut Console, r.launch, code);
                    return ActionResult::Exit(code.into());
                }
                _ => panic!(),
            }
        }
    }
    regs.x.copy_from_slice(&f.w[..31]);
    regs.spsr_el1 = f.spsr();
    ActionResult::Resume
}

static HANDLERS: Callbacks = Callbacks {
    user_svc: svc,
    user_fault: |_, _, _| panic!(),
    kernel_panic: |_, _| out!("T0 PANIC EL1"),
};

#[no_mangle]
extern "C" fn probe_main() -> ! {
    // SAFETY: QEMU virt direct boot at EL1. One CPU exclusively owns RAM.
    unsafe { arch::install_vectors() };
    arch::set_supervisor(&HANDLERS);
    let base = core::ptr::addr_of!(RAM) as u64;
    let mut frames = FrameAllocator::<1>::new(Granule::K16, base, PAGE, &[]).unwrap();
    let cases: [(unsafe extern "C" fn(), &[u8]); 7] = [
        (stub, b"_missing"),
        (missing, b"Symbol not found: _foo"),
        (bad_reason, b""),
        (kill_self, b"stop"),
        (non_dyld, b"a\nT0 END"),
        (bad_payload, b"discard"),
        (fresh, b""),
    ];
    let mut descriptors = 0;
    out!("T0 BOOT 14");
    for (index, (entry, reason)) in cases.into_iter().enumerate() {
        let launch = index as u32 + 1;
        // SAFETY: previous run dropped before reuse. The stackless EL0
        // probes only pass addresses to SVC, never dereference the page.
        let ram = unsafe { &mut *core::ptr::addr_of_mut!(RAM.0) };
        let mut mem = SliceMemory::new(base, ram).unwrap();
        let mut space = AddressSpace::new(
            &mut frames,
            1,
            Layout {
                lo: base,
                hi: base + PAGE,
            },
        )
        .unwrap();
        space
            .map_zeroed(
                &mut frames,
                &mut mem,
                &mut NoMmu,
                base,
                PAGE,
                Perm::RW,
                Perm::RW,
            )
            .unwrap();
        space
            .copy_out(&mut mem, base, b"unimplemented _stub!\n")
            .unwrap();
        space.copy_out(&mut mem, base + 32, b"stub").unwrap();
        space.copy_out(&mut mem, base + 64, reason).unwrap();
        let task = Some(Task::new(Pid::new(100 + launch as i32).unwrap()));
        let mut run = Run {
            launch,
            task,
            space,
            mem,
        };
        let mut regs = TrapFrame::new_user(entry as usize as u64, base + PAGE);
        regs.x[19] = base;
        out!("T0 START {launch}");
        ACTIVE.store(&mut run, Ordering::Release);
        // SAFETY: trusted fixed PC, stackless probe, MMU off. No Rust
        // access to run during the synchronous loan to the SVC callback.
        let result = unsafe { arch::run_user(&mut regs) }.unwrap();
        ACTIVE.store(core::ptr::null_mut(), Ordering::Release);
        assert!(matches!(result, ActionResult::Exit(_)));
        descriptors += run.task.as_ref().map_or(0, Task::live_descriptors);
        run.space.destroy(&mut frames, &mut NoMmu).unwrap();
    }
    out!("T0 CLEAN {} {descriptors}", frames.live_frames());
    out!("T0 END");
    halt()
}

fn halt() -> ! {
    loop {
        // SAFETY: park this single CPU for controlled host shutdown.
        unsafe { asm!("wfe") }
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    out!("T0 PANIC guest");
    halt()
}
