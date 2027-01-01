//! IOKit property serialization for Tirol (K07-1).
//!
//! Two wire formats carry IOKit property trees (OSDictionary, OSArray, OSSet, OSString,
//! OSSymbol, OSData, OSNumber, OSBoolean) between the kernel and IOKitLib:
//!
//! - [`binary`]: the OSSerializeBinary stream (signature `d3 00 00 00`), which
//!   `IORegistryEntryCreateCFProperties` reads through `io_registry_entry_get_properties_bin`.
//! - [`xml`]: the kernel's XML text (`<dict ID="0">…</dict>` plus a NUL), as written by
//!   `OSSerialize` and read by `OSUnserializeXML`.
//!
//! Both decoders build a tree in a caller-provided arena ([`Doc`]): no allocation, no
//! `unsafe`, nothing cast from input bytes. Every decode checks [`Limits`] (input size,
//! nesting depth, object and reference counts). On any error the arena is cleared, so a
//! refused blob never leaves a partial tree behind. The binary decoder accepts exactly the
//! language the kernel's writer produces (see README), so a decoded blob re-encodes byte for
//! byte.
#![no_std]
#![forbid(unsafe_code)]

mod base64;
pub mod binary;
mod builder;
mod dump;
pub mod xml;

pub use builder::Builder;
pub use dump::typed;

/// `kIOReturnBadArgument`: malformed, truncated, non-canonical or over-limit input.
pub const IO_RETURN_BAD_ARGUMENT: u32 = 0xe000_02c2;
/// `kIOReturnNoMemory`: the caller's arena is full.
pub const IO_RETURN_NO_MEMORY: u32 = 0xe000_02bd;
/// `kIOReturnNoSpace`: the output buffer is too small.
pub const IO_RETURN_NO_SPACE: u32 = 0xe000_02c4;
/// `kIOReturnUnsupported`: well-formed input this library does not take.
pub const IO_RETURN_UNSUPPORTED: u32 = 0xe000_02c7;

/// Hard cap on nesting; [`Limits::max_depth`] is clamped to it.
pub const MAX_DEPTH_CAP: usize = 64;

/// Why a decode or encode was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// Malformed, truncated, non-canonical or over a limit. `at` is a byte offset into the
    /// input (0 when not tied to one).
    BadArgument { at: usize, why: &'static str },
    /// The node or byte arena is full.
    NoMemory,
    /// The output buffer is full.
    NoSpace,
    /// A well-formed feature this library does not take.
    Unsupported(&'static str),
}

impl Error {
    /// The IOReturn a kernel caller should hand back.
    pub fn io_return(&self) -> u32 {
        match self {
            Error::BadArgument { .. } => IO_RETURN_BAD_ARGUMENT,
            Error::NoMemory => IO_RETURN_NO_MEMORY,
            Error::NoSpace => IO_RETURN_NO_SPACE,
            Error::Unsupported(_) => IO_RETURN_UNSUPPORTED,
        }
    }

    /// Attach an input offset to a `BadArgument` that has none.
    pub(crate) fn at(self, pos: usize) -> Error {
        match self {
            Error::BadArgument { at: 0, why } => Error::BadArgument { at: pos, why },
            e => e,
        }
    }
}

pub(crate) const fn bad(why: &'static str) -> Error {
    Error::BadArgument { at: 0, why }
}

/// Input limits checked by both decoders and by [`Builder`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Largest accepted input, in bytes (the XML form counts its NUL).
    pub max_input: usize,
    /// Most collections open at once. 63 matches the binary reader's stack in xnu.
    pub max_depth: usize,
    /// Most objects (including references and dictionary keys).
    pub max_objects: usize,
    /// Most references (binary `kOSSerializeObject`, XML `IDREF`).
    pub max_refs: usize,
}

impl Limits {
    pub const DEFAULT: Limits = Limits {
        max_input: 1 << 20,
        max_depth: 63,
        max_objects: 65_535,
        max_refs: 65_535,
    };
}

impl Default for Limits {
    fn default() -> Self {
        Limits::DEFAULT
    }
}

/// Index of a node in a [`Doc`].
pub type NodeId = u32;
pub(crate) const NONE: u32 = u32::MAX;

/// What a node is. `Symbol` is an OSSymbol (dictionary keys, and values the kernel holds
/// as symbols); `Ref` is a back-reference to an earlier, finished object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Dict,
    Array,
    Set,
    String,
    Symbol,
    Data,
    Number,
    Boolean,
    Ref,
}

pub(crate) const F_KEY: u8 = 1;
pub(crate) const F_DONE: u8 = 2;
pub(crate) const F_XID: u8 = 4;

/// One arena slot. Fields are private: only [`Builder`] creates nodes, so a [`Doc`]'s
/// tree always satisfies the limits it was built under.
#[derive(Debug, Clone, Copy)]
pub struct Node {
    pub(crate) kind: Kind,
    pub(crate) flags: u8,
    /// Number width in bits.
    pub(crate) bits: u8,
    /// Children (dictionary: pairs).
    pub(crate) count: u32,
    pub(crate) first: u32,
    pub(crate) next: u32,
    /// Bytes of a string, symbol or data in the heap.
    pub(crate) off: u32,
    pub(crate) len: u32,
    /// Number value, boolean (0/1) or reference target.
    pub(crate) num: u64,
    /// Binary object index: own index for objects, index of the next object for refs.
    pub(crate) obj: u32,
    /// XML `ID` the writer gives this node, or NONE (keys, booleans, refs).
    pub(crate) tag: u32,
    /// XML `ID` seen while decoding, and the hash chain for looking it up.
    pub(crate) xid: u32,
    pub(crate) chain: u32,
}

impl Node {
    /// An unused slot, for initialising arenas.
    pub const EMPTY: Node = Node {
        kind: Kind::Boolean,
        flags: 0,
        bits: 0,
        count: 0,
        first: NONE,
        next: NONE,
        off: 0,
        len: 0,
        num: 0,
        obj: 0,
        tag: NONE,
        xid: 0,
        chain: NONE,
    };
}

/// A property tree in caller storage.
pub struct Doc<'s> {
    pub(crate) nodes: &'s mut [Node],
    pub(crate) heap: &'s mut [u8],
    pub(crate) n: u32,
    pub(crate) h: usize,
    pub(crate) root: u32,
}

impl<'s> Doc<'s> {
    /// An empty document over `nodes` and `heap`. Capacity beyond `u32` indices is ignored.
    pub fn new(nodes: &'s mut [Node], heap: &'s mut [u8]) -> Self {
        let nn = nodes.len().min(NONE as usize - 1);
        let hn = heap.len().min(u32::MAX as usize);
        Doc {
            nodes: &mut nodes[..nn],
            heap: &mut heap[..hn],
            n: 0,
            h: 0,
            root: NONE,
        }
    }

    /// Forget the tree.
    pub fn clear(&mut self) {
        self.n = 0;
        self.h = 0;
        self.root = NONE;
    }

    pub fn root(&self) -> Option<NodeId> {
        (self.root != NONE).then_some(self.root)
    }

    /// Nodes in use.
    pub fn len(&self) -> usize {
        self.n as usize
    }

    pub fn is_empty(&self) -> bool {
        self.n == 0
    }

    /// Heap bytes in use.
    pub fn heap_used(&self) -> usize {
        self.h
    }

    pub(crate) fn node(&self, id: NodeId) -> Option<&Node> {
        if id < self.n {
            self.nodes.get(id as usize)
        } else {
            None
        }
    }

    /// The node's own kind (a reference reports `Ref`).
    pub fn kind(&self, id: NodeId) -> Option<Kind> {
        self.node(id).map(|n| n.kind)
    }

    /// Follow a reference to its object; other nodes map to themselves.
    pub fn resolve(&self, id: NodeId) -> NodeId {
        match self.node(id) {
            Some(n) if n.kind == Kind::Ref => n.num as u32,
            _ => id,
        }
    }

    /// Whether this node sits in a dictionary's key position.
    pub fn is_key(&self, id: NodeId) -> bool {
        self.node(id).is_some_and(|n| n.flags & F_KEY != 0)
    }

    /// Bytes of a string, symbol (without NUL) or data, after resolving a reference.
    pub fn bytes(&self, id: NodeId) -> Option<&[u8]> {
        let n = self.node(self.resolve(id))?;
        match n.kind {
            Kind::String | Kind::Symbol | Kind::Data => {
                self.heap.get(n.off as usize..(n.off + n.len) as usize)
            }
            _ => None,
        }
    }

    /// `(bits, value)` of a number, after resolving a reference.
    pub fn number(&self, id: NodeId) -> Option<(u8, u64)> {
        let n = self.node(self.resolve(id))?;
        (n.kind == Kind::Number).then_some((n.bits, n.num))
    }

    pub fn boolean(&self, id: NodeId) -> Option<bool> {
        let n = self.node(self.resolve(id))?;
        (n.kind == Kind::Boolean).then_some(n.num != 0)
    }

    /// Children of a collection, after resolving a reference. A dictionary yields key,
    /// value, key, value, …; the ids are the raw children (keys or values may be refs).
    pub fn children(&self, id: NodeId) -> Children<'_, 's> {
        let id = self.resolve(id);
        let cur = match self.node(id) {
            Some(n) if matches!(n.kind, Kind::Dict | Kind::Array | Kind::Set) => n.first,
            _ => NONE,
        };
        Children { doc: self, cur }
    }

    /// Entries of a collection (dictionary: pairs).
    pub fn count(&self, id: NodeId) -> usize {
        match self.node(self.resolve(id)) {
            Some(n) if matches!(n.kind, Kind::Dict | Kind::Array | Kind::Set) => n.count as usize,
            _ => 0,
        }
    }

    /// The value stored under `key` in a dictionary.
    pub fn get(&self, dict: NodeId, key: &[u8]) -> Option<NodeId> {
        if self.kind(self.resolve(dict)) != Some(Kind::Dict) {
            return None;
        }
        let mut it = self.children(dict);
        while let (Some(k), Some(v)) = (it.next(), it.next()) {
            if self.bytes(k) == Some(key) {
                return Some(v);
            }
        }
        None
    }
}

/// Iterator over raw children.
pub struct Children<'d, 's> {
    doc: &'d Doc<'s>,
    cur: u32,
}

impl Iterator for Children<'_, '_> {
    type Item = NodeId;
    fn next(&mut self) -> Option<NodeId> {
        let id = self.cur;
        let n = self.doc.node(id)?;
        self.cur = n.next;
        Some(id)
    }
}

/// Byte sink with a hard end.
pub(crate) struct Out<'a> {
    pub(crate) buf: &'a mut [u8],
    pub(crate) len: usize,
}

impl Out<'_> {
    pub(crate) fn put(&mut self, b: &[u8]) -> Result<(), Error> {
        let end = self.len.checked_add(b.len()).ok_or(Error::NoSpace)?;
        self.buf
            .get_mut(self.len..end)
            .ok_or(Error::NoSpace)?
            .copy_from_slice(b);
        self.len = end;
        Ok(())
    }
}
