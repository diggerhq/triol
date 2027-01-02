//! The XPC object model: the value types a message dictionary can hold.
//!
//! Port-bearing objects (`Fd`, `MachSend`, `Endpoint`) hold a Mach port name in the
//! current task's space. On send the right is copied (`COPY_SEND`); on receive the name is
//! the right the kernel gave this task, owned by the object's holder.
use alloc::vec::Vec;

#[derive(Debug, Clone, PartialEq)]
pub enum Object {
    Null,
    Bool(bool),
    Int64(i64),
    Uint64(u64),
    /// Raw IEEE-754 bits, so equality is bitwise (as on the wire).
    Double(u64),
    /// Nanoseconds since 1970 (`xpc_date_create`).
    Date(i64),
    Data(Vec<u8>),
    /// Bytes without the terminating NUL; must not contain NUL.
    String(Vec<u8>),
    Uuid([u8; 16]),
    /// A fileport send right standing for a file descriptor (`xpc_fd_create`).
    Fd(u32),
    MachSend(u32),
    /// A send right to an anonymous listener's check-in port (`xpc_endpoint_create`).
    Endpoint(u32),
    Array(Vec<Object>),
    Dictionary(Dict),
}

/// Keys are unique, NUL-free; order is insertion order (it is the wire order).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Dict {
    pub entries: Vec<(Vec<u8>, Object)>,
}

impl Dict {
    pub fn new() -> Self {
        Dict {
            entries: Vec::new(),
        }
    }
    /// `xpc_dictionary_set_value`: replace in place or append. Keys with NUL are refused.
    pub fn set(&mut self, key: &[u8], v: Object) -> bool {
        if key.contains(&0) {
            return false;
        }
        if let Some(e) = self.entries.iter_mut().find(|e| e.0 == key) {
            e.1 = v;
        } else {
            self.entries.push((key.to_vec(), v));
        }
        true
    }
    pub fn get(&self, key: &[u8]) -> Option<&Object> {
        self.entries.iter().find(|e| e.0 == key).map(|e| &e.1)
    }
    pub fn remove(&mut self, key: &[u8]) -> Option<Object> {
        let i = self.entries.iter().position(|e| e.0 == key)?;
        Some(self.entries.remove(i).1)
    }
    pub fn len(&self) -> usize {
        self.entries.len()
    }
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
    pub fn string(&self, key: &[u8]) -> Option<&[u8]> {
        match self.get(key) {
            Some(Object::String(s)) => Some(s),
            _ => None,
        }
    }
    pub fn int64(&self, key: &[u8]) -> Option<i64> {
        match self.get(key) {
            Some(Object::Int64(v)) => Some(*v),
            _ => None,
        }
    }
    /// Builder form for tests and callers.
    pub fn with(mut self, key: &[u8], v: Object) -> Self {
        assert!(self.set(key, v), "key contains NUL");
        self
    }
}

impl Object {
    pub fn string(s: &[u8]) -> Object {
        Object::String(s.to_vec())
    }
    pub fn double(v: f64) -> Object {
        Object::Double(v.to_bits())
    }
    /// Every port name this object tree holds, in wire order.
    pub fn ports(&self, out: &mut Vec<u32>) {
        match self {
            Object::Fd(p) | Object::MachSend(p) | Object::Endpoint(p) => out.push(*p),
            Object::Array(a) => a.iter().for_each(|o| o.ports(out)),
            Object::Dictionary(d) => d.entries.iter().for_each(|e| e.1.ports(out)),
            _ => {}
        }
    }
}
