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

#[test]
fn every_ordering_keeps_invariants() {
    let mut runs = 0;
    for order in permutations(STEPS.len()) {
        // Resume both waits after every step, as a woken thread would.
        let mut t = String::from(SETUP);
        for &i in &order {
            t.push_str(STEPS[i]);
            t.push_str("\nresume k\nresume p\n");
        }
        t.push_str("clock 100\nresume k\nresume p\ncheck\n");
        let out = run(&t).unwrap();
        let ctx = || format!("order {order:?}:\n{out}");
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
