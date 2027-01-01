//! Host-only test doubles: fixture loading, an A06 test address space, and a small
//! AArch64 interpreter. None of this is part of the library or a claim about real EL0
//! execution; the real path is the kernel's user-mode entry (C05/C06).
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Command;
use std::sync::OnceLock;
use tirol_linker::{Cpu, Fault};
use tirol_memory::{
    Access, Action, AddressSpace, FrameAllocator, Granule, HwSink, Layout, PhysMem, Probe,
    SliceMemory,
};

pub const MAIN: &str = "/bin/tlink";
pub const TWO: &str = "/usr/lib/libtwo.dylib";
pub const LIB: &str = "/usr/lib/libtlink.dylib";
pub const PAGE: u64 = 0x4000;
pub const RAM_BASE: u64 = 0x4000_0000;
pub const FRAMES: usize = 64;
pub const SLOTS: usize = 64;

pub type Case = Vec<(String, Vec<u8>)>;

fn store_path(file: &str) -> String {
    if file.ends_with(".dylib") {
        format!("/usr/lib/{file}")
    } else {
        format!("/bin/{file}")
    }
}

/// Run a fixture generator into `target/<dir>` once and read every case directory.
pub fn generate(gen: PathBuf, dir: &str, path_of: fn(&str) -> String) -> BTreeMap<String, Case> {
    let out = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join(dir);
    let _ = std::fs::remove_dir_all(&out);
    let st = Command::new("python3")
        .arg("-I")
        .arg(&gen)
        .arg(&out)
        .status()
        .expect("python3");
    assert!(st.success(), "fixture generator {gen:?} failed");
    let mut all = BTreeMap::new();
    for e in std::fs::read_dir(&out).unwrap() {
        let e = e.unwrap();
        if !e.file_type().unwrap().is_dir() {
            continue;
        }
        let mut c = Case::new();
        for f in std::fs::read_dir(e.path()).unwrap() {
            let f = f.unwrap();
            let name = f.file_name().into_string().unwrap();
            c.push((path_of(&name), std::fs::read(f.path()).unwrap()));
        }
        c.sort();
        all.insert(e.file_name().into_string().unwrap(), c);
    }
    all
}

pub fn fixtures() -> &'static BTreeMap<String, Case> {
    static F: OnceLock<BTreeMap<String, Case>> = OnceLock::new();
    F.get_or_init(|| {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        generate(root.join("fixtures/gen.py"), "fixtures-test", store_path)
    })
}

pub fn case(name: &str) -> Case {
    fixtures()
        .get(name)
        .unwrap_or_else(|| panic!("no fixture {name}"))
        .clone()
}

pub fn store(c: &Case) -> Vec<(&str, &[u8])> {
    c.iter().map(|(p, b)| (p.as_str(), b.as_slice())).collect()
}

#[derive(Default)]
pub struct Rec(pub Vec<Action>);
impl HwSink for Rec {
    fn push(&mut self, a: Action) {
        self.0.push(a);
    }
}

/// A fresh 1 MiB test machine: RAM, frame allocator, hardware-action recorder.
pub struct Machine {
    pub ram: Vec<u8>,
    pub frames: FrameAllocator<FRAMES>,
    pub hw: Rec,
}

impl Machine {
    pub fn new() -> Self {
        Machine {
            ram: vec![0xAA; FRAMES * PAGE as usize],
            frames: FrameAllocator::new(Granule::K16, RAM_BASE, FRAMES as u64 * PAGE, &[]).unwrap(),
            hw: Rec::default(),
        }
    }
    pub fn space(&mut self) -> AddressSpace<SLOTS> {
        AddressSpace::new(
            &mut self.frames,
            1,
            Layout {
                lo: PAGE,
                hi: 1 << 47,
            },
        )
        .unwrap()
    }
}

/// Returning to this address ends a call. It is outside user VA, so no code lives there.
pub const RETURN: u64 = 0xffff_ffff_ffff_fff0;
const MAX_STEPS: usize = 10_000;

/// Interpreter for exactly the A64 forms the C03 fixtures use: ADRP, ADD (immediate,
/// 64-bit, no shift), ADD (shifted register, 64-bit, LSL #0), LDR/STR (64-bit, unsigned
/// offset), BR, BLR, RET. Register 31 is refused. Every fetch needs execute permission,
/// every load read and every store write permission in the A06 space. Its decoding was
/// cross-checked against llvm-objdump's disassembly of the fixtures (check.py).
pub struct Interp<'a, 'm, const P: usize> {
    pub space: &'a AddressSpace<P>,
    pub mem: &'a mut SliceMemory<'m>,
    pub calls: Vec<u64>,
    pub steps: usize,
}

impl<'a, 'm, const P: usize> Interp<'a, 'm, P> {
    pub fn new(space: &'a AddressSpace<P>, mem: &'a mut SliceMemory<'m>) -> Self {
        Interp {
            space,
            mem,
            calls: Vec::new(),
            steps: 0,
        }
    }
    pub fn read_u64(&self, va: u64) -> Option<u64> {
        let mut b = [0u8; 8];
        self.space.copy_in(self.mem, va, &mut b).ok()?;
        Some(u64::from_le_bytes(b))
    }
}

fn reg(w: u32, at: u32) -> Result<usize, &'static str> {
    let r = ((w >> at) & 31) as usize;
    if r == 31 {
        Err("register 31 not supported")
    } else {
        Ok(r)
    }
}

impl<const P: usize> Cpu for Interp<'_, '_, P> {
    fn call(&mut self, entry: u64, args: &[u64]) -> Result<u64, Fault> {
        self.calls.push(entry);
        let mut x = [0u64; 31];
        x[..args.len()].copy_from_slice(args);
        x[30] = RETURN;
        let mut pc = entry;
        for _ in 0..MAX_STEPS {
            if pc == RETURN {
                return Ok(x[0]);
            }
            self.steps += 1;
            let f = |why| Fault { pc, why };
            if pc % 4 != 0 {
                return Err(f("misaligned pc"));
            }
            let pa = match self.space.probe(pc, Access::Exec) {
                Probe::Mapped { pa } => pa,
                _ => return Err(f("instruction fetch without execute permission")),
            };
            let mut ib = [0u8; 4];
            self.mem.read(pa, &mut ib).map_err(|_| f("fetch"))?;
            let w = u32::from_le_bytes(ib);
            let mut next = pc + 4;
            if w & 0x9F00_0000 == 0x9000_0000 {
                let rd = reg(w, 0).map_err(f)?;
                let imm = ((((w >> 5) & 0x7ffff) << 2) | ((w >> 29) & 3)) as u64;
                let imm = ((imm << 43) as i64 >> 43) << 12; // sign-extend 21 bits, pages
                x[rd] = (pc & !0xfff).wrapping_add(imm as u64);
            } else if w & 0xFFC0_0000 == 0x9100_0000 {
                let (rd, rn) = (reg(w, 0).map_err(f)?, reg(w, 5).map_err(f)?);
                x[rd] = x[rn].wrapping_add(((w >> 10) & 0xfff) as u64);
            } else if w & 0xFFE0_FC00 == 0x8B00_0000 {
                let (rd, rn, rm) = (
                    reg(w, 0).map_err(f)?,
                    reg(w, 5).map_err(f)?,
                    reg(w, 16).map_err(f)?,
                );
                x[rd] = x[rn].wrapping_add(x[rm]);
            } else if w & 0xFFC0_0000 == 0xF940_0000 {
                let (rt, rn) = (reg(w, 0).map_err(f)?, reg(w, 5).map_err(f)?);
                let va = x[rn].wrapping_add((((w >> 10) & 0xfff) as u64) * 8);
                let mut b = [0u8; 8];
                self.space
                    .copy_in(self.mem, va, &mut b)
                    .map_err(|_| f("load without read permission"))?;
                x[rt] = u64::from_le_bytes(b);
            } else if w & 0xFFC0_0000 == 0xF900_0000 {
                let (rt, rn) = (reg(w, 0).map_err(f)?, reg(w, 5).map_err(f)?);
                let va = x[rn].wrapping_add((((w >> 10) & 0xfff) as u64) * 8);
                self.space
                    .copy_out(self.mem, va, &x[rt].to_le_bytes())
                    .map_err(|_| f("store without write permission"))?;
            } else if w & 0xFFFF_FC1F == 0xD61F_0000 {
                next = x[reg(w, 5).map_err(f)?];
            } else if w & 0xFFFF_FC1F == 0xD63F_0000 {
                let t = x[reg(w, 5).map_err(f)?];
                x[30] = pc + 4;
                next = t;
            } else if w & 0xFFFF_FC1F == 0xD65F_0000 {
                next = x[reg(w, 5).map_err(f)?];
            } else {
                return Err(f("unsupported instruction"));
            }
            pc = next;
        }
        Err(Fault {
            pc,
            why: "step limit",
        })
    }
}
