//! Single CPU EL1 fixture. Identity mapping, interrupts masked, no driver sharing.
#![no_std]
#![no_main]
use core::{
    arch::{asm, global_asm},
    fmt::{self, Write},
    ptr,
};
use tirol_network::{
    mmio::{Mmio, Regs, DEVICE_ID},
    policy::Segment,
    virtio_net::{NetDma, VirtioNet},
    wire::*,
    Ipv4, Nic, Policy, SockAddr,
};
use tirol_tcp::{Path, Ret, SocketProtocol, State::*, Tcp};

// SAFETY: QEMU loads this ELF with zeroed BSS. K06 linker reserves the stack.
global_asm!(
    ".section .text.start,\"ax\"",
    ".global _start",
    "_start:",
    "msr daifset,#15",
    "ldr x0,=__stack_top",
    "mov sp,x0",
    "b run",
    ".ltorg"
);
struct Serial;
impl Write for Serial {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for c in s.bytes() {
            // SAFETY: exclusive PL011 on QEMU virt, MMU off.
            unsafe {
                while ptr::read_volatile(0x9000018 as *const u32) & 32 != 0 {}
                ptr::write_volatile(0x9000000 as *mut u32, c as u32)
            }
        }
        Ok(())
    }
}
fn exit() -> ! {
    // SAFETY: PSCI SYSTEM_OFF at EL1 on virt.
    unsafe { asm!("hvc #0",in("x0")0x84000008u64) }
    loop {
        core::hint::spin_loop()
    }
}
#[panic_handler]
fn panic(i: &core::panic::PanicInfo) -> ! {
    let _ = writeln!(Serial, "FAIL {i}");
    exit()
}
fn ms() -> u64 {
    let (t, hz): (u64, u64);
    // SAFETY: read-only architectural timer registers at EL1.
    unsafe { asm!("isb","mrs {},cntvct_el0","mrs {},cntfrq_el0",out(reg)t,out(reg)hz) }
    t / (hz / 1000)
}
fn device() -> VirtioNet<Mmio> {
    static mut DMA: NetDma = NetDma::new();
    for i in 0..32 {
        // SAFETY: virt MMIO aperture, sole probe before the driver owns this slot.
        let mut r = unsafe { Mmio::new(0xa000000 + 512 * i) };
        if r.read(DEVICE_ID) == 1 {
            let a = ptr::addr_of_mut!(DMA);
            // SAFETY: run calls device once. Static identity-mapped DMA stays exclusive until poweroff.
            return unsafe { VirtioNet::init(r, a, a as u64) }.unwrap();
        }
    }
    panic!("no virtio-net")
}
const LOCAL: Ipv4 = Ipv4([10, 0, 2, 15]);
const HOST: Ipv4 = Ipv4([10, 0, 2, 2]);
fn resolve(nic: &mut impl Nic) -> [u8; 6] {
    let mut b = [0; MAX_FRAME];
    let n = build_arp(
        &mut b,
        BROADCAST_MAC,
        &Arp {
            oper: ARP_REQUEST,
            spa: LOCAL,
            tpa: HOST,
            sha: nic.mac(),
            tha: [0; 6],
        },
    )
    .unwrap();
    nic.transmit(&b[..n]).unwrap();
    let start = ms();
    while ms() - start < 2000 {
        if let Some(n) = nic.receive(&mut b).unwrap() {
            if let Ok(Frame {
                body: Body::Arp(a), ..
            }) = parse(&b[..n])
            {
                if a.oper == ARP_REPLY && a.spa == HOST && a.tpa == LOCAL && a.tha == nic.mac() {
                    return a.sha;
                }
            }
        }
    }
    panic!("ARP timeout")
}
const DATA: &[u8] = b"Tirol\0K06-1\xff!";
#[no_mangle]
extern "C" fn run() -> ! {
    let mut nic = device();
    let peer_mac = resolve(&mut nic);
    let policy = Policy::with_segment(Segment::new(LOCAL, 24).unwrap().allow(HOST).unwrap());
    for (i, port) in [env!("ECHO_PORT"), env!("CLOSED_PORT")].iter().enumerate() {
        let path = Path {
            local: SockAddr::new(LOCAL, 51000 + i as u16),
            remote: SockAddr::new(HOST, port.parse().unwrap()),
            peer_mac,
        };
        let mut s = Tcp::new(policy, path, 123456).unwrap();
        assert_eq!(s.connect(), Ret::Err(36));
        let start = ms();
        let mut sent = false;
        let mut echo = [0; DATA.len()];
        let mut got = 0;
        loop {
            let now = ms();
            assert!(
                now - start < 8000,
                "case {i} timeout {:?} received {got}",
                s.state()
            );
            let mut b = [0; MAX_FRAME];
            if let Some(n) = nic.receive(&mut b).unwrap() {
                s.input(nic.mac(), &b[..n], now)
            }
            if let Some(e) = s.error() {
                assert_eq!((i, e), (1, 61));
                assert_eq!(s.connect(), Ret::Err(61));
                writeln!(Serial, "K06-1 ECONNREFUSED 61").unwrap();
                break;
            }
            if s.state() == Established && !sent {
                assert_eq!(i, 0);
                assert_eq!(s.connect(), Ret::Ok(0));
                assert_eq!(s.write(DATA, 0), Ret::Ok(DATA.len() as u64));
                sent = true;
            }
            if sent && got < DATA.len() {
                if let Ret::Ok(n) = s.read(&mut echo[got..]) {
                    got += n as usize
                }
            }
            if got == DATA.len() && s.state() == Established {
                assert_eq!(echo, DATA);
                let _ = s.close();
            }
            s.flush(&mut nic, now).unwrap();
            if s.state() == TimeWait {
                assert_eq!(echo, DATA);
                writeln!(Serial, "K06-1 echo {} TIME_WAIT", got).unwrap();
                break;
            }
        }
    }
    writeln!(Serial, "K06-1 PASS").unwrap();
    exit()
}
