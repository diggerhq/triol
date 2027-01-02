#[path = "../tests/common/hub.rs"]
mod hub;
mod tcp;
use tcp::Action::*;
use tirol_network::Nic;

fn replay(seed: usize) -> Vec<u8> {
    let (hub, mut ports) = hub::new(&[[1; 6], [2; 6]]);
    for id in 0..6 {
        let mut frame = [0; 55];
        frame[12..15].copy_from_slice(&[8, 0, 0x45]);
        frame[23] = if id == 5 { 17 } else { 6 };
        frame[54] = id;
        ports[0].transmit(&frame).unwrap();
    }
    let mut h = hub.borrow_mut();
    let mut held = h.inject_tcp(1, |frame| {
        let id = frame[54] as usize;
        assert!(id < 5);
        match (id + seed) % 5 {
            0 => Drop,
            1 => Delay,
            _ => Pass,
        }
    });
    assert_eq!(h.queues[1].len(), 4, "drop ignored");
    assert_eq!(held.len(), 1);
    assert!(h.swap_tcp(1, || true));
    h.queues[1].append(&mut held);
    drop(h);
    let mut delivered = vec![];
    let mut buf = [0; 55];
    while let Some(n) = ports[1].receive(&mut buf).unwrap() {
        delivered.push(buf[n - 1]);
    }
    delivered
}

#[test]
fn seeded_delivery() {
    for (seed, expected) in [
        (0, [3, 2, 4, 5, 1]),
        (1, [2, 1, 3, 5, 0]),
        (2, [1, 0, 2, 5, 4]),
    ] {
        assert_eq!(replay(seed), expected);
        assert_eq!(replay(seed), expected);
    }
}

#[test]
fn unrelated_frames_bypass_faults() {
    let mut frame = vec![0; 54];
    frame[12..15].copy_from_slice(&[8, 0, 0x45]);
    frame[23] = 6;
    frame[20] = 0x20; // More fragments
    let mut h = hub::Hub::default();
    h.queues.push([frame, vec![0; 12]].into());
    let before = h.queues.clone();
    assert!(h
        .inject_tcp(0, |_| panic!("unexpected decision"))
        .is_empty());
    assert!(!h.swap_tcp(0, || panic!("unexpected draw")));
    assert_eq!(h.queues, before);
}
