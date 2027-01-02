//! Host tests: the ticket's positive case and negative control, lookup rules, ports,
//! locks and seeds, layouts, teardown.
mod common;
use common::*;
use tirol_iosurface::abi::*;
use tirol_iosurface::format::Layout;
use tirol_iosurface::Fail;

#[test]
fn positive_bytes_written_in_one_task_read_identically_in_another() {
    let mut s = sys();
    let (a, b) = (s.task(1), s.task(2));
    let (id, va) = sv!(s, create, a, &spec(64, 64, PF_BGRA, 0)).unwrap();
    let size = s.root.layout(id).unwrap().alloc_size;
    assert_eq!(size, PAGE, "64x64 BGRA = 16 KiB");
    assert_eq!(s.root.lock(a, id, 0), Ok(0));
    let data = pattern(size as usize, 7);
    s.store(a, va, &data);
    assert_eq!(s.root.unlock(a, id, 0), Ok(1), "rw unlock bumps the seed");

    let port = s.root.create_port(&mut s.ipc, a, id).unwrap();
    let pb = transfer(&mut s.ipc, a, port, b);
    let (id_b, vb) = svi!(s, lookup_port, b, pb).unwrap();
    assert_eq!(id_b, id);
    assert_eq!(s.root.lock(b, id, RO), Ok(1));
    assert_eq!(s.load(b, vb, size as usize), data, "identical bytes in B");
    assert_eq!(s.root.unlock(b, id, RO), Ok(1), "ro unlock keeps the seed");

    // Same physical frame behind both mappings.
    let fa = s.w.leaf(1, va).unwrap().0;
    let fb = s.w.leaf(2, vb).unwrap().0;
    assert_eq!(fa, fb);

    // B writes back; A sees it.
    s.store(b, vb + 100, b"from B");
    assert_eq!(s.load(a, va + 100, 6), b"from B");
}

#[test]
fn negative_write_to_read_only_locked_surface_is_not_permitted() {
    let mut s = sys();
    let (a, b) = (s.task(1), s.task(2));
    let (id, va) = sv!(s, create, a, &spec(32, 32, PF_BGRA, CREATE_GLOBAL)).unwrap();
    let vb = sv!(s, lookup, b, id).unwrap();
    let scratch = call!(s.w, allocate, a.map, 0, PAGE, 1).unwrap();
    s.store(a, scratch, b"new bytes");
    s.store(a, va, b"old bytes");

    assert_eq!(s.root.lock(b, id, RO), Ok(0));
    let r = sv!(s, write, a, id, 0, scratch, 9);
    assert_eq!(r, Err(Fail::Io(K_IO_RETURN_NOT_PERMITTED)));
    assert_eq!(r.unwrap_err().ret(), 0xE000_02E2);
    assert_eq!(
        s.load(b, vb, 9),
        b"old bytes",
        "refused write changed nothing"
    );
    // Through the selector table too.
    assert_eq!(
        s.call(a, SEL_WRITE, [u64::from(id), 0, scratch, 9, 0, 0]),
        Err(K_IO_RETURN_NOT_PERMITTED)
    );

    // Unlocked: the same write goes through.
    s.root.unlock(b, id, RO).unwrap();
    sv!(s, write, a, id, 0, scratch, 9).unwrap();
    assert_eq!(s.load(b, vb, 9), b"new bytes");
}

#[test]
fn write_and_read_copy_through_the_kernel() {
    let mut s = sys();
    let a = s.task(1);
    let (id, va) = sv!(s, create, a, &spec(128, 128, PF_RGBA, 0)).unwrap();
    let size = s.root.layout(id).unwrap().alloc_size;
    assert_eq!(size, 4 * PAGE);
    let buf = call!(s.w, allocate, a.map, 0, 2 * PAGE, 1).unwrap();
    let data = pattern(PAGE as usize + 300, 3);
    s.store(a, buf, &data);
    sv!(s, write, a, id, PAGE - 150, buf, data.len() as u64).unwrap();
    assert_eq!(s.load(a, va + PAGE - 150, data.len()), data);
    sv!(s, read, a, id, PAGE - 150, buf + 7, 1000).unwrap();
    assert_eq!(s.load(a, buf + 7, 1000), data[..1000]);
    // Out of range.
    assert_eq!(
        sv!(s, write, a, id, size - 1, buf, 2),
        Err(Fail::Io(K_IO_RETURN_BAD_ARGUMENT))
    );
    assert_eq!(
        sv!(s, read, a, id, u64::MAX, buf, 2),
        Err(Fail::Io(K_IO_RETURN_BAD_ARGUMENT))
    );
    // A read into an unmapped user buffer is a VM error, not a crash.
    assert_eq!(
        sv!(s, read, a, id, 0, 0x10, 4).map_err(Fail::ret),
        Err(K_IO_RETURN_VM_ERROR)
    );
}

#[test]
fn lookup_by_id_needs_global_or_a_handle() {
    let mut s = sys();
    let (a, b) = (s.task(1), s.task(2));
    let (local, va) = sv!(s, create, a, &spec(16, 16, PF_BGRA, 0)).unwrap();
    let (global, _) = sv!(s, create, a, &spec(16, 16, PF_BGRA, CREATE_GLOBAL)).unwrap();
    assert_ne!(local, global);
    assert_eq!(
        sv!(s, lookup, b, local),
        Err(Fail::Io(K_IO_RETURN_NOT_FOUND))
    );
    assert_eq!(sv!(s, lookup, b, 999), Err(Fail::Io(K_IO_RETURN_NOT_FOUND)));
    assert!(sv!(s, lookup, b, global).is_ok());
    // The creator's own lookup reuses its mapping.
    assert_eq!(sv!(s, lookup, a, local), Ok(va));
    assert_eq!(s.root.mapping(a.task, local), Some((va, 2)));
    // Locks and properties need a handle.
    assert_eq!(
        s.root.lock(b, local, 0),
        Err(Fail::Io(K_IO_RETURN_NOT_FOUND))
    );
    assert_eq!(
        s.root.get(b, local, KEY_WIDTH),
        Err(Fail::Io(K_IO_RETURN_NOT_FOUND))
    );
}

#[test]
fn ports_name_the_surface_and_reject_other_ports() {
    let mut s = sys();
    let (a, b) = (s.task(1), s.task(2));
    let (id, _) = sv!(s, create, a, &spec(16, 16, PF_BGRA, 0)).unwrap();
    let p1 = s.root.create_port(&mut s.ipc, a, id).unwrap();
    let p2 = s.root.create_port(&mut s.ipc, a, id).unwrap();
    assert_eq!(p1, p2, "same port, same name in the caller");
    let names = s.ipc.live_names(s.root.server());
    // A port that is not a surface port.
    let other = s.ipc.alloc_receive(a.task).unwrap();
    assert_eq!(
        svi!(s, lookup_port, a, other),
        Err(Fail::Io(K_IO_RETURN_BAD_ARGUMENT))
    );
    assert_eq!(
        svi!(s, lookup_port, a, 0x1234_5600),
        Err(Fail::Io(K_IO_RETURN_BAD_ARGUMENT))
    );
    // Lookups leave the service space with no stray rights.
    assert_eq!(s.ipc.live_names(s.root.server()), names);
    let pb = transfer(&mut s.ipc, a, p1, b);
    let (got, _) = svi!(s, lookup_port, b, pb).unwrap();
    assert_eq!(got, id);
    assert_eq!(s.ipc.live_names(s.root.server()), names);
    s.ipc.audit().unwrap();
}

#[test]
fn port_keeps_the_surface_alive_until_no_senders() {
    let mut s = sys();
    let (a, b) = (s.task(1), s.task(2));
    let (id, va) = sv!(s, create, a, &spec(16, 16, PF_BGRA, 0)).unwrap();
    s.store(a, va, b"kept");
    let p = s.root.create_port(&mut s.ipc, a, id).unwrap();
    let pb = transfer(&mut s.ipc, a, p, b);
    sv!(s, release, a, id).unwrap();
    assert_eq!(s.root.live_handles(), 0);
    assert_eq!(s.root.live_surfaces(), 1, "the port pins it");
    let (_, vb) = svi!(s, lookup_port, b, pb).unwrap();
    assert_eq!(s.load(b, vb, 4), b"kept");
    sv!(s, release, b, id).unwrap();
    svi!(s, no_senders, id).unwrap();
    assert_eq!(s.root.live_surfaces(), 0);
    assert_eq!(s.w.vm.live_entries(), 0);
    assert_eq!(s.w.vm.live_objects(), 0);
}

#[test]
fn locks_and_seed() {
    let mut s = sys();
    let a = s.task(1);
    let (id, _) = sv!(s, create, a, &spec(16, 16, PF_BGRA, 0)).unwrap();
    assert_eq!(s.root.get(a, id, KEY_SEED), Ok(0));
    assert_eq!(
        s.root.unlock(a, id, 0),
        Err(Fail::Io(K_IO_RETURN_BAD_ARGUMENT))
    );
    assert_eq!(
        s.root.lock(a, id, 4),
        Err(Fail::Io(K_IO_RETURN_BAD_ARGUMENT))
    );
    s.root.lock(a, id, K_IOSURFACE_LOCK_AVOID_SYNC).unwrap();
    // A read-only unlock does not release a read-write lock.
    assert_eq!(
        s.root.unlock(a, id, RO),
        Err(Fail::Io(K_IO_RETURN_BAD_ARGUMENT))
    );
    assert_eq!(s.root.unlock(a, id, K_IOSURFACE_LOCK_AVOID_SYNC), Ok(1));
    s.root.lock(a, id, RO).unwrap();
    assert_eq!(s.root.unlock(a, id, RO), Ok(1));
    assert_eq!(s.root.get(a, id, KEY_SEED), Ok(1));
    for _ in 0..3 {
        s.root.lock(a, id, 0).unwrap();
        s.root.unlock(a, id, 0).unwrap();
    }
    assert_eq!(s.root.get(a, id, KEY_SEED), Ok(4));
}

#[test]
fn read_only_lock_dies_with_its_holder() {
    let mut s = sys();
    let (a, b) = (s.task(1), s.task(2));
    let (id, _) = sv!(s, create, a, &spec(16, 16, PF_BGRA, CREATE_GLOBAL)).unwrap();
    sv!(s, lookup, b, id).unwrap();
    s.root.lock(b, id, RO).unwrap();
    let buf = call!(s.w, allocate, a.map, 0, PAGE, 1).unwrap();
    assert!(sv!(s, write, a, id, 0, buf, 4).is_err());
    sv!(s, task_exit, b.task).unwrap();
    sv!(s, write, a, id, 0, buf, 4).unwrap();
}

#[test]
fn layouts_for_ca_and_metal_formats() {
    let l = Layout::new(100, 10, PF_BGRA, 0, 0).unwrap();
    assert_eq!(
        (l.planes[0].bpr, l.alloc_size, l.plane_count),
        (448, PAGE, 0)
    );
    let l = Layout::new(100, 10, PF_RGHA, 0, 0).unwrap();
    assert_eq!(l.planes[0].bpr, 832);
    let l = Layout::new(3, 3, PF_RGFA, 0, 0).unwrap();
    assert_eq!(l.planes[0].bpr, 64);
    let l = Layout::new(100, 10, PF_L008, 0, 0).unwrap();
    assert_eq!(l.planes[0].bpr, 128);
    let l = Layout::new(1920, 1080, PF_420V, 0, 0).unwrap();
    assert_eq!(l.plane_count, 2);
    assert_eq!((l.planes[0].bpr, l.planes[0].size), (1920, 1920 * 1080));
    assert_eq!((l.planes[1].width, l.planes[1].height), (960, 540));
    assert_eq!((l.planes[1].bpe, l.planes[1].bpr), (2, 1920));
    assert_eq!(l.planes[1].offset, 1920 * 1080);
    assert_eq!(l.alloc_size % PAGE, 0);
    assert!(l.alloc_size >= l.planes[1].offset + l.planes[1].size);
    let l = Layout::new(1921, 1081, PF_X420, 0, 0).unwrap();
    assert_eq!((l.planes[1].width, l.planes[1].height), (961, 541));
    assert_eq!(l.planes[0].bpr, 3904);
    // Explicit row bytes and alloc size.
    let l = Layout::new(10, 10, PF_BGRA, 256, 3 * PAGE).unwrap();
    assert_eq!((l.planes[0].bpr, l.alloc_size), (256, 3 * PAGE));
    assert!(
        Layout::new(10, 10, PF_BGRA, 36, 0).is_err(),
        "bpr < width*bpe"
    );
    assert!(
        Layout::new(10, 10, PF_BGRA, 42, 0).is_err(),
        "bpr not a multiple of bpe"
    );
    assert!(Layout::new(0, 10, PF_BGRA, 0, 0).is_err());
    assert!(
        Layout::new(10, 10, PF_BGRA, 0, 100).is_err(),
        "alloc too small"
    );
}

#[test]
fn properties() {
    let mut s = sys();
    let a = s.task(1);
    let (id, _) = sv!(s, create, a, &spec(64, 32, PF_420F, 0)).unwrap();
    let g = |s: &Sys, k| s.root.get(a, id, k);
    assert_eq!(g(&s, KEY_WIDTH), Ok(64));
    assert_eq!(g(&s, KEY_HEIGHT), Ok(32));
    assert_eq!(g(&s, KEY_PIXEL_FORMAT), Ok(u64::from(PF_420F)));
    assert_eq!(g(&s, KEY_PLANE_COUNT), Ok(2));
    assert_eq!(g(&s, KEY_WIDTH | 1 << KEY_PLANE_SHIFT), Ok(32));
    assert_eq!(g(&s, KEY_PLANE_OFFSET | 1 << KEY_PLANE_SHIFT), Ok(64 * 32));
    assert_eq!(g(&s, KEY_BYTES_PER_ELEMENT | 1 << KEY_PLANE_SHIFT), Ok(2));
    assert_eq!(
        g(&s, KEY_WIDTH | 2 << KEY_PLANE_SHIFT),
        Err(Fail::Io(K_IO_RETURN_BAD_ARGUMENT))
    );
    assert_eq!(g(&s, 99), Err(Fail::Io(K_IO_RETURN_BAD_ARGUMENT)));
}

#[test]
fn unimplemented_paths_are_tagged_unsupported() {
    let mut s = sys();
    let a = s.task(1);
    let e = sv!(s, create, a, &spec(16, 16, 0x7879_7A7A, 0)).unwrap_err();
    assert_eq!(e.unsupported(), Some("iosurface_pixel_format"));
    assert_eq!(e.ret(), K_IO_RETURN_UNSUPPORTED);
    let mut p = spec(16, 16, PF_420V, 0);
    p.bytes_per_row = 64;
    let e = sv!(s, create, a, &p).unwrap_err();
    assert_eq!(e.unsupported(), Some("iosurface_planar_row_bytes"));
    for (sel, tag) in [
        (SEL_SET_PURGEABLE, "iosurface_set_purgeable"),
        (SEL_SET_VALUE, "iosurface_set_value"),
        (SEL_COPY_VALUE, "iosurface_copy_value"),
        (77, "iosurface_selector"),
    ] {
        assert!(tirol_iosurface::valid_tag(tag));
        let mut out = [0; 4];
        let env = tirol_machvm::Env {
            mmu: &s.w.m,
            frames: &mut s.w.fr,
            tables: &mut s.w.tb,
        };
        let r = tirol_iosurface::client::call(
            &mut s.root,
            &mut s.w.vm,
            env,
            &mut s.ipc,
            a,
            sel,
            &[0; 6],
            &mut out,
        );
        assert_eq!(r.unwrap_err().unsupported(), Some(tag));
    }
    assert_eq!(
        sv!(s, create, a, &spec(16, 16, PF_BGRA, 2)),
        Err(Fail::Io(K_IO_RETURN_BAD_ARGUMENT))
    );
    assert_eq!(s.root.live_surfaces(), 0);
}

#[test]
fn selector_table_round_trip() {
    let mut s = sys();
    let (a, b) = (s.task(1), s.task(2));
    let o = s
        .call(
            a,
            SEL_CREATE,
            [64, 64, u64::from(PF_BGRA), 0, u64::from(CREATE_GLOBAL), 0],
        )
        .unwrap();
    let (id, va) = (o[0], o[1]);
    assert_eq!((o[2], o[3]), (PAGE, 256));
    s.store(a, va, b"sel");
    let o = s.call(b, SEL_LOOKUP, [id, 0, 0, 0, 0, 0]).unwrap();
    assert_eq!(o[1], PAGE);
    assert_eq!(s.load(b, o[0], 3), b"sel");
    assert_eq!(s.call(b, SEL_LOCK, [id, 0, 0, 0, 0, 0]).unwrap()[0], 0);
    assert_eq!(s.call(b, SEL_UNLOCK, [id, 0, 0, 0, 0, 0]).unwrap()[0], 1);
    assert_eq!(
        s.call(a, SEL_GET, [id, u64::from(KEY_SEED), 0, 0, 0, 0])
            .unwrap()[0],
        1
    );
    let p = s.call(a, SEL_CREATE_PORT, [id, 0, 0, 0, 0, 0]).unwrap()[0];
    let o = s.call(a, SEL_LOOKUP_PORT, [p, 0, 0, 0, 0, 0]).unwrap();
    assert_eq!((o[0], o[1]), (id, va));
    assert_eq!(
        s.call(a, SEL_CREATE, [1 << 40, 1, u64::from(PF_BGRA), 0, 0, 0]),
        Err(K_IO_RETURN_BAD_ARGUMENT)
    );
    s.call(b, SEL_RELEASE, [id, 0, 0, 0, 0, 0]).unwrap();
    assert_eq!(
        s.call(b, SEL_RELEASE, [id, 0, 0, 0, 0, 0]),
        Err(K_IO_RETURN_NOT_FOUND)
    );
}

#[test]
fn mappings_are_tagged_and_released() {
    let mut s = sys();
    let (a, b) = (s.task(1), s.task(2));
    let (id, va) = sv!(s, create, a, &spec(64, 64, PF_BGRA, CREATE_GLOBAL)).unwrap();
    let r = s.w.vm.region(a.map, va).unwrap();
    assert_eq!(r.user_tag, VM_MEMORY_IOSURFACE);
    let vb = sv!(s, lookup, b, id).unwrap();
    s.store(a, va, b"x");
    assert_eq!(s.w.vm.live_entries(), 1);
    sv!(s, release, a, id).unwrap();
    assert!(s.w.vm.region(a.map, va).map_or(true, |r| r.start != va));
    assert_eq!(s.load(b, vb, 1), b"x", "B still holds it");
    sv!(s, release, b, id).unwrap();
    assert_eq!(s.root.live_surfaces(), 0);
    assert_eq!(s.w.vm.live_entries(), 0);
    assert_eq!(s.w.vm.live_objects(), 0);
    assert_eq!(s.w.vm.resident_frames(), 0);
}

#[test]
fn full_tables_fail_cleanly_and_teardown_frees_everything() {
    let mut s = sys();
    let (a, b) = (s.task(1), s.task(2));
    let mut ids = vec![];
    loop {
        match sv!(s, create, a, &spec(16, 16, PF_BGRA, CREATE_GLOBAL)) {
            Ok((id, va)) => {
                s.store(a, va, b"z");
                ids.push(id);
            }
            Err(e) => {
                assert_eq!(e.ret(), K_IO_RETURN_NO_RESOURCES);
                break;
            }
        }
    }
    assert_eq!(ids.len(), tirol_iosurface::root::MAX_SURFACES);
    for &id in &ids {
        sv!(s, lookup, b, id).unwrap();
    }
    let p = s.root.create_port(&mut s.ipc, a, ids[0]).unwrap();
    let _ = p;
    let ports = s.ipc.live_ports();
    svi!(s, teardown).unwrap();
    assert_eq!(s.ipc.live_ports(), ports - 1);
    assert_eq!(s.root.live_surfaces(), 0);
    assert_eq!(s.root.live_handles(), 0);
    assert_eq!(s.w.vm.live_entries(), 0);
    assert_eq!(s.w.vm.live_objects(), 0);
    assert_eq!(s.w.vm.resident_frames(), 0);
    s.ipc.audit().unwrap();
}
