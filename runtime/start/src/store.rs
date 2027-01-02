//! Bounded, read-only guest image store (v0).
//!
//! Exact-path lookup only: no directory walk, no host file system, no search path. The
//! same bytes are used by the planner, by the loader, and, serialized with [`GuestStore::blob`],
//! by the guest, which maps it read-only.
use crate::StartError;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use tirol_link_plan::Store;

pub const STORE_MAGIC: u32 = 0x3054_5354; // "TST0"
pub const STORE_VERSION: u32 = 0;
pub const MAX_STORE_ENTRIES: usize = 64;
pub const LARGE_STORE_ENTRIES: usize = tirol_linker::LARGE_MAX_IMAGES + 1;
pub const MAX_STORE_BYTES: usize = 16 << 20;
pub const CPU_STORE_BYTES: usize = 268 << 20;
pub const LARGE_STORE_BYTES: usize = 128 << 20;
pub const MAX_PATH: usize = 1024;
const HEADER: usize = 16;
const ENTRY: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Kind {
    Executable = 1,
    Dylib = 2,
    Interpreter = 3,
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub path: String,
    pub kind: Kind,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, Default)]
pub struct GuestStore {
    entries: Vec<Entry>,
    large: bool,
    cpu: bool,
    pub(crate) verify_interpreter: bool,
    pub(crate) wide_init: bool,
}

/// Absolute, no empty, `.` or `..` component, no NUL, bounded.
pub fn valid_path(p: &str) -> bool {
    p.len() > 1
        && p.len() <= MAX_PATH
        && p.starts_with('/')
        && !p.contains('\0')
        && p[1..]
            .split('/')
            .all(|c| !c.is_empty() && c != "." && c != "..")
}

impl GuestStore {
    pub fn new() -> Self {
        GuestStore::default()
    }

    /// Larger input budget for preflight. This does not increase the
    /// launcher's physical frame or mapping budget.
    pub fn large() -> Self {
        Self {
            large: true,
            ..Self::default()
        }
    }

    /// Standalone CPU image, requiring verified aliases at launch.
    pub fn cpu() -> Self {
        Self {
            cpu: true,
            ..Self::large()
        }
    }

    /// CPU staging with mandatory interpreter integrity. Not serialized to TST0.
    pub fn cpu_with_signed_interpreter() -> Self {
        Self {
            verify_interpreter: true,
            ..Self::cpu()
        }
    }

    /// Opt in to the wide event format with mandatory signed interpreter checks.
    pub fn cpu_with_wide_init() -> Self {
        Self {
            wide_init: true,
            ..Self::cpu_with_signed_interpreter()
        }
    }

    pub fn add(&mut self, path: &str, kind: Kind, bytes: Vec<u8>) -> Result<(), StartError> {
        let bad = |why| StartError::Store {
            path: path.to_string(),
            why,
        };
        if !valid_path(path) {
            return Err(bad("path is not an absolute normalized store path"));
        }
        if self.entries.iter().any(|e| e.path == path) {
            return Err(bad("duplicate path"));
        }
        let max_entries = if self.large {
            LARGE_STORE_ENTRIES
        } else {
            MAX_STORE_ENTRIES
        };
        if self.entries.len() >= max_entries {
            return Err(bad("too many entries"));
        }
        let used: usize = self
            .entries
            .iter()
            .map(|e| e.bytes.len() + e.path.len())
            .sum();
        let count = self.entries.len() + 1;
        // Keep the v0 allowance for small stores. Each path and payload can
        // independently require up to seven bytes of padding in blob().
        let padding = if self.cpu {
            // Charge exact TST0 alignment, including the prospective entry.
            let pad = |n: usize| n.next_multiple_of(8) - n;
            self.entries
                .iter()
                .map(|e| pad(e.bytes.len()) + pad(e.path.len()))
                .sum::<usize>()
                + pad(path.len())
                + pad(bytes.len())
        } else {
            512.max(2 * 7 * count)
        };
        let limit = if self.cpu {
            CPU_STORE_BYTES
        } else if self.large {
            LARGE_STORE_BYTES
        } else {
            MAX_STORE_BYTES
        };
        if used + bytes.len() + path.len() + HEADER + ENTRY * count + padding > limit {
            return Err(bad("store size bound exceeded"));
        }
        self.entries.push(Entry {
            path: path.to_string(),
            kind,
            bytes,
        });
        Ok(())
    }

    pub fn entry(&self, path: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.path == path)
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// v0 blob: header {magic, version, count, total}, `count` 32-byte entries
    /// {path_off u32, path_len u32, kind u32, 0 u32, data_off u64, data_len u64},
    /// then paths and 8-aligned data. All offsets are from the blob start.
    pub fn blob(&self) -> Vec<u8> {
        let n = self.entries.len();
        let mut out = alloc::vec![0u8; HEADER + ENTRY * n];
        let mut at = Vec::with_capacity(n);
        for e in &self.entries {
            let po = out.len();
            out.extend_from_slice(e.path.as_bytes());
            while out.len() % 8 != 0 {
                out.push(0);
            }
            let dof = out.len();
            out.extend_from_slice(&e.bytes);
            while out.len() % 8 != 0 {
                out.push(0);
            }
            at.push((po, dof));
        }
        let total = out.len() as u32;
        out[0..4].copy_from_slice(&STORE_MAGIC.to_le_bytes());
        out[4..8].copy_from_slice(&STORE_VERSION.to_le_bytes());
        out[8..12].copy_from_slice(&(n as u32).to_le_bytes());
        out[12..16].copy_from_slice(&total.to_le_bytes());
        for (i, (e, (po, dof))) in self.entries.iter().zip(at).enumerate() {
            let b = HEADER + ENTRY * i;
            out[b..b + 4].copy_from_slice(&(po as u32).to_le_bytes());
            out[b + 4..b + 8].copy_from_slice(&(e.path.len() as u32).to_le_bytes());
            out[b + 8..b + 12].copy_from_slice(&(e.kind as u32).to_le_bytes());
            out[b + 16..b + 24].copy_from_slice(&(dof as u64).to_le_bytes());
            out[b + 24..b + 32].copy_from_slice(&(e.bytes.len() as u64).to_le_bytes());
        }
        out
    }
}

/// The planner and loader see executables and libraries only, never the interpreter.
impl Store for GuestStore {
    fn cpu_frames(&self) -> bool {
        self.cpu
    }

    fn large_store(&self) -> bool {
        self.large
    }

    fn get(&self, path: &str) -> Option<&[u8]> {
        self.entry(path)
            .filter(|e| e.kind != Kind::Interpreter)
            .map(|e| e.bytes.as_slice())
    }
}
