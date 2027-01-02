use std::process::ExitCode;
use tirol_link_plan::{plan, Request};
use tirol_linker::{load_c05, LoadError};
use tirol_memory::{Action, AddressSpace, FrameAllocator, Granule, HwSink, Layout, SliceMemory};

const IMAGE: &str = "/bin/pair";

#[derive(Default)]
struct Maps(Vec<u64>);
impl HwSink for Maps {
    fn push(&mut self, action: Action) {
        if let Action::Map { va, .. } = action {
            self.0.push(va);
        }
    }
}

fn probe(bytes: &[u8], signed: bool, slide: u64) -> bool {
    let store = &[(IMAGE, bytes)][..];
    let request = Request {
        main: IMAGE,
        slides: &[(IMAGE, slide)],
    };
    let plan = plan(store, &request).unwrap();
    let base = 0x4800_0000;
    let mut ram = vec![0; 32 * 0x4000];
    let mut frames = FrameAllocator::<32>::new(Granule::K16, base, ram.len() as u64, &[]).unwrap();
    let mut mem = SliceMemory::new(base, &mut ram).unwrap();
    let mut space = AddressSpace::<16>::new(
        &mut frames,
        1,
        Layout {
            lo: 1 << 32,
            hi: 1 << 47,
        },
    )
    .unwrap();
    let mut maps = Maps::default();
    let result = load_c05(&plan, store, &mut space, &mut frames, &mut mem, &mut maps);
    let pages = space.mapped_pages();
    let events = maps.0.len();
    print!("v=0 signed={signed} slide={slide:#x} pages={pages} maps={events} ");
    match result {
        Ok(program) => {
            let pc = program.entry_pc;
            println!("loaded pc={pc:#x}");
            !signed && pages > 0 && maps.0.contains(&(pc & !0x3fff))
        }
        Err(LoadError::UnsupportedCommand { image, cmd }) => {
            println!("UnsupportedCommand image={image} cmd={cmd:#x}");
            signed && image == IMAGE && cmd == 0x1d && pages == 0 && events == 0
        }
        Err(error) => {
            println!("unexpected {error:?}");
            false
        }
    }
}

fn main() -> ExitCode {
    let file = std::env::args().nth(1).unwrap();
    assert!(matches!(file.as_str(), "signed" | "unsigned"));
    let bytes = std::fs::read(&file).unwrap();
    let mut pass = true;
    for slide in [0x1_0000_0000, 0x8_0000_c000] {
        pass &= probe(&bytes, file == "signed", slide);
    }
    if pass {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
