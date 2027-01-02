//! K08 QEMU component harness. EL1 preflight plus isolated EL0 probes.
//! PL011 diagnostics and semihosting exit 0 on pass, 1 on failure.
#![no_std]
#![no_main]

use core::fmt::Write;
use tirol_codesign::flags::*;
use tirol_codesign::{csops, CsProcess, Mode, PageVerdict, KILL_INVALID_PAGE};

// Identity map (16 KiB granule, 36-bit VA, level-2 blocks): 0-1 GiB device, 1-2 GiB normal
// write-back. With the MMU off every access is Device memory and unaligned loads fault.
core::arch::global_asm!(
    r#"
    .section .text.boot, "ax"
    .global _start
_start:
    mrs x0, id_aa64mmfr0_el1
    ubfx x0, x0, #20, #4
    cbnz x0, 2f
    mov x0, #0x18
    adr x1, granule_failure
    hlt #0xf000
    b 1f
    .balign 8
granule_failure:
    .quad 0x20026, 1
2:
    ldr x0, =__stack_top
    mov sp, x0
    adrp x0, ttb
    msr ttbr0_el1, x0
    ldr x0, =0xff00
    msr mair_el1, x0
    ldr x0, =0x80b51c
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
    .balign 16384
.global ttb
ttb:
    .set block, 0
    .rept 32
    .quad block + 0x401
    .set block, block + 0x2000000
    .endr
    .rept 32
    .quad block + 0x705
    .set block, block + 0x2000000
    .endr
    .fill 1984, 8, 0
"#
);

mod launch;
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
fn hex(out: &mut Uart, b: &[u8]) {
    for x in b {
        let _ = write!(out, "{x:02x}");
    }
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

        let p = CsProcess::load_enforced(1, 1, f).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let sig = *p.signature().unwrap();
        assert_eq!(p.pages_checked, sig.cd.n_code_slots as u64);
        assert_eq!(sig.is_adhoc(), name != "devid");
        if name == "devid" {
            assert_eq!(sig.cd.team_id, Some(&b"VEKTX9H2N7"[..]));
        }
        let expected = match name {
            "lld" => 0x22020201,
            "devid" => 0x22011311,
            "xml" | "der" | "both" | "query" | "unsupported" => 0x22000205,
            _ => panic!("unexpected vector {name}"),
        };

        // csops through the syscall-shaped entry point.
        let mut procs = [p];
        let mut st = [0u8; 4];
        csops(&mut procs, 1, 0, CS_OPS_STATUS, &mut st).unwrap();
        assert_eq!(u32::from_ne_bytes(st), expected, "{name}");
        let mut cd = [0u8; 20];
        csops(&mut procs, 1, 0, CS_OPS_CDHASH, &mut cd).unwrap();
        assert_eq!(cd, sig.cd.cdhash(), "{name}");

        for (op, blob, required) in [
            (
                CS_OPS_ENTITLEMENTS_BLOB,
                sig.entitlements,
                matches!(name, "xml" | "both"),
            ),
            (
                CS_OPS_DER_ENTITLEMENTS_BLOB,
                sig.der_entitlements,
                matches!(name, "der" | "both"),
            ),
        ] {
            if !matches!(name, "devid" | "query" | "unsupported") {
                assert_eq!(blob.is_some(), required);
            }
            let mut buf = [0u8; 4096];
            let result = csops(&mut procs, 1, 0, op, &mut buf).unwrap();
            assert_eq!(&buf[..result.written], blob.map_or(&[][..], |b| b.bytes));
        }

        // Compare token-qualified reads against the same live state, including
        // the unmodified release which doesn't issue its own csops calls.
        let token = [0, 0, 0, 0, 0, 1, 0, 1];
        for (op, bytes) in [
            (CS_OPS_STATUS, st.as_slice()),
            (
                CS_OPS_ENTITLEMENTS_BLOB,
                sig.entitlements.map_or(&[][..], |b| b.bytes),
            ),
            (
                CS_OPS_DER_ENTITLEMENTS_BLOB,
                sig.der_entitlements.map_or(&[][..], |b| b.bytes),
            ),
        ] {
            let mut buf = [0xa5; 4096];
            let answer =
                tirol_codesign::csops_audittoken(&mut procs, 1, 0, op, &mut buf, Some(&token))
                    .unwrap();
            assert_eq!(answer.written, bytes.len());
            assert_eq!(&buf[..bytes.len()], bytes);
            assert!(buf[bytes.len()..].iter().all(|b| *b == 0xa5));
        }

        // Simulate a changed first frame without duplicating the entire release.
        let mut frame = [0u8; 0x4000];
        frame.copy_from_slice(&f[..0x4000]);
        frame[0x4000 - 7] ^= 1;
        let mut q = CsProcess::exec(2, 1, f, Mode::Enforce).unwrap();
        assert_eq!(
            q.on_map(0, &frame, true),
            PageVerdict::Kill(KILL_INVALID_PAGE),
            "{name}"
        );
        assert_eq!(q.flags() & (CS_VALID | CS_KILLED), CS_KILLED, "{name}");

        let _ = write!(u, "K08 guest: {name} cdhash=");
        hex(&mut u, &cd);
        let _ = writeln!(
            u,
            " pages={} xml={} der={} flags={:#010x} flip=kill:{}:{}:{} flags={:#010x}",
            procs[0].pages_checked,
            sig.entitlements.is_some(),
            sig.der_entitlements.is_some(),
            procs[0].flags(),
            KILL_INVALID_PAGE.signal,
            KILL_INVALID_PAGE.namespace,
            KILL_INVALID_PAGE.code,
            q.flags()
        );
        match name {
            "devid" => launch::probe(f, launch::Case::EntryBranch),
            "query" => launch::probe(f, launch::Case::Query),
            "unsupported" => launch::probe(f, launch::Case::Unsupported),
            _ => (),
        }
        n += 1;
    }
    let _ = writeln!(u, "K08 guest: {n} binaries pass");
    exit(if n > 0 { 0 } else { 1 })
}
