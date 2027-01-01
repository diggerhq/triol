//! Host-only test doubles and a tiny JSON reader for the A02 fact sheet.
#![allow(dead_code)]
use tirol_bsd::frame::{SPSR_C, SPSR_EL1};
use tirol_bsd::*;
use tirol_memory::*;

pub const BASE: u64 = 0x4000_0000;
pub const PAGE: u64 = 16 * 1024;
pub const FRAMES: usize = 32;
pub const LAYOUT: Layout = Layout {
    lo: PAGE,
    hi: 1 << 47,
};
/// Two RW pages holding bytes 0..=255 repeated.
pub const BUF: u64 = 0x10_0000;
/// One read-only page holding the 16-byte challenge.
pub const RO: u64 = 0x20_0000;
/// One page mapped with no access.
pub const NONE: u64 = 0x30_0000;
/// A guard page.
pub const GUARD: u64 = 0x40_0000;
/// Never mapped.
pub const UNMAPPED: u64 = 0x50_0000;
pub const PID: i32 = 4242;
pub const CHALLENGE: [u8; 16] = *b"\x00\x01\x7f\x80\xfe\xff\n T0 DATA\x1b";
/// ESR for `svc #imm` from AArch64 (EC 0x15, IL 1).
pub fn esr_svc(imm: u16) -> u64 {
    (0x15 << 26) | (1 << 25) | u64::from(imm)
}

#[derive(Default)]
struct NoHw;
impl HwSink for NoHw {
    fn push(&mut self, _: Action) {}
}

/// Separate stdout/stderr buffers with fixed budgets and a log of begin/end calls.
pub struct Outs {
    pub bytes: [Vec<u8>; 2],
    pub room: [u64; 2],
    pub writes: Vec<(Stream, u64)>,
    open: Option<Stream>,
}
fn ix(s: Stream) -> usize {
    match s {
        Stream::Stdout => 0,
        Stream::Stderr => 1,
    }
}
impl Outs {
    pub fn new(room: u64) -> Outs {
        Outs {
            bytes: [vec![], vec![]],
            room: [room, room],
            writes: vec![],
            open: None,
        }
    }
    pub fn stdout(&self) -> &[u8] {
        &self.bytes[0]
    }
    pub fn stderr(&self) -> &[u8] {
        &self.bytes[1]
    }
}
impl Output for Outs {
    fn room(&self, s: Stream) -> u64 {
        self.room[ix(s)]
    }
    fn begin(&mut self, s: Stream, len: u64) {
        assert!(self.open.is_none());
        assert!(len <= self.room[ix(s)], "sink overflow");
        self.room[ix(s)] -= len;
        self.open = Some(s);
        self.writes.push((s, len));
    }
    fn chunk(&mut self, s: Stream, b: &[u8]) {
        assert_eq!(self.open, Some(s));
        self.bytes[ix(s)].extend_from_slice(b);
    }
    fn end(&mut self, s: Stream) {
        assert_eq!(self.open.take(), Some(s));
    }
}

pub struct Env {
    pub mem: SliceMemory<'static>,
    pub space: AddressSpace<16>,
    pub task: Task,
    pub out: Outs,
    /// The frame as the guest left it before the last call.
    pub last_in: TrapFrame,
}

impl Env {
    pub fn new() -> Env {
        let ram: &'static mut [u8] =
            Box::leak(vec![0xAAu8; FRAMES * PAGE as usize].into_boxed_slice());
        let mut mem = SliceMemory::new(BASE, ram).unwrap();
        let mut frames =
            FrameAllocator::<FRAMES>::new(Granule::K16, BASE, FRAMES as u64 * PAGE, &[]).unwrap();
        let mut hw = NoHw;
        let mut space = AddressSpace::<16>::new(&mut frames, 1, LAYOUT).unwrap();
        space
            .map_zeroed(
                &mut frames,
                &mut mem,
                &mut hw,
                BUF,
                2 * PAGE,
                Perm::RW,
                Perm::RW,
            )
            .unwrap();
        let pattern: Vec<u8> = (0..2 * PAGE).map(|i| i as u8).collect();
        space
            .kernel_write(&mut mem, &mut hw, BUF, &pattern)
            .unwrap();
        space
            .map_zeroed(&mut frames, &mut mem, &mut hw, RO, PAGE, Perm::R, Perm::R)
            .unwrap();
        space
            .kernel_write(&mut mem, &mut hw, RO, &CHALLENGE)
            .unwrap();
        space
            .map_zeroed(
                &mut frames,
                &mut mem,
                &mut hw,
                NONE,
                PAGE,
                Perm::NONE,
                Perm::NONE,
            )
            .unwrap();
        space.map_guard(GUARD, PAGE).unwrap();
        // Frames stay owned by the leaked space: the test ends with the process.
        Env {
            mem,
            space,
            task: Task::new(Pid::new(PID).unwrap()),
            out: Outs::new(1 << 20),
            last_in: TrapFrame::default(),
        }
    }

    /// Run `svc #imm` with x16 and x0..x2; every other register carries a sentinel.
    pub fn svc_imm(
        &mut self,
        imm: u16,
        x16: u64,
        args: &[u64],
        carry: bool,
    ) -> (Outcome, TrapFrame) {
        let mut f = sentinel_frame();
        for (i, a) in args.iter().enumerate() {
            f.set_x(i, *a);
        }
        f.set_x(16, x16);
        if carry {
            f.w[SPSR_EL1] |= SPSR_C;
        }
        self.last_in = f;
        let diag = Diagnostics {
            esr: esr_svc(imm),
            far: 0,
        };
        let o = handle_svc(
            &mut self.task,
            &self.space,
            &self.mem,
            &mut self.out,
            &mut f,
            diag,
        );
        (o, f)
    }
    pub fn svc(&mut self, x16: u64, args: &[u64]) -> (Outcome, TrapFrame) {
        self.svc_imm(0x80, x16, args, false)
    }
}

/// Frame with xN = 0x5e00 + N, sp/elr/spsr sentinels (EL0t, NZV set, C clear).
pub fn sentinel_frame() -> TrapFrame {
    let mut f = TrapFrame::default();
    for n in 0..31 {
        f.w[n] = 0x5e00 + n as u64;
    }
    f.w[31] = 0x7fff_0000;
    f.w[32] = 0x1_0000_4004;
    f.w[33] = 0xd000_0000; // N Z V set, C (bit 29) clear, EL0t
    f
}

/// Registers other than x0, x1 and the C bit must be untouched by a call.
pub fn assert_only_results_changed(before: &TrapFrame, after: &TrapFrame) {
    for n in 2..34 {
        if n == SPSR_EL1 {
            assert_eq!(before.w[n] & !SPSR_C, after.w[n] & !SPSR_C, "spsr bits");
        } else {
            assert_eq!(before.w[n], after.w[n], "word {n}");
        }
    }
}

// ---- minimal JSON (tests only; the kernel needs no parser) ----

#[derive(Debug, Clone, PartialEq)]
pub enum J {
    Null,
    Bool(bool),
    Num(i128),
    Str(String),
    Arr(Vec<J>),
    Obj(Vec<(String, J)>),
}

impl J {
    pub fn get(&self, k: &str) -> Option<&J> {
        match self {
            J::Obj(m) => m.iter().find(|(kk, _)| kk == k).map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn at(&self, k: &str) -> &J {
        self.get(k).unwrap_or_else(|| panic!("missing {k}"))
    }
    pub fn arr(&self) -> &[J] {
        match self {
            J::Arr(a) => a,
            _ => panic!("not an array: {self:?}"),
        }
    }
    pub fn str(&self) -> &str {
        match self {
            J::Str(s) => s,
            _ => panic!("not a string: {self:?}"),
        }
    }
    pub fn num(&self) -> i128 {
        match self {
            J::Num(n) => *n,
            _ => panic!("not an integer: {self:?}"),
        }
    }
}

pub fn parse(s: &str) -> J {
    let b = s.as_bytes();
    let mut i = 0;
    let v = value(b, &mut i);
    ws(b, &mut i);
    assert_eq!(i, b.len(), "trailing JSON");
    v
}

fn ws(b: &[u8], i: &mut usize) {
    while *i < b.len() && b[*i].is_ascii_whitespace() {
        *i += 1;
    }
}

fn value(b: &[u8], i: &mut usize) -> J {
    ws(b, i);
    match b[*i] {
        b'{' => {
            *i += 1;
            let mut m = vec![];
            ws(b, i);
            if b[*i] == b'}' {
                *i += 1;
                return J::Obj(m);
            }
            loop {
                ws(b, i);
                let k = string(b, i);
                ws(b, i);
                assert_eq!(b[*i], b':');
                *i += 1;
                m.push((k, value(b, i)));
                ws(b, i);
                *i += 1;
                if b[*i - 1] == b'}' {
                    return J::Obj(m);
                }
                assert_eq!(b[*i - 1], b',');
            }
        }
        b'[' => {
            *i += 1;
            let mut a = vec![];
            ws(b, i);
            if b[*i] == b']' {
                *i += 1;
                return J::Arr(a);
            }
            loop {
                a.push(value(b, i));
                ws(b, i);
                *i += 1;
                if b[*i - 1] == b']' {
                    return J::Arr(a);
                }
                assert_eq!(b[*i - 1], b',');
            }
        }
        b'"' => J::Str(string(b, i)),
        b't' => lit(b, i, "true", J::Bool(true)),
        b'f' => lit(b, i, "false", J::Bool(false)),
        b'n' => lit(b, i, "null", J::Null),
        _ => {
            let st = *i;
            while *i < b.len() && (b[*i] == b'-' || b[*i].is_ascii_digit()) {
                *i += 1;
            }
            assert!(
                *i >= b.len() || !matches!(b[*i], b'.' | b'e' | b'E'),
                "non-integer number"
            );
            J::Num(std::str::from_utf8(&b[st..*i]).unwrap().parse().unwrap())
        }
    }
}

fn lit(b: &[u8], i: &mut usize, w: &str, v: J) -> J {
    assert!(b[*i..].starts_with(w.as_bytes()));
    *i += w.len();
    v
}

fn string(b: &[u8], i: &mut usize) -> String {
    assert_eq!(b[*i], b'"');
    *i += 1;
    let mut s = String::new();
    loop {
        match b[*i] {
            b'"' => {
                *i += 1;
                return s;
            }
            b'\\' => {
                *i += 1;
                match b[*i] {
                    b'n' => s.push('\n'),
                    b't' => s.push('\t'),
                    b'u' => {
                        let h = std::str::from_utf8(&b[*i + 1..*i + 5]).unwrap();
                        s.push(char::from_u32(u32::from_str_radix(h, 16).unwrap()).unwrap());
                        *i += 4;
                    }
                    c => s.push(c as char),
                }
                *i += 1;
            }
            _ => {
                let st = *i;
                while b[*i] != b'"' && b[*i] != b'\\' {
                    *i += 1;
                }
                s.push_str(std::str::from_utf8(&b[st..*i]).unwrap());
            }
        }
    }
}
