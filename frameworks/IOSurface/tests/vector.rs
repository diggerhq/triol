//! Pinned transcript of the ticket's positive case and negative control (vectors/v0.json).
//! Regenerate only with TIROL_WRITE_VECTOR=1 and say why in the PR.
mod common;
use common::*;
use tirol_iosurface::abi::*;

fn fnv(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf2_9ce4_8422_2325, |h, &x| {
        (h ^ u64::from(x)).wrapping_mul(0x100_0000_01b3)
    })
}

#[test]
fn transcript_matches_vector() {
    let mut s = sys();
    let (a, b) = (s.task(1), s.task(2));
    let mut log = String::new();
    let mut step = |x: String| log.push_str(&format!("    {x},\n"));
    let k = |r: Result<[u64; 4], u32>| match r {
        Ok(_) => "0x0".to_string(),
        Err(e) => format!("{e:#x}"),
    };

    // Positive: A creates and fills; B gets the surface through a port and reads it.
    for (w, h, f) in [
        (64u64, 64u64, PF_BGRA),
        (100, 10, PF_RGHA),
        (1920, 1080, PF_420V),
    ] {
        let o = s
            .call(a, SEL_CREATE, [w, h, u64::from(f), 0, 0, 0])
            .unwrap();
        let g = |s: &mut Sys, key: u32| {
            s.call(a, SEL_GET, [o[0], u64::from(key), 0, 0, 0, 0])
                .unwrap()[0]
        };
        let planes = g(&mut s, KEY_PLANE_COUNT);
        let mut p = String::new();
        for i in 0..planes.max(1) {
            let sh = (i as u32) << KEY_PLANE_SHIFT;
            p.push_str(&format!(
                "[{}, {}, {}, {:#x}]",
                g(&mut s, KEY_WIDTH | sh),
                g(&mut s, KEY_BYTES_PER_ROW | sh),
                g(&mut s, KEY_PLANE_OFFSET | sh),
                g(&mut s, KEY_PLANE_SIZE | sh)
            ));
        }
        step(format!(
            "{{\"op\": \"create\", \"format\": \"{f:#x}\", \"size\": \"{}x{}\", \"alloc\": \"{:#x}\", \"bpr\": {}, \"planes\": \"{p}\"}}",
            w, h, o[2], o[3]
        ));
        s.call(a, SEL_RELEASE, [o[0], 0, 0, 0, 0, 0]).unwrap();
    }
    let o = s
        .call(a, SEL_CREATE, [64, 64, u64::from(PF_BGRA), 0, 0, 0])
        .unwrap();
    let (id, va, size) = (o[0], o[1], o[2]);
    let seed = s.call(a, SEL_LOCK, [id, 0, 0, 0, 0, 0]).unwrap()[0];
    let data = pattern(size as usize, 0x51_06);
    s.store(a, va, &data);
    let after = s.call(a, SEL_UNLOCK, [id, 0, 0, 0, 0, 0]).unwrap()[0];
    step(format!(
        "{{\"op\": \"A fill\", \"seed_before\": {seed}, \"seed_after\": {after}, \"fnv\": \"{:#x}\"}}",
        fnv(&data)
    ));
    step(format!(
        "{{\"op\": \"B lookup by id (not global)\", \"kr\": \"{}\"}}",
        k(s.call(b, SEL_LOOKUP, [id, 0, 0, 0, 0, 0]))
    ));
    let port = s.call(a, SEL_CREATE_PORT, [id, 0, 0, 0, 0, 0]).unwrap()[0];
    let pb = transfer(&mut s.ipc, a, port as u32, b);
    let o = s
        .call(b, SEL_LOOKUP_PORT, [u64::from(pb), 0, 0, 0, 0, 0])
        .unwrap();
    s.call(b, SEL_LOCK, [id, u64::from(RO), 0, 0, 0, 0])
        .unwrap();
    let got = s.load(b, o[1], size as usize);
    step(format!(
        "{{\"op\": \"B lookup by port\", \"same_id\": {}, \"same_frame\": {}, \"fnv\": \"{:#x}\", \"identical\": {}}}",
        o[0] == id,
        s.w.leaf(1, va).unwrap().0 == s.w.leaf(2, o[1]).unwrap().0,
        fnv(&got),
        got == data
    ));

    // Negative control: A's kernel write while B holds a read-only lock.
    let buf = call!(s.w, allocate, a.map, 0, PAGE, 1).unwrap();
    step(format!(
        "{{\"op\": \"write read-only locked\", \"kr\": \"{}\"}}",
        k(s.call(a, SEL_WRITE, [id, 0, buf, 16, 0, 0]))
    ));
    step(format!(
        "{{\"op\": \"unlock without lock\", \"kr\": \"{}\"}}",
        k(s.call(a, SEL_UNLOCK, [id, u64::from(RO), 0, 0, 0, 0]))
    ));
    step(format!(
        "{{\"op\": \"set_purgeable\", \"kr\": \"{}\"}}",
        k(s.call(a, SEL_SET_PURGEABLE, [id, 0, 0, 0, 0, 0]))
    ));
    s.call(b, SEL_UNLOCK, [id, u64::from(RO), 0, 0, 0, 0])
        .unwrap();
    step(format!(
        "{{\"op\": \"write unlocked\", \"kr\": \"{}\"}}",
        k(s.call(a, SEL_WRITE, [id, 0, buf, 16, 0, 0]))
    ));
    call!(s.w, deallocate, a.map, buf, PAGE).unwrap();
    svi!(s, teardown).unwrap();
    step(format!(
        "{{\"op\": \"teardown\", \"surfaces\": {}, \"entries\": {}, \"objects\": {}}}",
        s.root.live_surfaces(),
        s.w.vm.live_entries(),
        s.w.vm.live_objects()
    ));

    let json = format!(
        "{{\n  \"v\": 0,\n  \"note\": \"Q06 host transcript (tests/vector.rs): layouts, cross-task identical bytes via a surface port, kIOReturnNotPermitted on a read-only-locked surface. Tirol-generated, not a Mac capture. Regenerate only with TIROL_WRITE_VECTOR=1 and say why in the PR.\",\n  \"steps\": [\n{}\n  ]\n}}\n",
        log.trim_end_matches(",\n")
    );
    let path = concat!(std::env!("CARGO_MANIFEST_DIR"), "/vectors/v0.json");
    if std::env::var_os("TIROL_WRITE_VECTOR").is_some() {
        std::fs::write(path, &json).unwrap();
    }
    let want = std::fs::read_to_string(path)
        .expect("vectors/v0.json (run once with TIROL_WRITE_VECTOR=1)");
    assert_eq!(json, want, "transcript differs from vectors/v0.json");
}
