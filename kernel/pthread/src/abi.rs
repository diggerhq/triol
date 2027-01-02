//! Darwin arm64 facts K01 serves. Numbers and layouts were read from Apple's
//! open-source releases (APSL-2.0; reuse allowed by docs/decisions.md,
//! 2027-01-01): xnu `bsd/kern/syscalls.master`, `bsd/sys/ulock.h`,
//! `bsd/kern/sys_ulock.c`, `bsd/pthread/workqueue_syscalls.h`, and libpthread
//! `kern/kern_internal.h`, `kern/kern_support.c`. Only the facts are used; no
//! code was copied. See PROVENANCE.json.

/// BSD call numbers (x16 with `svc #0x80`).
pub mod sys {
    pub const BSDTHREAD_CREATE: u64 = 360;
    pub const BSDTHREAD_TERMINATE: u64 = 361;
    pub const BSDTHREAD_REGISTER: u64 = 366;
    pub const WORKQ_OPEN: u64 = 367;
    pub const WORKQ_KERNRETURN: u64 = 368;
    pub const THREAD_SELFID: u64 = 372;
    pub const BSDTHREAD_CTL: u64 = 478;
    pub const ULOCK_WAIT: u64 = 515;
    pub const ULOCK_WAKE: u64 = 516;
    pub const ULOCK_WAIT2: u64 = 544;
    /// Neighbours libpthread also calls. K01 does not serve them: they reach
    /// the caller as UNSUPPORTED so a run cannot pass through them silently.
    pub const PTHREAD_KILL: u64 = 328;
    pub const PTHREAD_SIGMASK: u64 = 329;
    pub const DISABLE_THREADSIGNAL: u64 = 331;
    pub const PTHREAD_MARKCANCEL: u64 = 332;
    pub const PTHREAD_CANCELED: u64 = 333;
    pub const SEMWAIT_SIGNAL: u64 = 334;
}

/// `bsd/sys/ulock.h`.
pub mod ulock {
    pub const UL_COMPARE_AND_WAIT: u32 = 1;
    pub const UL_UNFAIR_LOCK: u32 = 2;
    pub const UL_COMPARE_AND_WAIT_SHARED: u32 = 3;
    pub const UL_UNFAIR_LOCK64_SHARED: u32 = 4;
    pub const UL_COMPARE_AND_WAIT64: u32 = 5;
    pub const UL_COMPARE_AND_WAIT64_SHARED: u32 = 6;

    pub const ULF_WAKE_ALL: u32 = 0x0000_0100;
    pub const ULF_WAKE_THREAD: u32 = 0x0000_0200;
    pub const ULF_WAKE_ALLOW_NON_OWNER: u32 = 0x0000_0400;
    pub const ULF_WAIT_WORKQ_DATA_CONTENTION: u32 = 0x0001_0000;
    pub const ULF_WAIT_CANCEL_POINT: u32 = 0x0002_0000;
    pub const ULF_WAIT_ADAPTIVE_SPIN: u32 = 0x0004_0000;
    pub const ULF_NO_ERRNO: u32 = 0x0100_0000;
    pub const ULF_DEADLINE: u32 = 0x0200_0000;

    pub const UL_OPCODE_MASK: u32 = 0xff;
    pub const ULF_WAIT_MASK: u32 = ULF_NO_ERRNO
        | ULF_DEADLINE
        | ULF_WAIT_WORKQ_DATA_CONTENTION
        | ULF_WAIT_CANCEL_POINT
        | ULF_WAIT_ADAPTIVE_SPIN;
    pub const ULF_WAKE_MASK: u32 =
        ULF_NO_ERRNO | ULF_WAKE_ALL | ULF_WAKE_THREAD | ULF_WAKE_ALLOW_NON_OWNER;
}

/// `bsd/pthread/workqueue_syscalls.h`.
pub mod wq {
    pub const WQOPS_THREAD_RETURN: u32 = 0x004;
    pub const WQOPS_QUEUE_NEWSPISUPP: u32 = 0x010;
    pub const WQOPS_QUEUE_REQTHREADS: u32 = 0x020;
    pub const WQOPS_QUEUE_REQTHREADS2: u32 = 0x030;
    pub const WQOPS_THREAD_KEVENT_RETURN: u32 = 0x040;
    pub const WQOPS_SET_EVENT_MANAGER_PRIORITY: u32 = 0x080;
    pub const WQOPS_THREAD_WORKLOOP_RETURN: u32 = 0x100;
    pub const WQOPS_SHOULD_NARROW: u32 = 0x200;
    pub const WQOPS_SETUP_DISPATCH: u32 = 0x400;

    /// Request x3 is a compact pthread priority (bsd/pthread/priority_private.h).
    pub const PRIORITY_OVERCOMMIT: u32 = 0x8000_0000;
    pub const PRIORITY_SCHED_PRI: u32 = 0x2000_0000;
    pub const PRIORITY_EVENT_MANAGER: u32 = 0x0200_0000;
    pub const PRIORITY_QOS_MASK: u32 = 0x003f_ff00;
    pub const PRIORITY_VALID_QOS_MASK: u32 = 0x0000_3f00;
    pub const PRIORITY_QOS_SHIFT: u32 = 8;

    /// Upcall flags passed in x4 to the wqthread entry (same xnu header).
    pub const WQ_FLAG_THREAD_PRIO_MASK: u32 = 0x0000_0fff;
    pub const WQ_FLAG_THREAD_PRIO_QOS: u32 = 0x0000_4000;
    pub const WQ_FLAG_THREAD_OVERCOMMIT: u32 = 0x0001_0000;
    pub const WQ_FLAG_THREAD_REUSE: u32 = 0x0002_0000;
    pub const WQ_FLAG_THREAD_NEWSPI: u32 = 0x0004_0000;
    pub const WQ_FLAG_THREAD_TSD_BASE_SET: u32 = 0x0020_0000;
}

/// libpthread `kern/kern_internal.h` and `kern/kern_support.c`.
pub mod pth {
    pub const PTHREAD_START_CUSTOM: u32 = 0x0100_0000;
    pub const PTHREAD_START_SETSCHED: u32 = 0x0200_0000;
    pub const PTHREAD_START_QOSCLASS: u32 = 0x0800_0000;
    pub const PTHREAD_START_TSD_BASE_SET: u32 = 0x1000_0000;
    pub const PTHREAD_START_SUSPENDED: u32 = 0x2000_0000;
    pub const PTHREAD_START_QOSCLASS_MASK: u32 = 0x00ff_ffff;

    pub const PTHREAD_FEATURE_DISPATCHFUNC: u32 = 0x01;
    pub const PTHREAD_FEATURE_FINEPRIO: u32 = 0x02;
    pub const PTHREAD_FEATURE_BSDTHREADCTL: u32 = 0x04;
    pub const PTHREAD_FEATURE_SETSELF: u32 = 0x08;
    pub const PTHREAD_FEATURE_QOS_MAINTENANCE: u32 = 0x10;
    pub const PTHREAD_FEATURE_KEVENT: u32 = 0x40;
    pub const PTHREAD_FEATURE_WORKLOOP: u32 = 0x80;
    pub const PTHREAD_FEATURE_QOS_DEFAULT: u32 = 0x4000_0000;

    /// Bits libpthread requires or it crashes at init
    /// (`_pthread_bsdthread_init`, "Missing required kernel support").
    pub const LIBPTHREAD_REQUIRED: u32 = PTHREAD_FEATURE_FINEPRIO
        | PTHREAD_FEATURE_BSDTHREADCTL
        | PTHREAD_FEATURE_SETSELF
        | PTHREAD_FEATURE_QOS_MAINTENANCE
        | PTHREAD_FEATURE_QOS_DEFAULT;

    /// What Tirol advertises from `bsdthread_register`: the required set plus
    /// new-SPI dispatch. BSDTHREADCTL is advertised because libpthread will
    /// not start without it, but `bsdthread_ctl` itself is not served yet: each
    /// call reaches the runner as UNSUPPORTED (`bsdthread_ctl`). No kevent or
    /// workloop delivery (K04), so those bits stay clear.
    pub const TIROL_FEATURES: u32 = PTHREAD_FEATURE_DISPATCHFUNC | LIBPTHREAD_REQUIRED;

    /// `PTH_DEFAULT_STACKSIZE`: workqueue thread stack.
    pub const PTH_DEFAULT_STACKSIZE: u64 = 512 * 1024;
    /// arm64 `PTHREAD_T_OFFSET`: the kernel-placed `pthread_t` of a workqueue
    /// thread sits this far above its stack top.
    pub const PTHREAD_T_OFFSET: u64 = 12 * 1024;
    /// `MAX_PTHREAD_SIZE`.
    pub const MAX_PTHREAD_SIZE: u64 = 64 * 1024;

    /// `struct _pthread_registration_data` (packed), byte offsets.
    pub mod reg {
        pub const VERSION: u64 = 0;
        pub const DISPATCH_QUEUE_OFFSET: u64 = 8;
        pub const MAIN_QOS: u64 = 16;
        pub const TSD_OFFSET: u64 = 24;
        pub const RETURN_TO_KERNEL_OFFSET: u64 = 28;
        pub const MACH_THREAD_SELF_OFFSET: u64 = 32;
        pub const STACK_ADDR_HINT: u64 = 36;
        pub const MUTEX_DEFAULT_POLICY: u64 = 44;
        pub const JOINABLE_OFFSET_BITS: u64 = 48;
        pub const WQ_QUANTUM_EXPIRY_OFFSET: u64 = 52;
        pub const SIZE: u64 = 56;
    }
}

/// errno values (xnu `bsd/sys/errno.h`).
pub mod errno {
    pub const ESRCH: u64 = 3;
    pub const EINTR: u64 = 4;
    pub const EFAULT: u64 = 14;
    pub const EBUSY: u64 = 16;
    pub const ENOMEM: u64 = 12;
    pub const EINVAL: u64 = 22;
    pub const EAGAIN: u64 = 35;
    pub const ENOSYS: u64 = 78;
    pub const ENOENT: u64 = 2;
    pub const EDOM: u64 = 33;
    pub const ETIMEDOUT: u64 = 60;
    pub const EOWNERDEAD: u64 = 105;
    pub const ENOTSUP: u64 = 45;
}
