//! STUB: an in-memory two-port link standing in for QEMU's hubport (F10's own hub is
//! `cfg(test)` inside its crate and not reachable from here).
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use tirol_network::{NetError, Nic};

#[derive(Default)]
pub struct Hub {
    pub queues: Vec<VecDeque<Vec<u8>>>,
    pub log: Vec<(usize, Vec<u8>)>,
}

#[derive(Clone)]
pub struct Port {
    pub hub: Rc<RefCell<Hub>>,
    pub id: usize,
    pub mac: [u8; 6],
}

pub fn new(macs: &[[u8; 6]]) -> (Rc<RefCell<Hub>>, Vec<Port>) {
    let hub = Rc::new(RefCell::new(Hub::default()));
    let ports = macs
        .iter()
        .enumerate()
        .map(|(id, &mac)| {
            hub.borrow_mut().queues.push(VecDeque::new());
            Port {
                hub: hub.clone(),
                id,
                mac,
            }
        })
        .collect();
    (hub, ports)
}

impl Nic for Port {
    fn mac(&self) -> [u8; 6] {
        self.mac
    }
    fn transmit(&mut self, frame: &[u8]) -> Result<(), NetError> {
        let mut h = self.hub.borrow_mut();
        h.log.push((self.id, frame.to_vec()));
        for (i, q) in h.queues.iter_mut().enumerate() {
            if i != self.id {
                q.push_back(frame.to_vec());
            }
        }
        Ok(())
    }
    fn receive(&mut self, buf: &mut [u8]) -> Result<Option<usize>, NetError> {
        let Some(f) = self.hub.borrow_mut().queues[self.id].pop_front() else {
            return Ok(None);
        };
        buf[..f.len()].copy_from_slice(&f);
        Ok(Some(f.len()))
    }
}
