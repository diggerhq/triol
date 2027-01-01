//! U17 portable core: NSPrintOperation to PDF, NSSharingService limited to
//! save-to-file, and a PDF profile grader. Original code; no SDK material.
#![forbid(unsafe_code)]
use std::collections::BTreeSet;
use std::fmt::Write as _;

pub mod profile;

pub const MAX_PAGES: usize = 1000;
pub const MAX_PAGE_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_SHARE_BYTES: usize = 64 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}
impl Rect {
    pub const fn new(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect { x, y, w, h }
    }
    fn finite(&self) -> bool {
        [self.x, self.y, self.w, self.h].iter().all(|v| v.is_finite()) && self.w >= 0.0 && self.h >= 0.0
    }
    pub fn max_y(&self) -> f64 {
        self.y + self.h
    }
}

// ---------------------------------------------------------------- host boundary

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IoError {
    Denied,
    Missing,
    Limit,
    Io,
}

/// What the Tirol print panel returns. It has no printers, only Save as PDF.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PanelReply {
    Cancel,
    SavePdf(String),
}

/// One host per application. Panels are U08's trusted panel service; file
/// access must enforce its own authority. `unsupported` emits
/// `T0 UNSUPPORTED <launch> <what>` and never returns.
pub trait Host {
    fn printers(&self) -> Vec<String>;
    fn print_panel(&mut self, info: &NSPrintInfo) -> PanelReply;
    fn save_panel(&mut self, suggested_name: &str) -> Option<String>;
    fn read_file(&mut self, path: &str, limit: usize) -> Result<Vec<u8>, IoError>;
    fn write_file(&mut self, path: &str, bytes: &[u8]) -> Result<(), IoError>;
    fn unsupported(&mut self, what: &'static str) -> !;
}

// ---------------------------------------------------------------- print info

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pagination {
    Auto,
    Fit,
    Clip,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Orientation {
    Portrait,
    Landscape,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Disposition {
    Spool,
    Preview,
    Save(Option<String>),
    Cancel,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NSPrintInfo {
    /// Portrait paper size in points. Default US Letter.
    pub paper: (f64, f64),
    pub orientation: Orientation,
    pub left: f64,
    pub right: f64,
    pub top: f64,
    pub bottom: f64,
    pub horizontal: Pagination,
    pub vertical: Pagination,
    pub h_centered: bool,
    pub v_centered: bool,
    pub scale: f64,
    pub disposition: Disposition,
    pub job_title: String,
}
impl Default for NSPrintInfo {
    fn default() -> Self {
        NSPrintInfo {
            paper: (612.0, 792.0),
            orientation: Orientation::Portrait,
            left: 72.0,
            right: 72.0,
            top: 90.0,
            bottom: 90.0,
            horizontal: Pagination::Clip,
            vertical: Pagination::Auto,
            h_centered: true,
            v_centered: true,
            scale: 1.0,
            disposition: Disposition::Spool,
            job_title: String::new(),
        }
    }
}
impl NSPrintInfo {
    pub fn paper_size(&self) -> (f64, f64) {
        match self.orientation {
            Orientation::Portrait => self.paper,
            Orientation::Landscape => (self.paper.1, self.paper.0),
        }
    }
    pub fn imageable(&self) -> Rect {
        let (w, h) = self.paper_size();
        Rect::new(
            self.left,
            self.bottom,
            w - self.left - self.right,
            h - self.top - self.bottom,
        )
    }
}

// ---------------------------------------------------------------- drawing

/// The 12 Latin standard fonts. Symbol and ZapfDingbats trap (no WinAnsi).
const STD_FONTS: [&str; 12] = [
    "Helvetica",
    "Helvetica-Bold",
    "Helvetica-Oblique",
    "Helvetica-BoldOblique",
    "Times-Roman",
    "Times-Bold",
    "Times-Italic",
    "Times-BoldItalic",
    "Courier",
    "Courier-Bold",
    "Courier-Oblique",
    "Courier-BoldOblique",
];
/// System UI font names drawn as Helvetica. A known divergence from the Mac,
/// which embeds the system font; text content and placement are kept.
const SUBSTITUTED: [&str; 4] = [".AppleSystemUIFont", "HelveticaNeue", "LucidaGrande", "SFPro-Regular"];

fn font_index(name: &str) -> Option<usize> {
    STD_FONTS
        .iter()
        .position(|f| *f == name)
        .or(if SUBSTITUTED.contains(&name) { Some(0) } else { None })
}

/// WinAnsiEncoding bytes for the code points it shares with Unicode beyond Latin-1.
const WIN_ANSI_EXTRA: [(char, u8); 12] = [
    ('€', 0x80),
    ('‚', 0x82),
    ('„', 0x84),
    ('…', 0x85),
    ('‘', 0x91),
    ('’', 0x92),
    ('“', 0x93),
    ('”', 0x94),
    ('•', 0x95),
    ('–', 0x96),
    ('—', 0x97),
    ('™', 0x99),
];
pub fn win_ansi(c: char) -> Option<u8> {
    let u = c as u32;
    if (0x20..0x7f).contains(&u) || (0xa0..=0xff).contains(&u) {
        return Some(u as u8);
    }
    WIN_ANSI_EXTRA.iter().find(|(k, _)| *k == c).map(|(_, b)| *b)
}
pub fn win_ansi_char(b: u8) -> Option<char> {
    match b {
        0x20..=0x7e | 0xa0..=0xff => Some(b as char),
        _ => WIN_ANSI_EXTRA.iter().find(|(_, k)| *k == b).map(|(c, _)| *c),
    }
}

fn num(out: &mut String, v: f64) {
    let r = (v * 1000.0).round() / 1000.0;
    let r = if r == 0.0 { 0.0 } else { r };
    let _ = write!(out, "{}", r);
}

/// Stands in for the current NSGraphicsContext while a view draws a page:
/// colours, rectangles, paths and text in view coordinates.
pub struct Ctx<'h> {
    host: &'h mut dyn Host,
    content: String,
    flipped: bool,
    fonts: BTreeSet<usize>,
    bad: bool,
}
impl<'h> Ctx<'h> {
    fn op(&mut self, vals: &[f64], op: &str) {
        for v in vals {
            if !v.is_finite() {
                self.bad = true;
            }
            num(&mut self.content, *v);
            self.content.push(' ');
        }
        self.content.push_str(op);
        self.content.push('\n');
    }
    pub fn flipped(&self) -> bool {
        self.flipped
    }
    pub fn set_fill(&mut self, r: f64, g: f64, b: f64) {
        self.op(&[r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), b.clamp(0.0, 1.0)], "rg");
    }
    pub fn set_stroke(&mut self, r: f64, g: f64, b: f64) {
        self.op(&[r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), b.clamp(0.0, 1.0)], "RG");
    }
    pub fn set_line_width(&mut self, w: f64) {
        self.op(&[w.max(0.0)], "w");
    }
    pub fn fill_rect(&mut self, r: Rect) {
        self.op(&[r.x, r.y, r.w, r.h], "re f");
    }
    pub fn stroke_rect(&mut self, r: Rect) {
        self.op(&[r.x, r.y, r.w, r.h], "re S");
    }
    pub fn move_to(&mut self, x: f64, y: f64) {
        self.op(&[x, y], "m");
    }
    pub fn line_to(&mut self, x: f64, y: f64) {
        self.op(&[x, y], "l");
    }
    pub fn curve_to(&mut self, c1: (f64, f64), c2: (f64, f64), p: (f64, f64)) {
        self.op(&[c1.0, c1.1, c2.0, c2.1, p.0, p.1], "c");
    }
    pub fn close_path(&mut self) {
        self.op(&[], "h");
    }
    pub fn fill_path(&mut self) {
        self.op(&[], "f");
    }
    pub fn stroke_path(&mut self) {
        self.op(&[], "S");
    }
    pub fn save(&mut self) {
        self.op(&[], "q");
    }
    pub fn restore(&mut self) {
        self.op(&[], "Q");
    }
    /// Show `text` with its baseline origin at (x, y) in view coordinates.
    /// Glyphs stay upright in flipped views.
    pub fn show_text(&mut self, font: &str, size: f64, x: f64, y: f64, text: &str) {
        let Some(f) = font_index(font) else {
            self.host.unsupported("print_font")
        };
        let mut lit = String::from("(");
        for c in text.chars() {
            let Some(b) = win_ansi(c) else {
                self.host.unsupported("print_glyph")
            };
            match b {
                b'(' | b')' | b'\\' => {
                    lit.push('\\');
                    lit.push(b as char);
                }
                0x20..=0x7e => lit.push(b as char),
                _ => {
                    let _ = write!(lit, "\\{:03o}", b);
                }
            }
        }
        lit.push(')');
        self.fonts.insert(f);
        let _ = write!(self.content, "BT /F{} ", f + 1);
        let d = if self.flipped { -1.0 } else { 1.0 };
        self.op(&[size], "Tf");
        self.op(&[1.0, 0.0, 0.0, d, x, y], "Tm");
        self.content.push_str(&lit);
        self.content.push_str(" Tj ET\n");
    }
}

/// The part of NSView that printing uses.
pub trait View {
    fn bounds(&self) -> Rect;
    fn is_flipped(&self) -> bool {
        false
    }
    fn draw(&self, dirty: Rect, ctx: &mut Ctx);
    /// `knowsPageRange:`: Some((first, count)) when the view paginates itself.
    fn knows_page_range(&self) -> Option<(usize, usize)> {
        None
    }
    fn rect_for_page(&self, _page: usize) -> Rect {
        self.bounds()
    }
}

// ---------------------------------------------------------------- PDF writer

pub struct Page {
    pub media: (f64, f64),
    pub content: String,
    pub fonts: BTreeSet<usize>,
}

/// Deterministic PDF 1.4: uncompressed content streams, standard fonts with
/// WinAnsiEncoding, one classic cross-reference table.
pub fn write_pdf(pages: &[Page], title: &str) -> Vec<u8> {
    let fonts: BTreeSet<usize> = pages.iter().flat_map(|p| p.fonts.iter().copied()).collect();
    let font_obj = |f: usize| 4 + fonts.iter().position(|g| *g == f).unwrap();
    let first_page = 4 + fonts.len();
    let mut out: Vec<u8> = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut offsets = Vec::new();
    let mut obj = |out: &mut Vec<u8>, body: &[u8]| {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", offsets.len()).as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    };
    obj(&mut out, b"<< /Type /Catalog /Pages 2 0 R >>");
    let kids: Vec<String> = (0..pages.len())
        .map(|i| format!("{} 0 R", first_page + 2 * i))
        .collect();
    obj(
        &mut out,
        format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), pages.len()).as_bytes(),
    );
    let mut t = String::new();
    for b in title.chars().filter_map(win_ansi) {
        let _ = write!(t, "{:02x}", b);
    }
    obj(
        &mut out,
        format!("<< /Producer (Tirol AppKit U17) /Title <{}> >>", t).as_bytes(),
    );
    for f in &fonts {
        let body = format!(
            "<< /Type /Font /Subtype /Type1 /BaseFont /{} /Encoding /WinAnsiEncoding >>",
            STD_FONTS[*f]
        );
        obj(&mut out, body.as_bytes());
    }
    for (i, p) in pages.iter().enumerate() {
        let mut res = String::new();
        for f in &p.fonts {
            let _ = write!(res, "/F{} {} 0 R ", f + 1, font_obj(*f));
        }
        let mut media = String::new();
        num(&mut media, p.media.0);
        media.push(' ');
        num(&mut media, p.media.1);
        let body = format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {}] /Resources << /Font << {}>> >> /Contents {} 0 R >>",
            media,
            res,
            first_page + 2 * i + 1
        );
        obj(&mut out, body.as_bytes());
        let mut s = format!("<< /Length {} >>\nstream\n", p.content.len()).into_bytes();
        s.extend_from_slice(p.content.as_bytes());
        s.extend_from_slice(b"\nendstream");
        obj(&mut out, &s);
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1).as_bytes());
    for o in &offsets {
        out.extend_from_slice(format!("{:010} 00000 n \n", o).as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R /Info 3 0 R >>\nstartxref\n{}\n%%EOF\n",
            offsets.len() + 1,
            xref
        )
        .as_bytes(),
    );
    out
}

// ---------------------------------------------------------------- pagination

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tile {
    /// Part of the view printed on this page.
    pub rect: Rect,
    pub scale: f64,
    /// Centring applies only on an axis the view fits on one page.
    pub center_h: bool,
    pub center_v: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrintError {
    NoPrinter,
    Cancelled,
    BadGeometry,
    Limit,
    Io(IoError),
}

fn split(start: f64, len: f64, step: f64, mode: Pagination) -> Result<Vec<(f64, f64)>, PrintError> {
    if len <= 0.0 {
        return Ok(vec![(start, 0.0)]);
    }
    if mode != Pagination::Auto || len <= step {
        return Ok(vec![(start, len.min(step))]);
    }
    let n = (len / step).ceil();
    if n > MAX_PAGES as f64 {
        return Err(PrintError::Limit);
    }
    Ok((0..n as usize)
        .map(|i| (start + i as f64 * step, step.min(len - i as f64 * step)))
        .collect())
}

/// Tiles for a view that does not paginate itself. Pages run down, then across.
/// Fit on an axis scales the whole view so that axis fits one page.
pub fn paginate(area: Rect, info: &NSPrintInfo, flipped: bool) -> Result<Vec<Tile>, PrintError> {
    let page = info.imageable();
    if !area.finite() || !page.finite() || page.w <= 0.0 || page.h <= 0.0 || !(info.scale > 0.0) {
        return Err(PrintError::BadGeometry);
    }
    let mut scale = info.scale;
    if info.horizontal == Pagination::Fit && area.w * scale > page.w {
        scale = page.w / area.w;
    }
    if info.vertical == Pagination::Fit && area.h * scale > page.h {
        scale = page.h / area.h;
    }
    let (pw, ph) = (page.w / scale, page.h / scale);
    let cols = split(area.x, area.w, pw, info.horizontal)?;
    let mut rows = split(0.0, area.h, ph, info.vertical)?;
    // Rows count from the top of the view: maxY when unflipped, minY when flipped.
    for r in rows.iter_mut() {
        r.0 = if flipped {
            area.y + r.0
        } else {
            area.max_y() - r.0 - r.1
        };
    }
    if cols.len() * rows.len() > MAX_PAGES {
        return Err(PrintError::Limit);
    }
    let mut tiles = Vec::new();
    for c in &cols {
        for r in &rows {
            tiles.push(Tile {
                rect: Rect::new(c.0, r.0, c.1, r.1),
                scale,
                center_h: info.h_centered && cols.len() == 1,
                center_v: info.v_centered && rows.len() == 1,
            });
        }
    }
    Ok(tiles)
}

fn render_page(host: &mut dyn Host, view: &dyn View, tile: Tile, info: &NSPrintInfo) -> Result<Page, PrintError> {
    let img = info.imageable();
    let (w, h) = (tile.rect.w * tile.scale, tile.rect.h * tile.scale);
    let x0 = if tile.center_h {
        img.x + (img.w - w).max(0.0) / 2.0
    } else {
        img.x
    };
    let slack = (img.h - h).max(0.0);
    let y0 = if tile.center_v {
        img.y + slack / 2.0
    } else {
        img.y + slack
    };
    let flipped = view.is_flipped();
    let mut ctx = Ctx {
        host,
        content: String::new(),
        flipped,
        fonts: BTreeSet::new(),
        bad: false,
    };
    ctx.op(&[], "q");
    ctx.op(&[x0, y0, w, h], "re W n");
    let s = tile.scale;
    if flipped {
        ctx.op(&[s, 0.0, 0.0, -s, x0 - tile.rect.x * s, y0 + h + tile.rect.y * s], "cm");
    } else {
        ctx.op(&[s, 0.0, 0.0, s, x0 - tile.rect.x * s, y0 - tile.rect.y * s], "cm");
    }
    view.draw(tile.rect, &mut ctx);
    ctx.op(&[], "Q");
    if ctx.bad {
        return Err(PrintError::BadGeometry);
    }
    if ctx.content.len() > MAX_PAGE_BYTES {
        return Err(PrintError::Limit);
    }
    Ok(Page {
        media: info.paper_size(),
        content: ctx.content,
        fonts: ctx.fonts,
    })
}

/// `-[NSView dataWithPDFInsideRect:]`: one page exactly the size of `rect`.
pub fn data_with_pdf_inside_rect(host: &mut dyn Host, view: &dyn View, rect: Rect) -> Result<Vec<u8>, PrintError> {
    let info = NSPrintInfo {
        paper: (rect.w, rect.h),
        left: 0.0,
        right: 0.0,
        top: 0.0,
        bottom: 0.0,
        ..NSPrintInfo::default()
    };
    if !rect.finite() || rect.w <= 0.0 || rect.h <= 0.0 {
        return Err(PrintError::BadGeometry);
    }
    let page = render_page(
        host,
        view,
        Tile {
            rect,
            scale: 1.0,
            center_h: false,
            center_v: false,
        },
        &info,
    )?;
    Ok(write_pdf(&[page], ""))
}

pub struct NSPrintOperation<'v> {
    view: &'v dyn View,
    rect: Option<Rect>,
    pub info: NSPrintInfo,
    pub shows_print_panel: bool,
    pub shows_progress_panel: bool,
    pub error: Option<PrintError>,
    pub pages_written: usize,
}
impl<'v> NSPrintOperation<'v> {
    /// `+printOperationWithView:printInfo:`.
    pub fn with_view(view: &'v dyn View, info: NSPrintInfo) -> Self {
        NSPrintOperation {
            view,
            rect: None,
            info,
            shows_print_panel: true,
            shows_progress_panel: true,
            error: None,
            pages_written: 0,
        }
    }
    /// `+PDFOperationWithView:insideRect:toPath:printInfo:`. No panels.
    pub fn pdf(view: &'v dyn View, rect: Rect, path: &str, mut info: NSPrintInfo) -> Self {
        info.disposition = Disposition::Save(Some(path.to_string()));
        let mut op = Self::with_view(view, info);
        op.rect = Some(rect);
        op.shows_print_panel = false;
        op.shows_progress_panel = false;
        op
    }
    /// `+EPSOperationWithView:...`: not implemented.
    pub fn eps(host: &mut dyn Host) -> ! {
        host.unsupported("print_eps")
    }

    fn tiles(&self) -> Result<Vec<Tile>, PrintError> {
        let v = self.view;
        if let (None, Some((first, count))) = (self.rect, v.knows_page_range()) {
            if count > MAX_PAGES {
                return Err(PrintError::Limit);
            }
            let mut tiles = Vec::new();
            for n in first..first + count {
                let r = v.rect_for_page(n);
                let img = self.info.imageable();
                if !r.finite() {
                    return Err(PrintError::BadGeometry);
                }
                let mut scale = self.info.scale;
                if r.w * scale > img.w || r.h * scale > img.h {
                    scale = (img.w / r.w).min(img.h / r.h);
                }
                tiles.push(Tile {
                    rect: r,
                    scale,
                    center_h: self.info.h_centered,
                    center_v: self.info.v_centered,
                });
            }
            return Ok(tiles);
        }
        paginate(self.rect.unwrap_or(v.bounds()), &self.info, v.is_flipped())
    }

    /// `-runOperation`. Tirol has no printers and no spooler: printing goes to
    /// PDF through the Save disposition or the print panel's Save as PDF.
    pub fn run(&mut self, host: &mut dyn Host) -> bool {
        let r = self.run_inner(host);
        self.error = r.err();
        r.is_ok()
    }
    fn run_inner(&mut self, host: &mut dyn Host) -> Result<(), PrintError> {
        let mut target = match &self.info.disposition {
            Disposition::Cancel => return Err(PrintError::Cancelled),
            Disposition::Preview => host.unsupported("print_preview"),
            Disposition::Save(p) => p.clone(),
            Disposition::Spool => None,
        };
        if self.shows_print_panel {
            match host.print_panel(&self.info) {
                PanelReply::Cancel => return Err(PrintError::Cancelled),
                PanelReply::SavePdf(p) => target = Some(p),
            }
        }
        let Some(path) = target else {
            if self.info.disposition == Disposition::Spool {
                if !host.printers().is_empty() {
                    host.unsupported("print_spool");
                }
                return Err(PrintError::NoPrinter);
            }
            return Err(PrintError::BadGeometry);
        };
        let mut pages = Vec::new();
        for t in self.tiles()? {
            pages.push(render_page(host, self.view, t, &self.info)?);
        }
        let pdf = write_pdf(&pages, &self.info.job_title);
        host.write_file(&path, &pdf).map_err(PrintError::Io)?;
        self.pages_written = pages.len();
        Ok(())
    }
    /// `-runOperationModalForWindow:delegate:didRunSelector:contextInfo:`.
    /// Runs to completion, then calls back like the sheet would.
    pub fn run_modal(&mut self, host: &mut dyn Host, did_run: &mut dyn FnMut(bool)) {
        let ok = self.run(host);
        did_run(ok)
    }
    pub fn set_accessory_view(&mut self, host: &mut dyn Host) -> ! {
        host.unsupported("print_panel_accessory")
    }
}

// ---------------------------------------------------------------- sharing

/// Tirol's only working service. Not an Apple service name.
pub const SAVE_TO_FILE: &str = "org.tirol.share.save-to-file";

/// Apple service names an app may ask for. Each resolves to a service that is
/// never available here, so apps that skip the nil check do not crash.
pub const APPLE_SERVICES: [&str; 10] = [
    "com.apple.share.Mail.compose",
    "com.apple.share.Messages.compose",
    "com.apple.share.AirDrop.send",
    "com.apple.share.System.add-to-safari-reading-list",
    "com.apple.share.System.add-to-iphoto",
    "com.apple.share.System.set-desktop-image",
    "com.apple.share.Notes.post",
    "com.apple.reminders.RemindersShareExtension",
    "com.apple.share.CloudSharing",
    "com.apple.share.Twitter.post",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShareItem {
    Text(String),
    Url(String),
    Data { bytes: Vec<u8>, ext: String },
    File(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShareError {
    Unavailable,
    Cancelled,
    Io(IoError),
}

/// `NSSharingServiceDelegate`: exactly one of these per perform.
pub trait ShareDelegate {
    fn did_share(&mut self, service: &str, items: &[ShareItem]);
    fn did_fail(&mut self, service: &str, items: &[ShareItem], error: ShareError);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    SaveToFile,
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NSSharingService {
    pub name: String,
    kind: Kind,
}
impl NSSharingService {
    /// `+sharingServiceNamed:`: nil for names nobody defines.
    pub fn named(name: &str) -> Option<Self> {
        let kind = if name == SAVE_TO_FILE {
            Kind::SaveToFile
        } else if APPLE_SERVICES.contains(&name) {
            Kind::Unavailable
        } else {
            return None;
        };
        Some(NSSharingService {
            name: name.to_string(),
            kind,
        })
    }
    /// `+sharingServicesForItems:`: only save-to-file, and only when it can take the items.
    pub fn for_items(items: &[ShareItem]) -> Vec<Self> {
        let s = Self::named(SAVE_TO_FILE).unwrap();
        if s.can_perform(items) {
            vec![s]
        } else {
            vec![]
        }
    }
    /// `-canPerformWithItems:`.
    pub fn can_perform(&self, items: &[ShareItem]) -> bool {
        self.kind == Kind::SaveToFile && items.len() == 1
    }
    /// `-performWithItems:`. Reports through the delegate; success only after
    /// the bytes are written.
    pub fn perform(&self, items: &[ShareItem], host: &mut dyn Host, delegate: &mut dyn ShareDelegate) {
        let mut outcome = Ok(());
        if !self.can_perform(items) {
            outcome = Err(ShareError::Unavailable); // U17-GUARD
        }
        if outcome.is_ok() && self.kind == Kind::SaveToFile {
            outcome = save_to_file(&items[0], host);
        }
        match outcome {
            Ok(()) => delegate.did_share(&self.name, items),
            Err(e) => delegate.did_fail(&self.name, items, e),
        }
    }
    /// `NSSharingServicePicker` has no Tirol UI yet.
    pub fn show_picker(host: &mut dyn Host) -> ! {
        host.unsupported("share_picker")
    }
}

fn save_to_file(item: &ShareItem, host: &mut dyn Host) -> Result<(), ShareError> {
    let (name, bytes) = match item {
        ShareItem::Text(s) => ("Shared Text.txt".to_string(), s.as_bytes().to_vec()),
        ShareItem::Url(u) => ("Shared Link.txt".to_string(), format!("{}\n", u).into_bytes()),
        ShareItem::Data { bytes, ext } => (format!("Shared Data.{}", ext), bytes.clone()),
        ShareItem::File(p) => {
            let base = p.rsplit('/').next().unwrap_or("Shared File").to_string();
            (base, host.read_file(p, MAX_SHARE_BYTES).map_err(ShareError::Io)?)
        }
    };
    if bytes.len() > MAX_SHARE_BYTES {
        return Err(ShareError::Io(IoError::Limit));
    }
    let Some(dest) = host.save_panel(&name) else {
        return Err(ShareError::Cancelled);
    };
    host.write_file(&dest, &bytes).map_err(ShareError::Io)
}
