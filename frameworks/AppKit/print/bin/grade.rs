//! `grade <pdf> <reference.profile>`: exit 0 within tolerance, 1 divergent,
//! 2 unsupported PDF feature or malformed input (BLOCKED, not a pass).
//! `grade --extract <pdf>` prints the P0 profile of a PDF.
use u17::profile::{self, Profile};

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let read = |p: &str| std::fs::read(p).unwrap_or_else(|e| fail(&format!("{}: {}", p, e)));
    let extract = |p: &str| profile::extract(&read(p)).unwrap_or_else(|e| fail(&format!("BLOCKED {}: {:?}", p, e)));
    match a.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["--extract", pdf] => print!("{}", extract(pdf).to_text()),
        [pdf, reference] => {
            let text = String::from_utf8(read(reference)).unwrap_or_else(|_| fail("reference: not UTF-8"));
            let r = Profile::parse(&text).unwrap_or_else(|e| fail(&format!("reference: {:?}", e)));
            let d = profile::grade(&r, &extract(pdf));
            for l in &d {
                println!("DIVERGE {}", l);
            }
            if !d.is_empty() {
                println!("FAIL {} divergences", d.len());
                std::process::exit(1);
            }
            println!("PASS {} pages within tolerance", r.pages.len());
        }
        _ => fail("usage: grade <pdf> <reference.profile> | grade --extract <pdf>"),
    }
}

fn fail(msg: &str) -> ! {
    eprintln!("{}", msg);
    std::process::exit(2)
}
