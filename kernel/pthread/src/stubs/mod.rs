//! STUBS for unmerged inputs. F03 (`kernel/threads`, PR #31) and F04
//! (`kernel/mach`, PR #29) are not on `main`; these stand-ins implement
//! [`crate::env::Threads`] and [`crate::env::Ports`] so K01 can be built and
//! tested alone. They carry no Tirol policy of their own and are replaced by
//! adapters over the real crates once those merge. See README "Stubs".

pub mod ports;
pub mod sched;
