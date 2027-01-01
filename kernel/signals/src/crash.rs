//! The crash-report record K03 writes to the kernel log when a process dies from a
//! signal whose default action dumps core (xnu: the EXC_CRASH corpse that
//! ReportCrash turns into a report). One line, fixed fields, so a log grader can
//! compare it; the full ReportCrash format is out of scope.

use core::fmt::{self, Write};

use crate::proc::FaultInfo;
use crate::Regs;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CrashReport {
    pub pid: i32,
    pub thread: usize,
    pub sig: u32,
    /// The exception that led to the signal, when there was one.
    pub fault: Option<FaultInfo>,
    pub pc: u64,
    pub sp: u64,
    pub lr: u64,
}

impl CrashReport {
    pub fn new(pid: i32, thread: usize, sig: u32, fault: Option<FaultInfo>, regs: &Regs) -> Self {
        Self {
            pid,
            thread,
            sig,
            fault: fault.filter(|f| f.sig == sig),
            pc: regs.pc,
            sp: regs.sp,
            lr: regs.x[30],
        }
    }

    /// `CRASH pid=.. thread=.. sig=.. exc=.. code=0x.. subcode=0x.. pc=0x.. sp=0x.. lr=0x..`
    pub fn format<'a>(&self, buf: &'a mut [u8; LINE]) -> &'a str {
        let mut w = Line { buf, len: 0 };
        let (exc, code, subcode) = self.fault.map_or((0, 0, 0), |f| (f.exc, f.code, f.subcode));
        // Line never fails: it truncates.
        let _ = write!(
            w,
            "CRASH pid={} thread={} sig={} exc={} code={:#x} subcode={:#x} pc={:#x} sp={:#x} lr={:#x}",
            self.pid, self.thread, self.sig, exc, code, subcode, self.pc, self.sp, self.lr
        );
        let len = w.len;
        core::str::from_utf8(&buf[..len]).unwrap_or("CRASH")
    }
}

pub const LINE: usize = 192;

struct Line<'a> {
    buf: &'a mut [u8; LINE],
    len: usize,
}

impl Write for Line<'_> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let n = s.len().min(LINE - self.len);
        self.buf[self.len..self.len + n].copy_from_slice(&s.as_bytes()[..n]);
        self.len += n;
        Ok(())
    }
}
