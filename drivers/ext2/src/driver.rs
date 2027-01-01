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

    fn for_each_file(
        &mut self,
        visit: &mut dyn FnMut(Name<'_>) -> Result<(), FsError>,
    ) -> Result<(), FsError> {
        let layout = super::Layout::load(self.0).map_err(map_error)?;
        let (root, len) = layout.inode(self.0, 2, 0x4000).map_err(map_error)?;
        if len != BS {
            return Err(FsError::InvalidVolume);
        }
        let mut dir = [0; BS];
        super::read(self.0, root, &mut dir).map_err(map_error)?;
        // A live record occupies at least 12 bytes. Validate the entire
        // directory before passing any names to the mount caller.
        let mut entries = [None; BS / 12];
        let mut count = 0;
        let mut rest = &dir[..];
        let mut dots = [false; 2];
        while !rest.is_empty() {
            let (span, end) = super::record_bounds(rest).map_err(map_error)?;
            let (entry, tail) = rest.split_at(span);
            rest = tail;
            let ino = super::word(entry, 0);
            if ino == 0 {
                continue;
            }
            let bytes = &entry[8..end];
            if bytes == b"." || bytes == b".." {
                let seen = &mut dots[bytes.len() - 1];
                if *seen || ino != 2 || entry[7] != 2 {
                    return Err(FsError::InvalidVolume);
                }
                *seen = true;
                continue;
            }
            let name = Name::new(bytes).map_err(|_| FsError::InvalidVolume)?;
            if ino < 11
                || entries[..count]
                    .iter()
                    .flatten()
                    .any(|&(other, _)| other == name)
            {
                return Err(FsError::InvalidVolume);
            }
            let regular = match entry[7] {
                1 => {
                    let (block, _) = layout.inode(self.0, ino, 0x8000).map_err(map_error)?;
                    if block == root {
                        return Err(FsError::InvalidVolume);
                    }
                    true
                }
                2 => {
                    // lost+found may span multiple blocks. Verify the allocated
                    // inode's type without traversing its contents.
                    let i = layout.inode_record(self.0, ino).map_err(map_error)?;
                    if super::half(&i, 0) & 0xf000 != 0x4000 || super::word(&i, 20) != 0 {
                        return Err(FsError::InvalidVolume);
                    }
                    false
                }
                _ => return Err(FsError::InvalidVolume),
            };
            entries[count] = Some((name, regular));
            count += 1;
        }
        if !dots.iter().all(|&seen| seen) {
            return Err(FsError::InvalidVolume);
        }
        for &(name, regular) in entries[..count].iter().flatten() {
            if regular {
                visit(name)?;
            }
        }
        Ok(())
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
