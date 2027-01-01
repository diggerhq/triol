//! Seeded random walk over the model: every step is followed by a full recount
//! (`audit`), and tearing down every task must leave no port and no message.
mod common;
use common::*;
use tirol_mach::abi::*;
use tirol_mach::msg::Desc;
use tirol_mach::*;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn pick<T: Copy>(&mut self, xs: &[T]) -> T {
        xs[(self.next() % xs.len() as u64) as usize]
    }
}

/// Candidate names: everything a task has ever been handed, plus junk.
fn walk(seed: u64, steps: usize) -> [usize; 6] {
    let mut rng = Rng(seed);
    let mut ipc = Ipc::new();
    let mut tasks: Vec<TaskId> = (0..3).map(|_| ipc.create_task().unwrap()).collect();
    let mut names: Vec<Vec<u32>> = vec![vec![0x7777, PORT_DEAD]; 3];
    let disps = [
        MOVE_RECEIVE,
        MOVE_SEND,
        MOVE_SEND_ONCE,
        COPY_SEND,
        MAKE_SEND,
        MAKE_SEND_ONCE,
    ];
    let mut tally = [0usize; 6]; // sent, send errors, received, receive errors, waits, unsupported
    for step in 0..steps {
        let i = (rng.next() % tasks.len() as u64) as usize;
        let t = tasks[i];
        match rng.next() % 10 {
            0 => {
                if let Some(n) = ipc.alloc_receive(t) {
                    names[i].push(n);
                }
            }
            1 => {
                let j = (rng.next() % tasks.len() as u64) as usize;
                let n = rng.pick(&names[i]);
                if let Some(m) = ipc.insert_send(t, n, tasks[j]) {
                    names[j].push(m);
                }
            }
            2..=4 => {
                let nd = (rng.next() % 3) as usize;
                let desc: Vec<Desc> = (0..nd)
                    .map(|_| Desc {
                        name: rng.pick(&names[i]),
                        disp: rng.pick(&disps),
                    })
                    .collect();
                let remote = (
                    rng.pick(&names[i]),
                    rng.pick(&[
                        COPY_SEND,
                        MOVE_SEND,
                        MAKE_SEND,
                        MOVE_SEND_ONCE,
                        MAKE_SEND_ONCE,
                    ]),
                );
                let local = if rng.next() % 2 == 0 {
                    (0, 0)
                } else {
                    (rng.pick(&names[i]), rng.pick(&disps))
                };
                let r = send(
                    &mut ipc,
                    t,
                    remote,
                    local,
                    if nd > 0 { Some(&desc) } else { None },
                    &step.to_le_bytes()[..4],
                );
                tally[match r {
                    Ok(()) => 0,
                    Err(MsgErr::Ret(_)) => 1,
                    Err(MsgErr::Wait(_)) => 4,
                    Err(MsgErr::Unsupported(_)) => 5,
                }] += 1;
            }
            5..=7 => {
                let n = rng.pick(&names[i]);
                match recv(&mut ipc, t, n) {
                    Ok(g) => {
                        tally[2] += 1;
                        names[i].extend([g.remote, g.local]);
                        names[i].extend(g.desc.iter().map(|d| d.0));
                    }
                    Err(MsgErr::Wait(_)) => tally[4] += 1,
                    Err(_) => tally[3] += 1,
                }
            }
            8 => {
                let n = rng.pick(&names[i]);
                let right =
                    rng.pick(&[RIGHT_SEND, RIGHT_RECEIVE, RIGHT_SEND_ONCE, RIGHT_DEAD_NAME]);
                let delta = rng.pick(&[-2, -1, 0, 1, 2]);
                if rng.next() % 2 == 0 {
                    ipc.mod_refs(t, n, right, delta);
                } else {
                    ipc.deallocate(t, n);
                }
            }
            _ => {
                if rng.next() % 8 == 0 {
                    ipc.destroy_task(t);
                    if let Some(n) = ipc.create_task() {
                        tasks[i] = n;
                        names[i] = vec![0x7777, PORT_DEAD];
                    }
                } else if let Some(n) = ipc.task_self(t) {
                    names[i].push(n);
                }
            }
        }
        if let Err(e) = ipc.audit() {
            panic!("seed {seed:#x} step {step}: {e}");
        }
    }
    for t in tasks {
        ipc.destroy_task(t);
        ipc.audit().unwrap();
    }
    assert_eq!(
        (ipc.live_ports(), ipc.live_kmsgs()),
        (0, 0),
        "seed {seed:#x}: leak after teardown"
    );
    tally
}

#[test]
fn random_walks_conserve_rights() {
    let mut total = [0usize; 6];
    for seed in 1..=200u64 {
        let t = walk(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15), 400);
        for k in 0..6 {
            total[k] += t[k];
        }
    }
    // The walk must actually exercise both outcomes, or it proves nothing.
    eprintln!("sent/send-err/recv/recv-err/wait/unsupported = {total:?}");
    assert!(total.iter().all(|&n| n > 50), "{total:?}");
}
