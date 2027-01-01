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
