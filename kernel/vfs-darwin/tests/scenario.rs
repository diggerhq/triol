//! Host runs of the K05 scenarios. The same code runs in the QEMU guest (check.py).
//! Set K05_BLESS=1 to rewrite vectors/tirol.out after a reviewed change.

use tirol_vfs_darwin::run::{run, Which};
use tirol_vfs_darwin::script::{Interp, Sink};

struct Collect {
    out: String,
    unsup: Vec<String>,
}

impl Sink for Collect {
    fn line(&mut self, s: &[u8]) {
        self.out.push_str(std::str::from_utf8(s).unwrap());
        self.out.push('\n');
    }
    fn unsupported(&mut self, what: &str) {
        self.unsup.push(what.to_string());
    }
}

fn vec_path(name: &str) -> String {
    format!("{}/vectors/{}", env!("CARGO_MANIFEST_DIR"), name)
}

fn go(which: Which, script: &str) -> Collect {
    let mut fs = Box::new(which.fresh());
    let mut it = Box::new(Interp::new());
    let text = std::fs::read(vec_path(script)).unwrap();
    let mut c = Collect {
        out: String::new(),
        unsup: vec![],
    };
    run(&mut fs, &mut it, which, &text, &mut c);
    c
}

fn expect(which: Which, script: &str, expect: &str) -> Collect {
    let c = go(which, script);
    let want = std::fs::read_to_string(vec_path(expect)).unwrap();
    assert_eq!(c.out, want, "{script} vs {expect}");
    c
}

/// Positive: 'A' then 'a' is the same inode on the case-insensitive volume.
#[test]
fn case_insensitive_volume() {
    expect(Which::CaseCi, "case-ci.txt", "case-ci.expect");
}

/// Negative: on the case-sensitive volume opening 'a' fails ENOENT.
#[test]
fn case_sensitive_volume() {
    expect(Which::CaseCs, "case-cs.txt", "case-cs.expect");
}

/// Unimplemented entry points report Unsupported (the guest prints T0 UNSUPPORTED).
#[test]
fn unsupported_traps() {
    let c = expect(Which::Unsup, "unsup.txt", "unsup.expect");
    assert_eq!(c.unsup, vec!["clonefile_dir".to_string()]);
}

/// The full scenario matches the pinned Tirol output (not a reference; the Mac capture is
/// vectors/darwin.out, pending).
#[test]
fn scenario_pinned() {
    let c = go(Which::Ops, "ops.txt");
    let path = vec_path("tirol.out");
    if std::env::var("K05_BLESS").is_ok() {
        std::fs::write(&path, &c.out).unwrap();
    }
    let want = std::fs::read_to_string(&path).unwrap_or_default();
    assert_eq!(c.out, want, "ops.txt vs tirol.out");
    assert!(c.unsup.is_empty(), "unexpected unsupported: {:?}", c.unsup);
}
