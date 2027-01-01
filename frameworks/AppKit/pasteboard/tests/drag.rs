//! Drag and drop of text, an image, a file and a promised file from one process
//! to another, routed as bytes. Negative controls: refused drops, operations
//! outside the source mask, a destination that quits, unknown messages.

mod common;

use std::cell::RefCell;
use std::rc::Rc;

use common::*;
use tirol_pasteboard::drag::{
    self, Context, DragInfo, DraggingDestination, DraggingSource, Msg, Operation, Router,
    MOD_COMMAND, MOD_CONTROL, MOD_OPTION,
};
use tirol_pasteboard::pasteboard::{file_path, file_url, DRAG};
use tirol_pasteboard::promise::{FilePromiseProvider, PromiseWriter};
use tirol_pasteboard::{promise, uti, Error, Item, ReadClass, ReadObject, ReadOptions};

type Log = Rc<RefCell<Vec<String>>>;

struct Dest {
    pb: Pb,
    answer: Operation,
    prepare: bool,
    log: Log,
    got: Rc<RefCell<Vec<ReadObject>>>,
    promise_dir: Option<String>,
}
impl DraggingDestination for Dest {
    fn entered(&mut self, i: &DragInfo) -> Operation {
        self.log.borrow_mut().push(format!(
            "entered w{} seq{} mask{}",
            i.window, i.sequence, i.mask
        ));
        self.answer
    }
    fn updated(&mut self, i: &DragInfo) -> Operation {
        self.log
            .borrow_mut()
            .push(format!("updated w{} mask{}", i.window, i.mask));
        self.answer
    }
    fn exited(&mut self, i: &DragInfo) {
        self.log.borrow_mut().push(format!("exited w{}", i.window));
    }
    fn prepare(&mut self, _: &DragInfo) -> bool {
        self.log.borrow_mut().push("prepare".into());
        self.prepare
    }
    fn perform(&mut self, i: &DragInfo) -> bool {
        self.log.borrow_mut().push(format!("perform {}", i.board));
        assert_eq!(i.board, self.pb.name());
        if let Some(dir) = self.promise_dir.clone() {
            return match promise::receive_promised_file(&mut self.pb, 0, &dir) {
                Ok(Some(p)) => {
                    self.got
                        .borrow_mut()
                        .push(ReadObject::Url(file_url(&p).unwrap()));
                    true
                }
                _ => false,
            };
        }
        let objs = self
            .pb
            .read_objects(
                &[ReadClass::Url, ReadClass::Image, ReadClass::String],
                &ReadOptions::default(),
            )
            .unwrap();
        let ok = !objs.is_empty();
        self.got.borrow_mut().extend(objs);
        ok
    }
    fn conclude(&mut self, _: &DragInfo) {
        self.log.borrow_mut().push("conclude".into());
    }
}

struct Src {
    outside: Operation,
    within: Operation,
    log: Log,
}
impl DraggingSource for Src {
    fn operation_mask(&mut self, c: Context) -> Operation {
        self.log.borrow_mut().push(format!("mask {c:?}"));
        match c {
            Context::OutsideApplication => self.outside,
            Context::WithinApplication => self.within,
        }
    }
    fn ended(&mut self, x: i32, y: i32, op: Operation) {
        self.log.borrow_mut().push(format!("ended {x},{y} op{op}"));
    }
}

struct Setup {
    w: Rc<World>,
    router: Router,
    src_log: Log,
    dst_log: Log,
    got: Rc<RefCell<Vec<ReadObject>>>,
}

/// App 1 (window 10 at 0..100) drags to app 2 (window 20 at 200..300).
fn setup(answer: Operation, outside: Operation, items: Vec<Item>) -> Setup {
    setup_with(answer, outside, items, |_| {})
}

fn setup_with(
    answer: Operation,
    outside: Operation,
    items: Vec<Item>,
    tweak: impl FnOnce(&mut Dest),
) -> Setup {
    let w = World::new();
    let a = w.spawn(1);
    let b = w.spawn(2);
    w.window(1, 10, (0, 0, 100, 100));
    w.window(2, 20, (200, 0, 300, 100));
    let dst_log = Log::default();
    let got = Rc::new(RefCell::new(Vec::new()));
    let mut d = Dest {
        pb: w.board(2, DRAG),
        answer,
        prepare: true,
        log: dst_log.clone(),
        got: got.clone(),
        promise_dir: None,
    };
    tweak(&mut d);
    b.borrow_mut().drag.register_destination(20, Box::new(d));
    let mut router = Router::new();
    let session = router.begin(1, DRAG).unwrap();
    let src_log = Log::default();
    {
        let mut a = a.borrow_mut();
        let tirol_a = &mut *a;
        tirol_a
            .drag
            .begin(
                &mut tirol_a.drag_board,
                session,
                items,
                Box::new(Src {
                    outside,
                    within: drag::MOVE,
                    log: src_log.clone(),
                }),
            )
            .unwrap();
    }
    Setup {
        w,
        router,
        src_log,
        dst_log,
        got,
    }
}

impl Setup {
    fn go(&mut self, path: &[(i32, u64)], drop_x: i32, mods: u64) -> (Vec<Operation>, Operation) {
        let mut seen = Vec::new();
        for (x, m) in path {
            let mut ep = self.w.endpoint();
            seen.push(self.router.moved(&mut ep, &*self.w, *x, 50, *m));
        }
        let mut ep = self.w.endpoint();
        let fin = self.router.dropped(&mut ep, &*self.w, drop_x, 50, mods);
        (seen, fin)
    }
    fn src(&self) -> Vec<String> {
        self.src_log.borrow().clone()
    }
    fn dst(&self) -> Vec<String> {
        self.dst_log.borrow().clone()
    }
}

fn text_item(s: &str) -> Vec<Item> {
    let mut it = Item::new();
    it.set_string(uti::STRING, s);
    vec![it]
}

#[test]
fn text_drags_from_one_process_to_another() {
    let mut s = setup(COPY, COPY | MOVE, text_item("dragged words"));
    let (seen, fin) = s.go(&[(50, 0), (250, 0), (260, 0)], 260, 0);
    assert_eq!(seen, vec![NONE, COPY, COPY]);
    assert_eq!(fin, COPY);
    assert_eq!(
        *s.got.borrow(),
        vec![ReadObject::String("dragged words".into())]
    );
    assert_eq!(
        s.dst(),
        vec![
            "entered w20 seq1 mask17",
            "updated w20 mask17",
            "updated w20 mask17",
            "prepare",
            format!("perform {DRAG}").as_str(),
            "conclude"
        ]
    );
    // Within app 1 the source mask for that context was asked; then outside.
    assert_eq!(
        s.src(),
        vec![
            "mask WithinApplication",
            "mask OutsideApplication",
            "ended 260,50 op1"
        ]
    );
}

#[test]
fn image_drags_with_option_held_as_a_copy() {
    let png = png_1x1();
    let mut it = Item::new();
    it.set_data(uti::PNG, &png);
    let mut s = setup(COPY, COPY | MOVE | GENERIC, vec![it]);
    let (seen, fin) = s.go(&[(250, MOD_OPTION)], 250, MOD_OPTION);
    assert_eq!(seen, vec![COPY]);
    assert_eq!(fin, COPY);
    assert_eq!(
        *s.got.borrow(),
        vec![ReadObject::Image {
            uti: uti::PNG.into(),
            data: png
        }]
    );
    assert!(s.dst()[0].ends_with("mask1"), "{:?}", s.dst());
}

#[test]
fn file_drags_as_a_move() {
    let dir = scratch("drag-file");
    let path = format!("{dir}/moved.png");
    std::fs::write(&path, png_1x1()).unwrap();
    let mut it = Item::new();
    it.set_string(uti::FILE_URL, &file_url(&path).unwrap());
    let mut s = setup(MOVE, COPY | MOVE, vec![it]);
    let (_, fin) = s.go(&[(250, 0)], 250, 0);
    assert_eq!(fin, MOVE);
    let got = s.got.borrow().clone();
    let [ReadObject::Url(u)] = &got[..] else {
        panic!("{got:?}")
    };
    assert_eq!(file_path(u).unwrap(), path);
    assert_eq!(std::fs::read(file_path(u).unwrap()).unwrap(), png_1x1());
    assert_eq!(s.src().last().unwrap(), "ended 250,50 op16");
}

struct Writer {
    body: &'static [u8],
    wrote: Rc<RefCell<Vec<String>>>,
}
impl PromiseWriter for Writer {
    fn file_name(&mut self, file_type: &str) -> String {
        assert_eq!(file_type, uti::PNG);
        "promised.png".into()
    }
    fn write(&mut self, path: &str) -> bool {
        self.wrote.borrow_mut().push(path.to_string());
        std::fs::write(path, self.body).is_ok()
    }
}

#[test]
fn promised_file_is_written_into_the_receivers_directory() {
    let dir = scratch("drag-promise");
    let wrote = Rc::new(RefCell::new(Vec::new()));
    let item = FilePromiseProvider::item(
        uti::PNG,
        Box::new(Writer {
            body: b"written by the source on demand",
            wrote: wrote.clone(),
        }),
    );
    let d2 = dir.clone();
    let mut s = setup_with(COPY, COPY, vec![item], move |d| d.promise_dir = Some(d2));
    // Before the drop nothing is written.
    let (_, _) = (s.router.live(), ());
    assert!(wrote.borrow().is_empty());
    let (_, fin) = s.go(&[(250, 0)], 250, 0);
    assert_eq!(fin, COPY);
    let want = format!("{dir}/promised.png");
    assert_eq!(*wrote.borrow(), vec![want.clone()]);
    assert_eq!(
        std::fs::read(&want).unwrap(),
        b"written by the source on demand"
    );
    assert_eq!(
        *s.got.borrow(),
        vec![ReadObject::Url(file_url(&want).unwrap())]
    );
}

#[test]
fn promised_file_without_paste_location_support_traps() {
    let dir = scratch("drag-promise-unsupported");
    let item = FilePromiseProvider::item(
        uti::PNG,
        Box::new(Writer {
            body: b"x",
            wrote: Rc::default(),
        }),
    );
    let w = World::new();
    w.server.borrow_mut().paste_location = false;
    let a = w.spawn(1);
    {
        let mut a = a.borrow_mut();
        a.drag_board.clear_contents().unwrap();
        a.drag_board.write_objects(vec![item]).unwrap();
    }
    let mut b = w.board(2, DRAG);
    assert_eq!(
        promise::promised_file_type(&mut b, 0).unwrap().as_deref(),
        Some(uti::PNG)
    );
    assert_eq!(
        promise::receive_promised_file(&mut b, 0, &dir),
        Err(Error::Unsupported("pb_paste_location"))
    );
    assert_eq!(w.log.lines(), vec!["T0 UNSUPPORTED 2 pb_paste_location"]);
    // Nothing promised on item 1: nil, no trap.
    assert_eq!(promise::receive_promised_file(&mut b, 1, &dir), Ok(None));
}

#[test]
fn refused_drop_slides_back_without_perform() {
    let mut s = setup(NONE, COPY | MOVE, text_item("nope"));
    let (seen, fin) = s.go(&[(250, 0)], 250, 0);
    assert_eq!(seen, vec![NONE]);
    assert_eq!(fin, NONE);
    assert!(s.got.borrow().is_empty());
    // The drop point is delivered as a last update before the exit.
    assert_eq!(
        s.dst(),
        vec![
            "entered w20 seq1 mask17",
            "updated w20 mask17",
            "exited w20"
        ]
    );
    assert_eq!(s.src().last().unwrap(), "ended 250,50 op0");
}

#[test]
fn answer_outside_the_source_mask_is_none() {
    // Destination wants a link; the source allows copy only.
    let mut s = setup(LINK, COPY, text_item("x"));
    let (seen, fin) = s.go(&[(250, 0)], 250, 0);
    assert_eq!((seen, fin), (vec![NONE], NONE));
    assert!(s.got.borrow().is_empty());
    // Command asks for generic, which the source does not allow.
    let mut s = setup(GENERIC, COPY | MOVE, text_item("x"));
    let (seen, fin) = s.go(&[(250, MOD_COMMAND)], 250, MOD_COMMAND);
    assert_eq!((seen, fin), (vec![NONE], NONE));
    assert!(s.dst()[0].ends_with("mask0"), "{:?}", s.dst());
    // Two operations at once is not an answer.
    let mut s = setup(COPY | MOVE, COPY | MOVE, text_item("x"));
    assert_eq!(s.go(&[(250, 0)], 250, 0).1, NONE);
}

#[test]
fn prepare_refused_ends_with_none() {
    let mut s = setup_with(COPY, COPY, text_item("x"), |d| d.prepare = false);
    let (_, fin) = s.go(&[(250, 0)], 250, 0);
    assert_eq!(fin, NONE);
    assert!(s.got.borrow().is_empty());
    assert!(!s.dst().contains(&"conclude".to_string()));
    assert_eq!(s.src().last().unwrap(), "ended 250,50 op0");
}

#[test]
fn drop_on_the_desktop_or_a_quit_destination_is_none() {
    let mut s = setup(COPY, COPY, text_item("x"));
    let (_, fin) = s.go(&[(250, 0), (500, 0)], 500, 0);
    assert_eq!(fin, NONE);
    assert_eq!(s.dst().last().unwrap(), "exited w20");

    let mut s = setup(COPY, COPY, text_item("x"));
    let mut ep = s.w.endpoint();
    assert_eq!(s.router.moved(&mut ep, &*s.w, 250, 50, 0), COPY);
    s.w.kill(2);
    // The window went with the process; the drop lands nowhere.
    let (_, fin) = s.go(&[], 250, 0);
    assert_eq!(fin, NONE);
    assert!(s.got.borrow().is_empty());
    assert_eq!(s.src().last().unwrap(), "ended 250,50 op0");
}

#[test]
fn moving_between_windows_exits_the_first_and_cancel_ends_with_none() {
    let mut s = setup(COPY, COPY, text_item("x"));
    let b2 = s.w.spawn(3);
    s.w.window(3, 30, (100, 0, 200, 100));
    b2.borrow_mut().drag.register_destination(
        30,
        Box::new(Dest {
            pb: s.w.board(3, DRAG),
            answer: COPY,
            prepare: true,
            log: s.dst_log.clone(),
            got: s.got.clone(),
            promise_dir: None,
        }),
    );
    let mut ep = s.w.endpoint();
    s.router.moved(&mut ep, &*s.w, 150, 50, 0);
    s.router.moved(&mut ep, &*s.w, 250, 50, 0);
    s.router.cancel(&mut ep, 250, 50);
    assert_eq!(
        s.dst(),
        vec![
            "entered w30 seq1 mask1",
            "exited w30",
            "entered w20 seq1 mask1",
            "exited w20"
        ]
    );
    assert_eq!(s.src().last().unwrap(), "ended 250,50 op0");
    assert!(s.got.borrow().is_empty());
    assert_eq!(s.router.live(), None);
}

#[test]
fn reading_an_unprovided_type_from_the_drag_pasteboard_is_nil() {
    let s = setup(COPY, COPY, text_item("only text"));
    let mut b = s.w.board(2, DRAG);
    assert_eq!(b.data_for_type(uti::PNG).unwrap(), None);
    assert_eq!(b.data_for_type(uti::FILE_URL).unwrap(), None);
    assert_eq!(
        b.string_for_type(uti::STRING).unwrap().as_deref(),
        Some("only text")
    );
}

#[test]
fn modifiers_narrow_the_mask() {
    let all = drag::EVERY;
    assert_eq!(drag::restrict(all, 0), all);
    assert_eq!(drag::restrict(all, MOD_OPTION), COPY);
    assert_eq!(drag::restrict(all, MOD_COMMAND), GENERIC);
    assert_eq!(drag::restrict(all, MOD_CONTROL), LINK);
    assert_eq!(drag::restrict(all, MOD_OPTION | MOD_COMMAND), LINK);
    assert_eq!(drag::restrict(MOVE, MOD_OPTION), NONE);
}

#[test]
fn unknown_and_malformed_messages() {
    let w = World::new();
    let a = w.spawn(4);
    let mut a = a.borrow_mut();
    let app = &mut *a;
    let mut bad = Msg::Ended {
        session: 1,
        x: 0,
        y: 0,
        op: 0,
    }
    .encode();
    bad[1] = 99;
    assert_eq!(app.drag.handle(&mut app.host, &bad), None);
    assert_eq!(w.log.lines(), vec!["T0 UNSUPPORTED 4 drag_msg_99"]);
    for m in [&[][..], &[1, 1, 0, 0][..], &[0, 1, 0, 0, 1, 0, 0, 0][..]] {
        assert_eq!(app.drag.handle(&mut app.host, m), None);
    }
    // Trailing bytes are malformed too.
    let mut long = Msg::SourceMask {
        session: 1,
        context: Context::WithinApplication,
    }
    .encode();
    assert!(Msg::decode(&long).is_ok());
    long.push(0);
    assert_eq!(Msg::decode(&long), Err(0xff));
    assert_eq!(w.log.lines().len(), 1);
    // Round trip of every kind.
    let i = DragInfo {
        session: 9,
        sequence: 9,
        window: 3,
        x: -5,
        y: 7,
        mask: 17,
        board: DRAG.into(),
    };
    for m in [
        Msg::Entered(i.clone()),
        Msg::Updated(i.clone()),
        Msg::Exited(i.clone()),
        Msg::Perform(i),
        Msg::Ended {
            session: 2,
            x: -1,
            y: 1,
            op: 16,
        },
    ] {
        assert_eq!(Msg::decode(&m.encode()), Ok(m));
    }
    let mut r = Router::new();
    assert_eq!(
        r.spring_load(&mut app.host),
        Err(Error::Unsupported("drag_spring_loading"))
    );
    assert_eq!(
        r.set_formation(&mut app.host),
        Err(Error::Unsupported("drag_formation"))
    );
    assert_eq!(r.begin(1, ""), Err(Error::Invalid("board")));
}

#[test]
fn a_perform_that_fails_ends_with_none_and_no_conclude() {
    // The destination reads strings, URLs and images; RTF alone gives it nothing.
    let mut it = Item::new();
    it.set_string(uti::RTF, "{\\rtf1 x}");
    let mut s = setup(COPY, COPY, vec![it]);
    let (seen, fin) = s.go(&[(250, 0)], 250, 0);
    assert_eq!((seen, fin), (vec![COPY], NONE));
    assert!(s.dst().iter().any(|l| l.starts_with("perform")));
    assert!(!s.dst().contains(&"conclude".to_string()));
    assert_eq!(s.src().last().unwrap(), "ended 250,50 op0");
}

/// A hostile source that answers a file promise with a path it chose.
struct Escape;
impl tirol_pasteboard::Provider for Escape {
    fn provide(&mut self, _: &tirol_pasteboard::Request) -> Option<Vec<u8>> {
        Some(b"file:///etc/passwd".to_vec())
    }
}

#[test]
fn a_promised_file_outside_the_destination_is_refused() {
    let dir = scratch("drag-promise-escape");
    let w = World::new();
    let a = w.spawn(1);
    {
        let mut a = a.borrow_mut();
        let mut it = Item::new();
        it.set_string(uti::PROMISED_FILE_CONTENT_TYPE, uti::PNG);
        it.set_provider(Box::new(Escape), &[uti::PROMISED_FILE_URL]);
        a.drag_board.clear_contents().unwrap();
        a.drag_board.write_objects(vec![it]).unwrap();
    }
    let mut b = w.board(2, DRAG);
    assert_eq!(
        promise::receive_promised_file(&mut b, 0, &dir),
        Err(Error::Invalid("promised file outside destination"))
    );
}
