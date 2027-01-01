#![allow(dead_code)]
use tirol_signals::env::Env;
use tirol_signals::UserMem;

/// One flat span of user memory at `base`.
pub struct Mem {
    pub base: u64,
    pub bytes: Vec<u8>,
}

impl Mem {
    pub fn new(base: u64, len: usize) -> Self {
        Self {
            base,
            bytes: vec![0; len],
        }
    }
    fn span(&self, va: u64, len: usize) -> Option<usize> {
        let off = va.checked_sub(self.base)? as usize;
        (off.checked_add(len)? <= self.bytes.len()).then_some(off)
    }
    pub fn u32(&self, va: u64) -> u32 {
        let o = self.span(va, 4).unwrap();
        u32::from_le_bytes(self.bytes[o..o + 4].try_into().unwrap())
    }
    pub fn u64(&self, va: u64) -> u64 {
        let o = self.span(va, 8).unwrap();
        u64::from_le_bytes(self.bytes[o..o + 8].try_into().unwrap())
    }
    pub fn put(&mut self, va: u64, data: &[u8]) {
        assert!(self.write(va, data));
    }
}

impl UserMem for Mem {
    fn read(&mut self, va: u64, buf: &mut [u8]) -> bool {
        match self.span(va, buf.len()) {
            Some(o) => {
                buf.copy_from_slice(&self.bytes[o..o + buf.len()]);
                true
            }
            None => false,
        }
    }
    fn write(&mut self, va: u64, data: &[u8]) -> bool {
        match self.span(va, data.len()) {
            Some(o) => {
                self.bytes[o..o + data.len()].copy_from_slice(data);
                true
            }
            None => false,
        }
    }
}

pub struct TestEnv {
    pub now: u64,
    pub other_pid: i32,
}

impl Env for TestEnv {
    fn thread_of_port(&self, port: u32) -> Option<usize> {
        // Thread ports 0x1000 + index.
        port.checked_sub(0x1000)
            .map(|i| i as usize)
            .filter(|&i| i < 8)
    }
    fn pid_exists(&self, pid: i32) -> bool {
        pid == self.other_pid
    }
    fn now_us(&self) -> u64 {
        self.now
    }
}

pub const BASE: u64 = 0x1_0000_0000;
pub const LEN: usize = 0x20000;
/// Top of the main stack inside the test span.
pub const STACK_TOP: u64 = BASE + 0x10000;
/// Alternate stack: [ALT, ALT + 0x8000).
pub const ALT: u64 = BASE + 0x10000;
pub const SCRATCH: u64 = BASE + 0x100;
pub const HANDLER: u64 = 0x4000_1000;
pub const TRAMP: u64 = 0x4000_2000;
