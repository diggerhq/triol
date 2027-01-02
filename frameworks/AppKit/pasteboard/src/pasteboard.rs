//! `NSPasteboard`, `NSPasteboardItem` and the reading half of
//! `NSPasteboardReading` for strings, URLs and images.
//!
//! All data lives in the pboard service. A `Pasteboard` holds only what its
//! process owns: the change count it wrote under and the providers for the types
//! it promised.
//!
//! Items on the wire (Tirol v0): Y03 keeps one flat type list per pasteboard, so
//! item 0's types go by their own name and item `i >= 1`'s types as `/<i>/<type>`.
//! Type names may not start with `/`.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::service::{Pboard, Provide, PB_NO_TYPE, PB_OK, PB_STALE};
use crate::uti;
use crate::{unsupported, Error, Host};

/// `NSPasteboardNameGeneral` and friends.
pub const GENERAL: &str = "Apple CFPasteboard general";
pub const DRAG: &str = "Apple CFPasteboard drag";
pub const FIND: &str = "Apple CFPasteboard find";
pub const FONT: &str = "Apple CFPasteboard font";
pub const RULER: &str = "Apple CFPasteboard ruler";

pub(crate) const ITEM_PREFIX: &str = "/";
/// Largest number of items one write may carry.
pub const MAX_ITEMS: usize = 64;

/// Wire name of `ty` in item `index`.
pub fn wire_type(index: usize, ty: &str) -> String {
    if index == 0 {
        ty.to_string()
    } else {
        format!("/{index}/{ty}")
    }
}

/// `(item index, type)` of a wire name, `None` if malformed.
pub fn split_wire_type(w: &str) -> Option<(usize, &str)> {
    let Some(rest) = w.strip_prefix(ITEM_PREFIX) else {
        return Some((0, w));
    };
    let (n, ty) = rest.split_once('/')?;
    if n.is_empty() || n.len() > 2 || !n.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let i: usize = n.parse().ok()?;
    if i == 0 || i >= MAX_ITEMS || ty.is_empty() || n.starts_with('0') {
        return None;
    }
    Some((i, ty))
}

/// One promise request as a provider sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request<'a> {
    pub item: usize,
    pub ty: &'a str,
    /// For `com.apple.pasteboard.promised-file-url`: the directory the receiver
    /// asked for (`file://` URL), if any.
    pub paste_location: Option<&'a str>,
}

/// `pasteboard:provideDataForType:` / `NSPasteboardItemDataProvider`: answers a
/// promised type when a reader in any process asks for it. `None` if it cannot.
pub trait Provider {
    fn provide(&mut self, req: &Request) -> Option<Vec<u8>>;
    /// `pasteboardFinishedWithDataProvider:` / `pasteboardChangedOwner:`.
    fn finished(&mut self) {}
}

enum Entry {
    Data(Vec<u8>),
    Promised,
}

/// `NSPasteboardItem`: the types of one item, with eager data or a promise.
#[derive(Default)]
pub struct Item {
    entries: Vec<(String, Entry)>,
    provider: Option<Box<dyn Provider>>,
}

impl Item {
    pub fn new() -> Self {
        Self::default()
    }
    /// `setData:forType:`. A later entry for the same type replaces the earlier.
    pub fn set_data(&mut self, ty: &str, data: &[u8]) -> &mut Self {
        self.put(uti::canonical(ty), Entry::Data(data.to_vec()))
    }
    /// `setString:forType:` (UTF-8).
    pub fn set_string(&mut self, ty: &str, s: &str) -> &mut Self {
        self.set_data(ty, s.as_bytes())
    }
    /// `setDataProvider:forTypes:`.
    pub fn set_provider(&mut self, p: Box<dyn Provider>, types: &[&str]) -> &mut Self {
        self.provider = Some(p);
        for t in types {
            self.put(uti::canonical(t), Entry::Promised);
        }
        self
    }
    pub fn types(&self) -> Vec<&str> {
        self.entries.iter().map(|(t, _)| t.as_str()).collect()
    }
    fn put(&mut self, ty: &str, e: Entry) -> &mut Self {
        self.entries.retain(|(t, _)| t != ty);
        self.entries.push((ty.to_string(), e));
        self
    }
}

/// `NSPasteboardReading` classes this slice can instantiate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadClass {
    /// `NSString`
    String,
    /// `NSURL`
    Url,
    /// `NSImage` (raw bytes and their type; decoding is Q01's job).
    Image,
    /// `NSAttributedString`: not implemented, traps.
    AttributedString,
}

/// What `readObjectsForClasses:options:` returns per item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadObject {
    String(String),
    Url(String),
    Image { uti: String, data: Vec<u8> },
}

/// `NSPasteboardURLReadingFileURLsOnlyKey` and
/// `NSPasteboardURLReadingContentsConformToTypesKey`.
#[derive(Debug, Clone, Default)]
pub struct ReadOptions<'a> {
    pub file_urls_only: bool,
    pub contents_conform_to: &'a [&'a str],
}

/// The types of one item as a reader sees them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemTypes {
    pub index: usize,
    pub types: Vec<String>,
}

struct Owned {
    change: u64,
    providers: Vec<(usize, Box<dyn Provider>)>,
}

/// `NSPasteboard` for one process.
pub struct Pasteboard<S: Pboard, H: Host> {
    name: String,
    svc: S,
    host: H,
    owned: Option<Owned>,
}

fn map_status(s: u32) -> Result<(), Error> {
    match s {
        PB_OK => Ok(()),
        PB_STALE => Err(Error::Stale),
        s => Err(Error::Status(s)),
    }
}

impl<S: Pboard, H: Host> Pasteboard<S, H> {
    /// `pasteboardWithName:`.
    pub fn with_name(name: &str, svc: S, host: H) -> Self {
        Self {
            name: name.to_string(),
            svc,
            host,
            owned: None,
        }
    }
    /// `generalPasteboard`.
    pub fn general(svc: S, host: H) -> Self {
        Self::with_name(GENERAL, svc, host)
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn service(&mut self) -> &mut S {
        &mut self.svc
    }
    pub fn host(&mut self) -> &mut H {
        &mut self.host
    }

    /// `changeCount`.
    pub fn change_count(&mut self) -> Result<u64, Error> {
        self.svc
            .change_count(self.name.as_bytes())
            .map_err(Error::Transport)
    }

    /// Whether this process still owns the contents it last wrote. Drops (and
    /// tells) the providers once another process has taken over.
    pub fn owns(&mut self) -> Result<bool, Error> {
        let Some(mine) = self.owned.as_ref().map(|o| o.change) else {
            return Ok(false);
        };
        let now = self.change_count()?;
        if now == mine {
            return Ok(true);
        }
        if let Some(mut o) = self.owned.take() {
            for (_, p) in o.providers.iter_mut() {
                p.finished();
            }
        }
        Ok(false)
    }

    fn take_ownership(&mut self, promises: bool) -> Result<u64, Error> {
        if let Some(mut o) = self.owned.take() {
            for (_, p) in o.providers.iter_mut() {
                p.finished();
            }
        }
        let (s, change) = self
            .svc
            .clear(self.name.as_bytes(), promises)
            .map_err(Error::Transport)?;
        map_status(s)?;
        self.owned = Some(Owned {
            change,
            providers: Vec::new(),
        });
        Ok(change)
    }

    /// `clearContents`: take ownership, empty the pasteboard, new change count.
    pub fn clear_contents(&mut self) -> Result<u64, Error> {
        self.take_ownership(true)
    }

    /// `prepareForNewContentsWithOptions:`. `current_host_only` is not
    /// implemented (there is no Universal Clipboard) and traps.
    pub fn prepare_for_new_contents(&mut self, current_host_only: bool) -> Result<u64, Error> {
        if current_host_only {
            return Err(unsupported(&mut self.host, "pb_current_host_only"));
        }
        self.clear_contents()
    }

    /// `declareTypes:owner:`. With an owner every type is promised to it (item
    /// 0); `set_data` can still write any of them eagerly afterwards.
    pub fn declare_types(
        &mut self,
        types: &[&str],
        owner: Option<Box<dyn Provider>>,
    ) -> Result<u64, Error> {
        for t in types {
            if !uti::valid_type(t) {
                return Err(Error::Invalid("type"));
            }
        }
        let change = self.take_ownership(owner.is_some())?;
        if let Some(p) = owner {
            for t in types {
                self.put_promise(change, &wire_type(0, uti::canonical(t)))?;
            }
            if let Some(o) = &mut self.owned {
                o.providers.push((0, p));
            }
        }
        Ok(change)
    }

    fn current_change(&mut self) -> Result<u64, Error> {
        match &self.owned {
            Some(o) => Ok(o.change),
            // Writing without a clear first: write under the current count; the
            // service refuses a non-owner.
            None => self.change_count(),
        }
    }

    fn put_data(&mut self, change: u64, wire: &str, data: &[u8]) -> Result<(), Error> {
        let s = self
            .svc
            .write(self.name.as_bytes(), change, wire.as_bytes(), data)
            .map_err(Error::Transport)?;
        map_status(s)
    }

    fn put_promise(&mut self, change: u64, wire: &str) -> Result<(), Error> {
        let s = self
            .svc
            .promise(self.name.as_bytes(), change, wire.as_bytes())
            .map_err(Error::Transport)?;
        map_status(s)
    }

    /// `setData:forType:` on item 0.
    pub fn set_data(&mut self, ty: &str, data: &[u8]) -> Result<(), Error> {
        if !uti::valid_type(ty) || ty == uti::LEGACY_FILENAMES {
            return Err(Error::Invalid("type"));
        }
        let change = self.current_change()?;
        self.put_data(change, uti::canonical(ty), data)
    }

    /// `setString:forType:`.
    pub fn set_string(&mut self, ty: &str, s: &str) -> Result<(), Error> {
        self.set_data(ty, s.as_bytes())
    }

    /// `writeObjects:` after `clear_contents`: each item becomes one pasteboard
    /// item. Promised types are answered by the item's provider on first read.
    pub fn write_objects(&mut self, items: Vec<Item>) -> Result<(), Error> {
        if items.is_empty() || items.len() > MAX_ITEMS {
            return Err(Error::Invalid("item count"));
        }
        for it in &items {
            for (t, _) in &it.entries {
                if !uti::valid_type(t) || t == uti::LEGACY_FILENAMES {
                    return Err(Error::Invalid("type"));
                }
            }
        }
        let change = self.current_change()?;
        for (i, it) in items.into_iter().enumerate() {
            for (t, e) in &it.entries {
                let w = wire_type(i, t);
                match e {
                    Entry::Data(d) => self.put_data(change, &w, d)?,
                    Entry::Promised => self.put_promise(change, &w)?,
                }
            }
            if let (Some(p), Some(o)) = (it.provider, &mut self.owned) {
                o.providers.push((i, p));
            }
        }
        Ok(())
    }

    /// Answer the promise requests waiting for this process (the owner's run
    /// loop). Returns how many were answered. A provider that gives nothing is
    /// answered with empty data (Y03 v0 has no refusal; see README).
    pub fn service_promises(&mut self) -> Result<usize, Error> {
        let mut n = 0;
        while let Some(p) = self.svc.take() {
            n += 1;
            self.answer(p)?;
        }
        Ok(n)
    }

    fn answer(&mut self, p: Provide) -> Result<(), Error> {
        let mut data = Vec::new();
        let w = core::str::from_utf8(&p.ty).ok().and_then(split_wire_type);
        let mut loc = None;
        if let Some((_, ty)) = w {
            if ty == uti::PROMISED_FILE_URL {
                if let Ok(Ok(l)) = self.svc.paste_location(self.name.as_bytes()) {
                    loc = String::from_utf8(l).ok();
                }
            }
        }
        if let (Some(o), Some((i, ty))) = (&mut self.owned, w) {
            if o.change == p.change && p.board == self.name.as_bytes() {
                if let Some((_, prov)) = o.providers.iter_mut().find(|(j, _)| *j == i) {
                    let req = Request {
                        item: i,
                        ty,
                        paste_location: loc.as_deref(),
                    };
                    data = prov.provide(&req).unwrap_or_default();
                }
            }
        }
        let s = self.svc.fulfill(&p, &data).map_err(Error::Transport)?;
        // A stale promise (the owner moved on) is refused by the service: fine.
        if s != PB_OK && s != PB_STALE {
            return Err(Error::Status(s));
        }
        Ok(())
    }

    fn wire_types(&mut self) -> Result<Vec<String>, Error> {
        let (_, v) = self
            .svc
            .types(self.name.as_bytes())
            .map_err(Error::Transport)?;
        Ok(v.into_iter()
            .filter_map(|t| String::from_utf8(t).ok())
            .collect())
    }

    /// `pasteboardItems`: the types of each item, in order.
    pub fn items(&mut self) -> Result<Vec<ItemTypes>, Error> {
        let mut out: Vec<ItemTypes> = Vec::new();
        for w in self.wire_types()? {
            let Some((i, ty)) = split_wire_type(&w) else {
                continue;
            };
            match out.iter_mut().find(|it| it.index == i) {
                Some(it) => it.types.push(ty.to_string()),
                None => out.push(ItemTypes {
                    index: i,
                    types: alloc::vec![ty.to_string()],
                }),
            }
        }
        out.sort_by_key(|it| it.index);
        Ok(out)
    }

    /// `types`: item 0's types, each followed by its legacy name if it has one,
    /// then `NSFilenamesPboardType` if any item carries a file URL.
    pub fn types(&mut self) -> Result<Vec<String>, Error> {
        let items = self.items()?;
        let mut out = Vec::new();
        if let Some(first) = items.iter().find(|it| it.index == 0) {
            for t in &first.types {
                out.push(t.clone());
                if let Some(l) = uti::legacy_name(t) {
                    out.push(l.to_string());
                }
            }
        }
        if items
            .iter()
            .any(|it| it.types.iter().any(|t| t == uti::FILE_URL))
        {
            out.push(uti::LEGACY_FILENAMES.to_string());
        }
        Ok(out)
    }

    /// `availableTypeFromArray:`: the first of `wanted` on the pasteboard.
    pub fn available_type_from(&mut self, wanted: &[&str]) -> Result<Option<String>, Error> {
        let have = self.types()?;
        Ok(wanted
            .iter()
            .find(|w| have.iter().any(|h| h == *w))
            .map(|w| w.to_string()))
    }

    /// `canReadItemWithDataConformingToTypes:`.
    pub fn can_read_item_conforming_to(&mut self, to: &[&str]) -> Result<bool, Error> {
        Ok(self.items()?.iter().any(|it| {
            it.types
                .iter()
                .any(|t| to.iter().any(|c| uti::conforms_to(t, c)))
        }))
    }

    /// `dataForType:` on item 0. `None` when no item provides the type, or its
    /// promise cannot be kept (owner quit).
    pub fn data_for_type(&mut self, ty: &str) -> Result<Option<Vec<u8>>, Error> {
        if ty == uti::LEGACY_FILENAMES {
            return self.filenames();
        }
        self.data_for_item(0, ty)
    }

    /// `-[NSPasteboardItem dataForType:]` for item `index`.
    pub fn data_for_item(&mut self, index: usize, ty: &str) -> Result<Option<Vec<u8>>, Error> {
        if !uti::valid_type(ty) || index >= MAX_ITEMS {
            return Err(Error::Invalid("type"));
        }
        let w = wire_type(index, uti::canonical(ty));
        match self
            .svc
            .read(self.name.as_bytes(), w.as_bytes())
            .map_err(Error::Transport)?
        {
            Ok(d) => Ok(Some(d)),
            Err(PB_NO_TYPE) => Ok(None),
            Err(s) => Err(Error::Status(s)),
        }
    }

    /// `stringForType:` (UTF-8). `None` if absent or not UTF-8.
    pub fn string_for_type(&mut self, ty: &str) -> Result<Option<String>, Error> {
        Ok(self
            .data_for_type(ty)?
            .and_then(|d| String::from_utf8(d).ok()))
    }

    fn filenames(&mut self) -> Result<Option<Vec<u8>>, Error> {
        let mut paths = Vec::new();
        for it in self.items()? {
            if it.types.iter().any(|t| t == uti::FILE_URL) {
                if let Some(d) = self.data_for_item(it.index, uti::FILE_URL)? {
                    let url = String::from_utf8(d).map_err(|_| Error::Invalid("url"))?;
                    paths.push(file_path(&url).ok_or(Error::Invalid("url"))?);
                }
            }
        }
        if paths.is_empty() {
            return Ok(None);
        }
        Ok(Some(crate::plist::write_strings(&paths)))
    }

    /// `readObjectsForClasses:options:`: for each item, the first class in
    /// `classes` that can read it. Items no class can read are skipped.
    pub fn read_objects(
        &mut self,
        classes: &[ReadClass],
        opts: &ReadOptions,
    ) -> Result<Vec<ReadObject>, Error> {
        if classes.contains(&ReadClass::AttributedString) {
            return Err(unsupported(&mut self.host, "pb_read_attributed_string"));
        }
        let mut out = Vec::new();
        for it in self.items()? {
            for c in classes {
                if let Some(o) = self.read_one(&it, *c, opts)? {
                    out.push(o);
                    break;
                }
            }
        }
        Ok(out)
    }

    fn read_one(
        &mut self,
        it: &ItemTypes,
        c: ReadClass,
        opts: &ReadOptions,
    ) -> Result<Option<ReadObject>, Error> {
        let has = |t: &str| it.types.iter().any(|x| x == t);
        match c {
            ReadClass::String => {
                if !has(uti::STRING) {
                    return Ok(None);
                }
                Ok(self
                    .data_for_item(it.index, uti::STRING)?
                    .and_then(|d| String::from_utf8(d).ok())
                    .map(ReadObject::String))
            }
            ReadClass::Url => {
                let ty = if has(uti::FILE_URL) {
                    uti::FILE_URL
                } else if has(uti::URL) && !opts.file_urls_only {
                    uti::URL
                } else {
                    return Ok(None);
                };
                let Some(d) = self.data_for_item(it.index, ty)? else {
                    return Ok(None);
                };
                let Ok(url) = String::from_utf8(d) else {
                    return Ok(None);
                };
                if opts.file_urls_only && !url.starts_with("file://") {
                    return Ok(None);
                }
                if !opts.contents_conform_to.is_empty() {
                    let Some(path) = file_path(&url) else {
                        return Ok(None);
                    };
                    let ext = path.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
                    let kind = uti::from_extension(ext);
                    if !opts
                        .contents_conform_to
                        .iter()
                        .any(|c| uti::conforms_to(kind, c))
                    {
                        return Ok(None);
                    }
                }
                Ok(Some(ReadObject::Url(url)))
            }
            ReadClass::Image => {
                let Some(ty) = it
                    .types
                    .iter()
                    .find(|t| uti::conforms_to(t, uti::IMAGE))
                    .cloned()
                else {
                    return Ok(None);
                };
                Ok(self
                    .data_for_item(it.index, &ty)?
                    .map(|data| ReadObject::Image { uti: ty, data }))
            }
            ReadClass::AttributedString => Ok(None),
        }
    }

    /// `detectPatternsForPatterns:completionHandler:` (macOS 15 privacy API):
    /// not implemented, traps.
    pub fn detect_patterns(&mut self) -> Result<(), Error> {
        Err(unsupported(&mut self.host, "pb_detect_patterns"))
    }

    /// `pasteboardWithUniqueName`: not implemented, traps.
    pub fn with_unique_name(svc: S, mut host: H) -> Result<Self, Error> {
        let _ = svc;
        Err(unsupported(&mut host, "pb_unique_name"))
    }

    /// `addTypes:owner:`: not implemented, traps.
    pub fn add_types(&mut self) -> Result<(), Error> {
        Err(unsupported(&mut self.host, "pb_add_types"))
    }

    /// `setPropertyList:forType:` for anything but the filenames list: not
    /// implemented, traps.
    pub fn set_property_list(&mut self) -> Result<(), Error> {
        Err(unsupported(&mut self.host, "pb_set_property_list"))
    }

    /// `canReadObjectForClasses:options:`: not implemented, traps.
    pub fn can_read_object(&mut self) -> Result<bool, Error> {
        Err(unsupported(&mut self.host, "pb_can_read_object"))
    }

    /// `releaseGlobally`: not implemented, traps.
    pub fn release_globally(&mut self) -> Result<(), Error> {
        Err(unsupported(&mut self.host, "pb_release_globally"))
    }
}

fn unreserved(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b"-._~/".contains(&b)
}

/// `NSURL fileURLWithPath:` for an absolute path: `file://` + percent-encoded
/// path. `None` for a relative path.
pub fn file_url(path: &str) -> Option<String> {
    if !path.starts_with('/') {
        return None;
    }
    let mut s = String::from("file://");
    for &b in path.as_bytes() {
        if unreserved(b) {
            s.push(b as char);
        } else {
            s.push_str(&format!("%{b:02X}"));
        }
    }
    Some(s)
}

/// The path of a `file://` URL (host empty or `localhost`), percent-decoded.
pub fn file_path(url: &str) -> Option<String> {
    let rest = url.strip_prefix("file://")?;
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    if !rest.starts_with('/') {
        return None;
    }
    let b = rest.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let h = b.get(i + 1..i + 3)?;
            if !h.iter().all(u8::is_ascii_hexdigit) {
                return None;
            }
            out.push(u8::from_str_radix(core::str::from_utf8(h).ok()?, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}
