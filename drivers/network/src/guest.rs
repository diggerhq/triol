//! QEMU virt harness: MMU off (VA = PA), EL1, one vCPU, no interrupts.
//!
//! Two virtio-net devices share a QEMU hub with no host backend: the client (MAC
//! 52:54:00:88:00:02) runs the F10 stack, the fixture host (…:01) answers DNS and requests
//! and counts any frame aimed off the fixture set as a leak. The host checker does not trust
//! these lines alone: it also reads a packet capture QEMU takes of the client's port.
use core::arch::{asm, global_asm};
use core::fmt::{self, Write};
use core::ptr::{addr_of_mut, read_volatile, write_volatile};
use tirol_network::fixture::{
    self, FixtureHost, ABSENT_IP, CLIENT_MAC, DNS, FIXTURE_IP, FIXTURE_MAC, HELLO_BODY, HTTP,
};
use tirol_network::loopback::{Loopback, Shutdown, Sid, Wait};
use tirol_network::mmio::{Mmio, Regs, DEVICE_ID, MAGIC, MAGIC_VALUE};
use tirol_network::seg::Endpoint;
use tirol_network::virtio_net::{NetDma, VirtioNet};
use tirol_network::{dns, Env, Ipv4, NetError, Nic, Policy, SockAddr};

global_asm!(include_str!("entry.S"));

const UART: usize = 0x0900_0000;
const VIRTIO_BASE: usize = 0x0a00_0000;
const VIRTIO_STRIDE: usize = 0x200;
const VIRTIO_SLOTS: usize = 32;

static mut AREAS: [NetDma; 2] = [NetDma::new(), NetDma::new()];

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
    loop {
        // SAFETY: nothing else to do; the host stops QEMU if PSCI did not.
        unsafe { asm!("wfe", options(nostack, nomem)) }
    }
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo<'_>) -> ! {
    say!("F10 PANIC {info}");
    power_off()
}

#[no_mangle]
extern "C" fn harness_exception(esr: u64, elr: u64, far: u64) -> ! {
    say!("F10 PANIC exception esr={esr:#x} elr={elr:#x} far={far:#x}");
    power_off()
}

/// Milliseconds from the generic timer's virtual counter.
fn ms() -> u64 {
    let (cnt, frq): (u64, u64);
    // SAFETY: CNTVCT_EL0 and CNTFRQ_EL0 are readable at EL1; reading them has no side effects.
    unsafe {
        asm!("isb", "mrs {c}, cntvct_el0", "mrs {f}, cntfrq_el0", c = out(reg) cnt, f = out(reg) frq,
             options(nostack, nomem));
    }
    cnt / (frq / 1000).max(1)
}

type Dev = VirtioNet<Mmio>;

/// Waiting client calls run the fixture host on every iteration.
struct Lab<'a> {
    fx: &'a mut FixtureHost<Dev>,
    fault: Option<NetError>,
}
impl Env for Lab<'_> {
    fn now(&mut self) -> u64 {
        ms()
    }
    fn idle(&mut self) {
        if let Err(e) = self.fx.service() {
            self.fault.get_or_insert(e);
        }
    }
}

struct Verdict {
    failed: u32,
}
impl Verdict {
    fn case(&mut self, name: &str, r: Result<(), &'static str>) {
        match r {
            Ok(()) => say!("F10 CASE {name} pass"),
            Err(why) => {
                self.failed += 1;
                say!("F10 CASE {name} FAIL {why}");
            }
        }
    }
}

fn ok(c: bool, why: &'static str) -> Result<(), &'static str> {
    if c {
        Ok(())
    } else {
        Err(why)
    }
}

/// Retry a loopback call until it stops saying WouldBlock, with the start time fixed. The
/// harness has one thread, so nothing else can wake it: only its own deadline can end the
/// wait. Threaded callers sleep on F03 instead (`wait_key`/`wait_seq`/`take_wake`, src/f03.rs).
fn block<T>(mut f: impl FnMut(Wait) -> Result<T, NetError>) -> Result<T, NetError> {
    let start = ms();
    loop {
        match f(Wait { start, now: ms() }) {
            Err(NetError::WouldBlock) => core::hint::spin_loop(),
            r => return r,
        }
    }
}

fn loopback_request() -> Result<(), &'static str> {
    let mut n = Loopback::new(Policy::loopback());
    let lo = |p| SockAddr::new(Ipv4::LOOPBACK, p);
    let l = n.socket().map_err(|_| "socket")?;
    n.bind(l, lo(8080)).map_err(|_| "bind")?;
    n.listen(l, 2).map_err(|_| "listen")?;
    let c = n.socket().map_err(|_| "socket")?;
    n.connect(c, lo(8080), Wait::at(ms()))
        .map_err(|_| "connect")?;
    let (a, _) = n.accept(l, Wait::at(ms())).map_err(|_| "accept")?;
    let req = b"GET /hello HTTP/1.0\r\n\r\n";
    n.send(c, req, Wait::at(ms())).map_err(|_| "send")?;
    n.shutdown(c, Shutdown::Write).map_err(|_| "shutdown")?;
    let mut buf = [0u8; 128];
    let k = n
        .recv(a, &mut buf, Wait::at(ms()))
        .map_err(|_| "server recv")?;
    ok(&buf[..k] == req, "request bytes")?;
    ok(
        n.recv(a, &mut buf, Wait::at(ms())) == Ok(0),
        "server EOF after half-close",
    )?;
    n.send(a, b"HTTP/1.0 200 OK\r\n\r\nloopback\n", Wait::at(ms()))
        .map_err(|_| "reply")?;
    n.close(a).map_err(|_| "close")?;
    let k = n
        .recv(c, &mut buf, Wait::at(ms()))
        .map_err(|_| "client recv")?;
    ok(
        buf[..k].starts_with(b"HTTP/1.0 200 OK") && buf[..k].ends_with(b"loopback\n"),
        "reply bytes",
    )?;
    ok(n.recv(c, &mut buf, Wait::at(ms())) == Ok(0), "client EOF")?;
    say!("F10 LOOPBACK GET 127.0.0.1:8080 -> 200 ({k} bytes)");
    n.close(c).map_err(|_| "close")?;
    n.close(l).map_err(|_| "close")?;
    ok(n.live() == 0, "sockets leaked")
}

fn loopback_errors() -> Result<(), &'static str> {
    let mut n = Loopback::new(Policy::loopback());
    let lo = |p| SockAddr::new(Ipv4::LOOPBACK, p);
    let mut buf = [0u8; 16];
    // Refused: nothing listens.
    let c = n.socket().map_err(|_| "socket")?;
    ok(
        n.connect(c, lo(9), Wait::at(ms())) == Err(NetError::ConnRefused),
        "refused",
    )?;
    n.close(c).map_err(|_| "close")?;
    let l = n.socket().map_err(|_| "socket")?;
    n.bind(l, lo(7000)).map_err(|_| "bind")?;
    let dup = n.socket().map_err(|_| "socket")?;
    ok(
        n.bind(dup, lo(7000)) == Err(NetError::AddrInUse),
        "addr in use",
    )?;
    n.close(dup).map_err(|_| "close")?;
    n.listen(l, 2).map_err(|_| "listen")?;
    let pair = |n: &mut Loopback| -> Result<(Sid, Sid), &'static str> {
        let c = n.socket().map_err(|_| "socket")?;
        n.connect(c, lo(7000), Wait::at(ms()))
            .map_err(|_| "connect")?;
        let (a, _) = n.accept(l, Wait::at(ms())).map_err(|_| "accept")?;
        Ok((c, a))
    };
    // Timeout: a real 50 ms SO_RCVTIMEO on an idle connection.
    let (c, a) = pair(&mut n)?;
    n.set_timeouts(a, Some(50), None).map_err(|_| "timeouts")?;
    let t0 = ms();
    ok(
        block(|w| n.recv(a, &mut buf, w)) == Err(NetError::TimedOut),
        "recv timeout",
    )?;
    let waited = ms() - t0;
    ok(waited >= 50, "timeout returned early")?;
    // Half-close: the writer's shutdown gives EOF; the other direction keeps working.
    n.shutdown(c, Shutdown::Write).map_err(|_| "shutdown")?;
    ok(
        n.send(c, b"x", Wait::at(ms())) == Err(NetError::Pipe),
        "send after shutdown",
    )?;
    ok(n.recv(a, &mut buf, Wait::at(ms())) == Ok(0), "EOF")?;
    ok(
        n.send(a, b"still", Wait::at(ms())) == Ok(5),
        "reverse direction",
    )?;
    ok(n.recv(c, &mut buf, Wait::at(ms())) == Ok(5), "reverse recv")?;
    // Reset: closing with unread data resets the peer.
    n.send(c, b"", Wait::at(ms())).ok();
    n.send(a, b"unread", Wait::at(ms())).map_err(|_| "send")?;
    n.close(c).map_err(|_| "close")?;
    ok(
        n.recv(a, &mut buf, Wait::at(ms())) == Err(NetError::ConnReset),
        "reset",
    )?;
    n.close(a).map_err(|_| "close")?;
    // Pipe: writing after the peer closed cleanly.
    let (c, a) = pair(&mut n)?;
    n.close(a).map_err(|_| "close")?;
    ok(
        n.recv(c, &mut buf, Wait::at(ms())) == Ok(0),
        "EOF on clean close",
    )?;
    ok(
        n.send(c, b"x", Wait::at(ms())) == Err(NetError::Pipe),
        "pipe",
    )?;
    n.close(c).map_err(|_| "close")?;
    // Off-loopback destinations are not loopback's to reach.
    let c = n.socket().map_err(|_| "socket")?;
    ok(
        n.connect(
            c,
            SockAddr::new(Ipv4::new(93, 184, 216, 34), 80),
            Wait::at(ms()),
        ) == Err(NetError::Denied),
        "denied",
    )?;
    say!("F10 LOOPBACK ERRORS refused reset pipe half-close timeout={waited}ms");
    Ok(())
}

#[no_mangle]
extern "C" fn harness_main() -> ! {
    say!("F10 BOOT");
    let (mut client, mut fxdev): (Option<Dev>, Option<Dev>) = (None, None);
    let mut n = 0;
    for slot in 0..VIRTIO_SLOTS {
        let base = VIRTIO_BASE + slot * VIRTIO_STRIDE;
        // SAFETY: QEMU virt maps 32 virtio-mmio windows of 0x200 bytes here; the harness is
        // their only user.
        let mut regs = unsafe { Mmio::new(base) };
        if regs.read(MAGIC) != MAGIC_VALUE || regs.read(DEVICE_ID) == 0 {
            continue;
        }
        if n == 2 {
            say!("F10 DEV {slot} error too-many");
            continue;
        }
        // SAFETY: one static area per device, identity-mapped (MMU off), used only by it.
        let area = unsafe { addr_of_mut!(AREAS[n]) };
        match unsafe { VirtioNet::init(regs, area, area as u64) } {
            Ok(d) => {
                n += 1;
                let m = d.mac();
                say!(
                    "F10 DEV {slot} net {:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
                    m[0],
                    m[1],
                    m[2],
                    m[3],
                    m[4],
                    m[5]
                );
                if m == CLIENT_MAC {
                    client = Some(d);
                } else if m == FIXTURE_MAC {
                    fxdev = Some(d);
                }
            }
            Err(e) => say!("F10 DEV {slot} error {e:?}"),
        }
    }
    let (Some(mut client), Some(fxdev)) = (client, fxdev) else {
        say!("F10 CASE devices FAIL missing client or fixture NIC");
        say!("F10 OFF");
        power_off()
    };
    let mut v = Verdict { failed: 0 };
    let mut fx = FixtureHost::new(fxdev);

    // 1. Off by default: nothing is built and nothing is sent.
    let r = (|| {
        ok(
            Loopback::new(Policy::default()).socket() == Err(NetError::NetDown),
            "loopback socket",
        )?;
        ok(
            matches!(
                Endpoint::new(&mut client, Policy::default()),
                Err(NetError::NetDown)
            ),
            "endpoint",
        )?;
        let t0 = ms();
        while ms() - t0 < 20 {
            fx.service().map_err(|_| "fixture")?;
        }
        ok(
            client.stats.tx == 0 && fx.stats.frames == 0,
            "frames sent while disabled",
        )
    })();
    v.case("default-off", r);

    v.case("loopback-request", loopback_request());
    v.case("loopback-errors", loopback_errors());

    let mut ep = match Endpoint::new(client, fixture::client_policy()) {
        Ok(e) => e,
        Err(_) => {
            say!("F10 CASE segment FAIL endpoint");
            say!("F10 OFF");
            power_off()
        }
    };
    let mut lab = Lab {
        fx: &mut fx,
        fault: None,
    };
    let s = ep.bind(0).unwrap_or_else(|_| panic!("bind"));

    // 2. A successful request on the isolated segment: resolve, then ask.
    let r = (|| {
        let ip = dns::resolve(&mut ep, s, DNS, "fixture.tirol.test", 1, &mut lab, 500)
            .map_err(|_| "resolve")?;
        ok(ip == FIXTURE_IP, "resolved address")?;
        let req = b"GET /hello HTTP/1.0\r\n\r\n";
        ep.send_to(s, SockAddr::new(ip, HTTP.port), req, &mut lab, 500)
            .map_err(|_| "send")?;
        let mut buf = [0u8; 256];
        let (k, from) = ep
            .recv_from(s, &mut buf, &mut lab, 500)
            .map_err(|_| "no reply")?;
        ok(from == HTTP, "reply source")?;
        let resp = &buf[..k];
        ok(
            resp.starts_with(b"HTTP/1.0 200 OK\r\nContent-Length: 29\r\n\r\n")
                && resp.ends_with(HELLO_BODY),
            "reply bytes",
        )?;
        say!("F10 SEGMENT fixture.tirol.test -> {ip}; GET {HTTP}/hello -> 200 ({k} bytes)");
        Ok(())
    })();
    v.case("segment-request", r);

    // 3. DNS failures from the fixture server, and no forwarding.
    let r = (|| {
        let mut q = |name: &str, id: u16, t: u64, lab: &mut Lab| {
            dns::resolve(&mut ep, s, DNS, name, id, lab, t)
        };
        ok(
            q("nowhere.tirol.test", 2, 500, &mut lab) == Err(NetError::NameNotFound),
            "nxdomain",
        )?;
        ok(
            q("example.com", 3, 500, &mut lab) == Err(NetError::NameNotFound),
            "forwarded",
        )?;
        ok(
            q("broken.tirol.test", 4, 500, &mut lab) == Err(NetError::ServerFailure),
            "servfail",
        )?;
        ok(
            q("garbled.tirol.test", 5, 500, &mut lab) == Err(NetError::BadResponse),
            "garbled",
        )?;
        let t0 = ms();
        ok(
            q("slow.tirol.test", 6, 200, &mut lab) == Err(NetError::TimedOut),
            "slow",
        )?;
        let waited = ms() - t0;
        ok(waited >= 200, "dns timeout returned early")?;
        ok(
            q("absent.tirol.test", 7, 500, &mut lab) == Ok(ABSENT_IP),
            "absent record",
        )?;
        say!("F10 DNS nxdomain servfail garbled no-forward timeout={waited}ms");
        Ok(())
    })();
    v.case("dns-failures", r);

    // 4. Timeout on the wire: an allowed address nobody answers for.
    let r = (|| {
        let arps = ep.stats.arp_requests;
        let t0 = ms();
        let e = ep.send_to(s, SockAddr::new(ABSENT_IP, 80), b"x", &mut lab, 150);
        let waited = ms() - t0;
        ok(e == Err(NetError::TimedOut), "absent host")?;
        ok(
            waited >= 150 && ep.stats.arp_requests - arps == 3,
            "arp retries",
        )?;
        let mut buf = [0u8; 8];
        ok(
            ep.recv_from(s, &mut buf, &mut lab, 0) == Err(NetError::WouldBlock),
            "poll",
        )?;
        say!("F10 TIMEOUT absent host after 3 ARPs in {waited}ms");
        Ok(())
    })();
    v.case("segment-timeout", r);

    // 5. Denied: public addresses, a public DNS server, an unlisted segment host.
    let r = (|| {
        let before = ep.stats.tx_frames;
        let deny = [
            SockAddr::new(Ipv4::new(93, 184, 216, 34), 80),
            SockAddr::new(Ipv4::new(10, 0, 88, 99), 80),
            SockAddr::new(Ipv4::new(10, 0, 88, 255), 80),
        ];
        for d in deny {
            let e = ep.send_to(s, d, b"GET / HTTP/1.0\r\n\r\n", &mut lab, 100);
            say!("F10 DENY {d} -> {e:?}");
            ok(e == Err(NetError::Denied), "denied destination accepted")?;
        }
        let e = dns::resolve(
            &mut ep,
            s,
            SockAddr::new(Ipv4::new(8, 8, 8, 8), 53),
            "fixture.tirol.test",
            9,
            &mut lab,
            100,
        );
        say!("F10 DENY 8.8.8.8:53 (dns) -> {e:?}");
        ok(e == Err(NetError::Denied), "public dns server accepted")?;
        let t0 = ms();
        while ms() - t0 < 20 {
            lab.idle();
        }
        ok(
            ep.stats.tx_frames == before,
            "frames sent for denied destinations",
        )?;
        ok(lab.fx.stats.leaks == 0, "fixture saw a leak")
    })();
    v.case("denied", r);

    if let Some(e) = lab.fault {
        v.failed += 1;
        say!(
            "F10 CASE fixture FAIL {e:?} nic={:?}",
            lab.fx.nic().last_error
        );
    }
    let f = lab.fx.stats;
    let c = ep.stats;
    let nic = ep.nic().stats;
    say!(
        "F10 STATS client tx={} rx={} denied={} dropped={} arp={} nic_tx={} nic_rx={} fixture frames={} dns={} requests={} leaks={}",
        c.tx_frames, c.rx_frames, c.denied, c.dropped, c.arp_requests, nic.tx, nic.rx,
        f.frames, f.dns_answers, f.requests, f.leaks
    );
    say!("F10 RESULT {}", if v.failed == 0 { "pass" } else { "FAIL" });
    say!("F10 OFF");
    power_off()
}
