//! In-kernel interface for trusted built-in root-file drivers.
#![no_std]
#![forbid(unsafe_code)]

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Error {
    InvalidName,
    Missing,
    Exists,
    NoSpace,
    TooLarge,
    ReadOnly,
    InvalidVolume,
    Io,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum WriteMode {
    /// Fail with Exists if the name is already present.
    Create,
    /// Fail with Missing unless the file exists.
    Replace,
}

/// A single path component. The VFS resolves paths before calling a driver.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Name<'a>(&'a [u8]);

impl<'a> Name<'a> {
    pub fn new(bytes: &'a [u8]) -> Result<Self, Error> {
        if bytes.is_empty()
            || bytes.len() > 255
            || bytes == b"."
            || bytes == b".."
            || bytes.contains(&0)
            || bytes.contains(&b'/')
        {
            return Err(Error::InvalidName);
        }
        Ok(Self(bytes))
    }

    pub fn bytes(self) -> &'a [u8] {
        self.0
    }
}

/// Exclusive, synchronous access to regular files in a volume's root.
/// This Rust trait is only for modules linked into the same kernel.
pub trait RootFiles {
    fn read_only(&self) -> bool;
    fn max_file_size(&self) -> usize;

    /// Visit root regular files in driver order. Names are borrowed only
    /// during each call. Stop immediately and propagate a visitor error.
    fn for_each_file(
        &mut self,
        visit: &mut dyn FnMut(Name<'_>) -> Result<(), Error>,
    ) -> Result<(), Error>;

    /// Return the complete length. A short buffer yields TooLarge without
    /// copying a prefix. On success leave the unused suffix unchanged.
    fn load(&mut self, name: Name<'_>, out: &mut [u8]) -> Result<usize, Error>;

    /// Store the complete contents, including zero-length files. Success
    /// means flushed. After Io, durability is unknown. Stop using the volume
    /// until it has been checked. Time is in Unix seconds.
    fn store(
        &mut self,
        name: Name<'_>,
        mode: WriteMode,
        data: &[u8],
        now: u32,
    ) -> Result<(), Error>;
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn byte_names() {
        for name in [b"".as_slice(), b".", b"..", b"a/b", b"a\0b", &[1; 256]] {
            assert_eq!(Name::new(name), Err(Error::InvalidName));
        }
        assert_eq!(Name::new(&[255; 255]).unwrap().bytes(), &[255; 255]);
    }
}
