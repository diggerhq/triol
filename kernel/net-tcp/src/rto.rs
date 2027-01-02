//! RFC 6298, millisecond clock, one outstanding sequence interval.
pub struct Timer {
    pub rto: u64,
    pub sent: Option<u64>,
    pub retries: u8,
    estimate: Option<(u64, u64)>,
}
impl Timer {
    pub fn new() -> Self {
        Self {
            rto: 1000,
            sent: None,
            retries: 0,
            estimate: None,
        }
    }
    pub fn expired(&self, now: u64) -> bool {
        self.sent
            .is_some_and(|start| now.saturating_sub(start) >= self.rto)
    }
    pub fn backoff(&mut self) {
        self.rto = (2 * self.rto).min(60000);
        self.retries += 1;
    }
    pub fn ack(&mut self, now: u64, syn: bool) {
        if let Some(start) = self.sent.take() {
            if self.retries == 0 {
                let r = now.saturating_sub(start).min(60000);
                let (s, v) = match self.estimate {
                    None => (r, r / 2),
                    Some((s, v)) => ((7 * s + r) / 8, (3 * v + s.abs_diff(r)) / 4),
                };
                self.estimate = Some((s, v));
                self.rto = (s + (4 * v).max(1)).clamp(1000, 60000);
            } else if syn {
                self.rto = self.rto.max(3000)
            }
        }
        self.retries = 0;
    }
}
#[test]
fn karn_and_backoff() {
    let mut t = Timer::new();
    t.sent = Some(10);
    assert!(!t.expired(1009));
    assert!(t.expired(1010));
    t.ack(1010, false);
    assert_eq!(t.rto, 3000);
    t.sent = Some(1010);
    t.ack(3010, false);
    assert_eq!(t.rto, 3625);
    t.sent = Some(3010);
    t.backoff();
    t.ack(11000, false);
    assert_eq!(t.rto, 7250);
    for _ in 0..8 {
        t.backoff()
    }
    assert_eq!(t.rto, 60000);
}
