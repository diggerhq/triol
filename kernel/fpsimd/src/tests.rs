use super::*;

#[test]
fn layout_matches_assembly_literals() {
    let src = include_str!("fpsimd.S");
    assert!(src.contains(&format!("tirol_fpsimd_off_fpcr, {OFF_FPCR}")));
    assert!(src.contains(&format!("tirol_fpsimd_off_fpsr, {OFF_FPSR}")));
    assert!(src.contains(&format!("tirol_fpsimd_state_size, {STATE_SIZE}")));
    for op in ["str", "ldr"] {
        assert!(src.contains(&format!("{op}     x1, [x0, #{OFF_FPCR}]")));
        assert!(src.contains(&format!("{op}     x2, [x0, #{OFF_FPSR}]")));
    }
}

#[test]
fn assembly_moves_every_register_both_ways() {
    let src = include_str!("fpsimd.S");
    let body = |from: &str, to: &str| {
        let s = src.find(from).unwrap();
        let e = src[s..].find(to).unwrap() + s;
        src[s..e].to_string()
    };
    let save = body("tirol_fpsimd_save:", ".size   tirol_fpsimd_save");
    let restore = body("tirol_fpsimd_restore:", ".size   tirol_fpsimd_restore");
    // Drop the negative-control branch before checking the normal path.
    let restore = {
        let s = restore.find(".ifdef").unwrap();
        let m = restore.find(".else").unwrap();
        format!("{}{}", &restore[..s], &restore[m..])
    };
    for p in 0..16 {
        let (a, b) = (2 * p, 2 * p + 1);
        let off = 32 * p;
        assert!(
            save.contains(&format!("stp     q{a}, q{b}, [x0, #{off}]")),
            "save q{a}"
        );
        assert!(
            restore.contains(&format!("ldp     q{a}, q{b}, [x0, #{off}]")),
            "restore q{a}"
        );
    }
    assert!(save.contains("mrs     x1, fpcr") && save.contains("mrs     x2, fpsr"));
    assert!(restore.contains("msr     fpcr, x1") && restore.contains("msr     fpsr, x2"));
    // No stack use, no registers beyond the scratch set.
    for r in ["sp", "x3", "x4", "x19", "x29", "x30"] {
        assert!(!save.contains(r) && !restore.contains(r), "{r} used");
    }
}

#[test]
fn first_diff_names_the_register() {
    let a = pattern(0);
    assert_eq!(a.first_diff(&a), None);
    let mut b = a;
    b.v[13] ^= 1 << 127;
    assert_eq!(a.first_diff(&b), Some(Reg::V(13)));
    assert_eq!(Reg::V(13).to_string(), "v13");
    let mut c = a;
    c.fpcr = 0;
    assert_eq!(a.first_diff(&c), Some(Reg::Fpcr));
    let mut d = a;
    d.fpsr = 0;
    assert_eq!(a.first_diff(&d), Some(Reg::Fpsr));
    // V registers are reported before control registers.
    c.v[31] = 0;
    assert_eq!(a.first_diff(&c), Some(Reg::V(31)));
}

#[test]
fn patterns_are_distinct_everywhere() {
    let (a, b) = (pattern(0), pattern(1));
    for n in 0..32 {
        assert_ne!(a.v[n], b.v[n]);
        assert_ne!(a.v[n], 0);
        for m in 0..n {
            assert_ne!(a.v[n], a.v[m]);
        }
        // Both halves and all 16 bytes carry the register number or seed.
        assert_ne!(a.v[n] >> 64, a.v[n] & u128::from(u64::MAX));
    }
    assert_ne!(a.fpcr, b.fpcr);
    assert_ne!(a.fpsr, b.fpsr);
    assert_ne!(a, FpState::INITIAL);
}

#[test]
fn fpen_encoding() {
    assert_eq!(Fpen::from_cpacr(0), Fpen::TrapAll);
    assert_eq!(Fpen::from_cpacr(1 << 20), Fpen::El1Only);
    assert_eq!(Fpen::from_cpacr(2 << 20), Fpen::TrapAll);
    assert_eq!(Fpen::from_cpacr(3 << 20), Fpen::None);
    // Other CPACR bits (ZEN 17:16, SMEN 25:24, TTA 28) are kept as they were.
    let other = (3 << 16) | (1 << 28) | 0xff;
    assert_eq!(Fpen::None.apply(other), other | (3 << 20));
    assert_eq!(Fpen::El1Only.apply(other | (3 << 20)), other | (1 << 20));
    assert_eq!(Fpen::TrapAll.apply(u64::MAX), u64::MAX & !(3 << 20));
    assert!(Fpen::None.el0_allowed());
    assert!(!Fpen::El1Only.el0_allowed() && !Fpen::TrapAll.el0_allowed());
}

#[test]
fn initial_state_is_clean() {
    let s = FpState::INITIAL;
    assert!(s.v.iter().all(|&v| v == 0));
    assert_eq!((s.fpcr, s.fpsr), (0, 0));
}
