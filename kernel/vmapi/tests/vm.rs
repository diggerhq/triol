mod common;
use common::*;
use tirol_memory::{Access, FrameSource, Perm, Probe};
use tirol_mmu::desc::Prot;
use tirol_mmu::{Phys, Walk};
use tirol_vmapi::errno::*;
use tirol_vmapi::layout::MACOS_ARM64_16K as PROF;
use tirol_vmapi::vm::flags::*;
use tirol_vmapi::vm::Kind;
use tirol_vmapi::{valid_tag, Fail};

const ANON: i32 = MAP_ANON | MAP_PRIVATE;
const RW: i32 = PROT_READ | PROT_WRITE;

fn unsup(r: Result<impl std::fmt::Debug, Fail>) -> &'static str {
    let tag = r
        .expect_err("expected unsupported")
        .unsupported()
        .expect("not unsupported");
    assert!(valid_tag(tag), "{tag}");
    tag
}
fn errno<T: std::fmt::Debug>(r: Result<T, Fail>) -> i32 {
    match r {
        Err(Fail::Errno(e)) => e,
        other => panic!("expected errno, got {other:?}"),
    }
}

#[test]
fn anon_is_private_zeroed_and_placed_above_base() {
    let mut w = world();
    let mut vm = vm(&mut w, 1);
    let mem = Phys(&w.m);
    let a = vm.mmap(env!(w), 0, 100, RW, ANON, -1, 0).unwrap();
    assert_eq!(a, PROF.mmap_base);
    let mut b = [0xffu8; 64];
    vm.space().copy_in(&mem, a, &mut b).unwrap();
    assert_eq!(b, [0u8; 64], "backing RAM was 0xAA: zero fill required");
    let b2 = vm.mmap(env!(w), 0, PAGE + 1, RW, ANON, -1, 0).unwrap();
    assert_eq!(b2, a + PAGE, "no overlap; length rounded to one page");
    assert_eq!(vm.space().mapped_pages(), 3);
    assert_eq!(vm.kind(b2 + PAGE), Some(Kind::Anon));
    // The hardware tables agree with the model, page by page.
    for va in [a, b2, b2 + PAGE] {
        let pa = vm.space().translate(va).unwrap().0;
        assert_eq!(
            uwalk(&w.m, 1, va),
            Walk::Page {
                desc: uwalk_desc(&w.m, 1, va),
                pa
            }
        );
        assert_eq!(uprot(&w.m, 1, va), Some(Prot::U_RW));
    }
    assert_eq!(uwalk(&w.m, 1, b2 + 2 * PAGE), Walk::Missing(3));
}

#[test]
fn private_spaces_get_distinct_frames_and_shared_is_explicit() {
    let mut w = world();
    let mut v1 = vm(&mut w, 1);
    let mut v2 = vm(&mut w, 2);
    let mut mem = Phys(&w.m);
    let a1 = v1.mmap(env!(w), 0, PAGE, RW, ANON, -1, 0).unwrap();
    let a2 = v2.mmap(env!(w), 0, PAGE, RW, ANON, -1, 0).unwrap();
    assert_eq!(a1, a2);
    assert_ne!(w.m.borrow().root(1), w.m.borrow().root(2));
    assert_ne!(
        uwalk(&w.m, 1, a1),
        uwalk(&w.m, 2, a2),
        "separate tables, separate frames"
    );
    assert_ne!(
        v1.space().translate(a1).unwrap().0,
        v2.space().translate(a2).unwrap().0
    );
    v1.space().copy_out(&mut mem, a1, b"one").unwrap();
    let mut b = [0u8; 3];
    v2.space().copy_in(&mem, a2, &mut b).unwrap();
    assert_eq!(b, [0; 3]);
    let r = v1.mmap(env!(w), 0, PAGE, RW, MAP_ANON | MAP_SHARED, -1, 0);
    assert_eq!(unsup(r), "vm_map_shared");
}

#[test]
fn argument_errors_and_unsupported_kinds() {
    let mut w = world();
    let mut vm = vm(&mut w, 1);
    let mut m = |len, prot, flags, fd| vm.mmap(env!(w), 0, len, prot, flags, fd, 0);
    assert_eq!(errno(m(PAGE, RW, ANON | 0x10_0000, -1)), EINVAL);
    assert_eq!(
        errno(m(PAGE, RW, ANON | MAP_TRANSLATED_ALLOW_EXECUTE, -1)),
        EINVAL
    );
    assert_eq!(errno(m(PAGE, RW, MAP_ANON | MAP_UNIX03, -1)), EINVAL);
    assert_eq!(errno(m(u64::MAX - 10, RW, ANON, -1)), EINVAL);
    assert_eq!(unsup(m(PAGE, RW, MAP_PRIVATE, 3)), "vm_map_file");
    assert_eq!(unsup(m(0, RW, ANON, -1)), "vm_map_zero_len");
    assert_eq!(unsup(m(PAGE, RW, ANON | MAP_JIT, -1)), "vm_map_jit");
    assert_eq!(unsup(m(PAGE, RW, ANON | MAP_32BIT, -1)), "vm_map_32bit");
    assert_eq!(unsup(m(PAGE, RW, ANON | MAP_TPRO, -1)), "vm_map_tpro");
    assert_eq!(
        unsup(m(PAGE, RW, ANON | MAP_RESILIENT_MEDIA, -1)),
        "vm_map_resilient"
    );
    assert_eq!(
        unsup(m(PAGE, RW, ANON | MAP_HASSEMAPHORE, -1)),
        "vm_map_flags"
    );
    assert_eq!(unsup(m(PAGE, RW | PROT_EXEC, ANON, -1)), "vm_prot_wx");
    assert_eq!(unsup(m(PAGE, 8, ANON, -1)), "vm_prot_bits");
    assert_eq!(unsup(m(PAGE, RW, ANON, 0x0000_0002)), "vm_anon_flags");
    // Accepted: an alias tag in the top byte, and pure hints.
    m(PAGE, RW, ANON, 0x0100_0000u32 as i32).unwrap();
    m(PAGE, RW, ANON | MAP_NORESERVE | MAP_UNIX03, -1).unwrap();
    // Write implies read; exec implies read.
    let a = m(PAGE, PROT_WRITE, ANON, -1).unwrap();
    let x = m(PAGE, PROT_EXEC, ANON, -1).unwrap();
    assert_eq!(vm.space().translate(a).unwrap().1, Perm::RW);
    assert_eq!(vm.space().translate(x).unwrap().1, Perm::RX);
    let s = vm.stats();
    assert_eq!((s.mmap, s.ok, s.errno, s.unsupported), (18, 4, 4, 10));
}

#[test]
fn fixed_respects_layout_and_replaces_only_anon() {
    let mut w = world();
    let mut vm = vm(&mut w, 1);
    let mut mem = Phys(&w.m);
    let f = ANON | MAP_FIXED;
    assert_eq!(
        errno(vm.mmap(env!(w), 0x2_0000_0100, PAGE, RW, f, -1, 0)),
        EINVAL
    );
    assert_eq!(errno(vm.mmap(env!(w), PAGE, PAGE, RW, f, -1, 0)), ENOMEM);
    let cp = PROF.commpage.0;
    assert_eq!(
        errno(vm.mmap(env!(w), cp - PAGE, 2 * PAGE, RW, f, -1, 0)),
        ENOMEM
    );
    assert_eq!(
        errno(vm.mmap(env!(w), PROF.user_max, PAGE, RW, f, -1, 0)),
        ENOMEM
    );
    assert!(vm.space().translate(cp).is_none());

    let img = 0x1_0000_0000;
    vm.install(env!(w), img, PAGE, Perm::RX, Perm::RX, Kind::Image)
        .unwrap();
    let r = vm.mmap(env!(w), img, PAGE, RW, f, -1, 0);
    assert_eq!(unsup(r), "vm_fixed_overlap");
    assert_eq!(vm.kind(img), Some(Kind::Image));

    let a = 0x2_0000_0000;
    vm.mmap(env!(w), a, 2 * PAGE, RW, f, -1, 0).unwrap();
    vm.space().copy_out(&mut mem, a + PAGE, b"old").unwrap();
    let got = vm
        .mmap(env!(w), a + PAGE, 2 * PAGE, PROT_READ, f, -1, 0)
        .unwrap();
    assert_eq!(got, a + PAGE);
    let mut b = [1u8; 3];
    vm.space().copy_in(&mem, a + PAGE, &mut b).unwrap();
    assert_eq!(b, [0; 3], "replaced page is fresh zero fill");
    assert_eq!(vm.space().translate(a + PAGE).unwrap().1, Perm::R);
    assert_eq!(vm.space().translate(a).unwrap().1, Perm::RW);
    assert_eq!(vm.space().mapped_pages(), 4);
}

#[test]
fn fixed_replace_without_room_keeps_old_pages() {
    let mut w = world();
    let mut vm = vm(&mut w, 1);
    let mut mem = Phys(&w.m);
    let a = 0x2_0000_0000;
    let f = ANON | MAP_FIXED;
    vm.mmap(env!(w), a, PAGE, RW, f, -1, 0).unwrap();
    vm.space().copy_out(&mut mem, a, b"keep").unwrap();
    let free = w.fr.free_frames();
    let len = (free as u64 + 2) * PAGE; // needs free + 2; replacing returns only 1
    assert_eq!(errno(vm.mmap(env!(w), a, len, RW, f, -1, 0)), ENOMEM);
    let mut b = [0u8; 4];
    vm.space().copy_in(&mem, a, &mut b).unwrap();
    assert_eq!(&b, b"keep");
    assert_eq!(w.fr.free_frames(), free);
}

#[test]
fn hint_is_rounded_skips_used_pages_and_commpage() {
    let mut w = world();
    let mut vm = vm(&mut w, 1);
    let h = 0x5_0000_0001;
    let a = vm.mmap(env!(w), h, PAGE, RW, ANON, -1, 0).unwrap();
    assert_eq!(a, 0x5_0000_0000 + PAGE);
    let b = vm.mmap(env!(w), h, PAGE, RW, ANON, -1, 0).unwrap();
    assert_eq!(b, a + PAGE);
    let cp = PROF.commpage.0;
    let c = vm
        .mmap(env!(w), cp - PAGE, 2 * PAGE, RW, ANON, -1, 0)
        .unwrap();
    assert_eq!(c, PROF.commpage.1, "never straddles or covers the commpage");
    // A hint at the very top falls back to the bottom of the window.
    let d = vm
        .mmap(env!(w), PROF.user_max - PAGE, 2 * PAGE, RW, ANON, -1, 0)
        .unwrap();
    assert_eq!(d, PROF.pagezero_end);
}

#[test]
fn exhaustion_is_enomem_and_leaks_nothing() {
    let mut w = world();
    let mut vm = vm(&mut w, 1);
    let free = w.fr.free_frames();
    let r = vm.mmap(env!(w), 0, (free as u64 + 1) * PAGE, RW, ANON, -1, 0);
    assert_eq!(errno(r), ENOMEM);
    assert_eq!(w.fr.free_frames(), free);
    assert!(w.log.take().is_empty(), "nothing reached the hardware");
    assert_eq!(uwalk(&w.m, 1, PROF.mmap_base), Walk::Missing(1));

    // A data frame fails part-way: every frame and every new table comes back.
    let mut fw = world_with(
        FailingFrames {
            inner: frames(),
            calls: 0,
            fail_at: 1,
        },
        tables(),
    );
    let mut v2 = common::vm(&mut fw, 1);
    let tables_before = fw.tb.live_frames();
    let r = v2.mmap(env!(fw), 0, 3 * PAGE, RW, ANON, -1, 0);
    assert_eq!(errno(r), ENOMEM);
    assert_eq!(fw.fr.inner.free_frames(), FRAMES);
    assert_eq!(fw.tb.live_frames(), tables_before, "new tables returned");
    assert_eq!(uwalk(&fw.m, 1, PROF.mmap_base), Walk::Missing(1));

    // A page-table frame fails: same result.
    let mut tw = world_with(
        frames(),
        FailingFrames {
            inner: tables(),
            calls: 0,
            fail_at: 2,
        },
    );
    let mut v3 = common::vm(&mut tw, 1);
    let r = v3.mmap(env!(tw), 0, PAGE, RW, ANON, -1, 0);
    assert_eq!(errno(r), ENOMEM);
    assert_eq!(tw.fr.free_frames(), FRAMES);
    assert_eq!(tw.tb.inner.live_frames(), 1, "only the root remains");
    assert_eq!(v3.space().mapped_pages(), 0);
    assert_eq!(v3.kind(PROF.mmap_base), None);
    assert_eq!(v2.space().mapped_pages(), 0);
}

#[test]
fn munmap_allows_holes_and_returns_frames() {
    let mut w = world();
    let mut vm = vm(&mut w, 1);
    let free = w.fr.free_frames();
    let a = vm.mmap(env!(w), 0, 3 * PAGE, RW, ANON, -1, 0).unwrap();
    vm.munmap(env!(w), a + PAGE, PAGE).unwrap();
    // Span covering a hole and pages on both sides.
    vm.munmap(env!(w), a - PAGE, 5 * PAGE).unwrap();
    assert_eq!(w.fr.free_frames(), free);
    assert_eq!(vm.space().probe(a, Access::Read), Probe::Unmapped);
    assert_eq!(vm.kind(a), None);
    assert_eq!(
        vm.mmap(env!(w), 0, PAGE, RW, ANON, -1, 0).unwrap(),
        a,
        "range reusable"
    );
    w.log.take();
    vm.munmap(env!(w), a, PAGE).unwrap();
    assert_eq!(uwalk(&w.m, 1, a), Walk::Missing(3), "leaf cleared");
    let ev = w.log.take();
    let inv = ev.iter().position(|e| *e == Ev::TlbiVa(1, a)).unwrap();
    assert!(
        ev[inv..].contains(&Ev::Barrier),
        "TLB invalidate completed before the frame is reused: {ev:?}"
    );
    // Entirely unmapped range is fine too.
    vm.munmap(env!(w), 0x9_0000_0000, PAGE).unwrap();
    assert_eq!(errno(vm.munmap(env!(w), a + 1, PAGE)), EINVAL);
    assert_eq!(errno(vm.munmap(env!(w), a, 0)), EINVAL);
    assert_eq!(
        errno(vm.munmap(env!(w), u64::MAX & !(PAGE - 1), 2 * PAGE)),
        EINVAL
    );
    assert_eq!(errno(vm.munmap(env!(w), PROF.user_max, PAGE)), EINVAL);
    let s = vm.stats();
    assert_eq!((s.munmap, s.pages_unmapped), (8, 4));
}

#[test]
fn munmap_refuses_loader_pages() {
    let mut w = world();
    let mut vm = vm(&mut w, 1);
    let st = PROF.stack_top - PAGE;
    vm.install(env!(w), st, PAGE, Perm::RW, Perm::RW, Kind::Stack)
        .unwrap();
    vm.install_guard(st - PAGE, PAGE).unwrap();
    assert_eq!(unsup(vm.munmap(env!(w), st, PAGE)), "vm_unmap_fixed");
    assert_eq!(unsup(vm.munmap(env!(w), st - PAGE, PAGE)), "vm_unmap_fixed");
    assert!(vm.space().translate(st).is_some());
    assert_eq!(vm.space().probe(st - PAGE, Access::Read), Probe::Guard);
}

#[test]
fn protection_transitions() {
    let mut w = world();
    let mut vm = vm(&mut w, 1);
    let mut mem = Phys(&w.m);
    let a = vm.mmap(env!(w), 0, 2 * PAGE, RW, ANON, -1, 0).unwrap();
    vm.mprotect(&w.m, a, 2 * PAGE, PROT_READ).unwrap();
    assert_eq!(uprot(&w.m, 1, a + PAGE), Some(Prot::U_R), "leaf rewritten");
    assert!(w.log.take().contains(&Ev::TlbiVa(1, a + PAGE)));
    assert_eq!(vm.space().probe(a, Access::Write), Probe::Denied);
    assert!(vm.space().copy_out(&mut mem, a, b"x").is_err());
    vm.mprotect(&w.m, a, 1, PROT_NONE).unwrap(); // length rounds up to one page
    assert_eq!(uprot(&w.m, 1, a), Some(Prot::K_R), "no EL0 access");
    assert_eq!(uprot(&w.m, 1, a + PAGE), Some(Prot::U_R));
    assert_eq!(vm.space().probe(a, Access::Read), Probe::Denied);
    assert!(matches!(
        vm.space().probe(a + PAGE, Access::Read),
        Probe::Mapped { .. }
    ));
    vm.mprotect(&w.m, a, 2 * PAGE, PROT_WRITE).unwrap(); // W implies R
    assert_eq!(vm.space().translate(a).unwrap().1, Perm::RW);
    // Darwin would allow RW -> RX on anonymous memory; Tirol reports it.
    assert_eq!(
        unsup(vm.mprotect(&w.m, a, PAGE, PROT_READ | PROT_EXEC)),
        "vm_protect_wx"
    );
    assert_eq!(unsup(vm.mprotect(&w.m, a, PAGE, 7)), "vm_prot_wx");
    assert_eq!(errno(vm.mprotect(&w.m, a + 1, PAGE, PROT_READ)), EINVAL);
    assert_eq!(errno(vm.mprotect(&w.m, a, 3 * PAGE, PROT_READ)), ENOMEM);
    assert_eq!(
        vm.space().translate(a).unwrap().1,
        Perm::RW,
        "failed call changed nothing"
    );
    vm.mprotect(&w.m, a + 1 - 1, 0, PROT_READ).unwrap();

    let x = vm.mmap(env!(w), 0, PAGE, PROT_READ, ANON, -1, 0).unwrap();
    assert_eq!(
        unsup(vm.mprotect(&w.m, x, PAGE, PROT_READ | PROT_EXEC)),
        "vm_protect_wx"
    );
    let img = 0x1_0000_0000;
    vm.install(env!(w), img, PAGE, Perm::R, Perm::RX, Kind::Image)
        .unwrap();
    let pa = vm.space().translate(img).unwrap().0;
    assert_eq!(kprot(&w.m, pa), Some(Prot::K_RW));
    w.log.take();
    vm.mprotect(&w.m, img, PAGE, PROT_READ | PROT_EXEC).unwrap();
    assert_eq!(uprot(&w.m, 1, img), Some(Prot::U_RX));
    assert_eq!(
        kprot(&w.m, pa),
        Some(Prot::K_R),
        "kernel alias read-only while user-executable"
    );
    assert!(
        w.log.take().iter().any(|e| matches!(e, Ev::Sync(_))),
        "icache sync before exec"
    );
    assert_eq!(errno(vm.mprotect(&w.m, img, PAGE, RW)), EACCES);
    vm.install_guard(img + PAGE, PAGE).unwrap();
    assert_eq!(
        unsup(vm.mprotect(&w.m, img + PAGE, PAGE, PROT_READ)),
        "vm_protect_guard"
    );
}

#[test]
fn loader_entry_rejects_anon_kind() {
    let mut w = world();
    let mut vm = vm(&mut w, 1);
    let r = vm.install(env!(w), 0x1_0000_0000, PAGE, Perm::R, Perm::R, Kind::Anon);
    assert_eq!(errno(r), EINVAL);
    assert_eq!(uwalk(&w.m, 1, 0x1_0000_0000), Walk::Missing(1));
    vm.destroy(env!(w)).unwrap();
    assert_eq!(w.fr.live_frames(), 0);
}

#[test]
fn destroy_returns_frames_tables_and_kernel_aliases() {
    let mut w = world();
    let mut vm = vm(&mut w, 3);
    let img = 0x1_0000_0000;
    vm.install(env!(w), img, PAGE, Perm::RX, Perm::RX, Kind::Image)
        .unwrap();
    let a = vm.mmap(env!(w), 0, 2 * PAGE, RW, ANON, -1, 0).unwrap();
    let pa = vm.space().translate(img).unwrap().0;
    assert_eq!(kprot(&w.m, pa), Some(Prot::K_R));
    {
        let m = w.m.borrow();
        let root = m.root(3).unwrap();
        let st = tirol_mmu::alias::check(&m.mem, m.kroot, &[root]).unwrap();
        assert_eq!(st.user_pages, 3);
    }
    assert_eq!(uprot(&w.m, 3, a), Some(Prot::U_RW));
    w.log.take();
    vm.destroy(env!(w)).unwrap();
    assert_eq!((w.fr.live_frames(), w.tb.live_frames()), (0, 0));
    assert_eq!(
        kprot(&w.m, pa),
        Some(Prot::K_RW),
        "alias restored on release"
    );
    assert!(w.log.take().contains(&Ev::TlbiAsid(3)));
    assert!(w.m.borrow().root(3).is_err());
    // The ASID is free again and a new space starts empty.
    let v2 = common::vm(&mut w, 3);
    assert_eq!(uwalk(&w.m, 3, a), Walk::Missing(1));
    assert_eq!(v2.space().mapped_pages(), 0);
}

#[test]
fn granule_mismatch_is_unsupported() {
    let fr4: tirol_memory::FrameAllocator<8> = tirol_memory::FrameAllocator::new(
        tirol_memory::Granule::new(12).unwrap(),
        BASE,
        8 * 4096,
        &[],
    )
    .unwrap();
    assert_eq!(fr4.granule().size(), 4096);
    let mut w4 = world_with(fr4, tables());
    let r = tirol_vmapi::vm::Vm::<4>::new(env!(w4), 1, PROF);
    assert_eq!(unsup(r.map(|_| ())), "vm_granule");
    // Table frames of another granule are refused the same way.
    let t4: tirol_memory::FrameAllocator<8> = tirol_memory::FrameAllocator::new(
        tirol_memory::Granule::new(12).unwrap(),
        TBASE,
        8 * 4096,
        &[],
    )
    .unwrap();
    let mut w5 = world_with(frames(), t4);
    let r = tirol_vmapi::vm::Vm::<4>::new(env!(w5), 1, PROF);
    assert_eq!(unsup(r.map(|_| ())), "vm_granule");
}
