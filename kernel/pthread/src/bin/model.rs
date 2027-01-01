//! `model <pthread8|workq|timed|cancel> [--seeds N] [--first S] [--expect FILE] [-v]`
//!
//! Runs a scenario over seeds S..S+N (default 1..=100) and compares each
//! run's output with FILE (default: the built-in expectation). Prints one
//! line per seed with -v, then `RESULT <pass|fail|timeout|unsupported>`.
//! Exit 0 pass, 1 fail, 2 timeout, 3 unsupported, 64 usage.

use std::process::ExitCode;
use tirol_pthread::model::{expected, run, Scenario, Verdict};

fn usage() -> ExitCode {
    eprintln!(
        "usage: model <pthread8|workq|timed|cancel> [--seeds N] [--first S] [--expect FILE] [-v]"
    );
    ExitCode::from(64)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(s) = args.first().and_then(|a| Scenario::parse(a)) else {
        return usage();
    };
    let (mut seeds, mut first, mut expect, mut verbose) = (100u64, 1u64, None, false);
    let mut it = args[1..].iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--seeds" => match it.next().and_then(|v| v.parse().ok()) {
                Some(v) => seeds = v,
                None => return usage(),
            },
            "--first" => match it.next().and_then(|v| v.parse().ok()) {
                Some(v) => first = v,
                None => return usage(),
            },
            "--expect" => match it.next().map(std::fs::read_to_string) {
                Some(Ok(v)) => expect = Some(v),
                _ => return usage(),
            },
            "-v" => verbose = true,
            _ => return usage(),
        }
    }
    let want = expect.unwrap_or_else(|| expected(s));
    let (mut pass, mut fail, mut timeout, mut unsup) = (0, 0, 0, 0);
    let mut first_bad = None;
    for seed in first..first + seeds {
        let r = run(s, seed);
        let status = match &r.verdict {
            Verdict::Done if r.out == want => {
                pass += 1;
                "pass".to_string()
            }
            Verdict::Done => {
                fail += 1;
                "fail output differs".to_string()
            }
            Verdict::Timeout(w) => {
                timeout += 1;
                format!("timeout {w}")
            }
            Verdict::Fail(w) => {
                fail += 1;
                format!("fail {w}")
            }
            Verdict::Unsupported(w) => {
                unsup += 1;
                format!("unsupported {w}")
            }
        };
        if verbose {
            println!(
                "seed {seed} {status} steps={} switches={} blocks={}",
                r.steps, r.switches, r.blocks
            );
        }
        if status != "pass" && first_bad.is_none() {
            first_bad = Some((seed, status, r.out));
        }
    }
    println!("{s:?} seeds={seeds} pass={pass} fail={fail} timeout={timeout} unsupported={unsup}");
    if let Some((seed, status, out)) = first_bad {
        println!("first non-pass: seed {seed}: {status}");
        print!("--- output ---\n{out}--- expected ---\n{want}");
    }
    // Worst outcome wins: a hang is never reported as a pass.
    let (word, code) = if fail > 0 {
        ("fail", 1)
    } else if timeout > 0 {
        ("timeout", 2)
    } else if unsup > 0 {
        ("unsupported", 3)
    } else {
        ("pass", 0)
    };
    println!("RESULT {word}");
    ExitCode::from(code)
}
