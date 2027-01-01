//! F06-1. Include as a module in a no_std kernel. One record per live task.
//! Only call for synchronous exceptions from EL0 with default disposition.

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
#[repr(u8)]
pub enum Signal {
    Abort = 6,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Decision {
    PassThrough,
    WrongTarget,
    UnsupportedSignal,
    UnsupportedMode,
    AlreadyTerminated,
    Terminate(Signal),
}

/// Keep this with the task, under the same exclusive access as its trap frame.
#[derive(Default)]
pub struct Record(Option<Signal>);

impl Record {
    pub fn signal(&self) -> Option<Signal> {
        self.0
    }

    /// current_pid must come from the running kernel task, never from EL0.
    /// Terminate requires leaving EL0 and taking the normal cleanup path.
    pub fn handle(&mut self, current_pid: u32, esr: u64, x: &[u64; 31]) -> Decision {
        if self.0.is_some() {
            return Decision::AlreadyTerminated;
        }
        if (esr >> 26) & 63 != 0x15 || esr & 0xffff != 0x80 || x[16] != 37 {
            return Decision::PassThrough;
        }
        // B02 takes Darwin int arguments from the low word of each register.
        let target = x[0] as i32;
        if target <= 0 || target as u32 != current_pid {
            return Decision::WrongTarget;
        }
        if x[1] as i32 != Signal::Abort as i32 {
            return Decision::UnsupportedSignal;
        }
        if x[2] as i32 != 1 {
            return Decision::UnsupportedMode;
        }
        self.0 = Some(Signal::Abort);
        Decision::Terminate(Signal::Abort)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const SVC: u64 = 0x5600_0080;

    fn request() -> [u64; 31] {
        let mut x = [0; 31];
        x[..3].copy_from_slice(&[42, 6, 1]);
        x[16] = 37;
        x
    }

    #[test]
    fn rejects_without_changing_state() {
        use Decision::*;
        let mut record = Record::default();
        for (esr, reg, value, expected) in [
            (SVC, 0, 43, WrongTarget),
            (SVC, 0, 0, WrongTarget),
            (SVC, 0, u64::MAX, WrongTarget),
            (SVC, 1, 9, UnsupportedSignal),
            (SVC, 1, 0, UnsupportedSignal),
            (SVC, 2, 0, UnsupportedMode),
            (SVC, 16, 0x10025, PassThrough),
            (SVC ^ 1, 16, 37, PassThrough),
            (0xf200_0080, 16, 37, PassThrough),
        ] {
            let mut x = request();
            x[reg] = value;
            assert_eq!(record.handle(42, esr, &x), expected);
            assert_eq!(record.signal(), None);
        }
        let mut exit = request();
        exit[16] = 1;
        exit[0] = 134;
        assert_eq!(record.handle(42, SVC, &exit), PassThrough);
        assert_eq!(record.signal(), None);
    }

    #[test]
    fn terminal_once_and_task_local() {
        let mut task = Record::default();
        let mut x = request();
        for arg in &mut x[..3] {
            *arg |= 1 << 32;
        }
        assert_eq!(task.handle(42, SVC, &x), Decision::Terminate(Signal::Abort));
        assert_eq!(task.handle(42, SVC, &x), Decision::AlreadyTerminated);
        assert_eq!(task.signal(), Some(Signal::Abort));
        let mut next = Record::default();
        assert_eq!(next.handle(43, SVC, &x), Decision::WrongTarget);
        assert_eq!(next.signal(), None);
    }
}
