#![no_std]
#![no_main]

//! V01 harness: A01's boot sequence (same entry, link script and checks from
//! `tirol_boot`) followed by a ramfb display that shows the Tirol scene and a
//! mirror of every console line.

use core::arch::{asm, global_asm};
use core::fmt::{self, Write};
use core::ptr::{read_volatile, write_volatile};
use tirol_boot::{
    is_pl011, parse_virt, plan, supports_16k, CpuFeatures, ImageSpans, Span, DTB_CAP, INPUT_BASE,
    INPUT_LEN, PAGE, RAM_BASE, UART_BASE,
};
use tirol_bootscreen::{
    dma_write_control, draw_scene, find_file, ramfb_config, write_challenge, Canvas, History,
    Screen, DMA_ERROR, FB_BYTES, FW_CFG_FILE_DIR, FW_CFG_ID, FW_CFG_ID_DMA, FW_CFG_SIGNATURE,
    HEIGHT, RAMFB_FILE, WIDTH,
};

// A01's entry: masks interrupts, sets the stack and fatal vectors, clears BSS,
// then branches to `boot` (or `boot_fault`).
global_asm!(include_str!("../../boot/src/entry.S"));

/// QEMU virt fw_cfg MMIO window (hw/arm/virt.c memory map, 0x18 bytes):
/// data at +0, big-endian selector at +8, big-endian DMA address at +16.
const FW_CFG: u64 = 0x0902_0000;

extern "C" {
    static __kernel_start: u8;
    static __stack_bottom: u8;
    static __stack_top: u8;
}

fn image_spans() -> ImageSpans {
    let (start, bottom, top) = (
        core::ptr::addr_of!(__kernel_start) as u64,
        core::ptr::addr_of!(__stack_bottom) as u64,
        core::ptr::addr_of!(__stack_top) as u64,
    );
    ImageSpans {
        kernel: Span { start, end: bottom },
        stack: Span {
            start: bottom,
            end: top,
        },
    }
}

fn console_ids() -> [u32; 8] {
    let mut ids = [0u32; 8];
    for (i, id) in ids.iter_mut().enumerate() {
        // SAFETY: as in A01: the device tree confirmed a 4 KiB PL011 window at
        // UART_BASE; the ID registers are read-only 32-bit MMIO at 0xfe0..0xffc.
        *id = unsafe { read_volatile((UART_BASE + 0xfe0 + 4 * i as u64) as *const u32) };
    }
    ids
}

struct Uart;

impl Write for Uart {
    fn write_str(&mut self, value: &str) -> fmt::Result {
        for byte in value.bytes() {
            // SAFETY: PL011 FR and DR at UART_BASE, 32-bit MMIO (A01 contract).
            unsafe {
                while read_volatile((UART_BASE + 0x18) as *const u32) & (1 << 5) != 0 {
                    core::hint::spin_loop();
                }
                write_volatile(UART_BASE as *mut u32, u32::from(byte));
            }
        }
        Ok(())
    }
}

/// The boot console: serial always, plus the history buffer until the
/// screen exists and the screen afterwards. The screen is drawn before the
/// serial bytes leave, so a host that screendumps when it sees a line gets
/// that line on the screen too (E07's tap pauses at `T0 END`).
struct Console<'a> {
    history: History,
    screen: Option<Screen<'a>>,
}

impl Write for Console<'_> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        match &mut self.screen {
            Some(screen) => screen.write_str(s)?,
            None => self.history.write_str(s)?,
        }
        Uart.write_str(s)
    }
}

fn halt() -> ! {
    loop {
        // SAFETY: no interrupt sources are enabled. The host runner stops QEMU.
        unsafe { asm!("wfe", options(nostack, nomem, preserves_flags)) }
    }
}

fn fail(con: &mut Console<'_>, reason: &str) -> ! {
    let _ = writeln!(con, "TIROL FAIL {reason}");
    halt()
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    let _ = Uart.write_str("TIROL PANIC\n");
    halt()
}

#[no_mangle]
extern "C" fn boot_fault() -> ! {
    let _ = Uart.write_str("TIROL FAIL EXCEPTION\n");
    halt()
}

fn cfg_select(key: u16) {
    // SAFETY: 16-bit big-endian selector register of the fw_cfg window.
    unsafe { write_volatile((FW_CFG + 8) as *mut u16, key.to_be()) }
}

fn cfg_byte() -> u8 {
    // SAFETY: byte read of the fw_cfg data register; advances the item offset.
    unsafe { read_volatile(FW_CFG as *const u8) }
}

fn cfg_read<const N: usize>(key: u16) -> [u8; N] {
    cfg_select(key);
    let mut out = [0u8; N];
    out.iter_mut().for_each(|b| *b = cfg_byte());
    out
}

/// One fw_cfg DMA access descriptor, all fields big-endian.
#[repr(C, align(16))]
struct DmaAccess {
    control: u32,
    length: u32,
    address: u64,
}

/// Write `data` to fw_cfg item `key` by DMA. Returns false on a device error.
fn cfg_dma_write(key: u16, data: &[u8]) -> bool {
    let access = DmaAccess {
        control: dma_write_control(key).to_be(),
        length: (data.len() as u32).to_be(),
        address: (data.as_ptr() as u64).to_be(),
    };
    let desc = core::ptr::addr_of!(access) as u64;
    // SAFETY: the MMU is off, so pointers are physical addresses QEMU can read.
    // `access` and `data` outlive the transfer, which QEMU completes before
    // clearing `control`; we poll that field with volatile reads. The DMA
    // register takes the descriptor address big-endian; writing the low word
    // at +20 starts the transfer.
    unsafe {
        asm!("dsb sy", options(nostack, preserves_flags));
        write_volatile((FW_CFG + 16) as *mut u32, ((desc >> 32) as u32).to_be());
        write_volatile((FW_CFG + 20) as *mut u32, (desc as u32).to_be());
        loop {
            let c = u32::from_be(read_volatile(core::ptr::addr_of!(access.control)));
            if c & DMA_ERROR != 0 {
                return false;
            }
            if c == 0 {
                return true;
            }
            core::hint::spin_loop();
        }
    }
}

#[no_mangle]
extern "C" fn boot() -> ! {
    let mut con = Console {
        history: History::default(),
        screen: None,
    };
    let _ = con.write_str("TIROL BOOT\n");

    let current: u64;
    // SAFETY: the direct ELF boot path starts privileged.
    unsafe { asm!("mrs {}, CurrentEL", out(reg) current, options(nomem, nostack)) }
    if current != 4 {
        fail(&mut con, "EL");
    }
    let _ = con.write_str("TIROL EL 1\n");

    // SAFETY: as in A01: the first 2 MiB of RAM are reserved for QEMU's DTB.
    let dtb = unsafe { core::slice::from_raw_parts(RAM_BASE as *const u8, DTB_CAP) };
    let Some(facts) = parse_virt(dtb) else {
        fail(&mut con, "DTB")
    };
    if !is_pl011(console_ids()) {
        fail(&mut con, "CONSOLE");
    }
    let _ = writeln!(con, "TIROL RAM_MIB {}", facts.ram_bytes >> 20);

    let mmfr0: u64;
    // SAFETY: EL1 identification register read.
    unsafe { asm!("mrs {}, ID_AA64MMFR0_EL1", out(reg) mmfr0, options(nomem, nostack)) }
    if !supports_16k(mmfr0) {
        fail(&mut con, "GRANULE");
    }
    let _ = con.write_str("TIROL GRANULE_KIB 16\n");

    let (midr, pfr0): (u64, u64);
    // SAFETY: EL1 identification register reads with no side effects.
    unsafe {
        asm!("mrs {}, MIDR_EL1", out(reg) midr, options(nomem, nostack));
        asm!("mrs {}, ID_AA64PFR0_EL1", out(reg) pfr0, options(nomem, nostack));
    }
    let cpu = CpuFeatures { midr, mmfr0, pfr0 };
    let info = match plan(&facts, &image_spans(), 1, cpu) {
        Ok(info) => info,
        Err(e) => fail(&mut con, e.name()),
    };

    // fw_cfg must identify itself and offer DMA: ramfb is write-only by DMA.
    if cfg_read::<4>(FW_CFG_SIGNATURE) != *b"QEMU"
        || u32::from_le_bytes(cfg_read::<4>(FW_CFG_ID)) & FW_CFG_ID_DMA == 0
    {
        fail(&mut con, "FWCFG");
    }
    cfg_select(FW_CFG_FILE_DIR);
    let ramfb = match find_file(cfg_byte, RAMFB_FILE) {
        Some((select, 28)) => select,
        _ => fail(&mut con, "RAMFB"),
    };

    // The framebuffer takes the first free frames from A01's plan.
    let fb = (info.free.start + PAGE - 1) & !(PAGE - 1);
    if fb
        .checked_add(FB_BYTES as u64)
        .is_none_or(|end| end > info.free.end)
    {
        fail(&mut con, "FB_SPACE");
    }
    // SAFETY: [fb, fb + FB_BYTES) is inside BootInfo.free: RAM outside the
    // DTB, image, stack and input page, used by nothing else in this
    // single-vCPU harness. It is page aligned, so u32 access is aligned.
    let px = unsafe { core::slice::from_raw_parts_mut(fb as *mut u32, FB_BYTES / 4) };
    let Some(mut canvas) = Canvas::new(px, WIDTH, HEIGHT, WIDTH) else {
        fail(&mut con, "FB_SPACE")
    };
    draw_scene(&mut canvas);
    let mut screen = Screen::new(canvas);
    for &b in con.history.bytes() {
        screen.byte(b);
    }
    if con.history.overflowed() {
        fail(&mut con, "HISTORY");
    }
    con.screen = Some(screen);

    let stride = (WIDTH * 4) as u32
        + if cfg!(feature = "wrong-stride") {
            64
        } else {
            0
        };
    let cfg = ramfb_config(fb, WIDTH as u32, HEIGHT as u32, stride);
    if !cfg!(feature = "skip-display") && !cfg_dma_write(ramfb, &cfg) {
        fail(&mut con, "RAMFB_DMA");
    }
    let _ = writeln!(con, "TIROL DISPLAY RAMFB {WIDTH}X{HEIGHT}");
    let _ = con.write_str("TIROL READY\n");

    // E07 binding: echo the runner's challenge from A01's input page.
    let mut challenge = [0u8; INPUT_LEN];
    if !cfg!(feature = "skip-input") {
        // SAFETY: as in A01: INPUT_BASE is the reserved 16 KiB input page
        // (BootInfo.input, excluded from `free` and so from the framebuffer);
        // only the host loader writes it, before the single vCPU starts.
        unsafe {
            core::ptr::copy_nonoverlapping(
                INPUT_BASE as *const u8,
                challenge.as_mut_ptr(),
                INPUT_LEN,
            )
        };
    }
    let _ = write_challenge(&challenge, &mut con);
    halt()
}
