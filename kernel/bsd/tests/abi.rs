//! Standalone host test driven by the A02 ABI fact sheet (spec/arm64/facts.json,
//! vectors.json): the constants must match the settled facts, and every register vector's
//! `tirol-v0` expectation must hold. Fails if the sheet changes under us.
mod common;
use common::*;
use tirol_bsd::frame::{SPSR_C, WORDS};
use tirol_bsd::*;

fn sheet(name: &str) -> J {
    let p = format!("{}/../../spec/arm64/{name}", env!("CARGO_MANIFEST_DIR"));
    parse(&std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{p}: {e}")))
}

fn fact(facts: &J, id: &str) -> J {
    let f = facts
        .at("facts")
        .arr()
        .iter()
        .find(|f| f.at("id").str() == id)
        .unwrap_or_else(|| panic!("fact {id} missing"));
    assert_eq!(f.at("status").str(), "settled", "{id} is not settled");
    f.at("value").clone()
}

fn hex(j: &J) -> u64 {
    u64::from_str_radix(j.str().trim_start_matches("0x"), 16).unwrap()
}

#[test]
fn constants_match_settled_facts() {
    let f = sheet("facts.json");
    assert_eq!(f.at("v").num(), 0);
    assert_eq!(fact(&f, "bsd.nr.exit").num() as u64, nr::EXIT);
    assert_eq!(fact(&f, "bsd.nr.write").num() as u64, nr::WRITE);
    assert_eq!(fact(&f, "bsd.nr.getpid").num() as u64, nr::GETPID);
    assert_eq!(fact(&f, "syn.exit").num() as u64, nr::EXIT);
    assert_eq!(fact(&f, "syn.write").num() as u64, nr::WRITE);
    assert_eq!(fact(&f, "syn.getpid").num() as u64, nr::GETPID);
    assert_eq!(fact(&f, "errno.EBADF").num() as u64, errno::EBADF);
    assert_eq!(fact(&f, "errno.EFAULT").num() as u64, errno::EFAULT);
    assert_eq!(fact(&f, "errno.EINVAL").num() as u64, errno::EINVAL);
    assert_eq!(fact(&f, "errno.ENOSYS").num() as u64, errno::ENOSYS);
    assert_eq!(hex(&fact(&f, "bsd.err.cf_bit")), SPSR_C);
    assert_eq!(hex(&fact(&f, "syn.svc_imm")), u64::from(decode::SVC_IMM));
    assert_eq!(fact(&f, "syn.nr_reg").str(), "x16");
    assert_eq!(fact(&f, "bsd.err.carry_set").str(), "C=1, x0=errno, x1=0");
}

#[test]
fn trap_frame_matches_the_a07_contract() {
    assert_eq!(WORDS, 34);
    assert_eq!(core::mem::size_of::<TrapFrame>(), 34 * 8);
    assert_eq!(core::mem::align_of::<TrapFrame>(), 8);
    assert_eq!(
        (frame::SP_EL0, frame::ELR_EL1, frame::SPSR_EL1),
        (31, 32, 33)
    );
}

fn reg(v: &J) -> u64 {
    match v {
        J::Num(n) => *n as i64 as u64,
        J::Str(s) if s == "@buf" => BUF,
        J::Str(s) if s == "@unmapped" => UNMAPPED,
        other => panic!("unknown operand {other:?}"),
    }
}

#[test]
fn every_vector_meets_its_tirol_v0_expectation() {
    let v = sheet("vectors.json");
    assert_eq!(v.at("v").num(), 0);
    let vectors = v.at("vectors").arr();
    assert_eq!(
        vectors.len(),
        10,
        "the sheet changed: review the new vectors"
    );
    for vec in vectors {
        let id = vec.at("id").str();
        let input = vec.at("in");
        let exp = vec.at("expect").at("tirol-v0");
        let mut e = Env::new();
        let args: Vec<u64> = ["x0", "x1", "x2"]
            .iter()
            .map(|k| input.get(k).map(reg).unwrap_or(0))
            .collect();
        let carry = input.get("c").map(|c| c.num() == 1).unwrap_or(false);
        let (o, f) = e.svc_imm(0x80, reg(input.at("x16")), &args, carry);
        let want = |k: &str| match exp.at(k) {
            J::Str(s) if s == "$pid" => PID as u64,
            j => j.num() as u64,
        };
        match exp.at("kind").str() {
            "return" => {
                assert_eq!(o, Outcome::Resume, "{id}");
                assert_eq!(f.carry(), want("c") == 1, "{id} carry");
                assert_eq!((f.x(0), f.x(1)), (want("x0"), want("x1")), "{id} x0/x1");
                match exp.get("written") {
                    Some(w) => {
                        let (fd, n) = (w.arr()[0].num(), w.arr()[1].num() as u64);
                        assert_eq!(fd, 1, "{id}");
                        assert_eq!(e.out.writes, vec![(Stream::Stdout, n)], "{id}");
                    }
                    None => assert!(e.out.writes.is_empty(), "{id} wrote"),
                }
            }
            "exit" => {
                let st = exp.at("status").num() as i32;
                assert_eq!(
                    o,
                    Outcome::Exit {
                        rval: st,
                        code: st as u8
                    },
                    "{id}"
                );
            }
            "unsupported" => {
                assert!(matches!(o, Outcome::Unsupported(_)), "{id}: {o:?}");
                assert_eq!(f.carry(), want("c") == 1, "{id} carry");
                assert_eq!((f.x(0), f.x(1)), (want("x0"), want("x1")), "{id} x0/x1");
                assert!(e.out.writes.is_empty(), "{id} wrote");
            }
            k => panic!("{id}: unknown kind {k}"),
        }
    }
}
