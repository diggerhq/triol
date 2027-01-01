//! `trace FILE...`: replay trace files (SEMANTICS.md section 10) and print
//! their output; with several files each is preceded by `== <basename>`.

use std::process::ExitCode;

fn main() -> ExitCode {
    let files: Vec<String> = std::env::args().skip(1).collect();
    if files.is_empty() {
        eprintln!("usage: trace FILE.trace...");
        return ExitCode::from(2);
    }
    for f in &files {
        let text = match std::fs::read_to_string(f) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("{f}: {e}");
                return ExitCode::from(2);
            }
        };
        if files.len() > 1 {
            let base = std::path::Path::new(f)
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            println!("== {base}");
        }
        match tirol_kevent_ext::trace::run(&text) {
            Ok(out) => print!("{out}"),
            Err(e) => {
                eprintln!("{f}: {e}");
                return ExitCode::from(1);
            }
        }
    }
    ExitCode::SUCCESS
}
