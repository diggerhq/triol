//! Socket addresses and their Darwin byte layouts. Every record is parsed field by field from
//! the bytes the caller passed; nothing is cast. The length that counts is the one the call
//! passed (`addrlen`), as on Darwin, which overwrites `sa_len` with it.

use crate::abi::errno::*;
use crate::abi::*;

/// A Unix-domain name as bound: the raw `sockaddr_un` bytes the caller passed (its length
/// is what `getsockname` reports back) and the path up to the first NUL.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnixName {
    raw_len: u8,
    path_len: u8,
    path: [u8; SUN_PATH_MAX],
}

impl UnixName {
    pub fn path(&self) -> &[u8] {
        &self.path[..self.path_len as usize]
    }
    /// Build from a path (tests and the guest).
    pub fn from_path(p: &[u8]) -> Result<Self, i32> {
        if p.is_empty() || p.len() >= SUN_PATH_MAX || p.contains(&0) {
            return Err(EINVAL);
        }
        let mut path = [0; SUN_PATH_MAX];
        path[..p.len()].copy_from_slice(p);
        Ok(UnixName {
            raw_len: (2 + p.len() + 1) as u8,
            path_len: p.len() as u8,
            path,
        })
    }
}

/// A socket address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Addr {
    /// No address (unbound, or not connected).
    None,
    In4 {
        ip: [u8; 4],
        port: u16,
    },
    In6 {
        ip: [u8; 16],
        port: u16,
        flow: u32,
        scope: u32,
    },
    /// A bound Unix name.
    Unix(UnixName),
    /// An unbound Unix socket (`getsockname` gives a 16-byte `AF_UNIX` record).
    UnixUnnamed,
    /// The source of routing-socket messages: `{ sa_len 2, AF_ROUTE }`.
    Route,
}

pub const IN6_ANY: [u8; 16] = [0; 16];
pub const IN6_LOOPBACK: [u8; 16] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1];

impl Addr {
    pub const fn v4(a: u8, b: u8, c: u8, d: u8, port: u16) -> Addr {
        Addr::In4 {
            ip: [a, b, c, d],
            port,
        }
    }
    pub const fn v6(ip: [u8; 16], port: u16) -> Addr {
        Addr::In6 {
            ip,
            port,
            flow: 0,
            scope: 0,
        }
    }
    pub fn port(&self) -> Option<u16> {
        match *self {
            Addr::In4 { port, .. } | Addr::In6 { port, .. } => Some(port),
            _ => None,
        }
    }
    pub fn with_port(self, p: u16) -> Addr {
        match self {
            Addr::In4 { ip, .. } => Addr::In4 { ip, port: p },
            Addr::In6 {
                ip, flow, scope, ..
            } => Addr::In6 {
                ip,
                port: p,
                flow,
                scope,
            },
            a => a,
        }
    }
    pub fn family(&self) -> i32 {
        match self {
            Addr::None => AF_UNSPEC,
            Addr::In4 { .. } => AF_INET,
            Addr::In6 { .. } => AF_INET6,
            Addr::Unix(_) | Addr::UnixUnnamed => AF_UNIX,
            Addr::Route => AF_ROUTE,
        }
    }
    /// The unspecified address (wildcard) of an inet family.
    pub fn is_wildcard(&self) -> bool {
        match self {
            Addr::In4 { ip, .. } => *ip == [0; 4],
            Addr::In6 { ip, .. } => *ip == IN6_ANY,
            _ => false,
        }
    }
    pub fn is_loopback(&self) -> bool {
        match self {
            Addr::In4 { ip, .. } => ip[0] == 127,
            Addr::In6 { ip, .. } => *ip == IN6_LOOPBACK,
            _ => false,
        }
    }

    /// Parse a `sockaddr` of `len` bytes (the caller's `addrlen`).
    pub fn decode(b: &[u8]) -> Result<Addr, i32> {
        // sockargs: shorter than sa_len + sa_family is EINVAL; longer than
        // SOCK_MAXADDRLEN (255) is ENAMETOOLONG (63) on Darwin.
        if b.len() < 2 {
            return Err(EINVAL);
        }
        if b.len() > 255 {
            return Err(63);
        }
        match i32::from(b[1]) {
            AF_INET => {
                if b.len() != SOCKADDR_IN_LEN {
                    return Err(EINVAL);
                }
                Ok(Addr::In4 {
                    port: u16::from_be_bytes([b[2], b[3]]),
                    ip: [b[4], b[5], b[6], b[7]],
                })
            }
            AF_INET6 => {
                if b.len() != SOCKADDR_IN6_LEN {
                    return Err(EINVAL);
                }
                let mut ip = [0; 16];
                ip.copy_from_slice(&b[8..24]);
                Ok(Addr::In6 {
                    port: u16::from_be_bytes([b[2], b[3]]),
                    flow: u32::from_be_bytes([b[4], b[5], b[6], b[7]]),
                    ip,
                    scope: u32::from_le_bytes([b[24], b[25], b[26], b[27]]),
                })
            }
            AF_UNIX => {
                if b.len() > SOCKADDR_UN_LEN {
                    return Err(EINVAL);
                }
                let raw = &b[2..];
                let n = raw.iter().position(|&c| c == 0).unwrap_or(raw.len());
                if n == 0 {
                    return Err(EINVAL);
                }
                if n >= SUN_PATH_MAX {
                    return Err(EINVAL);
                }
                let mut path = [0; SUN_PATH_MAX];
                path[..n].copy_from_slice(&raw[..n]);
                Ok(Addr::Unix(UnixName {
                    raw_len: b.len() as u8,
                    path_len: n as u8,
                    path,
                }))
            }
            AF_UNSPEC => Ok(Addr::None),
            _ => Err(EAFNOSUPPORT),
        }
    }

    /// Encode into `out`; returns the record length (`sa_len`).
    pub fn encode(&self, out: &mut [u8; 128]) -> usize {
        *out = [0; 128];
        match *self {
            Addr::None => 0,
            Addr::In4 { ip, port } => {
                out[0] = SOCKADDR_IN_LEN as u8;
                out[1] = AF_INET as u8;
                out[2..4].copy_from_slice(&port.to_be_bytes());
                out[4..8].copy_from_slice(&ip);
                SOCKADDR_IN_LEN
            }
            Addr::In6 {
                ip,
                port,
                flow,
                scope,
            } => {
                out[0] = SOCKADDR_IN6_LEN as u8;
                out[1] = AF_INET6 as u8;
                out[2..4].copy_from_slice(&port.to_be_bytes());
                out[4..8].copy_from_slice(&flow.to_be_bytes());
                out[8..24].copy_from_slice(&ip);
                out[24..28].copy_from_slice(&scope.to_le_bytes());
                SOCKADDR_IN6_LEN
            }
            Addr::Unix(n) => {
                let len = n.raw_len as usize;
                out[0] = n.raw_len;
                out[1] = AF_UNIX as u8;
                out[2..2 + n.path_len as usize].copy_from_slice(n.path());
                len
            }
            Addr::UnixUnnamed => {
                out[0] = 16;
                out[1] = AF_UNIX as u8;
                16
            }
            Addr::Route => {
                out[0] = 2;
                out[1] = AF_ROUTE as u8;
                2
            }
        }
    }
}
