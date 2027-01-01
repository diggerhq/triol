//! Host CLI: `tplan [--reexports|--upward|--weak|--aliases] --main PATH --image PATH=FILE ... [--slide PATH=0xHEX ...] [--survey FILE]`
//! Reads only the files named on the command line into an in-memory store keyed by
//! install path. Prints v=0 JSON; exit 0 ok, 1 fail, 2 unsupported, 64 usage.

use std::process::exit;
use tirol_link_plan::{json, plan, survey, Request};

fn usage() -> ! {
    eprintln!(
        "usage: tplan [--reexports|--upward|--weak|--aliases] --main PATH --image PATH=FILE... [--slide PATH=0xHEX...] | --survey FILE"
    );
    exit(64)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (profile, args) = match args.as_slice() {
        [flag, rest @ ..]
            if matches!(
                flag.as_str(),
                "--reexports" | "--upward" | "--weak" | "--aliases"
            ) =>
        {
            (flag.as_str(), rest)
        }
        args => ("", args),
    };
    let mut main_path = None;
    let mut images: Vec<(String, Vec<u8>)> = Vec::new();
    let mut slides: Vec<(String, u64)> = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let v = it.next().unwrap_or_else(|| usage());
        match a.as_str() {
            "--main" => main_path = Some(v.clone()),
            "--image" => {
                let (p, f) = v.split_once('=').unwrap_or_else(|| usage());
                let bytes = std::fs::read(f).unwrap_or_else(|e| {
                    eprintln!("read {f}: {e}");
                    exit(64)
                });
                images.push((p.to_string(), bytes));
            }
            "--slide" => {
                let (p, s) = v.split_once('=').unwrap_or_else(|| usage());
                let s =
                    u64::from_str_radix(s.trim_start_matches("0x"), 16).unwrap_or_else(|_| usage());
                slides.push((p.to_string(), s));
            }
            "--survey" => {
                let bytes = std::fs::read(v).unwrap_or_else(|_| usage());
                match survey(&bytes) {
                    Ok(list) => {
                        let names: Vec<String> =
                            list.iter().map(|u| format!("\"{}\"", u.name())).collect();
                        println!("{{\"v\":0,\"unsupported\":[{}]}}", names.join(","));
                        exit(0)
                    }
                    Err(m) => {
                        println!("{{\"v\":0,\"status\":\"fail\",\"reason\":\"malformed\",\"detail\":\"{}\",\"at\":\"{:#x}\"}}", m.what, m.at);
                        exit(1)
                    }
                }
            }
            _ => usage(),
        }
    }
    let main_path = main_path.unwrap_or_else(|| usage());
    let store: Vec<(&str, &[u8])> = images
        .iter()
        .map(|(p, b)| (p.as_str(), b.as_slice()))
        .collect();
    let sl: Vec<(&str, u64)> = slides.iter().map(|(p, s)| (p.as_str(), *s)).collect();
    let req = Request {
        main: &main_path,
        slides: &sl,
    };
    let result = match profile {
        "--aliases" => tirol_link_plan::plan_with_aliases(store.as_slice(), &req),
        "--weak" => tirol_link_plan::plan_with_weak(store.as_slice(), &req),
        "--upward" => tirol_link_plan::plan_with_upward(store.as_slice(), &req),
        "--reexports" => tirol_link_plan::plan_with_reexports(store.as_slice(), &req),
        _ => plan(store.as_slice(), &req),
    };
    match result {
        Ok(p) => println!("{}", json::plan_json(&p)),
        Err(e) => {
            println!("{}", json::error_json(&e));
            exit(if e.status() == "unsupported" { 2 } else { 1 })
        }
    }
}
