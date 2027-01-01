//! Explorer CLI: `explore [--bound N] [--json OUT] [--expect VECTOR]`.
//! Exit 0 only if every scenario passes and (with --expect) the schedule
//! counts, outcome counts and digests equal the vector.
use std::process::exit;
use tirol_threads::explore::*;

fn main() {
    let mut bound = 2;
    let (mut json, mut expect) = (None, None);
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--bound" => bound = args.next().and_then(|v| v.parse().ok()).unwrap_or(2),
            "--json" => json = args.next(),
            "--expect" => expect = args.next(),
            _ => {
                eprintln!("usage: explore [--bound N] [--json OUT] [--expect VECTOR]");
                exit(2)
            }
        }
    }
    let reps: Vec<Report> = SCENARIOS.iter().map(|s| explore(s, bound)).collect();
    let mut ok = true;
    for r in &reps {
        println!(
            "{:24} bound={} schedules={:6} outcomes={:?} digest={:016x} {}",
            r.name,
            r.bound,
            r.schedules,
            r.outcomes,
            r.digest,
            if r.passed() { "PASS" } else { "FAIL" }
        );
        for f in &r.failures {
            println!("  counterexample [{}]: {:?}", f.decisions, f.result);
        }
        if !r.missing_tags.is_empty() {
            println!("  interleavings not reached: {:?}", r.missing_tags);
        }
        ok &= r.passed();
    }
    let text = report_json(&reps);
    if let Some(p) = json {
        std::fs::write(p, &text).expect("write json");
    }
    if let Some(p) = expect {
        let want = std::fs::read_to_string(&p).expect("read vector");
        if want != text {
            println!("explorer output differs from {p}");
            ok = false;
        } else {
            println!("explorer output equals {p}");
        }
    }
    exit(if ok { 0 } else { 1 })
}
