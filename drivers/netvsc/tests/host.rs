//! AZ07 host tests: the netvsc driver and the probe stack against the independent netvsp
//! host model in `tests/model`. Negative-control features must fail exactly the tests named
//! in `check.sh`.

mod model;

use model::*;
use tirol_netvsc::rndis::Drop;
use tirol_netvsc::stack::{self, Stack, Target};
use tirol_netvsc::vmbus::peek_head;
use tirol_netvsc::{Config, Error, Netvsc, Transport};
use tirol_vmbus::abi::RING_READ_INDEX;

fn open_with(m: Model) -> Netvsc<Model> {
    let nv = Netvsc::open(m, Config::default()).expect("open");
    assert_eq!(nv.t.errors, Vec::<String>::new());
    nv
}

fn open() -> Netvsc<Model> {
    open_with(Model::new())
}

fn target() -> Target {
    Target {
        ip: ENDPOINT,
        port: ENDPOINT_PORT,
        sport: 49152,
        iss: 0x2000_0001,
        xid: 0x7a07_0001,
    }
}

fn clean(nv: &mut Netvsc<Model>) {
    drain(nv);
    assert_eq!(
        nv.t.errors,
        Vec::<String>::new(),
        "host model saw protocol errors"
    );
    assert_eq!(nv.t.slots_in_use(), 0, "receive buffer slots not completed");
    assert_eq!(nv.sends_in_flight(), 0, "send sections not completed");
}

/// Poll until the model's queue is drained.
fn drain(nv: &mut Netvsc<Model>) {
    while nv.poll().unwrap() {}
}

/// Build a frame for the guest: broadcast ARP request for the given address.
fn arp_request_for(ip: [u8; 4]) -> Vec<u8> {
    let mut f = vec![0xff; 6];
    f.extend_from_slice(&GW_MAC);
    f.extend_from_slice(&[0x08, 0x06, 0, 1, 0x08, 0, 6, 4, 0, 1]);
    f.extend_from_slice(&GW_MAC);
    f.extend_from_slice(&GW_IP);
    f.extend_from_slice(&[0; 6]);
    f.extend_from_slice(&ip);
    f
}

fn packet_with(fields: &[(usize, u32)], frame_len: usize) -> Vec<u8> {
    let mut m = Model::packet_msg(&vec![0xab; frame_len]);
    for &(o, v) in fields {
        m[o..o + 4].copy_from_slice(&v.to_le_bytes());
    }
    m
}

/// Deliver `bad`, then a good frame; the bad one must be dropped and counted, the good one
/// received, and every slot returned.
fn malformed_then_good(bad: Vec<u8>, want: Drop) {
    let mut nv = open();
    let before = nv.stats;
    assert!(nv.t.deliver_rndis(&[bad]));
    drain(&mut nv);
    assert_eq!(
        nv.stats.rndis_dropped,
        before.rndis_dropped + 1,
        "not counted"
    );
    assert_eq!(nv.stats.last_drop, Some(want));
    assert_eq!(
        nv.stats.rx_frames, before.rx_frames,
        "malformed data delivered"
    );
    let good = noise_frame(nv.mac);
    assert!(nv.t.deliver_frames(std::slice::from_ref(&good)));
    drain(&mut nv);
    let mut buf = [0u8; 1518];
    let n = nv
        .recv_frame(&mut buf)
        .unwrap()
        .expect("driver stopped receiving");
    assert_eq!(&buf[..n], &good[..]);
    clean(&mut nv);
}

// ---- positive ------------------------------------------------------------------------

#[test]
fn open_negotiates_newest_version_and_ndis() {
    let mut nv = open();
    assert_eq!(nv.nvsp_version, 0x0006_0001);
    assert_eq!(nv.t.inits_seen, vec![0x0006_0001]);
    assert_eq!(nv.ndis_version, (6, 30));
    assert_eq!(nv.t.ndis_version, Some((6, 30)));
    assert_eq!(nv.t.ndis_config, Some((1514, 1 << 3)));
    assert_eq!(nv.recv_buffer_len(), 512 * 4096);
    assert_eq!(nv.recv_sub_allocs(), (512 * 4096 / SUB_ALLOC) as u32);
    assert_eq!(nv.send_sections(), 256 * 4096 / SEND_SECTION);
    assert!(nv.link_up);
    clean(&mut nv);
}

#[test]
fn version_falls_back_to_what_the_host_takes() {
    let mut m = Model::new();
    m.versions = vec![0x0003_0002, 2];
    let mut nv = open_with(m);
    assert_eq!(nv.nvsp_version, 0x0003_0002);
    assert_eq!(
        nv.t.inits_seen,
        vec![
            0x0006_0001,
            0x0006_0000,
            0x0005_0000,
            0x0004_0000,
            0x0003_0002
        ]
    );
    assert_eq!(nv.ndis_version, (6, 1));
    clean(&mut nv);
}

#[test]
fn netvsp1_skips_ndis_config() {
    let mut m = Model::new();
    m.versions = vec![2];
    let mut nv = open_with(m);
    assert_eq!(nv.nvsp_version, 2);
    assert_eq!(nv.t.ndis_config, None);
    clean(&mut nv);
}

#[test]
fn rndis_init_reads_mac_and_sets_filter() {
    let mut m = Model::new();
    m.mac = [0x00, 0x0d, 0x3a, 0x11, 0x22, 0x33];
    let mut nv = open_with(m);
    assert_eq!(nv.mac, [0x00, 0x0d, 0x3a, 0x11, 0x22, 0x33]);
    assert_eq!(nv.t.filter, Some(0x1 | 0x2 | 0x8));
    assert_eq!(nv.stats.rx_completions, 3);
    clean(&mut nv);
}

/// An ARP request from the guest for an address nobody answers: a frame the fabric accepts.
fn guest_arp(nv: &Netvsc<Model>, i: u8) -> Vec<u8> {
    let mut a = arp_request_for([10, 9, 9, i]);
    a[6..12].copy_from_slice(&nv.mac);
    a[22..28].copy_from_slice(&nv.mac);
    a
}

#[test]
fn frames_round_trip_and_sections_recycle() {
    let mut nv = open();
    let sections = nv.send_sections();
    // Far more sends than sections: each must be completed and its section reused.
    for i in 0..(sections * 3) {
        let a = guest_arp(&nv, i as u8);
        nv.send_frame(&a).unwrap();
        drain(&mut nv);
        assert_eq!(nv.t.guest_frames.last(), Some(&a));
    }
    assert_eq!(nv.stats.tx_frames as usize, sections * 3);
    assert_eq!(nv.t.guest_frames.len(), sections * 3);
    clean(&mut nv);
}

#[test]
fn multi_range_packet_delivers_each_frame_in_order() {
    let mut nv = open();
    let frames: Vec<Vec<u8>> = (0..5u8)
        .map(|i| {
            let mut f = noise_frame(nv.mac);
            f.resize(60 + usize::from(i) * 100, i);
            f
        })
        .collect();
    assert!(nv.t.deliver_frames(&frames));
    drain(&mut nv);
    let mut buf = [0u8; 1518];
    for f in &frames {
        let n = nv.recv_frame(&mut buf).unwrap().unwrap();
        assert_eq!(&buf[..n], &f[..]);
    }
    assert_eq!(nv.recv_frame(&mut buf).unwrap(), None);
    clean(&mut nv);
}

#[test]
fn receive_slots_are_returned_under_load() {
    let mut nv = open();
    let mut buf = [0u8; 1518];
    let slots = nv.t.slot_count();
    for _ in 0..(slots * 2 / 4) {
        let fr: Vec<Vec<u8>> = (0..4).map(|_| noise_frame(nv.mac)).collect();
        assert!(nv.t.deliver_frames(&fr));
        drain(&mut nv);
        while nv.recv_frame(&mut buf).unwrap().is_some() {}
    }
    assert!(nv.t.peak_slots <= 4);
    clean(&mut nv);
}

#[test]
fn link_status_and_keepalive() {
    let mut nv = open();
    nv.t.indicate_status(0x4001_000c);
    drain(&mut nv);
    assert!(!nv.link_up);
    assert_eq!(nv.send_frame(&arp_request_for(GW_IP)), Err(Error::LinkDown));
    nv.t.indicate_status(0x4001_000b);
    drain(&mut nv);
    assert!(nv.link_up);
    assert_eq!(nv.stats.link_changes, 2);
    nv.t.keepalive(77);
    drain(&mut nv);
    assert_eq!(nv.t.keepalive_cmplts, 1);
    clean(&mut nv);
}

#[test]
fn dhcp_lease_from_fabric() {
    let mut nv = open();
    let lease = Stack::new(&mut nv).dhcp(0x1234).unwrap();
    assert_eq!(lease.ip, LEASE_IP);
    assert_eq!(lease.prefix(), 24);
    assert_eq!(lease.router, GW_IP);
    assert_eq!(lease.server, DHCP_SERVER);
    assert_eq!(lease.lease_secs, 3600);
    assert_eq!(lease.dns, Some(DHCP_SERVER));
    assert_eq!((nv.t.fabric.discovers, nv.t.fabric.requests), (1, 1));
    clean(&mut nv);
}

#[test]
fn dhcp_retries_after_lost_discover() {
    let mut nv = open();
    nv.t.faults.drop_first_discover = true;
    let mut s = Stack::new(&mut nv);
    s.wait_polls = 50;
    let lease = s.dhcp(9).unwrap();
    assert_eq!(lease.ip, LEASE_IP);
    assert_eq!(nv.t.fabric.discovers, 2);
    clean(&mut nv);
}

#[test]
fn tcp_handshake_completes_and_releases_peer() {
    let mut nv = open();
    let mut s = Stack::new(&mut nv);
    s.dhcp(1).unwrap();
    let via = s.arp_resolve(GW_IP).unwrap();
    assert_eq!(via, GW_MAC);
    let peer = s
        .tcp_handshake(via, ENDPOINT, ENDPOINT_PORT, 40000, 0x55)
        .unwrap();
    assert_eq!(peer, ENDPOINT_ISS);
    assert!(nv.t.fabric.handshake_acked);
    assert!(nv.t.fabric.rst_after_ack);
    clean(&mut nv);
}

#[test]
fn answers_arp_for_leased_address_while_waiting() {
    let mut nv = open();
    let mut s = Stack::new(&mut nv);
    s.dhcp(1).unwrap();
    s.link.t.deliver_frames(&[arp_request_for(LEASE_IP)]);
    s.arp_resolve(GW_IP).unwrap();
    assert_eq!(s.stats.arp_replies_sent, 1);
    assert_eq!(
        nv.t.fabric.arp_replies, 1,
        "no valid ARP reply reached the fabric"
    );
    clean(&mut nv);
}

#[test]
fn probe_transcript_matches_vector() {
    let mut nv = open();
    let mut out = String::new();
    stack::probe(&mut nv, target(), &mut out).unwrap();
    let want = include_str!("../vectors/model-transcript.expected");
    assert_eq!(out, want);
    clean(&mut nv);
}

// ---- negative: malformed host input --------------------------------------------------

#[test]
fn malformed_rndis_data_offset_past_end_is_dropped() {
    malformed_then_good(packet_with(&[(8, 4000)], 60), Drop::BadDataBounds);
}

#[test]
fn malformed_rndis_data_length_past_end_is_dropped() {
    malformed_then_good(packet_with(&[(12, 1400)], 60), Drop::BadDataBounds);
}

#[test]
fn malformed_rndis_data_inside_header_is_dropped() {
    malformed_then_good(packet_with(&[(8, 4)], 60), Drop::BadDataBounds);
}

#[test]
fn malformed_rndis_msg_len_past_range_is_dropped() {
    malformed_then_good(packet_with(&[(4, 1700)], 60), Drop::BadLength);
}

#[test]
fn malformed_rndis_oversized_frame_is_dropped() {
    // A consistent message whose frame is longer than MAX_FRAME.
    malformed_then_good(Model::packet_msg(&vec![0xab; 1600]), Drop::BadFrameLength);
}

#[test]
fn malformed_rndis_unknown_type_and_truncated_are_dropped() {
    malformed_then_good(packet_with(&[(0, 0x99)], 60), Drop::UnknownType(0x99));
    malformed_then_good(vec![1, 0, 0, 0], Drop::Truncated);
}

#[test]
fn xfer_range_outside_receive_buffer_is_dropped() {
    let mut nv = open();
    let len = nv.t.recv_len() as u32;
    let mut head = vec![0xfe, 0xca, 0, 0, 2, 0, 0, 0];
    for (n, off) in [(100u32, len - 50), (0xffff_fff0, 16)] {
        head.extend_from_slice(&n.to_le_bytes());
        head.extend_from_slice(&off.to_le_bytes());
    }
    nv.t.deliver_raw_xfer(head, 107);
    drain(&mut nv);
    assert_eq!(nv.stats.rndis_dropped, 2);
    assert_eq!(nv.stats.last_drop, Some(Drop::OutsideBuffer));
    assert_eq!(nv.stats.rx_completions, 4, "bad packet not completed");
    clean(&mut nv);
}

#[test]
fn xfer_wrong_pageset_or_message_is_dropped_and_completed() {
    let mut nv = open();
    nv.t.deliver_raw_xfer(
        vec![0x01, 0x00, 0, 0, 1, 0, 0, 0, 60, 0, 0, 0, 0, 0, 0, 0],
        107,
    );
    nv.t.deliver_raw_xfer(
        vec![0xfe, 0xca, 0, 0, 1, 0, 0, 0, 60, 0, 0, 0, 0, 0, 0, 0],
        101,
    );
    nv.t.deliver_raw_xfer(vec![0xfe, 0xca, 0, 0, 9, 0, 0, 0], 107);
    drain(&mut nv);
    assert_eq!(nv.stats.xfer_dropped, 3);
    assert_eq!(nv.stats.rx_frames, 0);
    assert_eq!(nv.stats.rx_completions, 3 + 3);
    clean(&mut nv);
}

#[test]
fn stray_send_completions_are_counted_not_trusted() {
    let mut nv = open();
    nv.t.faults.stray_completions = 3;
    let a = guest_arp(&nv, 9);
    nv.send_frame(&a).unwrap();
    drain(&mut nv);
    assert_eq!(nv.stats.stray_completions, 3);
    clean(&mut nv);
}

#[test]
fn rxq_overflow_is_counted_and_completed() {
    let mut nv = open();
    let frames: Vec<Vec<u8>> = (0..20).map(|_| noise_frame(nv.mac)).collect();
    assert!(nv.t.deliver_frames(&frames));
    drain(&mut nv);
    assert_eq!(nv.queued(), 16);
    assert_eq!(nv.stats.rxq_overflow, 4);
    clean(&mut nv);
}

// ---- negative: host refusals ---------------------------------------------------------

#[test]
fn host_rejecting_every_version_fails_open() {
    let mut m = Model::new();
    m.versions = vec![];
    let e = Netvsc::open(m, Config::default()).err().unwrap();
    assert_eq!(e, Error::VersionRejected);
    assert_eq!(e.code(), "version_rejected");
}

#[test]
fn rndis_init_failure_fails_open() {
    let mut m = Model::new();
    m.faults.rndis_init_status = 0xc000_0001;
    let e = Netvsc::open(m, Config::default()).err().unwrap();
    assert!(
        matches!(
            e,
            Error::RndisStatus {
                status: 0xc000_0001,
                ..
            }
        ),
        "{e:?}"
    );
}

#[test]
fn foreign_dhcp_offer_is_ignored() {
    let mut nv = open();
    nv.t.faults.foreign_offer_first = true;
    let mut s = Stack::new(&mut nv);
    let lease = s.dhcp(5).unwrap();
    assert_eq!(lease.ip, LEASE_IP, "took another client's offer");
    assert_eq!(s.stats.foreign_dhcp, 1);
    clean(&mut nv);
}

#[test]
fn bad_ip_checksum_offer_is_ignored() {
    let mut nv = open();
    nv.t.faults.bad_ip_checksum_first_offer = true;
    let mut s = Stack::new(&mut nv);
    let lease = s.dhcp(5).unwrap();
    assert_eq!(lease.ip, LEASE_IP);
    assert!(s.stats.ignored >= 1);
    assert_eq!(nv.t.fabric.discovers, 1);
    clean(&mut nv);
}

#[test]
fn wrong_ack_synack_is_not_a_handshake() {
    let mut nv = open();
    nv.t.faults.wrong_ack_only = true;
    let mut s = Stack::new(&mut nv);
    s.wait_polls = 50;
    s.dhcp(1).unwrap();
    let r = s.tcp_handshake(GW_MAC, ENDPOINT, ENDPOINT_PORT, 40000, 0x55);
    assert_eq!(r, Err(Error::Timeout("tcp handshake")));
    assert_eq!(s.stats.bad_synack, 4);
    assert!(!nv.t.fabric.handshake_acked);
    clean(&mut nv);
}

#[test]
fn wrong_ack_then_right_synack_completes() {
    let mut nv = open();
    nv.t.faults.wrong_ack_first = true;
    let mut s = Stack::new(&mut nv);
    s.dhcp(1).unwrap();
    let peer = s
        .tcp_handshake(GW_MAC, ENDPOINT, ENDPOINT_PORT, 40000, 0x55)
        .unwrap();
    assert_eq!(peer, ENDPOINT_ISS);
    assert_eq!(s.stats.bad_synack, 1);
    assert!(nv.t.fabric.handshake_acked);
    clean(&mut nv);
}

#[test]
fn refused_connection_reports_tcp_refused() {
    let mut nv = open();
    nv.t.faults.refuse = true;
    let mut out = String::new();
    let e = stack::probe(&mut nv, target(), &mut out).unwrap_err();
    assert_eq!(e, Error::Refused);
    assert!(
        out.ends_with("T0 UNSUPPORTED netvsc tcp_refused\n"),
        "{out}"
    );
    clean(&mut nv);
}

#[test]
fn unimplemented_entry_points_are_unsupported() {
    let mut nv = open();
    let codes = [
        nv.open_subchannels(4).unwrap_err().code(),
        nv.set_offloads(true, true).unwrap_err().code(),
        nv.set_mtu(9000).unwrap_err().code(),
    ];
    assert_eq!(
        codes,
        ["netvsc_subchannels", "netvsc_offloads", "netvsc_set_mtu"]
    );
    assert_eq!(nv.close().unwrap_err().code(), "netvsc_close");
    for c in codes {
        assert!(
            c.len() <= 32
                && c.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        );
    }
}

#[test]
fn bad_config_is_rejected() {
    let cfg = Config {
        mtu: 9000,
        ..Config::default()
    };
    assert!(matches!(
        Netvsc::open(Model::new(), cfg),
        Err(Error::BadArgument(_))
    ));
}

// ---- adapter: transfer-page header peek over a real AZ05 ring -------------------------

/// A ring over model memory (leaked: it must outlive the ring).
fn ring(pages: usize) -> tirol_vmbus::ring::Ring {
    let m = Box::leak(Box::new(Model::new()));
    tirol_vmbus::ring::Ring::new(m.alloc(pages).unwrap())
}

#[test]
fn peek_head_reads_xfer_header_that_ring_recv_drops() {
    let rg = ring(3);
    let head = [0xfe, 0xca, 0, 0, 1, 0, 0, 0, 60, 0, 0, 0, 0x40, 0, 0, 0];
    let mut payload = [0u8; 40];
    payload[0] = 107;
    rg.send_with_header(7, 0, 9, &head, &payload).unwrap();
    let mut out = [0u8; 64];
    assert_eq!(peek_head(&rg, &mut out), 16);
    assert_eq!(&out[..16], &head);
    // AZ05's ring recv (used by Vmbus::recv) returns only what follows the header: this is
    // the minimal failing example for the AZ05 follow-up.
    let mut buf = [0u8; 128];
    let p = rg.recv(&mut buf).unwrap().unwrap();
    assert_eq!(p.kind, 7);
    assert_eq!(
        buf[0], 107,
        "ring recv starts at the in-band data, header gone"
    );
    assert_eq!(peek_head(&rg, &mut out), 0, "empty ring");
}

#[test]
fn peek_head_ignores_other_packets_and_bad_indices() {
    let rg = ring(3);
    rg.send(6, 0, 1, &[1, 2, 3]).unwrap();
    let mut out = [0u8; 64];
    assert_eq!(peek_head(&rg, &mut out), 0);
    // Corrupt read index (not 8-aligned): nothing is read.
    rg.region().write_u32(RING_READ_INDEX, 3);
    assert_eq!(peek_head(&rg, &mut out), 0);
    // Header larger than the caller's buffer.
    let rg2 = ring(3);
    rg2.send_with_header(7, 0, 1, &[0; 64], &[0; 8]).unwrap();
    assert_eq!(peek_head(&rg2, &mut out[..32]), 0);
}
