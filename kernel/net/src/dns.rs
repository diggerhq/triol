//! The guest-local DNS path.
//!
//! The kernel writes `/etc/resolv.conf` (one `nameserver`: the segment's DNS fixture host)
//! and `/etc/hosts` into the F01 tree at boot. A guest resolver reads them and queries
//! the nameserver over an ordinary UDP socket (`sys`), which reaches it through F10's
//! segment. Nothing leaves the segment: the policy allows only fixture hosts.
//!
//! Darwin programs resolve through `mDNSResponder` (a Unix socket at
//! `/var/run/mDNSResponder`); that daemon side is a proposed child (K06-2).

use tirol_network::Policy;

use crate::abi::errno::*;
use crate::stack::{E, R};

/// Darwin's stock `/etc/hosts` entries.
pub const HOSTS: &[u8] =
    b"127.0.0.1\tlocalhost\n255.255.255.255\tbroadcasthost\n::1             localhost\n";

/// The nameserver for this policy: the first host the segment allows.
pub fn nameserver(policy: &Policy) -> Option<[u8; 4]> {
    policy
        .segment()
        .and_then(|s| s.allowed.iter().flatten().next().map(|ip| ip.0))
}

/// `resolv.conf` text for `ns` (empty without one: no DNS).
pub fn resolv_conf(ns: Option<[u8; 4]>, out: &mut [u8; 64]) -> usize {
    let Some(ip) = ns else { return 0 };
    let mut n = 0;
    let mut put = |b: &[u8]| {
        out[n..n + b.len()].copy_from_slice(b);
        n += b.len();
    };
    put(b"nameserver ");
    for (i, o) in ip.iter().enumerate() {
        if i > 0 {
            put(b".");
        }
        let mut d = [0u8; 3];
        let mut k = 0;
        let mut v = *o;
        loop {
            d[k] = b'0' + v % 10;
            k += 1;
            v /= 10;
            if v == 0 {
                break;
            }
        }
        d[..k].reverse();
        put(&d[..k]);
    }
    put(b"\n");
    n
}

/// The first `nameserver` IPv4 address in resolv.conf text (what a resolver does).
pub fn parse_nameserver(conf: &[u8]) -> Option<[u8; 4]> {
    for line in conf.split(|&c| c == b'\n') {
        let Some(line) = line.strip_prefix(b"nameserver") else {
            continue;
        };
        let Some(s) = line.iter().position(|c| !c.is_ascii_whitespace()) else {
            continue;
        };
        if s == 0 {
            continue;
        }
        let mut ip = [0u8; 4];
        let mut parts = line[s..]
            .split(|&c| c == b'.')
            .map(|p| p.iter().take_while(|c| c.is_ascii_digit()).copied());
        for o in ip.iter_mut() {
            let mut v: u32 = 0;
            let mut any = false;
            for c in parts.next()? {
                v = v * 10 + (c - b'0') as u32;
                any = true;
                if v > 255 {
                    return None;
                }
            }
            if !any {
                return None;
            }
            *o = v as u8;
        }
        return Some(ip);
    }
    None
}

fn vfs_err(e: tirol_vfs::Error) -> E {
    match e {
        tirol_vfs::Error::Errno(n) => E::Errno(n.code() as i32),
        tirol_vfs::Error::Unsupported(w) => E::Unsupported(w),
        tirol_vfs::Error::Console(_) => E::Errno(EBADF),
    }
}

fn write_file(
    vfs: &mut tirol_vfs::Vfs,
    p: &mut tirol_vfs::Proc,
    path: &[u8],
    data: &[u8],
) -> R<()> {
    use tirol_vfs::consts::*;
    let fd = vfs
        .open(p, AT_FDCWD, path, O_WRONLY | O_CREAT | O_TRUNC, 0o644)
        .map_err(vfs_err)?;
    let r = vfs.write(p, fd, data).map_err(vfs_err);
    let _ = vfs.close(p, fd);
    r.map(|_| ())
}

/// Write `/etc/resolv.conf` and `/etc/hosts` for `policy` using process `p`.
pub fn install(vfs: &mut tirol_vfs::Vfs, p: &mut tirol_vfs::Proc, policy: &Policy) -> R<()> {
    match vfs.mkdir(p, tirol_vfs::consts::AT_FDCWD, b"/etc", 0o755) {
        Ok(()) | Err(tirol_vfs::Error::Errno(tirol_vfs::Errno::EEXIST)) => {}
        Err(e) => return Err(vfs_err(e)),
    }
    let mut conf = [0u8; 64];
    let n = resolv_conf(nameserver(policy), &mut conf);
    write_file(vfs, p, b"/etc/resolv.conf", &conf[..n])?;
    write_file(vfs, p, b"/etc/hosts", HOSTS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conf_round_trip() {
        let mut b = [0u8; 64];
        let n = resolv_conf(Some([10, 0, 88, 1]), &mut b);
        assert_eq!(&b[..n], b"nameserver 10.0.88.1\n");
        assert_eq!(parse_nameserver(&b[..n]), Some([10, 0, 88, 1]));
        assert_eq!(resolv_conf(None, &mut b), 0);
        assert_eq!(parse_nameserver(b"nameserver 256.0.0.1\n"), None);
        assert_eq!(
            parse_nameserver(b"# x\nnameserver\t192.168.0.10\n"),
            Some([192, 168, 0, 10])
        );
        assert_eq!(parse_nameserver(b"nameserver1.2.3.4\n"), None);
    }
}
