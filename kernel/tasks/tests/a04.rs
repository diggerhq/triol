//! Launch the real A04 payloads (built by fixtures/static/build.sh) in the v0 sequence:
//! success, guard_fault, success. Runs only when A04_DIR names their directory; check.sh
//! builds them when LLVM is present and says so when it cannot.
mod common;
use common::*;
use tirol_memory::{Access, Perm, PhysMem, Probe, SliceMemory};
use tirol_tasks::*;

const PC: u64 = 0x1_0000_0190;

fn load(dir: &str, name: &str, len: usize) -> Vec<u8> {
    let b = std::fs::read(format!("{dir}/{name}")).expect("A04 artifact");
    assert_eq!(b.len(), len, "{name}: not the recorded A04 artifact");
    b
}

#[test]
fn a04_sequence() {
    let Ok(dir) = std::env::var("A04_DIR") else {
        eprintln!("A04_DIR unset: A04 launch NOT RUN");
        return;
    };
    let ok = load(&dir, "success.macho", 628);
    let bad = load(&dir, "guard_fault.macho", 440);
    let (mut f, mut ram) = (frames(), ram());
    let mut mem = SliceMemory::new(RAM, &mut ram).unwrap();
    let mut hw = Rec::default();
    let cfg = Config::V0;
    let baseline = f.live_frames();
    for (launch_no, img) in [(1, &ok), (2, &bad), (3, &ok)] {
        let p = tirol_image::parse(img).unwrap();
        let t = launch::<SLOTS>(
            img,
            &p,
            &cfg,
            &CHALLENGE,
            launch_no,
            launch_no as u16,
            &mut A06 {
                frames: &mut f,
                mem: &mut mem,
                hw: &mut hw,
            },
        )
        .unwrap();
        let fr = t.frame();
        assert_eq!((fr.elr_el1, fr.sp_el0, fr.spsr_el1), (PC, cfg.stack_top, 0));
        assert_eq!((fr.x[0], fr.x[1]), (cfg.challenge_va, 16));
        assert!(fr.x[2..].iter().all(|&r| r == 0));
        let s = t.space();
        let (pa, perm) = s.translate(0x1_0000_0000).unwrap();
        assert_eq!(perm, Perm::RX);
        let mut text = vec![0; PAGE as usize];
        mem.read(pa, &mut text).unwrap();
        assert_eq!(&text[..img.len()], &img[..]);
        assert!(text[img.len()..].iter().all(|&b| b == 0));
        assert!(matches!(s.probe(PC, Access::Exec), Probe::Mapped { .. }));
        // guard_fault loads from align_up(sp, 16 KiB) - 32 KiB.
        let probe = cfg.stack_top.next_multiple_of(PAGE) - 2 * PAGE;
        assert_eq!(s.probe(probe, Access::Read), Probe::Guard);
        let mut c = [0; 16];
        s.copy_in(&mem, fr.x[0], &mut c).unwrap();
        assert_eq!(c, CHALLENGE);
        assert_eq!(s.probe(fr.x[0], Access::Write), Probe::Denied);
        let e = t
            .exit(&mut A06 {
                frames: &mut f,
                mem: &mut mem,
                hw: &mut hw,
            })
            .unwrap();
        assert_eq!(e.frames_released, 3, "text, stack, challenge");
        assert_eq!(
            f.live_frames(),
            baseline,
            "launch {launch_no}: CLEAN frame delta"
        );
        assert_eq!(f.live_asids(), 0);
    }
    eprintln!("A04 launch: success, guard_fault, success planned, mapped and released");
}
