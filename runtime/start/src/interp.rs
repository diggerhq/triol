//! Interpreter resolution and shape check.
//!
//! The executable's LC_LOAD_DYLINKER path is a name, not a file: it resolves only when it
//! is on [`KNOWN_INTERPRETERS`] *and* the store holds an entry of kind
//! [`Kind::Interpreter`] at exactly that path. Nothing here can reach a host path: this
//! crate is `no_std` and the store is the only source of bytes.
use crate::store::{Entry, GuestStore, Kind};
use crate::StartError;
use alloc::string::{String, ToString};
use tirol_link_plan::{macho, trie};

/// Interpreter paths v0 recognizes.
pub const KNOWN_INTERPRETERS: &[&str] = &["/usr/lib/dyld"];
/// Exported entry symbol of the interpreter image.
pub const ENTRY_SYMBOL: &str = "__tirol_start";
/// Load commands an interpreter may carry without effect on loading: LC_SYMTAB,
/// LC_DYSYMTAB, LC_BUILD_VERSION.
pub const INTERP_IGNORED: &[u32] = &[0x2, 0xb, 0x32];
const S_MOD_INIT_FUNC_POINTERS: u32 = 0x9;
const S_INIT_FUNC_OFFSETS: u32 = 0x16;

pub fn resolve<'s>(dylinker: Option<&str>, store: &'s GuestStore) -> Result<&'s Entry, StartError> {
    let path = dylinker.ok_or(StartError::NoInterpreter)?;
    let unknown = |why| StartError::UnknownInterpreter {
        path: path.to_string(),
        why,
    };
    if !KNOWN_INTERPRETERS.contains(&path) {
        return Err(unknown("path is not a known interpreter"));
    }
    match store.entry(path) {
        Some(e) if e.kind == Kind::Interpreter => Ok(e),
        Some(_) => Err(unknown("store entry is not an interpreter")),
        None => Err(unknown("interpreter absent from store")),
    }
}

/// What the loader needs of an accepted interpreter image (unslid).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InterpShape {
    pub base: u64,
    pub entry_off: u64,
    /// (name, vmaddr, vmsize, fileoff, filesize, initprot, maxprot)
    pub segments: alloc::vec::Vec<(String, u64, u64, u64, u64, u32, u32)>,
}

/// The interpreter runs before any linking, so it must be self-contained: a dylib whose
/// install name is its path, with no dependencies, fixups or initializers.
pub fn shape(e: &Entry) -> Result<InterpShape, StartError> {
    parse_shape(e, None)
}

pub(crate) fn signed_shape(e: &Entry, page: u64) -> Result<InterpShape, StartError> {
    tirol_linker::check_interpreter_integrity(&e.bytes, &e.path).map_err(StartError::Load)?;
    parse_shape(e, Some(page))
}

// The lookup interpreter has file-backed RX text, zero-fill data
// and a final read-only link edit. Only the mapping size is rounded.
fn signed_layout(segments: &mut [macho::Segment], page: u64) -> Option<()> {
    let [text, data, link] = segments else {
        return None;
    };
    if (
        text.name(),
        text.vmaddr,
        text.fileoff,
        text.initprot,
        text.maxprot,
    ) != ("__TEXT", 0, 0, 5, 5)
        || text.vmsize != text.filesize
        || text.vmsize % page != 0
        || (data.name(), data.initprot, data.maxprot) != ("__DATA", 3, 3)
        || data.vmaddr != text.vmsize
        || data.fileoff != text.filesize
        || data.filesize != 0
        || data.vmsize == 0
        || data.vmsize % page != 0
        || (link.name(), link.initprot, link.maxprot) != ("__LINKEDIT", 1, 1)
        || link.fileoff != text.filesize
        || data.vmaddr.checked_add(data.vmsize)? != link.vmaddr
        || link.vmsize != link.filesize
        || link.vmsize == 0
    {
        return None;
    }
    link.vmsize = link.vmsize.checked_next_multiple_of(page)?;
    link.vmaddr.checked_add(link.vmsize)?;
    Some(())
}

fn parse_shape(e: &Entry, signed_page: Option<u64>) -> Result<InterpShape, StartError> {
    let bad = |why| StartError::InterpreterShape {
        path: e.path.clone(),
        why,
    };
    let mut img = macho::parse(&e.bytes).map_err(|_| bad("does not parse"))?;
    if img.kind != macho::Kind::Dylib || img.id != Some(e.path.as_str()) {
        return Err(bad("not a dylib whose install name is its path"));
    }
    if !img.unsupported.is_empty()
        || img.ignored.iter().any(|c| {
            !(INTERP_IGNORED.contains(c) || signed_page.is_some() && *c == macho::LC_CODE_SIGNATURE)
        })
    {
        return Err(bad("load command outside the interpreter subset"));
    }
    if !img.deps.is_empty() || img.dylinker.is_some() || img.main.is_some() {
        return Err(bad("has dependencies, a dylinker or LC_MAIN"));
    }
    if img.chained.is_some() {
        return Err(bad("has chained fixups"));
    }
    let info = img.dyld_info.ok_or_else(|| bad("no dyld info"))?;
    if info.rebase.size | info.bind.size | info.weak_bind.size | info.lazy_bind.size != 0 {
        return Err(bad("has fixups"));
    }
    if img
        .sections
        .iter()
        .any(|s| s.ty == S_MOD_INIT_FUNC_POINTERS || s.ty == S_INIT_FUNC_OFFSETS)
    {
        return Err(bad("has initializers"));
    }
    let (o, n) = (info.export.off as usize, info.export.size as usize);
    let t = e
        .bytes
        .get(o..o.saturating_add(n))
        .ok_or_else(|| bad("export trie outside the image"))?;
    let ex = trie::exports(t, o as u64).map_err(|_| bad("export trie malformed"))?;
    let ent = ex
        .iter()
        .find(|x| x.name == ENTRY_SYMBOL && !x.absolute)
        .ok_or_else(|| bad("no entry symbol"))?;
    let base = img.base();
    let pc = base
        .checked_add(ent.offset)
        .ok_or_else(|| bad("entry overflows"))?;
    let in_text = img
        .segments
        .iter()
        .any(|s| s.initprot == 5 && pc >= s.vmaddr && pc - s.vmaddr < s.vmsize);
    if !in_text || pc % 4 != 0 {
        return Err(bad("entry outside executable code"));
    }
    if let Some(page) = signed_page {
        signed_layout(&mut img.segments, page)
            .ok_or_else(|| bad("invalid signed interpreter layout"))?;
    }
    Ok(InterpShape {
        base,
        entry_off: ent.offset,
        segments: img
            .segments
            .iter()
            .map(|s| {
                (
                    s.name().to_string(),
                    s.vmaddr,
                    s.vmsize,
                    s.fileoff,
                    s.filesize,
                    s.initprot,
                    s.maxprot,
                )
            })
            .collect(),
    })
}
