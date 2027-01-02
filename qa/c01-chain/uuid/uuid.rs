// Host integration test installed only into the temporary C03 snapshot.
mod common;
use common::*;
use std::{env, fs, path::Path};
use tirol_link_plan::{plan, Request};
use tirol_linker::{load, LoadError};
use tirol_memory::SliceMemory;

fn read_case(root: &Path, name: &str) -> Case {
    [MAIN, TWO, LIB]
        .into_iter()
        .map(|path| {
            let file = Path::new(path).file_name().unwrap();
            (path.to_owned(), fs::read(root.join(name).join(file)).unwrap())
        })
        .collect()
}

#[test]
fn verdicts() {
    let dir = env::var("UUID_CASES").unwrap();
    let root = Path::new(&dir);
    let slides = [(MAIN, 0), (TWO, 0x3_0000_0000), (LIB, 0x2_0000_0000)];
    let mut outcomes = String::new();
    for line in env::var("UUID_RECIPES").unwrap().lines() {
        let mut fields = line.split_whitespace();
        let name = fields.next().unwrap();
        let source = read_case(root, fields.next().unwrap());
        let mut p = plan(&store(&source)[..], &Request { main: MAIN, slides: &slides })
            .unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let ignored = &mut p.images[0].ignored;
        match fields.next().unwrap() {
            "none" => (),
            "omit" => assert_eq!(ignored.pop(), Some(0x1b)),
            "insert" => {
                assert!(!ignored.contains(&0x1b));
                ignored.push(0x1b);
            }
            "reorder" => {
                let last = ignored.len() - 1;
                assert_eq!(ignored[last], 0x1b);
                assert_ne!(ignored[0], ignored[last]);
                ignored.swap(0, last);
            }
            _ => panic!("unknown plan edit"),
        }

        let images = read_case(root, name);
        let mut m = Machine::new();
        let mut space = m.space();
        let before = m.frames.live_frames();
        let mut mem = SliceMemory::new(RAM_BASE, &mut m.ram).unwrap();
        let result = load(
            &p, &store(&images)[..], &mut space, &mut m.frames, &mut mem, &mut m.hw,
        );
        let verdict = match result {
            Ok(_) => "accept",
            Err(e @ LoadError::Image { .. }) => {
                assert_eq!(space.mapped_pages(), 0);
                assert_eq!(m.frames.live_frames(), before);
                assert!(m.hw.0.is_empty());
                e.reason()
            }
            Err(e) => panic!("{name}: unexpected failure {e:?}"),
        };
        space.destroy(&mut m.frames, &mut m.hw).unwrap();
        assert_eq!(m.frames.live_frames(), 0);
        outcomes.push_str(&format!("{name} {verdict}\n"));
    }
    fs::write(env::var("UUID_RESULTS").unwrap(), outcomes).unwrap();
}
