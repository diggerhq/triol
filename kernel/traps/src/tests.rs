use crate::classify::ec;
use crate::frame::*;
use crate::probe::*;
use crate::*;

// ESR builders (EC in 31:26, IL in 25, ISS below).
fn esr(code: u8, iss: u32) -> u64 {
    (u64::from(code) << 26) | (1 << 25) | u64::from(iss)
}
const LOWER_SYNC: u64 = 8;
const KERNEL_SYNC: u64 = 4;

/// Supervisor double: records calls, implements the probe checks and exit.
#[derive(Default)]
struct Double {
    svcs: Vec<u16>,
    faults: Vec<Fault>,
    panics: Vec<PanicReason>,
    resume_fault: bool,
    tamper_spsr: Option<u64>,
}

impl Supervisor for Double {
    fn user_svc(&mut self, frame: &mut TrapFrame, imm: u16) -> Outcome {
        self.svcs.push(imm);
        if let Some(spsr) = self.tamper_spsr {
            frame.spsr_el1 = spsr;
            return Outcome::Resume;
        }
        match imm {
            SVC_BSD if frame.x[16] == EXIT_SELECTOR => Outcome::Exit(frame.x[0] as i32),
            SVC_CHECK_KEPT => {
                frame.x[0] = RESULT_X0;
                frame.spsr_el1 |= frame::SPSR_C;
                Outcome::Resume
            }
            _ => Outcome::Resume,
        }
    }
    fn user_fault(&mut self, _: &mut TrapFrame, _: &ExceptionInfo, fault: Fault) -> Outcome {
        self.faults.push(fault);
        if self.resume_fault {
            Outcome::Resume
        } else {
            Outcome::Fault(fault)
        }
    }
    fn kernel_panic(&mut self, _: &TrapContext, reason: PanicReason) {
        self.panics.push(reason);
    }
}

fn ctx(vector: u64, esr_value: u64) -> TrapContext {
    let mut frame = TrapFrame::new_user(0x1000_0004, SENTINEL_SP);
    frame.x = sentinels();
    TrapContext {
        frame,
        info: ExceptionInfo {
            esr_el1: esr_value,
            far_el1: 0xdead_0000,
            vector,
            sp_el1: 0,
        },
    }
}

#[test]
fn layout_matches_contract_v0() {
    assert_eq!(core::mem::size_of::<TrapFrame>(), 34 * 8);
    let mut f = TrapFrame::zeroed();
    for n in 0..31 {
        f.x[n] = n as u64;
    }
    f.sp_el0 = 31;
    f.elr_el1 = 32;
    f.spsr_el1 = 33;
    let expected: Vec<u64> = (0..34).collect();
    assert_eq!(f.words().to_vec(), expected);
    // Byte view, little endian, same order: this is what assembly indexes.
    let bytes = unsafe { core::slice::from_raw_parts(&f as *const _ as *const u8, FRAME_SIZE) };
    for w in 0..34 {
        let v = u64::from_le_bytes(bytes[w * 8..w * 8 + 8].try_into().unwrap());
        assert_eq!(v, w as u64, "word {w}");
    }
    assert_eq!(
        CTX_OFF_INFO, FRAME_SIZE,
        "diagnostics follow the frame, not inside it"
    );
}

#[test]
fn el0_svc_is_a_user_syscall() {
    assert_eq!(
        classify(LOWER_SYNC, esr(ec::SVC64, 0x80)),
        Class::UserSvc(0x80)
    );
    let mut d = Double::default();
    let mut c = ctx(LOWER_SYNC, esr(ec::SVC64, 0x80));
    c.frame.x[16] = 1;
    c.frame.x[0] = 37;
    assert_eq!(handle(&mut c, &mut d), Outcome::Exit(37));
    assert_eq!(d.svcs, [0x80]);
    assert!(d.panics.is_empty());
}

#[test]
fn el1_svc_is_a_kernel_panic_not_a_syscall() {
    // Negative control: the same syndrome from the current-EL vector.
    assert_eq!(
        classify(KERNEL_SYNC, esr(ec::SVC64, 0x80)),
        Class::KernelPanic(PanicReason::KernelSync(ec::SVC64))
    );
    let mut d = Double::default();
    let mut c = ctx(KERNEL_SYNC, esr(ec::SVC64, 0x80));
    assert_eq!(handle(&mut c, &mut d), Outcome::KernelPanic);
    assert!(d.svcs.is_empty(), "supervisor must not see a kernel SVC");
    assert_eq!(d.panics, [PanicReason::KernelSync(ec::SVC64)]);
}

#[test]
fn user_aborts_are_faults() {
    // Translation fault level 3, read, FAR valid: a guard page hit.
    let c = classify(LOWER_SYNC, esr(ec::DABT_LOWER, 0x07));
    assert_eq!(
        c,
        Class::UserFault(Fault::Data {
            kind: AbortKind::Translation(3),
            write: false,
            far_valid: true
        })
    );
    // Permission fault level 3, write (WnR): user store to a privileged page.
    let c = classify(LOWER_SYNC, esr(ec::DABT_LOWER, 0x0f | 1 << 6));
    assert_eq!(
        c,
        Class::UserFault(Fault::Data {
            kind: AbortKind::Permission(3),
            write: true,
            far_valid: true
        })
    );
    // FnV set: FAR not valid.
    let c = classify(LOWER_SYNC, esr(ec::DABT_LOWER, 0x07 | 1 << 10));
    assert_eq!(
        c,
        Class::UserFault(Fault::Data {
            kind: AbortKind::Translation(3),
            write: false,
            far_valid: false
        })
    );
    // Instruction abort permission: executing stack data (XN).
    let c = classify(LOWER_SYNC, esr(ec::IABT_LOWER, 0x0f));
    assert_eq!(
        c,
        Class::UserFault(Fault::Instruction {
            kind: AbortKind::Permission(3),
            far_valid: true
        })
    );
    assert_eq!(
        classify(LOWER_SYNC, esr(ec::DABT_LOWER, 0x21)),
        Class::UserFault(Fault::Data {
            kind: AbortKind::Alignment,
            write: false,
            far_valid: true
        })
    );
    assert_eq!(
        classify(LOWER_SYNC, esr(ec::UNKNOWN, 0)),
        Class::UserFault(Fault::Undefined)
    );
    assert_eq!(
        classify(LOWER_SYNC, esr(ec::SYSREG, 0x1234)),
        Class::UserFault(Fault::Undefined)
    );
    assert_eq!(
        classify(LOWER_SYNC, esr(ec::PC_ALIGN, 0)),
        Class::UserFault(Fault::PcAlignment)
    );
    assert_eq!(
        classify(LOWER_SYNC, esr(ec::SP_ALIGN, 0)),
        Class::UserFault(Fault::SpAlignment)
    );
    assert_eq!(
        classify(LOWER_SYNC, esr(ec::BRK64, 0x42)),
        Class::UserFault(Fault::Breakpoint(0x42))
    );
    assert_eq!(
        classify(LOWER_SYNC, esr(ec::ILLEGAL_STATE, 0)),
        Class::UserFault(Fault::IllegalState)
    );

    let mut d = Double::default();
    let mut c = ctx(LOWER_SYNC, esr(ec::DABT_LOWER, 0x07));
    let out = handle(&mut c, &mut d);
    assert!(matches!(out, Outcome::Fault(Fault::Data { .. })));
    assert!(d.svcs.is_empty() && d.panics.is_empty());
    assert_eq!(
        c.info.far_el1, 0xdead_0000,
        "FAR kept as a separate diagnostic"
    );
}

#[test]
fn privileged_aborts_panic() {
    for code in [
        ec::DABT_CURRENT,
        ec::IABT_CURRENT,
        ec::UNKNOWN,
        ec::BRK64,
        ec::SP_ALIGN,
    ] {
        assert_eq!(
            classify(KERNEL_SYNC, esr(code, 0x07)),
            Class::KernelPanic(PanicReason::KernelSync(code))
        );
    }
    // Same-EL abort ECs arriving via the lower-EL vector are inconsistent.
    assert_eq!(
        classify(LOWER_SYNC, esr(ec::DABT_CURRENT, 7)),
        Class::KernelPanic(PanicReason::Inconsistent(ec::DABT_CURRENT))
    );
    // SP0 quarter, AArch32 quarter, async kinds, bad slot.
    assert_eq!(
        classify(0, esr(ec::SVC64, 0)),
        Class::KernelPanic(PanicReason::Sp0)
    );
    assert_eq!(
        classify(12, esr(ec::SVC32, 0)),
        Class::KernelPanic(PanicReason::Aarch32)
    );
    for v in [1, 2, 3, 5, 6, 7, 9, 10, 11, 13, 14, 15] {
        assert_eq!(
            classify(v, 0),
            Class::KernelPanic(PanicReason::UnexpectedAsync),
            "slot {v}"
        );
    }
    assert_eq!(classify(16, 0), Class::KernelPanic(PanicReason::BadVector));
}

#[test]
fn unsupported_is_labelled() {
    assert_eq!(
        classify(LOWER_SYNC, esr(ec::FP_ACCESS, 0)),
        Class::Unsupported(Unsupported::FpSimd)
    );
    assert_eq!(
        classify(LOWER_SYNC, esr(ec::HVC64, 0)),
        Class::Unsupported(Unsupported::Call(ec::HVC64))
    );
    assert_eq!(
        classify(LOWER_SYNC, esr(0x3f, 0)),
        Class::Unsupported(Unsupported::Ec(0x3f))
    );
    let mut d = Double::default();
    let mut c = ctx(LOWER_SYNC, esr(ec::FP_ACCESS, 0));
    assert_eq!(
        handle(&mut c, &mut d),
        Outcome::Unsupported(Unsupported::FpSimd)
    );
    assert!(d.svcs.is_empty() && d.faults.is_empty());
}

#[test]
fn every_vector_slot_round_trips() {
    for i in 0..16 {
        assert_eq!(Vector::from_index(i).unwrap().index(), i);
    }
    assert!(Vector::from_index(16).is_none());
}

#[test]
fn resume_keeps_registers_and_may_set_flags() {
    let mut d = Double::default();
    let mut c = ctx(LOWER_SYNC, esr(ec::SVC64, u32::from(SVC_CHECK_KEPT)));
    let before = c.frame;
    assert_eq!(handle(&mut c, &mut d), Outcome::Resume);
    assert_eq!(c.frame.x[0], RESULT_X0);
    assert_eq!(c.frame.x[1..], before.x[1..]);
    assert_eq!(c.frame.spsr_el1, before.spsr_el1 | frame::SPSR_C);
    assert_eq!(c.frame.elr_el1, before.elr_el1);
}

#[test]
fn resume_into_el1_or_masked_state_is_refused() {
    // EL1h (0b0101), AArch32 (bit 4), DAIF.I (bit 7), SS (bit 21).
    for spsr in [0x5, 0x10, 1 << 7, 1 << 21] {
        let mut d = Double {
            tamper_spsr: Some(spsr),
            ..Default::default()
        };
        let mut c = ctx(LOWER_SYNC, esr(ec::SVC64, 0));
        assert_eq!(
            handle(&mut c, &mut d),
            Outcome::KernelPanic,
            "spsr {spsr:#x}"
        );
        assert_eq!(d.panics, [PanicReason::BadResume]);
    }
    // Flags only: allowed.
    let mut d = Double {
        tamper_spsr: Some(0xf000_0000),
        ..Default::default()
    };
    let mut c = ctx(LOWER_SYNC, esr(ec::SVC64, 0));
    assert_eq!(handle(&mut c, &mut d), Outcome::Resume);
}

#[test]
fn supervisor_may_resume_after_fault() {
    let mut d = Double {
        resume_fault: true,
        ..Default::default()
    };
    let mut c = ctx(LOWER_SYNC, esr(ec::DABT_LOWER, 0x07));
    assert_eq!(handle(&mut c, &mut d), Outcome::Resume);
    assert_eq!(d.faults.len(), 1);
}

#[test]
fn outcome_encoding_is_exact() {
    let cases = [
        Outcome::Resume,
        Outcome::Exit(37),
        Outcome::Exit(-1),
        Outcome::Fault(Fault::Data {
            kind: AbortKind::Translation(3),
            write: true,
            far_valid: true,
        }),
        Outcome::Fault(Fault::Instruction {
            kind: AbortKind::Permission(2),
            far_valid: false,
        }),
        Outcome::Fault(Fault::Data {
            kind: AbortKind::Other(0x35),
            write: false,
            far_valid: true,
        }),
        Outcome::Fault(Fault::Breakpoint(0xffff)),
        Outcome::Fault(Fault::Undefined),
        Outcome::Fault(Fault::PcAlignment),
        Outcome::Fault(Fault::SpAlignment),
        Outcome::Fault(Fault::IllegalState),
        Outcome::Unsupported(Unsupported::FpSimd),
        Outcome::Unsupported(Unsupported::Call(0x16)),
        Outcome::Unsupported(Unsupported::Ec(0x3f)),
        Outcome::KernelPanic,
    ];
    for o in cases {
        assert_eq!(Outcome::decode(o.encode()), Some(o), "{o:?}");
    }
    assert_eq!(Outcome::Resume.encode(), 0, "entry.S resumes on zero");
    assert_eq!(Outcome::KernelPanic.encode(), 4, "entry.S halts on tag 4");
    // Negative: unknown tags, unknown fault codes, stray bits.
    for raw in [
        5,
        0xff,
        2 | 9 << 8,
        3 | 9 << 8,
        1 << 8,
        4 | 1 << 40,
        2 | 5 << 8 | 1 << 24,
    ] {
        assert_eq!(Outcome::decode(raw), None, "{raw:#x}");
    }
}

#[test]
fn probe_words_encode_what_they_claim() {
    assert_eq!(PROBE_WORDS[0], svc_word(SVC_CHECK_ENTRY));
    assert_eq!(PROBE_WORDS[1], svc_word(SVC_CHECK_KEPT));
    assert_eq!(PROBE_WORDS[3], svc_word(SVC_CHECK_RESULT));
    assert_eq!(PROBE_WORDS[(UDF_OFFSET / 4) as usize], u32::from(UDF_IMM));
    assert_eq!(PROBE_WORDS[6], svc_word(SVC_FAIL));
    assert_eq!(PROBE_WORDS[ENTRY_EXIT / 4 + 2], svc_word(SVC_BSD));
    assert_eq!(
        PROBE_WORDS[ENTRY_BRK / 4],
        0xd420_0000 | u32::from(BRK_IMM) << 5
    );
    assert_eq!(PROBE_WORDS[ENTRY_LOAD / 4 + 1], svc_word(SVC_NO_FAULT));
    // b.cc at 0x08 targets 0x18: imm19 = 4, cond = CC (0b0011).
    let b = PROBE_WORDS[2];
    assert_eq!(b >> 24, 0x54);
    assert_eq!((b >> 5) & 0x7ffff, 4);
    assert_eq!(b & 0xf, 3);
    // mov x16,#1 and mov x0,#37 are MOVZ (sf=1, opc=10, hw=0).
    assert_eq!(PROBE_WORDS[8], 0xd280_0000 | 1 << 5 | 16);
    assert_eq!(PROBE_WORDS[9], 0xd280_0000 | (EXIT_STATUS as u32) << 5);
    // Sentinels distinct and nonzero.
    let s = sentinels();
    for i in 0..31 {
        assert_ne!(s[i], 0);
        for j in 0..i {
            assert_ne!(s[i], s[j]);
        }
    }
}

#[test]
fn test_vector_json_agrees_with_code() {
    let text = include_str!("../vectors/a07-v0.json");
    let mut want = vec![
        format!("\"frame_size\": {FRAME_SIZE}"),
        format!("\"ctx_size\": {CTX_SIZE}"),
        format!("\"off_sp_el0\": {OFF_SP_EL0}"),
        format!("\"off_elr_el1\": {OFF_ELR_EL1}"),
        format!("\"off_spsr_el1\": {OFF_SPSR_EL1}"),
        format!("\"off_esr_el1\": {}", CTX_OFF_INFO + INFO_OFF_ESR),
        format!("\"off_far_el1\": {}", CTX_OFF_INFO + INFO_OFF_FAR),
        format!("\"sp_el0\": \"{SENTINEL_SP:016x}\""),
        format!("\"result_x0\": \"{RESULT_X0:016x}\""),
    ];
    let words: Vec<String> = PROBE_WORDS.iter().map(|w| format!("\"{w:08x}\"")).collect();
    want.push(format!("\"probe_words\": [{}]", words.join(", ")));
    let xs: Vec<String> = sentinels()
        .iter()
        .map(|w| format!("\"{w:016x}\""))
        .collect();
    want.push(format!("\"x\": [{}]", xs.join(", ")));
    for w in want {
        assert!(text.contains(&w), "vector file lacks {w}");
    }
}
