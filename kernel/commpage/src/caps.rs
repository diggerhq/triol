//! CPU features from the guest's ID registers (Arm ARM field definitions), as the
//! commpage capability word and as `hw.optional.*` values. Nothing is assumed from a Mac.

/// Raw ID registers the kernel reads at boot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct IdRegs {
    pub isar0: u64,
    pub isar1: u64,
    pub pfr0: u64,
    pub mmfr2: u64,
}

fn field(r: u64, lsb: u32) -> u64 {
    (r >> lsb) & 0xf
}

/// One architectural feature Tirol reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Feat {
    Fp,
    AdvSimd,
    Fp16,
    Crc32,
    Aes,
    Pmull,
    Sha1,
    Sha256,
    Sha512,
    Sha3,
    Lse,
    Lse2,
    Rdm,
    DotProd,
    Fhm,
    FlagM,
    FlagM2,
    Rng,
    Dpb,
    Dpb2,
    Jscvt,
    Fcma,
    Lrcpc,
    Lrcpc2,
    Frintts,
    Sb,
    Specres,
    Bf16,
    I8mm,
    Dit,
    Csv2,
    Csv3,
}

/// All features in a fixed order.
pub const ALL: &[Feat] = &[
    Feat::Fp,
    Feat::AdvSimd,
    Feat::Fp16,
    Feat::Crc32,
    Feat::Aes,
    Feat::Pmull,
    Feat::Sha1,
    Feat::Sha256,
    Feat::Sha512,
    Feat::Sha3,
    Feat::Lse,
    Feat::Lse2,
    Feat::Rdm,
    Feat::DotProd,
    Feat::Fhm,
    Feat::FlagM,
    Feat::FlagM2,
    Feat::Rng,
    Feat::Dpb,
    Feat::Dpb2,
    Feat::Jscvt,
    Feat::Fcma,
    Feat::Lrcpc,
    Feat::Lrcpc2,
    Feat::Frintts,
    Feat::Sb,
    Feat::Specres,
    Feat::Bf16,
    Feat::I8mm,
    Feat::Dit,
    Feat::Csv2,
    Feat::Csv3,
];

impl IdRegs {
    /// Is the feature implemented, per its ID register field.
    pub fn has(&self, f: Feat) -> bool {
        let (i0, i1, p0) = (self.isar0, self.isar1, self.pfr0);
        match f {
            // PFR0.FP / AdvSIMD: 0xF means not implemented.
            Feat::Fp => field(p0, 16) != 0xf,
            Feat::AdvSimd => field(p0, 20) != 0xf,
            Feat::Fp16 => field(p0, 16) == 1 && field(p0, 20) == 1,
            Feat::Crc32 => field(i0, 16) >= 1,
            Feat::Aes => field(i0, 4) >= 1,
            Feat::Pmull => field(i0, 4) >= 2,
            Feat::Sha1 => field(i0, 8) >= 1,
            Feat::Sha256 => field(i0, 12) >= 1,
            Feat::Sha512 => field(i0, 12) >= 2,
            Feat::Sha3 => field(i0, 32) >= 1,
            Feat::Lse => field(i0, 20) >= 2,
            Feat::Lse2 => field(self.mmfr2, 32) >= 1,
            Feat::Rdm => field(i0, 28) >= 1,
            Feat::DotProd => field(i0, 44) >= 1,
            Feat::Fhm => field(i0, 48) >= 1,
            Feat::FlagM => field(i0, 52) >= 1,
            Feat::FlagM2 => field(i0, 52) >= 2,
            Feat::Rng => field(i0, 60) >= 1,
            Feat::Dpb => field(i1, 0) >= 1,
            Feat::Dpb2 => field(i1, 0) >= 2,
            Feat::Jscvt => field(i1, 12) >= 1,
            Feat::Fcma => field(i1, 16) >= 1,
            Feat::Lrcpc => field(i1, 20) >= 1,
            Feat::Lrcpc2 => field(i1, 20) >= 2,
            Feat::Frintts => field(i1, 32) >= 1,
            Feat::Sb => field(i1, 36) >= 1,
            Feat::Specres => field(i1, 40) >= 1,
            Feat::Bf16 => field(i1, 44) >= 1,
            Feat::I8mm => field(i1, 52) >= 1,
            Feat::Dit => field(p0, 48) >= 1,
            Feat::Csv2 => field(p0, 56) >= 1,
            Feat::Csv3 => field(p0, 60) >= 1,
        }
    }
}

impl Feat {
    /// `hw.optional.arm.<name>` leaf, or `None` when only a legacy name exists.
    pub fn arm_name(self) -> Option<&'static str> {
        Some(match self {
            Feat::Fp | Feat::AdvSimd => return None,
            Feat::Fp16 => "FEAT_FP16",
            Feat::Crc32 => "FEAT_CRC32",
            Feat::Aes => "FEAT_AES",
            Feat::Pmull => "FEAT_PMULL",
            Feat::Sha1 => "FEAT_SHA1",
            Feat::Sha256 => "FEAT_SHA256",
            Feat::Sha512 => "FEAT_SHA512",
            Feat::Sha3 => "FEAT_SHA3",
            Feat::Lse => "FEAT_LSE",
            Feat::Lse2 => "FEAT_LSE2",
            Feat::Rdm => "FEAT_RDM",
            Feat::DotProd => "FEAT_DotProd",
            Feat::Fhm => "FEAT_FHM",
            Feat::FlagM => "FEAT_FlagM",
            Feat::FlagM2 => "FEAT_FlagM2",
            Feat::Rng => "FEAT_RNG",
            Feat::Dpb => "FEAT_DPB",
            Feat::Dpb2 => "FEAT_DPB2",
            Feat::Jscvt => "FEAT_JSCVT",
            Feat::Fcma => "FEAT_FCMA",
            Feat::Lrcpc => "FEAT_LRCPC",
            Feat::Lrcpc2 => "FEAT_LRCPC2",
            Feat::Frintts => "FEAT_FRINTTS",
            Feat::Sb => "FEAT_SB",
            Feat::Specres => "FEAT_SPECRES",
            Feat::Bf16 => "FEAT_BF16",
            Feat::I8mm => "FEAT_I8MM",
            Feat::Dit => "FEAT_DIT",
            Feat::Csv2 => "FEAT_CSV2",
            Feat::Csv3 => "FEAT_CSV3",
        })
    }

    /// Capability-word bit for this feature, if the format has one.
    pub fn cap_bit(self) -> u64 {
        match self {
            Feat::Fp => bits::VFP | bits::FMA,
            Feat::AdvSimd => bits::ADV_SIMD | bits::ADV_SIMD_HPFP_CVT,
            Feat::Fp16 => bits::FP16,
            Feat::Crc32 => bits::CRC32,
            // One bit covers AES, PMULL, SHA1 and SHA256; set only when all four are present.
            Feat::Aes | Feat::Pmull | Feat::Sha1 | Feat::Sha256 => 0,
            Feat::Sha512 => bits::SHA512,
            Feat::Sha3 => bits::SHA3,
            Feat::Lse => bits::LSE,
            Feat::Lse2 => bits::LSE2,
            Feat::Rdm => bits::RDM,
            Feat::DotProd => bits::DOTPROD,
            Feat::Fhm => bits::FHM,
            Feat::FlagM => bits::FLAGM,
            Feat::FlagM2 => bits::FLAGM2,
            Feat::Rng | Feat::Bf16 | Feat::I8mm => 0,
            Feat::Dpb => bits::DPB,
            Feat::Dpb2 => bits::DPB2,
            Feat::Jscvt => bits::JSCVT,
            Feat::Fcma => bits::FCMA,
            Feat::Lrcpc => bits::LRCPC,
            Feat::Lrcpc2 => bits::LRCPC2,
            Feat::Frintts => bits::FRINTTS,
            Feat::Sb => bits::SB,
            Feat::Specres => bits::SPECRES,
            Feat::Dit => bits::DIT,
            Feat::Csv2 => bits::CSV2,
            Feat::Csv3 => bits::CSV3,
        }
    }
}

/// Capability-word bit values (interface facts, xnu-12377.121.6).
pub mod bits {
    pub const FP16: u64 = 1 << 3;
    pub const CACHE32: u64 = 1 << 4;
    pub const CACHE64: u64 = 1 << 5;
    pub const CACHE128: u64 = 1 << 6;
    pub const ADV_SIMD: u64 = 1 << 8;
    pub const ADV_SIMD_HPFP_CVT: u64 = 1 << 9;
    pub const VFP: u64 = 1 << 10;
    pub const EVENT: u64 = 1 << 12;
    pub const FMA: u64 = 1 << 13;
    pub const FHM: u64 = 1 << 14;
    pub const UP: u64 = 1 << 15;
    pub const NCPU_SHIFT: u32 = 16;
    pub const NCPU_MASK: u64 = 0xff << NCPU_SHIFT;
    pub const CRYPTO: u64 = 1 << 24;
    pub const LSE: u64 = 1 << 25;
    pub const CRC32: u64 = 1 << 26;
    pub const SHA512: u64 = 1 << 31;
    pub const SHA3: u64 = 1 << 32;
    pub const FCMA: u64 = 1 << 33;
    pub const FLAGM: u64 = 1 << 40;
    pub const FLAGM2: u64 = 1 << 41;
    pub const DOTPROD: u64 = 1 << 42;
    pub const RDM: u64 = 1 << 43;
    pub const SPECRES: u64 = 1 << 44;
    pub const SB: u64 = 1 << 45;
    pub const FRINTTS: u64 = 1 << 46;
    pub const LRCPC: u64 = 1 << 48;
    pub const LRCPC2: u64 = 1 << 49;
    pub const JSCVT: u64 = 1 << 50;
    pub const DPB: u64 = 1 << 52;
    pub const DPB2: u64 = 1 << 53;
    pub const LSE2: u64 = 1 << 54;
    pub const CSV2: u64 = 1 << 55;
    pub const CSV3: u64 = 1 << 56;
    pub const DIT: u64 = 1 << 57;
}

/// The 64-bit capability word for these registers, CPU count and cache line.
///
/// Not set, by choice: PAuth (Tirol runs plain arm64), fast TLS (the TLS register convention
/// belongs to the thread ticket), uncached normal memory, SME, AFP, FP sync exceptions.
pub fn capabilities(id: &IdRegs, ncpu: u32, line: u32) -> u64 {
    let mut c = bits::EVENT;
    for &f in ALL {
        if id.has(f) {
            c |= f.cap_bit();
        }
    }
    if [Feat::Aes, Feat::Pmull, Feat::Sha1, Feat::Sha256]
        .iter()
        .all(|&f| id.has(f))
    {
        c |= bits::CRYPTO;
    }
    c |= match line {
        32 => bits::CACHE32,
        64 => bits::CACHE64,
        128 => bits::CACHE128,
        _ => 0,
    };
    if ncpu == 1 {
        c |= bits::UP;
    }
    c | ((u64::from(ncpu.min(255)) << bits::NCPU_SHIFT) & bits::NCPU_MASK)
}
