//! Replays a launch-shaped scenario and compares its JSON trace with `vectors/v0.json`.
//! Regenerate only on purpose: `TIROL_WRITE_VECTOR=1 cargo test --test vector`, and review the diff.
mod common;
use common::*;
use std::fmt::Write;
use tirol_memory::*;

fn hex(x: u64) -> String {
    format!("\"{x:x}\"")
}
fn err(r: &Result<()>) -> &'static str {
    match r {
        Ok(()) => "ok",
        Err(Error::Range) => "range",
        Err(Error::Protection) => "protection",
        Err(Error::OutOfMemory) => "out_of_memory",
        Err(Error::Unsupported) => "unsupported",
    }
}
fn action(a: &Action) -> String {
    match *a {
        Action::Map { asid, va, pa, perm } => {
            format!("[\"map\",{asid},{},{},{}]", hex(va), hex(pa), perm.bits())
        }
        Action::Protect { asid, va, perm } => {
            format!("[\"protect\",{asid},{},{}]", hex(va), perm.bits())
        }
        Action::Unmap { asid, va } => format!("[\"unmap\",{asid},{}]", hex(va)),
        Action::InvalidateVa { asid, va } => format!("[\"invalidate_va\",{asid},{}]", hex(va)),
        Action::InvalidateAsid { asid } => format!("[\"invalidate_asid\",{asid}]"),
        Action::SyncInstructions { asid, va, len } => {
            format!("[\"sync_instructions\",{asid},{},{}]", hex(va), hex(len))
        }
        Action::Barrier => "[\"barrier\"]".into(),
        Action::FrameReleased { pa } => format!("[\"frame_released\",{}]", hex(pa)),
    }
}

struct Trace {
    out: String,
    first: bool,
}
impl Trace {
    fn step(&mut self, op: &str, r: Result<()>, h: &mut Rec, live: usize) {
        let acts: Vec<String> = h.0.drain(..).map(|a| action(&a)).collect();
        let sep = if self.first { "" } else { "," };
        self.first = false;
        write!(self.out, "{sep}\n    {{\"op\":\"{op}\",\"result\":\"{}\",\"live_frames\":{live},\"actions\":[{}]}}", err(&r), acts.join(",")).unwrap();
    }
}

#[test]
fn vector_v0() {
    let text = 0x4000u64 * 4; // 0x10000
    let data = text + 0x10 * PAGE;
    let top = 0x1_0000_0000u64;
    let mut r = ram();
    let mut m = SliceMemory::new(BASE, &mut r).unwrap();
    let mut f = FrameAllocator::<FRAMES>::new(
        Granule::K16,
        BASE,
        FRAMES as u64 * PAGE,
        &[(BASE, 0x2000), (BASE + PAGE, PAGE)],
    )
    .unwrap();
    let mut h = Rec::default();
    let mut t = Trace {
        out: String::new(),
        first: true,
    };
    let mut s = AddressSpace::<16>::new(&mut f, 1, LAYOUT).unwrap();

    let r = s.map_zeroed(&mut f, &mut m, &mut h, text, PAGE, Perm::RW, Perm::RX);
    t.step("map text rw max rx", r, &mut h, f.live_frames());
    let r = s.map_zeroed(&mut f, &mut m, &mut h, text, PAGE, Perm::R, Perm::RX);
    t.step("map text r max rx", r, &mut h, f.live_frames());
    let r = s.copy_out(&mut m, text, &[0xd4, 0x00, 0x10, 0x01]);
    t.step("copy_out text while r", r, &mut h, f.live_frames());
    let r = s.kernel_write(&mut m, &mut h, text, &[0x01, 0x10, 0x00, 0xd4]);
    t.step("kernel_write text", r, &mut h, f.live_frames());
    let r = s.map_zeroed(&mut f, &mut m, &mut h, data, PAGE, Perm::RW, Perm::RW);
    t.step("map challenge rw", r, &mut h, f.live_frames());
    let r = s.copy_out(&mut m, data, &[0x5a; 16]);
    t.step("copy_out challenge", r, &mut h, f.live_frames());
    let r = s.protect(&mut h, data, PAGE, Perm::R);
    t.step("protect challenge r", r, &mut h, f.live_frames());
    let r = s.protect(&mut h, text, PAGE, Perm::RX);
    t.step("protect text rx", r, &mut h, f.live_frames());
    let r = s.map_zeroed(&mut f, &mut m, &mut h, top - PAGE, PAGE, Perm::RW, Perm::RW);
    t.step("map stack", r, &mut h, f.live_frames());
    let r = s.map_guard(top - 2 * PAGE, PAGE);
    t.step("map guard", r, &mut h, f.live_frames());
    let r = match s.probe(top - 2 * PAGE, Access::Read) {
        Probe::Guard => Ok(()),
        _ => Err(Error::Unsupported),
    };
    t.step("probe sp-2p is guard", r, &mut h, f.live_frames());
    let r = s.copy_out(&mut m, top - PAGE - 8, &[0; 16]);
    t.step("copy_out into guard", r, &mut h, f.live_frames());
    let r = s.map_zeroed(
        &mut f,
        &mut m,
        &mut h,
        u64::MAX - PAGE + 1,
        2 * PAGE,
        Perm::RW,
        Perm::RW,
    );
    t.step("map wrapping span", r, &mut h, f.live_frames());
    let r = s.map_zeroed(
        &mut f,
        &mut m,
        &mut h,
        data + PAGE,
        40 * PAGE,
        Perm::RW,
        Perm::RW,
    );
    t.step("map beyond capacity", r, &mut h, f.live_frames());
    let r = s.unmap(&mut f, &mut h, data, PAGE);
    t.step("unmap challenge", r, &mut h, f.live_frames());
    let r = s.destroy(&mut f, &mut h);
    t.step("destroy", r, &mut h, f.live_frames());

    let json = format!(
        "{{\n  \"v\":0,\n  \"ticket\":\"A06\",\n  \"page_shift\":14,\n  \"ram\":[{},{}],\n  \"reserved\":[[{},{}],[{},{}]],\n  \"perm_bits\":\"r=1 w=2 x=4\",\n  \"steps\":[{}\n  ]\n}}\n",
        hex(BASE), hex(FRAMES as u64 * PAGE), hex(BASE), hex(0x2000), hex(BASE + PAGE), hex(PAGE), t.out
    );
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/vectors/v0.json");
    if std::env::var_os("TIROL_WRITE_VECTOR").is_some() {
        std::fs::write(path, &json).unwrap();
    }
    let want = std::fs::read_to_string(path).expect("vectors/v0.json missing");
    assert_eq!(json, want, "trace differs from the reference vector");
}
