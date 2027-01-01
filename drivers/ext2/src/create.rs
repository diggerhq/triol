//! Single-block creation on the probe's exclusive, trusted image.
use super::*;

fn put16(b: &mut [u8], off: usize, value: u16) {
    b[off..off + 2].copy_from_slice(&value.to_le_bytes());
}
fn put32(b: &mut [u8], off: usize, value: u32) {
    b[off..off + 4].copy_from_slice(&value.to_le_bytes());
}
fn write(d: &mut impl BlockIo, n: u32, b: &Block) -> Result<()> {
    d.write(u64::from(n) * SECTORS, b).map_err(Error::Device)
}

// Check the one group's counters against the bitmap before reserving anything.
fn reserve(map: &mut Block, count: u32, start: u32, free: u32, group_free: u16) -> Result<u32> {
    if free != u32::from(group_free)
        || (0..start).any(|i| !allocated(map, i))
        || (start..count).filter(|&i| !allocated(map, i)).count() != free as usize
    {
        return Err(Error::Layout);
    }
    let bit = (start..count)
        .find(|&i| !allocated(map, i))
        .ok_or(Error::Full)?;
    map[bit as usize / 8] |= 1 << (bit % 8);
    Ok(bit)
}

// The full directory was validated by lookup. Split slack after a live entry.
fn insert(dir: &mut Block, name: &[u8], ino: u32) -> Result<()> {
    let mut entry = &mut dir[..];
    while !entry.is_empty() {
        if entry.len() < 8 {
            return Err(Error::Directory);
        }
        let span = half(entry, 4) as usize;
        let keep = (8 + entry[6] as usize).next_multiple_of(4);
        if span < keep || span > entry.len() || span % 4 != 0 {
            return Err(Error::Directory);
        }
        if word(entry, 0) != 0 && span - keep >= 8 + name.len() {
            put16(entry, 4, keep as u16);
            let new = &mut entry[keep..span];
            new.fill(0);
            put32(new, 0, ino);
            put16(new, 4, new.len() as u16);
            new[6] = name.len() as u8;
            new[7] = 1;
            new[8..8 + name.len()].copy_from_slice(name);
            return Ok(());
        }
        entry = &mut entry[span..];
    }
    Err(Error::Full)
}

/// Create a new root file, mode 0600 and UID/GID 0, with caller-supplied
/// Unix seconds. Requires exclusive access and ordered, durable flushes.
/// Discard or check the image offline after any device error.
pub fn create_file(d: &mut impl BlockIo, name: &[u8], bytes: &[u8], now: u32) -> Result<()> {
    if d.read_only() {
        return Err(Error::ReadOnly);
    }
    if !(1..=BS).contains(&bytes.len()) {
        return Err(Error::Length);
    }
    if name.len() > 255 || name == b"." || name == b".." {
        return Err(Error::Directory);
    }
    let mut layout = Layout::load(d)?;
    match layout.lookup(d, name) {
        Ok(_) => return Err(Error::Exists),
        Err(Error::Missing) => (),
        Err(e) => return Err(e),
    }
    let (root, _) = layout.inode(d, 2, 0x4000)?;
    let mut header = [0; BS];
    let mut group = [0; BS];
    let mut dir = [0; BS];
    read(d, 0, &mut header)?;
    read(d, 1, &mut group)?;
    read(d, root, &mut dir)?;
    let sb = &header[1024..];
    if word(sb, 84) != 11 {
        return Err(Error::Layout);
    }
    let nb = word(sb, 12);
    let ni = word(sb, 16);
    let block = reserve(
        &mut layout.used,
        layout.blocks,
        layout.data,
        nb,
        half(&group, 12),
    )?;
    let index = reserve(&mut layout.live, layout.inodes, 10, ni, half(&group, 14))?;
    insert(&mut dir, name, index + 1)?;
    put16(&mut group, 12, (nb - 1) as u16);
    put16(&mut group, 14, (ni - 1) as u16);
    let table = 4 + index / 16;
    let mut nodes = [0; BS];
    read(d, table, &mut nodes)?;
    let pos = (index % 16) as usize * 256;
    let inode = &mut nodes[pos..pos + 256];
    inode.fill(0);
    put16(inode, 0, 0x8180);
    put32(inode, 4, bytes.len() as u32);
    for offset in [8, 12, 16] {
        put32(inode, offset, now)
    }
    put16(inode, 26, 1);
    put32(inode, 28, SECTORS as u32);
    put32(inode, 40, block);
    let mut data = [0; BS];
    data[..bytes.len()].copy_from_slice(bytes);

    // Flush the dirty marker before changing data. Publish clean only
    // after flushing all new data and allocation metadata.
    put16(&mut header, 1024 + 58, 0);
    write(d, 0, &header)?;
    d.flush().map_err(Error::Device)?;
    write(d, block, &data)?;
    write(d, table, &nodes)?;
    write(d, 2, &layout.used)?;
    write(d, 3, &layout.live)?;
    write(d, 1, &group)?;
    write(d, root, &dir)?;
    d.flush().map_err(Error::Device)?;
    put32(&mut header, 1024 + 12, nb - 1);
    put32(&mut header, 1024 + 16, ni - 1);
    put32(&mut header, 1024 + 48, now);
    put16(&mut header, 1024 + 58, 1);
    write(d, 0, &header)?;
    d.flush().map_err(Error::Device)
}
