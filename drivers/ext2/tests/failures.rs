use tirol_ext2::{create_file, load_file, read_file, replace_file, Error};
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
    let now = 1798761600;
    let mut disk = Disk {
        bytes,
        step: 0,
        fail: 0,
    };
    create_file(&mut disk, b"empty", &[], now).unwrap();
    let mut out = [0xcc; 32768];
    assert_eq!(load_file(&mut disk, b"empty", &mut out), Ok(0));
    assert_eq!(out, [0xcc; 32768]);
    let original = disk.bytes.clone();
    tirol_ext2::overwrite(&mut disk, b"empty", &[]).unwrap();
    assert_eq!(
        replace_file(&mut disk, b"empty", &[0; 32769], now),
        Err(Error::Length)
    );
    assert_eq!(disk.bytes, original);
    let large = (0..32768)
        .map(|n| (n ^ (n >> 12)) as u8)
        .collect::<Vec<_>>();
    for (new, steps) in [
        (b"abcd".as_slice(), 9),
        (b"z", 7),
        (b"", 8),
        (b"", 6),
        (&large[..], 16),
        (&large[..4097], 10),
        (&large[..4096], 9),
        (&large[..32767], 16),
        (b"", 8),
    ] {
        for fail in 1..=steps {
            let mut interrupted = Disk {
                bytes: disk.bytes.clone(),
                step: 0,
                fail,
            };
            assert_eq!(
                replace_file(&mut interrupted, b"empty", new, now),
                Err(Error::Device(Io::Timeout))
            );
            assert_eq!(interrupted.step, fail);
            if fail == 1 {
                assert_eq!(interrupted.bytes, disk.bytes);
            } else if fail < steps {
                assert_eq!(
                    load_file(&mut interrupted, b"empty", &mut out),
                    Err(Error::Layout)
                );
            } else {
                assert_eq!(
                    load_file(&mut interrupted, b"empty", &mut out),
                    Ok(new.len())
                );
                assert_eq!(&out[..new.len()], new);
            }
        }
        disk.step = 0;
        replace_file(&mut disk, b"empty", new, now).unwrap();
        assert_eq!(disk.step, steps);
        out.fill(0xcc);
        if !new.is_empty() {
            assert_eq!(
                load_file(&mut disk, b"empty", &mut out[..new.len() - 1]),
                Err(Error::Length)
            );
            assert_eq!(out, [0xcc; 32768]);
        }
        assert_eq!(load_file(&mut disk, b"empty", &mut out), Ok(new.len()));
        assert_eq!(&out[..new.len()], new);
        assert!(out[new.len()..].iter().all(|&x| x == 0xcc));
    }

    // Force growth around a neighbor, then overwrite a partial final block.
    replace_file(&mut disk, b"empty", b"a", now).unwrap();
    create_file(&mut disk, b"neighbor", b"stay", now).unwrap();
    replace_file(&mut disk, b"empty", &large[..32767], now).unwrap();
    let replacement = vec![0x5a; 32767];
    tirol_ext2::overwrite(&mut disk, b"empty", &replacement).unwrap();
    read_file(&mut disk, b"empty", &mut out[..32767]).unwrap();
    assert_eq!(&out[..32767], replacement);
    replace_file(&mut disk, b"empty", b"a", now).unwrap();
    read_file(&mut disk, b"neighbor", &mut out[..4]).unwrap();
    assert_eq!(&out[..4], b"stay");

    // Leave exactly six free blocks. Seven are needed to complete growth.
    let map = &mut disk.bytes[8192..8192 + 256];
    let mut free = 0;
    for byte in map {
        for bit in 0..8 {
            if *byte & (1 << bit) == 0 {
                if free < 6 {
                    free += 1;
                } else {
                    *byte |= 1 << bit;
                }
            }
        }
    }
    assert_eq!(free, 6);
    disk.bytes[1036..1040].copy_from_slice(&6u32.to_le_bytes());
    disk.bytes[4108..4110].copy_from_slice(&6u16.to_le_bytes());
    let before = disk.bytes.clone();
    disk.step = 0;
    assert_eq!(
        replace_file(&mut disk, b"empty", &large, now),
        Err(Error::Full)
    );
    assert_eq!(
        create_file(&mut disk, b"new", &large, now),
        Err(Error::Full)
    );
    assert_eq!(disk.step, 0);
    assert_eq!(disk.bytes, before);
}
