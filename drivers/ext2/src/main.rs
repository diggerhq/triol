#![cfg_attr(target_os = "none", no_std, no_main)]
#[cfg(not(target_os = "none"))]
fn main() {}
#[cfg(target_os = "none")]
mod guest {
    use core::arch::{asm, global_asm};
    #[cfg(not(feature = "create-probe"))]
    use tirol_ext2::overwrite;
    use tirol_ext2::{read_file, Error};
    use tirol_virtio::{
        blk::{Blk, DmaArea, F_FLUSH},
        mmio::{Mmio, Regs, DEVICE_ID, MAGIC, MAGIC_VALUE},
        BlockIo,
    };
    global_asm!(include_str!("../../virtio/src/entry.S"));
    static mut DMA: DmaArea = DmaArea::new();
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
    fn exercise(d: &mut Blk<Mmio>) -> Result<(), Error> {
        use tirol_ext2::{create_file, load_file, replace_file};
        let mut challenge = [0; 22];
        read_file(d, b"test.txt", &mut challenge)?;
        let name = &challenge[6..];
        let mut data = [0; 4096];
        for (i, byte) in data.iter_mut().enumerate() {
            *byte = name[i % 16] ^ (i as u8);
        }
        let now = 1798761600;
        let mut actual = [0; 4096];
        let current = load_file(d, name, &mut actual);
        if d.read_only() {
            assert_eq!(create_file(d, name, &data, now), Err(Error::ReadOnly));
            assert_eq!(replace_file(d, name, &[], now), Err(Error::ReadOnly));
            let len = current?;
            assert!(actual[..len] == data[..len]);
            print(match len {
                4096 => b"FOUND ",
                0 => b"EMPTY ",
                17 => b"SHORT ",
                _ => panic!(),
            });
        } else {
            assert_ne!(d.features() & F_FLUSH, 0);
            match current {
                Err(Error::Missing) => {
                    assert_eq!(create_file(d, b"../x", &data, now), Err(Error::Directory));
                    assert_eq!(create_file(d, name, &[0; 4097], now), Err(Error::Length));
                    assert_eq!(replace_file(d, name, &[], now), Err(Error::Missing));
                    create_file(d, name, &data, now)?;
                    assert_eq!(create_file(d, name, b"x", now), Err(Error::Exists));
                    print(b"CREATED ");
                }
                Ok(4096) => {
                    assert!(actual == data);
                    replace_file(d, name, &[], now)?;
                    print(b"TRUNCATED ");
                }
                Ok(0) => {
                    replace_file(d, name, &data[..17], now)?;
                    print(b"REGROWN ");
                }
                Ok(_) => panic!(),
                Err(e) => return Err(e),
            }
        }
        print(name);
        Ok(())
    }
    #[cfg(not(feature = "create-probe"))]
    fn exercise(d: &mut Blk<Mmio>) -> Result<(), Error> {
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
        for slot in 0..32 {
            // SAFETY: single CPU scans QEMU virt's MMIO slots once, no other driver active.
            let mut regs = unsafe { Mmio::new(0x0a000000 + slot * 512) };
            if regs.read(MAGIC) != MAGIC_VALUE || regs.read(DEVICE_ID) != 2 {
                continue;
            }
            let area = core::ptr::addr_of_mut!(DMA);
            // SAFETY: sole device, private static DMA region, identity mapped until poweroff.
            let mut disk = unsafe { Blk::init(regs, area, area as u64) }.unwrap();
            match exercise(&mut disk) {
                Ok(()) => stop(b"\n"),
                Err(Error::Layout) => stop(b"BAD LAYOUT\n"),
                Err(Error::Directory) => stop(b"BAD DIRECTORY\n"),
                Err(Error::Inode) => stop(b"BAD INODE\n"),
                Err(_) => stop(b"ERROR\n"),
            }
        }
        stop(b"NO DISK\n")
    }
}
