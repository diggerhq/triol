//! Replays vectors/v0.json through launchd on F04. The same file is checked by the
//! independent model vectors/model.py.
mod common;
use common::*;
use tirol_launchd::job::{parse_service_target, Domain};
use tirol_mig::bootstrap::{check_in, look_up};
use tirol_mig::port::Mach;
use tirol_mig::wire::RIGHT_RECEIVE;

// ------------------------------------------------ a minimal JSON reader (tests only)
#[derive(Debug, Clone)]
enum J {
    Null,
    B(bool),
    N(f64),
    S(String),
    A(Vec<J>),
    O(Vec<(String, J)>),
}
impl J {
    fn get(&self, k: &str) -> Option<&J> {
        match self {
            J::O(o) => o.iter().find(|(x, _)| x == k).map(|(_, v)| v),
            _ => None,
        }
    }
    fn s(&self, k: &str) -> &str {
        match self.get(k) {
            Some(J::S(s)) => s,
            other => panic!("{k}: {other:?}"),
        }
    }
    fn a(&self, k: &str) -> &[J] {
        match self.get(k) {
            Some(J::A(a)) => a,
            other => panic!("{k}: {other:?}"),
        }
    }
    fn n(&self, k: &str) -> i64 {
        match self.get(k) {
            Some(J::N(n)) => *n as i64,
            other => panic!("{k}: {other:?}"),
        }
    }
}
struct P<'a>(&'a [u8], usize);
impl P<'_> {
    fn ws(&mut self) {
        while self.1 < self.0.len() && self.0[self.1].is_ascii_whitespace() {
            self.1 += 1;
        }
    }
    fn eat(&mut self, c: u8) {
        self.ws();
        assert_eq!(self.0[self.1], c, "at {}", self.1);
        self.1 += 1;
    }
    fn val(&mut self) -> J {
        self.ws();
        match self.0[self.1] {
            b'{' => {
                self.1 += 1;
                let mut o = vec![];
                self.ws();
                if self.0[self.1] == b'}' {
                    self.1 += 1;
                    return J::O(o);
                }
                loop {
                    let J::S(k) = self.val() else { panic!("key") };
                    self.eat(b':');
                    o.push((k, self.val()));
                    self.ws();
                    self.1 += 1;
                    if self.0[self.1 - 1] == b'}' {
                        return J::O(o);
                    }
                }
            }
            b'[' => {
                self.1 += 1;
                let mut a = vec![];
                self.ws();
                if self.0[self.1] == b']' {
                    self.1 += 1;
                    return J::A(a);
                }
                loop {
                    a.push(self.val());
                    self.ws();
                    self.1 += 1;
                    if self.0[self.1 - 1] == b']' {
                        return J::A(a);
                    }
                }
            }
            b'"' => {
                self.1 += 1;
                let st = self.1;
                while self.0[self.1] != b'"' {
                    assert_ne!(self.0[self.1], b'\\', "escapes not needed in v0");
                    self.1 += 1;
                }
                self.1 += 1;
                J::S(String::from_utf8(self.0[st..self.1 - 1].to_vec()).unwrap())
            }
            b't' => {
                self.1 += 4;
                J::B(true)
            }
            b'f' => {
                self.1 += 5;
                J::B(false)
            }
            b'n' => {
                self.1 += 4;
                J::Null
            }
            _ => {
                let st = self.1;
                while self.1 < self.0.len() && matches!(self.0[self.1], b'-' | b'0'..=b'9' | b'.') {
                    self.1 += 1;
                }
                J::N(
                    std::str::from_utf8(&self.0[st..self.1])
                        .unwrap()
                        .parse()
                        .unwrap(),
                )
            }
        }
    }
}

fn plist_for(label: &str, services: &[J]) -> String {
    let mut s = format!("<plist><dict><key>Label</key><string>{label}</string><key>Program</key><string>/bin/{label}</string><key>MachServices</key><dict>");
    for v in services {
        let hide = matches!(v.get("hide"), Some(J::B(true)));
        s.push_str(&format!("<key>{}</key>", v.s("name")));
        if hide {
            s.push_str("<dict><key>HideUntilCheckIn</key><true/></dict>");
        } else {
            s.push_str("<true/>");
        }
    }
    s.push_str("</dict></dict></plist>");
    s
}

#[test]
fn replay_v0() {
    let text = include_bytes!("../vectors/v0.json");
    let v = P(text, 0).val();
    assert_eq!(v.n("v"), 0);
    let mut steps = 0;
    for case in v.a("cases") {
        let name = case.s("name");
        let mut w = World::new();
        let sys = w.boot();
        let mut ports = vec![(Domain::System, sys)];
        for u in v.a("sessions") {
            let J::N(u) = u else { panic!() };
            let gui = w.login(*u as u32, "/Users/x");
            ports.push((Domain::Gui(*u as u32), gui));
            ports.push((
                Domain::User(*u as u32),
                w.ld.domain_port(Domain::User(*u as u32)).unwrap(),
            ));
        }
        for j in case.a("jobs") {
            let d = Domain::parse(j.s("domain")).unwrap();
            let x = plist_for(j.s("label"), j.a("services"));
            w.ld.load_plist(
                &mut Port::new(&mut w.g, LAUNCHD),
                x.as_bytes(),
                "/vector",
                d,
            )
            .unwrap();
        }
        // One process per `from`, created on first use.
        let mut procs: Vec<(String, usize)> = vec![];
        for (i, st) in case.a("steps").iter().enumerate() {
            steps += 1;
            let op = st.s("op");
            if matches!(op, "disable" | "enable" | "bootout") {
                let o = w.launchctl(0, &[op, st.s("target")]);
                assert_eq!(o.code, 0, "{name} step {i}: {o:?}");
                continue;
            }
            let from = st.s("from").to_string();
            let p = match procs.iter().find(|(f, _)| *f == from) {
                Some((_, p)) => *p,
                None => {
                    let port = match from.strip_prefix("job:") {
                        Some(t) => {
                            let (d, l) = parse_service_target(t).unwrap();
                            let j = w.ld.find_job(d, l).unwrap();
                            w.ld.jobs[j].as_ref().unwrap().bport
                        }
                        None => {
                            let d = Domain::parse(&from).unwrap();
                            ports.iter().find(|(x, _)| *x == d).unwrap().1
                        }
                    };
                    let p = w.outsider(port);
                    procs.push((from.clone(), p));
                    p
                }
            };
            let svc = st.s("name").to_string();
            let got = w.as_proc(p, |m, bp| {
                let reply = m.reply_port();
                let r = if op == "check_in" {
                    check_in(m, bp, reply, svc.as_bytes())
                } else {
                    look_up(m, bp, reply, svc.as_bytes())
                };
                m.mod_refs(reply, RIGHT_RECEIVE, -1);
                r
            });
            let code = got.err().unwrap_or(0);
            assert_eq!(
                i64::from(code),
                st.n("expect"),
                "{name} step {i} ({op} {svc} from {from})"
            );
        }
        w.teardown();
    }
    assert_eq!(steps, 30);
}
