//! Loader handoff v0: the read-only page whose address the kernel passes in x0.
//!
//! Little-endian, offsets in bytes from the start of the page:
//!
//! | off | size | field |
//! |----:|-----:|-------|
//! | 0 | 4 | magic `"TSH0"` (0x30485354) |
//! | 4 | 2 | version, 0 |
//! | 6 | 2 | header size, 128 |
//! | 8 | 4 | total size (header + tables + paths, at most one page) |
//! | 12 | 4 | flags: bit 0 = `exit_pc` valid; bit 1 = TLV table, bit 2 = lookup trailer, bit 3 = program globals (dyld.rs), bit 4 = wide event offsets |
//! | 16 | 8 | page size |
//! | 24 | 8 | main executable Mach header (slid) |
//! | 32 | 8 | main entry pc (LC_MAIN, slid) |
//! | 40 | 8 | interpreter Mach header (slid) |
//! | 48 | 8 | exit pc (`_exit` in libSystem, slid) or 0 |
//! | 56 | 8 | store VA |
//! | 64 | 8 | store size |
//! | 72 | 8 | argument block address (== entry sp) |
//! | 80 | 4 | number of initializers |
//! | 84 | 4 | number of images |
//! | 88 | 4+4 | main path offset, length |
//! | 96 | 4+4 | interpreter path offset, length |
//! | 104 | 8 | offset of initializer pcs, `u64[ninit]`, dependencies first |
//! | 112 | 8 | offset of images, `{header u64, slide u64}[nimages]`, main first |
//! | 120 | 8 | TLV table offset or 0 |
use alloc::vec::Vec;

pub const HANDOFF_MAGIC: u32 = 0x3048_5354; // "TSH0"
pub const HANDOFF_VERSION: u16 = 0;
pub const HEADER_SIZE: usize = 128;
pub const FLAG_EXIT_PC: u32 = 1;
const FLAG_TLV: u32 = 2;
pub const MAX_INIT: usize = 64;
const WIDE_MAX_INIT: usize = 320;
const FLAG_WIDE: u32 = 16;

// Keep TASK_DYLD_INFO in the final word, including after appending paths.
pub(crate) fn fits(len: usize, page: u64, wide: bool) -> bool {
    if wide {
        page == 16384 && len <= 16384 - 8
    } else {
        len as u64 <= page
    }
}

#[test]
fn wide_page_reserves_last_word() {
    assert!(fits(16376, 16384, true));
    assert!(!fits(16377, 16384, true));
    assert!(!fits(1024, 4096, true));
    assert!(fits(16384, 16384, false));
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Handoff<'a> {
    pub page_size: u64,
    pub main_header: u64,
    pub main_entry: u64,
    pub interp_header: u64,
    pub exit_pc: u64,
    pub store_va: u64,
    pub store_size: u64,
    pub stack_block: u64,
    pub inits: &'a [u64],
    pub images: &'a [(u64, u64)],
    pub main_path: &'a str,
    pub interp_path: &'a str,
}

impl Handoff<'_> {
    /// Encoded bytes, or `None` when the tables do not fit one page or exceed v0 bounds.
    pub fn encode(&self) -> Option<Vec<u8>> {
        self.encode_with_tlv(&[], false)
    }

    pub(crate) fn encode_with_tlv(
        &self,
        calls: &[crate::tlv::Registration],
        wide: bool,
    ) -> Option<Vec<u8>> {
        if calls.len() > self.images.len() {
            return None;
        }
        let max_init = if wide { WIDE_MAX_INIT } else { MAX_INIT };
        if self.inits.len() > max_init
            || self.images.is_empty()
            || self.images.len() > tirol_linker::LARGE_MAX_IMAGES
        {
            return None;
        }
        let mut o = alloc::vec![0u8; HEADER_SIZE];
        let init_off = o.len();
        for pc in self.inits {
            o.extend_from_slice(&pc.to_le_bytes());
        }
        let img_off = o.len();
        for (h, s) in self.images {
            o.extend_from_slice(&h.to_le_bytes());
            o.extend_from_slice(&s.to_le_bytes());
        }
        if !calls.is_empty() {
            let off = o.len() as u64;
            o[120..128].copy_from_slice(&off.to_le_bytes());
            o.extend_from_slice(&(calls.len() as u64).to_le_bytes());
            for call in calls {
                for arg in call {
                    o.extend_from_slice(&arg.to_le_bytes());
                }
            }
        }
        let mpo = o.len();
        o.extend_from_slice(self.main_path.as_bytes());
        o.push(0);
        let ipo = o.len();
        o.extend_from_slice(self.interp_path.as_bytes());
        o.push(0);
        if !fits(o.len(), self.page_size, wide) {
            return None;
        }
        let total = o.len() as u32;
        let mut flags = if self.exit_pc != 0 { FLAG_EXIT_PC } else { 0 };
        if wide {
            flags |= FLAG_WIDE;
        }
        if !calls.is_empty() {
            flags |= FLAG_TLV;
        }
        let mut w = |off: usize, b: &[u8]| o[off..off + b.len()].copy_from_slice(b);
        w(0, &HANDOFF_MAGIC.to_le_bytes());
        w(4, &HANDOFF_VERSION.to_le_bytes());
        w(6, &(HEADER_SIZE as u16).to_le_bytes());
        w(8, &total.to_le_bytes());
        w(12, &flags.to_le_bytes());
        w(16, &self.page_size.to_le_bytes());
        w(24, &self.main_header.to_le_bytes());
        w(32, &self.main_entry.to_le_bytes());
        w(40, &self.interp_header.to_le_bytes());
        w(48, &self.exit_pc.to_le_bytes());
        w(56, &self.store_va.to_le_bytes());
        w(64, &self.store_size.to_le_bytes());
        w(72, &self.stack_block.to_le_bytes());
        w(80, &(self.inits.len() as u32).to_le_bytes());
        w(84, &(self.images.len() as u32).to_le_bytes());
        w(88, &(mpo as u32).to_le_bytes());
        w(92, &(self.main_path.len() as u32).to_le_bytes());
        w(96, &(ipo as u32).to_le_bytes());
        w(100, &(self.interp_path.len() as u32).to_le_bytes());
        w(104, &(init_off as u64).to_le_bytes());
        w(112, &(img_off as u64).to_le_bytes());
        Some(o)
    }
}
