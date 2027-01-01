//! AZ05 host tests: the driver against the independent host model in `model/`.
//! Each test ends with `model.violations` empty: the model found nothing wrong in what the
//! guest did on the wire.

mod model;

use model::{parse_guid, vector_offers, GpaPacket, Model};
use tirol_vmbus::ring::RingError;
use tirol_vmbus::{fmt_guid, Channel, Class, Discovery, Error, Vmbus};

const DISC: Discovery = Discovery { vmbus_intid: 18 };

fn connect(m: Model) -> Vmbus<Model> {
    Vmbus::connect(m, &DISC).expect("connect")
}

fn ready() -> Vmbus<Model> {
    let mut bus = connect(Model::azure());
    bus.request_offers().expect("offers");
    bus
}

fn open(bus: &mut Vmbus<Model>, class: Class) -> Channel {
    let o = bus.find(class).expect("offer");
    bus.open(&o, 2, 2).expect("open")
}

fn clean(bus: &Vmbus<Model>) {
    assert!(
        bus.p.violations.is_empty(),
        "model saw: {:?}",
        bus.p.violations
    );
}

/// What a guest run prints per offer.
fn offer_lines(bus: &Vmbus<Model>) -> Vec<String> {
    bus.offers()
        .map(|o| {
            let mut s = format!("VMBUS offer {} ", o.class.name());
            fmt_guid(&o.if_instance, &mut s).unwrap();
            s + &format!(" relid={} conn={}", o.child_relid, o.connection_id)
        })
        .collect()
}

#[test]
fn positive_initiate_contact_and_offers() {
    let bus = ready();
    assert_eq!(bus.version, 0x5_0003, "newest version first");
    assert_eq!(bus.p.version(), Some(0x5_0003));
    assert!(bus.offers_complete());
    let lines = offer_lines(&bus);
    for l in &lines {
        println!("{l}");
    }
    let want: Vec<String> = vector_offers()
        .iter()
        .map(|(class, o)| {
            let mut s = format!("VMBUS offer {class} ");
            fmt_guid(&o.instance, &mut s).unwrap();
            s + &format!(" relid={} conn={}", o.relid, o.conn)
        })
        .collect();
    assert_eq!(lines, want);
    let s = bus.find(Class::Storage).unwrap();
    let n = bus.find(Class::Network).unwrap();
    assert_eq!(
        s.if_type,
        parse_guid("ba6163d9-04a1-4d29-b605-72e2ffb1dc7f")
    );
    assert_eq!(
        n.if_type,
        parse_guid("f8615163-df3e-46c5-913f-f2d2f965ed0e")
    );
    assert!(s.monitor_allocated && s.dedicated_interrupt);
    assert_eq!(bus.stats.rejected, 0);
    clean(&bus);
}

#[test]
fn synic_setup_order_and_values() {
    let bus = ready();
    let w = &bus.p.reg_writes;
    assert_eq!(w[0].0, 0x0009_0002, "guest OS id first");
    assert_ne!(w[0].1, 0);
    let simp = w.iter().find(|r| r.0 == 0x000a_0013).unwrap().1;
    assert_eq!(simp & 1, 1);
    assert_eq!(simp & 0xfff & !1, 0);
    let sint2 = w.iter().find(|r| r.0 == 0x000a_0002).unwrap().1;
    assert_eq!(sint2 & 0xff, 18, "vector from discovery");
    assert_eq!(sint2 & (1 << 16), 0, "unmasked");
    let sc = w.iter().position(|r| r.0 == 0x000a_0010).unwrap();
    assert!(
        sc > w.iter().position(|r| r.0 == 0x000a_0002).unwrap(),
        "SCONTROL last"
    );
    clean(&bus);
}

#[test]
fn version_fallback() {
    let mut m = Model::azure();
    m.knobs.versions = vec![0x5_0000];
    let bus = connect(m);
    assert_eq!(bus.version, 0x5_0000);
    assert_eq!(bus.p.posted, vec![14, 14, 14, 14]);
    clean(&bus);
}

#[test]
fn negative_version_rejected() {
    let mut m = Model::azure();
    m.knobs.versions = vec![0x4_0000];
    assert_eq!(Vmbus::connect(m, &DISC).err(), Some(Error::VersionRejected));
}

#[test]
fn msg_conn_id_from_host_is_used() {
    let mut m = Model::azure();
    m.knobs.msg_conn_id = 0x17;
    let mut bus = connect(m);
    assert_eq!(bus.msg_conn_id, 0x17);
    bus.request_offers().unwrap();
    let mut ch = open(&mut bus, Class::Storage);
    bus.send(&mut ch, 1, b"x", true).unwrap();
    clean(&bus);
}

#[test]
fn negative_not_hyperv_touches_nothing() {
    let mut m = Model::azure();
    m.knobs.uid = [0x1234, 0, 0, 0];
    let e = Vmbus::connect(m, &DISC).err();
    assert_eq!(e, Some(Error::NotHyperV));
}

#[test]
fn post_message_retries_when_host_busy() {
    let mut m = Model::azure();
    m.knobs.busy_posts = 3;
    let mut bus = connect(m);
    bus.request_offers().unwrap();
    assert!(bus.find(Class::Network).is_some());
    clean(&bus);
}

#[test]
fn gpadl_spanning_body_messages() {
    let mut bus = ready();
    let o = bus.find(Class::Network).unwrap();
    // 41 + 41 pages: one header (26 pfns) and two body messages.
    let mut ch = bus.open(&o, 40, 40).unwrap();
    assert_eq!(bus.p.posted.iter().filter(|t| **t == 9).count(), 2);
    bus.send(&mut ch, 7, b"big ring", true).unwrap();
    let mut buf = [0u8; 64];
    let p = bus.recv(&mut ch, &mut buf).unwrap().unwrap();
    assert_eq!(p.trans_id, 7);
    clean(&bus);
}

#[test]
fn channel_echo_on_storage_and_network() {
    let mut bus = ready();
    let mut s = open(&mut bus, Class::Storage);
    let mut n = open(&mut bus, Class::Network);
    bus.send(&mut s, 0x51, b"storage hello", true).unwrap();
    bus.send(&mut n, 0x52, b"network hello", true).unwrap();
    let mut buf = [0u8; 64];
    let p = bus.recv(&mut s, &mut buf).unwrap().unwrap();
    assert_eq!((p.kind, p.trans_id, p.len), (11, 0x51, 16));
    assert_eq!(&buf[..13], b"storage hello");
    let p = bus.recv(&mut n, &mut buf).unwrap().unwrap();
    assert_eq!((p.kind, p.trans_id), (11, 0x52));
    assert_eq!(&buf[..13], b"network hello");
    assert_eq!(bus.recv(&mut s, &mut buf).unwrap(), None);
    clean(&bus);
}

#[test]
fn gpa_direct_packets_reach_the_host() {
    let mut bus = ready();
    let mut s = open(&mut bus, Class::Storage);
    // 8 KiB starting 0x200 into the first page spans three pages.
    bus.send_gpa_direct(
        &mut s,
        0x61,
        0x200,
        0x2000,
        &[0x1000, 0x1001, 0x2f00],
        b"srb",
    )
    .unwrap();
    // One page exactly, at offset 0.
    bus.send_gpa_direct(&mut s, 0x62, 0, 4096, &[0x77], b"read one page")
        .unwrap();
    assert_eq!(
        bus.p.gpa,
        vec![
            GpaPacket {
                trans_id: 0x61,
                flags: 1,
                byte_offset: 0x200,
                byte_count: 0x2000,
                pfns: vec![0x1000, 0x1001, 0x2f00],
                payload: b"srb\0\0\0\0\0".to_vec(),
            },
            GpaPacket {
                trans_id: 0x62,
                flags: 1,
                byte_offset: 0,
                byte_count: 4096,
                pfns: vec![0x77],
                payload: b"read one page\0\0\0".to_vec(),
            },
        ]
    );
    // The host completes both; the channel keeps working for in-band packets after them.
    let mut buf = [0u8; 64];
    let p = bus.recv(&mut s, &mut buf).unwrap().unwrap();
    assert_eq!((p.kind, p.trans_id), (11, 0x61));
    let p = bus.recv(&mut s, &mut buf).unwrap().unwrap();
    assert_eq!((p.kind, p.trans_id), (11, 0x62));
    bus.send(&mut s, 0x63, b"after", true).unwrap();
    assert_eq!(bus.recv(&mut s, &mut buf).unwrap().unwrap().trans_id, 0x63);
    clean(&bus);
}

#[test]
fn gpa_direct_wraps_the_ring() {
    let mut bus = ready();
    let o = bus.find(Class::Storage).unwrap();
    let mut ch = bus.open(&o, 1, 1).unwrap();
    let mut buf = [0u8; 512];
    for i in 0..300u64 {
        let n = 1 + (i as usize % 32);
        let pfns: Vec<u64> = (0..n as u64).map(|k| 0x4000 + i * 64 + k).collect();
        let count = (n * 4096 - 0x10) as u32;
        let msg = vec![i as u8; 1 + (i as usize * 13) % 120];
        bus.send_gpa_direct(&mut ch, i, 0x10, count, &pfns, &msg)
            .unwrap();
        let p = bus.recv(&mut ch, &mut buf).unwrap().unwrap();
        assert_eq!(p.trans_id, i);
        let got = bus.p.gpa.last().unwrap();
        assert_eq!((got.byte_count, &got.pfns), (count, &pfns));
        assert_eq!(&got.payload[..msg.len()], &msg[..]);
    }
    assert_eq!(bus.p.gpa.len(), 300);
    clean(&bus);
}

/// Negative control: a page count that does not match the range is refused before the ring
/// is touched, and the channel stays usable.
#[test]
fn negative_gpa_direct_wrong_pfn_count() {
    let mut bus = ready();
    let mut s = open(&mut bus, Class::Storage);
    let before = s.out.region().read_u32(0);
    let bad: [(u32, u32, &[u64]); 4] = [
        (0, 4096, &[1, 2]),       // one page of data, two pfns
        (0x200, 0x2000, &[1, 2]), // spans three pages, two pfns
        (0xff0, 0x20, &[1]),      // crosses a page boundary, one pfn
        (0, 8192, &[]),           // no pfns at all
    ];
    for (off, count, pfns) in bad {
        assert_eq!(
            bus.send_gpa_direct(&mut s, 0x70, off, count, pfns, b"x"),
            Err(Error::BadArgument("pfn count")),
            "offset {off:#x} count {count:#x} pfns {}",
            pfns.len()
        );
    }
    assert_eq!(
        bus.send_gpa_direct(&mut s, 0x71, 4096, 1, &[1], b"x"),
        Err(Error::BadArgument("gpa range"))
    );
    assert_eq!(
        bus.send_gpa_direct(&mut s, 0x72, 0, 0, &[1], b"x"),
        Err(Error::BadArgument("gpa range"))
    );
    let too_many = [0u64; 33];
    assert_eq!(
        bus.send_gpa_direct(&mut s, 0x73, 0, 33 * 4096, &too_many, b"x"),
        Err(Error::BadArgument("pfn count"))
    );
    assert_eq!(s.out.region().read_u32(0), before);
    assert!(bus.p.gpa.is_empty());
    bus.send_gpa_direct(&mut s, 0x74, 0xff0, 0x20, &[5, 6], b"ok")
        .unwrap();
    assert_eq!(bus.p.gpa.len(), 1);
    clean(&bus);
}

#[test]
fn ring_wraps_many_times() {
    let mut bus = ready();
    let o = bus.find(Class::Storage).unwrap();
    let mut ch = bus.open(&o, 1, 1).unwrap();
    let mut buf = [0u8; 512];
    for i in 0..500u64 {
        let msg = vec![(i % 251) as u8; 1 + (i as usize * 37) % 300];
        bus.send(&mut ch, i, &msg, true).unwrap();
        let p = bus.recv(&mut ch, &mut buf).unwrap().unwrap();
        assert_eq!(p.trans_id, i);
        assert_eq!(&buf[..msg.len()], &msg[..]);
    }
    assert_eq!(bus.p.echoed, 500);
    clean(&bus);
}

#[test]
fn ring_full_is_reported_not_overwritten() {
    let mut bus = ready();
    let o = bus.find(Class::Storage).unwrap();
    let mut ch = bus.open(&o, 1, 1).unwrap();
    bus.p.knobs.echo = false;
    // Host stops consuming: fill the guest-to-host ring without signalling consumption.
    let mut sent = 0;
    let err = loop {
        // Masking interrupts stops the model consuming; the ring must fill.
        ch.out.region().write_u32(8, 1);
        match bus.send(&mut ch, sent, &[0u8; 200], false) {
            Ok(()) => sent += 1,
            Err(e) => break e,
        }
    };
    assert_eq!(err, Error::RingFull);
    assert_eq!(sent, 4096 / (16 + 200 + 8));
    clean(&bus);
}

#[test]
fn buffer_too_small_leaves_packet() {
    let mut bus = ready();
    let mut ch = open(&mut bus, Class::Network);
    bus.send(&mut ch, 9, &[1u8; 100], true).unwrap();
    let mut small = [0u8; 8];
    assert_eq!(
        bus.recv(&mut ch, &mut small),
        Err(Error::BufferTooSmall(104))
    );
    let mut buf = [0u8; 128];
    assert_eq!(bus.recv(&mut ch, &mut buf).unwrap().unwrap().trans_id, 9);
    clean(&bus);
}

/// Negative control: a corrupted write index on one channel is rejected; nothing is
/// written to that channel's rings and the other channel keeps working.
fn corrupt_write_index(value: fn(u32) -> u32) {
    let mut bus = ready();
    let mut s = open(&mut bus, Class::Storage);
    let mut n = open(&mut bus, Class::Network);
    assert!(bus.p.host_send(s.relid, 6, 100, b"to storage"));
    assert!(bus.p.host_send(n.relid, 6, 200, b"to network"));
    let bad = value(s.inb.data_size());
    bus.p.corrupt_inbound_write_index(s.relid, bad);
    let before_s = bus.p.snapshot(s.relid);
    let before_n_idx = bus.p.inbound_indices(n.relid);

    let mut buf = [0u8; 64];
    let e = bus.recv(&mut s, &mut buf);
    assert_eq!(e, Err(Error::Ring(RingError::BadWriteIndex(bad))));
    assert_eq!(
        bus.p.snapshot(s.relid),
        before_s,
        "rejected ring not written"
    );
    assert_eq!(bus.p.inbound_indices(s.relid), (bad, 0));
    // Broken stays broken, for both directions, and still writes nothing.
    assert!(matches!(
        bus.recv(&mut s, &mut buf),
        Err(Error::ChannelBroken(_))
    ));
    assert!(matches!(
        bus.send(&mut s, 1, b"x", true),
        Err(Error::ChannelBroken(_))
    ));
    assert_eq!(bus.p.snapshot(s.relid), before_s);

    // The other channel is untouched and fully working.
    assert_eq!(bus.p.inbound_indices(n.relid), before_n_idx);
    let p = bus.recv(&mut n, &mut buf).unwrap().unwrap();
    assert_eq!((p.trans_id, &buf[..10]), (200, &b"to network"[..]));
    bus.send(&mut n, 201, b"still fine", true).unwrap();
    let p = bus.recv(&mut n, &mut buf).unwrap().unwrap();
    assert_eq!(p.trans_id, 201);
    assert_eq!(bus.stats.rejected, 1);
    // The broken channel can be closed and its GPADL torn down.
    bus.close(s).unwrap();
    assert!(bus.p.is_open(n.relid));
    clean(&bus);
}

#[test]
fn negative_write_index_past_end() {
    corrupt_write_index(|size| size + 64);
}

#[test]
fn negative_write_index_unaligned() {
    corrupt_write_index(|_| 44 + 3);
}

#[test]
fn negative_bad_descriptor_rejected() {
    let mut bus = ready();
    let mut s = open(&mut bus, Class::Storage);
    let mut n = open(&mut bus, Class::Network);
    // len8 claims 4 KiB but only 32 bytes are published.
    let mut d = [0u8; 32];
    d[0] = 6;
    d[2] = 2;
    d[4..6].copy_from_slice(&512u16.to_le_bytes());
    bus.p.host_send_raw(s.relid, &d, 32);
    let mut buf = [0u8; 64];
    assert!(matches!(
        bus.recv(&mut s, &mut buf),
        Err(Error::Ring(RingError::BadDescriptor { .. }))
    ));
    assert_eq!(bus.p.inbound_indices(s.relid).1, 0);
    bus.send(&mut n, 3, b"ok", true).unwrap();
    assert_eq!(bus.recv(&mut n, &mut buf).unwrap().unwrap().trans_id, 3);
    clean(&bus);
}

#[test]
fn negative_unknown_packet_type_rejected() {
    let mut bus = ready();
    let mut s = open(&mut bus, Class::Storage);
    assert!(bus.p.host_send(s.relid, 0x7777, 5, b"??"));
    let mut buf = [0u8; 64];
    assert_eq!(
        bus.recv(&mut s, &mut buf),
        Err(Error::Ring(RingError::BadPacketType(0x7777)))
    );
    clean(&bus);
}

/// Negative control: a SynIC message of unknown type arriving mid-enumeration is rejected,
/// counted, and the enumeration completes with the same offers.
#[test]
fn negative_unknown_hv_message_type() {
    let mut bus = connect(Model::azure());
    bus.p.inject(0x8000_0010, &[0xee; 24]);
    bus.request_offers().unwrap();
    assert_eq!(bus.stats.rejected, 1);
    assert_eq!(
        bus.stats.last_reject,
        Some(Error::UnknownHvMessage(0x8000_0010))
    );
    assert_eq!(bus.offers().count(), 6);
    assert!(
        bus.p.eoms >= 1,
        "slot released with EOM while more messages were queued"
    );
    clean(&bus);
}

/// Negative control: an unknown VMBus channel message type while channels are open is
/// rejected and changes neither the offer table nor the open channels.
#[test]
fn negative_unknown_channel_message_type() {
    let mut bus = ready();
    let mut s = open(&mut bus, Class::Storage);
    let mut n = open(&mut bus, Class::Network);
    let offers_before: Vec<_> = bus.offers().copied().collect();
    let s_snap = bus.p.snapshot(s.relid);
    let mut bogus = [0u8; 196];
    bogus[0] = 99;
    bogus[184] = 14; // looks like storage's relid
    bus.p.inject(1, &bogus);
    assert_eq!(bus.poll().err(), Some(Error::UnknownChannelMessage(99)));
    assert_eq!(bus.stats.rejected, 1);
    assert_eq!(bus.offers().copied().collect::<Vec<_>>(), offers_before);
    assert_eq!(bus.p.snapshot(s.relid), s_snap);
    let mut buf = [0u8; 64];
    bus.send(&mut s, 11, b"s", true).unwrap();
    bus.send(&mut n, 12, b"n", true).unwrap();
    assert_eq!(bus.recv(&mut s, &mut buf).unwrap().unwrap().trans_id, 11);
    assert_eq!(bus.recv(&mut n, &mut buf).unwrap().unwrap().trans_id, 12);
    clean(&bus);
}

#[test]
fn negative_short_offer_rejected() {
    let mut bus = connect(Model::azure());
    let mut short = [0u8; 100];
    short[0] = 1;
    bus.p.inject(1, &short);
    bus.request_offers().unwrap();
    assert_eq!(bus.stats.last_reject, Some(Error::BadMessage("short body")));
    assert_eq!(bus.offers().count(), 6);
    clean(&bus);
}

#[test]
fn unimplemented_message_is_unsupported() {
    let mut bus = ready();
    let mut m = [0u8; 16];
    m[0] = 23; // a later protocol message this ticket does not implement
    bus.p.inject(1, &m);
    let e = bus.poll().err().unwrap();
    assert_eq!(e, Error::Unsupported("chmsg"));
    assert_eq!(e.code(), "chmsg");
    clean(&bus);
}

#[test]
fn rescind_marks_offer_and_blocks_open() {
    let mut bus = ready();
    let mut r = [0u8; 12];
    r[0] = 2;
    r[8] = 15;
    bus.p.inject(1, &r);
    assert!(bus.poll().unwrap().is_some());
    assert!(bus.find(Class::Network).is_none());
    let o = *bus.offers().find(|o| o.child_relid == 15).unwrap();
    assert!(o.rescinded);
    assert_eq!(bus.open(&o, 1, 1).err(), Some(Error::OfferNotFound));
    clean(&bus);
}

#[test]
fn close_tears_down_gpadl() {
    let mut bus = ready();
    let ch = open(&mut bus, Class::Storage);
    let relid = ch.relid;
    assert_eq!(bus.p.gpadl_count(), 1);
    bus.close(ch).unwrap();
    assert!(!bus.p.is_open(relid));
    assert_eq!(bus.p.gpadl_count(), 0);
    // Reopen works.
    let mut ch = open(&mut bus, Class::Storage);
    bus.send(&mut ch, 1, b"again", true).unwrap();
    clean(&bus);
}

#[test]
fn error_codes_fit_t0_format() {
    let all = [
        Error::NotHyperV,
        Error::Hypercall { code: 0, status: 0 },
        Error::NoMemory,
        Error::Timeout(""),
        Error::VersionRejected,
        Error::UnknownHvMessage(0),
        Error::UnknownChannelMessage(0),
        Error::BadMessage(""),
        Error::TooManyOffers,
        Error::OfferNotFound,
        Error::GpadlFailed(0),
        Error::OpenFailed(0),
        Error::Ring(RingError::BadReadIndex(0)),
        Error::ChannelBroken(RingError::BadReadIndex(0)),
        Error::RingFull,
        Error::BufferTooSmall(0),
        Error::BadArgument(""),
        Error::Unsupported("chmsg"),
    ];
    for e in all {
        let c = e.code();
        assert!(!c.is_empty() && c.len() <= 32);
        assert!(
            c.bytes()
                .all(|b| b.is_ascii_digit() || b.is_ascii_lowercase() || b == b'_'),
            "{c}"
        );
    }
}
