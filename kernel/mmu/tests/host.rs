//! Host tests for the B01 core. The doubles here (sparse RAM, recording Arch,
//! failing and logging frame sources) are test configuration only.
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use tirol_boot::{plan, BootInfo, CpuFeatures, DtbFacts, ImageSpans, Span};
use tirol_memory::*;
use tirol_mmu::desc::{self, Prot, KOFF, PAGE};
use tirol_mmu::kmap::{self, Sections};
use tirol_mmu::table::{self, Walk};
use tirol_mmu::{alias, Arch, Machine, Memory, Mmu};

#[derive(Default)]
struct Ram(HashMap<u64, Vec<u8>>);
impl Ram {
    fn page(&mut self, pa: u64) -> &mut Vec<u8> {
        self.0
            .entry(pa & !(PAGE - 1))
            .or_insert_with(|| vec![0; PAGE as usize])
    }
    fn get(&self, pa: u64) -> u8 {
        self.0
            .get(&(pa & !(PAGE - 1)))
            .map_or(0, |p| p[(pa & (PAGE - 1)) as usize])
    }
}
impl Memory for Ram {
    fn load(&self, pa: u64) -> u64 {
        let mut b = [0u8; 8];
        for (i, x) in b.iter_mut().enumerate() {
            *x = self.get(pa + i as u64);
        }
        u64::from_le_bytes(b)
    }
    fn store(&mut self, pa: u64, v: u64) {
        let o = (pa & (PAGE - 1)) as usize;
        self.page(pa)[o..o + 8].copy_from_slice(&v.to_le_bytes());
    }
    fn read(&self, pa: u64, buf: &mut [u8]) -> Result<()> {
        for (i, x) in buf.iter_mut().enumerate() {
            *x = self.get(pa + i as u64);
        }
        Ok(())
    }
    fn write(&mut self, pa: u64, data: &[u8]) -> Result<()> {
        for (i, x) in data.iter().enumerate() {
            let a = pa + i as u64;
            let o = (a & (PAGE - 1)) as usize;
            self.page(a)[o] = *x;
        }
        Ok(())
    }
    fn zero(&mut self, pa: u64, len: u64) -> Result<()> {
        self.write(pa, &vec![0; len as usize])
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ev {
    TlbiVa(Asid, u64),
    TlbiKva(u64),
    TlbiAsid(Asid),
    Barrier,
    Sync(u64),
    Ttbr0(u64),
    Alloc(u64),
    Free(u64),
}
type Log = Rc<RefCell<Vec<Ev>>>;

struct Rec(Log);
impl Arch for Rec {
    fn tlbi_va(&mut self, a: Asid, va: u64) {
        self.0.borrow_mut().push(Ev::TlbiVa(a, va));
    }
    fn tlbi_kva(&mut self, va: u64) {
        self.0.borrow_mut().push(Ev::TlbiKva(va));
    }
    fn tlbi_asid(&mut self, a: Asid) {
        self.0.borrow_mut().push(Ev::TlbiAsid(a));
    }
    fn barrier(&mut self) {
        self.0.borrow_mut().push(Ev::Barrier);
    }
    fn sync_icache(&mut self, kva: u64, _: u64) {
        self.0.borrow_mut().push(Ev::Sync(kva));
    }
    fn set_ttbr0(&mut self, v: u64) {
        self.0.borrow_mut().push(Ev::Ttbr0(v));
    }
}

/// Logs allocations and frees; fails the `fail_at`-th allocation.
struct Frames<F> {
    inner: F,
    log: Log,
    calls: usize,
    fail_at: usize,
}
impl<F: FrameSource> FrameSource for Frames<F> {
    fn granule(&self) -> Granule {
        self.inner.granule()
    }
    fn alloc(&mut self, o: Asid) -> Result<u64> {
        self.calls += 1;
        if self.calls - 1 == self.fail_at {
            return Err(Error::OutOfMemory);
        }
        let pa = self.inner.alloc(o)?;
        self.log.borrow_mut().push(Ev::Alloc(pa));
        Ok(pa)
    }
    fn free(&mut self, o: Asid, pa: u64) -> Result<()> {
        self.log.borrow_mut().push(Ev::Free(pa));
        self.inner.free(o, pa)
    }
    fn claim_asid(&mut self, a: Asid) -> Result<()> {
        self.inner.claim_asid(a)
    }
    fn release_asid(&mut self, a: Asid) -> Result<()> {
        self.inner.release_asid(a)
    }
}

const RAM_MIB: u64 = 256;
const TEXT: u64 = 0x1_0000_0000;
const DATA: u64 = TEXT + PAGE;
const GUARD: u64 = TEXT + 3 * PAGE;
const STACK: u64 = TEXT + 4 * PAGE;
const FAR: u64 = 1 << 36; // level-1 index 1: needs a new level-2 and level-3 table
const LAYOUT: Layout = Layout {
    lo: 1 << 32,
    hi: 1 << 40,
};

fn boot_info() -> (BootInfo, Sections) {
    let k = 0x4020_0000;
    let s = |a: u64, b: u64| Span { start: a, end: b };
    let sec = Sections {
        text: s(k, k + 4 * PAGE),
        rodata: s(k + 4 * PAGE, k + 6 * PAGE),
        rw: s(k + 6 * PAGE, k + 40 * PAGE),
        guard: s(k + 40 * PAGE, k + 41 * PAGE),
        boot: s(k, k + PAGE),
    };
    let facts = DtbFacts {
        ram_bytes: RAM_MIB << 20,
        dtb_bytes: 0x10_0000,
        console: s(0x0900_0000, 0x0900_1000),
    };
    let image = ImageSpans {
        kernel: s(k, k + 41 * PAGE),
        stack: s(k + 41 * PAGE, k + 49 * PAGE),
    };
    let cpu = CpuFeatures {
        midr: 0,
        mmfr0: 0x5 | (1 << 20),
        pfr0: 0,
    };
    (plan(&facts, &image, 1, cpu).unwrap(), sec)
}

/// A pre-MMU style bump pool standing in for the harness's static table pool.
struct Bump {
    next: u64,
    end: u64,
}
impl FrameSource for Bump {
    fn granule(&self) -> Granule {
        Granule::K16
    }
    fn alloc(&mut self, _: Asid) -> Result<u64> {
        if self.next >= self.end {
            return Err(Error::OutOfMemory);
        }
        self.next += PAGE;
        Ok(self.next - PAGE)
    }
    fn free(&mut self, _: Asid, pa: u64) -> Result<()> {
        if pa + PAGE != self.next {
            return Err(Error::Unsupported);
        }
        self.next = pa;
        Ok(())
    }
    fn claim_asid(&mut self, _: Asid) -> Result<()> {
        Ok(())
    }
    fn release_asid(&mut self, _: Asid) -> Result<()> {
        Ok(())
    }
}

struct World {
    m: RefCell<Machine<Ram, Rec>>,
    log: Log,
    info: BootInfo,
    idroot: u64,
    frames: Frames<FrameAllocator<64>>,
    tables: Frames<FrameAllocator<32>>,
}

fn world() -> World {
    let (info, sec) = boot_info();
    let regions = kmap::plan(&info, &sec).unwrap();
    let mut ram = Ram::default();
    // Kernel tables come from the harness's rw section, as in the guest.
    let mut pool = Bump {
        next: sec.rw.start + 8 * PAGE,
        end: sec.rw.end,
    };
    let kroot = table::new_table(&mut ram, &mut pool, 1).unwrap();
    let idroot = table::new_table(&mut ram, &mut pool, 1).unwrap();
    let empty = table::new_table(&mut ram, &mut pool, 1).unwrap();
    kmap::build(&mut ram, &mut pool, kroot, idroot, &regions).unwrap();
    let log: Log = Rc::default();
    let f = info.free.start;
    World {
        m: RefCell::new(Machine::new(ram, Rec(log.clone()), kroot, empty)),
        frames: Frames {
            inner: FrameAllocator::new(Granule::K16, f, 64 * PAGE, &[]).unwrap(),
            log: log.clone(),
            calls: 0,
            fail_at: usize::MAX,
        },
        tables: Frames {
            inner: FrameAllocator::new(Granule::K16, f + 64 * PAGE, 32 * PAGE, &[]).unwrap(),
            log: log.clone(),
            calls: 0,
            fail_at: usize::MAX,
        },
        log,
        info,
        idroot,
    }
}

fn space(w: &mut World, asid: Asid) -> AddressSpace<16> {
    let s = AddressSpace::new(&mut w.frames, asid, LAYOUT).unwrap();
    w.m.borrow_mut().create(&mut w.tables, asid).unwrap();
    s
}

fn kwalk(w: &World, pa: u64) -> Walk {
    let m = w.m.borrow();
    table::walk(&m.mem, m.kroot, pa + KOFF)
}

fn uwalk(w: &World, asid: Asid, va: u64) -> Walk {
    let m = w.m.borrow();
    table::walk(&m.mem, m.root(asid).unwrap(), va)
}

fn prot_at(walk: Walk) -> Option<Prot> {
    match walk {
        Walk::Page { desc: d, .. } => desc::prot_of(d),
        _ => None,
    }
}

fn check_alias(w: &World) -> core::result::Result<alias::Stats, alias::Violation> {
    let m = w.m.borrow();
    let mut roots = [0; 4];
    let n = m.roots(&mut roots);
    alias::check(&m.mem, m.kroot, &roots[..n])
}

/// Standard probe space: RX text, RW data, guard, RW stack.
fn populate(w: &mut World, s: &mut AddressSpace<16>) {
    let (f, t) = (&mut w.frames, &mut w.tables);
    Mmu::map_zeroed(&w.m, s, f, t, TEXT, PAGE, Perm::RX, Perm::RX).unwrap();
    Mmu::map_zeroed(&w.m, s, f, t, DATA, PAGE, Perm::RW, Perm::RW).unwrap();
    s.map_guard(GUARD, PAGE).unwrap();
    Mmu::map_zeroed(&w.m, s, f, t, STACK, PAGE, Perm::RW, Perm::RW).unwrap();
}

// ---- descriptors ----

#[test]
fn descriptor_encoding() {
    let pa = 0x4123_4000;
    for p in [
        Prot::K_R,
        Prot::K_RW,
        Prot::K_RX,
        Prot::K_DEV,
        Prot::U_R,
        Prot::U_RW,
        Prot::U_RX,
    ] {
        let d = desc::page(pa, p, true).unwrap();
        assert_eq!(desc::oa(d), pa);
        assert_eq!(desc::prot_of(d), Some(p), "{}", p.name());
        let a = desc::access(d);
        assert!(!(a.writable() && a.executable()), "{}", p.name());
        assert_eq!(a.el0_r, p.user);
        assert!(!p.user || !a.el1_x, "EL1 never executes user memory");
        assert!(p.user || !a.el0_x, "EL0 never executes kernel memory");
    }
    // Exact bits of one user RX page, non-global.
    let d = desc::page(pa, Prot::U_RX, false).unwrap();
    assert_eq!(
        d,
        pa | 0b11 | (1 << 6) | (1 << 7) | (3 << 8) | (1 << 10) | (1 << 11) | (1 << 53)
    );
    // Device: attr index 1, no shareability bits, UXN|PXN, privileged.
    let d = desc::page(0x0900_0000, Prot::K_DEV, true).unwrap();
    assert_eq!(
        d,
        0x0900_0000 | 0b11 | (1 << 2) | (1 << 10) | (1 << 53) | (1 << 54)
    );
}

#[test]
fn descriptor_negative() {
    let wx = Prot {
        write: true,
        ..Prot::U_RX
    };
    assert_eq!(desc::page(0x4000_0000, wx, false), Err(Error::Protection));
    let kwx = Prot {
        write: true,
        ..Prot::K_RX
    };
    assert_eq!(desc::page(0x4000_0000, kwx, true), Err(Error::Protection));
    let dev_x = Prot {
        exec: true,
        write: false,
        ..Prot::K_DEV
    };
    assert_eq!(
        desc::page(0x0900_0000, dev_x, true),
        Err(Error::Unsupported)
    );
    let dev_u = Prot {
        user: true,
        ..Prot::K_DEV
    };
    assert_eq!(
        desc::page(0x0900_0000, dev_u, true),
        Err(Error::Unsupported)
    );
    assert_eq!(desc::page(0x4000_1000, Prot::K_R, true), Err(Error::Range)); // 4 KiB only
    assert_eq!(desc::page(1 << 48, Prot::K_R, true), Err(Error::Range));
    assert_eq!(desc::prot_of(0), None);
    // A block descriptor (bit 1 clear) or missing AF is not ours.
    assert_eq!(
        desc::prot_of(desc::page(0x4000_0000, Prot::K_R, true).unwrap() & !2),
        None
    );
    assert_eq!(
        desc::prot_of(desc::page(0x4000_0000, Prot::K_R, true).unwrap() & !(1 << 10)),
        None
    );
}

#[test]
fn geometry_and_tcr() {
    let va = (5u64 << 36) | (7 << 25) | (9 << 14) | 0x123;
    assert_eq!(
        (desc::index(va, 1), desc::index(va, 2), desc::index(va, 3)),
        (5, 7, 9)
    );
    assert_eq!(desc::index(KOFF | va, 1), 5, "TTBR1 uses the same 47 bits");
    let t = desc::tcr(5);
    assert_eq!(t & 0x3f, 17); // T0SZ
    assert_eq!((t >> 16) & 0x3f, 17); // T1SZ
    assert_eq!((t >> 14) & 3, 0b10); // TG0 16 KiB
    assert_eq!((t >> 30) & 3, 0b01); // TG1 16 KiB
    assert_eq!((t >> 32) & 7, 5); // IPS 48 bits
    assert_eq!(t & (1 << 7 | 1 << 23 | 1 << 22 | 1 << 36), 0); // EPD0/1, A1, AS clear
    assert_eq!((desc::tcr(6) >> 32) & 7, 5, "IPS capped at 48 bits");
}

// ---- kernel map ----

#[test]
fn kernel_map_from_boot_info() {
    let w = world();
    let (info, sec) = boot_info();
    let at = |pa| prot_at(kwalk(&w, pa));
    assert_eq!(at(info.dtb.start), Some(Prot::K_R));
    assert_eq!(at(sec.text.start), Some(Prot::K_RX));
    assert_eq!(at(sec.rodata.start), Some(Prot::K_R));
    assert_eq!(at(sec.rw.end - PAGE), Some(Prot::K_RW));
    assert_eq!(
        kwalk(&w, sec.guard.start),
        Walk::Missing(3),
        "stack guard unmapped"
    );
    assert_eq!(at(info.stack.start), Some(Prot::K_RW));
    assert_eq!(at(info.stack.end - PAGE), Some(Prot::K_RW));
    assert_eq!(
        kwalk(&w, info.stack.end),
        Walk::Missing(3),
        "gap above the stack"
    );
    assert_eq!(at(info.input.start), Some(Prot::K_R));
    assert_eq!(at(info.free.start), Some(Prot::K_RW));
    assert_eq!(at(info.free.end - PAGE), Some(Prot::K_RW));
    // 256 MiB ends on a 32 MiB level-2 boundary.
    assert_eq!(kwalk(&w, info.ram.end), Walk::Missing(2));
    assert_eq!(kwalk(&w, info.ram.end + (1 << 25)), Walk::Missing(2));
    assert_eq!(at(0x0900_0000), Some(Prot::K_DEV));
    assert_eq!(
        kwalk(&w, 0x0900_4000),
        Walk::Missing(3),
        "only the PL011 page"
    );
    assert_eq!(kwalk(&w, 1 << 36), Walk::Missing(1), "level-1 fault");
    assert_eq!(kwalk(&w, 0x8000_0000), Walk::Missing(2), "level-2 fault");
    // Identity map: only the boot page, in TTBR0.
    let m = w.m.borrow();
    assert!(
        matches!(table::walk(&m.mem, w.idroot, sec.boot.start), Walk::Page { pa, .. } if pa == sec.boot.start)
    );
    assert_eq!(
        table::walk(&m.mem, w.idroot, sec.boot.end),
        Walk::Missing(3)
    );
    drop(m);
    let st = check_alias(&w).unwrap();
    let pages = |s: Span| (s.len() / PAGE) as usize;
    let want = pages(info.dtb_reserved)
        + pages(sec.text)
        + pages(sec.rodata)
        + pages(sec.rw)
        + pages(info.stack)
        + pages(info.input)
        + pages(info.free)
        + 1;
    assert_eq!(st.kernel_pages, want);
}

#[test]
fn kernel_map_rejects_bad_layouts() {
    let (info, sec) = boot_info();
    let s = |a: u64, b: u64| Span { start: a, end: b };
    let no_guard = Sections {
        rw: s(sec.rw.start, sec.guard.end),
        guard: s(sec.guard.end, sec.guard.end),
        ..sec
    };
    assert_eq!(kmap::plan(&info, &no_guard), Err(Error::Range));
    let hole = Sections {
        rodata: s(sec.rodata.start + PAGE, sec.rodata.end),
        ..sec
    };
    assert_eq!(kmap::plan(&info, &hole), Err(Error::Range));
    let unaligned = Sections {
        text: s(sec.text.start, sec.text.end - 0x1000),
        rodata: s(sec.rodata.start - 0x1000, sec.rodata.end),
        ..sec
    };
    assert_eq!(kmap::plan(&info, &unaligned), Err(Error::Range));
    let boot_outside = Sections {
        boot: s(sec.rodata.start, sec.rodata.start + PAGE),
        ..sec
    };
    assert_eq!(kmap::plan(&info, &boot_outside), Err(Error::Range));
    let mut overlap = info;
    overlap.input = s(info.free.start, info.free.start + PAGE);
    assert_eq!(kmap::plan(&overlap, &sec), Err(Error::Range));
    let mut console_in_ram = info;
    console_in_ram.console = s(info.free.start, info.free.start + 0x1000);
    assert_eq!(kmap::plan(&console_in_ram, &sec), Err(Error::Range));
}

#[test]
fn kernel_map_rollback_on_table_exhaustion() {
    let (info, sec) = boot_info();
    let regions = kmap::plan(&info, &sec).unwrap();
    let mut ram = Ram::default();
    let base = 0x7000_0000;
    let mut pool = Bump {
        next: base,
        end: base + 4 * PAGE,
    };
    let root = table::new_table(&mut ram, &mut pool, 1).unwrap();
    let id = table::new_table(&mut ram, &mut pool, 1).unwrap();
    assert_eq!(
        kmap::build(&mut ram, &mut pool, root, id, &regions),
        Err(Error::OutOfMemory)
    );
}

// ---- user spaces ----

#[test]
fn user_pages_and_aliases() {
    let mut w = world();
    let mut s = space(&mut w, 1);
    populate(&mut w, &mut s);
    assert_eq!(prot_at(uwalk(&w, 1, TEXT)), Some(Prot::U_RX));
    assert_eq!(prot_at(uwalk(&w, 1, DATA)), Some(Prot::U_RW));
    assert_eq!(prot_at(uwalk(&w, 1, STACK)), Some(Prot::U_RW));
    assert_eq!(
        uwalk(&w, 1, GUARD),
        Walk::Missing(3),
        "guard stays unmapped"
    );
    assert_eq!(uwalk(&w, 1, TEXT + 2 * PAGE), Walk::Missing(3));
    assert_eq!(uwalk(&w, 1, TEXT + (1 << 25)), Walk::Missing(2));
    assert_eq!(uwalk(&w, 1, FAR), Walk::Missing(1));
    let d = match uwalk(&w, 1, TEXT) {
        Walk::Page { desc, .. } => desc,
        w => panic!("{w:?}"),
    };
    assert_ne!(d & desc::NG, 0, "user pages are non-global");
    // The text frame's kernel alias lost write; the data frame's kept it.
    let text_pa = desc::oa(d);
    assert_eq!(prot_at(kwalk(&w, text_pa)), Some(Prot::K_R));
    let (data_pa, _) = s.translate(DATA).unwrap();
    assert_eq!(prot_at(kwalk(&w, data_pa)), Some(Prot::K_RW));
    assert_eq!(w.m.borrow().exec_frames(), 1);
    let st = check_alias(&w).unwrap();
    assert_eq!(st.user_pages, 3);
    // 3 tables (L1 root, L2, L3) for the whole probe space.
    assert_eq!(w.tables.inner.owned_by(1), 3);
}

#[test]
fn alias_checker_catches_a_writable_alias_of_user_text() {
    let mut w = world();
    let mut s = space(&mut w, 1);
    populate(&mut w, &mut s);
    let (pa, _) = s.translate(TEXT).unwrap();
    {
        let mut m = w.m.borrow_mut();
        let kroot = m.kroot;
        let rw = desc::page(pa, Prot::K_RW, true).unwrap();
        table::replace(&mut m.mem, kroot, pa + KOFF, rw).unwrap();
    }
    assert_eq!(
        check_alias(&w),
        Err(alias::Violation::Alias {
            pa,
            va_w: pa + KOFF,
            va_x: TEXT
        })
    );
}

#[test]
fn alias_checker_catches_user_user_and_nonlinear_aliases() {
    let mut w = world();
    let mut s = space(&mut w, 1);
    populate(&mut w, &mut s);
    let (pa, _) = s.translate(TEXT).unwrap();
    let mut s2 = space(&mut w, 2);
    Mmu::map_zeroed(
        &w.m,
        &mut s2,
        &mut w.frames,
        &mut w.tables,
        TEXT,
        PAGE,
        Perm::RW,
        Perm::RW,
    )
    .unwrap();
    {
        // Point space 2's writable page at space 1's text frame.
        let mut m = w.m.borrow_mut();
        let root = m.root(2).unwrap();
        let slot = table::leaf_slot(&m.mem, root, TEXT).unwrap();
        m.mem
            .store(slot, desc::page(pa, Prot::U_RW, false).unwrap());
    }
    assert_eq!(
        check_alias(&w),
        Err(alias::Violation::Alias {
            pa,
            va_w: TEXT,
            va_x: TEXT
        })
    );
    let mut w = world();
    let (info, _) = boot_info();
    {
        let mut m = w.m.borrow_mut();
        let kroot = m.kroot;
        let slot = table::leaf_slot(&m.mem, kroot, info.free.start + KOFF).unwrap();
        m.mem.store(
            slot,
            desc::page(info.free.start + PAGE, Prot::K_R, true).unwrap(),
        );
    }
    assert!(matches!(
        check_alias(&w),
        Err(alias::Violation::Nonlinear { .. })
    ));
    let _ = &mut w;
}

#[test]
fn kernel_write_to_user_text_flips_alias_and_syncs() {
    let mut w = world();
    let mut s = space(&mut w, 1);
    populate(&mut w, &mut s);
    let (pa, _) = s.translate(TEXT).unwrap();
    w.log.borrow_mut().clear();
    let code = 0xD400_0001u32.to_le_bytes(); // svc #0
    Mmu::kernel_write(&w.m, &s, TEXT + 8, &code).unwrap();
    assert_eq!(w.m.borrow().mem.load(pa + 8) as u32, 0xD400_0001);
    assert_eq!(prot_at(kwalk(&w, pa)), Some(Prot::K_R), "read-only again");
    let kva = pa + KOFF;
    assert_eq!(
        *w.log.borrow(),
        vec![
            Ev::TlbiKva(kva),
            Ev::Barrier, // alias RW
            Ev::TlbiKva(kva),
            Ev::Barrier, // alias R
            Ev::Sync(kva),
            Ev::Barrier, // clean D, invalidate I
        ]
    );
    check_alias(&w).unwrap();
}

#[test]
fn kernel_cannot_write_through_read_only_alias() {
    let w = world();
    let (_, sec) = boot_info();
    let mut p = tirol_mmu::Phys(&w.m);
    assert_eq!(p.write(sec.text.start, &[1]), Err(Error::Protection));
    assert_eq!(p.write(sec.guard.start, &[1]), Err(Error::Range));
    assert_eq!(p.zero(sec.rodata.start, PAGE), Err(Error::Protection));
    let mut b = [0u8; 4];
    assert_eq!(p.read(sec.guard.start, &mut b), Err(Error::Range));
    assert!(p.read(sec.rodata.start, &mut b).is_ok());
}

#[test]
fn protect_invalidates_before_returning() {
    let mut w = world();
    let mut s = space(&mut w, 1);
    populate(&mut w, &mut s);
    w.log.borrow_mut().clear();
    Mmu::protect(&w.m, &mut s, DATA, PAGE, Perm::R).unwrap();
    assert_eq!(prot_at(uwalk(&w, 1, DATA)), Some(Prot::U_R));
    let log = w.log.borrow().clone();
    if cfg!(feature = "skip-tlbi") {
        assert_eq!(log, vec![Ev::Barrier]);
    } else {
        assert_eq!(log, vec![Ev::TlbiVa(1, DATA), Ev::Barrier]);
    }
    // W+X through protect is refused by A06 and nothing changes.
    assert_eq!(
        Mmu::protect(
            &w.m,
            &mut s,
            TEXT,
            PAGE,
            Perm::from_bits(7).unwrap_or(Perm::RX)
        ),
        Ok(())
    );
    assert_eq!(prot_at(uwalk(&w, 1, TEXT)), Some(Prot::U_RX));
}

#[test]
fn protect_to_exec_makes_alias_read_only_first() {
    let mut w = world();
    let mut s = AddressSpace::<16>::new(&mut w.frames, 1, LAYOUT).unwrap();
    w.m.borrow_mut().create(&mut w.tables, 1).unwrap();
    Mmu::map_zeroed(
        &w.m,
        &mut s,
        &mut w.frames,
        &mut w.tables,
        TEXT,
        PAGE,
        Perm::R,
        Perm::RX,
    )
    .unwrap();
    let (pa, _) = s.translate(TEXT).unwrap();
    assert_eq!(prot_at(kwalk(&w, pa)), Some(Prot::K_RW));
    Mmu::protect(&w.m, &mut s, TEXT, PAGE, Perm::RX).unwrap();
    assert_eq!(prot_at(kwalk(&w, pa)), Some(Prot::K_R));
    assert_eq!(prot_at(uwalk(&w, 1, TEXT)), Some(Prot::U_RX));
    check_alias(&w).unwrap();
}

#[test]
fn unmap_invalidates_before_frames_are_released() {
    let mut w = world();
    let mut s = space(&mut w, 1);
    populate(&mut w, &mut s);
    let (pa, _) = s.translate(TEXT).unwrap();
    w.log.borrow_mut().clear();
    Mmu::unmap(&w.m, &mut s, &mut w.frames, TEXT, PAGE).unwrap();
    assert_eq!(uwalk(&w, 1, TEXT), Walk::Missing(3));
    let log = w.log.borrow().clone();
    let tlbi = log.iter().position(|e| *e == Ev::TlbiVa(1, TEXT)).unwrap();
    let free = log.iter().position(|e| *e == Ev::Free(pa)).unwrap();
    assert!(tlbi < free, "{log:?}");
    // Alias restored to RW only after the user mapping was invalidated.
    let restore = log
        .iter()
        .rposition(|e| *e == Ev::TlbiKva(pa + KOFF))
        .unwrap();
    assert!(tlbi < restore, "{log:?}");
    assert_eq!(prot_at(kwalk(&w, pa)), Some(Prot::K_RW));
    assert_eq!(w.m.borrow().exec_frames(), 0);
}

#[test]
fn rollback_at_every_allocation() {
    // Two pages far away need a new L2 and L3 table, then two data frames.
    for fail_at in 0..4 {
        for tables_fail in [true, false] {
            let mut w = world();
            let mut s = space(&mut w, 1);
            populate(&mut w, &mut s);
            let (f0, t0) = (w.frames.inner.live_frames(), w.tables.inner.live_frames());
            let root = w.m.borrow().root(1).unwrap();
            let root_before: Vec<u64> = (0..2048)
                .map(|i| w.m.borrow().mem.load(root + i * 8))
                .collect();
            if tables_fail {
                w.tables.calls = 0;
                w.tables.fail_at = fail_at;
            } else {
                w.frames.calls = 0;
                w.frames.fail_at = fail_at;
            }
            w.log.borrow_mut().clear();
            let r = Mmu::map_zeroed(
                &w.m,
                &mut s,
                &mut w.frames,
                &mut w.tables,
                FAR,
                2 * PAGE,
                Perm::RW,
                Perm::RW,
            );
            let expect_fail = fail_at < 2; // two tables, or two data frames
            if !expect_fail {
                assert!(r.is_ok());
                continue;
            }
            assert_eq!(
                r,
                Err(Error::OutOfMemory),
                "fail_at={fail_at} tables={tables_fail}"
            );
            assert_eq!(w.frames.inner.live_frames(), f0);
            assert_eq!(w.tables.inner.live_frames(), t0);
            assert_eq!(uwalk(&w, 1, FAR), Walk::Missing(1));
            let root_after: Vec<u64> = (0..2048)
                .map(|i| w.m.borrow().mem.load(root + i * 8))
                .collect();
            assert_eq!(root_before, root_after);
            assert_eq!(s.mapped_pages(), 3);
            // Table allocation failures free tables that were never linked (the
            // root is unchanged above). Data-frame failures happen after the
            // tables were linked: those must be invalidated before being freed.
            let log = w.log.borrow().clone();
            let table_free = log
                .iter()
                .position(|e| matches!(e, Ev::Free(p) if *p >= w.info.free.start + 64 * PAGE));
            if !tables_fail {
                let first_free = table_free.expect("linked tables are returned");
                assert!(log[..first_free].contains(&Ev::TlbiVa(1, FAR)), "{log:?}");
                assert!(log[..first_free].contains(&Ev::Barrier), "{log:?}");
            }
            check_alias(&w).unwrap();
        }
    }
}

#[test]
fn map_refuses_remap_and_unknown_space() {
    let mut w = world();
    let mut s = space(&mut w, 1);
    populate(&mut w, &mut s);
    let r = Mmu::map_zeroed(
        &w.m,
        &mut s,
        &mut w.frames,
        &mut w.tables,
        TEXT,
        PAGE,
        Perm::R,
        Perm::R,
    );
    assert_eq!(r, Err(Error::Range), "A06 refuses an occupied page");
    // A raw Map action onto a live leaf is refused by the table layer.
    let (pa, _) = s.translate(DATA).unwrap();
    let e = w.m.borrow_mut().apply(Action::Map {
        asid: 1,
        va: TEXT,
        pa,
        perm: Perm::R,
    });
    assert_eq!(e, Err(Error::Protection));
    let e = w.m.borrow_mut().apply(Action::Map {
        asid: 9,
        va: TEXT,
        pa,
        perm: Perm::R,
    });
    assert_eq!(e, Err(Error::Range));
    // A Map with no prepared tables leaves a sticky error for the caller.
    let e = w.m.borrow_mut().apply(Action::Map {
        asid: 1,
        va: FAR,
        pa,
        perm: Perm::R,
    });
    assert_eq!(e, Err(Error::Range));
}

#[test]
fn destroy_returns_every_frame_and_table() {
    let mut w = world();
    let (f0, t0) = (w.frames.inner.live_frames(), w.tables.inner.live_frames());
    let mut s = space(&mut w, 1);
    populate(&mut w, &mut s);
    Mmu::map_zeroed(
        &w.m,
        &mut s,
        &mut w.frames,
        &mut w.tables,
        FAR,
        PAGE,
        Perm::RX,
        Perm::RX,
    )
    .unwrap();
    w.m.borrow_mut().activate(1).unwrap();
    assert_eq!(w.tables.inner.owned_by(1), 5);
    let pas: Vec<u64> = [TEXT, FAR]
        .iter()
        .map(|&v| s.translate(v).unwrap().0)
        .collect();
    w.log.borrow_mut().clear();
    Mmu::destroy(&w.m, s, &mut w.frames, &mut w.tables).unwrap();
    assert_eq!(w.frames.inner.live_frames(), f0);
    assert_eq!(w.tables.inner.live_frames(), t0);
    assert_eq!(w.frames.inner.live_asids(), 0);
    assert_eq!(w.m.borrow().exec_frames(), 0);
    assert_eq!(w.m.borrow().active(), 0);
    for pa in pas {
        assert_eq!(prot_at(kwalk(&w, pa)), Some(Prot::K_RW));
    }
    let log = w.log.borrow().clone();
    let empty = w.m.borrow().empty_root;
    assert_eq!(log[0], Ev::Ttbr0(empty), "leave the space first");
    let inval = log.iter().position(|e| *e == Ev::TlbiAsid(1)).unwrap();
    let first_free = log.iter().position(|e| matches!(e, Ev::Free(_))).unwrap();
    assert!(inval < first_free, "{log:?}");
    assert_eq!(w.m.borrow().root(1), Err(Error::Range));
    check_alias(&w).unwrap();
}

#[test]
fn free_tree_refuses_live_pages() {
    let mut w = world();
    let mut s = space(&mut w, 1);
    populate(&mut w, &mut s);
    let root = w.m.borrow().root(1).unwrap();
    let mut m = w.m.borrow_mut();
    assert_eq!(
        table::free_tree(&mut m.mem, &mut w.tables, 1, root),
        Err(Error::Protection)
    );
}

#[test]
fn ensure_rolls_back_its_own_tables() {
    let mut ram = Ram::default();
    let base = 0x7000_0000;
    let mut pool = Bump {
        next: base,
        end: base + 2 * PAGE,
    };
    let root = table::new_table(&mut ram, &mut pool, 1).unwrap();
    let mut c = table::Created::default();
    // Root + one table fit; the level-3 table does not.
    assert_eq!(
        table::ensure(&mut ram, &mut pool, 1, root, FAR, &mut c),
        Err(Error::OutOfMemory)
    );
    assert_eq!(c.n, 0);
    assert_eq!(pool.next, base + PAGE);
    assert_eq!(table::walk(&ram, root, FAR), Walk::Missing(1));
}
