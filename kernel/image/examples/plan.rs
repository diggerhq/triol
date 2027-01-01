//! Host adapter: parse Mach-O files (for example A04 artifacts under
//! fixtures/static/) and print one v0 SegmentPlan JSON record per file.
//!
//!     cargo run --locked --offline --example plan -- FILE...
//!
//! The `expect` object has the same shape as in vectors/v0.json. The exit
//! status is 0 only if every file produced a plan. Host-only; the kernel
//! crate itself stays no_std and never sees JSON.
use std::{env, fs, process::ExitCode};
use tirol_image::{parse, Error, SegmentPlan};

fn expect(r: &Result<SegmentPlan, Error>) -> String {
    match r {
        Ok(p) => {
            let segs: Vec<String> = p
                .segments()
                .iter()
                .map(|s| {
                    format!(
                        "{{\"file_offset\":\"{:x}\",\"file_size\":\"{:x}\",\"va\":\"{:x}\",\"memory_size\":\"{:x}\",\"initial\":{},\"maximum\":{}}}",
                        s.file_offset, s.file_size, s.va, s.memory_size, s.initial, s.maximum
                    )
                })
                .collect();
            format!(
                "{{\"ok\":{{\"cpu\":\"{:08x}\",\"image_kind\":{},\"entry_kind\":{},\"pc\":\"{:x}\",\"segments\":[{}]}}}}",
                SegmentPlan::CPU,
                SegmentPlan::IMAGE_KIND,
                SegmentPlan::ENTRY_KIND,
                p.pc(),
                segs.join(",")
            )
        }
        Err(Error::UnsupportedCommand(c)) => {
            format!("{{\"err\":\"UnsupportedCommand\",\"cmd\":\"{c:x}\"}}")
        }
        Err(e) => format!("{{\"err\":\"{e:?}\"}}"),
    }
}

fn quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' | '\\' => {
                out.push('\\');
                out.push(c)
            }
            c if (c as u32) < 0x20 => out += &format!("\\u{:04x}", c as u32),
            c => out.push(c),
        }
    }
    out + "\""
}

fn main() -> ExitCode {
    let files: Vec<String> = env::args().skip(1).collect();
    if files.is_empty() {
        eprintln!("usage: plan FILE...");
        return ExitCode::from(2);
    }
    let mut all_ok = true;
    for f in &files {
        let rec = match fs::read(f) {
            Ok(bytes) => {
                let r = parse(&bytes);
                all_ok &= r.is_ok();
                format!(
                    "{{\"v\":0,\"file\":{},\"size\":{},\"expect\":{}}}",
                    quote(f),
                    bytes.len(),
                    expect(&r)
                )
            }
            Err(e) => {
                all_ok = false;
                format!(
                    "{{\"v\":0,\"file\":{},\"io_error\":{}}}",
                    quote(f),
                    quote(&e.to_string())
                )
            }
        };
        println!("{rec}");
    }
    if all_ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}
