//! Syndrome classifier: (vector slot, ESR_EL1) -> what happened and who caused it.
//!
//! Source: Arm Architecture Reference Manual for A-profile (DDI 0487), D1.3
//! "Exception vectors" and the ESR_ELx description (EC, IL, ISS, DFSC/IFSC,
//! WnR, FnV). Values are architecture facts; the code is original.

/// Where the exception came from (vector table quarter).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// Current EL with SP_EL0. The kernel never runs on SP_EL0.
    CurrentSp0,
    /// Current EL with SP_ELx: a privileged (kernel) exception.
    CurrentSpx,
    /// Lower EL in AArch64 state: user code.
    LowerA64,
    /// Lower EL in AArch32 state. Never entered (SPSR is checked before eret).
    LowerA32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Sync,
    Irq,
    Fiq,
    SError,
}

/// One of the 16 vector table slots, each 0x80 bytes, table aligned to 2 KiB.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Vector {
    pub origin: Origin,
    pub kind: Kind,
}

impl Vector {
    pub const fn from_index(index: u64) -> Option<Self> {
        let origin = match index / 4 {
            0 => Origin::CurrentSp0,
            1 => Origin::CurrentSpx,
            2 => Origin::LowerA64,
            3 => Origin::LowerA32,
            _ => return None,
        };
        let kind = match index % 4 {
            0 => Kind::Sync,
            1 => Kind::Irq,
            2 => Kind::Fiq,
            _ => Kind::SError,
        };
        Some(Self { origin, kind })
    }

    pub const fn index(self) -> u64 {
        let o = match self.origin {
            Origin::CurrentSp0 => 0,
            Origin::CurrentSpx => 1,
            Origin::LowerA64 => 2,
            Origin::LowerA32 => 3,
        };
        let k = match self.kind {
            Kind::Sync => 0,
            Kind::Irq => 1,
            Kind::Fiq => 2,
            Kind::SError => 3,
        };
        o * 4 + k
    }
}

/// ESR_EL1.EC values used here.
pub mod ec {
    pub const UNKNOWN: u8 = 0x00;
    pub const FP_ACCESS: u8 = 0x07;
    pub const ILLEGAL_STATE: u8 = 0x0e;
    pub const SVC32: u8 = 0x11;
    pub const SVC64: u8 = 0x15;
    pub const HVC64: u8 = 0x16;
    pub const SMC64: u8 = 0x17;
    pub const SYSREG: u8 = 0x18;
    pub const SVE_ACCESS: u8 = 0x19;
    pub const IABT_LOWER: u8 = 0x20;
    pub const IABT_CURRENT: u8 = 0x21;
    pub const PC_ALIGN: u8 = 0x22;
    pub const DABT_LOWER: u8 = 0x24;
    pub const DABT_CURRENT: u8 = 0x25;
    pub const SP_ALIGN: u8 = 0x26;
    pub const FP_EXC64: u8 = 0x2c;
    pub const SERROR: u8 = 0x2f;
    pub const BRK64: u8 = 0x3c;
}

pub const fn esr_ec(esr: u64) -> u8 {
    ((esr >> 26) & 0x3f) as u8
}

pub const fn esr_iss(esr: u64) -> u32 {
    (esr & 0x01ff_ffff) as u32
}

/// Fault status code class from DFSC/IFSC (ISS[5:0]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AbortKind {
    /// 0b0001xx Address size fault, level xx.
    AddressSize(u8),
    /// 0b0001xx Translation fault: nothing mapped (guard pages land here).
    Translation(u8),
    /// 0b0010xx Access flag fault.
    AccessFlag(u8),
    /// 0b0011xx Permission fault (e.g. user access to a privileged page, execute-never).
    Permission(u8),
    /// 0b010000 Synchronous external abort.
    External,
    /// 0b100001 Alignment fault.
    Alignment,
    /// Anything else, raw 6-bit code.
    Other(u8),
}

impl AbortKind {
    pub const fn from_fsc(fsc: u8) -> Self {
        let level = fsc & 3;
        match fsc & 0x3f {
            0x00..=0x03 => Self::AddressSize(level),
            0x04..=0x07 => Self::Translation(level),
            0x08..=0x0b => Self::AccessFlag(level),
            0x0c..=0x0f => Self::Permission(level),
            0x10 => Self::External,
            0x21 => Self::Alignment,
            other => Self::Other(other),
        }
    }

    const fn code(self) -> u8 {
        match self {
            Self::AddressSize(l) => l,
            Self::Translation(l) => 0x04 | l,
            Self::AccessFlag(l) => 0x08 | l,
            Self::Permission(l) => 0x0c | l,
            Self::External => 0x10,
            Self::Alignment => 0x21,
            Self::Other(c) => c,
        }
    }
}

/// A user (EL0) fault. FAR, when relevant, is in [`crate::ExceptionInfo`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// Data abort. `far_valid` is !ISS.FnV; `write` is ISS.WnR.
    Data {
        kind: AbortKind,
        write: bool,
        far_valid: bool,
    },
    /// Instruction abort (e.g. executing stack data, jumping to unmapped text).
    Instruction {
        kind: AbortKind,
        far_valid: bool,
    },
    PcAlignment,
    SpAlignment,
    /// Undefined instruction or disallowed system register access (EC 0x00, 0x18).
    Undefined,
    IllegalState,
    Breakpoint(u16),
}

/// Project-defined unsupported behaviour (kept labelled, never a fake success).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unsupported {
    /// FP/SIMD/SVE access from EL0; deferred until context handling is tested.
    FpSimd,
    /// HVC/SMC from EL0 (architecturally UNDEFINED there, reported as such by EC).
    Call(u8),
    /// A lower-EL synchronous EC this layer does not know.
    Ec(u8),
    /// An EL0 IRQ with no registered hook (INTID, acknowledged and ended).
    Irq(u16),
}

/// Why the kernel must stop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanicReason {
    /// Synchronous exception at EL1 (raw EC kept in ExceptionInfo).
    KernelSync(u8),
    /// FIQ/SError from any origin, or an IRQ taken at EL1 (the kernel runs
    /// with IRQs masked; only EL0 IRQs are routed, see [`Class::UserIrq`]).
    UnexpectedAsync,
    /// Exception taken while running on SP_EL0 at EL1.
    Sp0,
    /// Exception from AArch32 EL0, which the kernel never enters.
    Aarch32,
    /// Vector slot outside 0..=15.
    BadVector,
    /// Lower-EL vector with a same-EL abort EC: inconsistent syndrome.
    Inconsistent(u8),
    /// The supervisor asked to resume a frame that would not return to EL0t,
    /// or changed SPSR bits other than NZCV.
    BadResume,
    /// The trap context was not 16-byte aligned.
    Misaligned,
}

/// Classification of one exception.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// `svc #imm` from EL0 AArch64. ELR_EL1 already points after the SVC.
    UserSvc(u16),
    UserFault(Fault),
    /// IRQ taken from EL0 AArch64 (slot 9). ESR_EL1 is not meaningful; the
    /// INTID comes from the interrupt controller's acknowledge.
    UserIrq,
    Unsupported(Unsupported),
    KernelPanic(PanicReason),
}

pub fn classify(vector_index: u64, esr: u64) -> Class {
    let Some(vector) = Vector::from_index(vector_index) else {
        return Class::KernelPanic(PanicReason::BadVector);
    };
    if vector.kind == Kind::Irq && vector.origin == Origin::LowerA64 {
        return Class::UserIrq;
    }
    if vector.kind != Kind::Sync {
        return Class::KernelPanic(PanicReason::UnexpectedAsync);
    }
    let code = esr_ec(esr);
    match vector.origin {
        Origin::CurrentSp0 => Class::KernelPanic(PanicReason::Sp0),
        Origin::CurrentSpx => Class::KernelPanic(PanicReason::KernelSync(code)),
        Origin::LowerA32 => Class::KernelPanic(PanicReason::Aarch32),
        Origin::LowerA64 => classify_lower(code, esr_iss(esr)),
    }
}

fn classify_lower(code: u8, iss: u32) -> Class {
    let fsc = (iss & 0x3f) as u8;
    let fnv = iss & (1 << 10) != 0;
    match code {
        ec::SVC64 => Class::UserSvc((iss & 0xffff) as u16),
        ec::DABT_LOWER => Class::UserFault(Fault::Data {
            kind: AbortKind::from_fsc(fsc),
            write: iss & (1 << 6) != 0,
            far_valid: !fnv,
        }),
        ec::IABT_LOWER => Class::UserFault(Fault::Instruction {
            kind: AbortKind::from_fsc(fsc),
            far_valid: !fnv,
        }),
        ec::PC_ALIGN => Class::UserFault(Fault::PcAlignment),
        ec::SP_ALIGN => Class::UserFault(Fault::SpAlignment),
        ec::UNKNOWN | ec::SYSREG => Class::UserFault(Fault::Undefined),
        ec::ILLEGAL_STATE => Class::UserFault(Fault::IllegalState),
        ec::BRK64 => Class::UserFault(Fault::Breakpoint((iss & 0xffff) as u16)),
        ec::FP_ACCESS | ec::SVE_ACCESS | ec::FP_EXC64 => Class::Unsupported(Unsupported::FpSimd),
        ec::HVC64 | ec::SMC64 => Class::Unsupported(Unsupported::Call(code)),
        ec::IABT_CURRENT | ec::DABT_CURRENT | ec::SVC32 | ec::SERROR => {
            Class::KernelPanic(PanicReason::Inconsistent(code))
        }
        other => Class::Unsupported(Unsupported::Ec(other)),
    }
}

/// Result of one trap, contract v0: Resume, Exit(status), Fault(reason),
/// Unsupported(reason) or KernelPanic.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Resume,
    Exit(i32),
    Fault(Fault),
    Unsupported(Unsupported),
    KernelPanic,
}

// Register encoding between Rust and assembly: tag in bits 7:0, payload above.
const TAG_RESUME: u64 = 0;
const TAG_EXIT: u64 = 1;
const TAG_FAULT: u64 = 2;
const TAG_UNSUPPORTED: u64 = 3;
const TAG_PANIC: u64 = 4;

// Fault payload: bits 15:8 fault code, 23:16 abort FSC, 24 write, 25 far_valid,
// 47:32 breakpoint immediate.
const F_DATA: u64 = 1;
const F_INSN: u64 = 2;
const F_PC: u64 = 3;
const F_SP: u64 = 4;
const F_UNDEF: u64 = 5;
const F_ILLEGAL: u64 = 6;
const F_BRK: u64 = 7;

impl Outcome {
    pub fn encode(self) -> u64 {
        match self {
            Self::Resume => TAG_RESUME,
            Self::Exit(status) => TAG_EXIT | (u64::from(status as u32) << 32),
            Self::Fault(f) => {
                let (code, fsc, write, valid, imm) = match f {
                    Fault::Data {
                        kind,
                        write,
                        far_valid,
                    } => (F_DATA, kind.code(), write, far_valid, 0),
                    Fault::Instruction { kind, far_valid } => {
                        (F_INSN, kind.code(), false, far_valid, 0)
                    }
                    Fault::PcAlignment => (F_PC, 0, false, false, 0),
                    Fault::SpAlignment => (F_SP, 0, false, false, 0),
                    Fault::Undefined => (F_UNDEF, 0, false, false, 0),
                    Fault::IllegalState => (F_ILLEGAL, 0, false, false, 0),
                    Fault::Breakpoint(imm) => (F_BRK, 0, false, false, imm),
                };
                TAG_FAULT
                    | code << 8
                    | u64::from(fsc) << 16
                    | u64::from(write) << 24
                    | u64::from(valid) << 25
                    | u64::from(imm) << 32
            }
            Self::Unsupported(u) => {
                let (code, arg) = match u {
                    Unsupported::FpSimd => (1u64, 0u16),
                    Unsupported::Call(c) => (2, u16::from(c)),
                    Unsupported::Ec(c) => (3, u16::from(c)),
                    Unsupported::Irq(i) => (4, i),
                };
                TAG_UNSUPPORTED | code << 8 | u64::from(arg) << 16
            }
            Self::KernelPanic => TAG_PANIC,
        }
    }

    /// Strict inverse of [`Outcome::encode`]: every unused bit must be zero.
    pub fn decode(raw: u64) -> Option<Self> {
        let out = match raw & 0xff {
            TAG_RESUME => Self::Resume,
            TAG_EXIT => Self::Exit((raw >> 32) as u32 as i32),
            TAG_FAULT => {
                let fsc = ((raw >> 16) & 0xff) as u8;
                let write = raw & (1 << 24) != 0;
                let far_valid = raw & (1 << 25) != 0;
                let kind = AbortKind::from_fsc(fsc);
                Self::Fault(match (raw >> 8) & 0xff {
                    F_DATA => Fault::Data {
                        kind,
                        write,
                        far_valid,
                    },
                    F_INSN => Fault::Instruction { kind, far_valid },
                    F_PC => Fault::PcAlignment,
                    F_SP => Fault::SpAlignment,
                    F_UNDEF => Fault::Undefined,
                    F_ILLEGAL => Fault::IllegalState,
                    F_BRK => Fault::Breakpoint((raw >> 32) as u16),
                    _ => return None,
                })
            }
            TAG_UNSUPPORTED => {
                let arg = ((raw >> 16) & 0xffff) as u16;
                Self::Unsupported(match (raw >> 8) & 0xff {
                    1 => Unsupported::FpSimd,
                    2 => Unsupported::Call(arg as u8),
                    3 => Unsupported::Ec(arg as u8),
                    4 => Unsupported::Irq(arg),
                    _ => return None,
                })
            }
            TAG_PANIC => Self::KernelPanic,
            _ => return None,
        };
        (out.encode() == raw).then_some(out)
    }
}
