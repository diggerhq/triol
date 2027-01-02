//! Faults on a destination queue between TCP flush and peer receive.
#![cfg(test)]

use crate::hub::Hub;
use std::collections::VecDeque;

pub enum Action {
    Pass,
    Drop,
    Delay,
}

fn tcp(frame: &[u8]) -> bool {
    // K06-1 emits Ethernet II, unfragmented IPv4 without IP options.
    frame.len() >= 54
        && frame[12..15] == [8, 0, 0x45]
        && frame[23] == 6
        && frame[20] & 0x3f == 0
        && frame[21] == 0
}

impl Hub {
    /// Visit this batch once. The harness owns delayed frames and can append
    /// them to queues[dst] on any later tick, after newer transmissions.
    pub fn inject_tcp(
        &mut self,
        dst: usize,
        mut decide: impl FnMut(&[u8]) -> Action,
    ) -> VecDeque<Vec<u8>> {
        let mut held = VecDeque::new();
        let queue = &mut self.queues[dst];
        queue.retain_mut(|frame| {
            if !tcp(frame) {
                return true;
            }
            match decide(frame) {
                Action::Pass => true,
                Action::Drop => false,
                Action::Delay => {
                    held.push_back(std::mem::take(frame));
                    false
                }
            }
        });
        held
    }

    /// Consume a random draw only when both leading frames are TCP.
    pub fn swap_tcp(&mut self, dst: usize, requested: impl FnOnce() -> bool) -> bool {
        let q = &mut self.queues[dst];
        if q.len() < 2 || !tcp(&q[0]) || !tcp(&q[1]) || !requested() {
            return false;
        }
        q.swap(0, 1);
        true
    }
}
