//! Machine-readable vector: the launch of the three-segment test image, its entry frame,
//! resulting pages and the full A06 action trace, then the exit trace. Compared with
//! vectors/v0.json; rewritten only with TIROL_WRITE_VECTOR=1 (review the diff if you do).
mod common;
use common::*;
use std::fmt::Write;
use tirol_memory::{Action, SliceMemory};
use tirol_tasks::*;

fn fnv(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf2_9ce4_8422_2325, |h, &x| {
        (h ^ x as u64).wrapping_mul(0x100_0000_01b3)
    })
}

fn act(a: &Action) -> String {
    match *a {
        Action::Map { asid, va, pa, perm } => {
            format!(
                r#"{{"op":"map","asid":{asid},"va":"{va:x}","pa":"{pa:x}","perm":{}}}"#,
                perm.bits()
            )
        }
        Action::Protect { asid, va, perm } => {
            format!(
                r#"{{"op":"protect","asid":{asid},"va":"{va:x}","perm":{}}}"#,
                perm.bits()
            )
        }
        Action::Unmap { asid, va } => format!(r#"{{"op":"unmap","asid":{asid},"va":"{va:x}"}}"#),
        Action::InvalidateVa { asid, va } => {
            format!(r#"{{"op":"inval_va","asid":{asid},"va":"{va:x}"}}"#)
        }
        Action::InvalidateAsid { asid } => format!(r#"{{"op":"inval_asid","asid":{asid}}}"#),
        Action::SyncInstructions { asid, va, len } => {
            format!(r#"{{"op":"sync_i","asid":{asid},"va":"{va:x}","len":"{len:x}"}}"#)
        }
        Action::Barrier => r#"{"op":"barrier"}"#.into(),
        Action::FrameReleased { pa } => format!(r#"{{"op":"release","pa":"{pa:x}"}}"#),
    }
}

#[test]
fn vector_v0() {
    let img = image_three(false);
    let p = plan(&img);
    let cfg = Config::V0;
    let (mut f, mut ram) = (frames(), ram());
    let mut mem = SliceMemory::new(RAM, &mut ram).unwrap();
    let mut hw = Rec::default();
    let t = launch::<SLOTS>(
        &img,
        &p,
        &cfg,
        &CHALLENGE,
        7,
        3,
        &mut A06 {
            frames: &mut f,
            mem: &mut mem,
            hw: &mut hw,
        },
    )
    .unwrap();
    let mut s = String::new();
    writeln!(s, "{{\n \"v\": 0,").unwrap();
    writeln!(s, " \"input\": {{\"image_len\": \"{:x}\", \"image_fnv1a64\": \"{:016x}\", \"pid\": 7, \"asid\": 3, \"challenge\": \"{}\",", img.len(), fnv(&img), CHALLENGE.iter().map(|b| format!("{b:02x}")).collect::<String>()).unwrap();
    writeln!(s, "  \"window\": [\"{:x}\", \"{:x}\"], \"stack_top\": \"{:x}\", \"challenge_va\": \"{:x}\", \"max_pages\": {},", cfg.window.lo, cfg.window.hi, cfg.stack_top, cfg.challenge_va, cfg.max_pages).unwrap();
    let segs: Vec<String> = p
        .segments()
        .iter()
        .map(|g| format!(r#"{{"file_offset":"{:x}","file_size":"{:x}","va":"{:x}","memory_size":"{:x}","initial":{},"maximum":{}}}"#, g.file_offset, g.file_size, g.va, g.memory_size, g.initial, g.maximum))
        .collect();
    writeln!(
        s,
        "  \"pc\": \"{:x}\", \"segments\": [{}]}},",
        p.pc(),
        segs.join(",")
    )
    .unwrap();
    let words: Vec<String> = t
        .frame()
        .words()
        .iter()
        .map(|w| format!("\"{w:x}\""))
        .collect();
    writeln!(s, " \"frame\": [{}],", words.join(",")).unwrap();
    writeln!(
        s,
        " \"launch_trace\": [\n  {}\n ],",
        hw.0.iter().map(act).collect::<Vec<_>>().join(",\n  ")
    )
    .unwrap();
    hw.0.clear();
    let e = t
        .exit(&mut A06 {
            frames: &mut f,
            mem: &mut mem,
            hw: &mut hw,
        })
        .unwrap();
    let closed: Vec<String> = e.closed[..e.closed_count]
        .iter()
        .map(|c| c.to_string())
        .collect();
    writeln!(
        s,
        " \"exit\": {{\"closed\": [{}], \"frames_released\": {}, \"handles_left\": {}, \"live_frames_after\": {}}},",
        closed.join(","),
        e.frames_released,
        e.handles_left,
        f.live_frames()
    )
    .unwrap();
    writeln!(
        s,
        " \"exit_trace\": [\n  {}\n ]\n}}",
        hw.0.iter().map(act).collect::<Vec<_>>().join(",\n  ")
    )
    .unwrap();

    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/vectors/v0.json");
    if std::env::var_os("TIROL_WRITE_VECTOR").is_some() {
        std::fs::create_dir_all(concat!(env!("CARGO_MANIFEST_DIR"), "/vectors")).unwrap();
        std::fs::write(path, &s).unwrap();
    }
    let want = std::fs::read_to_string(path).expect("vectors/v0.json");
    assert_eq!(s, want, "launch trace differs from vectors/v0.json");
}
