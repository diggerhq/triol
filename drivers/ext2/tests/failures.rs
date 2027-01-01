use tirol_ext2::{create_file, read_file, Error};
use tirol_virtio::{blk::Error as Io, BlockIo, SECTOR};
struct Disk {
    bytes: Vec<u8>,
    step: usize,
    fail: usize,
}
impl Disk {
    fn advance(&mut self) -> Result<(), Io> {
        self.step += 1;
        if self.step == self.fail {
            Err(Io::Timeout)
        } else {
            Ok(())
        }
    }
}
impl BlockIo for Disk {
    fn sectors(&self) -> u64 {
        (self.bytes.len() / SECTOR) as u64
    }
    fn read_only(&self) -> bool {
        false
    }
    fn read(&mut self, sector: u64, into: &mut [u8]) -> Result<(), Io> {
        let offset = sector as usize * SECTOR;
        into.copy_from_slice(&self.bytes[offset..offset + into.len()]);
        Ok(())
    }
    fn write(&mut self, sector: u64, from: &[u8]) -> Result<(), Io> {
        self.advance()?;
        let offset = sector as usize * SECTOR;
        self.bytes[offset..offset + from.len()].copy_from_slice(from);
        Ok(())
    }
    fn flush(&mut self) -> Result<(), Io> {
        self.advance()
    }
}

#[test]
fn interrupt_every_write_and_flush() {
    use std::os::unix::fs::DirBuilderExt;
    let dir = std::env::temp_dir().join(format!("tirol-ext2-{}", std::process::id()));
    std::fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
    let path = dir.join("disk.img");
    let file = std::fs::File::create_new(&path).unwrap();
    file.set_len(8 * 1024 * 1024).unwrap();
    let status = std::process::Command::new("mke2fs")
        .args([
            "-q",
            "-F",
            "-t",
            "ext2",
            "-O",
            "none,filetype",
            "-b",
            "4096",
            "-I",
            "256",
        ])
        .arg(&path)
        .status()
        .unwrap();
    let bytes = std::fs::read(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(dir).unwrap();
    assert!(status.success());
    for fail in 1..=12 {
        let mut disk = Disk {
            bytes: bytes.clone(),
            step: 0,
            fail,
        };
        let result = create_file(&mut disk, b"new", b"abc", 1798761600);
        if fail <= 11 {
            assert_eq!(result, Err(Error::Device(Io::Timeout)));
            assert_eq!(disk.step, fail);
        } else {
            assert_eq!(result, Ok(()));
            assert_eq!(disk.step, 11);
        }
        let mut buf = [0; 3];
        let read = read_file(&mut disk, b"new", &mut buf);
        match fail {
            1 => assert_eq!(disk.bytes, bytes),
            2..=10 => assert_eq!(read, Err(Error::Layout)),
            // Final flush may fail even though the clean header is visible.
            _ => {
                assert_eq!(read, Ok(()));
                assert_eq!(&buf, b"abc");
            }
        }
    }
}
