//! pboard over F04 (tests/common for the stubs).
mod common;
use common::*;
use tirol_mig::wire::MIG_BAD_ID;
use tirol_notify::client::pb;
use tirol_notify::pboard::Event;
use tirol_notify::wire::*;

const GENERAL: &[u8] = b"Apple CFPasteboard general";
const TEXT: &[u8] = b"public.utf8-plain-text";
const RTF: &[u8] = b"public.rtf";

fn read(w: &mut World, c: &Client, ty: &[u8]) -> Result<Vec<u8>, u32> {
    w.as_proc(c.p, |m| pb::read(m, &c.pb, GENERAL, ty)).unwrap()
}

/// Brief, positive: data written eagerly survives the source quitting. 300 bytes, so the
/// write and the read each take three chunks.
#[test]
fn eager_data_survives_the_source_quitting() {
    let mut w = World::new();
    let src = w.client();
    let dst = w.client();
    let text: Vec<u8> = (0..300u32).map(|i| b'a' + (i % 26) as u8).collect();
    let (s, change) = w
        .as_proc(src.p, |m| pb::clear(m, &src.pb, GENERAL, None))
        .unwrap();
    assert_eq!((s, change), (PB_OK, 1));
    let s = w
        .as_proc(src.p, |m| {
            pb::write(m, &src.pb, GENERAL, change, TEXT, &text)
        })
        .unwrap();
    assert_eq!(s, PB_OK);
    w.kill(&src);
    assert!(!w.g.alive(src.p));
    assert_eq!(read(&mut w, &dst, TEXT), Ok(text));
    let (c, types) = w
        .as_proc(dst.p, |m| pb::types(m, &dst.pb, GENERAL))
        .unwrap();
    assert_eq!((c, types), (1, vec![TEXT.to_vec()]));
    w.audit();
}

/// Negative control for the above: a type that was only promised, by an owner that then
/// quit without providing it, reads as nil — the server does not invent data.
#[test]
fn promise_of_an_owner_that_quit_reads_nil() {
    let mut w = World::new();
    let src = w.client();
    let dst = w.client();
    let promises = w.port(src.p);
    let (_, change) = w
        .as_proc(src.p, |m| pb::clear(m, &src.pb, GENERAL, Some(promises)))
        .unwrap();
    let s = w
        .as_proc(src.p, |m| pb::promise(m, &src.pb, GENERAL, change, RTF))
        .unwrap();
    assert_eq!(s, PB_OK);
    w.kill(&src);
    assert_eq!(read(&mut w, &dst, RTF), Err(PB_NO_TYPE));
    // The type is still listed (declared), as AppKit lists declared types.
    let (_, types) = w
        .as_proc(dst.p, |m| pb::types(m, &dst.pb, GENERAL))
        .unwrap();
    assert_eq!(types, vec![RTF.to_vec()]);
    w.audit();
}

#[test]
fn promise_is_kept_by_the_owner_on_first_read_only() {
    let mut w = World::new();
    let src = w.client();
    let dst = w.client();
    let other = w.client();
    let promises = w.port(src.p);
    let rtf: Vec<u8> = b"{\\rtf1 hello}".repeat(20); // 260 bytes: three chunks
    w.agent(&src, promises, &[(RTF, &rtf)]);
    let (_, change) = w
        .as_proc(src.p, |m| pb::clear(m, &src.pb, GENERAL, Some(promises)))
        .unwrap();
    w.as_proc(src.p, |m| {
        pb::write(m, &src.pb, GENERAL, change, TEXT, b"hello")
    })
    .unwrap();
    w.as_proc(src.p, |m| pb::promise(m, &src.pb, GENERAL, change, RTF))
        .unwrap();
    assert!(w.agents[0].asked.is_empty(), "nothing asked before a read");
    assert_eq!(read(&mut w, &dst, RTF), Ok(rtf.clone()));
    assert_eq!(w.agents[0].asked.len(), 1);
    assert_eq!(w.agents[0].asked[0].change, change);
    assert_eq!(w.agents[0].answers, vec![PB_OK]);
    // Once kept, the data is the server's: later reads and the owner quitting don't ask.
    assert_eq!(read(&mut w, &other, RTF), Ok(rtf.clone()));
    w.kill(&src);
    assert_eq!(read(&mut w, &dst, RTF), Ok(rtf));
    assert_eq!(read(&mut w, &dst, TEXT), Ok(b"hello".to_vec()));
    assert_eq!(w.agents[0].asked.len(), 1);
    w.audit();
}

#[test]
fn ownership_and_change_count_guard_writes() {
    let mut w = World::new();
    let a = w.client();
    let b = w.client();
    let (_, c1) = w
        .as_proc(a.p, |m| pb::clear(m, &a.pb, GENERAL, None))
        .unwrap();
    // Not the owner.
    let s = w
        .as_proc(b.p, |m| pb::write(m, &b.pb, GENERAL, c1, TEXT, b"intruder"))
        .unwrap();
    assert_eq!(s, PB_NOT_OWNER);
    // b takes ownership; a's change count is now stale and a is no longer owner.
    let (_, c2) = w
        .as_proc(b.p, |m| pb::clear(m, &b.pb, GENERAL, None))
        .unwrap();
    assert_eq!(c2, c1 + 1);
    let s = w
        .as_proc(a.p, |m| pb::write(m, &a.pb, GENERAL, c1, TEXT, b"late"))
        .unwrap();
    assert_eq!(s, PB_NOT_OWNER);
    let s = w
        .as_proc(b.p, |m| pb::write(m, &b.pb, GENERAL, c1, TEXT, b"stale"))
        .unwrap();
    assert_eq!(s, PB_STALE);
    assert_eq!(read(&mut w, &a, TEXT), Err(PB_NO_TYPE));
    let s = w
        .as_proc(b.p, |m| pb::write(m, &b.pb, GENERAL, c2, TEXT, b"mine"))
        .unwrap();
    assert_eq!(s, PB_OK);
    assert_eq!(read(&mut w, &a, TEXT), Ok(b"mine".to_vec()));
    assert_eq!(
        w.as_proc(a.p, |m| pb::change_count(m, &a.pb, GENERAL))
            .unwrap(),
        c2
    );
    // Pasteboards are independent.
    assert_eq!(
        w.as_proc(a.p, |m| pb::change_count(m, &a.pb, b"find"))
            .unwrap(),
        0
    );
}

#[test]
fn clearing_releases_the_old_promise_port_and_its_promises() {
    let mut w = World::new();
    let a = w.client();
    let b = w.client();
    let pa = w.port(a.p);
    let (_, c) = w
        .as_proc(a.p, |m| pb::clear(m, &a.pb, GENERAL, Some(pa)))
        .unwrap();
    w.as_proc(a.p, |m| pb::promise(m, &a.pb, GENERAL, c, RTF))
        .unwrap();
    w.as_proc(a.p, |m| pb::write(m, &a.pb, GENERAL, c, TEXT, b"old"))
        .unwrap();
    let names_with = w.g.names(w.sys.pb.0);
    let (_, _) = w
        .as_proc(b.p, |m| pb::clear(m, &b.pb, GENERAL, None))
        .unwrap();
    assert_eq!(w.g.names(w.sys.pb.0), names_with - 1);
    assert_eq!(read(&mut w, &a, RTF), Err(PB_NO_TYPE));
    assert_eq!(read(&mut w, &a, TEXT), Err(PB_NO_TYPE));
    let (_, types) = w.as_proc(a.p, |m| pb::types(m, &a.pb, GENERAL)).unwrap();
    assert!(types.is_empty());
    w.audit();
}

#[test]
fn unprovided_type_and_bad_requests() {
    let mut w = World::new();
    let a = w.client();
    let (_, c) = w
        .as_proc(a.p, |m| pb::clear(m, &a.pb, GENERAL, None))
        .unwrap();
    assert_eq!(read(&mut w, &a, b"public.png"), Err(PB_NO_TYPE));
    // A promise needs a promise port.
    let s = w
        .as_proc(a.p, |m| pb::promise(m, &a.pb, GENERAL, c, RTF))
        .unwrap();
    assert_eq!(s, PB_BAD_REQUEST);
    // Reads of a pasteboard nobody created.
    let r = w
        .as_proc(a.p, |m| pb::read(m, &a.pb, b"nope", TEXT))
        .unwrap();
    assert_eq!(r, Err(PB_NO_TYPE));
    // Too big: more than 64 KiB in one type.
    let big = vec![0u8; PB_CHUNK];
    let mut last = PB_OK;
    for _ in 0..(64 * 1024 / PB_CHUNK + 1) {
        last = w
            .as_proc(a.p, |m| pb::write(m, &a.pb, GENERAL, c, TEXT, &big))
            .unwrap();
        if last != PB_OK {
            break;
        }
    }
    assert_eq!(last, PB_TOO_BIG);
    let r = w.as_proc(a.p, |m| a.pb.rpc(m, 7299, &[], |_| {}).map(|_| ()));
    assert_eq!(r.err(), Some(i64::from(MIG_BAD_ID)));
    assert_eq!(w.g.unsupported, vec!["pb_msgid_7299".to_string()]);
    assert!(w
        .sys
        .pb
        .1
        .events
        .iter()
        .any(|e| matches!(e, Event::Unsupported(_))));
    w.audit();
}

/// A reader waiting on a promise whose owner quits before keeping it gets nil, not a hang
/// (no dead-name notifications in F04: pboard polls the promise port).
#[test]
fn owner_quitting_while_a_read_waits_answers_nil() {
    let mut w = World::new();
    let src = w.client();
    let dst = w.client();
    let promises = w.port(src.p);
    let (_, c) = w
        .as_proc(src.p, |m| pb::clear(m, &src.pb, GENERAL, Some(promises)))
        .unwrap();
    w.as_proc(src.p, |m| pb::promise(m, &src.pb, GENERAL, c, RTF))
        .unwrap();
    // No run loop answers: the read waits until the system is idle, then src dies.
    w.g.kill_when_idle = Some(src.p);
    assert_eq!(read(&mut w, &dst, RTF), Err(PB_NO_TYPE));
    assert!(!w.g.alive(src.p));
    assert!(w.sys.pb.1.pending.is_empty());
    assert!(w
        .sys
        .pb
        .1
        .events
        .contains(&Event::Deferred { pid: dst.pid }));
    w.audit();
}
