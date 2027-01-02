//! Opt-in C05 root bootstrap for one job with up to two services. EL1 owns the
//! receive port in the initial task's kernel service space for this boot.
use super::Ports;
use tirol_mach::{abi::*, msg, Ipc, MsgErr, TaskId, MAX_NAMES};
use tirol_mig::{
    codec::{error_reply, Commit},
    wire, Request, Server,
};

pub(super) struct Registry {
    owner: TaskId,
    server: Server,
}

impl Registry {
    pub(super) fn owns(&self, ipc: &Ipc, task: TaskId, name: u32) -> bool {
        ipc.sends_to(task, name, self.owner, self.server.bootstrap())
    }

    pub(super) fn reap(&mut self, ipc: &mut Ipc) {
        for slot in 0..tirol_mig::bootstrap::MAX_SERVICES as u8 {
            let port = self.server.port(slot);
            if port != PORT_NULL
                && ipc.mod_refs(self.owner, port, RIGHT_DEAD_NAME, 0) == KERN_SUCCESS
            {
                ipc.deallocate(self.owner, port);
                self.server.forget(slot);
            }
        }
    }
}

// Called during boot before entering EL0. A failed declaration aborts boot.
#[no_mangle]
pub extern "C" fn c05_registry_init(ports: &mut Ports) -> u32 {
    let Some(name) = option_env!("C05_BOOTSTRAP_SERVICE") else {
        return 1;
    };
    declare(ports, name, option_env!("C05_BOOTSTRAP_SECOND_SERVICE"))
}

pub(super) fn declare(ports: &mut Ports, name: &str, second: Option<&str>) -> u32 {
    // No consent broker exists. Only the listener's two bootstrap endpoints
    // may be published, even by build configuration. Validate before allocation.
    let allowed = |service: &str| {
        matches!(
            service,
            "com.apple.coreservices.launchservicesd.mach"
                | "com.apple.coreservices.launchservicesd"
        )
    };
    if !allowed(name) || second.is_some_and(|other| other == name || !allowed(other)) {
        return 1;
    }
    let Some((owner, _, _)) = ports.thread else {
        return 1;
    };
    let ipc = &mut ports.ipc;
    let Some(bootstrap) = ipc.alloc_receive(owner) else {
        return 1;
    };
    if ipc.make_send_local(owner, bootstrap) != 0 {
        return 1;
    }
    let mut server = Server::new(bootstrap);
    for service in [Some(name), second].into_iter().flatten() {
        let Some(endpoint) = ipc.alloc_receive(owner) else {
            return 1;
        };
        if ipc.make_send_local(owner, endpoint) != 0
            || server.declare(service.as_bytes(), endpoint).is_err()
        {
            return 1;
        }
    }
    ports.bootstrap = bootstrap;
    ports.registry = Some(Registry { owner, server });
    0
}

fn status(e: MsgErr) -> u32 {
    match e {
        MsgErr::Ret(code) => code,
        MsgErr::Wait(_) => SEND_NO_BUFFER,
        MsgErr::Unsupported(_) => SEND_INVALID_HEADER,
    }
}

// The synchronous dispatcher validates a complete writable response and
// accepts only simple requests. No descriptors need rollback on input.
#[no_mangle]
pub extern "C" fn c05_registry_call(
    ports: &mut Ports,
    args: &[u64; 7],
    buf: &mut [u8; wire::LOOK_UP2_REQ],
    used: &mut u32,
) -> u32 {
    match serve(ports, args, buf) {
        Ok(size) => {
            *used = size as u32;
            0
        }
        Err(code) => code,
    }
}

fn serve(ports: &mut Ports, args: &[u64; 7], buf: &mut [u8]) -> Result<usize, u32> {
    let registry = ports.registry.as_mut().ok_or(SEND_INVALID_DEST)?;
    let (_, _, task) = ports.thread.ok_or(SEND_INVALID_DEST)?;
    let ipc = &mut ports.ipc;
    let size = args[2] as u32 as usize;
    let request = msg::parse_send(buf.get(..size).ok_or(SEND_TOO_LARGE)?).map_err(status)?;
    let lookup = match (request.id, size, args[1] as u32) {
        (wire::CHECK_IN2, wire::CHECK_IN2_REQ, 3) => false,
        (wire::LOOK_UP2, wire::LOOK_UP2_REQ, 0x0300_0003) => true,
        _ => return Err(SEND_INVALID_HEADER),
    };
    if request.remote_disp != COPY_SEND || !registry.owns(ipc, task, request.remote) {
        return Err(SEND_INVALID_DEST);
    }
    if request.complex || request.voucher != 0 || args[5] as u32 != 0 || args[6] as u32 != 0 {
        return Err(SEND_INVALID_HEADER);
    }
    let reply = request.local;
    if request.local_disp != MAKE_SEND_ONCE
        || reply != args[4] as u32
        || ipc.queued(task, reply) != Some(0)
    {
        return Err(SEND_INVALID_REPLY);
    }
    let owner = registry.owner;
    // Reserve room for the incoming send-once right and the returned
    // descriptor. No other task runs between these checks and delivery.
    if ipc.live_names(owner) >= MAX_NAMES || ipc.live_names(task) >= MAX_NAMES {
        return Err(SEND_NO_BUFFER);
    }
    let boot = registry.server.bootstrap();
    if ipc.queued(owner, boot) != Some(0) {
        return Err(SEND_NO_BUFFER);
    }
    ipc.send_audited(task, &request, super::delivery::current_audit())
        .map_err(status)?;
    let mut input = [0u8; wire::MAX_MSG + TRAILER_SIZE];
    ipc.receive(owner, boot, input.len() as u32, &mut |b| {
        input[..b.len()].copy_from_slice(b);
        true
    })
    .map_err(status)?;
    registry.reap(ipc);
    if lookup {
        // Only the local root registry exists. Strict + privileged is the
        // LaunchServices default. Without SPECIFIC_INSTANCE, libbootstrap
        // leaves UUID bytes unspecified. The F05 codec expects zero there.
        let flags = u64::from_le_bytes(input[180..188].try_into().unwrap());
        if matches!(flags, 0 | 0x88) {
            input[164..188].fill(0);
        }
    }
    let mut output = [0u8; wire::MAX_MSG];
    let outcome = registry.server.handle(&input, &mut output);
    let req = Request::parse(&input);
    let (len, commit) = if matches!(outcome.commit, Commit::CheckIn(_)) && !ports.service_job {
        (
            error_reply(&mut output, &req, wire::BOOTSTRAP_NOT_PRIVILEGED),
            Commit::None,
        )
    } else {
        (outcome.reply, outcome.commit)
    };
    // This response comes from the EL1 registry itself. The listener's
    // messages continue to carry the listener's actual guest credentials.
    let sent = msg::parse_send(&output[..len]).and_then(|m| ipc.send_audited(owner, &m, [0; 8]));
    if let Err(e) = sent {
        ipc.deallocate(owner, req.reply.name);
        return Err(status(e));
    }
    let mut used = 0;
    let mut write = |b: &[u8]| {
        buf[..b.len()].copy_from_slice(b);
        used = b.len();
        true
    };
    let capacity = args[3] as u32;
    if lookup {
        ipc.receive_audited(task, reply, capacity, &mut write)
    } else {
        ipc.receive(task, reply, capacity, &mut write)
    }
    .map_err(status)?;
    registry.server.commit(commit);
    Ok(used)
}
