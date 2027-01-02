//! N04 host-side semantics. No Objective-C ABI is exported yet.
#![forbid(unsafe_code)]
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read, Seek, Write};
use std::path::{Path, PathBuf};

mod defaults;
pub use defaults::*;
#[cfg(feature = "y02")]
pub mod y02;

pub trait Trap {
    // Guest implementation must enter the kernel's unsupported path, never print to stdout.
    fn unsupported(&self, reason: &'static str) -> !;
}

fn invalid() -> io::Error {
    io::ErrorKind::InvalidInput.into()
}

fn absolute(p: &Path) -> io::Result<&str> {
    let s = p.to_str().ok_or_else(invalid)?;
    if !p.is_absolute() || s.contains('\0') || s.len() > 1023 {
        return Err(invalid());
    }
    Ok(s)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileUrl(PathBuf);
impl FileUrl {
    pub fn new(p: &Path) -> io::Result<Self> {
        absolute(p)?;
        Ok(Self(p.into()))
    }
    pub fn path(&self) -> &Path {
        &self.0
    }
    pub fn absolute_string(&self) -> String {
        let mut s = String::from("file://");
        for b in self.0.as_os_str().as_encoded_bytes() {
            if b.is_ascii_alphanumeric() || b"/-._~".contains(b) {
                s.push(*b as char)
            } else {
                s.push_str(&format!("%{b:02X}"))
            }
        }
        s
    }
    // A private v0 path reference, deliberately distinct from NSURL bookmark data.
    pub fn path_reference(&self) -> Vec<u8> {
        [b"N04\0".as_slice(), self.0.as_os_str().as_encoded_bytes()].concat()
    }
    pub fn resolve_reference(bytes: &[u8]) -> io::Result<Self> {
        let raw = bytes.strip_prefix(b"N04\0").ok_or_else(invalid)?;
        let url = Self::new(Path::new(std::str::from_utf8(raw).map_err(|_| invalid())?))?;
        fs::metadata(url.path())?;
        Ok(url)
    }
    pub fn bookmark_data(&self, trap: &impl Trap) -> ! {
        trap.unsupported("nsurl_bookmark")
    }
}

pub struct FileManager;
impl FileManager {
    pub fn exists(url: &FileUrl) -> io::Result<bool> {
        url.path().try_exists()
    }
    pub fn create_directory(url: &FileUrl) -> io::Result<()> {
        fs::create_dir_all(url.path())
    }
    pub fn contents(url: &FileUrl) -> io::Result<Vec<u8>> {
        let h = FileHandle::open(url, false)?;
        let mut data = Vec::new();
        h.0.take(1_048_577).read_to_end(&mut data)?;
        if data.len() > 1_048_576 {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        Ok(data)
    }
}

pub struct FileHandle(File);
impl FileHandle {
    pub fn open(url: &FileUrl, update: bool) -> io::Result<Self> {
        Ok(Self(
            File::options().read(true).write(update).open(url.path())?,
        ))
    }
    pub fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.read(buf)
    }
    pub fn write(&mut self, buf: &[u8]) -> io::Result<()> {
        self.0.write_all(buf)
    }
    pub fn seek(&mut self, pos: u64) -> io::Result<u64> {
        self.0.seek(io::SeekFrom::Start(pos))
    }
    pub fn synchronize(&self) -> io::Result<()> {
        self.0.sync_all()
    }
    pub fn close(self) {
        drop(self)
    }
}

pub struct ProcessInfo {
    pub pid: u32,
    pub arguments: Vec<std::ffi::OsString>,
    pub environment: BTreeMap<std::ffi::OsString, std::ffi::OsString>,
}
impl ProcessInfo {
    pub fn current() -> Self {
        Self {
            pid: std::process::id(),
            arguments: std::env::args_os().collect(),
            environment: std::env::vars_os().collect(),
        }
    }
}

pub trait InfoDictionary {
    fn string(&self, key: &str) -> Option<&str>;
}

pub struct Bundle<D> {
    pub info: D,
    resources: PathBuf,
}

fn leaf(s: &str) -> io::Result<()> {
    if matches!(s, "" | "." | "..") || s.len() > 255 || s.contains(['/', '\0']) {
        return Err(invalid());
    }
    Ok(())
}

impl<D: InfoDictionary> Bundle<D> {
    pub fn open(root: &FileUrl, decode: impl FnOnce(&[u8]) -> io::Result<D>) -> io::Result<Self> {
        let base = if root.path().join("Contents").try_exists()? {
            root.path().join("Contents")
        } else {
            root.path().to_owned()
        };
        let resources = if base == root.path() {
            base.clone()
        } else {
            base.join("Resources")
        };
        let info = decode(&FileManager::contents(&FileUrl::new(
            &base.join("Info.plist"),
        )?)?)?;
        Ok(Self { info, resources })
    }
    pub fn identifier(&self) -> Option<&str> {
        self.info.string("CFBundleIdentifier")
    }
    pub fn resource(&self, name: &str, languages: &[&str]) -> io::Result<Option<FileUrl>> {
        leaf(name)?;
        if languages.len() > 64 {
            return Err(invalid());
        }
        let mut dirs = vec![self.resources.clone()];
        for tag in languages
            .iter()
            .copied()
            .chain(self.info.string("CFBundleDevelopmentRegion"))
            .chain(["Base"])
        {
            leaf(tag)?;
            let mut variant = tag;
            loop {
                dirs.push(self.resources.join(format!("{variant}.lproj")));
                match variant.rsplit_once(['-', '_']) {
                    Some((short, _)) => {
                        leaf(short)?;
                        variant = short
                    }
                    None => break,
                }
            }
        }
        for dir in dirs {
            let url = FileUrl::new(&dir.join(name))?;
            match fs::metadata(url.path()) {
                Ok(m) if m.is_file() => return Ok(Some(url)),
                Ok(_) => (),
                Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                Err(e) => return Err(e),
            }
        }
        Ok(None)
    }
}
