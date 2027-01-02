//! Host tool: `cargo run --example dump -- IMAGE` prints the plan as JSON, or
//! `{"error":"<name>","detail":"..."}` and exit status 2.
use std::io::Write;

fn main() {
    let path = std::env::args().nth(1).expect("usage: dump IMAGE");
    let bytes = std::fs::read(&path).expect("read image");
    let mut out = std::io::stdout().lock();
    match tirol_dyld_fixups::decode(&bytes) {
        Ok(plan) => out
            .write_all(tirol_dyld_fixups::to_json(&plan).as_bytes())
            .unwrap(),
        Err(e) => {
            let detail = format!("{e:?}").replace('\\', "\\\\").replace('"', "\\\"");
            writeln!(
                out,
                "{{\"error\":\"{}\",\"detail\":\"{}\"}}",
                e.name(),
                detail
            )
            .unwrap();
            std::process::exit(2);
        }
    }
}
