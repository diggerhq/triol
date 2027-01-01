//! Host simulation of the X03 guest run: same shell, same stub host, same
//! replay loop; a Vec stands in for ramfb.
//!
//! Usage: `x03-sim INPUT_PAGE OUT_DIR`. INPUT_PAGE is what the runner loads at
//! 0x41000000: 16 challenge bytes, then the v0 input script. Writes
//! `OUT_DIR/records.txt` (the serial records, one per line, prefixed by
//! `T0 BOOT 14` like the guest) and `OUT_DIR/ck-<id>.ppm` per checkpoint.

use std::io::Write;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: x03-sim INPUT_PAGE OUT_DIR");
        std::process::exit(2);
    }
    let page = std::fs::read(&args[1]).expect("read input page");
    let out_dir = std::path::PathBuf::from(&args[2]);
    std::fs::create_dir_all(&out_dir).expect("out dir");
    let mut lines = vec![String::from("T0 BOOT 14")];
    if page.len() < 16 {
        lines.push(String::from("T0 PANIC INPUT_SHORT"));
        write_records(&out_dir, &lines);
        std::process::exit(1);
    }
    let challenge: [u8; 16] = page[..16].try_into().unwrap();
    let events = match tirol_shell::input::parse(&page[16..]) {
        Ok(e) => e,
        Err(e) => {
            lines.push(format!("T0 PANIC {}", e.name()));
            write_records(&out_dir, &lines);
            std::process::exit(1);
        }
    };
    let mut px = vec![0u32; tirol_shell::layout::WIDTH * tirol_shell::layout::HEIGHT];
    let recs = tirol_shell_x01_stub::Records::default();
    let mut frames = Vec::new();
    tirol_shell_x01_stub::run(
        &events,
        &challenge,
        &mut px,
        &recs,
        |l| lines.extend(l),
        |id, px| frames.push((id, px.to_vec())),
    );
    for (id, px) in frames {
        let mut f = std::fs::File::create(out_dir.join(format!("ck-{id}.ppm"))).unwrap();
        let (w, h) = (tirol_shell::layout::WIDTH, tirol_shell::layout::HEIGHT);
        write!(f, "P6\n{w} {h}\n255\n").unwrap();
        let mut b = Vec::with_capacity(w * h * 3);
        for p in px {
            b.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, p as u8]);
        }
        f.write_all(&b).unwrap();
    }
    write_records(&out_dir, &lines);
}

fn write_records(dir: &std::path::Path, lines: &[String]) {
    let mut s = lines.join("\n");
    s.push('\n');
    std::fs::write(dir.join("records.txt"), s).expect("write records");
}
