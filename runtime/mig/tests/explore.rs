//! Seeded random walks through F04's trap layer: random valid and corrupted requests
//! with random reply rights and carried descriptors, check-ins whose owners later drop
//! the service, and look-ups of dead services. After every step: F04's `audit()` holds
//! and the server holds exactly its bootstrap port, its task-self name and one name per
//! live service. After teardown nothing is left.
mod common;
use common::*;
use tirol_mig::bootstrap::{self, Server};
use tirol_mig::codec::Request;
use tirol_mig::port::{self, release, Mach, Served};
use tirol_mig::wire::*;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

const NAMES: [&[u8]; 4] = [b"a.one", b"a.two", b"a.three", b"none"];

fn walk(seed: u64, steps: usize, seen: &mut Vec<String>) {
    let mut r = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let mut g = Guest::new(3);
    let mut srv = {
        let mut p = Port::new(&mut g, 0);
        let bport = p.reply_port();
        let mut s = Server::new(bport);
        for n in &NAMES[..3] {
            port::add_service(&mut p, &mut s, n).unwrap();
        }
        s
    };
    let bp: Vec<u32> = (0..3)
        .map(|t| {
            if t == 0 {
                0
            } else {
                g.ipc
                    .insert_send(g.id(0), srv.bootstrap(), g.id(t))
                    .unwrap()
            }
        })
        .collect();
    // Rights the two client tasks keep between steps.
    let mut kept: Vec<(usize, tirol_mig::Carried)> = vec![];
    for _ in 0..steps {
        let t = 1 + r.below(2) as usize;
        match r.below(10) {
            // Drop a kept right (a checked-in receive right kills the service).
            0 | 1 if !kept.is_empty() => {
                let i = r.below(kept.len() as u64) as usize;
                let (kt, c) = kept.swap_remove(i);
                release(&mut Port::new(&mut g, kt), &[c]);
            }
            _ => {
                let mut p = Port::new(&mut g, t);
                let rp = p.reply_port();
                let extra = p.reply_port();
                let name = NAMES[r.below(4) as usize];
                let mut b = [0u8; MAX_MSG + TRAILER_SIZE];
                let mut n = if r.below(2) == 0 {
                    bootstrap::encode_check_in(&mut b, bp[t], rp, name).unwrap()
                } else {
                    bootstrap::encode_look_up(&mut b, bp[t], rp, name, 0, [0; 16], 0).unwrap()
                };
                // Reply right: send-once (usual), send, or none.
                let rd = [MAKE_SEND_ONCE, MAKE_SEND_ONCE, MAKE_SEND, 0][r.below(4) as usize];
                b[1] = rd;
                if rd == 0 {
                    b[12..16].fill(0);
                }
                // Corrupt: random byte, random id, truncation.
                match r.below(6) {
                    0 => {
                        let i = HEADER_SIZE + r.below((n - HEADER_SIZE) as u64) as usize;
                        b[i] = r.next() as u8;
                    }
                    1 => b[20..24].copy_from_slice(&(398 + r.below(10) as u32).to_le_bytes()),
                    2 => {
                        n -= 4 * (1 + r.below(4) as usize);
                        b[4..8].copy_from_slice(&(n as u32).to_le_bytes());
                    }
                    _ => {}
                }
                // Sometimes carry descriptors (make complex, prepend after header).
                if r.below(4) == 0 {
                    let body = b[HEADER_SIZE..n].to_vec();
                    let d = [(extra, MAKE_SEND), (extra, MOVE_RECEIVE)][r.below(2) as usize];
                    let bits = u32::from_le_bytes(b[0..4].try_into().unwrap()) | BITS_COMPLEX;
                    b[0..4].copy_from_slice(&bits.to_le_bytes());
                    b[24..28].copy_from_slice(&1u32.to_le_bytes());
                    b[28..32].copy_from_slice(&d.0.to_le_bytes());
                    b[32..36].fill(0);
                    b[36..40].copy_from_slice(&(u32::from(d.1) << 16).to_le_bytes());
                    b[40..40 + body.len()].copy_from_slice(&body);
                    n += 16;
                    b[4..8].copy_from_slice(&(n as u32).to_le_bytes());
                }
                let kr = p.msg(&mut b, SEND_MSG | SEND_TIMEOUT, n as u32, 0, 0, 0);
                let mut sp = Port::new(&mut g, 0);
                loop {
                    match port::serve_one(&mut sp, &mut srv) {
                        Served::Idle => break,
                        Served::Replied { code, .. } => seen.push(format!("code {code}")),
                        other => seen.push(format!("{other:?}").split(' ').next().unwrap().into()),
                    }
                }
                let mut p = Port::new(&mut g, t);
                let _ = kr;
                let mut rb = [0u8; MAX_MSG + TRAILER_SIZE];
                if p.msg(
                    &mut rb,
                    RCV_MSG | RCV_TIMEOUT,
                    0,
                    (MAX_MSG + TRAILER_SIZE) as u32,
                    rp,
                    0,
                ) == 0
                {
                    let got = Request::parse(&rb);
                    let rights = got.rights();
                    for c in rights.as_slice() {
                        if r.below(2) == 0 {
                            kept.push((t, *c));
                        } else {
                            release(&mut p, &[*c]);
                        }
                    }
                }
                // A send reply right comes back merged with rp; drop both halves.
                p.mod_refs(rp, RIGHT_RECEIVE, -1);
                if rd == MAKE_SEND {
                    p.deallocate(rp);
                }
                let _ = p.mod_refs(extra, RIGHT_RECEIVE, -1);
                kept.retain(|(kt, c)| !(*kt == t && (c.name == rp || c.name == extra)));
            }
        }
        g.ipc.audit().unwrap();
        // Dead services are noticed lazily (at the next look-up), so count them apart.
        let live = srv.live();
        if live < 3 {
            seen.push("service died".into());
        }
        assert_eq!(g.names(0), 2 + live, "server name count (seed {seed})");
    }
    let mut sp = Port::new(&mut g, 0);
    port::shutdown(&mut sp, &mut srv);
    assert_eq!(g.names(0), 1, "server leaked (seed {seed})");
    for t in 0..3 {
        let id = g.id(t);
        g.ipc.destroy_task(id);
        g.ipc.audit().unwrap();
    }
    assert_eq!(
        (g.ipc.live_ports(), g.ipc.live_kmsgs()),
        (0, 0),
        "seed {seed}"
    );
}

#[test]
fn random_walks_conserve_rights() {
    let mut seen = vec![];
    for seed in 1..=200 {
        walk(seed, 150, &mut seen);
    }
    seen.sort();
    seen.dedup();
    // The walk must reach every outcome, or it proves little.
    for want in [
        "code 0",
        "code 1102",
        "code 1103",
        "code -303",
        "code -304",
        "Dropped",
        "service died",
    ] {
        assert!(
            seen.iter().any(|s| s == want),
            "walk never reached {want}: {seen:?}"
        );
    }
}
