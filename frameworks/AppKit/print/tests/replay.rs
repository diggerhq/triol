//! U17 host replay. Stub host: U08 panels and file access, no printers.
use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;
use u17::profile::{self, Profile};
use u17::*;

#[derive(Default)]
struct World {
    files: BTreeMap<String, Vec<u8>>,
    panels: VecDeque<Option<String>>,
    print_panels: VecDeque<PanelReply>,
    printers: Vec<String>,
    writes: usize,
}
#[derive(Clone, Default)]
struct Stub(Rc<RefCell<World>>);
impl Host for Stub {
    fn printers(&self) -> Vec<String> {
        self.0.borrow().printers.clone()
    }
    fn print_panel(&mut self, _info: &NSPrintInfo) -> PanelReply {
        self.0
            .borrow_mut()
            .print_panels
            .pop_front()
            .expect("unexpected print panel")
    }
    fn save_panel(&mut self, _name: &str) -> Option<String> {
        self.0.borrow_mut().panels.pop_front().expect("unexpected save panel")
    }
    fn read_file(&mut self, path: &str, limit: usize) -> Result<Vec<u8>, IoError> {
        let w = self.0.borrow();
        let d = w.files.get(path).ok_or(IoError::Missing)?;
        if d.len() > limit {
            return Err(IoError::Limit);
        }
        Ok(d.clone())
    }
    fn write_file(&mut self, path: &str, bytes: &[u8]) -> Result<(), IoError> {
        if path.starts_with("/locked/") {
            return Err(IoError::Denied);
        }
        let mut w = self.0.borrow_mut();
        w.writes += 1;
        w.files.insert(path.to_string(), bytes.to_vec());
        Ok(())
    }
    fn unsupported(&mut self, what: &'static str) -> ! {
        panic!("T0 UNSUPPORTED 1 {}", what)
    }
}
impl Stub {
    fn file(&self, p: &str) -> Option<Vec<u8>> {
        self.0.borrow().files.get(p).cloned()
    }
}

fn trap(f: impl FnOnce()) -> String {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let r = catch_unwind(AssertUnwindSafe(f));
    std::panic::set_hook(prev);
    match r {
        Err(e) => e
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
            .unwrap_or_default(),
        Ok(()) => "no trap".into(),
    }
}

fn artifact(name: &str, bytes: &[u8]) {
    if let Ok(dir) = std::env::var("U17_OUT") {
        std::fs::write(format!("{}/{}", dir, name), bytes).unwrap();
    }
}

// ---------------------------------------------------------------- views

/// An original "receipt": unflipped, 468 x 1200, taller than one Letter page.
struct Receipt;
impl View for Receipt {
    fn bounds(&self) -> Rect {
        Rect::new(0.0, 0.0, 468.0, 1200.0)
    }
    fn draw(&self, _dirty: Rect, c: &mut Ctx) {
        c.set_fill(0.9, 0.9, 0.95);
        c.fill_rect(Rect::new(0.0, 1150.0, 468.0, 50.0));
        c.set_fill(0.0, 0.0, 0.0);
        c.show_text("Helvetica-Bold", 18.0, 12.0, 1168.0, "Tirol Receipt (U17)");
        c.set_line_width(0.5);
        for i in 0..50 {
            let y = 1120.0 - 22.0 * i as f64;
            c.show_text("Courier", 11.0, 12.0, y, &format!("Item {:02}  widget", i + 1));
            c.show_text("Courier", 11.0, 400.0, y, &format!("€{}.50", i + 1));
            c.move_to(12.0, y - 6.0);
            c.line_to(456.0, y - 6.0);
            c.stroke_path();
        }
        c.stroke_rect(Rect::new(0.5, 0.5, 467.0, 1199.0));
    }
}

/// Flipped, smaller than a page: drawn once, centred, glyphs upright.
struct Note;
impl View for Note {
    fn bounds(&self) -> Rect {
        Rect::new(0.0, 0.0, 300.0, 200.0)
    }
    fn is_flipped(&self) -> bool {
        true
    }
    fn draw(&self, _dirty: Rect, c: &mut Ctx) {
        assert!(c.flipped());
        c.show_text("Times-Roman", 14.0, 20.0, 40.0, "Top line");
        c.show_text("Times-Roman", 14.0, 20.0, 180.0, "Bottom line");
    }
}

/// Paginates itself: three 400 x 300 pages.
struct Book;
impl View for Book {
    fn bounds(&self) -> Rect {
        Rect::new(0.0, 0.0, 400.0, 900.0)
    }
    fn knows_page_range(&self) -> Option<(usize, usize)> {
        Some((1, 3))
    }
    fn rect_for_page(&self, n: usize) -> Rect {
        Rect::new(0.0, 900.0 - 300.0 * n as f64, 400.0, 300.0)
    }
    fn draw(&self, dirty: Rect, c: &mut Ctx) {
        let n = ((900.0 - dirty.y) / 300.0).round() as usize;
        c.show_text("Helvetica", 12.0, 10.0, dirty.y + 280.0, &format!("Chapter {}", n));
    }
}

struct Wide;
impl View for Wide {
    fn bounds(&self) -> Rect {
        Rect::new(0.0, 0.0, 936.0, 100.0)
    }
    fn draw(&self, _dirty: Rect, c: &mut Ctx) {
        c.show_text("Helvetica", 10.0, 0.0, 50.0, "left");
        c.show_text("Helvetica", 10.0, 900.0, 50.0, "right");
    }
}

struct Drawing(&'static str, &'static str);
impl View for Drawing {
    fn bounds(&self) -> Rect {
        Rect::new(0.0, 0.0, 100.0, 100.0)
    }
    fn draw(&self, _dirty: Rect, c: &mut Ctx) {
        c.show_text(self.0, 12.0, 10.0, 10.0, self.1);
    }
}

fn save_info(path: &str) -> NSPrintInfo {
    NSPrintInfo {
        disposition: Disposition::Save(Some(path.into())),
        job_title: "Receipt".into(),
        ..NSPrintInfo::default()
    }
}

fn print_receipt(host: &mut Stub) -> Vec<u8> {
    let mut op = NSPrintOperation::with_view(&Receipt, save_info("/out/receipt.pdf"));
    op.shows_print_panel = false;
    assert!(op.run(host), "{:?}", op.error);
    assert_eq!(op.pages_written, 2);
    host.file("/out/receipt.pdf").unwrap()
}

// ---------------------------------------------------------------- printing

#[test]
fn receipt_prints_to_pdf_matching_reference_profile() {
    let mut host = Stub::default();
    let pdf = print_receipt(&mut host);
    artifact("receipt.pdf", &pdf);
    // Deterministic bytes: printing twice gives the same file.
    assert_eq!(print_receipt(&mut host), pdf);
    let got = profile::extract(&pdf).unwrap();
    artifact("receipt.profile", got.to_text().as_bytes());
    let reference = Profile::parse(include_str!("receipt.profile")).unwrap();
    assert_eq!(profile::grade(&reference, &got), Vec::<String>::new());
    // Letter, 2 pages, 72/90 margins: the top of the view is on page 1.
    assert_eq!(got.pages[0].media, [0.0, 0.0, 612.0, 792.0]);
    assert_eq!(got.pages[0].text[0].s, "Tirol Receipt (U17)");
    assert_eq!(
        (got.pages[0].text[0].x, got.pages[0].text[0].y),
        (84.0, 90.0 + 612.0 - 32.0)
    );
    assert_eq!(got.pages[1].text.last().unwrap().s, "€50.50");
}

#[test]
fn print_panel_save_as_pdf_and_cancel() {
    let mut host = Stub::default();
    host.0
        .borrow_mut()
        .print_panels
        .extend([PanelReply::SavePdf("/out/p.pdf".into()), PanelReply::Cancel]);
    let mut op = NSPrintOperation::with_view(&Receipt, NSPrintInfo::default());
    assert!(op.run(&mut host));
    assert_eq!(
        profile::extract(&host.file("/out/p.pdf").unwrap()).unwrap().pages.len(),
        2
    );
    let mut op = NSPrintOperation::with_view(&Receipt, NSPrintInfo::default());
    let mut called = None;
    op.run_modal(&mut host, &mut |ok| called = Some(ok));
    assert_eq!((called, op.error), (Some(false), Some(PrintError::Cancelled)));
    assert_eq!(host.0.borrow().writes, 1);
}

#[test]
fn spool_without_printers_is_refused_not_faked() {
    let mut host = Stub::default();
    let mut op = NSPrintOperation::with_view(&Receipt, NSPrintInfo::default());
    op.shows_print_panel = false;
    assert!(!op.run(&mut host));
    assert_eq!(op.error, Some(PrintError::NoPrinter));
    assert_eq!(op.pages_written, 0);
    assert_eq!(host.0.borrow().writes, 0);
    let info = NSPrintInfo {
        disposition: Disposition::Cancel,
        ..NSPrintInfo::default()
    };
    let mut op = NSPrintOperation::with_view(&Receipt, info);
    assert!(!op.run(&mut host));
    assert_eq!(op.error, Some(PrintError::Cancelled));
    let mut op = NSPrintOperation::with_view(&Receipt, save_info("/locked/x.pdf"));
    op.shows_print_panel = false;
    assert!(!op.run(&mut host));
    assert_eq!(op.error, Some(PrintError::Io(IoError::Denied)));
}

#[test]
fn pdf_operation_inside_rect_and_view_pdf_data() {
    let mut host = Stub::default();
    let mut op = NSPrintOperation::pdf(
        &Receipt,
        Rect::new(0.0, 1100.0, 468.0, 100.0),
        "/out/r.pdf",
        NSPrintInfo::default(),
    );
    assert!(op.run(&mut host));
    let p = profile::extract(&host.file("/out/r.pdf").unwrap()).unwrap();
    assert_eq!(p.pages.len(), 1);
    assert_eq!(p.pages[0].text[0].s, "Tirol Receipt (U17)");
    let data = data_with_pdf_inside_rect(&mut host, &Note, Rect::new(0.0, 0.0, 300.0, 200.0)).unwrap();
    artifact("note.pdf", &data);
    let p = profile::extract(&data).unwrap();
    assert_eq!(p.pages[0].media, [0.0, 0.0, 300.0, 200.0]);
    // Flipped: y = 40 from the top is 160 from the PDF bottom.
    assert_eq!((p.pages[0].text[0].x, p.pages[0].text[0].y), (20.0, 160.0));
    assert_eq!(
        data_with_pdf_inside_rect(&mut host, &Note, Rect::new(0.0, 0.0, f64::NAN, 1.0)),
        Err(PrintError::BadGeometry)
    );
}

#[test]
fn flipped_view_is_centred_and_upright() {
    let mut host = Stub::default();
    let mut op = NSPrintOperation::with_view(&Note, save_info("/out/n.pdf"));
    op.shows_print_panel = false;
    assert!(op.run(&mut host));
    let pdf = host.file("/out/n.pdf").unwrap();
    let p = profile::extract(&pdf).unwrap();
    // Centred in the 468 x 612 imageable area at (72, 90).
    let (x0, top) = (72.0 + 84.0, 90.0 + 206.0 + 200.0);
    assert_eq!((p.pages[0].text[0].x, p.pages[0].text[0].y), (x0 + 20.0, top - 40.0));
    assert!(p.pages[0].text[0].y > p.pages[0].text[1].y);
    // Upright glyphs in a flipped view: the text matrix flips back.
    assert!(String::from_utf8_lossy(&pdf).contains("1 0 0 -1 20 40 Tm"));
}

#[test]
fn self_paginating_view_and_fit_pagination() {
    let mut host = Stub::default();
    let mut op = NSPrintOperation::with_view(&Book, save_info("/out/b.pdf"));
    op.shows_print_panel = false;
    assert!(op.run(&mut host));
    let p = profile::extract(&host.file("/out/b.pdf").unwrap()).unwrap();
    let titles: Vec<&str> = p.pages.iter().map(|pg| pg.text[0].s.as_str()).collect();
    assert_eq!(titles, ["Chapter 1", "Chapter 2", "Chapter 3"]);

    let wide = |h: Pagination| {
        let info = NSPrintInfo {
            horizontal: h,
            ..save_info("/out/w.pdf")
        };
        let mut host = Stub::default();
        let mut op = NSPrintOperation::with_view(&Wide, info);
        op.shows_print_panel = false;
        assert!(op.run(&mut host));
        profile::extract(&host.file("/out/w.pdf").unwrap()).unwrap()
    };
    let fit = wide(Pagination::Fit);
    assert_eq!(fit.pages.len(), 1);
    assert_eq!(fit.pages[0].text.len(), 2);
    assert_eq!(fit.pages[0].text[1].x, 72.0 + 900.0 * 0.5);
    let auto = wide(Pagination::Auto);
    assert_eq!(auto.pages.len(), 2);
    // Each page records only the text visible through its clip.
    let names = |p: &Profile| {
        p.pages
            .iter()
            .map(|pg| pg.text.iter().map(|t| t.s.clone()).collect())
            .collect::<Vec<Vec<_>>>()
    };
    assert_eq!(names(&auto), [["left"], ["right"]]);
    assert_eq!(auto.pages[1].text[0].x, 72.0 + 900.0 - 468.0);
    let clip = wide(Pagination::Clip);
    assert_eq!(names(&clip), [["left"]]);
}

#[test]
fn landscape_swaps_the_media_box() {
    let mut host = Stub::default();
    let info = NSPrintInfo {
        orientation: Orientation::Landscape,
        ..save_info("/out/l.pdf")
    };
    let mut op = NSPrintOperation::with_view(&Receipt, info);
    op.shows_print_panel = false;
    assert!(op.run(&mut host));
    let p = profile::extract(&host.file("/out/l.pdf").unwrap()).unwrap();
    assert_eq!(p.pages[0].media, [0.0, 0.0, 792.0, 612.0]);
    assert_eq!(p.pages.len(), 3);
}

#[test]
fn unimplemented_print_entry_points_trap() {
    let preview = NSPrintInfo {
        disposition: Disposition::Preview,
        ..NSPrintInfo::default()
    };
    let t = trap(|| {
        NSPrintOperation::with_view(&Receipt, preview).run(&mut Stub::default());
    });
    assert_eq!(t, "T0 UNSUPPORTED 1 print_preview");
    assert_eq!(
        trap(|| NSPrintOperation::eps(&mut Stub::default())),
        "T0 UNSUPPORTED 1 print_eps"
    );
    let host = Stub::default();
    host.0.borrow_mut().printers.push("lp".into());
    let t = trap(|| {
        let mut op = NSPrintOperation::with_view(&Receipt, NSPrintInfo::default());
        op.shows_print_panel = false;
        op.run(&mut host.clone());
    });
    assert_eq!(t, "T0 UNSUPPORTED 1 print_spool");
    for (font, text, what) in [
        ("Zapfino", "x", "print_font"),
        ("Symbol", "x", "print_font"),
        ("Helvetica", "中", "print_glyph"),
    ] {
        let t = trap(|| {
            let view = Drawing(font, text);
            let mut op = NSPrintOperation::with_view(&view, save_info("/out/d.pdf"));
            op.shows_print_panel = false;
            op.run(&mut Stub::default());
        });
        assert_eq!(t, format!("T0 UNSUPPORTED 1 {}", what));
    }
    let mut host = Stub::default();
    let sys = Drawing(".AppleSystemUIFont", "ok");
    let mut op = NSPrintOperation::with_view(&sys, save_info("/out/s.pdf"));
    op.shows_print_panel = false;
    assert!(op.run(&mut host));
    assert!(String::from_utf8_lossy(&host.file("/out/s.pdf").unwrap()).contains("/BaseFont /Helvetica "));
}

// ---------------------------------------------------------------- grader

#[test]
fn grader_rejects_wrong_paper_missing_page_and_moved_text() {
    let mut host = Stub::default();
    let reference = profile::extract(&print_receipt(&mut host)).unwrap();
    let a4 = NSPrintInfo {
        paper: (595.28, 841.89),
        ..save_info("/out/a4.pdf")
    };
    let mut op = NSPrintOperation::with_view(&Receipt, a4);
    op.shows_print_panel = false;
    assert!(op.run(&mut host));
    let got = profile::extract(&host.file("/out/a4.pdf").unwrap()).unwrap();
    let d = profile::grade(&reference, &got);
    assert!(d.iter().any(|l| l.starts_with("page 1 media")), "{:?}", d);

    let mut short = reference.clone();
    short.pages.pop();
    assert_eq!(profile::grade(&reference, &short), ["pages: reference 2 observed 1"]);

    let mut moved = reference.clone();
    moved.pages[0].text[3].y += 1.5;
    assert!(profile::grade(&reference, &moved).is_empty(), "within tolerance");
    moved.pages[0].text[3].y += 1.0;
    assert_eq!(profile::grade(&reference, &moved).len(), 1);
    let mut edited = reference.clone();
    edited.pages[1].text[0].s.push('!');
    assert_eq!(profile::grade(&reference, &edited).len(), 1);
    // The text form round-trips.
    assert_eq!(
        Profile::parse(&reference.to_text()).unwrap().to_text(),
        reference.to_text()
    );
}

#[test]
fn grader_reports_unsupported_pdf_features_and_survives_garbage() {
    let mut host = Stub::default();
    let pdf = print_receipt(&mut host);
    let page = |content: &str, font: &str| {
        mk_pdf(&[
            "<< /Type /Catalog /Pages 2 0 R >>".into(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".into(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 10 10] /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>"
                .into(),
            content.into(),
            font.into(),
        ])
    };
    let helv = "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>";
    let ok = page(
        "<< /Length 26 >>\nstream\nBT /F1 9 Tf 1 2 Td (a) Tj ET\nendstream",
        helv,
    );
    assert_eq!(
        profile::extract(&ok).unwrap().pages[0].text[0],
        profile::Text {
            s: "a".into(),
            x: 1.0,
            y: 2.0
        }
    );
    let flate = page("<< /Filter /FlateDecode /Length 2 >>\nstream\nxx\nendstream", helv);
    assert_eq!(profile::extract(&flate), Err(profile::Error::Unsupported("pdf_filter")));
    let cid = page(
        "<< /Length 26 >>\nstream\nBT /F1 9 Tf 1 2 Td (a) Tj ET\nendstream",
        "<< /Type /Font /Subtype /Type0 /BaseFont /X /Encoding /Identity-H >>",
    );
    assert_eq!(
        profile::extract(&cid),
        Err(profile::Error::Unsupported("pdf_font_type"))
    );
    let mut xs = ok.clone();
    let at = String::from_utf8_lossy(&xs).rfind("\nxref\n").unwrap() + 1;
    xs[at..at + 4].copy_from_slice(b"XREF");
    assert_eq!(
        profile::extract(&xs),
        Err(profile::Error::Unsupported("pdf_xref_stream"))
    );
    for cut in 0..pdf.len() {
        let _ = profile::extract(&pdf[..cut]);
    }
    let mut noise = pdf.clone();
    for i in (0..noise.len()).step_by(97) {
        noise[i] ^= 0x5a;
        let _ = profile::extract(&noise);
    }
    assert!(profile::extract(b"%PDF-1.4\nstartxref\n999999\n%%EOF").is_err());
    assert!(Profile::parse("P0 v1\n").is_err());
}

/// A hand-built PDF with a correct classic cross-reference table.
fn mk_pdf(objs: &[String]) -> Vec<u8> {
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offs = vec![];
    for (i, o) in objs.iter().enumerate() {
        offs.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{}\nendobj\n", i + 1, o).as_bytes());
    }
    let x = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
    for o in offs {
        out.extend_from_slice(format!("{:010} 00000 n \n", o).as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n",
            objs.len() + 1,
            x
        )
        .as_bytes(),
    );
    out
}

// ---------------------------------------------------------------- sharing

/// Independent check: a success report must be backed by a write that
/// happened during this perform. Anything else is a false success.
struct Delegate {
    world: Rc<RefCell<World>>,
    writes_before: usize,
    log: Vec<String>,
}
impl Delegate {
    fn new(h: &Stub) -> Self {
        Delegate {
            world: h.0.clone(),
            writes_before: h.0.borrow().writes,
            log: vec![],
        }
    }
}
impl ShareDelegate for Delegate {
    fn did_share(&mut self, service: &str, _items: &[ShareItem]) {
        if self.world.borrow().writes == self.writes_before {
            panic!("T0 PANIC share_false_success {}", service);
        }
        self.log.push(format!("shared {}", service));
    }
    fn did_fail(&mut self, service: &str, _items: &[ShareItem], e: ShareError) {
        self.log.push(format!("failed {} {:?}", service, e));
    }
}

#[test]
fn only_save_to_file_is_offered() {
    let text = [ShareItem::Text("hello".into())];
    let offered: Vec<String> = NSSharingService::for_items(&text).into_iter().map(|s| s.name).collect();
    assert_eq!(offered, [SAVE_TO_FILE]);
    assert!(NSSharingService::for_items(&[]).is_empty());
    assert!(NSSharingService::named("com.example.nothing").is_none());
    for name in APPLE_SERVICES {
        assert!(!NSSharingService::named(name).unwrap().can_perform(&text), "{}", name);
    }
}

#[test]
fn unsupported_service_reports_unavailable_not_success() {
    let mut host = Stub::default();
    let items = [ShareItem::Text("hello".into())];
    for name in APPLE_SERVICES {
        let mut d = Delegate::new(&host);
        NSSharingService::named(name)
            .unwrap()
            .perform(&items, &mut host, &mut d);
        assert_eq!(d.log, [format!("failed {} Unavailable", name)]);
    }
    let mut d = Delegate::new(&host);
    let two = [ShareItem::Text("a".into()), ShareItem::Text("b".into())];
    NSSharingService::named(SAVE_TO_FILE)
        .unwrap()
        .perform(&two, &mut host, &mut d);
    assert_eq!(d.log, [format!("failed {} Unavailable", SAVE_TO_FILE)]);
    assert_eq!(host.0.borrow().writes, 0);
}

#[test]
fn save_to_file_writes_then_reports() {
    let mut host = Stub::default();
    host.0
        .borrow_mut()
        .files
        .insert("/docs/photo.png".into(), vec![0x89, b'P', b'N', b'G']);
    host.0.borrow_mut().panels.extend([
        Some("/out/t.txt".into()),
        Some("/out/u.txt".into()),
        Some("/out/photo.png".into()),
        Some("/out/d.bin".into()),
        None,
        Some("/locked/x".into()),
    ]);
    let svc = NSSharingService::named(SAVE_TO_FILE).unwrap();
    let cases = [
        ShareItem::Text("héllo".into()),
        ShareItem::Url("https://example.org/".into()),
        ShareItem::File("/docs/photo.png".into()),
        ShareItem::Data {
            bytes: vec![0, 1, 2],
            ext: "bin".into(),
        },
        ShareItem::Text("cancelled".into()),
        ShareItem::Text("denied".into()),
    ];
    let mut log = vec![];
    for item in &cases {
        let mut d = Delegate::new(&host);
        svc.perform(std::slice::from_ref(item), &mut host, &mut d);
        log.extend(d.log);
    }
    let s = SAVE_TO_FILE;
    assert_eq!(
        log,
        [
            format!("shared {}", s),
            format!("shared {}", s),
            format!("shared {}", s),
            format!("shared {}", s),
            format!("failed {} Cancelled", s),
            format!("failed {} Io(Denied)", s),
        ]
    );
    assert_eq!(host.file("/out/t.txt").unwrap(), "héllo".as_bytes());
    assert_eq!(host.file("/out/u.txt").unwrap(), b"https://example.org/\n");
    assert_eq!(host.file("/out/photo.png").unwrap(), [0x89, b'P', b'N', b'G']);
    assert_eq!(host.file("/out/d.bin").unwrap(), [0, 1, 2]);
    let mut d = Delegate::new(&host);
    svc.perform(&[ShareItem::File("/docs/missing".into())], &mut host, &mut d);
    assert_eq!(d.log, [format!("failed {} Io(Missing)", s)]);
}

#[test]
fn sharing_picker_traps() {
    assert_eq!(
        trap(|| NSSharingService::show_picker(&mut Stub::default())),
        "T0 UNSUPPORTED 1 share_picker"
    );
}
