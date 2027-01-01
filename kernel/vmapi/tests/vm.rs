mod common;
use common::*;
use tirol_memory::{Access, Action, FrameSource, Perm, Probe, SliceMemory};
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
    let mut ram = ram();
    let mut mem = SliceMemory::new(BASE, &mut ram).unwrap();
    let (mut fr, mut hw) = (frames(), Rec::default());
    let mut vm = vm(&mut fr, 1);
    let a = vm.mmap(env!(fr, mem, hw), 0, 100, RW, ANON, -1, 0).unwrap();
    assert_eq!(a, PROF.mmap_base);
    let mut b = [0xffu8; 64];
    vm.space().copy_in(&mem, a, &mut b).unwrap();
    assert_eq!(b, [0u8; 64], "backing RAM was 0xAA: zero fill required");
    let b2 = vm
        .mmap(env!(fr, mem, hw), 0, PAGE + 1, RW, ANON, -1, 0)
        .unwrap();
    assert_eq!(b2, a + PAGE, "no overlap; length rounded to one page");
    assert_eq!(vm.space().mapped_pages(), 3);
    assert_eq!(vm.kind(b2 + PAGE), Some(Kind::Anon));
}

#[test]
fn private_spaces_get_distinct_frames_and_shared_is_explicit() {
    let mut ram = ram();
    let mut mem = SliceMemory::new(BASE, &mut ram).unwrap();
    let (mut fr, mut hw) = (frames(), Rec::default());
    let mut v1 = vm(&mut fr, 1);
    let mut v2 = vm(&mut fr, 2);
    let a1 = v1
        .mmap(env!(fr, mem, hw), 0, PAGE, RW, ANON, -1, 0)
        .unwrap();
    let a2 = v2
        .mmap(env!(fr, mem, hw), 0, PAGE, RW, ANON, -1, 0)
        .unwrap();
    assert_eq!(a1, a2);
    assert_ne!(
        v1.space().translate(a1).unwrap().0,
        v2.space().translate(a2).unwrap().0
    );
    v1.space().copy_out(&mut mem, a1, b"one").unwrap();
    let mut b = [0u8; 3];
    v2.space().copy_in(&mem, a2, &mut b).unwrap();
    assert_eq!(b, [0; 3]);
    let r = v1.mmap(env!(fr, mem, hw), 0, PAGE, RW, MAP_ANON | MAP_SHARED, -1, 0);
    assert_eq!(unsup(r), "vm_map_shared");
}

#[test]
fn argument_errors_and_unsupported_kinds() {
    let mut ram = ram();
    let mut mem = SliceMemory::new(BASE, &mut ram).unwrap();
    let (mut fr, mut hw) = (frames(), Rec::default());
    let mut vm = vm(&mut fr, 1);
    let mut m = |len, prot, flags, fd| vm.mmap(env!(fr, mem, hw), 0, len, prot, flags, fd, 0);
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
    let mut ram = ram();
    let mut mem = SliceMemory::new(BASE, &mut ram).unwrap();
    let (mut fr, mut hw) = (frames(), Rec::default());
    let mut vm = vm(&mut fr, 1);
    let f = ANON | MAP_FIXED;
    assert_eq!(
        errno(vm.mmap(env!(fr, mem, hw), 0x2_0000_0100, PAGE, RW, f, -1, 0)),
        EINVAL
    );
    assert_eq!(
        errno(vm.mmap(env!(fr, mem, hw), PAGE, PAGE, RW, f, -1, 0)),
        ENOMEM
    );
    let cp = PROF.commpage.0;
    assert_eq!(
        errno(vm.mmap(env!(fr, mem, hw), cp - PAGE, 2 * PAGE, RW, f, -1, 0)),
        ENOMEM
    );
    assert_eq!(
        errno(vm.mmap(env!(fr, mem, hw), PROF.user_max, PAGE, RW, f, -1, 0)),
        ENOMEM
    );
    assert!(vm.space().translate(cp).is_none());

    let img = 0x1_0000_0000;
    vm.install(
        env!(fr, mem, hw),
        img,
        PAGE,
        Perm::RX,
        Perm::RX,
        Kind::Image,
    )
    .unwrap();
    let r = vm.mmap(env!(fr, mem, hw), img, PAGE, RW, f, -1, 0);
    assert_eq!(unsup(r), "vm_fixed_overlap");
    assert_eq!(vm.kind(img), Some(Kind::Image));

    let a = 0x2_0000_0000;
    vm.mmap(env!(fr, mem, hw), a, 2 * PAGE, RW, f, -1, 0)
        .unwrap();
    vm.space().copy_out(&mut mem, a + PAGE, b"old").unwrap();
    let got = vm
        .mmap(env!(fr, mem, hw), a + PAGE, 2 * PAGE, PROT_READ, f, -1, 0)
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
    let mut ram = ram();
    let mut mem = SliceMemory::new(BASE, &mut ram).unwrap();
    let (mut fr, mut hw) = (frames(), Rec::default());
    let mut vm = vm(&mut fr, 1);
    let a = 0x2_0000_0000;
    let f = ANON | MAP_FIXED;
    vm.mmap(env!(fr, mem, hw), a, PAGE, RW, f, -1, 0).unwrap();
    vm.space().copy_out(&mut mem, a, b"keep").unwrap();
    let free = fr.free_frames();
    let len = (free as u64 + 2) * PAGE; // needs free + 2; replacing returns only 1
    assert_eq!(
        errno(vm.mmap(env!(fr, mem, hw), a, len, RW, f, -1, 0)),
        ENOMEM
    );
    let mut b = [0u8; 4];
    vm.space().copy_in(&mem, a, &mut b).unwrap();
    assert_eq!(&b, b"keep");
    assert_eq!(fr.free_frames(), free);
}

#[test]
fn hint_is_rounded_skips_used_pages_and_commpage() {
    let mut ram = ram();
    let mut mem = SliceMemory::new(BASE, &mut ram).unwrap();
    let (mut fr, mut hw) = (frames(), Rec::default());
    let mut vm = vm(&mut fr, 1);
    let h = 0x5_0000_0001;
    let a = vm
        .mmap(env!(fr, mem, hw), h, PAGE, RW, ANON, -1, 0)
        .unwrap();
    assert_eq!(a, 0x5_0000_0000 + PAGE);
    let b = vm
        .mmap(env!(fr, mem, hw), h, PAGE, RW, ANON, -1, 0)
        .unwrap();
    assert_eq!(b, a + PAGE);
    let cp = PROF.commpage.0;
    let c = vm
        .mmap(env!(fr, mem, hw), cp - PAGE, 2 * PAGE, RW, ANON, -1, 0)
        .unwrap();
    assert_eq!(c, PROF.commpage.1, "never straddles or covers the commpage");
    // A hint at the very top falls back to the bottom of the window.
    let d = vm
        .mmap(
            env!(fr, mem, hw),
            PROF.user_max - PAGE,
            2 * PAGE,
            RW,
            ANON,
            -1,
            0,
        )
        .unwrap();
    assert_eq!(d, PROF.pagezero_end);
}

#[test]
fn exhaustion_is_enomem_and_leaks_nothing() {
    let mut ram = ram();
    let mut mem = SliceMemory::new(BASE, &mut ram).unwrap();
    let (mut fr, mut hw) = (frames(), Rec::default());
    let mut vm = vm(&mut fr, 1);
    let free = fr.free_frames();
    let r = vm.mmap(
        env!(fr, mem, hw),
        0,
        (free as u64 + 1) * PAGE,
        RW,
        ANON,
        -1,
        0,
    );
    assert_eq!(errno(r), ENOMEM);
    assert_eq!(fr.free_frames(), free);
    assert!(hw.0.is_empty());
    let mut ff = FailingFrames {
        inner: frames(),
        calls: 0,
        fail_at: 1,
    };
    let mut v2 = common::vm(&mut ff, 1);
    let r = v2.mmap(env!(ff, mem, hw), 0, 3 * PAGE, RW, ANON, -1, 0);
    assert_eq!(errno(r), ENOMEM);
    assert_eq!(ff.inner.free_frames(), FRAMES);
    assert_eq!(v2.space().mapped_pages(), 0);
}

#[test]
fn munmap_allows_holes_and_returns_frames() {
    let mut ram = ram();
    let mut mem = SliceMemory::new(BASE, &mut ram).unwrap();
    let (mut fr, mut hw) = (frames(), Rec::default());
    let mut vm = vm(&mut fr, 1);
    let free = fr.free_frames();
    let a = vm
        .mmap(env!(fr, mem, hw), 0, 3 * PAGE, RW, ANON, -1, 0)
        .unwrap();
    vm.munmap(env!(fr, mem, hw), a + PAGE, PAGE).unwrap();
    hw.0.clear();
    // Span covering a hole and pages on both sides.
    vm.munmap(env!(fr, mem, hw), a - PAGE, 5 * PAGE).unwrap();
    assert_eq!(fr.free_frames(), free);
    assert_eq!(vm.space().probe(a, Access::Read), Probe::Unmapped);
    assert_eq!(vm.kind(a), None);
    assert_eq!(
        vm.mmap(env!(fr, mem, hw), 0, PAGE, RW, ANON, -1, 0)
            .unwrap(),
        a,
        "range reusable"
    );
    vm.munmap(env!(fr, mem, hw), a, PAGE).unwrap();
    let rel =
        hw.0.iter()
            .position(|x| matches!(x, Action::FrameReleased { .. }))
            .unwrap();
    let bar = hw.0.iter().position(|x| *x == Action::Barrier).unwrap();
    assert!(bar < rel, "barrier before frame reuse");
    // Entirely unmapped range is fine too.
    vm.munmap(env!(fr, mem, hw), 0x9_0000_0000, PAGE).unwrap();
    assert_eq!(errno(vm.munmap(env!(fr, mem, hw), a + 1, PAGE)), EINVAL);
    assert_eq!(errno(vm.munmap(env!(fr, mem, hw), a, 0)), EINVAL);
    assert_eq!(
        errno(vm.munmap(env!(fr, mem, hw), u64::MAX & !(PAGE - 1), 2 * PAGE)),
        EINVAL
    );
    assert_eq!(
        errno(vm.munmap(env!(fr, mem, hw), PROF.user_max, PAGE)),
        EINVAL
    );
    let s = vm.stats();
    assert_eq!((s.munmap, s.pages_unmapped), (8, 4));
}

#[test]
fn munmap_refuses_loader_pages() {
    let mut ram = ram();
    let mut mem = SliceMemory::new(BASE, &mut ram).unwrap();
    let (mut fr, mut hw) = (frames(), Rec::default());
    let mut vm = vm(&mut fr, 1);
    let st = PROF.stack_top - PAGE;
    vm.install(env!(fr, mem, hw), st, PAGE, Perm::RW, Perm::RW, Kind::Stack)
        .unwrap();
    vm.install_guard(st - PAGE, PAGE).unwrap();
    assert_eq!(
        unsup(vm.munmap(env!(fr, mem, hw), st, PAGE)),
        "vm_unmap_fixed"
    );
    assert_eq!(
        unsup(vm.munmap(env!(fr, mem, hw), st - PAGE, PAGE)),
        "vm_unmap_fixed"
    );
    assert!(vm.space().translate(st).is_some());
    assert_eq!(vm.space().probe(st - PAGE, Access::Read), Probe::Guard);
}

#[test]
fn protection_transitions() {
    let mut ram = ram();
    let mut mem = SliceMemory::new(BASE, &mut ram).unwrap();
    let (mut fr, mut hw) = (frames(), Rec::default());
    let mut vm = vm(&mut fr, 1);
    let a = vm
        .mmap(env!(fr, mem, hw), 0, 2 * PAGE, RW, ANON, -1, 0)
        .unwrap();
    vm.mprotect(&mut hw, a, 2 * PAGE, PROT_READ).unwrap();
    assert_eq!(vm.space().probe(a, Access::Write), Probe::Denied);
    assert!(vm.space().copy_out(&mut mem, a, b"x").is_err());
    vm.mprotect(&mut hw, a, 1, PROT_NONE).unwrap(); // length rounds up to one page
    assert_eq!(vm.space().probe(a, Access::Read), Probe::Denied);
    assert!(matches!(
        vm.space().probe(a + PAGE, Access::Read),
        Probe::Mapped { .. }
    ));
    vm.mprotect(&mut hw, a, 2 * PAGE, PROT_WRITE).unwrap(); // W implies R
    assert_eq!(vm.space().translate(a).unwrap().1, Perm::RW);
    // Darwin would allow RW -> RX on anonymous memory; Tirol reports it.
    assert_eq!(
        unsup(vm.mprotect(&mut hw, a, PAGE, PROT_READ | PROT_EXEC)),
        "vm_protect_wx"
    );
    assert_eq!(unsup(vm.mprotect(&mut hw, a, PAGE, 7)), "vm_prot_wx");
    assert_eq!(errno(vm.mprotect(&mut hw, a + 1, PAGE, PROT_READ)), EINVAL);
    assert_eq!(errno(vm.mprotect(&mut hw, a, 3 * PAGE, PROT_READ)), ENOMEM);
    assert_eq!(
        vm.space().translate(a).unwrap().1,
        Perm::RW,
        "failed call changed nothing"
    );
    vm.mprotect(&mut hw, a + 1 - 1, 0, PROT_READ).unwrap();

    let x = vm
        .mmap(env!(fr, mem, hw), 0, PAGE, PROT_READ, ANON, -1, 0)
        .unwrap();
    assert_eq!(
        unsup(vm.mprotect(&mut hw, x, PAGE, PROT_READ | PROT_EXEC)),
        "vm_protect_wx"
    );
    let img = 0x1_0000_0000;
    vm.install(env!(fr, mem, hw), img, PAGE, Perm::R, Perm::RX, Kind::Image)
        .unwrap();
    hw.0.clear();
    vm.mprotect(&mut hw, img, PAGE, PROT_READ | PROT_EXEC)
        .unwrap();
    assert!(
        matches!(hw.0[0], Action::SyncInstructions { .. }),
        "sync before exec"
    );
    assert_eq!(errno(vm.mprotect(&mut hw, img, PAGE, RW)), EACCES);
    vm.install_guard(img + PAGE, PAGE).unwrap();
    assert_eq!(
        unsup(vm.mprotect(&mut hw, img + PAGE, PAGE, PROT_READ)),
        "vm_protect_guard"
    );
}

#[test]
fn loader_entry_rejects_anon_kind() {
    let mut ram = ram();
    let mut mem = SliceMemory::new(BASE, &mut ram).unwrap();
    let (mut fr, mut hw) = (frames(), Rec::default());
    let mut vm = vm(&mut fr, 1);
    let r = vm.install(
        env!(fr, mem, hw),
        0x1_0000_0000,
        PAGE,
        Perm::R,
        Perm::R,
        Kind::Anon,
    );
    assert_eq!(errno(r), EINVAL);
    vm.destroy(&mut fr, &mut hw).unwrap();
    assert_eq!(fr.live_frames(), 0);
}

#[test]
fn granule_mismatch_is_unsupported() {
    let mut fr4: tirol_memory::FrameAllocator<8> = tirol_memory::FrameAllocator::new(
        tirol_memory::Granule::new(12).unwrap(),
        BASE,
        8 * 4096,
        &[],
    )
    .unwrap();
    assert_eq!(fr4.granule().size(), 4096);
    let r = tirol_vmapi::vm::Vm::<4>::new(&mut fr4, 1, PROF);
    assert_eq!(unsup(r.map(|_| ())), "vm_granule");
}
