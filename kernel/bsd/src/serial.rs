//! T0 serial records (docs/contracts.md, v0 + 2027-01-01 addendum). Guest bytes become
//! lower-case hex only here. Diagnostics never share a record with guest output.
use crate::calls::Output;
use crate::decode::Unsupported;
use crate::task::Stream;

/// Largest payload per DATA record (the A08 runner's `data_bytes`). A longer write is
/// split into consecutive DATA records on the same launch and descriptor.
pub const DATA_MAX: usize = 512;

/// Where serial bytes go (the UART in the kernel, a Vec in tests).
pub trait ByteOut {
    fn put(&mut self, bytes: &[u8]);
}

/// `T0` output for one launch: implements [`Output`] with stdout as fd 1 and stderr as
/// fd 2, each with its own byte budget.
pub struct T0<'a, O: ByteOut> {
    out: &'a mut O,
    launch: u32,
    room: [u64; 2],
    in_record: usize,
}

impl<'a, O: ByteOut> T0<'a, O> {
    pub fn new(out: &'a mut O, launch: u32, stdout_room: u64, stderr_room: u64) -> Self {
        T0 {
            out,
            launch,
            room: [stdout_room, stderr_room],
            in_record: 0,
        }
    }

    fn head(&mut self, s: Stream) {
        self.out.put(b"T0 DATA ");
        put_dec(self.out, u64::from(self.launch));
        self.out.put(match s {
            Stream::Stdout => b" 1 ",
            Stream::Stderr => b" 2 ",
        });
    }
}

fn idx(s: Stream) -> usize {
    match s {
        Stream::Stdout => 0,
        Stream::Stderr => 1,
    }
}

impl<O: ByteOut> Output for T0<'_, O> {
    fn room(&self, s: Stream) -> u64 {
        self.room[idx(s)]
    }
    fn begin(&mut self, s: Stream, len: u64) {
        self.room[idx(s)] = self.room[idx(s)].saturating_sub(len);
        self.in_record = 0;
    }
    fn chunk(&mut self, s: Stream, bytes: &[u8]) {
        for &b in bytes {
            if self.in_record == DATA_MAX {
                self.out.put(b"\n");
                self.in_record = 0;
            }
            if self.in_record == 0 {
                self.head(s);
            }
            const HEX: &[u8; 16] = b"0123456789abcdef";
            self.out
                .put(&[HEX[usize::from(b >> 4)], HEX[usize::from(b & 15)]]);
            self.in_record += 1;
        }
    }
    fn end(&mut self, _s: Stream) {
        if self.in_record > 0 {
            self.out.put(b"\n");
        }
        self.in_record = 0;
    }
}

/// `T0 EXIT <launch> <code>`.
pub fn exit_record(out: &mut impl ByteOut, launch: u32, code: u8) {
    out.put(b"T0 EXIT ");
    put_dec(out, u64::from(launch));
    out.put(b" ");
    put_dec(out, u64::from(code));
    out.put(b"\n");
}

/// `T0 UNSUPPORTED <launch> <what>`; `what` is [`what`].
pub fn unsupported_record(out: &mut impl ByteOut, launch: u32, u: Unsupported) {
    out.put(b"T0 UNSUPPORTED ");
    put_dec(out, u64::from(launch));
    out.put(b" ");
    what(out, u);
    out.put(b"\n");
}

/// Stable name matching `[0-9a-z_]{1,32}`: `bsd_<decimal x16>` for any BSD-class number
/// (contract), `mach_<n>` for Mach trap -n, `machdep`, `svc_<decimal imm>`, `write_limit`.
pub fn what(out: &mut impl ByteOut, u: Unsupported) {
    match u {
        Unsupported::Bsd(x16) => {
            out.put(b"bsd_");
            put_dec(out, x16);
        }
        Unsupported::Mach(n) => {
            out.put(b"mach_");
            put_dec(out, u64::from(n));
        }
        Unsupported::Machdep => out.put(b"machdep"),
        Unsupported::SvcImm(imm) => {
            out.put(b"svc_");
            put_dec(out, u64::from(imm));
        }
        Unsupported::OutputLimit => out.put(b"write_limit"),
    }
}

fn put_dec(out: &mut (impl ByteOut + ?Sized), mut v: u64) {
    let mut buf = [0u8; 20];
    let mut i = buf.len();
    loop {
        i -= 1;
        buf[i] = b'0' + (v % 10) as u8;
        v /= 10;
        if v == 0 {
            break;
        }
    }
    out.put(&buf[i..]);
}
