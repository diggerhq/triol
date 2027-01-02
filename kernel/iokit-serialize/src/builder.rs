//! Appends objects to a [`Doc`] in document order and enforces every structural rule both
//! decoders share: one top-level object, dictionary keys are strings, no duplicate keys or
//! set members, references only to finished objects, collection counts, and [`Limits`].
use crate::*;

const BUCKETS: usize = 64;

#[derive(Clone, Copy)]
struct Open {
    node: u32,
    last: u32,
    /// Declared entry count (binary), or NONE.
    declared: u32,
    /// Dictionary has a key waiting for its value.
    key_pending: bool,
}

const CLOSED: Open = Open {
    node: NONE,
    last: NONE,
    declared: NONE,
    key_pending: false,
};

/// Builds a tree into a [`Doc`]. Creating one clears the document.
///
/// Objects are added in document order: a collection with [`begin`](Builder::begin), its
/// members, then [`end`](Builder::end); dictionary members alternate key and value.
/// [`finish`](Builder::finish) returns the root. A builder that is dropped without
/// finishing leaves the document in an unspecified but memory-safe state; decoders clear it.
pub struct Builder<'d, 's> {
    doc: &'d mut Doc<'s>,
    lim: Limits,
    stack: [Open; MAX_DEPTH_CAP],
    depth: usize,
    objects: usize,
    refs: usize,
    nonref: u32,
    tags: u32,
    intern: bool,
    next_xid: Option<u32>,
    buckets: [u32; BUCKETS],
    /// Interning: the first true and false, and symbols hashed by text.
    bools: [u32; 2],
    syms: [u32; BUCKETS],
}

fn hash(s: &[u8]) -> usize {
    let h = s.iter().fold(0x811c_9dc5u32, |h, &c| {
        (h ^ c as u32).wrapping_mul(0x0100_0193)
    });
    h as usize % BUCKETS
}

impl<'d, 's> Builder<'d, 's> {
    pub fn new(doc: &'d mut Doc<'s>, lim: Limits) -> Self {
        doc.clear();
        Builder {
            doc,
            lim,
            stack: [CLOSED; MAX_DEPTH_CAP],
            depth: 0,
            objects: 0,
            refs: 0,
            nonref: 0,
            tags: 0,
            intern: false,
            next_xid: None,
            buckets: [NONE; BUCKETS],
            bools: [NONE; 2],
            syms: [NONE; BUCKETS],
        }
    }

    /// Share symbols and booleans the way the kernel does: OSSymbols are unique by text
    /// and OSBoolean has two instances, so a repeat of either becomes a reference to the
    /// first. Use this to build trees whose binary form matches what the kernel writes.
    pub fn kernel_like(mut self) -> Self {
        self.intern = true;
        self
    }

    /// Open collections.
    pub fn depth(&self) -> usize {
        self.depth
    }

    /// Kind of the innermost open collection.
    pub fn open_kind(&self) -> Option<Kind> {
        let top = self.stack.get(self.depth.checked_sub(1)?)?;
        self.doc.node(top.node).map(|n| n.kind)
    }

    /// The innermost open collection is a dictionary waiting for a key.
    pub fn wants_key(&self) -> bool {
        self.open_kind() == Some(Kind::Dict) && !self.stack[self.depth - 1].key_pending
    }

    pub(crate) fn set_next_xid(&mut self, xid: Option<u32>) {
        self.next_xid = xid;
    }

    fn text(&self, id: u32) -> &[u8] {
        self.doc.bytes(id).unwrap_or(&[])
    }

    /// Kernel object identity: same node, the same boolean, or the same symbol text.
    fn same_object(&self, a: u32, b: u32) -> bool {
        let (a, b) = (self.doc.resolve(a), self.doc.resolve(b));
        if a == b {
            return true;
        }
        match (self.doc.kind(a), self.doc.kind(b)) {
            (Some(Kind::Boolean), Some(Kind::Boolean)) => {
                self.doc.boolean(a) == self.doc.boolean(b)
            }
            (Some(Kind::Symbol), Some(Kind::Symbol)) => self.text(a) == self.text(b),
            _ => false,
        }
    }

    /// Store `node` and link it under the innermost open collection.
    fn push(&mut self, mut node: Node) -> Result<u32, Error> {
        self.objects += 1;
        if self.objects > self.lim.max_objects {
            return Err(bad("more objects than max_objects"));
        }
        let id = self.doc.n;
        if id as usize >= self.doc.nodes.len() {
            return Err(Error::NoMemory);
        }
        let is_ref = node.kind == Kind::Ref;
        node.first = NONE;
        node.next = NONE;
        node.chain = NONE;
        node.obj = self.nonref;
        // Provisional slot so identity checks below can see the new node.
        self.doc.nodes[id as usize] = node;
        self.doc.n += 1;
        let r = self.link(id);
        if r.is_err() {
            self.doc.n -= 1;
            return r.map(|_| id);
        }
        let n = &mut self.doc.nodes[id as usize];
        if !is_ref {
            self.nonref += 1;
        }
        let taggable = n.flags & F_KEY == 0 && !matches!(n.kind, Kind::Boolean | Kind::Ref);
        n.tag = if taggable {
            self.tags += 1;
            self.tags - 1
        } else {
            NONE
        };
        if let Some(x) = self.next_xid.take() {
            if matches!(
                n.kind,
                Kind::Dict | Kind::Array | Kind::Set | Kind::String | Kind::Data | Kind::Number
            ) && n.flags & F_KEY == 0
            {
                n.xid = x;
                n.flags |= F_XID;
            }
        }
        if n.flags & F_DONE != 0 {
            self.register(id);
        }
        Ok(id)
    }

    fn link(&mut self, id: u32) -> Result<(), Error> {
        if self.depth == 0 {
            if self.doc.root != NONE {
                return Err(bad("more than one top-level object"));
            }
            self.doc.root = id;
            return Ok(());
        }
        let top = self.stack[self.depth - 1];
        let pk = self.doc.nodes[top.node as usize].kind;
        let count = self.doc.nodes[top.node as usize].count;
        if top.declared != NONE && count >= top.declared {
            return Err(bad("more entries than the collection declares"));
        }
        if pk == Kind::Dict && !top.key_pending {
            let k = self.doc.resolve(id);
            if !matches!(self.doc.kind(k), Some(Kind::Symbol | Kind::String)) {
                return Err(bad("dictionary key is not a string"));
            }
            let mut c = self.doc.nodes[top.node as usize].first;
            while c != NONE {
                if self.text(c) == self.text(k) {
                    return Err(bad("duplicate dictionary key"));
                }
                // Skip the value.
                c = self.doc.nodes[c as usize].next;
                c = self.doc.nodes[c as usize].next;
            }
            self.doc.nodes[id as usize].flags |= F_KEY;
        } else if pk == Kind::Set {
            let mut c = self.doc.nodes[top.node as usize].first;
            while c != NONE {
                if self.same_object(c, id) {
                    return Err(bad("duplicate set member"));
                }
                c = self.doc.nodes[c as usize].next;
            }
        }
        let p = &mut self.stack[self.depth - 1];
        if p.last == NONE {
            self.doc.nodes[p.node as usize].first = id;
        } else {
            self.doc.nodes[p.last as usize].next = id;
        }
        p.last = id;
        if pk == Kind::Dict && !p.key_pending {
            p.key_pending = true;
        } else {
            p.key_pending = false;
            self.doc.nodes[p.node as usize].count += 1;
        }
        Ok(())
    }

    fn register(&mut self, id: u32) {
        let n = &mut self.doc.nodes[id as usize];
        if n.flags & F_XID != 0 {
            let b = n.xid as usize % BUCKETS;
            n.chain = self.buckets[b];
            self.buckets[b] = id;
        }
    }

    fn scalar(kind: Kind) -> Node {
        Node {
            kind,
            flags: F_DONE,
            ..Node::EMPTY
        }
    }

    /// Copy `s` to the heap and add it as a string, symbol or data node.
    fn bytes_node(&mut self, kind: Kind, s: &[u8]) -> Result<NodeId, Error> {
        let off = self.doc.h;
        let end = off.checked_add(s.len()).ok_or(Error::NoMemory)?;
        self.doc
            .heap
            .get_mut(off..end)
            .ok_or(Error::NoMemory)?
            .copy_from_slice(s);
        self.heap_node(kind, s.len())
    }

    /// Free heap after the bytes in use, for decoders that write in place before calling
    /// [`heap_node`](Self::heap_node).
    pub(crate) fn heap_tail(&mut self) -> &mut [u8] {
        let h = self.doc.h;
        &mut self.doc.heap[h..]
    }

    /// Add the first `len` bytes of [`heap_tail`](Self::heap_tail) as a node.
    pub(crate) fn heap_node(&mut self, kind: Kind, len: usize) -> Result<NodeId, Error> {
        let off = self.doc.h;
        let end = off.checked_add(len).ok_or(Error::NoMemory)?;
        if end > self.doc.heap.len() {
            return Err(Error::NoMemory);
        }
        let s = &self.doc.heap[off..end];
        if matches!(kind, Kind::String | Kind::Symbol) && s.contains(&0) {
            return Err(bad("NUL inside a string"));
        }
        if len > u32::MAX as usize {
            return Err(Error::NoMemory);
        }
        let bucket = hash(s);
        if self.intern && kind == Kind::Symbol {
            let mut c = self.syms[bucket];
            while c != NONE {
                if self.doc.bytes(c) == Some(s) {
                    return self.reference(c);
                }
                c = self.doc.nodes[c as usize].chain;
            }
        }
        let mut n = Self::scalar(kind);
        n.off = off as u32;
        n.len = len as u32;
        self.doc.h = end;
        let r = self.push(n);
        match r {
            Err(_) => self.doc.h = off,
            Ok(id) if self.intern && kind == Kind::Symbol => {
                // Symbols never carry an XML ID, so the chain field is free.
                self.doc.nodes[id as usize].chain = self.syms[bucket];
                self.syms[bucket] = id;
            }
            Ok(_) => {}
        }
        r
    }

    /// An OSString. It may not contain NUL.
    pub fn string(&mut self, s: &[u8]) -> Result<NodeId, Error> {
        self.bytes_node(Kind::String, s)
    }

    /// An OSSymbol (the usual dictionary key). It may not contain NUL.
    pub fn symbol(&mut self, s: &[u8]) -> Result<NodeId, Error> {
        self.bytes_node(Kind::Symbol, s)
    }

    pub fn data(&mut self, d: &[u8]) -> Result<NodeId, Error> {
        self.bytes_node(Kind::Data, d)
    }

    /// An OSNumber of `bits` (1..=64); `v` must fit in `bits`.
    pub fn number(&mut self, bits: u8, v: u64) -> Result<NodeId, Error> {
        if bits == 0 || bits > 64 {
            return Err(bad("number size outside 1..=64"));
        }
        if bits < 64 && v >> bits != 0 {
            return Err(bad("number wider than its size"));
        }
        let mut n = Self::scalar(Kind::Number);
        n.bits = bits;
        n.num = v;
        self.push(n)
    }

    pub fn boolean(&mut self, b: bool) -> Result<NodeId, Error> {
        if self.intern && self.bools[b as usize] != NONE {
            return self.reference(self.bools[b as usize]);
        }
        let mut n = Self::scalar(Kind::Boolean);
        n.num = b as u64;
        let id = self.push(n)?;
        if self.intern {
            self.bools[b as usize] = id;
        }
        Ok(id)
    }

    /// A reference to an earlier object that is finished (not an open collection).
    pub fn reference(&mut self, target: NodeId) -> Result<NodeId, Error> {
        self.refs += 1;
        if self.refs > self.lim.max_refs {
            return Err(bad("more references than max_refs"));
        }
        let t = self.doc.resolve(target);
        match self.doc.node(t) {
            Some(n) if n.flags & F_DONE != 0 => {}
            Some(_) => return Err(bad("reference to an unfinished collection")),
            None => return Err(bad("reference to a later object")),
        }
        let mut n = Self::scalar(Kind::Ref);
        n.num = t as u64;
        self.push(n)
    }

    /// A binary `kOSSerializeObject` reference: the `k`-th object (references not
    /// counted) in document order.
    pub fn reference_index(&mut self, k: u32) -> Result<NodeId, Error> {
        let nodes = &self.doc.nodes[..self.doc.n as usize];
        // Nodes are ordered by (obj, is_object): a reference carries the index of the
        // object after it, so it sorts just before that object.
        let i = nodes.partition_point(|n| n.obj < k || (n.obj == k && n.kind == Kind::Ref));
        match nodes.get(i) {
            Some(n) if n.obj == k && n.kind != Kind::Ref => self.reference(i as u32),
            _ => Err(bad("reference to a later object")),
        }
    }

    /// An XML `IDREF`: the newest finished object that carried `ID` = `xid`.
    pub(crate) fn reference_xid(&mut self, xid: u32) -> Result<NodeId, Error> {
        let mut c = self.buckets[xid as usize % BUCKETS];
        while c != NONE {
            let n = &self.doc.nodes[c as usize];
            if n.xid == xid {
                return self.reference(c);
            }
            c = n.chain;
        }
        Err(bad("IDREF to an unknown or unfinished ID"))
    }

    /// Open a dictionary, array or set. `declared` is the binary entry count, if any.
    pub fn begin(&mut self, kind: Kind, declared: Option<u32>) -> Result<NodeId, Error> {
        if !matches!(kind, Kind::Dict | Kind::Array | Kind::Set) {
            return Err(bad("not a collection"));
        }
        if self.depth >= self.lim.max_depth.min(MAX_DEPTH_CAP) {
            return Err(bad("nested deeper than max_depth"));
        }
        let id = self.push(Node {
            kind,
            ..Node::EMPTY
        })?;
        self.stack[self.depth] = Open {
            node: id,
            last: NONE,
            declared: declared.unwrap_or(NONE),
            key_pending: false,
        };
        self.depth += 1;
        Ok(id)
    }

    /// An empty collection, which does not count toward depth.
    pub fn empty(&mut self, kind: Kind) -> Result<NodeId, Error> {
        if !matches!(kind, Kind::Dict | Kind::Array | Kind::Set) {
            return Err(bad("not a collection"));
        }
        self.push(Self::scalar(kind))
    }

    /// Close the innermost collection.
    pub fn end(&mut self) -> Result<NodeId, Error> {
        if self.depth == 0 {
            return Err(bad("end without an open collection"));
        }
        let top = self.stack[self.depth - 1];
        if top.key_pending {
            return Err(bad("dictionary key without a value"));
        }
        let n = &mut self.doc.nodes[top.node as usize];
        if top.declared != NONE && n.count != top.declared {
            return Err(bad("fewer entries than the collection declares"));
        }
        n.flags |= F_DONE;
        self.register(top.node);
        self.stack[self.depth - 1] = CLOSED;
        self.depth -= 1;
        Ok(top.node)
    }

    /// The root, once every collection is closed.
    pub fn finish(self) -> Result<NodeId, Error> {
        if self.depth != 0 {
            return Err(bad("unterminated collection"));
        }
        self.doc.root().ok_or(bad("no object"))
    }
}
