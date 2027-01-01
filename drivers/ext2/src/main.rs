#![cfg_attr(target_os = "none", no_std, no_main)]
#[cfg(not(target_os = "none"))]
fn main() {}
#[cfg(target_os = "none")]
mod guest {
    use core::arch::{asm, global_asm};
    #[cfg(not(feature = "create-probe"))]
    use tirol_ext2::overwrite;
    use tirol_ext2::{read_file, Error};
    use tirol_virt_disk::{Disk, InitError};
    use tirol_virtio::{blk::F_FLUSH, BlockIo};
    global_asm!(include_str!("../../virtio/src/entry.S"));
    fn print(bytes: &[u8]) {
        for &byte in bytes {
            // SAFETY: PL011 on QEMU virt, with the MMU off.
            unsafe {
                while core::ptr::read_volatile(0x09000018 as *const u32) & 32 != 0 {}
                core::ptr::write_volatile(0x09000000 as *mut u32, byte as u32);
            }
        }
    }
    fn stop(message: &[u8]) -> ! {
        print(message);
        // SAFETY: EL1 PSCI system off via QEMU virt HVC.
        unsafe {
            asm!("hvc #0",in("x0") 0x84000008u64);
        }
        loop {
            core::hint::spin_loop()
        }
    }
    #[panic_handler]
    fn panic(_: &core::panic::PanicInfo) -> ! {
        stop(b"PANIC\n")
    }
    #[no_mangle]
    extern "C" fn harness_exception() -> ! {
        stop(b"FAULT\n")
    }
    #[cfg(feature = "create-probe")]
    fn exercise(d: &mut Disk) -> Result<(), Error> {
        use tirol_ext2::{create_file, load_file, replace_file, Ext2};
        use tirol_fs_api::{Error as FsError, Name, RootFiles, WriteMode};
        fn check_driver(fs: &mut dyn RootFiles, name: Name<'_>, expected: &[u8]) {
            let mut seen = 0u8;
            let result = fs.for_each_file(&mut |n| {
                let bit = match n.bytes() {
                    b"test.txt" => 1,
                    b"neighbor" => 2,
                    _ if n == name => 4,
                    _ => panic!(),
                };
                assert_eq!(seen & bit, 0);
                seen |= bit;
                Ok(())
            });
            if result == Err(FsError::InvalidVolume) {
                assert_eq!(seen, 0);
                stop(b"BAD LIST\n");
            }
            result.unwrap();
            assert_eq!(seen, 7);
            let mut calls = 0;
            assert_eq!(
                fs.for_each_file(&mut |_| {
                    calls += 1;
                    Err(FsError::NoSpace)
                }),
                Err(FsError::NoSpace)
            );
            assert_eq!(calls, 1);
            assert_eq!(fs.max_file_size(), 32768);
            let mut buffer = [0xcc; 32768];
            assert_eq!(fs.load(name, &mut buffer), Ok(expected.len()));
            assert!(buffer[..expected.len()] == *expected);
            assert!(buffer[expected.len()..].iter().all(|&v| v == 0xcc));
            assert!(fs.read_only());
            assert_eq!(
                fs.store(name, WriteMode::Replace, &[], 0),
                Err(FsError::ReadOnly)
            );
        }
        let mut challenge = [0; 22];
        read_file(d, b"test.txt", &mut challenge)?;
        let name = &challenge[6..];
        let mut data = [0; 32768];
        for (i, byte) in data.iter_mut().enumerate() {
            *byte = name[i % 16] ^ (i as u8) ^ ((i >> 12) as u8);
        }
        let now = 1798761600;
        let mut actual = [0; 32768];
        let current = load_file(d, name, &mut actual);
        if d.read_only() {
            assert_eq!(create_file(d, name, &data, now), Err(Error::ReadOnly));
            assert_eq!(replace_file(d, name, &[], now), Err(Error::ReadOnly));
            let len = current?;
            assert!(actual[..len] == data[..len]);
            check_driver(
                &mut Ext2::open(d).unwrap(),
                Name::new(name).unwrap(),
                &data[..len],
            );
            print(match len {
                32768 => b"FOUND ",
                4097 => b"PARTIAL ",
                4096 => b"ONE ",
                32767 => b"LONG ",
                0 => b"EMPTY ",
                17 => b"SHORT ",
                _ => panic!(),
            });
        } else {
            assert_ne!(d.features() & F_FLUSH, 0);
            match current {
                Err(Error::Missing) => {
                    assert_eq!(create_file(d, b"../x", &data, now), Err(Error::Directory));
                    assert_eq!(create_file(d, name, &[0; 32769], now), Err(Error::Length));
                    assert_eq!(replace_file(d, name, &[], now), Err(Error::Missing));
                    let mut disk = Ext2::open(d).unwrap();
                    let fs: &mut dyn RootFiles = &mut disk;
                    let entry = Name::new(name).unwrap();
                    assert_eq!(fs.load(entry, &mut actual), Err(FsError::Missing));
                    match fs.store(entry, WriteMode::Create, &data, now) {
                        Ok(()) => (),
                        Err(FsError::InvalidVolume) => return Err(Error::Layout),
                        Err(_) => panic!(),
                    }
                    assert_eq!(
                        fs.store(entry, WriteMode::Create, &data, now),
                        Err(FsError::Exists)
                    );
                    assert_eq!(create_file(d, name, b"x", now), Err(Error::Exists));
                    print(b"CREATED ");
                }
                Ok(len) => {
                    assert!(actual[..len] == data[..len]);
                    let (size, label): (usize, &[u8]) = match len {
                        32768 => (4097, b"SHRANK "),
                        4097 => (4096, b"ALIGNED "),
                        4096 => (0, b"TRUNCATED "),
                        0 => (17, b"REGROWN "),
                        17 => (32767, b"EXPANDED "),
                        _ => panic!(),
                    };
                    Ext2::open(d)
                        .unwrap()
                        .store(
                            Name::new(name).unwrap(),
                            WriteMode::Replace,
                            &data[..size],
                            now,
                        )
                        .unwrap();
                    print(label);
                }
                Err(e) => return Err(e),
            }
        }
        print(name);
        Ok(())
    }
    #[cfg(not(feature = "create-probe"))]
    fn exercise(d: &mut Disk) -> Result<(), Error> {
        let mut bytes = [0; 22];
        read_file(d, b"test.txt", &mut bytes)?;
        if d.read_only() {
            assert_eq!(overwrite(d, b"test.txt", &bytes), Err(Error::ReadOnly));
            print(b"READ ");
            print(&bytes);
        } else {
            assert_ne!(d.features() & F_FLUSH, 0);
            assert_eq!(&bytes[..6], b"empty ");
            assert_eq!(overwrite(d, b"absent", &bytes), Err(Error::Missing));
            assert_eq!(overwrite(d, b"test.txt", b"x"), Err(Error::Length));
            bytes[..6].copy_from_slice(b"hello ");
            bytes[6..].reverse();
            overwrite(d, b"test.txt", &bytes)?;
            print(b"FLUSHED ");
            print(&bytes);
        }
        Ok(())
    }
    #[no_mangle]
    extern "C" fn harness_main() -> ! {
        // SAFETY: sole boot CPU on QEMU virt, MMU off, no other MMIO or
        // DMA users. The private static remains reserved until poweroff.
        let first = unsafe { tirol_virt_disk::take() };
        // SAFETY: same boot environment. Reentry must not touch the device.
        assert!(matches!(
            unsafe { tirol_virt_disk::take() },
            Err(InitError::AlreadyTaken)
        ));
        let mut disk = match first {
            Ok(disk) => disk,
            Err(InitError::Missing) => stop(b"NO DISK\n"),
            Err(InitError::Multiple) => stop(b"MULTIPLE DISKS\n"),
            Err(InitError::Transport(_)) => stop(b"TRANSPORT ERROR\n"),
            Err(InitError::NoFlush) => stop(b"NO FLUSH\n"),
            Err(InitError::AlreadyTaken) => panic!(),
        };
        match exercise(&mut disk) {
            Ok(()) => stop(b"\n"),
            Err(Error::Layout) => stop(b"BAD LAYOUT\n"),
            Err(Error::Directory) => stop(b"BAD DIRECTORY\n"),
            Err(Error::Inode) => stop(b"BAD INODE\n"),
            Err(_) => stop(b"ERROR\n"),
        }
    }
}
