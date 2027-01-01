#![forbid(unsafe_code)]

use std::io::{self, BufRead};
use tirol_bsd::{Outcome, TrapFrame};
use tirol_file_io::{Files, Vfs};
use tirol_memory::*;

const PAGE: u64 = 16384;
const BASE: u64 = 0x4000_0000;
const BUF: u64 = PAGE + 512;

struct Host(Vec<Action>);
impl HwSink for Host {
    fn push(&mut self, action: Action) {
        self.0.push(action);
    }
}

// F06-1 test double for the caller's fatal path. No guest process to terminate.
#[derive(Default)]
struct AbortRecorder(Vec<String>);
impl AbortRecorder {
    fn abort(&mut self, case: &str) {
        self.0.push(case.to_owned());
    }
}

fn main() {
    let mut ram = vec![0; 32 * PAGE as usize];
    let mut frames = FrameAllocator::<32>::new(Granule::K16, BASE, ram.len() as u64, &[]).unwrap();
    let mut mem = SliceMemory::new(BASE, &mut ram).unwrap();
    let mut host = Host(Vec::new());
    let layout = Layout { lo: PAGE, hi: 1 << 47 };
    let mut space = AddressSpace::<16>::new(&mut frames, 1, layout).unwrap();
    space.map_zeroed(&mut frames, &mut mem, &mut host, PAGE, PAGE, Perm::RW, Perm::RW).unwrap();
    space.copy_out(&mut mem, PAGE, b"data.bin\0missing\0/\0").unwrap();

    let mut fs = Vfs::new();
    let mut files = Files::new(&mut fs);
    files.seed(b"data.bin", include_bytes!("data.bin")).unwrap();
    let mut calls = AbortRecorder::default();
    for line in io::stdin().lock().lines() {
        let line = line.unwrap();
        let mut fields = line.split_whitespace();
        let name = fields.next().unwrap();
        let mut frame = TrapFrame::default();
        for reg in [16, 0, 1, 2] {
            let arg = match fields.next().unwrap() {
                "data" => PAGE,
                "missing" => PAGE + 9,
                "root" => PAGE + 17,
                "buf" => BUF,
                "unmapped" => PAGE * 2,
                n => n.parse().unwrap(),
            };
            frame.set_x(reg, arg);
        }
        let mut window = [0xa5; 1026];
        space.copy_out(&mut mem, BUF - 1, &window).unwrap();
        if !matches!(files.handle(0x80, &mut frame, &space, &mut mem), Some(Outcome::Resume)) {
            calls.abort(name);
            break;
        }
        space.copy_in(&mem, BUF - 1, &mut window).unwrap();
        print!("{name} {} {} ", u8::from(frame.carry()), frame.x(0));
        for byte in window {
            print!("{byte:02x}");
        }
        println!();
    }
    println!("abort {:?}", calls.0);
}
