//! QEMU virt harness: MMU off (VA = PA), EL1, one vCPU, no interrupts.
//!
//! Finds one virtio-gpu (F09's virtio-mmio windows first, then PCI on the low ECAM), then:
//! capability sets, a Venus context, the host's rejection of a bogus capset, cross-domain,
//! a guest blob mapped into a task through the K02 stub, and last a 2D scanout of the test
//! pattern. It then prints `M1 READY` and waits: the host reads the framebuffer back over
//! QMP and stops QEMU. The host checker grades the pixels, not these lines.
use core::arch::{asm, global_asm};
use core::fmt::{self, Write};
use core::ptr::{addr_of_mut, read_volatile, write_volatile};
use tirol_virtio::mmio::{Mmio, Regs, DEVICE_ID, MAGIC, MAGIC_VALUE};
use tirol_virtio_gpu::gpu::{DmaArea, Error, Gpu, Surface};
use tirol_virtio_gpu::pci::{self, Ecam, Window};
use tirol_virtio_gpu::proto::{self as p, MemEntry};
use tirol_virtio_gpu::transport::{MmioTransport, PciTransport, PhysIo, Transport};
use tirol_virtio_gpu::vm::{MachVm, StubVm, PROT_READ, PROT_WRITE};

global_asm!(include_str!("entry.S"));

const UART: usize = 0x0900_0000;
const VIRTIO_BASE: usize = 0x0a00_0000;
const VIRTIO_STRIDE: usize = 0x200;
const VIRTIO_SLOTS: usize = 32;
const VIRTIO_GPU: u32 = 16;
/// QEMU virt with `highmem=off`: low ECAM and the 32-bit PCI memory window.
const ECAM: u64 = 0x3f00_0000;
const PCI_MEM: (u64, u64) = (0x1000_0000, 0x3eff_0000);
const FB_MAX: usize = 1024 * 768 * 4 + 64 * 768;
const BLOB: usize = 64 * 1024;
const TASK: u32 = 1;

#[repr(C, align(4096))]
struct Fb([u8; FB_MAX]);
#[repr(C, align(4096))]
struct BlobMem([u8; BLOB]);

static mut DMA: DmaArea = DmaArea::new();
static mut FB: Fb = Fb([0; FB_MAX]);
static mut BLOBMEM: BlobMem = BlobMem([0; BLOB]);

struct Console;
impl Write for Console {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for b in s.bytes() {
            // SAFETY: QEMU virt has a PL011 at UART; FR (0x18) and DR are 32-bit MMIO.
            unsafe {
                while read_volatile((UART + 0x18) as *const u32) & (1 << 5) != 0 {}
                write_volatile(UART as *mut u32, u32::from(b));
            }
        }
        Ok(())
    }
}

macro_rules! say {
    ($($t:tt)*) => {{ let _ = writeln!(Console, $($t)*); }};
}

fn power_off() -> ! {
    // SAFETY: PSCI SYSTEM_OFF through the HVC conduit QEMU virt advertises at EL1.
    unsafe { asm!("hvc #0", in("x0") 0x8400_0008u64, options(nostack)) };
    idle()
}

fn idle() -> ! {
    loop {
        // SAFETY: nothing else to do; the host stops QEMU.
        unsafe { asm!("wfe", options(nostack, nomem)) }
    }
}

fn fail(what: &str, e: Error) -> ! {
    say!("M1 FAIL {what} {e:?}");
    say!("M1 OFF");
    power_off()
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo<'_>) -> ! {
    say!("M1 PANIC {info}");
    power_off()
}

#[no_mangle]
extern "C" fn harness_exception(esr: u64, elr: u64, far: u64) -> ! {
    say!("M1 PANIC exception esr={esr:#x} elr={elr:#x} far={far:#x}");
    power_off()
}

fn unsupported(entry: &str) {
    say!("T0 UNSUPPORTED virtio-gpu.{entry}");
}

const WANT: u64 = p::F_VIRGL | p::F_RESOURCE_BLOB | p::F_CONTEXT_INIT;

#[no_mangle]
extern "C" fn harness_main() -> ! {
    say!("M1 BOOT");
    // SAFETY: the static DMA area is identity mapped (MMU off) and used only by this driver.
    let dma = addr_of_mut!(DMA);
    for slot in 0..VIRTIO_SLOTS {
        // SAFETY: QEMU virt maps 32 virtio-mmio windows of 0x200 bytes here; only user.
        let mut regs = unsafe { Mmio::new(VIRTIO_BASE + slot * VIRTIO_STRIDE) };
        if regs.read(MAGIC) != MAGIC_VALUE || regs.read(DEVICE_ID) != VIRTIO_GPU {
            continue;
        }
        let t = match MmioTransport::new(regs) {
            Ok(t) => t,
            Err(e) => {
                say!("M1 FAIL transport mmio {e:?}");
                power_off()
            }
        };
        say!("M1 TRANSPORT mmio slot={slot}");
        // SAFETY: as above.
        match unsafe { Gpu::init(t, dma, dma as u64, WANT) } {
            Ok(g) => run(g),
            Err(e) => fail("init", e),
        }
    }
    let mut win = Window {
        next: PCI_MEM.0,
        end: PCI_MEM.1,
    };
    match pci::probe(&mut Ecam { base: ECAM }, VIRTIO_GPU as u16, &mut win) {
        Ok((dev, l)) => {
            say!(
                "M1 TRANSPORT pci dev={dev} hostmem={}",
                l.hostmem.map_or(0, |(_, len)| len)
            );
            let t = PciTransport::new(PhysIo, l);
            // SAFETY: as above.
            match unsafe { Gpu::init(t, dma, dma as u64, WANT) } {
                Ok(g) => run(g),
                Err(e) => fail("init", e),
            }
        }
        Err(e) => {
            say!("M1 FAIL no virtio-gpu {e:?}");
            say!("M1 OFF");
            power_off()
        }
    }
}

// Resource 11 is renderer shared memory (blob ID zero), not a Vulkan allocation.
// Keep the mapping live through M1 READY for independent QMP readback.
fn venus_version<T: Transport>(g: &mut Gpu<T>) -> Result<(u64, u32), Error> {
    if !matches!(g.hostmem(), Some((_, size)) if size >= 4096) {
        return Err(Error::Unsupported("hostmem"));
    }
    g.create_host_blob(1, 11, 0, 4096)?;
    g.ctx_attach(1, 11)?;
    let (pa, _) = g.map_blob(11, 0)?;
    // Venus protocol. Pointers are 64-bit presence counts, size_t is 64 bits.
    // Select the first 20 bytes of resource 11, then request a version reply.
    let words: [u32; 13] = [
        178, 0, 1, 0, 11, 0, 0, 20, 0, // vkSetReplyCommandStreamMESA
        137, 1, 1, 0, // vkEnumerateInstanceVersion, generate reply
    ];
    let mut stream = [0; 52];
    for (dst, word) in stream.chunks_exact_mut(4).zip(words) {
        dst.copy_from_slice(&word.to_le_bytes());
    }

    // SAFETY: the live 4096-byte mapping is page-aligned and identity mapped
    // in this MMU-off harness. Only the renderer writes replies. Limit reads to this page.
    let read = |i: usize| {
        assert!(i < 1024);
        unsafe { read_volatile((pa as *const u32).add(i)) }
    };
    if read(4) != 0 {
        return Err(Error::Range);
    }
    if cfg!(feature = "no-version-reply") {
        stream[40] = 0; // clear GENERATE_REPLY, keep the same command and size
    }
    g.submit_3d(1, &stream)?;
    // Queue completion alone cannot certify execution. Bound the wait for the last word.
    for _ in 0..10_000_000 {
        let version = read(4);
        if version != 0 {
            core::sync::atomic::fence(core::sync::atomic::Ordering::Acquire);
            if [read(0), read(1), read(2), read(3)] != [137, 0, 1, 0] || version >> 22 != 1 {
                return Err(Error::Unexpected(version));
            }
            let (api, kind, timeline) = crate::discovery::probe(g, &read, version)?;
            say!("M1 PHYSICAL api={api:#x} type={kind} timeline={timeline}");
            say!("M1 GRAPHICS queue=0 timeline=0->7");
            return Ok((pa, version));
        }
        core::hint::spin_loop();
    }
    Err(Error::Timeout)
}

fn run<T: Transport>(mut g: Gpu<T>) -> ! {
    say!("M1 FEATURES {:#x} scanouts={}", g.features, g.num_scanouts);
    for c in &g.capsets[..g.num_capsets] {
        say!(
            "M1 CAPSET id={} max_version={} max_size={}",
            c.id,
            c.max_version,
            c.max_size
        );
    }

    // Venus context.
    let mut reply_supported = false;
    let venus = match g.capset(p::CAPSET_VENUS) {
        Some(c) => {
            let mut data = [0u8; 64];
            match g.get_capset(p::CAPSET_VENUS, c.max_version, &mut data) {
                Ok(n) => {
                    // Venus wire version 1 and supports_blob_id_0.
                    reply_supported =
                        n >= 20 && p::le32(&data, 0) == Ok(1) && p::le32(&data, 16) == Ok(1);
                    let _ = write!(Console, "M1 CAPSET-DATA 4 len={n} head=");
                    for b in &data[..n.min(16)] {
                        let _ = write!(Console, "{b:02x}");
                    }
                    say!("");
                }
                Err(e) => fail("get_capset", e),
            }
            match g.ctx_create(1, p::CAPSET_VENUS, b"tirol-m01-venus") {
                Ok(()) => {
                    say!("M1 CTX 1 venus OK");
                    true
                }
                Err(e) => fail("ctx_create venus", e),
            }
        }
        None => {
            unsupported("venus");
            false
        }
    };

    // Negative: the driver refuses a context for a capset the host did not advertise. The
    // unchecked call shows what the host itself does with it (recorded, not graded).
    if g.has(p::F_CONTEXT_INIT) {
        match g.ctx_create(2, 0x7f, b"tirol-m01-bogus") {
            Err(Error::Unsupported("capset")) => say!("M1 CTX 2 bogus refused-locally"),
            r => say!("M1 CTX 2 bogus driver={r:?}"),
        }
        match g.ctx_create_unchecked(2, 0x7f, b"tirol-m01-bogus") {
            Err(Error::Device(ty)) => say!("M1 CTX 2 bogus host={ty:#x}"),
            Ok(()) => {
                say!("M1 CTX 2 bogus host=acknowledged");
                let _ = g.ctx_destroy(2);
            }
            Err(e) => fail("ctx_create bogus", e),
        }
    }

    // Cross-domain.
    match g.ctx_create(3, p::CAPSET_CROSS_DOMAIN, b"tirol-m01-xdomain") {
        Ok(()) => {
            say!("M1 CTX 3 cross-domain OK");
            if let Err(e) = g.ctx_destroy(3) {
                fail("ctx_destroy 3", e)
            }
        }
        Err(Error::Unsupported(what)) => unsupported(what),
        Err(e) => fail("ctx_create cross-domain", e),
    }

    // Guest blob mapped into a task through the K02 interface (stub).
    if g.has(p::F_RESOURCE_BLOB) {
        // SAFETY: the static blob memory is used only here and by the device.
        let blob = addr_of_mut!(BLOBMEM).cast::<u8>();
        let pa = blob as u64;
        let mem = [MemEntry {
            addr: pa,
            len: BLOB as u32,
        }];
        let ctx = if venus { 1 } else { 0 };
        if let Err(e) = g.create_guest_blob(ctx, 10, &mem, BLOB as u64) {
            fail("create_guest_blob", e)
        }
        let mut vm = StubVm::new();
        let r = vm
            .make_memory_entry(pa, BLOB as u64, PROT_READ | PROT_WRITE)
            .and_then(|e| vm.map(TASK, &e, PROT_READ | PROT_WRITE));
        match r {
            Ok(va) => {
                let w = vm.translate(TASK, va + 0x100, PROT_WRITE);
                let ok = match w {
                    Ok(a) => {
                        // SAFETY: `a` is inside BLOBMEM (the stub maps it 1:1).
                        unsafe { write_volatile(a as *mut u32, 0x4d30_3142) };
                        // SAFETY: same address, read back through the physical view.
                        unsafe { read_volatile(blob.add(0x100).cast::<u32>()) == 0x4d30_3142 }
                    }
                    Err(_) => false,
                };
                say!(
                    "M1 BLOB 10 guest task={TASK} va={va:#x} size={BLOB} rw={}",
                    ok as u8
                );
            }
            Err(e) => say!("M1 FAIL blob map {e:?}"),
        }
        if venus {
            if let Err(e) = g.ctx_attach(1, 10) {
                fail("ctx_attach", e)
            }
            say!("M1 CTX 1 attach 10 OK");
            if reply_supported {
                match venus_version(&mut g) {
                    Ok((pa, version)) => say!("M1 REPLY pa={pa:#x} version={version:#x}"),
                    Err(e) => fail("venus_version", e),
                }
            } else {
                unsupported("venus-reply");
            }
        }
        match g.hostmem() {
            Some((base, len)) => {
                say!("M1 HOSTMEM base={base:#x} len={len:#x}");
            }
            None => unsupported("hostmem"),
        }
    } else {
        unsupported("resource-blob");
    }
    if venus {
        match g.ctx_destroy(1) {
            Ok(()) => say!("M1 CTX 1 destroy OK"),
            Err(e) => fail("ctx_destroy", e),
        }
    }

    // 2D scanout of the test pattern.
    let modes = match g.display_info() {
        Ok(m) => m,
        Err(e) => fail("display_info", e),
    };
    let m = modes[0];
    say!(
        "M1 DISPLAY 0 {}x{} enabled={}",
        m.r.w,
        m.r.h,
        m.enabled as u8
    );
    let packed = m.r.w * p::BYTES_PER_PIXEL;
    let stride = if cfg!(feature = "wrong-stride") {
        packed + 64
    } else {
        packed
    };
    let s = match Surface::new(m.r.w, m.r.h, stride) {
        Ok(s) => s,
        Err(e) => fail("surface", e),
    };
    if s.bytes() > FB_MAX as u64 {
        fail("surface", Error::Range);
    }
    // SAFETY: FB is used only here and by the device.
    let fb = addr_of_mut!(FB).cast::<u8>();
    for y in 0..s.height {
        for x in 0..s.width {
            let px = tirol_virtio_gpu::pattern(x, y);
            let o = (y * s.stride + x * 4) as usize;
            // SAFETY: `o + 4 <= s.bytes() <= FB_MAX`.
            unsafe { write_volatile(fb.add(o).cast::<[u8; 4]>(), px) };
        }
    }
    let backing = MemEntry {
        addr: fb as u64,
        len: s.bytes() as u32,
    };
    if let Err(e) = g.scanout_2d(0, 1, &s, backing) {
        fail("scanout", e)
    }
    say!(
        "M1 SCANOUT 0 res=1 {}x{} stride={}",
        s.width,
        s.height,
        s.stride
    );
    say!(
        "M1 STATS commands={} device_errors={}",
        g.stats.commands,
        g.stats.device_errors
    );
    say!("M1 READY");
    idle()
}
