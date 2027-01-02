//! K03 state follows the exec bank. F03 recycles slots, so remember the
//! complete thread identity as well as the K03 index.
use super::{slot, Guest, Tid, SLOTS};
use tirol_signals::{abi::*, proc::Proc};

pub(crate) struct Signals {
    proc: Proc,
    threads: [Option<(Tid, usize)>; SLOTS],
    pub waiter: Option<Tid>,
}

impl Signals {
    pub fn new(main: Tid) -> Self {
        let mut threads = [None; SLOTS];
        threads[slot(main)] = Some((main, 0));
        let audit = crate::delivery::current_audit();
        // No handler frames or sigreturn tokens in this profile.
        Self {
            proc: Proc::new(audit[5] as i32, 0),
            threads,
            waiter: None,
        }
    }

    fn index(&self, tid: Tid) -> usize {
        let (owner, index) = self.threads[slot(tid)].unwrap();
        assert_eq!(owner, tid);
        index
    }

    pub fn create(&mut self, tid: Tid, parent: Tid) {
        let index = self.proc.add_thread(self.index(parent)).unwrap();
        self.threads[slot(tid)] = Some((tid, index));
    }

    pub fn exit(&mut self, tid: Tid) {
        self.proc.remove_thread(self.index(tid));
        self.threads[slot(tid)] = None;
    }

    pub fn mask(&mut self, tid: Tid, args: &[u64]) -> Result<u64, u64> {
        let mut set = [0; 4];
        let input = if args[1] == 0 {
            None
        } else {
            if !Guest.copyin(args[1], &mut set) {
                return Err(EFAULT as u64);
            }
            Some(u32::from_le_bytes(set))
        };
        let old = self
            .proc
            .sigprocmask(self.index(tid), args[0] as u32 as u64, input)
            .map_err(|e| e as u64)?;
        if args[2] != 0 && !Guest.copyout(args[2], &old.to_le_bytes()) {
            return Err(EFAULT as u64);
        }
        Ok(0)
    }

    pub fn suspend(&mut self, tid: Tid, mask: u32) {
        let t = self.index(tid);
        assert!(self.waiter.is_none());
        self.proc.sigsuspend(t, mask);
        // This profile can only post to a fully suspended task.
        assert!(self.proc.next(t).is_none());
        self.waiter = Some(tid);
    }

    // SIGKILL cannot be caught, ignored or masked. Never resume EL0 with
    // an invented syscall return. The parent reaps a signal wait status.
    pub fn terminate(&mut self, pid: i32) -> bool {
        let Some(tid) = self.waiter else { return false };
        let t = self.index(tid);
        self.proc.pid == pid
            && self.proc.suspended(t)
            && self.proc.post_thread(t, SIGKILL)
            && self.proc.next(t) == Some(SIGKILL)
    }
}
