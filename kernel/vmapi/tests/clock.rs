mod common;
use common::*;
use tirol_memory::SliceMemory;
use tirol_vmapi::clock::*;
use tirol_vmapi::errno::*;
use tirol_vmapi::vm::flags::*;
use tirol_vmapi::Fail;

struct Seq(Vec<u64>, usize);
impl Counter for Seq {
    fn ticks(&mut self) -> u64 {
        let t = self.0[self.1.min(self.0.len() - 1)];
        self.1 += 1;
        t
    }
}

#[test]
fn timebase_is_reduced_from_measured_frequency() {
    assert_eq!(
        timebase(62_500_000).unwrap(),
        Timebase {
            numer: 16,
            denom: 1
        }
    );
    assert_eq!(
        timebase(1_000_000_000).unwrap(),
        Timebase { numer: 1, denom: 1 }
    );
    assert_eq!(
        timebase(24_000_000).unwrap(),
        Timebase {
            numer: 125,
            denom: 3
        }
    );
    assert_eq!(
        timebase(0).unwrap_err().unsupported(),
        Some("clock_timebase")
    );
    // Prime above u32::MAX: denominator cannot be represented.
    assert_eq!(
        timebase(4_294_967_311).unwrap_err().unsupported(),
        Some("clock_timebase")
    );
}

#[test]
fn absolute_time_is_monotonic_or_reported() {
    let mut c = Clock::new(Seq(vec![5, 10, 10, 7], 0), 62_500_000, None).unwrap();
    assert_eq!(c.absolute().unwrap(), 5);
    assert_eq!(c.absolute().unwrap(), 10);
    assert_eq!(c.absolute().unwrap(), 10);
    let e = c.absolute().unwrap_err();
    assert_eq!(e.unsupported(), Some("clock_not_monotonic"));
    assert_eq!(c.ticks_to_ns(62_500_000), 1_000_000_000);
    assert_eq!(c.ticks_to_ns(u64::MAX), u64::MAX, "saturates, never wraps");
}

#[test]
fn gettimeofday_writes_each_pointer() {
    let mut ram = ram();
    let mut mem = SliceMemory::new(BASE, &mut ram).unwrap();
    let (mut fr, mut hw) = (frames(), Rec::default());
    let mut vm = vm(&mut fr, 1);
    let buf = vm
        .mmap(
            env!(fr, mem, hw),
            0,
            PAGE,
            PROT_READ | PROT_WRITE,
            MAP_ANON | MAP_PRIVATE,
            -1,
            0,
        )
        .unwrap();
    vm.space().copy_out(&mut mem, buf, &[0xEE; 64]).unwrap();
    let wall = WallAnchor {
        unix_secs: 1_800_000_000,
        at: 1000,
    };
    let hz = 62_500_000;
    let mut c = Clock::new(Seq(vec![1000 + 3 * hz + hz / 4], 0), hz, Some(wall)).unwrap();
    c.sys_gettimeofday(vm.space(), &mut mem, buf, buf + 16, buf + 24)
        .unwrap();
    let mut b = [0u8; 40];
    vm.space().copy_in(&mem, buf, &mut b).unwrap();
    assert_eq!(
        i64::from_le_bytes(b[0..8].try_into().unwrap()),
        1_800_000_003
    );
    assert_eq!(i32::from_le_bytes(b[8..12].try_into().unwrap()), 250_000);
    assert_eq!(&b[12..24], &[0u8; 12], "pad and timezone are zero");
    assert_eq!(
        u64::from_le_bytes(b[24..32].try_into().unwrap()),
        1000 + 3 * hz + hz / 4
    );
    assert_eq!(&b[32..40], &[0xEE; 8], "nothing written past the mach time");

    let bad = 0x9_0000_0000;
    assert_eq!(
        c.sys_gettimeofday(vm.space(), &mut mem, bad, 0, 0),
        Err(Fail::Errno(EFAULT))
    );
    assert_eq!(
        c.sys_gettimeofday(vm.space(), &mut mem, 0, bad, 0),
        Err(Fail::Errno(EFAULT))
    );
}

#[test]
fn wall_time_without_rtc_is_unsupported_and_seconds_narrow_like_reference() {
    let mut ram = ram();
    let mut mem = SliceMemory::new(BASE, &mut ram).unwrap();
    let (mut fr, mut hw) = (frames(), Rec::default());
    let mut vm = vm(&mut fr, 1);
    let buf = vm
        .mmap(
            env!(fr, mem, hw),
            0,
            PAGE,
            PROT_READ | PROT_WRITE,
            MAP_ANON | MAP_PRIVATE,
            -1,
            0,
        )
        .unwrap();
    let mut c = Clock::new(Seq(vec![7], 0), 1_000_000_000, None).unwrap();
    let e = c
        .sys_gettimeofday(vm.space(), &mut mem, buf, 0, 0)
        .unwrap_err();
    assert_eq!(e.unsupported(), Some("clock_wall"));
    c.sys_gettimeofday(vm.space(), &mut mem, 0, 0, buf).unwrap();

    let wall = WallAnchor {
        unix_secs: (1 << 32) + 5,
        at: 0,
    };
    let c = Clock::new(Seq(vec![0], 0), 1_000_000_000, Some(wall)).unwrap();
    assert_eq!(c.wall_at(0).unwrap().sec, 5);
}
