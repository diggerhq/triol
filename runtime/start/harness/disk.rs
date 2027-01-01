//! One disposable ext2 root, staged under /disk for the lifetime of the guest.
use super::Files;
use tirol_fs_api::{Error, Name, RootFiles, WriteMode};
use tirol_vfs::{consts::*, Kind, Vfs};

const DIR: &[u8] = b"/disk";
const SIZE: usize = MAX_FILE as usize;
struct Names {
    bytes: [[u8; NAME_MAX]; MAX_NODES],
    lengths: [u8; MAX_NODES],
    count: usize,
}

impl Names {
    fn new() -> Self {
        Self {
            bytes: [[0; NAME_MAX]; MAX_NODES],
            lengths: [0; MAX_NODES],
            count: 0,
        }
    }

    fn add(&mut self, name: &[u8]) -> Result<(), Error> {
        if self.count == MAX_NODES || name.len() > NAME_MAX {
            return Err(Error::NoSpace);
        }
        self.bytes[self.count][..name.len()].copy_from_slice(name);
        self.lengths[self.count] = name.len() as u8;
        self.count += 1;
        Ok(())
    }

    fn iter(&self) -> impl Iterator<Item = &[u8]> {
        (0..self.count).map(|i| &self.bytes[i][..self.lengths[i] as usize])
    }
}

fn mount(fs: &mut Vfs, driver: &mut dyn RootFiles) -> Result<(), ()> {
    if driver.read_only() || driver.max_file_size() != SIZE {
        return Err(());
    }
    let mut names = Names::new();
    driver
        .for_each_file(&mut |n| names.add(n.bytes()))
        .map_err(|_| ())?;
    let mut p = fs.new_proc();
    fs.mkdir(&mut p, AT_FDCWD, DIR, 0o755).map_err(|_| ())?;
    fs.chdir(&mut p, DIR).map_err(|_| ())?;
    let mut data = [0; SIZE];
    for name in names.iter() {
        let n = driver
            .load(Name::new(name).map_err(|_| ())?, &mut data)
            .map_err(|_| ())?;
        let fd = fs
            .open(&mut p, AT_FDCWD, name, O_CREAT | O_EXCL | O_WRONLY, 0o600)
            .map_err(|_| ())?;
        if fs.write(&mut p, fd, &data[..n]).map_err(|_| ())? != n {
            return Err(());
        }
        fs.close(&mut p, fd).map_err(|_| ())?;
    }
    fs.exit_proc(&mut p);
    Ok(())
}

fn save(fs: &mut Vfs, driver: &mut dyn RootFiles, now: u32) -> Result<(), ()> {
    let mut p = fs.new_proc();
    fs.chdir(&mut p, DIR).map_err(|_| ())?;
    let mut names = Names::new();
    let mut invalid = false;
    fs.for_each_entry(&p, DIR, |name, kind| {
        if kind != Kind::File || names.add(name).is_err() {
            invalid = true;
        }
    })
    .map_err(|_| ())?;
    if invalid {
        return Err(());
    }
    // Refuse unsupported shapes before writing any file.
    for name in names.iter() {
        let st = fs.stat(&p, AT_FDCWD, name, false).map_err(|_| ())?;
        if st.size as usize > SIZE {
            return Err(());
        }
    }
    let mut data = [0; SIZE];
    let mut old = [0; SIZE];
    for name in names.iter() {
        let fd = fs
            .open(&mut p, AT_FDCWD, name, O_RDONLY, 0)
            .map_err(|_| ())?;
        let n = fs.read(&mut p, fd, &mut data).map_err(|_| ())?;
        fs.close(&mut p, fd).map_err(|_| ())?;
        let key = Name::new(name).map_err(|_| ())?;
        let mode = match driver.load(key, &mut old) {
            Ok(len) if old[..len] == data[..n] => continue,
            Ok(_) => WriteMode::Replace,
            Err(Error::Missing) => WriteMode::Create,
            Err(_) => return Err(()),
        };
        driver.store(key, mode, &data[..n], now).map_err(|_| ())?;
    }
    fs.exit_proc(&mut p);
    Ok(())
}

#[no_mangle]
pub extern "C" fn c05_mount(files: &mut Files) -> u32 {
    // SAFETY: one boot CPU owns all slots. Both address spaces reserve the
    // device page and coherent identity-mapped static DMA for EL1 until halt.
    let Ok(mut disk) = (unsafe { tirol_virt_disk::take() }) else {
        return 1;
    };
    let Ok(mut driver) = tirol_ext2::Ext2::open(&mut disk) else {
        return 2;
    };
    if mount(&mut files.fs, &mut driver).is_err() {
        return 3;
    }
    files.disk = Some(disk);
    0
}

#[no_mangle]
pub extern "C" fn c05_save(files: &mut Files, now: u32) -> u32 {
    let Some(mut disk) = files.disk.take() else {
        return 1;
    };
    if let Some(mut p) = files.proc.take() {
        files.fs.exit_proc(&mut p);
    }
    let Ok(mut driver) = tirol_ext2::Ext2::open(&mut disk) else {
        return 2;
    };
    save(&mut files.fs, &mut driver, now).is_err() as u32
}
