//! Independent listener. One fixed-size request per connection. No shared
//! stream cursor between tasks or between policy and Wayland traffic.
use super::*;

const PATH: &[u8] = b"/tmp/tirol-launcher";
type Service = crate::display::launcher::Service;

pub(super) struct Listener {
    socket: SockId,
    clients: [Option<Client>; 2],
}

struct Client {
    socket: SockId,
    bytes: [u8; 12],
    used: usize,
}

fn reap(bsd: &mut LocalBsd, files: &mut VfsFiles<'_, Guest>) {
    while let Some(h) = bsd.net.take_dead_file() {
        files.close(h);
    }
}

impl Listener {
    pub(super) fn new(bsd: &mut LocalBsd) -> Result<Self, ()> {
        let addr = Addr::Unix(UnixName::from_path(PATH).map_err(|_| ())?);
        let socket = bsd.net.socket(AF_UNIX, SOCK_STREAM, 0).map_err(|_| ())?;
        if bsd.net.bind(socket, &addr).is_err() {
            bsd.net.release(socket);
            return Err(());
        }
        if bsd.net.listen(socket, 2).is_err() {
            bsd.net.unlink_name(PATH);
            bsd.net.release(socket);
            return Err(());
        }
        Ok(Self {
            socket,
            clients: [None, None],
        })
    }

    pub(super) fn close(&mut self, bsd: &mut LocalBsd, files: &mut VfsFiles<'_, Guest>) {
        for c in self.clients.iter_mut().filter_map(Option::take) {
            bsd.net.release(c.socket);
        }
        bsd.net.unlink_name(PATH);
        bsd.net.release(self.socket);
        reap(bsd, files);
    }

    pub(super) fn pump(
        &mut self,
        bsd: &mut LocalBsd,
        files: &mut VfsFiles<'_, Guest>,
        service: &mut Service,
    ) {
        for slot in &mut self.clients {
            if slot.is_none() {
                if let Ok((socket, _)) = bsd.net.accept(self.socket) {
                    *slot = Some(Client {
                        socket,
                        bytes: [0; 12],
                        used: 0,
                    });
                }
            }
            if let Some(c) = slot {
                if c.finished(bsd, files, service) {
                    bsd.net.release(c.socket);
                    *slot = None;
                }
            }
        }
        reap(bsd, files);
    }
}

impl Client {
    fn finished(
        &mut self,
        bsd: &mut LocalBsd,
        files: &mut VfsFiles<'_, Guest>,
        service: &mut Service,
    ) -> bool {
        let mut rights = Rights::none();
        let count = match bsd.net.recv(
            self.socket,
            &mut self.bytes[self.used..],
            0,
            true,
            &mut Addr::None,
            &mut rights,
        ) {
            Err(E::Again) => return false,
            Err(_) | Ok((0, _)) => return true,
            Ok((n, _)) => n,
        };
        if !rights.as_slice().is_empty() {
            for obj in rights.as_slice() {
                match *obj {
                    Obj::File(h) => files.close(h),
                    Obj::Sock(s) => bsd.net.release(s),
                }
            }
            return true;
        }
        self.used += count;
        if self.used < 12 {
            return false;
        }
        let cmd = core::array::from_fn(|i| {
            u32::from_le_bytes(self.bytes[i * 4..i * 4 + 4].try_into().unwrap())
        });
        let mut response = [0u8; 52];
        match service.control(cmd) {
            Err(e) => response[..4].copy_from_slice(&e.to_le_bytes()),
            Ok(words) => {
                for (dst, w) in response[4..].chunks_exact_mut(4).zip(words) {
                    dst.copy_from_slice(&w.to_le_bytes());
                }
            }
        }
        // One reply on a fresh stream. Any short send fails closed at the
        // reader, which requires all 52 bytes before using the result.
        let _ = bsd.net.send(self.socket, &response, None, &[]);
        true
    }
}
