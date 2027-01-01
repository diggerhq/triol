//! Deterministic host schedule explorer.
//!
//! A scenario is a set of tiny thread programs over a shared word array. The
//! explorer runs them against the real [`Scheduler`] on one virtual CPU. Before
//! every user step there is a choice point: let the current thread go on, or
//! deliver a timer interrupt that preempts it. The explorer enumerates every
//! placement of up to `bound` preemptions (depth-first, replaying from the
//! start each time), so each run is reproducible from its decision string.
//!
//! Per schedule it checks: scheduler invariants after every step, that each
//! loaded context is the one saved for that thread (its TLS word is the
//! thread id), the expected process outcome, final memory, and that every
//! resource record handed to `spawn` came back through the release queue.
//! Per scenario it checks that named interleavings (tags) were reached, so a
//! scenario cannot pass without exercising what it claims to.

use crate::sched::*;
use std::collections::BTreeMap;
use std::fmt::Write;

pub const THREADS: usize = 4;
pub const WORDS: usize = 4;
const STEP_LIMIT: usize = 2000;
const SCHEDULE_LIMIT: usize = 200_000;

#[derive(Clone, Copy, Debug)]
pub enum Op {
    Store(usize, u64),
    /// `while mem[a] == v { ulock_wait(a, v) }`: a user load, then the call,
    /// which compares again inside the kernel. Two steps, so a preemption can
    /// land between the load and the call.
    WaitWhile(usize, u64),
    Wake(usize, bool),
    /// Spawn program `p`, its tid into register `r`. The child gets the
    /// parent's tid in its register 3.
    Spawn(usize, usize),
    /// Spawn must fail with `Full`; the ledger must not change.
    SpawnFull(usize),
    Join(usize, ExitStatus),
    JoinErr(usize, Error),
    Detach(usize),
    Cancel(usize),
    Park,
    Unpark(usize),
    Yield,
    Exit(u64),
    ExitProcess(u64),
    Fault,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Outcome {
    Exit(u64),
    Fault,
    Deadlock,
}

/// Interleavings a scenario must reach at least once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tag {
    /// ulock_wait found the value changed after the user load (the wake came
    /// before the wait).
    WaitAgain,
    WaitBlocked,
    WakeNoWaiter,
    PermitConsumed,
    ParkBlocked,
    CancelInterrupted,
    CancelAtEntry,
    JoinZombie,
    JoinBlocked,
    Preempted,
}

pub struct Scenario {
    pub name: &'static str,
    pub programs: &'static [&'static [Op]],
    pub outcome: Outcome,
    pub final_mem: &'static [(usize, u64)],
    pub tags: &'static [Tag],
}

/// User-visible thread registers. `tls` stands in for TPIDRRO_EL0: the
/// explorer sets it to the thread id at spawn and checks it on every load.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ctx {
    prog: u8,
    pc: u16,
    /// 1 after the user load of a `WaitWhile` found the awaited value.
    phase: u8,
    regs: [u64; 4],
    tls: u64,
}

struct Run<'a> {
    sc: &'a Scenario,
    s: Scheduler<Ctx, THREADS>,
    mem: [u64; WORDS],
    live: Option<Ctx>,
    spawned: u64,
    released: u64,
    next_res: u64,
    tags: Vec<Tag>,
}

pub struct ScheduleResult {
    pub decisions: String,
    pub result: Result<Outcome, String>,
}

impl<'a> Run<'a> {
    fn new(sc: &'a Scenario) -> Result<Self, String> {
        let mut r = Run {
            sc,
            s: Scheduler::new(Ctx::default(), 1),
            mem: [0; WORDS],
            live: None,
            spawned: 0,
            released: 0,
            next_res: 1,
            tags: Vec::new(),
        };
        r.spawn(0, 0).map_err(|e| format!("{e:?}"))?;
        r.switch()?;
        Ok(r)
    }

    fn spawn(&mut self, prog: usize, parent: u64) -> Result<Tid, Error> {
        let res = Resources {
            stack: self.next_res,
            tls: self.next_res + 1,
        };
        let mut ctx = Ctx {
            prog: prog as u8,
            ..Ctx::default()
        };
        ctx.regs[3] = parent;
        let tid = self.s.spawn(ctx, res)?;
        self.next_res += 2;
        self.spawned += 1;
        let slot = tid.slot;
        self.s.ctx_mut(slot).tls = tid.raw();
        Ok(tid)
    }

    /// Apply `pick`. Returns Some(outcome) if the process ended.
    fn switch(&mut self) -> Result<Option<Outcome>, String> {
        match self.s.pick() {
            Pick::Same(_) => Ok(None),
            Pick::Switch { save, load } => {
                if let Some(sv) = save {
                    *self.s.ctx_mut(sv) = self.live.take().ok_or("switch without live context")?;
                }
                let mut ctx = *self.s.ctx(load);
                if ctx.tls != self.s.tid(load).raw() {
                    return Err(format!(
                        "slot {load} loaded a context with tls {:#x}",
                        ctx.tls
                    ));
                }
                match self.s.take_delivery(load) {
                    None => {}
                    Some(Ok(Delivery::Woken)) => ctx.phase = 0,
                    Some(Ok(Delivery::Joined(st))) => {
                        let Op::Join(_, want) = self.op_of(&ctx) else {
                            return Err("join result for a thread not in join".into());
                        };
                        if st != want {
                            return Err(format!("join returned {st:?}, want {want:?}"));
                        }
                        ctx.pc += 1;
                    }
                    Some(Err(Error::Canceled)) => {
                        self.live = Some(ctx);
                        self.tag(Tag::CancelInterrupted);
                        self.s
                            .exit(ExitStatus::Canceled)
                            .map_err(|e| format!("{e:?}"))?;
                        self.live = None;
                        return self.switch();
                    }
                    Some(Err(e)) => return Err(format!("unexpected delivery {e:?}")),
                }
                self.live = Some(ctx);
                Ok(None)
            }
            Pick::ProcessExit => self.end(Outcome::Exit(0)),
            Pick::Deadlock => self.end(Outcome::Deadlock),
        }
    }

    fn end(&mut self, o: Outcome) -> Result<Option<Outcome>, String> {
        for &(a, v) in self.sc.final_mem {
            if self.mem[a] != v {
                return Err(format!("final mem[{a}] = {}, want {v}", self.mem[a]));
            }
        }
        self.s.teardown();
        self.live = None;
        while self.s.take_released().is_some() {
            self.released += 1;
        }
        if self.s.used() != 0 || self.s.held_resources() != 0 {
            return Err("slots or resources left after teardown".into());
        }
        if self.released != self.spawned {
            return Err(format!(
                "ledger: {} resource records spawned, {} released",
                self.spawned, self.released
            ));
        }
        Ok(Some(o))
    }

    fn op_of(&self, ctx: &Ctx) -> Op {
        let p = self.sc.programs[ctx.prog as usize];
        *p.get(ctx.pc as usize).unwrap_or(&Op::Exit(0))
    }

    fn tag(&mut self, t: Tag) {
        if !self.tags.contains(&t) {
            self.tags.push(t);
        }
    }

    fn reg_tid(&self, ctx: &Ctx, r: usize) -> Tid {
        Tid::from_raw(ctx.regs[r]).unwrap_or(Tid { slot: 0, gen: 0 })
    }

    /// Run one user step of the current thread.
    fn step(&mut self) -> Result<Option<Outcome>, String> {
        let mut c = self.live.ok_or("no live context")?;
        let cur = self.s.current().ok_or("no current thread")?;
        if c.tls != cur.raw() {
            return Err("live context does not belong to the current thread".into());
        }
        let err = |e: Error| format!("{e:?}");
        let mut next = true;
        // Canceled at a cancellation point: the thread ends (libpthread's job).
        macro_rules! cancel_point {
            ($r:expr) => {
                match $r {
                    Err(Error::Canceled) => {
                        self.tag(Tag::CancelAtEntry);
                        self.live = None;
                        self.s.exit(ExitStatus::Canceled).map_err(err)?;
                        return self.switch();
                    }
                    other => other,
                }
            };
        }
        match self.op_of(&c) {
            Op::Store(a, v) => self.mem[a] = v,
            Op::WaitWhile(a, v) => {
                if c.phase == 0 {
                    if self.mem[a] == v {
                        c.phase = 1;
                    }
                    next = self.mem[a] != v;
                } else {
                    let r = cancel_point!(self.s.ulock_wait(a as u64, self.mem[a] == v));
                    next = false;
                    c.phase = 0;
                    match r {
                        Ok(Call::Blocked) => self.tag(Tag::WaitBlocked),
                        Err(Error::Again) => self.tag(Tag::WaitAgain),
                        other => return Err(format!("ulock_wait: {other:?}")),
                    }
                }
            }
            Op::Wake(a, all) => {
                if self.s.ulock_wake(a as u64, all) == 0 {
                    self.tag(Tag::WakeNoWaiter);
                }
            }
            Op::Spawn(p, r) => {
                let t = self.spawn(p, cur.raw()).map_err(err)?;
                c.regs[r] = t.raw();
            }
            Op::SpawnFull(p) => {
                let before = (self.s.used(), self.s.held_resources(), self.spawned);
                match self.spawn(p, cur.raw()) {
                    Err(Error::Full) => {}
                    other => return Err(format!("spawn past capacity gave {other:?}")),
                }
                if before != (self.s.used(), self.s.held_resources(), self.spawned) {
                    return Err("failed spawn changed the ledger".into());
                }
            }
            Op::Join(r, _) => {
                let t = self.reg_tid(&c, r);
                match cancel_point!(self.s.join(t)) {
                    Ok(Call::Blocked) => {
                        self.tag(Tag::JoinBlocked);
                        next = false;
                    }
                    Ok(Call::Done(Delivery::Joined(st))) => {
                        self.tag(Tag::JoinZombie);
                        let Op::Join(_, want) = self.op_of(&c) else {
                            unreachable!()
                        };
                        if st != want {
                            return Err(format!("join returned {st:?}, want {want:?}"));
                        }
                    }
                    other => return Err(format!("join: {other:?}")),
                }
            }
            Op::JoinErr(r, want) => {
                let t = self.reg_tid(&c, r);
                match self.s.join(t) {
                    Err(e) if e == want => {}
                    other => return Err(format!("join gave {other:?}, want Err({want:?})")),
                }
            }
            Op::Detach(r) => self.s.detach(self.reg_tid(&c, r)).map_err(err)?,
            Op::Cancel(r) => self.s.cancel(self.reg_tid(&c, r)).map_err(err)?,
            Op::Park => match cancel_point!(self.s.park()) {
                Ok(Call::Blocked) => self.tag(Tag::ParkBlocked),
                Ok(Call::Done(_)) => self.tag(Tag::PermitConsumed),
                other => return Err(format!("park: {other:?}")),
            },
            Op::Unpark(r) => self.s.unpark(self.reg_tid(&c, r)).map_err(err)?,
            Op::Yield => self.s.yield_now().map_err(err)?,
            Op::Exit(v) => {
                self.live = None;
                self.s.exit(ExitStatus::Value(v)).map_err(err)?;
                return self.switch();
            }
            Op::ExitProcess(v) => return self.end(Outcome::Exit(v)),
            Op::Fault => return self.end(Outcome::Fault),
        }
        if next {
            c.pc += 1;
        }
        self.live = Some(c);
        self.switch()
    }
}

/// Run one schedule. `decide(k)` answers choice point `k` (true: deliver a
/// timer interrupt now). Returns the result, the tags reached and, per choice
/// point, whether a preemption was possible there.
fn run_one(
    sc: &Scenario,
    mut decide: impl FnMut(usize) -> bool,
) -> (Result<Outcome, String>, Vec<Tag>, Vec<bool>) {
    let mut r = match Run::new(sc) {
        Ok(r) => r,
        Err(e) => return (Err(e), vec![], vec![]),
    };
    let mut can = Vec::new();
    for _ in 0..STEP_LIMIT {
        let possible = r.s.tick_would_preempt();
        let pre = decide(can.len()) && possible;
        can.push(possible);
        if pre {
            r.tag(Tag::Preempted);
            if !r.s.tick() {
                return (Err("tick did not preempt".into()), r.tags, can);
            }
            match r.switch() {
                Ok(None) => {}
                Ok(Some(_)) => return (Err("preemption ended the process".into()), r.tags, can),
                Err(e) => return (Err(e), r.tags, can),
            }
        }
        let res =
            r.s.check()
                .map_err(|e| format!("invariant: {e}"))
                .and_then(|_| r.step());
        let res = res.and_then(|o| match r.s.check() {
            Err(e) if o.is_none() => Err(format!("invariant: {e}")),
            _ => Ok(o),
        });
        match res {
            Ok(None) => {}
            Ok(Some(o)) => return (Ok(o), r.tags, can),
            Err(e) => return (Err(e), r.tags, can),
        }
    }
    (Err("step limit (livelock)".into()), r.tags, can)
}

pub struct Report {
    pub name: &'static str,
    pub bound: usize,
    pub schedules: usize,
    pub outcomes: BTreeMap<String, usize>,
    pub tags: Vec<Tag>,
    pub missing_tags: Vec<Tag>,
    pub failures: Vec<ScheduleResult>,
    /// FNV-1a over every (decision string, outcome) in exploration order.
    pub digest: u64,
}

impl Report {
    pub fn passed(&self) -> bool {
        self.failures.is_empty() && self.missing_tags.is_empty() && self.schedules > 0
    }
}

fn fmt_decisions(d: &[bool]) -> String {
    d.iter().map(|&b| if b { 'P' } else { '.' }).collect()
}

/// Explore all schedules with at most `bound` preemptions.
pub fn explore(sc: &Scenario, bound: usize) -> Report {
    let mut rep = Report {
        name: sc.name,
        bound,
        schedules: 0,
        outcomes: BTreeMap::new(),
        tags: vec![],
        missing_tags: vec![],
        failures: vec![],
        digest: 0xcbf2_9ce4_8422_2325,
    };
    let mut stack: Vec<Vec<bool>> = vec![vec![]];
    while let Some(prefix) = stack.pop() {
        if rep.schedules >= SCHEDULE_LIMIT {
            rep.failures.push(ScheduleResult {
                decisions: String::new(),
                result: Err("schedule limit reached".into()),
            });
            break;
        }
        let used = prefix.iter().filter(|&&b| b).count();
        let mut taken = Vec::new();
        let (res, tags, can) = run_one(sc, |k| {
            let d = prefix.get(k).copied().unwrap_or(false);
            taken.push(d);
            d
        });
        rep.schedules += 1;
        // Branch: flip each later open choice point to a preemption. Pushed in
        // reverse so the stack pops them in increasing position order.
        if used < bound {
            for k in (prefix.len()..can.len()).rev() {
                if can[k] {
                    let mut p = taken[..k].to_vec();
                    p.push(true);
                    stack.push(p);
                }
            }
        }
        for t in tags {
            if !rep.tags.contains(&t) {
                rep.tags.push(t);
            }
        }
        let decisions = fmt_decisions(&taken);
        let res = res.and_then(|o| {
            if o != sc.outcome {
                return Err(format!("outcome {o:?}, want {:?}", sc.outcome));
            }
            Ok(o)
        });
        let key = match &res {
            Ok(o) => format!("{o:?}"),
            Err(_) => "FAIL".into(),
        };
        for b in decisions
            .bytes()
            .chain([b'|'])
            .chain(key.bytes())
            .chain([b'\n'])
        {
            rep.digest = (rep.digest ^ u64::from(b)).wrapping_mul(0x100_0000_01b3);
        }
        *rep.outcomes.entry(key).or_default() += 1;
        if let Err(e) = res {
            if rep.failures.len() < 5 {
                rep.failures.push(ScheduleResult {
                    decisions,
                    result: Err(e),
                });
            }
        }
    }
    rep.tags.sort();
    rep.missing_tags = sc
        .tags
        .iter()
        .copied()
        .filter(|t| !rep.tags.contains(t))
        .collect();
    rep
}

/// Replay one schedule from its decision string (`.` go on, `P` preempt), for
/// counterexamples.
pub fn replay(sc: &Scenario, decisions: &str) -> Result<Outcome, String> {
    let d: Vec<bool> = decisions.bytes().map(|b| b == b'P').collect();
    run_one(sc, |k| d.get(k).copied().unwrap_or(false)).0
}

pub fn report_json(reps: &[Report]) -> String {
    let mut s = String::from("{\n \"v\": 0,\n \"scenarios\": [\n");
    for (i, r) in reps.iter().enumerate() {
        let outcomes: Vec<String> = r
            .outcomes
            .iter()
            .map(|(k, v)| format!("\"{k}\": {v}"))
            .collect();
        let tags: Vec<String> = r.tags.iter().map(|t| format!("\"{t:?}\"")).collect();
        let _ = writeln!(
            s,
            "  {{\"name\": \"{}\", \"bound\": {}, \"schedules\": {}, \"outcomes\": {{{}}}, \"tags\": [{}], \"digest\": \"{:016x}\", \"pass\": {}}}{}",
            r.name,
            r.bound,
            r.schedules,
            outcomes.join(", "),
            tags.join(", "),
            r.digest,
            r.passed(),
            if i + 1 < reps.len() { "," } else { "" }
        );
    }
    s.push_str(" ]\n}\n");
    s
}

// ---- scenarios -------------------------------------------------------------

use ExitStatus::{Canceled, Value};
use Op::*;

pub const SCENARIOS: &[Scenario] = &[
    Scenario {
        name: "handoff",
        // Two round trips through one word: 0 -> 1 (main) -> 2 (T) -> 3 (main) -> 4 (T).
        programs: &[
            &[
                Spawn(1, 0),
                Store(0, 1),
                Wake(0, false),
                WaitWhile(0, 1),
                Store(0, 3),
                Wake(0, false),
                Join(0, Value(5)),
                WaitWhile(0, 3),
                ExitProcess(0),
            ],
            &[
                WaitWhile(0, 0),
                Store(0, 2),
                Wake(0, false),
                WaitWhile(0, 2),
                Store(0, 4),
                Exit(5),
            ],
        ],
        outcome: Outcome::Exit(0),
        final_mem: &[(0, 4)],
        tags: &[
            Tag::WaitBlocked,
            Tag::WaitAgain,
            Tag::WakeNoWaiter,
            Tag::JoinBlocked,
            Tag::JoinZombie,
            Tag::Preempted,
        ],
    },
    Scenario {
        name: "wake_before_wait_ulock",
        programs: &[
            &[
                Spawn(1, 0),
                WaitWhile(0, 0),
                Join(0, Value(0)),
                ExitProcess(7),
            ],
            &[Store(0, 1), Wake(0, false), Exit(0)],
        ],
        outcome: Outcome::Exit(7),
        final_mem: &[(0, 1)],
        tags: &[Tag::WaitAgain, Tag::WakeNoWaiter, Tag::WaitBlocked],
    },
    Scenario {
        name: "wake_before_wait_park",
        programs: &[
            &[Spawn(1, 0), Park, Join(0, Value(0)), ExitProcess(0)],
            &[Unpark(3), Exit(0)],
        ],
        outcome: Outcome::Exit(0),
        final_mem: &[],
        tags: &[Tag::PermitConsumed, Tag::ParkBlocked],
    },
    Scenario {
        name: "cancel",
        // T waits forever; main cancels it and must join a canceled status.
        programs: &[
            &[
                Spawn(1, 0),
                Cancel(0),
                Join(0, Canceled),
                JoinErr(0, Error::NoThread),
                ExitProcess(0),
            ],
            &[WaitWhile(1, 0), Exit(9)],
        ],
        outcome: Outcome::Exit(0),
        final_mem: &[],
        tags: &[Tag::CancelInterrupted, Tag::CancelAtEntry, Tag::JoinBlocked],
    },
    Scenario {
        name: "teardown_on_fault",
        // T1 blocks forever, T2 faults while main is blocked in join:
        // the whole process goes and every resource record comes back.
        programs: &[
            &[Spawn(1, 0), Spawn(2, 1), Join(0, Value(0)), ExitProcess(1)],
            &[WaitWhile(1, 0), Exit(0)],
            &[Yield, Fault],
        ],
        outcome: Outcome::Fault,
        final_mem: &[],
        tags: &[Tag::JoinBlocked, Tag::WaitBlocked],
    },
    Scenario {
        name: "last_thread_exit",
        // Main detaches T and exits; T's exit ends the process with 0.
        programs: &[
            &[Spawn(1, 0), Detach(0), Exit(3)],
            &[Yield, Store(0, 1), Exit(4)],
        ],
        outcome: Outcome::Exit(0),
        final_mem: &[(0, 1)],
        tags: &[Tag::Preempted],
    },
    Scenario {
        name: "capacity",
        // Fill the table, a further spawn fails without side effects, then
        // everything still tears down.
        programs: &[
            &[
                Spawn(1, 0),
                Spawn(1, 1),
                Spawn(1, 2),
                SpawnFull(1),
                Store(0, 1),
                Wake(0, true),
                Join(0, Value(2)),
                ExitProcess(0),
            ],
            &[WaitWhile(0, 0), Exit(2)],
        ],
        outcome: Outcome::Exit(0),
        final_mem: &[],
        tags: &[Tag::WaitBlocked],
    },
    Scenario {
        name: "deadlock_detected",
        // Negative scenario: the only thread waits on a word nobody changes.
        programs: &[&[WaitWhile(0, 0), ExitProcess(0)]],
        outcome: Outcome::Deadlock,
        final_mem: &[],
        tags: &[Tag::WaitBlocked],
    },
];
