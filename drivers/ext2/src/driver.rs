//! Built-in ext2 adapter. The caller owns the device exclusively.
use super::{create_file, load_file, replace_file, BlockIo, Error, BS};
use tirol_fs_api::{Error as FsError, Name, RootFiles, WriteMode};

pub struct Ext2<'a, D>(&'a mut D);

impl<'a, D: BlockIo> Ext2<'a, D> {
    /// Validate the supported one-group layout before exposing the device.
    pub fn open(device: &'a mut D) -> Result<Self, FsError> {
        super::Layout::load(device).map_err(map_error)?;
        Ok(Self(device))
    }
}

fn map_error(error: Error) -> FsError {
    match error {
        Error::Device(_) => FsError::Io,
        Error::Layout | Error::Directory | Error::Inode => FsError::InvalidVolume,
        Error::Missing => FsError::Missing,
        Error::Exists => FsError::Exists,
        Error::Full => FsError::NoSpace,
        Error::Length => FsError::TooLarge,
        Error::ReadOnly => FsError::ReadOnly,
    }
}

impl<D: BlockIo> RootFiles for Ext2<'_, D> {
    fn read_only(&self) -> bool {
        self.0.read_only()
    }
    fn max_file_size(&self) -> usize {
        BS
    }

    fn load(&mut self, name: Name<'_>, out: &mut [u8]) -> Result<usize, FsError> {
        load_file(self.0, name.bytes(), out).map_err(map_error)
    }

    fn store(
        &mut self,
        name: Name<'_>,
        mode: WriteMode,
        data: &[u8],
        now: u32,
    ) -> Result<(), FsError> {
        match mode {
            WriteMode::Create => create_file(self.0, name.bytes(), data, now),
            WriteMode::Replace => replace_file(self.0, name.bytes(), data, now),
        }
        .map_err(map_error)
    }
}
