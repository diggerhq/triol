//! Guest-side counterpart of the server: builds the requests IOKitLib sends and reads
//! the replies it receives. Layouts follow `wire`; a Mac-built client is the check that
//! they match (pending, see README).
use crate::wire::*;

/// Builds one request into a caller buffer.
pub struct Msg<'a> {
    b: &'a mut [u8],
    len: usize,
}

impl<'a> Msg<'a> {
    /// A request header to `dest` with a send-once reply to `reply`. Sizes are filled in
    /// by [`Msg::finish`].
    pub fn new(b: &'a mut [u8], dest: u32, reply: u32, id: i32, complex: bool) -> Self {
        let mut m = Msg { b, len: 0 };
        let bits = COPY_SEND as u32
            | (MAKE_SEND_ONCE as u32) << 8
            | if complex { BITS_COMPLEX } else { 0 };
        for v in [bits, 0, dest, reply, 0, id as u32] {
            m.u32(v);
        }
        m
    }
    pub fn put(&mut self, s: &[u8]) -> &mut Self {
        let n = (s.len() + 3) & !3;
        let d = &mut self.b[self.len..self.len + n];
        d[..s.len()].copy_from_slice(s);
        d[s.len()..].fill(0);
        self.len += n;
        self
    }
    pub fn u32(&mut self, v: u32) -> &mut Self {
        self.put(&v.to_le_bytes())
    }
    pub fn u64(&mut self, v: u64) -> &mut Self {
        self.put(&v.to_le_bytes())
    }
    pub fn ndr(&mut self) -> &mut Self {
        self.put(&NDR)
    }
    /// An `io_name_t`: offset 0, count with NUL, bytes.
    pub fn cstr(&mut self, s: &[u8]) -> &mut Self {
        self.u32(0).u32(s.len() as u32 + 1);
        let n = (s.len() + 1 + 3) & !3;
        let d = &mut self.b[self.len..self.len + n];
        d[..s.len()].copy_from_slice(s);
        d[s.len()..].fill(0);
        self.len += n;
        self
    }
    pub fn finish(&mut self) -> usize {
        let l = (self.len as u32).to_le_bytes();
        self.b[4..8].copy_from_slice(&l);
        self.len
    }
}

/// Header-only request (`iterator_next`, `get_name`, `get_root_entry`, ...).
pub fn simple(b: &mut [u8], dest: u32, reply: u32, id: i32) -> usize {
    Msg::new(b, dest, reply, id, false).finish()
}

/// `io_object_conforms_to`, `get_child_iterator`, `get_parent_iterator`.
pub fn with_name(b: &mut [u8], dest: u32, reply: u32, id: i32, name: &[u8]) -> usize {
    Msg::new(b, dest, reply, id, false)
        .ndr()
        .cstr(name)
        .finish()
}

pub fn property_bytes(b: &mut [u8], dest: u32, reply: u32, key: &[u8], cap: u32) -> usize {
    Msg::new(b, dest, reply, IO_REGISTRY_ENTRY_GET_PROPERTY_BYTES, false)
        .ndr()
        .cstr(key)
        .u32(cap)
        .finish()
}

/// `get_matching_service(s)_bin` with a serialized matching dictionary.
pub fn matching(b: &mut [u8], main: u32, reply: u32, id: i32, dict: &[u8]) -> usize {
    Msg::new(b, main, reply, id, false)
        .ndr()
        .u32(dict.len() as u32)
        .put(dict)
        .finish()
}

#[allow(clippy::too_many_arguments)]
pub fn property_bin_buf(
    b: &mut [u8],
    dest: u32,
    reply: u32,
    plane: &[u8],
    key: &[u8],
    options: u32,
    buf: u64,
    bufsize: u64,
) -> usize {
    Msg::new(
        b,
        dest,
        reply,
        IO_REGISTRY_ENTRY_GET_PROPERTY_BIN_BUF,
        false,
    )
    .ndr()
    .cstr(plane)
    .cstr(key)
    .u32(options)
    .u64(buf)
    .u64(bufsize)
    .finish()
}

/// `io_service_open_extended` with `owningTask` = `task` and `props_size` bytes of
/// (absent) properties.
pub fn open_extended(
    b: &mut [u8],
    service: u32,
    reply: u32,
    task: u32,
    connect_type: u32,
    props_size: u32,
) -> usize {
    let mut m = Msg::new(b, service, reply, IO_SERVICE_OPEN_EXTENDED, true);
    m.u32(2);
    m.u32(task).u32(0).put(&[0, 0, COPY_SEND, DESC_PORT]);
    m.u64(0).put(&[0, 0, 0, DESC_OOL]).u32(props_size);
    m.ndr().u32(connect_type).ndr().u32(props_size);
    m.finish()
}

/// `io_connect_method` with inline arguments; OOL fields as given.
#[allow(clippy::too_many_arguments)]
pub fn connect_method(
    b: &mut [u8],
    conn: u32,
    reply: u32,
    selector: u32,
    scalars: &[u64],
    inband: &[u8],
    inband_out: u32,
    scalar_out: u32,
    ool_out: u64,
) -> usize {
    let mut m = Msg::new(b, conn, reply, IO_CONNECT_METHOD, false);
    m.ndr().u32(selector).u32(scalars.len() as u32);
    for s in scalars {
        m.u64(*s);
    }
    m.u32(inband.len() as u32).put(inband);
    m.u64(0)
        .u64(0)
        .u32(inband_out)
        .u32(scalar_out)
        .u64(ool_out)
        .u64(0);
    m.finish()
}

/// A received reply, read field by field.
#[derive(Debug, Clone, Copy)]
pub struct Reply<'a> {
    pub b: &'a [u8],
}

impl<'a> Reply<'a> {
    fn u32_at(&self, at: usize) -> Option<u32> {
        let s = self.b.get(at..at + 4)?;
        Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }
    pub fn u64_at(&self, at: usize) -> Option<u64> {
        Some(self.u32_at(at)? as u64 | (self.u32_at(at + 4)? as u64) << 32)
    }
    pub fn bits(&self) -> u32 {
        self.u32_at(0).unwrap_or(0)
    }
    pub fn size(&self) -> usize {
        self.u32_at(4).unwrap_or(0) as usize
    }
    pub fn local(&self) -> u32 {
        self.u32_at(12).unwrap_or(0)
    }
    pub fn id(&self) -> i32 {
        self.u32_at(20).unwrap_or(0) as i32
    }
    pub fn complex(&self) -> bool {
        self.bits() & BITS_COMPLEX != 0
    }
    /// RetCode of a simple reply (or an error reply); `None` for complex replies.
    pub fn ret(&self) -> Option<i32> {
        if self.complex() {
            return None;
        }
        self.u32_at(HEADER_SIZE + NDR_SIZE).map(|v| v as i32)
    }
    /// The first port descriptor's name and disposition.
    pub fn port(&self) -> Option<(u32, u8)> {
        if !self.complex() || self.u32_at(HEADER_SIZE)? == 0 {
            return None;
        }
        let d = self
            .b
            .get(HEADER_SIZE + 4..HEADER_SIZE + 4 + PORT_DESC_SIZE)?;
        (d[11] == DESC_PORT).then(|| (u32::from_le_bytes([d[0], d[1], d[2], d[3]]), d[10]))
    }
    /// Offset of the data after `NDR` + `RetCode` in a simple reply.
    pub const BODY: usize = HEADER_SIZE + NDR_SIZE + 4;
    pub fn word(&self, at: usize) -> Option<u32> {
        self.u32_at(at)
    }
    /// An `io_name_t` at `at`: the text without its NUL.
    pub fn cstr(&self, at: usize) -> Option<&'a [u8]> {
        let cnt = self.u32_at(at + 4)? as usize;
        let s = self.b.get(at + 8..at + 8 + cnt)?;
        s.strip_suffix(&[0])
    }
    /// Complex reply with one descriptor: offset after body count + descriptor + NDR.
    pub fn after_desc(&self, desc: usize) -> usize {
        HEADER_SIZE + 4 + desc + NDR_SIZE
    }
}

/// Serialized matching dictionaries, as `IOServiceMatching` / `IOServiceNameMatching` /
/// `IORegistryEntryIDMatching` build them.
pub mod dict {
    use crate::osser::Writer;
    use crate::wire::*;

    fn one(out: &mut [u8], key: &[u8], f: impl FnOnce(&mut Writer) -> Option<()>) -> usize {
        let mut w = Writer::new(out).expect("buffer");
        w.key(OSS_DICTIONARY, 1, true, &[]).expect("buffer");
        w.symbol(key, false).expect("buffer");
        f(&mut w).expect("buffer");
        w.finish()
    }

    /// `IOServiceMatching(class)`.
    pub fn class(out: &mut [u8], class: &[u8]) -> usize {
        one(out, KEY_PROVIDER_CLASS, |w| {
            w.key(OSS_STRING, class.len(), true, class)
        })
    }

    /// `IOServiceNameMatching(name)`.
    pub fn name(out: &mut [u8], name: &[u8]) -> usize {
        one(out, KEY_NAME_MATCH, |w| {
            w.key(OSS_STRING, name.len(), true, name)
        })
    }

    /// `IORegistryEntryIDMatching(id)`.
    pub fn entry_id(out: &mut [u8], id: u64) -> usize {
        one(out, KEY_REGISTRY_ENTRY_ID, |w| {
            w.key(OSS_NUMBER, 64, true, &id.to_le_bytes())
        })
    }

    /// A dictionary with one arbitrary string-valued key.
    pub fn string_key(out: &mut [u8], key: &[u8], v: &[u8]) -> usize {
        one(out, key, |w| w.key(OSS_STRING, v.len(), true, v))
    }
}
