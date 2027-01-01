//! Network policy: disabled unless the configuration turns it on, and then limited to
//! loopback and an explicit list of fixture hosts on one isolated segment.
use crate::{Ipv4, NetError};

/// Most fixture hosts one segment allows.
pub const MAX_ALLOWED: usize = 8;

/// One isolated segment: the station's own address, the prefix and the hosts it may reach.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Segment {
    pub local: Ipv4,
    pub prefix: u8,
    pub allowed: [Option<Ipv4>; MAX_ALLOWED],
}

impl Segment {
    /// A segment with no reachable hosts yet. `prefix` must be 8..=30 and `local` a host
    /// address in it.
    pub fn new(local: Ipv4, prefix: u8) -> Result<Self, NetError> {
        if !(8..=30).contains(&prefix) || local.is_loopback() || local.is_group() {
            return Err(NetError::Invalid);
        }
        let s = Self {
            local,
            prefix,
            allowed: [None; MAX_ALLOWED],
        };
        if !s.is_host(local) {
            return Err(NetError::Invalid);
        }
        Ok(s)
    }

    /// Allow one host on the segment.
    pub fn allow(mut self, host: Ipv4) -> Result<Self, NetError> {
        if !self.is_host(host) || host == self.local {
            return Err(NetError::Invalid);
        }
        if self.allowed.contains(&Some(host)) {
            return Ok(self);
        }
        let slot = self.allowed.iter_mut().find(|a| a.is_none());
        *slot.ok_or(NetError::TooMany)? = Some(host);
        Ok(self)
    }

    /// A unicast host address inside the prefix (not the network or broadcast address).
    fn is_host(&self, ip: Ipv4) -> bool {
        let host_bits = u32::MAX >> self.prefix;
        let h = ip.to_u32() & host_bits;
        ip.in_net(self.local, self.prefix) && h != 0 && h != host_bits
    }
}

/// Where a permitted destination goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    Loopback,
    Segment,
}

/// The whole network configuration of one guest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Policy {
    enabled: bool,
    segment: Option<Segment>,
}

impl Policy {
    /// Disabled: the same as `Policy::default()`.
    pub const fn disabled() -> Self {
        Self {
            enabled: false,
            segment: None,
        }
    }
    /// Loopback only.
    pub const fn loopback() -> Self {
        Self {
            enabled: true,
            segment: None,
        }
    }
    /// Loopback and one isolated segment.
    pub const fn with_segment(segment: Segment) -> Self {
        Self {
            enabled: true,
            segment: Some(segment),
        }
    }
    pub fn enabled(&self) -> bool {
        self.enabled
    }
    pub fn segment(&self) -> Option<&Segment> {
        self.segment.as_ref()
    }

    /// May a socket be created at all?
    pub fn check_enabled(&self) -> Result<(), NetError> {
        if self.enabled {
            Ok(())
        } else {
            Err(NetError::NetDown)
        }
    }

    /// Decide a destination. Everything not explicitly allowed is `Denied`, which includes
    /// every public address, the rest of the segment, broadcast and multicast.
    pub fn route(&self, dst: Ipv4) -> Result<Route, NetError> {
        self.check_enabled()?;
        if dst.is_unspecified() {
            return Err(NetError::Invalid);
        }
        if dst.is_loopback() {
            return Ok(Route::Loopback);
        }
        match &self.segment {
            Some(s) if s.allowed.contains(&Some(dst)) => Ok(Route::Segment),
            _ => Err(NetError::Denied),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seg() -> Segment {
        Segment::new(Ipv4::new(10, 0, 88, 2), 24)
            .unwrap()
            .allow(Ipv4::new(10, 0, 88, 1))
            .unwrap()
    }

    #[test]
    fn default_is_disabled() {
        let p = Policy::default();
        assert_eq!(p, Policy::disabled());
        assert_eq!(p.check_enabled(), Err(NetError::NetDown));
        assert_eq!(p.route(Ipv4::LOOPBACK), Err(NetError::NetDown));
        assert_eq!(p.route(Ipv4::new(10, 0, 88, 1)), Err(NetError::NetDown));
    }

    #[test]
    fn loopback_only_denies_everything_else() {
        let p = Policy::loopback();
        assert_eq!(p.route(Ipv4::new(127, 0, 0, 9)), Ok(Route::Loopback));
        assert_eq!(p.route(Ipv4::new(10, 0, 88, 1)), Err(NetError::Denied));
        assert_eq!(p.route(Ipv4::new(8, 8, 8, 8)), Err(NetError::Denied));
    }

    #[test]
    fn segment_allows_only_listed_hosts() {
        let p = Policy::with_segment(seg());
        assert_eq!(p.route(Ipv4::new(10, 0, 88, 1)), Ok(Route::Segment));
        assert_eq!(p.route(Ipv4::new(10, 0, 88, 99)), Err(NetError::Denied));
        assert_eq!(p.route(Ipv4::new(10, 0, 88, 255)), Err(NetError::Denied));
        assert_eq!(p.route(Ipv4::new(93, 184, 216, 34)), Err(NetError::Denied));
        assert_eq!(p.route(Ipv4::new(224, 0, 0, 251)), Err(NetError::Denied));
        assert_eq!(p.route(Ipv4::UNSPECIFIED), Err(NetError::Invalid));
    }

    #[test]
    fn segment_rejects_bad_configuration() {
        let l = Ipv4::new(10, 0, 88, 2);
        assert!(Segment::new(l, 4).is_err());
        assert!(Segment::new(l, 31).is_err());
        assert!(Segment::new(Ipv4::new(10, 0, 88, 0), 24).is_err());
        assert!(Segment::new(Ipv4::LOOPBACK, 8).is_err());
        let s = Segment::new(l, 24).unwrap();
        assert!(s.allow(Ipv4::new(8, 8, 8, 8)).is_err(), "off-segment host");
        assert!(s.allow(Ipv4::new(10, 0, 88, 255)).is_err(), "broadcast");
        assert!(s.allow(l).is_err(), "self");
        let mut s = s;
        for i in 0..MAX_ALLOWED as u8 {
            s = s.allow(Ipv4::new(10, 0, 88, 10 + i)).unwrap();
        }
        assert_eq!(s.allow(Ipv4::new(10, 0, 88, 100)), Err(NetError::TooMany));
    }
}
