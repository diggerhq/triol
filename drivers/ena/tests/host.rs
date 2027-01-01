//! EC03 host-model tests. The positive case runs DHCP and one TCP handshake through the
//! driver and the model VPC; the negative cases feed malformed device output and check it
//! is dropped, counted, and that receiving continues.

mod model;

use model::*;
use tirol_ena::dev::{EnaError, IO_DEPTH};
use tirol_ena::net::{Net, NetError};
use tirol_ena::{Ena, Platform};

const XID: u32 = 0x7e_0c03;
const SPORT: u16 = 49152;
const ISN: u32 = 0x1000_0000;

fn up(cfg: Config) -> Ena<Model> {
    let mut e = Ena::probe(Model::new(cfg)).expect("probe");
    e.idle(1000);
    e
}

fn finish(name: &str, e: &Ena<Model>) {
    let m = e.platform();
    if let Ok(dir) = std::env::var("EC03_OUT") {
        let mut s = m.serial.join("\n");
        s.push_str(&format!(
            "\n-- driver stats {:?}\n-- model violations {:?}\n",
            e.stats, m.violations
        ));
        std::fs::write(format!("{dir}/{name}.log"), s).unwrap();
    }
    assert!(
        m.violations.is_empty(),
        "model saw driver violations: {:#?}",
        m.violations
    );
}

fn has(e: &Ena<Model>, needle: &str) -> bool {
    e.platform().serial.iter().any(|l| l.contains(needle))
}

#[test]
fn probe_brings_up_queues_and_link() {
    let e = up(Config::default());
    assert_eq!(e.mac(), GUEST_MAC);
    assert!(e.link_up());
    assert!(e.stats.aenq_keep_alive >= 1);
    assert!(has(&e, "ena: up, 64 rx buffers posted"));
    finish("probe", &e);
}

#[test]
fn dhcp_lease_and_tcp_handshake() {
    let mut e = up(Config::default());
    let mut net = Net::new();
    let l = net.dhcp(&mut e, XID).expect("dhcp");
    assert_eq!(
        (l.ip, l.mask, l.router, l.dns, l.server, l.seconds),
        (GUEST_IP, MASK, GW_IP, DNS_IP, GW_IP, 3600)
    );
    let peer = net
        .tcp_handshake(&mut e, ENDPOINT, ENDPOINT_PORT, SPORT, ISN)
        .expect("tcp");
    assert_eq!(peer, PEER_ISN);
    let v = &e.platform().vpc;
    assert!(v.acked && v.established && v.rst_seen, "vpc state");
    assert!(has(
        &e,
        "dhcp: lease 172.31.5.9 mask 255.255.240.0 router 172.31.0.1"
    ));
    assert!(has(&e, "tcp: handshake with 203.0.113.10:443 complete"));
    assert_eq!(e.stats.rx_malformed, 0);
    finish("positive-dhcp-tcp", &e);
}

#[test]
fn malformed_rx_is_dropped_and_counted() {
    let mut e = up(Config::default());
    {
        let m = e.platform_mut();
        // Before the DHCP OFFER: out-of-range req_id, overlong, zero length, a first
        // fragment without last, and a last without first.
        for (req_id, len, first, last) in [
            (Some(999), 300, true, true),
            (None, 4000, true, true),
            (None, 0, true, true),
            (None, 300, true, false),
            (None, 300, false, true),
        ] {
            m.inject.push_back(Inject::RxCdesc {
                req_id,
                len,
                first,
                last,
            });
        }
        // A well-formed completion carrying an IPv4 packet with a broken header checksum.
        let mut bad = udp_frame(GW_MAC, GUEST_MAC, GW_IP, GUEST_IP, 67, 68, &[0u8; 8]);
        bad[24] ^= 0xff;
        m.inject.push_back(Inject::Frame(bad));
    }
    let mut net = Net::new();
    net.dhcp(&mut e, XID)
        .expect("dhcp after malformed completions");
    assert_eq!(e.stats.rx_malformed, 5);
    assert_eq!(net.stats.bad_ip, 1);
    net.tcp_handshake(&mut e, ENDPOINT, ENDPOINT_PORT, SPORT, ISN)
        .expect("tcp after malformed completions");
    assert!(e.platform().vpc.established);
    assert!(has(&e, "ena: dropped rx completion with bad req_id 999"));
    finish("negative-malformed-rx", &e);
}

#[test]
fn unknown_admin_completion_is_dropped_and_counted() {
    // The device posts a completion with an unknown command id before answering the
    // second admin command (GET_FEATURE AENQ_CONFIG).
    let cfg = Config {
        spurious_acq_at: Some(1),
        ..Config::default()
    };
    let mut e = up(cfg);
    assert_eq!(e.stats.admin_unknown, 1, "{:#?}", e.platform().serial);
    assert!(has(&e, "ena: dropped admin completion for unknown command"));
    e.platform_mut().inject.push_back(Inject::Aenq(42));
    let mut net = Net::new();
    net.dhcp(&mut e, XID)
        .expect("dhcp after unknown completion");
    e.idle(10); // AENQ is serviced on idle or on its MSI-X vector
    assert_eq!(e.stats.aenq_unknown, 1);
    assert!(has(&e, "ena: dropped aenq event of unknown group 42"));
    finish("negative-unknown-admin", &e);
}

#[test]
fn rings_wrap_and_keep_receiving() {
    let mut e = up(Config::default());
    let n = IO_DEPTH as usize * 4 + 3;
    {
        let m = e.platform_mut();
        for i in 0..n {
            let mut f = vec![0u8; 60];
            f[0..6].copy_from_slice(&GUEST_MAC);
            f[6..12].copy_from_slice(&GW_MAC);
            f[12..14].copy_from_slice(&0x88b5u16.to_be_bytes());
            f[14..18].copy_from_slice(&(i as u32).to_be_bytes());
            m.inject.push_back(Inject::Frame(f));
        }
    }
    let mut buf = [0u8; 2048];
    let mut seen = 0u32;
    for _ in 0..n * 2 {
        while let Some(len) = e.recv(&mut buf) {
            assert_eq!(len, 60);
            assert_eq!(
                u32::from_be_bytes(buf[14..18].try_into().unwrap()),
                seen,
                "order"
            );
            seen += 1;
        }
        e.idle(10);
    }
    assert_eq!(seen as usize, n);
    // TX wraps too: more sends than the ring holds, each reclaimed.
    let mut f = [0u8; 60];
    f[0..6].copy_from_slice(&GW_MAC);
    f[6..12].copy_from_slice(&GUEST_MAC);
    f[12..14].copy_from_slice(&0x88b5u16.to_be_bytes());
    for _ in 0..n {
        e.send(&f).expect("send");
    }
    assert_eq!(e.platform().frames_sent.len(), n);
    finish("wrap", &e);
}

#[test]
fn io_interrupts_fire_and_rearm() {
    let mut e = up(Config::default());
    let mut net = Net::new();
    net.dhcp(&mut e, XID).unwrap();
    e.platform_mut().delay_us(1_100_000); // a keep-alive AENQ event is due
    let irqs: Vec<u32> = e.platform_mut().irqs.drain(..).collect();
    assert!(irqs.contains(&1), "no I/O MSI-X vector raised: {irqs:?}");
    assert!(irqs.contains(&0), "no admin MSI-X vector raised: {irqs:?}");
    for v in irqs {
        e.handle_irq(v);
    }
    assert!(e.stats.irq_io > 0 && e.stats.irq_admin > 0);
    net.tcp_handshake(&mut e, ENDPOINT, ENDPOINT_PORT, SPORT, ISN)
        .unwrap();
    assert!(e.platform().irqs.contains(&1), "I/O vector not re-armed");
    finish("irq", &e);
}

#[test]
fn refusals_are_named_errors() {
    let probe = |cfg| Ena::probe(Model::new(cfg)).err();
    assert_eq!(
        probe(Config {
            device_id: 0x1234,
            ..Config::default()
        }),
        Some(EnaError::WrongDevice(0x1d0f, 0x1234))
    );
    assert_eq!(
        probe(Config {
            llq_only: true,
            ..Config::default()
        }),
        Some(EnaError::HostPlacementRefused(5))
    );
    assert_eq!(
        probe(Config {
            admin_stall: true,
            ..Config::default()
        }),
        Some(EnaError::AdminTimeout(8))
    );
    assert_eq!(
        probe(Config {
            msix: 1,
            ..Config::default()
        }),
        Some(EnaError::NotEnoughMsix(1))
    );
    assert_eq!(
        probe(Config {
            max_mtu: 576,
            ..Config::default()
        }),
        Some(EnaError::MtuTooSmall(576))
    );
    let mut e = up(Config {
        refuse_tcp: true,
        ..Config::default()
    });
    let mut net = Net::new();
    net.dhcp(&mut e, XID).unwrap();
    assert_eq!(
        net.tcp_handshake(&mut e, ENDPOINT, ENDPOINT_PORT, SPORT, ISN),
        Err(NetError::TcpRefused)
    );
}
