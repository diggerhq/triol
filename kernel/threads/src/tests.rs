use crate::sched::*;
use crate::state::*;

type S = Scheduler<u64, 4>;

const R: Resources = Resources { stack: 1, tls: 2 };

/// Scheduler with a running main thread (context 100).
fn started() -> (S, Tid) {
    let mut s = S::new(0, 1);
    let main = s.spawn(100, R).unwrap();
    assert_eq!(
        s.pick(),
        Pick::Switch {
            save: None,
            load: main.slot
        }
    );
    (s, main)
}

#[test]
fn state_layout_matches_arch_constants() {
    assert_eq!(core::mem::size_of::<ThreadContext>(), CTX_SIZE);
    let c = ThreadContext::new_user(
        0x1000,
        0x8000,
        TlsState {
            tpidr_el0: 1,
            tpidrro_el0: 2,
        },
    );
    assert_eq!(c.frame.elr_el1, 0x1000);
    assert_eq!(c.frame.sp_el0, 0x8000);
    assert_eq!(c.frame.spsr_el1, 0, "EL0t, DAIF clear, kernel-owned");
    assert_eq!(c.fp, FpState::ZERO);
}

#[test]
fn tid_wire_form_round_trips_and_rejects_zero_generation() {
    let t = Tid { slot: 3, gen: 7 };
    assert_eq!(Tid::from_raw(t.raw()), Some(t));
    assert_eq!(Tid::from_raw(3), None);
    assert_eq!(Tid::from_raw(1 << 40), None);
}

#[test]
fn stale_tid_never_names_a_reused_slot() {
    let (mut s, _) = started();
    let t = s.spawn(1, R).unwrap();
    s.detach(t).unwrap();
    assert_eq!(s.pick(), Pick::Same(0));
    s.yield_now().unwrap();
    assert_eq!(
        s.pick(),
        Pick::Switch {
            save: Some(0),
            load: t.slot
        }
    );
    s.exit(ExitStatus::Value(0)).unwrap();
    assert_eq!(
        s.pick(),
        Pick::Switch {
            save: None,
            load: 0
        }
    );
    assert_eq!(s.state(t.slot), State::Free, "detached exit reaps at once");
    let u = s.spawn(2, R).unwrap();
    assert_eq!(u.slot, t.slot);
    assert_ne!(u.gen, t.gen);
    assert_eq!(s.join(t), Err(Error::NoThread));
    assert_eq!(s.cancel(t), Err(Error::NoThread));
    assert_eq!(s.unpark(t), Err(Error::NoThread));
    assert_eq!(s.detach(t), Err(Error::NoThread));
    assert_eq!(s.join(Tid { slot: 200, gen: 1 }), Err(Error::NoThread));
}

#[test]
fn ulock_wake_is_fifo_and_counts() {
    let (mut s, main) = started();
    let a = s.spawn(1, R).unwrap();
    let b = s.spawn(2, R).unwrap();
    // main blocks first, then a, then b: wake order must be main, a, b.
    for t in [main, a, b] {
        assert_eq!(s.current(), Some(t));
        assert_eq!(s.ulock_wait(0x40, true), Ok(Call::Blocked));
        let _ = s.pick();
    }
    assert_eq!(s.current(), None);
    assert_eq!(s.ulock_wake(0x40, false), 1);
    assert_eq!(
        s.pick(),
        Pick::Switch {
            save: None,
            load: main.slot
        }
    );
    assert_eq!(s.take_delivery(main.slot), Some(Ok(Delivery::Woken)));
    assert_eq!(s.ulock_wake(0x48, true), 0, "other address");
    assert_eq!(s.ulock_wake(0x40, false), 1);
    assert_eq!(s.ulock_wake(0x40, true), 1);
    s.yield_now().unwrap();
    assert_eq!(
        s.pick(),
        Pick::Switch {
            save: Some(main.slot),
            load: a.slot
        }
    );
    s.yield_now().unwrap();
    assert_eq!(
        s.pick(),
        Pick::Switch {
            save: Some(a.slot),
            load: b.slot
        }
    );
}

#[test]
fn ulock_wait_with_changed_value_does_not_block() {
    let (mut s, _) = started();
    assert_eq!(s.ulock_wait(0x40, false), Err(Error::Again));
    assert_eq!(s.pick(), Pick::Same(0));
}

#[test]
fn park_permit_is_single() {
    let (mut s, main) = started();
    s.unpark(main).unwrap();
    s.unpark(main).unwrap();
    assert_eq!(s.park(), Ok(Call::Done(Delivery::Woken)));
    assert_eq!(s.park(), Ok(Call::Blocked), "two unparks give one permit");
    assert_eq!(s.pick(), Pick::Deadlock);
}

#[test]
fn join_rules() {
    let (mut s, main) = started();
    assert_eq!(s.join(main), Err(Error::SelfJoin));
    let t = s.spawn(1, R).unwrap();
    assert_eq!(s.join(t), Ok(Call::Blocked));
    let _ = s.pick();
    // t runs: a second joiner is refused.
    assert_eq!(s.current(), Some(t));
    let u = s.spawn(2, R).unwrap();
    s.yield_now().unwrap();
    let _ = s.pick();
    assert_eq!(s.current(), Some(u));
    assert_eq!(s.join(t), Err(Error::Busy));
    assert_eq!(s.detach(t), Err(Error::Busy));
    s.exit(ExitStatus::Value(1)).unwrap();
    let _ = s.pick();
    assert_eq!(s.current(), Some(t));
    s.exit(ExitStatus::Value(9)).unwrap();
    assert_eq!(
        s.pick(),
        Pick::Switch {
            save: None,
            load: main.slot
        }
    );
    assert_eq!(
        s.take_delivery(main.slot),
        Some(Ok(Delivery::Joined(ExitStatus::Value(9))))
    );
    assert_eq!(s.state(t.slot), State::Free, "joined thread is reaped");
    // u was never joined: a zombie until joined.
    assert_eq!(s.state(u.slot), State::Exited(ExitStatus::Value(1)));
    assert_eq!(
        s.join(u),
        Ok(Call::Done(Delivery::Joined(ExitStatus::Value(1))))
    );
    assert_eq!(s.used(), 1);
    s.check().unwrap();
}

#[test]
fn canceling_a_joiner_clears_the_join_link() {
    let (mut s, main) = started();
    let t = s.spawn(1, R).unwrap();
    assert_eq!(s.join(t), Ok(Call::Blocked));
    let _ = s.pick();
    s.cancel(main).unwrap();
    s.check().unwrap();
    let _ = s.yield_now();
    assert_eq!(
        s.pick(),
        Pick::Switch {
            save: Some(t.slot),
            load: main.slot
        }
    );
    assert_eq!(s.take_delivery(main.slot), Some(Err(Error::Canceled)));
    // t can now be joined again and its exit wakes nobody.
    s.yield_now().unwrap();
    let _ = s.pick();
    s.exit(ExitStatus::Value(0)).unwrap();
    let _ = s.pick();
    assert_eq!(s.state(t.slot), State::Exited(ExitStatus::Value(0)));
    s.check().unwrap();
}

#[test]
fn cancel_is_deferred_until_a_cancellation_point() {
    let (mut s, main) = started();
    s.cancel(main).unwrap();
    assert_eq!(
        s.pick(),
        Pick::Same(main.slot),
        "cancel alone does not stop a running thread"
    );
    assert_eq!(s.testcancel(), Err(Error::Canceled));
    assert_eq!(s.testcancel(), Ok(()), "observed once");
}

#[test]
fn exit_of_last_thread_and_teardown_release_everything() {
    let (mut s, _) = started();
    let t = s.spawn(1, Resources { stack: 7, tls: 8 }).unwrap();
    s.exit(ExitStatus::Value(0)).unwrap();
    assert_eq!(s.take_released(), Some(R));
    assert_eq!(
        s.pick(),
        Pick::Switch {
            save: None,
            load: t.slot
        }
    );
    assert_eq!(s.ulock_wait(1, true), Ok(Call::Blocked));
    assert_eq!(s.pick(), Pick::Deadlock);
    assert_eq!(s.teardown(), 2, "main zombie and blocked t");
    assert_eq!(s.take_released(), Some(Resources { stack: 7, tls: 8 }));
    assert_eq!(s.take_released(), None);
    assert_eq!((s.used(), s.held_resources()), (0, 0));
    s.check().unwrap();
}

#[test]
fn failed_spawn_changes_nothing() {
    let (mut s, _) = started();
    for i in 0..3 {
        s.spawn(i, R).unwrap();
    }
    let before = (s.used(), s.held_resources(), s.queued());
    assert_eq!(s.spawn(9, R), Err(Error::Full));
    assert_eq!(before, (s.used(), s.held_resources(), s.queued()));
}

#[test]
fn timer_preempts_only_after_the_quantum_and_only_with_competition() {
    let mut s = Scheduler::<u64, 4>::new(0, 3);
    let a = s.spawn(1, R).unwrap();
    let _ = s.pick();
    for _ in 0..5 {
        assert!(!s.tick(), "nothing else runnable");
    }
    let b = s.spawn(2, R).unwrap();
    let _ = s.pick();
    assert!(s.tick(), "quantum already used up");
    assert_eq!(
        s.pick(),
        Pick::Switch {
            save: Some(a.slot),
            load: b.slot
        }
    );
    assert!(!s.tick());
    assert!(!s.tick());
    assert!(s.tick());
    assert_eq!(
        s.pick(),
        Pick::Switch {
            save: Some(b.slot),
            load: a.slot
        }
    );
    assert_eq!((s.preemptions, s.switches), (2, 3));
}

#[test]
fn every_scenario_passes_the_explorer() {
    for sc in crate::explore::SCENARIOS {
        let r = crate::explore::explore(sc, 3);
        assert!(
            r.passed(),
            "{}: {:?} {:?}",
            sc.name,
            r.missing_tags,
            r.failures.first().map(|f| (&f.decisions, &f.result))
        );
    }
}

#[test]
fn explorer_replays_a_counterexample_deterministically() {
    let sc = &crate::explore::SCENARIOS[1];
    let a = crate::explore::replay(sc, "..P.P");
    assert_eq!(a, crate::explore::replay(sc, "..P.P"));
    assert!(a.is_ok());
}

/// One readable word at 0x1000 (value 5); everything else faults.
struct OneWord;
impl crate::user::UserWords for OneWord {
    fn load_u64(&self, va: u64) -> Option<u64> {
        (va == 0x1000).then_some(5)
    }
}

#[test]
fn user_wait_reads_through_the_task_and_faults_without_side_effects() {
    use crate::user::{ulock_wait_user, WaitError};
    let (mut s, main) = started();
    let _peer = s.spawn(1, R).unwrap();
    assert_eq!(
        ulock_wait_user(&mut s, &OneWord, 0x1000, 4),
        Err(WaitError::Sched(Error::Again))
    );
    // A pending cancel survives a fault and a misaligned address...
    s.cancel(main).unwrap();
    assert_eq!(
        ulock_wait_user(&mut s, &OneWord, 0x2000, 5),
        Err(WaitError::Fault)
    );
    assert_eq!(
        ulock_wait_user(&mut s, &OneWord, 0x1004, 5),
        Err(WaitError::Misaligned)
    );
    assert_eq!(s.state(main.slot), State::Running);
    assert_eq!(s.queued(), 1);
    s.check().unwrap();
    // ...and is delivered at the next real wait.
    assert_eq!(
        ulock_wait_user(&mut s, &OneWord, 0x1000, 5),
        Err(WaitError::Sched(Error::Canceled))
    );
    assert_eq!(
        ulock_wait_user(&mut s, &OneWord, 0x1000, 5),
        Ok(Call::Blocked)
    );
    assert_eq!(s.state(main.slot), State::Blocked(Wait::Ulock(0x1000)));
}

#[test]
fn first_thread_takes_the_launch_frame_unchanged() {
    let mut f = tirol_traps::TrapFrame::new_user(0x1_0000_0000, 0x7fff_ffff_0000);
    f.x[0] = 0x7fff_fff0_0000;
    f.x[1] = 16;
    let c = ThreadContext::from_entry(f);
    assert_eq!(c.frame, f);
    assert_eq!(c.fp, FpState::ZERO);
    assert_eq!(c.tls, TlsState::default());
}
