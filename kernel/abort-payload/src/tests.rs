extern crate std;
use super::*;
use std::string::String;
use tirol_memory::{FrameAllocator, Granule, Layout, SliceMemory};

const SVC: u64 = 0x56000080;

fn frame(nr: u64) -> TrapFrame {
    let mut f = TrapFrame::default();
    f.w[..7].copy_from_slice(&[
        0x10000000b,
        0x200000006,
        u64::MAX,
        4096,
        0x100000004,
        8192,
        u64::MAX,
    ]);
    f.set_x(16, nr);
    f
}

#[test]
fn register_widths_and_positions() {
    let a = decode(SVC, &frame(520)).unwrap();
    assert_eq!(
        (
            a.target,
            a.namespace,
            a.code,
            a.payload,
            a.size,
            a.reason,
            a.flags
        ),
        (Some(11), 6, u64::MAX, 4096, 4, 8192, u64::MAX)
    );
    let b = decode(SVC, &frame(521)).unwrap();
    assert_eq!(
        (
            b.target,
            b.namespace,
            b.code,
            b.payload,
            b.size,
            b.reason,
            b.flags
        ),
        (None, 11, 0x200000006, u64::MAX, 4096, 0x100000004, 8192)
    );
}

#[test]
fn bounds() {
    for (size, expected) in [(u32::MAX, 2048), (0, 0), (4, 4), (2048, 2048)] {
        let mut a = decode(SVC, &frame(520)).unwrap();
        a.size = size;
        let (mut payload, mut reason) = (0, 0);
        let mut buf = [0; DESCRIPTION_MAX];
        let desc = a
            .description(&mut buf, |addr, dst| {
                if addr < a.reason {
                    assert_eq!(addr, a.payload + payload);
                    payload += dst.len() as u64;
                    assert!(payload <= expected, "payload overread at {payload}");
                } else {
                    assert_eq!(addr, a.reason + reason);
                    reason += dst.len() as u64;
                    dst.fill(b'x');
                }
                Some(())
            })
            .unwrap();
        assert_eq!((payload, reason, desc.len()), (expected, 1024, 1023));
    }
}

#[test]
fn routing() {
    let mut frames = FrameAllocator::<1>::new(Granule::K16, 16384, 16384, &[]).unwrap();
    let space = AddressSpace::<1>::new(
        &mut frames,
        1,
        Layout {
            lo: 16384,
            hi: 65536,
        },
    )
    .unwrap();
    let mem = SliceMemory::new(16384, &mut []).unwrap();
    let mut log = String::new();
    let mut call = |esr, f: &mut TrapFrame| {
        route(
            esr,
            f,
            Context {
                caller: Pid::new(1).unwrap(),
                launch: 3,
                space: &space,
                mem: &mem,
            },
            |p| p.get() == 11,
            &mut log,
        )
    };
    for (esr, nr) in [
        (SVC, 4),
        (SVC, 522),
        (SVC, 0x10209),
        (0, 521),
        (SVC + 1, 520),
    ] {
        let mut f = frame(nr);
        let before = f;
        assert_eq!(call(esr, &mut f), None);
        assert_eq!(f, before);
    }
    for (pid, err) in [(0, 3), (u64::MAX, 3), (42, 3), (11, 78)] {
        let mut f = frame(520);
        f.set_x(0, pid);
        assert_eq!(call(SVC, &mut f), Some(Outcome::Resume));
        assert_eq!((f.carry(), f.x(0), f.x(1)), (true, err, 0));
    }
    assert_eq!(log, "T0 UNSUPPORTED 3 terminate_with_payload_other\n");
}

#[test]
fn description_stops_at_nul_and_discards_faulted_prefix() {
    let mut a = decode(SVC, &frame(520)).unwrap();
    a.size = 0;
    a.reason = u64::MAX - 1;
    let mut buf = [0; DESCRIPTION_MAX];
    let result = a.description(&mut buf, |addr, dst| {
        dst[0] = if addr == u64::MAX { 0 } else { b'a' };
        Some(())
    });
    assert_eq!(result, Some(&b"a"[..]));
    assert!(a
        .description(&mut buf, |_, dst| {
            dst.fill(b'x');
            Some(())
        })
        .is_none());
}
