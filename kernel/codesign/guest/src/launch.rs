//! Isolated single-page K08 fixture runner. No dynamic linking or host calls.
use super::*;
use tirol_codesign::{csops_audittoken, CsopsError};
use tirol_traps::{arch, Callbacks, Outcome, TrapFrame};

const PAGE: usize = 16384;
// Reserved scratch RAM well above the embedded inputs and kernel stack.
const TABLE: usize = 0x50000000;
const TEXT: usize = TABLE + PAGE;
const STACK: usize = TEXT + PAGE;
extern "C" {
    static mut ttb: [u64; 2048];
    static __stack_top: u8;
}

static HANDLERS: Callbacks = Callbacks {
    // Return to the supervisor loop with the whole frame on every SVC.
    user_svc: |_, imm| Outcome::Exit(imm.into()),
    user_fault: |frame, info, fault| {
        assert_eq!(info.far_el1, frame.elr_el1);
        Outcome::Fault(fault)
    },
    kernel_panic: |_, why| panic!("{why:?}"),
};

// Single CPU, EL0 stopped. Break before reusing the one L3 table.
// No Rust references into user RAM survive entry or a mapping change.
fn publish(base: u64, enable: bool) {
    assert!(base < 1 << 36);
    let slot = (base >> 25) as usize;
    assert!(slot >= 64);
    let leaf = ((base >> 14) & 2047) as usize;
    assert!(leaf + 2 < 2048);
    // SAFETY: ttb is the aligned boot L2. Scratch is reserved in 512 MiB RAM.
    unsafe {
        let root = core::ptr::addr_of_mut!(ttb).cast::<u64>().add(slot);
        if enable {
            let table = TABLE as *mut u64;
            table.write_bytes(0, 2048);
            // Normal inner-shareable, AF, EL0 RX/PXN and RW/PXN/UXN, guard between.
            table.add(leaf).write(TEXT as u64 | 0x7c7 | (1 << 53));
            table.add(leaf + 2).write(STACK as u64 | 0x747 | (3 << 53));
            core::arch::asm!("dsb ishst");
            root.write_volatile(TABLE as u64 | 3);
        } else {
            root.write_volatile(0);
        }
        core::arch::asm!(
            "dsb ishst",
            "tlbi vmalle1",
            "dsb ish",
            "ic iallu",
            "dsb ish",
            "isb"
        );
    }
}

// Only the two K08 fixture formats. Find LC_MAIN inside signed RX text.
fn entry_point(image: &[u8]) -> usize {
    let word = |at| u32::from_le_bytes(image[at..at + 4].try_into().unwrap()) as usize;
    let wide = |at| u64::from_le_bytes(image[at..at + 8].try_into().unwrap()) as usize;
    let mut off = 32;
    let mut entry = None;
    let mut end = None;
    for _ in 0..word(16) {
        let size = word(off + 4);
        assert!(size >= 8 && size <= image.len() - off);
        match word(off) {
            0x80000028 => {
                assert_eq!(size, 24);
                assert!(entry.replace(wide(off + 8)).is_none());
            }
            0x19 if size >= 72 && &image[off + 8..off + 15] == b"__TEXT\0" => {
                assert_eq!(wide(off + 24), 0x1_0000_0000);
                assert_eq!(wide(off + 40), 0);
                assert_eq!(word(off + 60), 5);
                assert!(end.replace(wide(off + 48)).is_none());
            }
            _ => (),
        }
        off += size;
    }
    let pc = entry.unwrap();
    assert!(pc >= off && pc % 4 == 0 && pc < end.unwrap() && end.unwrap() <= image.len());
    pc
}

pub enum Case {
    Query,
    Unsupported,
    EntryBranch,
}

pub fn probe(image: &[u8], case: Case) {
    assert!((core::ptr::addr_of!(__stack_top) as usize) < TABLE);
    let entry = entry_point(image);
    let offset = entry & !(PAGE - 1);
    let pc = (entry - offset) as u64;
    arch::set_supervisor(&HANDLERS);
    // SAFETY: EL1 single CPU with the A07 vectors and a dedicated stack.
    unsafe { arch::install_vectors() };
    let mut id = 0;
    for slide in [0x1_0000_0000, 0x7_2340_0000] {
        let base = 0x1_0000_0000 + slide + offset as u64;
        for mode in [Mode::Record, Mode::Warn, Mode::Enforce] {
            id += 1;
            let mut p = CsProcess::load_verified(1, 1, image, mode).unwrap();
            // SAFETY: private unmapped scratch pages until publish, disjoint from image.
            unsafe {
                (STACK as *mut u8).write_bytes(0, PAGE);
                let text = core::slice::from_raw_parts_mut(TEXT as *mut u8, PAGE);
                text.copy_from_slice(&image[offset..offset + PAGE]);
                assert_eq!(p.on_map(offset as u64, text, true), PageVerdict::Valid);
                for off in (0..PAGE).step_by(4) {
                    core::arch::asm!("dc cvau, {}",in(reg) TEXT+off);
                }
            }
            publish(base, true);
            match case {
                Case::EntryBranch => {
                    // This release starts with B imm26. Only its entry page is
                    // present. Require the precise next instruction fetch fault.
                    let op = u32::from_le_bytes(image[entry..entry + 4].try_into().unwrap());
                    assert_eq!(op >> 26, 0b000101);
                    let delta = ((op << 6) as i32 >> 4) as i64;
                    let target = (base + pc).checked_add_signed(delta).unwrap();
                    assert!(target < base && target >> 25 == base >> 25);
                    let mut f = TrapFrame::new_user(base + pc, base + 3 * PAGE as u64);
                    // SAFETY: the verified branch targets an unmapped page.
                    // No dynamic startup or imports are emulated.
                    let result = unsafe { arch::run_user(&mut f) };
                    assert_eq!(
                        result,
                        Ok(Outcome::Fault(tirol_traps::Fault::Instruction {
                            kind: tirol_traps::AbortKind::Translation(3),
                            far_valid: true
                        }))
                    );
                    assert_eq!(f.elr_el1, target);
                    writeln!(
                        Uart,
                        "K08 EL0 devid mode={mode:?} entry={:#x} fetch_fault={target:#x}",
                        base + pc
                    )
                    .unwrap();
                }
                Case::Query | Case::Unsupported => {
                    let negative = matches!(case, Case::Unsupported);
                    run(&mut p, base, pc, negative, id);
                    writeln!(
                        Uart,
                        "K08 EL0 base={base:#x} mode={mode:?} negative={negative}"
                    )
                    .unwrap();
                }
            }
            publish(base, false);
        }
    }
}

fn run(p: &mut CsProcess, base: u64, entry: u64, negative: bool, id: u32) {
    let top = base + 3 * PAGE as u64;
    let mut f = TrapFrame::new_user(base + entry, top);
    let sig = *p.signature().unwrap();
    let flags = 0x22000205u32.to_le_bytes();
    let expected = [
        flags.as_slice(),
        sig.entitlements.unwrap().bytes,
        sig.der_entitlements.unwrap().bytes,
    ];
    for i in 0..=6 {
        // SAFETY: only the verified RX page and a private NX stack are EL0
        // accessible. A07 restores the kernel on every synchronous trap.
        assert_eq!(unsafe { arch::run_user(&mut f) }, Ok(Outcome::Exit(0x80)));
        let [pid, op, ptr, size, token_ptr] = f.x[..5].try_into().unwrap();
        if negative {
            assert_eq!((f.x[16], pid, size), (169, 0, 0));
            match csops(core::slice::from_mut(p), 1, pid as i32, op as u32, &mut []) {
                Err(CsopsError::Unsupported(which)) => {
                    writeln!(Uart, "T0 UNSUPPORTED {id} csops_{which}").unwrap();
                    return;
                }
                result => panic!("unhandled negative result: {result:?}"),
            }
        }
        // SAFETY: EL0 stopped. Read only the reserved physical stack, never
        // dereference a guest-supplied address. Check exact ABI offsets below.
        let stack =
            unsafe { core::slice::from_raw_parts_mut((STACK + PAGE - 4096) as *mut u8, 4096) };
        if i == 6 {
            assert_eq!((f.x[16], pid), (1, 0));
            for j in 0..6 {
                let at = 64 + j * 512;
                let bytes = expected[j % 3];
                assert_eq!(&stack[at..at + bytes.len()], bytes);
            }
            return;
        }
        let at = 64 + i * 512;
        assert_eq!(
            (pid, op, ptr, size),
            (0, [0, 7, 16][i % 3], top - 4096 + at as u64, 512)
        );
        let tasks = core::slice::from_mut(&mut *p);
        let result = match f.x[16] {
            169 if i < 3 => csops(tasks, 1, 0, op as u32, &mut stack[at..at + 512]),
            170 if i >= 3 => {
                assert_eq!(token_ptr, top - 4096);
                let token = core::array::from_fn(|j| {
                    u32::from_le_bytes(stack[j * 4..j * 4 + 4].try_into().unwrap())
                });
                csops_audittoken(
                    tasks,
                    1,
                    0,
                    op as u32,
                    &mut stack[at..at + 512],
                    Some(&token),
                )
            }
            _ => panic!("unexpected syscall"),
        }
        .unwrap();
        assert_eq!(result.written, expected[i % 3].len());
        f.x[0] = 0;
        f.spsr_el1 &= !(1 << 29);
    }
}
