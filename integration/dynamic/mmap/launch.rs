// Proposed B07 handoff. Keep the checked registers and handle table intact.
pub struct Suspended {
    pid: i32,
    frame: TrapFrame,
    handles: Handles,
    tsd: u64,
    regs: El0Regs,
}
impl<const P: usize> Task<P> {
    pub fn split(self) -> (AddressSpace<P>, Suspended) {
        let regs = self.el0_regs();
        let Self {
            pid,
            space,
            frame,
            handles,
            tsd,
        } = self;
        (
            space,
            Suspended {
                pid,
                frame,
                handles,
                tsd,
                regs,
            },
        )
    }
}
impl Suspended {
    pub fn el0_regs(&self) -> El0Regs {
        self.regs
    }
    pub fn restore<const P: usize>(self, space: AddressSpace<P>) -> Task<P> {
        Task {
            pid: self.pid,
            space,
            frame: self.frame,
            handles: self.handles,
            tsd: self.tsd,
        }
    }
}
