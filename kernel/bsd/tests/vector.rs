//! Replays two launch-shaped scripts through the calls and the T0 serial sink, and compares
//! the register trace (vectors/v0.json) and serial transcript (vectors/v0.txt) byte for
//! byte. Rewrites them only with TIROL_WRITE_VECTOR=1; review the diff if you do.
mod common;
use common::*;
use tirol_bsd::serial::{exit_record, unsupported_record, ByteOut, T0};
use tirol_bsd::*;

struct Serial(Vec<u8>);
impl ByteOut for Serial {
    fn put(&mut self, b: &[u8]) {
        self.0.extend_from_slice(b);
    }
}

fn outcome_json(o: Outcome) -> String {
    match o {
        Outcome::Resume => "\"resume\"".into(),
        Outcome::Exit { rval, code } => {
            format!("{{\"exit\": {{\"rval\": {rval}, \"code\": {code}}}}}")
        }
        Outcome::Unsupported(u) => {
            let mut w = Serial(vec![]);
            serial::what(&mut w, u);
            format!(
                "{{\"unsupported\": \"{}\"}}",
                String::from_utf8(w.0).unwrap()
            )
        }
        Outcome::KernelPanic(p) => format!("{{\"panic\": \"{p:?}\"}}"),
    }
}

/// Run one launch: (x16, x0, x1, x2) per call. Returns JSON steps.
fn launch(n: u32, calls: &[(u64, u64, u64, u64)], serial: &mut Serial, steps: &mut Vec<String>) {
    let mut e = Env::new();
    serial.put(format!("T0 START {n}\n").as_bytes());
    for &(x16, a0, a1, a2) in calls {
        let mut f = sentinel_frame();
        f.set_x(16, x16);
        f.set_x(0, a0);
        f.set_x(1, a1);
        f.set_x(2, a2);
        let o = {
            let mut out = T0::new(serial, n, 4096, 4096);
            handle_svc(
                &mut e.task,
                &e.space,
                &e.mem,
                &mut out,
                &mut f,
                Diagnostics {
                    esr: esr_svc(0x80),
                    far: 0,
                },
            )
        };
        match o {
            Outcome::Unsupported(u) => unsupported_record(serial, n, u),
            Outcome::Exit { code, .. } => exit_record(serial, n, code),
            _ => {}
        }
        steps.push(format!(
            "    {{\"launch\": {n}, \"in\": {{\"x16\": \"{x16:#x}\", \"x0\": \"{a0:#x}\", \"x1\": \"{a1:#x}\", \"x2\": \"{a2:#x}\"}}, \"out\": {{\"outcome\": {}, \"c\": {}, \"x0\": \"{:#x}\", \"x1\": \"{:#x}\"}}}}",
            outcome_json(o),
            u8::from(f.carry()),
            f.x(0),
            f.x(1)
        ));
        if matches!(o, Outcome::Exit { .. }) {
            break;
        }
    }
}

#[test]
fn v0_trace_and_transcript_are_stable() {
    let mut serial = Serial(vec![]);
    let mut steps = vec![];
    // Launch 1: the G1 good payload's call sequence.
    launch(
        1,
        &[
            (20, 0, 0, 0),
            (20, 0, 0, 0),
            (4, 1, RO, 16),
            (4, 99, RO, 16),
            (1, 37, 0, 0),
        ],
        &mut serial,
        &mut steps,
    );
    // Launch 2: unknown call handled by the guest, a long stderr write, EFAULT, zero bytes.
    launch(
        2,
        &[
            (337, 0, 0, 0),
            (4, 2, BUF, 600),
            (4, 1, UNMAPPED, 16),
            (4, 1, RO, 0),
            (1, 0, 0, 0),
        ],
        &mut serial,
        &mut steps,
    );
    let json = format!(
        "{{\n  \"v\": 0,\n  \"note\": \"B02 replay: registers after each call (x0/x1 lower-case hex, c = PSTATE.C). Serial transcript in v0.txt.\",\n  \"pid\": {PID},\n  \"steps\": [\n{}\n  ]\n}}\n",
        steps.join(",\n")
    );
    let txt = String::from_utf8(serial.0).unwrap();
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/vectors");
    if std::env::var("TIROL_WRITE_VECTOR").as_deref() == Ok("1") {
        std::fs::write(format!("{dir}/v0.json"), &json).unwrap();
        std::fs::write(format!("{dir}/v0.txt"), &txt).unwrap();
    }
    assert_eq!(
        std::fs::read_to_string(format!("{dir}/v0.json")).unwrap(),
        json
    );
    assert_eq!(
        std::fs::read_to_string(format!("{dir}/v0.txt")).unwrap(),
        txt
    );
    // Self-check of the JSON shape with the test parser.
    assert_eq!(parse(&json).at("steps").arr().len(), 10);
}

#[test]
fn data_records_split_at_512_bytes_and_hex_is_lower_case() {
    let mut s = Serial(vec![]);
    {
        let mut t = T0::new(&mut s, 7, 2000, 0);
        t.begin(Stream::Stdout, 1025);
        t.chunk(Stream::Stdout, &[0xAB; 1000]);
        t.chunk(Stream::Stdout, &[0x0F; 25]);
        t.end(Stream::Stdout);
        assert_eq!(t.room(Stream::Stdout), 2000 - 1025);
        assert_eq!(t.room(Stream::Stderr), 0);
    }
    let txt = String::from_utf8(s.0).unwrap();
    let lines: Vec<&str> = txt.lines().collect();
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[0], format!("T0 DATA 7 1 {}", "ab".repeat(512)));
    assert_eq!(
        lines[1],
        format!("T0 DATA 7 1 {}", "ab".repeat(488) + &"0f".repeat(24))
    );
    assert_eq!(lines[2], "T0 DATA 7 1 0f");
}

#[test]
fn unsupported_names_fit_the_contract() {
    let cases = [
        (Unsupported::Bsd(337), "bsd_337"),
        (Unsupported::Bsd(u64::MAX), "bsd_18446744073709551615"),
        (Unsupported::Mach(2147483647), "mach_2147483647"),
        (Unsupported::Machdep, "machdep"),
        (Unsupported::SvcImm(65535), "svc_65535"),
        (Unsupported::OutputLimit, "write_limit"),
    ];
    for (u, want) in cases {
        let mut s = Serial(vec![]);
        serial::what(&mut s, u);
        let got = String::from_utf8(s.0).unwrap();
        assert_eq!(got, want);
        assert!((1..=32).contains(&got.len()));
        assert!(got
            .bytes()
            .all(|b| b.is_ascii_digit() || b.is_ascii_lowercase() || b == b'_'));
    }
    let mut s = Serial(vec![]);
    unsupported_record(&mut s, 1, Unsupported::Bsd(337));
    exit_record(&mut s, 1, 255);
    assert_eq!(s.0, b"T0 UNSUPPORTED 1 bsd_337\nT0 EXIT 1 255\n");
}
