//! Bank zero owns both the launcher's kernel endpoints and the root
//! registry. Ordinary child exec would destroy the latter with the former.
use super::{Files, Ports, Service};
use tirol_mach::{abi::PORT_DEAD, MAX_NAMES};

/// Call after validating the complete replacement and reserving a PID
/// version. On zero leave the old process running. Otherwise install the
/// returned thread send name and advance the version without changing PID.
#[no_mangle]
pub extern "C" fn c05_parent_exec(files: &mut Files, ports: &mut Ports) -> u32 {
    let Some((owner, _, old)) = ports.thread else {
        return 0;
    };
    let registry = &mut ports.registry;
    if registry.as_ref().is_some_and(|r| owner != r.owner()) || ports.service_job {
        return 0;
    }

    // Snapshot only the old owner names. Never copy or restore the shared
    // IPC pool, which also contains the parked listener and queued rights.
    let ipc = &mut ports.ipc;
    let mut names = [0; (MAX_NAMES + 1) * 7];
    if ipc.space_table(owner, &mut names).is_err() {
        return 0;
    }
    let mut staged = [0; 3];
    let mut prepare = || {
        for name in &mut staged {
            *name = ipc.alloc_receive(owner)?;
        }
        ipc.exec_task(old, owner, staged[0])
    };
    let Some((task, send)) = prepare() else {
        for name in staged.into_iter().filter(|n| *n != 0) {
            ipc.destroy_name(owner, name);
        }
        return 0;
    };

    // Commit. Preserve the task's bootstrap special send right even when
    // it was redirected to another process. An alias of a retiring kernel
    // receive right must die with that endpoint.
    ports.watches.teardown(old);
    for row in names.chunks_exact(7) {
        let name = row[0];
        if name == 0 || registry.as_ref().is_some_and(|r| r.retains(name)) {
            continue;
        }
        if name == ports.bootstrap {
            if row[2] & (1 << 17) == 0 {
                continue;
            }
            ports.bootstrap = PORT_DEAD;
        }
        ipc.destroy_name(owner, name);
    }
    if let Some(registry) = registry {
        registry.reap(ipc);
    }
    let [thread, host, task_name] = staged;
    ports.thread = Some((owner, thread, task));
    ports.host = Service {
        receive: host,
        ..Service::EMPTY
    };
    ports.clock = Service::EMPTY;
    ports.semaphores = [(Service::EMPTY, 0); 8];
    ports.task_name = task_name;
    ports.service_job = false;
    let (fs, proc) = files.task();
    fs.close_on_exec(proc);
    send
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{c05_thread_init, delivery::Local, registry::*, C05_FILES, EMPTY_PORTS};
    use tirol_mach::{abi::*, msg};
    use tirol_mig::{bootstrap, wire};
    use tirol_vfs::{consts::*, Slot};

    // The C scheduler normally supplies this token. This host test exercises
    // port lifetimes only. It does not authenticate a guest process.
    #[no_mangle]
    extern "C" fn c05_task_audit(words: &mut [u32; 8]) {
        *words = [0; 8];
    }

    const SERVICE: &str = "com.apple.coreservices.launchservicesd.mach";

    fn endpoint(p: &mut Ports, check_in: bool) -> u32 {
        let boot = p.get_bootstrap().unwrap();
        let task = p.thread.unwrap().2;
        let reply = p.ipc.alloc_receive(task).unwrap();
        let mut buf = [0; wire::LOOK_UP2_REQ];
        let name = SERVICE.as_bytes();
        let (size, options) = if check_in {
            (bootstrap::encode_check_in(&mut buf, boot, reply, name), 3)
        } else {
            (
                bootstrap::encode_look_up(&mut buf, boot, reply, name, 0, [0; 16], 0),
                0x03000003,
            )
        };
        let args = [0, options, size.unwrap() as u64, 108, reply as u64, 0, 0];
        let mut used = 0;
        assert_eq!(c05_registry_call(p, &args, &mut buf, &mut used), 0);
        assert!(used >= 40);
        u32::from_le_bytes(buf[28..32].try_into().unwrap())
    }

    #[test]
    fn parent_replacement() {
        // SAFETY: this is the only harness test using the static VFS.
        let files = unsafe { &mut *core::ptr::addr_of_mut!(C05_FILES) };
        let (fs, proc) = files.task();
        fs.fcntl(proc, 1, F_SETFD, 1).unwrap();
        let mut p = EMPTY_PORTS;
        assert_ne!(c05_thread_init(&mut p), 0);
        assert_eq!(
            declare(
                &mut p,
                SERVICE,
                Some("com.apple.coreservices.launchservicesd")
            ),
            0
        );
        let (owner, thread, old) = p.thread.unwrap();
        let old_name = p.task_name;
        let mut parked = Local::EMPTY;
        assert_ne!(p.replace_space(&mut parked), 0);
        p.service_job = true;
        let listener = p.thread.unwrap().2;
        let rx = endpoint(&mut p, true);
        let stale = p.ipc.insert_send(owner, old_name, listener).unwrap();
        let stale_thread = p.ipc.insert_send(owner, thread, listener).unwrap();
        let control = p.ipc.task_self(old).unwrap();
        let stale_control = p.ipc.insert_send(old, control, listener).unwrap();
        assert_eq!(c05_parent_exec(files, &mut p), 0);
        parked.swap(&mut p);

        let dst = endpoint(&mut p, false);
        let mut buf = [0; 64];
        let n = msg::encode_send(&mut buf, (dst, COPY_SEND), (0, 0), 42, None, b"ping");
        p.ipc
            .send(old, &msg::parse_send(&buf[..n]).unwrap())
            .unwrap();

        // The launcher can also own a receive right. Its peer may already
        // have sent to that exact name before the launcher calls exec.
        let inbox = p.ipc.alloc_receive(old).unwrap();
        let peer_send = p.ipc.insert_send(old, inbox, listener).unwrap();
        let n = msg::encode_send(&mut buf, (peer_send, COPY_SEND), (0, 0), 43, None, b"pong");
        p.ipc
            .send(listener, &msg::parse_send(&buf[..n]).unwrap())
            .unwrap();

        // Leave room for only two of three staged endpoints.
        let mut filler = 0;
        while p.ipc.live_names(owner) < MAX_NAMES - 2 {
            filler = p.ipc.alloc_receive(owner).unwrap();
        }
        let before = p.ipc.live_ports();
        for _ in 0..4 {
            assert_eq!(c05_parent_exec(files, &mut p), 0);
            assert_eq!(p.ipc.live_ports(), before);
            assert_eq!(p.thread, Some((owner, thread, old)));
            assert!(p.ipc.sends_to(listener, stale, owner, old_name));
            assert!(p.ipc.sends_to(old, dst, listener, rx));
            assert_eq!(p.ipc.queued(listener, rx), Some(1));
            assert!(matches!(files.task().1.slot(1), Slot::Console(1)));
            p.ipc.audit().unwrap();
        }
        assert_eq!(p.ipc.destroy_name(owner, filler), 0);
        // The thread send right needs a slot in the inherited user space.
        let mut sets = [0; MAX_NAMES];
        for set in &mut sets {
            let Some(name) = p.ipc.alloc_set(old) else {
                break;
            };
            *set = name;
        }
        let before = p.ipc.live_ports();
        assert_eq!(c05_parent_exec(files, &mut p), 0);
        assert_eq!(p.ipc.live_ports(), before);
        assert_eq!(p.ipc.queued(old, inbox), Some(1));
        assert!(p.ipc.sends_to(listener, stale, owner, old_name));
        assert!(matches!(files.task().1.slot(1), Slot::Console(1)));
        p.ipc.audit().unwrap();
        for set in sets.into_iter().filter(|name| *name != 0) {
            assert_eq!(p.ipc.destroy_name(old, set), 0);
        }
        let send = c05_parent_exec(files, &mut p);
        assert_ne!(send, 0);
        let (same, fresh, task) = p.thread.unwrap();
        assert_eq!(same, owner);
        assert!(p.ipc.sends_to(listener, peer_send, task, inbox));
        p.ipc
            .receive(task, inbox, 64, &mut |b| {
                assert_eq!(&b[24..28], b"pong");
                true
            })
            .unwrap();
        assert_ne!(old, task);
        assert!(p.ipc.sends_to(task, send, owner, fresh));
        for name in [stale, stale_thread, stale_control] {
            assert_eq!(p.ipc.port_type(listener, name), Ok(1 << 20));
        }
        assert_eq!(p.ipc.queued(listener, rx), Some(1));
        let dst = endpoint(&mut p, false);
        assert!(p.ipc.sends_to(task, dst, listener, rx));
        assert!(matches!(files.task().1.slot(1), Slot::Free));
        assert!(matches!(files.task().1.slot(2), Slot::Console(2)));
        assert!(!p.service_job);

        // A separately supplied bootstrap special right survives another exec.
        p.set_bootstrap(dst).unwrap();
        assert_ne!(c05_parent_exec(files, &mut p), 0);
        let next = p.get_bootstrap().unwrap();
        assert!(p.ipc.sends_to(p.thread.unwrap().2, next, listener, rx));
        p.ipc.audit().unwrap();
    }
}
