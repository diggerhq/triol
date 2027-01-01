//! Exhaustive orderings of the close, timeout, cancel and data races around
//! blocked kevent and poll waits. Every ordering must keep the invariants,
//! end every wait exactly once, and never report an event for a closed or
//! reused descriptor.

use tirol_events::trace::run;

const SETUP: &str =
    "pipe\nkqueue\nkevent r 5 4 0 read,3,add,0,0,1\nkevent k 5 4 30\npoll p 30 3:in\n";

/// The racing steps. Each is applied once, in every order.
const STEPS: [&str; 5] = [
    "write 4 1",
    "close 3\npipe",
    "clock 30",
    "cancel k",
    "close 5\nkqueue",
];

fn permutations(n: usize) -> Vec<Vec<usize>> {
    if n == 0 {
        return vec![vec![]];
    }
    let mut out = Vec::new();
    for p in permutations(n - 1) {
        for i in 0..=p.len() {
            let mut q = p.clone();
            q.insert(i, n - 1);
            out.push(q);
        }
    }
    out
}

/// The waits SETUP leaves blocked.
const WAITS: [&str; 2] = ["k", "p"];

/// Names on the `wake` lines of `out` (one per operation that woke anyone).
fn woken(out: &str) -> Vec<&str> {
    out.lines()
        .filter_map(|l| l.strip_prefix("wake "))
        .flat_map(str::split_whitespace)
        .collect()
}

/// Whether wait `w` has ended (or been canceled) in `out`.
fn ended(out: &str, w: &str) -> bool {
    let (done, err) = (format!("kevent {w} ="), format!("kevent {w} err"));
    let poll = format!("poll {w} =");
    let cancel = format!("cancel {w} ");
    out.lines().any(|l| {
        l.starts_with(&done)
            || l.starts_with(&err)
            || l.starts_with(&poll)
            || l.starts_with(&cancel)
    })
}

/// Lost-wakeup probe: `w` was not woken by the last step, so re-running its
/// call now (in a separate run of the same trace, so the trace under test is
/// untouched) must block again. If it finishes, the hub left a thread asleep
/// on a call that could complete.
fn assert_not_lost(t: &str, out: &str, w: &str, ctx: &dyn Fn() -> String) {
    let probe = run(&format!("{t}resume {w}\n")).unwrap();
    let last = probe[out.len()..].lines().next().unwrap_or("");
    assert!(
        last == format!("kevent {w} blocked") || last == format!("poll {w} blocked"),
        "lost wakeup: {w} was not woken, yet resuming it gives '{last}'\n{}",
        ctx()
    );
}

#[test]
fn every_ordering_keeps_invariants() {
    let mut runs = 0;
    for order in permutations(STEPS.len()) {
        // After each step resume exactly the waits the hub woke, as the
        // scheduler would: a wait the hub forgot to wake is never resumed,
        // and the probe below catches it.
        let mut t = String::from(SETUP);
        let mut out = run(&t).unwrap();
        for &i in &order {
            t.push_str(STEPS[i]);
            t.push('\n');
            let after = run(&t).unwrap();
            let step = &after[out.len()..];
            let wake: Vec<&str> = woken(step)
                .into_iter()
                .filter(|w| !ended(&after, w))
                .collect();
            let ctx = || format!("order {order:?}:\n{t}---\n{after}");
            for w in WAITS {
                if !ended(&after, w) && !wake.contains(&w) {
                    assert_not_lost(&t, &after, w, &ctx);
                }
            }
            for w in &wake {
                t.push_str(&format!("resume {w}\n"));
            }
            out = run(&t).unwrap();
        }
        // Past every deadline: resume whatever that wakes.
        t.push_str("clock 100\n");
        let after = run(&t).unwrap();
        for w in woken(&after[out.len()..]) {
            if !ended(&after, w) {
                t.push_str(&format!("resume {w}\n"));
            }
        }
        t.push_str("check\n");
        let out = run(&t).unwrap();
        let ctx = || format!("order {order:?}:\n{t}---\n{out}");
        assert!(
            out.ends_with("waits=0\n"),
            "leaked wait or invariant: {}",
            ctx()
        );
        assert!(!out.contains("check fail"), "{}", ctx());
        // Each wait finishes exactly once (or is canceled).
        let done_k = out
            .lines()
            .filter(|l| l.starts_with("kevent k =") || l.starts_with("kevent k err"))
            .count();
        let cancel_k = out.contains("cancel k live");
        assert_eq!(done_k + cancel_k as usize, 1, "{}", ctx());
        let done_p = out.lines().filter(|l| l.starts_with("poll p =")).count();
        assert_eq!(done_p, 1, "{}", ctx());
        // A read event is only ever reported while the original read end is
        // open: after "close 3" the number 3 is a new pipe with no knote.
        let mut closed = false;
        for l in out.lines() {
            if l == "close 3 ok" {
                closed = true;
            }
            if closed && l.starts_with("  ev 3 read") {
                panic!("event for a reused descriptor: {}", ctx());
            }
        }
        runs += 1;
    }
    assert_eq!(runs, 120);
}

/// Timer catch-up must be arithmetic, not a loop per elapsed period: a 1 ns
/// timer advanced by 1000 s (10^12 periods) finishes at once with the count.
#[test]
fn timer_catch_up_is_constant_time() {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let out =
            run("kqueue\nkevent t 3 1 0 timer,1,add,nseconds,1,0\nclock 1000000\nkevent c 3 1 0\n")
                .unwrap();
        let _ = tx.send(out);
    });
    let out = rx
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("catch-up did not finish in 10 s: a loop per period");
    assert!(out.contains("  ev 1 timer 0 0x0 1000000000000 0"), "{out}");
}
