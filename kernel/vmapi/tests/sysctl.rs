mod common;
use common::*;
use tirol_memory::SliceMemory;
use tirol_vmapi::errno::*;
use tirol_vmapi::layout::MACOS_ARM64_16K;
use tirol_vmapi::platform::*;
use tirol_vmapi::sysctl::*;
use tirol_vmapi::vm::flags::*;
use tirol_vmapi::{valid_tag, Fail};

fn plat() -> Platform {
    let raw = Raw {
        ctr_el0: 4 << 16,
        id_aa64mmfr0_el1: 1 << 20,
        cntfrq_el0: 62_500_000,
        ncpu: 1,
        memsize: 512 << 20,
    };
    Platform::from_raw(raw, &MACOS_ARM64_16K).unwrap()
}

#[test]
fn platform_from_registers() {
    let p = plat();
    assert_eq!(
        (p.page_size(), p.dcache_line, p.counter_hz),
        (16384, 64, 62_500_000)
    );
    let mut raw = Raw {
        ctr_el0: 0,
        id_aa64mmfr0_el1: 0,
        cntfrq_el0: 1,
        ncpu: 1,
        memsize: 1,
    };
    let r = |raw| Platform::from_raw(raw, &MACOS_ARM64_16K);
    assert_eq!(r(raw), Err(PlatformError::Granule16Absent));
    raw.id_aa64mmfr0_el1 = 2 << 20;
    assert!(r(raw).is_ok());
    raw.id_aa64mmfr0_el1 = 0xf << 20;
    assert_eq!(r(raw), Err(PlatformError::Granule16Absent));
    raw.id_aa64mmfr0_el1 = 1 << 20;
    raw.cntfrq_el0 = 0xffff_ffff_0000_0000;
    assert_eq!(r(raw), Err(PlatformError::NoCounterFrequency));
    raw.cntfrq_el0 = 1;
    raw.ncpu = 0;
    assert_eq!(r(raw), Err(PlatformError::Empty));
    let mut p4 = MACOS_ARM64_16K;
    p4.page_shift = 12;
    raw.ncpu = 1;
    assert_eq!(
        Platform::from_raw(raw, &p4),
        Err(PlatformError::GranuleUnsupported)
    );
}

#[test]
fn values_by_name_and_mib() {
    let p = plat();
    assert_eq!(by_name("hw.pagesize", &p), Ok(Value::Quad(16384)));
    assert_eq!(by_mib(&[6, 7], &p), Ok(Value::Int(16384)));
    assert_eq!(by_name("hw.cachelinesize", &p), Ok(Value::Quad(64)));
    assert_eq!(by_mib(&[6, 16], &p), Ok(Value::Int(64)));
    assert_eq!(by_name("hw.tbfrequency", &p), Ok(Value::Quad(62_500_000)));
    assert_eq!(by_name("hw.memsize", &p), Ok(Value::Quad(512 << 20)));
    assert_eq!(by_mib(&[6, 24], &p), Ok(Value::Quad(512 << 20)));
    assert_eq!(by_name("hw.ncpu", &p), Ok(Value::Int(1)));
    assert_eq!(by_name("hw.logicalcpu_max", &p), Ok(Value::Int(1)));
    assert_eq!(by_name("hw.byteorder", &p), Ok(Value::Int(1234)));
    assert_eq!(by_name("hw.machine", &p), Ok(Value::Str("arm64")));
    assert_eq!(by_name("hw.cputype", &p), Ok(Value::Int(0x0100_000c)));
    assert_eq!(by_mib(&[6], &p), Err(Fail::Errno(EINVAL)));
    assert_eq!(by_mib(&[6; 13], &p), Err(Fail::Errno(EINVAL)));
    assert_eq!(
        by_mib(&[6, 7, 0], &p).unwrap_err().unsupported(),
        Some("sysctl_unknown")
    );
}

#[test]
fn identity_and_unknown_names_are_explicit() {
    let p = plat();
    for (name, tag) in [
        ("hw.model", "sysctl_hw_model"),
        ("hw.cpufamily", "sysctl_hw_cpufamily"),
        ("hw.target", "sysctl_hw_target"),
        ("machdep.cpu.brand_string", "sysctl_cpu_brand"),
        ("kern.ostype", "sysctl_kern_ostype"),
        ("kern.osrelease", "sysctl_kern_osrelease"),
        ("kern.hostname", "sysctl_kern_hostname"),
        ("hw.optional.arm.FEAT_SHA3", "sysctl_unknown"),
    ] {
        let e = by_name(name, &p).unwrap_err();
        assert_eq!(e.unsupported(), Some(tag), "{name}");
        assert_eq!(e.errno(), ENOENT);
    }
    assert_eq!(
        by_mib(&[1, 1], &p).unwrap_err().unsupported(),
        Some("sysctl_kern_ostype")
    );
    for n in names() {
        if let Err(e) = by_name(n, &p) {
            assert!(valid_tag(e.unsupported().unwrap()), "{n}");
        }
    }
}

#[test]
fn size_negotiation() {
    let q = Ok(Value::Quad(16384));
    let r = negotiate(q, false, 0, false);
    assert_eq!((r.copy, r.oldlen, r.result), (None, Some(8), Ok(())));
    let r = negotiate(q, true, 8, false);
    assert_eq!(r.copy.unwrap().as_slice(), &16384u64.to_le_bytes());
    let r = negotiate(q, true, 4, false);
    assert_eq!(r.copy.unwrap().as_slice(), &16384i32.to_le_bytes());
    assert_eq!(r.oldlen, Some(4));
    let r = negotiate(Ok(Value::Quad(1 << 40)), true, 4, false);
    assert_eq!(r.result, Err(Fail::Errno(ERANGE)));
    assert!(r.copy.is_none() && r.oldlen.is_none());
    let r = negotiate(q, true, 6, false);
    assert_eq!(
        (r.copy, r.oldlen, r.result),
        (None, Some(6), Err(Fail::Errno(ENOMEM)))
    );
    let r = negotiate(q, true, 8, true);
    assert!(r.copy.is_some(), "old value is copied before EPERM");
    assert_eq!((r.oldlen, r.result), (None, Err(Fail::Errno(EPERM))));
    let r = negotiate(Ok(Value::Str("arm64")), true, 64, false);
    assert_eq!(r.copy.unwrap().as_slice(), b"arm64\0");
}

#[test]
fn syscalls_copy_through_user_memory() {
    let p = plat();
    let mut ram = ram();
    let mut mem = SliceMemory::new(BASE, &mut ram).unwrap();
    let (mut fr, mut hw) = (frames(), Rec::default());
    let mut vm = vm(&mut fr, 1);
    let u = vm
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
    let (name, lenp, old) = (u, u + 0x100, u + 0x200);
    let sp = vm.space();
    let put = |mem: &mut SliceMemory, va, b: &[u8]| sp.copy_out(mem, va, b).unwrap();
    let get = |mem: &SliceMemory, va, n| {
        let mut b = vec![0u8; n];
        sp.copy_in(mem, va, &mut b).unwrap();
        b
    };
    put(&mut mem, name, b"hw.pagesize");
    put(&mut mem, lenp, &8u64.to_le_bytes());
    sys_sysctlbyname(&p, sp, &mut mem, name, 11, old, lenp, 0).unwrap();
    assert_eq!(get(&mem, old, 8), 16384u64.to_le_bytes());
    assert_eq!(get(&mem, lenp, 8), 8u64.to_le_bytes());

    put(&mut mem, name, &[6, 0, 0, 0, 7, 0, 0, 0]);
    put(&mut mem, lenp, &16u64.to_le_bytes());
    put(&mut mem, old, &[0xEE; 8]);
    sys_sysctl(&p, sp, &mut mem, name, 2, old, lenp, 0).unwrap();
    assert_eq!(get(&mem, old, 8), [0, 0x40, 0, 0, 0xEE, 0xEE, 0xEE, 0xEE]);
    assert_eq!(get(&mem, lenp, 8), 4u64.to_le_bytes());

    // Size query only.
    put(&mut mem, name, b"hw.machine");
    sys_sysctlbyname(&p, sp, &mut mem, name, 10, 0, lenp, 0).unwrap();
    assert_eq!(get(&mem, lenp, 8), 6u64.to_le_bytes());

    let bad = 0x9_0000_0000;
    let r = sys_sysctlbyname(&p, sp, &mut mem, bad, 10, old, lenp, 0);
    assert_eq!(r, Err(Fail::Errno(EFAULT)));
    let r = sys_sysctlbyname(&p, sp, &mut mem, name, 10, bad, lenp, 0);
    assert_eq!(r, Err(Fail::Errno(EFAULT)));
    let r = sys_sysctlbyname(&p, sp, &mut mem, name, 1024, old, lenp, 0);
    assert_eq!(r, Err(Fail::Errno(ENAMETOOLONG)));
    let r = sys_sysctl(&p, sp, &mut mem, name, 1, old, lenp, 0);
    assert_eq!(r, Err(Fail::Errno(EINVAL)));
    put(&mut mem, name, b"hw.model");
    put(&mut mem, lenp, &64u64.to_le_bytes());
    let r = sys_sysctlbyname(&p, sp, &mut mem, name, 8, old, lenp, 0);
    assert_eq!(r.unwrap_err().unsupported(), Some("sysctl_hw_model"));
    assert_eq!(
        get(&mem, lenp, 8),
        64u64.to_le_bytes(),
        "oldlen untouched on ENOENT"
    );
}
