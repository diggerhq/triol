//! Tirol UEFI stub (AZ02): a PE/COFF AArch64 UEFI application that loads
//! `\TIROL\KERNEL.ELF` from its own volume, collects the RSDP and the final
//! memory map, calls ExitBootServices and enters the kernel at EL1 with the
//! MMU and caches off, interrupts masked and `x0` = the boot-info block
//! (layout in `tirol-uefi-handoff`).
//!
//! Written from the UEFI 2.10 specification (boot services, loaded image,
//! simple file system and file protocols, text output) and the Arm ARM
//! (SCTLR_EL1, DC CIVAC, IC IALLU). No code copied. Build:
//! `cargo build --target aarch64-unknown-uefi -p tirol-uefi-stub`.
#![no_std]
#![no_main]

use core::arch::asm;
use core::ffi::c_void;
use core::fmt::{self, Write};
use core::ptr::{null_mut, read_volatile};
use tirol_uefi_handoff::{
    guid, mem_type, pick_tables, plan_elf, BootInfo, FLAG_EBS_DONE, HEADER_LEN, MAGIC, UEFI_PAGE,
    VERSION,
};

type Handle = *mut c_void;
type Status = usize;
const SUCCESS: Status = 0;
const ERR: Status = 1 << 63;
const LOAD_ERROR: Status = ERR | 1;

// Offsets into EFI_SYSTEM_TABLE and EFI_BOOT_SERVICES (64-bit, UEFI 2.10 §4.3, §4.4).
const ST_CON_OUT: usize = 64;
const ST_BOOT_SERVICES: usize = 96;
const ST_N_TABLES: usize = 104;
const ST_TABLES: usize = 112;
const fn bs(i: usize) -> usize {
    24 + 8 * i
}
const BS_ALLOCATE_PAGES: usize = bs(2);
const BS_GET_MEMORY_MAP: usize = bs(4);
const BS_ALLOCATE_POOL: usize = bs(5);
const BS_FREE_POOL: usize = bs(6);
const BS_HANDLE_PROTOCOL: usize = bs(16);
const BS_EXIT_BOOT_SERVICES: usize = bs(26);
const BS_SET_WATCHDOG: usize = bs(29);

const ALLOCATE_ANY: u32 = 0;
const ALLOCATE_ADDRESS: u32 = 2;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Good,
    SkipEbs,
    StaleKey,
    StaleMap,
}

/// Negative controls are separate builds; the default build is `Good`.
const MODE: Mode = if cfg!(feature = "neg-skip-ebs") {
    Mode::SkipEbs
} else if cfg!(feature = "neg-stale-key") {
    Mode::StaleKey
} else if cfg!(feature = "neg-stale-map") {
    Mode::StaleMap
} else {
    Mode::Good
};

const KERNEL_PATH: &str = "\\TIROL\\KERNEL.ELF";
/// Spare descriptors in the block, for the map growing between the size
/// probe and the final GetMemoryMap (allocating the block itself adds some).
const SPARE_DESCS: u64 = 32;

type AllocatePages = extern "efiapi" fn(u32, u32, usize, *mut u64) -> Status;
type GetMemoryMap =
    extern "efiapi" fn(*mut usize, *mut u8, *mut usize, *mut usize, *mut u32) -> Status;
type AllocatePool = extern "efiapi" fn(u32, usize, *mut *mut u8) -> Status;
type FreePool = extern "efiapi" fn(*mut u8) -> Status;
type HandleProtocol = extern "efiapi" fn(Handle, *const [u8; 16], *mut *mut c_void) -> Status;
type ExitBootServices = extern "efiapi" fn(Handle, usize) -> Status;
type SetWatchdog = extern "efiapi" fn(usize, u64, usize, *const u16) -> Status;
type OutputString = extern "efiapi" fn(*mut c_void, *const u16) -> Status;
type OpenVolume = extern "efiapi" fn(*mut c_void, *mut *mut c_void) -> Status;
type FileOpen = extern "efiapi" fn(*mut c_void, *mut *mut c_void, *const u16, u64, u64) -> Status;
type FileClose = extern "efiapi" fn(*mut c_void) -> Status;
type FileRead = extern "efiapi" fn(*mut c_void, *mut usize, *mut u8) -> Status;
type FileSetPos = extern "efiapi" fn(*mut c_void, u64) -> Status;
type FileGetPos = extern "efiapi" fn(*mut c_void, *mut u64) -> Status;

/// Read a function pointer out of a UEFI table.
///
/// SAFETY: `table` must point at a live firmware table whose field at `off`
/// is a function pointer of type `F`.
unsafe fn fnp<F: Copy>(table: *const u8, off: usize) -> F {
    debug_assert_eq!(core::mem::size_of::<F>(), 8);
    let p: usize = read_volatile(table.add(off) as *const usize);
    core::mem::transmute_copy(&p)
}

/// SAFETY: `p + off` is a readable, aligned 8-byte field.
unsafe fn field(p: *const u8, off: usize) -> u64 {
    read_volatile(p.add(off) as *const u64)
}

struct Efi {
    image: Handle,
    st: *mut u8,
    bs: *const u8,
}

/// Firmware text output; usable only before ExitBootServices.
struct Con<'a>(&'a Efi);

impl Write for Con<'_> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let mut buf = [0u16; 129];
        let mut n = 0;
        let flush = |buf: &mut [u16; 129], n: &mut usize| {
            buf[*n] = 0;
            // SAFETY: before ExitBootServices ConOut is a valid
            // EFI_SIMPLE_TEXT_OUTPUT_PROTOCOL; buf is NUL-terminated UCS-2.
            unsafe {
                let out = field(self.0.st, ST_CON_OUT) as *mut c_void;
                if !out.is_null() {
                    let f: OutputString = fnp(out as *const u8, 8);
                    f(out, buf.as_ptr());
                }
            }
            *n = 0;
        };
        for c in s.chars() {
            if c == '\n' {
                buf[n] = u16::from(b'\r');
                n += 1;
            }
            buf[n] = if (c as u32) < 0x80 {
                c as u16
            } else {
                u16::from(b'?')
            };
            n += 1;
            if n >= 126 {
                flush(&mut buf, &mut n);
            }
        }
        flush(&mut buf, &mut n);
        Ok(())
    }
}

macro_rules! say {
    ($efi:expr, $($t:tt)*) => { let _ = writeln!(Con($efi), $($t)*); };
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    loop {
        // SAFETY: parks this CPU; the host stops QEMU.
        unsafe { asm!("wfe", options(nomem, nostack)) }
    }
}

fn current_el() -> u32 {
    let v: u64;
    // SAFETY: CurrentEL is readable at EL1 and above.
    unsafe { asm!("mrs {}, CurrentEL", out(reg) v, options(nomem, nostack)) };
    ((v >> 2) & 3) as u32
}

fn utf16<const N: usize>(s: &str) -> [u16; N] {
    let mut out = [0u16; N];
    for (i, b) in s.bytes().take(N - 1).enumerate() {
        out[i] = u16::from(b);
    }
    out
}

impl Efi {
    fn alloc_pages(&self, kind: u32, ty: u32, pages: u64, addr: u64) -> Result<u64, Status> {
        let mut a = addr;
        // SAFETY: boot services are live; `a` is a valid out-pointer.
        let s = unsafe {
            fnp::<AllocatePages>(self.bs, BS_ALLOCATE_PAGES)(kind, ty, pages as usize, &mut a)
        };
        if s == SUCCESS {
            Ok(a)
        } else {
            Err(s)
        }
    }

    fn handle_protocol(&self, h: Handle, g: &[u8; 16]) -> Result<*mut u8, Status> {
        let mut p = null_mut();
        // SAFETY: boot services are live; `g` is a GUID; `p` is an out-pointer.
        let s = unsafe { fnp::<HandleProtocol>(self.bs, BS_HANDLE_PROTOCOL)(h, g, &mut p) };
        if s == SUCCESS && !p.is_null() {
            Ok(p as *mut u8)
        } else {
            Err(if s == SUCCESS { LOAD_ERROR } else { s })
        }
    }

    /// Read the whole kernel file into pool memory.
    fn read_kernel(&self) -> Result<&'static [u8], Status> {
        // EFI_LOADED_IMAGE_PROTOCOL.DeviceHandle is at offset 24.
        let li = self.handle_protocol(self.image, &guid::LOADED_IMAGE)?;
        // SAFETY: li is the loaded image protocol of this image.
        let dev = unsafe { field(li, 24) } as Handle;
        let fs = self.handle_protocol(dev, &guid::SIMPLE_FS)?;
        // SAFETY: fs and the file handles below are firmware protocol
        // instances; member offsets follow UEFI 2.10 §13.4, §13.5.
        unsafe {
            let mut root = null_mut();
            let s = fnp::<OpenVolume>(fs, 8)(fs as *mut c_void, &mut root);
            if s != SUCCESS {
                return Err(s);
            }
            let name: [u16; 32] = utf16(KERNEL_PATH);
            let mut file = null_mut();
            let s = fnp::<FileOpen>(root as *const u8, 8)(root, &mut file, name.as_ptr(), 1, 0);
            fnp::<FileClose>(root as *const u8, 16)(root);
            if s != SUCCESS {
                return Err(s);
            }
            let fp = file as *const u8;
            let mut size = 0u64;
            fnp::<FileSetPos>(fp, 56)(file, u64::MAX);
            fnp::<FileGetPos>(fp, 48)(file, &mut size);
            fnp::<FileSetPos>(fp, 56)(file, 0);
            if size == 0 || size > 64 << 20 {
                fnp::<FileClose>(fp, 16)(file);
                return Err(LOAD_ERROR);
            }
            let mut buf = null_mut();
            let s = fnp::<AllocatePool>(self.bs, BS_ALLOCATE_POOL)(
                mem_type::LOADER_DATA,
                size as usize,
                &mut buf,
            );
            if s != SUCCESS {
                fnp::<FileClose>(fp, 16)(file);
                return Err(s);
            }
            let mut n = size as usize;
            let s = fnp::<FileRead>(fp, 32)(file, &mut n, buf);
            fnp::<FileClose>(fp, 16)(file);
            if s != SUCCESS || n as u64 != size {
                fnp::<FreePool>(self.bs, BS_FREE_POOL)(buf);
                return Err(if s == SUCCESS { LOAD_ERROR } else { s });
            }
            Ok(core::slice::from_raw_parts(buf, n))
        }
    }

    fn get_map(&self, buf: *mut u8, cap: usize) -> (Status, usize, usize, usize, u32) {
        let (mut size, mut key, mut dsize, mut dver) = (cap, 0usize, 0usize, 0u32);
        // SAFETY: boot services are live; buf has `cap` writable bytes (or is
        // NULL with cap 0 for the size probe).
        let s = unsafe {
            fnp::<GetMemoryMap>(self.bs, BS_GET_MEMORY_MAP)(
                &mut size, buf, &mut key, &mut dsize, &mut dver,
            )
        };
        (s, size, key, dsize, dver)
    }
}

#[no_mangle]
extern "efiapi" fn efi_main(image: Handle, st: *mut u8) -> Status {
    // SAFETY: the firmware passes a valid system table.
    let bs = unsafe { field(st, ST_BOOT_SERVICES) } as *const u8;
    let efi = Efi { image, st, bs };
    say!(&efi, "TIROL UEFI STUB v0");
    // SAFETY: disables the 5-minute boot watchdog; boot services are live.
    unsafe { fnp::<SetWatchdog>(bs, BS_SET_WATCHDOG)(0, 0, 0, core::ptr::null()) };

    let el = current_el();
    if el != 1 {
        // Dropping from EL2 to EL1 is not implemented in v0.
        say!(&efi, "T0 UNSUPPORTED 0 uefi_el{}", el);
        return LOAD_ERROR;
    }

    // SAFETY: the configuration table holds NumberOfTableEntries entries of
    // { GUID (16 bytes), VOID* } = 24 bytes each.
    let (rsdp, dtb) = unsafe {
        let n = field(st, ST_N_TABLES) as usize;
        let t = field(st, ST_TABLES) as *const u8;
        pick_tables((0..n).map(|i| {
            let e = t.add(24 * i);
            let mut g = [0u8; 16];
            core::ptr::copy_nonoverlapping(e, g.as_mut_ptr(), 16);
            (g, field(e, 16))
        }))
    };
    say!(
        &efi,
        "TIROL UEFI STUB RSDP 0x{:x} DTB 0x{:x} ST 0x{:x}",
        rsdp,
        dtb,
        st as u64
    );

    let file = match efi.read_kernel() {
        Ok(f) => f,
        Err(s) => {
            say!(&efi, "TIROL UEFI STUB FAIL open_kernel 0x{:x}", s);
            return s;
        }
    };
    let plan = match plan_elf(file) {
        Ok(p) => p,
        Err(e) => {
            say!(&efi, "TIROL UEFI STUB FAIL {}", e.name());
            return LOAD_ERROR;
        }
    };
    let pages = (plan.end - plan.start) / UEFI_PAGE;
    if let Err(s) = efi.alloc_pages(ALLOCATE_ADDRESS, mem_type::LOADER_CODE, pages, plan.start) {
        say!(
            &efi,
            "TIROL UEFI STUB FAIL kernel_pages 0x{:x}-0x{:x} 0x{:x}",
            plan.start,
            plan.end,
            s
        );
        return s;
    }
    // SAFETY: [plan.start, plan.end) is now ours (identity-mapped RAM);
    // plan_elf() bounded every file range by the file length.
    unsafe {
        core::ptr::write_bytes(plan.start as *mut u8, 0, (plan.end - plan.start) as usize);
        for s in &plan.segments[..plan.count] {
            core::ptr::copy_nonoverlapping(
                file.as_ptr().add(s.offset as usize),
                s.paddr as *mut u8,
                s.filesz as usize,
            );
        }
        fnp::<FreePool>(bs, BS_FREE_POOL)(file.as_ptr() as *mut u8);
    }
    say!(
        &efi,
        "TIROL UEFI STUB KERNEL 0x{:x}-0x{:x} entry 0x{:x}",
        plan.start,
        plan.end,
        plan.entry
    );

    // Size probe, then one allocation holding the header and the map.
    let (_, need, _, dsize, _) = efi.get_map(null_mut(), 0);
    let dsize = dsize.max(48) as u64;
    let cap = need as u64 + SPARE_DESCS * dsize;
    let block_pages = (HEADER_LEN as u64 + cap).div_ceil(UEFI_PAGE);

    // NEG-STALE-MAP: snapshot the map before the block exists.
    let mut early = [0u8; 16384];
    let mut early_len = 0;
    if MODE == Mode::StaleMap {
        let (s, len, ..) = efi.get_map(early.as_mut_ptr(), early.len());
        if s != SUCCESS {
            return s;
        }
        early_len = len;
    }

    let block = match efi.alloc_pages(ALLOCATE_ANY, mem_type::LOADER_DATA, block_pages, 0) {
        Ok(b) => b,
        Err(s) => {
            say!(&efi, "TIROL UEFI STUB FAIL block 0x{:x}", s);
            return s;
        }
    };
    say!(
        &efi,
        "TIROL UEFI STUB BLOCK 0x{:x} pages {}",
        block,
        block_pages
    );
    let buf = (block + HEADER_LEN as u64) as *mut u8;
    let exit = |k: usize| {
        // SAFETY: boot services are live until this call succeeds.
        unsafe { fnp::<ExitBootServices>(bs, BS_EXIT_BOOT_SERVICES)(image, k) }
    };

    // From here until the jump: no output and, in the real stub, no allocation.
    let (mut map_len, key, desc_size, desc_version, attempts);
    match MODE {
        Mode::Good | Mode::StaleMap => {
            let mut tries = 0u32;
            loop {
                tries += 1;
                let (s, len, k, ds, dv) = efi.get_map(buf, cap as usize);
                if s != SUCCESS {
                    // The block has spare room, so this is a firmware fault.
                    // Nothing can be printed safely mid-exit: park.
                    halt_with(s as u64);
                }
                // k is the key of the map just read; nothing in between can
                // change the map.
                let e = exit(k);
                if e == SUCCESS {
                    (map_len, key, desc_size, desc_version) = (len as u64, k as u64, ds as u64, dv);
                    break;
                }
                if tries == 8 {
                    halt_with(e as u64);
                }
            }
            attempts = tries;
        }
        Mode::SkipEbs => {
            // NEGATIVE CONTROL: a fresh map, but ExitBootServices is never called.
            let (_, len, k, ds, dv) = efi.get_map(buf, cap as usize);
            (map_len, key, desc_size, desc_version) = (len as u64, k as u64, ds as u64, dv);
            attempts = 0;
        }
        Mode::StaleKey => {
            // NEGATIVE CONTROL: read the map, change it with one allocation,
            // then exit with the old key and ignore the error.
            let (_, len, k, ds, dv) = efi.get_map(buf, cap as usize);
            let _ = efi.alloc_pages(ALLOCATE_ANY, mem_type::LOADER_DATA, 1, 0);
            let _ = exit(k);
            (map_len, key, desc_size, desc_version) = (len as u64, k as u64, ds as u64, dv);
            attempts = 1;
        }
    }
    if MODE == Mode::StaleMap {
        // NEGATIVE CONTROL: exited correctly, but hands over the old map.
        let n = early_len.min(cap as usize);
        // SAFETY: the block holds cap bytes after the header; boot services
        // are gone so nothing else writes it.
        unsafe { core::ptr::copy_nonoverlapping(early.as_ptr(), buf, n) };
        map_len = n as u64;
    }
    // Every control claims success, as a broken stub would.
    let flags = FLAG_EBS_DONE;
    let map = buf as u64;

    let info = BootInfo {
        magic: MAGIC,
        version: VERSION,
        header_len: HEADER_LEN as u32,
        block_len: block_pages * UEFI_PAGE,
        system_table: st as u64,
        rsdp,
        dtb,
        map,
        map_len,
        desc_size,
        desc_version,
        flags,
        map_key: key,
        kernel_start: plan.start,
        kernel_end: plan.end,
        entry: plan.entry,
        stub_el: el,
        ebs_attempts: attempts,
    };
    // SAFETY: the block starts with HEADER_LEN bytes we own, page aligned.
    unsafe { core::ptr::write_volatile(block as *mut BootInfo, info) };

    // SAFETY: after ExitBootServices we own every loader page; the kernel
    // image and block are fully written; firmware tables are not modified.
    unsafe { enter_kernel(&info, block, st as u64) }
}

fn halt_with(code: u64) -> ! {
    loop {
        // SAFETY: parks with a diagnostic in x0 for a debugger.
        unsafe { asm!("msr daifset, #0xf", "wfe", in("x0") code, options(nomem, nostack)) }
    }
}

/// Clean `[start, end)` to the point of coherency by VA.
///
/// SAFETY: the range must be mapped; DC CIVAC on identity-mapped RAM.
unsafe fn clean(start: u64, end: u64) {
    let ctr: u64;
    asm!("mrs {}, ctr_el0", out(reg) ctr, options(nomem, nostack));
    let line = 4u64 << ((ctr >> 16) & 0xf);
    let mut a = start & !(line - 1);
    while a < end {
        asm!("dc civac, {}", in(reg) a, options(nostack));
        a += line;
    }
}

/// Clean what the kernel reads with its caches off, turn the MMU and caches
/// off and jump. Never returns.
///
/// SAFETY: caller has exited boot services (or is a negative control) and
/// owns the kernel pages and the block.
unsafe fn enter_kernel(info: &BootInfo, block: u64, st: u64) -> ! {
    asm!("msr daifset, #0xf", options(nomem, nostack));
    clean(info.kernel_start, info.kernel_end);
    clean(block, block + info.block_len);
    // Firmware tables the kernel checks with caches off: the system table and
    // every ACPI/runtime region in the final map (covers the RSDP and XSDT).
    clean(st, st + 4096);
    let stride = info.desc_size.max(40);
    let mut off = 0;
    while off + 40 <= info.map_len {
        let d = (info.map + off) as *const u8;
        let ty = read_volatile(d as *const u32);
        let start = field(d, 8);
        let pages = field(d, 24);
        if matches!(
            ty,
            mem_type::ACPI_RECLAIM
                | mem_type::ACPI_NVS
                | mem_type::RUNTIME_DATA
                | mem_type::RUNTIME_CODE
        ) {
            clean(start, start + pages * UEFI_PAGE);
        }
        off += stride;
    }
    // Only registers from here: MMU off (identity map, so the PC stays valid),
    // caches off, I-cache invalidated, then x0 = block.
    asm!(
        "dsb sy",
        "mrs x9, sctlr_el1",
        "bic x9, x9, #1",         // M
        "bic x9, x9, #(1 << 2)",  // C
        "bic x9, x9, #(1 << 12)", // I
        "msr sctlr_el1, x9",
        "isb",
        "ic iallu",
        "tlbi vmalle1",
        "dsb sy",
        "isb",
        "mov x1, xzr",
        "mov x2, xzr",
        "mov x3, xzr",
        "br x10",
        in("x0") block,
        in("x10") info.entry,
        options(noreturn)
    )
}
