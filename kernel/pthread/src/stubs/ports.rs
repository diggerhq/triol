//! STUB of F04 thread ports: one name per thread, reference counted.
//! Names look like Mach names (`index << 8 | 3`), so `value | 3` maps an
//! os_unfair_lock owner word back to its name as xnu does.

use crate::env::{Ports, Tid};

#[derive(Clone, Copy, Debug)]
struct Entry {
    tid: Tid,
    refs: u32,
}

pub struct StubPorts<const N: usize> {
    names: [Option<Entry>; N],
}

impl<const N: usize> Default for StubPorts<N> {
    fn default() -> Self {
        Self { names: [None; N] }
    }
}

impl<const N: usize> StubPorts<N> {
    pub const fn name(i: usize) -> u32 {
        ((i as u32 + 1) << 8) | 3
    }
    fn index(name: u32) -> Option<usize> {
        if name & 0xff != 3 || name >> 8 == 0 {
            return None;
        }
        let i = (name >> 8) as usize - 1;
        (i < N).then_some(i)
    }
    /// Names with at least one user reference.
    pub fn live(&self) -> usize {
        self.names.iter().flatten().count()
    }
    /// Forget names whose thread is gone (the kernel does this at thread end).
    pub fn thread_ended(&mut self, t: Tid) {
        for e in self.names.iter_mut() {
            if e.is_some_and(|e| e.tid == t) {
                *e = None;
            }
        }
    }
}

impl<const N: usize> Ports for StubPorts<N> {
    fn thread_port(&mut self, t: Tid) -> Option<u32> {
        if let Some(i) = self
            .names
            .iter()
            .position(|e| e.is_some_and(|e| e.tid == t))
        {
            self.names[i].as_mut().unwrap().refs += 1;
            return Some(Self::name(i));
        }
        let i = self.names.iter().position(|e| e.is_none())?;
        self.names[i] = Some(Entry { tid: t, refs: 1 });
        Some(Self::name(i))
    }
    fn port_thread(&self, name: u32) -> Option<Tid> {
        self.names[Self::index(name)?].map(|e| e.tid)
    }
    fn deallocate(&mut self, name: u32) -> bool {
        let Some(i) = Self::index(name) else {
            return false;
        };
        match &mut self.names[i] {
            Some(e) => {
                e.refs -= 1;
                if e.refs == 0 {
                    self.names[i] = None;
                }
                true
            }
            None => false,
        }
    }
}
