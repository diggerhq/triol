//! `.app` bundles on an HFS+ volume: find the one application at the volume root, validate
//! `Contents/Info.plist`, resolve `Contents/MacOS/<CFBundleExecutable>` without leaving the
//! bundle, and select the runnable slice. Returns the slice bytes unchanged.
use crate::bytes::Source;
use crate::hfs::{check_name, Entry, Kind as FsKind, Volume, ROOT_FOLDER};
use crate::macho::{self, Slice};
use crate::plist::{Kind, Node, Plist};
use crate::{Error, Result};

/// Largest Info.plist read.
pub const MAX_INFO: usize = 16 * 1024;
const MAX_ID: usize = 255;

/// A file name decoded from the volume (UTF-8, at most 255 UTF-16 units).
#[derive(Clone)]
pub struct Name {
    buf: [u8; 768],
    len: usize,
}

impl Name {
    fn from_utf16be(disk: &[u8]) -> Result<Self> {
        let mut n = Name {
            buf: [0; 768],
            len: 0,
        };
        let units = disk
            .chunks_exact(2)
            .map(|u| u16::from_be_bytes([u[0], u[1]]));
        for c in char::decode_utf16(units) {
            // HFS+ stores a POSIX ':' as '/'.
            let c = match c.map_err(|_| Error::Malformed("name is not UTF-16"))? {
                '/' => ':',
                c => c,
            };
            let w = c.len_utf8();
            let end = n.len + w;
            c.encode_utf8(
                n.buf
                    .get_mut(n.len..end)
                    .ok_or(Error::Size("name length"))?,
            );
            n.len = end;
        }
        Ok(n)
    }

    fn from_str(s: &str) -> Result<Self> {
        let mut n = Name {
            buf: [0; 768],
            len: s.len(),
        };
        n.buf
            .get_mut(..s.len())
            .ok_or(Error::Size("name length"))?
            .copy_from_slice(s.as_bytes());
        Ok(n)
    }

    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }
}

impl core::fmt::Debug for Name {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        self.as_str().fmt(f)
    }
}

/// A validated application and its selected executable slice.
#[derive(Debug)]
pub struct App<'b> {
    /// The bundle folder's name at the volume root (`Hello.app`).
    pub bundle_name: Name,
    /// CFBundleExecutable, the file name under `Contents/MacOS`.
    pub executable_name: Name,
    pub bundle: Entry,
    pub executable: Entry,
    /// The whole executable file (as read from the volume).
    pub file: &'b [u8],
    /// The slice the normal loader gets, a sub-range of `file`.
    pub slice: Slice,
}

impl App<'_> {
    pub fn payload(&self) -> &[u8] {
        &self.file[self.slice.range.clone()]
    }
}

fn ends_with_app(name: &[u8]) -> bool {
    const APP: [u8; 8] = [0, b'.', 0, b'a', 0, b'p', 0, b'p'];
    name.len() > APP.len() && name.ends_with(&APP)
}

/// The single `*.app` folder at the volume root.
pub fn find_app<S: Source + ?Sized>(vol: &Volume<S>) -> Result<(Entry, Name)> {
    let mut found: Option<(Entry, Name)> = None;
    let mut count = 0;
    let mut link = false;
    vol.children(ROOT_FOLDER, |name, e| {
        if ends_with_app(name) {
            match e.kind {
                FsKind::Folder => {
                    count += 1;
                    found = Some((*e, Name::from_utf16be(name)?));
                }
                FsKind::Symlink => link = true,
                FsKind::File => {}
            }
        }
        Ok(())
    })?;
    if link {
        return Err(Error::Escape("symbolic link"));
    }
    match count {
        0 => Err(Error::NotFound("no .app at volume root")),
        1 => found.ok_or(Error::NotFound("no .app at volume root")),
        _ => Err(Error::Unsupported("several apps on one volume")),
    }
}

fn opt_string(d: &Node, key: &'static str) -> Result<()> {
    match d.get(key) {
        Some(v) if v.kind() != Kind::String => Err(Error::Plist(key)),
        _ => Ok(()),
    }
}

/// Validate Info.plist; returns CFBundleExecutable decoded into `name`.
pub fn check_info<'n>(doc: &[u8], name: &'n mut [u8; 256]) -> Result<&'n str> {
    let p = Plist::parse(doc)?;
    let d = p.root();
    if d.kind() != Kind::Dict {
        return Err(Error::Plist("root is not a dict"));
    }
    match d.get("CFBundlePackageType") {
        Some(v) if v.text_is("APPL") => {}
        _ => return Err(Error::Plist("CFBundlePackageType")),
    }
    let mut id = [0u8; MAX_ID];
    let id = d
        .get("CFBundleIdentifier")
        .ok_or(Error::Plist("CFBundleIdentifier"))?
        .text(&mut id)
        .map_err(|_| Error::Plist("CFBundleIdentifier"))?;
    if id.is_empty()
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
    {
        return Err(Error::Plist("CFBundleIdentifier"));
    }
    for key in [
        "CFBundleName",
        "CFBundleVersion",
        "CFBundleShortVersionString",
        "CFBundleInfoDictionaryVersion",
        "LSMinimumSystemVersion",
    ] {
        opt_string(&d, key)?;
    }
    let exe = d
        .get("CFBundleExecutable")
        .ok_or(Error::Plist("CFBundleExecutable"))?
        .text(name)
        .map_err(|e| match e {
            Error::Capacity(_) => Error::Size("name length"),
            _ => Error::Plist("CFBundleExecutable"),
        })?;
    check_name(exe)?;
    Ok(exe)
}

/// Find, validate and read the application on `vol`. `info` is scratch for Info.plist,
/// `exe` receives the executable file.
pub fn open<'b, S: Source + ?Sized>(
    vol: &Volume<S>,
    info: &mut [u8],
    exe: &'b mut [u8],
) -> Result<App<'b>> {
    let (bundle, bundle_name) = find_app(vol)?;
    let plist = vol.resolve(bundle.cnid, &["Contents", "Info.plist"])?;
    let cap = info.len().min(MAX_INFO);
    let doc = vol
        .read_file(&plist, &mut info[..cap])
        .map_err(|e| match e {
            Error::Capacity(_) => Error::Capacity("Info.plist"),
            e => e,
        })?;
    let mut name = [0u8; 256];
    let name = check_info(doc, &mut name)?;
    let executable_name = Name::from_str(name)?;
    let executable = vol.resolve(bundle.cnid, &["Contents", "MacOS", name])?;
    if executable.kind != FsKind::File {
        return Err(Error::NotFound("executable is not a file"));
    }
    if executable.mode & 0o111 == 0 {
        return Err(Error::Unsupported("executable without execute permission"));
    }
    let file = vol.read_file(&executable, exe)?;
    let slice = macho::select(file)?;
    Ok(App {
        bundle_name,
        executable_name,
        bundle,
        executable,
        file,
        slice,
    })
}
