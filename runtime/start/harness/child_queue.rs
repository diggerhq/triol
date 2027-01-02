//! K04 objects keyed by live F01 open descriptions, never by a guest fd.
//! All guest tasks share the description pool but resolve their own names.
use super::Files;
use tirol_kevent_ext::engine::{Engine, Target};
use tirol_vfs::{consts::MAX_OPEN, Error};

const PER_PROCESS: usize = 8;
pub(super) type Queues = Engine<MAX_OPEN, 8, 2>;

#[no_mangle]
pub extern "C" fn c05_kqueue(files: &mut Files) -> i64 {
    let (fs, proc) = files.task();
    let (fd, key) = match fs.kqueue(proc, PER_PROCESS) {
        Ok(pair) => pair,
        Err(Error::Errno(e)) => return -i64::from(e.code()),
        Err(_) => return -78,
    };
    if let Err(e) = files.queues.kqueue(i32::from(key)) {
        let (fs, proc) = files.task();
        let _ = fs.close(proc, fd);
        return -i64::from(e);
    }
    i64::from(fd)
}

// Called after close, dup2, exec and exit, before another guest allocation.
// Aliases retain the K04 object until the final reference goes away.
#[no_mangle]
pub extern "C" fn c05_reap_kqueues(files: &mut Files) {
    for key in 0..MAX_OPEN as u16 {
        let id = i32::from(key);
        if !files.fs.is_kqueue(key) && files.queues.exists(Target::Fd(id)) {
            files.queues.fd_closed(id, &mut |_| {});
        }
    }
}
