//! Copy and paste of text, an image and a file between two processes, through
//! the general pasteboard. Negative controls: types never provided read nil.

mod common;

use std::cell::RefCell;
use std::rc::Rc;

use common::*;
use tirol_pasteboard::pasteboard::{file_path, file_url, GENERAL};
use tirol_pasteboard::{uti, Error, Item, Provider, ReadClass, ReadObject, ReadOptions, Request};

#[test]
fn text_copied_in_one_process_pastes_in_another() {
    let w = World::new();
    let a = w.spawn(1);
    let b = w.spawn(2);
    let c0 = b.borrow_mut().general.change_count().unwrap();
    {
        let mut a = a.borrow_mut();
        let c = a.general.clear_contents().unwrap();
        assert_eq!(c, c0 + 1);
        a.general.set_string(uti::STRING, "héllo, Tirol").unwrap();
    }
    let mut b = b.borrow_mut();
    assert_eq!(b.general.change_count().unwrap(), c0 + 1);
    assert_eq!(
        b.general.string_for_type(uti::STRING).unwrap().as_deref(),
        Some("héllo, Tirol")
    );
    // Legacy name reads the same value, and both names are listed.
    assert_eq!(
        b.general
            .string_for_type("NSStringPboardType")
            .unwrap()
            .as_deref(),
        Some("héllo, Tirol")
    );
    assert_eq!(
        b.general.types().unwrap(),
        vec![uti::STRING, "NSStringPboardType"]
    );
    assert_eq!(
        b.general
            .read_objects(&[ReadClass::String], &ReadOptions::default())
            .unwrap(),
        vec![ReadObject::String("héllo, Tirol".into())]
    );
    assert_eq!(
        b.general
            .available_type_from(&[uti::RTF, uti::STRING])
            .unwrap()
            .as_deref(),
        Some(uti::STRING)
    );
}

#[test]
fn reading_a_type_the_source_never_provided_returns_nil() {
    let w = World::new();
    let a = w.spawn(1);
    let b = w.spawn(2);
    {
        let mut a = a.borrow_mut();
        a.general.clear_contents().unwrap();
        a.general.set_string(uti::STRING, "plain").unwrap();
    }
    let mut b = b.borrow_mut();
    for ty in [
        uti::RTF,
        uti::HTML,
        uti::TIFF,
        uti::PNG,
        uti::FILE_URL,
        "NSTIFFPboardType",
        uti::LEGACY_FILENAMES,
        "org.example.never-written",
    ] {
        assert_eq!(b.general.data_for_type(ty).unwrap(), None, "{ty}");
    }
    assert_eq!(b.general.data_for_item(1, uti::STRING).unwrap(), None);
    assert_eq!(
        b.general
            .available_type_from(&[uti::RTF, uti::PDF])
            .unwrap(),
        None
    );
    assert!(!b
        .general
        .can_read_item_conforming_to(&[uti::IMAGE])
        .unwrap());
    assert!(b
        .general
        .read_objects(&[ReadClass::Image, ReadClass::Url], &ReadOptions::default())
        .unwrap()
        .is_empty());
    // The empty pasteboard of a name nobody wrote reads nil too.
    let mut other = w.board(2, "Apple CFPasteboard find");
    assert_eq!(other.data_for_type(uti::STRING).unwrap(), None);
    assert!(other.types().unwrap().is_empty());
}

#[test]
fn image_copied_in_one_process_pastes_in_another() {
    let w = World::new();
    let a = w.spawn(1);
    let b = w.spawn(2);
    let png = png_1x1();
    {
        let mut a = a.borrow_mut();
        a.general.clear_contents().unwrap();
        let mut it = Item::new();
        it.set_data(uti::PNG, &png);
        a.general.write_objects(vec![it]).unwrap();
    }
    let mut b = b.borrow_mut();
    assert!(b
        .general
        .can_read_item_conforming_to(&[uti::IMAGE])
        .unwrap());
    assert!(b.general.can_read_item_conforming_to(&[uti::DATA]).unwrap());
    assert!(!b.general.can_read_item_conforming_to(&[uti::TEXT]).unwrap());
    assert_eq!(
        b.general
            .read_objects(
                &[ReadClass::String, ReadClass::Image],
                &ReadOptions::default()
            )
            .unwrap(),
        vec![ReadObject::Image {
            uti: uti::PNG.into(),
            data: png.clone()
        }]
    );
    assert_eq!(
        b.general
            .data_for_type("Apple PNG pasteboard type")
            .unwrap(),
        Some(png)
    );
    // No conversion: TIFF was never provided.
    assert_eq!(b.general.data_for_type(uti::TIFF).unwrap(), None);
    assert_eq!(b.general.data_for_type("NSTIFFPboardType").unwrap(), None);
}

#[test]
fn file_copied_in_one_process_pastes_in_another() {
    let w = World::new();
    let a = w.spawn(1);
    let b = w.spawn(2);
    let dir = scratch("copy-file");
    let path = format!("{dir}/Notes from A.txt");
    std::fs::write(&path, b"file body\n").unwrap();
    let url = file_url(&path).unwrap();
    assert!(url.contains("Notes%20from%20A.txt"));
    {
        let mut a = a.borrow_mut();
        a.general.clear_contents().unwrap();
        let mut it = Item::new();
        it.set_string(uti::FILE_URL, &url);
        it.set_string(uti::STRING, &path);
        a.general.write_objects(vec![it]).unwrap();
    }
    let mut b = b.borrow_mut();
    let got = b
        .general
        .read_objects(
            &[ReadClass::Url],
            &ReadOptions {
                file_urls_only: true,
                contents_conform_to: &[uti::TEXT],
            },
        )
        .unwrap();
    let [ReadObject::Url(u)] = &got[..] else {
        panic!("{got:?}")
    };
    let p = file_path(u).unwrap();
    assert_eq!(p, path);
    assert_eq!(std::fs::read(&p).unwrap(), b"file body\n");
    // Legacy filenames list is synthesized from the file URLs.
    let pl = b
        .general
        .data_for_type(uti::LEGACY_FILENAMES)
        .unwrap()
        .unwrap();
    assert_eq!(
        tirol_pasteboard::plist::read_strings(&pl).unwrap(),
        vec![path.clone()]
    );
    assert!(b
        .general
        .types()
        .unwrap()
        .contains(&uti::LEGACY_FILENAMES.to_string()));
    // Negative: a content filter the file does not match reads nothing.
    let none = b
        .general
        .read_objects(
            &[ReadClass::Url],
            &ReadOptions {
                file_urls_only: true,
                contents_conform_to: &[uti::IMAGE],
            },
        )
        .unwrap();
    assert!(none.is_empty());
}

#[test]
fn several_items_keep_their_order_and_types() {
    let w = World::new();
    let a = w.spawn(1);
    let b = w.spawn(2);
    let png = png_1x1();
    {
        let mut a = a.borrow_mut();
        a.general.clear_contents().unwrap();
        let mut t = Item::new();
        t.set_string(uti::STRING, "one");
        let mut i = Item::new();
        i.set_data(uti::PNG, &png);
        let mut f = Item::new();
        f.set_string(uti::FILE_URL, "file:///tmp/x.png");
        a.general.write_objects(vec![t, i, f]).unwrap();
    }
    let mut b = b.borrow_mut();
    let items = b.general.items().unwrap();
    assert_eq!(items.len(), 3);
    assert_eq!(items[1].types, vec![uti::PNG.to_string()]);
    let got = b
        .general
        .read_objects(
            &[ReadClass::Url, ReadClass::Image, ReadClass::String],
            &ReadOptions::default(),
        )
        .unwrap();
    assert_eq!(
        got,
        vec![
            ReadObject::String("one".into()),
            ReadObject::Image {
                uti: uti::PNG.into(),
                data: png
            },
            ReadObject::Url("file:///tmp/x.png".into()),
        ]
    );
    // `types` is item 0 only.
    assert_eq!(b.general.types().unwrap()[0], uti::STRING);
    assert_eq!(b.general.data_for_type(uti::PNG).unwrap(), None);
}

struct Lazy {
    calls: Rc<RefCell<Vec<String>>>,
    finished: Rc<RefCell<bool>>,
}
impl Provider for Lazy {
    fn provide(&mut self, req: &Request) -> Option<Vec<u8>> {
        self.calls
            .borrow_mut()
            .push(format!("{} {}", req.item, req.ty));
        Some(b"made on demand".to_vec())
    }
    fn finished(&mut self) {
        *self.finished.borrow_mut() = true;
    }
}

#[test]
fn promised_data_is_asked_for_once_across_processes() {
    let w = World::new();
    let a = w.spawn(1);
    let b = w.spawn(2);
    let calls = Rc::new(RefCell::new(Vec::new()));
    let finished = Rc::new(RefCell::new(false));
    a.borrow_mut()
        .general
        .declare_types(
            &["NSStringPboardType", uti::RTF],
            Some(Box::new(Lazy {
                calls: calls.clone(),
                finished: finished.clone(),
            })),
        )
        .unwrap();
    assert!(calls.borrow().is_empty());
    {
        let mut b = b.borrow_mut();
        assert_eq!(
            b.general.string_for_type(uti::STRING).unwrap().as_deref(),
            Some("made on demand")
        );
        assert_eq!(
            b.general.string_for_type(uti::STRING).unwrap().as_deref(),
            Some("made on demand")
        );
    }
    assert_eq!(*calls.borrow(), vec![format!("0 {}", uti::STRING)]);
    assert_eq!(w.server.borrow().provides_sent, 1);
    // Another process takes over: A loses ownership and is told.
    b.borrow_mut().general.clear_contents().unwrap();
    assert!(!a.borrow_mut().general.owns().unwrap());
    assert!(*finished.borrow());
    assert_eq!(
        a.borrow_mut().general.set_string(uti::STRING, "late"),
        Err(Error::Status(tirol_pasteboard::service::PB_NOT_OWNER))
    );
}

#[test]
fn promise_of_a_quit_owner_reads_nil_but_eager_data_survives() {
    let w = World::new();
    let a = w.spawn(1);
    let b = w.spawn(2);
    let calls = Rc::new(RefCell::new(Vec::new()));
    {
        let mut a = a.borrow_mut();
        let mut eager = Item::new();
        eager.set_string(uti::STRING, "kept by the service");
        eager.set_provider(
            Box::new(Lazy {
                calls: calls.clone(),
                finished: Rc::default(),
            }),
            &[uti::RTF],
        );
        a.general.clear_contents().unwrap();
        a.general.write_objects(vec![eager]).unwrap();
    }
    drop(a);
    w.kill(1);
    let mut b = b.borrow_mut();
    assert_eq!(
        b.general.string_for_type(uti::STRING).unwrap().as_deref(),
        Some("kept by the service")
    );
    assert_eq!(b.general.data_for_type(uti::RTF).unwrap(), None);
    assert!(calls.borrow().is_empty());
    // Still listed: the type was declared.
    assert!(b.general.types().unwrap().contains(&uti::RTF.to_string()));
}

#[test]
fn a_stale_writer_is_refused() {
    let w = World::new();
    let a = w.spawn(1);
    let b = w.spawn(2);
    // Same process, two handles: the older change count is stale.
    let mut a2 = w.board(1, GENERAL);
    a2.clear_contents().unwrap();
    a.borrow_mut().general.clear_contents().unwrap();
    assert_eq!(a2.set_string(uti::STRING, "old"), Err(Error::Stale));
    // Another process took over: not the owner.
    b.borrow_mut().general.clear_contents().unwrap();
    b.borrow_mut()
        .general
        .set_string(uti::STRING, "B's")
        .unwrap();
    assert_eq!(
        a.borrow_mut().general.set_string(uti::STRING, "A's"),
        Err(Error::Status(tirol_pasteboard::service::PB_NOT_OWNER))
    );
    assert_eq!(
        a.borrow_mut()
            .general
            .string_for_type(uti::STRING)
            .unwrap()
            .as_deref(),
        Some("B's")
    );
}

#[test]
fn malformed_types_are_rejected_before_the_wire() {
    let w = World::new();
    let mut p = w.board(1, GENERAL);
    p.clear_contents().unwrap();
    assert_eq!(
        p.set_string("/1/public.png", "x"),
        Err(Error::Invalid("type"))
    );
    assert_eq!(p.set_string("", "x"), Err(Error::Invalid("type")));
    assert_eq!(
        p.set_string(uti::LEGACY_FILENAMES, "x"),
        Err(Error::Invalid("type"))
    );
    assert_eq!(p.write_objects(vec![]), Err(Error::Invalid("item count")));
    assert!(p.types().unwrap().is_empty());
}

#[test]
fn unimplemented_entry_points_trap_as_t0_unsupported() {
    let w = World::new();
    let mut p = w.board(7, GENERAL);
    assert_eq!(
        p.prepare_for_new_contents(true),
        Err(Error::Unsupported("pb_current_host_only"))
    );
    assert_eq!(
        p.detect_patterns(),
        Err(Error::Unsupported("pb_detect_patterns"))
    );
    assert_eq!(
        p.release_globally(),
        Err(Error::Unsupported("pb_release_globally"))
    );
    assert_eq!(
        p.read_objects(&[ReadClass::AttributedString], &ReadOptions::default()),
        Err(Error::Unsupported("pb_read_attributed_string"))
    );
    assert_eq!(
        w.log.lines(),
        vec![
            "T0 UNSUPPORTED 7 pb_current_host_only",
            "T0 UNSUPPORTED 7 pb_detect_patterns",
            "T0 UNSUPPORTED 7 pb_release_globally",
            "T0 UNSUPPORTED 7 pb_read_attributed_string",
        ]
    );
    // The supported form of the same call does not trap.
    assert!(p.prepare_for_new_contents(false).is_ok());
    assert_eq!(w.log.lines().len(), 4);
}

#[test]
fn file_urls_and_plists_round_trip() {
    for p in ["/a", "/tmp/x y/ü&<>.txt", "/100%/#?"] {
        let u = file_url(p).unwrap();
        assert!(u.starts_with("file:///"));
        assert_eq!(file_path(&u).as_deref(), Some(p));
    }
    assert_eq!(file_url("relative"), None);
    assert_eq!(file_path("file://localhost/a%20b").as_deref(), Some("/a b"));
    for bad in [
        "http://x/a",
        "file://host/a",
        "file:///%zz",
        "file:///%2",
        "file:///%+1",
    ] {
        assert_eq!(file_path(bad), None, "{bad}");
    }
    let v = vec!["/a & b".to_string(), "<x>".to_string()];
    let b = tirol_pasteboard::plist::write_strings(&v);
    assert_eq!(tirol_pasteboard::plist::read_strings(&b).unwrap(), v);
    assert_eq!(
        tirol_pasteboard::plist::read_strings(b"<array><integer>1</integer></array>"),
        None
    );
}

#[test]
fn file_urls_only_rejects_a_non_file_url_even_under_the_file_url_type() {
    let w = World::new();
    let mut a = w.board(1, GENERAL);
    let mut b = w.board(2, GENERAL);
    a.clear_contents().unwrap();
    let mut web = Item::new();
    web.set_string(uti::URL, "https://example.com/a");
    let mut odd = Item::new();
    odd.set_string(uti::FILE_URL, "https://example.com/b");
    a.write_objects(vec![web, odd]).unwrap();
    let only = ReadOptions {
        file_urls_only: true,
        contents_conform_to: &[],
    };
    assert!(b.read_objects(&[ReadClass::Url], &only).unwrap().is_empty());
    assert_eq!(
        b.read_objects(&[ReadClass::Url], &ReadOptions::default())
            .unwrap(),
        vec![
            ReadObject::Url("https://example.com/a".into()),
            ReadObject::Url("https://example.com/b".into())
        ]
    );
}

/// A service that hands the owner a promise request for an older change.
struct StaleSvc {
    fulfilled: Rc<RefCell<Vec<Vec<u8>>>>,
    queued: bool,
}
impl tirol_pasteboard::service::Pboard for StaleSvc {
    fn clear(&mut self, _: &[u8], _: bool) -> Result<(u32, u64), i32> {
        Ok((0, 5))
    }
    fn write(&mut self, _: &[u8], _: u64, _: &[u8], _: &[u8]) -> Result<u32, i32> {
        Ok(0)
    }
    fn promise(&mut self, _: &[u8], _: u64, _: &[u8]) -> Result<u32, i32> {
        Ok(0)
    }
    fn fulfill(&mut self, _: &tirol_pasteboard::service::Provide, d: &[u8]) -> Result<u32, i32> {
        self.fulfilled.borrow_mut().push(d.to_vec());
        Ok(tirol_pasteboard::service::PB_STALE)
    }
    fn types(&mut self, _: &[u8]) -> Result<(u64, Vec<Vec<u8>>), i32> {
        Ok((5, vec![]))
    }
    fn read(&mut self, _: &[u8], _: &[u8]) -> Result<Result<Vec<u8>, u32>, i32> {
        Ok(Err(1))
    }
    fn change_count(&mut self, _: &[u8]) -> Result<u64, i32> {
        Ok(5)
    }
    fn take(&mut self) -> Option<tirol_pasteboard::service::Provide> {
        (!std::mem::replace(&mut self.queued, true)).then(|| tirol_pasteboard::service::Provide {
            change: 4,
            board: GENERAL.as_bytes().to_vec(),
            ty: uti::STRING.as_bytes().to_vec(),
        })
    }
}

#[test]
fn a_promise_request_for_an_older_change_is_not_given_to_the_provider() {
    let fulfilled = Rc::new(RefCell::new(Vec::new()));
    let calls = Rc::new(RefCell::new(Vec::new()));
    let w = World::new();
    let mut p = tirol_pasteboard::Pasteboard::general(
        StaleSvc {
            fulfilled: fulfilled.clone(),
            queued: false,
        },
        w.host(1),
    );
    p.declare_types(
        &[uti::STRING],
        Some(Box::new(Lazy {
            calls: calls.clone(),
            finished: Rc::default(),
        })),
    )
    .unwrap();
    assert_eq!(p.service_promises().unwrap(), 1);
    assert!(calls.borrow().is_empty());
    assert_eq!(*fulfilled.borrow(), vec![Vec::<u8>::new()]);
}

#[test]
fn every_other_unsupported_entry_point_traps() {
    let w = World::new();
    let mut p = w.board(8, GENERAL);
    assert!(p.add_types().is_err());
    assert!(p.set_property_list().is_err());
    assert!(p.can_read_object().is_err());
    assert!(tirol_pasteboard::Pasteboard::with_unique_name(w.conn(8), w.host(8)).is_err());
    let mut r = tirol_pasteboard::drag::Router::new();
    let mut h = w.host(8);
    assert!(r.source_moved(&mut h).is_err());
    assert!(r.dragging_source(&mut h).is_err());
    assert!(r.enumerate_items(&mut h).is_err());
    assert_eq!(
        w.log.lines(),
        [
            "pb_add_types",
            "pb_set_property_list",
            "pb_can_read_object",
            "pb_unique_name",
            "drag_moved_to_point",
            "drag_source",
            "drag_enumerate_items"
        ]
        .map(|x| format!("T0 UNSUPPORTED 8 {x}"))
    );
}
