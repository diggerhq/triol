#![allow(dead_code)]
use tirol_tty::Signals;

/// Records every signal the terminal layer sends.
#[derive(Default, Debug)]
pub struct Log {
    pub sent: Vec<(char, i32, u8)>,
}
impl Signals for Log {
    fn signal_pgrp(&mut self, pgid: i32, sig: u8) {
        self.sent.push(('g', pgid, sig));
    }
    fn signal_pid(&mut self, pid: i32, sig: u8) {
        self.sent.push(('p', pid, sig));
    }
}
impl Log {
    pub fn take(&mut self) -> Vec<(char, i32, u8)> {
        std::mem::take(&mut self.sent)
    }
}

pub fn hex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}
