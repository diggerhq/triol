//! Host tests: the registry walk a Mac probe does, the user client, and negative paths.
use std::collections::HashMap;
use tirol_iokit::client::{self, dict, Reply};
use tirol_iokit::osser::{Item, Reader};
use tirol_iokit::registry;
use tirol_iokit::server::REPLY_MAX;
use tirol_iokit::wire::*;
use tirol_iokit::{Env, Handled, SendErr, Server};

const T: u8 = 1;
const TASK_PORT: u32 = 0x103;
const REPLY_PORT: u32 = 0x207;

#[derive(Default)]
struct Mem {
    pages: HashMap<u64, u8>,
    writable: Option<(u64, u64)>,
}

impl Env for Mem {
    fn is_own_task_port(&self, name: u32) -> bool {
        name == TASK_PORT
    }
    fn copyout(&mut self, addr: u64, data: &[u8]) -> bool {
        let Some((lo, hi)) = self.writable else {
            return false;
        };
        let end = addr.checked_add(data.len() as u64);
        if addr < lo || end.is_none_or(|e| e > hi) {
            return false;
        }
        for (i, b) in data.iter().enumerate() {
            self.pages.insert(addr + i as u64, *b);
        }
        true
    }
}

impl Mem {
    fn read(&self, addr: u64, n: usize) -> Vec<u8> {
        (0..n as u64).map(|i| self.pages[&(addr + i)]).collect()
    }
}

struct Guest {
    s: Server,
    env: Mem,
    out: [u8; REPLY_MAX],
    what: Vec<String>,
}

const BUF: u64 = 0x5000;

impl Guest {
    fn new() -> Self {
        Guest {
            s: Server::new(),
            env: Mem {
                writable: Some((BUF, BUF + 4096)),
                ..Default::default()
            },
            out: [0; REPLY_MAX],
            what: vec![],
        }
    }

    /// Send, check the reply envelope, return the reply bytes.
    fn call(&mut self, f: impl FnOnce(&mut [u8]) -> usize) -> Vec<u8> {
        let mut m = [0u8; 512];
        let n = f(&mut m);
        let id = i32::from_le_bytes(m[20..24].try_into().unwrap());
        let h = self.send(&m[..n]).expect("send");
        assert!(h.len >= 36 && h.len + TRAILER_SIZE <= REPLY_MAX);
        let r = Reply {
            b: &self.out[..h.len],
        };
        assert_eq!(r.size(), h.len);
        assert_eq!(r.id(), id + 100);
        assert_eq!(r.local(), REPLY_PORT);
        assert_eq!(r.bits() & 0x1f1f, (PORT_SEND_ONCE as u32) << 8);
        assert_eq!(&self.out[h.len..h.len + 8], &[0, 0, 0, 0, 8, 0, 0, 0]);
        self.out[..h.len].to_vec()
    }

    fn send(&mut self, m: &[u8]) -> Result<Handled, SendErr> {
        let h = self.s.handle(T, m, &mut self.env, &mut self.out)?;
        if let Some(w) = h.what {
            assert!(w.valid(), "bad label {w}");
            self.what.push(w.to_string());
        }
        Ok(h)
    }

    fn ret(&mut self, f: impl FnOnce(&mut [u8]) -> usize) -> i32 {
        let r = self.call(f);
        Reply { b: &r }.ret().expect("simple reply")
    }

    fn port(&mut self, f: impl FnOnce(&mut [u8]) -> usize) -> u32 {
        let r = self.call(f);
        let rep = Reply { b: &r };
        let (name, disp) = rep
            .port()
            .unwrap_or_else(|| panic!("no port: {:?}", rep.ret()));
        assert_eq!(disp, PORT_SEND);
        assert_eq!(r.len(), 40);
        name
    }

    fn main(&mut self) -> u32 {
        let host = self.s.host_self(T);
        self.port(|b| client::simple(b, host, REPLY_PORT, HOST_GET_IO_MAIN))
    }

    fn matching(&mut self, main: u32, id: i32, d: &[u8]) -> Vec<u8> {
        let d = d.to_vec();
        self.call(|b| client::matching(b, main, REPLY_PORT, id, &d))
    }

    fn next(&mut self, it: u32) -> Option<u32> {
        let r = self.call(|b| client::simple(b, it, REPLY_PORT, IO_ITERATOR_NEXT));
        let rep = Reply { b: &r };
        match rep.port() {
            Some((n, _)) => Some(n),
            None => {
                assert_eq!(rep.ret(), Some(KIO_RETURN_NO_DEVICE));
                None
            }
        }
    }

    fn name_of(&mut self, id: i32, obj: u32) -> String {
        let r = self.call(|b| client::simple(b, obj, REPLY_PORT, id));
        let rep = Reply { b: &r };
        assert_eq!(rep.ret(), Some(0));
        String::from_utf8(rep.cstr(Reply::BODY).unwrap().to_vec()).unwrap()
    }

    /// `IORegistryEntryCreateCFProperty` path: bin_buf into a user buffer.
    fn cf_property(&mut self, e: u32, key: &[u8]) -> Result<Vec<u8>, i32> {
        let key = key.to_vec();
        let r = self.call(|b| client::property_bin_buf(b, e, REPLY_PORT, b"", &key, 0, BUF, 4096));
        let rep = Reply { b: &r };
        if let Some(code) = rep.ret() {
            return Err(code);
        }
        assert_eq!(r.len(), 64);
        let at = rep.after_desc(OOL_DESC_SIZE);
        let len = rep.u64_at(at).unwrap() as usize;
        assert_eq!(rep.word(at + 8), Some(0));
        Ok(self.env.read(BUF, len))
    }

    fn open(&mut self, svc: u32, task: u32, ty: u32, props: u32) -> (u32, i32) {
        let r = self.call(|b| client::open_extended(b, svc, REPLY_PORT, task, ty, props));
        let rep = Reply { b: &r };
        assert!(rep.complex());
        assert_eq!(r.len(), 52);
        let (name, _) = rep.port().unwrap();
        let at = rep.after_desc(PORT_DESC_SIZE);
        (name, rep.word(at).unwrap() as i32)
    }

    fn method(&mut self, c: u32, sel: u32, scalars: &[u64], out_cnt: u32) -> Result<Vec<u64>, i32> {
        let sc = scalars.to_vec();
        let r =
            self.call(|b| client::connect_method(b, c, REPLY_PORT, sel, &sc, &[], 0, out_cnt, 0));
        let rep = Reply { b: &r };
        match rep.ret() {
            Some(0) => {}
            Some(e) => return Err(e),
            None => panic!("complex"),
        }
        assert_eq!(rep.word(Reply::BODY), Some(0)); // inband out count
        let n = rep.word(Reply::BODY + 4).unwrap() as usize;
        let v = (0..n)
            .map(|i| rep.u64_at(Reply::BODY + 8 + 8 * i).unwrap())
            .collect();
        assert_eq!(rep.u64_at(Reply::BODY + 8 + 8 * n), Some(0));
        Ok(v)
    }

    fn dealloc(&mut self, n: u32) {
        assert_eq!(self.s.deallocate(T, n), 0);
    }
}

fn one_item(b: &[u8]) -> Item<'_> {
    let mut r = Reader::new(b).unwrap();
    let it = r.item().unwrap();
    assert!(it.end && r.at_end());
    it
}

fn class_dict(c: &[u8]) -> Vec<u8> {
    let mut d = [0u8; 256];
    let n = dict::class(&mut d, c);
    d[..n].to_vec()
}

#[test]
fn probe_walk_reads_platform_model_and_serial() {
    let mut g = Guest::new();
    let main = g.main();
    let r = g.matching(
        main,
        IO_SERVICE_GET_MATCHING_SERVICES_BIN,
        &class_dict(b"IOPlatformExpertDevice"),
    );
    let it = Reply { b: &r }.port().unwrap().0;
    let pe = g.next(it).expect("platform expert");
    assert_eq!(g.next(it), None);
    assert_eq!(g.name_of(IO_OBJECT_GET_CLASS, pe), "IOPlatformExpertDevice");
    assert_eq!(g.name_of(IO_REGISTRY_ENTRY_GET_NAME, pe), "tirol-virt");

    // model: CFData with its NUL; serial: CFString.
    let model = g.cf_property(pe, b"model").unwrap();
    let it_m = one_item(&model);
    assert_eq!((it_m.ty, it_m.bytes), (OSS_DATA, registry::MODEL));
    let serial = g.cf_property(pe, b"IOPlatformSerialNumber").unwrap();
    let it_s = one_item(&serial);
    assert_eq!(
        (it_s.ty, it_s.bytes),
        (OSS_STRING, registry::SERIAL.as_bytes())
    );
    let uuid = g.cf_property(pe, b"IOPlatformUUID").unwrap();
    assert_eq!(one_item(&uuid).text(), Some(registry::UUID.as_bytes()));

    // The older byte path.
    let r = g.call(|b| client::property_bytes(b, pe, REPLY_PORT, b"IOPlatformSerialNumber", 64));
    let rep = Reply { b: &r };
    assert_eq!(rep.ret(), Some(0));
    assert_eq!(rep.word(Reply::BODY), Some(13));
    assert_eq!(&r[Reply::BODY + 4..Reply::BODY + 17], b"TIROL0000001\0");

    // Entry id and IORegistryEntryIDMatching find the same entry, under the same name.
    let r = g.call(|b| client::simple(b, pe, REPLY_PORT, IO_REGISTRY_ENTRY_GET_REGISTRY_ENTRY_ID));
    let id = Reply { b: &r }.u64_at(Reply::BODY).unwrap();
    assert_eq!(id, 0x101);
    let mut d = [0u8; 64];
    let n = dict::entry_id(&mut d, id);
    let r = g.matching(main, IO_SERVICE_GET_MATCHING_SERVICE_BIN, &d[..n]);
    let again = Reply { b: &r }.port().unwrap().0;
    assert_eq!(again, pe);
    g.dealloc(again);

    for n in [pe, it, main] {
        g.dealloc(n);
    }
    let host = g.s.host_self(T);
    g.dealloc(host);
    g.dealloc(host);
    assert_eq!(g.s.live(T), 0);
    assert!(g.what.is_empty(), "{:?}", g.what);
}

#[test]
fn registry_tree_walk_from_root() {
    let mut g = Guest::new();
    let main = g.main();
    let root = g.port(|b| client::simple(b, main, REPLY_PORT, IO_REGISTRY_GET_ROOT_ENTRY));
    assert_eq!(g.name_of(IO_OBJECT_GET_CLASS, root), "IORegistryEntry");
    let it = g.port(|b| {
        client::with_name(
            b,
            root,
            REPLY_PORT,
            IO_REGISTRY_ENTRY_GET_CHILD_ITERATOR,
            b"IOService",
        )
    });
    let pe = g.next(it).unwrap();
    assert_eq!(g.next(it), None);
    let kids = g.port(|b| {
        client::with_name(
            b,
            pe,
            REPLY_PORT,
            IO_REGISTRY_ENTRY_GET_CHILD_ITERATOR,
            b"IOService",
        )
    });
    let mut names = vec![];
    while let Some(e) = g.next(kids) {
        names.push(g.name_of(IO_REGISTRY_ENTRY_GET_NAME, e));
        g.dealloc(e);
    }
    assert_eq!(names, ["display0", "keyboard0", "gpu0", "audio0"]);
    // Reset and validity.
    assert_eq!(
        g.ret(|b| client::simple(b, kids, REPLY_PORT, IO_ITERATOR_RESET)),
        0
    );
    let r = g.call(|b| client::simple(b, kids, REPLY_PORT, IO_ITERATOR_IS_VALID));
    assert_eq!(Reply { b: &r }.word(Reply::BODY), Some(1));
    let d0 = g.next(kids).unwrap();
    assert_eq!(g.name_of(IO_REGISTRY_ENTRY_GET_NAME, d0), "display0");
    // Parent of display0 is the platform expert, same name as before.
    let up = g.port(|b| {
        client::with_name(
            b,
            d0,
            REPLY_PORT,
            IO_REGISTRY_ENTRY_GET_PARENT_ITERATOR,
            b"IOService",
        )
    });
    assert_eq!(g.next(up), Some(pe));
    // conforms_to
    let r = g.call(|b| client::with_name(b, d0, REPLY_PORT, IO_OBJECT_CONFORMS_TO, b"IOService"));
    assert_eq!(Reply { b: &r }.word(Reply::BODY), Some(1));
    let r =
        g.call(|b| client::with_name(b, d0, REPLY_PORT, IO_OBJECT_CONFORMS_TO, b"IOFramebuffer"));
    assert_eq!(Reply { b: &r }.word(Reply::BODY), Some(0));
    // Matching all services: platform + four devices, not the root.
    let r = g.matching(
        main,
        IO_SERVICE_GET_MATCHING_SERVICES_BIN,
        &class_dict(b"IOService"),
    );
    let all = Reply { b: &r }.port().unwrap().0;
    let mut n = 0;
    while let Some(e) = g.next(all) {
        n += 1;
        g.dealloc(e);
    }
    assert_eq!(n, 5);
    assert!(g.what.is_empty());
    let live = g.s.live_total();
    assert_eq!(g.s.destroy_task(T), live);
    assert_eq!(g.s.live_total(), 0);
}

fn find(g: &mut Guest, main: u32, name: &[u8]) -> u32 {
    let mut d = [0u8; 64];
    let n = dict::name(&mut d, name);
    let r = g.matching(main, IO_SERVICE_GET_MATCHING_SERVICE_BIN, &d[..n]);
    Reply { b: &r }.port().expect("service").0
}

#[test]
fn display_user_client_get_mode() {
    let mut g = Guest::new();
    let main = g.main();
    let d = find(&mut g, main, b"display0");
    let (c, rc) = g.open(d, TASK_PORT, 0, 0);
    assert_eq!(rc, 0);
    assert_ne!(c, 0);
    assert_eq!(g.name_of(IO_OBJECT_GET_CLASS, c), "TirolDisplayUserClient");
    assert_eq!(
        g.method(c, 0, &[], 16),
        Ok(vec![1024, 768, 4096, registry::DISPLAY_FOURCC])
    );
    // Too few output slots, or unexpected inputs: bad argument, not unsupported.
    assert_eq!(g.method(c, 0, &[], 3), Err(KIO_RETURN_BAD_ARGUMENT));
    assert_eq!(g.method(c, 0, &[1], 4), Err(KIO_RETURN_BAD_ARGUMENT));
    assert!(g.what.is_empty());
    assert_eq!(
        g.ret(|b| client::simple(b, c, REPLY_PORT, IO_SERVICE_CLOSE)),
        0
    );
    assert_eq!(g.method(c, 0, &[], 4), Err(KIO_RETURN_NOT_OPEN));
    assert_eq!(
        g.ret(|b| client::simple(b, c, REPLY_PORT, IO_SERVICE_CLOSE)),
        KIO_RETURN_NOT_OPEN
    );
    for n in [c, d, main] {
        g.dealloc(n);
    }
    assert_eq!(g.s.live(T), 1); // the host
    assert!(g.what.is_empty());
}

#[test]
fn unimplemented_selector_is_unsupported_and_logged() {
    let mut g = Guest::new();
    let main = g.main();
    let d = find(&mut g, main, b"display0");
    let (c, _) = g.open(d, TASK_PORT, 0, 0);
    assert_eq!(g.method(c, 7, &[], 4), Err(KIO_RETURN_UNSUPPORTED));
    assert_eq!(g.what, ["iokit_method_7"]);
    assert_eq!(g.method(c, u32::MAX, &[], 4), Err(KIO_RETURN_UNSUPPORTED));
    assert_eq!(g.what[1], "iokit_method_4294967295");
    // OOL output buffer: unsupported, not silently ignored.
    let r = g.call(|b| client::connect_method(b, c, REPLY_PORT, 0, &[], &[], 0, 4, 0x9000));
    assert_eq!(Reply { b: &r }.ret(), Some(KIO_RETURN_UNSUPPORTED));
    assert_eq!(g.what[2], "iokit_method_ool");
}

#[test]
fn open_refusals() {
    let mut g = Guest::new();
    let main = g.main();
    let gpu = find(&mut g, main, b"gpu0");
    assert_eq!(g.open(gpu, TASK_PORT, 0, 0), (0, KIO_RETURN_UNSUPPORTED));
    assert_eq!(g.what, ["iokit_open_gpu0"]);
    let d = find(&mut g, main, b"display0");
    assert_eq!(g.open(d, TASK_PORT, 3, 0), (0, KIO_RETURN_UNSUPPORTED));
    assert_eq!(g.what[1], "iokit_open_type_3");
    assert_eq!(g.open(d, TASK_PORT, 0, 16), (0, KIO_RETURN_UNSUPPORTED));
    assert_eq!(g.what[2], "iokit_open_props");
    // Another task's port: bad argument, nothing logged.
    assert_eq!(g.open(d, 0x999, 0, 0), (0, KIO_RETURN_BAD_ARGUMENT));
    assert_eq!(g.what.len(), 3);
    // The root is not a service.
    let root = g.port(|b| client::simple(b, main, REPLY_PORT, IO_REGISTRY_GET_ROOT_ENTRY));
    let r = g.call(|b| client::open_extended(b, root, REPLY_PORT, TASK_PORT, 0, 0));
    assert_eq!(Reply { b: &r }.ret(), Some(KIO_RETURN_BAD_ARGUMENT));
    assert_eq!(g.s.live(T), 5); // host, main, gpu, display, root
}

#[test]
fn registry_refusals() {
    let mut g = Guest::new();
    let main = g.main();
    let pe = find(&mut g, main, b"tirol-virt");
    let missing = g.cf_property(pe, b"no-such-key");
    assert_eq!(missing, Err(KIO_RETURN_NOT_FOUND));
    let r = g.call(|b| client::property_bytes(b, pe, REPLY_PORT, b"no-such-key", 64));
    assert_eq!(Reply { b: &r }.ret(), Some(KIO_RETURN_NO_RESOURCES));
    let r = g.call(|b| client::property_bytes(b, pe, REPLY_PORT, b"model", 4));
    assert_eq!(Reply { b: &r }.ret(), Some(KIO_RETURN_IPC_ERROR));
    assert!(g.what.is_empty());

    // Copyout to an unwritable address.
    let r = g.call(|b| client::property_bin_buf(b, pe, REPLY_PORT, b"", b"model", 0, 0x10, 4096));
    assert_eq!(Reply { b: &r }.ret(), Some(KIO_RETURN_VM_ERROR));

    type Case = (&'static [u8], &'static [u8], u32, u64, u64, &'static str);
    let cases: [Case; 3] = [
        (b"IOService", b"model", 1, BUF, 4096, "iokit_recursive"),
        (
            b"",
            b"IORegistryEntryPropertyKeys",
            0,
            BUF,
            4096,
            "iokit_prop_keys",
        ),
        (b"", b"model", 0, BUF, 8, "iokit_ool"),
    ];
    for (plane, key, opt, buf, size, what) in cases {
        let r = g.call(|b| client::property_bin_buf(b, pe, REPLY_PORT, plane, key, opt, buf, size));
        assert_eq!(Reply { b: &r }.ret(), Some(KIO_RETURN_UNSUPPORTED));
        assert_eq!(g.what.last().unwrap(), what);
    }
    let r = g.call(|b| {
        client::with_name(
            b,
            pe,
            REPLY_PORT,
            IO_REGISTRY_ENTRY_GET_CHILD_ITERATOR,
            b"IODeviceTree",
        )
    });
    assert_eq!(Reply { b: &r }.ret(), Some(KIO_RETURN_UNSUPPORTED));
    assert_eq!(g.what.last().unwrap(), "iokit_plane");

    // Main-port routines on an entry; entry routines on the main port.
    let r = g.call(|b| client::simple(b, pe, REPLY_PORT, IO_REGISTRY_GET_ROOT_ENTRY));
    assert_eq!(Reply { b: &r }.ret(), Some(KIO_RETURN_NOT_PRIVILEGED));
    let r = g.call(|b| client::simple(b, main, REPLY_PORT, IO_REGISTRY_ENTRY_GET_NAME));
    assert_eq!(Reply { b: &r }.ret(), Some(KIO_RETURN_BAD_ARGUMENT));
    let r = g.call(|b| client::simple(b, pe, REPLY_PORT, IO_ITERATOR_NEXT));
    assert_eq!(Reply { b: &r }.ret(), Some(KIO_RETURN_BAD_ARGUMENT));
}

#[test]
fn matching_refusals() {
    let mut g = Guest::new();
    let main = g.main();
    let mut d = [0u8; 128];
    let n = dict::string_key(&mut d, b"IOResourceMatch", b"IOKit");
    let r = g.matching(main, IO_SERVICE_GET_MATCHING_SERVICES_BIN, &d[..n]);
    assert_eq!(Reply { b: &r }.ret(), Some(KIO_RETURN_UNSUPPORTED));
    assert_eq!(g.what, ["iokit_match_key"]);
    let r = g.matching(main, IO_SERVICE_GET_MATCHING_SERVICES_BIN, b"<dict/>\0");
    assert_eq!(Reply { b: &r }.ret(), Some(KIO_RETURN_BAD_ARGUMENT));
    let mut ix = class_dict(b"IOService");
    ix[0] = OSS_INDEXED_SIGNATURE;
    let r = g.matching(main, IO_SERVICE_GET_MATCHING_SERVICES_BIN, &ix);
    assert_eq!(Reply { b: &r }.ret(), Some(KIO_RETURN_UNSUPPORTED));
    assert_eq!(g.what[1], "iokit_oss_indexed");
    // No match: empty iterator for _services, not found for _service.
    let r = g.matching(
        main,
        IO_SERVICE_GET_MATCHING_SERVICES_BIN,
        &class_dict(b"IOFramebuffer"),
    );
    let it = Reply { b: &r }.port().unwrap().0;
    assert_eq!(g.next(it), None);
    let r = g.matching(
        main,
        IO_SERVICE_GET_MATCHING_SERVICE_BIN,
        &class_dict(b"IOFramebuffer"),
    );
    assert_eq!(Reply { b: &r }.ret(), Some(KIO_RETURN_NOT_FOUND));
    assert_eq!(g.what.len(), 2);
}

#[test]
fn unimplemented_routines_and_foreign_ids() {
    let mut g = Guest::new();
    let main = g.main();
    let pe = find(&mut g, main, b"tirol-virt");
    let r = g.call(|b| client::simple(b, pe, REPLY_PORT, 2805));
    assert_eq!(Reply { b: &r }.ret(), Some(KIO_RETURN_UNSUPPORTED));
    assert_eq!(g.what, ["iokit_2805"]);
    let r = g.call(|b| client::simple(b, pe, REPLY_PORT, 2891));
    assert_eq!(Reply { b: &r }.ret(), Some(MIG_BAD_ID));
    assert_eq!(g.what.len(), 1);
    let host = g.s.host_self(T);
    let r = g.call(|b| client::simple(b, host, REPLY_PORT, 200));
    assert_eq!(Reply { b: &r }.ret(), Some(MIG_BAD_ID));
    assert_eq!(g.what[1], "host_200");
    // Extra bytes on a header-only routine.
    let r = g.call(|b| {
        let mut m = client::Msg::new(b, pe, REPLY_PORT, IO_REGISTRY_ENTRY_GET_NAME, false);
        m.u32(0);
        m.finish()
    });
    assert_eq!(Reply { b: &r }.ret(), Some(MIG_BAD_ARGUMENTS));
    // Complex bit on a simple routine.
    let r = g.call(|b| {
        let n = client::simple(b, pe, REPLY_PORT, IO_REGISTRY_ENTRY_GET_NAME);
        b[3] |= 0x80;
        n
    });
    assert_eq!(Reply { b: &r }.ret(), Some(MIG_BAD_ARGUMENTS));
}

#[test]
fn send_errors_consume_nothing() {
    let mut g = Guest::new();
    let main = g.main();
    let live = g.s.live(T);
    let mut m = [0u8; 64];
    let n = client::simple(&mut m, main, REPLY_PORT, IO_REGISTRY_GET_ROOT_ENTRY);
    let cases: Vec<(Vec<u8>, SendErr)> = vec![
        (m[..20].to_vec(), SendErr::TooSmall),
        (
            {
                let mut v = m[..n].to_vec();
                v[4] = 28;
                v
            },
            SendErr::InvalidHeader,
        ),
        (
            {
                let mut v = m[..n].to_vec();
                v[8..12].copy_from_slice(&0x0100_0999u32.to_le_bytes());
                v
            },
            SendErr::InvalidDest,
        ),
        (
            {
                let mut v = m[..n].to_vec();
                v[8..12].copy_from_slice(&0x103u32.to_le_bytes());
                v
            },
            SendErr::InvalidDest,
        ),
        (
            {
                let mut v = m[..n].to_vec();
                v[1] = PORT_SEND_ONCE;
                v
            },
            SendErr::InvalidReply,
        ),
        (
            {
                let mut v = m[..n].to_vec();
                v[16] = 1;
                v
            },
            SendErr::InvalidVoucher,
        ),
        (
            {
                let mut v = m[..n].to_vec();
                v[0] = 20;
                v
            },
            SendErr::InvalidHeader,
        ),
    ];
    for (msg, want) in cases {
        assert_eq!(g.send(&msg), Err(want));
    }
    // Another task cannot use this task's names.
    assert_eq!(
        g.s.handle(2, &m[..n], &mut g.env, &mut g.out),
        Err(SendErr::InvalidDest)
    );
    assert_eq!(g.s.live(T), live);
    // No reply port: consumed, no reply, reported.
    let mut v = m[..n].to_vec();
    v[1] = 0;
    v[12..16].fill(0);
    assert_eq!(g.send(&v).unwrap().len, 0);
    assert_eq!(g.what, ["iokit_no_reply"]);
    // Small reply buffer.
    let mut small = [0u8; 64];
    assert_eq!(
        g.s.handle(T, &m[..n], &mut g.env, &mut small),
        Err(SendErr::NoBuffer)
    );
}

#[test]
fn move_send_and_discard_release_rights() {
    let mut g = Guest::new();
    let main = g.main();
    let mut m = [0u8; 64];
    let n = client::simple(&mut m, main, REPLY_PORT, IO_REGISTRY_GET_ROOT_ENTRY);
    let h = g.send(&m[..n]).unwrap();
    let reply = g.out[..h.len].to_vec();
    assert_eq!(g.s.live(T), 3);
    g.s.discard(T, &reply);
    assert_eq!(g.s.live(T), 2);
    m[0] = MOVE_SEND;
    g.send(&m[..n]).unwrap();
    // The main-port name went with the move; the root entry remains.
    assert_eq!(g.s.deallocate(T, main), KERN_INVALID_NAME);
    assert_eq!(g.s.live(T), 2);
}

#[test]
fn table_exhaustion_is_no_resources_and_names_are_not_reused_stale() {
    let mut g = Guest::new();
    let main = g.main();
    let mut its = vec![];
    loop {
        let r = g.matching(
            main,
            IO_SERVICE_GET_MATCHING_SERVICES_BIN,
            &class_dict(b"IOService"),
        );
        match (Reply { b: &r }).port() {
            Some((n, _)) => its.push(n),
            None => {
                assert_eq!(Reply { b: &r }.ret(), Some(KIO_RETURN_NO_RESOURCES));
                break;
            }
        }
    }
    assert_eq!(g.s.live_total(), tirol_iokit::server::MAX_OBJECTS);
    let old = its[0];
    g.dealloc(old);
    let r = g.matching(
        main,
        IO_SERVICE_GET_MATCHING_SERVICES_BIN,
        &class_dict(b"IOService"),
    );
    let new = Reply { b: &r }.port().unwrap().0;
    assert_ne!(new, old);
    assert_eq!(new & !0xff, old & !0xff);
    assert_eq!(g.s.deallocate(T, old), KERN_INVALID_NAME);
    assert!(g.what.is_empty());
}

/// Every prefix and every single-byte corruption of every request kind is handled
/// without panicking, and replies stay well-formed.
#[test]
fn totality_over_truncations_and_corruptions() {
    let mut g = Guest::new();
    let main = g.main();
    let pe = find(&mut g, main, b"tirol-virt");
    let d = find(&mut g, main, b"display0");
    let (c, _) = g.open(d, TASK_PORT, 0, 0);
    let cd = class_dict(b"IOPlatformExpertDevice");
    let mut reqs: Vec<Vec<u8>> = vec![];
    let mut push = |f: &dyn Fn(&mut [u8]) -> usize| {
        let mut b = [0u8; 512];
        let n = f(&mut b);
        reqs.push(b[..n].to_vec());
    };
    push(&|b| {
        client::matching(
            b,
            main,
            REPLY_PORT,
            IO_SERVICE_GET_MATCHING_SERVICES_BIN,
            &cd,
        )
    });
    push(&|b| client::property_bin_buf(b, pe, REPLY_PORT, b"", b"model", 0, BUF, 4096));
    push(&|b| client::property_bytes(b, pe, REPLY_PORT, b"model", 64));
    push(&|b| {
        client::with_name(
            b,
            pe,
            REPLY_PORT,
            IO_REGISTRY_ENTRY_GET_CHILD_ITERATOR,
            b"IOService",
        )
    });
    push(&|b| client::open_extended(b, d, REPLY_PORT, TASK_PORT, 0, 0));
    push(&|b| client::connect_method(b, c, REPLY_PORT, 0, &[1, 2], b"abc", 0, 4, 0));
    let mut handled = 0;
    for req in &reqs {
        let mut variants = vec![];
        for cut in 0..=req.len() {
            let mut v = req[..cut].to_vec();
            if v.len() >= 8 {
                let l = (v.len() as u32).to_le_bytes();
                v[4..8].copy_from_slice(&l);
            }
            variants.push(v);
        }
        for i in 24..req.len() {
            for x in [0x01u8, 0x80, 0xff] {
                let mut v = req.clone();
                v[i] ^= x;
                variants.push(v);
            }
        }
        for v in variants {
            if let Ok(h) = g.send(&v) {
                handled += 1;
                if h.len > 0 {
                    let r = Reply { b: &g.out[..h.len] };
                    assert_eq!(r.size(), h.len);
                    let reply = g.out[..h.len].to_vec();
                    g.s.discard(T, &reply);
                }
            }
        }
    }
    assert!(handled > 1000, "{handled}");
    for w in &g.what {
        assert!(!w.is_empty() && w.len() <= 32);
    }
}
