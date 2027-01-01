//! The daemon's view of the file system: whole-file reads and atomic replacement. In
//! the guest this is the BSD layer (open, write, fsync, rename); host tests use a map
//! or a temporary directory.
use alloc::vec::Vec;

/// A file-system failure, reported to the client as `proto::Status::Io`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IoError(pub i32);

pub trait Fs {
    /// The whole file, `Ok(None)` when it does not exist.
    fn read(&mut self, path: &str) -> Result<Option<Vec<u8>>, IoError>;
    /// Replace the file atomically (write a temporary sibling, then rename), creating
    /// missing parent directories. After `Ok`, a reader sees either the old or the new
    /// contents, never a mix.
    fn replace(&mut self, path: &str, bytes: &[u8]) -> Result<(), IoError>;
}

/// For std-enabled Unix runtimes with a trusted, private preferences directory.
/// The bare-metal library instead requires a guest BSD adapter.
#[cfg(feature = "unix-fs")]
mod unix {
    extern crate std;
    use super::*;
    use std::{
        fs,
        io::{self, Read, Write},
        os::unix::fs::OpenOptionsExt,
        path::Path,
    };

    pub struct UnixFs;

    impl From<io::Error> for IoError {
        fn from(e: io::Error) -> Self {
            Self(e.raw_os_error().unwrap_or(5))
        }
    }

    impl Fs for UnixFs {
        fn read(&mut self, path: &str) -> Result<Option<Vec<u8>>, IoError> {
            let f = match fs::File::open(path) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
                result => result?,
            };
            let mut b = Vec::new();
            f.take(crate::plist::MAX_BYTES as u64 + 1)
                .read_to_end(&mut b)?;
            Ok(Some(b))
        }

        fn replace(&mut self, path: &str, bytes: &[u8]) -> Result<(), IoError> {
            let path = Path::new(path);
            let dir = path.parent().ok_or(IoError(22))?;
            fs::create_dir_all(dir)?;
            let tmp = path.with_extension(std::format!("tmp.{}", std::process::id()));
            let mut f = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&tmp)?;
            let result = f
                .write_all(bytes)
                .and_then(|_| f.sync_all())
                .and_then(|_| fs::rename(&tmp, path));
            if result.is_err() {
                let _ = fs::remove_file(tmp);
            }
            result?;
            fs::File::open(dir)?.sync_all()?;
            Ok(())
        }
    }
}

#[cfg(feature = "unix-fs")]
pub use unix::UnixFs;
