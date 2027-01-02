//! Replay vectors/v0.json over F04 and compare each op's result with "expect"
//! (the same results vectors/model.py computes independently).
mod common;
use common::*;
use std::collections::BTreeMap;
use tirol_notify::client::notify;

#[derive(Debug, Clone, PartialEq)]
enum J {
    Null,
    Bool(bool),
    Num(i64),
    Str(String),
    Arr(Vec<J>),
    Obj(Vec<(String, J)>),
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
        assert_eq!(self.0[self.1], c, "json at {}", self.1);
        self.1 += 1;
    }
    fn peek(&mut self) -> u8 {
        self.ws();
        self.0[self.1]
    }
    fn lit(&mut self, s: &str) -> bool {
        self.ws();
        if self.0[self.1..].starts_with(s.as_bytes()) {
            self.1 += s.len();
            true
        } else {
            false
        }
    }
    fn val(&mut self) -> J {
        match self.peek() {
            b'n' if self.lit("null") => J::Null,
            b't' if self.lit("true") => J::Bool(true),
            b'f' if self.lit("false") => J::Bool(false),
            b'"' => J::Str(self.string()),
            b'[' => {
                self.eat(b'[');
                let mut v = vec![];
                if self.peek() == b']' {
                    self.eat(b']');
                    return J::Arr(v);
                }
                loop {
                    v.push(self.val());
                    if self.peek() == b',' {
                        self.eat(b',');
                    } else {
                        self.eat(b']');
                        return J::Arr(v);
                    }
                }
            }
            b'{' => {
                self.eat(b'{');
                let mut v = vec![];
                loop {
                    let k = self.string();
                    self.eat(b':');
                    v.push((k, self.val()));
                    if self.peek() == b',' {
                        self.eat(b',');
                    } else {
                        self.eat(b'}');
                        return J::Obj(v);
                    }
                }
            }
            _ => {
                let s = self.1;
                if self.0[self.1] == b'-' {
                    self.1 += 1;
                }
                while self.0[self.1].is_ascii_digit() {
                    self.1 += 1;
                }
                J::Num(
                    std::str::from_utf8(&self.0[s..self.1])
                        .unwrap()
                        .parse()
                        .unwrap(),
                )
            }
        }
    }
    fn string(&mut self) -> String {
        self.eat(b'"');
        let s = self.1;
        while self.0[self.1] != b'"' {
            assert_ne!(self.0[self.1], b'\\', "escapes not used in vectors");
            self.1 += 1;
        }
        self.1 += 1;
        String::from_utf8(self.0[s..self.1 - 1].to_vec()).unwrap()
    }
}

impl J {
    fn get(&self, k: &str) -> &J {
        match self {
            J::Obj(v) => &v.iter().find(|(n, _)| n == k).unwrap().1,
            _ => panic!("not an object"),
        }
    }
    fn arr(&self) -> &[J] {
        match self {
            J::Arr(v) => v,
            _ => panic!("not an array: {self:?}"),
        }
    }
    fn s(&self) -> &str {
        match self {
            J::Str(s) => s,
            _ => panic!("not a string"),
        }
    }
    fn n(&self) -> i64 {
        match self {
            J::Num(n) => *n,
            _ => panic!("not a number"),
        }
    }
}

fn st(s: u32) -> J {
    J::Num(s.into())
}

struct Run {
    w: World,
    procs: BTreeMap<String, Client>,
    /// Port registrations: (proc, token) -> port.
    ports: Vec<(String, i32, u32)>,
}

impl Run {
    fn proc(&mut self, p: &str) -> Client {
        if let Some(c) = self.procs.get(p) {
            return *c;
        }
        let c = self.w.client();
        self.procs.insert(p.into(), c);
        c
    }

    /// Everything delivered to live processes' port registrations, sorted.
    fn deliveries(&mut self) -> J {
        let mut got = vec![];
        for (p, _, port) in self.ports.clone() {
            let c = self.procs[&p];
            if !self.w.g.alive(c.p) {
                continue;
            }
            let toks = self.w.as_proc(c.p, |m| {
                let mut v = vec![];
                while let Some(t) = notify::take(m, port) {
                    v.push(t);
                }
                v
            });
            for t in toks {
                got.push((p.clone(), t));
            }
        }
        got.sort();
        J::Arr(
            got.into_iter()
                .map(|(p, t)| J::Arr(vec![J::Str(p), J::Num(t.into())]))
                .collect(),
        )
    }

    fn op(&mut self, op: &[J]) -> J {
        let kind = op[0].s();
        let c = self.proc(op[1].s());
        match kind {
            "port" => {
                let (name, token) = (op[2].s().as_bytes().to_vec(), op[3].n() as i32);
                let port = self.w.port(c.p);
                self.w
                    .as_proc(c.p, |m| notify::register_port(m, &c.nd, &name, token, port))
                    .unwrap();
                self.ports.push((op[1].s().into(), token, port));
                J::Null
            }
            "check" => {
                let (name, token) = (op[2].s().as_bytes().to_vec(), op[3].n() as i32);
                let r = self
                    .w
                    .as_proc(c.p, |m| notify::register_check(m, &c.nd, &name, token))
                    .unwrap();
                st(r.3)
            }
            "post" => {
                let name = op[2].s().as_bytes().to_vec();
                let (_, s) = self
                    .w
                    .as_proc(c.p, |m| notify::post(m, &c.nd, &name))
                    .unwrap();
                J::Arr(vec![st(s), self.deliveries()])
            }
            "suspend" | "resume" => {
                let t = op[2].n() as i32;
                let s = self
                    .w
                    .as_proc(c.p, |m| notify::suspend(m, &c.nd, t, kind == "suspend"))
                    .unwrap();
                J::Arr(vec![st(s), self.deliveries()])
            }
            "cancel" => {
                let t = op[2].n() as i32;
                self.w
                    .as_proc(c.p, |m| notify::cancel(m, &c.nd, t))
                    .unwrap();
                J::Null
            }
            "poll" => {
                let t = op[2].n() as i32;
                let (ch, s) = self.w.as_proc(c.p, |m| notify::check(m, &c.nd, t)).unwrap();
                J::Arr(vec![J::Bool(ch), st(s)])
            }
            "kill" => {
                self.w.kill(&c);
                J::Null
            }
            other => panic!("unknown op {other}"),
        }
    }
}

#[test]
fn v0_vectors_replay_over_f04() {
    let text = std::fs::read("vectors/v0.json").unwrap();
    let doc = P(&text, 0).val();
    assert_eq!(doc.get("version"), &J::Num(0));
    let scenarios = doc.get("scenarios").arr();
    assert!(scenarios.len() >= 6);
    let mut bad = vec![];
    for s in scenarios {
        let mut r = Run {
            w: World::new(),
            procs: BTreeMap::new(),
            ports: vec![],
        };
        let got: Vec<J> = s.get("ops").arr().iter().map(|op| r.op(op.arr())).collect();
        if got != s.get("expect").arr() {
            bad.push(format!("{}: got {got:?}", s.get("name").s()));
        }
        r.w.audit();
    }
    assert!(bad.is_empty(), "vector mismatches:\n{}", bad.join("\n"));
}
