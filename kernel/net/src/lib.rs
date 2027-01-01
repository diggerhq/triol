//! tirol-net: Darwin BSD sockets for the Tirol kernel (ticket K06).
//!
//! `stack` is the socket table (Unix stream/datagram sockets with descriptor passing,
//! TCP/UDP over loopback, UDP over F10's isolated virtio-net segment, routing sockets);
//! `route` the interface and route table behind `PF_ROUTE` and `sysctl NET_RT_*`; `fdt`
//! the per-process descriptor table; `sys` the Darwin system-call layer (user memory,
//! `msghdr`/`cmsghdr`, SIGPIPE versus `SO_NOSIGPIPE`); `dns` the guest-local resolver
//! path. See README.md.
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]

pub mod abi;
pub mod addr;
pub mod dns;
pub mod fdt;
pub mod protocol;
pub mod route;
pub mod stack;
pub mod sys;
