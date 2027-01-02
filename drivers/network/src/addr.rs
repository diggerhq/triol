//! IPv4 addresses and socket addresses.
use core::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Ipv4(pub [u8; 4]);

impl Ipv4 {
    pub const UNSPECIFIED: Ipv4 = Ipv4([0, 0, 0, 0]);
    pub const LOOPBACK: Ipv4 = Ipv4([127, 0, 0, 1]);
    pub const BROADCAST: Ipv4 = Ipv4([255, 255, 255, 255]);

    pub const fn new(a: u8, b: u8, c: u8, d: u8) -> Self {
        Ipv4([a, b, c, d])
    }
    pub fn to_u32(self) -> u32 {
        u32::from_be_bytes(self.0)
    }
    pub fn is_loopback(self) -> bool {
        self.0[0] == 127
    }
    pub fn is_unspecified(self) -> bool {
        self == Self::UNSPECIFIED
    }
    /// Multicast (224/4), limited broadcast or the reserved 240/4 block.
    pub fn is_group(self) -> bool {
        self.0[0] >= 224
    }
    /// True if `self` is inside `net`/`prefix` (prefix 0..=32).
    pub fn in_net(self, net: Ipv4, prefix: u8) -> bool {
        if prefix == 0 {
            return true;
        }
        let mask = u32::MAX << (32 - u32::from(prefix.min(32)));
        self.to_u32() & mask == net.to_u32() & mask
    }
}

impl fmt::Display for Ipv4 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [a, b, c, d] = self.0;
        write!(f, "{a}.{b}.{c}.{d}")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct SockAddr {
    pub ip: Ipv4,
    pub port: u16,
}

impl SockAddr {
    pub const fn new(ip: Ipv4, port: u16) -> Self {
        Self { ip, port }
    }
}

impl fmt::Display for SockAddr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.ip, self.port)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nets() {
        let n = Ipv4::new(10, 0, 88, 0);
        assert!(Ipv4::new(10, 0, 88, 7).in_net(n, 24));
        assert!(!Ipv4::new(10, 0, 89, 7).in_net(n, 24));
        assert!(Ipv4::new(1, 2, 3, 4).in_net(n, 0));
        assert!(Ipv4::new(127, 9, 9, 9).is_loopback());
        assert!(Ipv4::BROADCAST.is_group());
        assert_eq!(
            format!("{}", SockAddr::new(Ipv4::LOOPBACK, 80)),
            "127.0.0.1:80"
        );
    }
}
