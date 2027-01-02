//! One local Wayland client per boot. K06 transfers SCM_RIGHTS with the
//! corresponding stream bytes. No guest descriptor numbers cross this boundary.
extern crate alloc;

use super::*;
use alloc::vec::Vec;
use tirol_net::{
    addr::{Addr, UnixName},
    fdt::Files as _,
    stack::{Rights, SockId, E},
};
use tirol_vfs::consts::{MAX_FILE, S_IFMT, S_IFREG};

const PATH: &[u8] = b"/tmp/wayland-0";

#[cfg(c05_launcher)]
#[path = "control.rs"]
mod control;

pub struct Peer {
    #[cfg(c05_launcher)]
    control: control::Listener,
    // Slot zero owns the listener, then the accepted stream, then nothing.
    proc: Proc,
    pending: Vec<u8>,
    sent: usize,
    pub display: crate::display::Display,
}

impl Peer {
    pub fn new(bsd: &mut LocalBsd, files: &mut VfsFiles<'_, Guest>) -> Result<Self, ()> {
        let addr = Addr::Unix(UnixName::from_path(PATH).map_err(|_| ())?);
        let mut peer = Self {
            #[cfg(c05_launcher)]
            control: control::Listener::new(bsd)?,
            proc: Proc {
                pid: 0,
                fdt: Fdt::new(),
            },
            pending: Vec::new(),
            sent: 0,
            display: crate::display::Display::new(),
        };
        let result = peer.listen(bsd, files, addr);
        #[cfg(c05_launcher)]
        if result.is_err() {
            peer.control.close(bsd, files);
        }
        result.map(|_| peer)
    }

    fn listen(
        &mut self,
        bsd: &mut LocalBsd,
        files: &mut VfsFiles<'_, Guest>,
        addr: Addr,
    ) -> Result<(), ()> {
        let listener = bsd.net.socket(AF_UNIX, SOCK_STREAM, 0).map_err(|_| ())?;
        self.install(bsd, listener)?;
        if bsd.net.bind(listener, &addr).is_err() {
            bsd.exit(files, &mut self.proc);
            return Err(());
        }
        if bsd.net.listen(listener, 1).is_err() {
            bsd.net.unlink_name(PATH);
            bsd.exit(files, &mut self.proc);
            return Err(());
        }
        Ok(())
    }

    fn install(&mut self, bsd: &mut LocalBsd, socket: SockId) -> Result<(), ()> {
        self.proc
            .fdt
            .install_at(0, Obj::Sock(socket))
            .map_err(|_| bsd.net.release(socket))
    }

    pub fn pump(&mut self, bsd: &mut LocalBsd, files: &mut VfsFiles<'_, Guest>) -> Result<(), ()> {
        #[cfg(c05_launcher)]
        self.control.pump(bsd, files, &mut self.display.launcher);
        let result = self.wayland(bsd, files);
        #[cfg(c05_launcher)]
        if result.is_err() {
            self.control.close(bsd, files);
        }
        result
    }

    fn wayland(&mut self, bsd: &mut LocalBsd, files: &mut VfsFiles<'_, Guest>) -> Result<(), ()> {
        let Ok(entry) = self.proc.fdt.get(0) else {
            return Ok(());
        };
        let Obj::Sock(mut stream) = entry.obj else {
            return Err(());
        };
        // The native stack returns Again instead of waiting. Do not start a
        // second session against a display whose objects belong to the first.
        if bsd.net.is_listening(stream).map_err(|_| ())? {
            stream = match bsd.net.accept(stream) {
                Ok((s, _)) => s,
                Err(E::Again) => return Ok(()),
                Err(_) => return Err(()),
            };
            bsd.exit(files, &mut self.proc);
            self.install(bsd, stream)?;
        }
        let result = self.exchange(bsd, files, stream);
        if result.is_err() {
            bsd.exit(files, &mut self.proc);
        }
        result
    }

    fn exchange(
        &mut self,
        bsd: &mut LocalBsd,
        files: &mut VfsFiles<'_, Guest>,
        stream: SockId,
    ) -> Result<(), ()> {
        let mut bytes = [0u8; 4096];
        loop {
            // Resume short writes before consuming more requests.
            while self.sent < self.pending.len() {
                match bsd.net.send(stream, &self.pending[self.sent..], None, &[]) {
                    Err(E::Again) => return Ok(()),
                    Ok(0) | Err(_) => return Err(()),
                    Ok(n) => self.sent += n,
                }
            }
            let mut rights = Rights::none();
            let n = match bsd
                .net
                .recv(stream, &mut bytes, 0, true, &mut Addr::None, &mut rights)
            {
                Err(E::Again) => return Ok(()),
                Ok((0, _)) => {
                    bsd.exit(files, &mut self.proc);
                    return Ok(());
                }
                Ok((n, _)) => n,
                Err(_) => return Err(()),
            };
            // recv moves every reference to us. Release even the unprocessed
            // ones if a descriptor is invalid or snapshot allocation fails.
            let pools: Result<Vec<_>, _> = rights
                .as_slice()
                .iter()
                .map(|obj| match *obj {
                    Obj::File(h) => snapshot(files, h as i32),
                    Obj::Sock(_) => Err(()),
                })
                .collect();
            for obj in rights.as_slice() {
                match *obj {
                    Obj::File(h) => files.close(h),
                    Obj::Sock(s) => bsd.net.release(s),
                }
            }
            self.pending = self.display.feed(&bytes[..n], pools?)?;
            self.sent = 0;
        }
    }
}

// wl-hello fills the file before passing it, then never writes it again.
// pread preserves the shared open-file offset even after unlink and close.
fn snapshot(files: &mut VfsFiles<'_, Guest>, fd: i32) -> Result<Vec<u8>, ()> {
    let stat = files.vfs.fstat(files.kproc, fd).map_err(|_| ())?;
    if stat.mode & S_IFMT != S_IFREG || stat.size <= 0 || stat.size as u64 > MAX_FILE {
        return Err(());
    }
    let size = stat.size as usize;
    let mut data = Vec::new();
    data.try_reserve_exact(size).map_err(|_| ())?;
    data.resize(size, 0);
    if files
        .vfs
        .pread(files.kproc, fd, &mut data, 0)
        .map_err(|_| ())?
        != size
    {
        return Err(());
    }
    Ok(data)
}
