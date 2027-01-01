//! K08 guest harness: runs the signature parser, page check and csops on aarch64 under QEMU
//! virt against the independently signed binaries check.sh packs in. Output is one line per
//! binary on the PL011 UART; semihosting exit 0 on pass, 1 on any failure.
#![no_std]
#![no_main]

use core::fmt::Write;
use tirol_codesign::flags::*;
use tirol_codesign::{
    csops, find_signature, CsProcess, Mode, PageVerdict, Signature, KILL_INVALID_PAGE,
};

// Identity map (4 KiB granule, 39-bit VA, level-1 blocks): 0-1 GiB device, 1-2 GiB normal
// write-back. With the MMU off every access is Device memory and unaligned loads fault.
core::arch::global_asm!(
    r#"
    .section .text.boot, "ax"
    .global _start
_start:
    ldr x0, =__stack_top
    mov sp, x0
    adrp x0, ttb
    msr ttbr0_el1, x0
    ldr x0, =0xff00
    msr mair_el1, x0
    ldr x0, =0x803519
    msr tcr_el1, x0
    isb
    mrs x0, sctlr_el1
    orr x0, x0, #0x1
    orr x0, x0, #0x4
    orr x0, x0, #0x1000
    bic x0, x0, #0x2
    msr sctlr_el1, x0
    isb
    bl k08_main
1:  b 1b

    .section .data
    .balign 4096
ttb:
    .quad 0x00000401
    .quad 0x40000705
    .fill 510, 8, 0
"#
);

struct Uart;
impl Write for Uart {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        for b in s.bytes() {
            // SAFETY: PL011 data register of QEMU virt, mapped as device memory.
            unsafe { core::ptr::write_volatile(0x0900_0000 as *mut u32, b as u32) };
        }
        Ok(())
    }
}

fn exit(code: u32) -> ! {
    let block = [0x20026u64, code as u64];
    // SAFETY: AArch64 semihosting SYS_EXIT_EXTENDED-style call; QEMU ends the guest.
    unsafe {
        core::arch::asm!("hlt #0xf000", in("x0") 0x18u64, in("x1") block.as_ptr());
    }
    loop {
        core::hint::spin_loop();
    }
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    let _ = writeln!(Uart, "K08 guest: FAIL {info}");
    exit(1)
}

static REAL: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/real.bin"));
static mut COPY: [u8; 1 << 20] = [0; 1 << 20];

fn hex(out: &mut Uart, b: &[u8]) {
    for x in b {
        let _ = write!(out, "{x:02x}");
    }
}

/// Maps every code page executable; returns the last verdict.
fn map_all(p: &mut CsProcess, f: &[u8], limit: usize) -> PageVerdict {
    let mut v = PageVerdict::Valid;
    let mut off = 0;
    while off < limit {
        let end = (off + 0x4000).min(limit);
        v = p.on_map(off as u64, &f[off..end], true);
        if v != PageVerdict::Valid {
            break;
        }
        off += 0x4000;
    }
    v
}

#[no_mangle]
extern "C" fn k08_main() -> ! {
    let mut u = Uart;
    let mut rest = REAL;
    let mut n = 0;
    // Packed as: u8 name length, name, u32 LE size, bytes.
    while !rest.is_empty() {
        let nl = rest[0] as usize;
        let name = core::str::from_utf8(&rest[1..1 + nl]).unwrap();
        let sz = u32::from_le_bytes(rest[1 + nl..5 + nl].try_into().unwrap()) as usize;
        let f = &rest[5 + nl..5 + nl + sz];
        rest = &rest[5 + nl + sz..];

        let sig = find_signature(f)
            .and_then(|r| Signature::parse(f, r))
            .unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let limit = sig.cd.code_limit as usize;
        let mut p = CsProcess::exec(1, 1, f, Mode::Enforce).unwrap();
        assert_eq!(map_all(&mut p, f, limit), PageVerdict::Valid, "{name}");
        assert!(
            sig.is_adhoc() && p.flags() & CS_EXEC_DEFAULT == CS_EXEC_DEFAULT,
            "{name}"
        );

        // csops through the syscall-shaped entry point.
        let mut procs = [p];
        let mut st = [0u8; 4];
        csops(&mut procs, 1, 0, CS_OPS_STATUS, &mut st).unwrap();
        assert_eq!(u32::from_ne_bytes(st), procs[0].flags(), "{name}");
        let mut cd = [0u8; 20];
        csops(&mut procs, 1, 0, CS_OPS_CDHASH, &mut cd).unwrap();
        assert_eq!(cd, sig.cd.cdhash(), "{name}");

        // Negative control: one flipped code byte kills it in enforce mode.
        // SAFETY: single-threaded guest; COPY is only used here.
        let g = unsafe { &mut (&mut *core::ptr::addr_of_mut!(COPY))[..sz] };
        g.copy_from_slice(f);
        g[0x4000 - 7] ^= 1;
        let mut q = CsProcess::exec(2, 1, g, Mode::Enforce).unwrap();
        assert_eq!(
            map_all(&mut q, g, limit),
            PageVerdict::Kill(KILL_INVALID_PAGE),
            "{name}"
        );
        assert_eq!(q.flags() & (CS_VALID | CS_KILLED), CS_KILLED, "{name}");

        let _ = write!(u, "K08 guest: {name} cdhash=");
        hex(&mut u, &cd);
        let _ = writeln!(
            u,
            " flags={:#010x} flip=kill:{}:{}:{} flags={:#010x}",
            procs[0].flags(),
            KILL_INVALID_PAGE.signal,
            KILL_INVALID_PAGE.namespace,
            KILL_INVALID_PAGE.code,
            q.flags()
        );
        n += 1;
    }
    let _ = writeln!(u, "K08 guest: {n} binaries pass");
    exit(if n > 0 { 0 } else { 1 })
}
